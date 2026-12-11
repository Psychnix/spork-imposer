// SPDX-License-Identifier: GPL-3.0-or-later

//! Assigning pages to slots and swapping slots (spec `canvas` 9, `ui/commands` 14 L1).
//!
//! The canvas core knows the target and the source of a drop; this module turns that into
//! commands, from the sheet the engine placed. How a page gets to a slot depends on the
//! generator:
//!
//! - **Order** (signatures, n-up in sequence, cut and stack, step and repeat in sequence): the
//!   page of a slot follows from the order of the pages of the part. Swapping exchanges the two
//!   pages in the part; assigning a page of the part swaps it with the page of the target, a
//!   page that is not in the part is inserted at its place. Every page of a drop lands on the
//!   place of its slot. A layout that names no part takes the parts of all products. A page
//!   range or size rule, or a fixed back page, takes pages by other means than the order, and
//!   pages repeated a different number of times shift the slots: not possible. With equal copy
//!   counts the copies of a page go along with it.
//! - **Matrix** (step and repeat with a matrix, one page per row or column, or the same page
//!   everywhere): the pattern is a matrix of positions that holds for every sheet. Swapping
//!   exchanges two cells, assigning copies the cell of a page of this sheet into the target.
//!   The grid comes from fixed row and column counts; automatic counts need a sheet whose front
//!   slots are all in place, form a rectangle and the form is not turned. A cyclic last sheet cannot be written as a
//!   matrix, and a copy must keep the largest entry (the pages a sheet takes).
//! - **Free montage**: the `content` of the slot.
//! - **Gang forms, tiles, variable data**: not possible.
//!
//! Whatever the mode, the session places the sheet again from the changed job and asks
//! [`kept`] whether every slot shows what the action asked for. Cut and stack takes the stack
//! height from the number of pages and signatures from their plan, so a page that joins a
//! part may land on another sheet: not possible.

use serde_json::{Value, json};
use spork_geom::Side;
use spork_model::common::EntityPath;
use spork_model::layout::{
    AssignRule, BackPattern, FillLastSheet, Pattern, SlotContent, SlotDef, SlotKey, WorkStyle,
};
use spork_model::{
    Count, Generator, ImposedSheet, Job, Layout, LayoutId, PageId, PartId, PropertyPath,
};

use crate::command::{Command, Label};

/// Why pages cannot be assigned or slots swapped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Impossible {
    /// Gang forms and tiles take their pages from their own rules.
    GangOrTiling,
    /// Every piece of the layout takes its own record.
    VariableData,
    /// The sheet has no such slot.
    NoSuchSlot,
    /// The slot shows no page of the job (blank or empty).
    EmptySlot,
    /// The back of a layout with a matrix is derived from the front.
    BackSide,
    /// The page of a matrix layout must be one the sheet shows.
    PageNotOnSheet,
    /// The cells of the matrix cannot be told from the slots.
    UnknownGrid,
    /// The cyclic last sheet repeats pages that a matrix cannot say.
    CyclicFill,
    /// The largest entry of the matrix sets how many pages a sheet takes; the drop would
    /// remove its last cell.
    PageGroup,
    /// The layout takes its pages by a rule (range or size), not by the order of its parts.
    PageRule,
    /// The back page of the layout is fixed and not part of the sequence of the fronts.
    FixedBack,
    /// Pages repeated a different number of times do not follow the order of the part.
    UnevenCopies,
    /// The drop asks two pages for one place, or one page for two places.
    Conflict,
    /// The sheet would not show what the drop asked for: the generator takes the pages from
    /// their places in a way the change cannot keep (cut and stack, signatures).
    NotKept,
    /// The slots of a free montage are on the front.
    ManualBack,
}

impl Impossible {
    /// A short English reason for the technical message.
    #[must_use]
    pub fn reason(self) -> &'static str {
        match self {
            Self::GangOrTiling => "gang forms and tiles take their pages from their own rules",
            Self::VariableData => "every piece of a variable-data layout takes its own record",
            Self::NoSuchSlot => "the sheet has no such slot",
            Self::EmptySlot => "the slot shows no page",
            Self::BackSide => "the back of this layout follows from its front",
            Self::PageNotOnSheet => "the page is not on this sheet",
            Self::UnknownGrid => "the grid of the slots is not regular",
            Self::CyclicFill => "a cyclic last sheet cannot be written as a matrix",
            Self::PageGroup => "the drop would change how many pages a sheet takes",
            Self::PageRule => "the layout takes its pages by a rule, not by the order of its parts",
            Self::FixedBack => "the back page of this layout is fixed and not part of the order",
            Self::UnevenCopies => "pages with different copy counts do not follow the order",
            Self::Conflict => "the drop asks two pages for one place or one page for two places",
            Self::NotKept => "the sheet would not show the pages where they were dropped",
            Self::ManualBack => "the slots of a free montage are on the front",
        }
    }
}

/// One action: its history text, its commands and what the slots of the sheet show once they
/// are done. No commands means nothing changes.
#[derive(Debug)]
pub struct Plan {
    /// History text.
    pub label: Label,
    /// The commands, one step of the history.
    pub commands: Vec<Command>,
    /// The page each of these slots must show afterwards (`None` for a slot without a page).
    pub expect: Vec<(SlotKey, Option<PageId>)>,
}

impl Plan {
    fn new(label: Label, commands: Vec<Command>, expect: Vec<(SlotKey, Option<PageId>)>) -> Self {
        Self {
            label,
            commands,
            expect,
        }
    }
}

/// Whether the sheet that follows from the commands shows what the plan expects. The order of
/// the pages of a part does not tell the places on its own: a cut and stack layout takes the
/// stack height from the number of pages, signatures from their plan. Only the engine knows,
/// so the session places the sheet again from the changed job and asks here.
///
/// # Errors
/// [`Impossible::NotKept`] when the sheet is gone or a slot shows another page.
pub fn kept(sheet: Option<&ImposedSheet>, plan: &Plan) -> Result<(), Impossible> {
    let Some(sheet) = sheet else {
        return Err(Impossible::NotKept);
    };
    if plan
        .expect
        .iter()
        .all(|(key, page)| page_at(sheet, *key).is_ok_and(|shown| shown == *page))
    {
        Ok(())
    } else {
        Err(Impossible::NotKept)
    }
}

/// How the pages of the layout reach its slots.
enum Mode {
    Order,
    Matrix,
    Manual,
}

fn mode_of(layout: &Layout) -> Result<Mode, Impossible> {
    if layout.variable_data {
        return Err(Impossible::VariableData);
    }
    Ok(match &layout.generator {
        Generator::Gang { .. } | Generator::Tiling { .. } => return Err(Impossible::GangOrTiling),
        Generator::Manual { .. } => Mode::Manual,
        Generator::StepRepeat { front, .. } => match front {
            Pattern::Sequence { .. } => Mode::Order,
            Pattern::SamePage | Pattern::PerRow | Pattern::PerCol | Pattern::Matrix { .. } => {
                Mode::Matrix
            }
        },
        _ => Mode::Order,
    })
}

/// The page at a slot of the sheet: `Err` if the sheet has no such slot, `Ok(None)` if the slot
/// shows no page.
fn page_at(sheet: &ImposedSheet, key: SlotKey) -> Result<Option<PageId>, Impossible> {
    let surface = match key.side {
        Side::Front => Some(&sheet.front),
        Side::Back => sheet.back.as_ref(),
    };
    surface
        .and_then(|s| s.placements.iter().find(|p| p.slot == key))
        .map(|p| p.logical_page)
        .ok_or(Impossible::NoSuchSlot)
}

fn property(layout: LayoutId, pointer: &str, value: Value) -> Command {
    Command::SetProperty {
        path: PropertyPath {
            target: EntityPath::Layout { id: layout },
            pointer: pointer.to_owned(),
        },
        value,
    }
}

/// Swaps slot `a` and slot `b` of a sheet.
///
/// # Errors
/// [`Impossible`] when the layout or the slots do not allow it.
pub fn swap_slots(
    job: &Job,
    layout: &Layout,
    sheet: &ImposedSheet,
    a: SlotKey,
    b: SlotKey,
) -> Result<Plan, Impossible> {
    let label = Label::new("history-swap-slots");
    let mode = mode_of(layout)?;
    let (pa, pb) = (page_at(sheet, a)?, page_at(sheet, b)?);
    if a == b {
        return Ok(Plan::new(label, Vec::new(), Vec::new()));
    }
    let commands = match mode {
        Mode::Order => {
            let (Some(pa), Some(pb)) = (pa, pb) else {
                return Err(Impossible::EmptySlot);
            };
            by_order(layout)?;
            if fixed_back(layout).is_some_and(|fixed| fixed == pa || fixed == pb) {
                return Err(Impossible::FixedBack);
            }
            order_swap(job, layout, pa, pb)?
        }
        Mode::Matrix => matrix_swap(layout, sheet, a, b)?,
        Mode::Manual => manual_swap(layout, a, b)?,
    };
    Ok(Plan::new(label, commands, vec![(a, pb), (b, pa)]))
}

/// Assigns `pages` to `targets` in order; pages left over are ignored (spec `canvas` 9).
///
/// # Errors
/// [`Impossible`] when the layout or a target does not allow it. Nothing is assigned then.
pub fn assign_pages(
    job: &Job,
    layout: &Layout,
    sheet: &ImposedSheet,
    pages: &[PageId],
    targets: &[SlotKey],
) -> Result<Plan, Impossible> {
    let mode = mode_of(layout)?;
    let pairs: Vec<(PageId, SlotKey)> =
        pages.iter().copied().zip(targets.iter().copied()).collect();
    let label = Label::new("history-assign-pages").arg("count", pairs.len());
    let commands = match mode {
        Mode::Order => order_assign(job, layout, sheet, &pairs)?,
        Mode::Matrix => matrix_assign(layout, sheet, &pairs)?,
        Mode::Manual => manual_assign(layout, &pairs)?,
    };
    let expect = pairs
        .iter()
        .map(|(page, key)| (*key, Some(*page)))
        .collect();
    Ok(Plan::new(label, commands, expect))
}

// --- order ---------------------------------------------------------------------------------

/// The pages of the parts of a layout, in the order of its parts. A layout that names no part
/// takes the parts of all products, as the engine does.
fn parts_of(job: &Job, layout: &Layout) -> Vec<(PartId, Vec<PageId>)> {
    let ids: Vec<PartId> = if layout.parts.is_empty() {
        job.products
            .iter()
            .flat_map(|product| product.parts.iter().map(|part| part.id))
            .collect()
    } else {
        layout.parts.clone()
    };
    ids.into_iter()
        .filter_map(|id| {
            job.part(id)
                .map(|(_, part)| (id, part.pages.iter().copied().collect()))
        })
        .collect()
}

/// The order of the parts says which pages a layout takes only when no rule picks them.
fn by_order(layout: &Layout) -> Result<(), Impossible> {
    let by_rule = layout.assignment.rules.iter().any(|rule| {
        matches!(
            rule,
            AssignRule::PageRange { .. } | AssignRule::PageSize { .. }
        )
    });
    if by_rule {
        Err(Impossible::PageRule)
    } else {
        Ok(())
    }
}

/// The back page every sheet of a sequence shows, which is not part of the sequence of the
/// fronts.
fn fixed_back(layout: &Layout) -> Option<PageId> {
    match &layout.generator {
        Generator::StepRepeat {
            back: BackPattern::SamePage { page },
            ..
        } => Some(*page),
        _ => None,
    }
}

/// How often the layout repeats a page, if its pattern repeats pages by the page.
fn default_copies(layout: &Layout) -> Option<u32> {
    match &layout.generator {
        Generator::NUpSequential {
            copies_per_page, ..
        }
        | Generator::StepRepeat {
            front: Pattern::Sequence { copies_per_page },
            ..
        } => Some((*copies_per_page).max(1)),
        _ => None,
    }
}

/// Pages that are repeated a different number of times do not sit at the place their order
/// says: a slot is no longer a place in the order of the part. `more` are pages that are about
/// to join the parts.
fn even_copies(
    job: &Job,
    layout: &Layout,
    parts: &[(PartId, Vec<PageId>)],
    more: impl IntoIterator<Item = PageId>,
) -> Result<(), Impossible> {
    let Some(default) = default_copies(layout) else {
        return Ok(());
    };
    let mut counts = parts
        .iter()
        .flat_map(|(_, pages)| pages.iter().copied())
        .chain(more)
        .map(|id| {
            job.page(id)
                .and_then(|page| page.adjust.copies)
                .unwrap_or(default)
        });
    let first = counts.next();
    if counts.all(|n| Some(n) == first) {
        Ok(())
    } else {
        Err(Impossible::UnevenCopies)
    }
}

/// One `set_part_pages` for every part whose pages differ from the job.
fn changed_parts(job: &Job, now: Vec<(PartId, Vec<PageId>)>) -> Vec<Command> {
    now.into_iter()
        .filter(|(id, pages)| {
            job.part(*id)
                .is_some_and(|(_, part)| part.pages.iter().ne(pages.iter()))
        })
        .map(|(part, pages)| Command::SetPartPages { part, pages })
        .collect()
}

fn order_swap(
    job: &Job,
    layout: &Layout,
    pa: PageId,
    pb: PageId,
) -> Result<Vec<Command>, Impossible> {
    let mut parts = parts_of(job, layout);
    even_copies(job, layout, &parts, [pa, pb])?;
    for (_, pages) in &mut parts {
        for page in pages.iter_mut() {
            if *page == pa {
                *page = pb;
            } else if *page == pb {
                *page = pa;
            }
        }
    }
    Ok(changed_parts(job, parts))
}

fn order_assign(
    job: &Job,
    layout: &Layout,
    sheet: &ImposedSheet,
    pairs: &[(PageId, SlotKey)],
) -> Result<Vec<Command>, Impossible> {
    by_order(layout)?;
    let fixed = fixed_back(layout);
    let mut parts = parts_of(job, layout);
    even_copies(job, layout, &parts, pairs.iter().map(|(page, _)| *page))?;
    // A slot is a place in the order of its part. When the drop is done, every page is to sit
    // at the place of its target, so all places are found before the first page moves.
    let mut places: Vec<(usize, usize, PageId)> = Vec::with_capacity(pairs.len());
    for (page, target) in pairs {
        let Some(at) = page_at(sheet, *target)? else {
            return Err(Impossible::EmptySlot);
        };
        if fixed.is_some_and(|fixed| fixed == at || fixed == *page) {
            return Err(Impossible::FixedBack);
        }
        let Some(part) = parts.iter().position(|(_, pages)| pages.contains(&at)) else {
            return Err(Impossible::EmptySlot);
        };
        let index = parts[part].1.iter().position(|p| *p == at).unwrap_or(0);
        // One place takes one page and one page takes one place.
        if places.iter().any(|(other_part, other, other_page)| {
            (*other_part == part && *other == index) || other_page == page
        }) {
            return Err(Impossible::Conflict);
        }
        places.push((part, index, *page));
    }
    // Pages that are not in the part come in first, from the front to the back: each lands on
    // its own place and the pages behind it move up.
    let mut inserts: Vec<(usize, usize, PageId)> = places
        .iter()
        .filter(|(part, _, page)| !parts[*part].1.contains(page))
        .copied()
        .collect();
    inserts.sort_by_key(|(part, at, _)| (*part, *at));
    for (part, at, page) in inserts {
        parts[part].1.insert(at, page);
    }
    // Pages of the part change places with the pages of their targets. No place is a place of
    // another drop, so a page that has found its place never moves again.
    for (part, at, page) in places {
        let pages = &mut parts[part].1;
        if let Some(from) = pages.iter().position(|p| *p == page) {
            pages.swap(from, at);
        }
    }
    Ok(changed_parts(job, parts))
}

// --- free montage --------------------------------------------------------------------------

fn manual_slots(layout: &Layout) -> &[SlotDef] {
    match &layout.generator {
        Generator::Manual { slots } => slots,
        _ => &[],
    }
}

fn manual_index(layout: &Layout, key: SlotKey) -> Result<usize, Impossible> {
    if key.side != Side::Front {
        return Err(Impossible::ManualBack);
    }
    let i = key.index as usize;
    if i < manual_slots(layout).len() {
        Ok(i)
    } else {
        Err(Impossible::NoSuchSlot)
    }
}

fn content_command(layout: &Layout, i: usize, content: SlotContent) -> Command {
    property(
        layout.id,
        &format!("/generator/slots/{i}/content"),
        // A plain enum of numbers and ids always serializes.
        serde_json::to_value(content).unwrap_or(Value::Null),
    )
}

fn manual_swap(layout: &Layout, a: SlotKey, b: SlotKey) -> Result<Vec<Command>, Impossible> {
    let (ia, ib) = (manual_index(layout, a)?, manual_index(layout, b)?);
    let slots = manual_slots(layout);
    let (ca, cb) = (slots[ia].content, slots[ib].content);
    if ca == cb {
        return Ok(Vec::new());
    }
    Ok(vec![
        content_command(layout, ia, cb),
        content_command(layout, ib, ca),
    ])
}

fn manual_assign(layout: &Layout, pairs: &[(PageId, SlotKey)]) -> Result<Vec<Command>, Impossible> {
    let mut commands = Vec::new();
    for (page, target) in pairs {
        let i = manual_index(layout, *target)?;
        if manual_slots(layout)[i].content != (SlotContent::Page { page: *page }) {
            commands.push(content_command(
                layout,
                i,
                SlotContent::Page { page: *page },
            ));
        }
    }
    Ok(commands)
}

// --- matrix --------------------------------------------------------------------------------

type Cells = Vec<Vec<Option<u32>>>;

/// Rows and columns of the regular grid the front slots form, row by row from the top left:
/// the slots are numbered without a gap, every row has the same number of them, they share
/// the top edge of their row, and the rows go down the sheet.
fn grid_of(sheet: &ImposedSheet) -> Option<(usize, usize)> {
    let mut front: Vec<_> = sheet.front.placements.iter().collect();
    front.sort_by_key(|p| p.slot.index);
    if front
        .iter()
        .enumerate()
        .any(|(i, p)| usize::try_from(p.slot.index) != Ok(i))
    {
        return None;
    }
    let top = front.first()?.trim_rect.y1;
    let cols = front
        .iter()
        .filter(|p| (p.trim_rect.y1 - top).abs() < 0.5)
        .count();
    if cols == 0 || !front.len().is_multiple_of(cols) {
        return None;
    }
    let tops: Vec<f64> = front
        .chunks(cols)
        .map(|row| {
            let top = row[0].trim_rect.y1;
            row.iter()
                .all(|p| (p.trim_rect.y1 - top).abs() < 0.5)
                .then_some(top)
        })
        .collect::<Option<_>>()?;
    let going_down = tops.windows(2).all(|pair| pair[1] < pair[0] - 0.5);
    going_down.then_some((front.len() / cols, cols))
}

/// Rows and columns of the grid of the layout. Fixed counts are the grid; automatic counts
/// follow from the sheet, which says so only while no slot of the front is moved, turned or
/// hidden and the form is not turned (the placements of such a sheet no longer form the grid).
fn grid_dims(layout: &Layout, sheet: &ImposedSheet) -> Option<(usize, usize)> {
    let Generator::StepRepeat { rows, cols, .. } = &layout.generator else {
        return None;
    };
    if let (Count::Fixed(r), Count::Fixed(c)) = (rows, cols) {
        let at_least_one = |n: &u32| usize::try_from((*n).max(1)).ok();
        return Some((at_least_one(r)?, at_least_one(c)?));
    }
    // A turned form prints its work cells and their backing cells on the front: twice the
    // slots the generator has.
    let doubled = matches!(
        sheet.work_style,
        WorkStyle::WorkAndTurn | WorkStyle::WorkAndTumble
    );
    let moved = layout.overrides.iter().any(|o| o.slot.side == Side::Front);
    if moved || doubled {
        None
    } else {
        grid_of(sheet)
    }
}

/// The matrix the pattern of the layout stands for.
fn cells_of(layout: &Layout, rows: usize, cols: usize) -> Option<Cells> {
    let Generator::StepRepeat { front, .. } = &layout.generator else {
        return None;
    };
    let entry = |r: usize, c: usize| -> Option<u32> {
        match front {
            Pattern::SamePage => Some(1),
            Pattern::PerRow => u32::try_from(r + 1).ok(),
            Pattern::PerCol => u32::try_from(c + 1).ok(),
            Pattern::Sequence { .. } | Pattern::Matrix { .. } => None,
        }
    };
    if let Pattern::Matrix { cells } = front {
        let regular = cells.len() == rows && cells.iter().all(|row| row.len() == cols);
        return regular.then(|| cells.clone());
    }
    Some(
        (0..rows)
            .map(|r| (0..cols).map(|c| entry(r, c)).collect())
            .collect(),
    )
}

fn matrix_command(layout: &Layout, cells: &Cells) -> Command {
    property(
        layout.id,
        "/generator/front",
        json!({ "kind": "matrix", "cells": cells }),
    )
}

/// The cell of a front slot of a grid of `rows` and `cols`.
fn cell_of(key: SlotKey, rows: usize, cols: usize) -> Result<(usize, usize), Impossible> {
    if key.side != Side::Front {
        return Err(Impossible::BackSide);
    }
    let i = key.index as usize;
    if i >= rows * cols {
        return Err(Impossible::NoSuchSlot);
    }
    Ok((i / cols, i % cols))
}

/// Rows and columns of the grid and its matrix.
fn grid_and_cells(
    layout: &Layout,
    sheet: &ImposedSheet,
) -> Result<(usize, usize, Cells), Impossible> {
    if let Generator::StepRepeat {
        front,
        back,
        fill_last_sheet,
        ..
    } = &layout.generator
    {
        // A back that is not derived from the front pairs could not follow a matrix.
        if matches!(back, BackPattern::Matrix { .. }) {
            return Err(Impossible::BackSide);
        }
        // A matrix leaves the places of the units behind the last one empty; the cycle of a
        // last sheet that is not full would be lost.
        if *fill_last_sheet == FillLastSheet::Cycle
            && matches!(front, Pattern::PerRow | Pattern::PerCol)
        {
            return Err(Impossible::CyclicFill);
        }
    }
    let (rows, cols) = grid_dims(layout, sheet).ok_or(Impossible::UnknownGrid)?;
    let cells = cells_of(layout, rows, cols).ok_or(Impossible::UnknownGrid)?;
    Ok((rows, cols, cells))
}

fn matrix_swap(
    layout: &Layout,
    sheet: &ImposedSheet,
    a: SlotKey,
    b: SlotKey,
) -> Result<Vec<Command>, Impossible> {
    let (rows, cols, mut cells) = grid_and_cells(layout, sheet)?;
    let ((ra, ca), (rb, cb)) = (cell_of(a, rows, cols)?, cell_of(b, rows, cols)?);
    let (ea, eb) = (cells[ra][ca], cells[rb][cb]);
    if ea == eb {
        return Ok(Vec::new());
    }
    cells[ra][ca] = eb;
    cells[rb][cb] = ea;
    Ok(vec![matrix_command(layout, &cells)])
}

fn matrix_assign(
    layout: &Layout,
    sheet: &ImposedSheet,
    pairs: &[(PageId, SlotKey)],
) -> Result<Vec<Command>, Impossible> {
    let (rows, cols, mut cells) = grid_and_cells(layout, sheet)?;
    let before = cells.clone();
    for (page, target) in pairs {
        let (rt, ct) = cell_of(*target, rows, cols)?;
        // The page must be shown by a cell of this sheet; the target then shows what that cell
        // shows.
        let from = sheet
            .front
            .placements
            .iter()
            .find(|p| p.logical_page == Some(*page))
            .ok_or(Impossible::PageNotOnSheet)?;
        let (rs, cs) = cell_of(from.slot, rows, cols)?;
        cells[rt][ct] = before[rs][cs];
    }
    if cells == before {
        return Ok(Vec::new());
    }
    // The largest entry is the number of pages a sheet takes. A copy that removes its last
    // cell would regroup the pages of every sheet, so the requested page would not be where
    // it was dropped.
    if largest(&cells) != largest(&before) {
        return Err(Impossible::PageGroup);
    }
    Ok(vec![matrix_command(layout, &cells)])
}

/// The largest entry of a matrix.
fn largest(cells: &Cells) -> u32 {
    cells.iter().flatten().flatten().copied().max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use spork_model::layout::Generator;

    #[test]
    fn variable_data_and_gang_forms_take_no_pages() {
        let mut layout = Layout::new(
            LayoutId::from(uuid::Uuid::from_u128(1)),
            "L",
            Generator::Manual { slots: Vec::new() },
        );
        assert!(matches!(mode_of(&layout), Ok(Mode::Manual)));
        layout.variable_data = true;
        assert_eq!(mode_of(&layout).err(), Some(Impossible::VariableData));
    }
}
