// SPDX-License-Identifier: GPL-3.0-or-later

//! Simple vector drawings for cut plans, imposition schemes, folding dummies and the job
//! report (spec `docs/specs/exporte.md` section 9).
//!
//! `spork-exports` builds a [`Drawing`]; `spork_pdf::drawing::write` turns it into PDF bytes.
//! Coordinates are points with the origin at the lower left of the page, as everywhere in
//! the model.

use serde::{Deserialize, Serialize};
use spork_geom::{Point, Size, Transform};

use crate::imposed::Path;

/// A drawing of one or more pages.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drawing {
    /// Document title (PDF `/Title`).
    pub title: String,
    /// Pages in order.
    pub pages: Vec<DrawPage>,
}

/// One page of a drawing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawPage {
    /// Page size in points.
    pub size: Size,
    /// Items, painted in order.
    pub items: Vec<DrawItem>,
}

/// Something painted on a page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DrawItem {
    /// A path, stroked, filled or both (fill first).
    Path {
        /// Outline.
        path: Path,
        /// Stroke, if any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stroke: Option<Pen>,
        /// Fill colour (non-zero winding), if any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fill: Option<Color>,
    },
    /// One line of text in the built-in sans-serif font.
    Text {
        /// Text.
        text: String,
        /// Anchor point on the baseline.
        at: Point,
        /// Font size in points.
        size: f64,
        /// Rotation about `at` in degrees, counter-clockwise.
        #[serde(default)]
        angle: f64,
        /// Which point of the text lies at `at`.
        #[serde(default)]
        anchor: TextAnchor,
        /// Bold face.
        #[serde(default)]
        bold: bool,
        /// Colour.
        #[serde(default)]
        color: Color,
    },
    /// Items drawn in their own coordinate system.
    Group {
        /// Group space to the space around it.
        transform: Transform,
        /// Items.
        items: Vec<DrawItem>,
    },
}

/// Stroke of a path.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pen {
    /// Colour.
    #[serde(default)]
    pub color: Color,
    /// Line width in points.
    pub width: f64,
    /// Dash pattern in points; empty for solid lines.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dash: Vec<f64>,
}

impl Pen {
    /// A solid pen.
    #[must_use]
    pub fn solid(color: Color, width: f64) -> Self {
        Self {
            color,
            width,
            dash: Vec::new(),
        }
    }

    /// A dashed pen.
    #[must_use]
    pub fn dashed(color: Color, width: f64, dash: Vec<f64>) -> Self {
        Self { color, width, dash }
    }
}

/// Device colour of a drawing; every component from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Color {
    /// Grey level: 0 black, 1 white.
    Gray {
        /// Level.
        level: f64,
    },
    /// RGB.
    Rgb {
        /// Red.
        r: f64,
        /// Green.
        g: f64,
        /// Blue.
        b: f64,
    },
    /// CMYK.
    Cmyk {
        /// Cyan.
        c: f64,
        /// Magenta.
        m: f64,
        /// Yellow.
        y: f64,
        /// Black.
        k: f64,
    },
}

impl Color {
    /// Black.
    pub const BLACK: Self = Self::Gray { level: 0.0 };
    /// White.
    pub const WHITE: Self = Self::Gray { level: 1.0 };
}

impl Default for Color {
    fn default() -> Self {
        Self::BLACK
    }
}

/// Horizontal alignment of text at its anchor point.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAnchor {
    /// The text starts at the point.
    #[default]
    Start,
    /// The text is centred on the point.
    Middle,
    /// The text ends at the point.
    End,
}

#[cfg(test)]
mod tests {
    use super::*;
    use spork_geom::Rect;

    #[test]
    fn round_trips_through_json() {
        let drawing = Drawing {
            title: "Plan".into(),
            pages: vec![DrawPage {
                size: Size::new(595.276, 841.89),
                items: vec![
                    DrawItem::Path {
                        path: Path::rect(Rect::new(10.0, 10.0, 100.0, 50.0)),
                        stroke: Some(Pen::dashed(Color::BLACK, 0.5, vec![3.0, 2.0])),
                        fill: Some(Color::Cmyk {
                            c: 0.0,
                            m: 0.0,
                            y: 0.0,
                            k: 0.1,
                        }),
                    },
                    DrawItem::Group {
                        transform: Transform::translate(5.0, 5.0),
                        items: vec![DrawItem::Text {
                            text: "1".into(),
                            at: Point::new(0.0, 0.0),
                            size: 9.0,
                            angle: 90.0,
                            anchor: TextAnchor::Middle,
                            bold: true,
                            color: Color::Rgb {
                                r: 1.0,
                                g: 0.0,
                                b: 0.0,
                            },
                        }],
                    },
                ],
            }],
        };
        let text = serde_json::to_string(&drawing).expect("serialize");
        let back: Drawing = serde_json::from_str(&text).expect("deserialize");
        assert_eq!(back, drawing);
    }
}
