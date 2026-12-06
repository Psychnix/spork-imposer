// SPDX-License-Identifier: GPL-3.0-or-later

//! Painting of one sheet side: pages, bleed, gripper hatching, marks, selection.
//! Used by the canvas, the sheet bar, the output preview and the proposal cards.

use std::f32::consts::PI;

use egui::epaint::TextShape;
use egui::{
    Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2,
    vec2,
};

use crate::geometry::{Geometry, Xform};
use crate::model::Side;
use crate::sample::{self, COLS, NO_BLEED_PAGE, SHEETS};
use crate::tokens::{self, Tokens};

/// How much is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    /// Everything: bleed outline, marks, head triangles.
    Full,
    /// Thumbnail: coloured pages and numbers only.
    Mini,
}

/// What to draw.
#[derive(Debug, Clone, Copy)]
pub struct SheetPaint<'a> {
    /// Geometry in mm.
    pub geo: &'a Geometry,
    /// Sheet index.
    pub sheet: usize,
    /// Side.
    pub side: Side,
    /// Millimetres to screen.
    pub x: Xform,
    /// Detail level.
    pub detail: Detail,
    /// Selected position on this side.
    pub selected: Option<usize>,
    /// Hovered position on this side.
    pub hovered: Option<usize>,
    /// Mark length and distance from the bleed in mm.
    pub marks: (f32, f32),
}

/// Page number at a position (row by row from the top left) of a side.
#[must_use]
pub fn page_at(sheet: usize, side: Side, pos: usize) -> u8 {
    let pages = &SHEETS[sheet];
    let rows = match side {
        Side::Front => &pages.front,
        Side::Back => &pages.back,
    };
    rows[pos / COLS][pos % COLS]
}

/// Position on `side` that belongs to imposed copy `cell` (numbered by its front position).
#[must_use]
pub fn position_of_cell(side: Side, cell: usize) -> usize {
    match side {
        Side::Front => cell,
        Side::Back => (cell / COLS) * COLS + (COLS - 1 - cell % COLS),
    }
}

/// Imposed copy that sits at `pos` on `side`.
#[must_use]
pub fn cell_of_position(side: Side, pos: usize) -> usize {
    // The mapping is its own inverse.
    position_of_cell(side, pos)
}

/// Black or white, whichever reads better on `fill`.
#[must_use]
pub fn text_on(fill: Color32) -> Color32 {
    let lum =
        0.299 * f32::from(fill.r()) + 0.587 * f32::from(fill.g()) + 0.114 * f32::from(fill.b());
    if lum > 140.0 {
        Color32::from_rgb(0x14, 0x17, 0x1c)
    } else {
        Color32::WHITE
    }
}

fn centered_text(
    painter: &Painter,
    center: Pos2,
    text: &str,
    font: FontId,
    color: Color32,
    angle: f32,
) {
    let galley = painter.layout_no_wrap(text.to_owned(), font, color);
    if angle == 0.0 {
        painter.galley(center - galley.size() / 2.0, galley, color);
    } else {
        let anchor = center - galley.size() / 2.0;
        let shape = TextShape::new(anchor, galley, color)
            .with_angle_and_anchor(angle, Align2::CENTER_CENTER);
        painter.add(Shape::Text(shape));
    }
}

fn dashed_rect(painter: &Painter, r: Rect, stroke: Stroke) {
    let pts = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
        r.left_top(),
    ];
    painter.extend(Shape::dashed_line(&pts, stroke, 4.0, 3.0));
}

/// Paints the sheet side.
pub fn paint_sheet(painter: &Painter, p: &SheetPaint<'_>, t: &Tokens) {
    let g = p.geo;
    let x = p.x;
    let sheet = x.rect(g.sheet);
    let full = p.detail == Detail::Full;

    // Paper with a soft shadow.
    if full {
        painter.rect_filled(
            sheet.translate(vec2(3.0, 4.0)),
            CornerRadius::ZERO,
            Color32::from_black_alpha(70),
        );
    }
    painter.rect_filled(sheet, CornerRadius::ZERO, t.paper);
    painter.rect_stroke(
        sheet,
        CornerRadius::ZERO,
        Stroke::new(1.0, Color32::from_gray(150)),
        StrokeKind::Inside,
    );

    // Gripper strip: hatched.
    let grip = x.rect(g.gripper);
    painter.rect_filled(grip, CornerRadius::ZERO, Color32::from_gray(228));
    if full {
        let clip = painter.with_clip_rect(grip);
        let step = (3.0 * x.scale).max(5.0);
        let mut offset = -grip.height();
        while offset < grip.width() {
            clip.line_segment(
                [
                    pos2(grip.left() + offset, grip.bottom()),
                    pos2(grip.left() + offset + grip.height(), grip.top()),
                ],
                Stroke::new(1.0, Color32::from_gray(150)),
            );
            offset += step;
        }
        painter.line_segment(
            [grip.left_top(), grip.right_top()],
            Stroke::new(1.0, Color32::from_gray(120)),
        );
    }

    // Marks below the pages.
    if full {
        paint_marks(painter, p, t);
    }

    // Pages.
    for (pos, cell) in g.cells.iter().enumerate() {
        let page = page_at(p.sheet, p.side, pos);
        let [r, gr, b] = sample::page_color(page);
        let fill = Color32::from_rgb(r, gr, b);
        let rect = x.rect(*cell);
        let rotated = Geometry::rotated(pos);
        if full {
            let bleed = x.rect(cell.expand(g.params.bleed));
            let missing = page == NO_BLEED_PAGE;
            let (c, w) = if missing {
                (t.warning.gamma_multiply(1.0), 1.5)
            } else {
                (Color32::from_black_alpha(110), 1.0)
            };
            // The bleed area is drawn lighter than the page.
            if !missing {
                painter.rect_filled(bleed, CornerRadius::ZERO, fill.gamma_multiply(0.55));
            }
            dashed_rect(
                painter,
                bleed,
                Stroke::new(
                    w,
                    if missing {
                        Color32::from_rgb(0xc0, 0x6a, 0x00)
                    } else {
                        c
                    },
                ),
            );
        }
        painter.rect_filled(rect, CornerRadius::ZERO, fill);
        let ink = text_on(fill);
        let size = (rect.width() * 0.36).clamp(6.0, 96.0);
        if rect.width() > 14.0 {
            centered_text(
                painter,
                rect.center(),
                &page.to_string(),
                tokens::semibold_font(size),
                ink,
                if rotated { PI } else { 0.0 },
            );
        }
        if full {
            // Head marker: a small triangle at the head edge (down for the rotated row).
            let s = 5.0 * x.scale.max(0.8);
            let tri = if rotated {
                let c = pos2(rect.center().x, rect.bottom() - 2.0 * x.scale - s);
                [c + vec2(-s, 0.0), c + vec2(s, 0.0), c + vec2(0.0, s)]
            } else {
                let c = pos2(rect.center().x, rect.top() + 2.0 * x.scale + s);
                [c + vec2(-s, 0.0), c + vec2(s, 0.0), c + vec2(0.0, -s)]
            };
            painter.add(Shape::convex_polygon(tri.to_vec(), ink, Stroke::NONE));
            if page == NO_BLEED_PAGE {
                let c = rect.left_top() + vec2(14.0, 14.0);
                painter.circle_filled(c, 9.0, Color32::from_rgb(0x1c, 0x1f, 0x25));
                painter.text(
                    c,
                    Align2::CENTER_CENTER,
                    "⚠",
                    FontId::proportional(12.0),
                    Color32::from_rgb(0xf5, 0xc0, 0x4f),
                );
            }
        }
        painter.rect_stroke(
            rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, Color32::from_black_alpha(90)),
            StrokeKind::Inside,
        );
    }

    // Hover and selection on top.
    if let Some(pos) = p.hovered.filter(|h| Some(*h) != p.selected) {
        painter.rect_stroke(
            x.rect(g.cells[pos]),
            CornerRadius::ZERO,
            Stroke::new(2.0, t.canvas_selection.gamma_multiply(0.7)),
            StrokeKind::Inside,
        );
    }
    if let Some(pos) = p.selected {
        let rect = x.rect(g.cells[pos]);
        let w = if full { 2.0 } else { 1.5 };
        painter.rect_stroke(
            rect,
            CornerRadius::ZERO,
            Stroke::new(w + 2.0, Color32::WHITE),
            StrokeKind::Outside,
        );
        painter.rect_stroke(
            rect,
            CornerRadius::ZERO,
            Stroke::new(w, t.canvas_selection),
            StrokeKind::Outside,
        );
    }
}

fn paint_marks(painter: &Painter, p: &SheetPaint<'_>, t: &Tokens) {
    let g = p.geo;
    let x = p.x;
    let reg = Stroke::new(1.0, t.register);
    let (len, dist) = p.marks;
    let off = g.params.bleed + dist;
    let b = g.block;

    let mut xs: Vec<f32> = Vec::new();
    for pos in [0, 1, 2, 3] {
        let c = g.cells[pos];
        for v in [c.min.x, c.max.x] {
            if !xs.iter().any(|e| (e - v).abs() < 0.01) {
                xs.push(v);
            }
        }
    }
    let mut ys: Vec<f32> = Vec::new();
    for pos in [0, COLS] {
        let c = g.cells[pos];
        for v in [c.min.y, c.max.y] {
            if !ys.iter().any(|e| (e - v).abs() < 0.01) {
                ys.push(v);
            }
        }
    }
    // Cut marks outside the block.
    for &mx in &xs {
        for (y0, y1) in [
            (b.min.y - off - len, b.min.y - off),
            (b.max.y + off, b.max.y + off + len),
        ] {
            painter.line_segment([x.pt(pos2(mx, y0)), x.pt(pos2(mx, y1))], reg);
        }
    }
    for &my in &ys {
        for (x0, x1) in [
            (b.min.x - off - len, b.min.x - off),
            (b.max.x + off, b.max.x + off + len),
        ] {
            painter.line_segment([x.pt(pos2(x0, my)), x.pt(pos2(x1, my))], reg);
        }
    }
    // One pair of fold marks at the spine of the left page pair (dashed).
    let fx = g.cells[0].max.x + g.params.spine_gap / 2.0;
    for (y0, y1) in [
        (b.min.y - off - len, b.min.y - off),
        (b.max.y + off, b.max.y + off + len),
    ] {
        let pts = [x.pt(pos2(fx, y0)), x.pt(pos2(fx, y1))];
        painter.extend(Shape::dashed_line(
            &pts,
            Stroke::new(1.0, t.register),
            3.0,
            2.0,
        ));
    }
    // Registration targets in the middle of the margins.
    let r = 3.0 * x.scale;
    let sheet_center_x = g.sheet.center().x;
    let sheet_center_y = (g.sheet.min.y + g.gripper.min.y) / 2.0;
    for c in [
        pos2(sheet_center_x, 11.0),
        pos2(sheet_center_x, g.gripper.min.y - 11.0),
        pos2(24.0, sheet_center_y),
        pos2(g.sheet.max.x - 24.0, sheet_center_y),
    ] {
        let s = x.pt(c);
        painter.circle_stroke(s, r, reg);
        painter.line_segment([s - vec2(r * 1.7, 0.0), s + vec2(r * 1.7, 0.0)], reg);
        painter.line_segment([s - vec2(0.0, r * 1.7), s + vec2(0.0, r * 1.7)], reg);
    }
}
