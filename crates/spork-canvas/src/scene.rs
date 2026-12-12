// SPDX-License-Identifier: GPL-3.0-or-later

//! The scene of one side of a sheet: what the canvas draws and hits (spec `canvas` 6.1, 6.3).

use std::collections::BTreeSet;

use spork_geom::{Edge, Point, Quadrant, Rect, Side};
use spork_model::imposed::{Line, MarkGeom, MarkOrigin, PathSeg, PlacedMark, Surface};
use spork_model::layout::{Guide, GuideOrientation, SlotKey};
use spork_model::{ImposedSheet, PageId};

/// Tolerance for equal edges, in points.
pub const EPS: f64 = 0.01;

/// A placed page as the canvas sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotView {
    /// Slot.
    pub key: SlotKey,
    /// Trim box; for a freely turned slot the bounding box of the turned trim.
    pub trim: Rect,
    /// Trim plus bleed (bounds of the clip).
    pub bleed: Rect,
    /// Edge the head of the page points to.
    pub head: Quadrant,
    /// Edge at the spine, for pages of signatures.
    pub spine: Option<Edge>,
    /// The page stands upright or turned by quarter turns.
    pub upright: bool,
    /// A manual override changed the slot.
    pub is_override: bool,
    /// Logical page.
    pub page: Option<PageId>,
    /// Page number in the product.
    pub folio: Option<u32>,
}

/// A placed mark.
#[derive(Clone, Debug, PartialEq)]
pub struct MarkView {
    /// Index in `surface.marks`.
    pub index: usize,
    /// Where it comes from.
    pub origin: MarkOrigin,
    /// Bounding box on the sheet.
    pub bounds: Rect,
    /// The boxes the drawing is hit in: one per subpath of a path mark, grown by half the stroke
    /// width. A mark that is drawn as several separate pieces (the crop marks of a whole block
    /// are one mark) must not be hit in the empty space between them, which `bounds` holds.
    /// Empty when `bounds` is the whole of it.
    pub parts: Vec<Rect>,
}

impl MarkView {
    /// Whether a point of the sheet is on the mark, within `tolerance` of its drawing.
    #[must_use]
    pub fn hit_by(&self, p: Point, tolerance: f64) -> bool {
        let near = |r: &Rect| {
            p.x >= r.x0 - tolerance
                && p.x <= r.x1 + tolerance
                && p.y >= r.y0 - tolerance
                && p.y <= r.y1 + tolerance
        };
        if self.parts.is_empty() {
            near(&self.bounds)
        } else {
            self.parts.iter().any(near)
        }
    }
}

/// A guide line on this side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuideView {
    /// Index in `layout.guides`.
    pub index: usize,
    /// Direction.
    pub orientation: GuideOrientation,
    /// x of a vertical, y of a horizontal guide, in points.
    pub at: f64,
}

/// What the edge of a page at a gutter is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum EdgeRole {
    /// Head.
    Head,
    /// Foot.
    Foot,
    /// Face (fore edge).
    Face,
    /// Spine.
    Spine,
}

/// The space between neighbouring rows or columns of pages (spec 6.3).
#[derive(Clone, Debug, PartialEq)]
pub struct Gutter {
    /// `Vertical` separates columns, `Horizontal` rows.
    pub orientation: GuideOrientation,
    /// The space; zero wide when the pages touch.
    pub rect: Rect,
    /// Slots on the left (below).
    pub low: Vec<SlotKey>,
    /// Slots on the right (above).
    pub high: Vec<SlotKey>,
    /// Role of the edges on the low side, when all agree.
    pub low_role: Option<EdgeRole>,
    /// Role of the edges on the high side, when all agree.
    pub high_role: Option<EdgeRole>,
    /// A fold line runs in the gutter.
    pub folded: bool,
}

impl Gutter {
    /// Width across the gutter.
    #[must_use]
    pub fn width(&self) -> f64 {
        match self.orientation {
            GuideOrientation::Vertical => self.rect.width(),
            GuideOrientation::Horizontal => self.rect.height(),
        }
    }
}

/// One side of a sheet, ready to draw and hit.
#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    /// Side.
    pub side: Side,
    /// Paper.
    pub paper: Rect,
    /// Plate.
    pub plate: Option<Rect>,
    /// Printable area.
    pub printable: Rect,
    /// The block of slots with its cell margins.
    pub form: Option<Rect>,
    /// Pages in drawing order.
    pub slots: Vec<SlotView>,
    /// Marks in drawing order.
    pub marks: Vec<MarkView>,
    /// Cut lines.
    pub cut_lines: Vec<Line>,
    /// Fold lines.
    pub fold_lines: Vec<Line>,
    /// Gutters between pages.
    pub gutters: Vec<Gutter>,
    /// Guides.
    pub guides: Vec<GuideView>,
}

impl Scene {
    /// The scene of `side`; `None` when the sheet has no such side.
    #[must_use]
    pub fn build(sheet: &ImposedSheet, side: Side, guides: &[Guide]) -> Option<Self> {
        let surface: &Surface = match side {
            Side::Front => &sheet.front,
            Side::Back => sheet.back.as_ref()?,
        };
        let slots: Vec<SlotView> = surface
            .placements
            .iter()
            .map(|p| SlotView {
                key: p.slot,
                trim: p.trim_rect,
                bleed: p
                    .clip
                    .bounds()
                    .map_or(p.trim_rect, |b| b.union(p.trim_rect)),
                head: p.head,
                spine: p.spine,
                upright: quarter_turned(p.ctm),
                is_override: p.is_override,
                page: p.logical_page,
                folio: p.folio,
            })
            .collect();
        let marks = surface
            .marks
            .iter()
            .enumerate()
            .filter_map(|(index, m)| {
                Some(MarkView {
                    index,
                    origin: m.origin.clone(),
                    bounds: mark_bounds(m)?,
                    parts: mark_parts(m),
                })
            })
            .collect();
        let fold_lines: Vec<Line> = surface.fold_lines.iter().map(|f| f.line).collect();
        let gutters = gutters(&slots, &fold_lines);
        let guides = guides
            .iter()
            .enumerate()
            .map(|(index, g)| GuideView {
                index,
                orientation: g.orientation,
                at: g.position.to_pt()
                    + match g.orientation {
                        GuideOrientation::Vertical => sheet.paper_rect.x0,
                        GuideOrientation::Horizontal => sheet.paper_rect.y0,
                    },
            })
            .collect();
        Some(Self {
            side,
            paper: sheet.paper_rect,
            plate: sheet.plate_rect,
            printable: sheet.printable_rect,
            form: sheet.form_rect,
            slots,
            marks,
            cut_lines: surface.cut_lines.clone(),
            fold_lines,
            gutters,
            guides,
        })
    }

    /// The slot with a key.
    #[must_use]
    pub fn slot(&self, key: SlotKey) -> Option<&SlotView> {
        self.slots.iter().find(|s| s.key == key)
    }

    /// The world rectangle every gesture of this side stays meaningful in: paper and pages.
    #[must_use]
    pub fn extent(&self) -> Rect {
        self.slots.iter().fold(self.paper, |r, s| r.union(s.bleed))
    }
}

/// Whether a transform only turns by quarter turns (and scales, mirrors, moves).
fn quarter_turned(t: spork_geom::Transform) -> bool {
    let small = |v: f64| v.abs() < 1e-9;
    (small(t.b) && small(t.c)) || (small(t.a) && small(t.d))
}

/// The boxes of the separate pieces of a path mark, each grown by half the stroke width; empty
/// when the mark has one piece or is no path.
fn mark_parts(m: &PlacedMark) -> Vec<Rect> {
    let MarkGeom::Path { path, stroke, .. } = &m.geom else {
        return Vec::new();
    };
    let half = stroke.as_ref().map_or(0.0, |s| s.width / 2.0);
    let mut parts: Vec<Rect> = Vec::new();
    let mut open: Option<Rect> = None;
    let add = |open: &mut Option<Rect>, p: Point| {
        let dot = Rect::new(p.x, p.y, p.x, p.y);
        *open = Some(open.map_or(dot, |r| r.union(dot)));
    };
    for seg in &path.0 {
        match *seg {
            PathSeg::MoveTo { to } => {
                parts.extend(open.take());
                add(&mut open, to);
            }
            PathSeg::LineTo { to } => add(&mut open, to),
            PathSeg::CurveTo { c1, c2, to } => {
                add(&mut open, c1);
                add(&mut open, c2);
                add(&mut open, to);
            }
            PathSeg::Close => {}
        }
    }
    parts.extend(open);
    if parts.len() < 2 {
        return Vec::new();
    }
    parts
        .into_iter()
        .map(|r| Rect::new(r.x0 - half, r.y0 - half, r.x1 + half, r.y1 + half))
        .collect()
}

/// Bounding box of a placed mark: the one the engine gives, else of its geometry (text by an
/// estimate of 0.6 em per character).
#[must_use]
pub fn mark_bounds(m: &PlacedMark) -> Option<Rect> {
    if let Some(b) = m.bounds {
        return Some(b);
    }
    match &m.geom {
        MarkGeom::Path { path, stroke, .. } => {
            let half = stroke.as_ref().map_or(0.0, |s| s.width / 2.0);
            path.bounds()
                .map(|r| Rect::new(r.x0 - half, r.y0 - half, r.x1 + half, r.y1 + half))
        }
        MarkGeom::Barcode { modules, ctm, .. } => modules.bounds().map(|r| ctm.apply_rect(r)),
        MarkGeom::Text {
            runs, size, ctm, ..
        } => runs
            .iter()
            .map(|r| {
                let w = 0.6 * size * r.text.chars().count() as f64;
                Rect::new(
                    r.origin.x,
                    r.origin.y - 0.25 * size,
                    r.origin.x + w,
                    r.origin.y + 0.8 * size,
                )
            })
            .reduce(Rect::union)
            .map(|r| ctm.apply_rect(r)),
        MarkGeom::Form { ctm, .. } => Some(ctm.apply_rect(Rect::new(0.0, 0.0, 1.0, 1.0))),
    }
}

fn opposite(e: Edge) -> Edge {
    match e {
        Edge::Left => Edge::Right,
        Edge::Right => Edge::Left,
        Edge::Top => Edge::Bottom,
        Edge::Bottom => Edge::Top,
    }
}

fn head_edge(head: Quadrant) -> Edge {
    match head {
        Quadrant::R0 => Edge::Top,
        Quadrant::R90 => Edge::Right,
        Quadrant::R180 => Edge::Bottom,
        Quadrant::R270 => Edge::Left,
    }
}

/// The role of an edge of a page of a signature; `None` for other pages.
#[must_use]
pub fn role(slot: &SlotView, edge: Edge) -> Option<EdgeRole> {
    let spine = slot.spine?;
    let head = head_edge(slot.head);
    Some(if edge == spine {
        EdgeRole::Spine
    } else if edge == head {
        EdgeRole::Head
    } else if edge == opposite(head) {
        EdgeRole::Foot
    } else {
        EdgeRole::Face
    })
}

/// A piece of a gutter between one low and one high slot, in "along/across" terms.
struct Piece {
    lo: f64,
    hi: f64,
    from: f64,
    to: f64,
    low: usize,
    high: usize,
}

fn gutters(slots: &[SlotView], folds: &[Line]) -> Vec<Gutter> {
    let usable: Vec<usize> = (0..slots.len())
        .filter(|&i| slots[i].upright && !slots[i].is_override)
        .collect();
    let mut out = Vec::new();
    for orientation in [GuideOrientation::Vertical, GuideOrientation::Horizontal] {
        // (low edge across, high edge across, along from, along to) of a trim.
        let span = |r: Rect| match orientation {
            GuideOrientation::Vertical => (r.x0, r.x1, r.y0, r.y1),
            GuideOrientation::Horizontal => (r.y0, r.y1, r.x0, r.x1),
        };
        let mut pieces = Vec::new();
        for &a in &usable {
            let (_, a_hi, a_from, a_to) = span(slots[a].trim);
            let overlapping = |b: usize| {
                let (b_lo, _, b_from, b_to) = span(slots[b].trim);
                b_lo >= a_hi - EPS && b_from.max(a_from) < b_to.min(a_to) - EPS
            };
            let nearest = usable
                .iter()
                .copied()
                .filter(|&b| b != a && overlapping(b))
                .map(|b| span(slots[b].trim).0)
                .reduce(f64::min);
            let Some(nearest) = nearest else {
                continue;
            };
            for &b in &usable {
                let (b_lo, _, b_from, b_to) = span(slots[b].trim);
                if b != a && overlapping(b) && (b_lo - nearest).abs() <= EPS {
                    pieces.push(Piece {
                        lo: a_hi,
                        hi: b_lo,
                        from: a_from.max(b_from),
                        to: a_to.min(b_to),
                        low: a,
                        high: b,
                    });
                }
            }
        }
        // Merge pieces with the same edges when no page lies between them along the gutter:
        // a crossing gutter does not split it.
        pieces.sort_by(|p, q| {
            (p.lo, p.hi, p.from)
                .partial_cmp(&(q.lo, q.hi, q.from))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let blocked = |lo: f64, hi: f64, from: f64, to: f64| {
            usable.iter().any(|&i| {
                let (s_lo, s_hi, s_from, s_to) = span(slots[i].trim);
                s_lo < hi - EPS && s_hi > lo + EPS && s_from < to - EPS && s_to > from + EPS
            })
        };
        let mut groups: Vec<Vec<Piece>> = Vec::new();
        for piece in pieces {
            let joins = groups.last().is_some_and(|g| {
                let last = &g[g.len() - 1];
                let reach = g.iter().map(|p| p.to).fold(f64::MIN, f64::max);
                (last.lo - piece.lo).abs() <= EPS
                    && (last.hi - piece.hi).abs() <= EPS
                    && (piece.from <= reach + EPS
                        || !blocked(piece.lo, piece.hi.max(piece.lo + EPS), reach, piece.from))
            });
            if joins {
                if let Some(g) = groups.last_mut() {
                    g.push(piece);
                }
            } else {
                groups.push(vec![piece]);
            }
        }
        for g in groups {
            let lo = g[0].lo;
            let hi = g[0].hi.max(lo);
            let from = g.iter().map(|p| p.from).fold(f64::MAX, f64::min);
            let to = g.iter().map(|p| p.to).fold(f64::MIN, f64::max);
            let rect = match orientation {
                GuideOrientation::Vertical => Rect::new(lo, from, hi, to),
                GuideOrientation::Horizontal => Rect::new(from, lo, to, hi),
            };
            let (low_edge, high_edge) = match orientation {
                GuideOrientation::Vertical => (Edge::Right, Edge::Left),
                GuideOrientation::Horizontal => (Edge::Top, Edge::Bottom),
            };
            let low: BTreeSet<usize> = g.iter().map(|p| p.low).collect();
            let high: BTreeSet<usize> = g.iter().map(|p| p.high).collect();
            let agreed = |set: &BTreeSet<usize>, edge: Edge| {
                let roles: BTreeSet<Option<EdgeRole>> =
                    set.iter().map(|&i| role(&slots[i], edge)).collect();
                if roles.len() == 1 {
                    roles.into_iter().next().flatten()
                } else {
                    None
                }
            };
            let folded = folds.iter().any(|f| {
                let (a, b) = (f.from, f.to);
                match orientation {
                    GuideOrientation::Vertical => {
                        (a.x - b.x).abs() < EPS
                            && a.x >= lo - EPS
                            && a.x <= hi + EPS
                            && a.y.max(b.y) > from + EPS
                            && a.y.min(b.y) < to - EPS
                    }
                    GuideOrientation::Horizontal => {
                        (a.y - b.y).abs() < EPS
                            && a.y >= lo - EPS
                            && a.y <= hi + EPS
                            && a.x.max(b.x) > from + EPS
                            && a.x.min(b.x) < to - EPS
                    }
                }
            });
            out.push(Gutter {
                orientation,
                rect,
                low_role: agreed(&low, low_edge),
                high_role: agreed(&high, high_edge),
                low: low.iter().map(|&i| slots[i].key).collect(),
                high: high.iter().map(|&i| slots[i].key).collect(),
                folded,
            });
        }
    }
    out
}

/// The point of a line closest to `p`.
#[must_use]
pub fn closest_on_line(line: Line, p: Point) -> Point {
    let (dx, dy) = (line.to.x - line.from.x, line.to.y - line.from.y);
    let len2 = dx * dx + dy * dy;
    if len2 <= 0.0 {
        return line.from;
    }
    let t = (((p.x - line.from.x) * dx + (p.y - line.from.y) * dy) / len2).clamp(0.0, 1.0);
    Point::new(line.from.x + t * dx, line.from.y + t * dy)
}

/// Distance of `p` to a line.
#[must_use]
pub fn distance_to_line(line: Line, p: Point) -> f64 {
    let c = closest_on_line(line, p);
    (p.x - c.x).hypot(p.y - c.y)
}
