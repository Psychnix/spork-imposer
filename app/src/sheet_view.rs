// SPDX-License-Identifier: GPL-3.0-or-later

//! The sheet view: paper, printable area, placements with their page images, cut and fold
//! lines and simple marks, drawn with the egui painter. Pan with the mouse, zoom with the
//! wheel.
//!
//! Sheet coordinates are points with the origin at the lower left corner of the paper and y
//! up; the screen has y down, so the projection flips y.

use std::collections::HashMap;

use egui::epaint::{Mesh, Vertex};
use egui::{
    Align2, Color32, FontId, PointerButton, Pos2, Rect as ScreenRect, Sense, Shape, Stroke,
    StrokeKind, TextureHandle, Ui, Vec2,
};
use spork_geom::{PageBoxes, Point, Rect, Transform};
use spork_model::ImposedSheet;
use spork_model::imposed::Path;
use spork_model::imposed::{MarkGeom, PathSeg, PlacedMark, Placement, Surface};
use spork_model::marks::MarkColor;

/// Free space around the fitted sheet (fraction of the view).
const FIT_MARGIN: f64 = 0.96;

/// What the view shows of the sheet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    fit: bool,
    scale: f64,
    center: (f64, f64),
}

impl Default for Camera {
    fn default() -> Self {
        Self::new()
    }
}

impl Camera {
    /// A camera that shows the whole sheet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            fit: true,
            scale: 1.0,
            center: (0.0, 0.0),
        }
    }

    /// Shows the whole sheet again.
    pub fn set_fit(&mut self) {
        self.fit = true;
    }

    /// Screen points per sheet point and the sheet point in the middle of the view.
    #[must_use]
    pub fn resolve(&self, view: (f64, f64), paper: Rect) -> (f64, (f64, f64)) {
        if self.fit {
            let scale = (view.0 / paper.width().max(1.0)).min(view.1 / paper.height().max(1.0))
                * FIT_MARGIN;
            let c = paper.center();
            (scale.max(1e-4), (c.x, c.y))
        } else {
            (self.scale, self.center)
        }
    }

    fn freeze(&mut self, view: (f64, f64), paper: Rect) -> (f64, (f64, f64)) {
        let (scale, center) = self.resolve(view, paper);
        self.scale = scale;
        self.center = center;
        self.fit = false;
        (scale, center)
    }

    /// Pans by a screen delta.
    pub fn pan(&mut self, delta: (f64, f64), view: (f64, f64), paper: Rect) {
        let (scale, center) = self.freeze(view, paper);
        self.center = (center.0 - delta.0 / scale, center.1 + delta.1 / scale);
    }

    /// Zooms by `factor`, keeping the sheet point under `cursor` (offset from the view
    /// centre in screen points, y down) where it is.
    pub fn zoom_at(&mut self, factor: f64, cursor: (f64, f64), view: (f64, f64), paper: Rect) {
        let (scale, center) = self.freeze(view, paper);
        let fit = {
            let mut c = Camera::new();
            c.set_fit();
            c.resolve(view, paper).0
        };
        let new = (scale * factor).clamp(fit * 0.2, 60.0);
        let under = (center.0 + cursor.0 / scale, center.1 - cursor.1 / scale);
        self.scale = new;
        self.center = (under.0 - cursor.0 / new, under.1 + cursor.1 / new);
    }
}

/// Sheet points to screen points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Projection {
    /// Screen position of the sheet point `center`.
    pub origin: Pos2,
    /// Screen points per sheet point.
    pub scale: f64,
    /// Sheet point at `origin`.
    pub center: (f64, f64),
}

impl Projection {
    /// A sheet point on the screen.
    #[must_use]
    pub fn to_screen(self, p: Point) -> Pos2 {
        Pos2::new(
            self.origin.x + ((p.x - self.center.0) * self.scale) as f32,
            self.origin.y - ((p.y - self.center.1) * self.scale) as f32,
        )
    }

    /// A sheet rectangle on the screen.
    #[must_use]
    pub fn rect(&self, r: Rect) -> ScreenRect {
        ScreenRect::from_two_pos(
            self.to_screen(Point::new(r.x0, r.y0)),
            self.to_screen(Point::new(r.x1, r.y1)),
        )
    }

    /// The corners of the source page rectangle `page` (lower left, lower right, upper right,
    /// upper left) placed by `ctm`, on the screen.
    #[must_use]
    pub fn quad(&self, ctm: Transform, page: Rect) -> [Pos2; 4] {
        [
            Point::new(page.x0, page.y0),
            Point::new(page.x1, page.y0),
            Point::new(page.x1, page.y1),
            Point::new(page.x0, page.y1),
        ]
        .map(|corner| self.to_screen(ctm.apply(corner)))
    }
}

/// Page images by source page index (from 0).
pub type Thumbs = HashMap<u32, TextureHandle>;

/// Where the image of a source page belongs. The render worker draws the crop box of the page
/// as it appears (`/Rotate` and `/UserUnit` applied, media box at the origin), while the CTM of
/// a placement starts in the PDF user space of the page; `to_raw` leads from the one to the
/// other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageImage {
    /// The rectangle the image shows, in the coordinates of the page as it appears.
    pub rect: Rect,
    /// From those coordinates to the PDF user space of the page.
    pub to_raw: Transform,
}

impl PageImage {
    /// The image area of a page with `boxes`.
    #[must_use]
    pub fn of(boxes: &PageBoxes) -> Self {
        let effective = boxes.effective();
        Self {
            rect: effective.crop,
            // `effective` only uses a positive user unit, so the inverse exists.
            to_raw: effective.to_page.inverse().unwrap_or(Transform::IDENTITY),
        }
    }

    /// The corners of the image (lower left, lower right, upper right, upper left) on the
    /// screen, for a placement with `ctm`.
    #[must_use]
    pub fn quad(&self, proj: &Projection, ctm: Transform) -> [Pos2; 4] {
        proj.quad(self.to_raw.then(ctm), self.rect)
    }
}

/// What to draw.
#[allow(missing_debug_implementations, reason = "holds texture handles")]
pub struct SideView<'a> {
    /// The sheet.
    pub sheet: &'a ImposedSheet,
    /// The side shown.
    pub surface: &'a Surface,
    /// Page images that have arrived.
    pub thumbs: &'a Thumbs,
    /// Where each source page's image belongs, by page index.
    pub pages: &'a [PageImage],
}

/// The source pages a surface shows, in placement order, each once.
#[must_use]
pub fn pages_shown(surface: &Surface) -> Vec<u32> {
    let mut pages = Vec::new();
    for placement in &surface.placements {
        if let Some(s) = placement.source
            && !pages.contains(&s.page_index)
        {
            pages.push(s.page_index);
        }
    }
    pages
}

/// Shows the side in the remaining space of `ui`.
pub fn show(ui: &mut Ui, camera: &mut Camera, side: &SideView<'_>) {
    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    let view = (f64::from(rect.width()), f64::from(rect.height()));
    let paper = side.sheet.paper_rect;
    if response.dragged_by(PointerButton::Primary) || response.dragged_by(PointerButton::Middle) {
        let d = response.drag_delta();
        camera.pan((f64::from(d.x), f64::from(d.y)), view, paper);
    }
    if response.hovered()
        && let Some(pointer) = ui.input(|i| i.pointer.hover_pos())
    {
        let (wheel, pinch) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
        let factor = f64::from(pinch) * (f64::from(wheel) * 0.0015).exp();
        if (factor - 1.0).abs() > 1e-9 {
            let cursor = pointer - rect.center();
            camera.zoom_at(
                factor,
                (f64::from(cursor.x), f64::from(cursor.y)),
                view,
                paper,
            );
        }
    }
    let (scale, center) = camera.resolve(view, paper);
    let proj = Projection {
        origin: rect.center(),
        scale,
        center,
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, Color32::from_gray(70));
    draw_side(&painter, &proj, side);
}

fn draw_side(painter: &egui::Painter, proj: &Projection, side: &SideView<'_>) {
    let paper = proj.rect(side.sheet.paper_rect);
    painter.rect_filled(
        paper.translate(Vec2::splat(3.0)),
        0.0,
        Color32::from_black_alpha(70),
    );
    painter.rect_filled(paper, 0.0, Color32::WHITE);
    painter.rect_stroke(
        proj.rect(side.sheet.printable_rect),
        0.0,
        Stroke::new(1.0, Color32::from_rgb(120, 170, 230)),
        StrokeKind::Inside,
    );

    for placement in &side.surface.placements {
        draw_placement(painter, proj, side, placement);
    }
    for mark in &side.surface.marks {
        draw_mark(painter, proj, mark);
    }
    let cut = Stroke::new(1.0, Color32::from_rgb(220, 40, 40));
    for line in &side.surface.cut_lines {
        painter.add(exact_line(
            proj.to_screen(line.from),
            proj.to_screen(line.to),
            cut,
        ));
    }
    let fold = Stroke::new(1.0, Color32::from_rgb(30, 110, 230));
    for line in &side.surface.fold_lines {
        painter.add(exact_line(
            proj.to_screen(line.line.from),
            proj.to_screen(line.line.to),
            fold,
        ));
    }
}

/// A straight line at its exact position. `Painter::line_segment` rounds horizontal and
/// vertical lines to pixel centres, but marks are paths and are not rounded; cut and fold
/// lines are paths too, so they meet the marks on the screen where they meet on the sheet.
fn exact_line(a: Pos2, b: Pos2, stroke: Stroke) -> Shape {
    Shape::line(vec![a, b], stroke)
}

/// The outline of `rect` at its exact position (a rectangle stroke would be rounded to pixels,
/// like a line segment).
fn exact_outline(rect: ScreenRect, stroke: Stroke) -> Shape {
    Shape::closed_line(
        vec![
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ],
        stroke,
    )
}

fn draw_placement(
    painter: &egui::Painter,
    proj: &Projection,
    side: &SideView<'_>,
    placement: &Placement,
) {
    let trim = proj.rect(placement.trim_rect);
    let clip = placement
        .clip
        .bounds()
        .map_or(trim, |bounds| proj.rect(bounds));
    let image = placement.source.and_then(|s| {
        let texture = side.thumbs.get(&s.page_index)?;
        let page = side.pages.get(s.page_index as usize)?;
        Some((texture, *page))
    });
    if let Some((texture, page)) = image {
        let [a, b, c, d] = page.quad(proj, placement.ctm);
        let uv = [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)];
        let mut mesh = Mesh::with_texture(texture.id());
        for (pos, (u, v)) in [a, b, c, d].into_iter().zip(uv) {
            mesh.vertices.push(Vertex {
                pos,
                uv: Pos2::new(u, v),
                color: Color32::WHITE,
            });
        }
        mesh.indices.extend([0, 1, 2, 0, 2, 3]);
        painter.with_clip_rect(clip).add(Shape::mesh(mesh));
    } else {
        let fill = if placement.source.is_some() {
            Color32::from_gray(226)
        } else {
            Color32::from_gray(244)
        };
        painter.rect_filled(trim, 0.0, fill);
        if trim.width() > 20.0 {
            let text = match (placement.folio, placement.source) {
                (Some(folio), Some(_)) => folio.to_string(),
                _ => "–".to_owned(),
            };
            painter.text(
                trim.center(),
                Align2::CENTER_CENTER,
                text,
                FontId::proportional((trim.width() * 0.2).clamp(8.0, 36.0)),
                Color32::from_gray(110),
            );
        }
    }
    painter.add(exact_outline(
        trim,
        Stroke::new(1.0, Color32::from_gray(60)),
    ));
}

/// Draws path marks (lines and filled shapes). Text, barcode and form marks are skipped.
fn draw_mark(painter: &egui::Painter, proj: &Projection, mark: &PlacedMark) {
    let MarkGeom::Path {
        path,
        stroke,
        fill,
        color,
    } = &mark.geom
    else {
        return;
    };
    let Some(color) = mark_color(color) else {
        return;
    };
    let width = stroke
        .as_ref()
        .map_or(0.5, |s| s.width)
        .mul_add(proj.scale, 0.0)
        .max(0.75) as f32;
    for points in flatten(path, proj) {
        if *fill && points.len() >= 3 {
            painter.add(Shape::convex_polygon(points.clone(), color, Stroke::NONE));
        }
        if stroke.is_some() || !*fill {
            painter.add(Shape::line(points, Stroke::new(width, color)));
        }
    }
}

/// The sub-paths of `path` as screen polylines; curves are cut into short lines and closed
/// paths repeat their first point.
fn flatten(path: &Path, proj: &Projection) -> Vec<Vec<Pos2>> {
    let mut out: Vec<Vec<Pos2>> = Vec::new();
    let mut current: Vec<Point> = Vec::new();
    let finish = |current: &mut Vec<Point>, close: bool, out: &mut Vec<Vec<Pos2>>| {
        if current.len() >= 2 {
            if close && let Some(first) = current.first().copied() {
                current.push(first);
            }
            out.push(current.iter().map(|p| proj.to_screen(*p)).collect());
        }
        current.clear();
    };
    for seg in &path.0 {
        match *seg {
            PathSeg::MoveTo { to } => {
                finish(&mut current, false, &mut out);
                current.push(to);
            }
            PathSeg::LineTo { to } => current.push(to),
            PathSeg::CurveTo { c1, c2, to } => {
                let from = current.last().copied().unwrap_or(c1);
                for step in 1..=8 {
                    let t = f64::from(step) / 8.0;
                    let u = 1.0 - t;
                    let mix = |a: f64, b: f64, c: f64, d: f64| {
                        u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
                    };
                    current.push(Point::new(
                        mix(from.x, c1.x, c2.x, to.x),
                        mix(from.y, c1.y, c2.y, to.y),
                    ));
                }
            }
            PathSeg::Close => finish(&mut current, true, &mut out),
        }
    }
    finish(&mut current, false, &mut out);
    out
}

/// A rough screen colour of a mark colour; white marks (knockouts) are not drawn.
fn mark_color(color: &MarkColor) -> Option<Color32> {
    let cmyk = |c: f64, m: f64, y: f64, k: f64| {
        let channel =
            |v: f64| ((1.0 - v.clamp(0.0, 1.0)) * (1.0 - k.clamp(0.0, 1.0)) * 255.0) as u8;
        Color32::from_rgb(channel(c), channel(m), channel(y))
    };
    match color {
        MarkColor::Registration { tint } => {
            let grey = ((1.0 - tint.clamp(0.0, 1.0)) * 255.0) as u8;
            Some(Color32::from_gray(grey))
        }
        MarkColor::Process { c, m, y, k } => Some(cmyk(*c, *m, *y, *k)),
        MarkColor::Spot { alt_cmyk, .. } => {
            Some(cmyk(alt_cmyk[0], alt_cmyk[1], alt_cmyk[2], alt_cmyk[3]))
        }
        MarkColor::PerSeparation => Some(Color32::from_gray(120)),
        MarkColor::White => None,
    }
}

#[cfg(test)]
mod tests {
    use spork_geom::Quadrant;

    use super::*;

    fn paper() -> Rect {
        Rect::new(0.0, 0.0, 1000.0, 500.0)
    }

    #[test]
    fn fit_shows_the_whole_sheet() {
        let (scale, center) = Camera::new().resolve((800.0, 600.0), paper());
        assert!(scale * 1000.0 <= 800.0 && scale * 500.0 <= 600.0);
        assert!((center.0 - 500.0).abs() < 1e-9 && (center.1 - 250.0).abs() < 1e-9);
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor() {
        let view = (800.0, 600.0);
        let cursor = (100.0, -50.0);
        let mut camera = Camera::new();
        let (s0, c0) = camera.resolve(view, paper());
        let under = (c0.0 + cursor.0 / s0, c0.1 - cursor.1 / s0);
        camera.zoom_at(2.0, cursor, view, paper());
        let (s1, c1) = camera.resolve(view, paper());
        assert!((s1 / s0 - 2.0).abs() < 1e-9);
        assert!((under.0 - (c1.0 + cursor.0 / s1)).abs() < 1e-6);
        assert!((under.1 - (c1.1 - cursor.1 / s1)).abs() < 1e-6);
    }

    #[test]
    fn pan_moves_the_sheet_with_the_mouse() {
        let view = (800.0, 600.0);
        let mut camera = Camera::new();
        let (s, c) = camera.resolve(view, paper());
        camera.pan((10.0, 20.0), view, paper());
        let (_, c1) = camera.resolve(view, paper());
        assert!((c1.0 - (c.0 - 10.0 / s)).abs() < 1e-9);
        // Dragging down moves the sheet down, so the view looks up (y up on the sheet).
        assert!((c1.1 - (c.1 + 20.0 / s)).abs() < 1e-9);
    }

    #[test]
    fn y_is_flipped_and_the_ctm_is_applied() {
        let proj = Projection {
            origin: Pos2::new(400.0, 300.0),
            scale: 2.0,
            center: (500.0, 250.0),
        };
        // The sheet centre is at the origin, a point above it is higher on screen.
        let up = proj.to_screen(Point::new(500.0, 260.0));
        assert!((up.x - 400.0).abs() < 1e-4 && (up.y - 280.0).abs() < 1e-4);
        // A page of 100 × 50 placed 10 right and 20 up.
        let ctm = Transform::translate(10.0, 20.0);
        let page = Rect::new(0.0, 0.0, 100.0, 50.0);
        let [a, b, c, d] = proj.quad(ctm, page);
        assert!((a.x - (400.0 + (10.0 - 500.0) * 2.0)).abs() < 1e-3);
        assert!((b.x - a.x - 200.0).abs() < 1e-3 && (b.y - a.y).abs() < 1e-3);
        assert!((a.y - c.y - 100.0).abs() < 1e-3, "upper right is higher");
        assert!((d.x - a.x).abs() < 1e-3 && (d.y - c.y).abs() < 1e-3);
    }

    /// The mean x of the vertices of `shape` as drawn, at one pixel per point.
    fn drawn_x(shape: Shape) -> f32 {
        use egui::epaint::{TessellationOptions, Tessellator};
        let mut tessellator = Tessellator::new(1.0, TessellationOptions::default(), [1, 1], vec![]);
        let mut mesh = Mesh::default();
        tessellator.tessellate_shape(shape, &mut mesh);
        assert!(!mesh.vertices.is_empty());
        mesh.vertices.iter().map(|v| v.pos.x).sum::<f32>() / mesh.vertices.len() as f32
    }

    #[test]
    fn cut_and_fold_lines_stay_where_the_marks_are() {
        let (a, b) = (Pos2::new(100.3, 10.0), Pos2::new(100.3, 60.0));
        let stroke = Stroke::new(1.0, Color32::RED);
        // A line segment would move to the pixel centre 100.5, away from a mark at 100.3.
        assert!((drawn_x(Shape::line_segment([a, b], stroke)) - 100.5).abs() < 1e-3);
        assert!((drawn_x(exact_line(a, b, stroke)) - 100.3).abs() < 1e-3);
        // Marks are drawn as paths in the same way.
        let mark = Shape::line(vec![a, b], Stroke::new(0.75, Color32::BLACK));
        assert!((drawn_x(mark) - 100.3).abs() < 1e-3);

        // The outline of a slot, too: a rectangle stroke would round its edges.
        let rect = ScreenRect::from_min_max(Pos2::new(100.2, 10.0), Pos2::new(200.2, 60.0));
        let stroke = Stroke::new(1.0, Color32::from_gray(60));
        let rounded = Shape::rect_stroke(rect, 0.0, stroke, StrokeKind::Middle);
        assert!(
            (drawn_x(rounded) - 150.5).abs() < 1e-3,
            "edges at 100.5 and 200.5"
        );
        assert!((drawn_x(exact_outline(rect, stroke)) - 150.2).abs() < 1e-3);
    }

    #[test]
    fn page_images_follow_rotate_user_unit_and_media_origin() {
        // 100 × 50 user units from (10, 20), turned a quarter, two points per unit: as it
        // appears, the page is 100 × 200 pt.
        let boxes = PageBoxes {
            media: Rect::new(10.0, 20.0, 110.0, 70.0),
            crop: None,
            bleed: None,
            trim: None,
            art: None,
            rotate: Quadrant::R90,
            user_unit: 2.0,
        };
        let image = PageImage::of(&boxes);
        assert!(image.rect.approx_eq(Rect::new(0.0, 0.0, 100.0, 200.0)));
        // A CTM that puts the page, as it appears, at the sheet origin: the image corners land
        // on the corners of that rectangle and nowhere else.
        let ctm = boxes.effective().to_page;
        let proj = Projection {
            origin: Pos2::new(0.0, 0.0),
            scale: 1.0,
            center: (0.0, 0.0),
        };
        let quad = image.quad(&proj, ctm);
        let expected = [(0.0, 0.0), (100.0, 0.0), (100.0, -200.0), (0.0, -200.0)];
        for (corner, (x, y)) in quad.iter().zip(expected) {
            assert!(
                (corner.x - x).abs() < 1e-3 && (corner.y - y).abs() < 1e-3,
                "{quad:?}"
            );
        }
    }
}
