// SPDX-License-Identifier: GPL-3.0-or-later

//! The icons of the shell, drawn with strokes and a few fills (no font, no image files, so no
//! third-party material). Each icon is drawn into a square and scales with it; the stroke width
//! follows the size (1.5 px at 20 px). The pictogram set of the release (plan 11, M13) can
//! replace this module without touching its callers.

use egui::epaint::StrokeKind;
use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2};

/// An icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    /// Window: minimise.
    Minimize,
    /// Window: maximise.
    Maximize,
    /// Window: restore.
    Restore,
    /// Window, tab and toast: close.
    Close,
    /// New.
    Plus,
    /// Opens a menu.
    ChevronDown,
    /// Moves up.
    ChevronUp,
    /// Tool: select.
    Select,
    /// Tool: hand.
    Hand,
    /// Tool: zoom.
    Zoom,
    /// Tool: assign pages.
    Assign,
    /// Tool: transform slots.
    Transform,
    /// Tool: marks.
    Mark,
    /// Tool: guides.
    Guide,
    /// Tool: measure.
    Measure,
    /// Tool: text.
    Text,
    /// Undo.
    Undo,
    /// Redo.
    Redo,
    /// Finding: warning.
    Warning,
    /// Finding: note.
    Info,
    /// Finding: error.
    Error,
    /// Check mark, "all well".
    Check,
    /// Read-only, and the lock of an item of the structure.
    Lock,
    /// The eye of an item of the structure: shown.
    Eye,
    /// Search field.
    Search,
    /// Unsaved changes, and a state light.
    Dot,
    /// Field origin: set by hand (`✎`, `panels-core.md` 5.2).
    Pencil,
    /// Field origin: from a preset (`⬡`).
    Hexagon,
    /// Linked values (the chain of `LinkedInsets`).
    Chain,
    /// Values that are set one by one.
    ChainBroken,
    /// Swap width and height.
    Swap,
}

impl Icon {
    /// Every icon, for the gallery and the tests.
    pub const ALL: [Icon; 31] = [
        Icon::Minimize,
        Icon::Maximize,
        Icon::Restore,
        Icon::Close,
        Icon::Plus,
        Icon::ChevronDown,
        Icon::ChevronUp,
        Icon::Select,
        Icon::Hand,
        Icon::Zoom,
        Icon::Assign,
        Icon::Transform,
        Icon::Mark,
        Icon::Guide,
        Icon::Measure,
        Icon::Text,
        Icon::Undo,
        Icon::Redo,
        Icon::Warning,
        Icon::Info,
        Icon::Error,
        Icon::Check,
        Icon::Lock,
        Icon::Eye,
        Icon::Search,
        Icon::Dot,
        Icon::Pencil,
        Icon::Hexagon,
        Icon::Chain,
        Icon::ChainBroken,
        Icon::Swap,
    ];
}

/// Draws `icon` into `rect` (the largest centred square of it) with `colour`.
pub fn paint(painter: &Painter, rect: Rect, icon: Icon, colour: Color32) {
    let side = rect.width().min(rect.height());
    let square = Rect::from_center_size(rect.center(), Vec2::splat(side));
    let width = (side * 0.075).max(1.0);
    let stroke = Stroke::new(width, colour);
    let at = |x: f32, y: f32| pos2(square.min.x + x * side, square.min.y + y * side);
    let line = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([at(a.0, a.1), at(b.0, b.1)], stroke);
    };
    let poly = |points: &[(f32, f32)], closed: bool| {
        let points: Vec<Pos2> = points.iter().map(|p| at(p.0, p.1)).collect();
        painter.add(if closed {
            Shape::closed_line(points, stroke)
        } else {
            Shape::line(points, stroke)
        });
    };
    let outline = |a: (f32, f32), b: (f32, f32), radius: u8| {
        painter.rect_stroke(
            Rect::from_two_pos(at(a.0, a.1), at(b.0, b.1)),
            CornerRadius::same(radius),
            stroke,
            StrokeKind::Inside,
        );
    };
    let circle = |c: (f32, f32), r: f32| {
        painter.circle_stroke(at(c.0, c.1), r * side, stroke);
    };
    match icon {
        Icon::Minimize => line((0.2, 0.62), (0.8, 0.62)),
        Icon::Maximize => outline((0.22, 0.22), (0.78, 0.78), 0),
        Icon::Restore => {
            poly(
                &[
                    (0.34, 0.34),
                    (0.34, 0.2),
                    (0.8, 0.2),
                    (0.8, 0.66),
                    (0.66, 0.66),
                ],
                false,
            );
            outline((0.2, 0.34), (0.66, 0.8), 0);
        }
        Icon::Close => {
            line((0.24, 0.24), (0.76, 0.76));
            line((0.76, 0.24), (0.24, 0.76));
        }
        Icon::Plus => {
            line((0.5, 0.2), (0.5, 0.8));
            line((0.2, 0.5), (0.8, 0.5));
        }
        Icon::ChevronDown => poly(&[(0.28, 0.4), (0.5, 0.62), (0.72, 0.4)], false),
        Icon::ChevronUp => poly(&[(0.28, 0.6), (0.5, 0.38), (0.72, 0.6)], false),
        Icon::Select => poly(
            &[
                (0.28, 0.1),
                (0.28, 0.8),
                (0.45, 0.64),
                (0.6, 0.9),
                (0.7, 0.84),
                (0.55, 0.59),
                (0.78, 0.59),
            ],
            true,
        ),
        Icon::Hand => {
            for x in [0.32, 0.46, 0.6, 0.74] {
                line((x, 0.24), (x, 0.5));
            }
            outline((0.25, 0.45), (0.81, 0.86), 3);
            line((0.25, 0.64), (0.12, 0.5));
        }
        Icon::Zoom => {
            circle((0.43, 0.43), 0.27);
            line((0.63, 0.63), (0.88, 0.88));
            line((0.31, 0.43), (0.55, 0.43));
            line((0.43, 0.31), (0.43, 0.55));
        }
        Icon::Assign => {
            outline((0.12, 0.14), (0.46, 0.6), 1);
            outline((0.56, 0.42), (0.9, 0.86), 1);
            line((0.3, 0.7), (0.5, 0.7));
            poly(&[(0.44, 0.63), (0.52, 0.7), (0.44, 0.77)], false);
        }
        Icon::Transform => {
            outline((0.26, 0.26), (0.74, 0.74), 0);
            for (x, y) in [(0.26, 0.26), (0.74, 0.26), (0.26, 0.74), (0.74, 0.74)] {
                painter.rect_filled(
                    Rect::from_center_size(at(x, y), Vec2::splat(side * 0.16)),
                    CornerRadius::ZERO,
                    colour,
                );
            }
        }
        Icon::Mark => {
            circle((0.5, 0.5), 0.2);
            line((0.5, 0.1), (0.5, 0.9));
            line((0.1, 0.5), (0.9, 0.5));
        }
        Icon::Guide => {
            for (a, b) in [(0.12, 0.28), (0.38, 0.54), (0.64, 0.8)] {
                line((0.5, a), (0.5, b));
            }
            poly(&[(0.3, 0.86), (0.7, 0.86), (0.5, 0.94)], true);
        }
        Icon::Measure => {
            line((0.15, 0.85), (0.85, 0.15));
            line((0.15, 0.85), (0.15, 0.62));
            line((0.15, 0.85), (0.38, 0.85));
            line((0.85, 0.15), (0.85, 0.38));
            line((0.85, 0.15), (0.62, 0.15));
        }
        Icon::Text => {
            line((0.22, 0.22), (0.78, 0.22));
            line((0.5, 0.22), (0.5, 0.84));
            line((0.38, 0.84), (0.62, 0.84));
        }
        Icon::Undo | Icon::Redo => {
            let flip = icon == Icon::Redo;
            let x = |v: f32| if flip { 1.0 - v } else { v };
            let mut points = Vec::new();
            for i in 0..=8 {
                let angle = std::f32::consts::PI * (0.15 + 0.85 * (i as f32 / 8.0));
                // An arc open to the left that ends in an arrow head at the top.
                points.push((x(0.5 + 0.3 * angle.cos()), 0.6 - 0.28 * angle.sin()));
            }
            poly(&points, false);
            poly(&[(x(0.14), 0.22), (x(0.2), 0.42), (x(0.4), 0.38)], false);
        }
        Icon::Warning => {
            poly(&[(0.5, 0.14), (0.9, 0.82), (0.1, 0.82)], true);
            line((0.5, 0.4), (0.5, 0.6));
            painter.circle_filled(at(0.5, 0.71), width * 0.7, colour);
        }
        Icon::Info => {
            circle((0.5, 0.5), 0.38);
            line((0.5, 0.46), (0.5, 0.7));
            painter.circle_filled(at(0.5, 0.31), width * 0.7, colour);
        }
        Icon::Error => {
            circle((0.5, 0.5), 0.38);
            line((0.36, 0.36), (0.64, 0.64));
            line((0.64, 0.36), (0.36, 0.64));
        }
        Icon::Check => poly(&[(0.2, 0.52), (0.42, 0.74), (0.8, 0.28)], false),
        Icon::Lock => {
            outline((0.24, 0.45), (0.76, 0.86), 2);
            poly(
                &[
                    (0.34, 0.45),
                    (0.34, 0.3),
                    (0.42, 0.18),
                    (0.58, 0.18),
                    (0.66, 0.3),
                    (0.66, 0.45),
                ],
                false,
            );
        }
        Icon::Eye => {
            poly(
                &[
                    (0.08, 0.5),
                    (0.3, 0.3),
                    (0.5, 0.24),
                    (0.7, 0.3),
                    (0.92, 0.5),
                    (0.7, 0.7),
                    (0.5, 0.76),
                    (0.3, 0.7),
                ],
                true,
            );
            circle((0.5, 0.5), 0.12);
        }
        Icon::Search => {
            circle((0.43, 0.43), 0.27);
            line((0.63, 0.63), (0.88, 0.88));
        }
        Icon::Dot => {
            painter.circle_filled(at(0.5, 0.5), side * 0.2, colour);
        }
        Icon::Pencil => {
            poly(
                &[
                    (0.2, 0.8),
                    (0.24, 0.62),
                    (0.66, 0.2),
                    (0.8, 0.34),
                    (0.38, 0.76),
                ],
                true,
            );
            line((0.58, 0.28), (0.72, 0.42));
        }
        Icon::Hexagon => poly(
            &[
                (0.5, 0.12),
                (0.83, 0.31),
                (0.83, 0.69),
                (0.5, 0.88),
                (0.17, 0.69),
                (0.17, 0.31),
            ],
            true,
        ),
        Icon::Chain => {
            outline((0.1, 0.36), (0.52, 0.64), 4);
            outline((0.48, 0.36), (0.9, 0.64), 4);
        }
        Icon::ChainBroken => {
            outline((0.08, 0.36), (0.42, 0.64), 4);
            outline((0.58, 0.36), (0.92, 0.64), 4);
        }
        Icon::Swap => {
            line((0.15, 0.36), (0.85, 0.36));
            poly(&[(0.7, 0.2), (0.86, 0.36), (0.7, 0.52)], false);
            line((0.85, 0.66), (0.15, 0.66));
            poly(&[(0.3, 0.5), (0.14, 0.66), (0.3, 0.82)], false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    /// Every icon stays inside its square (plus half a stroke) and draws something.
    #[test]
    fn every_icon_draws_inside_its_square() {
        let ctx = egui::Context::default();
        for size in [16.0, 20.0, 32.0] {
            for icon in Icon::ALL {
                let square = Rect::from_min_size(pos2(50.0, 50.0), Vec2::splat(size));
                let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    let painter = ui.painter().clone();
                    paint(&painter, square, icon, Color32::WHITE);
                });
                output.textures_delta.clear();
                let bounds = output
                    .shapes
                    .iter()
                    .map(|s| s.shape.visual_bounding_rect())
                    .fold(Rect::NOTHING, Rect::union);
                assert!(bounds.is_positive(), "{icon:?} draws nothing at {size}");
                let slack = square.expand(size * 0.04 + 1.0);
                assert!(
                    slack.contains_rect(bounds),
                    "{icon:?} at {size}: {bounds:?} leaves {square:?}"
                );
            }
        }
    }

    #[test]
    fn a_wide_rectangle_draws_a_centred_square() {
        let ctx = egui::Context::default();
        let wide = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 20.0));
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.painter().clone();
            paint(&painter, wide, Icon::Plus, Color32::WHITE);
        });
        output.textures_delta.clear();
        let bounds = output
            .shapes
            .iter()
            .map(|s| s.shape.visual_bounding_rect())
            .fold(Rect::NOTHING, Rect::union);
        assert!((bounds.center().x - 50.0).abs() < 1.0, "{bounds:?}");
    }
}
