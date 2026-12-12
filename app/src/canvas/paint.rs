// SPDX-License-Identifier: GPL-3.0-or-later

//! Drawing one side of a sheet (spec `canvas.md` 4). Everything here turns sheet geometry into
//! egui shapes; nothing is decided here that the engine or the canvas core know better. Line
//! widths are screen pixels and do not change with the zoom (spec 4.4).
//!
//! The order of the layers is the one of spec 4.3: paper, grid, marks below the content, page
//! images or the wireframe, bleed, marks above the content, printable area and plate, gripper,
//! cut and fold lines, head, creep, folios, badges, guides, selection. Dimensions, handles and
//! the preview of the core belong to the gestures (M8f, M8g) and come on top.

use egui::epaint::{Mesh, Vertex};
use egui::{Align2, Color32, FontId, Painter, Pos2, Shape, Stroke};
use spork_canvas::{Panel, Scene, SlotView, Viewport, ruler};
use spork_geom::{DecimalStyle, Length, Point, Quadrant, Rect, Side, Transform, Unit};
use spork_model::common::{Grain, SideLay};
use spork_model::imposed::{
    FoldLine, ImposedSheet, Line, MarkGeom, Path, PathSeg, PlacedMark, Placement, Surface,
};
use spork_model::layout::{GuideOrientation, Layout, SlotKey, WorkStyle};
use spork_model::marks::{FoldDirection, MarkColor};
use spork_model::{Issue, SourceId};

use super::bleed;
use super::clip;
use super::colours::Colours;
use super::window::{Overlay, Overlays};
use crate::design::tokens::Tokens;
use crate::render::service::{Drawing, Piece, Status};
use crate::texts::Texts;

/// Opacity of the back seen through the front (spec 4.3).
pub const SEE_THROUGH: f32 = 0.35;

/// What every layer of a window needs.
#[allow(missing_debug_implementations, reason = "holds the painter")]
pub struct Ctx<'a> {
    /// Paints into the canvas area; clipped to it by the caller.
    pub painter: &'a Painter,
    /// World to canvas area, in logical pixels.
    pub viewport: Viewport,
    /// Where the canvas area starts on the screen.
    pub origin: Pos2,
    /// Colours and fonts of the look.
    pub tokens: &'a Tokens,
    /// Colours of the overlays.
    pub colours: &'a Colours,
    /// The overlays that are on.
    pub overlays: Overlays,
    /// Display unit of the rulers and values.
    pub unit: Unit,
    /// Decimal separator of values.
    pub decimal: DecimalStyle,
    /// Texts of the language.
    pub texts: &'a Texts,
}

/// The image of one source page: the area it shows and how it leads to the user space of the
/// page, where the CTM of a placement starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageImage {
    /// The area of the page as it appears (crop box, turned by `/Rotate`).
    pub rect: Rect,
    /// From the coordinates of that area to the user space of the page.
    pub to_raw: Transform,
}

/// What is known about the image of a placement. No entry at all means the page is still on
/// its way (analysis not there yet): the plain placeholder.
#[derive(Clone, Copy, Debug)]
pub enum Shown<'a> {
    /// The file of the source is missing (spec 3.5).
    Missing,
    /// What the tile service has for the page.
    Image {
        /// Pieces or the reason for none.
        drawing: &'a Drawing,
        /// Where the image lies.
        image: PageImage,
    },
}

/// One side of the sheet and everything the layers read.
#[allow(missing_debug_implementations, reason = "holds drawings")]
pub struct SideData<'a> {
    /// The sheet.
    pub sheet: &'a ImposedSheet,
    /// The layout of the sheet.
    pub layout: &'a Layout,
    /// The side.
    pub surface: &'a Surface,
    /// Its scene.
    pub scene: &'a Scene,
    /// Where the side lies in the world and whether it is faint.
    pub panel: Panel,
    /// Findings of the sheet.
    pub issues: &'a [Issue],
    /// File names of the sources, for the folio labels.
    pub names: &'a dyn Fn(SourceId) -> Option<String>,
    /// The images of each placement, in the order of `surface.placements`.
    pub shown: &'a [Option<Shown<'a>>],
    /// Selected slots.
    pub selection: &'a [SlotKey],
}

/// Draws one side. A faint side (the back seen through the front) is painted over the front: it
/// leaves out the paper, which would veil the front, and the folios, badges and the selection.
pub fn side(ctx: &Ctx<'_>, data: &SideData<'_>) {
    let g = Geo {
        ctx,
        panel: data.panel,
        alpha: if data.panel.faded { SEE_THROUGH } else { 1.0 },
    };
    if !data.panel.faded {
        g.paper(data.scene);
    }
    if ctx.overlays.contains(Overlay::Grid) {
        g.grid(data.scene);
    }
    if ctx.overlays.contains(Overlay::Marks) {
        g.marks(data.surface, false);
    }
    g.content(data);
    if ctx.overlays.contains(Overlay::Bleed) {
        g.bleed(data.surface);
    }
    if ctx.overlays.contains(Overlay::Marks) {
        g.marks(data.surface, true);
    }
    if ctx.overlays.contains(Overlay::Printable) {
        g.printable(data.scene);
    }
    if ctx.overlays.contains(Overlay::Gripper) {
        g.gripper(data);
    }
    if ctx.overlays.contains(Overlay::Grain) {
        g.grain(data);
    }
    if ctx.overlays.contains(Overlay::CutLines) {
        g.cut_lines(&data.surface.cut_lines);
    }
    if ctx.overlays.contains(Overlay::FoldLines) {
        g.fold_lines(&data.surface.fold_lines);
    }
    if ctx.overlays.contains(Overlay::Head) {
        g.heads(data);
    }
    if ctx.overlays.contains(Overlay::Creep) {
        g.creep(data);
    }
    if !data.panel.faded {
        if ctx.overlays.contains(Overlay::Folios) {
            g.folios(data);
        }
        if ctx.overlays.contains(Overlay::Issues) {
            g.badges(data);
        }
    }
    if ctx.overlays.contains(Overlay::Guides) {
        g.guides(data);
    }
    if !data.panel.faded {
        g.selection(data);
    }
}

/// The unit vector a head points along on the sheet (y up). A quadrant turns clockwise.
#[must_use]
pub fn head_vector(head: Quadrant) -> (f64, f64) {
    match head {
        Quadrant::R0 => (0.0, 1.0),
        Quadrant::R90 => (1.0, 0.0),
        Quadrant::R180 => (0.0, -1.0),
        Quadrant::R270 => (-1.0, 0.0),
    }
}

/// The corner points of a rectangle, counter-clockwise from the lower left.
fn corners(r: Rect) -> [Point; 4] {
    [
        Point::new(r.x0, r.y0),
        Point::new(r.x1, r.y0),
        Point::new(r.x1, r.y1),
        Point::new(r.x0, r.y1),
    ]
}

/// Sheet space to the screen for one side.
struct Geo<'a> {
    ctx: &'a Ctx<'a>,
    panel: Panel,
    alpha: f32,
}

impl Geo<'_> {
    fn pos(&self, p: Point) -> Pos2 {
        let world = self.panel.to_world(p);
        let s = self.ctx.viewport.to_screen(world);
        Pos2::new(
            self.ctx.origin.x + s.x as f32,
            self.ctx.origin.y + s.y as f32,
        )
    }

    fn rect(&self, r: Rect) -> egui::Rect {
        egui::Rect::from_two_pos(
            self.pos(Point::new(r.x0, r.y0)),
            self.pos(Point::new(r.x1, r.y1)),
        )
    }

    /// Points on the screen per point of the sheet.
    fn scale(&self) -> f32 {
        self.ctx.viewport.zoom as f32
    }

    /// A colour at the opacity of this side.
    fn fade(&self, colour: Color32) -> Color32 {
        if self.alpha < 1.0 {
            colour.gamma_multiply(self.alpha)
        } else {
            colour
        }
    }

    fn stroke(&self, width: f32, colour: Color32) -> Stroke {
        Stroke::new(width, self.fade(colour))
    }

    fn add(&self, shape: Shape) {
        self.ctx.painter.add(shape);
    }

    fn add_all(&self, shapes: Vec<Shape>) {
        self.ctx.painter.extend(shapes);
    }

    /// A line of the sheet as dashes `dashes` long with `gaps` between them (screen pixels).
    fn dashed(&self, line: Line, stroke: Stroke, dashes: &[f32], gaps: &[f32]) {
        let points = [self.pos(line.from), self.pos(line.to)];
        self.add_all(Shape::dashed_line_with_offset(
            &points, stroke, dashes, gaps, 0.0,
        ));
    }

    /// A line in the outline of a rectangle, dashed or solid.
    fn outline(&self, r: Rect, stroke: Stroke, dashes: Option<(&[f32], &[f32])>) {
        let mut points: Vec<Pos2> = corners(r).into_iter().map(|p| self.pos(p)).collect();
        points.push(points[0]);
        match dashes {
            None => self.add(Shape::line(points, stroke)),
            Some((d, g)) => {
                self.add_all(Shape::dashed_line_with_offset(&points, stroke, d, g, 0.0));
            }
        }
    }

    /// Paper with a thin border.
    fn paper(&self, scene: &Scene) {
        let t = self.ctx.tokens;
        let r = self.rect(scene.paper);
        self.ctx.painter.rect_filled(r, 0.0, self.fade(t.paper));
        self.ctx.painter.rect_stroke(
            r,
            0.0,
            self.stroke(1.0, t.border_strong),
            egui::StrokeKind::Outside,
        );
    }

    /// The grid at the major step of the ruler over the paper.
    fn grid(&self, scene: &Scene) {
        let (step, _) = ruler::major_step(self.ctx.viewport.zoom, self.ctx.unit);
        let step_pt = self.ctx.unit.to_pt(step);
        if step_pt <= 0.0 {
            return;
        }
        let colour = self.fade(self.ctx.tokens.text_secondary.gamma_multiply(0.15));
        let stroke = Stroke::new(1.0, colour);
        let paper = scene.paper;
        let mut x = (paper.x0 / step_pt).ceil() * step_pt;
        while x <= paper.x1 {
            self.add(Shape::line_segment(
                [
                    self.pos(Point::new(x, paper.y0)),
                    self.pos(Point::new(x, paper.y1)),
                ],
                stroke,
            ));
            x += step_pt;
        }
        let mut y = (paper.y0 / step_pt).ceil() * step_pt;
        while y <= paper.y1 {
            self.add(Shape::line_segment(
                [
                    self.pos(Point::new(paper.x0, y)),
                    self.pos(Point::new(paper.x1, y)),
                ],
                stroke,
            ));
            y += step_pt;
        }
    }

    /// Marks below or above the content as vectors (spec 4.1 `marks`); white parts are not
    /// drawn.
    fn marks(&self, surface: &Surface, above: bool) {
        for mark in surface.marks.iter().filter(|m| m.above_content == above) {
            self.mark(mark);
        }
    }

    fn mark(&self, mark: &PlacedMark) {
        match &mark.geom {
            MarkGeom::Path {
                path,
                stroke,
                fill,
                color,
            } => {
                let Some(colour) = self.mark_colour(color) else {
                    return;
                };
                let width = stroke
                    .as_ref()
                    .map_or(0.5, |s| s.width)
                    .mul_add(f64::from(self.scale()), 0.0)
                    .max(0.75) as f32;
                for points in self.flatten(path) {
                    if *fill && points.len() >= 3 {
                        self.add(Shape::convex_polygon(points.clone(), colour, Stroke::NONE));
                    }
                    if stroke.is_some() || !*fill {
                        self.add(Shape::line(points, Stroke::new(width, colour)));
                    }
                }
            }
            MarkGeom::Barcode {
                modules,
                color,
                ctm,
                ..
            } => {
                let Some(colour) = self.mark_colour(color) else {
                    return;
                };
                // The modules are in the space of the barcode, as the output draws them.
                for points in self.flatten(&modules.transformed(*ctm)) {
                    if points.len() >= 3 {
                        self.add(Shape::convex_polygon(points, colour, Stroke::NONE));
                    }
                }
            }
            MarkGeom::Text { .. } | MarkGeom::Form { .. } => {}
        }
    }

    /// A mark colour on the screen; `Registration` is the register colour of the look.
    fn mark_colour(&self, colour: &MarkColor) -> Option<Color32> {
        let cmyk = |c: f64, m: f64, y: f64, k: f64| {
            let channel =
                |v: f64| ((1.0 - v.clamp(0.0, 1.0)) * (1.0 - k.clamp(0.0, 1.0)) * 255.0) as u8;
            Color32::from_rgb(channel(c), channel(m), channel(y))
        };
        let colour = match colour {
            MarkColor::Registration { tint } => self
                .ctx
                .tokens
                .register
                .gamma_multiply(tint.clamp(0.0, 1.0) as f32),
            MarkColor::Process { c, m, y, k } => cmyk(*c, *m, *y, *k),
            MarkColor::Spot { alt_cmyk, .. } => {
                cmyk(alt_cmyk[0], alt_cmyk[1], alt_cmyk[2], alt_cmyk[3])
            }
            MarkColor::PerSeparation => self.ctx.tokens.text_secondary,
            MarkColor::White => return None,
        };
        Some(self.fade(colour))
    }

    /// The sub-paths of `path` on the screen; curves become short lines and closed paths repeat
    /// their first point.
    fn flatten(&self, path: &Path) -> Vec<Vec<Pos2>> {
        let mut out: Vec<Vec<Pos2>> = Vec::new();
        let mut current: Vec<Point> = Vec::new();
        let finish = |current: &mut Vec<Point>, close: bool, out: &mut Vec<Vec<Pos2>>| {
            if current.len() >= 2 {
                if close && let Some(first) = current.first().copied() {
                    current.push(first);
                }
                out.push(current.iter().map(|p| self.pos(*p)).collect());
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
                            u * u * u * a
                                + 3.0 * u * u * t * b
                                + 3.0 * u * t * t * c
                                + t * t * t * d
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

    /// How the page is drawn: each way the image goes to the sheet and the part of the screen it
    /// may show (`None` for all of what the clip lets through). A page with generated bleed is
    /// drawn as in the output: cut at the trim and, again, as mirrored or stretched copies in the
    /// strips around it.
    fn layers(&self, placement: &Placement) -> Vec<(Transform, Option<Vec<Pos2>>)> {
        bleed::drawn(placement)
            .into_iter()
            .map(|(ctm, area)| {
                (
                    ctm,
                    area.map(|corners| corners.iter().map(|p| self.pos(*p)).collect()),
                )
            })
            .collect()
    }

    /// The outline of a clip on the screen, when it is a convex polygon that the rectangle of its
    /// bounds does not stand for: the clip of a page that is turned freely.
    fn clip_outline(&self, path: &Path) -> Option<Vec<Pos2>> {
        let mut flat = self.flatten(path);
        if flat.len() != 1 {
            return None;
        }
        clip::outline(&flat.remove(0))
    }

    /// Page images, or the wireframe when `thumbnails` is off (spec 4.1).
    fn content(&self, data: &SideData<'_>) {
        let images = self.ctx.overlays.contains(Overlay::Thumbnails);
        for (i, placement) in data.surface.placements.iter().enumerate() {
            let shown = data.shown.get(i).copied().flatten();
            if images {
                self.page(data, placement, shown);
            } else {
                self.wireframe(placement);
            }
        }
    }

    /// The folio large and centred, in the secondary text colour.
    fn big_folio(&self, trim: egui::Rect, placement: &Placement) {
        let Some(folio) = placement.folio else {
            return;
        };
        if trim.width().min(trim.height()) < 16.0 {
            return;
        }
        let size = (trim.width().min(trim.height()) * 0.28).clamp(10.0, 64.0);
        self.ctx.painter.text(
            trim.center(),
            Align2::CENTER_CENTER,
            folio.to_string(),
            FontId::proportional(size),
            self.fade(self.ctx.tokens.text_secondary),
        );
    }

    /// Endformat frame and folio (the page images are off).
    fn wireframe(&self, placement: &Placement) {
        let trim = self.rect(placement.trim_rect);
        self.ctx.painter.rect_stroke(
            trim,
            0.0,
            self.stroke(1.0, self.ctx.tokens.border_strong),
            egui::StrokeKind::Middle,
        );
        self.big_folio(trim, placement);
    }

    /// A page: its image where there is one, else the placeholder (spec 3.5).
    fn page(&self, data: &SideData<'_>, placement: &Placement, shown: Option<Shown<'_>>) {
        let t = self.ctx.tokens;
        let trim = self.rect(placement.trim_rect);
        let clip = placement
            .clip
            .bounds()
            .map_or(trim, |bounds| self.rect(bounds));
        if let Some(Shown::Image { drawing, image }) = shown
            && !drawing.pieces.is_empty()
        {
            let painter = self
                .ctx
                .painter
                .with_clip_rect(clip.intersect(self.ctx.painter.clip_rect()));
            let layers = self.layers(placement);
            // The painter cuts at a rectangle. A page that is turned freely has a clip that turns
            // with it, and the output cuts at that, so the meshes are cut at its outline.
            let outline = self.clip_outline(&placement.clip);
            for piece in &drawing.pieces {
                for (ctm, area) in &layers {
                    let mut polygon = self.piece(*ctm, &image, piece).vertices;
                    if let Some(area) = area {
                        polygon = clip::cut(&polygon, area);
                    }
                    if let Some(outline) = &outline {
                        polygon = clip::cut(&polygon, outline);
                    }
                    if let Some(mesh) = clip::fan(piece.texture, polygon) {
                        painter.add(Shape::mesh(mesh));
                    }
                }
            }
            return;
        }
        // The placeholder: paper, a thin frame, the folio. A faint side has no paper of its own.
        if self.alpha >= 1.0 {
            self.ctx.painter.rect_filled(trim, 0.0, t.paper);
        }
        self.ctx.painter.rect_stroke(
            trim,
            0.0,
            self.stroke(1.0, t.border_strong),
            egui::StrokeKind::Middle,
        );
        let note = match shown {
            Some(Shown::Missing) => Some(self.ctx.texts.get("canvas-source-missing")),
            Some(Shown::Image { drawing, .. }) if matches!(drawing.status, Status::Failed(_)) => {
                placement.source.map(|source| {
                    let file = (data.names)(source.source).unwrap_or_default();
                    self.ctx.texts.fmt(
                        "canvas-render-failed",
                        &[
                            ("file", &file),
                            ("page", &(source.page_index + 1).to_string()),
                        ],
                    )
                })
            }
            _ => None,
        };
        if let Some(note) = note {
            self.hatch(trim, t.danger, 0.25);
            if trim.width() > 48.0 {
                self.ctx.painter.with_clip_rect(trim).text(
                    trim.center(),
                    Align2::CENTER_CENTER,
                    note,
                    FontId::proportional(11.0),
                    self.fade(t.danger),
                );
            }
        } else if placement.source.is_some() {
            self.big_folio(trim, placement);
        }
    }

    /// The mesh of one piece: the corners of its part of the page image through `ctm`, which
    /// takes the page to the sheet (the CTM of the placement, or that of a layer of its bleed).
    fn piece(&self, ctm: Transform, image: &PageImage, piece: &Piece) -> Mesh {
        let to_screen = image.to_raw.then(ctm);
        // From the top left of the image, as the pieces say it.
        let rect = image.rect;
        let at = |fx: f64, fy: f64| {
            self.pos(to_screen.apply(Point::new(
                rect.x0 + fx * rect.width(),
                rect.y1 - fy * rect.height(),
            )))
        };
        let (r, uv) = (piece.region, piece.uv);
        let colour = self.fade(Color32::WHITE);
        let mut mesh = Mesh::with_texture(piece.texture);
        for ((fx, fy), (u, v)) in [(r.x0, r.y0), (r.x1, r.y0), (r.x1, r.y1), (r.x0, r.y1)]
            .into_iter()
            .zip([
                (uv.x0, uv.y0),
                (uv.x1, uv.y0),
                (uv.x1, uv.y1),
                (uv.x0, uv.y1),
            ])
        {
            mesh.vertices.push(Vertex {
                pos: at(fx, fy),
                uv: Pos2::new(u as f32, v as f32),
                color: colour,
            });
        }
        mesh.indices.extend([0, 1, 2, 0, 2, 3]);
        mesh
    }

    /// Diagonal lines over a rectangle at 45 degrees.
    fn hatch(&self, area: egui::Rect, colour: Color32, opacity: f32) {
        let painter = self
            .ctx
            .painter
            .with_clip_rect(area.intersect(self.ctx.painter.clip_rect()));
        let stroke = Stroke::new(1.0, self.fade(colour.gamma_multiply(opacity)));
        let gap = 6.0;
        let span = area.width() + area.height();
        let mut d = 0.0;
        while d < span {
            painter.line_segment(
                [
                    Pos2::new(area.min.x + d, area.max.y),
                    Pos2::new(area.min.x + d - area.height(), area.min.y),
                ],
                stroke,
            );
            d += gap;
        }
    }

    /// The outline of the bleed: dotted 1 px (spec 4.1).
    fn bleed(&self, surface: &Surface) {
        let stroke = self.stroke(1.0, self.ctx.colours.bleed);
        for placement in &surface.placements {
            let flat = self.flatten(&placement.clip);
            for mut points in flat {
                // Dots 1 px long with 2 px between.
                let shapes = Shape::dashed_line_with_offset(&points, stroke, &[1.0], &[2.0], 0.0);
                points.clear();
                self.add_all(shapes);
            }
        }
    }

    /// Printable area (dash-dot 8/3/2/3) and plate (dashed) (spec 4.1).
    fn printable(&self, scene: &Scene) {
        self.outline(
            scene.printable,
            self.stroke(1.0, self.ctx.colours.printable),
            Some((&[8.0, 2.0], &[3.0, 3.0])),
        );
        if let Some(plate) = scene.plate {
            self.outline(
                plate,
                self.stroke(1.0, self.ctx.tokens.text_secondary),
                Some((&[4.0], &[3.0])),
            );
        }
    }

    /// The gripper margin along the foot of the side (spec 4.1): hatched at 30 % with the arrow
    /// of the side lay on the front. Work and tumble turns the sheet about its horizontal axis,
    /// so the form keeps the margin at the head as well (the engine reserves it there too).
    fn gripper(&self, data: &SideData<'_>) {
        let length = data.layout.sheet.gripper.to_pt();
        if length <= 0.0 {
            return;
        }
        let paper = data.scene.paper;
        let foot = Rect::new(
            paper.x0,
            paper.y0,
            paper.x1,
            (paper.y0 + length).min(paper.y1),
        );
        let mut strips = vec![foot];
        if data.layout.sheet.work_style == WorkStyle::WorkAndTumble {
            strips.push(Rect::new(
                paper.x0,
                (paper.y1 - length).max(paper.y0),
                paper.x1,
                paper.y1,
            ));
        }
        for strip in strips {
            let area = self.rect(strip);
            self.hatch(area, self.ctx.colours.gripper, 0.30);
            self.ctx.painter.rect_stroke(
                area,
                0.0,
                self.stroke(1.0, self.ctx.colours.gripper.gamma_multiply(0.6)),
                egui::StrokeKind::Middle,
            );
        }
        if data.panel.side == Side::Front {
            self.side_lay(paper, foot, data.layout.sheet.side_lay);
        }
    }

    /// The arrow of the side lay: a filled triangle at the lay edge just above the gripper.
    fn side_lay(&self, paper: Rect, strip: Rect, lay: SideLay) {
        let size = 10.0 / self.scale();
        let (x, dir) = match lay {
            SideLay::Left => (paper.x0, 1.0),
            SideLay::Right => (paper.x1, -1.0),
        };
        let y = strip.y1 + f64::from(size) * 1.5;
        let tip = Point::new(x, y);
        let a = Point::new(x + dir * f64::from(size), y + f64::from(size) * 0.5);
        let b = Point::new(x + dir * f64::from(size), y - f64::from(size) * 0.5);
        self.add(Shape::convex_polygon(
            vec![self.pos(tip), self.pos(a), self.pos(b)],
            self.fade(self.ctx.colours.gripper),
            Stroke::NONE,
        ));
    }

    /// The arrow along the grain in the centre of the paper (spec 4.1): 24 px.
    fn grain(&self, data: &SideData<'_>) {
        let paper = data.scene.paper;
        let long_is_wide = paper.width() >= paper.height();
        let along_x = match data.layout.sheet.grain {
            Grain::Long => long_is_wide,
            Grain::Short => !long_is_wide,
        };
        let c = self.pos(Point::new(
            f64::midpoint(paper.x0, paper.x1),
            f64::midpoint(paper.y0, paper.y1),
        ));
        let half = 12.0;
        let (a, b) = if along_x {
            (Pos2::new(c.x - half, c.y), Pos2::new(c.x + half, c.y))
        } else {
            (Pos2::new(c.x, c.y + half), Pos2::new(c.x, c.y - half))
        };
        self.arrow(a, b, self.stroke(1.5, self.ctx.tokens.text_secondary));
    }

    /// A line from `a` to `b` with a filled head at `b`.
    fn arrow(&self, a: Pos2, b: Pos2, stroke: Stroke) {
        let d = b - a;
        let len = d.length();
        if len < 1.0 {
            return;
        }
        let dir = d / len;
        let normal = egui::vec2(-dir.y, dir.x);
        let head = (len * 0.4).clamp(4.0, 8.0);
        self.add(Shape::line_segment([a, b], stroke));
        self.add(Shape::convex_polygon(
            vec![
                b,
                b - dir * head + normal * head * 0.5,
                b - dir * head - normal * head * 0.5,
            ],
            stroke.color,
            Stroke::NONE,
        ));
    }

    /// Cut lines: solid, 1 px, with a white edge on page images (spec 4.4).
    fn cut_lines(&self, lines: &[Line]) {
        let stroke = self.stroke(1.0, self.ctx.colours.cut);
        for line in lines {
            self.edged(*line, stroke);
        }
    }

    /// A line with a white edge below it so it reads over page images.
    fn edged(&self, line: Line, stroke: Stroke) {
        let points = [self.pos(line.from), self.pos(line.to)];
        self.add(Shape::line_segment(
            points,
            Stroke::new(
                stroke.width + 2.0,
                self.fade(Color32::WHITE.gamma_multiply(0.7)),
            ),
        ));
        self.add(Shape::line_segment(points, stroke));
    }

    /// Fold lines: dashed 6/4 with the number of the fold order and the direction as a symbol
    /// at the start (spec 4.1).
    fn fold_lines(&self, lines: &[FoldLine]) {
        let colour = self.ctx.colours.fold;
        let stroke = self.stroke(1.0, colour);
        for fold in lines {
            let points = [self.pos(fold.line.from), self.pos(fold.line.to)];
            self.add(Shape::line_segment(
                points,
                Stroke::new(3.0, self.fade(Color32::WHITE.gamma_multiply(0.7))),
            ));
            self.add_all(Shape::dashed_line_with_offset(
                &points,
                stroke,
                &[6.0],
                &[4.0],
                0.0,
            ));
            let symbol = match fold.direction {
                FoldDirection::Over => "▲",
                FoldDirection::Under => "▼",
            };
            let at = points[0] + egui::vec2(4.0, 2.0);
            self.ctx.painter.text(
                at,
                Align2::LEFT_TOP,
                format!("{} {symbol}", fold.order),
                FontId::proportional(11.0),
                self.fade(colour),
            );
        }
    }

    /// The triangle at the head of every page (spec 4.1): 8 px, filled with the register colour
    /// and a white edge.
    fn heads(&self, data: &SideData<'_>) {
        for placement in &data.surface.placements {
            let trim = placement.trim_rect;
            let (dx, dy) = head_vector(placement.head);
            let centre = trim.center();
            let half = (f64::midpoint(trim.width() * dx.abs(), trim.height() * dy.abs())) * 0.5;
            // The point on the head edge, a little inside.
            let edge = Point::new(
                centre.x + dx * half * 2.0 * 0.5,
                centre.y + dy * half * 2.0 * 0.5,
            );
            let tip = self.pos(edge);
            let inward = egui::vec2(-dx as f32, dy as f32);
            let side = egui::vec2(-inward.y, inward.x);
            let size = 8.0;
            let a = tip + inward * 2.0;
            let b = a + inward * size + side * (size * 0.5);
            let c = a + inward * size - side * (size * 0.5);
            self.add(Shape::convex_polygon(
                vec![a, b, c],
                self.fade(self.ctx.tokens.register),
                Stroke::new(1.0, self.fade(Color32::WHITE)),
            ));
        }
    }

    /// The creep arrows with their value (spec 4.1) where a page was shifted.
    fn creep(&self, data: &SideData<'_>) {
        let colour = self.ctx.colours.creep;
        for placement in &data.surface.placements {
            let shift = placement.creep_shift;
            if shift.x.abs() < 1e-6 && shift.y.abs() < 1e-6 {
                continue;
            }
            let trim = placement.trim_rect;
            let from = self.pos(trim.center());
            let to = self.pos(Point::new(
                trim.center().x + shift.x,
                trim.center().y + shift.y,
            ));
            let d = to - from;
            // Short shifts would vanish; show the direction with at least 14 px.
            let (a, b) = if d.length() < 14.0 && d.length() > 0.0 {
                (from, from + d / d.length() * 14.0)
            } else {
                (from, to)
            };
            self.arrow(a, b, self.stroke(1.5, colour));
            let value = shift.x.hypot(shift.y);
            let text = Length::from_pt_in(value, self.ctx.unit).display(self.ctx.decimal);
            self.ctx.painter.text(
                b + egui::vec2(3.0, 3.0),
                Align2::LEFT_TOP,
                text,
                FontId::proportional(10.0),
                self.fade(colour),
            );
        }
    }

    /// Folio and source page at the foot of each page, on a fixed surface (spec 4.1).
    fn folios(&self, data: &SideData<'_>) {
        let t = self.ctx.tokens;
        for placement in &data.surface.placements {
            let Some(folio) = placement.folio else {
                continue;
            };
            let trim = self.rect(placement.trim_rect);
            if trim.width() < 48.0 {
                continue;
            }
            let text = match placement.source {
                Some(source) => match (data.names)(source.source) {
                    Some(file) => self.ctx.texts.fmt(
                        "canvas-folio-source",
                        &[
                            ("folio", &folio.to_string()),
                            ("file", &file),
                            ("page", &(source.page_index + 1).to_string()),
                        ],
                    ),
                    None => folio.to_string(),
                },
                None => folio.to_string(),
            };
            let font = FontId::proportional(11.0);
            let galley = self.ctx.painter.layout_no_wrap(text, font, t.text_primary);
            let size = galley.size() + egui::vec2(8.0, 4.0);
            let size = egui::vec2(size.x.min(trim.width() - 4.0), size.y);
            let rect = egui::Rect::from_min_size(
                Pos2::new(trim.center().x - size.x / 2.0, trim.max.y - size.y - 3.0),
                size,
            );
            let painter = self.ctx.painter.with_clip_rect(rect);
            painter.rect_filled(rect, 3.0, t.surface_1);
            painter.galley(rect.min + egui::vec2(4.0, 2.0), galley, t.text_primary);
        }
    }

    /// The findings of the sheet: a badge with the count per severity at the top right of the
    /// page, and for the sheet itself at the top left of the paper (spec 4.1).
    fn badges(&self, data: &SideData<'_>) {
        use spork_model::issue::{IssueLoc, Severity};
        let t = self.ctx.tokens;
        let count = |matches: &dyn Fn(&IssueLoc) -> bool, severity: Severity| {
            data.issues
                .iter()
                .filter(|i| i.severity == severity && matches(&i.location))
                .count()
        };
        let badges = |anchor: Pos2, left: bool, matches: &dyn Fn(&IssueLoc) -> bool| {
            let mut x = anchor.x;
            for (severity, colour) in [
                (Severity::Error, t.danger),
                (Severity::Warning, t.warning),
                (Severity::Info, t.info),
            ] {
                let n = count(matches, severity);
                if n == 0 {
                    continue;
                }
                let label = n.to_string();
                let w = 14.0 + 6.0 * label.len() as f32;
                let rect = if left {
                    egui::Rect::from_min_size(Pos2::new(x, anchor.y), egui::vec2(w, 14.0))
                } else {
                    egui::Rect::from_min_size(Pos2::new(x - w, anchor.y), egui::vec2(w, 14.0))
                };
                self.ctx.painter.rect_filled(rect, 7.0, colour);
                self.ctx.painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(10.0),
                    t.on_accent,
                );
                x = if left { x + w + 2.0 } else { x - w - 2.0 };
            }
        };
        let layout = data.layout.id;
        let index = data.sheet.id.index;
        let paper = self.rect(data.scene.paper);
        badges(
            paper.min + egui::vec2(4.0, 4.0),
            true,
            &|loc| matches!(loc, IssueLoc::Sheet { layout: l, index: i } if *l == layout && *i == index),
        );
        for placement in &data.surface.placements {
            let slot = placement.slot;
            let trim = self.rect(placement.trim_rect);
            badges(
                Pos2::new(trim.max.x - 3.0, trim.min.y + 3.0),
                false,
                &|loc| {
                    matches!(loc, IssueLoc::Slot { layout: l, sheet: i, slot: s }
                        if *l == layout && *i == index && *s == slot)
                },
            );
        }
    }

    /// Guides on this side; locked ones dashed (spec 4.1).
    fn guides(&self, data: &SideData<'_>) {
        let stroke = self.stroke(1.0, self.ctx.colours.guide);
        let paper = data.scene.paper;
        for view in &data.scene.guides {
            let Some(guide) = data.layout.guides.get(view.index) else {
                continue;
            };
            let line = match view.orientation {
                GuideOrientation::Vertical => Line {
                    from: Point::new(view.at, paper.y0),
                    to: Point::new(view.at, paper.y1),
                },
                GuideOrientation::Horizontal => Line {
                    from: Point::new(paper.x0, view.at),
                    to: Point::new(paper.x1, view.at),
                },
            };
            if guide.locked {
                self.dashed(line, stroke, &[4.0], &[3.0]);
            } else {
                let points = [self.pos(line.from), self.pos(line.to)];
                self.add(Shape::line_segment(points, stroke));
            }
        }
    }

    /// The selected pages: 2 px in the selection colour with a white edge on the outside
    /// (spec 4.3).
    fn selection(&self, data: &SideData<'_>) {
        for key in data.selection {
            let Some(slot) = data.scene.slot(*key) else {
                continue;
            };
            self.selected(slot);
        }
    }

    fn selected(&self, slot: &SlotView) {
        let r = self.rect(slot.trim);
        let painter = self.ctx.painter;
        painter.rect_stroke(
            r.expand(1.5),
            0.0,
            Stroke::new(1.0, Color32::WHITE),
            egui::StrokeKind::Outside,
        );
        painter.rect_stroke(
            r,
            0.0,
            Stroke::new(2.0, self.ctx.tokens.canvas_selection),
            egui::StrokeKind::Middle,
        );
    }
}

#[cfg(test)]
mod tests {
    use egui::TextureId;
    use spork_model::layout::SlotKey;

    use super::*;
    use crate::canvas::testing::Setup;
    use crate::canvas::window::{Overlay, Overlays, Preset};
    use crate::design::tokens::{self, Look};
    use crate::render::pool::Failure;
    use crate::render::service::{Piece, Region};

    fn tokens() -> Tokens {
        tokens::tokens(Look::Light, tokens::default_accent(Look::Light))
    }

    fn only(overlay: Overlay) -> Overlays {
        let mut o = Overlays::NONE;
        o.set(overlay, true);
        o
    }

    #[test]
    fn the_paper_is_drawn_even_with_every_overlay_off() {
        let drawn = Setup::new("booklet-saddle-16", Overlays::NONE).draw();
        assert!(drawn.has(tokens().paper));
        // Nothing of the overlays: none of their colours.
        let c = Colours::default();
        for colour in [
            c.bleed,
            c.cut,
            c.fold,
            c.printable,
            c.gripper,
            c.guide,
            c.creep,
        ] {
            assert!(!drawn.has(colour), "{colour:?}");
        }
    }

    #[test]
    fn each_line_overlay_draws_its_own_colour_and_only_when_it_is_on() {
        let c = Colours::default();
        for (overlay, colour) in [
            (Overlay::Bleed, c.bleed),
            (Overlay::CutLines, c.cut),
            (Overlay::FoldLines, c.fold),
            (Overlay::Printable, c.printable),
        ] {
            let on = Setup::new("booklet-saddle-16", only(overlay)).draw();
            assert!(on.has(colour), "{overlay:?} draws its colour");
            let off = Setup::new("booklet-saddle-16", Overlays::NONE).draw();
            assert!(!off.has(colour), "{overlay:?} is off");
        }
    }

    #[test]
    fn the_standard_preset_shows_more_than_minimal_and_all_shows_the_most() {
        let count = |preset| {
            Setup::new("booklet-saddle-16", Overlays::preset(preset))
                .draw()
                .shapes
                .len()
        };
        assert!(count(Preset::Minimal) < count(Preset::Standard));
        assert!(count(Preset::Standard) < count(Preset::All));
    }

    #[test]
    fn creep_arrows_only_where_pages_are_shifted() {
        let c = Colours::default();
        let creeping = Setup::new("sig-creep", only(Overlay::Creep)).draw();
        assert!(creeping.has(c.creep));
        let plain = Setup::new("booklet-saddle-16", only(Overlay::Creep)).draw();
        assert!(!plain.has(c.creep));
        // The value is shown in the display unit.
        assert!(
            creeping.texts().iter().any(|t| t.ends_with("mm")),
            "{:?}",
            creeping.texts()
        );
    }

    #[test]
    fn cut_fold_and_gripper_differ_in_form_and_not_only_in_colour() {
        // On a black-and-white print the colours are gone (spec 15, test 5): the cut line is
        // one solid stroke, the fold line is made of short dashes, the gripper is hatched at 45°.
        let c = Colours::default();
        let mut overlays = Overlays::NONE;
        for overlay in [Overlay::CutLines, Overlay::FoldLines, Overlay::Gripper] {
            overlays.set(overlay, true);
        }
        let mut setup = Setup::new("booklet-saddle-16", overlays);
        setup.gripper = Some(Length::mm(12.0));
        let drawn = setup.draw();
        let length =
            |points: &[Pos2]| -> f32 { points.windows(2).map(|w| (w[1] - w[0]).length()).sum() };

        let cut = drawn.strokes(c.cut);
        assert!(
            cut.iter().any(|line| length(line) > 150.0),
            "a solid cut line along the sheet: {cut:?}"
        );

        let fold = drawn.strokes(c.fold);
        assert!(fold.len() > 10, "{} dashes", fold.len());
        assert!(
            fold.iter().all(|dash| length(dash) <= 6.5),
            "no dash is longer than 6 px: {fold:?}"
        );

        let hatch = drawn.strokes(c.gripper.gamma_multiply(0.30));
        assert!(hatch.len() > 10, "{} hatch lines", hatch.len());
        assert!(
            hatch.iter().all(|line| {
                let d = line[1] - line[0];
                (d.x.abs() - d.y.abs()).abs() < 0.5
            }),
            "every hatch line is at 45°: {hatch:?}"
        );
    }

    #[test]
    fn generated_bleed_is_drawn_as_mirrored_copies_and_the_page_is_cut_at_the_trim() {
        use spork_geom::Insets;
        use spork_model::imposed::BleedGen;
        use spork_model::job::BleedMode;
        let (store, view) = crate::canvas::testing::store_of("booklet-saddle-16");
        let loaded = crate::canvas::scenes::load(&store, &view).unwrap();
        let placement = &loaded.sheet.front.placements[0];
        let (ctm, trim) = (placement.ctm, placement.trim_rect);
        let b = Length::mm(3.0).to_pt();
        let full = Rect::new(trim.x0 - b, trim.y0 - b, trim.x1 + b, trim.y1 + b);
        let mut setup = Setup::new("booklet-saddle-16", only(Overlay::Thumbnails));
        setup.drawings = vec![
            Some(Drawing {
                pieces: vec![Piece {
                    texture: TextureId::Managed(7),
                    region: Region::WHOLE,
                    uv: Region::WHOLE,
                    level: 1,
                }],
                status: Status::Loading,
            }),
            None,
            None,
            None,
        ];
        // The image shows exactly the trim box of the page, and the clip is the trim with the
        // bleed: what lies beyond the trim can only come from the generated bleed.
        let page = ctm.inverse().unwrap().apply_rect(trim);
        setup.image = Some(page);
        setup.clip = Some((0, Path::rect(full)));
        setup.generated = Some((
            0,
            BleedGen {
                mode: BleedMode::Mirror,
                insets: Insets {
                    left: b,
                    right: b,
                    top: b,
                    bottom: b,
                },
                frame: None,
            },
        ));
        let drawn = setup.draw();
        let meshes = drawn.textured();
        // The page and the eight strips around it, which fill the bleed box without a gap.
        assert_eq!(meshes.len(), 9);
        let corner = |x: f64, y: f64| drawn.screen(Point::new(x, y));
        let outer = egui::Rect::from_two_pos(corner(full.x0, full.y0), corner(full.x1, full.y1));
        let total: f32 = meshes.iter().map(area).sum();
        assert!(
            (total - outer.width() * outer.height()).abs() < total * 0.01,
            "{total} is not {}",
            outer.width() * outer.height()
        );
        // Each point of a copy shows the page where the output shows it: the mirror image of the
        // point across the trim edges it lies beyond.
        let mirror = |v: f64, low: f64, high: f64| {
            if v < low {
                2.0 * low - v
            } else if v > high {
                2.0 * high - v
            } else {
                v
            }
        };
        for mesh in &meshes {
            for v in &mesh.vertices {
                assert!(outer.expand(0.05).contains(v.pos), "{:?}", v.pos);
                let at = drawn.sheet(v.pos);
                let shown = ctm.apply(Point::new(
                    page.x0 + f64::from(v.uv.x) * page.width(),
                    page.y1 - f64::from(v.uv.y) * page.height(),
                ));
                let want = Point::new(
                    mirror(at.x, trim.x0, trim.x1),
                    mirror(at.y, trim.y0, trim.y1),
                );
                assert!(
                    (shown.x - want.x).abs() < 0.05 && (shown.y - want.y).abs() < 0.05,
                    "at {at:?} the page shows {shown:?}, not {want:?}"
                );
            }
        }
    }

    #[test]
    fn work_and_tumble_has_a_gripper_margin_at_the_foot_and_at_the_head() {
        use spork_model::layout::WorkStyle;
        let c = Colours::default();
        let (store, view) = crate::canvas::testing::store_of("booklet-saddle-16");
        let paper = crate::canvas::scenes::load(&store, &view)
            .unwrap()
            .sheet
            .paper_rect;
        let hatched = |style: Option<WorkStyle>| {
            let mut setup = Setup::new("booklet-saddle-16", only(Overlay::Gripper));
            setup.gripper = Some(Length::mm(12.0));
            setup.work_style = style;
            let drawn = setup.draw();
            // The hatching of the strip at the foot lies in the lowest 12 mm of the paper on the
            // screen, that of the strip at the head in the highest 12 mm.
            let length = Length::mm(12.0).to_pt();
            let foot = drawn.screen(Point::new(paper.x0, paper.y0 + length)).y;
            let head = drawn.screen(Point::new(paper.x0, paper.y1 - length)).y;
            let lines = drawn.strokes(c.gripper.gamma_multiply(0.30));
            let at_foot = lines.iter().any(|l| l.iter().all(|p| p.y >= foot - 0.5));
            let at_head = lines.iter().any(|l| l.iter().all(|p| p.y <= head + 0.5));
            (at_foot, at_head)
        };
        assert_eq!(hatched(Some(WorkStyle::WorkAndTurn)), (true, false));
        assert_eq!(hatched(Some(WorkStyle::WorkAndTumble)), (true, true));
    }

    #[test]
    fn the_back_is_drawn_like_the_front() {
        let mut setup = Setup::new("booklet-saddle-16", Overlays::preset(Preset::Standard));
        setup.side = Side::Back;
        let drawn = setup.draw();
        assert!(drawn.has(tokens().paper));
        assert!(drawn.has(Colours::default().cut));
    }

    #[test]
    fn a_faint_side_leaves_out_paper_folios_badges_and_selection() {
        let standard = Overlays::preset(Preset::Standard);
        let full = Setup::new("booklet-saddle-16", standard).draw();
        assert!(!full.texts().is_empty());
        let mut faint = Setup::new("booklet-saddle-16", standard);
        faint.faded = true;
        let faint = faint.draw();
        // No folio texts (the folio label text carries the file name).
        assert!(
            faint.texts().iter().all(|t| !t.contains("pdf")),
            "{:?}",
            faint.texts()
        );
        assert!(
            full.texts().iter().any(|t| t.contains("pdf")),
            "{:?}",
            full.texts()
        );
        // The faint side has no paper: over the front it would veil it.
        let paper = tokens().paper;
        assert!(full.fills(paper) > 0);
        assert_eq!(faint.fills(paper), 0);
        assert_eq!(faint.fills(paper.gamma_multiply(SEE_THROUGH)), 0);
        assert!(faint.has(Colours::default().cut.gamma_multiply(SEE_THROUGH)));
    }

    #[test]
    fn the_folio_label_names_the_file_and_the_source_page() {
        let drawn = Setup::new("booklet-saddle-16", only(Overlay::Folios)).draw();
        let texts = drawn.texts();
        assert!(
            texts.iter().any(|t| t.contains("Broschüre.pdf S. ")),
            "{texts:?}"
        );
    }

    #[test]
    fn the_selection_has_a_white_edge_and_the_selection_colour() {
        let (store, view) = crate::canvas::testing::store_of("booklet-saddle-16");
        let loaded = crate::canvas::scenes::load(&store, &view).unwrap();
        let key: SlotKey = loaded.sheet.front.placements[0].slot;
        let mut setup = Setup::new("booklet-saddle-16", Overlays::NONE);
        setup.selection = vec![key];
        let drawn = setup.draw();
        assert!(drawn.has(tokens().canvas_selection));
        let unselected = Setup::new("booklet-saddle-16", Overlays::NONE).draw();
        assert!(!unselected.has(tokens().canvas_selection));
    }

    #[test]
    fn page_images_are_meshes_and_the_wireframe_has_none() {
        let piece = Piece {
            texture: TextureId::Managed(7),
            region: Region::WHOLE,
            uv: Region::WHOLE,
            level: 1,
        };
        let drawing = Drawing {
            pieces: vec![piece],
            status: Status::Loading,
        };
        let mut with = Setup::new("booklet-saddle-16", only(Overlay::Thumbnails));
        with.drawings = vec![Some(drawing.clone()), None, Some(drawing.clone()), None];
        assert_eq!(with.draw().meshes(), 2);
        // Without the overlay the wireframe shows, whatever images there are.
        let mut off = Setup::new("booklet-saddle-16", Overlays::NONE);
        off.drawings = vec![Some(drawing.clone()), None, None, None];
        assert_eq!(off.draw().meshes(), 0);
    }

    /// The area of the triangles of a mesh.
    fn area(mesh: &Mesh) -> f32 {
        mesh.indices
            .chunks(3)
            .map(|t| {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| mesh.vertices[i as usize].pos);
                ((b - a).x * (c - a).y - (b - a).y * (c - a).x).abs() / 2.0
            })
            .sum()
    }

    /// Whether `p` is inside or on the edge of a convex polygon, with `slack` screen points.
    fn inside(polygon: &[Pos2], p: Pos2, slack: f32) -> bool {
        // Which way the polygon runs, from the sign of its signed area.
        let sign = polygon
            .iter()
            .zip(polygon.iter().cycle().skip(1))
            .map(|(a, b)| a.x * b.y - b.x * a.y)
            .sum::<f32>()
            .signum();
        polygon
            .iter()
            .zip(polygon.iter().cycle().skip(1))
            .all(|(a, b)| {
                let (e, d) = (*b - *a, p - *a);
                let length = e.length().max(f32::EPSILON);
                sign * (e.x * d.y - e.y * d.x) / length >= -slack
            })
    }

    #[test]
    fn a_page_is_cut_at_the_turned_clip_of_its_placement_and_not_at_its_bounds() {
        // A page that is turned freely has a clip that is a rectangle turned with it. The image
        // covers all of it, so only the clip can cut the image.
        let (store, view) = crate::canvas::testing::store_of("booklet-saddle-16");
        let loaded = crate::canvas::scenes::load(&store, &view).unwrap();
        let ctm = loaded.sheet.front.placements[0].ctm;
        let image = ctm.apply_rect(Rect::new(0.0, 0.0, 100.0, 100.0));
        let (c, half) = (image.center(), image.width().min(image.height()) * 0.3);
        let turn = Transform::translate(-c.x, -c.y)
            .then(Transform::rotate_cw(30.0))
            .then(Transform::translate(c.x, c.y));
        let clip =
            Path::rect(Rect::new(c.x - half, c.y - half, c.x + half, c.y + half)).transformed(turn);
        let corners: Vec<Point> = clip
            .0
            .iter()
            .filter_map(|seg| match seg {
                PathSeg::MoveTo { to } | PathSeg::LineTo { to } => Some(*to),
                _ => None,
            })
            .collect();
        assert_eq!(corners.len(), 4);

        let mut setup = Setup::new("booklet-saddle-16", only(Overlay::Thumbnails));
        let drawing = Drawing {
            pieces: vec![Piece {
                texture: TextureId::Managed(7),
                region: Region::WHOLE,
                uv: Region::WHOLE,
                level: 1,
            }],
            status: Status::Loading,
        };
        setup.drawings = vec![Some(drawing), None, None, None];
        setup.clip = Some((0, clip));
        let drawn = setup.draw();

        let outline: Vec<Pos2> = corners.iter().map(|p| drawn.screen(*p)).collect();
        // The helper tells the inside from the outside.
        assert!(inside(&outline, drawn.screen(c), 0.0));
        assert!(!inside(
            &outline,
            drawn.screen(Point::new(c.x + 2.0 * half, c.y)),
            0.0
        ));
        let meshes = drawn.textured();
        assert_eq!(meshes.len(), 1);
        let mesh = &meshes[0];
        for v in &mesh.vertices {
            assert!(
                inside(&outline, v.pos, 0.05),
                "{:?} is outside {outline:?}",
                v.pos
            );
        }
        // The page shows where the clip lets it, all of it and no more.
        let expected = {
            let a = (outline[1] - outline[0]).length();
            let b = (outline[2] - outline[1]).length();
            a * b
        };
        assert!(
            (area(mesh) - expected).abs() < expected * 0.01,
            "{} is not {expected}",
            area(mesh)
        );
    }

    #[test]
    fn a_page_that_could_not_be_rendered_gets_a_hatching_in_the_danger_colour() {
        let hatching = tokens().danger.gamma_multiply(0.25);
        let drawn_with = |status| {
            let drawing = Drawing {
                pieces: Vec::new(),
                status,
            };
            let mut setup = Setup::new("booklet-saddle-16", only(Overlay::Thumbnails));
            setup.drawings = vec![Some(drawing); 4];
            setup.draw()
        };
        let failed = drawn_with(Status::Failed(Failure::Crashed));
        assert!(failed.has(hatching));
        assert!(
            failed
                .texts()
                .iter()
                .any(|t| t.contains("Broschüre.pdf") && t.contains("konnte nicht gerendert")),
            "{:?}",
            failed.texts()
        );
        // No worker at all: the placeholder alone, the status bar says why.
        let unavailable = drawn_with(Status::Unavailable("no pdfium".into()));
        assert!(unavailable.has(tokens().paper));
        assert!(!unavailable.has(hatching));
        assert!(!drawn_with(Status::Loading).has(hatching));
    }

    #[test]
    fn a_missing_source_shows_its_text_and_the_hatching() {
        let mut setup = Setup::new("booklet-saddle-16", only(Overlay::Thumbnails));
        setup.missing = true;
        let drawn = setup.draw();
        assert!(drawn.has(tokens().danger.gamma_multiply(0.25)));
        assert!(
            drawn.texts().iter().any(|t| t == "Quelle fehlt"),
            "{:?}",
            drawn.texts()
        );
    }

    #[test]
    fn a_barcode_is_drawn_where_its_transform_puts_the_modules() {
        // The modules are in the space of the barcode; its `ctm` brings them to the sheet.
        let ctm = Transform::scale(2.0, 3.0)
            .then(Transform::rotate_cw(30.0))
            .then(Transform::translate(150.0, 90.0));
        let modules = Rect::new(0.0, 0.0, 10.0, 6.0);
        let mut setup = Setup::new("booklet-saddle-16", only(Overlay::Marks));
        setup.marks = vec![PlacedMark {
            origin: spork_model::imposed::MarkOrigin::Tiling {
                layout: spork_model::LayoutId(uuid::Uuid::from_u128(1)),
            },
            layer: None,
            overprint: false,
            above_content: true,
            knockout: None,
            clip: None,
            geom: MarkGeom::Barcode {
                modules: Path::rect(modules),
                text: Vec::new(),
                text_size: None,
                color: MarkColor::Process {
                    c: 0.0,
                    m: 0.0,
                    y: 0.0,
                    k: 1.0,
                },
                ctm,
            },
            variable: false,
            crop: false,
            bounds: None,
        }];
        let drawn = setup.draw();
        let black = Color32::from_rgb(0, 0, 0);
        let polygons = drawn.polygons(black);
        assert_eq!(polygons.len(), 1, "{polygons:?}");
        let wanted: Vec<Pos2> = [
            Point::new(modules.x0, modules.y0),
            Point::new(modules.x1, modules.y0),
            Point::new(modules.x1, modules.y1),
            Point::new(modules.x0, modules.y1),
        ]
        .iter()
        .map(|p| drawn.screen(ctm.apply(*p)))
        .collect();
        for corner in &wanted {
            assert!(
                polygons[0].iter().any(|p| p.distance(*corner) < 0.05),
                "{corner:?} is not a corner of {:?}",
                polygons[0]
            );
        }
    }

    #[test]
    fn heads_point_along_the_quadrant() {
        assert_eq!(head_vector(Quadrant::R0), (0.0, 1.0));
        assert_eq!(head_vector(Quadrant::R90), (1.0, 0.0));
        assert_eq!(head_vector(Quadrant::R180), (0.0, -1.0));
        assert_eq!(head_vector(Quadrant::R270), (-1.0, 0.0));
    }
}
