// SPDX-License-Identifier: GPL-3.0-or-later

//! Rulers, ticks, measuring and rounding to display units (spec `canvas` 5 and 7).

use spork_geom::{Point, Rect, Unit};
use spork_model::ImposedSheet;
use spork_session::{RulerBox, RulerCorner, RulerOrigin, Units};

/// The length unit of a display unit.
#[must_use]
pub fn unit_of(units: Units) -> Unit {
    match units {
        Units::Mm => Unit::Mm,
        Units::Cm => Unit::Cm,
        Units::In => Unit::In,
        Units::Pt => Unit::Pt,
    }
}

/// Points per display unit.
#[must_use]
pub fn pt_per_unit(unit: Unit) -> f64 {
    unit.to_pt(1.0)
}

/// Ruler coordinates of one side of a sheet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ruler {
    /// Zero, in sheet space.
    pub origin: Point,
    /// `v` grows downwards (origin at the top left).
    pub down: bool,
}

impl Ruler {
    /// The ruler of a sheet for the setting `origin`.
    #[must_use]
    pub fn new(sheet: &ImposedSheet, origin: RulerOrigin) -> Self {
        let area: Rect = match origin.area {
            RulerBox::Sheet => sheet.paper_rect,
            RulerBox::Plate => sheet.plate_rect.unwrap_or(sheet.paper_rect),
            RulerBox::Printable => sheet.printable_rect,
        };
        match origin.corner {
            RulerCorner::BottomLeft => Self {
                origin: Point::new(area.x0, area.y0),
                down: false,
            },
            RulerCorner::TopLeft => Self {
                origin: Point::new(area.x0, area.y1),
                down: true,
            },
        }
    }

    /// Ruler coordinates (pt) of a sheet point.
    #[must_use]
    pub fn to_ruler(&self, p: Point) -> Point {
        let v = p.y - self.origin.y;
        Point::new(p.x - self.origin.x, if self.down { -v } else { v })
    }

    /// The sheet point of ruler coordinates (pt).
    #[must_use]
    pub fn to_sheet(&self, r: Point) -> Point {
        let v = if self.down { -r.y } else { r.y };
        Point::new(r.x + self.origin.x, v + self.origin.y)
    }
}

/// A tick of a ruler.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tick {
    /// Position along the ruler in ruler coordinates (pt).
    pub at: f64,
    /// Value in the display unit; labelled when `major`.
    pub value: f64,
    /// Labelled main tick.
    pub major: bool,
}

/// Smallest distance of labelled ticks on the screen, in pixels.
pub const MAJOR_PX: f64 = 50.0;

/// Smallest distance of minor ticks on the screen, in pixels.
pub const MINOR_PX: f64 = 5.0;

/// Steps of `{1, 2, 5}·10^k` from 10⁻³ upwards, and for inches the binary fractions.
fn steps(unit: Unit) -> impl Iterator<Item = (f64, u32)> {
    let fractions: &[(f64, u32)] = if unit == Unit::In {
        &[(1.0 / 16.0, 2), (0.125, 2), (0.25, 2), (0.5, 2)]
    } else {
        &[]
    };
    let decimal = (-3..=6).flat_map(|k| {
        let p = 10f64.powi(k);
        [(p, 10), (2.0 * p, 2), (5.0 * p, 5)]
    });
    let inch_ok = move |s: &(f64, u32)| unit != Unit::In || s.0 >= 1.0;
    fractions.iter().copied().chain(decimal.filter(inch_ok))
}

/// The labelled step in display units and the number of minor ticks per step (0 for none) at
/// `zoom` pixels per point.
#[must_use]
pub fn major_step(zoom: f64, unit: Unit) -> (f64, u32) {
    let per = pt_per_unit(unit) * zoom;
    let (step, parts) = steps(unit)
        .find(|(s, _)| s * per >= MAJOR_PX)
        .unwrap_or((1e6, 10));
    // Fewer minor ticks when ten would be too dense.
    let candidates: &[u32] = match parts {
        10 => &[10, 5, 2],
        5 => &[5],
        _ => &[2],
    };
    let minor = candidates
        .iter()
        .copied()
        .find(|n| step / f64::from(*n) * per >= MINOR_PX)
        .unwrap_or(0);
    (step, minor)
}

/// The ticks of a ruler over `from..to` (ruler coordinates, pt).
#[must_use]
pub fn ticks(from: f64, to: f64, zoom: f64, unit: Unit) -> Vec<Tick> {
    let (lo, hi) = (from.min(to), from.max(to));
    let (step, minor) = major_step(zoom, unit);
    let parts = minor.max(1);
    let fine = step / f64::from(parts) * pt_per_unit(unit);
    if fine <= 0.0 || !fine.is_finite() {
        return Vec::new();
    }
    let first = (lo / fine).ceil() as i64;
    let last = (hi / fine).floor() as i64;
    if last < first || last - first > 100_000 {
        return Vec::new();
    }
    (first..=last)
        .filter(|i| minor > 0 || i.rem_euclid(i64::from(parts)) == 0)
        .map(|i| {
            let at = i as f64 * fine;
            Tick {
                at,
                value: at / pt_per_unit(unit),
                major: i.rem_euclid(i64::from(parts)) == 0,
            }
        })
        .collect()
}

/// The step that unsnapped values are rounded to: the largest `{1, 2, 5}·10^k` of `unit` that
/// is at most one screen pixel at `zoom`.
#[must_use]
pub fn rounding_step(zoom: f64, unit: Unit) -> f64 {
    let pixel = 1.0 / (zoom * pt_per_unit(unit));
    let mut best = 1e-4;
    for k in -4..=6 {
        let p = 10f64.powi(k);
        for m in [1.0, 2.0, 5.0] {
            if m * p <= pixel * (1.0 + 1e-9) {
                best = m * p;
            }
        }
    }
    best
}

/// Rounds `pt` to `step` display units of `unit`, returned in points.
#[must_use]
pub fn round_pt(pt: f64, step: f64, unit: Unit) -> f64 {
    let per = pt_per_unit(unit);
    (pt / per / step).round() * step * per
}

/// A measured distance in display units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measure {
    /// The unit the distances below are in.
    pub unit: Unit,
    /// Horizontal distance.
    pub dx: f64,
    /// Vertical distance, up positive.
    pub dy: f64,
    /// Length.
    pub length: f64,
    /// Angle against +x, counter-clockwise, in degrees (−180, 180].
    pub angle: f64,
}

impl Measure {
    /// The same distance said in `unit` (the angle stays as it is).
    #[must_use]
    pub fn in_unit(&self, unit: Unit) -> Self {
        let scale = pt_per_unit(self.unit) / pt_per_unit(unit);
        Self {
            unit,
            dx: self.dx * scale,
            dy: self.dy * scale,
            length: self.length * scale,
            angle: self.angle,
        }
    }
}

/// The distance from `a` to `b` (sheet points) in `unit`.
#[must_use]
pub fn measure(a: Point, b: Point, unit: Unit) -> Measure {
    let per = pt_per_unit(unit);
    let (dx, dy) = ((b.x - a.x) / per, (b.y - a.y) / per);
    Measure {
        unit,
        dx,
        dy,
        length: dx.hypot(dy),
        angle: if dx == 0.0 && dy == 0.0 {
            0.0
        } else {
            dy.atan2(dx).to_degrees()
        },
    }
}
