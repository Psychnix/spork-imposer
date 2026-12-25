// SPDX-License-Identifier: GPL-3.0-or-later

//! The context menus in the shell (spec `ui/canvas` 15, test 14, and the guide of test 9): a
//! right click does the hit test first, selects what it hit when that was not selected, and
//! brings up the commands of that item. A command that is not available is missing; one that is
//! not done yet is greyed.

use egui::{Event, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spork_canvas::dimension::{Edge, Kind};
use spork_canvas::hit::{self, HitOptions, ItemId};
use spork_geom::{Point, Side};
use spork_i18n::Lang;
use spork_model::imposed::MarkOrigin;
use spork_model::layout::{Guide, SlotKey};
use spork_session::{
    Command, DocId, Request, SelectMode, SelectionItem, Settings, ViewChange, ViewState,
};

use super::settings_tests::{Probe, rig_on};
use super::tests::recording_with_layout;
use super::*;
use crate::canvas::context_menu::Target;
use crate::commands::menu_model::Item;

pub(super) fn shown(name: &str) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on(recording_with_layout(name), Lang::En, Settings::default());
    h.run_steps(8);
    probe.clear();
    (h, probe)
}

pub(super) fn canvas<'a>(h: &'a Harness<'static, Shell>) -> &'a Canvas {
    h.state().canvases.get(&(None, DocId(1))).expect("a canvas")
}

pub(super) fn at(h: &Harness<'static, Shell>, p: Point) -> Pos2 {
    let canvas = canvas(h);
    let area = canvas.area.expect("the surface was drawn");
    let s = canvas.viewport.expect("a viewport").to_screen(p);
    Pos2::new(area.min.x + s.x as f32, area.min.y + s.y as f32)
}

pub(super) fn scene<'a>(h: &'a Harness<'static, Shell>) -> &'a spork_canvas::Scene {
    canvas(h).scenes.scene(Side::Front).expect("the front")
}

pub(super) fn centre_of_slot(h: &Harness<'static, Shell>, index: usize) -> Pos2 {
    at(h, scene(h).slots[index].trim.center())
}

pub(super) fn key(index: u32) -> SlotKey {
    SlotKey {
        side: Side::Front,
        index,
    }
}

pub(super) fn layout_id(h: &Harness<'static, Shell>) -> spork_model::LayoutId {
    h.state()
        .connection
        .state()
        .view(DocId(1))
        .and_then(|view| view.active_layout)
        .expect("a layout")
}

pub(super) fn slot_item(h: &Harness<'static, Shell>, index: u32) -> SelectionItem {
    SelectionItem::Slot {
        layout: layout_id(h),
        sheet: 0,
        slot: key(index),
    }
}

/// What the shell holds of the shown layout and sheet, as `read` makes it.
fn loaded<R>(
    h: &Harness<'static, Shell>,
    read: impl FnOnce(&canvas::scenes::Loaded<'_>) -> R,
) -> R {
    let state = h.state().connection.state();
    let store = state.store_of(DocId(1)).expect("a store");
    let view = state.view(DocId(1)).expect("a view");
    read(&canvas::scenes::load(store, view).expect("the layout and the sheet"))
}

/// A right click: the pointer moves there, the secondary button goes down and up.
fn right_click(h: &mut Harness<'static, Shell>, pos: Pos2) {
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
}

/// The session says which items are selected.
pub(super) fn select(h: &mut Harness<'static, Shell>, probe: &Probe, items: Vec<SelectionItem>) {
    let mut view: ViewState = h
        .state()
        .connection
        .state()
        .view(DocId(1))
        .expect("a view")
        .clone();
    view.selection = items;
    probe.view_changed(DocId(1), view);
    h.run_steps(3);
}

/// A point where the hit test finds nothing but the paper.
pub(super) fn a_point_of_the_paper(h: &Harness<'static, Shell>) -> Point {
    let zoom = canvas(h).viewport.expect("a viewport").zoom;
    let scene = scene(h);
    let paper = scene.paper;
    (1..20)
        .flat_map(|i| (1..20).map(move |j| (i, j)))
        .map(|(i, j)| {
            Point::new(
                paper.x0 + paper.width() * f64::from(i) / 20.0,
                paper.y0 + paper.height() * f64::from(j) / 20.0,
            )
        })
        .find(|p| hit::hit(scene, *p, &HitOptions::at_zoom(zoom)) == Some(ItemId::Sheet))
        .expect("a point of the paper where nothing else lies")
}

/// The centre of a mark of the layout that the pointer reaches.
fn a_mark_the_pointer_reaches(h: &Harness<'static, Shell>) -> Point {
    let zoom = canvas(h).viewport.expect("a viewport").zoom;
    let scene = scene(h);
    let layout = layout_id(h);
    scene
        .marks
        .iter()
        .filter(|m| matches!(m.origin, MarkOrigin::Instance { layout: l, .. } if l == layout))
        .map(|m| (m.bounds.center(), m.index))
        .find(|&(centre, index)| {
            hit::hit(scene, centre, &HitOptions::at_zoom(zoom)) == Some(ItemId::Mark(index))
        })
        .map(|(centre, _)| centre)
        .expect("a mark that the pointer can reach")
}

fn menu<'a>(h: &'a Harness<'static, Shell>) -> &'a canvas::context_menu::State {
    &canvas(h).menu
}

fn ids(h: &Harness<'static, Shell>) -> Vec<&'static str> {
    menu(h).command_ids()
}

fn has(h: &Harness<'static, Shell>, id: &str) -> bool {
    ids(h).contains(&id)
}

/// The item a line of the menu is, when it is a command that can be chosen now.
fn enabled(h: &Harness<'static, Shell>, id: &str) -> Option<bool> {
    fn find(lines: &[Item], id: &str) -> Option<bool> {
        lines.iter().find_map(|line| match line {
            Item::Command(c) if c.id == id => Some(c.enabled),
            Item::Submenu { items, .. } => find(items, id),
            _ => None,
        })
    }
    find(menu(h).lines(), id)
}

/// The selections the log asked for.
pub(super) fn selections(probe: &Probe) -> Vec<(Vec<SelectionItem>, SelectMode)> {
    probe
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::UpdateView {
                change: ViewChange::Select { items, mode },
                ..
            } => Some((items, mode)),
            _ => None,
        })
        .collect()
}

fn guides(h: &Harness<'static, Shell>) -> Vec<Guide> {
    loaded(h, |l| l.layout.guides.clone())
}

/// The slots of the front that are overrides.
fn overrides(h: &Harness<'static, Shell>) -> Vec<SlotKey> {
    loaded(h, |l| {
        l.sheet
            .front
            .placements
            .iter()
            .filter(|p| p.is_override)
            .map(|p| p.slot)
            .collect()
    })
}

#[test]
fn a_right_click_on_a_slot_that_is_not_selected_selects_it_alone() {
    let (mut h, probe) = shown("booklet-saddle-16");
    // Another slot is selected: the click replaces the selection.
    let items = vec![slot_item(&h, 1)];
    select(&mut h, &probe, items);
    probe.clear();
    let pos = centre_of_slot(&h, 0);
    right_click(&mut h, pos);
    assert_eq!(
        selections(&probe),
        vec![(vec![slot_item(&h, 0)], SelectMode::Replace)]
    );
    // The commands follow the selection: the menu comes up once the session has said so.
    assert!(!menu(&h).command_ids().contains(&"edit.cut"));
    let items = vec![slot_item(&h, 0)];
    select(&mut h, &probe, items);
    h.run_steps(2);
    assert!(has(&h, "edit.select_similar.same_page"), "{:?}", ids(&h));
}

#[test]
fn a_slot_that_is_selected_opens_its_menu_at_once_and_keeps_the_selection() {
    let (mut h, probe) = shown("booklet-saddle-16");
    let items = vec![slot_item(&h, 0), slot_item(&h, 1)];
    select(&mut h, &probe, items);
    probe.clear();
    let pos = centre_of_slot(&h, 1);
    right_click(&mut h, pos);
    h.run_steps(2);
    assert!(selections(&probe).is_empty(), "{:?}", probe.requests());
    assert!(matches!(
        menu(&h).target(),
        Some(Target::Item {
            item: ItemId::Slot(k),
            ..
        }) if k == key(1)
    ));
    assert!(has(&h, "edit.delete"));
}

#[test]
fn the_slot_menu_has_the_commands_of_the_spec_and_leaves_out_what_is_not_available() {
    let (mut h, probe) = shown("booklet-saddle-16");
    let items = vec![slot_item(&h, 0)];
    select(&mut h, &probe, items);
    let pos = centre_of_slot(&h, 0);
    right_click(&mut h, pos);
    h.run_steps(2);
    let all = ids(&h);
    for id in [
        "pages.rotate.cw",
        "pages.scale.fit",
        "pages.bleed.mirror",
        "pages.replace",
        "pages.reset_adjust",
        "pages.open_source",
        "sheet.slots.rotate",
        "edit.select_similar.same_page",
        "edit.select_similar.overrides",
        "edit.delete",
        "window.panel",
    ] {
        assert!(all.contains(&id), "{id} is missing in {all:?}");
    }
    // The slot is no override, the layout no free montage, the sheet no mark: not available.
    for id in [
        "sheet.reset_overrides",
        "sheet.align.left",
        "sheet.slots.duplicate_below",
        "edit.cut",
        "edit.copy",
        "edit.duplicate",
        "marks.stacking.above",
        "edit.paste",
        "canvas.guide.delete",
    ] {
        assert!(!all.contains(&id), "{id} is in {all:?}");
    }
    // What exists and is not done yet is greyed, as in the menu bar; what is done can be chosen.
    assert_eq!(enabled(&h, "pages.rotate.auto"), Some(false));
    assert_eq!(enabled(&h, "edit.select_similar.same_page"), Some(true));
}

#[test]
fn the_slot_of_a_free_montage_can_be_cut_copied_duplicated_and_aligned() {
    let (mut h, probe) = shown("manual-free");
    assert!(scene(&h).slots.len() >= 3, "{:?}", scene(&h).slots.len());
    let items = vec![slot_item(&h, 0), slot_item(&h, 1), slot_item(&h, 2)];
    select(&mut h, &probe, items);
    let pos = centre_of_slot(&h, 0);
    right_click(&mut h, pos);
    h.run_steps(2);
    let all = ids(&h);
    for id in [
        "edit.cut",
        "edit.copy",
        "edit.duplicate",
        "sheet.slots.duplicate_right",
        "sheet.slots.duplicate_below",
        "sheet.slots.fit_to_page",
        "sheet.align.left",
        "sheet.align.distribute_h",
    ] {
        assert!(all.contains(&id), "{id} is missing in {all:?}");
    }
}

#[test]
fn only_an_override_can_reset_the_overrides() {
    let (mut h, probe) = shown("step-overrides");
    let overridden = overrides(&h);
    assert!(!overridden.is_empty());
    let index = |h: &Harness<'static, Shell>, k: SlotKey| {
        scene(h)
            .slots
            .iter()
            .position(|s| s.key == k)
            .expect("a slot")
    };
    let first = overridden[0];
    let items = vec![slot_item(&h, first.index)];
    select(&mut h, &probe, items);
    let pos = centre_of_slot(&h, index(&h, first));
    right_click(&mut h, pos);
    h.run_steps(2);
    assert!(has(&h, "sheet.reset_overrides"), "{:?}", ids(&h));
    // A slot that follows its generator has nothing to reset.
    let plain = scene(&h)
        .slots
        .iter()
        .find(|s| !overridden.contains(&s.key))
        .expect("a slot that is no override")
        .key;
    let items = vec![slot_item(&h, plain.index)];
    select(&mut h, &probe, items);
    let pos = centre_of_slot(&h, index(&h, plain));
    right_click(&mut h, pos);
    h.run_steps(2);
    assert!(!has(&h, "sheet.reset_overrides"), "{:?}", ids(&h));
    assert!(has(&h, "edit.select_similar.overrides"));
}

#[test]
fn the_menu_of_the_paper_has_the_sheet_commands_and_zoom() {
    let (mut h, _probe) = shown("booklet-saddle-16");
    let pos = at(&h, a_point_of_the_paper(&h));
    right_click(&mut h, pos);
    h.run_steps(2);
    assert!(
        matches!(
            menu(&h).target(),
            Some(Target::Item {
                item: ItemId::Sheet,
                ..
            })
        ),
        "{:?} at {pos:?}",
        menu(&h).target()
    );
    let all = ids(&h);
    for id in [
        "edit.select_all",
        "sheet.work_style.simplex",
        "sheet.orientation",
        "view.guides.show",
        "view.snap.slots",
        "view.zoom_fit",
        "view.zoom_selection",
    ] {
        assert!(all.contains(&id), "{id} is missing in {all:?}");
    }
    // Nothing on the clipboard: nothing to paste, so the entry is not there.
    assert!(!all.contains(&"edit.paste"), "{all:?}");
    // Nothing is selected, so nothing to cut either.
    assert!(!all.contains(&"edit.cut"));
}

#[test]
fn the_menu_of_a_ruler_has_the_origin_and_the_units() {
    let (mut h, _probe) = shown("booklet-saddle-16");
    let area = canvas(&h).area.expect("the surface");
    right_click(&mut h, Pos2::new(area.min.x - 8.0, area.center().y));
    h.run_steps(2);
    assert_eq!(menu(&h).target(), Some(Target::Ruler));
    let all = ids(&h);
    assert_eq!(
        all,
        [
            "view.ruler_origin.sheet_bottom_left",
            "view.ruler_origin.sheet_top_left",
            "view.ruler_origin.plate_bottom_left",
            "view.ruler_origin.plate_top_left",
            "view.ruler_origin.printable_bottom_left",
            "view.ruler_origin.printable_top_left",
            "view.units.mm",
            "view.units.cm",
            "view.units.in",
            "view.units.pt",
        ]
    );
}

#[test]
fn a_unit_of_the_ruler_menu_is_chosen_like_any_command() {
    let (mut h, probe) = shown("booklet-saddle-16");
    let area = canvas(&h).area.expect("the surface");
    right_click(&mut h, Pos2::new(area.min.x - 8.0, area.center().y));
    h.run_steps(2);
    h.get_by_label_contains("Unit").click();
    h.run_steps(2);
    h.get_by_label_contains("centimetres").click();
    h.run_steps(3);
    let sent: Vec<Request> = probe
        .requests()
        .into_iter()
        .filter(|r| matches!(r, Request::SetSettings { .. }))
        .collect();
    assert_eq!(sent.len(), 1, "{:?}", probe.requests());
    assert!(
        matches!(&sent[0], Request::SetSettings { settings } if settings.units == spork_session::Units::Cm)
    );
    assert!(!menu(&h).is_open(), "choosing closes the menu");
}

#[test]
fn the_menu_of_a_guide_locks_unlocks_and_deletes_that_guide() {
    let (mut h, probe) = shown("manual-free");
    let before = guides(&h);
    assert!(before.len() >= 2, "{before:?}");
    // Guides that are not locked: the first one is hit by a right click on its line.
    let guide = scene(&h).guides[0];
    let paper = scene(&h).paper;
    let on_it = match guide.orientation {
        spork_model::layout::GuideOrientation::Vertical => Point::new(guide.at, paper.center().y),
        spork_model::layout::GuideOrientation::Horizontal => Point::new(paper.center().x, guide.at),
    };
    let pos = at(&h, on_it);
    right_click(&mut h, pos);
    h.run_steps(2);
    assert!(matches!(
        menu(&h).target(),
        Some(Target::Item {
            item: ItemId::Guide(i),
            ..
        }) if i == guide.index
    ));
    assert_eq!(
        ids(&h),
        [
            "canvas.guide.lock",
            "canvas.guide.delete",
            "view.guides.lock",
            "view.guides.clear"
        ]
    );
    probe.clear();
    h.get_by_label("Delete this guide").click();
    h.run_steps(4);
    // One step of the history: begin, the new list of guides, commit.
    let requests = probe.requests();
    assert!(
        matches!(requests.first(), Some(Request::BeginTx { label: Some(l), .. }) if l.key == "history-guide"),
        "{requests:?}"
    );
    let Some(Request::Dispatch {
        command: Command::SetProperty { path, value },
        ..
    }) = requests.get(1)
    else {
        panic!("{requests:?}");
    };
    assert_eq!(path.pointer, "/guides");
    let sent: Vec<Guide> = serde_json::from_value(value.clone()).expect("guides");
    assert_eq!(sent.len(), before.len() - 1);
    assert!(matches!(requests.last(), Some(Request::CommitTx { .. })));
    assert!(!menu(&h).is_open());
}

#[test]
fn a_gutter_menu_opens_the_field_of_its_width() {
    let (mut h, _probe) = shown("cards-step-repeat");
    let (index, gutter) = scene(&h)
        .gutters
        .iter()
        .enumerate()
        .find(|(_, g)| g.orientation == spork_model::layout::GuideOrientation::Vertical)
        .map(|(i, g)| (i, g.clone()))
        .expect("a gutter between the columns");
    // A quarter along it: the gutters cross in the middle.
    let r = gutter.rect;
    let pos = at(&h, Point::new(r.center().x, r.y0 + r.height() * 0.25));
    right_click(&mut h, pos);
    h.run_steps(2);
    assert!(matches!(
        menu(&h).target(),
        Some(Target::Item {
            item: ItemId::Gutter(i),
            value: Some(Kind::Gutter(v)),
            ..
        }) if i == index && v == index
    ));
    assert_eq!(ids(&h), ["canvas.edit_value", "window.panel"]);
    h.get_by_label_contains("Enter a dimension").click();
    h.run_steps(4);
    assert!(!menu(&h).is_open());
    // The field of that dimension is open: it takes the keys.
    assert!(
        canvas(&h).dimensions.is_editing(),
        "the editor opens on the gutter"
    );
}

#[test]
fn the_frame_of_the_block_aligns_the_block_and_opens_the_nearest_margin() {
    let (mut h, probe) = shown("cards-step-repeat");
    let form = scene(&h).form.expect("a block frame");
    let h_len = form.height();
    let pos = at(&h, Point::new(form.x0, form.y0 + h_len * 0.25));
    right_click(&mut h, pos);
    h.run_steps(2);
    assert!(matches!(
        menu(&h).target(),
        Some(Target::Item {
            item: ItemId::Block,
            value: Some(Kind::Margin(Edge::Left)),
            movable: true,
            ..
        })
    ));
    assert_eq!(
        ids(&h),
        [
            "canvas.block.align.center",
            "canvas.block.align.gripper",
            "canvas.block.align.side_lay",
            "canvas.edit_value",
            "window.panel",
        ]
    );
    probe.clear();
    h.get_by_label_contains("Block: align to gripper").click();
    h.run_steps(4);
    let requests = probe.requests();
    // The block of the recording sits where it sits: either it moves in one step, or it is
    // there already and nothing is sent.
    if !requests.is_empty() {
        assert!(
            matches!(requests.first(), Some(Request::BeginTx { label: Some(l), .. }) if l.key == "history-move-block"),
            "{requests:?}"
        );
    }
}

#[test]
fn a_mark_menu_stacks_and_saves_and_the_menu_goes_with_escape() {
    let (mut h, probe) = shown("marks-custom");
    let pos = at(&h, a_mark_the_pointer_reaches(&h));
    right_click(&mut h, pos);
    h.run_steps(3);
    assert!(
        matches!(
            menu(&h).target(),
            Some(Target::Item {
                item: ItemId::Mark(_),
                ..
            })
        ),
        "{:?}",
        menu(&h).target()
    );
    // The mark of the layout is selected alone; with it selected the commands of marks are there.
    let asked = selections(&probe);
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(matches!(
        asked[0].0.as_slice(),
        [SelectionItem::Mark { .. }]
    ));
    select(&mut h, &probe, asked[0].0.clone());
    h.run_steps(2);
    let all = ids(&h);
    for id in [
        "edit.cut",
        "edit.copy",
        "edit.duplicate",
        "edit.delete",
        "marks.stacking.above",
        "marks.stacking.below",
        "marks.save_set",
        "window.panel",
    ] {
        assert!(all.contains(&id), "{id} is missing in {all:?}");
    }
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(!menu(&h).is_open());
}

#[test]
fn nothing_reaches_the_sheet_while_a_menu_is_up() {
    let (mut h, probe) = shown("booklet-saddle-16");
    let items = vec![slot_item(&h, 0)];
    select(&mut h, &probe, items);
    let pos = centre_of_slot(&h, 0);
    right_click(&mut h, pos);
    h.run_steps(2);
    assert!(menu(&h).is_open());
    probe.clear();
    // A click far from the menu closes it and does nothing else.
    let paper = scene(&h).paper;
    let far = at(&h, Point::new(paper.x1 - 3.0, paper.y1 - 3.0));
    h.event(Event::PointerMoved(far));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: far,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(2);
    assert!(!menu(&h).is_open());
    assert!(probe.requests().is_empty(), "{:?}", probe.requests());
}

#[test]
fn the_menu_has_texts_in_german_too() {
    let (mut h, probe) = rig_on(
        recording_with_layout("manual-free"),
        Lang::De,
        Settings::default(),
    );
    h.run_steps(8);
    probe.clear();
    let guide = scene(&h).guides[0];
    let paper = scene(&h).paper;
    let on_it = match guide.orientation {
        spork_model::layout::GuideOrientation::Vertical => Point::new(guide.at, paper.center().y),
        spork_model::layout::GuideOrientation::Horizontal => Point::new(paper.center().x, guide.at),
    };
    let pos = at(&h, on_it);
    right_click(&mut h, pos);
    h.run_steps(2);
    h.get_by_label("Diese Linie löschen");
    h.get_by_label("Diese Linie sperren");
}

#[test]
fn a_right_click_during_a_drag_opens_no_menu_and_the_drag_ends_with_its_release() {
    // The menu takes every pointer event while it is up: one that came up under a drag would
    // swallow its release, and the drag would go on with no button held.
    let (mut h, _probe) = shown("manual-free");
    let from = centre_of_slot(&h, 0);
    h.event(Event::PointerMoved(from));
    h.step();
    h.event(Event::PointerButton {
        pos: from,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    for i in 1..=3 {
        h.event(Event::PointerMoved(from + egui::vec2(8.0 * i as f32, 0.0)));
        h.step();
    }
    assert!(canvas(&h).gestures.is_active(), "the drag runs");
    // The secondary button goes down and up under it.
    let there = from + egui::vec2(30.0, 0.0);
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: there,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    assert!(!menu(&h).is_open(), "no menu opens under a drag");
    assert!(canvas(&h).gestures.is_active(), "the drag goes on");
    // The primary button goes up: the drag ends.
    h.event(Event::PointerButton {
        pos: there,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(3);
    assert!(!canvas(&h).gestures.is_active(), "the release ended it");
    // A right click after it opens the menu as before.
    let pos = centre_of_slot(&h, 1);
    right_click(&mut h, pos);
    h.run_steps(2);
    assert!(menu(&h).is_open());
}
