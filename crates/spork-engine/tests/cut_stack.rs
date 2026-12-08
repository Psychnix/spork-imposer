// SPDX-License-Identifier: GPL-3.0-or-later

//! Cut and stack (plan 5.7): after cutting and stacking the piles in slot order, the items
//! run on in sequence.

mod common;

use common::*;
use spork_geom::{Length, Size};
use spork_model::ImposedJob;
use spork_model::common::Axis;
use spork_model::layout::{BlankSlots, Generator, StackOrder, WorkStyle};

fn cut(rows: u32, cols: u32) -> Generator {
    Generator::CutStack {
        rows,
        cols,
        slot_size: Size::new(Length::mm(90.0), Length::mm(50.0)),
        stack_order: StackOrder::RowMajor,
        max_stack: None,
        blank_slots: BlankSlots::AtEnd,
        duplex: false,
        copies: 1,
        items_per_slot: 1,
        sequential_lanes: 0,
        lane_axis: Axis::Rows,
    }
}

fn with(t: &mut TestJob, f: impl FnOnce(&mut Generator)) {
    f(&mut t.last_layout().generator);
}

/// Cuts every sheet and puts the piles on each other in `order` (block slot indices): the
/// page numbers from the top of the final stack. Within a pile the first printed sheet lies on
/// top.
fn stacked(job: &ImposedJob, order: &[usize]) -> Vec<usize> {
    order
        .iter()
        .flat_map(|&slot| {
            job.sheets
                .iter()
                .filter_map(move |s| s.front.placements.get(slot).and_then(page_no))
        })
        .collect()
}

#[test]
fn one_thousand_items_run_on_after_stacking() {
    let t =
        TestJob::new(1000, (90.0, 50.0), 0.0).layout(cut(4, 3), (320.0, 450.0), WorkStyle::Simplex);
    let job = t.impose();
    // 12 slots: ⌈1000 / 12⌉ = 84 sheets.
    assert_eq!(job.sheets.len(), 84);
    let order: Vec<usize> = (0..12).collect();
    assert_eq!(stacked(&job, &order), (1..=1000).collect::<Vec<_>>());
    // Slot j on sheet s carries item j·S + s.
    assert_eq!(page_no(&job.sheets[0].front.placements[1]), Some(85));
    assert_eq!(page_no(&job.sheets[83].front.placements[11]), None);
}

#[test]
fn snake_and_column_order() {
    for (order, slots) in [
        (StackOrder::Snake, vec![0, 1, 3, 2]),
        (StackOrder::ColMajor, vec![0, 2, 1, 3]),
    ] {
        let mut t = TestJob::new(10, (90.0, 50.0), 0.0).layout(
            cut(2, 2),
            (320.0, 450.0),
            WorkStyle::Simplex,
        );
        with(&mut t, |g| {
            if let Generator::CutStack { stack_order, .. } = g {
                *stack_order = order;
            }
        });
        let job = t.impose();
        assert_eq!(
            stacked(&job, &slots),
            (1..=10).collect::<Vec<_>>(),
            "{order:?}"
        );
    }
}

#[test]
fn blanks_spread_over_the_stacks() {
    let mut t =
        TestJob::new(10, (90.0, 50.0), 0.0).layout(cut(2, 2), (320.0, 450.0), WorkStyle::Simplex);
    with(&mut t, |g| {
        if let Generator::CutStack { blank_slots, .. } = g {
            *blank_slots = BlankSlots::Spread;
        }
    });
    let job = t.impose();
    assert_eq!(job.sheets.len(), 3);
    // Stacks of 3, 3, 2, 2: the last sheet has its blanks in the last two stacks.
    assert_eq!(pages_of(&job.sheets[2].front.placements), [3, 6, 0, 0]);
    assert_eq!(stacked(&job, &[0, 1, 2, 3]), (1..=10).collect::<Vec<_>>());
}

#[test]
fn stack_height_splits_long_runs_into_blocks() {
    let mut t =
        TestJob::new(20, (90.0, 50.0), 0.0).layout(cut(2, 2), (320.0, 450.0), WorkStyle::Simplex);
    with(&mut t, |g| {
        if let Generator::CutStack { max_stack, .. } = g {
            *max_stack = Some(3);
        }
    });
    let job = t.impose();
    // Blocks of 3 sheets (12 items) and 2 sheets (8 items).
    assert_eq!(job.sheets.len(), 5);
    assert_eq!(pages_of(&job.sheets[0].front.placements), [1, 4, 7, 10]);
    assert_eq!(pages_of(&job.sheets[3].front.placements), [13, 15, 17, 19]);
}

#[test]
fn duplex_items_and_copies() {
    let mut t = TestJob::new(4, (90.0, 50.0), 0.0).layout(
        cut(1, 2),
        (320.0, 225.0),
        WorkStyle::WorkAndBack,
    );
    with(&mut t, |g| {
        if let Generator::CutStack { duplex, copies, .. } = g {
            *duplex = true;
            *copies = 2;
        }
    });
    let job = t.impose();
    // Items 1/2, 1/2, 3/4, 3/4 on 2 slots: 2 sheets.
    assert_eq!(job.sheets.len(), 2);
    assert_eq!(pages_of(&job.sheets[0].front.placements), [1, 3]);
    assert_eq!(
        pages_of(&job.sheets[0].back.as_ref().unwrap().placements),
        [2, 4]
    );
}

#[test]
fn lanes_run_on_within_the_sheet() {
    let mut t =
        TestJob::new(12, (90.0, 50.0), 0.0).layout(cut(2, 3), (320.0, 450.0), WorkStyle::Simplex);
    with(&mut t, |g| {
        if let Generator::CutStack {
            sequential_lanes, ..
        } = g
        {
            *sequential_lanes = 2;
        }
    });
    let job = t.impose();
    // Two lanes of three slots; lane 0 takes items 1–3 and 4–6, lane 1 items 7–9 and 10–12.
    assert_eq!(job.sheets.len(), 2);
    assert_eq!(
        pages_of(&job.sheets[0].front.placements),
        [1, 2, 3, 7, 8, 9]
    );
    assert_eq!(
        pages_of(&job.sheets[1].front.placements),
        [4, 5, 6, 10, 11, 12]
    );
}
