// SPDX-License-Identifier: GPL-3.0-or-later

//! Gang runs (plan 5.9, spec `engine-geometrie` 7h): several products on one sheet. The
//! planner finds patterns and spreads the quantities over them; every pattern becomes a form
//! with a run of its own.

mod blocks;
mod lp;
mod pack;
mod plan;

use spork_geom::{Quadrant, Rect, Size};
use spork_model::job::SizeSpec;
use spork_model::layout::{BleedSpec, GangItem, GangStrategy, WorkStyle};
use spork_model::{GangItemId, Issue, IssueCode, IssueLoc};

use super::nup::fill_of;
use super::{Context, Fill, GenSheet, Generated};
use crate::form::{Block, BlockSlot};
use pack::Spec;
use plan::Planner;

/// Settings of a gang layout.
pub(crate) struct Params<'a> {
    /// The items.
    pub items: &'a [GangItem],
    /// What to optimise for.
    pub strategy: GangStrategy,
    /// Only patterns the guillotine can cut.
    pub guillotine_only: bool,
    /// Only block patterns: strips, rows, pieces.
    pub blocks: bool,
    /// Gap between pieces, in points.
    pub spacing: f64,
    /// Limit on forms.
    pub max_forms: Option<u32>,
    /// Cost of a form in sheets.
    pub form_cost: f64,
}

/// What the pipeline needs to report a gang layout.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GenGang {
    /// Every item: id, quantity and the page that marks its pieces (`None` when left out).
    pub items: Vec<(GangItemId, u64, Option<usize>)>,
    /// Sheets of the LP relaxation with unit costs, rounded up.
    pub lp_sheets: u64,
}

/// An item that takes part.
struct Entry {
    /// Index in the list of items.
    index: usize,
    /// Its pages: the first on the front, the second behind it.
    pages: Vec<usize>,
    /// Trimmed size in the page's own orientation.
    size: Size,
    /// Bleed on every edge.
    bleed: f64,
}

/// Lays out a gang run.
pub(crate) fn generate(ctx: &Context<'_>, p: &Params<'_>, issues: &mut Vec<Issue>) -> Generated {
    let loc = || IssueLoc::Layout { id: ctx.layout.id };
    let Some(room) = ctx.room((p.spacing, p.spacing)) else {
        issues.push(
            Issue::new(IssueCode::InvalidValue, loc())
                .arg("field", "sheet.size")
                .arg("value", "auto"),
        );
        return Generated::default();
    };
    let left_out = |issues: &mut Vec<Issue>, name: &str, cause: &str| {
        issues.push(
            Issue::new(IssueCode::GangItemLeftOut, loc())
                .arg("product", name)
                .arg("cause", cause),
        );
    };
    let names: Vec<String> = p
        .items
        .iter()
        .map(|item| {
            ctx.products
                .iter()
                .find(|pr| pr.id == item.product)
                .map_or_else(String::new, |pr| pr.name.clone())
        })
        .collect();
    let mut entries: Vec<Entry> = Vec::new();
    let mut seen = Vec::new();
    for (index, item) in p.items.iter().enumerate() {
        let Some(product) = ctx.products.iter().find(|pr| pr.id == item.product) else {
            continue;
        };
        if item.quantity == 0 {
            continue;
        }
        if seen.contains(&product.id) {
            left_out(issues, &names[index], "duplicate");
            continue;
        }
        seen.push(product.id);
        let parts: Vec<_> = product.parts.iter().map(|part| part.id).collect();
        let pages: Vec<usize> = ctx
            .assigned
            .iter()
            .copied()
            .filter(|&pos| {
                ctx.pages[pos]
                    .part
                    .is_some_and(|part| parts.contains(&part))
            })
            .collect();
        let fixed = match &product.finished_size {
            SizeSpec::Fixed { size } => Some(size.to_pt()),
            SizeSpec::FromPages => None,
        };
        let size = pages
            .first()
            .and_then(|&pos| ctx.pages[pos].trim_size())
            .or(fixed);
        let (Some(size), 1..=2) = (size, pages.len()) else {
            left_out(issues, &names[index], "pages");
            continue;
        };
        let bleed = pages
            .iter()
            .map(|&pos| {
                let b = ctx.pages[pos].frame(size).bleed;
                b.left.max(b.right).max(b.top).max(b.bottom)
            })
            .fold(0.0, f64::max);
        let (w, h) = (
            size.w + 2.0 * bleed + p.spacing,
            size.h + 2.0 * bleed + p.spacing,
        );
        let (rw, rh) = (room.w + p.spacing, room.h + p.spacing);
        let fits = (w <= rw + 1e-6 && h <= rh + 1e-6)
            || (item.allow_rotation && h <= rw + 1e-6 && w <= rh + 1e-6);
        if !fits {
            left_out(issues, &names[index], "size");
            continue;
        }
        entries.push(Entry {
            index,
            pages,
            size,
            bleed,
        });
    }

    // A doubled form prints its pattern twice a sheet: the planner covers half of each
    // quantity.
    let doubled = matches!(
        ctx.work_style,
        WorkStyle::WorkAndTurn | WorkStyle::WorkAndTumble
    );
    let share = |quantity: u64| {
        if doubled {
            quantity.div_ceil(2)
        } else {
            quantity
        }
    };
    let lambda = match p.strategy {
        GangStrategy::MinSheets => 0.0,
        GangStrategy::MinWaste => 1.0,
    };
    let (planner, plan) = loop {
        if entries.is_empty() {
            return Generated {
                gang: Some(outcome(p, &entries, 0)),
                ..Generated::default()
            };
        }
        let mut planner = Planner::new(
            entries
                .iter()
                .map(|e| Spec {
                    w: e.size.w + 2.0 * e.bleed + p.spacing,
                    h: e.size.h + 2.0 * e.bleed + p.spacing,
                    turnable: p.items[e.index].allow_rotation,
                    quantity: share(p.items[e.index].quantity),
                })
                .collect(),
            entries.iter().map(|e| e.bleed).collect(),
            entries.iter().map(|e| e.size.w * e.size.h).collect(),
            entries.iter().map(|e| p.items[e.index].priority).collect(),
            (room.w, room.h),
            p.spacing,
            (p.guillotine_only, p.blocks),
            lambda,
            p.form_cost,
        );
        planner.generate();
        let all: Vec<usize> = (0..planner.pool.len()).collect();
        let first = planner
            .integer(&all, true)
            .expect("every item fits alone, so the patterns cover all items");
        let plan = planner.improve(first);
        let limit = p.max_forms.map_or(usize::MAX, |k| k.max(1) as usize);
        match planner.force(plan, limit) {
            Some(plan) => break (planner, plan),
            None => {
                // The lowest priority goes first; of equals the last item.
                let k = (0..entries.len())
                    .min_by(|&a, &b| {
                        let pa = p.items[entries[a].index].priority;
                        let pb = p.items[entries[b].index].priority;
                        pa.cmp(&pb).then(b.cmp(&a))
                    })
                    .expect("entries is not empty");
                let gone = entries.remove(k);
                left_out(issues, &names[gone.index], "forms");
            }
        }
    };
    let lp_sheets = planner.lp_sheets();

    let mut forms = plan;
    forms.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut blocks = Vec::with_capacity(forms.len());
    let mut sheets = Vec::with_capacity(forms.len());
    for (b, &(pattern, run)) in forms.iter().enumerate() {
        let pieces = &planner.pool[pattern].pieces;
        let mut size: Size = Size::new(0.0, 0.0);
        let mut slots = Vec::with_capacity(pieces.len());
        let mut front = Vec::with_capacity(pieces.len());
        let mut back = Vec::with_capacity(pieces.len());
        for piece in pieces {
            let e = &entries[piece.item];
            let r = piece.rect;
            size.w = size.w.max(r.x1 - p.spacing);
            size.h = size.h.max(r.y1 - p.spacing);
            let trim: Rect = planner.trim(piece);
            let turn = if piece.turned {
                Quadrant::R90
            } else {
                Quadrant::R0
            };
            slots.push(BlockSlot::new(trim, turn, BleedSpec::default()));
            front.push(fill_of(ctx, e.pages[0]));
            back.push(
                e.pages
                    .get(1)
                    .map_or(Fill::default(), |&pos| fill_of(ctx, pos)),
            );
        }
        blocks.push(Block {
            size,
            slots,
            folds: Vec::new(),
            absolute: false,
            split_gap: (p.spacing, p.spacing),
            pieces: Vec::new(),
        });
        sheets.push(GenSheet {
            block: b,
            front,
            back,
            yield_per_sheet: u32::try_from(pieces.len()).unwrap_or(u32::MAX),
            copies: Some(run),
        });
    }
    Generated {
        blocks,
        sheets,
        gang: Some(outcome(p, &entries, lp_sheets)),
        ..Generated::default()
    }
}

/// Every item with its quantity and the page that marks its pieces.
fn outcome(p: &Params<'_>, entries: &[Entry], lp_sheets: u64) -> GenGang {
    GenGang {
        items: p
            .items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let page = entries.iter().find(|e| e.index == i).map(|e| e.pages[0]);
                (item.id, item.quantity, page)
            })
            .collect(),
        lp_sheets,
    }
}
