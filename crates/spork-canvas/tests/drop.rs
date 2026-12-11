// SPDX-License-Identifier: GPL-3.0-or-later

//! Pages dropped on the sheet and two slots swapped without dragging (spec `ui/canvas` 11).

mod support;

use spork_canvas::gesture::{Effect, Gesture};
use spork_canvas::place::swap_selected;
use spork_geom::Side;
use spork_model::PageId;
use spork_model::layout::SlotKey;
use spork_session::SelectionItem;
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

fn centre(f: &Fixture, index: u32) -> spork_canvas::viewport::ScreenPoint {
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
