// SPDX-License-Identifier: GPL-3.0-or-later

//! Helpers of the canvas tests: a slice store filled from a recording of the session.

use std::path::Path;
use std::time::Instant;

use egui::{Color32, Shape};
use spork_canvas::{Arrangement, Panel, ScreenSize, SideMode, Viewport};
use spork_geom::{DecimalStyle, Length, PageBoxes, Rect, Side, Unit};
use spork_i18n::Lang;
use spork_model::analysis::{PageMeta, SourceMeta};
use spork_model::layout::SlotKey;
use spork_session::{Recording, Request, Response, Slice, SliceData, ViewState};

use super::colours::Colours;
use super::paint::{self, Ctx, Shown, SideData};
use super::scenes::{self, Scenes};
use super::window::Overlays;
use crate::design::tokens::{self, Look};
use crate::session::{Entry, SliceStore};
use crate::texts::Texts;

/// An entry of the sheet list: sheet `index` of one layout, on the paper of the sheet it shows.
pub(crate) fn summary(index: u32) -> spork_session::SheetSummary {
    spork_session::SheetSummary {
        id: spork_model::SheetKey {
            layout: spork_model::LayoutId(uuid::Uuid::from_u128(100)),
            index,
        },
        position: index,
        part: None,
        index_in_part: index,
        copies: 1,
        run_length: 1,
        work_style: spork_model::layout::WorkStyle::default(),
        paper_rect: Rect::new(0.0, 0.0, 400.0, 300.0),
        plate_rect: None,
        back: false,
        yield_per_sheet: 1,
        variable: false,
        issues: [0; 3],
    }
}

/// A recording of `fixtures/mock-session`.
pub(crate) fn recording(name: &str) -> Recording {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures/mock-session")
        .join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path).expect("a recording");
    serde_json::from_str(&text).expect("a recording")
}

/// The slices of a recording in a store, and the view that shows its first sheet. The recordings
/// hold no `layout` slice; it is taken from the job slice, the way the session answers it.
pub(crate) fn store_of(name: &str) -> (SliceStore, ViewState) {
    store_with(name, |_| {})
}

/// Like [`store_of`], with `patch` applied to each layout before it is answered.
pub(crate) fn store_with(
    name: &str,
    patch: impl Fn(&mut spork_model::layout::Layout),
) -> (SliceStore, ViewState) {
    let mut store = SliceStore::new();
    let mut view = ViewState::default();
    let now = Instant::now();
    for exchange in recording(name).exchanges {
        match (&exchange.request, &exchange.result) {
            (Request::GetSlice { slice, .. }, Ok(Response::Slice { revision, data })) => {
                store.want(slice, now);
                store.apply(slice, Ok((*revision, data.clone())));
            }
            (Request::GetView { .. }, Ok(Response::View { view: shown })) => {
                view = shown.clone();
            }
            _ => {}
        }
    }
    let job = match store.get(&Slice::Job) {
        Some(Entry {
            data: Some(SliceData::Job { job }),
            ..
        }) => Some((**job).clone()),
        _ => None,
    };
    if let Some(job) = job {
        // An answer older than the highest revision seen is dropped, so the layouts come with it.
        let revision = store.highest_revision();
        for layout in &job.layouts {
            let mut layout = layout.clone();
            patch(&mut layout);
            let slice = Slice::Layout { id: layout.id };
            store.want(&slice, now);
            store.apply(
                &slice,
                Ok((
                    revision,
                    SliceData::Layout {
                        layout: Box::new(layout),
                    },
                )),
            );
        }
    }
    (store, view)
}

/// The booklet with the analysis of its one source: 16 pages of A5.
pub(crate) fn booklet() -> (SliceStore, ViewState) {
    let (mut store, view) = store_of("booklet-saddle-16");
    let source = match store.get(&Slice::Sources).and_then(|e| e.data.as_ref()) {
        Some(SliceData::Sources { sources }) => sources[0].id,
        _ => panic!("sources"),
    };
    let a5 = Rect::new(0.0, 0.0, 419.53, 595.28);
    let meta = SourceMeta {
        pdf_version: "1.7".into(),
        pages: (0..16)
            .map(|_| PageMeta {
                boxes: PageBoxes::media_only(a5),
                spot_colors: Vec::new(),
                objects: None,
            })
            .collect(),
        spot_colors: Vec::new(),
        spot_alternates: Vec::new(),
        image: None,
    };
    let slice = Slice::Analysis { source };
    store.want(&slice, Instant::now());
    let revision = store.highest_revision();
    store.apply(
        &slice,
        Ok((
            revision,
            SliceData::Analysis {
                source,
                meta: Box::new(meta),
                report: Box::default(),
            },
        )),
    );
    (store, view)
}

/// What a drawn side looks like in shapes.
pub(crate) struct Drawn {
    /// The shapes in the order they were added.
    pub shapes: Vec<Shape>,
    /// The rectangle each of `shapes` is cut at on the screen.
    clips: Vec<egui::Rect>,
    /// The viewport the side was drawn with.
    viewport: Viewport,
    /// Where the side lies in the world.
    panel: Panel,
}

/// How a side is drawn in a test.
pub(crate) struct Setup<'a> {
    /// The recording.
    pub name: &'a str,
    /// Overlays.
    pub overlays: Overlays,
    /// Which side.
    pub side: Side,
    /// The side is drawn faint.
    pub faded: bool,
    /// Selected slots.
    pub selection: Vec<SlotKey>,
    /// A drawing for each placement of the side, if any.
    pub drawings: Vec<Option<crate::render::service::Drawing>>,
    /// The files of all sources are missing.
    pub missing: bool,
    /// A gripper margin for the sheet, which none of the recordings has.
    pub gripper: Option<Length>,
    /// A clip path for one placement of the side, as a page that is turned freely has one.
    pub clip: Option<(usize, spork_model::imposed::Path)>,
    /// A work style for the layout, which the recordings give as they are.
    pub work_style: Option<spork_model::layout::WorkStyle>,
    /// Generated bleed for one placement of the side.
    pub generated: Option<(usize, spork_model::imposed::BleedGen)>,
    /// The area the page images show, in the coordinates of the page; the whole of a square of
    /// 100 points at the origin when not given.
    pub image: Option<Rect>,
    /// Marks added to the side.
    pub marks: Vec<spork_model::imposed::PlacedMark>,
    /// Draws the imposition pattern.
    pub scheme: Option<paint::Scheme>,
    /// Items of the side the user hid.
    pub hidden: std::collections::BTreeSet<spork_canvas::hit::ItemId>,
}

impl<'a> Setup<'a> {
    /// The front of `name` with the overlays of `overlays`.
    pub(crate) fn new(name: &'a str, overlays: Overlays) -> Self {
        Self {
            name,
            overlays,
            side: Side::Front,
            faded: false,
            selection: Vec::new(),
            drawings: Vec::new(),
            missing: false,
            gripper: None,
            clip: None,
            work_style: None,
            generated: None,
            image: None,
            marks: Vec::new(),
            scheme: None,
            hidden: std::collections::BTreeSet::new(),
        }
    }

    /// Draws the side into an egui context and returns what was added.
    pub(crate) fn draw(&self) -> Drawn {
        let (store, view) = store_with(self.name, |layout| {
            if let Some(gripper) = self.gripper {
                layout.sheet.gripper = gripper;
            }
            if let Some(work_style) = self.work_style {
                layout.sheet.work_style = work_style;
            }
        });
        let loaded = scenes::load(&store, &view).expect("the recording has a sheet");
        let mut scenes = Scenes::default();
        scenes.update(&loaded);
        let scene = scenes.scene(self.side).expect("the side exists");
        let mut surface = match self.side {
            Side::Front => &loaded.sheet.front,
            Side::Back => loaded.sheet.back.as_ref().expect("a back"),
        }
        .clone();
        if let Some((i, clip)) = &self.clip {
            surface.placements[*i].clip = clip.clone();
        }
        if let Some((i, bleed)) = &self.generated {
            surface.placements[*i].generated_bleed = Some(*bleed);
        }
        surface.marks.extend(self.marks.iter().cloned());
        let surface = &surface;
        let tokens = tokens::tokens(Look::Light, tokens::default_accent(Look::Light));
        let colours = Colours::default();
        let texts = Texts::new(Lang::De);
        let ectx = egui::Context::default();
        crate::design::fonts::install(&ectx);
        let shown: Vec<Option<Shown<'_>>> = surface
            .placements
            .iter()
            .enumerate()
            .map(|(i, _)| {
                if self.missing {
                    return Some(Shown::Missing);
                }
                let drawing = self.drawings.get(i).and_then(Option::as_ref)?;
                Some(Shown::Image {
                    drawing,
                    image: paint::PageImage {
                        rect: self
                            .image
                            .unwrap_or_else(|| Rect::new(0.0, 0.0, 100.0, 100.0)),
                        to_raw: spork_geom::Transform::IDENTITY,
                    },
                })
            })
            .collect();
        let names = |_: spork_model::SourceId| Some("Brosch\u{fc}re.pdf".to_owned());
        let mut shapes = Vec::new();
        let size = ScreenSize::new(800.0, 600.0);
        let mut viewport = Viewport::new(size);
        let arrangement = Arrangement::new(
            loaded.sheet.paper_rect,
            loaded.sheet.work_style,
            loaded.sheet.back.is_some(),
            SideMode::Front,
            size,
            24.0,
        );
        viewport.fit(arrangement.bounds, 24.0);
        let mut panel = arrangement.panels[0];
        panel.faded = self.faded;
        let panel: Panel = panel;
        let mut output = ectx.run_ui(egui::RawInput::default(), |ui| {
            let ctx = Ctx {
                painter: ui.painter(),
                viewport,
                origin: egui::Pos2::ZERO,
                tokens: &tokens,
                colours: &colours,
                overlays: self.overlays,
                unit: Unit::Mm,
                decimal: DecimalStyle::Point,
                texts: &texts,
                scheme: self.scheme,
            };
            paint::side(
                &ctx,
                &SideData {
                    sheet: loaded.sheet,
                    layout: Some(loaded.layout),
                    surface,
                    scene,
                    panel,
                    issues: loaded.issues,
                    names: &names,
                    shown: &shown,
                    hidden: &self.hidden,
                    selection: &self.selection,
                },
            );
        });
        // The textures of the fonts are not uploaded in a test.
        output.textures_delta.clear();
        let mut clips = Vec::new();
        for clipped in std::mem::take(&mut output.shapes) {
            clips.push(clipped.clip_rect);
            shapes.push(clipped.shape);
        }
        Drawn {
            shapes,
            clips,
            viewport,
            panel,
        }
    }
}

impl Drawn {
    /// Every stroke or fill colour of every shape, flattened.
    pub(crate) fn colours(&self) -> Vec<Color32> {
        let mut out = Vec::new();
        for shape in &self.shapes {
            collect(shape, &mut out);
        }
        out
    }

    /// Whether a shape of `colour` was drawn.
    pub(crate) fn has(&self, colour: Color32) -> bool {
        self.colours().contains(&colour)
    }

    fn strokes_of(shape: &Shape, colour: Color32, out: &mut Vec<Vec<egui::Pos2>>) {
        match shape {
            Shape::Vec(v) => v.iter().for_each(|s| Self::strokes_of(s, colour, out)),
            Shape::LineSegment { points, stroke } if stroke.color == colour => {
                out.push(points.to_vec());
            }
            Shape::Path(p)
                if matches!(p.stroke.color, egui::epaint::ColorMode::Solid(c) if c == colour)
                    && p.fill == Color32::TRANSPARENT =>
            {
                out.push(p.points.clone());
            }
            _ => {}
        }
    }

    /// The strokes of `colour`: the points of each line segment and each path.
    pub(crate) fn strokes(&self, colour: Color32) -> Vec<Vec<egui::Pos2>> {
        let mut out = Vec::new();
        for shape in &self.shapes {
            Self::strokes_of(shape, colour, &mut out);
        }
        out
    }

    fn polygons_of(shape: &Shape, colour: Color32, out: &mut Vec<Vec<egui::Pos2>>) {
        match shape {
            Shape::Vec(v) => v.iter().for_each(|s| Self::polygons_of(s, colour, out)),
            Shape::Path(p) if p.fill == colour && p.closed => out.push(p.points.clone()),
            _ => {}
        }
    }

    /// The polygons filled with `colour` and not stroked: the points of each.
    pub(crate) fn polygons(&self, colour: Color32) -> Vec<Vec<egui::Pos2>> {
        let mut out = Vec::new();
        for shape in &self.shapes {
            Self::polygons_of(shape, colour, &mut out);
        }
        out
    }

    /// The text shapes of the drawing, whole.
    pub(crate) fn text_shapes(&self) -> Vec<egui::epaint::TextShape> {
        let mut out = Vec::new();
        for shape in &self.shapes {
            Self::texts_of(shape, &mut out);
        }
        out
    }

    /// The solid meshes of `colour` (fills of more than one convex polygon), whole.
    pub(crate) fn solid_meshes(&self, colour: Color32) -> Vec<egui::epaint::Mesh> {
        fn walk(shape: &Shape, colour: Color32, out: &mut Vec<egui::epaint::Mesh>) {
            match shape {
                Shape::Vec(v) => v.iter().for_each(|s| walk(s, colour, out)),
                Shape::Mesh(m)
                    if m.texture_id == egui::TextureId::Managed(0)
                        && !m.is_empty()
                        && m.vertices.iter().all(|v| v.color == colour) =>
                {
                    out.push(egui::epaint::Mesh::clone(m));
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for shape in &self.shapes {
            walk(shape, colour, &mut out);
        }
        out
    }

    /// The rectangles filled with `colour`, each with the rectangle it is cut at.
    pub(crate) fn clipped_rects(&self, colour: Color32) -> Vec<(egui::Rect, egui::Rect)> {
        fn walk(
            shape: &Shape,
            colour: Color32,
            clip: egui::Rect,
            out: &mut Vec<(egui::Rect, egui::Rect)>,
        ) {
            match shape {
                Shape::Vec(v) => v.iter().for_each(|s| walk(s, colour, clip, out)),
                Shape::Rect(r) if r.fill == colour => out.push((r.rect, clip)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        for (shape, clip) in self.shapes.iter().zip(&self.clips) {
            walk(shape, colour, *clip, &mut out);
        }
        out
    }

    /// The rectangles the text written in `colour` is cut at.
    pub(crate) fn clipped_texts(&self, colour: Color32) -> Vec<egui::Rect> {
        let mut out = Vec::new();
        for (shape, clip) in self.shapes.iter().zip(&self.clips) {
            let mut found = Vec::new();
            Self::texts_of(shape, &mut found);
            out.extend(
                found
                    .into_iter()
                    .filter(|t| t.galley.job.sections[0].format.color == colour)
                    .map(|_| *clip),
            );
        }
        out
    }

    fn texts_of(shape: &Shape, out: &mut Vec<egui::epaint::TextShape>) {
        match shape {
            Shape::Vec(v) => v.iter().for_each(|s| Self::texts_of(s, out)),
            Shape::Text(t) => out.push(t.clone()),
            _ => {}
        }
    }

    /// The polygons filled with `colour`, each with the rectangle it is cut at.
    pub(crate) fn clipped_polygons(&self, colour: Color32) -> Vec<(Vec<egui::Pos2>, egui::Rect)> {
        let mut out = Vec::new();
        for (shape, clip) in self.shapes.iter().zip(&self.clips) {
            let mut found = Vec::new();
            Self::polygons_of(shape, colour, &mut found);
            out.extend(found.into_iter().map(|points| (points, *clip)));
        }
        out
    }

    /// The strokes of `colour`, each with the rectangle it is cut at.
    pub(crate) fn clipped_strokes(&self, colour: Color32) -> Vec<(Vec<egui::Pos2>, egui::Rect)> {
        let mut out = Vec::new();
        for (shape, clip) in self.shapes.iter().zip(&self.clips) {
            let mut found = Vec::new();
            Self::strokes_of(shape, colour, &mut found);
            out.extend(found.into_iter().map(|points| (points, *clip)));
        }
        out
    }

    /// How many rectangles are filled with `colour`.
    pub(crate) fn fills(&self, colour: Color32) -> usize {
        fn count(shape: &Shape, colour: Color32, n: &mut usize) {
            match shape {
                Shape::Vec(v) => v.iter().for_each(|s| count(s, colour, n)),
                Shape::Rect(r) if r.fill == colour => *n += 1,
                _ => {}
            }
        }
        let mut n = 0;
        for shape in &self.shapes {
            count(shape, colour, &mut n);
        }
        n
    }

    /// Where a point of the sheet is on the screen.
    pub(crate) fn screen(&self, p: spork_geom::Point) -> egui::Pos2 {
        let s = self.viewport.to_screen(self.panel.to_world(p));
        egui::Pos2::new(s.x as f32, s.y as f32)
    }

    /// Where a point of the screen is on the sheet.
    pub(crate) fn sheet(&self, p: egui::Pos2) -> spork_geom::Point {
        let world = self.viewport.to_world(spork_canvas::ScreenPoint::new(
            f64::from(p.x),
            f64::from(p.y),
        ));
        self.panel
            .transform
            .inverse()
            .expect("a panel can be turned back")
            .apply(world)
    }

    /// The meshes with a texture (page image pieces), as they were drawn.
    pub(crate) fn textured(&self) -> Vec<egui::epaint::Mesh> {
        fn walk(shape: &Shape, out: &mut Vec<egui::epaint::Mesh>) {
            match shape {
                Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                Shape::Mesh(m) if m.texture_id != egui::TextureId::Managed(0) => {
                    out.push(egui::epaint::Mesh::clone(m));
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for shape in &self.shapes {
            walk(shape, &mut out);
        }
        out
    }

    /// How many meshes with a texture (page image pieces) there are.
    pub(crate) fn meshes(&self) -> usize {
        let mut n = 0;
        for shape in &self.shapes {
            count_meshes(shape, &mut n);
        }
        n
    }

    /// The texts drawn with the font size of each, in order.
    pub(crate) fn text_sizes(&self) -> Vec<(String, f32)> {
        fn walk(shape: &Shape, out: &mut Vec<(String, f32)>) {
            match shape {
                Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                Shape::Text(t) => {
                    let size = t
                        .galley
                        .job
                        .sections
                        .first()
                        .map_or(0.0, |section| section.format.font_id.size);
                    out.push((t.galley.text().to_owned(), size));
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for shape in &self.shapes {
            walk(shape, &mut out);
        }
        out
    }

    /// The texts drawn, in order.
    pub(crate) fn texts(&self) -> Vec<String> {
        let mut out = Vec::new();
        for shape in &self.shapes {
            collect_texts(shape, &mut out);
        }
        out
    }
}

fn collect(shape: &Shape, out: &mut Vec<Color32>) {
    match shape {
        Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
        Shape::LineSegment { stroke, .. } => out.push(stroke.color),
        Shape::Path(p) => {
            out.push(p.fill);
            if let egui::epaint::ColorMode::Solid(c) = p.stroke.color {
                out.push(c);
            }
        }
        Shape::Rect(r) => {
            out.push(r.fill);
            out.push(r.stroke.color);
        }
        Shape::Circle(c) => {
            out.push(c.fill);
            out.push(c.stroke.color);
        }
        Shape::Mesh(m) => out.extend(m.vertices.iter().map(|v| v.color)),
        _ => {}
    }
}

fn count_meshes(shape: &Shape, n: &mut usize) {
    match shape {
        Shape::Vec(v) => v.iter().for_each(|s| count_meshes(s, n)),
        // The text of the fonts is on texture 0; the images of pages are on others.
        Shape::Mesh(m) if m.texture_id != egui::TextureId::Managed(0) => *n += 1,
        _ => {}
    }
}

fn collect_texts(shape: &Shape, out: &mut Vec<String>) {
    match shape {
        Shape::Vec(v) => v.iter().for_each(|s| collect_texts(s, out)),
        Shape::Text(t) => out.push(t.galley.text().to_owned()),
        _ => {}
    }
}
