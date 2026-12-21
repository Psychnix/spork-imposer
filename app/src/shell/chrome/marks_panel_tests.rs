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
    Command, DocId, Exchange, Recording, Request, Response, SelectionItem, Settings, Slice,
    SliceData, ViewState,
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

// --- what the requests do to a session ----------------------------------------------------------

use spork_model::library::MarkSet;
use spork_model::marks::Stacking;
use spork_model::{AssetId, AssetKind, AssetRef, Job};
use spork_session::{Identity, Session};

use crate::panels::marks::model::{self, Group};

/// The job of a recording.
fn job_of(name: &str) -> Job {
    recording_with_layout(name)
        .exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice {
                data: SliceData::Job { job },
                ..
            }) => Some((**job).clone()),
            _ => None,
        })
        .expect("a job slice")
}

/// A session that holds `job`.
fn session_with(job: &Job) -> (Session, DocId) {
    let mut s = Session::new(
        std::sync::Arc::new(spork_library::Library::builtin()),
        Identity::default(),
    );
    let Response::Opened { doc, .. } = s
        .handle(Request::New {
            name: String::new(),
        })
        .expect("new")
    else {
        panic!("not opened");
    };
    let mut job = job.clone();
    job.id = s.document(doc).expect("document").job().id;
    s.handle(Request::Dispatch {
        doc,
        command: Command::ReplaceJob { job: Box::new(job) },
        if_revision: None,
    })
    .expect("replace");
    s.settle();
    (s, doc)
}

/// Sends `requests` one after the other as the connection does; the first failure is the result.
fn run_all(s: &mut Session, requests: Vec<Request>) -> Result<(), String> {
    for request in requests {
        match request {
            Request::UpdateView { .. } => {}
            request => {
                s.handle(request)
                    .map_err(|e| format!("{}: {}", e.code, e.message))?;
            }
        }
    }
    Ok(())
}

fn builtin_set(id: &str) -> MarkSet {
    match spork_library::Library::builtin().get(&AssetRef {
        kind: AssetKind::MarkSet,
        id: AssetId::new(id).expect("id"),
    }) {
        Some(spork_model::Asset::MarkSet(set)) => set.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_step_of_several_commands_applies_as_a_whole() {
    let job = job_of("marks-custom");
    let (mut s, doc) = session_with(&job);
    let layout = job.layouts.iter().next().expect("a layout").clone();
    let revision = s.document(doc).expect("document").revision();
    // Two marks put below: two commands, each of which raises the revision.
    let requests = model::restack(
        doc,
        &layout,
        &[mark(700), mark(701)],
        Group::Below,
        revision,
    );
    assert!(requests.len() > 2, "{requests:?}");
    run_all(&mut s, requests).expect("every command of the step applies");
    let after = s
        .document(doc)
        .expect("document")
        .job()
        .layouts
        .iter()
        .next()
        .cloned();
    let after = after.expect("a layout");
    for id in [mark(700), mark(701)] {
        let inst = after.marks.iter().find(|m| m.id == id).expect("the mark");
        match &inst.def {
            MarkDefRef::Inline { def } => assert_eq!(def.stacking, Stacking::Below),
            MarkDefRef::Library { .. } => panic!("an inline mark"),
        }
    }
    // The guard still holds at the start: a stale step does nothing.
    let stale = model::restack(doc, &layout, &[mark(700)], Group::Above, revision);
    assert!(run_all(&mut s, stale).is_err());
}

#[test]
fn a_mark_dropped_on_the_empty_group_of_a_lone_mark_changes_only_the_group() {
    let mut job = job_of("marks-custom");
    let mut layout = job.layouts.iter().next().expect("a layout").clone();
    layout.marks.retain(|m| m.id == mark(700));
    let requests = model::dropped_on_heading(
        DocId(1),
        &layout,
        &|_| Group::Above,
        mark(700),
        Group::Below,
        7,
    );
    let sent: Vec<_> = requests
        .iter()
        .filter_map(|r| match r {
            Request::Dispatch { command, .. } => Some(command.clone()),
            _ => None,
        })
        .collect();
    let [Command::SetProperty { path, value }] = sent.as_slice() else {
        panic!("{requests:?}");
    };
    assert_eq!(path.pointer, "/def/def/stacking");
    assert_eq!(*value, serde_json::json!("below"));
    // And onto its own group there is nothing to do.
    assert!(
        model::dropped_on_heading(
            DocId(1),
            &layout,
            &|_| Group::Above,
            mark(700),
            Group::Above,
            7
        )
        .is_empty()
    );
    job.layouts.clear();
}

#[test]
fn unpacking_a_set_unpacks_the_sets_after_it_in_one_step() {
    let (a, b) = (
        builtin_set("markset.offset"),
        builtin_set("markset.standard"),
    );
    let mut job = job_of("marks-custom");
    job.mark_sets = vec![a.id.clone(), b.id.clone()];
    let (mut s, doc) = session_with(&job);
    let layout = job.layouts.iter().next().expect("a layout").clone();
    let own: Vec<MarkId> = layout.marks.iter().map(|m| m.id).collect();
    assert_eq!(
        model::unpacked_with(&job.mark_sets, &a.id),
        std::slice::from_ref(&b.id)
    );
    let revision = s.document(doc).expect("document").revision();
    let requests = model::unpack_set(doc, &[&layout], &a, &[&b], &job.mark_sets.clone(), revision);
    assert_eq!(
        requests
            .iter()
            .filter(|r| matches!(r, Request::BeginTx { .. }))
            .count(),
        1
    );
    run_all(&mut s, requests).expect("the step applies");
    let job = s.document(doc).expect("document").job().clone();
    assert!(job.mark_sets.is_empty());
    let marks = &job.layouts.iter().next().expect("a layout").marks;
    let defs = |set: &MarkSet| set.marks.clone();
    let expected: Vec<MarkDefRef> = defs(&a).into_iter().chain(defs(&b)).collect();
    let got: Vec<MarkDefRef> = marks
        .iter()
        .take(expected.len())
        .map(|m| m.def.clone())
        .collect();
    assert_eq!(got, expected, "the marks of A, then those of B");
    let tail: Vec<MarkId> = marks.iter().skip(expected.len()).map(|m| m.id).collect();
    assert_eq!(tail, own, "then the marks the layout had");
}

/// The recording with `extra` copies of the first mark added to the layout slice, so that the
/// list is taller than the panel.
fn with_many_marks(extra: u128) -> Recording {
    let mut rec = recording_with_layout("marks-custom");
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Layout { layout },
            ..
        }) = &mut exchange.result
        {
            let first = layout.marks[0].clone();
            for n in 0..extra {
                let mut copy = first.clone();
                copy.id = mark(10_000 + n);
                if let MarkDefRef::Inline { def } = &mut copy.def {
                    def.name = format!("Extra {n:02}");
                }
                layout.marks.push(copy);
            }
        }
    }
    rec
}

#[test]
fn the_keyboard_scrolls_the_list_to_the_row_it_moves_to() {
    let (mut h, _probe) = on_marks(with_many_marks(60));
    let before = rows(&h).len();
    assert!(before < 60, "the list is cut to what is in view: {before}");
    focus(&mut h, "Auftragszeile");
    // The last row is not drawn yet; `End` moves to it and the list follows.
    h.key_press(Key::End);
    h.run_steps(12);
    let focused_row = |h: &Harness<'static, Shell>| -> Vec<String> {
        h.query_all_by_role(Role::TreeItem)
            .filter(|node| node.accesskit_node().is_focused())
            .filter_map(|node| node.accesskit_node().label())
            .collect()
    };
    let shown = rows(&h);
    assert!(
        shown.last().is_some_and(|l| l.starts_with("Schnittmarken")),
        "{shown:?}"
    );
    assert_eq!(focused_row(&h), ["Schnittmarken, Crop marks, enabled"]);
    // And back to the first row.
    h.key_press(Key::Home);
    h.run_steps(12);
    let focused = focused_row(&h);
    assert_eq!(focused.len(), 1, "{focused:?}");
    assert!(focused[0].starts_with("Mark set"), "{focused:?}");
}

/// The mark ids of the `add_mark` commands in what the session got.
fn added_marks(probe: &Probe) -> Vec<MarkId> {
    commands(probe)
        .into_iter()
        .filter_map(|command| match command {
            Command::AddMark { mark, .. } => Some(mark.id),
            _ => None,
        })
        .collect()
}

#[test]
fn duplicated_marks_are_selected_after_the_transaction_that_makes_them() {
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
        .run(&ctx, &Invocation::new("panel.marks.duplicate"));
    h.run_steps(8);
    let requests = probe.requests();
    let made = added_marks(&probe);
    assert_eq!(made.len(), 1, "{requests:?}");
    let at = |wanted: fn(&Request) -> bool| requests.iter().position(wanted);
    let commit = at(|r| matches!(r, Request::CommitTx { .. })).expect("a commit");
    let select = at(|r| {
        matches!(
            r,
            Request::UpdateView {
                change: ViewChange::Select { .. },
                ..
            }
        )
    })
    .expect("a selection");
    assert!(
        select > commit,
        "the copies exist only after the commit: {requests:?}"
    );
    let Request::UpdateView {
        change: ViewChange::Select { items, .. },
        ..
    } = &requests[select]
    else {
        unreachable!()
    };
    assert_eq!(
        items,
        &[SelectionItem::Mark {
            layout,
            id: made[0]
        }]
    );
}

#[test]
fn show_in_canvas_and_zoom_to_selection_zoom_to_the_selected_mark() {
    let (mut h, probe) = on_marks(recording_with_layout("marks-custom"));
    let layout = layout_of(&h);
    let zoom_of = |h: &Harness<'static, Shell>| {
        h.state()
            .canvases
            .get(&(None, DocId(1)))
            .and_then(|c| c.viewport)
            .expect("a viewport")
            .zoom
    };
    let fitted = zoom_of(&h);
    // A mark the recording places on the sheet shown.
    let id = {
        let state = h.state().connection.state();
        let view = state.view(DocId(1)).cloned().unwrap_or_default();
        let store = state.store_of(DocId(1)).expect("a store");
        let Some(SliceData::Sheet { sheet, .. }) = store
            .get(&Slice::Sheet {
                layout,
                index: view.active_sheet,
            })
            .and_then(|e| e.data.as_ref())
        else {
            panic!("no sheet");
        };
        [mark(700), mark(701), mark(703), mark(704)]
            .into_iter()
            .find(|id| model::first_placement(sheet, *id).is_some())
            .expect("a placed mark")
    };
    select(&mut h, &probe, vec![SelectionItem::Mark { layout, id }]);
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::new("panel.marks.show_in_canvas"));
    h.run_steps(8);
    let zoomed = zoom_of(&h);
    assert!(zoomed > fitted, "{zoomed} is not closer than {fitted}");
    // The menu command takes the selected mark as well.
    h.state_mut().run(&ctx, &Invocation::new("view.zoom_fit"));
    h.run_steps(4);
    assert!((zoom_of(&h) - fitted).abs() < 1e-9);
    h.state_mut()
        .run(&ctx, &Invocation::new("view.zoom_selection"));
    h.run_steps(4);
    assert!(zoom_of(&h) > fitted);
}

/// A recording whose layout has a second sheet: the first sheet of the recording without the
/// placements of the mark that is returned, the second sheet as the recording has the first one.
fn with_mark_on_second_sheet(
    mut rec: Recording,
    layout: spork_model::LayoutId,
) -> (Recording, MarkId) {
    let sheet_slice = |index| Slice::Sheet { layout, index };
    let at = rec
        .exchanges
        .iter()
        .position(|e| {
            e.request
                == Request::GetSlice {
                    doc: DocId(1),
                    slice: sheet_slice(0),
                }
        })
        .expect("the first sheet");
    let Ok(Response::Slice {
        revision,
        data: SliceData::Sheet { sheet, issues },
    }) = rec.exchanges[at].result.clone()
    else {
        panic!("no sheet");
    };
    let id = [mark(700), mark(701), mark(703), mark(704)]
        .into_iter()
        .find(|id| model::first_placement(&sheet, *id).is_some())
        .expect("a placed mark");
    let mut bare = sheet.clone();
    for surface in std::iter::once(&mut bare.front).chain(bare.back.as_mut()) {
        surface.marks.retain(
            |placed| !matches!(&placed.origin, MarkOrigin::Instance { id: i, .. } if *i == id),
        );
    }
    assert!(model::first_placement(&bare, id).is_none());
    rec.exchanges[at].result = Ok(Response::Slice {
        revision,
        data: SliceData::Sheet {
            sheet: bare,
            issues: issues.clone(),
        },
    });
    rec.exchanges.push(Exchange {
        request: Request::GetSlice {
            doc: DocId(1),
            slice: sheet_slice(1),
        },
        result: Ok(Response::Slice {
            revision,
            data: SliceData::Sheet { sheet, issues },
        }),
        events: Vec::new(),
    });
    // The list of the job knows the second sheet.
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Imposed { sheets },
            ..
        }) = &mut exchange.result
            && let Some(first) = sheets.first().cloned()
        {
            let mut second = first;
            second.id.index = 1;
            sheets.push(second);
        }
    }
    (rec, id)
}

fn shows_of(probe: &Probe) -> Vec<(u32, spork_geom::Side)> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::UpdateView {
                change: ViewChange::Show { sheet, side, .. },
                ..
            } => Some((sheet, side)),
            _ => None,
        })
        .collect()
}

#[test]
fn show_in_canvas_goes_to_the_first_sheet_that_places_the_mark() {
    let rec = recording_with_layout("marks-custom");
    let layout = {
        let (h, _) = on_marks(rec.clone());
        layout_of(&h)
    };
    let (rec, id) = with_mark_on_second_sheet(rec, layout);
    let (mut h, probe) = on_marks(rec);
    select(&mut h, &probe, vec![SelectionItem::Mark { layout, id }]);
    probe.clear();
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::new("panel.marks.show_in_canvas"));
    h.run_steps(12);
    // The active sheet (0) does not place it; the second one does.
    let shows = shows_of(&probe);
    assert_eq!(shows.len(), 1, "{:?}", probe.requests());
    assert_eq!(shows[0].0, 1);
    // The zoom waits for the session's answer: the view is on the second sheet then.
    assert!(h.state().show_mark.is_some(), "the zoom waits for the view");
    let mut view = h
        .state()
        .connection
        .state()
        .view(DocId(1))
        .cloned()
        .unwrap_or_default();
    view.active_sheet = 1;
    probe.view_changed(DocId(1), view);
    h.run_steps(12);
    let canvas = &h.state().canvases[&(None, DocId(1))];
    assert_eq!(canvas.view.mode, canvas::Mode::Sheet);
    assert!(canvas.pending_zoom.is_none());
}

#[test]
fn show_in_canvas_does_nothing_when_no_sheet_places_the_mark() {
    let rec = recording_with_layout("marks-custom");
    let (mut h, probe) = on_marks(rec);
    let layout = layout_of(&h);
    // The mark exists in no sheet of the recording.
    let id = mark(0xdead);
    select(&mut h, &probe, vec![SelectionItem::Mark { layout, id }]);
    probe.clear();
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::new("panel.marks.show_in_canvas"));
    h.run_steps(12);
    assert!(shows_of(&probe).is_empty(), "{:?}", probe.requests());
}

#[test]
fn show_in_canvas_leaves_the_overview_and_the_reader_for_the_sheet_with_the_marks_shown() {
    for mode in [canvas::Mode::Overview, canvas::Mode::Reader] {
        let (mut h, probe) = on_marks(recording_with_layout("marks-custom"));
        let layout = layout_of(&h);
        let id = {
            let state = h.state().connection.state();
            let view = state.view(DocId(1)).cloned().unwrap_or_default();
            let store = state.store_of(DocId(1)).expect("a store");
            let Some(SliceData::Sheet { sheet, .. }) = store
                .get(&Slice::Sheet {
                    layout,
                    index: view.active_sheet,
                })
                .and_then(|e| e.data.as_ref())
            else {
                panic!("no sheet");
            };
            [mark(700), mark(701), mark(703), mark(704)]
                .into_iter()
                .find(|id| model::first_placement(sheet, *id).is_some())
                .expect("a placed mark")
        };
        select(&mut h, &probe, vec![SelectionItem::Mark { layout, id }]);
        h.state_mut()
            .canvases
            .get_mut(&(None, DocId(1)))
            .expect("a canvas")
            .view
            .mode = mode;
        // Marks hidden with `marks.toggle_all`: the action shows them again.
        h.state_mut()
            .canvases
            .get_mut(&(None, DocId(1)))
            .expect("a canvas")
            .view
            .overlays
            .set(canvas::Overlay::Marks, false);
        h.run_steps(4);
        let ctx = h.ctx.clone();
        h.state_mut()
            .run(&ctx, &Invocation::new("panel.marks.show_in_canvas"));
        h.run_steps(12);
        let canvas = &h.state().canvases[&(None, DocId(1))];
        assert_eq!(canvas.view.mode, canvas::Mode::Sheet, "{mode:?}");
        assert!(
            canvas.view.overlays.contains(canvas::Overlay::Marks),
            "{mode:?}"
        );
        assert!(canvas.pending_zoom.is_none(), "{mode:?}");
    }
}

/// The assets of a job without the app: its own copies first, then the built-in library.
struct JobAssets<'a> {
    job: &'a Job,
    library: spork_library::Library,
}

impl model::Assets for JobAssets<'_> {
    fn mark(&self, id: &AssetId) -> model::Found<spork_model::marks::MarkDef> {
        if let Some(copy) = self.job.overrides.mark_defs.get(id) {
            return model::Found::Ready(copy.clone());
        }
        match self.library.get(&AssetRef {
            kind: AssetKind::MarkDef,
            id: id.clone(),
        }) {
            Some(spork_model::Asset::MarkDef(def)) => model::Found::Ready((**def).clone()),
            _ => model::Found::Missing,
        }
    }

    fn set(&self, id: &AssetId) -> model::Found<MarkSet> {
        match self.library.get(&AssetRef {
            kind: AssetKind::MarkSet,
            id: id.clone(),
        }) {
            Some(spork_model::Asset::MarkSet(set)) => model::Found::Ready(set.clone()),
            _ => model::Found::Missing,
        }
    }

    fn is_local_mark(&self, id: &AssetId) -> bool {
        self.job.overrides.mark_defs.contains_key(id)
    }
}

#[test]
fn a_saved_set_carries_the_job_copy_of_a_library_mark() {
    let mut job = job_of("marks-custom");
    let id = builtin_set("markset.standard")
        .marks
        .iter()
        .find_map(|m| match m {
            MarkDefRef::Library { id } => Some(id.clone()),
            MarkDefRef::Inline { .. } => None,
        })
        .expect("a library mark");
    let library = spork_library::Library::builtin();
    let Some(spork_model::Asset::MarkDef(def)) = library.get(&AssetRef {
        kind: AssetKind::MarkDef,
        id: id.clone(),
    }) else {
        panic!("no mark {id:?}");
    };
    let mut copy = (**def).clone();
    copy.name = "Job copy".to_owned();
    job.overrides.mark_defs.insert(id.clone(), copy.clone());
    let mut layout = job.layouts[0].clone();
    layout.marks = vec![model::instance(MarkDefRef::Library { id: id.clone() })];
    let assets = JobAssets {
        job: &job,
        library: spork_library::Library::builtin(),
    };
    let marks = model::set_marks(&layout, &[], &assets).expect("marks");
    // The copy of the job, not the reference another job would resolve to the library.
    assert_eq!(
        marks,
        vec![MarkDefRef::Inline {
            def: Box::new(copy)
        }]
    );
    // Without a copy in the job the reference stays.
    job.overrides.mark_defs.clear();
    let assets = JobAssets {
        job: &job,
        library: spork_library::Library::builtin(),
    };
    assert_eq!(
        model::set_marks(&layout, &[], &assets).expect("marks"),
        vec![MarkDefRef::Library { id }]
    );
}

#[test]
fn a_marks_action_waits_for_the_slices_no_panel_keeps() {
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
    // The job and the layout went from the cache, as they do when no panel wants them.
    let later = Instant::now() + std::time::Duration::from_secs(3600);
    h.state_mut()
        .connection
        .state_mut()
        .store(DocId(1))
        .evict(later);
    probe.clear();
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::new("panel.marks.duplicate"));
    h.run_steps(12);
    let requests = probe.requests();
    assert_eq!(added_marks(&probe).len(), 1, "{requests:?}");
}

#[test]
fn a_waiting_marks_action_goes_when_the_selection_changes() {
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
    let later = Instant::now() + std::time::Duration::from_secs(3600);
    h.state_mut()
        .connection
        .state_mut()
        .store(DocId(1))
        .evict(later);
    probe.clear();
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::new("panel.marks.delete"));
    // Another mark is selected before the slices are back: the delete asked for mark 700 goes.
    select(
        &mut h,
        &probe,
        vec![SelectionItem::Mark {
            layout,
            id: mark(701),
        }],
    );
    h.run_steps(12);
    let requests = probe.requests();
    assert!(
        !requests
            .iter()
            .any(|r| matches!(r, Request::BeginTx { .. } | Request::Dispatch { .. })),
        "{requests:?}"
    );
}

#[test]
fn detaching_a_mark_the_canvas_selected_waits_for_its_library_definition() {
    let mut rec = recording_with_layout("marks-custom");
    let file: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../resources/library/marks/mark.crop.json"
        ))
        .expect("the crop mark of the library"),
    )
    .expect("json");
    let def: spork_model::marks::MarkDef =
        serde_json::from_value(file["mark_def"].clone()).expect("a mark");
    let id = def.id.clone();
    rec.exchanges.push(Exchange {
        request: Request::GetAsset {
            reference: model::StateAssets::mark_ref(&id),
        },
        result: Ok(Response::Asset {
            asset: Box::new(spork_model::Asset::MarkDef(Box::new(def))),
            layer: spork_session::LibraryLayer::Builtin,
        }),
        events: Vec::new(),
    });
    // The marks panel is not open: nothing has asked for the definitions of the list.
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    h.run_steps(6);
    let layout = layout_of(&h);
    // The definition is asked for once the mark is selected (the inspector shows it) or when
    // the detach needs it.
    probe.clear();
    select(
        &mut h,
        &probe,
        vec![SelectionItem::Mark {
            layout,
            id: mark(703),
        }],
    );
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::new("panel.marks.detach"));
    h.run_steps(12);
    let requests = probe.requests();
    assert!(
        requests
            .iter()
            .any(|r| matches!(r, Request::GetAsset { reference } if reference.id == id)),
        "{requests:?}"
    );
    assert!(
        requests
            .iter()
            .any(|r| matches!(r, Request::BeginTx { .. } | Request::Dispatch { .. })),
        "{requests:?}"
    );
}

#[test]
fn show_in_canvas_zooms_to_the_mark_alone_when_slots_are_selected_with_it() {
    let (mut h, probe) = on_marks(recording_with_layout("marks-custom"));
    let layout = layout_of(&h);
    let zoom_of = |h: &Harness<'static, Shell>| {
        h.state()
            .canvases
            .get(&(None, DocId(1)))
            .and_then(|c| c.viewport)
            .expect("a viewport")
            .zoom
    };
    let (id, sheet) = {
        let state = h.state().connection.state();
        let view = state.view(DocId(1)).cloned().unwrap_or_default();
        let store = state.store_of(DocId(1)).expect("a store");
        let Some(SliceData::Sheet { sheet, .. }) = store
            .get(&Slice::Sheet {
                layout,
                index: view.active_sheet,
            })
            .and_then(|e| e.data.as_ref())
        else {
            panic!("no sheet");
        };
        let id = [mark(700), mark(701), mark(703), mark(704)]
            .into_iter()
            .find(|id| model::first_placement(sheet, *id).is_some())
            .expect("a placed mark");
        (id, view.active_sheet)
    };
    let ctx = h.ctx.clone();
    // The zoom to the mark alone.
    select(&mut h, &probe, vec![SelectionItem::Mark { layout, id }]);
    h.state_mut()
        .run(&ctx, &Invocation::new("panel.marks.show_in_canvas"));
    h.run_steps(8);
    let alone = zoom_of(&h);
    h.state_mut().run(&ctx, &Invocation::new("view.zoom_fit"));
    h.run_steps(4);
    // Slots selected beside it: the replacement of the selection has not come back yet.
    let mut items: Vec<SelectionItem> = (0..4)
        .map(|index| SelectionItem::Slot {
            layout,
            sheet,
            slot: spork_model::layout::SlotKey {
                side: spork_geom::Side::Front,
                index,
            },
        })
        .collect();
    items.push(SelectionItem::Mark { layout, id });
    select(&mut h, &probe, items);
    h.state_mut()
        .run(&ctx, &Invocation::new("panel.marks.show_in_canvas"));
    h.run_steps(8);
    let zoomed = zoom_of(&h);
    assert!((zoomed - alone).abs() < 1e-9, "{zoomed} is not {alone}");
}

#[test]
fn a_waiting_marks_action_of_a_further_window_survives_the_frames_of_the_main_window() {
    let docs = [
        tests::doc(1, Some("/jobs/marks.spork"), false, false),
        tests::doc(2, Some("/jobs/other.spork"), false, false),
    ];
    let (mut h, probe) = settings_tests::rig_on_docs(
        recording_with_layout("marks-custom"),
        Lang::En,
        Settings::default(),
        &docs,
    );
    h.run_steps(8);
    let layout = layout_of(&h);
    select(
        &mut h,
        &probe,
        vec![SelectionItem::Mark {
            layout,
            id: mark(700),
        }],
    );
    let later = Instant::now() + std::time::Duration::from_secs(3600);
    h.state_mut()
        .connection
        .state_mut()
        .store(DocId(1))
        .evict(later);
    probe.clear();
    let key = windows::Key::Second {
        doc: DocId(1),
        number: 2,
    };
    let ctx = h.ctx.clone();
    // The main window shows another document; the action is chosen in window 2 of this one.
    h.state_mut().active = Some(DocId(2));
    h.state_mut()
        .run_in(&ctx, &key, &Invocation::new("panel.marks.duplicate"));
    // Frames of the main window while the slices are on their way.
    h.run_steps(6);
    // The next frame of window 2 runs it.
    h.state_mut()
        .run_in(&ctx, &key, &Invocation::new("view.zoom_fit"));
    h.run_steps(2);
    h.state_mut()
        .run_in(&ctx, &key, &Invocation::new("view.zoom_fit"));
    h.run_steps(2);
    let requests = probe.requests();
    assert_eq!(added_marks(&probe).len(), 1, "{requests:?}");
}
