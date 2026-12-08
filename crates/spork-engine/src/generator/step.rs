// SPDX-License-Identifier: GPL-3.0-or-later

//! Step and repeat (plan 5.6): equal slots in rows and columns, found automatically or given,
//! with mixed rotation (Dutch cut), rotation per row, front and back patterns and pitch grids.

use spork_geom::{Length, Point, Quadrant, Rect, Size};
use spork_model::Count;
use spork_model::layout::{
    BackPattern, BleedSpec, FillLastSheet, Pattern, SlotRotation, Spacing, WorkStyle,
};

use super::nup::{fill_of, min_occurrence};
use super::{Context, Fill, GenSheet, Generated};
use crate::form::{Block, BlockSlot};
use crate::lines;

/// Parameters of the generator.
pub(super) struct Params<'a> {
    pub rows: Count,
    pub cols: Count,
    pub slot: Size,
    pub rotation: &'a SlotRotation,
    pub spacing: Spacing,
    pub row_heights: Option<&'a [Length]>,
    pub col_widths: Option<&'a [Length]>,
    pub front: &'a Pattern,
    pub back: &'a BackPattern,
    pub fill: FillLastSheet,
}

/// A slot of an arrangement.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Cell {
    rect: Rect,
    turn: Quadrant,
    row: u32,
    col: u32,
}

/// Slots relative to the lower left corner of their bounding box.
#[derive(Clone, Debug, Default, PartialEq)]
struct Arrangement {
    cells: Vec<Cell>,
    size: Size,
    /// Positions are on the paper.
    absolute: bool,
}

pub(super) fn generate(ctx: &Context<'_>, p: &Params<'_>) -> Generated {
    let gaps = match p.spacing {
        Spacing::Gutters { h, v } => (h.to_pt(), v.to_pt()),
        Spacing::Pitch { x, y, .. } => (
            (x.to_pt() - p.slot.w).max(0.0),
            (y.to_pt() - p.slot.h).max(0.0),
        ),
    };
    let arrangement = arrange(ctx, p, gaps);
    let block = Block {
        size: arrangement.size,
        slots: arrangement
            .cells
            .iter()
            .map(|c| BlockSlot::new(c.rect, c.turn, BleedSpec::default()))
            .collect(),
        folds: Vec::new(),
        absolute: arrangement.absolute,
        split_gap: gaps,
    };
    let sheets = assign(ctx, p, &arrangement.cells);
    Generated {
        blocks: vec![block],
        sheets,
        ..Generated::default()
    }
}

/// How many slots of `size` with `gap` between them fit into `room`.
fn fit(room: f64, size: f64, gap: f64) -> u32 {
    if size <= 0.0 || room < size {
        return 0;
    }
    // Slots that overlap by their whole size do not advance: one fits.
    if size + gap <= 0.0 {
        return 1;
    }
    let n = ((room + gap + 1e-6) / (size + gap)).floor();
    // Bounded by the sheet size; a slot count never comes near u32::MAX.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let n = n as u32;
    n
}

/// How many cells of the sizes `size(0)`, `size(1)`, … with `gap` between them fit into
/// `room`.
fn fit_sizes(room: f64, gap: f64, size: impl Fn(u32) -> f64) -> u32 {
    let mut used = 0.0;
    let mut n = 0u32;
    loop {
        let s = size(n);
        let next = used + if n > 0 { gap } else { 0.0 } + s;
        // A cell that does not advance (no size, or a gap that eats it) ends the count.
        if s <= 0.0 || next <= used || next > room + 1e-6 {
            return n;
        }
        used = next;
        n += 1;
    }
}

/// The slots of the work side.
fn arrange(ctx: &Context<'_>, p: &Params<'_>, gaps: (f64, f64)) -> Arrangement {
    if let (Spacing::Pitch { x, y, origin }, Some(paper)) = (p.spacing, ctx.paper) {
        return pitch_grid(ctx, p, paper, (x.to_pt(), y.to_pt()), origin.to_pt());
    }
    let room = ctx.room(gaps);
    // Counts follow the cell sizes, row heights and column widths included. A slot larger
    // than the room still gets placed, so that the checks report it.
    let count = |c: Count, room: Option<f64>, gap: f64, size: &dyn Fn(u32) -> f64| match (c, room) {
        (Count::Fixed(n), _) => n.max(1),
        (Count::Auto, Some(r)) => fit_sizes(r, gap, size).max(1),
        (Count::Auto, None) => 1,
    };
    let grid_in = |q: Quadrant| {
        let rows = count(p.rows, room.map(|r| r.h), gaps.1, &|r| {
            cell_size(p, q, r, 0).h
        });
        let cols = count(p.cols, room.map(|r| r.w), gaps.0, &|c| {
            cell_size(p, q, 0, c).w
        });
        grid(p, rows, cols, q, gaps)
    };
    match p.rotation {
        SlotRotation::Fixed { rotation } => grid_in(*rotation),
        SlotRotation::PerRow { rotations } => per_row(p, rotations, room, gaps),
        SlotRotation::AutoBest => {
            let mut candidates: Vec<Arrangement> =
                [Quadrant::R0, Quadrant::R90].map(grid_in).into();
            // Mixed rotations only for a regular grid without row or column sizes.
            let regular = p.row_heights.is_none() && p.col_widths.is_none();
            if let (Count::Auto, Count::Auto, Some(room), true) = (p.rows, p.cols, room, regular) {
                candidates.extend(dutch(p, room, gaps));
            }
            best(candidates, room)
        }
    }
}

/// The arrangement with the most slots that fit, then the fewest cuts; the first on a tie.
fn best(candidates: Vec<Arrangement>, room: Option<Size>) -> Arrangement {
    let fits =
        |a: &Arrangement| room.is_none_or(|r| a.size.w <= r.w + 1e-6 && a.size.h <= r.h + 1e-6);
    let score = |a: &Arrangement| {
        let cuts = lines::cut_positions(&lines::cut_lines(a.cells.iter().map(|c| c.rect)));
        (usize::from(fits(a)), a.cells.len(), u32::MAX - cuts)
    };
    let mut best: Option<(Arrangement, (usize, usize, u32))> = None;
    for a in candidates {
        let s = score(&a);
        if best.as_ref().is_none_or(|(_, b)| s > *b) {
            best = Some((a, s));
        }
    }
    best.map(|(a, _)| a).unwrap_or_default()
}

/// Width of column `c` and height of row `r` on the sheet.
fn cell_size(p: &Params<'_>, turn: Quadrant, r: u32, c: u32) -> Size {
    let s = turn.rotate_size(p.slot);
    let pick = |list: Option<&[Length]>, i: u32, default: f64| {
        list.and_then(|l| l.get(usize::try_from(i).ok()?))
            .map_or(default, |v| v.to_pt())
    };
    Size::new(pick(p.col_widths, c, s.w), pick(p.row_heights, r, s.h))
}

/// A regular grid, row by row from the top left.
fn grid(p: &Params<'_>, rows: u32, cols: u32, turn: Quadrant, gaps: (f64, f64)) -> Arrangement {
    let widths: Vec<f64> = (0..cols).map(|c| cell_size(p, turn, 0, c).w).collect();
    let heights: Vec<f64> = (0..rows).map(|r| cell_size(p, turn, r, 0).h).collect();
    let total =
        |v: &[f64], gap: f64| v.iter().sum::<f64>() + gap * (v.len().saturating_sub(1) as f64);
    let size = Size::new(total(&widths, gaps.0), total(&heights, gaps.1));
    let mut cells = Vec::new();
    let mut top = size.h;
    for (r, h) in (0u32..).zip(&heights) {
        let mut x = 0.0;
        for (c, w) in (0u32..).zip(&widths) {
            cells.push(Cell {
                rect: Rect::new(x, top - h, x + w, top),
                turn,
                row: r,
                col: c,
            });
            x += w + gaps.0;
        }
        top -= h + gaps.1;
    }
    Arrangement {
        cells,
        size,
        absolute: false,
    }
}

/// Rows with their own rotation each, stacked from the top.
fn per_row(
    p: &Params<'_>,
    rotations: &[Quadrant],
    room: Option<Size>,
    gaps: (f64, f64),
) -> Arrangement {
    let turn_of = |r: u32| {
        rotations
            .get(usize::try_from(r).unwrap_or(0) % rotations.len().max(1))
            .copied()
            .unwrap_or(Quadrant::R0)
    };
    // Rows from the top: (turn, cell size, columns).
    let mut rows: Vec<(Quadrant, Size, u32)> = Vec::new();
    let mut height = 0.0;
    loop {
        let r = u32::try_from(rows.len()).unwrap_or(u32::MAX);
        let turn = turn_of(r);
        let s = cell_size(p, turn, r, 0);
        let cols = match (p.cols, room) {
            (Count::Fixed(n), _) => n.max(1),
            (Count::Auto, Some(room)) => {
                fit_sizes(room.w, gaps.0, |c| cell_size(p, turn, r, c).w).max(1)
            }
            (Count::Auto, None) => 1,
        };
        let next = height + if rows.is_empty() { 0.0 } else { gaps.1 } + s.h;
        let more = match (p.rows, room) {
            (Count::Fixed(n), _) => r < n.max(1),
            // A row that adds no height ends the count, so that the loop ends.
            (Count::Auto, Some(room)) => {
                rows.is_empty() || (next > height && next <= room.h + 1e-6)
            }
            (Count::Auto, None) => r < 1,
        };
        if !more {
            break;
        }
        height = next;
        rows.push((turn, s, cols));
    }
    let mut cells = Vec::new();
    let mut top = height;
    let mut width: f64 = 0.0;
    for (r, (turn, s, cols)) in (0u32..).zip(&rows) {
        let mut x = 0.0;
        for c in 0..*cols {
            let w = cell_size(p, *turn, r, c).w;
            cells.push(Cell {
                rect: Rect::new(x, top - s.h, x + w, top),
                turn: *turn,
                row: r,
                col: c,
            });
            x += w + gaps.0;
        }
        width = width.max(x - gaps.0);
        top -= s.h + gaps.1;
    }
    Arrangement {
        cells,
        size: Size::new(width.max(0.0), height),
        absolute: false,
    }
}

/// Mixed arrangements: a block in one rotation and the rest of the room filled with slots
/// turned a quarter (Dutch cut), the rest to the right or on top.
fn dutch(p: &Params<'_>, room: Size, gaps: (f64, f64)) -> Vec<Arrangement> {
    let mut out = Vec::new();
    for (main, rest) in [(Quadrant::R0, Quadrant::R90), (Quadrant::R90, Quadrant::R0)] {
        let m = main.rotate_size(p.slot);
        let r = rest.rotate_size(p.slot);
        let main_rows = fit(room.h, m.h, gaps.1);
        let main_cols = fit(room.w, m.w, gaps.0);
        // The rest to the right of `n` main columns.
        for n in 1..=main_cols {
            let used = f64::from(n) * (m.w + gaps.0);
            let cols = fit(room.w - used, r.w, gaps.0);
            let rows = fit(room.h, r.h, gaps.1);
            if cols > 0 && rows > 0 {
                let a = grid(p, main_rows, n, main, gaps);
                let b = grid(p, rows, cols, rest, gaps);
                out.push(join(a, b, Point::new(used, 0.0)));
            }
        }
        // The rest on top of `n` main rows.
        for n in 1..=main_rows {
            let used = f64::from(n) * (m.h + gaps.1);
            let rows = fit(room.h - used, r.h, gaps.1);
            let cols = fit(room.w, r.w, gaps.0);
            if cols > 0 && rows > 0 {
                let a = grid(p, n, main_cols, main, gaps);
                let b = grid(p, rows, cols, rest, gaps);
                out.push(join(a, b, Point::new(0.0, used)));
            }
        }
    }
    out
}

/// Two arrangements, `b` moved by `at`; rows and columns of `b` continue after those of `a`.
fn join(a: Arrangement, b: Arrangement, at: Point) -> Arrangement {
    let rows = a.cells.iter().map(|c| c.row + 1).max().unwrap_or(0);
    let mut cells = a.cells;
    cells.extend(b.cells.into_iter().map(|c| Cell {
        rect: c.rect.translate(at.x, at.y),
        row: c.row + rows,
        ..c
    }));
    let size = cells
        .iter()
        .fold(Size::new(0.0_f64, 0.0_f64), |s: Size, c| {
            Size::new(s.w.max(c.rect.x1), s.h.max(c.rect.y1))
        });
    Arrangement {
        cells,
        size,
        absolute: false,
    }
}

/// A grid given by the pitch and the position of the first slot, measured from the top left
/// corner of the paper (as on label sheets). With work and turn or tumble, automatic counts
/// stay in the half of the paper with the first slot (left or top), so that the turned half
/// does not cover them. Rows turn as the rotation asks; automatic rotation takes the upright
/// or the quarter-turned grid, whichever places more slots inside the paper.
fn pitch_grid(
    ctx: &Context<'_>,
    p: &Params<'_>,
    paper: Size,
    pitch: (f64, f64),
    origin: Point,
) -> Arrangement {
    let half = match ctx.work_style {
        WorkStyle::WorkAndTurn => Size::new(paper.w / 2.0, paper.h),
        WorkStyle::WorkAndTumble => Size::new(paper.w, paper.h / 2.0),
        _ => paper,
    };
    let rows_of =
        |turn_of: &dyn Fn(u32) -> Quadrant| pitch_rows(p, paper, half, pitch, origin, turn_of);
    match p.rotation {
        SlotRotation::Fixed { rotation } => rows_of(&|_| *rotation),
        SlotRotation::PerRow { rotations } => rows_of(&|r| {
            rotations
                .get(usize::try_from(r).unwrap_or(0) % rotations.len().max(1))
                .copied()
                .unwrap_or(Quadrant::R0)
        }),
        SlotRotation::AutoBest => {
            // The work area in paper coordinates: from the top left corner.
            let area = Rect::new(0.0, paper.h - half.h, half.w, paper.h);
            let inside = |a: &Arrangement| {
                a.cells.iter().all(|c| {
                    c.rect.x0 >= area.x0 - 1e-6
                        && c.rect.y0 >= area.y0 - 1e-6
                        && c.rect.x1 <= area.x1 + 1e-6
                        && c.rect.y1 <= area.y1 + 1e-6
                })
            };
            let mut best: Option<(Arrangement, (bool, usize))> = None;
            for q in [Quadrant::R0, Quadrant::R90] {
                let a = rows_of(&|_| q);
                let score = (inside(&a), a.cells.len());
                if best.as_ref().is_none_or(|(_, b)| score > *b) {
                    best = Some((a, score));
                }
            }
            best.map(|(a, _)| a).unwrap_or_default()
        }
    }
}

/// The rows of a pitched grid, row `r` turned by `turn_of(r)`. An automatic count of rows
/// stops at the first row that leaves `half`; an automatic count of columns is taken per
/// row.
fn pitch_rows(
    p: &Params<'_>,
    paper: Size,
    half: Size,
    pitch: (f64, f64),
    origin: Point,
    turn_of: &dyn Fn(u32) -> Quadrant,
) -> Arrangement {
    let count = |c: Count, room: f64, size: f64, step: f64| match c {
        Count::Fixed(n) => n.max(1),
        Count::Auto if step > 0.0 && room >= size => {
            // Bounded by the paper size.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let n = ((room - size + 1e-6) / step).floor() as u32 + 1;
            n
        }
        Count::Auto => 1,
    };
    let fits_row = |r: u32| {
        let top = origin.y + f64::from(r) * pitch.1;
        top + turn_of(r).rotate_size(p.slot).h <= half.h + 1e-6
    };
    let rows = match p.rows {
        Count::Fixed(n) => n.max(1),
        // The pitch advances every row, so the count ends inside the paper.
        Count::Auto if pitch.1 > 0.0 => (1u32..).find(|&r| !fits_row(r)).unwrap_or(1),
        Count::Auto => 1,
    };
    let mut cells = Vec::new();
    for r in 0..rows {
        let turn = turn_of(r);
        let s = turn.rotate_size(p.slot);
        let cols = count(p.cols, half.w - origin.x, s.w, pitch.0);
        for c in 0..cols {
            let x = origin.x + f64::from(c) * pitch.0;
            let top = paper.h - origin.y - f64::from(r) * pitch.1;
            cells.push(Cell {
                rect: Rect::new(x, top - s.h, x + s.w, top),
                turn,
                row: r,
                col: c,
            });
        }
    }
    Arrangement {
        cells,
        size: paper,
        absolute: true,
    }
}

/// Front and back of one position in the pattern.
#[derive(Clone, Copy, Debug)]
struct Unit {
    front: usize,
    back: Option<usize>,
}

/// Which page goes into which slot on every sheet.
fn assign(ctx: &Context<'_>, p: &Params<'_>, cells: &[Cell]) -> Vec<GenSheet> {
    let same_back: Option<usize> = match p.back {
        BackPattern::SamePage { page } => ctx.index.get(page).copied(),
        _ => None,
    };
    let fronts: Vec<usize> = ctx
        .assigned
        .iter()
        .copied()
        .filter(|&i| Some(i) != same_back)
        .collect();
    let units: Vec<Unit> = match p.back {
        BackPattern::DuplexPairs => fronts
            .chunks(2)
            .map(|c| Unit {
                front: c[0],
                back: c.get(1).copied(),
            })
            .collect(),
        _ => fronts
            .iter()
            .map(|&f| Unit {
                front: f,
                back: same_back,
            })
            .collect(),
    };
    if units.is_empty() {
        return Vec::new();
    }
    let back_matrix = match p.back {
        BackPattern::Matrix { cells: m } => Some(m),
        _ => None,
    };
    // Matrices number the pages of the sheet's group; with a matrix on both sides they share
    // one group, as large as the largest entry of either.
    let back_max = back_matrix.map_or(0, |m| matrix_max(m));
    let group = match p.front {
        Pattern::Matrix { cells: m } => matrix_max(m).max(back_max),
        _ => back_max,
    };
    let n = cells.len();
    let rows = cells.iter().map(|c| c.row + 1).max().unwrap_or(0) as usize;
    let cols = cells.iter().map(|c| c.col + 1).max().unwrap_or(0) as usize;
    // Per sheet: the unit of each cell.
    let per_sheet: Vec<Vec<Option<Unit>>> = match p.front {
        Pattern::SamePage => units.iter().map(|u| vec![Some(*u); n]).collect(),
        Pattern::PerRow => grouped(&units, rows, p.fill, |c| c.row as usize, cells),
        Pattern::PerCol => grouped(&units, cols, p.fill, |c| c.col as usize, cells),
        Pattern::Sequence { copies_per_page } => {
            let mut items: Vec<Unit> = Vec::new();
            for u in &units {
                let k = ctx.copies(u.front, (*copies_per_page).max(1));
                items.extend(std::iter::repeat_n(*u, usize::try_from(k).unwrap_or(0)));
            }
            let count = items.len().div_ceil(n.max(1));
            (0..count)
                .map(|s| {
                    (0..n)
                        .map(|j| {
                            let k = s * n + j;
                            items.get(k).copied().or_else(|| {
                                (p.fill == FillLastSheet::Cycle && !items.is_empty())
                                    .then(|| items[k % items.len()])
                            })
                        })
                        .collect()
                })
                .collect()
        }
        Pattern::Matrix { cells: matrix } => {
            let count = units.len().div_ceil(group.max(1));
            (0..count)
                .map(|s| {
                    cells
                        .iter()
                        .map(|c| {
                            let e = matrix_entry(matrix, c)?;
                            units.get(s * group + e - 1).copied()
                        })
                        .collect()
                })
                .collect()
        }
    };
    per_sheet
        .into_iter()
        .enumerate()
        .map(|(s, slots)| {
            let front: Vec<Fill> = slots
                .iter()
                .map(|u| u.map_or(Fill::default(), |u| fill_of(ctx, u.front)))
                .collect();
            let back: Vec<Fill> = match (p.back, back_matrix) {
                (BackPattern::None, _) => Vec::new(),
                (_, Some(m)) => cells
                    .iter()
                    .map(|c| {
                        matrix_entry(m, c)
                            .and_then(|e| ctx.assigned.get(s * group + e - 1))
                            .map_or(Fill::default(), |&i| fill_of(ctx, i))
                    })
                    .collect(),
                _ => slots
                    .iter()
                    .map(|u| {
                        u.and_then(|u| u.back)
                            .map_or(Fill::default(), |i| fill_of(ctx, i))
                    })
                    .collect(),
            };
            GenSheet {
                block: 0,
                yield_per_sheet: min_occurrence(&front),
                front,
                back,
            }
        })
        .collect()
}

/// One unit per group (row or column) of cells and sheet.
fn grouped(
    units: &[Unit],
    groups: usize,
    fill: FillLastSheet,
    group_of: impl Fn(&Cell) -> usize,
    cells: &[Cell],
) -> Vec<Vec<Option<Unit>>> {
    let groups = groups.max(1);
    let count = units.len().div_ceil(groups);
    (0..count)
        .map(|s| {
            cells
                .iter()
                .map(|c| {
                    let k = s * groups + group_of(c);
                    units
                        .get(k)
                        .copied()
                        .or_else(|| (fill == FillLastSheet::Cycle).then(|| units[k % units.len()]))
                })
                .collect()
        })
        .collect()
}

/// The largest entry of a matrix: the number of pages each sheet takes.
fn matrix_max(m: &[Vec<Option<u32>>]) -> usize {
    m.iter()
        .flatten()
        .flatten()
        .max()
        .and_then(|&v| usize::try_from(v).ok())
        .unwrap_or(0)
}

/// The 1-based entry of a matrix (rows from the top) for a cell.
fn matrix_entry(m: &[Vec<Option<u32>>], c: &Cell) -> Option<usize> {
    let v = (*m.get(c.row as usize)?.get(c.col as usize)?)?;
    usize::try_from(v).ok().filter(|&v| v >= 1)
}
