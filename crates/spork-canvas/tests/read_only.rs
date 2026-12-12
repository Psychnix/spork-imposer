// SPDX-License-Identifier: GPL-3.0-or-later

//! A job that was opened read-only (spec `ui/canvas` 15, test 16): selecting, panning and
//! measuring go on, everything that would change the job sends nothing and says so with the
//! hint `ReadOnly`.

mod support;

use spork_canvas::gesture::{Button, Effect, Gesture, Hint, Key, Modifiers, Preview};
use spork_canvas::place::{
    add_guide, align_block, click_mark, delete_guide, lock_guide, set_guides, swap_selected,
};
use spork_canvas::viewport::ScreenPoint;
use spork_geom::{Point, Side};
use spork_model::MarkId;
use spork_model::PageId;
use spork_model::layout::{BlockAlignment, Guide, GuideOrientation, SlotKey};
use spork_model::marks::MarkDefRef;
use spork_session::{Request, SelectionItem, Tool};
use support::{Fixture, grid_2x2, mm};
use uuid::Uuid;

const NONE: Modifiers = Modifiers {
    shift: false,
    ctrl: false,
    alt: false,
};

fn key(index: u32) -> SlotKey {
    SlotKey {
        side: Side::Front,
        index,
    }
}

fn read_only() -> Fixture {
    let mut f = Fixture::new(grid_2x2());
    f.read_only = true;
    f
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

fn centre(f: &Fixture, index: u32) -> ScreenPoint {
    f.screen(f.scene().slot(key(index)).expect("a slot").trim.center())
}

/// Whether anything of the effects would change the job.
fn changes(effects: &[Effect]) -> bool {
    effects.iter().any(|e| {
        matches!(
            e,
            Effect::Request(
                Request::BeginTx { .. }
                    | Request::Dispatch { .. }
                    | Request::CommitTx { .. }
                    | Request::CancelTx { .. }
            ) | Effect::Assign { .. }
                | Effect::Swap { .. }
        )
    })
}

fn says_read_only(effects: &[Effect]) -> bool {
    effects.contains(&Effect::Hint(Hint::ReadOnly))
}

/// Presses at the centre of slot 0, drags to the right in five frames and lets go: what the
/// gesture asked for.
fn drag_slot_0(f: &Fixture) -> Vec<Effect> {
    let from = centre(f, 0);
    let ctx = f.ctx();
    let mut g = Gesture::new();
    let mut all = g.press(&ctx, from, Button::Primary, NONE);
    for step in 1..=5 {
        let to = ScreenPoint::new(from.x + 12.0 * f64::from(step), from.y);
        all.extend(g.drag(&ctx, to, NONE));
        all.extend(g.flush(&ctx));
    }
    all.extend(g.release(&ctx, ScreenPoint::new(from.x + 60.0, from.y), NONE));
    assert!(!g.is_active());
    assert!(!g.in_transaction());
    all
}

#[test]
fn a_drag_of_a_slot_selects_it_and_moves_nothing() {
    let f = read_only();
    let all = drag_slot_0(&f);
    assert!(
        all.iter()
            .any(|e| matches!(e, Effect::Request(Request::UpdateView { .. }))),
        "the press still selects: {all:?}"
    );
    assert!(!changes(&all), "{all:?}");
    assert!(says_read_only(&all), "{all:?}");
}

#[test]
fn the_same_drag_of_a_job_that_can_be_changed_moves_the_slot() {
    let f = Fixture::new(grid_2x2());
    let all = drag_slot_0(&f);
    assert!(changes(&all), "the control moves the slot: {all:?}");
    assert!(!says_read_only(&all));
}

#[test]
fn a_click_selects_a_slot_as_before() {
    let f = read_only();
    let mut g = Gesture::new();
    let at = centre(&f, 1);
    let ctx = f.ctx();
    let mut all = g.press(&ctx, at, Button::Primary, NONE);
    all.extend(g.release(&ctx, at, NONE));
    assert!(
        all.iter()
            .any(|e| matches!(e, Effect::Request(Request::UpdateView { .. }))),
        "{all:?}"
    );
    assert!(!changes(&all));
    assert!(!says_read_only(&all), "a click is no attempt to change");
}

#[test]
fn a_rubber_band_and_the_measure_tool_still_work() {
    let mut f = read_only();
    // Over the empty paper a drag is a rubber band: it selects.
    let paper = f.scene().paper;
    let from = f.screen(Point::new(paper.x0 + 2.0, paper.y0 + 2.0));
    let to = ScreenPoint::new(from.x + 200.0, from.y + 200.0);
    {
        let ctx = f.ctx();
        let mut g = Gesture::new();
        let mut all = g.press(&ctx, from, Button::Primary, NONE);
        all.extend(g.drag(&ctx, to, NONE));
        assert!(
            all.iter()
                .any(|e| matches!(e, Effect::Preview(Preview::RubberBand { .. }))),
            "{all:?}"
        );
        all.extend(g.release(&ctx, to, NONE));
        assert!(!changes(&all), "{all:?}");
        assert!(!says_read_only(&all), "{all:?}");
    }

    f.tool = Tool::Measure;
    let ctx = f.ctx();
    let mut g = Gesture::new();
    let mut all = g.press(&ctx, centre(&f, 0), Button::Primary, NONE);
    all.extend(g.drag(&ctx, centre(&f, 1), NONE));
    assert!(
        all.iter()
            .any(|e| matches!(e, Effect::Preview(Preview::Measure { .. }))),
        "{all:?}"
    );
    assert!(!says_read_only(&all));
}

#[test]
fn dragging_a_slot_onto_another_with_the_tool_assign_swaps_nothing() {
    let mut f = read_only();
    f.tool = Tool::Assign;
    let ctx = f.ctx();
    let mut g = Gesture::new();
    let mut all = g.press(&ctx, centre(&f, 0), Button::Primary, NONE);
    all.extend(g.drag(&ctx, centre(&f, 3), NONE));
    all.extend(g.release(&ctx, centre(&f, 3), NONE));
    assert!(!changes(&all), "{all:?}");
    assert!(says_read_only(&all), "{all:?}");
}

#[test]
fn the_arrow_keys_move_nothing() {
    let mut f = read_only();
    select(&mut f, &[0]);
    let ctx = f.ctx();
    let mut g = Gesture::new();
    let sent = g.key(&ctx, Key::Left, NONE);
    assert!(!changes(&sent), "{sent:?}");
    assert!(says_read_only(&sent));
}

#[test]
fn pages_dropped_on_a_slot_are_not_assigned() {
    let f = read_only();
    let pages = vec![PageId::from(Uuid::from_u128(1))];
    let sent = Gesture::drop_pages(&f.ctx(), centre(&f, 2), pages);
    assert!(!changes(&sent), "{sent:?}");
    assert!(says_read_only(&sent));
}

#[test]
fn swapping_two_selected_slots_sends_nothing() {
    let mut f = read_only();
    select(&mut f, &[0, 1]);
    let sent = swap_selected(&f.ctx());
    assert!(!changes(&sent), "{sent:?}");
    assert!(says_read_only(&sent));
}

#[test]
fn guides_cannot_be_added_locked_or_deleted() {
    let f = read_only();
    let ctx = f.ctx();
    for sent in [
        add_guide(&ctx, GuideOrientation::Vertical, mm(20.0)),
        set_guides(
            &ctx,
            &[Guide {
                orientation: GuideOrientation::Horizontal,
                position: mm(5.0),
                locked: false,
            }],
        ),
    ] {
        assert!(!changes(&sent), "{sent:?}");
        assert!(says_read_only(&sent));
    }

    // With a guide in the layout, locking and deleting it do not send either.
    let mut job = grid_2x2();
    job.job.layouts[0].guides.push(Guide {
        orientation: GuideOrientation::Vertical,
        position: mm(10.0),
        locked: false,
    });
    let mut f = Fixture::new(job);
    f.read_only = true;
    let ctx = f.ctx();
    for sent in [lock_guide(&ctx, 0), delete_guide(&ctx, 0)] {
        assert!(!changes(&sent), "{sent:?}");
        assert!(says_read_only(&sent));
    }
}

#[test]
fn the_block_does_not_align_and_no_mark_is_placed() {
    let f = read_only();
    let ctx = f.ctx();
    let other = if ctx.layout.alignment == BlockAlignment::Center {
        BlockAlignment::Gripper
    } else {
        BlockAlignment::Center
    };
    let sent = align_block(&ctx, other);
    // A block that cannot move says nothing; one that can says read-only. Either way: nothing
    // is sent.
    assert!(!changes(&sent), "{sent:?}");

    let sent = click_mark(
        &ctx,
        centre(&f, 0),
        spork_canvas::place::Reference::Sheet,
        MarkDefRef::Library {
            id: spork_model::AssetId::new("crop-marks").expect("an id"),
        },
        MarkId::from(Uuid::from_u128(9)),
        serde_json::Map::new(),
    );
    assert!(!changes(&sent), "{sent:?}");
    assert!(says_read_only(&sent), "{sent:?}");
}
