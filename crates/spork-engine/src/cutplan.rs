// SPDX-License-Identifier: GPL-3.0-or-later

//! Guillotine cut plans (plan 5.20, spec `engine-geometrie` 9a): trim cuts at the edges of the
//! sheet, then strips, then the pieces in each strip, recursively, with the measures from the
//! back gauge and as few turns of the stack as the order allows.

use spork_geom::{Point, Rect};
use spork_model::imposed::{Cut, Line};

/// Edges closer than this count as equal, in points.
const EPS: f64 = 1e-3;

/// Direction of a cut: `X` cuts at an x position (a vertical line), `Y` at a y position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Axis {
    X,
    Y,
}

impl Axis {
    fn other(self) -> Self {
        match self {
            Self::X => Self::Y,
            Self::Y => Self::X,
        }
    }

    fn lo(self, r: Rect) -> f64 {
        match self {
            Self::X => r.x0,
            Self::Y => r.y0,
        }
    }

    fn hi(self, r: Rect) -> f64 {
        match self {
            Self::X => r.x1,
            Self::Y => r.y1,
        }
    }

    /// `r` with its extent along this axis set to `lo..hi`.
    fn with(self, r: Rect, lo: f64, hi: f64) -> Rect {
        match self {
            Self::X => Rect::new(lo, r.y0, hi, r.y1),
            Self::Y => Rect::new(r.x0, lo, r.x1, hi),
        }
    }
}

/// A cut before numbering.
struct Raw {
    axis: Axis,
    line: Line,
    measure: f64,
    waste: bool,
}

/// The pieces cannot be cut apart with straight cuts through the whole stack.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct NotCuttable;

/// The cuts that take `pieces` out of `paper`, and the number of turns; `Err` when some
/// pieces interlock. Empty pieces are left out.
pub(crate) fn plan(paper: Rect, pieces: &[Rect]) -> Result<(Vec<Cut>, u32), NotCuttable> {
    let pieces: Vec<Rect> = pieces.iter().copied().filter(|r| !r.is_empty()).collect();
    let Some(bbox) = union(&pieces) else {
        return Ok((Vec::new(), 0));
    };
    let mut best: Option<(Vec<Cut>, u32)> = None;
    for first in [Axis::X, Axis::Y] {
        let mut raw = Vec::new();
        let region = trim(paper, bbox, first, &mut raw);
        let region = trim(region, bbox, first.other(), &mut raw);
        split(region, &pieces, first.other(), &mut raw)?;
        let (cuts, turns) = number(raw);
        if best
            .as_ref()
            .is_none_or(|(c, t)| (turns, cuts.len()) < (*t, c.len()))
        {
            best = Some((cuts, turns));
        }
    }
    Ok(best.unwrap_or_default())
}

/// Numbers the cuts and marks those after a change of direction as turned.
fn number(raw: Vec<Raw>) -> (Vec<Cut>, u32) {
    let mut turns = 0;
    let mut last: Option<Axis> = None;
    let cuts = raw
        .into_iter()
        .zip(1u32..)
        .map(|(r, number)| {
            let turned = last.is_some_and(|a| a != r.axis);
            turns += u32::from(turned);
            last = Some(r.axis);
            Cut {
                number,
                line: r.line,
                measure: r.measure,
                turned,
                waste: r.waste,
            }
        })
        .collect();
    (cuts, turns)
}

fn union(pieces: &[Rect]) -> Option<Rect> {
    pieces.iter().copied().reduce(Rect::union)
}

/// A cut along `axis` at `at` through `region`, measured from its high side.
fn cut(region: Rect, axis: Axis, at: f64, waste: bool) -> Raw {
    let line = match axis {
        Axis::X => Line {
            from: Point::new(at, region.y0),
            to: Point::new(at, region.y1),
        },
        Axis::Y => Line {
            from: Point::new(region.x0, at),
            to: Point::new(region.x1, at),
        },
    };
    Raw {
        axis,
        line,
        measure: axis.hi(region) - at,
        waste,
    }
}

/// Trims `region` along `axis` to the extent of `bbox`: the low edge first, then the high one.
fn trim(region: Rect, bbox: Rect, axis: Axis, out: &mut Vec<Raw>) -> Rect {
    let (lo, hi) = (axis.lo(bbox), axis.hi(bbox));
    let mut stack = region;
    if lo > axis.lo(region) + EPS {
        out.push(cut(stack, axis, lo, true));
        stack = axis.with(stack, lo, axis.hi(stack));
    }
    if hi < axis.hi(region) - EPS {
        out.push(cut(stack, axis, hi, true));
        stack = axis.with(stack, axis.lo(stack), hi);
    }
    stack
}

/// Groups of pieces along `axis` that no straight cut separates: `(lo, hi, pieces)`, from low
/// to high. Pieces that touch fall into different groups.
fn separate(pieces: &[Rect], axis: Axis) -> Vec<(f64, f64, Vec<Rect>)> {
    let mut sorted = pieces.to_vec();
    sorted.sort_by(|a, b| {
        axis.lo(*a)
            .total_cmp(&axis.lo(*b))
            .then(axis.hi(*a).total_cmp(&axis.hi(*b)))
    });
    let mut groups: Vec<(f64, f64, Vec<Rect>)> = Vec::new();
    for p in sorted {
        match groups.last_mut() {
            Some(g) if axis.lo(p) < g.1 - EPS => {
                g.1 = g.1.max(axis.hi(p));
                g.2.push(p);
            }
            _ => groups.push((axis.lo(p), axis.hi(p), vec![p])),
        }
    }
    groups
}

/// Cuts `region`, whose pieces are `pieces`, along `axis`, then each group along the other.
fn split(region: Rect, pieces: &[Rect], axis: Axis, out: &mut Vec<Raw>) -> Result<(), NotCuttable> {
    let Some(bbox) = union(pieces) else {
        return Ok(());
    };
    if let [piece] = pieces {
        let stack = trim(region, *piece, axis, out);
        trim(stack, *piece, axis.other(), out);
        return Ok(());
    }
    let groups = separate(pieces, axis);
    if groups.len() == 1 {
        if separate(pieces, axis.other()).len() == 1 {
            return Err(NotCuttable);
        }
        let stack = trim(region, bbox, axis, out);
        return split(stack, pieces, axis.other(), out);
    }
    // The stack lies at the gauge with its high side; each cut takes off what lies before the
    // blade: the next group or a gutter.
    let mut stack = trim(region, bbox, axis, out);
    let n = groups.len();
    for (i, g) in groups.iter().enumerate().take(n - 1) {
        out.push(cut(stack, axis, g.1, false));
        stack = axis.with(stack, g.1, axis.hi(stack));
        let next = groups[i + 1].0;
        if next > g.1 + EPS {
            out.push(cut(stack, axis, next, true));
            stack = axis.with(stack, next, axis.hi(stack));
        }
    }
    for (lo, hi, group) in &groups {
        split(axis.with(region, *lo, *hi), group, axis.other(), out)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grid of `cols` × `rows` pieces of 100 × 50 with gutter `g`, at (10, 20) on a paper of
    /// 400 × 300.
    fn grid(cols: u32, rows: u32, g: f64) -> Vec<Rect> {
        let mut out = Vec::new();
        for r in 0..rows {
            for c in 0..cols {
                let x = 10.0 + f64::from(c) * (100.0 + g);
                let y = 20.0 + f64::from(r) * (50.0 + g);
                out.push(Rect::new(x, y, x + 100.0, y + 50.0));
            }
        }
        out
    }

    const PAPER: Rect = Rect {
        x0: 0.0,
        y0: 0.0,
        x1: 400.0,
        y1: 300.0,
    };

    #[test]
    fn a_grid_without_gutters_takes_trims_then_strips_then_pieces() {
        let (cuts, turns) = plan(PAPER, &grid(3, 2, 0.0)).unwrap();
        // Trims: left, right (vertical); bottom, top (horizontal); one row cut; then per row
        // two column cuts.
        let measures: Vec<f64> = cuts.iter().map(|c| c.measure).collect();
        assert_eq!(
            measures,
            [390.0, 90.0, 280.0, 180.0, 50.0, 200.0, 100.0, 200.0, 100.0]
        );
        assert_eq!(cuts.iter().filter(|c| c.waste).count(), 4);
        assert_eq!(turns, 2);
        assert!(cuts[2].turned && cuts[5].turned);
        assert_eq!(cuts.len(), 9);
    }

    #[test]
    fn gutters_take_two_cuts() {
        let (cuts, _) = plan(PAPER, &grid(2, 1, 6.0)).unwrap();
        // Trims on both axes (4), then the gutter: two cuts, the second one waste.
        let inner: Vec<(f64, bool)> = cuts[4..].iter().map(|c| (c.line.from.x, c.waste)).collect();
        assert_eq!(inner, [(110.0, false), (116.0, true)]);
    }

    #[test]
    fn a_pinwheel_cannot_be_cut() {
        let pieces = [
            Rect::new(0.0, 0.0, 200.0, 100.0),
            Rect::new(200.0, 0.0, 300.0, 200.0),
            Rect::new(100.0, 200.0, 300.0, 300.0),
            Rect::new(0.0, 100.0, 100.0, 300.0),
            Rect::new(100.0, 100.0, 200.0, 200.0),
        ];
        assert_eq!(plan(PAPER, &pieces), Err(NotCuttable));
    }

    #[test]
    fn a_piece_filling_the_paper_needs_no_cut() {
        assert_eq!(plan(PAPER, &[PAPER]).unwrap().0.len(), 0);
    }
}
