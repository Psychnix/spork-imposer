// SPDX-License-Identifier: GPL-3.0-or-later

//! Block arrangement of gang patterns (spec `engine-geometrie` 7h): strips side by side across
//! the sheet, blocks stacked in each strip, and in each block a grid of one item in one
//! orientation. Three stages of guillotine cuts take the pieces apart: the strips, the rows of
//! each strip, the pieces of each row. No randomness.

use spork_geom::Rect;

use super::pack::{Piece, Spec};

/// Sizes closer than this count as equal, in points.
const EPS: f64 = 1e-6;

/// A strip: left edge, width, the height its blocks take, and its last block.
struct Strip {
    x: f64,
    w: f64,
    top: f64,
    last: usize,
}

/// A block: a grid of `cols` × `rows` pieces of one item in one orientation.
struct Block {
    item: usize,
    turned: bool,
    x: f64,
    y: f64,
    cols: u32,
    rows: u32,
    pw: f64,
    ph: f64,
}

/// Where a new block goes: at the end of a strip, or into a new strip.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Strip(usize),
    New,
}

/// A block that could be placed.
struct Candidate {
    place: Place,
    turned: bool,
    pw: f64,
    ph: f64,
    cols: u32,
    rows: u32,
}

impl Candidate {
    fn pieces(&self) -> u64 {
        u64::from(self.cols) * u64::from(self.rows)
    }
}

/// How many `unit`s fit into `len`.
fn fit(len: f64, unit: f64) -> u32 {
    if unit <= EPS {
        return 0;
    }
    let n = libm::floor((len + EPS) / unit);
    if n < 1.0 {
        0
    } else if n >= f64::from(u32::MAX) {
        u32::MAX
    } else {
        n as u32
    }
}

/// ⌈`n` ÷ `d`⌉, at most `u32::MAX`.
fn ceil_div(n: u64, d: u32) -> u32 {
    u32::try_from(n.div_ceil(u64::from(d.max(1)))).unwrap_or(u32::MAX)
}

/// The orientations of an item: upright, then turned if it may turn and is not square.
fn orientations(s: &Spec) -> Vec<(f64, f64, bool)> {
    let mut out = vec![(s.w, s.h, false)];
    if s.turnable && (s.w - s.h).abs() > EPS {
        out.push((s.h, s.w, true));
    }
    out
}

/// A sheet being filled with strips along x.
struct Sheet<'a> {
    w: f64,
    h: f64,
    specs: &'a [Spec],
    /// Orientation that goes first: turned with `Some(true)`; `None` for none.
    prefer: Option<bool>,
    strips: Vec<Strip>,
    /// Right edge of the last strip.
    end: f64,
    blocks: Vec<Block>,
}

impl Sheet<'_> {
    /// Blocks of item `i` for `n` more pieces: below the blocks of each strip, as wide as the
    /// strip allows, then a new strip of full height; each as few rows and columns as give `n`
    /// pieces or as many as fit.
    fn candidates(&self, i: usize, n: u64) -> Vec<Candidate> {
        let mut out = Vec::new();
        let turns = orientations(&self.specs[i]);
        for (k, s) in self.strips.iter().enumerate() {
            for &(pw, ph, turned) in &turns {
                let (cols, room) = (fit(s.w, pw), fit(self.h - s.top, ph));
                if cols > 0 && room > 0 {
                    out.push(Candidate {
                        place: Place::Strip(k),
                        turned,
                        pw,
                        ph,
                        cols,
                        rows: room.min(ceil_div(n, cols)),
                    });
                }
            }
        }
        for &(pw, ph, turned) in &turns {
            let (room, wide) = (fit(self.h, ph), fit(self.w - self.end, pw));
            if room > 0 && wide > 0 {
                let cols = wide.min(ceil_div(n, room));
                out.push(Candidate {
                    place: Place::New,
                    turned,
                    pw,
                    ph,
                    cols,
                    rows: room.min(ceil_div(n, cols)),
                });
            }
        }
        out
    }

    fn place(&mut self, item: usize, c: &Candidate) {
        let index = self.blocks.len();
        let height = f64::from(c.rows) * c.ph;
        let (x, y) = match c.place {
            Place::Strip(k) => {
                let s = &mut self.strips[k];
                let at = (s.x, s.top);
                s.top += height;
                s.last = index;
                at
            }
            Place::New => {
                let w = f64::from(c.cols) * c.pw;
                self.strips.push(Strip {
                    x: self.end,
                    w,
                    top: height,
                    last: index,
                });
                let at = (self.end, 0.0);
                self.end += w;
                at
            }
        };
        self.blocks.push(Block {
            item,
            turned: c.turned,
            x,
            y,
            cols: c.cols,
            rows: c.rows,
            pw: c.pw,
            ph: c.ph,
        });
    }

    /// Whether `c` has the preferred orientation; with no preference every one has.
    fn preferred(&self, c: &Candidate) -> bool {
        self.prefer.is_none_or(|t| c.turned == t)
    }

    /// Up to `n` pieces of item `i`: each time the block of the preferred orientation that
    /// gives most of the missing pieces, then one in a strip that exists, then the one with
    /// more pieces; the first on a tie.
    fn want(&mut self, i: usize, n: u64) {
        let mut placed = 0;
        while placed < n {
            let missing = n - placed;
            let key = |c: &Candidate| {
                (
                    self.preferred(c),
                    c.pieces().min(missing),
                    c.place != Place::New,
                    c.pieces(),
                )
            };
            let best = self
                .candidates(i, missing)
                .into_iter()
                .enumerate()
                .max_by(|(ia, a), (ib, b)| key(a).cmp(&key(b)).then(ib.cmp(ia)));
            let Some((_, c)) = best else {
                return;
            };
            placed += c.pieces();
            self.place(i, &c);
        }
    }

    /// One row more of item `i`, the pieces it adds: below a block of the item that ends a
    /// strip (the first such strip), else a new row in a strip, else a new strip one column
    /// wide and of full height. Of the new ones the preferred orientation wins, then the most
    /// pieces, then the first. `None` when nothing fits.
    fn grow(&mut self, i: usize) -> Option<u64> {
        let Self {
            h, strips, blocks, ..
        } = self;
        for s in strips.iter_mut() {
            let b = &mut blocks[s.last];
            if b.item == i && s.top + b.ph <= *h + EPS {
                b.rows += 1;
                s.top += b.ph;
                return Some(u64::from(b.cols));
            }
        }
        let more = |a: &Candidate, b: &Candidate| {
            (self.preferred(a), a.pieces()).cmp(&(self.preferred(b), b.pieces()))
        };
        let row = self
            .candidates(i, 1)
            .into_iter()
            .filter(|c| c.place != Place::New)
            .enumerate()
            .max_by(|(ia, a), (ib, b)| more(a, b).then(ib.cmp(ia)))
            .map(|(_, c)| c);
        let column = || {
            orientations(&self.specs[i])
                .into_iter()
                .filter(|&(pw, _, _)| fit(self.w - self.end, pw) > 0)
                .map(|(pw, ph, turned)| Candidate {
                    place: Place::New,
                    turned,
                    pw,
                    ph,
                    cols: 1,
                    rows: fit(self.h, ph),
                })
                .filter(|c| c.rows > 0)
                .enumerate()
                .max_by(|(ia, a), (ib, b)| more(a, b).then(ib.cmp(ia)))
                .map(|(_, c)| c)
        };
        let c = row.or_else(column)?;
        self.place(i, &c);
        Some(c.pieces())
    }

    fn pieces(&self) -> Vec<Piece> {
        let mut out = Vec::new();
        for b in &self.blocks {
            for r in 0..b.rows {
                for c in 0..b.cols {
                    let x = b.x + f64::from(c) * b.pw;
                    let y = b.y + f64::from(r) * b.ph;
                    out.push(Piece {
                        item: b.item,
                        rect: Rect::new(x, y, x + b.pw, y + b.ph),
                        turned: b.turned,
                    });
                }
            }
        }
        out
    }
}

/// Fills a `w` × `h` sheet in blocks, the strips side by side along x with `columns`, else
/// stacked along y; blocks of the orientation `prefer` go first (turned with `Some(true)`).
/// First up to `want[i]` pieces of each item in `order`; then, while anything fits, a row
/// more of the item with `want > 0` and the largest quantity ÷ (pieces + 1).
pub(crate) fn fill(
    columns: bool,
    prefer: Option<bool>,
    (w, h): (f64, f64),
    specs: &[Spec],
    order: &[usize],
    want: &[u32],
) -> Vec<Piece> {
    if columns {
        return fill_columns(prefer, (w, h), specs, order, want);
    }
    let flipped: Vec<Spec> = specs
        .iter()
        .map(|s| Spec {
            w: s.h,
            h: s.w,
            ..*s
        })
        .collect();
    fill_columns(prefer, (h, w), &flipped, order, want)
        .into_iter()
        .map(|p| Piece {
            rect: Rect::new(p.rect.y0, p.rect.x0, p.rect.y1, p.rect.x1),
            ..p
        })
        .collect()
}

fn fill_columns(
    prefer: Option<bool>,
    (w, h): (f64, f64),
    specs: &[Spec],
    order: &[usize],
    want: &[u32],
) -> Vec<Piece> {
    let mut sheet = Sheet {
        w,
        h,
        specs,
        prefer,
        strips: Vec::new(),
        end: 0.0,
        blocks: Vec::new(),
    };
    let mut count = vec![0u64; specs.len()];
    for &i in order {
        if want[i] > 0 {
            sheet.want(i, u64::from(want[i]));
        }
    }
    for b in &sheet.blocks {
        count[b.item] += u64::from(b.cols) * u64::from(b.rows);
    }
    let mut open: Vec<usize> = order.iter().copied().filter(|&i| want[i] > 0).collect();
    while !open.is_empty() {
        // The item that is shortest of its quantity; ties go to the earlier one in the order.
        let ratio = |i: usize| specs[i].quantity as f64 / (count[i] + 1) as f64;
        let (k, i) = open
            .iter()
            .copied()
            .enumerate()
            .reduce(|a, b| if ratio(b.1) > ratio(a.1) { b } else { a })
            .expect("open is not empty");
        match sheet.grow(i) {
            Some(added) => count[i] += added,
            None => {
                open.remove(k);
            }
        }
    }
    sheet.pieces()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(w: f64, h: f64, quantity: u64) -> Spec {
        Spec {
            w,
            h,
            turnable: true,
            quantity,
        }
    }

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

    #[test]
    fn one_item_fills_the_sheet_in_blocks() {
        // 100 × 60 on 450 × 320: turned 7 × 3 = 21 beats upright 4 × 5 = 20. On 460 × 320 the
        // upright grid leaves 60 for a turned column of 3, 23 in all; only the variant that
        // takes upright blocks first finds it.
        let specs = [spec(100.0, 60.0, 1000)];
        let fill_one = |prefer, w| fill(true, prefer, (w, 320.0), &specs, &[0], &[u32::MAX]);
        let pieces = fill_one(None, 450.0);
        assert_eq!(pieces.len(), 21);
        assert!(pieces.iter().all(|p| p.turned));
        assert_eq!(fill_one(Some(false), 450.0).len(), 20);
        assert_eq!(fill_one(None, 460.0).len(), 21);
        let pieces = fill_one(Some(false), 460.0);
        assert_eq!(pieces.len(), 23);
        assert_eq!(pieces.iter().filter(|p| p.turned).count(), 3);
        assert_valid(&pieces, &specs, (460.0, 320.0));
    }

    #[test]
    fn each_item_gets_one_block() {
        // A wants 4, B wants 2 on 400 × 200: A takes a strip of 2 × 2, B a strip beside it.
        let specs = [spec(100.0, 100.0, 4000), spec(80.0, 50.0, 2000)];
        let pieces = fill(true, None, (400.0, 200.0), &specs, &[0, 1], &[4, 2]);
        assert_valid(&pieces, &specs, (400.0, 200.0));
        // The first block: A as 2 × 2 at the left edge; the second: B in a strip beside it.
        assert!(
            pieces[..4]
                .iter()
                .all(|p| p.item == 0 && p.rect.x1 <= 200.0 + EPS)
        );
        assert!(
            pieces[4..6]
                .iter()
                .all(|p| p.item == 1 && p.rect.x0 >= 200.0 - EPS)
        );
        assert!((pieces[4].rect.x0 - pieces[5].rect.x0).abs() < EPS);
    }

    #[test]
    fn rows_stack_the_strips_along_y() {
        let specs = [spec(100.0, 60.0, 1000), spec(50.0, 40.0, 500)];
        let pieces = fill(false, None, (450.0, 320.0), &specs, &[0, 1], &[8, 4]);
        assert_valid(&pieces, &specs, (450.0, 320.0));
        assert!(pieces.iter().any(|p| p.item == 0 && p.rect.x0.abs() < EPS));
    }

    #[test]
    fn a_fixed_item_stays_upright() {
        let mut s = spec(250.0, 100.0, 3);
        s.turnable = false;
        for columns in [true, false] {
            for prefer in [None, Some(false), Some(true)] {
                let pieces = fill(columns, prefer, (350.0, 250.0), &[s], &[0], &[u32::MAX]);
                assert_eq!(pieces.len(), 2);
                assert!(pieces.iter().all(|p| !p.turned));
            }
        }
    }
}
