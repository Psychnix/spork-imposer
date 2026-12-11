// SPDX-License-Identifier: GPL-3.0-or-later

//! Levels of detail of a page image (spec `ui/canvas` 3.2).
//!
//! Levels 0 to 2 are whole page images with the longest edge 128, 512 and 2048 pixels. From
//! level 3 on the page image is cut into tiles of [`TILE_SIZE`] pixels; level `k` has the
//! longest edge `2048 · 2^(k − 2)`, up to level [`MAX_LEVEL`].

use spork_render::{MAX_TILE_EDGE, TILE_SIZE, page_image_size, tile_grid};

/// The highest level, with the longest edge [`MAX_TILE_EDGE`].
pub const MAX_LEVEL: u8 = 6;

/// The first level that is cut into tiles.
pub const FIRST_TILED: u8 = 3;

/// Longest edge of the page image of `level` in pixels. Levels above [`MAX_LEVEL`] count as
/// [`MAX_LEVEL`].
#[must_use]
pub const fn edge(level: u8) -> u32 {
    match level {
        0 => 128,
        1 => 512,
        2 => 2048,
        k if k >= MAX_LEVEL => MAX_TILE_EDGE,
        k => 2048 << (k - 2),
    }
}

/// Whether the page image of `level` is cut into tiles.
#[must_use]
pub const fn is_tiled(level: u8) -> bool {
    level >= FIRST_TILED
}

/// The edge a page needs on the screen, in physical pixels: the longest side of the page image
/// in points, times the scale of the page on the sheet (from `Placement.ctm`), times the
/// zoom of the viewport (logical pixels per point), times the pixels per logical point of the
/// screen.
#[must_use]
pub fn needed_edge(longest_side_pt: f64, scale: f64, zoom: f64, pixels_per_point: f64) -> f64 {
    longest_side_pt * scale * zoom * pixels_per_point
}

/// The smallest level whose edge is at least `needed` pixels; the highest level when even that
/// is too small.
#[must_use]
pub fn level_for(needed: f64) -> u8 {
    (0..=MAX_LEVEL)
        .find(|&level| f64::from(edge(level)) >= needed)
        .unwrap_or(MAX_LEVEL)
}

/// Size in pixels of the page image of `level` for a page of `width` × `height` points. The
/// worker computes the same size, so the grid agrees on both sides.
#[must_use]
pub fn image_size(width: f32, height: f32, level: u8) -> (u32, u32) {
    page_image_size(width, height, edge(level))
}

/// Columns and rows of the tiles of the page image `size`; a level that is not tiled is one
/// piece.
#[must_use]
pub fn grid(level: u8, size: (u32, u32)) -> (u32, u32) {
    if is_tiled(level) {
        tile_grid(size)
    } else {
        (1, 1)
    }
}

/// A rectangle in pixels of a page image, from the top left, `x1` and `y1` exclusive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixelRect {
    /// Left.
    pub x0: f64,
    /// Top.
    pub y0: f64,
    /// Right.
    pub x1: f64,
    /// Bottom.
    pub y1: f64,
}

/// The tiles `(col, row)` of a page image of `size` pixels that `view` touches, row by row. A
/// level that is not tiled has the one tile `(0, 0)` when the view touches the image at all.
#[must_use]
pub fn tiles_in(level: u8, size: (u32, u32), view: PixelRect) -> Vec<(u32, u32)> {
    let (w, h) = (f64::from(size.0), f64::from(size.1));
    if view.x1 <= 0.0 || view.y1 <= 0.0 || view.x0 >= w || view.y0 >= h {
        return Vec::new();
    }
    if !is_tiled(level) {
        return vec![(0, 0)];
    }
    let (cols, rows) = tile_grid(size);
    let tile = f64::from(TILE_SIZE);
    // The views are clamped to the image, so the floors are small non-negative numbers.
    let index = |v: f64, count: u32| {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let i = (v / tile).floor().max(0.0) as u32;
        i.min(count - 1)
    };
    let (c0, c1) = (index(view.x0, cols), index((view.x1 - 1e-9).max(0.0), cols));
    let (r0, r1) = (index(view.y0, rows), index((view.y1 - 1e-9).max(0.0), rows));
    (r0..=r1)
        .flat_map(|row| (c0..=c1).map(move |col| (col, row)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_edges_double_from_level_three_on() {
        let edges: Vec<u32> = (0..=MAX_LEVEL).map(edge).collect();
        assert_eq!(edges, [128, 512, 2048, 4096, 8192, 16384, 32768]);
        assert_eq!(edge(9), MAX_TILE_EDGE);
        assert!(!is_tiled(2) && is_tiled(3));
    }

    #[test]
    fn the_smallest_sufficient_level_is_chosen() {
        // An A4 page, 841.89 pt long, shown at 25 %, 100 % and 400 % (96 dpi at 100 %).
        let px_per_pt = 96.0 / 72.0;
        let at = |zoom: f64| level_for(needed_edge(841.89, 1.0, px_per_pt * zoom, 1.0));
        assert_eq!(at(0.25), 1);
        assert_eq!(at(1.0), 2);
        assert!(at(4.0) >= FIRST_TILED, "{}", at(4.0));
        // Exactly the edge of a level is enough; one pixel more is not.
        assert_eq!(level_for(512.0), 1);
        assert_eq!(level_for(512.1), 2);
        assert_eq!(level_for(0.0), 0);
        // Beyond the last level the last level stays.
        assert_eq!(level_for(1.0e9), MAX_LEVEL);
        // A high-resolution screen and a page scaled on the sheet ask for more.
        assert_eq!(level_for(needed_edge(841.89, 0.5, px_per_pt, 2.0)), 2);
    }

    #[test]
    fn tiles_in_a_view_are_the_ones_it_touches() {
        let size = image_size(595.28, 841.89, 3);
        assert_eq!(size, (2896, 4096));
        assert_eq!(grid(3, size), (6, 8));
        assert_eq!(grid(2, size), (1, 1));
        let view = |x0, y0, x1, y1| PixelRect { x0, y0, x1, y1 };
        // Inside one tile, across a corner of four, and exactly one tile.
        assert_eq!(tiles_in(3, size, view(10.0, 10.0, 100.0, 100.0)), [(0, 0)]);
        assert_eq!(
            tiles_in(3, size, view(500.0, 500.0, 600.0, 600.0)),
            [(0, 0), (1, 0), (0, 1), (1, 1)]
        );
        assert_eq!(tiles_in(3, size, view(512.0, 0.0, 1024.0, 512.0)), [(1, 0)]);
        // A view larger than the image is cut to it; one beside it touches nothing.
        assert_eq!(
            tiles_in(3, size, view(-50.0, -50.0, 9999.0, 9999.0)).len(),
            48
        );
        assert!(tiles_in(3, size, view(3000.0, 0.0, 3100.0, 10.0)).is_empty());
        assert!(tiles_in(3, size, view(-20.0, 0.0, 0.0, 10.0)).is_empty());
        // A whole image is one piece.
        assert_eq!(tiles_in(2, size, view(10.0, 10.0, 99.0, 99.0)), [(0, 0)]);
    }
}
