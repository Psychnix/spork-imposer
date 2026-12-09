// SPDX-License-Identifier: GPL-3.0-or-later

//! Cut and stack (plan 5.7): the printed stack is cut and the piles are put on each other in
//! slot order, so that the items run on in sequence.

use spork_geom::Size;
use spork_model::common::Axis;
use spork_model::layout::{BlankSlots, BleedSpec, StackOrder};
use spork_model::{Issue, IssueCode, IssueLoc};

use super::nup::{fill_of, grid_block};
use super::{Context, Fill, GenSheet, Generated};

/// Parameters of the generator.
pub(super) struct Params {
    pub rows: u32,
    pub cols: u32,
    pub slot: Size,
    pub order: StackOrder,
    pub max_stack: Option<u32>,
    pub blanks: BlankSlots,
    pub duplex: bool,
    pub copies: u32,
    pub lanes: u32,
    pub lane_axis: Axis,
}

/// An item: a front page and the page behind it.
#[derive(Clone, Copy, Debug)]
struct Item {
    front: usize,
    back: Option<usize>,
}

pub(super) fn generate(ctx: &Context<'_>, p: &Params, issues: &mut Vec<Issue>) -> Generated {
    let gutters = ctx.layout.gutters;
    let block = grid_block(
        p.rows,
        p.cols,
        p.slot,
        gutters.between_columns.to_pt(),
        gutters.between_rows.to_pt(),
        BleedSpec::default(),
    );
    let units: Vec<Item> = if p.duplex {
        ctx.assigned
            .chunks(2)
            .map(|c| Item {
                front: c[0],
                back: c.get(1).copied(),
            })
            .collect()
    } else {
        ctx.assigned
            .iter()
            .map(|&f| Item {
                front: f,
                back: None,
            })
            .collect()
    };
    let items: Vec<Item> = units
        .iter()
        .flat_map(|u| std::iter::repeat_n(*u, usize::try_from(p.copies.max(1)).unwrap_or(1)))
        .collect();

    // Stacking units: single slots, or lanes of slots filled in sequence.
    let groups = stacking_groups(ctx, p, issues);
    let per_group = groups.first().map_or(1, Vec::len).max(1);
    let k = groups.len().max(1);
    let unit_count = items.len().div_ceil(per_group);
    let chunk = p.max_stack.filter(|&m| m > 0).map_or(usize::MAX, |m| {
        usize::try_from(m).unwrap_or(usize::MAX).saturating_mul(k)
    });

    let n_slots = block.slots.len();
    let mut sheets = Vec::new();
    let mut start = 0;
    while start < unit_count {
        let n = (unit_count - start).min(chunk);
        let s_count = n.div_ceil(k);
        let sizes = stack_sizes(n, k, s_count, p.blanks);
        let firsts: Vec<usize> = sizes
            .iter()
            .scan(0, |acc, &size| {
                let first = *acc;
                *acc += size;
                Some(first)
            })
            .collect();
        for s in 0..s_count {
            let mut front = vec![Fill::default(); n_slots];
            let mut back = vec![Fill::default(); n_slots];
            for (j, group) in groups.iter().enumerate() {
                if s >= sizes[j] {
                    continue;
                }
                let unit = start + firsts[j] + s;
                for (q, &slot) in group.iter().enumerate() {
                    let seq = unit * per_group + q;
                    if let Some(item) = items.get(seq) {
                        let seq = Some(u64::try_from(seq).unwrap_or(u64::MAX));
                        front[slot] = Fill {
                            seq,
                            ..fill_of(ctx, item.front)
                        };
                        back[slot] = item.back.map_or(Fill::default(), |b| Fill {
                            seq,
                            ..fill_of(ctx, b)
                        });
                    }
                }
            }
            if !p.duplex {
                back.clear();
            }
            sheets.push(GenSheet {
                block: 0,
                front,
                back,
                yield_per_sheet: 1,
                copies: None,
            });
        }
        start += n;
    }
    Generated {
        blocks: vec![block],
        sheets,
        ..Generated::default()
    }
}

/// How many units each of `k` stacks takes for `n` units on `s` sheets: full stacks first and
/// the rest empty (`AtEnd`), or every stack full or one short (`Spread`).
fn stack_sizes(n: usize, k: usize, s: usize, blanks: BlankSlots) -> Vec<usize> {
    match blanks {
        BlankSlots::AtEnd => (0..k).map(|j| n.saturating_sub(j * s).min(s)).collect(),
        BlankSlots::Spread => {
            let short = s * k - n;
            (0..k)
                .map(|j| if j < k - short { s } else { s - 1 })
                .collect()
        }
    }
}

/// The stacking units in stack order, each a list of block slots filled in sequence.
fn stacking_groups(ctx: &Context<'_>, p: &Params, issues: &mut Vec<Issue>) -> Vec<Vec<usize>> {
    let (rows, cols) = (p.rows as usize, p.cols as usize);
    if p.lanes == 0 {
        return slot_order(p.order, rows, cols)
            .into_iter()
            .map(|s| vec![s])
            .collect();
    }
    let lines = match p.lane_axis {
        Axis::Rows => rows,
        Axis::Cols => cols,
    };
    let mut lanes = p.lanes as usize;
    if lanes > lines || lines % lanes != 0 {
        issues.push(
            Issue::new(
                IssueCode::InvalidValue,
                IssueLoc::Layout { id: ctx.layout.id },
            )
            .arg("field", "sequential_lanes")
            .arg("value", p.lanes),
        );
        lanes = lines;
    }
    let per_lane = lines / lanes;
    (0..lanes)
        .map(|l| match p.lane_axis {
            // Rows of the lane, each from the left.
            Axis::Rows => (l * per_lane..(l + 1) * per_lane)
                .flat_map(|r| (0..cols).map(move |c| r * cols + c))
                .collect(),
            // Columns of the lane, each from the top.
            Axis::Cols => (l * per_lane..(l + 1) * per_lane)
                .flat_map(|c| (0..rows).map(move |r| r * cols + c))
                .collect(),
        })
        .collect()
}

/// Block slots (row by row from the top left) in the order the stacks are put together.
fn slot_order(order: StackOrder, rows: usize, cols: usize) -> Vec<usize> {
    match order {
        StackOrder::RowMajor => (0..rows * cols).collect(),
        StackOrder::ColMajor => (0..cols)
            .flat_map(|c| (0..rows).map(move |r| r * cols + c))
            .collect(),
        StackOrder::Snake => (0..rows)
            .flat_map(|r| {
                (0..cols).map(move |c| r * cols + if r % 2 == 0 { c } else { cols - 1 - c })
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stack_sizes_at_end_and_spread() {
        assert_eq!(stack_sizes(10, 4, 3, BlankSlots::AtEnd), [3, 3, 3, 1]);
        assert_eq!(stack_sizes(10, 4, 3, BlankSlots::Spread), [3, 3, 2, 2]);
        assert_eq!(stack_sizes(12, 4, 3, BlankSlots::Spread), [3, 3, 3, 3]);
    }

    #[test]
    fn snake_order() {
        assert_eq!(slot_order(StackOrder::Snake, 2, 3), [0, 1, 2, 5, 4, 3]);
        assert_eq!(slot_order(StackOrder::ColMajor, 2, 2), [0, 2, 1, 3]);
    }
}
