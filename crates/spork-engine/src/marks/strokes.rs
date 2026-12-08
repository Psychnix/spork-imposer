// SPDX-License-Identifier: GPL-3.0-or-later

//! Crop, bleed and fold marks: strokes freed from neighbouring content, merged and clipped
//! (spec 7.1–7.4).

use std::collections::BTreeMap;

use spork_geom::{EPS, Point, Rect};
use spork_model::imposed::{Path, PathSeg};

/// A straight stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Seg {
    pub a: Point,
    pub b: Point,
}

impl Seg {
    fn len(self) -> f64 {
        libm::hypot(self.b.x - self.a.x, self.b.y - self.a.y)
    }

    fn at(self, t: f64) -> Point {
        Point::new(
            self.a.x + t * (self.b.x - self.a.x),
            self.a.y + t * (self.b.y - self.a.y),
        )
    }
}

/// The two strokes at a corner of `rect`: `(sx, sy)` is the corner's direction away from the
/// rectangle (−1 left/bottom, +1 right/top). The strokes run from `offset` to
/// `offset + length` beyond the corner; `shift` moves both outward.
pub(super) fn corner(
    rect: Rect,
    (sx, sy): (f64, f64),
    offset: f64,
    length: f64,
    shift: Point,
) -> [Seg; 2] {
    let cx = if sx < 0.0 { rect.x0 } else { rect.x1 };
    let cy = if sy < 0.0 { rect.y0 } else { rect.y1 };
    let (dx, dy) = (sx * shift.x, sy * shift.y);
    [
        Seg {
            a: Point::new(cx + sx * offset + dx, cy + dy),
            b: Point::new(cx + sx * (offset + length) + dx, cy + dy),
        },
        Seg {
            a: Point::new(cx + dx, cy + sy * offset + dy),
            b: Point::new(cx + dx, cy + sy * (offset + length) + dy),
        },
    ]
}

/// The parts of `seg` outside every obstacle (edges count as inside), each at least `min`
/// long.
pub(super) fn free(seg: Seg, obstacles: &[Rect], min: f64) -> Vec<Seg> {
    let mut parts = vec![(0.0, 1.0)];
    for r in obstacles {
        let Some((t0, t1)) = inside(seg, *r, EPS) else {
            continue;
        };
        parts = parts
            .into_iter()
            .flat_map(|(a, b): (f64, f64)| {
                let mut keep = Vec::with_capacity(2);
                if t0 > a {
                    keep.push((a, t0.min(b)));
                }
                if t1 < b {
                    keep.push((t1.max(a), b));
                }
                keep
            })
            .filter(|(a, b)| b > a)
            .collect();
    }
    let len = seg.len();
    parts
        .into_iter()
        .filter(|(a, b)| (b - a) * len >= min - EPS && (b - a) * len > EPS)
        .map(|(a, b)| Seg {
            a: seg.at(a),
            b: seg.at(b),
        })
        .collect()
}

/// The parameter range of `seg` inside `r` grown by `grow` (Liang–Barsky).
fn inside(seg: Seg, r: Rect, grow: f64) -> Option<(f64, f64)> {
    let r = Rect::new(r.x0 - grow, r.y0 - grow, r.x1 + grow, r.y1 + grow);
    let (dx, dy) = (seg.b.x - seg.a.x, seg.b.y - seg.a.y);
    let mut t0: f64 = 0.0;
    let mut t1: f64 = 1.0;
    for (p, q) in [
        (-dx, seg.a.x - r.x0),
        (dx, r.x1 - seg.a.x),
        (-dy, seg.a.y - r.y0),
        (dy, r.y1 - seg.a.y),
    ] {
        if p.abs() < f64::MIN_POSITIVE {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
    }
    (t0 <= t1).then_some((t0, t1))
}

/// `seg` cut to `r`; `None` if nothing is left.
pub(super) fn clip(seg: Seg, r: Rect) -> Option<Seg> {
    let (t0, t1) = inside(seg, r, 0.0)?;
    let out = Seg {
        a: seg.at(t0),
        b: seg.at(t1),
    };
    (out.len() > EPS).then_some(out)
}

/// Joins strokes on the same horizontal or vertical line that overlap or touch; other strokes
/// stay as they are. The result is sorted.
pub(super) fn merge(segs: Vec<Seg>) -> Vec<Seg> {
    // Key: axis (0 horizontal, 1 vertical) and the coordinate in 1e-6 pt.
    let mut lines: BTreeMap<(u8, i64), Vec<(f64, f64)>> = BTreeMap::new();
    let mut other = Vec::new();
    #[expect(
        clippy::cast_possible_truncation,
        reason = "sheet coordinates are small"
    )]
    let key = |v: f64| (v * 1e6).round() as i64;
    for s in segs {
        if (s.a.y - s.b.y).abs() <= EPS {
            let (a, b) = (s.a.x.min(s.b.x), s.a.x.max(s.b.x));
            lines.entry((0, key(s.a.y))).or_default().push((a, b));
        } else if (s.a.x - s.b.x).abs() <= EPS {
            let (a, b) = (s.a.y.min(s.b.y), s.a.y.max(s.b.y));
            lines.entry((1, key(s.a.x))).or_default().push((a, b));
        } else if !other.contains(&s) {
            other.push(s);
        }
    }
    let mut out = Vec::new();
    for ((axis, at), mut spans) in lines {
        #[expect(clippy::cast_precision_loss, reason = "inverse of the key above")]
        let at = at as f64 / 1e6;
        spans.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.1.total_cmp(&q.1)));
        let mut joined: Vec<(f64, f64)> = Vec::new();
        for (a, b) in spans {
            match joined.last_mut() {
                Some(last) if a <= last.1 + EPS => last.1 = last.1.max(b),
                _ => joined.push((a, b)),
            }
        }
        for (a, b) in joined {
            out.push(if axis == 0 {
                Seg {
                    a: Point::new(a, at),
                    b: Point::new(b, at),
                }
            } else {
                Seg {
                    a: Point::new(at, a),
                    b: Point::new(at, b),
                }
            });
        }
    }
    out.extend(other);
    out
}

/// The strokes as one path.
pub(super) fn path(segs: &[Seg]) -> Path {
    Path(
        segs.iter()
            .flat_map(|s| [PathSeg::MoveTo { to: s.a }, PathSeg::LineTo { to: s.b }])
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(ax: f64, ay: f64, bx: f64, by: f64) -> Seg {
        Seg {
            a: Point::new(ax, ay),
            b: Point::new(bx, by),
        }
    }

    #[test]
    fn obstacles_cut_strokes_and_short_rests_go() {
        let s = seg(0.0, 0.0, 10.0, 0.0);
        let r = Rect::new(4.0, -1.0, 6.0, 1.0);
        let parts = free(s, &[r], 1.0);
        let want = [seg(0.0, 0.0, 4.0, 0.0), seg(6.0, 0.0, 10.0, 0.0)];
        assert_eq!(parts.len(), want.len(), "{parts:?}");
        for (p, w) in parts.iter().zip(&want) {
            let near = |a: Point, b: Point| (a.x - b.x).abs() < 1e-5 && (a.y - b.y).abs() < 1e-5;
            assert!(near(p.a, w.a) && near(p.b, w.b), "{parts:?}");
        }
        assert_eq!(free(s, &[r], 5.0), []);
        // A stroke on the edge of an obstacle lies inside it.
        let edge = Rect::new(-1.0, 0.0, 20.0, 5.0);
        assert_eq!(free(s, &[edge], 0.0), []);
    }

    #[test]
    fn strokes_on_one_line_merge() {
        let merged = merge(vec![
            seg(3.0, 1.0, 6.0, 1.0),
            seg(0.0, 1.0, 3.0, 1.0),
            seg(8.0, 1.0, 9.0, 1.0),
            seg(2.0, 0.0, 2.0, 5.0),
            seg(2.0, 5.0, 2.0, 0.0),
        ]);
        assert_eq!(
            merged,
            [
                seg(0.0, 1.0, 6.0, 1.0),
                seg(8.0, 1.0, 9.0, 1.0),
                seg(2.0, 0.0, 2.0, 5.0)
            ]
        );
    }

    #[test]
    fn clipping_keeps_the_inner_part() {
        let r = Rect::new(0.0, 0.0, 10.0, 10.0);
        assert_eq!(
            clip(seg(-5.0, 5.0, 5.0, 5.0), r),
            Some(seg(0.0, 5.0, 5.0, 5.0))
        );
        assert_eq!(clip(seg(-5.0, 15.0, 5.0, 15.0), r), None);
    }
}
