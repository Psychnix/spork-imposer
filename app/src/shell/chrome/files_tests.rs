// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the file commands (`docs/specs/ui/files.md` 2 to 4, `commands.md` 3): open, recent
//! files, save, save as, close, quit and export. The dialogs of the system are replaced by a
//! script, and the session answers what a test queued; the tests read what was sent.

use egui::{Role, ViewportEvent, ViewportId};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use spork_i18n::Lang;
use spork_session::{LockInfo, Request, Response, RpcError, Settings, TaskSpec};

use super::settings_tests::{Probe, rig, rig_on_docs};
use super::tests::{booklet_recording, doc, recording};
use super::*;
use crate::shell::files::{Ask, Kind as DialogKind, Purpose};

type Rig = (Harness<'static, Shell>, Probe);

fn named(name: &str, path: Option<&str>, dirty: bool) -> Value {
    numbered(1, name, path, dirty)
}

fn numbered(n: u64, name: &str, path: Option<&str>, dirty: bool) -> Value {
    let mut d = doc(n, path, dirty, false);
    d["name"] = json!(name);
    d
}

fn with_docs(docs: &[Value]) -> Rig {
    rig_on_docs(booklet_recording(), Lang::En, Settings::default(), docs)
}

/// Clicks the button and lets the frames pass in which the session answers one request after
/// the other (the chain of a question asks for the closes one at a time).
fn click(h: &mut Harness<'static, Shell>, role: Role, label: &str) {
    h.get_by_role_and_label(role, label).click();
    h.run_steps(12);
}

fn run(h: &mut Harness<'static, Shell>, command: &Invocation) {
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, command);
    h.run_steps(6);
}

fn plain(h: &mut Harness<'static, Shell>, id: &str) {
    run(h, &Invocation::new(id));
}

fn with(h: &mut Harness<'static, Shell>, id: &str, args: Value) {
    run(h, &Invocation::with(id, args));
}

fn dialogs(h: &Harness<'static, Shell>) -> Vec<Ask> {
    h.state().files.script.asked()
}

fn answer_dialog(h: &Harness<'static, Shell>, path: Option<&str>) {
    h.state().files.script.answer(path);
}

fn error(code: &str, holder: Option<LockInfo>) -> RpcError {
    RpcError {
        code: code.into(),
        message: code.into(),
        holder,
        missing: None,
    }
}

fn opens(probe: &Probe) -> Vec<(String, bool, bool)> {
    probe
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::Open {
                path,
                read_only,
                take_over_lock,
                ..
            } => Some((path, read_only, take_over_lock)),
            _ => None,
        })
        .collect()
}

fn saves(probe: &Probe) -> Vec<(DocId, bool)> {
    probe
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::Save { doc, force } => Some((doc, force)),
            _ => None,
        })
        .collect()
}

fn saves_as(probe: &Probe) -> Vec<(DocId, String)> {
    probe
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::SaveAs { doc, path } => Some((doc, path)),
            _ => None,
        })
        .collect()
}

fn closes(probe: &Probe) -> Vec<(DocId, bool)> {
    probe
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::Close { doc, discard } => Some((doc, discard)),
            _ => None,
        })
        .collect()
}

fn exports(probe: &Probe) -> Vec<TaskSpec> {
    probe
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::StartTask { task } if matches!(*task, TaskSpec::Export { .. }) => Some(*task),
            _ => None,
        })
        .collect()
}

fn recent(h: &Harness<'static, Shell>) -> Vec<String> {
    h.state().connection.state().settings.recent_files.clone()
}

fn holder() -> LockInfo {
    LockInfo {
        user: "anna".into(),
        host: "press-room".into(),
        pid: 4711,
        since: 1_700_000_000,
    }
}

fn toast_texts(h: &Harness<'static, Shell>) -> Vec<String> {
    h.state()
        .toasts()
        .items()
        .iter()
        .map(|t| t.text.clone())
        .collect()
}

// --- open ---------------------------------------------------------------------------------

#[test]
fn open_asks_for_the_file_and_the_session_opens_it() {
    let (mut h, probe) = rig(Lang::En, Settings::default(), false);
    probe.clear();
    answer_dialog(&h, Some("/jobs/new.spork"));
    plain(&mut h, "file.open");
    let asked = dialogs(&h);
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].purpose, Purpose::Open);
    assert_eq!(asked[0].kind, DialogKind::OpenJob);
    assert_eq!(
        opens(&probe),
        [("/jobs/new.spork".to_owned(), false, false)]
    );
    assert_eq!(recent(&h), ["/jobs/new.spork"], "the file is remembered");
}

#[test]
fn a_cancelled_dialog_opens_nothing() {
    let (mut h, probe) = rig(Lang::En, Settings::default(), false);
    probe.clear();
    answer_dialog(&h, None);
    plain(&mut h, "file.open");
    assert_eq!(dialogs(&h).len(), 1);
    assert!(opens(&probe).is_empty());
    assert!(recent(&h).is_empty());
}

#[test]
fn the_recent_list_keeps_the_newest_first_and_at_most_twenty() {
    let listed: Vec<String> = (0..20).map(|n| format!("/jobs/old-{n}.spork")).collect();
    let settings = Settings {
        recent_files: listed,
        ..Settings::default()
    };
    let (mut h, probe) = rig_on_docs(booklet_recording(), Lang::En, settings, &[]);
    probe.clear();
    with(
        &mut h,
        "file.open_recent",
        json!({"path": "/jobs/old-7.spork"}),
    );
    let list = recent(&h);
    assert_eq!(list.len(), 20);
    assert_eq!(list[0], "/jobs/old-7.spork", "moved to the front");
    assert_eq!(
        list.iter().filter(|p| *p == "/jobs/old-7.spork").count(),
        1,
        "once"
    );
    with(
        &mut h,
        "file.open_recent",
        json!({"path": "/jobs/brand-new.spork"}),
    );
    let list = recent(&h);
    assert_eq!(list.len(), 20, "the oldest one falls off");
    assert_eq!(list[0], "/jobs/brand-new.spork");
    assert!(!list.contains(&"/jobs/old-19.spork".to_owned()));
}

#[test]
fn a_job_that_is_open_only_brings_its_tab_forward() {
    let docs = [
        numbered(1, "First", Some("/jobs/a.spork"), false),
        numbered(2, "Second", Some("/jobs/b.spork"), false),
    ];
    let (mut h, probe) = with_docs(&docs);
    h.state_mut().active = Some(DocId(2));
    probe.clear();
    with(&mut h, "file.open_recent", json!({"path": "/jobs/a.spork"}));
    assert!(opens(&probe).is_empty(), "no second copy");
    assert_eq!(h.state().active, Some(DocId(1)));
}

#[test]
fn a_file_that_is_gone_leaves_the_recent_list() {
    let settings = Settings {
        recent_files: vec!["/jobs/gone.spork".into(), "/jobs/here.spork".into()],
        ..Settings::default()
    };
    let (mut h, probe) = rig_on_docs(booklet_recording(), Lang::En, settings, &[]);
    probe.answer_file(Err(error("io", None)));
    with(
        &mut h,
        "file.open_recent",
        json!({"path": "/jobs/gone.spork"}),
    );
    assert_eq!(recent(&h), ["/jobs/here.spork"]);
    assert!(!toast_texts(&h).is_empty(), "the failure is told");
}

#[test]
fn a_job_in_use_gets_a_page_and_opens_read_only() {
    let (mut h, probe) = rig(Lang::En, Settings::default(), false);
    probe.answer_file(Err(error("locked", Some(holder()))));
    with(&mut h, "file.open_recent", json!({"path": "/jobs/x.spork"}));
    h.get_by_label_contains("open for anna on press-room since");
    assert!(h.query_by_label_contains("has ended").is_none());
    assert!(dialogs(&h).is_empty(), "nothing is modal");
    probe.clear();
    click(&mut h, Role::Button, "Open read-only");
    assert_eq!(opens(&probe), [("/jobs/x.spork".to_owned(), true, false)]);
    assert!(h.query_by_label_contains("open for anna").is_none());
}

#[test]
fn taking_a_job_over_asks_first() {
    let (mut h, probe) = rig(Lang::En, Settings::default(), false);
    probe.answer_file(Err(error("locked", Some(holder()))));
    with(&mut h, "file.open_recent", json!({"path": "/jobs/x.spork"}));
    probe.clear();
    click(&mut h, Role::Button, "Take over the lock");
    assert!(opens(&probe).is_empty(), "not yet: the question");
    h.get_by_label_contains("If anna is still working on the job");
    // The button of the question, above the one of the page.
    h.get_all_by_role_and_label(Role::Button, "Take over the lock")
        .last()
        .expect("the question")
        .click();
    h.run_steps(12);
    assert_eq!(opens(&probe), [("/jobs/x.spork".to_owned(), false, true)]);
}

#[test]
fn cancel_and_escape_close_the_page_of_a_locked_job() {
    for by_escape in [false, true] {
        let (mut h, probe) = rig(Lang::En, Settings::default(), false);
        probe.answer_file(Err(error("locked", None)));
        with(&mut h, "file.open_recent", json!({"path": "/jobs/x.spork"}));
        h.get_by_label_contains("the lock file cannot be read");
        probe.clear();
        if by_escape {
            // The page gave its first button the focus; Esc still closes it.
            assert!(h.ctx.memory(egui::Memory::focused).is_some());
            h.key_press(egui::Key::Escape);
            h.run_steps(6);
        } else {
            click(&mut h, Role::Button, "Cancel");
        }
        assert!(opens(&probe).is_empty());
        assert!(
            h.query_by_label_contains("lock file cannot be read")
                .is_none()
        );
    }
}

#[test]
fn a_package_that_cannot_be_unpacked_beside_itself_asks_for_a_folder() {
    let dir = tempfile::tempdir().expect("a folder");
    let package = dir.path().join("job.sporkpack");
    std::fs::write(&package, "a package").expect("written");
    let package = package.display().to_string();
    let folder = dir.path().join("elsewhere").display().to_string();
    let (mut h, probe) = rig(Lang::En, Settings::default(), false);
    probe.answer_file(Err(error("io", None)));
    answer_dialog(&h, Some(&folder));
    with(&mut h, "file.open_recent", json!({ "path": package }));
    h.run_steps(8);
    let asked = dialogs(&h);
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].purpose, Purpose::UnpackTo);
    assert_eq!(asked[0].kind, DialogKind::Folder);
    let unpacked: Vec<(String, Option<String>)> = probe
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::Open {
                path, unpack_to, ..
            } => Some((path, unpack_to)),
            _ => None,
        })
        .collect();
    assert_eq!(unpacked, [(package.clone(), None), (package, Some(folder))]);
}

#[test]
fn a_job_that_cannot_be_read_gets_a_page_with_retry() {
    let (mut h, probe) = rig(Lang::En, Settings::default(), false);
    probe.answer_file(Err(RpcError {
        code: "load-failed".into(),
        message: "line 3, column 7: expected a value".into(),
        holder: None,
        missing: None,
    }));
    with(&mut h, "file.open_recent", json!({"path": "/jobs/x.spork"}));
    h.get_by_label_contains("line 3, column 7");
    probe.clear();
    click(&mut h, Role::Button, "Try again");
    assert_eq!(opens(&probe), [("/jobs/x.spork".to_owned(), false, false)]);
    assert!(h.query_by_label_contains("line 3").is_none(), "it opened");
}

#[test]
fn a_job_of_an_older_format_says_so_in_a_bar() {
    let (mut h, probe) = rig(Lang::En, Settings::default(), true);
    probe.answer_file(Ok(Response::Opened {
        doc: DocId(1),
        revision: 1,
        migrated_from: Some(1),
        read_only: false,
        issues: Vec::new(),
        lock_holder: None,
        pack: None,
    }));
    with(
        &mut h,
        "file.open_recent",
        json!({"path": "/jobs/old.spork"}),
    );
    h.get_by_label("Opened a file in format 1. Saving writes it in the current format.");
    click(&mut h, Role::Button, "Close the note");
    assert!(
        h.query_by_label_contains("Opened a file in format")
            .is_none()
    );
}

// --- save ---------------------------------------------------------------------------------

/// Acceptance test 1 of `files.md` 16: `Ctrl+S` sends `save { force: false }`, and the dot of
/// the tab goes once the session says `document_saved`.
#[test]
fn acceptance_1_ctrl_s_saves_and_the_dot_goes_after_document_saved() {
    let (mut h, probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), true)]);
    let unsaved = h.state().texts().get("ui-tab-unsaved");
    assert!(h.query_by_label_contains(&unsaved).is_some(), "the dot");
    probe.clear();
    h.key_press_modifiers(ctrl(), egui::Key::S);
    h.run_steps(6);
    assert_eq!(saves(&probe), [(DocId(1), false)]);
    assert!(
        h.query_by_label_contains(&unsaved).is_some(),
        "not before the session says so"
    );
    probe.document_saved(&named("Booklet", Some("/jobs/booklet.spork"), false));
    h.run_steps(8);
    assert!(
        h.query_by_label_contains(&unsaved).is_none(),
        "the dot went"
    );
}

#[test]
fn saving_a_job_with_a_file_saves_it_in_place() {
    let (mut h, probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), true)]);
    probe.clear();
    plain(&mut h, "file.save");
    assert_eq!(saves(&probe), [(DocId(1), false)]);
    assert!(dialogs(&h).is_empty(), "no dialog");
}

#[test]
fn saving_a_job_without_a_file_asks_for_a_name() {
    let (mut h, probe) = with_docs(&[named("Booklet", None, true)]);
    probe.clear();
    answer_dialog(&h, Some("/jobs/out/booklet"));
    plain(&mut h, "file.save");
    let asked = dialogs(&h);
    assert_eq!(asked[0].purpose, Purpose::SaveAs(DocId(1)));
    assert_eq!(asked[0].kind, DialogKind::SaveJob);
    assert_eq!(asked[0].name.as_deref(), Some("Booklet.spork"));
    assert_eq!(
        saves_as(&probe),
        [(DocId(1), "/jobs/out/booklet.spork".to_owned())],
        "the extension is added"
    );
    assert_eq!(recent(&h), ["/jobs/out/booklet.spork"]);
}

#[test]
fn save_as_asks_even_for_a_job_with_a_file() {
    let (mut h, probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), false)]);
    probe.clear();
    answer_dialog(&h, Some("/jobs/copy.spork"));
    plain(&mut h, "file.save_as");
    assert_eq!(dialogs(&h).len(), 1);
    assert_eq!(
        dialogs(&h)[0].dir.as_deref(),
        Some(Path::new("/jobs")),
        "the dialog starts where the file is"
    );
    assert_eq!(
        saves_as(&probe),
        [(DocId(1), "/jobs/copy.spork".to_owned())]
    );
}

#[test]
fn a_cancelled_save_as_sends_nothing() {
    let (mut h, probe) = with_docs(&[named("Booklet", None, true)]);
    probe.clear();
    answer_dialog(&h, None);
    plain(&mut h, "file.save_as");
    assert!(saves_as(&probe).is_empty());
    assert!(saves(&probe).is_empty());
}

#[test]
fn a_file_changed_on_disk_asks_before_it_is_overwritten() {
    let (mut h, probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), true)]);
    probe.answer_file(Err(error("changed-on-disk", None)));
    plain(&mut h, "file.save");
    h.get_by_label("The file was changed outside this window.");
    probe.clear();
    click(&mut h, Role::Button, "Overwrite");
    assert!(saves(&probe).is_empty(), "asked first");
    h.get_all_by_role_and_label(Role::Button, "Overwrite")
        .last()
        .expect("the question")
        .click();
    h.run_steps(12);
    assert_eq!(saves(&probe), [(DocId(1), true)]);
}

#[test]
fn a_file_changed_on_disk_can_be_saved_under_another_name() {
    let (mut h, probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), true)]);
    probe.answer_file(Err(error("changed-on-disk", None)));
    plain(&mut h, "file.save");
    probe.clear();
    answer_dialog(&h, Some("/jobs/mine.spork"));
    click(&mut h, Role::Button, "Save as…");
    assert_eq!(
        saves_as(&probe),
        [(DocId(1), "/jobs/mine.spork".to_owned())]
    );
    assert!(saves(&probe).is_empty(), "nothing is overwritten");
}

#[test]
fn a_file_changed_on_disk_stays_as_it_is_on_cancel() {
    let (mut h, probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), true)]);
    probe.answer_file(Err(error("changed-on-disk", None)));
    plain(&mut h, "file.save");
    probe.clear();
    click(&mut h, Role::Button, "Cancel");
    assert!(saves(&probe).is_empty());
    assert!(saves_as(&probe).is_empty());
    assert!(h.query_by_label_contains("changed outside").is_none());
}

#[test]
fn a_save_that_found_findings_about_presets_says_so() {
    let (mut h, probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), true)]);
    let issue = spork_model::Issue::new(
        spork_model::IssueCode::SourceProtected,
        spork_model::IssueLoc::Job,
    );
    probe.answer_file(Ok(Response::Saved {
        path: "/jobs/booklet.spork".into(),
        issues: vec![issue],
    }));
    plain(&mut h, "file.save");
    assert!(
        toast_texts(&h).iter().any(|t| t.contains("1 open issues")),
        "{:?}",
        toast_texts(&h)
    );
}

// --- close --------------------------------------------------------------------------------

#[test]
fn closing_a_job_without_changes_closes_it_at_once() {
    let (mut h, probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), false)]);
    probe.clear();
    with(&mut h, "file.close", json!({"doc": 1}));
    assert_eq!(closes(&probe), [(DocId(1), false)]);
}

#[test]
fn closing_a_job_with_changes_asks_first() {
    let (mut h, probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), true)]);
    probe.clear();
    with(&mut h, "file.close", json!({"doc": 1}));
    assert!(closes(&probe).is_empty(), "nothing yet");
    h.get_by_label_contains("\"Booklet\" has changes that are not saved");
    click(&mut h, Role::Button, "Cancel");
    assert!(closes(&probe).is_empty());
    assert!(saves(&probe).is_empty());
    assert!(
        h.query_by_label_contains("has changes that are not saved")
            .is_none()
    );
}

#[test]
fn closing_without_saving_throws_the_changes_away() {
    let (mut h, probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), true)]);
    probe.clear();
    with(&mut h, "file.close", json!({"doc": 1}));
    click(&mut h, Role::Button, "Don't save");
    assert!(saves(&probe).is_empty());
    assert_eq!(closes(&probe), [(DocId(1), true)]);
}

#[test]
fn closing_with_save_saves_first_and_then_closes() {
    let (mut h, probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), true)]);
    probe.clear();
    with(&mut h, "file.close", json!({"doc": 1}));
    click(&mut h, Role::Button, "Save");
    assert_eq!(saves(&probe), [(DocId(1), false)]);
    assert_eq!(
        closes(&probe),
        [(DocId(1), false)],
        "closed after the save, without throwing anything away"
    );
    let all: Vec<_> = probe
        .requests()
        .into_iter()
        .filter(|r| matches!(r, Request::Save { .. } | Request::Close { .. }))
        .collect();
    assert!(matches!(all[0], Request::Save { .. }), "{all:?}");
}

#[test]
fn a_failed_save_keeps_the_job_open() {
    let (mut h, probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), true)]);
    probe.answer_file(Err(error("io", None)));
    probe.clear();
    with(&mut h, "file.close", json!({"doc": 1}));
    click(&mut h, Role::Button, "Save");
    assert!(closes(&probe).is_empty(), "the changes are not lost");
    assert!(!toast_texts(&h).is_empty());
}

#[test]
fn closing_with_save_asks_for_a_name_when_the_job_has_none() {
    let (mut h, probe) = with_docs(&[named("Booklet", None, true)]);
    probe.clear();
    with(&mut h, "file.close", json!({"doc": 1}));
    answer_dialog(&h, Some("/jobs/booklet.spork"));
    click(&mut h, Role::Button, "Save");
    assert_eq!(
        saves_as(&probe),
        [(DocId(1), "/jobs/booklet.spork".to_owned())]
    );
    assert_eq!(closes(&probe).len(), 1);
}

#[test]
fn closing_with_save_stays_open_when_the_name_dialog_is_cancelled() {
    let (mut h, probe) = with_docs(&[named("Booklet", None, true)]);
    probe.clear();
    with(&mut h, "file.close", json!({"doc": 1}));
    answer_dialog(&h, None);
    click(&mut h, Role::Button, "Save");
    assert!(closes(&probe).is_empty());
    assert!(saves_as(&probe).is_empty());
}

// --- quit ---------------------------------------------------------------------------------

#[test]
fn quitting_with_nothing_unsaved_lets_the_jobs_go_and_leaves() {
    let (mut h, probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), false)]);
    assert!(!h.state().files.quit_confirmed);
    probe.clear();
    plain(&mut h, "file.quit");
    assert_eq!(closes(&probe), [(DocId(1), false)]);
    assert!(h.state().files.quit_confirmed, "the window may close");
}

#[test]
fn quitting_lists_every_job_with_changes_and_saves_the_ones_chosen() {
    let docs = [
        numbered(1, "Booklet", Some("/jobs/booklet.spork"), true),
        numbered(2, "Flyer", Some("/jobs/flyer.spork"), true),
        numbered(3, "Poster", Some("/jobs/poster.spork"), false),
    ];
    let (mut h, probe) = with_docs(&docs);
    probe.clear();
    plain(&mut h, "file.quit");
    h.get_by_label_contains("These jobs have changes");
    h.get_by_role_and_label(Role::CheckBox, "Booklet");
    h.get_by_role_and_label(Role::CheckBox, "Flyer");
    assert!(
        h.query_by_role_and_label(Role::CheckBox, "Poster")
            .is_none(),
        "only what has changes"
    );
    // The flyer is given up, the booklet is kept.
    h.get_by_role_and_label(Role::CheckBox, "Flyer").click();
    h.run_steps(3);
    click(&mut h, Role::Button, "Save");
    assert_eq!(saves(&probe), [(DocId(1), false)]);
    let mut closed = closes(&probe);
    closed.sort_by_key(|(doc, _)| doc.0);
    assert_eq!(
        closed,
        [(DocId(1), false), (DocId(2), true), (DocId(3), false)],
        "every job is let go before the program ends; only the one given up is discarded"
    );
    assert!(h.state().files.quit_confirmed);
}

#[test]
fn quitting_without_saving_closes_every_job_and_leaves() {
    let docs = [
        numbered(1, "Booklet", Some("/jobs/booklet.spork"), true),
        numbered(2, "Flyer", Some("/jobs/flyer.spork"), true),
    ];
    let (mut h, probe) = with_docs(&docs);
    probe.clear();
    plain(&mut h, "file.quit");
    click(&mut h, Role::Button, "Don't save");
    assert!(saves(&probe).is_empty());
    assert_eq!(closes(&probe).len(), 2);
    assert!(h.state().files.quit_confirmed);
}

#[test]
fn cancelling_the_question_at_quit_keeps_the_program() {
    let (mut h, probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), true)]);
    probe.clear();
    plain(&mut h, "file.quit");
    click(&mut h, Role::Button, "Cancel");
    assert!(closes(&probe).is_empty());
    assert!(!h.state().files.quit_confirmed);
}

#[test]
fn the_close_button_of_the_window_asks_when_something_is_unsaved() {
    let (mut h, probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), true)]);
    probe.clear();
    h.input_mut()
        .viewports
        .entry(ViewportId::ROOT)
        .or_default()
        .events
        .push(ViewportEvent::Close);
    h.run_steps(3);
    h.get_by_label_contains("has changes that are not saved");
    assert!(!h.state().files.quit_confirmed, "the window stays");
    assert!(closes(&probe).is_empty());
}

// --- export -------------------------------------------------------------------------------

#[test]
fn exporting_a_job_with_a_file_writes_next_to_it() {
    let (mut h, probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), false)]);
    probe.clear();
    with(&mut h, "file.export", json!({"doc": 1}));
    assert_eq!(
        exports(&probe),
        [TaskSpec::Export {
            doc: DocId(1),
            profile: None,
            dir: Some("/jobs".into()),
            on_conflict: None,
        }]
    );
    assert!(dialogs(&h).is_empty());
}

#[test]
fn exporting_a_job_without_a_file_asks_for_the_folder() {
    let (mut h, probe) = with_docs(&[named("Booklet", None, true)]);
    probe.clear();
    answer_dialog(&h, Some("/out/proofs"));
    with(&mut h, "file.export", json!({"doc": 1}));
    let asked = dialogs(&h);
    assert_eq!(asked[0].purpose, Purpose::Export(DocId(1)));
    assert_eq!(asked[0].kind, DialogKind::Folder);
    assert_eq!(
        exports(&probe),
        [TaskSpec::Export {
            doc: DocId(1),
            profile: None,
            dir: Some("/out/proofs".into()),
            on_conflict: None,
        }]
    );
}

#[test]
fn a_cancelled_folder_dialog_exports_nothing() {
    let (mut h, probe) = with_docs(&[named("Booklet", None, true)]);
    probe.clear();
    answer_dialog(&h, None);
    with(&mut h, "file.export", json!({"doc": 1}));
    assert!(exports(&probe).is_empty());
}

#[test]
fn errors_of_the_checks_stop_the_export() {
    let rec = recording("issues");
    let (mut h, probe) = rig_on_docs(
        rec,
        Lang::En,
        Settings::default(),
        &[named("Issues", Some("/jobs/issues.spork"), false)],
    );
    probe.clear();
    with(&mut h, "file.export", json!({"doc": 1}));
    h.run_steps(2);
    assert!(exports(&probe).is_empty(), "nothing is written");
    h.get_by_label_contains("Cannot export:");
    assert!(
        h.query_by_label("Export anyway").is_none(),
        "errors offer no way around them"
    );
}

#[test]
fn findings_switched_off_in_the_settings_do_not_stop_the_export() {
    // The session counts the findings the settings switch off and leaves them out; the export
    // goes ahead on the findings that remain.
    let mut rec = booklet_recording();
    let mut found = false;
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Issues { hidden, .. },
            ..
        }) = &mut exchange.result
        {
            *hidden = 1;
            found = true;
        }
    }
    assert!(found, "the recording answers with findings");
    let (mut h, probe) = rig_on_docs(
        rec,
        Lang::En,
        Settings::default(),
        &[named("Booklet", Some("/jobs/booklet.spork"), false)],
    );
    probe.clear();
    with(&mut h, "file.export", json!({"doc": 1}));
    assert_eq!(exports(&probe).len(), 1, "the export starts");
}

#[test]
fn the_texts_of_the_file_commands_exist_in_both_languages() {
    use crate::texts::Texts;
    for key in [
        "ui-file-dialog-open",
        "ui-file-dialog-save-as",
        "ui-file-dialog-export-folder",
        "ui-file-cancel",
        "ui-file-unsaved-title",
        "ui-file-unsaved-one",
        "ui-file-unsaved-many",
        "ui-file-unsaved-save",
        "ui-file-unsaved-discard",
        "ui-page-locked-tab",
        "ui-page-locked-by",
        "ui-page-locked-unknown",
        "ui-page-locked-ended",
        "ui-page-read-only",
        "ui-page-take-over",
        "ui-page-failed-tab",
        "ui-page-failed",
        "ui-page-retry",
        "ui-page-close",
        "ui-overwrite-title",
        "ui-overwrite-text",
        "ui-hint-on-disk",
        "ui-hint-read-only",
        "ui-file-take-over-title",
        "ui-file-take-over-warning",
        "ui-file-changed-title",
        "ui-file-changed-text",
        "ui-file-changed-save-as",
        "ui-file-changed-overwrite",
        "ui-file-migrated",
        "ui-file-save-issues",
        "ui-file-take-over-warning-unknown",
        "ui-file-open-issues",
        "ui-file-export-changed",
    ] {
        for lang in [Lang::En, Lang::De] {
            let text = Texts::new(lang).get(key);
            assert_ne!(text, key, "{key} is missing in {lang:?}");
            assert!(!text.is_empty());
        }
    }
}

fn ctrl() -> egui::Modifiers {
    egui::Modifiers {
        ctrl: true,
        command: true,
        ..egui::Modifiers::NONE
    }
}

fn saved(path: &str) -> Result<Response, RpcError> {
    Ok(Response::Saved {
        path: path.into(),
        issues: Vec::new(),
    })
}

#[test]
fn a_job_edited_while_the_others_are_saved_is_not_thrown_away() {
    let docs = [
        numbered(1, "Booklet", Some("/jobs/booklet.spork"), true),
        numbered(2, "Flyer", Some("/jobs/flyer.spork"), true),
    ];
    let (mut h, probe) = with_docs(&docs);
    // The session answers in the order of the requests: two saves, then the first close finds
    // changes that came in after its save.
    probe.answer_file(saved("/jobs/booklet.spork"));
    probe.answer_file(saved("/jobs/flyer.spork"));
    probe.answer_file(Err(error("unsaved", None)));
    plain(&mut h, "file.quit");
    probe.clear();
    click(&mut h, Role::Button, "Save");
    assert_eq!(
        closes(&probe),
        [(DocId(1), false)],
        "a saved job is closed without discarding, and the close that is refused stops the rest"
    );
    assert!(
        !h.state().files.quit_confirmed,
        "the program stays while a job has new changes"
    );
    h.get_by_label_contains("\"Booklet\" has changes that are not saved");
}

#[test]
fn a_refused_close_leaves_the_jobs_after_it_open() {
    let docs = [
        numbered(1, "Booklet", Some("/jobs/booklet.spork"), true),
        numbered(2, "Flyer", Some("/jobs/flyer.spork"), false),
        numbered(3, "Poster", Some("/jobs/poster.spork"), false),
    ];
    let (mut h, probe) = with_docs(&docs);
    probe.answer_file(saved("/jobs/booklet.spork"));
    probe.answer_file(Err(error("unsaved", None)));
    plain(&mut h, "file.quit");
    probe.clear();
    click(&mut h, Role::Button, "Save");
    assert_eq!(
        closes(&probe),
        [(DocId(1), false)],
        "no other job is closed before the question about this one is answered"
    );
    click(&mut h, Role::Button, "Cancel");
    assert_eq!(
        closes(&probe),
        [(DocId(1), false)],
        "cancelling leaves the others as they are"
    );
    assert!(!h.state().files.quit_confirmed);
}

#[test]
fn a_close_that_fails_keeps_the_other_jobs_and_the_program() {
    let docs = [
        numbered(1, "Booklet", Some("/jobs/booklet.spork"), false),
        numbered(2, "Flyer", Some("/jobs/flyer.spork"), false),
    ];
    let (mut h, probe) = with_docs(&docs);
    probe.answer_file(Err(error("io", None)));
    probe.clear();
    plain(&mut h, "file.quit");
    h.run_steps(12);
    assert_eq!(
        closes(&probe),
        [(DocId(1), false)],
        "the close that failed is the last one sent"
    );
    assert!(
        !h.state().files.quit_confirmed,
        "the program stays after a close failed"
    );
    assert!(!toast_texts(&h).is_empty(), "the failure is told");
}

#[test]
fn a_job_the_session_no_longer_has_does_not_keep_the_program() {
    let docs = [
        numbered(1, "Booklet", Some("/jobs/booklet.spork"), false),
        numbered(2, "Flyer", Some("/jobs/flyer.spork"), false),
    ];
    let (mut h, probe) = with_docs(&docs);
    probe.answer_file(Err(error("no-such-document", None)));
    probe.clear();
    plain(&mut h, "file.quit");
    h.run_steps(12);
    assert_eq!(closes(&probe), [(DocId(1), false), (DocId(2), false)]);
    assert!(
        h.state().files.quit_confirmed,
        "a job that is gone has nothing left to lose"
    );
}

#[test]
fn nothing_runs_behind_a_system_dialog() {
    let (mut h, probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), false)]);
    let new_jobs = |probe: &Probe| {
        probe
            .requests()
            .iter()
            .filter(|r| matches!(r, Request::New { .. }))
            .count()
    };
    h.state().files.script.hold();
    answer_dialog(&h, Some("/jobs/other.spork"));
    probe.clear();
    plain(&mut h, "file.open");
    assert_eq!(dialogs(&h).len(), 1, "the dialog is open");
    h.key_press_modifiers(ctrl(), egui::Key::N);
    h.run_steps(4);
    plain(&mut h, "file.new");
    plain(&mut h, "file.quit");
    assert_eq!(new_jobs(&probe), 0, "nothing runs while the dialog is open");
    assert!(closes(&probe).is_empty(), "the program does not leave");
    assert!(!h.state().files.quit_confirmed);
    h.state().files.script.release();
    h.run_steps(4);
    assert_eq!(
        opens(&probe),
        [("/jobs/other.spork".to_owned(), false, false)],
        "the answer of the dialog is taken in"
    );
    plain(&mut h, "file.new");
    assert_eq!(new_jobs(&probe), 1, "and the commands work again");
}

#[test]
fn what_the_window_asks_for_does_not_run_behind_a_question() {
    // The question is drawn after the rest of the window, and a click that was made before
    // the veil took the clicks has already put its work into the queue of the frame: none of
    // it may change a job or start work while the question is open.
    let (mut h, probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), true)]);
    plain(&mut h, "file.quit");
    assert!(h.state().files.asking(), "the question is open");
    probe.clear();
    let ctx = h.ctx.clone();
    let facts = h.state().facts(&ctx);
    let export = TaskSpec::Export {
        doc: DocId(1),
        profile: None,
        dir: None,
        on_conflict: None,
    };
    let behind = [
        Out::Request(Box::new(Request::Save {
            doc: DocId(1),
            force: false,
        })),
        Out::Task(Box::new(export.clone())),
        Out::Chain(vec![Request::Save {
            doc: DocId(1),
            force: false,
        }]),
        Out::NewDocument { files: Vec::new() },
    ];
    for item in behind {
        h.state_mut().apply(&ctx, item, &facts);
    }
    h.run_steps(3);
    assert!(
        probe.requests().is_empty(),
        "nothing is sent while the question is open: {:?}",
        probe.requests()
    );
    assert!(h.state().files.asking(), "the question is still open");
}

#[test]
fn the_export_asks_the_session_for_the_checks() {
    // The app has not taken the findings in (an edit was just made, or they are on their way):
    // the session knows them, and the export waits for its answer.
    let rec = recording("issues");
    let (mut h, probe) = rig_on_docs(
        rec,
        Lang::En,
        Settings::default(),
        &[named("Issues", Some("/jobs/issues.spork"), false)],
    );
    *h.state_mut().connection.state_mut().store(DocId(1)) = crate::session::SliceStore::new();
    probe.clear();
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::with("file.export", json!({"doc": 1})));
    assert!(
        exports(&probe).is_empty(),
        "no export starts on findings the app does not know"
    );
    h.run_steps(8);
    assert!(exports(&probe).is_empty(), "nothing is written");
    h.get_by_label_contains("Cannot export:");
}

#[test]
fn the_findings_of_a_file_that_was_opened_are_told() {
    let (mut h, probe) = rig(Lang::En, Settings::default(), false);
    let finding = spork_model::Issue::new(
        spork_model::IssueCode::SourceMissing,
        spork_model::IssueLoc::Job,
    );
    probe.answer_file(Ok(Response::Opened {
        doc: DocId(2),
        revision: 1,
        migrated_from: None,
        read_only: false,
        issues: vec![finding.clone(), finding],
        lock_holder: None,
        pack: None,
    }));
    with(
        &mut h,
        "file.open_recent",
        json!({"path": "/jobs/flawed.spork"}),
    );
    assert!(
        toast_texts(&h)
            .iter()
            .any(|t| t.contains("flawed.spork") && t.contains('2')),
        "{:?}",
        toast_texts(&h)
    );
}

#[test]
fn taking_over_a_job_of_an_unknown_user_is_asked_without_a_name() {
    let (mut h, probe) = rig(Lang::En, Settings::default(), false);
    probe.answer_file(Err(error("locked", None)));
    with(&mut h, "file.open_recent", json!({"path": "/jobs/x.spork"}));
    click(&mut h, Role::Button, "Take over the lock");
    h.get_by_label(
        "If someone is still working on the job, their changes are lost at the next save.",
    );
}

#[test]
fn the_program_leaves_once_every_job_is_closed() {
    let docs = [
        numbered(1, "Booklet", Some("/jobs/booklet.spork"), true),
        numbered(2, "Flyer", Some("/jobs/flyer.spork"), false),
    ];
    let (mut h, _probe) = with_docs(&docs);
    plain(&mut h, "file.quit");
    click(&mut h, Role::Button, "Save");
    assert!(h.state().files.quit_confirmed);
}

#[test]
fn several_jobs_opened_in_one_frame_are_all_remembered() {
    let (mut h, _probe) = rig(Lang::En, Settings::default(), false);
    let ctx = h.ctx.clone();
    for path in ["/jobs/a.spork", "/jobs/b.spork", "/jobs/c.spork"] {
        h.state_mut().run(
            &ctx,
            &Invocation::with("file.open_recent", json!({ "path": path })),
        );
    }
    h.run_steps(8);
    assert_eq!(
        recent(&h),
        ["/jobs/c.spork", "/jobs/b.spork", "/jobs/a.spork"],
        "none of them overwrites another"
    );
}

#[test]
fn nothing_runs_behind_a_question() {
    let (mut h, probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), true)]);
    let new_jobs = |probe: &Probe| {
        probe
            .requests()
            .iter()
            .filter(|r| matches!(r, Request::New { .. }))
            .count()
    };
    // Without a question the shortcut makes a new job.
    probe.clear();
    h.key_press_modifiers(ctrl(), egui::Key::N);
    h.run_steps(4);
    assert_eq!(new_jobs(&probe), 1, "the shortcut works");
    // With the question open it does not.
    with(&mut h, "file.close", json!({"doc": 1}));
    h.get_by_label_contains("has changes that are not saved");
    probe.clear();
    h.key_press_modifiers(ctrl(), egui::Key::N);
    h.run_steps(4);
    assert_eq!(new_jobs(&probe), 0, "the shortcut waits for the answer");
    plain(&mut h, "file.new");
    assert_eq!(new_jobs(&probe), 0, "so does a command");
}

#[test]
fn a_job_made_while_the_program_saves_and_quits_is_asked_about() {
    let (mut h, _probe) = with_docs(&[named("Booklet", None, true)]);
    answer_dialog(&h, Some("/jobs/booklet.spork"));
    plain(&mut h, "file.quit");
    h.get_by_role_and_label(Role::Button, "Save").click();
    // One frame: the job has no file, so the name dialog is asked for and the chain waits.
    h.step();
    assert_eq!(
        dialogs(&h).len(),
        1,
        "the job without a file asks for a name"
    );
    // A new job comes in meanwhile: it was not in the question.
    let made: spork_session::DocumentInfo =
        serde_json::from_value(numbered(2, "Flyer", None, true)).expect("a document");
    h.state_mut().connection.state_mut().documents.push(made);
    h.run_steps(8);
    assert!(
        !h.state().files.quit_confirmed,
        "the program stays while a job has changes nobody was asked about"
    );
    h.get_by_label_contains("\"Flyer\" has changes that are not saved");
}

#[test]
fn several_locked_jobs_get_a_tab_each() {
    let (mut h, probe) = rig(Lang::En, Settings::default(), false);
    probe.answer_file(Err(error("locked", None)));
    probe.answer_file(Err(error("locked", None)));
    let ctx = h.ctx.clone();
    for path in ["/jobs/a.spork", "/jobs/b.spork"] {
        h.state_mut().run(
            &ctx,
            &Invocation::with("file.open_recent", json!({ "path": path })),
        );
    }
    h.run_steps(8);
    h.get_by_role_and_label(Role::Tab, "a.spork – locked");
    h.get_by_role_and_label(Role::Tab, "b.spork – locked");
    probe.clear();
    click(&mut h, Role::Button, "Open read-only");
    assert_eq!(opens(&probe), [("/jobs/b.spork".to_owned(), true, false)]);
    h.get_by_role_and_label(Role::Tab, "a.spork – locked")
        .click();
    h.run_steps(6);
    click(&mut h, Role::Button, "Open read-only");
    assert_eq!(opens(&probe)[1], ("/jobs/a.spork".to_owned(), true, false));
}

#[test]
fn quitting_lets_the_session_say_whether_a_job_has_changes() {
    // The list of jobs says "no changes" because the news of an edit has not been taken in yet;
    // the session knows better and refuses to close the job.
    let (mut h, probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), false)]);
    probe.answer_file(Err(error("unsaved", None)));
    probe.clear();
    plain(&mut h, "file.quit");
    assert_eq!(closes(&probe), [(DocId(1), false)], "nothing is given up");
    assert!(!h.state().files.quit_confirmed, "the program stays");
    h.get_by_label_contains("\"Booklet\" has changes that are not saved");
}

#[test]
fn the_close_button_lets_the_session_say_whether_a_job_has_changes() {
    let (mut h, probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), false)]);
    probe.answer_file(Err(error("unsaved", None)));
    probe.clear();
    h.input_mut()
        .viewports
        .entry(ViewportId::ROOT)
        .or_default()
        .events
        .push(ViewportEvent::Close);
    h.run_steps(6);
    assert_eq!(closes(&probe), [(DocId(1), false)]);
    assert!(!h.state().files.quit_confirmed, "the window stays");
    h.get_by_label_contains("\"Booklet\" has changes that are not saved");
}

#[test]
fn a_refused_close_is_asked_about_even_when_the_list_is_behind() {
    // The list of jobs still says "no changes"; the session refuses the close all the same.
    let (mut h, probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), false)]);
    probe.answer_file(Err(error("unsaved", None)));
    probe.clear();
    with(&mut h, "file.close", json!({"doc": 1}));
    assert_eq!(closes(&probe), [(DocId(1), false)]);
    h.get_by_label_contains("\"Booklet\" has changes that are not saved");
}

#[test]
fn a_name_that_gets_its_extension_is_asked_about_again_when_that_file_exists() {
    let dir = tempfile::tempdir().expect("a folder");
    let taken = dir.path().join("booklet.spork");
    std::fs::write(&taken, b"another job").expect("a file");
    let chosen = dir.path().join("booklet");
    let (mut h, probe) = with_docs(&[named("Booklet", None, true)]);
    probe.clear();
    // The dialog approved "booklet", which is free; the file that would be written is not.
    answer_dialog(&h, Some(&chosen.to_string_lossy()));
    answer_dialog(&h, Some(&taken.to_string_lossy()));
    plain(&mut h, "file.save_as");
    let asked = dialogs(&h);
    assert_eq!(asked.len(), 2, "the dialog is asked again");
    assert_eq!(asked[1].name.as_deref(), Some("booklet.spork"));
    assert_eq!(asked[1].dir.as_deref(), Some(dir.path()));
    assert_eq!(
        saves_as(&probe),
        [(DocId(1), taken.to_string_lossy().into_owned())],
        "only what the second answer approved is written"
    );
}

#[test]
fn a_name_that_gets_its_extension_is_saved_when_no_such_file_exists() {
    let dir = tempfile::tempdir().expect("a folder");
    let chosen = dir.path().join("booklet");
    let (mut h, probe) = with_docs(&[named("Booklet", None, true)]);
    probe.clear();
    answer_dialog(&h, Some(&chosen.to_string_lossy()));
    plain(&mut h, "file.save_as");
    assert_eq!(dialogs(&h).len(), 1);
    assert_eq!(
        saves_as(&probe),
        [(
            DocId(1),
            dir.path()
                .join("booklet.spork")
                .to_string_lossy()
                .into_owned()
        )]
    );
}

#[test]
fn a_name_with_another_extension_gets_spork_added() {
    // The dialog does not hold every system to the filter: a typed `.txt` stays in the name, and
    // the job still ends in `.spork`, so that the open dialog offers it. `.SPORK` is left alone.
    for (typed, saved_as) in [
        ("/jobs/out/booklet.txt", "/jobs/out/booklet.txt.spork"),
        ("/jobs/out/Booklet v1.2", "/jobs/out/Booklet v1.2.spork"),
        ("/jobs/out/booklet.SPORK", "/jobs/out/booklet.SPORK"),
        ("/jobs/out/booklet.spork", "/jobs/out/booklet.spork"),
    ] {
        let (mut h, probe) = with_docs(&[named("Booklet", None, true)]);
        probe.clear();
        answer_dialog(&h, Some(typed));
        plain(&mut h, "file.save_as");
        assert_eq!(
            saves_as(&probe),
            [(DocId(1), saved_as.to_owned())],
            "{typed}"
        );
    }
}

#[test]
fn the_buttons_of_a_question_keep_the_focus_between_frames() {
    // The ids of the question are the same in every frame: the focus the keyboard moved stays.
    let (mut h, _probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), true)]);
    with(&mut h, "file.close", json!({"doc": 1}));
    h.get_by_label_contains("has changes that are not saved");
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    let moved = h.ctx.memory(egui::Memory::focused);
    assert!(moved.is_some(), "a button has the focus");
    h.run_steps(5);
    assert_eq!(
        h.ctx.memory(egui::Memory::focused),
        moved,
        "and keeps it in the frames that follow"
    );
}

fn checks_asked(probe: &Probe) -> usize {
    probe
        .requests()
        .iter()
        .filter(|r| {
            matches!(
                r,
                Request::GetSlice {
                    slice: Slice::Issues,
                    ..
                }
            )
        })
        .count()
}

#[test]
fn an_edit_made_while_the_checks_are_on_their_way_is_checked_again() {
    let (mut h, probe) = with_docs(&[named("Booklet", Some("/jobs/booklet.spork"), false)]);
    h.run_steps(4);
    probe.clear();
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::with("file.export", json!({"doc": 1})));
    // An edit of the job is announced before the answer is taken in: the findings that come are
    // of an older revision (the recording keeps answering with the old one).
    h.state_mut()
        .connection
        .state_mut()
        .store(DocId(1))
        .job_changed(999, &spork_session::Changes::default());
    h.run_steps(12);
    assert!(
        checks_asked(&probe) >= 2,
        "the findings are asked for again: {}",
        checks_asked(&probe)
    );
    assert_eq!(
        exports(&probe).len(),
        1,
        "the export starts on the findings of the second ask, once"
    );
}

fn read_only_job(name: &str, path: &str) -> Value {
    let mut job = numbered(1, name, Some(path), true);
    job["read_only"] = json!(true);
    job
}

#[test]
fn a_read_only_job_with_changes_is_saved_under_a_new_name_when_closed() {
    // A job of an older format opened read-only counts as changed (it was migrated), and the
    // session refuses to write it in place.
    let (mut h, probe) = with_docs(&[read_only_job("Old", "/jobs/old.spork")]);
    probe.clear();
    answer_dialog(&h, Some("/jobs/copy.spork"));
    with(&mut h, "file.close", json!({"doc": 1}));
    click(&mut h, Role::Button, "Save");
    assert!(saves(&probe).is_empty(), "no write in place");
    assert_eq!(
        saves_as(&probe),
        [(DocId(1), "/jobs/copy.spork".to_owned())]
    );
    assert_eq!(closes(&probe), [(DocId(1), false)]);
}

#[test]
fn many_pages_of_locked_jobs_go_under_more_and_the_shown_one_stays() {
    let (mut h, probe) = rig(Lang::En, Settings::default(), false);
    h.set_size(egui::Vec2::new(1024.0, 640.0));
    for n in 1..=12 {
        probe.answer_file(Err(error("locked", None)));
        let path = format!("/jobs/a-rather-long-locked-job-{n}.spork");
        with(&mut h, "file.open_recent", json!({ "path": path }));
        h.run_steps(4);
    }
    // The last one is shown and keeps its tab; the first went under "More".
    h.get_by_role_and_label(Role::Tab, "a-rather-long-locked-job-12.spork – locked");
    assert!(
        h.query_by_role_and_label(Role::Tab, "a-rather-long-locked-job-1.spork – locked")
            .is_none()
    );
    h.get_by_label("More").click();
    h.run_steps(3);
    h.get_by_label("a-rather-long-locked-job-1.spork – locked")
        .click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Tab, "a-rather-long-locked-job-1.spork – locked");
}
