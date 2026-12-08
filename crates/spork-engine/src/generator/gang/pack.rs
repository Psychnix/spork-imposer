// SPDX-License-Identifier: GPL-3.0-or-later

//! Rectangle packers for gang patterns (spec `engine-geometrie` 7h): MaxRects with best short
//! side fit and best area fit, a bottom-left skyline and a guillotine packer that splits the
//! rest into two parts as equal as possible. Every piece goes to the lower left corner of its
//! place; ties go to the lower, then the left place, then the upright piece. No randomness.

use std::cmp::Ordering;

use spork_geom::Rect;

/// Sizes closer than this count as equal, in points.
const EPS: f64 = 1e-6;

/// A packing method.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Packer {
    /// MaxRects, best short side fit.
    MaxRectsBssf,
    /// MaxRects, best area fit.
    MaxRectsBaf,
    /// Skyline, lowest top edge first.
    Skyline,
    /// Guillotine, best area fit, split into two rests as equal as possible.
    Guillotine,
    /// Blocks in strips (module `blocks`): strips side by side along x with `columns`, else
    /// stacked along y; `prefer` puts upright (`Some(false)`) or turned blocks first.
    Blocks {
        /// Strips along x.
        columns: bool,
        /// Orientation that goes first.
        prefer: Option<bool>,
    },
}

/// All packers in the order they are tried.
pub(crate) const PACKERS: [Packer; 4] = [
    Packer::MaxRectsBssf,
    Packer::MaxRectsBaf,
    Packer::Skyline,
    Packer::Guillotine,
];

/// The block packers in the order they are tried.
pub(crate) const BLOCK_PACKERS: [Packer; 6] = [
    Packer::Blocks {
        columns: true,
        prefer: None,
    },
    Packer::Blocks {
        columns: false,
        prefer: None,
    },
    Packer::Blocks {
        columns: true,
        prefer: Some(false),
    },
    Packer::Blocks {
        columns: false,
        prefer: Some(false),
    },
    Packer::Blocks {
        columns: true,
        prefer: Some(true),
    },
    Packer::Blocks {
        columns: false,
        prefer: Some(true),
    },
];

/// What one item needs: its size with spacing, whether it may turn and how many are wanted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Spec {
    /// Width with spacing.
    pub w: f64,
    /// Height with spacing.
    pub h: f64,
    /// May be turned by 90°.
    pub turnable: bool,
    /// Copies needed in all; it steers the filling.
    pub quantity: u64,
}

/// A placed piece.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Piece {
    /// Index of the item.
    pub item: usize,
    /// The rectangle it takes, with spacing.
    pub rect: Rect,
    /// Turned by 90°.
    pub turned: bool,
}

/// Compares scores lexicographically.
fn cmp(a: &[f64], b: &[f64]) -> Ordering {
    a.iter()
        .zip(b)
        .map(|(x, y)| x.total_cmp(y))
        .find(|o| o.is_ne())
        .unwrap_or(Ordering::Equal)
}

/// One sheet being filled.
pub(crate) struct Bin {
    kind: Packer,
    w: f64,
    h: f64,
    /// Free rectangles (MaxRects, guillotine).
    free: Vec<Rect>,
    /// Skyline segments `(x, y, width)` from left to right.
    sky: Vec<(f64, f64, f64)>,
}

impl Bin {
    /// An empty bin of `w` × `h`.
    pub fn new(kind: Packer, w: f64, h: f64) -> Self {
        Self {
            kind,
            w,
            h,
            free: vec![Rect::new(0.0, 0.0, w, h)],
            sky: vec![(0.0, 0.0, w)],
        }
    }

    /// Places a `w` × `h` rectangle, turned if allowed and better; the rectangle and whether
    /// it is turned, or `None` when it does not fit.
    pub fn insert(&mut self, w: f64, h: f64, turnable: bool) -> Option<(Rect, bool)> {
        let orientations: &[(f64, f64, bool)] = if turnable && (w - h).abs() > EPS {
            &[(w, h, false), (h, w, true)]
        } else {
            &[(w, h, false)]
        };
        match self.kind {
            Packer::MaxRectsBssf | Packer::MaxRectsBaf | Packer::Guillotine => {
                self.insert_free(orientations)
            }
            Packer::Skyline => self.insert_sky(orientations),
            Packer::Blocks { .. } => unreachable!("blocks are filled by the blocks module"),
        }
    }

    fn score(&self, f: Rect, w: f64, h: f64) -> [f64; 2] {
        let (dw, dh) = (f.width() - w, f.height() - h);
        match self.kind {
            Packer::MaxRectsBssf => [dw.min(dh), dw.max(dh)],
            _ => [f.width() * f.height() - w * h, dw.min(dh)],
        }
    }

    fn insert_free(&mut self, orientations: &[(f64, f64, bool)]) -> Option<(Rect, bool)> {
        let mut best: Option<([f64; 5], usize, f64, f64, bool)> = None;
        for (k, f) in self.free.iter().enumerate() {
            for &(w, h, turned) in orientations {
                if w <= f.width() + EPS && h <= f.height() + EPS {
                    let [a, b] = self.score(*f, w, h);
                    let s = [a, b, f.y0, f.x0, f64::from(u8::from(turned))];
                    if best.as_ref().is_none_or(|(t, ..)| cmp(&s, t).is_lt()) {
                        best = Some((s, k, w, h, turned));
                    }
                }
            }
        }
        let (_, k, w, h, turned) = best?;
        let f = self.free[k];
        let r = Rect::new(f.x0, f.y0, f.x0 + w, f.y0 + h);
        if self.kind == Packer::Guillotine {
            self.free.remove(k);
            // Split so that the two rests come out as equal as possible.
            let (right, top) = if w * (f.height() - h) <= (f.width() - w) * h {
                (
                    Rect::new(r.x1, f.y0, f.x1, r.y1),
                    Rect::new(f.x0, r.y1, f.x1, f.y1),
                )
            } else {
                (
                    Rect::new(r.x1, f.y0, f.x1, f.y1),
                    Rect::new(f.x0, r.y1, r.x1, f.y1),
                )
            };
            for rest in [right, top] {
                if rest.width() > EPS && rest.height() > EPS {
                    self.free.push(rest);
                }
            }
        } else {
            self.split_free(r);
        }
        Some((r, turned))
    }

    /// MaxRects: cuts `r` out of every free rectangle and keeps the maximal rests.
    fn split_free(&mut self, r: Rect) {
        let mut next = Vec::with_capacity(self.free.len() + 4);
        for f in &self.free {
            let apart = r.x0 >= f.x1 - EPS
                || r.x1 <= f.x0 + EPS
                || r.y0 >= f.y1 - EPS
                || r.y1 <= f.y0 + EPS;
            if apart {
                next.push(*f);
                continue;
            }
            if r.x0 > f.x0 + EPS {
                next.push(Rect::new(f.x0, f.y0, r.x0, f.y1));
            }
            if r.x1 < f.x1 - EPS {
                next.push(Rect::new(r.x1, f.y0, f.x1, f.y1));
            }
            if r.y0 > f.y0 + EPS {
                next.push(Rect::new(f.x0, f.y0, f.x1, r.y0));
            }
            if r.y1 < f.y1 - EPS {
                next.push(Rect::new(f.x0, r.y1, f.x1, f.y1));
            }
        }
        // Drop rests inside others; of two equal ones the first stays.
        let inside = |a: &Rect, b: &Rect| {
            a.x0 >= b.x0 - EPS && a.y0 >= b.y0 - EPS && a.x1 <= b.x1 + EPS && a.y1 <= b.y1 + EPS
        };
        let keep: Vec<bool> = (0..next.len())
            .map(|i| {
                !(0..next.len()).any(|j| {
                    j != i && inside(&next[i], &next[j]) && (j < i || !inside(&next[j], &next[i]))
                })
            })
            .collect();
        self.free = next
            .into_iter()
            .zip(keep)
            .filter_map(|(f, k)| k.then_some(f))
            .collect();
    }

    fn insert_sky(&mut self, orientations: &[(f64, f64, bool)]) -> Option<(Rect, bool)> {
        let mut best: Option<([f64; 3], f64, f64, f64, f64, bool)> = None;
        for i in 0..self.sky.len() {
            let x = self.sky[i].0;
            for &(w, h, turned) in orientations {
                if x + w > self.w + EPS {
                    continue;
                }
                // The piece rests on the highest segment under it.
                let mut y: f64 = 0.0;
                for &(sx, sy, sw) in &self.sky[i..] {
                    if sx >= x + w - EPS {
                        break;
                    }
                    y = y.max(sy);
                    if sx + sw >= x + w - EPS {
                        break;
                    }
                }
                if y + h > self.h + EPS {
                    continue;
                }
                let s = [y + h, x, f64::from(u8::from(turned))];
                if best.as_ref().is_none_or(|(t, ..)| cmp(&s, t).is_lt()) {
                    best = Some((s, x, y, w, h, turned));
                }
            }
        }
        let (_, x, y, w, h, turned) = best?;
        let (x1, top) = (x + w, y + h);
        let mut next: Vec<(f64, f64, f64)> = Vec::with_capacity(self.sky.len() + 2);
        for &(sx, sy, sw) in &self.sky {
            let end = sx + sw;
            if end <= x + EPS || sx >= x1 - EPS {
                next.push((sx, sy, sw));
                continue;
            }
            if sx < x - EPS {
                next.push((sx, sy, x - sx));
            }
            if end > x1 + EPS {
                next.push((x1, sy, end - x1));
            }
        }
        next.push((x, top, w));
        next.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut merged: Vec<(f64, f64, f64)> = Vec::with_capacity(next.len());
        for s in next {
            match merged.last_mut() {
                Some(last) if (last.1 - s.1).abs() <= EPS => last.2 = s.0 + s.2 - last.0,
                _ => merged.push(s),
            }
        }
        self.sky = merged;
        Some((Rect::new(x, y, x1, top), turned))
    }
}

/// Fills a `w` × `h` sheet with `packer`: first up to `want[i]` pieces of each item in `order`,
/// each until the first piece that does not fit; then, while anything fits, the item with
/// `want > 0` and the largest quantity ÷ (pieces + 1).
pub(crate) fn fill(
    packer: Packer,
    (w, h): (f64, f64),
    specs: &[Spec],
    order: &[usize],
    want: &[u32],
) -> Vec<Piece> {
    if let Packer::Blocks { columns, prefer } = packer {
        return super::blocks::fill(columns, prefer, (w, h), specs, order, want);
    }
    let mut bin = Bin::new(packer, w, h);
    let mut pieces = Vec::new();
    let mut count = vec![0u32; specs.len()];
    for &i in order {
        let s = specs[i];
        for _ in 0..want[i] {
            match bin.insert(s.w, s.h, s.turnable) {
                Some((rect, turned)) => {
                    pieces.push(Piece {
                        item: i,
                        rect,
                        turned,
                    });
                    count[i] += 1;
                }
                None => break,
            }
        }
    }
    let mut open: Vec<usize> = order.iter().copied().filter(|&i| want[i] > 0).collect();
    while !open.is_empty() {
        // The item that is shortest of its quantity; ties go to the earlier one in the order.
        let (k, &i) = open
            .iter()
            .enumerate()
            .reduce(|a, b| {
                let ratio = |i: usize| specs[i].quantity as f64 / f64::from(count[i] + 1);
                if ratio(*b.1) > ratio(*a.1) { b } else { a }
            })
            .expect("open is not empty");
        let s = specs[i];
        match bin.insert(s.w, s.h, s.turnable) {
            Some((rect, turned)) => {
                pieces.push(Piece {
                    item: i,
                    rect,
                    turned,
                });
                count[i] += 1;
            }
            None => {
                open.remove(k);
            }
        }
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlap(a: Rect, b: Rect) -> bool {
        a.x0 < b.x1 - EPS && b.x0 < a.x1 - EPS && a.y0 < b.y1 - EPS && b.y0 < a.y1 - EPS
    }

    fn assert_valid(pieces: &[Piece], specs: &[Spec], (w, h): (f64, f64)) {
        for (n, p) in pieces.iter().enumerate() {
            let s = specs[p.item];
            let (pw, ph) = if p.turned { (s.h, s.w) } else { (s.w, s.h) };
            assert!((p.rect.width() - pw).abs() < EPS && (p.rect.height() - ph).abs() < EPS);
            assert!(p.rect.x0 >= -EPS && p.rect.y0 >= -EPS);
            assert!(p.rect.x1 <= w + EPS && p.rect.y1 <= h + EPS);
            assert!(!p.turned || s.turnable);
            for q in &pieces[n + 1..] {
                assert!(!overlap(p.rect, q.rect), "{p:?} overlaps {q:?}");
            }
        }
    }

    fn spec(w: f64, h: f64, quantity: u64) -> Spec {
        Spec {
            w,
            h,
            turnable: true,
            quantity,
        }
    }

    #[test]
    fn every_packer_fills_a_grid_exactly() {
        // 4 × 3 pieces of 100 × 50 fill 400 × 150.
        let specs = [spec(100.0, 50.0, 12)];
        for packer in PACKERS {
            let pieces = fill(packer, (400.0, 150.0), &specs, &[0], &[u32::MAX]);
            assert_eq!(pieces.len(), 12, "{packer:?}");
            assert_valid(&pieces, &specs, (400.0, 150.0));
        }
    }

    #[test]
    fn a_turned_piece_uses_the_rest() {
        // 250 × 100 on 350 × 250: two upright pieces stacked, a turned one beside them.
        let specs = [spec(250.0, 100.0, 3)];
        for packer in [
            Packer::MaxRectsBssf,
            Packer::MaxRectsBaf,
            Packer::Guillotine,
        ] {
            let pieces = fill(packer, (350.0, 250.0), &specs, &[0], &[u32::MAX]);
            assert_eq!(pieces.len(), 3, "{packer:?}");
            assert_eq!(pieces.iter().filter(|p| p.turned).count(), 1);
            assert_valid(&pieces, &specs, (350.0, 250.0));
        }
    }

    #[test]
    fn a_fixed_piece_stays_upright() {
        let mut s = spec(250.0, 100.0, 3);
        s.turnable = false;
        for packer in PACKERS {
            let pieces = fill(packer, (350.0, 250.0), &[s], &[0], &[u32::MAX]);
            assert_eq!(pieces.len(), 2, "{packer:?}");
            assert!(pieces.iter().all(|p| !p.turned));
        }
    }

    #[test]
    fn wanted_pieces_come_first_then_the_shortest_item_fills_up() {
        // Room for 8 pieces of 100 × 100. A wants 2, B wants 1; filling up favours A (needs
        // 3000) over B (needs 1000) three to one.
        let specs = [spec(100.0, 100.0, 3000), spec(100.0, 100.0, 1000)];
        let pieces = fill(
            Packer::MaxRectsBssf,
            (400.0, 200.0),
            &specs,
            &[0, 1],
            &[2, 1],
        );
        let a = pieces.iter().filter(|p| p.item == 0).count();
        assert_eq!((a, pieces.len() - a), (6, 2));
        assert_valid(&pieces, &specs, (400.0, 200.0));
    }

    #[test]
    fn mixed_sizes_never_overlap() {
        let specs = [
            spec(90.0, 50.0, 500),
            spec(148.0, 105.0, 200),
            spec(210.0, 99.0, 300),
            spec(60.0, 60.0, 900),
        ];
        for packer in PACKERS {
            let pieces = fill(packer, (900.0, 640.0), &specs, &[2, 1, 0, 3], &[2, 3, 4, 5]);
            assert!(pieces.len() >= 14, "{packer:?}: {}", pieces.len());
            assert_valid(&pieces, &specs, (900.0, 640.0));
        }
    }

    #[test]
    fn guillotine_patterns_can_be_cut() {
        let specs = [
            spec(90.0, 50.0, 500),
            spec(148.0, 105.0, 200),
            spec(210.0, 99.0, 300),
        ];
        let pieces = fill(
            Packer::Guillotine,
            (900.0, 640.0),
            &specs,
            &[2, 1, 0],
            &[3, 3, 3],
        );
        let rects: Vec<Rect> = pieces.iter().map(|p| p.rect).collect();
        assert!(crate::cutplan::plan(Rect::new(0.0, 0.0, 900.0, 640.0), &rects).is_ok());
    }
}
