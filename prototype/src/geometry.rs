// SPDX-License-Identifier: GPL-3.0-or-later

//! Sheet geometry in millimetres, computed from the inspector values.

use egui::{Pos2, Rect, Vec2, pos2, vec2};

use crate::sample::{CELLS, COLS, PAGE_H, PAGE_W, SHEET_H, SHEET_W};

/// Inputs of the geometry (all in mm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Params {
    /// Gripper margin along the bottom edge.
    pub gripper: f32,
    /// Gap between the two rows (heads face this gap).
    pub head_gap: f32,
    /// Gap between the two page pairs.
    pub side_gap: f32,
    /// Gap between the two pages of a pair (0 for saddle stitching).
    pub spine_gap: f32,
    /// Bleed.
    pub bleed: f32,
    /// Align at top left instead of centred.
    pub top_left: bool,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            gripper: 10.0,
            head_gap: 12.0,
            side_gap: 6.0,
            spine_gap: 0.0,
            bleed: 3.0,
            top_left: false,
        }
    }
}

/// Computed positions on one sheet side.
#[derive(Debug, Clone, Copy)]
pub struct Geometry {
    /// The parameters it was computed from.
    pub params: Params,
    /// The sheet.
    pub sheet: Rect,
    /// The gripper strip.
    pub gripper: Rect,
    /// Bounding box of all trim boxes.
    pub block: Rect,
    /// Trim boxes, row by row from the top left.
    pub cells: [Rect; CELLS],
}

/// Computes the geometry.
#[must_use]
pub fn compute(p: &Params) -> Geometry {
    let sheet = Rect::from_min_size(Pos2::ZERO, vec2(SHEET_W, SHEET_H));
    let gripper = Rect::from_min_max(pos2(0.0, SHEET_H - p.gripper), pos2(SHEET_W, SHEET_H));
    let block_w = COLS as f32 * PAGE_W + 2.0 * p.spine_gap + p.side_gap;
    let block_h = 2.0 * PAGE_H + p.head_gap;
    let (x0, y0) = if p.top_left {
        (20.0, 20.0)
    } else {
        (
            (SHEET_W - block_w) / 2.0,
            (SHEET_H - p.gripper - block_h) / 2.0,
        )
    };
    let mut cells = [Rect::NOTHING; CELLS];
    for (i, cell) in cells.iter_mut().enumerate() {
        let (row, col) = (i / COLS, i % COLS);
        let pair_extra = if col >= 2 { p.side_gap } else { 0.0 };
        let spine_extra =
            if col % 2 == 1 { p.spine_gap } else { 0.0 } + if col >= 2 { p.spine_gap } else { 0.0 };
        let x = x0 + col as f32 * PAGE_W + pair_extra + spine_extra;
        let y = y0 + row as f32 * (PAGE_H + p.head_gap);
        *cell = Rect::from_min_size(pos2(x, y), vec2(PAGE_W, PAGE_H));
    }
    let block = Rect::from_min_size(pos2(x0, y0), vec2(block_w, block_h));
    Geometry {
        params: *p,
        sheet,
        gripper,
        block,
        cells,
    }
}

impl Geometry {
    /// The imposed copy under `p` (mm), if any.
    #[must_use]
    pub fn hit(&self, p: Pos2) -> Option<usize> {
        self.cells.iter().position(|c| c.contains(p))
    }

    /// Row 0 is rotated by 180°.
    #[must_use]
    pub fn rotated(cell: usize) -> bool {
        cell / COLS == 0
    }

    /// Size of the whole sheet.
    #[must_use]
    pub fn sheet_size(&self) -> Vec2 {
        self.sheet.size()
    }
}

/// Maps millimetres to screen points.
#[derive(Debug, Clone, Copy)]
pub struct Xform {
    /// Screen position of mm (0, 0).
    pub origin: Pos2,
    /// Screen points per mm.
    pub scale: f32,
}

impl Xform {
    /// Point to screen.
    #[must_use]
    pub fn pt(&self, p: Pos2) -> Pos2 {
        self.origin + p.to_vec2() * self.scale
    }

    /// Rect to screen.
    #[must_use]
    pub fn rect(&self, r: Rect) -> Rect {
        Rect::from_min_max(self.pt(r.min), self.pt(r.max))
    }

    /// Screen to point in mm.
    #[must_use]
    pub fn inv(&self, s: Pos2) -> Pos2 {
        ((s - self.origin) / self.scale).to_pos2()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_block_is_centred_in_the_printable_area() {
        let g = compute(&Params::default());
        assert!((g.block.width() - 598.0).abs() < 1e-3);
        assert!((g.block.height() - 432.0).abs() < 1e-3);
        assert!((g.block.center().x - 350.0).abs() < 1e-3);
        // Row 1 is the upper row, cell 4 sits below cell 0 by page height plus head gap.
        assert!((g.cells[4].min.y - g.cells[0].min.y - 222.0).abs() < 1e-3);
        // Pair gap: cell 2 starts 6 mm after cell 1.
        assert!((g.cells[2].min.x - g.cells[1].max.x - 6.0).abs() < 1e-3);
        assert!((g.cells[1].min.x - g.cells[0].max.x).abs() < 1e-3);
    }
}
