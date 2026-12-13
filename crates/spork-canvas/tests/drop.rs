// SPDX-License-Identifier: GPL-3.0-or-later

//! Pages dropped on the sheet and two slots swapped without dragging (spec `ui/canvas` 11).

mod support;

use spork_canvas::Scene;
use spork_canvas::gesture::{Button, Effect, Gesture, Modifiers};
use spork_canvas::hit::ItemId;
use spork_canvas::place::swap_selected;
use spork_canvas::viewport::ScreenPoint;
use spork_geom::{Length, Side};
use spork_model::PageId;
use spork_model::layout::{Guide, GuideOrientation, SlotKey};
use spork_session::{SelectionItem, Tool};
use support::{Fixture, grid_2x2};
use uuid::Uuid;

fn key(index: u32) -> SlotKey {
    SlotKey {
        side: Side::Front,
        index,
    }
}

fn select(f: &mut Fixture, indices: &[u32]) {
    let layout = f.job.job.layouts[0].id;
    f.selection = indices
        .iter()
        .map(|&i| SelectionItem::Slot {
            layout,
            sheet: 0,
            slot: key(i),
        })
        .collect();
}

fn pages(n: u128) -> Vec<PageId> {
    (1..=n).map(|i| PageId::from(Uuid::from_u128(i))).collect()
}

fn centre(f: &Fixture, index: u32) -> ScreenPoint {
    f.screen(f.scene().slot(key(index)).expect("a slot").trim.center())
}

fn assigned(effects: &[Effect]) -> Option<(&[PageId], &[SlotKey])> {
    effects.iter().find_map(|e| match e {
        Effect::Assign { pages, targets, .. } => Some((pages.as_slice(), targets.as_slice())),
        _ => None,
    })
}

#[test]
fn pages_dropped_on_a_slot_that_is_not_selected_go_to_that_slot_alone() {
    let mut f = Fixture::new(grid_2x2());
    select(&mut f, &[0, 1]);
    let out = Gesture::drop_pages(&f.ctx(), centre(&f, 3), pages(1));
    let (given, targets) = assigned(&out).expect("an assignment");
    assert_eq!(given, pages(1).as_slice());
    assert_eq!(targets, [key(3)]);
}

#[test]
fn pages_dropped_on_a_selected_slot_go_to_all_selected_in_selection_order() {
    let mut f = Fixture::new(grid_2x2());
    // The order of the selection, not the order on the sheet.
    select(&mut f, &[3, 0, 2]);
    let out = Gesture::drop_pages(&f.ctx(), centre(&f, 0), pages(3));
    let (given, targets) = assigned(&out).expect("an assignment");
    assert_eq!(given, pages(3).as_slice());
    assert_eq!(targets, [key(3), key(0), key(2)]);
}

#[test]
fn pages_dropped_beside_the_slots_go_nowhere() {
    let f = Fixture::new(grid_2x2());
    let paper = f.scene().paper;
    let corner = f.screen(spork_geom::Point::new(paper.x0 + 1.0, paper.y0 + 1.0));
    assert!(Gesture::drop_pages(&f.ctx(), corner, pages(1)).is_empty());
}

#[test]
fn two_selected_slots_swap_and_nothing_else_does() {
    let mut f = Fixture::new(grid_2x2());
    select(&mut f, &[2, 1]);
    let out = swap_selected(&f.ctx());
    assert_eq!(
        out,
        vec![Effect::Swap {
            layout: f.job.job.layouts[0].id,
            sheet: 0,
            a: key(2),
            b: key(1),
        }]
    );
    for n in [&[][..], &[1][..], &[0, 1, 2][..]] {
        select(&mut f, n);
        assert!(swap_selected(&f.ctx()).is_empty(), "{n:?}");
    }
}

/// A vertical guide through the middle of slot `index`, built into the scene, and not drawn.
fn hide_a_guide_through(f: &mut Fixture, index: u32) {
    let c = f.scene().slot(key(index)).expect("a slot").trim.center();
    f.job.job.layouts[0].guides = vec![Guide {
        orientation: GuideOrientation::Vertical,
        position: Length::pt(c.x - f.scene().paper.x0),
        locked: false,
    }];
    let sheet = support::first_sheet(&f.job);
    f.scenes =
        vec![Scene::build(&sheet, Side::Front, &f.job.job.layouts[0].guides).expect("front")];
    f.guides_shown = false;
}

#[test]
fn pages_dropped_where_a_guide_that_is_not_drawn_crosses_the_slot_go_to_the_slot() {
    // What is not drawn cannot be touched: the slot is what lies under the pointer.
    let mut f = Fixture::new(grid_2x2());
    hide_a_guide_through(&mut f, 1);
    let out = Gesture::drop_pages(&f.ctx(), centre(&f, 1), pages(1));
    let (_, targets) = assigned(&out).expect("an assignment");
    assert_eq!(targets, [key(1)]);
}

#[test]
fn a_slot_dragged_to_one_that_a_guide_that_is_not_drawn_crosses_is_swapped_with_it() {
    let mut f = Fixture::new(grid_2x2());
    f.tool = Tool::Assign;
    hide_a_guide_through(&mut f, 3);
    let ctx = f.ctx();
    let (a, b) = (centre(&f, 0), centre(&f, 3));
    let mut g = Gesture::new();
    let mut out = g.press(&ctx, a, Button::Primary, Modifiers::default());
    for k in 1..=3 {
        let t = f64::from(k) / 3.0;
        out.extend(g.drag(
            &ctx,
            ScreenPoint::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t),
            Modifiers::default(),
        ));
        out.extend(g.flush(&ctx));
    }
    out.extend(g.release(&ctx, b, Modifiers::default()));
    assert!(
        out.contains(&Effect::Swap {
            layout: f.job.job.layouts[0].id,
            sheet: 0,
            a: key(0),
            b: key(3),
        }),
        "{out:?}"
    );
}

fn lock(f: &mut Fixture, index: u32) {
    f.locked.insert((Side::Front, ItemId::Slot(key(index))));
}

#[test]
fn pages_dropped_on_a_locked_slot_go_nowhere() {
    // A locked slot cannot be hit, a drop included: what lies under the pointer is the paper.
    let mut f = Fixture::new(grid_2x2());
    lock(&mut f, 3);
    assert!(Gesture::drop_pages(&f.ctx(), centre(&f, 3), pages(1)).is_empty());
    // The slot next to it still takes the pages.
    let out = Gesture::drop_pages(&f.ctx(), centre(&f, 2), pages(1));
    let (_, targets) = assigned(&out).expect("an assignment");
    assert_eq!(targets, [key(2)]);
}

#[test]
fn a_locked_slot_of_the_selection_gets_no_pages_when_the_others_are_dropped_on() {
    // The selection (made in the Structure panel or with the keyboard) may name a locked slot,
    // but the pages go only to the slots that are not locked.
    let mut f = Fixture::new(grid_2x2());
    select(&mut f, &[3, 0, 2]);
    lock(&mut f, 2);
    let out = Gesture::drop_pages(&f.ctx(), centre(&f, 0), pages(2));
    let (_, targets) = assigned(&out).expect("an assignment");
    assert_eq!(targets, [key(3), key(0)]);
}

#[test]
fn a_slot_dragged_onto_a_locked_one_is_not_swapped_with_it() {
    let mut f = Fixture::new(grid_2x2());
    f.tool = Tool::Assign;
    lock(&mut f, 3);
    let ctx = f.ctx();
    let (a, b) = (centre(&f, 0), centre(&f, 3));
    let mut g = Gesture::new();
    let mut out = g.press(&ctx, a, Button::Primary, Modifiers::default());
    for k in 1..=3 {
        let t = f64::from(k) / 3.0;
        out.extend(g.drag(
            &ctx,
            ScreenPoint::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t),
            Modifiers::default(),
        ));
        out.extend(g.flush(&ctx));
    }
    out.extend(g.release(&ctx, b, Modifiers::default()));
    assert!(
        !out.iter().any(|e| matches!(e, Effect::Swap { .. })),
        "{out:?}"
    );
}
