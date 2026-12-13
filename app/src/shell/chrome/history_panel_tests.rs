// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the Verlauf panel in the shell (`docs/specs/ui/panels-core.md` 9.6): the list of
//! the steps, going to a step, and the values of the last step.

use egui::{Key, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use spork_geom::{Length, Point, Rotation, Side};
use spork_i18n::Lang;
use spork_model::layout::{SlotKey, SlotOverride};
use spork_model::{EntityPath, LayoutId, PageId, PropertyPath};
use spork_session::{
    Command, DocId, Exchange, HistoryItem, Label, Recording, Request, Response, SelectionItem,
    Settings, Slice, SliceData,
};

use super::settings_tests::{Probe, rig_on, rig_read_only};
use super::tests::recording;
use super::*;

/// The highest revision any slice of the recording is at: the history is made at it, so that it
/// is the current one.
fn revision_of(rec: &Recording) -> u64 {
    rec.exchanges
        .iter()
        .filter_map(|e| match &e.result {
            Ok(Response::Slice { revision, .. }) => Some(*revision),
            _ => None,
        })
        .max()
        .unwrap_or(1)
}

/// `recording` with this history in place of the recorded ones.
fn with_history(name: &str, items: Vec<HistoryItem>, cursor: usize, dropped: usize) -> Recording {
    let mut rec = recording(name);
    let request = Request::GetSlice {
        doc: DocId(1),
        slice: Slice::History,
    };
    let revision = revision_of(&rec);
    rec.exchanges.retain(|e| e.request != request);
    rec.exchanges.push(Exchange {
        request,
        result: Ok(Response::Slice {
            revision,
            data: SliceData::History {
                items,
                cursor,
                dropped,
            },
        }),
        events: Vec::new(),
    });
    rec
}

fn step(key: &str, commands: Vec<Command>) -> HistoryItem {
    HistoryItem {
        label: Label::new(key),
        commands,
    }
}

fn layout() -> LayoutId {
    LayoutId(uuid::Uuid::from_u128(100))
}

fn spine(mm: &str) -> Command {
    Command::SetProperty {
        path: PropertyPath {
            target: EntityPath::Layout { id: layout() },
            pointer: "/generator/cell/spine".to_owned(),
        },
        value: json!(mm),
    }
}

fn page(n: u128) -> PageId {
    PageId(uuid::Uuid::from_u128(1000 + n))
}

fn scale(n: u128, percent: f64) -> Command {
    Command::SetProperty {
        path: PropertyPath {
            target: EntityPath::Page { id: page(n) },
            pointer: "/adjust/scale".to_owned(),
        },
        value: json!({"kind": "percent", "x": percent, "y": percent}),
    }
}

/// The shell of `rec` on the workspace "Impose" with the Verlauf panel in front.
fn on_history(rec: Recording) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    open(&mut h);
    (h, probe)
}

fn open(h: &mut Harness<'static, Shell>) {
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "impose" })),
    );
    h.run_steps(6);
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": "history" })),
    );
    h.run_steps(10);
}

/// The accessible names of the rows of the list.
fn rows(h: &Harness<'static, Shell>) -> Vec<String> {
    h.query_all_by_role(Role::ListBoxOption)
        .filter_map(|node| node.accesskit_node().label())
        .collect()
}

/// What the session was asked to go to, in order.
fn gotos(probe: &Probe) -> Vec<usize> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::GotoHistory { position, .. } => Some(position),
            _ => None,
        })
        .collect()
}

/// What `replace_last` was asked to do, in order.
fn replaced(probe: &Probe) -> Vec<(Vec<Command>, Option<u64>)> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::ReplaceLast {
                commands,
                if_revision,
                ..
            } => Some((commands, if_revision)),
            _ => None,
        })
        .collect()
}

/// Types `text` into the field with this label and confirms it.
fn enter(h: &mut Harness<'static, Shell>, label: &str, text: &str) {
    let field = h.get_by_role_and_label(Role::TextInput, label);
    field.focus();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, label)
        .type_text(text);
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(4);
}

/// Makes the pages 1 to `count` the selection of the document.
fn select_pages(h: &mut Harness<'static, Shell>, probe: &Probe, count: u128) {
    let mut view = h
        .state()
        .connection
        .state()
        .view(DocId(1))
        .expect("a view")
        .clone();
    view.selection = (1..=count)
        .map(|n| SelectionItem::Page { id: page(n) })
        .collect();
    probe.view_changed(DocId(1), view);
    h.run_steps(6);
}

#[test]
fn the_steps_are_listed_with_the_texts_of_the_session_and_a_click_goes_to_the_step() {
    let items = vec![
        HistoryItem {
            label: Label::new("history-set-property")
                .arg("field", "name")
                .arg("value", "Booklet"),
            commands: Vec::new(),
        },
        step("history-drag-gutter", vec![spine("1mm"), spine("2mm")]),
    ];
    let (mut h, probe) = on_history(with_history("booklet-saddle-16", items, 2, 0));
    assert_eq!(
        rows(&h),
        [
            "Step 1 of 3: Opened",
            "Step 2 of 3: Set name to Booklet",
            "Step 3 of 3: Changed gutter, current",
        ]
    );
    h.get_by_role_and_label(Role::ListBoxOption, "Step 1 of 3: Opened")
        .click();
    h.run_steps(4);
    assert_eq!(gotos(&probe), [0], "the opened job is position 0");
    // The row of the step at the cursor goes to that step as well.
    h.get_by_role_and_label(Role::ListBoxOption, "Step 3 of 3: Changed gutter, current")
        .click();
    h.run_steps(4);
    assert_eq!(gotos(&probe), [0, 2]);
}

#[test]
fn the_texts_follow_the_language() {
    let items = vec![step("history-drag-gutter", vec![spine("1mm")])];
    let (mut h, _probe) = rig_on(
        with_history("booklet-saddle-16", items, 1, 0),
        Lang::De,
        Settings::default(),
    );
    open(&mut h);
    assert_eq!(
        rows(&h),
        [
            "Schritt 1 von 2: Geöffnet",
            "Schritt 2 von 2: Steg geändert, aktuell"
        ]
    );
}

#[test]
fn the_row_at_the_cursor_is_current_and_the_later_ones_are_undone() {
    let items = vec![
        step("history-guide", Vec::new()),
        step("history-grid-size", Vec::new()),
    ];
    let (h, _probe) = on_history(with_history("booklet-saddle-16", items, 1, 0));
    assert_eq!(
        rows(&h),
        [
            "Step 1 of 3: Opened",
            "Step 2 of 3: Changed guides, current",
            "Step 3 of 3: Changed grid, undone",
        ]
    );
    let selected: Vec<_> = h
        .query_all_by_role(Role::ListBoxOption)
        .map(|node| node.accesskit_node().is_selected())
        .collect();
    assert_eq!(selected, [Some(false), Some(true), Some(false)]);
    // The values belong to the newest step, and it is not the one the job is at.
    assert!(h.query_by_label("Values of the last step").is_none());
}

#[test]
fn a_job_without_steps_has_only_the_opened_job() {
    let (h, _probe) = on_history(with_history("booklet-saddle-16", Vec::new(), 0, 0));
    assert_eq!(rows(&h), ["Step 1 of 1: Opened, current"]);
    assert!(h.query_by_label("Values of the last step").is_none());
}

#[test]
fn dropped_steps_are_announced_with_the_way_to_the_setting() {
    let items = vec![step("history-guide", Vec::new())];
    let (mut h, _probe) = on_history(with_history("booklet-saddle-16", items, 1, 3));
    h.get_by_label("3 older steps dropped");
    h.get_by_label("Limit the history").click();
    h.run_steps(8);
    // The settings page is open at its group for the history: the switch of the limit is there.
    assert!(h.query_all_by_label("Limit history steps").count() >= 1);
    let one = vec![step("history-guide", Vec::new())];
    let (h, _probe) = on_history(with_history("booklet-saddle-16", one, 1, 1));
    h.get_by_label("1 older step dropped");
    let (h, _probe) = on_history(with_history(
        "booklet-saddle-16",
        vec![step("history-guide", Vec::new())],
        1,
        0,
    ));
    assert!(h.query_by_label_contains("older step").is_none());
}

#[test]
fn the_arrows_move_between_the_rows_and_enter_goes_to_the_step() {
    let items = vec![
        step("history-guide", Vec::new()),
        step("history-grid-size", Vec::new()),
    ];
    let (mut h, probe) = on_history(with_history("booklet-saddle-16", items, 2, 0));
    h.get_by_role_and_label(Role::ListBoxOption, "Step 3 of 3: Changed grid, current")
        .focus();
    h.run_steps(3);
    h.key_press(Key::ArrowUp);
    h.run_steps(4);
    let focused: Vec<_> = h
        .query_all_by_role(Role::ListBoxOption)
        .filter(|node| node.accesskit_node().is_focused())
        .filter_map(|node| node.accesskit_node().label())
        .collect();
    assert_eq!(focused, ["Step 2 of 3: Changed guides"]);
    h.key_press(Key::Enter);
    h.run_steps(4);
    assert_eq!(gotos(&probe), [1], "the step at the row, counted from 0");
    h.key_press(Key::Home);
    h.run_steps(4);
    h.key_press(Key::Enter);
    h.run_steps(4);
    assert_eq!(gotos(&probe), [1, 0]);
}

#[test]
fn a_read_only_job_goes_nowhere_and_changes_nothing() {
    let items = vec![step("history-drag-gutter", vec![spine("2mm")])];
    let (mut h, probe) = rig_read_only(with_history("booklet-saddle-16", items, 1, 0));
    open(&mut h);
    h.get_by_role_and_label(Role::ListBoxOption, "Step 1 of 2: Opened")
        .click();
    h.run_steps(4);
    assert!(gotos(&probe).is_empty());
    enter(&mut h, "Spine gap", "5");
    assert!(replaced(&probe).is_empty());
}

#[test]
fn the_value_of_the_last_step_is_changed_with_one_replace_last() {
    // A gutter that was dragged leaves two commands for one value (`panels-core.md` 9.6, 2).
    let items = vec![step(
        "history-drag-gutter",
        vec![spine("1mm"), spine("2mm")],
    )];
    let rec = with_history("booklet-saddle-16", items, 1, 0);
    let revision = revision_of(&rec);
    let (mut h, probe) = on_history(rec);
    h.get_by_label("Values of the last step");
    let field = h.get_by_role_and_label(Role::TextInput, "Spine gap");
    assert_eq!(field.value().as_deref(), Some("2"), "the last of the two");
    enter(&mut h, "Spine gap", "3");
    assert_eq!(
        replaced(&probe),
        [(vec![spine("3mm")], Some(revision))],
        "exactly that value, for the revision of the list"
    );
}

#[test]
fn values_without_a_field_are_shown_as_the_text_of_their_command() {
    let other = Command::SetProperty {
        path: PropertyPath {
            target: EntityPath::Layout { id: layout() },
            pointer: "/generator/slots".to_owned(),
        },
        value: json!([1, 2]),
    };
    let items = vec![step("history-guide", vec![other.clone(), spine("2mm")])];
    let (mut h, probe) = on_history(with_history("booklet-saddle-16", items, 1, 0));
    // The text of the command is there, and the field next to it works.
    h.get_by_label_contains("Set");
    enter(&mut h, "Spine gap", "4");
    assert_eq!(
        replaced(&probe)
            .into_iter()
            .map(|(c, _)| c)
            .collect::<Vec<_>>(),
        [vec![other, spine("4mm")]],
        "the other command stays as it was"
    );
}

#[test]
fn after_a_scale_in_percent_the_percentage_is_the_value_to_change() {
    let items = vec![step(
        "history-set-property",
        vec![scale(1, 80.0), scale(2, 80.0)],
    )];
    let rec = with_history("booklet-saddle-16", items, 1, 0);
    let revision = revision_of(&rec);
    let (mut h, probe) = on_history(rec);
    select_pages(&mut h, &probe, 2);
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("pages.scale.percent", json!({ "percent": 80 })),
    );
    h.run_steps(6);
    // The step belongs to the command that was run: its parameter is the field.
    let field = h.get_by_role_and_label(Role::TextInput, "Percent");
    assert_eq!(field.value().as_deref(), Some("80"));
    assert!(
        h.query_by_role_and_label(Role::TextInput, "Scale")
            .is_none()
    );
    enter(&mut h, "Percent", "90");
    assert_eq!(
        replaced(&probe),
        [(vec![scale(1, 90.0), scale(2, 90.0)], Some(revision))],
        "the same pages, one value"
    );
}

#[test]
fn without_the_command_the_scale_is_a_value_of_the_commands() {
    let items = vec![step(
        "history-set-property",
        vec![scale(1, 80.0), scale(2, 80.0)],
    )];
    let (mut h, probe) = on_history(with_history("booklet-saddle-16", items, 1, 0));
    // Nothing remembers a command: the step shows the scale of its pages as one value.
    assert!(
        h.query_by_role_and_label(Role::TextInput, "Percent")
            .is_none()
    );
    let field = h.get_by_role_and_label(Role::TextInput, "Scale");
    assert_eq!(field.value().as_deref(), Some("80"));
    enter(&mut h, "Scale", "50");
    assert_eq!(
        replaced(&probe)
            .into_iter()
            .map(|(c, _)| c)
            .collect::<Vec<_>>(),
        [vec![scale(1, 50.0), scale(2, 50.0)]]
    );
}

#[test]
fn a_command_that_is_not_the_last_step_has_no_parameters_to_change() {
    // The step at the end of the history is another one than the command made.
    let items = vec![step("history-set-property", vec![scale(1, 70.0)])];
    let (mut h, probe) = on_history(with_history("booklet-saddle-16", items, 1, 0));
    select_pages(&mut h, &probe, 1);
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("pages.scale.percent", json!({ "percent": 80 })),
    );
    h.run_steps(6);
    assert!(
        h.query_by_role_and_label(Role::TextInput, "Percent")
            .is_none()
    );
    h.get_by_role_and_label(Role::TextInput, "Scale");
}

#[test]
fn a_manual_slot_change_shows_offset_and_rotation() {
    let slot = SlotOverride {
        slot: SlotKey {
            side: Side::Front,
            index: 2,
        },
        offset: Point {
            x: Length::mm(1.0),
            y: Length::mm(2.0),
        },
        rotation: Some(Rotation::from_degrees(90.0).expect("a quarter turn")),
        hidden: false,
    };
    let command = Command::SetSlotOverride {
        layout: layout(),
        value: slot,
    };
    let items = vec![step("history-set-slot-override", vec![command])];
    let (mut h, probe) = on_history(with_history("step-overrides", items, 1, 0));
    let x = h.get_by_role_and_label(Role::TextInput, "Horizontal offset");
    assert_eq!(x.value().as_deref(), Some("1"));
    let rotation = h.get_by_role_and_label(Role::TextInput, "Rotation");
    assert_eq!(rotation.value().as_deref(), Some("90"));
    enter(&mut h, "Rotation", "180");
    let sent = replaced(&probe);
    let [(commands, _)] = sent.as_slice() else {
        panic!("{sent:?}");
    };
    let [Command::SetSlotOverride { layout: l, value }] = commands.as_slice() else {
        panic!("{commands:?}");
    };
    assert_eq!(*l, layout());
    assert_eq!(value.slot, slot.slot, "the same slot");
    assert_eq!(value.offset, slot.offset, "the rest as it was");
    assert_eq!(value.rotation.map(Rotation::degrees), Some(180.0));
}

#[test]
fn the_command_for_the_values_shows_the_panel_and_puts_the_keyboard_on_the_first_field() {
    let items = vec![step("history-drag-gutter", vec![spine("2mm")])];
    let (mut h, _probe) = rig_on(
        with_history("booklet-saddle-16", items, 1, 0),
        Lang::En,
        Settings::default(),
    );
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "impose" })),
    );
    h.run_steps(8);
    h.state_mut()
        .run(&ctx, &Invocation::new("edit.last_step_values"));
    h.run_steps(10);
    let field = h.get_by_role_and_label(Role::TextInput, "Spine gap");
    assert!(
        field.accesskit_node().is_focused(),
        "the first value has the keyboard"
    );
}
