// SPDX-License-Identifier: GPL-3.0-or-later

//! What a secondary click is about and the commands of the menus of guides and of the block
//! (spec `ui/canvas` 9 and 15, test 14).

mod support;

use spork_canvas::dimension::{Edge, Kind};
use spork_canvas::gesture::Effect;
use spork_canvas::hit::ItemId;
use spork_canvas::menu::{open, open_item};
use spork_canvas::place::{align_block, delete_guide, lock_guide};
use spork_canvas::viewport::ScreenPoint;
use spork_geom::{Length, Point, Rect, Side};
use spork_model::layout::{BlockAlignment, Guide, GuideOrientation, SlotKey};
use spork_session::{Command, Request, SelectMode, SelectionItem, ViewChange};
use support::common::MM;
use support::{Fixture, grid_2x2, manual_row};

fn key(index: u32) -> SlotKey {
    SlotKey {
        side: Side::Front,
        index,
    }
}

fn slot_item(f: &Fixture, index: u32) -> SelectionItem {
    SelectionItem::Slot {
        layout: f.job.job.layouts[0].id,
        sheet: 0,
        slot: key(index),
    }
}

/// A point of a gutter a quarter of the way along it: the gutters of a grid cross in the middle.
fn off_the_crossing(r: Rect) -> Point {
    let along = |from: f64, size: f64, long: bool| from + size * if long { 0.25 } else { 0.5 };
    Point::new(
        along(r.x0, r.width(), r.width() > r.height()),
        along(r.y0, r.height(), r.height() > r.width()),
    )
}

fn centre_of(f: &Fixture, index: u32) -> ScreenPoint {
    let slot = f.scene().slot(key(index)).expect("a slot");
    f.screen(slot.trim.center())
}

/// What the effects select, if they select.
fn selected(effects: &[Effect]) -> Option<(Vec<SelectionItem>, SelectMode)> {
    effects.iter().find_map(|e| match e {
        Effect::Request(Request::UpdateView {
            change: ViewChange::Select { items, mode },
            ..
        }) => Some((items.clone(), *mode)),
        _ => None,
    })
}

fn guides_of(effects: &[Effect]) -> Vec<Guide> {
    let command = effects
        .iter()
        .find_map(|e| match e {
            Effect::Request(Request::Dispatch { command, .. }) => Some(command),
            _ => None,
        })
        .expect("a dispatch");
    let Command::SetProperty { path, value } = command else {
        panic!("{command:?}");
    };
    assert_eq!(path.pointer, "/guides");
    serde_json::from_value(value.clone()).expect("guides")
}

fn with_guides(guides: Vec<Guide>) -> Fixture {
    let mut job = grid_2x2();
    job.job.layouts[0].guides = guides;
    Fixture::new(job)
}

fn guide(position_mm: f64, locked: bool) -> Guide {
    Guide {
        orientation: GuideOrientation::Vertical,
        position: Length::mm(position_mm),
        locked,
    }
}

#[test]
fn a_slot_that_is_not_selected_is_selected_alone() {
    let mut f = Fixture::new(grid_2x2());
    // Another slot is selected: the click replaces the selection.
    f.selection = vec![slot_item(&f, 1)];
    let opened = open(&f.ctx(), centre_of(&f, 0));
    assert_eq!(opened.item, ItemId::Slot(key(0)));
    assert_eq!(opened.side, Side::Front);
    assert_eq!(opened.select, Some(slot_item(&f, 0)));
    assert_eq!(
        selected(&opened.effects),
        Some((vec![slot_item(&f, 0)], SelectMode::Replace))
    );
}

#[test]
fn a_slot_that_is_selected_keeps_the_selection_it_is_in() {
    let mut f = Fixture::new(grid_2x2());
    f.selection = vec![slot_item(&f, 0), slot_item(&f, 1)];
    let opened = open(&f.ctx(), centre_of(&f, 1));
    assert_eq!(opened.item, ItemId::Slot(key(1)));
    assert_eq!(opened.select, None);
    assert!(opened.effects.is_empty(), "{:?}", opened.effects);
}

#[test]
fn the_grip_of_a_selected_slot_is_the_slot() {
    // Free montage: the selected slot shows grips; a click on one is a click on its slot.
    let mut f = Fixture::new(manual_row());
    f.selection = vec![slot_item(&f, 0)];
    let slot = f.scene().slot(key(0)).expect("a slot").trim;
    let grip = f.screen(Point::new(slot.x1, slot.y1));
    let opened = open(&f.ctx(), grip);
    assert!(
        matches!(opened.item, ItemId::Handle(k, _) if k == key(0)),
        "{:?}",
        opened.item
    );
    assert_eq!(opened.select, None);
}

#[test]
fn the_paper_and_empty_space_select_nothing() {
    let mut f = Fixture::new(grid_2x2());
    f.selection = vec![slot_item(&f, 0)];
    let paper = f.scene().paper;
    let corner = f.screen(Point::new(paper.x0 + 2.0, paper.y0 + 2.0));
    let opened = open(&f.ctx(), corner);
    assert_eq!(opened.item, ItemId::Sheet);
    assert_eq!(opened.select, None);
    assert!(opened.effects.is_empty());
    // Outside every panel there is no side to speak of but the first: still the sheet.
    let outside = open(&f.ctx(), ScreenPoint::new(-500.0, -500.0));
    assert_eq!(outside.item, ItemId::Sheet);
    assert!(outside.effects.is_empty());
}

#[test]
fn a_locked_guide_is_hit_by_the_menu_where_a_press_passes_through() {
    let paper_x = |f: &Fixture, mm: f64| f.scene().paper.x0 + mm * MM;
    let f = with_guides(vec![guide(30.0, false), guide(60.0, true)]);
    let at = |f: &Fixture, mm: f64| {
        f.screen(Point::new(
            paper_x(f, mm),
            f.scene().paper.y0 + f.scene().paper.height() / 2.0,
        ))
    };
    let free = open(&f.ctx(), at(&f, 30.0));
    assert_eq!(free.item, ItemId::Guide(0));
    // The second guide is locked: a press does not hit it, the menu does, so that it can be
    // unlocked there.
    let locked = open(&f.ctx(), at(&f, 60.0));
    assert_eq!(locked.item, ItemId::Guide(1));
    // A guide is no part of the selection.
    assert_eq!(locked.select, None);
}

#[test]
fn a_guide_is_locked_unlocked_and_deleted_each_in_one_step_of_the_history() {
    let f = with_guides(vec![
        guide(30.0, false),
        guide(60.0, true),
        guide(90.0, false),
    ]);
    let ctx = f.ctx();
    let locked = guides_of(&lock_guide(&ctx, 0));
    assert_eq!(
        locked.iter().map(|g| g.locked).collect::<Vec<_>>(),
        [true, true, false]
    );
    let unlocked = guides_of(&lock_guide(&ctx, 1));
    assert_eq!(
        unlocked.iter().map(|g| g.locked).collect::<Vec<_>>(),
        [false, false, false]
    );
    let deleted = guides_of(&delete_guide(&ctx, 0));
    assert_eq!(deleted.len(), 2);
    assert!((deleted[0].position.to_pt() - 60.0 * MM).abs() < 1e-6);
    // A locked guide cannot be deleted: it is unlocked first.
    assert!(delete_guide(&ctx, 1).is_empty());
    // The same three requests as every step: begin with the revision, the command, commit.
    let out = delete_guide(&ctx, 0);
    let kinds: Vec<&str> = out
        .iter()
        .map(|e| match e {
            Effect::Request(Request::BeginTx {
                label: Some(label),
                if_revision: Some(7),
                ..
            }) => {
                assert_eq!(label.key, "history-guide");
                "begin"
            }
            Effect::Request(Request::Dispatch {
                if_revision: Some(7),
                ..
            }) => "dispatch",
            Effect::Request(Request::CommitTx { .. }) => "commit",
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(kinds, ["begin", "dispatch", "commit"]);
}

#[test]
fn a_guide_that_is_not_there_changes_nothing() {
    let f = with_guides(vec![guide(30.0, false)]);
    assert!(lock_guide(&f.ctx(), 5).is_empty());
    assert!(delete_guide(&f.ctx(), 5).is_empty());
}

#[test]
fn a_gutter_offers_its_width_and_a_fixed_one_does_not() {
    let f = Fixture::new(grid_2x2());
    let scene = f.scene();
    for (i, gutter) in scene.gutters.iter().enumerate() {
        let opened = open(&f.ctx(), f.screen(off_the_crossing(gutter.rect)));
        assert_eq!(opened.item, ItemId::Gutter(i));
        assert_eq!(opened.value, Some(Kind::Gutter(i)), "{i}");
        assert_eq!(opened.select, None);
    }
    // A gutter wider than its field says (spec 6.3) is shown without a pencil: no field either.
    let mut f = Fixture::new(grid_2x2());
    let wide = f.scenes[0]
        .gutters
        .iter()
        .position(|g| g.orientation == GuideOrientation::Vertical)
        .expect("a vertical gutter");
    f.scenes[0].gutters[wide].rect.x1 += 5.0 * MM;
    let rect = f.scenes[0].gutters[wide].rect;
    let opened = open(&f.ctx(), f.screen(off_the_crossing(rect)));
    assert_eq!(opened.item, ItemId::Gutter(wide));
    assert_eq!(opened.value, None);
}

#[test]
fn the_frame_of_the_block_offers_the_margin_nearest_to_the_click() {
    let f = Fixture::new(grid_2x2());
    let scene = f.scene();
    let form = scene.form.expect("a block frame");
    // A quarter along each edge: the grid grips sit in the middle of the edges.
    let at = |x: f64, y: f64| open(&f.ctx(), f.screen(Point::new(x, y)));
    let (w, h) = (form.width(), form.height());
    let at_left = at(form.x0, form.y0 + h * 0.25);
    assert_eq!(at_left.item, ItemId::Block);
    assert!(at_left.movable);
    assert_eq!(at_left.value, Some(Kind::Margin(Edge::Left)));
    let at_top = at(form.x0 + w * 0.25, form.y1);
    assert_eq!(at_top.item, ItemId::Block);
    assert_eq!(at_top.value, Some(Kind::Margin(Edge::Top)));
    let at_right = at(form.x1, form.y0 + h * 0.25);
    assert_eq!(at_right.value, Some(Kind::Margin(Edge::Right)));
    let at_bottom = at(form.x0 + w * 0.25, form.y0);
    assert_eq!(at_bottom.value, Some(Kind::Margin(Edge::Bottom)));
    // A grip of the grid sits on the frame too: it offers the margin next to it.
    let grip = at(form.x1, form.y0 + h / 2.0);
    assert!(
        matches!(grip.item, ItemId::GridHandle(_)),
        "{:?}",
        grip.item
    );
    assert_eq!(grip.value, Some(Kind::Margin(Edge::Right)));
}

#[test]
fn the_block_is_put_at_the_gripper_the_side_lay_or_the_middle() {
    let mut f = Fixture::new(grid_2x2());
    f.job.job.layouts[0].alignment = BlockAlignment::Gripper;
    let ctx = f.ctx();
    let property = |effects: &[Effect]| {
        let Some(Effect::Request(Request::Dispatch { command, .. })) = effects.get(1) else {
            panic!("{effects:?}");
        };
        let Command::SetProperty { path, value } = command else {
            panic!("{command:?}");
        };
        assert_eq!(path.pointer, "/alignment");
        value.clone()
    };
    let out = align_block(&ctx, BlockAlignment::Center);
    assert_eq!(property(&out), serde_json::json!({ "kind": "center" }));
    let Some(Effect::Request(Request::BeginTx {
        label: Some(label),
        if_revision: Some(7),
        ..
    })) = out.first()
    else {
        panic!("{out:?}");
    };
    assert_eq!(label.key, "history-move-block");
    assert_eq!(
        property(&align_block(&ctx, BlockAlignment::SideLay)),
        serde_json::json!({ "kind": "side_lay" })
    );
    // It sits there already: nothing to do.
    assert!(align_block(&ctx, BlockAlignment::Gripper).is_empty());
}

#[test]
fn a_block_that_cannot_move_is_not_aligned() {
    // The block of a signature is fixed by the paper of the sheet it is made for: with a size
    // the layout does not hold, the block cannot move (spec 8.2).
    let f = Fixture::new(manual_row());
    assert!(align_block(&f.ctx(), BlockAlignment::Center).is_empty());
}

#[test]
fn the_menu_of_a_named_slot_is_the_slot_whatever_lies_over_its_middle() {
    let probe = Fixture::new(grid_2x2());
    let slot = probe.scene().slot(key(1)).expect("a slot").trim;
    let middle = slot.center();
    let across = (middle.x - probe.scene().paper.x0) / MM;
    let mut f = with_guides(vec![guide(across, false)]);
    f.selection = vec![slot_item(&f, 0)];
    // A press at the middle finds the guide that crosses it ...
    let by_point = open(&f.ctx(), centre_of(&f, 1));
    assert_eq!(by_point.item, ItemId::Guide(0));
    assert_eq!(by_point.select, None);
    // ... the item that is named is the slot, and it replaces the selection like a click does.
    let named = open_item(&f.ctx(), Side::Front, ItemId::Slot(key(1)));
    assert_eq!(named.item, ItemId::Slot(key(1)));
    assert_eq!(named.side, Side::Front);
    assert_eq!(named.select, Some(slot_item(&f, 1)));
    assert_eq!(
        selected(&named.effects),
        Some((vec![slot_item(&f, 1)], SelectMode::Replace))
    );
    // A slot that is in the selection already keeps the selection it is in.
    f.selection = vec![slot_item(&f, 0), slot_item(&f, 1)];
    let kept = open_item(&f.ctx(), Side::Front, ItemId::Slot(key(1)));
    assert_eq!(kept.item, ItemId::Slot(key(1)));
    assert_eq!(kept.select, None);
    assert!(kept.effects.is_empty());
}

#[test]
fn the_menu_of_an_item_that_is_not_on_the_sheet_opens_nothing() {
    let f = Fixture::new(grid_2x2());
    for item in [
        ItemId::Slot(key(99)),
        ItemId::Mark(99),
        ItemId::Guide(0),
        ItemId::Sheet,
    ] {
        let opened = open_item(&f.ctx(), Side::Front, item);
        assert_eq!(opened.item, ItemId::Sheet, "{item:?}");
        assert_eq!(opened.select, None, "{item:?}");
        assert!(opened.effects.is_empty(), "{item:?}");
    }
    // No scene for the Back of a one-sided sheet.
    let opened = open_item(&f.ctx(), Side::Back, ItemId::Slot(key(0)));
    assert_eq!(opened.item, ItemId::Sheet);
}
