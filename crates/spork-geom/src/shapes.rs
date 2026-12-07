// SPDX-License-Identifier: GPL-3.0-or-later

//! Points, sizes, rectangles and insets. Computed geometry uses `f64` points; the model keeps
//! user input as [`crate::Length`] in the same generic types.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Length, approx_eq};

/// A point; in PDF convention the origin is bottom left and y grows upwards.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Point<T = f64> {
    /// Horizontal position.
    pub x: T,
    /// Vertical position.
    pub y: T,
}

impl<T> Point<T> {
    /// Creates a point.
    pub const fn new(x: T, y: T) -> Self {
        Self { x, y }
    }

    /// Applies `f` to both coordinates.
    pub fn map<U>(self, mut f: impl FnMut(T) -> U) -> Point<U> {
        Point::new(f(self.x), f(self.y))
    }
}

impl Point<f64> {
    /// The origin.
    pub const ORIGIN: Self = Self::new(0.0, 0.0);

    /// Whether both coordinates are within [`crate::EPS`].
    #[must_use]
    pub fn approx_eq(self, other: Self) -> bool {
        approx_eq(self.x, other.x) && approx_eq(self.y, other.y)
    }

    /// Moves the point by `dx`, `dy`.
    #[must_use]
    pub fn offset(self, dx: f64, dy: f64) -> Self {
        Self::new(self.x + dx, self.y + dy)
    }
}

impl Point<Length> {
    /// Both coordinates in points.
    #[must_use]
    pub fn to_pt(self) -> Point {
        self.map(Length::to_pt)
    }
}

/// A width and a height.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Size<T = f64> {
    /// Width.
    pub w: T,
    /// Height.
    pub h: T,
}

impl<T> Size<T> {
    /// Creates a size.
    pub const fn new(w: T, h: T) -> Self {
        Self { w, h }
    }

    /// Applies `f` to width and height.
    pub fn map<U>(self, mut f: impl FnMut(T) -> U) -> Size<U> {
        Size::new(f(self.w), f(self.h))
    }

    /// Width and height swapped (quarter turn).
    #[must_use]
    pub fn swapped(self) -> Self {
        Self::new(self.h, self.w)
    }
}

impl Size<f64> {
    /// Whether width and height are within [`crate::EPS`].
    #[must_use]
    pub fn approx_eq(self, other: Self) -> bool {
        approx_eq(self.w, other.w) && approx_eq(self.h, other.h)
    }

    /// Whether the height exceeds the width by more than [`crate::EPS`].
    #[must_use]
    pub fn is_portrait(self) -> bool {
        self.h - self.w > crate::EPS
    }

    /// Whether the width exceeds the height by more than [`crate::EPS`].
    #[must_use]
    pub fn is_landscape(self) -> bool {
        self.w - self.h > crate::EPS
    }

    /// Whether `other` fits inside without rotation (with [`crate::EPS`] tolerance).
    #[must_use]
    pub fn contains(self, other: Self) -> bool {
        other.w <= self.w + crate::EPS && other.h <= self.h + crate::EPS
    }

    /// The area in square points.
    #[must_use]
    pub fn area(self) -> f64 {
        self.w * self.h
    }
}

impl Size<Length> {
    /// Width and height in points.
    #[must_use]
    pub fn to_pt(self) -> Size {
        self.map(Length::to_pt)
    }
}

/// Distances inward from the four edges (margins, bleed, gripper).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Insets<T = f64> {
    /// From the left edge.
    pub left: T,
    /// From the right edge.
    pub right: T,
    /// From the top edge.
    pub top: T,
    /// From the bottom edge.
    pub bottom: T,
}

impl<T: Copy> Insets<T> {
    /// The same distance on all four edges.
    pub const fn uniform(value: T) -> Self {
        Self {
            left: value,
            right: value,
            top: value,
            bottom: value,
        }
    }

    /// Applies `f` to each distance.
    pub fn map<U>(self, mut f: impl FnMut(T) -> U) -> Insets<U> {
        Insets {
            left: f(self.left),
            right: f(self.right),
            top: f(self.top),
            bottom: f(self.bottom),
        }
    }
}

impl Insets<f64> {
    /// No distance.
    pub const ZERO: Self = Self::uniform(0.0);

    /// Left plus right.
    #[must_use]
    pub fn horizontal(self) -> f64 {
        self.left + self.right
    }

    /// Top plus bottom.
    #[must_use]
    pub fn vertical(self) -> f64 {
        self.top + self.bottom
    }
}

impl Insets<Length> {
    /// All distances in points.
    #[must_use]
    pub fn to_pt(self) -> Insets {
        self.map(Length::to_pt)
    }
}

/// An axis-aligned rectangle in points, normalized so that `x0 <= x1` and `y0 <= y1`.
///
/// Constructors and deserialization normalize; code that writes the fields directly must keep
/// the order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(from = "RawRect")]
pub struct Rect {
    /// Left edge.
    pub x0: f64,
    /// Bottom edge.
    pub y0: f64,
    /// Right edge.
    pub x1: f64,
    /// Top edge.
    pub y1: f64,
}

/// A rectangle by two corners; any order is accepted and normalized when read.
#[derive(Deserialize, JsonSchema)]
#[schemars(rename = "Rect")]
struct RawRect {
    /// Left edge.
    x0: f64,
    /// Bottom edge.
    y0: f64,
    /// Right edge.
    x1: f64,
    /// Top edge.
    y1: f64,
}

impl From<RawRect> for Rect {
    fn from(raw: RawRect) -> Self {
        Self::new(raw.x0, raw.y0, raw.x1, raw.y1)
    }
}

impl Rect {
    /// Creates a rectangle from two corners in any order.
    #[must_use]
    pub fn new(x0: f64, y0: f64, x1: f64, y1: f64) -> Self {
        Self {
            x0: x0.min(x1),
            y0: y0.min(y1),
            x1: x0.max(x1),
            y1: y0.max(y1),
        }
    }

    /// A rectangle with its lower-left corner at `origin`.
    #[must_use]
    pub fn from_origin_size(origin: Point, size: Size) -> Self {
        Self::new(origin.x, origin.y, origin.x + size.w, origin.y + size.h)
    }

    /// A rectangle at the origin.
    #[must_use]
    pub fn from_size(size: Size) -> Self {
        Self::from_origin_size(Point::ORIGIN, size)
    }

    /// Width.
    #[must_use]
    pub fn width(self) -> f64 {
        self.x1 - self.x0
    }

    /// Height.
    #[must_use]
    pub fn height(self) -> f64 {
        self.y1 - self.y0
    }

    /// Width and height.
    #[must_use]
    pub fn size(self) -> Size {
        Size::new(self.width(), self.height())
    }

    /// Lower-left corner.
    #[must_use]
    pub fn origin(self) -> Point {
        Point::new(self.x0, self.y0)
    }

    /// Centre.
    #[must_use]
    pub fn center(self) -> Point {
        Point::new((self.x0 + self.x1) / 2.0, (self.y0 + self.y1) / 2.0)
    }

    /// Whether width or height is at most [`crate::EPS`].
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.width() <= crate::EPS || self.height() <= crate::EPS
    }

    /// Whether all four edges are within [`crate::EPS`].
    #[must_use]
    pub fn approx_eq(self, other: Self) -> bool {
        approx_eq(self.x0, other.x0)
            && approx_eq(self.y0, other.y0)
            && approx_eq(self.x1, other.x1)
            && approx_eq(self.y1, other.y1)
    }

    /// Whether `p` lies inside or on the edge (with [`crate::EPS`] tolerance).
    #[must_use]
    pub fn contains_point(self, p: Point) -> bool {
        p.x >= self.x0 - crate::EPS
            && p.x <= self.x1 + crate::EPS
            && p.y >= self.y0 - crate::EPS
            && p.y <= self.y1 + crate::EPS
    }

    /// Whether `other` lies completely inside (with [`crate::EPS`] tolerance).
    #[must_use]
    pub fn contains_rect(self, other: Self) -> bool {
        other.x0 >= self.x0 - crate::EPS
            && other.x1 <= self.x1 + crate::EPS
            && other.y0 >= self.y0 - crate::EPS
            && other.y1 <= self.y1 + crate::EPS
    }

    /// The overlap, or `None` if it is empty (see [`Rect::is_empty`]).
    #[must_use]
    pub fn intersect(self, other: Self) -> Option<Self> {
        let r = Self {
            x0: self.x0.max(other.x0),
            y0: self.y0.max(other.y0),
            x1: self.x1.min(other.x1),
            y1: self.y1.min(other.y1),
        };
        (!r.is_empty() && r.x0 <= r.x1 && r.y0 <= r.y1).then_some(r)
    }

    /// The smallest rectangle containing both.
    #[must_use]
    pub fn union(self, other: Self) -> Self {
        Self {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }

    /// Moves the rectangle.
    #[must_use]
    pub fn translate(self, dx: f64, dy: f64) -> Self {
        Self {
            x0: self.x0 + dx,
            y0: self.y0 + dy,
            x1: self.x1 + dx,
            y1: self.y1 + dy,
        }
    }

    /// Shrinks by `insets`; edges that would cross meet in the middle.
    #[must_use]
    pub fn inset(self, insets: Insets) -> Self {
        let mut x0 = self.x0 + insets.left;
        let mut x1 = self.x1 - insets.right;
        let mut y0 = self.y0 + insets.bottom;
        let mut y1 = self.y1 - insets.top;
        if x0 > x1 {
            let mid = (x0 + x1) / 2.0;
            (x0, x1) = (mid, mid);
        }
        if y0 > y1 {
            let mid = (y0 + y1) / 2.0;
            (y0, y1) = (mid, mid);
        }
        Self { x0, y0, x1, y1 }
    }

    /// Grows by `insets` (bleed around a trim box).
    #[must_use]
    pub fn outset(self, insets: Insets) -> Self {
        Self::new(
            self.x0 - insets.left,
            self.y0 - insets.bottom,
            self.x1 + insets.right,
            self.y1 + insets.top,
        )
    }

    /// The distances from the edges of `inner` to the edges of `self`.
    #[must_use]
    pub fn insets_to(self, inner: Self) -> Insets {
        Insets {
            left: inner.x0 - self.x0,
            right: self.x1 - inner.x1,
            top: self.y1 - inner.y1,
            bottom: inner.y0 - self.y0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_normalizes() {
        let r = Rect::new(10.0, 20.0, 0.0, 5.0);
        assert_eq!(r, Rect::new(0.0, 5.0, 10.0, 20.0));
        let back: Rect = serde_json::from_str(r#"{"x0":10,"y0":20,"x1":0,"y1":5}"#).unwrap();
        assert_eq!(back, r);
    }

    #[test]
    fn rect_operations() {
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        let b = Rect::new(5.0, 5.0, 15.0, 15.0);
        assert_eq!(a.intersect(b), Some(Rect::new(5.0, 5.0, 10.0, 10.0)));
        assert_eq!(a.intersect(Rect::new(10.0, 0.0, 20.0, 10.0)), None);
        assert_eq!(a.union(b), Rect::new(0.0, 0.0, 15.0, 15.0));
        let i = Insets {
            left: 1.0,
            right: 2.0,
            top: 3.0,
            bottom: 4.0,
        };
        let inner = a.inset(i);
        assert_eq!(inner, Rect::new(1.0, 4.0, 8.0, 7.0));
        assert_eq!(a.insets_to(inner), i);
        assert!(inner.outset(i).approx_eq(a));
        assert_eq!(a.inset(Insets::uniform(6.0)), Rect::new(5.0, 5.0, 5.0, 5.0));
    }

    #[test]
    fn length_types_convert() {
        let s = Size::new(Length::mm(25.4), Length::inch(2.0)).to_pt();
        assert!(s.approx_eq(Size::new(72.0, 144.0)));
        assert!(s.is_portrait());
        let json = serde_json::to_string(&Size::new(Length::mm(210.0), Length::mm(297.0))).unwrap();
        assert_eq!(json, r#"{"w":"210mm","h":"297mm"}"#);
    }
}
