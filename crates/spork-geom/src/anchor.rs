// SPDX-License-Identifier: GPL-3.0-or-later

//! Anchors, sheet sides and edges.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Point, Quadrant, Rect, Size};

/// One of nine reference points of a box (corners, edge centres, centre).
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Anchor9 {
    /// Top left.
    TopLeft,
    /// Top centre.
    Top,
    /// Top right.
    TopRight,
    /// Centre left.
    Left,
    /// Centre.
    #[default]
    Center,
    /// Centre right.
    Right,
    /// Bottom left.
    BottomLeft,
    /// Bottom centre.
    Bottom,
    /// Bottom right.
    BottomRight,
}

impl Anchor9 {
    /// All nine, row by row from the top.
    pub const ALL: [Self; 9] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Left,
        Self::Center,
        Self::Right,
        Self::BottomLeft,
        Self::Bottom,
        Self::BottomRight,
    ];

    /// Position as fractions of width and height, measured from the bottom left (y up).
    #[must_use]
    pub fn fractions(self) -> (f64, f64) {
        let fx = match self {
            Self::TopLeft | Self::Left | Self::BottomLeft => 0.0,
            Self::Top | Self::Center | Self::Bottom => 0.5,
            Self::TopRight | Self::Right | Self::BottomRight => 1.0,
        };
        let fy = match self {
            Self::BottomLeft | Self::Bottom | Self::BottomRight => 0.0,
            Self::Left | Self::Center | Self::Right => 0.5,
            Self::TopLeft | Self::Top | Self::TopRight => 1.0,
        };
        (fx, fy)
    }

    /// The anchor point on `rect`.
    #[must_use]
    pub fn point_on(self, rect: Rect) -> Point {
        let (fx, fy) = self.fractions();
        Point::new(rect.x0 + fx * rect.width(), rect.y0 + fy * rect.height())
    }

    /// The lower-left corner for `content` aligned in `container` at this anchor. Content larger
    /// than the container overhangs evenly according to the anchor.
    #[must_use]
    pub fn place(self, container: Rect, content: Size) -> Point {
        let (fx, fy) = self.fractions();
        Point::new(
            container.x0 + fx * (container.width() - content.w),
            container.y0 + fy * (container.height() - content.h),
        )
    }

    /// The anchor at the same place after the box is turned clockwise by `q`.
    #[must_use]
    pub fn rotated(self, q: Quadrant) -> Self {
        // Clockwise ring of the eight outer anchors; the centre stays.
        const RING: [Anchor9; 8] = [
            Anchor9::TopLeft,
            Anchor9::Top,
            Anchor9::TopRight,
            Anchor9::Right,
            Anchor9::BottomRight,
            Anchor9::Bottom,
            Anchor9::BottomLeft,
            Anchor9::Left,
        ];
        match RING.iter().position(|a| *a == self) {
            Some(i) => RING[(i + 2 * usize::from(q.turns())) % 8],
            None => self,
        }
    }
}

/// Side of a sheet.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// Front (Schöndruck).
    #[default]
    Front,
    /// Back (Widerdruck).
    Back,
}

impl Side {
    /// The other side.
    #[must_use]
    pub fn opposite(self) -> Self {
        match self {
            Self::Front => Self::Back,
            Self::Back => Self::Front,
        }
    }
}

/// An edge of a sheet or box as seen on screen.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    /// Top edge.
    #[default]
    Top,
    /// Bottom edge.
    Bottom,
    /// Left edge.
    Left,
    /// Right edge.
    Right,
}

impl Edge {
    /// All four, clockwise from the top.
    pub const ALL: [Self; 4] = [Self::Top, Self::Right, Self::Bottom, Self::Left];

    /// The opposite edge.
    #[must_use]
    pub fn opposite(self) -> Self {
        match self {
            Self::Top => Self::Bottom,
            Self::Bottom => Self::Top,
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }

    /// The edge at the same place after the box is turned clockwise by `q`.
    #[must_use]
    pub fn rotated(self, q: Quadrant) -> Self {
        let i = Self::ALL.iter().position(|e| *e == self).unwrap_or(0);
        Self::ALL[(i + usize::from(q.turns())) % 4]
    }

    /// Whether the edge runs horizontally.
    #[must_use]
    pub fn is_horizontal(self) -> bool {
        matches!(self, Self::Top | Self::Bottom)
    }
}

/// An edge of a product page, named by its role.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PageEdge {
    /// Head (Kopf).
    #[default]
    Head,
    /// Foot (Fuß).
    Foot,
    /// Spine (Bund).
    Spine,
    /// Face, the edge opposite the spine (Vorderkante).
    Face,
}

impl PageEdge {
    /// The opposite edge.
    #[must_use]
    pub fn opposite(self) -> Self {
        match self {
            Self::Head => Self::Foot,
            Self::Foot => Self::Head,
            Self::Spine => Self::Face,
            Self::Face => Self::Spine,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn place_aligns_content() {
        let container = Rect::new(0.0, 0.0, 100.0, 50.0);
        let content = Size::new(20.0, 10.0);
        assert_eq!(
            Anchor9::BottomLeft.place(container, content),
            Point::new(0.0, 0.0)
        );
        assert_eq!(
            Anchor9::Center.place(container, content),
            Point::new(40.0, 20.0)
        );
        assert_eq!(
            Anchor9::TopRight.place(container, content),
            Point::new(80.0, 40.0)
        );
        assert_eq!(Anchor9::Top.point_on(container), Point::new(50.0, 50.0));
    }

    #[test]
    fn rotations_follow_the_box() {
        assert_eq!(Anchor9::TopLeft.rotated(Quadrant::R90), Anchor9::TopRight);
        assert_eq!(Anchor9::Left.rotated(Quadrant::R90), Anchor9::Top);
        assert_eq!(Anchor9::Center.rotated(Quadrant::R270), Anchor9::Center);
        assert_eq!(Edge::Top.rotated(Quadrant::R90), Edge::Right);
        assert_eq!(Edge::Left.rotated(Quadrant::R180), Edge::Right);
        for a in Anchor9::ALL {
            assert_eq!(a.rotated(Quadrant::R90).rotated(Quadrant::R270), a);
        }
    }

    #[test]
    fn serde_names() {
        assert_eq!(
            serde_json::to_string(&Anchor9::BottomRight).unwrap(),
            "\"bottom_right\""
        );
        assert_eq!(
            serde_json::to_string(&PageEdge::Spine).unwrap(),
            "\"spine\""
        );
    }
}
