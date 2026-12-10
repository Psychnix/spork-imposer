// SPDX-License-Identifier: GPL-3.0-or-later

//! Tiling (plan 5.10, spec `engine-geometrie` 7i): every page of the layout is a poster, split
//! into tiles of one sheet each, with overlap strips, a glue edge, alignment marks and labels.

use spork_geom::{Edge, Insets, Point, Quadrant, Rect, Size};
use spork_model::common::Axis;
use spork_model::imposed::{MarkGeom, MarkOrigin, Path, PathSeg, PlacedMark, Stroke, TextRun};
use spork_model::job::ScaleMode;
use spork_model::layout::{BleedSpec, TileSize};
use spork_model::marks::MarkColor;
use spork_model::{Issue, IssueCode, IssueLoc, LayoutId};

use super::nup::fill_of;
use super::{Context, GenSheet, Generated};
use crate::form::{Block, BlockSlot, Slot};
use crate::page::{clip_rect, turn_insets};

/// Points per millimetre.
const MM: f64 = 72.0 / 25.4;
/// Room kept free below each tile for its label.
const LABEL_BAND: f64 = 5.0 * MM;
/// Baseline of the label below the tile with its bleed.
const LABEL_DROP: f64 = 3.5 * MM;
/// Size of the label in points.
const LABEL_SIZE: f64 = 8.0;
/// Font of the label.
const LABEL_FONT: &str = "Inter";
/// Longest alignment mark.
const TICK: f64 = 5.0 * MM;
/// Line width of the alignment marks in points.
const TICK_WIDTH: f64 = 0.25;
/// At most this many tiles along one axis.
const MAX_TILES: usize = 1000;
/// Tolerance for fitting.
const EPS: f64 = 1e-6;

/// Settings of a tiling layout.
pub(crate) struct Params {
    /// Overlap strip in points.
    pub overlap: f64,
    /// Edge of each tile that carries the glue strip.
    pub glue_edge: Option<Edge>,
    /// Order of the tiles.
    pub order: Axis,
    /// How the cells share an axis.
    pub size: TileSize,
    /// Print labels.
    pub labels: bool,
    /// Print alignment marks.
    pub align_marks: bool,
}

/// What a tile shows of its poster.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Tile {
    /// Lower left corner of the tile's trim in the trimmed, scaled page (y up).
    pub origin: Point,
    /// Scale of the page.
    pub scale: (f64, f64),
    /// Bleed per page edge.
    pub bleed: Insets,
    /// Overlap strips inside the trim, per page edge.
    pub strips: Insets,
    /// Row from the top, from 0.
    pub row: u32,
    /// Column from the left, from 0.
    pub col: u32,
    /// Position in the order of the poster's tiles, from 0.
    pub index: u32,
    /// Tiles of the poster.
    pub count: u32,
    /// Number of the poster in the layout, from 1, when the layout has several.
    pub poster: Option<u32>,
    /// Print the label.
    pub label: bool,
    /// Print alignment marks.
    pub align: bool,
}

/// One axis of a poster.
struct Line {
    /// Length of the poster.
    len: f64,
    /// Room for a tile with its bleed.
    room: f64,
    /// Bleed at the first and the last poster edge.
    edges: (f64, f64),
    /// Bleed at inner cut edges.
    inner: f64,
    /// Overlap a tile shows towards the previous and towards the next tile.
    strips: (f64, f64),
}

impl Line {
    /// What tile `k` of `n` takes beyond its cell before and after it.
    fn reach(&self, k: usize, n: usize) -> (f64, f64) {
        let near = if k == 0 {
            self.edges.0
        } else {
            self.strips.0 + self.inner
        };
        let far = if k + 1 == n {
            self.edges.1
        } else {
            self.strips.1 + self.inner
        };
        (near, far)
    }

    /// The cell lengths, or `None` when no count up to the limit fits.
    fn cells(&self, size: TileSize) -> Option<Vec<f64>> {
        match size {
            TileSize::Equal => (1..=MAX_TILES).find_map(|n| {
                let cell = self.len / n as f64;
                (0..n)
                    .all(|k| {
                        let (a, b) = self.reach(k, n);
                        cell + a + b <= self.room + EPS
                    })
                    .then(|| vec![cell; n])
            }),
            TileSize::SmallerEdges => {
                let mut out = Vec::new();
                let mut done = 0.0;
                while out.len() < MAX_TILES {
                    let near = if out.is_empty() {
                        self.edges.0
                    } else {
                        self.strips.0 + self.inner
                    };
                    let rest = self.len - done;
                    if rest + near + self.edges.1 <= self.room + EPS {
                        out.push(rest);
                        return Some(out);
                    }
                    let cell = self.room - near - self.strips.1 - self.inner;
                    if cell <= EPS {
                        return None;
                    }
                    out.push(cell);
                    done += cell;
                }
                None
            }
        }
    }
}

/// Lays out the tiles of every page.
pub(crate) fn generate(ctx: &Context<'_>, p: &Params, issues: &mut Vec<Issue>) -> Generated {
    let loc = || IssueLoc::Layout { id: ctx.layout.id };
    let Some(room) = ctx.room((0.0, 0.0)) else {
        issues.push(
            Issue::new(IssueCode::InvalidValue, loc())
                .arg("field", "sheet.size")
                .arg("value", "auto"),
        );
        return Generated::default();
    };
    let band = if p.labels { LABEL_BAND } else { 0.0 };
    let room = Size::new(room.w, (room.h - band).max(0.0));
    let o = p.overlap.max(0.0);
    let col_strips = match p.glue_edge {
        Some(Edge::Left) => (o, 0.0),
        Some(Edge::Right) => (0.0, o),
        _ => (o, o),
    };
    let row_strips = match p.glue_edge {
        Some(Edge::Top) => (o, 0.0),
        Some(Edge::Bottom) => (0.0, o),
        _ => (o, o),
    };
    let several = ctx.assigned.len() > 1;
    let mut out = Generated::default();
    for (n, &pos) in ctx.assigned.iter().enumerate() {
        let page = &ctx.pages[pos];
        let Some(trim) = page.trim_size() else {
            continue;
        };
        let scale = match page.adjust.scale {
            ScaleMode::Percent { x, y } => (x / 100.0, y / 100.0),
            _ => (1.0, 1.0),
        };
        let poster = Size::new(trim.w * scale.0, trim.h * scale.1);
        let b = page.frame(trim).bleed;
        let bleed = Insets {
            left: b.left * scale.0,
            right: b.right * scale.0,
            top: b.top * scale.1,
            bottom: b.bottom * scale.1,
        };
        let inner = bleed.left.max(bleed.right).max(bleed.top).max(bleed.bottom);
        // Upright and turned (head to the right); fewer tiles win, upright on a tie.
        let grid = [Quadrant::R0, Quadrant::R90]
            .into_iter()
            .filter_map(|turn| {
                let r = turn.inverse().rotate_size(room);
                let cols = Line {
                    len: poster.w,
                    room: r.w,
                    edges: (bleed.left, bleed.right),
                    inner,
                    strips: col_strips,
                }
                .cells(p.size)?;
                let rows = Line {
                    len: poster.h,
                    room: r.h,
                    edges: (bleed.top, bleed.bottom),
                    inner,
                    strips: row_strips,
                }
                .cells(p.size)?;
                Some((turn, cols, rows))
            })
            .min_by_key(|(_, cols, rows)| cols.len() * rows.len());
        let Some((turn, cols, rows)) = grid else {
            issues.push(Issue::new(IssueCode::SheetTooSmall, loc()));
            continue;
        };
        let (nc, nr) = (cols.len(), rows.len());
        let cells: Vec<(usize, usize)> = match p.order {
            Axis::Rows => (0..nr).flat_map(|r| (0..nc).map(move |c| (r, c))).collect(),
            Axis::Cols => (0..nc).flat_map(|c| (0..nr).map(move |r| (r, c))).collect(),
        };
        for (index, &(r, c)) in cells.iter().enumerate() {
            let x0: f64 = cols[..c].iter().sum();
            let top = poster.h - rows[..r].iter().sum::<f64>();
            let cell = Rect::new(x0, top - rows[r], x0 + cols[c], top);
            let strips = Insets {
                left: if c > 0 { col_strips.0 } else { 0.0 },
                right: if c + 1 < nc { col_strips.1 } else { 0.0 },
                top: if r > 0 { row_strips.0 } else { 0.0 },
                bottom: if r + 1 < nr { row_strips.1 } else { 0.0 },
            };
            let edge_bleed = Insets {
                left: if c == 0 { bleed.left } else { inner },
                right: if c + 1 == nc { bleed.right } else { inner },
                top: if r == 0 { bleed.top } else { inner },
                bottom: if r + 1 == nr { bleed.bottom } else { inner },
            };
            let trim_page = Size::new(
                cell.width() + strips.left + strips.right,
                cell.height() + strips.top + strips.bottom,
            );
            let trim_sheet = turn.rotate_size(trim_page);
            let around = turn_insets(edge_bleed, turn);
            let at = Point::new(around.left, band + around.bottom);
            let mut slot = BlockSlot::new(
                Rect::from_origin_size(at, trim_sheet),
                turn,
                BleedSpec::default(),
            );
            slot.tile = Some(Tile {
                origin: Point::new(cell.x0 - strips.left, cell.y0 - strips.bottom),
                scale,
                bleed: edge_bleed,
                strips,
                row: r as u32,
                col: c as u32,
                index: index as u32,
                count: cells.len() as u32,
                poster: several.then_some(n as u32 + 1),
                label: p.labels,
                align: p.align_marks,
            });
            out.blocks.push(Block {
                size: Size::new(
                    around.left + trim_sheet.w + around.right,
                    band + around.bottom + trim_sheet.h + around.top,
                ),
                slots: vec![slot],
                folds: Vec::new(),
                absolute: false,
                split_gap: (0.0, 0.0),
                pieces: Vec::new(),
            });
            out.sheets.push(GenSheet {
                block: out.blocks.len() - 1,
                front: vec![fill_of(ctx, pos)],
                back: Vec::new(),
                yield_per_sheet: 1,
                copies: None,
            });
        }
    }
    out
}

/// The label of the tile in row `row` and column `col`: the row as letters (A … Z, AA …), the
/// column as a number from 1.
pub(crate) fn label(row: u32, col: u32) -> String {
    let mut letters = Vec::new();
    let mut n = row + 1;
    while n > 0 {
        n -= 1;
        letters.push(char::from(b'A' + (n % 26) as u8));
        n /= 26;
    }
    letters.iter().rev().collect::<String>() + &(col + 1).to_string()
}

/// The alignment marks and the label of a tile on the sheet; with a free rotation they turn
/// with the tile about the centre of its trim.
pub(crate) fn marks(layout: LayoutId, slot: &Slot, tile: &Tile) -> Vec<PlacedMark> {
    let about = slot.free_turn();
    let mark = |geom: MarkGeom| PlacedMark {
        origin: MarkOrigin::Tiling { layout },
        layer: None,
        overprint: false,
        above_content: true,
        knockout: None,
        clip: None,
        geom,
        variable: false,
        crop: false,
        bounds: None,
    };
    let color = MarkColor::Registration { tint: 1.0 };
    let t = slot.trim;
    let mut out = Vec::new();
    if tile.align {
        let s = turn_insets(tile.strips, slot.turn);
        let cell = Rect::new(t.x0 + s.left, t.y0 + s.bottom, t.x1 - s.right, t.y1 - s.top);
        let mut segs = Vec::new();
        for edge in [Edge::Left, Edge::Bottom, Edge::Right, Edge::Top] {
            let strip = match edge {
                Edge::Left => s.left,
                Edge::Bottom => s.bottom,
                Edge::Right => s.right,
                Edge::Top => s.top,
            };
            if strip <= EPS {
                continue;
            }
            let len = strip.min(TICK);
            for f in [1.0 / 6.0, 0.5, 5.0 / 6.0] {
                let x = cell.x0 + f * cell.width();
                let y = cell.y0 + f * cell.height();
                let (from, to) = match edge {
                    Edge::Left => (Point::new(cell.x0, y), Point::new(cell.x0 - len, y)),
                    Edge::Right => (Point::new(cell.x1, y), Point::new(cell.x1 + len, y)),
                    Edge::Bottom => (Point::new(x, cell.y0), Point::new(x, cell.y0 - len)),
                    Edge::Top => (Point::new(x, cell.y1), Point::new(x, cell.y1 + len)),
                };
                segs.push(PathSeg::MoveTo { to: from });
                segs.push(PathSeg::LineTo { to });
            }
        }
        if !segs.is_empty() {
            let path = Path(segs);
            out.push(mark(MarkGeom::Path {
                path: match about {
                    Some(t) => path.transformed(t),
                    None => path,
                },
                stroke: Some(Stroke {
                    width: TICK_WIDTH,
                    dash: Vec::new(),
                }),
                fill: false,
                color: color.clone(),
            }));
        }
    }
    if tile.label {
        let extent = clip_rect(t, turn_insets(tile.bleed, slot.turn));
        let ctm = spork_geom::Transform::translate(extent.x0, extent.y0 - LABEL_DROP);
        let name = label(tile.row, tile.col);
        let text = match tile.poster {
            Some(n) => format!("{n} · {name}"),
            None => name,
        };
        out.push(mark(MarkGeom::Text {
            runs: vec![TextRun {
                text,
                origin: Point::new(0.0, 0.0),
            }],
            font: LABEL_FONT.to_owned(),
            size: LABEL_SIZE,
            color,
            ctm: about.map_or(ctm, |t| ctm.then(t)),
        }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(len: f64, room: f64, edges: f64, inner: f64, strips: (f64, f64)) -> Line {
        Line {
            len,
            room,
            edges: (edges, edges),
            inner,
            strips,
        }
    }

    #[test]
    fn labels_count_rows_in_letters() {
        assert_eq!(label(0, 0), "A1");
        assert_eq!(label(1, 2), "B3");
        assert_eq!(label(25, 0), "Z1");
        assert_eq!(label(26, 9), "AA10");
        assert_eq!(label(27, 0), "AB1");
        assert_eq!(label(701, 0), "ZZ1");
        assert_eq!(label(702, 0), "AAA1");
    }

    #[test]
    fn equal_cells_take_the_fewest_tiles_that_fit() {
        // 1000 long, 400 of room, 10 overlap on both sides of inner edges: two tiles need
        // 500 + 10 each, three 333.3 + 20 in the middle.
        let l = line(1000.0, 400.0, 0.0, 0.0, (10.0, 10.0));
        assert_eq!(l.cells(TileSize::Equal), Some(vec![1000.0 / 3.0; 3]));
        // Without overlap two halves of 400 fit into 400.
        let l = line(800.0, 400.0, 0.0, 0.0, (0.0, 0.0));
        assert_eq!(l.cells(TileSize::Equal), Some(vec![400.0; 2]));
    }

    #[test]
    fn poster_edges_carry_no_overlap() {
        // Two tiles show the overlap only at their shared edge: 400 + 10 fits into 415,
        // where a strip on both sides would not.
        let l = line(800.0, 415.0, 0.0, 0.0, (10.0, 10.0));
        assert_eq!(l.cells(TileSize::Equal), Some(vec![400.0; 2]));
        // A single tile shows none.
        let l = line(400.0, 405.0, 0.0, 0.0, (10.0, 10.0));
        assert_eq!(l.cells(TileSize::Equal), Some(vec![400.0]));
    }

    #[test]
    fn smaller_edges_fill_from_the_front() {
        // Bleed 5 at the poster edges and inner cuts, glue strip 10 towards the next tile.
        // First: 400 − 5 − 10 − 5 = 380; then 400 − 5 − 10 − 5 = 380; the rest 240 fits
        // with 5 + 5.
        let l = line(1000.0, 400.0, 5.0, 5.0, (0.0, 10.0));
        assert_eq!(
            l.cells(TileSize::SmallerEdges),
            Some(vec![380.0, 380.0, 240.0])
        );
        // One tile when the poster fits with its bleed.
        let l = line(390.0, 400.0, 5.0, 5.0, (0.0, 10.0));
        assert_eq!(l.cells(TileSize::SmallerEdges), Some(vec![390.0]));
    }

    #[test]
    fn a_room_smaller_than_the_strips_fits_nothing() {
        let l = line(1000.0, 30.0, 0.0, 5.0, (10.0, 10.0));
        assert_eq!(l.cells(TileSize::Equal), None);
        assert_eq!(l.cells(TileSize::SmallerEdges), None);
    }
}
