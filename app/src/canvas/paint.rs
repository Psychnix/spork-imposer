// SPDX-License-Identifier: GPL-3.0-or-later

//! Drawing one side of a sheet (spec `canvas.md` 4). Everything here turns sheet geometry into
//! egui shapes; nothing is decided here that the engine or the canvas core know better. Line
//! widths are screen pixels and do not change with the zoom (spec 4.4).
//!
//! The order of the layers is the one of spec 4.3: paper, grid, marks below the content, page
//! images or the wireframe, bleed, marks above the content, printable area and plate, gripper,
//! cut and fold lines, head, creep, folios, badges, guides, selection. Dimensions, handles and
//! the preview of the core belong to the gestures (M8f, M8g) and come on top.

use std::collections::BTreeSet;

use egui::epaint::{Mesh, TextShape, Vertex};
use egui::{Align2, Color32, FontFamily, FontId, Painter, Pos2, Shape, Stroke};
use spork_canvas::hit::ItemId;
use spork_canvas::{Panel, Scene, SlotView, Viewport, ruler};
use spork_geom::{DecimalStyle, Length, Point, Quadrant, Rect, Side, Transform, Unit};
use spork_model::common::{Grain, SideLay};
use spork_model::imposed::{
    FoldLine, ImposedSheet, Line, MarkGeom, Path, PathSeg, PlacedMark, Placement, Surface, TextRun,
};
use spork_model::layout::{GuideOrientation, Layout, SlotKey, WorkStyle};
use spork_model::marks::{FoldDirection, MarkColor};
use spork_model::{Issue, SourceId};

use super::bleed;
use super::clip;
use super::colours::Colours;
use super::fill;
use super::flags::HIDDEN_ALPHA;
use super::window::{Overlay, Overlays};
use crate::design::tokens::Tokens;
use crate::render::service::{Drawing, Piece, Status};
use crate::texts::Texts;

/// Opacity of the back seen through the front (spec 4.3).
pub const SEE_THROUGH: f32 = 0.35;

/// The smallest size in pixels at which the lines of a text mark are written.
const MIN_TEXT_PX: f32 = 4.0;

/// The shortest length in pixels of one round of a dash pattern that is drawn as dashes; a
/// finer one is a solid line to the eye, and drawing it would make a shape for every pixel.
const MIN_DASH_PERIOD_PX: f32 = 1.0;

/// The font of the text of a barcode, and of every mark that names none the preview has.
const DEFAULT_FONT: &str = "Inter";

/// The size of the text under a barcode, in points of the barcode space, when it gives none.
const BARCODE_TEXT_SIZE: f64 = 8.0;

/// A line of text of a mark: the shape to draw and the box it covers on the sheet.
struct Written {
    shape: TextShape,
    bounds: Rect,
}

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
    /// The imposition pattern: wireframes without page images and large page numbers; `None`
    /// in the other modes.
    pub scheme: Option<Scheme>,
}

/// How the pages are labelled in the imposition pattern (spec 2): the folio at 40 % of the
/// height of the slot. A part that consists of placeholders only has no fixed number of pages
/// yet: the first half shows "f", the second "n", "n−1", … counted back from the last page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Scheme {
    /// The number of pages of the part when it consists of placeholders only.
    pub open_pages: Option<u32>,
}

impl Scheme {
    /// The text of page `folio`.
    #[must_use]
    pub fn label(self, folio: u32) -> String {
        match self.open_pages {
            Some(total) if folio > total.div_ceil(2) => match total.saturating_sub(folio) {
                0 => "n".to_owned(),
                back => format!("n\u{2212}{back}"),
            },
            _ => folio.to_string(),
        }
    }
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
    /// The layout of the sheet; `None` where only the pages are drawn (the overview), which
    /// leaves out what comes from the layout: gripper, grain and guides.
    pub layout: Option<&'a Layout>,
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
    /// The slots and marks the user hid (by key and by index on the surface): they are drawn at
    /// 15 % opacity, the engine and the output are not touched.
    pub hidden: &'a BTreeSet<ItemId>,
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
        g.marks(data, false);
    }
    g.content(data);
    if ctx.overlays.contains(Overlay::Bleed) {
        g.bleed(data.surface);
    }
    if ctx.overlays.contains(Overlay::Marks) {
        g.marks(data, true);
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

/// Rounded counters of the findings by severity (errors, warnings, information) from `anchor`:
/// growing to the right when `left`, else to the left. A severity without findings is left out.
pub fn counters(painter: &Painter, tokens: &Tokens, anchor: Pos2, left: bool, counts: [usize; 3]) {
    let mut x = anchor.x;
    for (n, colour) in counts
        .into_iter()
        .zip([tokens.danger, tokens.warning, tokens.info])
    {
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
        painter.rect_filled(rect, 7.0, colour);
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(10.0),
            tokens.on_accent,
        );
        x = if left { x + w + 2.0 } else { x - w - 2.0 };
    }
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
    fn marks(&self, data: &SideData<'_>, above: bool) {
        for (index, mark) in data.surface.marks.iter().enumerate() {
            if mark.above_content != above {
                continue;
            }
            self.dimmed(data.hidden.contains(&ItemId::Mark(index)))
                .mark(mark);
        }
    }

    /// The same geometry at the opacity of a hidden item when `hidden`.
    fn dimmed(&self, hidden: bool) -> Self {
        Self {
            ctx: self.ctx,
            panel: self.panel,
            alpha: if hidden {
                self.alpha * HIDDEN_ALPHA
            } else {
                self.alpha
            },
        }
    }

    fn mark(&self, mark: &PlacedMark) {
        // The output cuts a mark at its clip, the printable area where the mark reaches beyond
        // it; the geometry itself is whole.
        let painter = match mark.clip {
            Some(clip) => self
                .ctx
                .painter
                .with_clip_rect(self.rect(clip).intersect(self.ctx.painter.clip_rect())),
            None => self.ctx.painter.clone(),
        };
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
                let half = stroke.as_ref().map_or(0.0, |s| s.width / 2.0);
                self.knockout(
                    &painter,
                    mark,
                    path.bounds()
                        .map(|r| Rect::new(r.x0 - half, r.y0 - half, r.x1 + half, r.y1 + half)),
                );
                let width = stroke
                    .as_ref()
                    .map_or(0.5, |s| s.width)
                    .mul_add(f64::from(self.scale()), 0.0)
                    .max(0.75) as f32;
                let contours = self.flatten(path);
                if *fill {
                    painter.extend(fill::shapes(&contours, colour));
                }
                if stroke.is_some() || !*fill {
                    let dashes = stroke.as_ref().and_then(|s| self.dashes(&s.dash));
                    for points in contours {
                        let line = Stroke::new(width, colour);
                        match &dashes {
                            // The pattern starts again on each sub-path, as in the output.
                            Some((on, off)) => {
                                painter.extend(Shape::dashed_line_with_offset(
                                    &points, line, on, off, 0.0,
                                ));
                            }
                            None => {
                                painter.add(Shape::line(points, line));
                            }
                        }
                    }
                }
            }
            MarkGeom::Barcode {
                modules,
                text,
                text_size,
                color,
                ctm,
            } => {
                let Some(colour) = self.mark_colour(color) else {
                    return;
                };
                // The modules and the text under them are in the space of the barcode, as the
                // output draws them.
                let lines = self.lines(
                    &painter,
                    text,
                    DEFAULT_FONT,
                    text_size.unwrap_or(BARCODE_TEXT_SIZE),
                    *ctm,
                    colour,
                );
                let bounds = lines
                    .iter()
                    .map(|l| l.bounds)
                    .fold(modules.bounds().map(|r| ctm.apply_rect(r)), |all, b| {
                        Some(all.map_or(b, |a| a.union(b)))
                    });
                self.knockout(&painter, mark, bounds);
                painter.extend(fill::shapes(
                    &self.flatten(&modules.transformed(*ctm)),
                    colour,
                ));
                painter.extend(lines.into_iter().map(|l| Shape::Text(l.shape)));
            }
            MarkGeom::Text {
                runs,
                font,
                size,
                color,
                ctm,
            } => {
                let Some(colour) = self.mark_colour(color) else {
                    return;
                };
                let lines = self.lines(&painter, runs, font, *size, *ctm, colour);
                let bounds = lines.iter().map(|l| l.bounds).reduce(Rect::union);
                self.knockout(&painter, mark, bounds);
                painter.extend(lines.into_iter().map(|l| Shape::Text(l.shape)));
            }
            MarkGeom::Form { .. } => {}
        }
    }

    /// Before it paints a mark, the output clears the area of the mark, grown by the knockout
    /// margin of the mark, to paper white (cut at the clip of the mark, like the mark). A faint
    /// side has no paper of its own to clear to.
    fn knockout(&self, painter: &Painter, mark: &PlacedMark, bounds: Option<Rect>) {
        let (Some(margin), Some(bounds)) = (mark.knockout, bounds) else {
            return;
        };
        if self.alpha < 1.0 {
            return;
        }
        let by = margin.max(0.0);
        let grown = Rect::new(
            bounds.x0 - by,
            bounds.y0 - by,
            bounds.x1 + by,
            bounds.y1 + by,
        );
        painter.rect_filled(self.rect(grown), 0.0, self.ctx.tokens.paper);
    }

    /// The lines of a text, each written on its baseline in the size and direction its transform
    /// gives the text space. The mark names a bundled font; the preview has Inter and JetBrains
    /// Mono, and Inter (the font of the output by default) for any other. A line too small to
    /// read is left out: it would be a smudge, and every line costs a layout.
    fn lines(
        &self,
        painter: &Painter,
        runs: &[TextRun],
        font: &str,
        size: f64,
        ctm: Transform,
        colour: Color32,
    ) -> Vec<Written> {
        let family = if font.eq_ignore_ascii_case("JetBrains Mono") {
            FontFamily::Monospace
        } else {
            FontFamily::Proportional
        };
        let mut out = Vec::new();
        for run in runs.iter().filter(|r| !r.text.is_empty()) {
            let start = self.pos(ctm.apply(run.origin));
            let along = self.pos(ctm.apply(Point::new(run.origin.x + 1.0, run.origin.y)));
            let step = along - start;
            let per_unit = step.length();
            let px = size as f32 * per_unit;
            if !px.is_finite() || px < MIN_TEXT_PX {
                continue;
            }
            let galley =
                painter.layout_no_wrap(run.text.clone(), FontId::new(px, family.clone()), colour);
            // The shape turns about its top left corner; the baseline lies below it.
            let down = galley.rows.first().map_or(0.0, |row| {
                row.pos.y + row.row.glyphs.first().map_or(0.0, |g| g.pos.y)
            });
            let angle = step.y.atan2(step.x);
            let (sin, cos) = angle.sin_cos();
            let top_left = start - egui::vec2(-sin * down, cos * down);
            // The box of the line in the text space, from the baseline down to the descent and
            // up to the ascent, and where it lies on the sheet.
            let (width, height) = (galley.size().x, galley.size().y);
            let (x, y) = (run.origin.x, run.origin.y);
            let per_unit = f64::from(per_unit);
            let bounds = ctm.apply_rect(Rect::new(
                x,
                y - f64::from(height - down) / per_unit,
                x + f64::from(width) / per_unit,
                y + f64::from(down) / per_unit,
            ));
            out.push(Written {
                shape: TextShape::new(top_left, galley, colour).with_angle(angle),
                bounds,
            });
        }
        out
    }

    /// The dash pattern of a stroke on the screen as the lengths of the dashes and of the gaps
    /// after them, in pixels; `None` for a line that is drawn solid. The output writes the
    /// pattern as `[on off ...] 0 d` in points of the sheet, and an odd pattern runs twice, the
    /// second time with on and off exchanged. A pattern the output cannot use (a negative
    /// length, or no length at all) and one that is finer than a pixel are solid lines.
    fn dashes(&self, pattern: &[f64]) -> Option<(Vec<f32>, Vec<f32>)> {
        if pattern.is_empty() || pattern.iter().any(|d| !d.is_finite() || *d < 0.0) {
            return None;
        }
        let scale = f64::from(self.scale());
        let round = if pattern.len() % 2 == 1 { 2 } else { 1 };
        let lengths: Vec<f32> = pattern
            .iter()
            .cycle()
            .take(pattern.len() * round)
            .map(|d| (d * scale) as f32)
            .collect();
        if lengths.iter().sum::<f32>() < MIN_DASH_PERIOD_PX {
            return None;
        }
        let on = lengths.iter().step_by(2).copied().collect();
        let off = lengths.iter().skip(1).step_by(2).copied().collect();
        Some((on, off))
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
            // The output prints a spot colour as a separation that runs in a straight line from
            // no ink to the alternate, so the tint scales every channel of the alternate.
            MarkColor::Spot { alt_cmyk, tint, .. } => {
                let tint = if tint.is_finite() {
                    tint.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                cmyk(
                    alt_cmyk[0] * tint,
                    alt_cmyk[1] * tint,
                    alt_cmyk[2] * tint,
                    alt_cmyk[3] * tint,
                )
            }
            MarkColor::PerSeparation => self.ctx.tokens.text_secondary,
            // The output paints white as no ink, which clears what lies below it; where the side
            // has no paper of its own there is nothing to clear to.
            MarkColor::White => return (self.alpha >= 1.0).then_some(self.ctx.tokens.paper),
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
        let images = self.ctx.overlays.contains(Overlay::Thumbnails) && self.ctx.scheme.is_none();
        for (i, placement) in data.surface.placements.iter().enumerate() {
            let shown = data.shown.get(i).copied().flatten();
            let g = self.dimmed(data.hidden.contains(&ItemId::Slot(placement.slot)));
            if images {
                g.page(data, placement, shown);
            } else {
                g.wireframe(placement);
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
        let (size, text) = match self.ctx.scheme {
            Some(scheme) => {
                let text = scheme.label(folio);
                // 40 % of the height, but never wider than the slot.
                let letters = text.chars().count().max(1) as f32;
                let size = (trim.height() * 0.4).min(trim.width() * 0.9 / (letters * 0.6));
                (size.clamp(10.0, 160.0), text)
            }
            None => (
                (trim.width().min(trim.height()) * 0.28).clamp(10.0, 64.0),
                folio.to_string(),
            ),
        };
        self.ctx.painter.text(
            trim.center(),
            Align2::CENTER_CENTER,
            text,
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
        let Some(layout) = data.layout else { return };
        let length = layout.sheet.gripper.to_pt();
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
        if layout.sheet.work_style == WorkStyle::WorkAndTumble {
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
            self.side_lay(paper, foot, layout.sheet.side_lay);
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
        let Some(layout) = data.layout else { return };
        let paper = data.scene.paper;
        let long_is_wide = paper.width() >= paper.height();
        let along_x = match layout.sheet.grain {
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
        let count = |matches: &dyn Fn(&IssueLoc) -> bool, severity: Severity| {
            data.issues
                .iter()
                .filter(|i| i.severity == severity && matches(&i.location))
                .count()
        };
        let badges = |anchor: Pos2, left: bool, matches: &dyn Fn(&IssueLoc) -> bool| {
            let counts = [Severity::Error, Severity::Warning, Severity::Info]
                .map(|severity| count(matches, severity));
            counters(self.ctx.painter, self.ctx.tokens, anchor, left, counts);
        };
        let layout = data.sheet.id.layout;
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
        let Some(layout) = data.layout else { return };
        let stroke = self.stroke(1.0, self.ctx.colours.guide);
        let paper = data.scene.paper;
        for view in &data.scene.guides {
            let Some(guide) = layout.guides.get(view.index) else {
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
    fn a_hidden_slot_is_drawn_at_the_opacity_of_a_hidden_item_and_the_others_are_not() {
        let t = tokens();
        let frame = |drawn: &crate::canvas::testing::Drawn, colour: Color32| {
            drawn.colours().iter().filter(|c| **c == colour).count()
        };
        let dim = t.border_strong.gamma_multiply(HIDDEN_ALPHA);
        let plain = Setup::new("booklet-saddle-16", Overlays::NONE).draw();
        let all = frame(&plain, t.border_strong);
        assert!(all >= 4, "a frame for each of the slots: {all}");
        assert_eq!(frame(&plain, dim), 0);
        let mut setup = Setup::new("booklet-saddle-16", Overlays::NONE);
        setup.hidden.insert(ItemId::Slot(SlotKey {
            side: Side::Front,
            index: 0,
        }));
        let drawn = setup.draw();
        assert_eq!(frame(&drawn, t.border_strong), all - 1);
        assert_eq!(frame(&drawn, dim), 1);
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
    fn a_template_is_numbered_open_in_the_imposition_pattern() {
        let mut setup = Setup::new("booklet-saddle-16", Overlays::NONE);
        setup.scheme = Some(Scheme {
            open_pages: Some(16),
        });
        let texts = setup.draw().texts();
        // The sheet has 13, 4, 16 and 1: the second half of a 16-page part counts back.
        for label in ["1", "4", "n\u{2212}3", "n"] {
            assert!(texts.iter().any(|t| t == label), "{label}: {texts:?}");
        }
        assert!(!texts.iter().any(|t| t == "13" || t == "16"), "{texts:?}");
        // A job with files shows its folios.
        let mut setup = Setup::new("booklet-saddle-16", Overlays::NONE);
        setup.scheme = Some(Scheme::default());
        let texts = setup.draw().texts();
        assert!(texts.iter().any(|t| t == "13"), "{texts:?}");
    }

    #[test]
    fn the_pattern_labels_count_back_from_the_last_page() {
        let open = |total| Scheme {
            open_pages: Some(total),
        };
        let labels: Vec<String> = (1..=16).map(|f| open(16).label(f)).collect();
        assert_eq!(labels[..8], ["1", "2", "3", "4", "5", "6", "7", "8"]);
        assert_eq!(labels[8], "n\u{2212}7");
        assert_eq!(labels[14], "n\u{2212}1");
        assert_eq!(labels[15], "n");
        // An odd count gives the middle page to the first half.
        let odd: Vec<String> = (1..=5).map(|f| open(5).label(f)).collect();
        assert_eq!(odd, ["1", "2", "3", "n\u{2212}1", "n"]);
        assert_eq!(Scheme::default().label(13), "13");
    }

    #[test]
    fn the_pattern_draws_no_page_images_and_the_folio_at_forty_percent_of_the_slot() {
        let mut setup = Setup::new("booklet-saddle-16", Overlays::preset(Preset::Minimal));
        setup.scheme = Some(Scheme::default());
        let drawn = setup.draw();
        assert_eq!(drawn.meshes(), 0);
        // No white placeholder paper over the sheet: the pages are frames.
        assert_eq!(
            drawn.fills(tokens().paper),
            1,
            "only the paper of the sheet"
        );
        // The folio is 40 % of the slot high; the test fits the sheet into 800 × 600 px.
        let (store, view) = crate::canvas::testing::store_of("booklet-saddle-16");
        let loaded = crate::canvas::scenes::load(&store, &view).unwrap();
        let size = spork_canvas::ScreenSize::new(800.0, 600.0);
        let arrangement = spork_canvas::Arrangement::new(
            loaded.sheet.paper_rect,
            loaded.sheet.work_style,
            true,
            spork_canvas::SideMode::Front,
            size,
            24.0,
        );
        let mut viewport = Viewport::new(size);
        viewport.fit(arrangement.bounds, 24.0);
        let placement = &loaded.sheet.front.placements[0];
        let wanted = placement.trim_rect.height() * viewport.zoom * 0.4;
        let folio = placement.folio.unwrap().to_string();
        let sizes = drawn.text_sizes();
        let (_, shown) = sizes
            .iter()
            .find(|(text, _)| *text == folio)
            .unwrap_or_else(|| panic!("folio {folio}: {sizes:?}"));
        assert!(
            (f64::from(*shown) - wanted).abs() < 1.0,
            "{shown} px, wanted {wanted}"
        );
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

    /// A mark of a test, drawn in black.
    fn mark_of(geom: MarkGeom, clip: Option<Rect>) -> PlacedMark {
        PlacedMark {
            origin: spork_model::imposed::MarkOrigin::Tiling {
                layout: spork_model::LayoutId(uuid::Uuid::from_u128(1)),
            },
            layer: None,
            overprint: false,
            above_content: true,
            knockout: None,
            clip,
            geom,
            variable: false,
            crop: false,
            bounds: None,
        }
    }

    /// A colour no mark of a recording has, so the marks of a test can be told apart.
    fn test_ink() -> MarkColor {
        MarkColor::Process {
            c: 0.3,
            m: 0.0,
            y: 0.7,
            k: 0.0,
        }
    }

    /// `test_ink` on the screen.
    const TEST_INK: Color32 = Color32::from_rgb(178, 255, 76);

    fn with_marks(marks: Vec<PlacedMark>) -> crate::canvas::testing::Drawn {
        let mut setup = Setup::new("booklet-saddle-16", only(Overlay::Marks));
        setup.marks = marks;
        setup.draw()
    }

    #[test]
    fn a_barcode_is_drawn_where_its_transform_puts_the_modules() {
        // The modules are in the space of the barcode; its `ctm` brings them to the sheet.
        let ctm = Transform::scale(2.0, 3.0)
            .then(Transform::rotate_cw(30.0))
            .then(Transform::translate(150.0, 90.0));
        let modules = Rect::new(0.0, 0.0, 10.0, 6.0);
        let drawn = with_marks(vec![mark_of(
            MarkGeom::Barcode {
                modules: Path::rect(modules),
                text: Vec::new(),
                text_size: None,
                color: test_ink(),
                ctm,
            },
            None,
        )]);
        let polygons = drawn.polygons(TEST_INK);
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

    /// Whether a point lies in a triangle of one of the meshes.
    fn covered(meshes: &[Mesh], p: Pos2) -> bool {
        meshes.iter().any(|mesh| {
            mesh.indices.chunks(3).any(|t| {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| mesh.vertices[i as usize].pos);
                let side = |u: Pos2, v: Pos2| (v - u).x * (p - u).y - (v - u).y * (p - u).x;
                let (x, y, z) = (side(a, b), side(b, c), side(c, a));
                (x >= 0.0 && y >= 0.0 && z >= 0.0) || (x <= 0.0 && y <= 0.0 && z <= 0.0)
            })
        })
    }

    /// A ring as the engine draws one for the finder of a MaxiCode: the outline and, running the
    /// other way round, the hole in it.
    fn ring(outer: Rect, hole: Rect) -> Path {
        let mut segs = Path::rect(outer).0;
        let [x0, y0, x1, y1] = [hole.x0, hole.y0, hole.x1, hole.y1];
        segs.extend([
            PathSeg::MoveTo {
                to: Point::new(x0, y0),
            },
            PathSeg::LineTo {
                to: Point::new(x0, y1),
            },
            PathSeg::LineTo {
                to: Point::new(x1, y1),
            },
            PathSeg::LineTo {
                to: Point::new(x1, y0),
            },
            PathSeg::Close,
        ]);
        Path(segs)
    }

    #[test]
    fn a_contour_that_runs_the_other_way_round_is_a_hole_in_barcodes_and_filled_paths() {
        let outer = Rect::new(100.0, 100.0, 200.0, 200.0);
        let hole = Rect::new(130.0, 130.0, 170.0, 170.0);
        let ctm = Transform::translate(30.0, 20.0);
        let marks = vec![
            mark_of(
                MarkGeom::Barcode {
                    modules: ring(outer, hole),
                    text: Vec::new(),
                    text_size: None,
                    color: test_ink(),
                    ctm: Transform::IDENTITY,
                },
                None,
            ),
            // The same with a filled path, which the output fills with the same rule.
            mark_of(
                MarkGeom::Path {
                    path: ring(outer, hole).transformed(ctm),
                    stroke: None,
                    fill: true,
                    color: test_ink(),
                },
                None,
            ),
        ];
        let drawn = with_marks(marks);
        let meshes = drawn.solid_meshes(TEST_INK);
        assert_eq!(meshes.len(), 2, "{} fills", meshes.len());
        let (barcode, path) = (&meshes[..1], &meshes[1..]);
        for (meshes, shift) in [(barcode, (0.0, 0.0)), (path, (30.0, 20.0))] {
            let at = |x: f64, y: f64| drawn.screen(Point::new(x + shift.0, y + shift.1));
            assert!(covered(meshes, at(110.0, 150.0)), "the ring is filled");
            assert!(covered(meshes, at(150.0, 110.0)), "the ring is filled");
            assert!(!covered(meshes, at(150.0, 150.0)), "the hole is open");
        }
    }

    #[test]
    fn a_mark_with_a_knockout_clears_its_area_to_paper_before_it_is_painted() {
        let geom = || MarkGeom::Path {
            path: Path::rect(Rect::new(100.0, 90.0, 160.0, 140.0)),
            stroke: Some(spork_model::imposed::Stroke {
                width: 4.0,
                dash: Vec::new(),
            }),
            fill: true,
            color: test_ink(),
        };
        // The box of the mark with half the width of the line, grown by the margin.
        let cleared = Rect::new(
            100.0 - 2.0 - 5.0,
            90.0 - 2.0 - 5.0,
            160.0 + 7.0,
            140.0 + 7.0,
        );
        let clip = Rect::new(0.0, 0.0, 150.0, 200.0);
        let mut marked = mark_of(geom(), Some(clip));
        marked.knockout = Some(5.0);
        let drawn = with_marks(vec![marked]);
        let paper = tokens().paper;
        let wanted = egui::Rect::from_two_pos(
            drawn.screen(Point::new(cleared.x0, cleared.y0)),
            drawn.screen(Point::new(cleared.x1, cleared.y1)),
        );
        let near = |r: egui::Rect| {
            (r.min - wanted.min).abs().max_elem() < 0.05
                && (r.max - wanted.max).abs().max_elem() < 0.05
        };
        let at = drawn
            .shapes
            .iter()
            .position(|s| matches!(s, Shape::Rect(r) if r.fill == paper && near(r.rect)))
            .expect("the area is cleared to paper");
        // It is cut at the clip of the mark, and the mark is painted over it.
        let cut = drawn
            .clipped_rects(paper)
            .into_iter()
            .find(|(r, _)| near(*r));
        let clip_on_screen = egui::Rect::from_two_pos(
            drawn.screen(Point::new(clip.x0, clip.y0)),
            drawn.screen(Point::new(clip.x1, clip.y1)),
        );
        let (_, cut) = cut.expect("the clearing has a clip");
        assert!(
            (cut.min - clip_on_screen.min).abs().max_elem() < 0.05
                && (cut.max - clip_on_screen.max).abs().max_elem() < 0.05,
            "{cut:?} is not {clip_on_screen:?}"
        );
        let painted = drawn
            .shapes
            .iter()
            .position(|s| matches!(s, Shape::Path(p) if p.fill == TEST_INK))
            .expect("the mark is painted");
        assert!(at < painted, "the clearing comes first");

        // No margin, nothing cleared.
        let plain = with_marks(vec![mark_of(geom(), None)]);
        assert!(
            !plain
                .shapes
                .iter()
                .any(|s| matches!(s, Shape::Rect(r) if r.fill == paper && near(r.rect))),
        );
        // A faint side has no paper of its own.
        let mut setup = Setup::new("booklet-saddle-16", only(Overlay::Marks));
        let mut marked = mark_of(geom(), None);
        marked.knockout = Some(5.0);
        setup.marks = vec![marked];
        setup.faded = true;
        let faint = setup.draw();
        assert!(
            !faint
                .shapes
                .iter()
                .any(|s| matches!(s, Shape::Rect(r) if r.rect.width() < 100.0 && near(r.rect))),
        );
    }

    #[test]
    fn a_dashed_stroke_is_painted_with_the_dashes_the_output_writes_for_it() {
        // The output writes the pattern as `[on off ...] 0 d` in points of the sheet, and an
        // odd pattern runs twice, the second time with on and off exchanged.
        let line = |dash: Vec<f64>| {
            with_marks(vec![mark_of(
                MarkGeom::Path {
                    path: Path(vec![
                        PathSeg::MoveTo {
                            to: Point::new(100.0, 100.0),
                        },
                        PathSeg::LineTo {
                            to: Point::new(200.0, 100.0),
                        },
                    ]),
                    stroke: Some(spork_model::imposed::Stroke { width: 1.0, dash }),
                    fill: false,
                    color: test_ink(),
                },
                None,
            )])
        };
        // Where `at` points along the line are on the screen.
        let along = |drawn: &crate::canvas::testing::Drawn, at: f64| {
            drawn.screen(Point::new(100.0 + at, 100.0)).x
        };
        let dashes_of = |drawn: &crate::canvas::testing::Drawn, wanted: &[(f64, f64)]| {
            let strokes = drawn.strokes(TEST_INK);
            assert!(strokes.len() >= wanted.len(), "{strokes:?}");
            for (stroke, (from, to)) in strokes.iter().zip(wanted) {
                assert_eq!(stroke.len(), 2, "{stroke:?}");
                assert!(
                    (stroke[0].x - along(drawn, *from)).abs() < 0.05
                        && (stroke[1].x - along(drawn, *to)).abs() < 0.05,
                    "{stroke:?} is not the dash from {from} to {to}"
                );
            }
            strokes.len()
        };

        // Ten points on and five off along a hundred: seven dashes, the last one at the end.
        let ten_five: Vec<(f64, f64)> = (0..7)
            .map(|i| (15.0 * f64::from(i), 15.0 * f64::from(i) + 10.0))
            .collect();
        assert_eq!(dashes_of(&line(vec![10.0, 5.0]), &ten_five), 7);

        // On 6, off 2, on 4, then off 6, on 2, off 4 for the second round.
        let odd = line(vec![6.0, 2.0, 4.0]);
        dashes_of(&odd, &[(0.0, 6.0), (8.0, 12.0), (18.0, 20.0), (24.0, 30.0)]);

        // No pattern, one the output cannot use and one finer than a pixel are a solid line.
        for dash in [vec![], vec![0.0, 0.0], vec![-1.0, 2.0], vec![0.1, 0.1]] {
            let strokes = line(dash.clone()).strokes(TEST_INK);
            assert_eq!(strokes.len(), 1, "{dash:?}: {strokes:?}");
            assert_eq!(strokes[0].len(), 2, "{dash:?}");
        }
    }

    #[test]
    fn a_white_mark_is_painted_in_paper_and_clears_what_lies_below() {
        let rect = Rect::new(100.0, 90.0, 160.0, 140.0);
        let white = |above| {
            let mut marked = mark_of(
                MarkGeom::Path {
                    path: Path::rect(rect),
                    stroke: None,
                    fill: true,
                    color: MarkColor::White,
                },
                None,
            );
            marked.above_content = above;
            marked
        };
        let drawn = with_marks(vec![white(true)]);
        let polygons = drawn.polygons(tokens().paper);
        assert_eq!(polygons.len(), 1, "{polygons:?}");
        let corner = drawn.screen(Point::new(rect.x0, rect.y0));
        assert!(polygons[0].iter().any(|p| p.distance(corner) < 0.05));
        // A faint side has no paper of its own: nothing to clear.
        let mut setup = Setup::new("booklet-saddle-16", only(Overlay::Marks));
        setup.marks = vec![white(true)];
        setup.faded = true;
        assert!(
            setup
                .draw()
                .polygons(tokens().paper.gamma_multiply(0.5))
                .is_empty()
        );
        assert!(setup.draw().polygons(tokens().paper).is_empty());
    }

    #[test]
    fn a_spot_colour_is_painted_at_its_tint_the_way_the_output_prints_it() {
        // The output prints a spot colour as a separation whose alternate runs in a straight line
        // from no ink to the alternate colour, so the tint scales every channel of the alternate.
        // The steps of a colour bar (25, 50 and 75 percent) differ only in that tint.
        let spot = |alt_cmyk, tint| MarkColor::Spot {
            name: "Signal red".into(),
            alt_cmyk,
            tint,
        };
        // Whether the one mark of `colour` is painted in `wanted` on the screen.
        let painted_as = |colour: MarkColor, wanted: Color32| {
            let drawn = with_marks(vec![mark_of(
                MarkGeom::Path {
                    path: Path::rect(Rect::new(100.0, 90.0, 160.0, 140.0)),
                    stroke: None,
                    fill: true,
                    color: colour,
                },
                None,
            )]);
            let corner = drawn.screen(Point::new(100.0, 90.0));
            let polygons = drawn.polygons(wanted);
            polygons.len() == 1 && polygons[0].iter().any(|p| p.distance(corner) < 0.05)
        };
        // Magenta at half strength is half of the way to white.
        assert!(painted_as(
            spot([0.0, 1.0, 0.0, 0.0], 0.5),
            Color32::from_rgb(255, 127, 255)
        ));
        // Black at a quarter: every channel of the alternate is scaled, the black one too.
        assert!(painted_as(
            spot([0.0, 0.0, 0.0, 1.0], 0.25),
            Color32::from_rgb(191, 191, 191)
        ));
        // The full tint is the alternate colour itself.
        assert!(painted_as(
            spot([0.0, 1.0, 0.0, 0.0], 1.0),
            Color32::from_rgb(255, 0, 255)
        ));
    }

    #[test]
    fn the_text_of_a_barcode_is_written_under_its_modules_in_the_space_of_the_barcode() {
        use spork_model::imposed::TextRun;

        let ctm = Transform::scale(3.0, 3.0).then(Transform::translate(150.0, 90.0));
        let drawn = with_marks(vec![mark_of(
            MarkGeom::Barcode {
                modules: Path::rect(Rect::new(0.0, 10.0, 40.0, 30.0)),
                text: vec![TextRun {
                    text: "4012345678901".into(),
                    origin: Point::new(2.0, 2.0),
                }],
                text_size: Some(6.0),
                color: test_ink(),
                ctm,
            },
            None,
        )]);
        let texts: Vec<_> = drawn
            .text_shapes()
            .into_iter()
            .filter(|t| t.galley.job.sections[0].format.color == TEST_INK)
            .collect();
        assert_eq!(texts.len(), 1, "{:?}", drawn.texts());
        assert_eq!(texts[0].galley.text(), "4012345678901");
        // 6 points of the barcode space, three times larger on the sheet.
        let zoom = drawn.screen(Point::new(1.0, 0.0)).x - drawn.screen(Point::new(0.0, 0.0)).x;
        let font = texts[0].galley.job.sections[0].format.font_id.size;
        assert!((font - 18.0 * zoom).abs() < 0.01, "{font}");
    }

    #[test]
    fn a_mark_is_cut_at_the_clip_the_output_cuts_it_at() {
        // A mark that reaches beyond the printable area keeps its whole geometry; the output
        // cuts it at the clip of the mark, and so does the preview.
        let clip = Rect::new(120.0, 100.0, 140.0, 130.0);
        let marks = vec![
            mark_of(
                MarkGeom::Path {
                    path: Path::rect(Rect::new(100.0, 90.0, 160.0, 140.0)),
                    stroke: None,
                    fill: true,
                    color: test_ink(),
                },
                Some(clip),
            ),
            mark_of(
                MarkGeom::Barcode {
                    modules: Path::rect(Rect::new(0.0, 0.0, 60.0, 50.0)),
                    text: Vec::new(),
                    text_size: None,
                    color: test_ink(),
                    ctm: Transform::translate(100.0, 90.0),
                },
                Some(clip),
            ),
            mark_of(
                MarkGeom::Path {
                    path: Path(vec![
                        PathSeg::MoveTo {
                            to: Point::new(100.0, 90.0),
                        },
                        PathSeg::LineTo {
                            to: Point::new(160.0, 140.0),
                        },
                    ]),
                    stroke: Some(spork_model::imposed::Stroke {
                        width: 1.0,
                        dash: Vec::new(),
                    }),
                    fill: false,
                    color: test_ink(),
                },
                Some(clip),
            ),
        ];
        let drawn = with_marks(marks);
        let mut cuts = drawn.clipped_polygons(TEST_INK);
        cuts.extend(drawn.clipped_strokes(TEST_INK));
        assert_eq!(cuts.len(), 3, "{cuts:?}");
        let (a, b) = (
            drawn.screen(Point::new(clip.x0, clip.y0)),
            drawn.screen(Point::new(clip.x1, clip.y1)),
        );
        let wanted = egui::Rect::from_two_pos(a, b);
        for (points, cut) in &cuts {
            assert!(
                (cut.min - wanted.min).abs().max_elem() < 0.05
                    && (cut.max - wanted.max).abs().max_elem() < 0.05,
                "{points:?} is cut at {cut:?}, not at {wanted:?}"
            );
        }
        // A mark without a clip is only cut at the screen.
        let whole = with_marks(vec![mark_of(
            MarkGeom::Path {
                path: Path::rect(Rect::new(100.0, 90.0, 160.0, 140.0)),
                stroke: None,
                fill: true,
                color: test_ink(),
            },
            None,
        )]);
        let cuts = whole.clipped_polygons(TEST_INK);
        assert_eq!(cuts.len(), 1);
        assert!(cuts[0].1.contains_rect(wanted), "{:?}", cuts[0]);
    }

    #[test]
    fn a_text_mark_is_written_on_its_baseline_in_the_size_and_direction_of_its_transform() {
        use spork_model::imposed::TextRun;

        // Large enough to be written at the zoom of the test sheet.
        let size = 24.0;
        let text_mark = |ctm: Transform, clip: Option<Rect>| {
            mark_of(
                MarkGeom::Text {
                    runs: vec![
                        TextRun {
                            text: "Job 42 \u{2022} Brosch\u{fc}re".into(),
                            origin: Point::new(3.0, 4.0),
                        },
                        TextRun {
                            text: "second line".into(),
                            origin: Point::new(3.0, -6.0),
                        },
                    ],
                    font: "Inter".into(),
                    size,
                    color: test_ink(),
                    ctm,
                },
                clip,
            )
        };
        // Where the baseline of a text shape starts on the screen: the shape turns about its
        // top left corner, and the baseline lies below it.
        let baseline_start = |t: &TextShape| {
            let row = &t.galley.rows[0];
            let down = row.pos.y + row.row.glyphs[0].pos.y;
            let (sin, cos) = t.angle.sin_cos();
            t.pos + egui::vec2(-sin * down, cos * down)
        };
        let ink = |texts: Vec<TextShape>| {
            texts
                .into_iter()
                .filter(|t| t.galley.job.sections[0].format.color == TEST_INK)
                .collect::<Vec<_>>()
        };

        // Upright: the lines are where the runs say, in the size of the text on the screen.
        let ctm = Transform::translate(200.0, 150.0);
        let drawn = with_marks(vec![text_mark(ctm, None)]);
        let texts = ink(drawn.text_shapes());
        assert_eq!(texts.len(), 2, "{:?}", drawn.texts());
        assert_eq!(texts[0].galley.text(), "Job 42 \u{2022} Brosch\u{fc}re");
        for (text, origin) in texts
            .iter()
            .zip([Point::new(3.0, 4.0), Point::new(3.0, -6.0)])
        {
            let wanted = drawn.screen(ctm.apply(origin));
            let at = baseline_start(text);
            assert!(
                at.distance(wanted) < 0.6,
                "baseline starts at {at:?}, not at {wanted:?}"
            );
            assert!(text.angle.abs() < 1e-6, "{}", text.angle);
        }
        let font = texts[0].galley.job.sections[0].format.font_id.size;
        let zoom = drawn.screen(Point::new(1.0, 0.0)).x - drawn.screen(Point::new(0.0, 0.0)).x;
        assert!(
            (font - size as f32 * zoom).abs() < 0.01,
            "{font} is not {size} points at {zoom} pixels each"
        );

        // Turned a quarter: the text reads upwards, the baseline starts at the turned origin.
        let turned = Transform::rotate_cw(-90.0).then(Transform::translate(200.0, 150.0));
        let drawn = with_marks(vec![text_mark(turned, None)]);
        let texts = ink(drawn.text_shapes());
        assert_eq!(texts.len(), 2);
        let (start, along) = (
            drawn.screen(turned.apply(Point::new(3.0, 4.0))),
            drawn.screen(turned.apply(Point::new(4.0, 4.0))),
        );
        let direction = (along - start).normalized();
        assert!(
            (egui::vec2(texts[0].angle.cos(), texts[0].angle.sin()) - direction).length() < 1e-4,
            "{} does not run along {direction:?}",
            texts[0].angle
        );
        assert!(baseline_start(&texts[0]).distance(start) < 0.6);

        // The output cuts the text at the clip of its mark.
        let clip = Rect::new(205.0, 140.0, 215.0, 160.0);
        let drawn = with_marks(vec![text_mark(ctm, Some(clip))]);
        let texts = ink(drawn.text_shapes());
        assert_eq!(texts.len(), 2);
        let wanted = egui::Rect::from_two_pos(
            drawn.screen(Point::new(clip.x0, clip.y0)),
            drawn.screen(Point::new(clip.x1, clip.y1)),
        );
        let cuts = drawn.clipped_texts(TEST_INK);
        assert!(
            cuts.iter()
                .all(|c| (c.min - wanted.min).abs().max_elem() < 0.05
                    && (c.max - wanted.max).abs().max_elem() < 0.05),
            "{cuts:?} are not cut at {wanted:?}"
        );
    }

    #[test]
    fn a_line_of_a_text_mark_too_small_to_read_is_not_written() {
        use spork_model::imposed::TextRun;

        let drawn = with_marks(vec![mark_of(
            MarkGeom::Text {
                runs: vec![TextRun {
                    text: "tiny".into(),
                    origin: Point::new(0.0, 0.0),
                }],
                font: "Inter".into(),
                size: 2.0,
                color: test_ink(),
                ctm: Transform::translate(200.0, 150.0),
            },
            None,
        )]);
        assert!(
            drawn
                .text_shapes()
                .iter()
                .all(|t| t.galley.job.sections[0].format.color != TEST_INK)
        );
    }

    #[test]
    fn heads_point_along_the_quadrant() {
        assert_eq!(head_vector(Quadrant::R0), (0.0, 1.0));
        assert_eq!(head_vector(Quadrant::R90), (1.0, 0.0));
        assert_eq!(head_vector(Quadrant::R180), (0.0, -1.0));
        assert_eq!(head_vector(Quadrant::R270), (-1.0, 0.0));
    }
}
