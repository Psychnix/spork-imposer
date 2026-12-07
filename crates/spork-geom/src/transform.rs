// SPDX-License-Identifier: GPL-3.0-or-later

//! Rotations and affine transformations in PDF convention.
//!
//! All rotations in this crate turn **clockwise** as seen on screen, like the `/Rotate` entry
//! of a PDF page. Quarter turns are exact (no trigonometry, ADR-0016); free angles use `libm`,
//! which gives the same bits on every platform.

use std::borrow::Cow;
use std::fmt;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{Point, Rect, Size, approx_eq};

/// A quarter turn clockwise: 0, 90, 180 or 270 degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Quadrant {
    /// No rotation.
    #[default]
    R0,
    /// 90 degrees clockwise.
    R90,
    /// 180 degrees.
    R180,
    /// 270 degrees clockwise (90 counter-clockwise).
    R270,
}

impl Quadrant {
    /// All four, in order.
    pub const ALL: [Self; 4] = [Self::R0, Self::R90, Self::R180, Self::R270];

    /// Number of quarter turns, 0 to 3.
    #[must_use]
    pub fn turns(self) -> u8 {
        match self {
            Self::R0 => 0,
            Self::R90 => 1,
            Self::R180 => 2,
            Self::R270 => 3,
        }
    }

    /// From a number of quarter turns; negative values turn counter-clockwise.
    #[must_use]
    pub fn from_turns(turns: i64) -> Self {
        match turns.rem_euclid(4) {
            0 => Self::R0,
            1 => Self::R90,
            2 => Self::R180,
            _ => Self::R270,
        }
    }

    /// The angle in degrees, 0 to 270.
    #[must_use]
    pub fn degrees(self) -> u16 {
        u16::from(self.turns()) * 90
    }

    /// From any multiple of 90 degrees (as in a PDF `/Rotate` entry), else `None`.
    #[must_use]
    pub fn from_degrees(degrees: i64) -> Option<Self> {
        (degrees % 90 == 0).then(|| Self::from_turns(degrees / 90))
    }

    /// Both rotations one after the other.
    #[must_use]
    pub fn then(self, next: Self) -> Self {
        Self::from_turns(i64::from(self.turns()) + i64::from(next.turns()))
    }

    /// The rotation that undoes this one.
    #[must_use]
    pub fn inverse(self) -> Self {
        Self::from_turns(-i64::from(self.turns()))
    }

    /// Whether width and height swap (90 and 270).
    #[must_use]
    pub fn is_sideways(self) -> bool {
        matches!(self, Self::R90 | Self::R270)
    }

    /// The size after the rotation.
    #[must_use]
    pub fn rotate_size(self, size: Size) -> Size {
        if self.is_sideways() {
            size.swapped()
        } else {
            size
        }
    }
}

impl fmt::Display for Quadrant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}°", self.degrees())
    }
}

impl Serialize for Quadrant {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u16(self.degrees())
    }
}

impl<'de> Deserialize<'de> for Quadrant {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let degrees = i64::deserialize(deserializer)?;
        match degrees {
            0 | 90 | 180 | 270 => Ok(Self::from_turns(degrees / 90)),
            other => Err(serde::de::Error::custom(format!(
                "rotation must be 0, 90, 180 or 270, not {other}"
            ))),
        }
    }
}

impl JsonSchema for Quadrant {
    fn schema_name() -> Cow<'static, str> {
        "Quadrant".into()
    }

    fn schema_id() -> Cow<'static, str> {
        "spork_geom::Quadrant".into()
    }

    fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "Quarter turn clockwise in degrees.",
            "type": "integer",
            "enum": [0, 90, 180, 270]
        })
    }
}

/// A rotation clockwise: a quarter turn, or a free angle for tiles and nesting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rotation {
    /// Exact quarter turn.
    Quadrant(Quadrant),
    /// Free angle in degrees, normalized to `0 <= deg < 360` and never a multiple of 90.
    Free(f64),
}

impl Default for Rotation {
    fn default() -> Self {
        Self::Quadrant(Quadrant::R0)
    }
}

impl Rotation {
    /// From degrees clockwise. Multiples of 90 become a [`Quadrant`]; `None` if not finite.
    #[must_use]
    pub fn from_degrees(degrees: f64) -> Option<Self> {
        if !degrees.is_finite() {
            return None;
        }
        let normalized = degrees.rem_euclid(360.0) + 0.0;
        // rem_euclid may round up to exactly 360 for tiny negative inputs.
        let normalized = if normalized >= 360.0 { 0.0 } else { normalized };
        if normalized % 90.0 == 0.0 {
            // The float is a whole multiple of 90 in 0..=270; the cast is exact.
            #[allow(clippy::cast_possible_truncation)]
            let turns = (normalized / 90.0) as i64;
            Some(Self::Quadrant(Quadrant::from_turns(turns)))
        } else {
            Some(Self::Free(normalized))
        }
    }

    /// The angle in degrees clockwise.
    #[must_use]
    pub fn degrees(self) -> f64 {
        match self {
            Self::Quadrant(q) => f64::from(q.degrees()),
            Self::Free(deg) => deg,
        }
    }

    /// The rotation about the origin.
    #[must_use]
    pub fn transform(self) -> Transform {
        match self {
            Self::Quadrant(q) => Transform::quadrant(q),
            Self::Free(deg) => Transform::rotate_cw(deg),
        }
    }
}

impl From<Quadrant> for Rotation {
    fn from(q: Quadrant) -> Self {
        Self::Quadrant(q)
    }
}

impl Serialize for Rotation {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Quadrant(q) => q.serialize(serializer),
            Self::Free(deg) => serializer.serialize_f64(*deg),
        }
    }
}

impl<'de> Deserialize<'de> for Rotation {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let degrees = f64::deserialize(deserializer)?;
        Self::from_degrees(degrees)
            .ok_or_else(|| serde::de::Error::custom("rotation must be a finite angle"))
    }
}

impl JsonSchema for Rotation {
    fn schema_name() -> Cow<'static, str> {
        "Rotation".into()
    }

    fn schema_id() -> Cow<'static, str> {
        "spork_geom::Rotation".into()
    }

    fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "Rotation clockwise in degrees; multiples of 90 are exact quarter turns.",
            "type": "number"
        })
    }
}

/// An affine transformation `[a b c d e f]` as in PDF: `x' = a·x + c·y + e`,
/// `y' = b·x + d·y + f`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Transform {
    /// Scale x / rotation.
    pub a: f64,
    /// Rotation / skew.
    pub b: f64,
    /// Rotation / skew.
    pub c: f64,
    /// Scale y / rotation.
    pub d: f64,
    /// Translation x.
    pub e: f64,
    /// Translation y.
    pub f: f64,
}

impl Default for Transform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Transform {
    /// Changes nothing.
    pub const IDENTITY: Self = Self::new(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);

    /// Creates a transformation from the six PDF numbers.
    #[must_use]
    pub const fn new(a: f64, b: f64, c: f64, d: f64, e: f64, f: f64) -> Self {
        Self { a, b, c, d, e, f }
    }

    /// Moves by `dx`, `dy`.
    #[must_use]
    pub const fn translate(dx: f64, dy: f64) -> Self {
        Self::new(1.0, 0.0, 0.0, 1.0, dx, dy)
    }

    /// Scales about the origin.
    #[must_use]
    pub const fn scale(sx: f64, sy: f64) -> Self {
        Self::new(sx, 0.0, 0.0, sy, 0.0, 0.0)
    }

    /// Exact quarter turn clockwise about the origin.
    #[must_use]
    pub const fn quadrant(q: Quadrant) -> Self {
        match q {
            Quadrant::R0 => Self::IDENTITY,
            Quadrant::R90 => Self::new(0.0, -1.0, 1.0, 0.0, 0.0, 0.0),
            Quadrant::R180 => Self::new(-1.0, 0.0, 0.0, -1.0, 0.0, 0.0),
            Quadrant::R270 => Self::new(0.0, 1.0, -1.0, 0.0, 0.0, 0.0),
        }
    }

    /// Rotation clockwise by `degrees` about the origin; exact for multiples of 90.
    #[must_use]
    pub fn rotate_cw(degrees: f64) -> Self {
        if let Some(Rotation::Quadrant(q)) = Rotation::from_degrees(degrees) {
            return Self::quadrant(q);
        }
        let rad = degrees.to_radians();
        let (sin, cos) = (libm::sin(rad), libm::cos(rad));
        Self::new(cos, -sin, sin, cos, 0.0, 0.0)
    }

    /// A quarter turn that keeps the content in the first quadrant: an object of `size` at the
    /// origin ends up at the origin again, with the rotated size.
    #[must_use]
    pub fn quadrant_in_place(q: Quadrant, size: Size) -> Self {
        let rotated = Self::quadrant(q);
        match q {
            Quadrant::R0 => rotated,
            Quadrant::R90 => rotated.then(Self::translate(0.0, size.w)),
            Quadrant::R180 => rotated.then(Self::translate(size.w, size.h)),
            Quadrant::R270 => rotated.then(Self::translate(size.h, 0.0)),
        }
    }

    /// Mirrors left to right within `width` (x → width − x).
    #[must_use]
    pub const fn mirror_x(width: f64) -> Self {
        Self::new(-1.0, 0.0, 0.0, 1.0, width, 0.0)
    }

    /// Mirrors top to bottom within `height` (y → height − y).
    #[must_use]
    pub const fn mirror_y(height: f64) -> Self {
        Self::new(1.0, 0.0, 0.0, -1.0, 0.0, height)
    }

    /// First `self`, then `next`. In PDF terms this is the matrix product `self × next`.
    #[must_use]
    pub fn then(self, next: Self) -> Self {
        Self::new(
            self.a * next.a + self.b * next.c,
            self.a * next.b + self.b * next.d,
            self.c * next.a + self.d * next.c,
            self.c * next.b + self.d * next.d,
            self.e * next.a + self.f * next.c + next.e,
            self.e * next.b + self.f * next.d + next.f,
        )
    }

    /// The determinant of the linear part.
    #[must_use]
    pub fn determinant(self) -> f64 {
        self.a * self.d - self.b * self.c
    }

    /// The inverse, or `None` if the transformation collapses the plane.
    #[must_use]
    pub fn inverse(self) -> Option<Self> {
        let det = self.determinant();
        if det.abs() <= f64::EPSILON || !det.is_finite() {
            return None;
        }
        let a = self.d / det;
        let b = -self.b / det;
        let c = -self.c / det;
        let d = self.a / det;
        Some(Self::new(
            a,
            b,
            c,
            d,
            -(self.e * a + self.f * c),
            -(self.e * b + self.f * d),
        ))
    }

    /// Applies the transformation to a point.
    #[must_use]
    pub fn apply(self, p: Point) -> Point {
        Point::new(
            self.a * p.x + self.c * p.y + self.e,
            self.b * p.x + self.d * p.y + self.f,
        )
    }

    /// The bounding box of the transformed rectangle (exact for quarter turns).
    #[must_use]
    pub fn apply_rect(self, r: Rect) -> Rect {
        let corners = [
            self.apply(Point::new(r.x0, r.y0)),
            self.apply(Point::new(r.x1, r.y0)),
            self.apply(Point::new(r.x0, r.y1)),
            self.apply(Point::new(r.x1, r.y1)),
        ];
        let mut out = Rect::new(corners[0].x, corners[0].y, corners[0].x, corners[0].y);
        for c in &corners[1..] {
            out = out.union(Rect::new(c.x, c.y, c.x, c.y));
        }
        out
    }

    /// Whether all six numbers are within [`crate::EPS`].
    #[must_use]
    pub fn approx_eq(self, other: Self) -> bool {
        approx_eq(self.a, other.a)
            && approx_eq(self.b, other.b)
            && approx_eq(self.c, other.c)
            && approx_eq(self.d, other.d)
            && approx_eq(self.e, other.e)
            && approx_eq(self.f, other.f)
    }

    /// The six numbers in PDF order.
    #[must_use]
    pub fn to_array(self) -> [f64; 6] {
        [self.a, self.b, self.c, self.d, self.e, self.f]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quadrants_compose() {
        assert_eq!(Quadrant::R90.then(Quadrant::R270), Quadrant::R0);
        assert_eq!(Quadrant::R180.then(Quadrant::R180), Quadrant::R0);
        assert_eq!(Quadrant::from_degrees(-90), Some(Quadrant::R270));
        assert_eq!(Quadrant::from_degrees(450), Some(Quadrant::R90));
        assert_eq!(Quadrant::from_degrees(45), None);
        for q in Quadrant::ALL {
            assert_eq!(q.then(q.inverse()), Quadrant::R0);
        }
    }

    #[test]
    fn quarter_turn_is_clockwise() {
        // The top-left corner of a portrait page moves to the top right.
        let t = Transform::quadrant_in_place(Quadrant::R90, Size::new(100.0, 200.0));
        assert_eq!(t.apply(Point::new(0.0, 200.0)), Point::new(200.0, 100.0));
        assert_eq!(t.apply(Point::new(0.0, 0.0)), Point::new(0.0, 100.0));
        let r = t.apply_rect(Rect::new(0.0, 0.0, 100.0, 200.0));
        assert_eq!(r, Rect::new(0.0, 0.0, 200.0, 100.0));
    }

    #[test]
    fn in_place_rotation_keeps_the_origin() {
        let size = Size::new(30.0, 70.0);
        for q in Quadrant::ALL {
            let r = Transform::quadrant_in_place(q, size).apply_rect(Rect::from_size(size));
            assert_eq!(r, Rect::from_size(q.rotate_size(size)), "{q}");
        }
    }

    #[test]
    fn rotation_normalizes() {
        assert_eq!(
            Rotation::from_degrees(-90.0),
            Some(Rotation::Quadrant(Quadrant::R270))
        );
        assert_eq!(Rotation::from_degrees(375.0), Some(Rotation::Free(15.0)));
        assert_eq!(Rotation::from_degrees(f64::NAN), None);
        assert_eq!(
            Transform::rotate_cw(180.0),
            Transform::quadrant(Quadrant::R180)
        );
        let t = Transform::rotate_cw(30.0);
        assert!(
            t.apply(Point::new(0.0, 1.0))
                .approx_eq(Point::new(0.5, 0.866_025_403_784_438_6))
        );
    }

    #[test]
    fn serde_of_rotations() {
        assert_eq!(serde_json::to_string(&Quadrant::R270).unwrap(), "270");
        assert!(serde_json::from_str::<Quadrant>("45").is_err());
        let r: Rotation = serde_json::from_str("90").unwrap();
        assert_eq!(r, Rotation::Quadrant(Quadrant::R90));
        assert_eq!(
            serde_json::to_string(&Rotation::Free(12.5)).unwrap(),
            "12.5"
        );
    }

    #[test]
    fn then_and_inverse() {
        let t = Transform::translate(10.0, 5.0)
            .then(Transform::quadrant(Quadrant::R90))
            .then(Transform::scale(2.0, 3.0));
        let p = Point::new(3.0, 4.0);
        let manual = Point::new(2.0 * (4.0 + 5.0), 3.0 * -(3.0 + 10.0));
        assert_eq!(t.apply(p), manual);
        let inv = t.inverse().unwrap();
        assert!(inv.apply(t.apply(p)).approx_eq(p));
        assert!(t.then(inv).approx_eq(Transform::IDENTITY));
        assert_eq!(Transform::scale(0.0, 1.0).inverse(), None);
    }
}
