// SPDX-License-Identifier: GPL-3.0-or-later

//! Generators (plan 5.1 `plan_sheets`, `generate_slots`, `assign_content`): each lays out the
//! slots of the work side as a block and says which page goes into which slot on every sheet.

mod cut;
mod gang;
mod manual;
mod nup;
mod sig;
mod sigplan;
mod step;
mod tile;

pub(crate) use gang::GenGang;
pub(crate) use sig::fold_lines;
pub(crate) use tile::{Tile, label as tile_label, marks as tile_marks};

use std::collections::BTreeMap;

use spork_geom::Size;
use spork_model::common::List;
use spork_model::job::{Binding, HeadBindBack, Product};
use spork_model::layout::{Generator, WorkStyle};
use spork_model::{Issue, IssueCode, IssueLoc, Layout, LibrarySnapshots, PageId, PartId};

use crate::form::Block;
use crate::resolve::Resolved;

/// What a generator sees.
pub(crate) struct Context<'a> {
    /// The layout.
    pub layout: &'a Layout,
    /// All logical pages.
    pub pages: &'a [Resolved],
    /// Positions of pages by id.
    pub index: &'a BTreeMap<PageId, usize>,
    /// Pages of this layout, in order (positions in `pages`).
    pub assigned: &'a [usize],
    /// Library assets.
    pub library: &'a LibrarySnapshots,
    /// The product the layout's pages belong to.
    pub product: Option<&'a Product>,
    /// All products of the job.
    pub products: &'a List<Product>,
    /// Paper, if the sheet size is fixed.
    pub paper: Option<Size>,
    /// Printable area, if the sheet size is fixed.
    pub area: Option<Size>,
    /// Printing method.
    pub work_style: WorkStyle,
    /// Spine pairs of inserted signatures of the same part on earlier layouts: they wrap the
    /// signatures of this layout (creep, plan 5.11).
    pub outer_pairs: u32,
    /// Spine width in points when the layout sets a cover of single pages (plan 5.4).
    pub cover_spine: Option<f64>,
    /// Records of a variable-data layout (N): one piece each (Spec VDP 3).
    pub pieces: Option<u64>,
}

impl Context<'_> {
    /// The binding of the product.
    pub fn binding(&self) -> Binding {
        self.product.map(|p| p.binding).unwrap_or_default()
    }

    /// How the back of a head-bound product runs, if it is head-bound.
    pub fn head_bind(&self) -> Option<HeadBindBack> {
        match self.binding() {
            Binding::HeadBind { back, .. } => Some(back),
            _ => None,
        }
    }

    /// Room for the work block whose halves are `gap` apart in a doubled form; `None` when the
    /// sheet size follows from the layout.
    pub fn room(&self, gap: (f64, f64)) -> Option<Size> {
        let area = self.area?;
        Some(match self.work_style {
            WorkStyle::WorkAndTurn => Size::new(((area.w - gap.0) / 2.0).max(0.0), area.h),
            WorkStyle::WorkAndTumble => Size::new(area.w, ((area.h - gap.1) / 2.0).max(0.0)),
            _ => area,
        })
    }

    /// Copies of the page at `pos` in a pattern that repeats each page `default` times.
    pub fn copies(&self, pos: usize, default: u32) -> u32 {
        self.pages[pos].adjust.copies.unwrap_or(default)
    }
}

/// The content of one slot on one sheet.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Fill {
    /// Position of the logical page in the page list; `None` for an empty slot.
    pub page: Option<usize>,
    /// Page number in the finished product.
    pub folio: Option<u32>,
    /// Creep compensation of the leaf in points: the shift towards the spine, or what the
    /// content loses in width when it is scaled.
    pub creep: f64,
    /// Position in a signature, also for added blanks.
    pub sig: Option<SigPos>,
    /// Running number of the piece in the layout, starting at 0; the pipeline numbers the
    /// slots in sheet and slot order where the generator gives none.
    pub seq: Option<u64>,
}

/// Where a slot lies in a signature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SigPos {
    /// Signature: its position in the layout's list, which the pipeline turns into the index
    /// in the part.
    pub index: u32,
    /// Page of the signature, starting at 1.
    pub folio: u32,
    /// Pages of the signature.
    pub pages: u32,
}

/// One sheet as a generator plans it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct GenSheet {
    /// Index of the block.
    pub block: usize,
    /// Content of each block slot on the work side.
    pub front: Vec<Fill>,
    /// Content backing each block slot; empty when nothing is printed on the back.
    pub back: Vec<Fill>,
    /// Finished pieces per sheet before the work style doubles them.
    pub yield_per_sheet: u32,
    /// Sheets to print, when the generator plans the run itself (gang runs).
    pub copies: Option<u64>,
}

/// A signature as a generator plans it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GenSig {
    /// Sheet index in the layout.
    pub sheet: u32,
    /// Fold scheme.
    pub scheme: Option<spork_model::AssetId>,
    /// Pages in reading order; `None` for blanks.
    pub pages: Vec<Option<usize>>,
    /// Creep of the outermost and innermost leaf.
    pub creep_range: [f64; 2],
    /// Spine pairs of an inserted signature, sheet by sheet: the sheet in the layout each sheet
    /// of the section lies on and its pairs, for the creep of later layouts.
    pub pairs: Vec<(u32, u32)>,
}

/// What a generator returns.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Generated {
    /// Blocks.
    pub blocks: Vec<Block>,
    /// Sheets in order.
    pub sheets: Vec<GenSheet>,
    /// Signatures in binding order.
    pub signatures: Vec<GenSig>,
    /// Blank pages added.
    pub blanks: u32,
    /// Items and outcome of a gang run.
    pub gang: Option<GenGang>,
}

/// Runs the generator of the layout.
pub(crate) fn run(ctx: &Context<'_>, issues: &mut Vec<Issue>) -> Generated {
    // A slot without width or height cannot be laid out: report it and leave the pages to
    // later layouts.
    if let Generator::NUpSequential { slot_size, .. }
    | Generator::StepRepeat { slot_size, .. }
    | Generator::CutStack { slot_size, .. } = &ctx.layout.generator
    {
        let s = slot_size.to_pt();
        if !(s.w > 0.0 && s.h > 0.0) {
            issues.push(
                Issue::new(
                    IssueCode::InvalidValue,
                    IssueLoc::Layout { id: ctx.layout.id },
                )
                .arg("field", "slot_size")
                .arg("value", format!("{} × {} pt", s.w, s.h)),
            );
            return Generated::default();
        }
    }
    match &ctx.layout.generator {
        Generator::Manual { slots } => manual::generate(ctx, slots),
        Generator::NUpSequential {
            rows,
            cols,
            slot_size,
            order,
            copies_per_page,
            fill_last_sheet,
            duplex_mode,
        } => nup::generate(
            ctx,
            &nup::Params {
                rows: (*rows).max(1),
                cols: (*cols).max(1),
                slot: slot_size.to_pt(),
                order,
                copies: ctx.pieces.map_or((*copies_per_page).max(1), |n| {
                    u32::try_from(n).unwrap_or(u32::MAX)
                }),
                fill: *fill_last_sheet,
                duplex: *duplex_mode,
            },
            issues,
        ),
        Generator::StepRepeat {
            rows,
            cols,
            slot_size,
            rotation,
            spacing,
            row_heights,
            col_widths,
            front,
            back,
            fill_last_sheet,
        } => step::generate(
            ctx,
            &step::Params {
                rows: *rows,
                cols: *cols,
                slot: slot_size.to_pt(),
                rotation,
                spacing: *spacing,
                row_heights: row_heights.as_deref(),
                col_widths: col_widths.as_deref(),
                front,
                back,
                fill: *fill_last_sheet,
            },
        ),
        Generator::CutStack {
            rows,
            cols,
            slot_size,
            stack_order,
            max_stack,
            blank_slots,
            duplex,
            copies,
            items_per_slot,
            sequential_lanes,
            lane_axis,
        } => cut::generate(
            ctx,
            &cut::Params {
                rows: (*rows).max(1),
                cols: (*cols).max(1),
                slot: slot_size.to_pt(),
                order: *stack_order,
                max_stack: *max_stack,
                blanks: *blank_slots,
                duplex: *duplex,
                copies: ctx.pieces.map_or(*copies, |n| {
                    u32::try_from(n.div_ceil(u64::from((*items_per_slot).max(1))))
                        .unwrap_or(u32::MAX)
                }),
                lanes: *sequential_lanes,
                lane_axis: *lane_axis,
            },
            issues,
        ),
        Generator::Signature {
            scheme,
            n_up,
            block_content,
            collect,
            sheets_per_section,
            signature_plan,
            blanks,
            cell,
        } => sig::generate(
            ctx,
            &sig::Params {
                scheme,
                n_up: *n_up,
                content: *block_content,
                collect: *collect,
                sheets_per_section: *sheets_per_section,
                plan: signature_plan,
                blanks,
                cell,
            },
            issues,
        ),
        Generator::Gang {
            items,
            strategy,
            guillotine_only,
            blocks,
            spacing,
            max_forms,
            form_cost,
        } => gang::generate(
            ctx,
            &gang::Params {
                items,
                strategy: *strategy,
                guillotine_only: *guillotine_only,
                blocks: *blocks,
                spacing: spacing.to_pt().max(0.0),
                max_forms: *max_forms,
                form_cost: form_cost.max(0.0),
            },
            issues,
        ),
        // Tiling follows in M5.
        Generator::Tiling {
            overlap,
            glue_edge,
            tile_order,
            tile_size,
            labels,
            align_marks,
        } => tile::generate(
            ctx,
            &tile::Params {
                overlap: overlap.to_pt(),
                glue_edge: *glue_edge,
                order: *tile_order,
                size: *tile_size,
                labels: *labels,
                align_marks: *align_marks,
            },
            issues,
        ),
    }
}

/// The part of a list of pages, if all belong to the same one.
pub(crate) fn common_part(pages: &[Resolved], list: &[usize]) -> Option<PartId> {
    let mut parts = list.iter().map(|&i| pages[i].part);
    let first = parts.next()??;
    parts.all(|p| p == Some(first)).then_some(first)
}
