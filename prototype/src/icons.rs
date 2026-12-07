// SPDX-License-Identifier: GPL-3.0-or-later

//! Own vector icons drawn with the painter (spec section 1): 16 px grid, stroke 1.5 px, round
//! caps. No icon font and no foreign symbol set. `✎`, `⬡` and `ⓘ` are not in the bundled
//! fonts and exist only here.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, vec2};

/// All icons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    // Tools.
    /// Select.
    Select,
    /// Hand.
    Hand,
    /// Zoom.
    Zoom,
    /// Assign page.
    Assign,
    /// Transform.
    Transform,
    /// Mark.
    Mark,
    /// Guide.
    Guide,
    /// Measure.
    Measure,
    /// Text.
    Text,
    // Interface.
    /// Pencil (manual override).
    Pencil,
    /// Hexagon (from preset).
    Hexagon,
    /// Circled i.
    Info,
    /// Undo arrow.
    Undo,
    /// Redo arrow.
    Redo,
    /// Magnifier.
    Search,
    /// Plus.
    Plus,
    /// Cross.
    Close,
    /// Warning triangle.
    Warning,
    /// Check mark.
    Check,
    /// Chevron right.
    ChevronRight,
    /// Chevron down.
    ChevronDown,
    /// Pin (star outline).
    Pin,
    /// Pin (filled star).
    PinFilled,
    /// Download into tray.
    Drop,
    /// Magnet (snap).
    Snap,
    /// Align left edges.
    AlignLeft,
    /// Align horizontal centres.
    AlignCenter,
    /// Distribute horizontally.
    Distribute,
    /// Page.
    Page,
    // Product pictograms.
    /// Saddle stitched brochure.
    Brochure,
    /// Perfect bound book.
    Book,
    /// Folded flyer.
    Flyer,
    /// Business cards.
    Cards,
    /// Labels.
    Labels,
    /// Tickets.
    Tickets,
    /// Poster tiles.
    Poster,
    /// Calendar.
    Calendar,
    /// Combined form.
    Combined,
    /// Free montage.
    FreeMontage,
    /// Template.
    Template,
    // Empty states.
    /// Marks workspace.
    Marks,
    /// Folds workspace.
    Folds,
    /// Automation workspace.
    Automation,
}

struct Pen<'a> {
    painter: &'a Painter,
    origin: Pos2,
    scale: f32,
    stroke: Stroke,
}

impl Pen<'_> {
    fn p(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x, y) * self.scale
    }

    fn cap(&self, at: Pos2) {
        self.painter
            .circle_filled(at, self.stroke.width / 2.0, self.stroke.color);
    }

    fn line(&self, pts: &[(f32, f32)]) {
        let points: Vec<Pos2> = pts.iter().map(|&(x, y)| self.p(x, y)).collect();
        if let (Some(first), Some(last)) = (points.first(), points.last()) {
            self.cap(*first);
            self.cap(*last);
        }
        self.painter.add(Shape::line(points, self.stroke));
    }

    fn closed(&self, pts: &[(f32, f32)]) {
        let points: Vec<Pos2> = pts.iter().map(|&(x, y)| self.p(x, y)).collect();
        self.painter.add(Shape::closed_line(points, self.stroke));
    }

    fn rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        self.painter.rect_stroke(
            Rect::from_min_size(self.p(x, y), vec2(w, h) * self.scale),
            r * self.scale,
            self.stroke,
            egui::StrokeKind::Middle,
        );
    }

    fn fill_rect(&self, x: f32, y: f32, w: f32, h: f32) {
        self.painter.rect_filled(
            Rect::from_min_size(self.p(x, y), vec2(w, h) * self.scale),
            0.0,
            self.stroke.color.gamma_multiply(0.35),
        );
    }

    fn circle(&self, x: f32, y: f32, r: f32) {
        self.painter
            .circle_stroke(self.p(x, y), r * self.scale, self.stroke);
    }

    fn dot(&self, x: f32, y: f32, r: f32) {
        self.painter
            .circle_filled(self.p(x, y), r * self.scale, self.stroke.color);
    }

    fn fill_poly(&self, pts: &[(f32, f32)]) {
        let points: Vec<Pos2> = pts.iter().map(|&(x, y)| self.p(x, y)).collect();
        self.painter.add(Shape::convex_polygon(
            points,
            self.stroke.color,
            Stroke::NONE,
        ));
    }
}

/// Paints `icon` into `rect` (square; the 16 px grid is scaled to it). The stroke stays
/// 1.5 px at 16 px and 20 px; large pictograms use `stroke_width` 2.
pub fn paint(painter: &Painter, icon: Icon, rect: Rect, color: Color32, stroke_width: f32) {
    let side = rect.width().min(rect.height());
    let scale = side / 16.0;
    let origin = rect.center() - vec2(side, side) / 2.0;
    let pen = Pen {
        painter,
        origin,
        scale,
        stroke: Stroke::new(stroke_width, color),
    };
    draw(&pen, icon);
}

fn draw(pen: &Pen<'_>, icon: Icon) {
    match icon {
        Icon::Select => {
            pen.closed(&[
                (4.0, 2.0),
                (4.0, 12.5),
                (7.0, 9.8),
                (9.2, 14.0),
                (11.0, 13.1),
                (8.8, 8.9),
                (12.5, 8.6),
            ]);
        }
        Icon::Hand => {
            pen.line(&[(4.5, 8.0), (4.5, 5.0)]);
            pen.line(&[(7.0, 7.0), (7.0, 3.0)]);
            pen.line(&[(9.5, 7.0), (9.5, 3.5)]);
            pen.line(&[(12.0, 8.0), (12.0, 5.5)]);
            pen.line(&[
                (4.5, 8.0),
                (4.5, 10.0),
                (7.0, 14.0),
                (11.0, 14.0),
                (12.0, 11.0),
                (12.0, 8.0),
            ]);
            pen.line(&[(4.5, 8.5), (3.0, 7.0)]);
        }
        Icon::Zoom => {
            pen.circle(7.0, 7.0, 4.6);
            pen.line(&[(10.5, 10.5), (14.0, 14.0)]);
            pen.line(&[(5.0, 7.0), (9.0, 7.0)]);
            pen.line(&[(7.0, 5.0), (7.0, 9.0)]);
        }
        Icon::Assign => {
            pen.closed(&[
                (3.0, 2.0),
                (9.5, 2.0),
                (12.0, 4.5),
                (12.0, 14.0),
                (3.0, 14.0),
            ]);
            pen.line(&[(5.5, 8.0), (9.5, 8.0)]);
            pen.line(&[(8.0, 6.0), (10.0, 8.0), (8.0, 10.0)]);
        }
        Icon::Transform => {
            pen.rect(4.0, 4.0, 8.0, 8.0, 0.0);
            for (x, y) in [(4.0, 4.0), (12.0, 4.0), (4.0, 12.0), (12.0, 12.0)] {
                pen.dot(x, y, 1.3);
            }
            pen.line(&[(8.0, 4.0), (8.0, 1.5)]);
        }
        Icon::Mark => {
            pen.line(&[(2.0, 5.0), (5.0, 5.0), (5.0, 2.0)]);
            pen.line(&[(14.0, 11.0), (11.0, 11.0), (11.0, 14.0)]);
            pen.circle(8.0, 8.0, 2.0);
        }
        Icon::Guide => {
            pen.line(&[(2.0, 5.5), (14.0, 5.5)]);
            pen.line(&[(5.5, 2.0), (5.5, 14.0)]);
        }
        Icon::Measure => {
            pen.closed(&[(2.0, 10.0), (10.0, 2.0), (14.0, 6.0), (6.0, 14.0)]);
            pen.line(&[(4.5, 9.0), (6.0, 10.5)]);
            pen.line(&[(7.0, 6.5), (8.5, 8.0)]);
            pen.line(&[(9.5, 4.0), (11.0, 5.5)]);
        }
        Icon::Text => {
            pen.line(&[(3.0, 3.0), (13.0, 3.0)]);
            pen.line(&[(8.0, 3.0), (8.0, 13.5)]);
            pen.line(&[(6.0, 13.5), (10.0, 13.5)]);
        }
        Icon::Pencil => {
            pen.closed(&[
                (10.5, 2.5),
                (13.5, 5.5),
                (6.0, 13.0),
                (2.5, 13.5),
                (3.0, 10.0),
            ]);
            pen.line(&[(9.0, 4.0), (12.0, 7.0)]);
        }
        Icon::Hexagon => {
            pen.closed(&[
                (8.0, 1.8),
                (13.4, 4.9),
                (13.4, 11.1),
                (8.0, 14.2),
                (2.6, 11.1),
                (2.6, 4.9),
            ]);
        }
        Icon::Info => {
            pen.circle(8.0, 8.0, 6.2);
            pen.line(&[(8.0, 7.2), (8.0, 11.5)]);
            pen.dot(8.0, 4.9, 0.9);
        }
        Icon::Undo => {
            pen.line(&[(6.0, 3.5), (3.0, 6.5), (6.0, 9.5)]);
            pen.line(&[(3.0, 6.5), (9.5, 6.5), (13.0, 8.5), (13.0, 12.5)]);
        }
        Icon::Redo => {
            pen.line(&[(10.0, 3.5), (13.0, 6.5), (10.0, 9.5)]);
            pen.line(&[(13.0, 6.5), (6.5, 6.5), (3.0, 8.5), (3.0, 12.5)]);
        }
        Icon::Search => {
            pen.circle(7.0, 7.0, 4.5);
            pen.line(&[(10.4, 10.4), (14.0, 14.0)]);
        }
        Icon::Plus => {
            pen.line(&[(8.0, 3.0), (8.0, 13.0)]);
            pen.line(&[(3.0, 8.0), (13.0, 8.0)]);
        }
        Icon::Close => {
            pen.line(&[(4.0, 4.0), (12.0, 12.0)]);
            pen.line(&[(12.0, 4.0), (4.0, 12.0)]);
        }
        Icon::Warning => {
            pen.closed(&[(8.0, 2.0), (14.5, 13.5), (1.5, 13.5)]);
            pen.line(&[(8.0, 6.5), (8.0, 10.0)]);
            pen.dot(8.0, 11.9, 0.8);
        }
        Icon::Check => {
            pen.line(&[(3.0, 8.5), (6.5, 12.0), (13.0, 4.5)]);
        }
        Icon::ChevronRight => pen.line(&[(6.0, 3.5), (10.5, 8.0), (6.0, 12.5)]),
        Icon::ChevronDown => pen.line(&[(3.5, 6.0), (8.0, 10.5), (12.5, 6.0)]),
        Icon::Pin => {
            pen.closed(&[
                (8.0, 1.8),
                (9.9, 5.9),
                (14.2, 6.3),
                (10.9, 9.2),
                (11.9, 13.6),
                (8.0, 11.3),
                (4.1, 13.6),
                (5.1, 9.2),
                (1.8, 6.3),
                (6.1, 5.9),
            ]);
        }
        Icon::PinFilled => {
            pen.fill_poly(&[
                (8.0, 1.8),
                (9.9, 5.9),
                (14.2, 6.3),
                (10.9, 9.2),
                (11.9, 13.6),
                (8.0, 11.3),
                (4.1, 13.6),
                (5.1, 9.2),
                (1.8, 6.3),
                (6.1, 5.9),
            ]);
        }
        Icon::Drop => {
            pen.line(&[(8.0, 2.0), (8.0, 9.5)]);
            pen.line(&[(5.0, 6.8), (8.0, 9.8), (11.0, 6.8)]);
            pen.line(&[(2.5, 10.5), (2.5, 13.5), (13.5, 13.5), (13.5, 10.5)]);
        }
        Icon::Snap => {
            pen.line(&[
                (3.5, 3.0),
                (3.5, 8.0),
                (6.0, 12.5),
                (10.0, 12.5),
                (12.5, 8.0),
                (12.5, 3.0),
            ]);
            pen.line(&[(2.0, 3.0), (5.0, 3.0)]);
            pen.line(&[(11.0, 3.0), (14.0, 3.0)]);
        }
        Icon::AlignLeft => {
            pen.line(&[(2.5, 2.0), (2.5, 14.0)]);
            pen.rect(5.0, 3.5, 8.0, 3.0, 0.0);
            pen.rect(5.0, 9.5, 5.0, 3.0, 0.0);
        }
        Icon::AlignCenter => {
            pen.line(&[(8.0, 2.0), (8.0, 14.0)]);
            pen.rect(3.0, 3.5, 10.0, 3.0, 0.0);
            pen.rect(5.0, 9.5, 6.0, 3.0, 0.0);
        }
        Icon::Distribute => {
            pen.line(&[(2.5, 2.0), (2.5, 14.0)]);
            pen.line(&[(13.5, 2.0), (13.5, 14.0)]);
            pen.rect(6.0, 4.5, 4.0, 7.0, 0.0);
        }
        Icon::Page => {
            pen.closed(&[
                (3.5, 1.5),
                (10.0, 1.5),
                (12.5, 4.0),
                (12.5, 14.5),
                (3.5, 14.5),
            ]);
        }
        Icon::Brochure => {
            pen.rect(2.0, 3.0, 12.0, 10.0, 0.5);
            pen.line(&[(8.0, 3.0), (8.0, 13.0)]);
            pen.dot(8.0, 5.2, 0.7);
            pen.dot(8.0, 10.8, 0.7);
        }
        Icon::Book => {
            pen.rect(3.5, 2.0, 9.0, 12.0, 0.5);
            pen.line(&[(5.5, 2.0), (5.5, 14.0)]);
            pen.line(&[(7.5, 5.5), (10.5, 5.5)]);
        }
        Icon::Flyer => {
            pen.rect(2.0, 3.5, 12.0, 9.0, 0.5);
            pen.line(&[(6.0, 3.5), (6.0, 12.5)]);
            pen.line(&[(10.0, 3.5), (10.0, 12.5)]);
        }
        Icon::Cards => {
            pen.rect(2.0, 2.5, 7.0, 4.5, 0.5);
            pen.rect(7.0, 9.0, 7.0, 4.5, 0.5);
            pen.line(&[(3.5, 4.8), (6.5, 4.8)]);
            pen.line(&[(8.5, 11.3), (11.5, 11.3)]);
        }
        Icon::Labels => {
            pen.circle(5.0, 5.0, 2.8);
            pen.circle(11.0, 5.0, 2.8);
            pen.circle(5.0, 11.0, 2.8);
            pen.circle(11.0, 11.0, 2.8);
        }
        Icon::Tickets => {
            pen.closed(&[
                (2.0, 4.5),
                (14.0, 4.5),
                (14.0, 7.0),
                (13.0, 8.0),
                (14.0, 9.0),
                (14.0, 11.5),
                (2.0, 11.5),
                (2.0, 9.0),
                (3.0, 8.0),
                (2.0, 7.0),
            ]);
            pen.line(&[(10.0, 5.0), (10.0, 11.0)]);
        }
        Icon::Poster => {
            pen.rect(2.0, 2.0, 12.0, 12.0, 0.5);
            pen.line(&[(8.0, 2.0), (8.0, 14.0)]);
            pen.line(&[(2.0, 8.0), (14.0, 8.0)]);
        }
        Icon::Calendar => {
            pen.rect(2.0, 3.0, 12.0, 11.0, 0.8);
            pen.line(&[(2.0, 6.5), (14.0, 6.5)]);
            pen.line(&[(5.0, 1.5), (5.0, 4.0)]);
            pen.line(&[(11.0, 1.5), (11.0, 4.0)]);
            pen.dot(5.5, 9.5, 0.7);
            pen.dot(8.0, 9.5, 0.7);
            pen.dot(10.5, 9.5, 0.7);
            pen.dot(5.5, 12.0, 0.7);
        }
        Icon::Combined => {
            pen.rect(2.0, 2.0, 5.0, 5.0, 0.5);
            pen.rect(9.0, 2.0, 5.0, 5.0, 0.5);
            pen.rect(2.0, 9.0, 12.0, 5.0, 0.5);
        }
        Icon::FreeMontage => {
            pen.rect(2.0, 2.5, 6.0, 5.0, 0.5);
            pen.rect(7.5, 8.0, 6.5, 5.5, 0.5);
            pen.line(&[(11.0, 2.0), (14.0, 5.0)]);
        }
        Icon::Template => {
            pen.rect(2.5, 2.0, 11.0, 12.0, 0.8);
            pen.line(&[(5.0, 5.0), (11.0, 5.0)]);
            pen.line(&[(5.0, 8.0), (11.0, 8.0)]);
            pen.line(&[(5.0, 11.0), (8.5, 11.0)]);
        }
        Icon::Marks => {
            pen.line(&[(1.0, 4.0), (4.0, 4.0), (4.0, 1.0)]);
            pen.line(&[(12.0, 1.0), (12.0, 4.0), (15.0, 4.0)]);
            pen.line(&[(1.0, 12.0), (4.0, 12.0), (4.0, 15.0)]);
            pen.line(&[(15.0, 12.0), (12.0, 12.0), (12.0, 15.0)]);
            pen.fill_rect(4.0, 4.0, 8.0, 8.0);
        }
        Icon::Folds => {
            pen.rect(2.0, 3.0, 12.0, 10.0, 0.5);
            pen.line(&[(6.0, 3.0), (6.0, 4.5)]);
            pen.line(&[(6.0, 6.0), (6.0, 7.5)]);
            pen.line(&[(6.0, 9.0), (6.0, 10.5)]);
            pen.line(&[(6.0, 12.0), (6.0, 13.0)]);
            pen.line(&[(10.0, 3.0), (10.0, 13.0)]);
        }
        Icon::Automation => {
            pen.circle(8.0, 8.0, 2.5);
            for i in 0..8_u8 {
                let a = std::f32::consts::TAU * f32::from(i) / 8.0;
                let (s, c) = a.sin_cos();
                pen.line(&[
                    (8.0 + 4.4 * c, 8.0 + 4.4 * s),
                    (8.0 + 6.2 * c, 8.0 + 6.2 * s),
                ]);
            }
        }
    }
}
