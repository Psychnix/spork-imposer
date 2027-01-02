// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the template gallery and of the page "Vorlage speichern" in the shell
//! (`docs/specs/ui/panels-core.md` 7.4, 7.5 and the acceptance tests 5 and 6 of 7.8): the form
//! from `list_templates`, the new job and the application with its values, a field of the
//! inspector shared as a parameter and saved with the template.

use std::collections::BTreeMap;

use egui::{Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT, Queryable};
use serde_json::json;
use spork_model::library::ParamKind;
use spork_model::{AssetId, EntityPath, PropertyPath};
use spork_session::{DocId, Recording, Request, Response, Slice, SliceData, TaskSpec};

use super::settings_tests::{Probe, rig_in_workspace_on_docs, rig_on};
use super::tests::{doc, recording, recording_with_layout, recording_with_layouts};
use super::*;
use crate::panels::registry::PanelId;

/// The shell of the recording `library` on the workspace "Impose" with the template gallery in
/// front, through `command`.
fn gallery(command: &str) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_in_workspace_on_docs(
        recording_with_layout("library"),
        "impose",
        &[PanelId::Inspector],
        &[doc(1, Some("/jobs/booklet.spork"), false, false)],
    );
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, &Invocation::new(command));
    h.run_steps(12);
    (h, probe)
}

/// Clicks the button `name`, scrolled into view first (the panel is short).
fn button(h: &mut Harness<'static, Shell>, name: &str) {
    h.get_all_by_role_and_label(Role::Button, name)
        .last()
        .expect("the button")
        .scroll_to_me();
    h.run_steps(4);
    h.get_all_by_role_and_label(Role::Button, name)
        .last()
        .expect("the button")
        .click();
    h.run_steps(8);
}

/// Replaces the text of the field `label`.
fn type_into(h: &mut Harness<'static, Shell>, label: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, label).focus();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.key_press(Key::Backspace);
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, label)
        .type_text(text);
    h.run_steps(4);
}

fn started(probe: &Probe) -> Vec<TaskSpec> {
    probe
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::StartTask { task } => Some(*task),
            _ => None,
        })
        .collect()
}

/// Acceptance test 5: the form comes from `list_templates`; "Auftrag anlegen" starts
/// `new_from_template` with the values of the form.
#[test]
fn the_gallery_makes_a_new_job_with_the_values_of_its_form() {
    let (mut h, probe) = gallery("file.new_from_template");
    assert!(
        probe
            .requests()
            .iter()
            .any(|r| matches!(r, Request::ListTemplates)),
        "the templates were not asked for"
    );
    // The tab Vorlagen is the chosen one.
    let tab = h.get_by_role_and_label(Role::Tab, "Templates");
    assert_eq!(tab.accesskit_node().is_selected(), Some(true));
    button(&mut h, "Perfect-bound book");
    // The form has the parameters of the template with their defaults.
    for label in ["Endformat", "Druckbogen", "Beschnitt", "Markensatz"] {
        assert!(h.query_by_label(label).is_some(), "no field {label:?}");
    }
    type_into(&mut h, "Beschnitt", "5mm");
    probe.clear();
    button(&mut h, "Create job");
    let sent = started(&probe);
    let [
        TaskSpec::NewFromTemplate {
            template,
            params,
            files,
        },
    ] = sent.as_slice()
    else {
        panic!("one new_from_template expected: {sent:?}");
    };
    assert_eq!(template.as_str(), "template.book-perfect");
    assert!(files.is_empty());
    let expected: BTreeMap<String, String> = [
        ("bleed", "5mm".to_owned()),
        ("finished", json!({"w": "148mm", "h": "210mm"}).to_string()),
        ("marks", "markset.offset".to_owned()),
        ("sheet", json!({"w": "640mm", "h": "900mm"}).to_string()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
    let read: BTreeMap<String, serde_json::Value> = params
        .iter()
        .map(|(k, v)| {
            let value = serde_json::from_str(v).unwrap_or_else(|_| json!(v));
            (k.clone(), value)
        })
        .collect();
    let wanted: BTreeMap<String, serde_json::Value> = expected
        .iter()
        .map(|(k, v)| {
            let value = serde_json::from_str(v).unwrap_or_else(|_| json!(v));
            (k.clone(), value)
        })
        .collect();
    assert_eq!(read, wanted);
}

/// A value out of its limits is not sent; the form says why.
#[test]
fn a_value_out_of_its_limits_stays_at_the_form() {
    let (mut h, probe) = gallery("file.new_from_template");
    button(&mut h, "Perfect-bound book");
    type_into(&mut h, "Beschnitt", "12mm");
    probe.clear();
    button(&mut h, "Create job");
    assert!(started(&probe).is_empty());
    assert!(
        h.query_by_label("Beschnitt: at most 10mm.").is_some(),
        "the reason is not shown"
    );
}

/// "Anwenden" asks the session for the job (`instantiate_template`) for the active document;
/// a refusal of the session stays at the form.
#[test]
fn the_gallery_applies_a_template_to_the_active_job() {
    let (mut h, probe) = gallery("job.apply_template");
    button(&mut h, "Perfect-bound book");
    probe.clear();
    button(&mut h, "Apply to this job");
    let sent: Vec<Request> = probe
        .requests()
        .into_iter()
        .filter(|r| matches!(r, Request::InstantiateTemplate { .. }))
        .collect();
    let [Request::InstantiateTemplate { doc, template, .. }] = sent.as_slice() else {
        panic!("one instantiate_template expected: {sent:?}");
    };
    assert_eq!(*doc, DocId(1));
    assert_eq!(template, &AssetId::new("template.book-perfect").unwrap());
}

/// The revision of the document the recorded `instantiate_template` answers with.
const MADE_AT: u64 = 7;

/// The shell of the recording `library` after "Apply to this job" with "Perfect-bound book", a
/// parameter shared on the old job beforehand; the session refuses the `begin_tx` unless
/// `accepted`. Also the job the session made.
fn applying(accepted: bool) -> (Harness<'static, Shell>, Probe, Box<spork_model::Job>) {
    let mut rec = recording_with_layout("library");
    let job = rec
        .exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice {
                data: SliceData::Job { job },
                ..
            }) if matches!(
                e.request,
                Request::GetSlice {
                    slice: Slice::Job,
                    ..
                }
            ) =>
            {
                Some(job.clone())
            }
            _ => None,
        })
        .expect("the job");
    let mut params = BTreeMap::new();
    for (name, value) in [
        ("bleed", "3mm".to_owned()),
        ("finished", json!({"w": "148mm", "h": "210mm"}).to_string()),
        ("marks", "markset.offset".to_owned()),
        ("sheet", json!({"w": "640mm", "h": "900mm"}).to_string()),
    ] {
        params.insert(name.to_owned(), value);
    }
    let exchange = |request: Request, result| spork_session::Exchange {
        request,
        result,
        events: Vec::new(),
    };
    rec.exchanges.push(exchange(
        Request::InstantiateTemplate {
            doc: DocId(1),
            template: AssetId::new("template.book-perfect").unwrap(),
            params,
        },
        Ok(Response::Job {
            job: job.clone(),
            revision: MADE_AT,
        }),
    ));
    let (mut h, probe) = rig_in_workspace_on_docs(
        rec,
        "impose",
        &[PanelId::Inspector],
        &[doc(1, Some("/jobs/booklet.spork"), false, false)],
    );
    // A parameter shared on the old job names an object that the new job does not have.
    let shared = spork_model::library::TemplateParameter {
        name: "spine".into(),
        label: "Spine gutter".into(),
        kind: ParamKind::Length,
        default: json!("5mm"),
        min: None,
        max: None,
        choices: Vec::new(),
        bindings: vec![PropertyPath {
            target: EntityPath::Job,
            pointer: "/bleed".into(),
        }],
    };
    h.state_mut()
        .view_states
        .set_parameters(DocId(1), vec![shared]);
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::new("job.apply_template"));
    h.run_steps(12);
    button(&mut h, "Perfect-bound book");
    probe.clear();
    if !accepted {
        probe.refuse_begin_tx();
    }
    button(&mut h, "Apply to this job");
    h.run_steps(8);
    (h, probe, job)
}

fn transaction(probe: &Probe) -> Vec<Request> {
    probe
        .requests()
        .into_iter()
        .filter(|r| {
            matches!(
                r,
                Request::BeginTx { .. }
                    | Request::Dispatch { .. }
                    | Request::CommitTx { .. }
                    | Request::CancelTx { .. }
            )
        })
        .collect()
}

/// The job the session gives back replaces the job in one step of the history, guarded by the
/// revision it was made from.
#[test]
fn an_applied_template_replaces_the_job_in_one_transaction() {
    let (h, probe, job) = applying(true);
    assert!(
        h.state().view_states.parameters(Some(DocId(1))).is_empty(),
        "the shared parameters of the replaced job are kept"
    );
    let sent = transaction(&probe);
    let [
        Request::BeginTx {
            label, if_revision, ..
        },
        Request::Dispatch {
            command: spork_session::Command::ReplaceJob { job: replaced },
            ..
        },
        Request::CommitTx { .. },
    ] = sent.as_slice()
    else {
        panic!("begin, replace_job, commit expected: {sent:?}");
    };
    assert_eq!(
        label.as_ref().map(|l| l.key.as_str()),
        Some("history-apply-template")
    );
    assert_eq!(*if_revision, Some(MADE_AT), "not guarded by the revision");
    assert_eq!(replaced, &job);
    assert!(
        h.query_by_label("Template applied.").is_some(),
        "the form does not say so"
    );
}

/// When the session refuses the transaction (the document changed, or another one is open), the
/// job stays, the shared parameters stay and the form shows the refusal.
#[test]
fn a_refused_replacement_keeps_the_job_and_its_parameters() {
    let (h, probe, _) = applying(false);
    let sent = transaction(&probe);
    assert!(
        matches!(sent.as_slice(), [Request::BeginTx { .. }]),
        "nothing may follow a refused begin_tx: {sent:?}"
    );
    assert_eq!(
        h.state().view_states.parameters(Some(DocId(1))).len(),
        1,
        "the shared parameters are forgotten"
    );
    assert!(
        h.query_by_label("Template applied.").is_none(),
        "the form reports success"
    );
}

/// The shell of `rec` on the workspace "Impose" with the inspector on the layout tab.
fn on_the_layout_tab(rec: Recording) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "impose" })),
    );
    h.run_steps(6);
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": "inspector" })),
    );
    h.run_steps(10);
    h.set_size(egui::vec2(2400.0, 2400.0));
    h.run_steps(4);
    h.get_by_role_and_label(Role::Tab, "Layout").click();
    h.run_steps(6);
    (h, probe)
}

/// Acceptance test 6: "Freigeben" on the field Bundsteg and "Speichern" send `save_template`
/// with the parameter `spine`, kind `length`, bound to `/generator/cell/spine` of the layout.
#[test]
fn a_shared_spine_gutter_is_saved_with_the_template() {
    let rec = recording_with_layouts("sig-creep");
    let layout = rec
        .exchanges
        .iter()
        .find_map(|e| match &e.request {
            Request::GetSlice {
                slice: Slice::Layout { id },
                ..
            } => Some(*id),
            _ => None,
        })
        .expect("a layout");
    let (mut h, probe) = on_the_layout_tab(rec);
    // The label of the row opens its menu (a label is named by its value).
    h.get(By::new().role(Role::Label).value("Spine gutter"))
        .click_secondary();
    h.run_steps(6);
    button(&mut h, "Share");
    h.run_steps(4);
    // The field carries the badge of its parameter.
    assert!(
        h.query(By::new().role(Role::Label).value("spine"))
            .is_some(),
        "the badge of the parameter is missing"
    );
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::new("file.save_as_template"));
    h.run_steps(12);
    assert!(
        h.query_by_label("Save template").is_some(),
        "the page is not shown"
    );
    probe.clear();
    button(&mut h, "Save");
    let sent: Vec<Request> = probe
        .requests()
        .into_iter()
        .filter(|r| matches!(r, Request::SaveTemplate { .. }))
        .collect();
    let [
        Request::SaveTemplate {
            doc,
            id,
            parameters,
            layer,
            ..
        },
    ] = sent.as_slice()
    else {
        panic!("one save_template expected: {sent:?}");
    };
    assert_eq!(*doc, DocId(1));
    assert!(id.as_str().starts_with("template."), "{id}");
    assert_eq!(*layer, spork_session::LibraryLayer::User);
    let [spine] = parameters.as_slice() else {
        panic!("one parameter expected: {parameters:?}");
    };
    assert_eq!(spine.name, "spine");
    assert_eq!(spine.label, "Spine gutter");
    assert_eq!(spine.kind, ParamKind::Length);
    assert_eq!(
        spine.bindings,
        [PropertyPath {
            target: EntityPath::Layout { id: layout },
            pointer: "/generator/cell/spine".to_owned(),
        }]
    );
}

/// The gallery is a tab of the library: it can be reached without a command as well.
#[test]
fn the_tab_vorlagen_shows_the_cards_of_the_library() {
    let (mut h, _probe) = rig_in_workspace_on_docs(
        recording("library"),
        "impose",
        &[PanelId::Inspector],
        &[doc(1, Some("/jobs/booklet.spork"), false, false)],
    );
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": "library" })),
    );
    h.run_steps(10);
    h.get_by_role_and_label(Role::Tab, "Templates").click();
    h.run_steps(10);
    for name in ["Perfect-bound book", "Folded flyer", "Step & repeat n-up"] {
        assert!(
            h.query_by_role_and_label(Role::Button, name).is_some(),
            "no card {name:?}"
        );
    }
    assert!(h.query_all_by_label("4 parameters").next().is_some());
}
