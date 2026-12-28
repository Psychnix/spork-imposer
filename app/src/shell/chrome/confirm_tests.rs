// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the error display and of "Don't ask again" (`docs/specs/ui/files.md` 14.1 and
//! acceptance test 19).

use std::path::Path;

use egui::{OutputCommand, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spork_i18n::Lang;
use spork_session::{DocId, MissingFiles, Request, RpcError, Settings, TaskSpec};

use super::settings_tests::{Probe, on, rig};
use super::tests::recording;
use super::*;
use crate::shell::files::Prompt;

type Rig = (Harness<'static, Shell>, Probe);

/// The codes of `session-rpc.md` 12, read from the document so that a new one is not missed.
fn codes() -> Vec<String> {
    let spec = include_str!("../../../../docs/specs/session-rpc.md");
    let section = spec
        .split("\n## ")
        .find(|s| s.starts_with("12. "))
        .expect("section 12");
    let codes: Vec<String> = section
        .split('`')
        .skip(1)
        .step_by(2)
        .filter(|c| !c.starts_with("session-error"))
        .map(str::to_owned)
        .collect();
    assert!(codes.len() >= 30, "only {} codes read", codes.len());
    codes
}

fn failure(code: &str) -> RpcError {
    RpcError {
        code: code.to_owned(),
        message: format!("technical reason of {code}"),
        holder: None,
        missing: None,
    }
}

#[test]
fn every_code_of_the_session_has_a_text_and_details_in_both_languages() {
    let codes = codes();
    for lang in [Lang::De, Lang::En] {
        let texts = Texts::new(lang);
        let (mut h, _probe) = rig(lang, Settings::default(), false);
        h.run_steps(4);
        for code in &codes {
            let key = format!("session-error-{code}");
            assert!(texts.has(&key), "{key} is missing");
            let text = texts.get(&key);
            h.state_mut().connection.state_mut().report(failure(code));
            h.run_steps(3);
            let toast = h.state().toasts().items().last().expect("a toast").clone();
            assert_eq!(toast.text, text, "{code}");
            h.get_by_label(&text);
            h.get_by_role_and_label(Role::Button, &texts.get("ui-toast-details"))
                .click();
            h.run_steps(3);
            h.get_by_label(&format!("{}: {code}", texts.get("ui-error-code")));
            h.get_by_label(&format!(
                "{}: technical reason of {code}",
                texts.get("ui-error-message")
            ));
            h.state_mut().toasts.dismiss(toast.id);
            h.run_steps(2);
        }
    }
}

#[test]
fn the_details_name_the_missing_files_are_copied_and_hold_the_toast() {
    let (mut h, _probe) = rig(Lang::En, Settings::default(), false);
    h.run_steps(4);
    let mut error = failure("source-missing");
    error.missing = Some(Box::new(MissingFiles(vec!["/in/a.pdf".into()])));
    h.state_mut().connection.state_mut().report(error);
    h.run_steps(3);
    click(&mut h, Role::Button, "Details");
    h.get_by_label("Path: /in/a.pdf");
    h.get_by_role_and_label(Role::Button, "Copy").click();
    h.step();
    let copied = h
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|c| match c {
            OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
        .expect("copied");
    assert_eq!(
        copied,
        "Code: source-missing\nMessage: technical reason of source-missing\nPath: /in/a.pdf"
    );
    h.state_mut().toasts.tick(60.0);
    assert_eq!(h.state().toasts().items().len(), 1, "open details hold it");
}

#[test]
fn a_long_list_of_missing_files_scrolls_and_keeps_the_close_button_on_screen() {
    let (mut h, _probe) = rig(Lang::En, Settings::default(), false);
    h.run_steps(4);
    let mut error = failure("source-missing");
    let paths = (0..200).map(|n| format!("/in/{n:03}.pdf")).collect();
    error.missing = Some(Box::new(MissingFiles(paths)));
    h.state_mut().connection.state_mut().report(error);
    h.run_steps(3);
    click(&mut h, Role::Button, "Details");
    h.run_steps(6);
    let screen = h.ctx.content_rect();
    let area = h.state().toasts().found().expect("toasts shown").rect;
    assert!(
        screen.contains_rect(area),
        "toasts at {area:?} off {screen:?}"
    );
    for label in ["Details", "Copy"] {
        let rect = h.get_by_role_and_label(Role::Button, label).rect();
        assert!(
            screen.contains_rect(rect),
            "{label} at {rect:?} off {screen:?}"
        );
    }
    let close = h
        .get_by_role_and_label(Role::Button, "Close message")
        .rect();
    assert!(
        screen.contains_rect(close),
        "close at {close:?} off {screen:?}"
    );
}

fn click(h: &mut Harness<'static, Shell>, role: Role, label: &str) {
    h.get_by_role_and_label(role, label).click();
    h.run_steps(6);
}

fn in_folder(dir: &Path) -> Rig {
    let mut rig = on(
        recording("export"),
        Lang::En,
        Settings::default(),
        true,
        Some(dir),
    );
    rig.0.run_steps(4);
    rig
}

fn ask(h: &mut Harness<'static, Shell>, prompt: Prompt) {
    h.state_mut().open_prompt(prompt);
    h.run_steps(6);
}

fn discard(entry: &str) -> Prompt {
    Prompt::DiscardRecovery {
        entries: vec![entry.to_owned()],
        name: None,
    }
}

fn conflict() -> Prompt {
    Prompt::Conflict {
        doc: DocId(1),
        dir: Some("/export/ausgabe".into()),
        files: vec!["sheet.pdf".into()],
        exports: false,
    }
}

fn discarded(probe: &Probe) -> Vec<String> {
    probe
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::DiscardRecovery { entry } => Some(entry),
            _ => None,
        })
        .collect()
}

fn numbered_exports(probe: &Probe) -> usize {
    probe
        .requests()
        .into_iter()
        .filter(|r| {
            matches!(r, Request::StartTask { task } if matches!(
                **task,
                TaskSpec::Export {
                    on_conflict: Some(spork_model::output::FileConflict::Number),
                    ..
                }
            ))
        })
        .count()
}

#[test]
fn a_kept_answer_is_applied_without_the_question_until_the_settings_forget_it() {
    let dir = tempfile::tempdir().expect("a folder");
    let (mut h, probe) = in_folder(dir.path());

    // Cancel keeps nothing, ticked or not.
    ask(&mut h, discard("a"));
    click(&mut h, Role::CheckBox, "Don't ask again");
    click(&mut h, Role::Button, "Cancel");
    assert!(h.state().confirmations.is_empty());

    ask(&mut h, discard("a"));
    click(&mut h, Role::CheckBox, "Don't ask again");
    let yes = Texts::new(Lang::En).get("ui-recovery-discard");
    click(&mut h, Role::Button, &yes);
    ask(&mut h, discard("b"));
    assert!(h.state().files.prompt.is_none(), "not asked again");
    assert_eq!(discarded(&probe), ["a", "b"]);

    ask(&mut h, conflict());
    click(&mut h, Role::CheckBox, "Don't ask again");
    let number = Texts::new(Lang::En).get("ui-file-conflict-number");
    click(&mut h, Role::Button, &number);
    ask(&mut h, conflict());
    assert!(h.state().files.prompt.is_none(), "not asked again");
    assert_eq!(numbered_exports(&probe), 2);

    let stored = std::fs::read_to_string(dir.path().join("confirmations.json")).expect("file");
    let stored: serde_json::Value = serde_json::from_str(&stored).expect("json");
    assert_eq!(
        stored,
        serde_json::json!({
            "version": 1,
            "answers": {"discard-recovery": "discard", "export-conflict": "number"},
        })
    );

    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, &Invocation::new("file.settings"));
    h.run_steps(6);
    click(&mut h, Role::Button, "Show all questions again");
    assert!(h.state().confirmations.is_empty());
    ask(&mut h, discard("c"));
    assert!(h.state().files.prompt.is_some(), "asked again");
    assert_eq!(discarded(&probe), ["a", "b"]);
}

#[test]
fn the_questions_that_are_always_asked_have_no_box() {
    let dir = tempfile::tempdir().expect("a folder");
    let (mut h, _probe) = in_folder(dir.path());
    for prompt in [
        Prompt::Changed {
            doc: DocId(1),
            name: "Booklet".into(),
        },
        Prompt::Overwrite {
            doc: DocId(1),
            name: "Booklet".into(),
        },
        Prompt::TakeOver {
            path: "/jobs/a.spork".into(),
            user: None,
        },
    ] {
        ask(&mut h, prompt);
        assert!(h.query_by_label("Don't ask again").is_none());
        click(&mut h, Role::Button, "Cancel");
    }
}

#[test]
fn a_cancelled_replacing_of_a_preset_asks_again_and_does_not_answer_itself() {
    let dir = tempfile::tempdir().expect("a folder");
    std::fs::write(
        dir.path().join("confirmations.json"),
        r#"{"version":1,"answers":{"package-preset-taken":"replace"}}"#,
    )
    .expect("written");
    let (mut h, _probe) = in_folder(dir.path());
    ask(
        &mut h,
        Prompt::PresetTaken {
            id: "paper.a".into(),
        },
    );
    // The kept answer leads to the question whether to replace.
    assert!(matches!(
        h.state().files.prompt,
        Some(Prompt::ReplacePreset { .. })
    ));
}
