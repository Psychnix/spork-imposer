// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the structure panel in the shell (`docs/specs/ui/panels-core.md` 6.7): the tree of a
//! job, what a node sends, how the canvas opens the tree down to its selection, the eye and the
//! lock, and the use of the tree with the keyboard alone.

use egui::{Event, Key, Modifiers, PointerButton, Pos2, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use spork_geom::Side;
use spork_i18n::Lang;
use spork_model::{EntityPath, LayoutId, PropertyPath};
use spork_session::{
    Command, DocId, Exchange, Recording, Request, Response, SelectMode, SelectionItem, Settings,
    Slice, SliceData, ViewChange,
};

use super::settings_tests::{Probe, rig_on, rig_with_data};
use super::tests::{recording, recording_with_layouts};
use super::*;
use crate::canvas::flags::{Flag, Item};

/// The shell of a recording on the workspace "Impose" with the structure panel in front.
fn on_structure(rec: Recording) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "impose" })),
    );
    h.run_steps(6);
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": "structure" })),
    );
    h.run_steps(10);
    (h, probe)
}

/// The accessible names of the rows of the tree.
fn rows(h: &Harness<'static, Shell>) -> Vec<String> {
    h.query_all_by_role(Role::TreeItem)
        .filter_map(|node| node.accesskit_node().label())
        .collect()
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

fn press(h: &mut Harness<'static, Shell>, key: Key) {
    h.key_press(key);
    h.run_steps(4);
}

fn press_with(h: &mut Harness<'static, Shell>, modifiers: Modifiers, key: Key) {
    h.key_press_modifiers(modifiers, key);
    h.run_steps(4);
}

/// What `update_view` was asked to do so far.
fn changes(probe: &Probe) -> Vec<ViewChange> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::UpdateView { change, .. } => Some(change),
            _ => None,
        })
        .collect()
}

#[test]
fn a_book_has_a_row_per_part_and_a_layout_below_each_and_no_product_level() {
    let (h, _probe) = on_structure(recording_with_layouts("book-perfect-cover"));
    let names = rows(&h);
    assert!(
        !names.iter().any(|name| name.starts_with("Product")),
        "one product has no level of its own: {names:?}"
    );
    let at = |start: &str| {
        names
            .iter()
            .position(|name| name.starts_with(start))
            .unwrap_or_else(|| panic!("no row {start:?} in {names:?}"))
    };
    let (job, inner, cover) = (at("Job"), at("Inhalt"), at("Umschlag"));
    assert_eq!(job, 0);
    // Every part has its layout directly below and the sheets of that layout after it.
    assert!(names[inner + 1].starts_with("Layout"), "{names:?}");
    assert!(names[cover + 1].starts_with("Layout"), "{names:?}");
    assert!(names[inner].contains("128 pages"), "{names:?}");
    assert!(names[cover].contains("4 pages"), "{names:?}");
    assert!(
        names[inner + 2].starts_with("Sheet 2 ·"),
        "the sheets of the content come after its layout: {names:?}"
    );
}

#[test]
fn a_gang_has_the_product_level_and_its_layout_stands_under_several_parts() {
    let (h, _probe) = on_structure(recording_with_layouts("gang-mixed"));
    let names = rows(&h);
    // The product of the cover sheet and one for each of the three jobs.
    assert_eq!(
        names
            .iter()
            .filter(|name| name.starts_with("Product"))
            .count(),
        4,
        "{names:?}"
    );
    let shared = names
        .iter()
        .position(|name| name == "Layouts for several parts")
        .unwrap_or_else(|| panic!("{names:?}"));
    assert!(names[shared + 1].starts_with("Layout"), "{names:?}");
    // The parts of the products have no layout of their own: the gang layout is shared.
    let parts: Vec<_> = names.iter().filter(|name| name.contains(" · ")).collect();
    assert!(parts.len() >= 3, "{names:?}");
}

#[test]
fn a_job_without_parts_says_so() {
    let (h, _probe) = on_structure(recording("empty"));
    h.get_by_label("No parts and layouts yet.");
    assert!(rows(&h).is_empty());
}

/// The slots of the sheet `index` of the first layout, as the session sent them.
fn slots_of(
    h: &Harness<'static, Shell>,
    index: u32,
    side: Side,
) -> (LayoutId, Vec<spork_model::layout::SlotKey>) {
    let store = h
        .state()
        .connection
        .state()
        .store_of(DocId(1))
        .expect("the store");
    let entry = store
        .entries()
        .iter()
        .find(|e| matches!(&e.slice, Slice::Sheet { index: i, .. } if *i == index))
        .expect("the sheet");
    let Slice::Sheet { layout, .. } = &entry.slice else {
        unreachable!()
    };
    let Some(SliceData::Sheet { sheet, .. }) = &entry.data else {
        panic!("the sheet is not loaded");
    };
    let surface = match side {
        Side::Front => Some(&sheet.front),
        Side::Back => sheet.back.as_ref(),
    }
    .expect("the side");
    (*layout, surface.placements.iter().map(|p| p.slot).collect())
}

/// Opens the sheet 1, its front and its first slot with the keys and leaves the focus on the slot.
fn down_to_the_first_slot(h: &mut Harness<'static, Shell>) {
    focus(h, "Sheet 1");
    for _ in 0..4 {
        press(h, Key::ArrowRight);
    }
}

#[test]
fn a_slot_node_selects_the_slot_and_a_sheet_or_side_node_shows_it() {
    let (mut h, probe) = on_structure(recording_with_layouts("booklet-saddle-16"));
    focus(&mut h, "Sheet 1");
    probe.clear();
    press(&mut h, Key::Enter);
    let (layout, front) = slots_of(&h, 0, Side::Front);
    assert_eq!(
        changes(&probe),
        vec![ViewChange::Show {
            layout,
            sheet: 0,
            side: Side::Front
        }]
    );
    down_to_the_first_slot(&mut h);
    probe.clear();
    press(&mut h, Key::Enter);
    assert_eq!(
        changes(&probe),
        vec![ViewChange::Select {
            items: vec![SelectionItem::Slot {
                layout,
                sheet: 0,
                slot: front[0],
            }],
            mode: SelectMode::Replace,
        }]
    );
    // The back is a node of its own: it shows the back of the sheet.
    focus(&mut h, "Back of sheet 1");
    probe.clear();
    press(&mut h, Key::Enter);
    assert_eq!(
        changes(&probe),
        vec![ViewChange::Show {
            layout,
            sheet: 0,
            side: Side::Back
        }]
    );
}

#[test]
fn the_tree_opens_down_to_the_selection_when_the_canvas_changes_it() {
    let (mut h, probe) = on_structure(recording_with_layouts("booklet-saddle-16"));
    // Sheet 2 is loaded by the strip; its slots are not rows while the sheet is closed.
    assert!(!rows(&h).iter().any(|name| name.starts_with("Slot")));
    let (layout, back) = slots_of(&h, 1, Side::Back);
    let mut view = h
        .state()
        .connection
        .state()
        .view(DocId(1))
        .expect("a view")
        .clone();
    view.selection = vec![SelectionItem::Slot {
        layout,
        sheet: 1,
        slot: back[1],
    }];
    probe.view_changed(DocId(1), view);
    h.run_steps(8);
    let names = rows(&h);
    let slot = format!("Slot {}", back[1].index + 1);
    let at = names
        .iter()
        .position(|name| name.starts_with(&slot) && name.ends_with("Back of sheet 2"))
        .unwrap_or_else(|| panic!("the slot is not a row: {names:?}"));
    assert!(
        names[..at].contains(&"Back of sheet 2".to_owned()),
        "{names:?}"
    );
    let node = h.get_by_role_and_label(Role::TreeItem, &names[at]);
    assert_eq!(node.accesskit_node().is_selected(), Some(true));
    // The tree does not take the focus from where the user is.
    assert!(
        !h.query_all_by_role(Role::TreeItem)
            .any(|node| node.accesskit_node().is_focused())
    );
}

#[test]
fn the_keys_move_open_close_and_jump_through_the_tree() {
    let (mut h, probe) = on_structure(recording_with_layouts("book-perfect-cover"));
    focus(&mut h, "Job");
    let at = |h: &Harness<'static, Shell>| {
        h.query_all_by_role(Role::TreeItem)
            .find(|node| node.accesskit_node().is_focused())
            .and_then(|node| node.accesskit_node().label())
    };
    press(&mut h, Key::ArrowDown);
    assert_eq!(
        at(&h).as_deref().map(|n| n.starts_with("Inhalt")),
        Some(true)
    );
    press(&mut h, Key::ArrowDown);
    assert!(at(&h).unwrap().starts_with("Layout"), "{:?}", at(&h));
    // Left closes an open node first and then goes to the parent.
    press(&mut h, Key::ArrowLeft);
    assert!(
        !rows(&h).iter().any(|name| name.starts_with("Sheet 2")),
        "the layout is closed: {:?}",
        rows(&h)
    );
    press(&mut h, Key::ArrowLeft);
    assert!(at(&h).unwrap().starts_with("Inhalt"), "{:?}", at(&h));
    // Space opens and closes without selecting anything.
    probe.clear();
    let open = rows(&h).len();
    press(&mut h, Key::Space);
    let closed = rows(&h).len();
    assert!(closed < open, "the part is closed: {:?}", rows(&h));
    press(&mut h, Key::Space);
    assert_eq!(rows(&h).len(), open);
    assert!(changes(&probe).is_empty(), "{:?}", probe.requests());
    // End and Home go to the first and the last row, a letter to the next row that starts with it.
    press(&mut h, Key::End);
    assert!(at(&h).unwrap().starts_with("Sheet"), "{:?}", at(&h));
    press(&mut h, Key::Home);
    assert!(at(&h).unwrap().starts_with("Job"), "{:?}", at(&h));
    h.key_press(Key::U);
    h.event(Event::Text("u".to_owned()));
    h.run_steps(4);
    assert!(at(&h).unwrap().starts_with("Umschlag"), "{:?}", at(&h));
    // Enter selects the part.
    probe.clear();
    press(&mut h, Key::Enter);
    assert!(
        matches!(
            changes(&probe).as_slice(),
            [ViewChange::Select {
                mode: SelectMode::Replace,
                items
            }] if matches!(items.as_slice(), [SelectionItem::Part { .. }])
        ),
        "{:?}",
        changes(&probe)
    );
}

/// The recording with 500 sheets and a layout for them (the recording has none of its own): the
/// layout of another job, given the id the sheets belong to, and no parts, so it hangs below
/// "Shared".
fn long_job() -> Recording {
    let mut rec = recording("large-500-sheets");
    let donor = recording_with_layouts("book-perfect-cover");
    let (revision, mut layout) = donor
        .exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice {
                revision,
                data: SliceData::Layout { layout },
            }) => Some((*revision, (**layout).clone())),
            _ => None,
        })
        .expect("a layout");
    layout.id = LayoutId::from(uuid::Uuid::from_u128(0x64));
    layout.parts.clear();
    rec.exchanges.push(Exchange {
        request: Request::GetSlice {
            doc: DocId(1),
            slice: Slice::Layout { id: layout.id },
        },
        result: Ok(Response::Slice {
            revision,
            data: SliceData::Layout {
                layout: Box::new(layout),
            },
        }),
        events: Vec::new(),
    });
    rec
}

/// The book with a second layout that came out without a sheet: the layout list of the job names
/// it and its slice is there, but no sheet belongs to it.
fn job_with_a_layout_without_sheets() -> Recording {
    let mut rec = recording_with_layouts("book-perfect-cover");
    let spare = LayoutId::from(uuid::Uuid::from_u128(0x2A0));
    let (revision, mut layout) = rec
        .exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice {
                revision,
                data: SliceData::Layout { layout },
            }) => Some((*revision, (**layout).clone())),
            _ => None,
        })
        .expect("a layout");
    layout.id = spare;
    layout.name = "Spare".to_owned();
    layout.parts.clear();
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Layouts { layouts },
            ..
        }) = &mut exchange.result
        {
            layouts.push(spare);
        }
    }
    rec.exchanges.push(Exchange {
        request: Request::GetSlice {
            doc: DocId(1),
            slice: Slice::Layout { id: spare },
        },
        result: Ok(Response::Slice {
            revision,
            data: SliceData::Layout {
                layout: Box::new(layout),
            },
        }),
        events: Vec::new(),
    });
    rec
}

#[test]
fn a_layout_without_sheets_has_its_row_in_the_tree() {
    // A layout that came out without a sheet (the sheet size is too small, say) is the one the
    // user has to find and change: the tree takes the layouts from the layout list of the job, not
    // from the sheets.
    let (h, _probe) = on_structure(job_with_a_layout_without_sheets());
    let names = rows(&h);
    let spare = names
        .iter()
        .position(|name| name.contains("Spare"))
        .unwrap_or_else(|| panic!("no row of the layout without sheets in {names:?}"));
    assert!(names[spare].starts_with("Layout"), "{names:?}");
    let shared = names
        .iter()
        .position(|name| name == "Layouts for several parts")
        .unwrap_or_else(|| panic!("{names:?}"));
    assert!(shared < spare, "{names:?}");
}

#[test]
fn end_in_a_long_tree_scrolls_to_the_last_row_and_focuses_it() {
    // The scroll offset of the reveal has to count the spacing between the rows, as the list
    // does: with 500 sheets in the tree a row is lost by a few pixels each, and the target would
    // lie far outside the rows that are drawn.
    let (mut h, _probe) = on_structure(long_job());
    focus(&mut h, "Job");
    press(&mut h, Key::End);
    h.run_steps(4);
    let focused: Vec<String> = h
        .query_all_by_role(Role::TreeItem)
        .filter(|node| node.accesskit_node().is_focused())
        .filter_map(|node| node.accesskit_node().label())
        .collect();
    assert!(
        focused.iter().any(|name| name.starts_with("Sheet 500")),
        "{focused:?}"
    );
}

#[test]
fn f2_renames_a_layout_with_a_property_change_and_a_sheet_has_no_name_to_change() {
    let (mut h, probe) = on_structure(recording_with_layouts("booklet-saddle-16"));
    focus(&mut h, "Sheet 1");
    probe.clear();
    press(&mut h, Key::F2);
    assert!(
        !probe
            .requests()
            .iter()
            .any(|request| matches!(request, Request::Dispatch { .. }))
    );
    focus(&mut h, "Layout");
    press(&mut h, Key::F2);
    h.run_steps(3);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run_steps(2);
    h.event(Event::Text("Umschlag innen".to_owned()));
    h.run_steps(3);
    probe.clear();
    press(&mut h, Key::Enter);
    let layout = slots_of(&h, 0, Side::Front).0;
    let sent: Vec<_> = probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::Dispatch { command, .. } => Some(command),
            _ => None,
        })
        .collect();
    assert_eq!(
        sent,
        vec![Command::SetProperty {
            path: PropertyPath {
                target: EntityPath::Layout { id: layout },
                pointer: "/name".to_owned(),
            },
            value: json!("Umschlag innen"),
        }]
    );
}

/// The row of `start` takes the focus and the key with the control key goes to it.
fn flag(h: &mut Harness<'static, Shell>, start: &str, key: Key) {
    focus(h, start);
    press_with(h, Modifiers::COMMAND, key);
}

#[test]
fn the_eye_and_the_lock_mark_a_layout_and_what_is_in_it() {
    let (mut h, _probe) = on_structure(recording_with_layouts("booklet-saddle-16"));
    down_to_the_first_slot(&mut h);
    assert_eq!(
        rows(&h)[4..8],
        [
            "Front of sheet 1",
            "Slot 1, page 16, Front of sheet 1",
            "Slot 2, page 1, Front of sheet 1",
            "Slot 3, page 13, Front of sheet 1",
        ]
    );
    flag(&mut h, "Layout", Key::L);
    let names = rows(&h);
    assert!(names[2].ends_with(", locked"), "{names:?}");
    // What lies in a locked layout is locked too, as far as the tree shows it.
    assert!(names[5].ends_with(", locked"), "{names:?}");
    assert!(!names[0].contains("locked"), "{names:?}");
    flag(&mut h, "Slot 2", Key::H);
    let names = rows(&h);
    assert!(names[6].ends_with(", locked, hidden"), "{names:?}");
    let flags = h.state().view_states.flags(Some(DocId(1)));
    let (layout, slots) = slots_of(&h, 0, Side::Front);
    assert!(flags.is_set(Flag::Locked, &Item::Layout { layout }));
    assert!(flags.is_set(
        Flag::Hidden,
        &Item::Slot {
            layout,
            sheet: 0,
            slot: slots[1],
        }
    ));
    assert!(!flags.is_set(Flag::Hidden, &Item::Layout { layout }));
    // The same keys take both marks off again.
    flag(&mut h, "Layout", Key::L);
    flag(&mut h, "Slot 2", Key::H);
    let flags = h.state().view_states.flags(Some(DocId(1)));
    assert!(flags.is_empty(), "{flags:?}");
    assert!(rows(&h)[5..7].iter().all(|name| !name.contains("locked")));
}

#[test]
fn the_names_of_the_rows_say_where_a_slot_is_in_german() {
    let (mut h, _probe) = rig_on(
        recording_with_layouts("booklet-saddle-16"),
        Lang::De,
        Settings::default(),
    );
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "impose" })),
    );
    h.run_steps(6);
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": "structure" })),
    );
    h.run_steps(10);
    down_to_the_first_slot_in(&mut h, "Bogen 1");
    flag(&mut h, "Nutzen 1", Key::L);
    assert!(
        rows(&h).contains(&"Nutzen 1, Seite 16, Vorderseite von Bogen 1, gesperrt".to_owned()),
        "{:?}",
        rows(&h)
    );
}

/// As `down_to_the_first_slot`, with the name of the sheet row in another language.
fn down_to_the_first_slot_in(h: &mut Harness<'static, Shell>, sheet: &str) {
    focus(h, sheet);
    for _ in 0..4 {
        press(h, Key::ArrowRight);
    }
}

#[test]
fn the_marks_survive_closing_and_opening_the_document() {
    let data = tempfile::tempdir().expect("a folder");
    let file = {
        let (mut h, _probe) =
            rig_with_data(recording_with_layouts("booklet-saddle-16"), data.path());
        h.run_steps(8);
        show_structure(&mut h);
        flag(&mut h, "Layout", Key::L);
        flag(&mut h, "Inhalt", Key::H);
        h.state_mut().save_workspaces();
        let dir = data.path().join("workspace-state");
        let path = std::fs::read_dir(&dir)
            .expect("the folder")
            .next()
            .expect("a file")
            .expect("an entry")
            .path();
        let text = std::fs::read_to_string(path).expect("the file");
        serde_json::from_str::<serde_json::Value>(&text).expect("valid JSON")
    };
    let kept = &file["structure"];
    assert_eq!(kept["locked"][0]["kind"], "layout", "{file}");
    assert_eq!(kept["locked"].as_array().map(Vec::len), Some(1));
    // The job itself holds nothing of it: only what the app keeps.
    let (mut h, _probe) = rig_with_data(recording_with_layouts("booklet-saddle-16"), data.path());
    h.run_steps(8);
    show_structure(&mut h);
    let names = rows(&h);
    assert!(
        names
            .iter()
            .any(|name| name.starts_with("Layout") && name.ends_with("locked")),
        "{names:?}"
    );
}

/// The structure panel in front of the workspace "Impose" of a shell that is up.
fn show_structure(h: &mut Harness<'static, Shell>) {
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "impose" })),
    );
    h.run_steps(6);
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": "structure" })),
    );
    h.run_steps(10);
}

fn click_at(h: &mut Harness<'static, Shell>, at: Pos2, modifiers: Modifiers) {
    h.event_modifiers(Event::PointerMoved(at), modifiers);
    h.run_steps(2);
    for pressed in [true, false] {
        h.event_modifiers(
            Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers,
            },
            modifiers,
        );
        h.step();
    }
    h.run_steps(3);
}

#[test]
fn a_click_selects_the_row_ctrl_adds_it_and_the_eye_and_the_lock_only_mark_it() {
    let (mut h, probe) = on_structure(recording_with_layouts("booklet-saddle-16"));
    let rect = h
        .get_by_role_and_label(Role::TreeItem, "Layout Layout 0")
        .rect();
    probe.clear();
    click_at(
        &mut h,
        Pos2::new(rect.min.x + 90.0, rect.center().y),
        Modifiers::NONE,
    );
    let layout = slots_of(&h, 0, Side::Front).0;
    assert_eq!(
        changes(&probe),
        vec![ViewChange::Select {
            items: vec![SelectionItem::Layout { id: layout }],
            mode: SelectMode::Replace,
        }]
    );
    probe.clear();
    click_at(
        &mut h,
        Pos2::new(rect.min.x + 90.0, rect.center().y),
        Modifiers::COMMAND,
    );
    assert!(matches!(
        changes(&probe).as_slice(),
        [ViewChange::Select {
            mode: SelectMode::Toggle,
            ..
        }]
    ));
    // The lock is the right-most button, the eye is left of it; neither selects.
    probe.clear();
    click_at(
        &mut h,
        Pos2::new(rect.max.x - 13.0, rect.center().y),
        Modifiers::NONE,
    );
    click_at(
        &mut h,
        Pos2::new(rect.max.x - 33.0, rect.center().y),
        Modifiers::NONE,
    );
    assert!(changes(&probe).is_empty(), "{:?}", probe.requests());
    let flags = h.state().view_states.flags(Some(DocId(1)));
    assert!(flags.is_set(Flag::Locked, &Item::Layout { layout }));
    assert!(flags.is_set(Flag::Hidden, &Item::Layout { layout }));
    assert_eq!(
        rows(&h)[2],
        "Layout Layout 0, locked, hidden".to_owned(),
        "{:?}",
        rows(&h)
    );
}
