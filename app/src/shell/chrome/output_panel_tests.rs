// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the panels "Ausgabe" and "Ausgabevorschau" in the shell
//! (`docs/specs/ui/panels-domain.md` 11.8, tests 1 to 10; test 11 is in `tests/end_to_end.rs`).

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use spork_i18n::Lang;
use spork_model::EntityPath;
use spork_session::{
    Command, DocId, Exchange, Label, Recording, Request, Response, Settings, Slice, SliceData,
    ViewChange,
};
use std::path::Path;

use super::settings_tests::{Probe, rig_on_docs};
use super::tests::{doc, recording};
use super::*;
use crate::panels::output::model::LABEL_APPLY;

/// `rec` with its job changed by `change`.
fn with_job(mut rec: Recording, change: impl FnOnce(&mut spork_model::Job)) -> Recording {
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Job { job },
            ..
        }) = &mut exchange.result
        {
            let mut changed = (**job).clone();
            change(&mut changed);
            **job = changed;
            return rec;
        }
    }
    panic!("a job slice");
}

/// The shell of `rec` in the workspace Ausgabe with the panel Ausgabe in front. The job has no
/// file, so the file list has no folder.
fn on(rec: Recording) -> (Harness<'static, Shell>, Probe) {
    on_doc(rec, false)
}

fn on_doc(rec: Recording, read_only: bool) -> (Harness<'static, Shell>, Probe) {
    on_docs(rec, &[doc(1, None, false, read_only)])
}

fn on_docs(rec: Recording, docs: &[Value]) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on_docs(rec, Lang::En, Settings::default(), docs);
    h.state_mut().active = Some(DocId(1));
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "output" })),
    );
    h.run_steps(6);
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": "output" })),
    );
    h.run_steps(16);
    probe.clear();
    (h, probe)
}

/// The values of the `set_property` commands sent for the job pointer `pointer`.
fn sent(probe: &Probe, pointer: &str) -> Vec<Value> {
    probe
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::Dispatch {
                command: Command::SetProperty { path, value },
                ..
            } if path.pointer == pointer && path.target == EntityPath::Job => Some(value),
            _ => None,
        })
        .collect()
}

fn has_label(h: &Harness<'static, Shell>, text: &str) -> bool {
    h.query_all_by_label(text).next().is_some()
}

fn label_contains(h: &Harness<'static, Shell>, part: &str) -> bool {
    h.query_all_by_label_contains(part).next().is_some()
}

#[test]
fn choosing_a_profile_applies_it_as_one_step() {
    let mut rec = recording("export");
    rec.exchanges.push(Exchange {
        request: Request::BeginTx {
            doc: DocId(1),
            label: Some(Label::new(LABEL_APPLY).arg("name", "PDF/X-4")),
            if_revision: Some(1),
        },
        result: Ok(Response::Done { revision: 2 }),
        events: Vec::new(),
    });
    let (mut h, probe) = on(rec);
    h.get_by_label("Preset").click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "PDF/X-4").click();
    h.run_steps(12);
    let begun = probe.requests().into_iter().any(|r| {
        matches!(&r, Request::BeginTx { label: Some(l), .. }
            if l.key == LABEL_APPLY)
    });
    assert!(begun, "{:?}", probe.requests());
    let output = sent(&probe, "/output");
    assert_eq!(output.len(), 1, "{:?}", probe.requests());
    assert_eq!(output[0]["profile"], "output.pdf-x4");
    assert_eq!(output[0]["standard"], "pdf_x4");
    assert_eq!(sent(&probe, "/exports"), [json!({})]);
}

#[test]
fn the_changed_marker_compares_with_the_profile_in_use() {
    let profile = |job: &mut spork_model::Job| {
        job.output = serde_json::from_value(json!({
            "profile": "output.pdf-x4",
            "standard": "pdf_x4",
            "file_name": "{job.name}.pdf",
            "split": "single",
            "marks_layer": false,
            "separate_variable_data": false,
        }))
        .expect("output");
    };
    let (mut h, _) = on(with_job(recording("export"), profile));
    h.run_steps(8);
    assert!(has_label(&h, "PDF/X-4"));
    assert!(!has_label(&h, "(changed)"));

    let changed = |job: &mut spork_model::Job| {
        profile(job);
        job.output.standard = spork_model::output::PdfStandard::Pdf17;
    };
    let (mut h, _) = on(with_job(recording("export"), changed));
    h.run_steps(8);
    assert!(has_label(&h, "(changed)"));
}

/// The fields of a definition of `schema/job.schema.json`.
fn schema_fields(definition: &str) -> Vec<String> {
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../schema/job.schema.json"),
    )
    .expect("the schema");
    let schema: Value = serde_json::from_str(&text).expect("JSON");
    let defs = schema
        .get("$defs")
        .or_else(|| schema.get("definitions"))
        .expect("definitions");
    defs[definition]["properties"]
        .as_object()
        .expect("properties")
        .keys()
        .cloned()
        .collect()
}

#[test]
fn every_output_field_of_the_schema_has_its_field_in_the_panel() {
    // A job with variable data and the separate output, so that every field shows.
    let rec = with_job(recording("vdp-tickets"), |job| {
        job.output.separate_variable_data = true;
        job.output.standard = spork_model::output::PdfStandard::PdfX4;
    });
    let (mut h, _) = on(rec);
    h.get_by_label("Advanced").click();
    h.run_steps(6);
    let texts = Texts::new(Lang::En);
    for field in schema_fields("OutputSettings") {
        // The profile reference is the head of the section, not a field.
        if field == "profile" {
            continue;
        }
        let key = format!("panel-output-{}", field.replace('_', "-"));
        let label = texts.get(&key);
        assert_ne!(label, key, "{field}: no text");
        assert!(label_contains(&h, &label), "{field}: no field {label:?}");
    }
    for field in schema_fields("ExportSettings") {
        // CIP3 PPF goes through "Datei › Daten exportieren" until PD12 (11.3, section 4).
        if field == "cip3" {
            continue;
        }
        let key = format!("panel-output-export-{}", field.replace('_', "-"));
        let label = texts.get(&key);
        assert_ne!(label, key, "{field}: no text");
        assert!(label_contains(&h, &label), "{field}: no switch {label:?}");
    }
}

#[test]
fn the_options_of_variable_data_show_only_with_a_layout_of_variable_data() {
    let (h, _) = on(recording("vdp-tickets"));
    assert!(label_contains(&h, "Background and variable data apart"));
    let (h, _) = on(recording("booklet-saddle-16"));
    assert!(label_contains(&h, "Output orientation"));
    assert!(!label_contains(&h, "Background and variable data apart"));
    assert!(!label_contains(&h, "Fixed marks in the variable file"));
}

#[test]
fn a_read_only_job_shows_the_fields_without_changing_them() {
    let (mut h, probe) = on_doc(recording("read-only"), true);
    let node = h
        .query_all_by_label_contains("Marks on their own layer")
        .find(|n| n.accesskit_node().is_disabled());
    assert!(node.is_some(), "the switch is not greyed");
    if let Some(node) = h
        .query_all_by_label_contains("Marks on their own layer")
        .last()
    {
        node.click();
    }
    h.run_steps(6);
    assert!(sent(&probe, "/output/marks_layer").is_empty());
    // The folder belongs to the app: a read-only job can still be exported into one.
    let choose = h.get_by_role_and_label(Role::Button, "Choose…");
    assert!(!choose.accesskit_node().is_disabled());
    // `file.export` stays available (11.8 Nr. 9): the tool bar and the panel both offer it.
    let buttons: Vec<bool> = h
        .query_all_by_role_and_label(Role::Button, "Export")
        .map(|b| b.accesskit_node().is_disabled())
        .collect();
    assert_eq!(buttons, [false, false], "both export buttons can be used");
}

#[test]
fn a_switched_field_writes_its_pointer() {
    let (mut h, probe) = on(recording("export"));
    h.query_all_by_label_contains("Write the BleedBox")
        .last()
        .expect("the switch")
        .click();
    h.run_steps(6);
    assert_eq!(sent(&probe, "/output/bleed_box"), [json!(false)]);
    h.query_all_by_label_contains("Job report")
        .last()
        .expect("the switch")
        .scroll_to_me();
    h.run_steps(4);
    h.query_all_by_label_contains("Job report")
        .last()
        .expect("the switch")
        .click();
    h.run_steps(6);
    assert_eq!(
        sent(&probe, "/exports/report"),
        [json!({ "file_name": "{job.name}-report.pdf" })]
    );
}

#[test]
fn the_file_list_names_the_files_and_shows_the_first_sheet_of_one() {
    let (mut h, probe) = on(recording("export"));
    let name = "Broschüre A5, 16 Seiten.pdf";
    assert!(has_label(&h, "1 file will be written:"));
    h.get_by_label(name).click_accesskit();
    h.run_steps(6);
    let shown: Vec<(u32, spork_geom::Side)> = probe
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::UpdateView {
                change: ViewChange::Show { sheet, side, .. },
                ..
            } => Some((sheet, side)),
            _ => None,
        })
        .collect();
    assert_eq!(shown, [(0, spork_geom::Side::Front)]);
}

#[test]
fn the_target_folder_is_kept_per_document_and_asks_for_its_list() {
    let (mut h, probe) = on(recording("export"));
    assert!(has_label(&h, "– (job not saved yet)"));
    h.state_mut()
        .view_states
        .set_output_dir(DocId(1), Some("/export/ausgabe".into()));
    h.run_steps(8);
    assert!(has_label(&h, "/export/ausgabe"));
    let asked = probe.requests().into_iter().any(|r| {
        matches!(&r, Request::GetSlice { slice: Slice::OutputFiles { dir: Some(d) }, .. }
            if d == "/export/ausgabe")
    });
    assert!(asked, "{:?}", probe.requests());
}

#[test]
fn the_output_preview_fixes_the_mode_of_the_canvas_and_gives_it_back() {
    let (mut h, _) = on(recording("export"));
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": "output_preview" })),
    );
    h.run_steps(8);
    let mode = |h: &mut Harness<'static, Shell>| {
        h.state()
            .canvases
            .get(&(None, DocId(1)))
            .map(|c| c.view.mode)
    };
    assert_eq!(mode(&mut h), Some(canvas::Mode::OutputPreview));
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "impose" })),
    );
    h.run_steps(8);
    assert_eq!(mode(&mut h), Some(canvas::Mode::Sheet));

    // A workspace without a canvas also gives the mode back, so no preview runs unseen.
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "output" })),
    );
    h.run_steps(8);
    assert_eq!(mode(&mut h), Some(canvas::Mode::OutputPreview));
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "pages" })),
    );
    h.run_steps(8);
    assert_eq!(mode(&mut h), Some(canvas::Mode::Sheet));
}

#[test]
fn saving_a_profile_stores_the_settings_and_names_it_in_the_job() {
    let mut rec = recording("export");
    let job = rec
        .exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice {
                data: SliceData::Job { job },
                ..
            }) => Some((**job).clone()),
            _ => None,
        })
        .expect("a job");
    let id = spork_model::AssetId::new("user.output.hausprofil").expect("id");
    let profile = crate::panels::output::model::profile_of(&job, id.clone(), "Hausprofil");
    rec.exchanges.push(Exchange {
        request: Request::SaveAsset {
            asset: Box::new(spork_model::Asset::OutputProfile(profile)),
            layer: spork_session::LibraryLayer::User,
        },
        result: Ok(Response::AssetSaved {
            path: "/library/user/output_profiles/user.output.hausprofil.json".into(),
        }),
        events: Vec::new(),
    });
    let (mut h, probe) = on(rec);
    h.get_by_label("Preset").click();
    h.run_steps(4);
    h.get_by_label("Save as preset …").click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::TextInput, "Name").click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, "Name")
        .type_text("Hausprofil");
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "Save").click();
    h.run_steps(12);
    let saved = probe
        .requests()
        .into_iter()
        .any(|r| matches!(r, Request::SaveAsset { .. }));
    assert!(saved, "{:?}", probe.requests());
    assert_eq!(
        sent(&probe, "/output/profile"),
        [json!("user.output.hausprofil")]
    );
}

// --- the export flow (11.4, tests 4 to 7) ---------------------------------------------------

/// The shell of `rec` on the panel Ausgabe, with `/export/ausgabe` as the target folder.
fn on_export(rec: Recording) -> (Harness<'static, Shell>, Probe) {
    export_on(on(rec))
}

fn export_on((mut h, probe): (Harness<'static, Shell>, Probe)) -> (Harness<'static, Shell>, Probe) {
    h.state_mut()
        .view_states
        .set_output_dir(DocId(1), Some("/export/ausgabe".into()));
    h.run_steps(4);
    probe.clear();
    (h, probe)
}

/// The exports `start_task` asked for.
fn started(probe: &Probe) -> Vec<TaskSpec> {
    probe
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::StartTask { task } if matches!(*task, TaskSpec::Export { .. }) => Some(*task),
            _ => None,
        })
        .collect()
}

fn export(h: &mut Harness<'static, Shell>) {
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, &Invocation::new("file.export"));
    h.run_steps(8);
}

/// `rec` with its findings replaced by `issues`.
fn with_issues(mut rec: Recording, issues: &[spork_model::Issue]) -> Recording {
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Issues { issues: found, .. },
            ..
        }) = &mut exchange.result
        {
            *found = issues.to_vec();
        }
    }
    rec
}

fn finding(severity: Severity) -> spork_model::Issue {
    let mut issue = spork_model::Issue::new(
        spork_model::IssueCode::SourceMissing,
        spork_model::IssueLoc::Job,
    );
    issue.severity = severity;
    issue
}

#[test]
fn export_blocked_by_errors() {
    let rec = with_issues(recording("export"), &vec![finding(Severity::Error); 7]);
    let (mut h, probe) = on_export(rec);
    export(&mut h);
    h.get_by_label("Cannot export: 7 errors");
    assert_eq!(
        h.query_all_by_label("Go to").count(),
        export::LISTED,
        "the first five findings, each with its place"
    );
    h.get_by_label("and 2 more");
    assert!(
        h.query_by_label("Export anyway").is_none(),
        "no way around errors"
    );
    h.get_by_role_and_label(Role::Button, "Show all checks");
    assert!(started(&probe).is_empty(), "nothing is written");
}

#[test]
fn export_with_warnings() {
    let rec = with_issues(recording("export"), &[finding(Severity::Warning)]);
    let (mut h, probe) = on_export(rec);
    export(&mut h);
    h.get_by_label("The checks name 1 warnings.");
    assert!(started(&probe).is_empty(), "the warnings ask first");
    h.get_by_role_and_label(Role::Button, "Export anyway")
        .click();
    h.run_steps(8);
    assert_eq!(started(&probe).len(), 1, "{:?}", probe.requests());
    assert!(
        h.query_by_label("Export anyway").is_none(),
        "the popover is gone"
    );
}

#[test]
fn warnings_do_not_ask_when_the_check_before_the_export_is_off() {
    let rec = with_issues(recording("export"), &[finding(Severity::Warning)]);
    let (mut h, probe) = on_export(rec);
    h.state_mut()
        .connection
        .state_mut()
        .settings
        .check_before_export = false;
    export(&mut h);
    assert!(h.query_by_label("Export anyway").is_none());
    assert_eq!(started(&probe).len(), 1);
}

#[test]
fn export_flow() {
    let (mut h, probe) = on_export(recording("export"));
    export(&mut h);
    assert_eq!(
        started(&probe),
        [TaskSpec::Export {
            doc: DocId(1),
            profile: None,
            dir: Some("/export/ausgabe".into()),
            on_conflict: None,
        }],
        "the job's own settings go to the target folder"
    );
    h.run_steps(8);
    assert!(
        label_contains(&h, "Last export: revision 1, "),
        "the line names the revision of the export"
    );
    assert!(label_contains(&h, ", 1 files"));
    let toast = h
        .state()
        .toasts()
        .items()
        .iter()
        .find(|t| t.text == "1 files written")
        .cloned()
        .expect("the toast names the number of files");
    assert_eq!(toast.action.map(|a| a.label), Some("Show in folder".into()));
    assert_eq!(toast.second.map(|a| a.label), Some("Open".into()));
    assert_eq!(
        h.state().exports.announced.get(&DocId(1)),
        Some(&2),
        "the start and the end, once each"
    );
    h.run_steps(8);
    assert_eq!(h.state().exports.announced.get(&DocId(1)), Some(&2));
    // Only this toast tells the end, not the general one of the tasks as well.
    assert!(
        !h.state()
            .toasts()
            .items()
            .iter()
            .any(|t| t.text.starts_with("Export: "))
    );
}

#[test]
fn the_line_says_when_the_job_changed_after_the_export() {
    let (mut h, _probe) = on_export(recording("export"));
    h.state_mut().exports.lines.insert(
        DocId(1),
        crate::panels::output::model::ExportLine::Done {
            revision: 0,
            time: "14:05".into(),
            files: 12,
        },
    );
    h.run_steps(4);
    h.get_by_label("Last export: revision 0, 14:05, 12 files");
    h.get_by_label("· job changed since");
}

#[test]
fn cancel_export() {
    let (mut h, probe) = on_export(recording("export"));
    let spec = TaskSpec::Export {
        doc: DocId(1),
        profile: None,
        dir: Some("/export/ausgabe".into()),
        on_conflict: None,
    };
    h.state_mut()
        .connection
        .state_mut()
        .tasks
        .started(TaskId(40), spec);
    h.state_mut().export_started(DocId(1), TaskId(40), 1);
    h.run_steps(4);
    h.get_by_label("Exporting revision 1 …");
    h.get_by_role_and_label(Role::Button, "Cancel")
        .click_accesskit();
    h.run_steps(4);
    assert!(
        probe.requests().iter().any(|r| matches!(
            r,
            Request::CancelTask { task } if *task == TaskId(40)
        )),
        "{:?}",
        probe.requests()
    );
    h.state_mut()
        .connection
        .state_mut()
        .tasks
        .finished(TaskId(40), spork_session::TaskOutcome::Cancelled);
    h.run_steps(4);
    assert!(
        h.state()
            .toasts()
            .items()
            .iter()
            .any(|t| t.text == "Export cancelled")
    );
    assert!(!h.state().exports.lines.contains_key(&DocId(1)));
}

#[test]
fn files_that_exist_are_asked_about_and_numbered() {
    let mut rec = with_job(recording("export"), |job| {
        job.output.on_conflict = spork_model::output::FileConflict::Ask;
    });
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::OutputFiles { files },
            ..
        }) = &mut exchange.result
        {
            for file in files {
                file.exists = true;
            }
        }
    }
    let (mut h, probe) = on_export(rec);
    export(&mut h);
    // The job is read fresh for the decision, not taken from a slice that may be gone.
    assert!(
        probe.requests().iter().any(|r| matches!(
            r,
            Request::GetSlice {
                slice: Slice::Job,
                ..
            }
        )),
        "{:?}",
        probe.requests()
    );
    h.get_by_label("Files exist already");
    assert!(
        !label_contains(&h, "Data exports (JDF/XJDF"),
        "without data exports there is nothing more to say"
    );
    assert!(started(&probe).is_empty(), "the question comes first");
    h.get_by_role_and_label(Role::Button, "Number").click();
    h.run_steps(8);
    assert_eq!(
        started(&probe),
        [TaskSpec::Export {
            doc: DocId(1),
            profile: None,
            dir: Some("/export/ausgabe".into()),
            on_conflict: Some(spork_model::output::FileConflict::Number),
        }]
    );
}

#[test]
fn asking_without_files_that_exist_writes_as_numbering_would() {
    let rec = with_job(recording("export"), |job| {
        job.output.on_conflict = spork_model::output::FileConflict::Ask;
    });
    let (mut h, probe) = on_export(rec);
    export(&mut h);
    assert!(h.query_by_label("Files exist already").is_none());
    assert_eq!(
        started(&probe),
        [TaskSpec::Export {
            doc: DocId(1),
            profile: None,
            dir: Some("/export/ausgabe".into()),
            on_conflict: Some(spork_model::output::FileConflict::Number),
        }]
    );
}

#[test]
fn a_failed_export_is_a_toast_and_a_line_with_details() {
    let (mut h, _probe) = on_export(recording("export"));
    let spec = TaskSpec::Export {
        doc: DocId(1),
        profile: None,
        dir: Some("/export/ausgabe".into()),
        on_conflict: None,
    };
    let tasks = &mut h.state_mut().connection.state_mut().tasks;
    tasks.started(TaskId(41), spec);
    h.state_mut().export_started(DocId(1), TaskId(41), 1);
    h.run_steps(2);
    h.state_mut().connection.state_mut().tasks.finished(
        TaskId(41),
        spork_session::TaskOutcome::Failed {
            error: spork_session::RpcError {
                code: "io".into(),
                message: "disk full".into(),
                holder: None,
                missing: None,
            },
        },
    );
    h.run_steps(4);
    let errors: Vec<String> = h
        .state()
        .toasts()
        .items()
        .iter()
        .filter(|t| t.kind == Kind::Error)
        .map(|t| t.text.clone())
        .collect();
    assert_eq!(errors.len(), 1, "one toast, {errors:?}");
    h.get_by_label("Export failed");
    // The line of the panel has its details; the toast has its own.
    h.get_by_role_and_label(Role::DisclosureTriangle, "Details");
    assert_eq!(h.state().exports.announced.get(&DocId(1)), Some(&2));
}

#[test]
fn an_export_on_its_way_does_not_start_twice() {
    let (mut h, probe) = on_export(recording("export"));
    h.state_mut()
        .start_export(DocId(1), "/export/ausgabe".into(), None);
    h.state_mut()
        .start_export(DocId(1), "/export/ausgabe".into(), None);
    h.run_steps(8);
    assert_eq!(started(&probe).len(), 1, "{:?}", probe.requests());
    assert!(
        h.state().exports.starting.is_empty(),
        "the start was accepted"
    );
}

#[test]
fn a_job_changed_while_the_warnings_are_open_is_checked_again() {
    let rec = with_issues(recording("export"), &[finding(Severity::Warning)]);
    let (mut h, probe) = on_export(rec);
    export(&mut h);
    h.get_by_label("The checks name 1 warnings.");
    // The findings were shown for an older revision than the app knows now.
    if let Some(popover) = h.state_mut().exports.popover.as_mut() {
        assert!(popover.revision > 0, "the popover keeps its revision");
        popover.revision = 0;
    }
    probe.clear();
    h.get_by_role_and_label(Role::Button, "Export anyway")
        .click();
    h.run_steps(8);
    assert!(
        probe.requests().iter().any(|r| matches!(
            r,
            Request::GetSlice {
                slice: Slice::Issues,
                ..
            }
        )),
        "the checks run again: {:?}",
        probe.requests()
    );
    assert!(started(&probe).is_empty(), "nothing is written unchecked");
    h.get_by_label("The checks name 1 warnings.");
}

#[test]
fn the_conflict_question_says_that_it_counts_for_the_data_exports_too() {
    let mut rec = with_job(recording("export"), |job| {
        job.output.on_conflict = spork_model::output::FileConflict::Ask;
        job.exports.report = Some(spork_model::output::FileExport {
            file_name: spork_expr::Template::parse("{job.name}-report.pdf").unwrap(),
        });
    });
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::OutputFiles { files },
            ..
        }) = &mut exchange.result
        {
            for file in files {
                file.exists = true;
            }
        }
    }
    let (mut h, _probe) = on_export(rec);
    export(&mut h);
    h.get_by_label("Files exist already");
    assert!(label_contains(
        &h,
        "Data exports (JDF/XJDF, CIP3, cut data, report)"
    ));
}

#[test]
fn all_checks_shows_the_document_whose_export_was_refused() {
    let rec = with_issues(recording("export"), &[finding(Severity::Error)]);
    let docs = [doc(1, None, false, false), doc(2, None, false, false)];
    let (mut h, _probe) = export_on(on_docs(rec, &docs));
    export(&mut h);
    h.get_by_label("Cannot export: 1 errors");
    // Another tab came to the front while the popover was open.
    h.state_mut().active = Some(DocId(2));
    h.run_steps(2);
    assert_eq!(h.state().active, Some(DocId(2)));
    h.get_by_role_and_label(Role::Button, "Show all checks")
        .click_accesskit();
    h.run_steps(4);
    assert_eq!(h.state().active, Some(DocId(1)));
}

#[test]
fn go_to_shows_the_document_whose_export_was_refused() {
    let rec = with_issues(recording("export"), &[finding(Severity::Error)]);
    let docs = [doc(1, None, false, false), doc(2, None, false, false)];
    let (mut h, _probe) = export_on(on_docs(rec, &docs));
    export(&mut h);
    h.get_by_label("Cannot export: 1 errors");
    h.state_mut().active = Some(DocId(2));
    h.run_steps(2);
    h.get_by_label("Go to").click_accesskit();
    h.run_steps(4);
    assert_eq!(h.state().active, Some(DocId(1)));
}
