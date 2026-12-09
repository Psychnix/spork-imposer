// SPDX-License-Identifier: GPL-3.0-or-later

//! Signatures (plan 5.3 item 7, 5.4): fold schemes on the sheet, gathering or inserting,
//! sections of several sheets folded together, several signatures per sheet and the margins of
//! the page cells (strip cell parameters).
//!
//! The signature plan picks the schemes: a manual list first, then the scheme of the layout
//! until every page has a place; "Auto" lets the optimiser ([`super::sigplan`]) mix the
//! allowed schemes. Added blank pages close the last signature.

use std::collections::{BTreeMap, BTreeSet};

use spork_geom::{Edge, Point, Quadrant, Rect, Side, Size};
use spork_model::common::{Count, Grain, Grid};
use spork_model::imposed::Line;
use spork_model::job::{Binding, ReadingDirection, SizeSpec};
use spork_model::layout::{
    BlankPlacement, BlockContent, Collect, CreepAmount, CreepMethod, CreepSettings, LeafFrom,
    OrientationPolicy, SignaturePlan, StripCellParams, WorkStyle,
};
use spork_model::marks::{FoldAxis, FoldScheme, PanelWidth, PanelWidthRule};
use spork_model::{AssetId, Issue, IssueCode, IssueLoc};

use super::nup::fill_of;
use super::sigplan;
use super::{Context, Fill, GenSheet, GenSig, Generated, SigPos};
use crate::fold::{self, Crease, FoldCell, FoldLayout, Panels, SpineSide};
use crate::form::{Block, BlockFold, BlockSlot};

/// Parameters of the generator.
pub(super) struct Params<'a> {
    pub scheme: &'a AssetId,
    pub n_up: Grid,
    pub content: BlockContent,
    pub collect: Collect,
    pub sheets_per_section: Count,
    pub plan: &'a SignaturePlan,
    pub blanks: &'a BlankPlacement,
    pub cell: &'a StripCellParams,
}

/// A signature of the plan: one section of `sheets` sheets folded together.
struct Unit<'a> {
    /// Position in the signature list of the layout.
    index: u32,
    scheme: &'a FoldScheme,
    /// Pages of the section.
    pages: u32,
    /// Reading position of the section's first page.
    front: u32,
    /// Pages behind the section's last page, counted from the end (inserting only).
    back: u32,
    /// Spine pairs wrapping the section (inserting only).
    base: u32,
    /// Spine pairs of each sheet of the section, which wrap later sections (inserting only).
    pairs: Vec<u32>,
    /// Depth of the leaf whose content stays (creep shift).
    zero: u32,
}

impl Unit<'_> {
    /// The spine pairs of sheet `j` of the section, printed on sheet `sheet` of the layout.
    fn sheet_pairs(&self, j: u32, sheet: usize) -> Option<(u32, u32)> {
        let pairs = *self.pairs.get(j as usize)?;
        Some((u32::try_from(sheet).unwrap_or(u32::MAX), pairs))
    }

    /// Reading position of page `folio` (from 1) of the section among `total` pages.
    fn position(&self, folio: u32, collect: Collect, total: u32) -> u32 {
        match collect {
            Collect::Gathering => self.front + folio - 1,
            Collect::Inserting => {
                let half = self.pages / 2;
                if folio <= half {
                    self.front + folio - 1
                } else {
                    total - self.back - (self.pages - folio) - 1
                }
            }
        }
    }
}

pub(super) fn generate(ctx: &Context<'_>, p: &Params<'_>, issues: &mut Vec<Issue>) -> Generated {
    let at = IssueLoc::Layout { id: ctx.layout.id };
    if ctx.assigned.is_empty() {
        return Generated::default();
    }
    // Schemes of the plan.
    let lookup = |id: &AssetId, issues: &mut Vec<Issue>| {
        let found = ctx.library.fold_schemes.get(id);
        if found.is_none() {
            issues.push(Issue::new(IssueCode::PresetMissing, at.clone()).arg("id", id.as_str()));
        }
        found
    };
    let Some(main) = lookup(p.scheme, issues) else {
        return Generated::default();
    };
    let mut listed: Vec<&FoldScheme> = Vec::new();
    if let SignaturePlan::Manual { schemes } = p.plan {
        for id in schemes {
            let Some(s) = lookup(id, issues) else {
                return Generated::default();
            };
            listed.push(s);
        }
    }
    // Further schemes "Auto" may take; a missing one is left out.
    let mut extra: Vec<&FoldScheme> = Vec::new();
    if let SignaturePlan::Auto { schemes, .. } = p.plan {
        for id in schemes {
            if *id == main.id || extra.iter().any(|s| s.id == *id) {
                continue;
            }
            extra.extend(lookup(id, issues));
        }
    }
    if p.content == BlockContent::ComeAndGo {
        // Planned for a later release (catalog C04); the signatures follow each other.
        issues.push(
            Issue::new(IssueCode::InvalidValue, at.clone())
                .arg("field", "block_content")
                .arg("value", "come_and_go"),
        );
    }

    let Some(trim) = page_size(ctx) else {
        return Generated::default();
    };
    let spine = SpineSide::of(
        ctx.product
            .map(|p| p.reading_direction)
            .unwrap_or(ReadingDirection::Ltr),
        ctx.head_bind().is_some(),
    );
    let sheets = match p.sheets_per_section {
        Count::Auto => 1,
        Count::Fixed(n) => n.max(1),
    };

    // Simulate every scheme once. A further scheme of "Auto" that does not fold is left out.
    let mut simulated: BTreeMap<&AssetId, Vec<FoldLayout>> = BTreeMap::new();
    let required = listed.len() + 1;
    for (n, scheme) in listed
        .iter()
        .copied()
        .chain([main])
        .chain(extra.iter().copied())
        .enumerate()
    {
        if simulated.contains_key(&scheme.id) {
            continue;
        }
        match fold::simulate_stack(scheme, spine, &Panels::of(scheme, trim), sheets) {
            Ok(layouts) => drop(simulated.insert(&scheme.id, layouts)),
            Err(e) => {
                issues.push(
                    Issue::new(IssueCode::InvalidValue, at.clone())
                        .arg("field", "scheme")
                        .arg("value", scheme.id.as_str())
                        .arg("reason", e.to_string()),
                );
                if n < required {
                    return Generated::default();
                }
            }
        }
    }
    let mut margins = Margins::of(p.cell, ctx.binding());
    // A cover of single pages: half the spine width on each side of the spine (spec 7g).
    if let Some(width) = ctx.cover_spine {
        margins.spine = width / 2.0;
    }
    let block = |scheme: &FoldScheme| -> (Block, Block) {
        let layout = &simulated[&scheme.id][0];
        let mut single = sheet_block(layout, &scheme.panels, trim, &margins, p.cell);
        if ctx.cover_spine.is_some() {
            spine_creases(&mut single, margins.spine);
        }
        let head = layout
            .front
            .iter()
            .chain(&layout.back)
            .find(|c| c.folio == 1)
            .map_or(Quadrant::R0, |c| c.head);
        let block = n_up_block(&single, p.n_up, head, p.cell);
        (single, block)
    };
    let per_sheet = (p.n_up.cols.max(1) * p.n_up.rows.max(1)) as usize;

    // The plan: listed schemes, or what the optimiser picks, then the layout's scheme until
    // every page has a place.
    let needed = u32::try_from(ctx.assigned.len()).unwrap_or(u32::MAX);
    let mut plan: Vec<&FoldScheme> = listed;
    if let SignaturePlan::Auto { small, weights, .. } = p.plan {
        let fits = |scheme: &FoldScheme| {
            let (_, b) = block(scheme);
            ctx.room(b.split_gap)
                .is_none_or(|r| b.size.w <= r.w + 1e-6 && b.size.h <= r.h + 1e-6)
        };
        let main_fits = fits(main);
        let options: Vec<&FoldScheme> = std::iter::once(main)
            .filter(|_| main_fits)
            .chain(
                extra
                    .iter()
                    .copied()
                    .filter(|s| simulated.contains_key(&s.id) && fits(s)),
            )
            .collect();
        // With a choice, or when only other schemes fit; with none the layout's scheme stays.
        if options.len() > 1 || (!main_fits && !options.is_empty()) {
            let capacities: Vec<u32> = options.iter().map(|s| s.pages * sheets).collect();
            let costs = sigplan::Costs {
                sheets,
                per_sheet: u32::try_from(per_sheet).unwrap_or(1),
                repeat: p.content == BlockContent::Repeat,
                forms_per_sheet: match ctx.work_style {
                    WorkStyle::WorkAndBack | WorkStyle::Perfecting => 2,
                    _ => 1,
                },
                weights: *weights,
            };
            let counts = sigplan::optimise(needed, &capacities, &costs);
            plan.extend(
                sigplan::order(&counts, &capacities, *small, p.collect, &costs)
                    .into_iter()
                    .map(|i| options[i]),
            );
        }
    }
    let mut capacity: u32 = plan.iter().map(|s| s.pages * sheets).sum();
    while capacity < needed {
        plan.push(main);
        capacity += main.pages * sheets;
    }
    // Leaf depths per scheme for creep: how many spine pairs wrap each leaf of a section.
    let depths: BTreeMap<&AssetId, (Vec<u32>, Vec<u32>)> = simulated
        .iter()
        .map(|(id, layouts)| (*id, leaf_depths(layouts)))
        .collect();
    let mut units: Vec<Unit<'_>> = Vec::with_capacity(plan.len());
    let (mut front, mut back) = (0u32, 0u32);
    let mut base = ctx.outer_pairs;
    for scheme in plan {
        let pages = scheme.pages * sheets;
        units.push(Unit {
            index: u32::try_from(units.len()).unwrap_or(u32::MAX),
            scheme,
            pages,
            front,
            back,
            base: if p.collect == Collect::Inserting {
                base
            } else {
                0
            },
            pairs: if p.collect == Collect::Inserting {
                depths[&scheme.id].1.clone()
            } else {
                Vec::new()
            },
            zero: 0,
        });
        match p.collect {
            Collect::Gathering => front += pages,
            Collect::Inserting => {
                front += pages / 2;
                back += pages / 2;
                base += depths[&scheme.id].1.iter().sum::<u32>();
            }
        }
    }
    let creep = Creep::of(ctx, &ctx.layout.creep);
    let deepest = |u: &Unit<'_>| u.base + depths[&u.scheme.id].0.iter().max().copied().unwrap_or(0);
    let nest = units.iter().map(deepest).max().unwrap_or(0);
    for unit in &mut units {
        let max = match p.collect {
            Collect::Inserting => nest,
            Collect::Gathering => deepest(unit),
        };
        unit.zero = creep.zero(max);
    }
    let total = capacity;
    let order = with_blanks(ctx.assigned, total as usize, p.blanks);
    let fill = |unit: &Unit<'_>, folio: u32| -> Fill {
        let pos = unit.position(folio, p.collect, total) as usize;
        let mut fill = order
            .get(pos)
            .copied()
            .flatten()
            .map_or_else(Fill::default, |page| fill_of(ctx, page));
        let leaf = ((folio - 1) / 2) as usize;
        let depth = unit.base + depths[&unit.scheme.id].0.get(leaf).copied().unwrap_or(0);
        fill.creep = creep.compensation(depth, unit.zero);
        fill.sig = Some(SigPos {
            index: unit.index,
            folio,
            pages: unit.pages,
        });
        fill
    };

    // One block per scheme: `n_up` signature sheets.
    let mut blocks: Vec<Block> = Vec::new();
    let mut block_of: BTreeMap<&AssetId, usize> = BTreeMap::new();
    let mut grain_checked = false;
    for scheme in units.iter().map(|u| u.scheme) {
        if block_of.contains_key(&scheme.id) {
            continue;
        }
        let (single, b) = block(scheme);
        if !grain_checked {
            grain_checked = true;
            check_grain(ctx, scheme, &simulated[&scheme.id][0], &single, issues);
        }
        block_of.insert(&scheme.id, blocks.len());
        blocks.push(b);
    }

    // Signature sheets in order, then printed sheets.
    let mut out_sheets: Vec<GenSheet> = Vec::new();
    let mut signatures: Vec<GenSig> = Vec::new();
    let mut pending: Vec<(usize, u32)> = Vec::new();
    let flush = |pending: &mut Vec<(usize, u32)>, out: &mut Vec<GenSheet>| {
        let Some(&(first, _)) = pending.first() else {
            return;
        };
        let scheme = &units[first].scheme.id;
        let mut front = Vec::new();
        let mut back = Vec::new();
        for &(u, j) in pending.iter() {
            let layout = &simulated[scheme][j as usize];
            let (f, b) = sheet_fills(layout, |folio| fill(&units[u], folio));
            front.extend(f);
            back.extend(b);
        }
        out.push(GenSheet {
            block: block_of[scheme],
            front,
            back,
            yield_per_sheet: 1,
            copies: None,
        });
        pending.clear();
    };
    for (u, unit) in units.iter().enumerate() {
        match p.content {
            BlockContent::Repeat => {
                let mut sig = signature(unit, out_sheets.len(), &fill);
                for j in 0..sheets {
                    sig.pairs.extend(unit.sheet_pairs(j, out_sheets.len()));
                    let layout = &simulated[&unit.scheme.id][j as usize];
                    let (f, b) = sheet_fills(layout, |folio| fill(unit, folio));
                    out_sheets.push(GenSheet {
                        block: block_of[&unit.scheme.id],
                        front: f.repeat(per_sheet),
                        back: b.repeat(per_sheet),
                        yield_per_sheet: u32::try_from(per_sheet).unwrap_or(1),
                        copies: None,
                    });
                }
                signatures.push(sig);
            }
            BlockContent::Successive | BlockContent::ComeAndGo => {
                if pending
                    .first()
                    .is_some_and(|&(v, _)| units[v].scheme.id != unit.scheme.id)
                {
                    flush(&mut pending, &mut out_sheets);
                }
                for j in 0..sheets {
                    if pending.len() == per_sheet {
                        flush(&mut pending, &mut out_sheets);
                    }
                    // The open sheet is the next one out.
                    if j == 0 {
                        signatures.push(signature(unit, out_sheets.len(), &fill));
                    }
                    if let Some(sig) = signatures.last_mut() {
                        sig.pairs.extend(unit.sheet_pairs(j, out_sheets.len()));
                    }
                    pending.push((u, j));
                }
            }
        }
    }
    flush(&mut pending, &mut out_sheets);
    // Empty positions on the last sheet of a scheme.
    for sheet in &mut out_sheets {
        let n = blocks[sheet.block].slots.len();
        sheet.front.resize(n, Fill::default());
        sheet.back.resize(n, Fill::default());
    }

    let most = out_sheets
        .iter()
        .flat_map(|s| s.front.iter().chain(&s.back))
        .filter(|f| f.page.is_some())
        .map(|f| f.creep.abs())
        .fold(0.0_f64, f64::max);
    if most > 0.0 {
        issues.push(Issue::new(IssueCode::CreepApplied, at).arg("max", format!("{most:.2}")));
    }

    Generated {
        blocks,
        sheets: out_sheets,
        signatures,
        blanks: total - needed.min(total),
        gang: None,
    }
}

/// The pages of the part in reading order with the blank pages that fill `total` places, at
/// the places `placement` gives.
fn with_blanks(assigned: &[usize], total: usize, placement: &BlankPlacement) -> Vec<Option<usize>> {
    let blanks = total.saturating_sub(assigned.len());
    let mut out: Vec<Option<usize>> = assigned.iter().copied().map(Some).collect();
    match placement {
        BlankPlacement::End => {}
        BlankPlacement::BeforeLast => {
            let at = out.len().saturating_sub(1);
            out.splice(at..at, std::iter::repeat_n(None, blanks));
        }
        BlankPlacement::At { positions } => {
            let mut at: Vec<usize> = positions
                .iter()
                .map(|&p| p as usize)
                .filter(|&p| (1..=total).contains(&p))
                .collect();
            at.sort_unstable();
            at.dedup();
            // In ascending order each blank lands on its page number.
            for p in at.into_iter().take(blanks) {
                let i = (p - 1).min(out.len());
                out.insert(i, None);
            }
        }
    }
    out.resize(total, None);
    out
}

/// Creep compensation of a layout (plan 5.11).
struct Creep<'a> {
    settings: &'a CreepSettings,
    /// Thickness of one leaf in points, from the paper of the sheet or the part.
    leaf: f64,
}

impl<'a> Creep<'a> {
    fn of(ctx: &Context<'_>, settings: &'a CreepSettings) -> Self {
        let part_paper = super::common_part(ctx.pages, ctx.assigned).and_then(|part| {
            ctx.product?
                .parts
                .iter()
                .find(|p| p.id == part)
                .and_then(|p| p.paper.as_ref())
        });
        let leaf = ctx
            .layout
            .sheet
            .paper
            .as_ref()
            .or(part_paper)
            .and_then(|id| ctx.library.papers.get(id))
            .map_or(0.0, |paper| paper.thickness.leaf_pt(paper.weight_gsm));
        Self { settings, leaf }
    }

    /// How far the paper at `depth` spine pairs pushes out at the face.
    fn at(&self, depth: u32) -> f64 {
        match &self.settings.amount {
            CreepAmount::FromPaper { factor, model } => {
                crate::creep::amount(depth, self.leaf, *factor, *model)
            }
            CreepAmount::Table { per_leaf } => per_leaf
                .get(depth as usize)
                .or(per_leaf.last())
                .map_or(0.0, |l| l.to_pt()),
        }
    }

    /// Depth of the zero leaf when the deepest leaf lies at `max`.
    fn zero(&self, max: u32) -> u32 {
        match self.settings.method {
            CreepMethod::Shift { zero_leaf } => match zero_leaf.from {
                LeafFrom::Outside => zero_leaf.index.min(max),
                LeafFrom::Inside => max.saturating_sub(zero_leaf.index),
            },
            _ => 0,
        }
    }

    /// Shift towards the spine (shift) or width lost (scale) of a leaf at `depth`.
    fn compensation(&self, depth: u32, zero: u32) -> f64 {
        match self.settings.method {
            CreepMethod::Off => 0.0,
            CreepMethod::Shift { .. } => self.at(depth) - self.at(zero),
            CreepMethod::Scale => self.at(depth),
        }
    }
}

/// Depth of every leaf of a section (how many spine pairs wrap it) and the number of pairs on
/// each of its sheets. Leaves joined at the spine form a pair: the cells beside each other
/// across their spine edge.
fn leaf_depths(layouts: &[FoldLayout]) -> (Vec<u32>, Vec<u32>) {
    let mut pairs: BTreeSet<(u32, u32)> = BTreeSet::new();
    let mut per_sheet: Vec<u32> = Vec::with_capacity(layouts.len());
    let mut leaves = 0usize;
    for layout in layouts {
        let before = pairs.len();
        let Grid { cols, rows } = layout.grid;
        leaves += layout.front.len();
        for row in 0..rows {
            for col in 0..cols {
                let cell = layout.front_at(col, row);
                let (c, r) = (i64::from(col), i64::from(row));
                let (c, r) = match cell.spine {
                    Edge::Left => (c - 1, r),
                    Edge::Right => (c + 1, r),
                    Edge::Top => (c, r + 1),
                    Edge::Bottom => (c, r - 1),
                };
                let inside = (0..i64::from(cols)).contains(&c) && (0..i64::from(rows)).contains(&r);
                let other = inside
                    .then(|| layout.front_at(c as u32, r as u32))
                    .filter(|o| o.spine == opposite(cell.spine));
                let pair = other.map_or((cell.leaf, cell.leaf), |o| {
                    (cell.leaf.min(o.leaf), cell.leaf.max(o.leaf))
                });
                pairs.insert(pair);
            }
        }
        per_sheet.push(u32::try_from(pairs.len() - before).unwrap_or(u32::MAX));
    }
    let mut depth = vec![0u32; leaves];
    for &(a, b) in &pairs {
        let d = pairs.iter().filter(|&&(x, y)| x < a && y > b).count();
        let d = u32::try_from(d).unwrap_or(u32::MAX);
        for leaf in [a, b] {
            if let Some(slot) = depth.get_mut(leaf as usize) {
                *slot = d;
            }
        }
    }
    (depth, per_sheet)
}

/// The signature of a unit printed from sheet `sheet` on.
fn signature(unit: &Unit<'_>, sheet: usize, fill: &impl Fn(&Unit<'_>, u32) -> Fill) -> GenSig {
    let fills: Vec<Fill> = (1..=unit.pages).map(|f| fill(unit, f)).collect();
    // Page 1 lies on the outermost leaf; the middle of the section on the innermost one.
    let creep = |folio: u32| fills.get(folio as usize - 1).map_or(0.0, |f| f.creep);
    GenSig {
        sheet: u32::try_from(sheet).unwrap_or(u32::MAX),
        scheme: Some(unit.scheme.id.clone()),
        pages: fills.iter().map(|f| f.page).collect(),
        creep_range: [creep(1), creep(unit.pages / 2)],
        pairs: Vec::new(),
    }
}

/// Fills of the front cells and of the cells behind them, in block slot order.
fn sheet_fills(layout: &FoldLayout, fill: impl Fn(u32) -> Fill) -> (Vec<Fill>, Vec<Fill>) {
    let Grid { cols, rows } = layout.grid;
    let mut front = Vec::with_capacity(layout.front.len());
    let mut back = Vec::with_capacity(layout.front.len());
    for row in 0..rows {
        for col in 0..cols {
            front.push(fill(layout.front_at(col, row).folio));
            back.push(fill(layout.back_at(cols - 1 - col, row).folio));
        }
    }
    (front, back)
}

/// The trimmed size of the pages: the product's, else the most common one.
fn page_size(ctx: &Context<'_>) -> Option<Size> {
    if let Some(SizeSpec::Fixed { size }) = ctx.product.map(|p| p.finished_size) {
        return Some(size.to_pt());
    }
    crate::pipeline::common_size(ctx.pages, ctx.assigned)
}

/// What lies at an edge of a page cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EdgeKind {
    Head,
    Foot,
    Face,
    Spine,
}

/// Margins of the page cells in points.
#[derive(Clone, Copy, Debug)]
struct Margins {
    head: f64,
    foot: f64,
    face: f64,
    /// Half the spine gap plus the milling margin.
    spine: f64,
    lip: f64,
    lip_side: Side,
}

impl Margins {
    /// The strip cell parameters; lip and milling margin fall back to the binding's.
    fn of(cell: &StripCellParams, binding: Binding) -> Self {
        let or = |own: f64, other: f64| if own > 0.0 { own } else { other };
        let (lip, milling) = match binding {
            Binding::SaddleStitch { lip } => (lip.to_pt(), 0.0),
            Binding::PerfectBound { milling } => (0.0, milling.to_pt()),
            _ => (0.0, 0.0),
        };
        Self {
            head: cell.trim_head.to_pt(),
            foot: cell.trim_foot.to_pt(),
            face: cell.trim_face.to_pt(),
            spine: cell.spine.to_pt() / 2.0 + or(cell.milling.to_pt(), milling),
            lip: or(cell.lip.to_pt(), lip),
            lip_side: cell.lip_side,
        }
    }

    fn at(&self, cell: &FoldCell, edge: Edge) -> f64 {
        match kind(cell, edge) {
            EdgeKind::Head => self.head,
            EdgeKind::Foot => self.foot,
            EdgeKind::Spine => self.spine,
            EdgeKind::Face => {
                let lip = cell.first_half == (self.lip_side == Side::Front);
                self.face + if lip { self.lip } else { 0.0 }
            }
        }
    }
}

/// The edge of a cell the page's head points to.
fn head_edge(head: Quadrant) -> Edge {
    match head {
        Quadrant::R0 => Edge::Top,
        Quadrant::R90 => Edge::Right,
        Quadrant::R180 => Edge::Bottom,
        Quadrant::R270 => Edge::Left,
    }
}

fn opposite(edge: Edge) -> Edge {
    match edge {
        Edge::Left => Edge::Right,
        Edge::Right => Edge::Left,
        Edge::Top => Edge::Bottom,
        Edge::Bottom => Edge::Top,
    }
}

fn kind(cell: &FoldCell, edge: Edge) -> EdgeKind {
    let head = head_edge(cell.head);
    if edge == cell.spine {
        EdgeKind::Spine
    } else if edge == head {
        EdgeKind::Head
    } else if edge == opposite(head) {
        EdgeKind::Foot
    } else {
        EdgeKind::Face
    }
}

/// The trimmed page as it lies on the sheet.
fn footprint(trim: Size, head: Quadrant) -> Size {
    match head {
        Quadrant::R0 | Quadrant::R180 => trim,
        Quadrant::R90 | Quadrant::R270 => Size::new(trim.h, trim.w),
    }
}

/// Width of column `col` from its width `nominal` and the scheme's panel rules (roll folds,
/// plan 5.21), as the fold simulation sees it (`Panels::of`).
fn panel_width(rules: &[PanelWidthRule], col: usize, nominal: f64) -> f64 {
    rules
        .iter()
        .filter(|r| usize::try_from(r.panel).is_ok_and(|p| p == col))
        .fold(nominal, |_, r| match r.width {
            PanelWidth::Equal => nominal,
            PanelWidth::Shorter { by } => nominal - by.to_pt(),
            PanelWidth::Fixed { width } => width.to_pt(),
        })
}

/// One signature sheet: the cells of the scheme with their margins, and the fold lines.
/// Columns with a panel rule take its width, and so do the pages in them.
fn sheet_block(
    layout: &FoldLayout,
    panels: &[PanelWidthRule],
    trim: Size,
    m: &Margins,
    cell: &StripCellParams,
) -> Block {
    let Grid { cols, rows } = layout.grid;
    let (nc, nr) = (cols as usize, rows as usize);
    let mut left = vec![0.0_f64; nc];
    let mut right = vec![0.0_f64; nc];
    let mut bottom = vec![0.0_f64; nr];
    let mut top = vec![0.0_f64; nr];
    let mut width = vec![0.0_f64; nc];
    let mut height = vec![0.0_f64; nr];
    for row in 0..rows {
        for col in 0..cols {
            let c = layout.front_at(col, row);
            let (ci, ri) = (col as usize, row as usize);
            let size = footprint(trim, c.head);
            left[ci] = left[ci].max(m.at(&c, Edge::Left));
            right[ci] = right[ci].max(m.at(&c, Edge::Right));
            bottom[ri] = bottom[ri].max(m.at(&c, Edge::Bottom));
            top[ri] = top[ri].max(m.at(&c, Edge::Top));
            width[ci] = width[ci].max(size.w);
            height[ri] = height[ri].max(size.h);
        }
    }
    for (ci, w) in width.iter_mut().enumerate() {
        *w = panel_width(panels, ci, *w);
    }
    // Lower left corner of every column and row, and the far edge.
    let starts = |a: &[f64], b: &[f64], c: &[f64]| -> Vec<f64> {
        let mut out = vec![0.0];
        for i in 0..a.len() {
            let last = out[i];
            out.push(last + a[i] + b[i] + c[i]);
        }
        out
    };
    let xs = starts(&left, &width, &right);
    let ys = starts(&bottom, &height, &top);

    let mut slots = Vec::with_capacity(nc * nr);
    for row in 0..rows {
        for col in 0..cols {
            let c = layout.front_at(col, row);
            let behind = layout.back_at(cols - 1 - col, row);
            let (ci, ri) = (col as usize, row as usize);
            let size = footprint(trim, c.head);
            let size = Size::new(panel_width(panels, ci, size.w), size.h);
            let x = xs[ci] + left[ci];
            let y = ys[ri] + bottom[ri];
            let mut slot =
                BlockSlot::new(Rect::new(x, y, x + size.w, y + size.h), c.head, cell.bleed);
            slot.back_turn = behind.head;
            slot.spine = Some(c.spine);
            slots.push(slot);
        }
    }
    Block {
        size: Size::new(xs[nc], ys[nr]),
        slots,
        folds: fold_lines(&layout.creases, &xs, &ys),
        absolute: false,
        // The turned half of work and turn or tumble is another copy: a cut gutter apart.
        split_gap: (cell.cut_gutter_v.to_pt(), cell.cut_gutter_h.to_pt()),
        // The guillotine cuts the signature sheet out whole.
        pieces: vec![Rect::new(0.0, 0.0, xs[nc], ys[nr])],
    }
}

/// The folds of a cover as two creases each, `half` to either side: at the edges of the spine.
fn spine_creases(block: &mut Block, half: f64) {
    block.folds = block
        .folds
        .iter()
        .flat_map(|f| {
            let vertical = (f.line.from.x - f.line.to.x).abs() < 1e-9;
            let (dx, dy) = if vertical { (half, 0.0) } else { (0.0, half) };
            [-1.0, 1.0].map(|sign| BlockFold {
                line: Line {
                    from: Point::new(f.line.from.x + sign * dx, f.line.from.y + sign * dy),
                    to: Point::new(f.line.to.x + sign * dx, f.line.to.y + sign * dy),
                },
                ..*f
            })
        })
        .collect();
}

/// Fold lines from the creases, joined where pieces of one fold meet.
pub(crate) fn fold_lines(creases: &[Crease], xs: &[f64], ys: &[f64]) -> Vec<BlockFold> {
    let mut sorted: Vec<&Crease> = creases.iter().collect();
    sorted.sort_by_key(|c| (c.fold, c.axis == FoldAxis::H, c.line, c.along));
    let mut out: Vec<(Crease, u32)> = Vec::new();
    for c in sorted {
        if let Some((last, end)) = out.last_mut()
            && last.fold == c.fold
            && last.axis == c.axis
            && last.line == c.line
            && last.direction == c.direction
            && *end + 1 == c.along
        {
            *end = c.along;
            continue;
        }
        out.push((*c, c.along));
    }
    out.into_iter()
        .map(|(c, end)| {
            let (line, from, to) = (c.line as usize, c.along as usize, end as usize + 1);
            let line = match c.axis {
                FoldAxis::V => Line {
                    from: Point::new(xs[line], ys[from]),
                    to: Point::new(xs[line], ys[to]),
                },
                FoldAxis::H => Line {
                    from: Point::new(xs[from], ys[line]),
                    to: Point::new(xs[to], ys[line]),
                },
            };
            BlockFold {
                line,
                direction: c.direction,
                order: c.fold + 1,
            }
        })
        .collect()
}

/// `n_up` signature sheets in rows and columns, row by row from the top left, with the cut
/// gutters between them. Head to head turns every second sheet along the head of page 1.
fn n_up_block(single: &Block, n_up: Grid, head: Quadrant, cell: &StripCellParams) -> Block {
    let (cols, rows) = (n_up.cols.max(1), n_up.rows.max(1));
    if cols == 1 && rows == 1 {
        return single.clone();
    }
    let gap_x = cell.cut_gutter_v.to_pt();
    let gap_y = cell.cut_gutter_h.to_pt();
    let s = single.size;
    let size = Size::new(
        f64::from(cols) * s.w + f64::from(cols - 1) * gap_x,
        f64::from(rows) * s.h + f64::from(rows - 1) * gap_y,
    );
    let head_to_head = cell.orientation_policy == OrientationPolicy::HeadToHead;
    // Heads along the rows (up or down) or along the columns.
    let vertical = matches!(head, Quadrant::R0 | Quadrant::R180);
    let towards_low = matches!(head, Quadrant::R180 | Quadrant::R270);
    let mut slots = Vec::new();
    let mut folds = Vec::new();
    let mut pieces = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            let x = f64::from(c) * (s.w + gap_x);
            let from_bottom = rows - 1 - r;
            let y = f64::from(from_bottom) * (s.h + gap_y);
            pieces.push(Rect::new(x, y, x + s.w, y + s.h));
            let index = if vertical { from_bottom } else { c };
            let turned = head_to_head && ((index % 2 == 1) != towards_low);
            let place = |p: Point| {
                if turned {
                    Point::new(x + s.w - p.x, y + s.h - p.y)
                } else {
                    Point::new(x + p.x, y + p.y)
                }
            };
            for slot in &single.slots {
                let a = place(Point::new(slot.trim.x0, slot.trim.y0));
                let b = place(Point::new(slot.trim.x1, slot.trim.y1));
                let mut moved = *slot;
                moved.trim = Rect::new(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y));
                if turned {
                    moved.turn = slot.turn.then(Quadrant::R180);
                    moved.back_turn = slot.back_turn.then(Quadrant::R180);
                    moved.spine = slot.spine.map(opposite);
                }
                slots.push(moved);
            }
            for f in &single.folds {
                folds.push(BlockFold {
                    line: Line {
                        from: place(f.line.from),
                        to: place(f.line.to),
                    },
                    ..*f
                });
            }
        }
    }
    Block {
        size,
        slots,
        folds,
        absolute: false,
        split_gap: (gap_x, gap_y),
        pieces,
    }
}

/// Warns when the spine fold runs across the grain of the paper.
fn check_grain(
    ctx: &Context<'_>,
    scheme: &FoldScheme,
    layout: &FoldLayout,
    block: &Block,
    issues: &mut Vec<Issue>,
) {
    let Some(last) = scheme.folds.len().checked_sub(1) else {
        return;
    };
    let spine_fold = scheme.spine_fold_index.unwrap_or(last as u32);
    let Some(axis) = layout
        .creases
        .iter()
        .find(|c| c.fold == spine_fold)
        .map(|c| c.axis)
    else {
        return;
    };
    let paper = ctx.paper.unwrap_or(block.size);
    if (paper.w - paper.h).abs() < 0.01 {
        return;
    }
    let long_horizontal = paper.w > paper.h;
    let grain_horizontal = match ctx.layout.sheet.grain {
        Grain::Long => long_horizontal,
        Grain::Short => !long_horizontal,
    };
    if (axis == FoldAxis::H) != grain_horizontal {
        issues.push(Issue::new(
            IssueCode::GrainDirection,
            IssueLoc::Layout { id: ctx.layout.id },
        ));
    }
}
