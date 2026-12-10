// SPDX-License-Identifier: GPL-3.0-or-later

//! Snapping of moved rectangles and points, alignment lines and gaps to neighbours (spec
//! `canvas` 7).

use spork_geom::{Edge, Point, Rect};
use spork_model::imposed::Line;
use spork_model::layout::{GuideOrientation, SlotKey};

use crate::scene::{EPS, Scene};

/// Default snap tolerance in screen pixels.
pub const SNAP_PX: f64 = 6.0;

/// Which targets snap (menu View › Snap to). The app keeps these with its window state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapSettings {
    /// Guides.
    pub guides: bool,
    /// Trim and bleed edges of the other slots.
    pub slots: bool,
    /// Paper edges.
    pub paper: bool,
    /// Centres of paper and slots.
    pub centres: bool,
    /// The printable area.
    pub printable: bool,
    /// Tolerance in screen pixels.
    pub tolerance_px: f64,
}

impl Default for SnapSettings {
    fn default() -> Self {
        Self {
            guides: true,
            slots: true,
            paper: true,
            centres: true,
            printable: true,
            tolerance_px: SNAP_PX,
        }
    }
}

/// Kind of a target, in priority order for ties.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TargetKind {
    /// A guide.
    Guide,
    /// Trim or bleed edge of a slot.
    Slot,
    /// Paper edge.
    Paper,
    /// Centre of paper or slot.
    Centre,
    /// Edge of the printable area.
    Printable,
}

/// One coordinate a moved feature can snap to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    /// x of a vertical, y of a horizontal target.
    pub at: f64,
    /// Kind.
    pub kind: TargetKind,
    /// The rectangle the target belongs to, for the alignment line.
    pub extent: Rect,
}

/// The targets of a side, per axis.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Targets {
    /// Vertical lines (snap x).
    pub x: Vec<Target>,
    /// Horizontal lines (snap y).
    pub y: Vec<Target>,
}

impl Targets {
    fn push(&mut self, orientation: GuideOrientation, at: f64, kind: TargetKind, extent: Rect) {
        let t = Target { at, kind, extent };
        match orientation {
            GuideOrientation::Vertical => self.x.push(t),
            GuideOrientation::Horizontal => self.y.push(t),
        }
    }

    fn edges(&mut self, r: Rect, kind: TargetKind, extent: Rect) {
        use GuideOrientation::{Horizontal, Vertical};
        self.push(Vertical, r.x0, kind, extent);
        self.push(Vertical, r.x1, kind, extent);
        self.push(Horizontal, r.y0, kind, extent);
        self.push(Horizontal, r.y1, kind, extent);
    }

    fn centre(&mut self, r: Rect, extent: Rect) {
        let c = r.center();
        self.push(GuideOrientation::Vertical, c.x, TargetKind::Centre, extent);
        self.push(
            GuideOrientation::Horizontal,
            c.y,
            TargetKind::Centre,
            extent,
        );
    }
}

/// The targets of `scene` under `settings`; the slots in `moving` are no targets.
#[must_use]
pub fn targets(scene: &Scene, settings: &SnapSettings, moving: &[SlotKey]) -> Targets {
    let mut t = Targets::default();
    if settings.guides {
        for g in &scene.guides {
            t.push(g.orientation, g.at, TargetKind::Guide, scene.paper);
        }
    }
    let others = scene.slots.iter().filter(|s| !moving.contains(&s.key));
    if settings.slots {
        for s in others.clone() {
            t.edges(s.trim, TargetKind::Slot, s.bleed);
            if s.bleed != s.trim {
                t.edges(s.bleed, TargetKind::Slot, s.bleed);
            }
        }
    }
    if settings.paper {
        t.edges(scene.paper, TargetKind::Paper, scene.paper);
    }
    if settings.centres {
        t.centre(scene.paper, scene.paper);
        for s in others {
            t.centre(s.trim, s.trim);
        }
    }
    if settings.printable {
        t.edges(scene.printable, TargetKind::Printable, scene.printable);
    }
    t
}

/// The feature of the moved rectangle that snapped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Feature {
    /// Left or bottom edge.
    Low,
    /// Centre.
    Mid,
    /// Right or top edge.
    High,
}

/// The snap of one axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AxisSnap {
    /// The target.
    pub target: Target,
    /// Which feature met it.
    pub feature: Feature,
}

/// The result of snapping a move.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapped {
    /// Move along x after snapping.
    pub dx: f64,
    /// Move along y after snapping.
    pub dy: f64,
    /// The x snap, if any.
    pub x: Option<AxisSnap>,
    /// The y snap, if any.
    pub y: Option<AxisSnap>,
    /// Alignment lines to draw: one per snapped axis over the rectangles involved.
    pub lines: Vec<Line>,
}

fn best(features: &[(Feature, f64)], targets: &[Target], tol: f64) -> Option<(AxisSnap, f64)> {
    let mut found: Option<(f64, TargetKind, Feature, Target)> = None;
    for &(feature, at) in features {
        for t in targets {
            let d = t.at - at;
            if d.abs() > tol {
                continue;
            }
            let better = found.is_none_or(|(bd, kind, f, _)| {
                if (d.abs() - bd.abs()).abs() > 1e-9 {
                    d.abs() < bd.abs()
                } else {
                    (t.kind, feature) < (kind, f)
                }
            });
            if better {
                found = Some((d, t.kind, feature, *t));
            }
        }
    }
    found.map(|(d, _, feature, target)| (AxisSnap { target, feature }, d))
}

/// Snaps the rectangle `moving` moved by `(dx, dy)`: x and y independently, each to the
/// closest target within `tol` points (spec 7).
#[must_use]
pub fn snap_rect(moving: Rect, dx: f64, dy: f64, targets: &Targets, tol: f64) -> Snapped {
    let r = moving.translate(dx, dy);
    let c = r.center();
    let sx = best(
        &[
            (Feature::Low, r.x0),
            (Feature::Mid, c.x),
            (Feature::High, r.x1),
        ],
        &targets.x,
        tol,
    );
    let sy = best(
        &[
            (Feature::Low, r.y0),
            (Feature::Mid, c.y),
            (Feature::High, r.y1),
        ],
        &targets.y,
        tol,
    );
    finish(r, dx, dy, sx, sy)
}

/// Snaps a point moved to `p`; the result moves `p`.
#[must_use]
pub fn snap_point(p: Point, targets: &Targets, tol: f64) -> Snapped {
    let r = Rect::new(p.x, p.y, p.x, p.y);
    let sx = best(&[(Feature::Mid, p.x)], &targets.x, tol);
    let sy = best(&[(Feature::Mid, p.y)], &targets.y, tol);
    finish(r, 0.0, 0.0, sx, sy)
}

fn finish(
    moved: Rect,
    dx: f64,
    dy: f64,
    sx: Option<(AxisSnap, f64)>,
    sy: Option<(AxisSnap, f64)>,
) -> Snapped {
    let ddx = sx.map_or(0.0, |s| s.1);
    let ddy = sy.map_or(0.0, |s| s.1);
    let fin = moved.translate(ddx, ddy);
    let mut lines = Vec::new();
    if let Some((s, _)) = sx {
        let span = fin.union(s.target.extent);
        lines.push(Line {
            from: Point::new(s.target.at, span.y0),
            to: Point::new(s.target.at, span.y1),
        });
    }
    if let Some((s, _)) = sy {
        let span = fin.union(s.target.extent);
        lines.push(Line {
            from: Point::new(span.x0, s.target.at),
            to: Point::new(span.x1, s.target.at),
        });
    }
    Snapped {
        dx: dx + ddx,
        dy: dy + ddy,
        x: sx.map(|s| s.0),
        y: sy.map(|s| s.0),
        lines,
    }
}

/// The distance from a moved rectangle to its nearest neighbour on one side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gap {
    /// Side of the moved rectangle.
    pub side: Edge,
    /// The distance in points.
    pub distance: f64,
    /// The dimension line to draw, from the moved rectangle to the neighbour.
    pub line: Line,
}

/// The gaps from `moving` to the nearest of `others` on each side, where they overlap on the
/// other axis (spec 7, alignment aids with distances).
#[must_use]
pub fn gaps(moving: Rect, others: &[Rect]) -> Vec<Gap> {
    let overlap = |a0: f64, a1: f64, b0: f64, b1: f64| {
        let (lo, hi) = (a0.max(b0), a1.min(b1));
        (hi > lo + EPS).then_some((lo + hi) / 2.0)
    };
    let mut out = Vec::new();
    for side in [Edge::Left, Edge::Right, Edge::Bottom, Edge::Top] {
        let mut nearest: Option<(f64, f64)> = None;
        for o in others {
            let found = match side {
                Edge::Right if o.x0 >= moving.x1 - EPS => {
                    overlap(moving.y0, moving.y1, o.y0, o.y1).map(|m| (o.x0 - moving.x1, m))
                }
                Edge::Left if o.x1 <= moving.x0 + EPS => {
                    overlap(moving.y0, moving.y1, o.y0, o.y1).map(|m| (moving.x0 - o.x1, m))
                }
                Edge::Top if o.y0 >= moving.y1 - EPS => {
                    overlap(moving.x0, moving.x1, o.x0, o.x1).map(|m| (o.y0 - moving.y1, m))
                }
                Edge::Bottom if o.y1 <= moving.y0 + EPS => {
                    overlap(moving.x0, moving.x1, o.x0, o.x1).map(|m| (moving.y0 - o.y1, m))
                }
                _ => None,
            };
            if let Some((d, m)) = found
                && nearest.is_none_or(|(n, _)| d < n)
            {
                nearest = Some((d.max(0.0), m));
            }
        }
        if let Some((distance, m)) = nearest {
            let line = match side {
                Edge::Right => Line {
                    from: Point::new(moving.x1, m),
                    to: Point::new(moving.x1 + distance, m),
                },
                Edge::Left => Line {
                    from: Point::new(moving.x0, m),
                    to: Point::new(moving.x0 - distance, m),
                },
                Edge::Top => Line {
                    from: Point::new(m, moving.y1),
                    to: Point::new(m, moving.y1 + distance),
                },
                Edge::Bottom => Line {
                    from: Point::new(m, moving.y0),
                    to: Point::new(m, moving.y0 - distance),
                },
            };
            out.push(Gap {
                side,
                distance,
                line,
            });
        }
    }
    out
}
