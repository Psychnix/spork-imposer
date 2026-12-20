// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the marks panel in the shell (`docs/specs/ui/panels-domain.md` 2.8).

use egui::{Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use spork_i18n::Lang;
use spork_model::imposed::MarkOrigin;
use spork_model::marks::MarkDefRef;
use spork_model::{EntityPath, MarkId};
use spork_session::{
    Command, DocId, Recording, Request, Response, SelectionItem, Settings, Slice, SliceData,
    ViewState,
};

use super::settings_tests::{Probe, rig_on};
use super::tests::recording_with_layout;
use super::*;
use crate::commands::dispatch::IMPLEMENTED;

/// The shell of a recording on the workspace "Impose" with the marks panel in front.
fn on_marks(rec: Recording) -> (Harness<'static, Shell>, Probe) {
    on_marks_in(rec, Lang::En)
}

fn on_marks_in(rec: Recording, lang: Lang) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on(rec, lang, Settings::default());
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "impose" })),
    );
    h.run_steps(6);
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": "marks" })),
    );
    h.run_steps(12);
    (h, probe)
}

/// The accessible names of the rows of the list.
fn rows(h: &Harness<'static, Shell>) -> Vec<String> {
    h.query_all_by_role(Role::TreeItem)
        .filter_map(|node| node.accesskit_node().label())
        .collect()
}

/// The mark with `n` as its id in the recordings.
fn mark(n: u128) -> MarkId {
    MarkId(uuid::Uuid::from_u128(n))
}

/// The row whose name starts with `start` takes the focus.
fn focus(h: &mut Harness<'static, Shell>, start: &str) {
    let name = rows(h)
        .into_iter()
        .find(|name| name.starts_with(start))
        .unwrap_or_else(|| panic!("no row {start:?} in {:?}", rows(h)));
    h.get_by_role_and_label(Role::TreeItem, &name).focus();
    h.run_steps(3);
}

/// The session says the selection is now `items`.
fn select(h: &mut Harness<'static, Shell>, probe: &Probe, items: Vec<SelectionItem>) {
    let mut view = h
        .state()
        .connection
        .state()
        .view(DocId(1))
        .cloned()
        .unwrap_or_else(ViewState::default);
    view.selection = items;
    probe.view_changed(DocId(1), view);
    h.run_steps(8);
}

/// The commands the session got through `dispatch`, in order.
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

/// What a transaction was made of: its label and the commands up to its commit.
fn transaction(probe: &Probe) -> Option<(String, Vec<Command>)> {
    let requests = probe.requests();
    let begin = requests
        .iter()
        .position(|r| matches!(r, Request::BeginTx { .. }))?;
    let Request::BeginTx { label, .. } = &requests[begin] else {
        return None;
    };
    let end = requests
        .iter()
        .position(|r| matches!(r, Request::CommitTx { .. }))?;
    let commands = requests[begin + 1..end]
        .iter()
        .filter_map(|r| match r {
            Request::Dispatch { command, .. } => Some(command.clone()),
            _ => None,
        })
        .collect();
    Some((label.as_ref()?.key.clone(), commands))
}

/// The ids of the marks a `/marks` value holds.
fn ids_of(value: &serde_json::Value) -> Vec<MarkId> {
    value
        .as_array()
        .expect("a list of marks")
        .iter()
        .map(|m| serde_json::from_value(m["id"].clone()).expect("an id"))
        .collect()
}

#[test]
fn marks_list_groups() {
    let (h, _probe) = on_marks(recording_with_layout("marks-custom"));
    // The set stands on top; then the marks above the content, then those below, each group in
    // the order of the layout (the crop marks come last in the layout and sit below).
    assert_eq!(
        rows(&h),
        [
            "Mark set Offset, 10 marks",
            "Auftragszeile, Text, enabled",
            "Passkreuz, Registration marks, enabled",
            "Mittenmarke, Centre marks, disabled",
            "Schnittmarken, Crop marks, enabled",
        ]
    );
    h.get_by_label("Above the content (3)");
    h.get_by_label("Below the content (1)");
}

#[test]
fn toggle_enabled() {
    let (mut h, probe) = on_marks(recording_with_layout("marks-custom"));
    focus(&mut h, "Auftragszeile");
    probe.clear();
    h.key_press(Key::Space);
    h.run_steps(4);
    let sent = probe.requests();
    let Some(Request::Dispatch {
        command: Command::SetProperty { path, value },
        if_revision,
        ..
    }) = sent.iter().find(|r| matches!(r, Request::Dispatch { .. }))
    else {
        panic!("no set_property in {sent:?}");
    };
    assert!(matches!(
        path.target,
        EntityPath::Mark { id, .. } if id == mark(700)
    ));
    assert_eq!(path.pointer, "/enabled");
    assert_eq!(*value, serde_json::json!(false));
    assert!(if_revision.is_some(), "the write names the revision it saw");
    // And the same for a mark that is off: it comes on.
    probe.clear();
    focus(&mut h, "Mittenmarke");
    h.key_press(Key::Space);
    h.run_steps(4);
    let sent = commands(&probe);
    let [Command::SetProperty { value, .. }] = sent.as_slice() else {
        panic!("{:?}", probe.requests());
    };
    assert_eq!(*value, serde_json::json!(true));
}

#[test]
fn reorder_marks() {
    let (mut h, probe) = on_marks(recording_with_layout("marks-custom"));
    // The list selects what it focuses: the session says so.
    let layout = layout_of(&h);
    select(
        &mut h,
        &probe,
        vec![SelectionItem::Mark {
            layout,
            id: mark(700),
        }],
    );
    focus(&mut h, "Auftragszeile");
    probe.clear();
    h.key_press_modifiers(Modifiers::ALT, Key::ArrowDown);
    h.run_steps(4);
    let (label, commands) =
        transaction(&probe).unwrap_or_else(|| panic!("a transaction in {:?}", probe.requests()));
    assert_eq!(label, "history-reorder-marks");
    let [Command::SetProperty { path, value }] = commands.as_slice() else {
        panic!("{commands:?}");
    };
    assert!(matches!(path.target, EntityPath::Layout { .. }));
    assert_eq!(path.pointer, "/marks");
    // The two instances changed places, the others stayed.
    assert_eq!(ids_of(value), [mark(701), mark(700), mark(703), mark(704)]);
}

#[test]
fn stacking_inline() {
    let (mut h, probe) = on_marks(recording_with_layout("marks-custom"));
    let layout = layout_of(&h);
    select(
        &mut h,
        &probe,
        vec![SelectionItem::Mark {
            layout,
            id: mark(700),
        }],
    );
    probe.clear();
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::new("marks.stacking.below"));
    h.run_steps(4);
    let sent = commands(&probe);
    let [Command::SetProperty { path, value }] = sent.as_slice() else {
        panic!("{:?}", probe.requests());
    };
    assert!(matches!(
        path.target,
        EntityPath::Mark { id, .. } if id == mark(700)
    ));
    // A mark inside the job has its definition there: the change goes into the definition.
    assert_eq!(path.pointer, "/def/def/stacking");
    assert_eq!(*value, serde_json::json!("below"));
}

/// The layout the panel shows.
fn layout_of(h: &Harness<'static, Shell>) -> spork_model::LayoutId {
    h.state()
        .connection
        .state()
        .view(DocId(1))
        .and_then(|v| v.active_layout)
        .expect("an active layout")
}

#[test]
fn add_each_kind() {
    let ids: Vec<&str> = IMPLEMENTED
        .iter()
        .copied()
        .filter(|id| id.starts_with("marks.add."))
        .collect();
    assert!(ids.len() >= 17, "{ids:?}");
    let (mut h, probe) = on_marks(recording_with_layout("booklet-saddle-16"));
    let ctx = h.ctx.clone();
    for id in ids {
        let file = id.ends_with(".image") || id.ends_with(".pdf");
        probe.clear();
        if file {
            // The dialog comes first; a cancelled one adds nothing.
            h.state().files.script.answer(None);
        }
        h.state_mut().run(&ctx, &Invocation::new(id));
        h.run_steps(6);
        if file {
            assert!(
                !h.state().files.script.asked().is_empty(),
                "{id} asks for the file first"
            );
            assert!(
                !probe
                    .requests()
                    .iter()
                    .any(|r| matches!(r, Request::Dispatch { .. } | Request::BeginTx { .. })),
                "{id} adds nothing after a cancelled dialog: {:?}",
                probe.requests()
            );
            continue;
        }
        if id.ends_with(".registration") {
            // Two instances in one step.
            let (label, commands) = transaction(&probe).unwrap_or_else(|| panic!("{id}"));
            assert_eq!(label, "history-add-marks");
            assert_eq!(commands.len(), 2, "{id}");
            assert!(
                commands
                    .iter()
                    .all(|c| matches!(c, Command::AddMark { .. })),
                "{id}"
            );
            continue;
        }
        let sent = commands(&probe);
        assert!(
            matches!(sent.as_slice(), [Command::AddMark { .. }]),
            "{id} sends one add_mark: {sent:?}"
        );
    }
}

#[test]
fn unpack_set() {
    // The recording holds the real answer of the engine: the sheet before and after the same
    // steps, once as the set and once as the marks of the layout.
    let rec = recording_with_layout("booklet-saddle-16");
    let sheets: Vec<_> = rec
        .exchanges
        .iter()
        .filter_map(|e| match (&e.request, &e.result) {
            (
                Request::GetSlice {
                    slice: Slice::Sheet { index: 0, .. },
                    ..
                },
                Ok(Response::Slice {
                    data: SliceData::Sheet { sheet, .. },
                    ..
                }),
            ) => Some(sheet.clone()),
            _ => None,
        })
        .collect();
    let (before, after) = (&sheets[sheets.len() - 2], &sheets[sheets.len() - 1]);
    // Everything but where a mark comes from.
    let strip = |sheet: &spork_model::imposed::ImposedSheet| {
        let mut sides = vec![sheet.front.clone()];
        sides.extend(sheet.back.clone());
        sides
            .into_iter()
            .map(|side| {
                side.marks
                    .into_iter()
                    .map(|mut m| {
                        m.origin = MarkOrigin::RegistrationTest;
                        serde_json::to_value(m).expect("json")
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    };
    assert!(!strip(before)[0].is_empty());
    assert_eq!(strip(before), strip(after));
    let recorded = rec
        .exchanges
        .iter()
        .find_map(|e| match &e.request {
            Request::BeginTx { label: Some(l), .. } if l.key == "history-unpack-mark-set" => {
                Some(())
            }
            _ => None,
        })
        .is_some();
    assert!(recorded);
    let (mut h, probe) = on_marks(rec);
    let ctx = h.ctx.clone();
    probe.clear();
    h.state_mut().run(
        &ctx,
        &Invocation::with(
            "panel.marks.unpack_set",
            serde_json::json!({ "set": "markset.standard" }),
        ),
    );
    h.run_steps(6);
    let (label, commands) = transaction(&probe).expect("one transaction");
    assert_eq!(label, "history-unpack-mark-set");
    let adds = commands
        .iter()
        .filter(|c| matches!(c, Command::AddMark { .. }))
        .count();
    assert!(adds > 0);
    // The marks of the set become instances of their definitions, the set leaves the job.
    assert!(commands.iter().all(|c| match c {
        Command::AddMark { mark, .. } => matches!(mark.def, MarkDefRef::Library { .. }),
        _ => true,
    }));
    let Some(Command::SetProperty { path, value }) = commands.last() else {
        panic!("{commands:?}");
    };
    assert!(matches!(path.target, EntityPath::Job));
    assert_eq!(path.pointer, "/mark_sets");
    assert_eq!(*value, serde_json::json!([]));
    assert_eq!(commands.len(), adds + 1, "no reorder without own marks");
}

#[test]
fn missing_mark() {
    let (mut h, _probe) = on_marks_in(recording_with_layout("issues"), Lang::De);
    let rows = rows(&h);
    assert!(
        rows.iter()
            .any(|r| r.starts_with("Marke mark.gone fehlt in der Bibliothek")),
        "{rows:?}"
    );
    h.run_steps(2);
}
