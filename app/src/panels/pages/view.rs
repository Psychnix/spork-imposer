// SPDX-License-Identifier: GPL-3.0-or-later

//! The look of the Pages panel (spec `ui/panels-core.md` 3.3): where each tile lies in the
//! scrolled content, and how a tile or a row of the list is painted. Only the tiles in view are
//! built; the rest of the content is the height of the scroll area.

use std::ops::Range;
use std::sync::Arc;

use egui::epaint::{Mesh, Vertex};
use egui::text::{LayoutJob, TextFormat};
use egui::{Align2, Color32, FontId, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2};
use spork_geom::Quadrant;
use spork_model::Severity;

use crate::design::tokens::{Tokens, radius, size, space};
use crate::render::service::{Drawing, Region, Status};

/// Space between tiles.
pub const GAP: f32 = 8.0;
/// Height of the header of a group.
pub const HEADER: f32 = 28.0;
/// Height of the lines below the picture of a tile.
const INFO: f32 = 38.0;
/// Height of a row of the list.
pub const LIST_ROW: f32 = 56.0;
/// Edge of the miniature in the list.
pub const LIST_THUMB: f32 = 48.0;

/// Where a group lies in the content, from its top edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroupBox {
    /// Top edge of the header, or of the first row of a group without header.
    pub top: f32,
    /// Top edge of the first row of tiles.
    pub body: f32,
    /// The group has a header.
    pub header: bool,
    /// Number of tiles.
    pub len: usize,
}

/// The places of the tiles in the content.
#[derive(Clone, Debug, PartialEq)]
pub struct Geometry {
    /// The list of rows instead of tiles.
    pub list: bool,
    /// Tiles in a row.
    pub cols: usize,
    /// Size of a tile.
    pub tile: Vec2,
    /// Distance from a tile to the next, gap included.
    pub step: Vec2,
    /// Width of the content.
    pub width: f32,
    /// The groups.
    pub groups: Vec<GroupBox>,
    /// Height of all of it.
    pub height: f32,
}

impl Geometry {
    /// The places for groups of `lens` tiles in a content of `width`, with pictures of `thumb` points.
    #[must_use]
    pub fn new(lens: &[usize], headers: &[bool], width: f32, thumb: f32, list: bool) -> Self {
        let (cols, tile) = if list {
            (1, Vec2::new(width.max(120.0), LIST_ROW))
        } else {
            let edge = thumb.clamp(64.0, 320.0);
            let cols = (((width + GAP) / (edge + GAP)).floor() as usize).max(1);
            (cols, Vec2::new(edge, edge + INFO))
        };
        let step = tile + Vec2::splat(GAP);
        let mut y = 0.0_f32;
        let mut boxes = Vec::with_capacity(lens.len());
        for (len, header) in lens.iter().zip(headers) {
            let top = y;
            let body = top + if *header { HEADER } else { 0.0 };
            let rows = len.div_ceil(cols);
            y = body + rows as f32 * step.y + if *header { GAP } else { 0.0 };
            boxes.push(GroupBox {
                top,
                body,
                header: *header,
                len: *len,
            });
        }
        Self {
            list,
            cols,
            tile,
            step,
            width,
            groups: boxes,
            height: y,
        }
    }

    /// The rectangle of tile `k` of group `g`, in the content.
    #[must_use]
    pub fn tile_rect(&self, g: usize, k: usize) -> Rect {
        let (row, col) = (k / self.cols, k % self.cols);
        let min = Pos2::new(
            col as f32 * self.step.x,
            self.groups[g].body + row as f32 * self.step.y,
        );
        Rect::from_min_size(min, self.tile)
    }

    /// The header of group `g`.
    #[must_use]
    pub fn header_rect(&self, g: usize) -> Rect {
        Rect::from_min_size(
            Pos2::new(0.0, self.groups[g].top),
            Vec2::new(self.width, HEADER),
        )
    }

    /// The tiles of group `g` that reach into the rows between `from` and `to` (content
    /// coordinates).
    #[must_use]
    pub fn visible(&self, g: usize, from: f32, to: f32) -> Range<usize> {
        let group = &self.groups[g];
        if group.len == 0 || to < group.body {
            return 0..0;
        }
        let first_row = ((from - group.body) / self.step.y).floor().max(0.0) as usize;
        let last_row = ((to - group.body) / self.step.y).floor().max(0.0) as usize;
        let start = (first_row * self.cols).min(group.len);
        let end = ((last_row + 1) * self.cols).min(group.len);
        start..end
    }

    /// The tiles of group `g` that a rectangle of the content touches.
    #[must_use]
    pub fn touched(&self, g: usize, area: Rect) -> Vec<usize> {
        let group = &self.groups[g];
        let rows = self.visible(g, area.min.y, area.max.y);
        rows.filter(|&k| self.tile_rect(g, k).intersects(area) && k < group.len)
            .collect()
    }

    /// Where pages dropped at `p` (content coordinates) go: the group, the position in it
    /// (before the tile at that index; the length of the group for its end) and the line that
    /// shows it.
    #[must_use]
    pub fn insertion(&self, p: Pos2) -> Option<Insertion> {
        if self.groups.is_empty() {
            return None;
        }
        let g = self
            .groups
            .iter()
            .rposition(|group| group.top <= p.y)
            .unwrap_or(0);
        let group = &self.groups[g];
        if group.len == 0 {
            let at = self.groups[g].body;
            return Some(Insertion {
                group: g,
                index: 0,
                line: [
                    Pos2::new(0.0, at),
                    Pos2::new(self.tile.x.min(self.width), at),
                ],
            });
        }
        let row = (((p.y - group.body) / self.step.y).floor().max(0.0) as usize)
            .min((group.len - 1) / self.cols);
        let col = ((p.x / self.step.x).floor().max(0.0) as usize).min(self.cols - 1);
        let k = (row * self.cols + col).min(group.len - 1);
        let rect = self.tile_rect(g, k);
        let after = if self.list {
            p.y > rect.center().y
        } else {
            p.x > rect.center().x
        };
        let line = match (self.list, after) {
            (false, false) => [rect.left_top(), rect.left_bottom()],
            (false, true) => [rect.right_top(), rect.right_bottom()],
            (true, false) => [rect.left_top(), rect.right_top()],
            (true, true) => [rect.left_bottom(), rect.right_bottom()],
        };
        Some(Insertion {
            group: g,
            index: k + usize::from(after),
            line,
        })
    }
}

/// A place between tiles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Insertion {
    /// The group.
    pub group: usize,
    /// Before the tile at this index; the length of the group for its end.
    pub index: usize,
    /// The line to draw, in the content.
    pub line: [Pos2; 2],
}

/// What the check says about a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    /// No finding.
    Ok,
    /// The most serious severity and how many findings there are.
    Findings(Severity, usize),
}

/// What a tile shows.
pub struct Card<'a> {
    /// The page in the job.
    pub number: u32,
    /// "<file> · p. <q>", "Blank" or "Placeholder <size>".
    pub line: String,
    /// The size of the trimmed page, for the list.
    pub format: String,
    /// The badges, in short texts.
    pub badges: Vec<String>,
    /// The check state.
    pub check: Check,
    /// The size of the picture in points as it appears, before the adjustments of the page.
    pub size: (f32, f32),
    /// The page is turned.
    pub rotate: Quadrant,
    /// The page is mirrored.
    pub mirror: bool,
    /// The part of the source page image the page shows: all of it, or one half for the half of
    /// a split spread. `size`, `trim` and `drawing` are the ones of this part.
    pub part: Region,
    /// The trimmed page as part of the picture.
    pub trim: Option<Region>,
    /// What the tile service has of the picture.
    pub drawing: Option<&'a Drawing>,
    /// The page has no content: a white sheet.
    pub blank: bool,
    /// The page is a placeholder: a hatched sheet.
    pub placeholder: bool,
}

/// How a tile is marked.
#[derive(Clone, Copy, Debug, Default)]
pub struct Marking {
    /// The page is part of the selection.
    pub selected: bool,
    /// The tile has the keyboard focus.
    pub focused: bool,
    /// The pointer is over the tile.
    pub hovered: bool,
}

/// Paints the tile or the row of a page.
pub fn paint(ui: &Ui, t: &Tokens, rect: Rect, list: bool, card: &Card<'_>, marking: Marking) {
    let painter = ui.painter();
    let fill = if marking.selected {
        t.surface_3
    } else if marking.hovered {
        t.surface_2
    } else {
        t.surface_1
    };
    painter.rect_filled(rect, radius::CARD, fill);
    if marking.selected {
        painter.rect_stroke(
            rect,
            radius::CARD,
            Stroke::new(1.0, t.accent),
            StrokeKind::Inside,
        );
    }
    if marking.focused {
        painter.rect_stroke(
            rect,
            radius::CARD,
            Stroke::new(2.0, t.accent),
            StrokeKind::Inside,
        );
    }
    if list {
        paint_row(ui, t, rect, card);
    } else {
        paint_tile(ui, t, rect, card);
    }
}

fn paint_tile(ui: &Ui, t: &Tokens, rect: Rect, card: &Card<'_>) {
    let painter = ui.painter();
    let inner = rect.shrink(space::S1);
    let area = Rect::from_min_size(inner.min, Vec2::splat(inner.width()));
    paint_page(ui, t, area, card);
    // The number of the page in the job, large, in the corner of the tile.
    let number = card.number.to_string();
    let font = FontId::proportional(size::MD);
    let galley = painter.layout_no_wrap(number, font, t.text_primary);
    let badge = Rect::from_min_size(inner.min, galley.size() + Vec2::new(space::S2, space::S1));
    painter.rect_filled(badge, radius::FIELD, t.surface_0.gamma_multiply(0.85));
    painter.galley(
        badge.min + Vec2::new(space::S1, space::S1 / 2.0),
        galley,
        t.text_primary,
    );
    let y = area.max.y + 2.0;
    let width = inner.width();
    elided(
        ui,
        &card.line,
        FontId::proportional(size::SM),
        t.text_secondary,
        Pos2::new(inner.min.x, y),
        width,
    );
    let second = Pos2::new(inner.min.x, y + 16.0);
    let after = paint_check(painter, t, second, card.check);
    if !card.badges.is_empty() {
        elided(
            ui,
            &card.badges.join(" · "),
            FontId::proportional(size::XS),
            t.text_secondary,
            Pos2::new(after + space::S1, second.y),
            (inner.max.x - after - space::S1).max(0.0),
        );
    }
}

fn paint_row(ui: &Ui, t: &Tokens, rect: Rect, card: &Card<'_>) {
    let painter = ui.painter();
    let inner = rect.shrink(space::S1);
    let thumb = Rect::from_min_size(inner.min, Vec2::splat(LIST_THUMB));
    paint_page(ui, t, thumb, card);
    let mid = inner.center().y;
    let mut x = thumb.max.x + space::S3;
    painter.text(
        Pos2::new(x, mid),
        Align2::LEFT_CENTER,
        card.number.to_string(),
        FontId::proportional(size::LG),
        t.text_primary,
    );
    x += 44.0;
    let rest = (inner.max.x - x - 56.0).max(0.0);
    let columns = [(card.line.as_str(), 0.4), (card.format.as_str(), 0.2)];
    for (text, share) in columns {
        let width = rest * share;
        elided(
            ui,
            text,
            FontId::proportional(size::MD),
            t.text_primary,
            Pos2::new(x, mid - 8.0),
            width - space::S2,
        );
        x += width;
    }
    elided(
        ui,
        &card.badges.join(" · "),
        FontId::proportional(size::SM),
        t.text_secondary,
        Pos2::new(x, mid - 7.0),
        rest * 0.4 - space::S2,
    );
    paint_check(
        painter,
        t,
        Pos2::new(inner.max.x - 48.0, mid - 7.0),
        card.check,
    );
}

/// The page picture in `area`: fitted, turned and mirrored as the page is adjusted; the grey
/// face with the number of the page until the picture is there.
fn paint_page(ui: &Ui, t: &Tokens, area: Rect, card: &Card<'_>) {
    let painter = ui.painter();
    let (w, h) = match card.rotate {
        Quadrant::R90 | Quadrant::R270 => (card.size.1, card.size.0),
        _ => card.size,
    };
    let shown = fit(area, w, h);
    let drawn = card.drawing.is_some_and(|d| !d.pieces.is_empty());
    let face = if card.blank {
        t.paper
    } else if drawn {
        Color32::WHITE
    } else {
        t.surface_3
    };
    painter.rect_filled(shown, 0.0, face);
    if let Some(drawing) = card.drawing {
        pieces(painter, shown, card.rotate, card.mirror, card.part, drawing);
        if let Status::Failed(_) = drawing.status {
            painter.text(
                shown.center(),
                Align2::CENTER_CENTER,
                "!",
                FontId::proportional(size::XL),
                t.danger,
            );
        }
    }
    if card.placeholder {
        // A placeholder shows its frame crossed, so that nobody takes it for a page.
        let stroke = Stroke::new(1.0, t.text_secondary);
        painter.line_segment([shown.left_top(), shown.right_bottom()], stroke);
        painter.line_segment([shown.right_top(), shown.left_bottom()], stroke);
    }
    if !drawn && !card.blank && !card.placeholder {
        painter.text(
            shown.center(),
            Align2::CENTER_CENTER,
            card.number.to_string(),
            FontId::proportional(size::XL),
            t.text_secondary,
        );
    }
    painter.rect_stroke(
        shown,
        0.0,
        Stroke::new(1.0, t.border_strong),
        StrokeKind::Inside,
    );
    if let Some(trim) = card.trim {
        let at = |fx: f64, fy: f64| place(shown, card.rotate, card.mirror, fx, fy);
        let a = at(trim.x0, trim.y0);
        let b = at(trim.x1, trim.y1);
        painter.rect_stroke(
            Rect::from_two_pos(a, b),
            0.0,
            Stroke::new(1.0, t.accent),
            StrokeKind::Inside,
        );
    }
}

/// The largest rectangle with the proportions of `w` by `h` inside `area`, in its centre.
pub(crate) fn fit(area: Rect, w: f32, h: f32) -> Rect {
    let (w, h) = if w > 0.0 && h > 0.0 {
        (w, h)
    } else {
        (1.0, 1.0)
    };
    let scale = (area.width() / w).min(area.height() / h);
    Rect::from_center_size(area.center(), Vec2::new(w * scale, h * scale))
}

/// Where the point (`fx`, `fy`) of the unturned picture lies in `shown`, the picture turned
/// clockwise by `rotate` and mirrored from left to right when `mirror`.
fn place(shown: Rect, rotate: Quadrant, mirror: bool, fx: f64, fy: f64) -> Pos2 {
    let (dx, dy) = match rotate {
        Quadrant::R0 => (fx, fy),
        Quadrant::R90 => (1.0 - fy, fx),
        Quadrant::R180 => (1.0 - fx, 1.0 - fy),
        Quadrant::R270 => (fy, 1.0 - fx),
    };
    let dx = if mirror { 1.0 - dx } else { dx };
    Pos2::new(
        shown.min.x + dx as f32 * shown.width(),
        shown.min.y + dy as f32 * shown.height(),
    )
}

/// Where the point (`fx`, `fy`), in fractions of the whole picture, lies in `part` of it, in
/// fractions of that part: the pieces of a half are placed so that the half fills the tile.
fn within(part: Region, fx: f64, fy: f64) -> (f64, f64) {
    let (w, h) = (part.x1 - part.x0, part.y1 - part.y0);
    if w <= 0.0 || h <= 0.0 {
        return (fx, fy);
    }
    ((fx - part.x0) / w, (fy - part.y0) / h)
}

/// Draws the pieces of a picture into `shown`, turned and mirrored; `part` of the picture is
/// what fills `shown` (the whole of it with `Region::WHOLE`), what lies outside is clipped.
pub(crate) fn pieces(
    painter: &egui::Painter,
    shown: Rect,
    rotate: Quadrant,
    mirror: bool,
    part: Region,
    drawing: &Drawing,
) {
    let clip = painter.with_clip_rect(shown.intersect(painter.clip_rect()));
    for piece in &drawing.pieces {
        let (r, uv) = (piece.region, piece.uv);
        let corners = [
            (r.x0, r.y0, uv.x0, uv.y0),
            (r.x1, r.y0, uv.x1, uv.y0),
            (r.x1, r.y1, uv.x1, uv.y1),
            (r.x0, r.y1, uv.x0, uv.y1),
        ];
        let mut mesh = Mesh::with_texture(piece.texture);
        for (fx, fy, u, v) in corners {
            let (fx, fy) = within(part, fx, fy);
            mesh.vertices.push(Vertex {
                pos: place(shown, rotate, mirror, fx, fy),
                uv: Pos2::new(u as f32, v as f32),
                color: Color32::WHITE,
            });
        }
        mesh.indices.extend([0, 1, 2, 0, 2, 3]);
        clip.add(egui::Shape::mesh(mesh));
    }
}

/// The check state at `at`: a tick, or the mark of the severity with the number of findings.
/// Returns the x where it ends.
fn paint_check(painter: &egui::Painter, t: &Tokens, at: Pos2, check: Check) -> f32 {
    let centre = Pos2::new(at.x + 6.0, at.y + 7.0);
    match check {
        Check::Ok => {
            let stroke = Stroke::new(1.6, t.success);
            painter.line_segment(
                [centre + Vec2::new(-4.0, 0.0), centre + Vec2::new(-1.0, 3.0)],
                stroke,
            );
            painter.line_segment(
                [centre + Vec2::new(-1.0, 3.0), centre + Vec2::new(4.5, -4.0)],
                stroke,
            );
            at.x + 14.0
        }
        Check::Findings(severity, count) => {
            let colour = match severity {
                Severity::Error => t.danger,
                Severity::Warning => t.warning,
                Severity::Info => t.info,
            };
            painter.circle_filled(centre, 4.5, colour);
            let galley =
                painter.layout_no_wrap(count.to_string(), FontId::proportional(size::XS), colour);
            let width = galley.size().x;
            painter.galley(Pos2::new(centre.x + 7.0, at.y), galley, colour);
            centre.x + 7.0 + width + 2.0
        }
    }
}

/// `text` in one line of at most `width`, with an ellipsis where it is cut.
fn elided(
    ui: &Ui,
    text: &str,
    font: FontId,
    colour: Color32,
    at: Pos2,
    width: f32,
) -> Arc<egui::Galley> {
    let mut job = LayoutJob::single_section(
        text.to_owned(),
        TextFormat {
            font_id: font,
            color: colour,
            ..TextFormat::default()
        },
    );
    job.wrap.max_width = width.max(1.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(at, Arc::clone(&galley), colour);
    galley
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pieces_of_a_half_are_placed_so_that_the_half_fills_the_tile() {
        let left = Region {
            x0: 0.0,
            y0: 0.0,
            x1: 0.5,
            y1: 1.0,
        };
        let right = Region {
            x0: 0.5,
            y0: 0.0,
            x1: 1.0,
            y1: 1.0,
        };
        // The middle of the left half is the middle of the tile; so is the one of the right half.
        assert_eq!(within(left, 0.25, 0.5), (0.5, 0.5));
        assert_eq!(within(right, 0.75, 0.5), (0.5, 0.5));
        // The edges of the half are the edges of the tile; the other half lies outside.
        assert_eq!(within(right, 0.5, 0.0), (0.0, 0.0));
        assert_eq!(within(right, 1.0, 1.0), (1.0, 1.0));
        assert_eq!(within(left, 1.0, 0.5), (2.0, 0.5));
        // The whole picture stays as it is.
        assert_eq!(within(Region::WHOLE, 0.3, 0.7), (0.3, 0.7));
    }

    #[test]
    fn tiles_fill_the_rows_from_the_left_and_the_groups_follow_each_other() {
        let geometry = Geometry::new(&[7, 2], &[true, true], 400.0, 80.0, false);
        assert_eq!(geometry.cols, 4);
        // The first row starts under the header, the tile after the fourth starts the second row.
        assert_eq!(geometry.tile_rect(0, 0).min, Pos2::new(0.0, HEADER));
        assert_eq!(
            geometry.tile_rect(0, 3).min.y,
            geometry.tile_rect(0, 0).min.y
        );
        assert!(geometry.tile_rect(0, 4).min.y > geometry.tile_rect(0, 0).min.y);
        assert!(geometry.tile_rect(0, 4).min.x < 1.0);
        assert!(geometry.groups[1].top > geometry.tile_rect(0, 6).max.y);
        assert!(geometry.height > geometry.tile_rect(1, 1).max.y);
    }

    #[test]
    fn only_the_rows_in_view_are_asked_for() {
        let geometry = Geometry::new(&[2_000], &[false], 400.0, 80.0, false);
        let view = geometry.visible(0, 0.0, 300.0);
        assert!(view.start == 0 && view.end < 40, "{view:?}");
        let far = geometry.visible(0, 10_000.0, 10_300.0);
        assert!(far.start > 100 && far.end < 400, "{far:?}");
        assert_eq!(geometry.visible(0, 1.0e9, 1.0e9 + 10.0), 2_000..2_000);
    }

    #[test]
    fn a_drop_goes_before_or_behind_the_tile_by_the_side_of_the_pointer() {
        let geometry = Geometry::new(&[8], &[false], 400.0, 80.0, false);
        let tile = geometry.tile_rect(0, 2);
        let before = geometry
            .insertion(Pos2::new(tile.min.x + 5.0, tile.center().y))
            .expect("a place");
        let behind = geometry
            .insertion(Pos2::new(tile.max.x - 5.0, tile.center().y))
            .expect("a place");
        assert_eq!((before.group, before.index), (0, 2));
        assert_eq!((behind.group, behind.index), (0, 3));
        // Right of the last tile of the last row: the end of the group.
        let end = geometry
            .insertion(Pos2::new(399.0, geometry.tile_rect(0, 7).center().y))
            .expect("a place");
        assert_eq!(end.index, 8);
    }

    #[test]
    fn a_turn_by_90_degrees_puts_the_top_left_corner_of_the_picture_at_the_top_right() {
        let shown = Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, 200.0));
        assert_eq!(
            place(shown, Quadrant::R90, false, 0.0, 0.0),
            Pos2::new(100.0, 0.0)
        );
        assert_eq!(
            place(shown, Quadrant::R180, false, 0.0, 0.0),
            Pos2::new(100.0, 200.0)
        );
        assert_eq!(
            place(shown, Quadrant::R270, false, 0.0, 0.0),
            Pos2::new(0.0, 200.0)
        );
        assert_eq!(
            place(shown, Quadrant::R0, true, 0.0, 0.0),
            Pos2::new(100.0, 0.0)
        );
    }
}
