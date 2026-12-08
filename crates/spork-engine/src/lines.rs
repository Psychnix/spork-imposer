// SPDX-License-Identifier: GPL-3.0-or-later

//! Cut lines (plan 5.1 `cut_and_fold_lines`): the trim edges of all slots of a side, with
//! collinear pieces that touch or overlap joined.

use spork_geom::{Point, Rect};
use spork_model::imposed::Line;

/// Coordinates closer than this count as equal.
const EPS: f64 = 1e-6;

/// Cut lines along the edges of `trims`: horizontal lines first (bottom to top, left to
/// right), then vertical lines (left to right, bottom to top).
pub(crate) fn cut_lines(trims: impl IntoIterator<Item = Rect>) -> Vec<Line> {
    let mut horizontal: Vec<(f64, f64, f64)> = Vec::new();
    let mut vertical: Vec<(f64, f64, f64)> = Vec::new();
    for r in trims {
        if r.is_empty() {
            continue;
        }
        horizontal.push((r.y0, r.x0, r.x1));
        horizontal.push((r.y1, r.x0, r.x1));
        vertical.push((r.x0, r.y0, r.y1));
        vertical.push((r.x1, r.y0, r.y1));
    }
    let mut out = Vec::new();
    for (at, from, to) in merge(horizontal) {
        out.push(Line {
            from: Point::new(from, at),
            to: Point::new(to, at),
        });
    }
    for (at, from, to) in merge(vertical) {
        out.push(Line {
            from: Point::new(at, from),
            to: Point::new(at, to),
        });
    }
    out
}

/// Distinct positions of cut lines: a rough count of guillotine cuts.
pub(crate) fn cut_positions(lines: &[Line]) -> u32 {
    let mut xs: Vec<f64> = Vec::new();
    let mut ys: Vec<f64> = Vec::new();
    for l in lines {
        if (l.from.y - l.to.y).abs() <= EPS {
            ys.push(l.from.y);
        } else {
            xs.push(l.from.x);
        }
    }
    let distinct = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v.dedup_by(|a, b| (*a - *b).abs() <= EPS);
        v.len()
    };
    u32::try_from(distinct(xs) + distinct(ys)).unwrap_or(u32::MAX)
}

/// Joins pieces `(position, from, to)` on the same line that touch or overlap.
fn merge(mut pieces: Vec<(f64, f64, f64)>) -> Vec<(f64, f64, f64)> {
    pieces.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut out: Vec<(f64, f64, f64)> = Vec::new();
    for (at, from, to) in pieces {
        match out.last_mut() {
            Some(last) if (last.0 - at).abs() <= EPS && from <= last.2 + EPS => {
                last.2 = last.2.max(to);
            }
            _ => out.push((at, from, to)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touching_edges_become_one_line() {
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        let b = Rect::new(10.0, 0.0, 20.0, 10.0);
        let lines = cut_lines([a, b]);
        // Bottom and top run through; x = 0, 10, 20.
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[0].from, Point::new(0.0, 0.0));
        assert_eq!(lines[0].to, Point::new(20.0, 0.0));
        assert_eq!(cut_positions(&lines), 5);
    }

    #[test]
    fn a_gap_gives_two_lines_per_side() {
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        let b = Rect::new(13.0, 0.0, 23.0, 10.0);
        let lines = cut_lines([a, b]);
        assert_eq!(lines.len(), 8);
        assert_eq!(cut_positions(&lines), 6);
    }
}
