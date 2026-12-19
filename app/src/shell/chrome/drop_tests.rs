// SPDX-License-Identifier: GPL-3.0-or-later

//! Drops on the sheet and the swap of two slots (spec `ui/canvas` 11, tests 11 and 12): pages
//! that a panel carries go to the slot under the pointer or to all selected ones, files of the
//! system become sources of the job, and assets of the library change what they stand for. A
//! drop is one request and nothing else; where it means nothing, nothing is sent.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{CursorIcon, DragAndDrop, Event, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use spork_canvas::gesture::{Hint, Preview};
use spork_canvas::payload::DragPayload;
use spork_geom::Side;
use spork_i18n::Lang;
use spork_model::layout::SlotKey;
use spork_model::{AssetId, AssetKind, AssetRef, PageId, PartId};
use spork_session::{
    Command, DocId, Request, Response, Settings, Slice, SliceData, TaskSpec, Tool,
};
use uuid::Uuid;

use super::gesture_tests::{commands, drag, use_tool};
use super::menu_tests::{
    a_point_of_the_paper, at, canvas, centre_of_slot, key, scene, select, shown, slot_item,
};
use super::settings_tests::{Probe, rig_on};
use super::tests::recording_with_layout;
use super::*;

fn pages(n: u128) -> Vec<PageId> {
    (1..=n).map(|i| PageId::from(Uuid::from_u128(i))).collect()
}

/// A panel carries `payload` and the pointer is over `pos`: what the frames in between draw.
fn hold(h: &mut Harness<'static, Shell>, payload: DragPayload, pos: Pos2) {
    DragAndDrop::set_payload(&h.ctx, payload);
    h.event(Event::PointerMoved(pos));
    h.run_steps(2);
}

/// The button of the drag goes up over `pos` (the toolkit would send `PointerGone` after
/// that; a window system does not, so the test does not either).
fn release(h: &mut Harness<'static, Shell>, pos: Pos2) {
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(3);
}

/// Pages and slots of every `assign_pages` the session was asked for.
fn assigned(probe: &Probe) -> Vec<(Vec<PageId>, Vec<SlotKey>)> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::AssignPages { pages, targets, .. } => Some((pages, targets)),
            _ => None,
        })
        .collect()
}

/// The two slots of every `swap_slots` the session was asked for.
fn swapped(probe: &Probe) -> Vec<(SlotKey, SlotKey)> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::SwapSlots { a, b, .. } => Some((a, b)),
            _ => None,
        })
        .collect()
}

/// The rectangles the preview marks as targets, and the side they are on.
fn marked(h: &Harness<'static, Shell>) -> Option<(Side, Vec<spork_geom::Rect>)> {
    match canvas(h).gestures.preview() {
        Some(Preview::DropTargets { side, slots }) => Some((*side, slots.clone())),
        _ => None,
    }
}

// --- Pages (test 11) ---------------------------------------------------------------------------

#[test]
fn pages_held_over_a_slot_mark_it_and_pages_dropped_on_it_are_assigned() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    let carried = pages(2);
    let over = centre_of_slot(&h, 1);
    hold(&mut h, DragPayload::Pages(carried.clone()), over);
    let (side, slots) = marked(&h).expect("the target is marked");
    assert_eq!(side, Side::Front);
    assert_eq!(slots, vec![scene(&h).slots[1].trim]);
    assert_eq!(canvas(&h).gestures.hint(), Some(Hint::Assign));
    assert!(assigned(&probe).is_empty(), "holding sends nothing");

    release(&mut h, over);
    assert_eq!(assigned(&probe), vec![(carried, vec![key(1)])]);
    assert!(marked(&h).is_none(), "the marks are taken down");
    assert!(!DragAndDrop::has_any_payload(&h.ctx));
}

#[test]
fn pages_dropped_on_a_selected_slot_go_to_all_selected_ones_in_selection_order() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    let items = vec![slot_item(&h, 2), slot_item(&h, 0), slot_item(&h, 3)];
    select(&mut h, &probe, items);
    probe.clear();
    let carried = pages(3);
    let over = centre_of_slot(&h, 0);
    hold(&mut h, DragPayload::Pages(carried.clone()), over);
    let (_, slots) = marked(&h).expect("the targets are marked");
    let expected: Vec<_> = [2, 0, 3].map(|i| scene(&h).slots[i].trim).to_vec();
    assert_eq!(slots, expected, "in the order of the selection");

    release(&mut h, over);
    assert_eq!(
        assigned(&probe),
        vec![(carried, vec![key(2), key(0), key(3)])]
    );
}

#[test]
fn pages_dropped_on_a_slot_that_is_not_selected_go_to_that_slot_alone() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    let items = vec![slot_item(&h, 2), slot_item(&h, 3)];
    select(&mut h, &probe, items);
    probe.clear();
    let carried = pages(1);
    let over = centre_of_slot(&h, 0);
    hold(&mut h, DragPayload::Pages(carried.clone()), over);
    release(&mut h, over);
    assert_eq!(assigned(&probe), vec![(carried, vec![key(0)])]);
}

#[test]
fn pages_dropped_beside_the_slots_send_nothing() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    let beside = at(&h, a_point_of_the_paper(&h));
    hold(&mut h, DragPayload::Pages(pages(2)), beside);
    assert!(marked(&h).is_none());
    release(&mut h, beside);
    assert!(assigned(&probe).is_empty());
    assert!(!DragAndDrop::has_any_payload(&h.ctx), "the drop is over");
}

#[test]
fn a_drag_that_leaves_the_sheet_takes_the_marks_down() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    let over = centre_of_slot(&h, 0);
    hold(&mut h, DragPayload::Pages(pages(1)), over);
    assert!(marked(&h).is_some());
    // Over the rulers there is no drop on the sheet.
    let area = canvas(&h).area.expect("the surface was drawn");
    h.event(Event::PointerMoved(Pos2::new(
        area.min.x - 4.0,
        area.min.y + 40.0,
    )));
    h.run_steps(2);
    assert!(marked(&h).is_none());
    assert!(assigned(&probe).is_empty());
}

#[test]
fn a_ganged_or_tiled_sheet_takes_no_pages_and_says_so() {
    for name in ["gang-mixed", "tiling-poster"] {
        let (mut h, probe) = shown(name);
        let slot = scene(&h).slots.first().expect("a slot").trim.center();
        let over = at(&h, slot);
        hold(&mut h, DragPayload::Pages(pages(2)), over);
        assert_eq!(
            canvas(&h).gestures.hint(),
            Some(Hint::AssignImpossible),
            "{name}"
        );
        assert_eq!(
            canvas(&h).drops.cursor(),
            Some(CursorIcon::NotAllowed),
            "{name}"
        );
        assert!(marked(&h).is_none(), "{name}");
        release(&mut h, over);
        assert!(assigned(&probe).is_empty(), "{name}");
    }
}

// --- Swapping (test 12) ------------------------------------------------------------------------

#[test]
fn a_slot_dragged_onto_another_with_the_tool_assign_swaps_their_pages() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    use_tool(&mut h, &probe, Tool::Assign);
    let (from, to) = (centre_of_slot(&h, 0), centre_of_slot(&h, 3));
    drag(&mut h, from, to, 4);
    assert_eq!(swapped(&probe), vec![(key(0), key(3))]);
    assert!(commands(&probe).is_empty(), "no single page was set");
}

#[test]
fn the_command_swaps_exactly_two_selected_slots() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    let run = |h: &mut Harness<'static, Shell>| {
        let ctx = h.ctx.clone();
        h.state_mut()
            .run(&ctx, &Invocation::new("sheet.slots.swap"));
        h.run_steps(3);
    };

    let items = vec![slot_item(&h, 3), slot_item(&h, 1)];
    select(&mut h, &probe, items);
    probe.clear();
    run(&mut h);
    assert_eq!(swapped(&probe), vec![(key(3), key(1))]);

    // One slot or three: the command is not available, so nothing is sent.
    for chosen in [vec![1], vec![0, 1, 2]] {
        let items = chosen.iter().map(|i| slot_item(&h, *i)).collect();
        select(&mut h, &probe, items);
        probe.clear();
        run(&mut h);
        assert!(swapped(&probe).is_empty(), "{chosen:?}");
    }
}

#[test]
fn a_ganged_sheet_does_not_swap() {
    let (mut h, probe) = shown("gang-mixed");
    let items = vec![slot_item(&h, 0), slot_item(&h, 1)];
    select(&mut h, &probe, items);
    probe.clear();
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::new("sheet.slots.swap"));
    h.run_steps(3);
    assert!(swapped(&probe).is_empty());
    assert_eq!(canvas(&h).gestures.hint(), Some(Hint::AssignImpossible));
}

// --- Files of the system (test 11) -------------------------------------------------------------

#[derive(Debug)]
struct File(PathBuf);

impl egui::DroppedFile for File {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        Err("the test has no file".to_owned())
    }
}

pub(super) fn drop_files(h: &mut Harness<'static, Shell>, paths: &[&str]) {
    let raw = h.input_mut();
    raw.dropped_files = paths
        .iter()
        .map(|p| Arc::new(File(PathBuf::from(p))) as egui::DroppedFileHandle)
        .collect();
    h.run_steps(3);
}

fn started(probe: &Probe) -> Vec<TaskSpec> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::StartTask { task } => Some(*task),
            _ => None,
        })
        .collect()
}

#[test]
fn pdfs_and_images_dropped_on_the_sheet_are_added_to_the_job() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    h.event(Event::PointerMoved(centre_of_slot(&h, 0)));
    h.run_steps(2);
    drop_files(&mut h, &["/in/a.pdf", "/in/notes.txt", "/in/Photo.PNG"]);
    let tasks = started(&probe);
    assert_eq!(tasks.len(), 1, "{tasks:?}");
    match &tasks[0] {
        TaskSpec::AddSources {
            doc,
            files,
            part,
            at,
            ..
        } => {
            assert_eq!(*doc, DocId(1));
            assert_eq!(files, &["/in/a.pdf", "/in/Photo.PNG"]);
            assert_eq!(*at, None, "at the end");
            assert!(part.is_some(), "the pages go to a part of the layout");
        }
        other => panic!("{other:?}"),
    }
}

/// The recording of `name` where the layout places `parts`.
fn shown_with_parts(name: &str, parts: &[PartId]) -> (Harness<'static, Shell>, Probe) {
    let mut rec = recording_with_layout(name);
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Layout { layout },
            ..
        }) = &mut exchange.result
        {
            layout.parts = parts.to_vec();
        }
    }
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    h.run_steps(8);
    probe.clear();
    (h, probe)
}

/// The part every source dropped on the sheet is added to.
fn part_of_the_drop(h: &mut Harness<'static, Shell>, probe: &Probe) -> Option<PartId> {
    h.event(Event::PointerMoved(centre_of_slot(h, 0)));
    h.run_steps(2);
    drop_files(h, &["/in/a.pdf"]);
    match started(probe).as_slice() {
        [TaskSpec::AddSources { part, .. }] => *part,
        other => panic!("{other:?}"),
    }
}

#[test]
fn files_dropped_on_the_sheet_are_added_to_the_first_part_of_its_layout() {
    let parts = [
        PartId::from(Uuid::from_u128(0xA1)),
        PartId::from(Uuid::from_u128(0xA2)),
    ];
    let (mut h, probe) = shown_with_parts("nup-2x2-duplex", &parts);
    assert_eq!(part_of_the_drop(&mut h, &probe), Some(parts[0]));
}

#[test]
fn files_dropped_on_a_layout_without_parts_leave_the_part_to_the_session() {
    let (mut h, probe) = shown_with_parts("nup-2x2-duplex", &[]);
    assert_eq!(part_of_the_drop(&mut h, &probe), None);
}

#[test]
fn files_that_are_neither_sources_nor_documents_do_nothing() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    h.event(Event::PointerMoved(centre_of_slot(&h, 0)));
    h.run_steps(2);
    drop_files(&mut h, &["/in/notes.txt", "/in/archive.zip"]);
    assert!(started(&probe).is_empty());
    assert!(h.state().toasts().is_empty());
}

#[test]
fn files_dropped_beside_the_surface_do_nothing() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    let area = canvas(&h).area.expect("the surface was drawn");
    h.event(Event::PointerMoved(Pos2::new(
        area.min.x - 4.0,
        area.min.y + 40.0,
    )));
    h.run_steps(2);
    drop_files(&mut h, &["/in/a.pdf"]);
    assert!(started(&probe).is_empty());
}

#[test]
fn a_job_dropped_on_the_sheet_is_opened_not_added() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    h.event(Event::PointerMoved(centre_of_slot(&h, 0)));
    h.run_steps(2);
    drop_files(&mut h, &["/jobs/other.spork"]);
    assert!(started(&probe).is_empty(), "not a source");
    // The job is opened by the session, as `file.open` with this path does.
    let opened: Vec<_> = probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::Open { path, .. } => Some(path),
            _ => None,
        })
        .collect();
    assert_eq!(opened, ["/jobs/other.spork"]);
}

#[test]
fn files_held_over_the_surface_show_the_frame_and_leaving_takes_it_away() {
    let (mut h, _probe) = shown("nup-2x2-duplex");
    assert!(!canvas(&h).drops.files_over());
    h.event(Event::PointerMoved(centre_of_slot(&h, 0)));
    h.run_steps(2);
    h.input_mut().hovered_files = vec![egui::HoveredFile {
        path: Some(PathBuf::from("/in/a.pdf")),
        mime: String::new(),
    }];
    h.run_steps(2);
    assert!(canvas(&h).drops.files_over());
    h.input_mut().hovered_files = Vec::new();
    h.run_steps(2);
    assert!(!canvas(&h).drops.files_over());
}

// --- Assets of the library (test 11) -----------------------------------------------------------

fn asset(kind: AssetKind, id: &str) -> DragPayload {
    DragPayload::Asset(AssetRef::new(kind, AssetId::new(id).expect("an id")))
}

/// Carries `payload` over the first slot, drops it there and gives the commands that went out.
fn drop_asset(
    h: &mut Harness<'static, Shell>,
    probe: &Probe,
    payload: DragPayload,
) -> Vec<Command> {
    probe.clear();
    let over = centre_of_slot(h, 0);
    hold(h, payload, over);
    release(h, over);
    commands(probe)
}

/// The pointer and the value of a `SetProperty`.
fn set_property(command: &Command) -> (&spork_model::EntityPath, &str, &serde_json::Value) {
    match command {
        Command::SetProperty { path, value } => (&path.target, path.pointer.as_str(), value),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_press_dropped_on_the_sheet_becomes_the_press_of_the_layout() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    let sent = drop_asset(&mut h, &probe, asset(AssetKind::Press, "offset-a"));
    assert_eq!(sent.len(), 1, "{sent:?}");
    let (target, pointer, value) = set_property(&sent[0]);
    assert!(matches!(target, spork_model::EntityPath::Layout { .. }));
    assert_eq!(pointer, "/sheet/press");
    assert_eq!(value, &serde_json::json!("offset-a"));
}

#[test]
fn a_paper_dropped_on_the_sheet_becomes_the_paper_of_the_layout() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    let sent = drop_asset(&mut h, &probe, asset(AssetKind::Paper, "paper.coated-135"));
    assert_eq!(sent.len(), 1, "{sent:?}");
    let (target, pointer, value) = set_property(&sent[0]);
    assert!(matches!(target, spork_model::EntityPath::Layout { .. }));
    assert_eq!(pointer, "/sheet/paper");
    assert_eq!(value, &serde_json::json!("paper.coated-135"));
}

/// An output profile brings its settings: the session is asked for the profile, and its output
/// (naming the profile) and exports go to the job in one transaction.
#[test]
fn an_output_profile_dropped_on_the_sheet_gives_the_job_its_settings() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    drop_asset(
        &mut h,
        &probe,
        asset(AssetKind::OutputProfile, "output.pdf-x4"),
    );
    h.run_steps(6);
    let sent = commands(&probe);
    assert!(
        probe
            .requests()
            .iter()
            .any(|r| matches!(r, Request::BeginTx { .. })),
        "{:?}",
        probe.requests()
    );
    assert_eq!(sent.len(), 2, "{sent:?}");
    let (target, pointer, output) = set_property(&sent[0]);
    assert!(matches!(target, spork_model::EntityPath::Job));
    assert_eq!(pointer, "/output");
    assert_eq!(output["profile"], serde_json::json!("output.pdf-x4"));
    let (target, pointer, _) = set_property(&sent[1]);
    assert!(matches!(target, spork_model::EntityPath::Job));
    assert_eq!(pointer, "/exports");
}

#[test]
fn a_sheet_format_dropped_on_the_sheet_sets_its_size_as_fixed() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    let sent = drop_asset(&mut h, &probe, asset(AssetKind::SheetFormat, "format.b2"));
    // The session is asked for the format first; its size is what goes into the layout.
    assert!(
        probe
            .requests()
            .iter()
            .any(|r| matches!(r, Request::GetAsset { .. })),
        "{:?}",
        probe.requests()
    );
    assert_eq!(sent.len(), 1, "{sent:?}");
    let (target, pointer, value) = set_property(&sent[0]);
    assert!(matches!(target, spork_model::EntityPath::Layout { .. }));
    assert_eq!(pointer, "/sheet/sheet_size");
    assert_eq!(value["kind"], "fixed");
    assert!(
        value["size"].is_object() || value["size"].is_array(),
        "{value}"
    );
}

#[test]
fn a_mark_set_dropped_on_the_sheet_is_appended_to_those_of_the_job() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    let sent = drop_asset(&mut h, &probe, asset(AssetKind::MarkSet, "extra-set"));
    assert_eq!(sent.len(), 1, "{sent:?}");
    let (target, pointer, value) = set_property(&sent[0]);
    assert!(matches!(target, spork_model::EntityPath::Job));
    assert_eq!(pointer, "/mark_sets");
    let sets = value.as_array().expect("a list");
    assert_eq!(
        sets.last(),
        Some(&serde_json::json!("extra-set")),
        "{sets:?}"
    );

    // The set the job has already is not added a second time.
    let had = sets[0].as_str().map(str::to_owned);
    if sets.len() > 1
        && let Some(had) = had
    {
        let again = drop_asset(&mut h, &probe, asset(AssetKind::MarkSet, &had));
        assert!(again.is_empty(), "{again:?}");
    }
}

#[test]
fn a_mark_set_is_appended_to_the_list_the_job_had_when_it_was_read() {
    // Another drop, another window or an undo between the read and the write would otherwise
    // lose what it added: the list is a copy of the one that was read.
    let (mut h, probe) = shown("nup-2x2-duplex");
    let read_at = recording_with_layout("nup-2x2-duplex")
        .exchanges
        .iter()
        .find_map(|e| match (&e.request, &e.result) {
            (
                Request::GetSlice {
                    slice: Slice::Job, ..
                },
                Ok(Response::Slice { revision, .. }),
            ) => Some(*revision),
            _ => None,
        })
        .expect("the job slice");
    let sent = drop_asset(&mut h, &probe, asset(AssetKind::MarkSet, "extra-set"));
    assert_eq!(sent.len(), 1, "{sent:?}");
    let revisions: Vec<Option<u64>> = probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::Dispatch { if_revision, .. } => Some(if_revision),
            _ => None,
        })
        .collect();
    assert_eq!(
        revisions,
        [Some(read_at)],
        "the write names the revision of the read, so a change in between is refused as stale"
    );
}

#[test]
fn a_mark_definition_dropped_on_the_sheet_places_a_mark_where_it_lands() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    let sent = drop_asset(&mut h, &probe, asset(AssetKind::MarkDef, "crop-marks"));
    let added: Vec<_> = sent
        .iter()
        .filter(|c| matches!(c, Command::AddMark { .. }))
        .collect();
    assert_eq!(added.len(), 1, "{sent:?}");
}

#[test]
fn a_fold_scheme_has_no_meaning_on_the_sheet_and_the_pointer_says_so() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    probe.clear();
    let over = centre_of_slot(&h, 0);
    hold(&mut h, asset(AssetKind::FoldScheme, "fold.z"), over);
    assert_eq!(canvas(&h).drops.cursor(), Some(CursorIcon::NotAllowed));
    release(&mut h, over);
    assert!(commands(&probe).is_empty());
    assert!(
        !probe
            .requests()
            .iter()
            .any(|r| matches!(r, Request::GetAsset { .. } | Request::GetSlice { .. })),
        "{:?}",
        probe.requests()
    );
    assert!(!DragAndDrop::has_any_payload(&h.ctx));
}

#[test]
fn nothing_is_dropped_into_a_running_gesture() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    use_tool(&mut h, &probe, Tool::Assign);
    let (from, to) = (centre_of_slot(&h, 0), centre_of_slot(&h, 1));
    // The press of a gesture is down while a payload is carried over the same surface.
    h.event(Event::PointerMoved(from));
    h.step();
    h.event(Event::PointerButton {
        pos: from,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    DragAndDrop::set_payload(&h.ctx, DragPayload::Pages(pages(1)));
    h.event(Event::PointerMoved(to));
    h.run_steps(2);
    assert!(marked(&h).is_none(), "a gesture runs");
    assert!(assigned(&probe).is_empty());
    DragAndDrop::clear_payload(&h.ctx);
}

#[test]
fn files_dropped_on_an_open_menu_do_not_reach_the_sheet() {
    // A menu lies over the sheet: the file that is dropped on it is not meant for the sheet.
    let (mut h, probe) = shown("nup-2x2-duplex");
    let items = vec![slot_item(&h, 0)];
    select(&mut h, &probe, items);
    let pos = centre_of_slot(&h, 0);
    h.event(Event::PointerMoved(pos));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(2);
    assert!(canvas(&h).menu.is_open());
    probe.clear();
    let over_the_menu = pos + egui::vec2(12.0, 12.0);
    h.event(Event::PointerMoved(over_the_menu));
    h.run_steps(2);
    drop_files(&mut h, &["/in/a.pdf"]);
    assert!(started(&probe).is_empty(), "{:?}", started(&probe));
    assert!(!canvas(&h).drops.files_over(), "no frame is drawn either");
}

#[test]
fn files_dropped_on_the_open_field_of_a_dimension_do_not_reach_the_sheet() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    h.run_steps(2);
    let label = canvas(&h)
        .dimensions
        .labels()
        .iter()
        .find(|l| l.dimension.editable)
        .expect("an editable dimension")
        .clone();
    h.state_mut()
        .canvases
        .get_mut(&(None, DocId(1)))
        .expect("a canvas")
        .dimensions
        .open(label.side, label.dimension.kind);
    h.run_steps(3);
    assert!(canvas(&h).dimensions.is_editing());
    probe.clear();
    // Under the label the field comes up.
    let over_the_field = label.rect.left_bottom() + egui::vec2(8.0, 10.0);
    h.event(Event::PointerMoved(over_the_field));
    h.run_steps(2);
    drop_files(&mut h, &["/in/a.pdf"]);
    assert!(started(&probe).is_empty(), "{:?}", started(&probe));
    assert!(!canvas(&h).drops.files_over());
}
