// SPDX-License-Identifier: GPL-3.0-or-later

//! Geometry of the spike sheet: 8 × 8 placements of 105 × 148 mm, gutter from the session.
//! All values in points, origin top-left, y downwards (screen convention).

use crate::session::PLACEMENTS;
use crate::units::PT_PER_MM;

/// Columns and rows of placements.
pub const GRID: usize = 8;
/// Placement width in points.
pub const CELL_W: f64 = 105.0 * PT_PER_MM;
/// Placement height in points.
pub const CELL_H: f64 = 148.0 * PT_PER_MM;
/// Sheet margin around the grid in points.
pub const MARGIN: f64 = 10.0 * PT_PER_MM;

/// An axis-aligned rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
}

impl Rect {
    /// Whether `(px, py)` lies inside.
    #[must_use]
    pub fn contains(&self, px: f64, py: f64) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }

    /// The largest rectangle with aspect `w / h` centred in `self`.
    #[must_use]
    pub fn fit(&self, w: f64, h: f64) -> Self {
        let scale = (self.w / w).min(self.h / h);
        let (fw, fh) = (w * scale, h * scale);
        Self {
            x: self.x + (self.w - fw) / 2.0,
            y: self.y + (self.h - fh) / 2.0,
            w: fw,
            h: fh,
        }
    }
}

/// The sheet and its placements for a gutter.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// The whole sheet.
    pub sheet: Rect,
    /// Placements row by row, `PLACEMENTS` entries.
    pub cells: Vec<Rect>,
}

/// Largest gutter the field accepts, in millimetres.
pub const MAX_GUTTER_MM: f64 = 50.0;

/// Lays out the sheet for `gutter` points between placements (clamped to
/// 0–[`MAX_GUTTER_MM`]).
#[must_use]
pub fn layout(gutter: f64) -> Layout {
    let gutter = gutter.clamp(0.0, MAX_GUTTER_MM * PT_PER_MM);
    let n = 8.0;
    let sheet = Rect {
        x: 0.0,
        y: 0.0,
        w: 2.0 * MARGIN + n * CELL_W + (n - 1.0) * gutter,
        h: 2.0 * MARGIN + n * CELL_H + (n - 1.0) * gutter,
    };
    let mut cells = Vec::with_capacity(PLACEMENTS);
    let mut y = MARGIN;
    for _ in 0..GRID {
        let mut x = MARGIN;
        for _ in 0..GRID {
            cells.push(Rect {
                x,
                y,
                w: CELL_W,
                h: CELL_H,
            });
            x += CELL_W + gutter;
        }
        y += CELL_H + gutter;
    }
    Layout { sheet, cells }
}

impl Layout {
    /// The placement under `(x, y)`, if any.
    #[must_use]
    pub fn hit(&self, x: f64, y: f64) -> Option<usize> {
        self.cells.iter().position(|c| c.contains(x, y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_and_hit_test() {
        let l = layout(5.0 * PT_PER_MM);
        assert_eq!(l.cells.len(), PLACEMENTS);
        let last = l.cells[PLACEMENTS - 1];
        assert!((last.x + last.w + MARGIN - l.sheet.w).abs() < 1e-9);
        assert_eq!(l.hit(MARGIN + 1.0, MARGIN + 1.0), Some(0));
        assert_eq!(l.hit(MARGIN + CELL_W + 1.0, MARGIN + 1.0), None, "gutter");
        assert_eq!(l.hit(last.x + 1.0, last.y + 1.0), Some(PLACEMENTS - 1));
        let fitted = l.cells[0].fit(2.0, 1.0);
        assert!((fitted.w - CELL_W).abs() < 1e-9 && fitted.h < CELL_H);
    }
}
