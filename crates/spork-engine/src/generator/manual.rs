// SPDX-License-Identifier: GPL-3.0-or-later

//! Free placement (plan 4.4, `Generator::Manual`): slots at given positions on the paper.

use spork_geom::{Quadrant, Rotation, Size};
use spork_model::layout::{SlotContent, SlotDef};

use super::nup::fill_of;
use super::{Context, Fill, GenSheet, Generated};
use crate::form::{Block, BlockSlot};

/// Lays out the slots as given. Slots showing the n-th assigned page take the next pages on
/// each further sheet.
pub(super) fn generate(ctx: &Context<'_>, defs: &[SlotDef]) -> Generated {
    let slots: Vec<BlockSlot> = defs
        .iter()
        .map(|d| {
            let (turn, free) = match d.rotation {
                Rotation::Quadrant(q) => (q, None),
                Rotation::Free(deg) => (Quadrant::R0, Some(deg)),
            };
            let mut slot = BlockSlot::new(d.trim_rect.to_pt(), turn, d.bleed);
            slot.free = free;
            slot.crop = d.crop_marks;
            slot
        })
        .collect();
    let size = slots
        .iter()
        .fold(Size::new(0.0_f64, 0.0_f64), |s: Size, slot| {
            Size::new(s.w.max(slot.trim.x1), s.h.max(slot.trim.y1))
        });
    let per_sheet = defs
        .iter()
        .filter_map(|d| match d.content {
            SlotContent::Assigned { index } => usize::try_from(index).ok(),
            _ => None,
        })
        .max()
        .map_or(0, |m| m + 1);
    let count = if per_sheet == 0 {
        1
    } else {
        ctx.assigned.len().div_ceil(per_sheet).max(1)
    };
    let sheets = (0..count)
        .map(|s| GenSheet {
            block: 0,
            front: defs
                .iter()
                .map(|d| match d.content {
                    SlotContent::Empty => Fill::default(),
                    SlotContent::Page { page } => ctx
                        .index
                        .get(&page)
                        .map_or(Fill::default(), |&p| fill_of(ctx, p)),
                    SlotContent::Assigned { index } => usize::try_from(index)
                        .ok()
                        .and_then(|i| ctx.assigned.get(s * per_sheet + i))
                        .map_or(Fill::default(), |&p| fill_of(ctx, p)),
                })
                .collect(),
            back: Vec::new(),
            yield_per_sheet: 1,
            copies: None,
        })
        .collect();
    Generated {
        blocks: vec![Block {
            size,
            slots,
            folds: Vec::new(),
            absolute: true,
            split_gap: (0.0, 0.0),
            pieces: Vec::new(),
        }],
        sheets,
        ..Generated::default()
    }
}
