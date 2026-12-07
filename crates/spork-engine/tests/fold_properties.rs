// SPDX-License-Identifier: GPL-3.0-or-later

//! Invariants of the fold simulation (plan 5.3 item 6, 9.2 #4) over random fold sequences:
//! every page once, recto and verso on one cell, pages across the spine add up to P + 1,
//! every edge between two cells creased once, and a stack of sheets folds like one sheet.

use proptest::prelude::*;
use spork_engine::fold::{FoldCell, FoldLayout, Panels, SpineSide, simulate, simulate_stack};
use spork_geom::{Edge, Quadrant};
use spork_model::AssetId;
use spork_model::common::Grid;
use spork_model::marks::{Fold, FoldAxis, FoldDirection, FoldPart, FoldPosition, FoldScheme};

/// One step that divides the extent along `axis` by `factor` (2: one fold in half, 3: a fold
/// at a third and one in half).
#[derive(Clone, Debug)]
struct Step {
    axis: FoldAxis,
    factor: u32,
    folds: [(FoldPart, FoldDirection); 2],
}

fn part() -> impl Strategy<Value = FoldPart> {
    prop_oneof![Just(FoldPart::First), Just(FoldPart::Second)]
}

fn direction() -> impl Strategy<Value = FoldDirection> {
    prop_oneof![Just(FoldDirection::Over), Just(FoldDirection::Under)]
}

fn step() -> impl Strategy<Value = Step> {
    (
        prop_oneof![Just(FoldAxis::V), Just(FoldAxis::H)],
        prop_oneof![Just(2u32), Just(2), Just(3)],
        part(),
        direction(),
        part(),
        direction(),
    )
        .prop_map(|(axis, factor, p1, d1, p2, d2)| Step {
            axis,
            factor,
            folds: [(p1, d1), (p2, d2)],
        })
}

fn spine() -> impl Strategy<Value = SpineSide> {
    prop_oneof![
        Just(SpineSide::Left),
        Just(SpineSide::Right),
        Just(SpineSide::Top)
    ]
}

fn scheme(steps: &[Step]) -> FoldScheme {
    let mut grid = Grid { cols: 1, rows: 1 };
    let mut folds = Vec::new();
    for s in steps {
        let fold = |value: f64, (which, direction): (FoldPart, FoldDirection)| Fold {
            axis: s.axis,
            at: FoldPosition::Fraction { value },
            direction,
            which,
        };
        match s.axis {
            FoldAxis::V => grid.cols *= s.factor,
            FoldAxis::H => grid.rows *= s.factor,
        }
        if s.factor == 3 {
            // The first third moves onto the middle one; for `Second` the last third.
            let at = match s.folds[0].0 {
                FoldPart::First => 1.0 / 3.0,
                FoldPart::Second => 2.0 / 3.0,
            };
            folds.push(fold(at, s.folds[0]));
        }
        folds.push(fold(0.5, s.folds[1]));
    }
    FoldScheme {
        id: AssetId::new("fold.random").expect("id"),
        name: "random".into(),
        pages: 2 * grid.cols * grid.rows,
        grid,
        folds,
        panels: vec![],
        spine_fold_index: None,
        jdf_name: None,
    }
}

/// The cell beyond `edge` of the front cell at `col`, `row`.
fn neighbour(layout: &FoldLayout, col: u32, row: u32, edge: Edge) -> Option<(u32, u32)> {
    let (c, r) = (i64::from(col), i64::from(row));
    let (c, r) = match edge {
        Edge::Left => (c - 1, r),
        Edge::Right => (c + 1, r),
        Edge::Top => (c, r + 1),
        Edge::Bottom => (c, r - 1),
    };
    let inside = (0..i64::from(layout.grid.cols)).contains(&c)
        && (0..i64::from(layout.grid.rows)).contains(&r);
    inside.then(|| (u32::try_from(c).unwrap_or(0), u32::try_from(r).unwrap_or(0)))
}

fn mirrored(q: Quadrant) -> Quadrant {
    match q {
        Quadrant::R90 => Quadrant::R270,
        Quadrant::R270 => Quadrant::R90,
        other => other,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn every_fold_sequence_keeps_the_invariants(
        steps in prop::collection::vec(step(), 1..=5),
        spine in spine(),
    ) {
        let scheme = scheme(&steps);
        // Every generated sequence ends in one stack.
        let layout = simulate(&scheme, spine).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let pages = layout.pages();
        // Folds in half only: both sides of every fold hold the same number of layers, as in
        // a signature for saddle stitching.
        let halves = steps.iter().all(|s| s.factor == 2);

        // Every page exactly once.
        let mut all: Vec<u32> = layout.front.iter().chain(&layout.back).map(|c| c.folio).collect();
        all.sort_unstable();
        prop_assert_eq!(all, (1..=pages).collect::<Vec<_>>());

        let cols = layout.grid.cols;
        for row in 0..layout.grid.rows {
            for col in 0..cols {
                let front: FoldCell = layout.front_at(col, row);
                let back: FoldCell = layout.back_at(cols - 1 - col, row);
                // Recto and verso of one leaf share the cell.
                prop_assert_eq!(front.leaf, back.leaf);
                let (low, high) = (front.folio.min(back.folio), front.folio.max(back.folio));
                prop_assert_eq!(low % 2, 1);
                prop_assert_eq!(high, low + 1);
                prop_assert_eq!(low, 2 * front.leaf + 1);
                // Seen through the sheet the spine is the same edge.
                let through = match back.spine {
                    Edge::Left => Edge::Right,
                    Edge::Right => Edge::Left,
                    other => other,
                };
                prop_assert_eq!(front.spine, through);
                // Both faces read upright once the leaf is turned over the spine: with the
                // spine at the side the head stays, at the top it flips.
                let expected = match spine {
                    SpineSide::Top => mirrored(front.head.then(Quadrant::R180)),
                    SpineSide::Left | SpineSide::Right => mirrored(front.head),
                };
                prop_assert_eq!(back.head, expected);
                // Cells joined at the spine are conjugate leaves; their pages on the same
                // face add up to P + 1.
                if let Some((c, r)) = neighbour(&layout, col, row, front.spine) {
                    let other = layout.front_at(c, r);
                    let facing = match front.spine {
                        Edge::Left => Edge::Right,
                        Edge::Right => Edge::Left,
                        Edge::Top => Edge::Bottom,
                        Edge::Bottom => Edge::Top,
                    };
                    if halves && other.spine == facing {
                        prop_assert_eq!(other.leaf + front.leaf + 1, layout.front.len() as u32);
                        prop_assert_eq!(front.folio + other.folio, pages + 1);
                        // Conjugate leaves lie on both sides of the spine fold.
                        prop_assert_ne!(front.first_half, other.first_half);
                    }
                }
            }
        }

        // Every edge between two cells is creased exactly once.
        let rows = layout.grid.rows;
        let mut edges: Vec<(bool, u32, u32)> = layout
            .creases
            .iter()
            .map(|c| (c.axis == FoldAxis::V, c.line, c.along))
            .collect();
        edges.sort_unstable();
        let mut expected: Vec<(bool, u32, u32)> = (1..cols)
            .flat_map(|line| (0..rows).map(move |along| (true, line, along)))
            .chain((1..rows).flat_map(|line| (0..cols).map(move |along| (false, line, along))))
            .collect();
        expected.sort_unstable();
        prop_assert_eq!(edges, expected);
        // Both cells along a crease of the spine fold have their spine there.
        let spine_fold = u32::try_from(scheme.folds.len()).unwrap_or(1) - 1;
        for c in layout.creases.iter().filter(|c| c.fold == spine_fold) {
            let (before, after, edges) = match c.axis {
                FoldAxis::V => (
                    layout.front_at(c.line - 1, c.along),
                    layout.front_at(c.line, c.along),
                    (Edge::Right, Edge::Left),
                ),
                FoldAxis::H => (
                    layout.front_at(c.along, c.line - 1),
                    layout.front_at(c.along, c.line),
                    (Edge::Top, Edge::Bottom),
                ),
            };
            prop_assert_eq!((before.spine, after.spine), edges);
        }
    }

    #[test]
    fn a_stack_folds_like_one_sheet(
        steps in prop::collection::vec(step(), 1..=4),
        spine in spine(),
        sheets in 1u32..=3,
    ) {
        let scheme = scheme(&steps);
        let one = simulate(&scheme, spine).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let stack = simulate_stack(&scheme, spine, &Panels::unit(scheme.grid), sheets)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(stack.len(), sheets as usize);
        let pages = one.pages() * sheets;
        let mut all: Vec<u32> = stack
            .iter()
            .flat_map(|l| l.front.iter().chain(&l.back))
            .map(|c| c.folio)
            .collect();
        all.sort_unstable();
        prop_assert_eq!(all, (1..=pages).collect::<Vec<_>>());
        for layout in &stack {
            prop_assert_eq!(&layout.creases, &one.creases);
            for (a, b) in layout.front.iter().zip(&one.front).chain(layout.back.iter().zip(&one.back)) {
                prop_assert_eq!((a.head, a.spine, a.first_half), (b.head, b.spine, b.first_half));
                prop_assert_eq!(a.folio % 2 == 1, b.folio % 2 == 1);
            }
        }
    }
}
