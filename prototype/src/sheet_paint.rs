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
use crate::lang::tr;
use crate::model::Side;
use crate::sample::{self, COLS, NO_BLEED_PAGE, SHEETS};
use crate::tokens::{self, Tokens};
use crate::view::{Overlay, Overlays};

/// How much is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    /// Everything the overlay set asks for.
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
    /// Overlays that are switched on (ignored for `Detail::Mini`).
    pub overlays: Overlays,
    /// Faint back side drawn under the front in the see-through mode.
    pub ghost: bool,
}

/// Overlay colours (`canvas.md` 4.4, equal in all themes because they lie on paper).
pub mod overlay {
    use egui::Color32;

    /// Bleed outline.
    pub const BLEED: Color32 = Color32::from_rgb(0xcc, 0x79, 0xa7);
    /// Cut lines.
    pub const CUT: Color32 = Color32::from_rgb(0x00, 0x72, 0xb2);
    /// Fold lines.
    pub const FOLD: Color32 = Color32::from_rgb(0xd5, 0x5e, 0x00);
    /// Printable area.
    pub const PRINTABLE: Color32 = Color32::from_rgb(0x00, 0x9e, 0x73);
    /// Gripper margin and side lay.
    pub const GRIPPER: Color32 = Color32::from_rgb(0xe6, 0x9f, 0x00);
    /// Guides.
    pub const GUIDE: Color32 = Color32::from_rgb(0x56, 0xb4, 0xe9);
    /// Creep arrows.
    pub const CREEP: Color32 = Color32::from_rgb(0xcc, 0x79, 0xa7);
}

/// Line forms; the form differs per overlay so colour is never the only cue.
#[derive(Debug, Clone, Copy)]
enum Style {
    Solid,
    Dashed(f32, f32),
    DashDot,
    Dotted,
}

/// Draws a polyline in screen pixels with an optional 1 px white halo.
fn line(painter: &Painter, pts: &[Pos2], colour: Color32, style: Style, halo: bool) {
    let build = |colour: Color32, width: f32| -> Vec<Shape> {
        match style {
            Style::Solid => vec![Shape::line(pts.to_vec(), Stroke::new(width, colour))],
            Style::Dashed(d, g) => Shape::dashed_line(pts, Stroke::new(width, colour), d, g),
            Style::DashDot => Shape::dashed_line_with_offset(
                pts,
                Stroke::new(width, colour),
                &[8.0, 2.0],
                &[3.0, 3.0],
                0.0,
            ),
            Style::Dotted => Shape::dotted_line(pts, colour, 3.0, width * 0.5),
        }
    };
    if halo {
        painter.extend(build(Color32::WHITE, 3.0));
    }
    painter.extend(build(colour, 1.0));
}

fn rect_path(r: Rect) -> [Pos2; 5] {
    [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
        r.left_top(),
    ]
}

/// Source file and page of an imposed page (sample data).
#[must_use]
pub fn source_of(page: u8) -> (&'static str, u8) {
    if page == 1 || page == sample::PAGE_COUNT {
        (sample::SOURCE_COVER, if page == 1 { 1 } else { 2 })
    } else {
        (sample::SOURCE_CONTENT, page - 1)
    }
}

/// A short text on a solid plate (labels over page images need a fixed background).
fn plate(painter: &Painter, at: Pos2, anchor: Align2, text: &str, size: f32, t: &Tokens) -> Rect {
    let galley =
        painter.layout_no_wrap(text.to_owned(), FontId::proportional(size), t.text_primary);
    let rect = anchor.anchor_size(at, galley.size() + vec2(8.0, 4.0));
    painter.rect_filled(rect, CornerRadius::same(2), t.surface_1);
    painter.rect_stroke(
        rect,
        CornerRadius::same(2),
        Stroke::new(1.0, t.border_strong),
        StrokeKind::Inside,
    );
    painter.galley(rect.min + vec2(4.0, 2.0), galley, t.text_primary);
    rect
}

fn arrow_head(painter: &Painter, tip: Pos2, dir: egui::Vec2, size: f32, colour: Color32) {
    let n = vec2(-dir.y, dir.x);
    let pts = vec![
        tip,
        tip - dir * size + n * size * 0.5,
        tip - dir * size - n * size * 0.5,
    ];
    painter.add(Shape::convex_polygon(
        pts,
        colour,
        Stroke::new(1.0, Color32::WHITE),
    ));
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

/// Paints the sheet side.
#[allow(clippy::too_many_lines)]
pub fn paint_sheet(painter: &Painter, p: &SheetPaint<'_>, t: &Tokens) {
    let g = p.geo;
    let x = p.x;
    let sheet = x.rect(g.sheet);
    let full = p.detail == Detail::Full;
    let on = |o: Overlay| full && p.overlays.contains(o);
    let thumbs = !full || p.overlays.contains(Overlay::Thumbnails);

    if p.ghost {
        // Faint back side under the front: no paper, no folios, badges or handles.
        for (pos, cell) in g.cells.iter().enumerate() {
            let [r, gr, b] = sample::page_color(page_at(p.sheet, p.side, pos));
            let fill = Color32::from_rgb(r, gr, b).gamma_multiply(0.35);
            painter.rect_filled(x.rect(*cell), CornerRadius::ZERO, fill);
        }
        return;
    }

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

    // Grid in the major ruler step, 15 % opacity.
    if on(Overlay::Grid) {
        let step = if 10.0 * x.scale >= 14.0 { 10.0 } else { 50.0 };
        let ink = Color32::from_black_alpha(38);
        let mut mx = step;
        while mx < g.sheet.max.x {
            let sx = x.pt(pos2(mx, 0.0)).x;
            painter.line_segment(
                [pos2(sx, sheet.top()), pos2(sx, sheet.bottom())],
                Stroke::new(1.0, ink),
            );
            mx += step;
        }
        let mut my = step;
        while my < g.sheet.max.y {
            let sy = x.pt(pos2(0.0, my)).y;
            painter.line_segment(
                [pos2(sheet.left(), sy), pos2(sheet.right(), sy)],
                Stroke::new(1.0, ink),
            );
            my += step;
        }
    }

    // Marks below the pages.
    if on(Overlay::Marks) {
        paint_marks(painter, p, t);
    }

    // Pages: images or wireframe.
    for (pos, cell) in g.cells.iter().enumerate() {
        let page = page_at(p.sheet, p.side, pos);
        let [r, gr, b] = sample::page_color(page);
        let fill = Color32::from_rgb(r, gr, b);
        let rect = x.rect(*cell);
        let rotated = Geometry::rotated(pos);
        let missing = page == NO_BLEED_PAGE;
        if on(Overlay::Bleed) && !missing && thumbs {
            // The bleed area is drawn lighter than the page.
            painter.rect_filled(
                x.rect(cell.expand(g.params.bleed)),
                CornerRadius::ZERO,
                fill.gamma_multiply(0.55),
            );
        }
        let ink = if thumbs {
            painter.rect_filled(rect, CornerRadius::ZERO, fill);
            text_on(fill)
        } else {
            Color32::from_gray(40)
        };
        if rect.width() > 14.0 {
            let size = (rect.width() * 0.36).clamp(6.0, 96.0);
            centered_text(
                painter,
                rect.center(),
                &page.to_string(),
                tokens::semibold_font(size),
                ink,
                if rotated { PI } else { 0.0 },
            );
        }
        if !on(Overlay::CutLines) {
            painter.rect_stroke(
                rect,
                CornerRadius::ZERO,
                Stroke::new(
                    1.0,
                    Color32::from_black_alpha(if thumbs { 90 } else { 160 }),
                ),
                StrokeKind::Inside,
            );
        }
    }

    // Bleed outline: dotted, one pixel.
    if on(Overlay::Bleed) {
        for (pos, cell) in g.cells.iter().enumerate() {
            let missing = page_at(p.sheet, p.side, pos) == NO_BLEED_PAGE;
            let outline = x.rect(cell.expand(g.params.bleed));
            let colour = if missing {
                Color32::from_rgb(0xc0, 0x6a, 0x00)
            } else {
                overlay::BLEED
            };
            line(painter, &rect_path(outline), colour, Style::Dotted, true);
        }
    }

    // Printable area (dash-dot) and plate (dashed grey).
    if on(Overlay::Printable) {
        let printable = x.rect(Rect::from_min_max(
            pos2(10.0, 10.0),
            pos2(g.sheet.max.x - 10.0, g.gripper.min.y),
        ));
        line(
            painter,
            &rect_path(printable),
            overlay::PRINTABLE,
            Style::DashDot,
            false,
        );
        let plate_rect = x.rect(Rect::from_min_max(
            pos2(2.0, 2.0),
            pos2(g.sheet.max.x - 2.0, g.sheet.max.y - 2.0),
        ));
        line(
            painter,
            &rect_path(plate_rect),
            Color32::from_gray(110),
            Style::Dashed(5.0, 4.0),
            false,
        );
    }

    // Gripper margin: hatch at 45 degrees with 30 % opacity, plus the side-lay arrow.
    if on(Overlay::Gripper) {
        let grip = x.rect(g.gripper);
        let clip = painter.with_clip_rect(grip);
        clip.rect_filled(
            grip,
            CornerRadius::ZERO,
            overlay::GRIPPER.gamma_multiply(0.12),
        );
        let step = (3.0 * x.scale).max(6.0);
        let hatch = Stroke::new(1.0, overlay::GRIPPER.gamma_multiply(0.30 + 0.45));
        let mut offset = -grip.height();
        while offset < grip.width() {
            clip.line_segment(
                [
                    pos2(grip.left() + offset, grip.bottom()),
                    pos2(grip.left() + offset + grip.height(), grip.top()),
                ],
                hatch,
            );
            offset += step;
        }
        painter.line_segment(
            [grip.left_top(), grip.right_top()],
            Stroke::new(1.0, overlay::GRIPPER),
        );
        // Side lay on the left edge, pointing into the sheet (front side only).
        if p.side == Side::Front {
            let y = x.pt(pos2(0.0, g.sheet.center().y - 40.0)).y;
            let tail = pos2(sheet.left() + 3.0, y);
            painter.line_segment(
                [tail, tail + vec2(14.0, 0.0)],
                Stroke::new(3.0, Color32::WHITE),
            );
            painter.line_segment(
                [tail, tail + vec2(14.0, 0.0)],
                Stroke::new(1.5, overlay::GRIPPER),
            );
            arrow_head(
                painter,
                tail + vec2(22.0, 0.0),
                vec2(1.0, 0.0),
                9.0,
                overlay::GRIPPER,
            );
        }
    }

    // Fold lines with their number and the mountain/valley symbol.
    if on(Overlay::FoldLines) {
        let b = g.block;
        for (n, (cell, symbol)) in [(0_usize, "▲"), (2, "▼")].into_iter().enumerate() {
            let fx = g.cells[cell].max.x + g.params.spine_gap / 2.0;
            let pts = [x.pt(pos2(fx, b.min.y - 6.0)), x.pt(pos2(fx, b.max.y + 6.0))];
            line(painter, &pts, overlay::FOLD, Style::Dashed(6.0, 4.0), true);
            if x.scale >= 0.6 {
                let at = x.pt(pos2(fx, g.sheet.center().y - 4.0));
                plate(
                    painter,
                    at,
                    Align2::CENTER_CENTER,
                    &format!("{} {symbol}", n + 1),
                    10.0,
                    t,
                );
            }
        }
    }

    // Cut lines: solid one pixel.
    if on(Overlay::CutLines) {
        for cell in &g.cells {
            line(
                painter,
                &rect_path(x.rect(*cell)),
                overlay::CUT,
                Style::Solid,
                true,
            );
        }
    }

    // Head triangles: filled register colour with a white fringe.
    if on(Overlay::Head) {
        for (pos, cell) in g.cells.iter().enumerate() {
            let rect = x.rect(*cell);
            let rotated = Geometry::rotated(pos);
            let (tip, dir) = if rotated {
                (pos2(rect.center().x, rect.bottom() - 2.0), vec2(0.0, 1.0))
            } else {
                (pos2(rect.center().x, rect.top() + 2.0), vec2(0.0, -1.0))
            };
            arrow_head(painter, tip, dir, 8.0, t.register);
        }
    }

    // Creep arrows with their value (sheet 1 only; the inner sheet does not shift).
    if on(Overlay::Creep) && p.sheet == 0 {
        let y = g.sheet.center().y + 40.0;
        for cell in [0_usize, 2] {
            let fx = g.cells[cell].max.x + g.params.spine_gap / 2.0;
            let left = x.pt(pos2(fx - 14.0, y));
            let right = x.pt(pos2(fx + 14.0, y));
            painter.line_segment([left, right], Stroke::new(3.0, Color32::WHITE));
            painter.line_segment([left, right], Stroke::new(1.5, overlay::CREEP));
            arrow_head(painter, left, vec2(-1.0, 0.0), 7.0, overlay::CREEP);
            arrow_head(painter, right, vec2(1.0, 0.0), 7.0, overlay::CREEP);
            if x.scale >= 0.6 {
                plate(
                    painter,
                    x.pt(pos2(fx, y + 8.0)),
                    Align2::CENTER_TOP,
                    tr("0,4 mm", "0.4 mm"),
                    10.0,
                    t,
                );
            }
        }
    }

    // Grain direction: arrow in the middle of the sheet.
    if on(Overlay::Grain) {
        let c = x.pt(pos2(g.sheet.center().x, g.sheet.center().y - 4.0));
        let (a, b) = (c - vec2(12.0, 0.0), c + vec2(12.0, 0.0));
        painter.line_segment([a, b], Stroke::new(3.0, Color32::WHITE));
        painter.line_segment([a, b], Stroke::new(1.5, Color32::from_gray(70)));
        arrow_head(
            painter,
            b + vec2(4.0, 0.0),
            vec2(1.0, 0.0),
            8.0,
            Color32::from_gray(70),
        );
    }

    // Folio and source page on a solid plate at the foot of the trim box.
    if on(Overlay::Folios) {
        for (pos, cell) in g.cells.iter().enumerate() {
            let rect = x.rect(*cell);
            if rect.width() < 40.0 {
                continue;
            }
            let page = page_at(p.sheet, p.side, pos);
            let (file, src) = source_of(page);
            let long = format!("{page} · {file} {} {src}", tr("S.", "p."));
            let short = format!("{page} · {} {src}", tr("S.", "p."));
            let at = if Geometry::rotated(pos) {
                (rect.center().x, rect.top() + 4.0)
            } else {
                (rect.center().x, rect.bottom() - 4.0)
            };
            let anchor = if Geometry::rotated(pos) {
                Align2::CENTER_TOP
            } else {
                Align2::CENTER_BOTTOM
            };
            let probe =
                painter.layout_no_wrap(long.clone(), FontId::proportional(10.0), t.text_primary);
            let text = if probe.size().x + 8.0 <= rect.width() - 6.0 {
                long
            } else {
                short
            };
            plate(painter, pos2(at.0, at.1), anchor, &text, 10.0, t);
        }
    }

    // Check badges: symbol and count by severity.
    if on(Overlay::Issues) {
        for (pos, cell) in g.cells.iter().enumerate() {
            if page_at(p.sheet, p.side, pos) == NO_BLEED_PAGE {
                let rect = x.rect(*cell);
                let c = rect.left_top() + vec2(18.0, 16.0);
                let text = "⚠ 1";
                let plate_rect = plate(painter, c, Align2::LEFT_CENTER, text, 11.0, t);
                painter.rect_stroke(
                    plate_rect,
                    CornerRadius::same(2),
                    Stroke::new(1.5, t.warning),
                    StrokeKind::Outside,
                );
            }
        }
    }

    // Guides: one solid, one locked (dashed).
    if on(Overlay::Guides) {
        let gx = x.pt(pos2(g.sheet.center().x - 3.0, 0.0)).x;
        line(
            painter,
            &[pos2(gx, sheet.top()), pos2(gx, sheet.bottom())],
            overlay::GUIDE,
            Style::Solid,
            true,
        );
        let gy = x.pt(pos2(0.0, g.gripper.min.y - 4.0)).y;
        line(
            painter,
            &[pos2(sheet.left(), gy), pos2(sheet.right(), gy)],
            overlay::GUIDE,
            Style::Dashed(4.0, 3.0),
            true,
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
