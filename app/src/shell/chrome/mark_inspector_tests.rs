// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the inspector context Mark (`docs/specs/ui/panels-domain.md` 2.3.2 to 2.3.4 and the
//! writing rules of 2.4.2): the patch of a mark of the library, the switch of the anchor that
//! takes the old keys out, the write into a mark of the layout, the variables a template offers
//! and an expression that is not valid.

use egui::{Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use spork_i18n::Lang;
use spork_model::{EntityPath, MarkId, PropertyPath};
use spork_session::{
    Command, DocId, Exchange, Recording, Request, Response, SelectionItem, ViewState,
};

use super::settings_tests::{Probe, rig_on_set};
use super::tests::recording_with_layout;
use super::*;

/// The mark of the library `mark.center` in `marks-custom`: no patch, anchor `printable_area`.
const CENTER: u128 = 704;
/// The text mark of the layout in `marks-custom`, anchor `printable_area`.
const LINE: u128 = 700;
/// The text mark of the layout in `vdp-tickets`, anchor `slot`.
const ADDRESS: u128 = 701;

fn mark(n: u128) -> MarkId {
    MarkId(uuid::Uuid::from_u128(n))
}

/// `rec` answers `get_asset` for the mark `id` of the library from its file.
fn with_library_mark(mut rec: Recording, id: &str) -> Recording {
    let file: Value = serde_json::from_str(
        &std::fs::read_to_string(format!(
            "{}/../resources/library/marks/{id}.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .expect("the mark of the library"),
    )
    .expect("json");
    let def: spork_model::marks::MarkDef =
        serde_json::from_value(file["mark_def"].clone()).expect("a mark");
    rec.exchanges.push(Exchange {
        request: Request::GetAsset {
            reference: crate::panels::marks::model::StateAssets::mark_ref(&def.id),
        },
        result: Ok(Response::Asset {
            asset: Box::new(spork_model::Asset::MarkDef(Box::new(def))),
            layer: spork_session::LibraryLayer::Builtin,
        }),
        events: Vec::new(),
    });
    rec
}

/// The shell on the workspace "Impose" with the inspector in front and the mark `n` selected.
fn on_mark(rec: Recording, n: u128) -> (Harness<'static, Shell>, Probe) {
    on_marks(rec, &[n])
}

/// The same with the marks `ns` selected together.
fn on_marks(rec: Recording, ns: &[u128]) -> (Harness<'static, Shell>, Probe) {
    on_marks_held(rec, ns, false)
}

/// The same; with `hold` the session keeps the marks of the library it is asked for back.
fn on_marks_held(rec: Recording, ns: &[u128], hold: bool) -> (Harness<'static, Shell>, Probe) {
    on_marks_with(rec, ns, |probe| probe.hold_assets(hold))
}

/// The same with the session set up by `setup` before anything is asked for.
fn on_marks_with(
    rec: Recording,
    ns: &[u128],
    setup: impl FnOnce(&Probe),
) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on_set(rec, Lang::En, setup);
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
    let layout = h
        .state()
        .connection
        .state()
        .view(DocId(1))
        .and_then(|v| v.active_layout)
        .expect("an active layout");
    let mut view = h
        .state()
        .connection
        .state()
        .view(DocId(1))
        .cloned()
        .unwrap_or_else(ViewState::default);
    view.selection = ns
        .iter()
        .map(|n| SelectionItem::Mark {
            layout,
            id: mark(*n),
        })
        .collect();
    probe.view_changed(DocId(1), view);
    h.run_steps(16);
    (h, probe)
}

fn layout(h: &Harness<'static, Shell>) -> spork_model::LayoutId {
    h.state()
        .connection
        .state()
        .view(DocId(1))
        .and_then(|v| v.active_layout)
        .expect("an active layout")
}

fn set(target: EntityPath, pointer: &str, value: Value) -> Command {
    Command::SetProperty {
        path: PropertyPath {
            target,
            pointer: pointer.to_owned(),
        },
        value,
    }
}

/// The commands that were sent, with or without a transaction around them.
fn commands(probe: &Probe) -> Vec<Command> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::Dispatch { command, .. } => Some(command),
            _ => None,
        })
        .collect()
}

/// The label of the transaction that was opened.
fn label(probe: &Probe) -> Option<String> {
    probe
        .requests()
        .into_iter()
        .find_map(|request| match request {
            Request::BeginTx { label, .. } => label.map(|l| l.key),
            _ => None,
        })
}

/// The input of the field `label` whose role is a text input of some kind.
fn input<'h>(h: &'h Harness<'static, Shell>, label: &'h str) -> egui_kittest::Node<'h> {
    h.query_all_by_label(label)
        .find(|node| {
            matches!(
                node.accesskit_node().role(),
                Role::TextInput | Role::MultilineTextInput | Role::SearchInput
            )
        })
        .unwrap_or_else(|| panic!("no input {label:?}"))
}

/// Replaces the text of the input `label` and confirms it with Enter.
fn type_into(h: &mut Harness<'static, Shell>, label: &str, text: &str) {
    input(h, label).focus();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.key_press(Key::Backspace);
    h.run_steps(2);
    input(h, label).type_text(text);
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(6);
}

#[test]
fn override_patch() {
    let rec = with_library_mark(recording_with_layout("marks-custom"), "mark.center");
    let (mut h, probe) = on_mark(rec, CENTER);
    let target = EntityPath::Mark {
        layout: layout(&h),
        id: mark(CENTER),
    };
    probe.clear();
    type_into(&mut h, "Offset X", "7mm");
    assert_eq!(
        commands(&probe),
        vec![set(
            target.clone(),
            "/overrides",
            json!({ "anchor": { "offset": { "x": "7mm" } } })
        )]
    );
    assert_eq!(label(&probe).as_deref(), Some("history-edit-mark"));
    // With the patch in the job the field shows `✎`, and the reset takes the key out again.
    let patch = json!({ "anchor": { "offset": { "x": "7mm" } } });
    let rec = with_patch(
        &with_library_mark(recording_with_layout("marks-custom"), "mark.center"),
        CENTER,
        &patch,
    );
    let (mut h, probe) = on_mark(rec, CENTER);
    probe.clear();
    // The row may lie below the visible part of the panel: the symbol is used by keyboard.
    h.get_by_label("Reset Offset X to automatic").focus();
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(6);
    assert_eq!(commands(&probe), vec![set(target, "/overrides", json!({}))]);
}

/// `rec` with `patch` as the overrides of the mark instance `n` wherever the job holds it.
fn with_patch(rec: &Recording, n: u128, patch: &Value) -> Recording {
    fn walk(value: &mut Value, id: &str, patch: &Value) {
        match value {
            Value::Object(map) => {
                if map.get("id").and_then(Value::as_str) == Some(id) && map.contains_key("def") {
                    map.insert("overrides".to_owned(), patch.clone());
                }
                for inner in map.values_mut() {
                    walk(inner, id, patch);
                }
            }
            Value::Array(list) => list.iter_mut().for_each(|inner| walk(inner, id, patch)),
            _ => {}
        }
    }
    let mut json = serde_json::to_value(rec).expect("recording");
    walk(&mut json, &uuid::Uuid::from_u128(n).to_string(), patch);
    serde_json::from_value(json).expect("recording")
}

#[test]
fn variant_switch_nulls_old_keys() {
    let rec = with_library_mark(recording_with_layout("marks-custom"), "mark.center");
    let (mut h, probe) = on_mark(rec, CENTER);
    probe.clear();
    h.get_by_role_and_label(Role::ComboBox, "Anchor")
        .click_accesskit();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "Slot")
        .click_accesskit();
    h.run_steps(6);
    let sent = commands(&probe);
    let Some(Command::SetProperty { path, value }) = sent.first() else {
        panic!("one patch: {sent:?}");
    };
    assert_eq!(path.pointer, "/overrides");
    let anchor = &value["anchor"];
    assert_eq!(anchor["kind"], json!("slot"));
    assert!(anchor.get("at").is_some_and(Value::is_object), "{value}");
    assert_eq!(anchor.get("anchor"), Some(&Value::Null), "{value}");
    // The center mark repeats per side, which a slot does not allow: the repeat follows.
    assert_eq!(value["repeat"], json!({ "kind": "per_slot" }), "{value}");
}

#[test]
fn inline_edit() {
    let (mut h, probe) = on_mark(recording_with_layout("marks-custom"), LINE);
    let target = EntityPath::Mark {
        layout: layout(&h),
        id: mark(LINE),
    };
    probe.clear();
    type_into(&mut h, "Text", "{job.name}");
    assert_eq!(
        commands(&probe),
        vec![set(target, "/def/def/kind/template", json!("{job.name}"))]
    );
}

/// The entries of the list of variables that is open, with whether each can be chosen.
fn entries(h: &Harness<'static, Shell>) -> Vec<(String, bool)> {
    h.query_all_by_role(Role::ListBoxOption)
        .filter_map(|node| {
            let label = node.accesskit_node().label()?;
            Some((label, !node.accesskit_node().is_disabled()))
        })
        .collect()
}

fn open_list(h: &mut Harness<'static, Shell>, label: &str) {
    input(h, label).focus();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.key_press(Key::Backspace);
    h.run_steps(2);
    input(h, label).type_text("{");
    h.run_steps(4);
}

#[test]
fn template_autocomplete() {
    // A mark on the slot offers the fields of the data source and the variables of the slot.
    let (mut h, _probe) = on_mark(recording_with_layout("vdp-tickets"), ADDRESS);
    open_list(&mut h, "Text");
    let offered = entries(&h);
    for field in ["data.Name", "data.Ort", "data.Reihe"] {
        assert!(
            offered
                .iter()
                .any(|(name, on)| name.starts_with(field) && *on),
            "{field} in {offered:?}"
        );
    }
    assert!(
        offered
            .iter()
            .any(|(name, on)| name.starts_with("slot.page") && *on),
        "{offered:?}"
    );
    // A mark on an area of the sheet shows the variables of the slot greyed out.
    let (mut h, _probe) = on_mark(recording_with_layout("marks-custom"), LINE);
    open_list(&mut h, "Text");
    let offered = entries(&h);
    assert!(
        offered
            .iter()
            .any(|(name, on)| name.starts_with("slot.page") && !*on),
        "{offered:?}"
    );
    assert!(
        offered
            .iter()
            .any(|(name, on)| name.starts_with("job.name") && *on),
        "{offered:?}"
    );
}

#[test]
fn invalid_expression_keeps_preview() {
    let (mut h, probe) = on_mark(recording_with_layout("marks-custom"), LINE);
    let before = input(&h, "Condition").value().unwrap_or_default();
    probe.clear();
    type_into(&mut h, "Condition", "sheet.index >");
    assert!(commands(&probe).is_empty(), "{:?}", probe.requests());
    h.key_press(Key::Escape);
    h.run_steps(4);
    assert_eq!(input(&h, "Condition").value().unwrap_or_default(), before);
    assert!(commands(&probe).is_empty());
}

#[test]
fn a_mark_of_the_library_names_where_it_comes_from() {
    let rec = with_library_mark(recording_with_layout("marks-custom"), "mark.center");
    let (h, _probe) = on_mark(rec, CENTER);
    assert_eq!(
        input(&h, "Origin").value().as_deref(),
        Some("Library: mark.center")
    );
}

/// A selection whose mark of the library is still loading offers no field yet: a change would
/// reach only the marks that are there.
#[test]
fn a_library_mark_waits_for_the_job_that_may_hold_its_own_copy() {
    // The job can keep its own copy of a library definition: until the job is read, the
    // definition of the library is not shown or edited in its place.
    let (h, _probe) = on_marks_with(recording_with_layout("marks-custom"), &[CENTER], |probe| {
        probe.hold_job(true);
    });
    assert!(
        h.query_by_label("Offset X").is_none(),
        "no field before the job is read"
    );
}

#[test]
fn a_selection_waits_for_every_mark_before_it_can_be_edited() {
    let (mut h, probe) =
        on_marks_held(recording_with_layout("marks-custom"), &[LINE, CENTER], true);
    assert!(
        h.query_by_label("Offset X").is_none(),
        "no field while a mark of the selection is loading"
    );
    // Once the library answers, the fields are there.
    probe.answer_assets();
    h.run_steps(16);
    assert!(h.query_by_label("Offset X").is_some());
}
