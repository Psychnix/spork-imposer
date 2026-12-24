// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the panels "Ausgabe" and "Ausgabevorschau" in the shell
//! (`docs/specs/ui/panels-domain.md` 11.6, tests 1–3 and 8–10).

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
    let docs = [doc(1, None, false, read_only)];
    let (mut h, probe) = rig_on_docs(rec, Lang::En, Settings::default(), &docs);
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
    h.get_by_role_and_label(egui::accesskit::Role::Button, "PDF/X-4")
        .click();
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
    let choose = h.get_by_role_and_label(egui::accesskit::Role::Button, "Choose…");
    assert!(!choose.accesskit_node().is_disabled());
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
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Name")
        .click();
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Name")
        .type_text("Hausprofil");
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Save")
        .click();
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
