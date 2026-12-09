// SPDX-License-Identifier: GPL-3.0-or-later

//! Sequential n-up (plan 5.8): pages in sequence on a grid, with copies, a filled or empty last
//! sheet, duplex pairs and both kinds of head binding.

use std::collections::BTreeMap;

use spork_geom::{Quadrant, Rect, Size};
use spork_model::Issue;
use spork_model::job::HeadBindBack;
use spork_model::layout::{BleedSpec, DuplexMode, FillLastSheet, NUpOrder};

use super::{Context, Fill, GenSheet, Generated};
use crate::form::{Block, BlockSlot};

/// Parameters of the generator.
pub(super) struct Params<'a> {
    pub rows: u32,
    pub cols: u32,
    pub slot: Size,
    pub order: &'a NUpOrder,
    pub copies: u32,
    pub fill: FillLastSheet,
    pub duplex: DuplexMode,
}

/// A front page and the page that backs it.
#[derive(Clone, Copy, Debug)]
struct Unit {
    front: Option<usize>,
    back: Option<usize>,
}

pub(super) fn generate(ctx: &Context<'_>, p: &Params<'_>, _issues: &mut Vec<Issue>) -> Generated {
    let gutters = ctx.layout.gutters;
    let block = grid_block(
        p.rows,
        p.cols,
        p.slot,
        gutters.between_columns.to_pt(),
        gutters.between_rows.to_pt(),
        BleedSpec::default(),
    );
    let head_bind = ctx.head_bind();
    let mut block = block;
    if head_bind == Some(HeadBindBack::Rotated180) && p.duplex == DuplexMode::DuplexPairs {
        for slot in &mut block.slots {
            slot.back_turn = slot.turn.inverse().then(Quadrant::R180);
        }
    }

    let units = units(ctx, p.duplex, head_bind);
    let mut items: Vec<Unit> = Vec::new();
    for unit in &units {
        // Variable data sets the copies of its single unit (Spec VDP 3).
        let n = match (unit.front, ctx.pieces) {
            (Some(f), None) => ctx.copies(f, p.copies),
            _ => p.copies,
        };
        items.extend(std::iter::repeat_n(*unit, usize::try_from(n).unwrap_or(0)));
    }
    let order = slot_order(p.order, p.rows, p.cols);
    let per_sheet = order.len().max(1);
    let count = items.len().div_ceil(per_sheet);
    let n_slots = block.slots.len();
    let fill = |pos: Option<usize>| pos.map_or(Fill::default(), |i| fill_of(ctx, i));
    let sheets = (0..count)
        .map(|s| {
            let mut front = vec![Fill::default(); n_slots];
            let mut back = vec![Fill::default(); n_slots];
            for (j, &slot) in order.iter().enumerate() {
                let k = s * per_sheet + j;
                let item = match (items.get(k), p.fill) {
                    (Some(u), _) => Some(*u),
                    (None, FillLastSheet::Cycle) if !items.is_empty() => {
                        Some(items[k % items.len()])
                    }
                    (None, _) => None,
                };
                if let Some(u) = item {
                    // Pieces count in the order of the sequence (spec `engine-marken` 7.8).
                    let seq = Some(u64::try_from(k).unwrap_or(u64::MAX));
                    let numbered = |pos: Option<usize>| match fill(pos) {
                        f if f.page.is_some() => Fill { seq, ..f },
                        f => f,
                    };
                    front[slot] = numbered(u.front);
                    back[slot] = numbered(u.back);
                }
            }
            if p.duplex == DuplexMode::Off {
                back.clear();
            }
            let yield_per_sheet = min_occurrence(&front);
            GenSheet {
                block: 0,
                front,
                back,
                yield_per_sheet,
                copies: None,
            }
        })
        .collect();
    Generated {
        blocks: vec![block],
        sheets,
        ..Generated::default()
    }
}

/// The page at `pos` with its folio.
pub(super) fn fill_of(ctx: &Context<'_>, pos: usize) -> Fill {
    Fill {
        page: Some(pos),
        folio: ctx.pages[pos].folio,
        ..Fill::default()
    }
}

/// Front and back pages in order.
fn units(ctx: &Context<'_>, duplex: DuplexMode, head_bind: Option<HeadBindBack>) -> Vec<Unit> {
    let pages = ctx.assigned;
    match (duplex, head_bind) {
        (DuplexMode::Off, _) => pages
            .iter()
            .map(|&f| Unit {
                front: Some(f),
                back: None,
            })
            .collect(),
        // Leaf i carries page i in front and page N+1−i on the back.
        (DuplexMode::DuplexPairs, Some(HeadBindBack::Reversed)) => {
            let n = pages.len();
            let leaves = n.div_ceil(2);
            (0..leaves)
                .map(|i| Unit {
                    front: Some(pages[i]),
                    back: (n - 1 - i >= leaves).then(|| pages[n - 1 - i]),
                })
                .collect()
        }
        (DuplexMode::DuplexPairs, _) => pages
            .chunks(2)
            .map(|c| Unit {
                front: Some(c[0]),
                back: c.get(1).copied(),
            })
            .collect(),
    }
}

/// Block slot indices in the order they are filled. Block slots run row by row from the top
/// left.
pub(super) fn slot_order(order: &NUpOrder, rows: u32, cols: u32) -> Vec<usize> {
    let (rows, cols) = (rows as usize, cols as usize);
    match order {
        NUpOrder::ZRow => (0..rows * cols).collect(),
        NUpOrder::NCol => (0..cols)
            .flat_map(|c| (0..rows).map(move |r| r * cols + c))
            .collect(),
        NUpOrder::Custom { order } => {
            let mut seen = vec![false; rows * cols];
            order
                .iter()
                .filter_map(|&i| {
                    let i = usize::try_from(i).ok()?;
                    (i < seen.len() && !std::mem::replace(&mut seen[i], true)).then_some(i)
                })
                .collect()
        }
    }
}

/// A grid of equal slots, row by row from the top left, all with the head up.
pub(super) fn grid_block(
    rows: u32,
    cols: u32,
    slot: Size,
    gap_x: f64,
    gap_y: f64,
    bleed: BleedSpec,
) -> Block {
    let (fr, fc) = (f64::from(rows), f64::from(cols));
    let size = Size::new(
        fc * slot.w + (fc - 1.0) * gap_x,
        fr * slot.h + (fr - 1.0) * gap_y,
    );
    let slots = (0..rows)
        .flat_map(|r| (0..cols).map(move |c| (r, c)))
        .map(|(r, c)| {
            let x = f64::from(c) * (slot.w + gap_x);
            let y = f64::from(rows - 1 - r) * (slot.h + gap_y);
            BlockSlot::new(Rect::new(x, y, x + slot.w, y + slot.h), Quadrant::R0, bleed)
        })
        .collect();
    Block {
        size,
        slots,
        folds: Vec::new(),
        absolute: false,
        split_gap: (gap_x, gap_y),
        pieces: Vec::new(),
    }
}

/// Finished pieces on a sheet: how often the rarest page appears.
pub(super) fn min_occurrence(fills: &[Fill]) -> u32 {
    let mut count: BTreeMap<usize, u32> = BTreeMap::new();
    for f in fills {
        if let Some(p) = f.page {
            *count.entry(p).or_default() += 1;
        }
    }
    count.values().copied().min().unwrap_or(1)
}
