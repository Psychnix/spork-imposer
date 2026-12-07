// SPDX-License-Identifier: GPL-3.0-or-later

//! Units, length parser, geometry and transformations (plan 4.2).
//!
//! Coordinates follow PDF: points (1/72 inch) as `f64`, origin bottom left, y up. Rotations
//! turn clockwise as on screen. Everything here is deterministic (ADR-0016).

mod anchor;
mod boxes;
pub mod formats;
mod length;
mod shapes;
mod transform;

pub use anchor::{Anchor9, Edge, PageEdge, Side};
pub use boxes::{EffectiveBoxes, GivenBoxes, PageBoxes};
pub use length::{
    CONVERSION_DECIMALS, DecimalStyle, LENGTH_PATTERN, Length, LengthError, Unit, scan_number,
};
pub use shapes::{Insets, Point, Rect, Size};
pub use transform::{Quadrant, Rotation, Transform};

/// Tolerance for comparing positions, in points (plan 4.1 item 3).
pub const EPS: f64 = 1e-6;

/// Whether `a` and `b` are within [`EPS`].
#[must_use]
pub fn approx_eq(a: f64, b: f64) -> bool {
    (a - b).abs() <= EPS
}
