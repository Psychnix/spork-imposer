// SPDX-License-Identifier: GPL-3.0-or-later

//! The reader view (spec `canvas.md` 2, row "Leseansicht"): the pages of every product in the
//! order they are read, as spreads. Page 1 of a part stands alone on the right (on the left for
//! a product that reads from right to left, where each spread is mirrored); after it come pages
//! 2 and 3 side by side, and so on. A click selects the page; a double click shows the sheet the
//! page is placed on (`locate_pages`). The view reads the products and the pool of pages, never
//! a sheet: what it shows does not depend on any layout.

use std::collections::HashMap;

use egui::{Align2, FontId, Pos2, Response, Stroke, Ui};
use spork_canvas::{ScreenPoint, ScreenSize, Viewport};
use spork_geom::{Point, Rect};
use spork_model::job::{LogicalPage, PageKind, ProductPart, ReadingDirection};
use spork_model::{PageId, Product, SourceId};
use spork_session::{SelectMode, SelectionItem, Slice, ViewChange};

use super::Canvas;
use super::header::Asks;
use super::pages::Pages;
use super::scenes;
use super::surface::{self, Env, MARGIN, Status};
use super::window::Zoom;
use crate::commands::invocation::Invocation;
use crate::render::level;
use crate::render::service::{Frame, Region, Status as DrawStatus, TileService, Visible};
use crate::session::SliceStore;

/// A4-ish page of the same shape as the booklets of the recordings, for jobs whose pages have no
/// size yet (a job of blank pages).
const FALLBACK: (f64, f64) = (419.53, 595.28);

/// What the reader keeps between frames.
#[derive(Debug, Default)]
pub struct State {
    /// How the list of spreads lies on the surface; made when the reader is first drawn.
    viewport: Option<Viewport>,
    /// Where the surface was drawn last, on the screen.
    pub area: Option<egui::Rect>,
    /// The slices the pages on the screen need: the sources and their analyses. The shell asks
    /// the session for them every frame.
    pub wanted: Vec<Slice>,
    /// Where each page was drawn last, on the screen, for the tests and the gestures to come.
    pages: Vec<(PageId, egui::Rect)>,
    /// The sizes of the pages that were known once (see [`known_size`]).
    sizes: HashMap<PageId, (f64, f64)>,
    /// The metrics of the list in the last frame.
    metrics: Option<Metrics>,
}

impl State {
    /// How the list lies on the surface, once it was drawn.
    #[must_use]
    pub fn viewport(&self) -> Option<&Viewport> {
        self.viewport.as_ref()
    }

    /// Takes the metrics of this frame: the list was laid out with the ones of the last frame, so
    /// a change keeps the middle of the surface where it is (see [`rescale`]).
    fn follow(&mut self, viewport: &mut Viewport, metrics: Metrics) {
        if let Some(old) = self.metrics.replace(metrics) {
            rescale(viewport, old, metrics);
        }
    }

    /// The same, to change it.
    pub fn viewport_mut(&mut self) -> Option<&mut Viewport> {
        self.viewport.as_mut()
    }

    /// Where `page` was drawn on the screen in the last frame.
    #[must_use]
    pub fn page_rect(&self, page: PageId) -> Option<egui::Rect> {
        self.pages
            .iter()
            .find_map(|(id, rect)| (*id == page).then_some(*rect))
    }
}

/// A page of a part: the logical page and its number in the part, from 1.
#[derive(Clone, Copy, Debug)]
struct Entry<'a> {
    id: PageId,
    number: usize,
    page: Option<&'a LogicalPage>,
}

/// One row of the list.
#[derive(Clone, Debug)]
enum Row<'a> {
    /// The name of a product and part.
    Heading(String),
    /// Two pages side by side; one of them may be missing at the start or the end of a part.
    Spread {
        left: Option<Entry<'a>>,
        right: Option<Entry<'a>>,
    },
}

/// The rows of the list for these products: a heading for each part, then its spreads.
fn rows<'a>(products: &'a [Product], pool: &HashMap<PageId, &'a LogicalPage>) -> Vec<Row<'a>> {
    let mut rows = Vec::new();
    for product in products {
        for part in &product.parts {
            if part.pages.is_empty() {
                continue;
            }
            let name = if product.parts.len() > 1 {
                format!("{} · {}", product.name, part.name)
            } else {
                product.name.clone()
            };
            rows.push(Row::Heading(name));
            rows.extend(spreads(part, product.reading_direction, pool));
        }
    }
    rows
}

/// The spreads of a part. Page 1 is alone on the right, the last page alone on the left when
/// the part has an even number of pages; reading from right to left mirrors every spread.
fn spreads<'a>(
    part: &'a ProductPart,
    direction: ReadingDirection,
    pool: &HashMap<PageId, &'a LogicalPage>,
) -> Vec<Row<'a>> {
    let entries: Vec<Entry<'a>> = part
        .pages
        .iter()
        .enumerate()
        .map(|(i, id)| Entry {
            id: *id,
            number: i + 1,
            page: pool.get(id).copied(),
        })
        .collect();
    let mut out = Vec::new();
    let mut at = 0;
    // The first page stands alone, on the side where the reading starts.
    let mut pair = |first: Option<Entry<'a>>, second: Option<Entry<'a>>| {
        let (left, right) = match direction {
            ReadingDirection::Ltr => (first, second),
            ReadingDirection::Rtl => (second, first),
        };
        out.push(Row::Spread { left, right });
    };
    // In reading order a spread is (earlier page, later page); the lone first page is the later
    // one of its spread, so its partner is the empty page before it.
    pair(None, entries.first().copied());
    at += 1;
    while at < entries.len() {
        pair(entries.get(at).copied(), entries.get(at + 1).copied());
        at += 2;
    }
    out
}

/// The size of the page a kind stands for, when it is known.
fn size_of(pages: &Pages<'_>, page: &LogicalPage) -> Option<(f64, f64)> {
    match &page.kind {
        PageKind::Content { source, page_index } => {
            let part = pages.part(
                spork_model::imposed::SourcePage {
                    source: *source,
                    page_index: *page_index,
                },
                &page.adjust,
            )?;
            Some(part.size)
        }
        PageKind::Placeholder { size } => Some((size.w.to_pt(), size.h.to_pt())),
        PageKind::Blank => None,
    }
}

/// The size of a page, as [`size_of`] says it while its analysis is in the store; a size once
/// known is kept in `kept` and still told when the analysis is gone (the store drops what no
/// window asks for after a while), so the place of a page does not change with it.
fn known_size(
    pages: &Pages<'_>,
    kept: &mut HashMap<PageId, (f64, f64)>,
    page: &LogicalPage,
) -> Option<(f64, f64)> {
    match size_of(pages, page) {
        Some(size) => {
            // A placeholder always has its size, and a blank page has none to keep.
            if matches!(page.kind, PageKind::Content { .. }) && kept.get(&page.id) != Some(&size) {
                kept.insert(page.id, size);
            }
            Some(size)
        }
        None => kept.get(&page.id).copied(),
    }
}

/// The page of the pool, by id.
fn pool_of(store: &SliceStore) -> HashMap<PageId, &LogicalPage> {
    scenes::pool_pages(store)
}

/// The metrics of the list in the world: every page the size of the largest one, row heights and
/// the gap between rows.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Metrics {
    width: f64,
    height: f64,
}

impl Metrics {
    fn gap(self) -> f64 {
        0.1 * self.height
    }

    fn heading(self) -> f64 {
        0.12 * self.height
    }

    fn row(self, row: &Row<'_>) -> f64 {
        match row {
            Row::Heading(_) => self.heading(),
            Row::Spread { .. } => self.height,
        }
    }

    /// The height of the whole list.
    fn total(self, rows: &[Row<'_>]) -> f64 {
        let n = rows.len().max(1) as f64;
        rows.iter().map(|row| self.row(row)).sum::<f64>() + (n - 1.0) * self.gap()
    }
}

/// A page of the list in the world: its place, and the rectangle the page itself fills in it.
#[derive(Clone, Copy, Debug)]
struct Laid<'a> {
    entry: Entry<'a>,
    /// The place of the page, as large as the largest page.
    rect: Rect,
    /// The page: the place for a page of the shape of the largest one, else the page in its own
    /// shape in the middle of the place (set by [`fit_pages`]).
    shown: Rect,
}

/// The largest rectangle of the shape of a page of `size` points in the middle of `place`: the
/// place itself for a page of unknown size. Every page has the place of the largest one, so
/// another shape would be stretched to it.
fn fit_in(place: Rect, size: Option<(f64, f64)>) -> Rect {
    let Some((w, h)) = size.filter(|&(w, h)| w > 0.0 && h > 0.0) else {
        return place;
    };
    let scale = (place.width() / w).min(place.height() / h);
    let (width, height) = (w * scale, h * scale);
    let middle = place.center();
    Rect::new(
        middle.x - width / 2.0,
        middle.y - height / 2.0,
        middle.x + width / 2.0,
        middle.y + height / 2.0,
    )
}

/// Gives every page of `laid` the rectangle of its own shape in its place; `size` tells the size
/// of a page in points.
fn fit_pages(laid: &mut [Laid<'_>], mut size: impl FnMut(&LogicalPage) -> Option<(f64, f64)>) {
    for page in laid {
        page.shown = fit_in(page.rect, page.entry.page.and_then(&mut size));
    }
}

/// What is on the screen: the pages with their rectangles and the headings with the top of their
/// row. Rows outside `visible` are skipped, but their height counts.
fn lay_out<'a>(
    rows: &[Row<'a>],
    metrics: Metrics,
    visible: Rect,
) -> (Vec<Laid<'a>>, Vec<(String, f64)>) {
    let (mut laid, mut headings) = (Vec::new(), Vec::new());
    let mut top = 0.0;
    for row in rows {
        let height = metrics.row(row);
        let (y1, y0) = (-top, -top - height);
        if y1 >= visible.y0 && y0 <= visible.y1 {
            match row {
                Row::Heading(text) => headings.push((text.clone(), y1)),
                Row::Spread { left, right } => {
                    for (entry, x0) in [(left, -metrics.width), (right, 0.0)] {
                        if let Some(entry) = entry {
                            let rect = Rect::new(x0, y0, x0 + metrics.width, y1);
                            laid.push(Laid {
                                entry: *entry,
                                rect,
                                shown: rect,
                            });
                        }
                    }
                }
            }
        }
        top += height + metrics.gap();
    }
    (laid, headings)
}

/// A rectangle of the world on the surface.
fn on_screen(viewport: &Viewport, origin: Pos2, r: Rect) -> egui::Rect {
    let (a, b) = viewport.rect_to_screen(r);
    egui::Rect::from_two_pos(
        Pos2::new(origin.x + a.x as f32, origin.y + a.y as f32),
        Pos2::new(origin.x + b.x as f32, origin.y + b.y as f32),
    )
}

/// The viewport the reader starts with: the first spread whole, under its heading, at the top of
/// the list.
fn fresh(size: ScreenSize, metrics: Metrics) -> Viewport {
    let mut viewport = Viewport::new(size);
    let across = (size.w - 2.0 * MARGIN).max(1.0) / (2.0 * metrics.width);
    let down =
        (size.h - 2.0 * MARGIN).max(1.0) / (metrics.height + metrics.heading() + metrics.gap());
    viewport.zoom_at(across.min(down), ScreenPoint::new(0.0, 0.0));
    viewport
}

/// Puts the list back where it belongs: centred when it is narrower than the surface, and not
/// pushed past its first or its last row.
fn settle(viewport: &mut Viewport, metrics: Metrics, total: f64) {
    let half = metrics.width * viewport.zoom;
    let (left, right) = (MARGIN + half, viewport.size.w - MARGIN - half);
    viewport.pan.x = if left <= right {
        viewport.size.w / 2.0
    } else {
        viewport.pan.x.clamp(right, left)
    };
    let top = MARGIN;
    let bottom = viewport.size.h - MARGIN - total * viewport.zoom;
    viewport.pan.y = if bottom >= top {
        top
    } else {
        viewport.pan.y.clamp(bottom, top)
    };
}

/// Keeps what is at the middle of the surface where it is when the pages change size: the list
/// is the old one stretched (every height is a multiple of the height of a page), so the point
/// of the old list at the middle is the same point of the new one, in the new units.
fn rescale(viewport: &mut Viewport, old: Metrics, new: Metrics) {
    if old == new || old.width <= 0.0 || old.height <= 0.0 {
        return;
    }
    let centre = viewport.size.center();
    let world = viewport.to_world(centre);
    let moved = Point::new(
        world.x * new.width / old.width,
        world.y * new.height / old.height,
    );
    let at = viewport.to_screen(moved);
    viewport.pan_by(centre.x - at.x, centre.y - at.y);
}

/// What the zoom commands do in the reader: the steps as in the sheet, and "fit" goes back to
/// the first spread whole.
fn zoom(viewport: &mut Viewport, command: Zoom, metrics: Metrics) {
    let centre = viewport.size.center();
    match command {
        Zoom::In => viewport.step_in(centre),
        Zoom::Out => viewport.step_out(centre),
        Zoom::Actual => viewport.actual_size(),
        Zoom::Fit | Zoom::Selection | Zoom::Mark(_) => *viewport = fresh(viewport.size, metrics),
    }
}

/// The sources of the content pages among `laid`.
fn sources_of(laid: &[Laid<'_>]) -> Vec<SourceId> {
    let mut sources = Vec::new();
    for page in laid {
        if let Some(LogicalPage {
            kind: PageKind::Content { source, .. },
            ..
        }) = page.entry.page
            && !sources.contains(source)
        {
            sources.push(*source);
        }
    }
    sources
}

/// Draws the reader into `full` and tells the shell what a click asks for.
pub fn show(
    ui: &mut Ui,
    full: egui::Rect,
    response: &Response,
    env: &Env<'_>,
    canvas: &mut Canvas,
    asks: &mut Asks,
) -> Status {
    let mut status = Status::default();
    canvas.reader.wanted.clear();
    canvas.reader.pages.clear();
    canvas.reader.area = Some(full);
    let pool = pool_of(env.store);
    let rows = rows(env.products(), &pool);
    if rows.iter().all(|row| matches!(row, Row::Heading(_))) {
        surface::centred(ui, full, &env.texts.get("canvas-no-pages"), env.tokens);
        return status;
    }

    // The slice of the pool tells the kinds; the sizes of the pages come from the analyses of
    // their sources, which the frame before asked for.
    let sources: Vec<SourceId> = pool
        .values()
        .filter_map(|page| match page.kind {
            PageKind::Content { source, .. } => Some(source),
            _ => None,
        })
        .collect();
    let analyses = |ids: &[SourceId]| -> Vec<Slice> {
        std::iter::once(Slice::Sources)
            .chain(ids.iter().map(|source| Slice::Analysis { source: *source }))
            .collect()
    };
    let mut known: Vec<SourceId> = Vec::new();
    for source in sources {
        if !known.contains(&source) {
            known.push(source);
        }
    }
    let mut pages = Pages::of(env.store, &analyses(&known));
    let (w, h) = pool
        .values()
        .filter_map(|page| known_size(&pages, &mut canvas.reader.sizes, page))
        .fold((0.0_f64, 0.0_f64), |(w, h), (pw, ph)| {
            (w.max(pw), h.max(ph))
        });
    let metrics = if w > 0.0 && h > 0.0 {
        Metrics {
            width: w,
            height: h,
        }
    } else {
        Metrics {
            width: FALLBACK.0,
            height: FALLBACK.1,
        }
    };

    let size = ScreenSize::new(f64::from(full.width()), f64::from(full.height()));
    let mut viewport = canvas
        .reader
        .viewport
        .take()
        .unwrap_or_else(|| fresh(size, metrics));
    viewport.size = size;
    // Pages of another size (an analysis came) stretch the list: what is at the middle stays.
    canvas.reader.follow(&mut viewport, metrics);
    if let Some(command) = canvas.pending_zoom.take() {
        zoom(&mut viewport, command, metrics);
    }
    surface::navigate(ui, response, &mut viewport, full.min);
    let total = metrics.total(&rows);
    settle(&mut viewport, metrics, total);

    let (mut laid, headings) = lay_out(&rows, metrics, viewport.visible());
    fit_pages(&mut laid, |page| {
        known_size(&pages, &mut canvas.reader.sizes, page)
    });
    // The sources the pages on the screen need are asked for with their analyses.
    let visible_sources = sources_of(&laid);
    canvas.reader.wanted = analyses(&visible_sources);

    let screen_of = |page: &Laid<'_>| on_screen(&viewport, full.min, page.shown);
    let hovered = response
        .hover_pos()
        .filter(|p| full.contains(*p))
        .and_then(|p| laid.iter().find(|page| screen_of(page).contains(p)));
    if hovered.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if let Some(page) = response
        .interact_pointer_pos()
        .and_then(|p| laid.iter().find(|page| screen_of(page).contains(p)))
    {
        let id = page.entry.id;
        if response.clicked() {
            let mode = ui.input(|i| {
                if i.modifiers.command {
                    SelectMode::Toggle
                } else if i.modifiers.shift {
                    SelectMode::Add
                } else {
                    SelectMode::Replace
                }
            });
            asks.requests.push(spork_session::Request::UpdateView {
                doc: env.doc,
                change: ViewChange::Select {
                    items: vec![SelectionItem::Page { id }],
                    mode,
                },
            });
        }
        // A click that follows a double click quickly counts as a triple click: still a double one.
        if response.double_clicked() || response.triple_clicked() {
            asks.locate.push((env.doc, id));
            asks.calls.push(Invocation::new("view.mode.sheet"));
        }
    }

    // The page images: each page of the screen with the size it has there.
    let ppp = ui.ctx().pixels_per_point();
    let (frame, asked) = ask_for_pages(&laid, &mut pages, &viewport, full, ppp);
    let drawings = surface::tiles(&mut canvas.tiles, ui.ctx(), env.render, env.settings)
        .map(|service: &mut TileService| {
            let drawings = service.frame(&frame);
            status.images_unavailable = service.unavailable().is_some();
            drawings
        })
        .unwrap_or_default();
    status.images_unavailable |= env.render.backend.is_none();

    let painter = ui.painter_at(full);
    let t = env.tokens;
    let selected: Vec<PageId> = env
        .view
        .selection
        .iter()
        .filter_map(|item| match item {
            SelectionItem::Page { id } => Some(*id),
            _ => None,
        })
        .collect();
    for (text, top) in &headings {
        let at = viewport.to_screen(Point::new(-metrics.width, *top));
        painter.text(
            Pos2::new(full.min.x + at.x as f32, full.min.y + at.y as f32 + 4.0),
            Align2::LEFT_TOP,
            text,
            FontId::proportional(13.0),
            t.text_primary,
        );
    }
    for page in &laid {
        let screen = screen_of(page);
        let ask = asked.iter().find(|a| a.id == page.entry.id);
        let drawing = ask.and_then(|a| drawings.get(a.at));
        let part = ask.map_or(Region::WHOLE, |a| a.part);
        paint_page(&painter, env, page, screen, drawing, part);
        if selected.contains(&page.entry.id) {
            painter.rect_stroke(
                screen.expand(2.0),
                0.0,
                Stroke::new(2.0, t.canvas_selection),
                egui::StrokeKind::Outside,
            );
        } else if hovered.is_some_and(|h| h.entry.id == page.entry.id) {
            painter.rect_stroke(
                screen.expand(1.0),
                0.0,
                Stroke::new(1.0, t.text_secondary),
                egui::StrokeKind::Outside,
            );
        }
        canvas.reader.pages.push((page.entry.id, screen));
    }

    status.zoom = Some((viewport.percent() / 100.0) as f32);
    if canvas.tiles.as_ref().is_some_and(TileService::busy) {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(50));
    }
    canvas.reader.viewport = Some(viewport);
    status
}

/// What the pages on the screen ask of the tile service, and for each page its entry of the
/// frame and the part of its image it shows.
fn ask_for_pages(
    laid: &[Laid<'_>],
    pages: &mut Pages<'_>,
    viewport: &Viewport,
    full: egui::Rect,
    ppp: f32,
) -> (Frame, Vec<Asked>) {
    let mut frame = Frame::default();
    let mut asked = Vec::new();
    let centre = viewport.size.center();
    for page in laid {
        let Some(LogicalPage {
            kind: PageKind::Content { source, page_index },
            adjust,
            ..
        }) = page.entry.page
        else {
            continue;
        };
        let source_page = spork_model::imposed::SourcePage {
            source: *source,
            page_index: *page_index,
        };
        let Some(info) = pages.info(source_page) else {
            continue;
        };
        let part = pages
            .part(source_page, adjust)
            .map_or(Region::WHOLE, |part| part.of);
        let screen = on_screen(viewport, full.min, page.shown);
        let Some((region, edge)) = visible_part(screen, full, part, ppp) else {
            continue;
        };
        let middle = viewport.to_screen(page.rect.center());
        frame.visible.push(Visible {
            page: info,
            needed_edge: edge.max(level::edge(0).into()),
            region,
            distance: middle.distance(centre),
        });
        asked.push(Asked {
            id: page.entry.id,
            at: frame.visible.len() - 1,
            part,
        });
    }
    (frame, asked)
}

/// A page of the screen that was asked for.
#[derive(Clone, Copy, Debug)]
struct Asked {
    /// The entry of the page.
    id: PageId,
    /// Its place in the frame.
    at: usize,
    /// The part of its image the page shows, in fractions of the image.
    part: Region,
}

/// What a page asks for: the part of its image that lies on the surface, in fractions of the
/// whole image, and the longest edge the whole image has at this size, in pixels. `screen` is
/// where `part` of the image is drawn. `None` when no part of the page is on the surface.
fn visible_part(
    screen: egui::Rect,
    surface: egui::Rect,
    part: Region,
    ppp: f32,
) -> Option<(Region, f64)> {
    let seen = screen.intersect(surface);
    let (w, h) = (screen.width(), screen.height());
    if seen.width() <= 0.0 || seen.height() <= 0.0 || w <= 0.0 || h <= 0.0 {
        return None;
    }
    let (across, down) = (part.x1 - part.x0, part.y1 - part.y0);
    let at = |p: Pos2| {
        (
            part.x0 + f64::from((p.x - screen.min.x) / w) * across,
            part.y0 + f64::from((p.y - screen.min.y) / h) * down,
        )
    };
    let (x0, y0) = at(seen.min);
    let (x1, y1) = at(seen.max);
    let whole = (f64::from(w) / across).max(f64::from(h) / down);
    Some((Region { x0, y0, x1, y1 }, whole * f64::from(ppp)))
}

/// One page: its image where there is one, else paper with the number, and the number at the
/// foot of the page.
fn paint_page(
    painter: &egui::Painter,
    env: &Env<'_>,
    page: &Laid<'_>,
    screen: egui::Rect,
    drawing: Option<&crate::render::service::Drawing>,
    part: Region,
) {
    let t = env.tokens;
    let label = page
        .entry
        .page
        .and_then(|p| p.label.clone())
        .unwrap_or_else(|| page.entry.number.to_string());
    if let Some(drawing) = drawing
        && !drawing.pieces.is_empty()
    {
        surface::pieces_of_part(painter, screen, part, drawing);
    } else {
        painter.rect_filled(screen, 0.0, t.paper);
        let note = match (drawing.map(|d| &d.status), page.entry.page) {
            (
                Some(DrawStatus::Failed(_)),
                Some(LogicalPage {
                    kind: PageKind::Content { .. },
                    ..
                }),
            ) => Some(env.texts.get("canvas-render-failed-short")),
            _ => None,
        };
        let blank = matches!(
            page.entry.page,
            Some(LogicalPage {
                kind: PageKind::Blank,
                ..
            })
        );
        if let Some(note) = note {
            painter.with_clip_rect(screen).text(
                screen.center(),
                Align2::CENTER_CENTER,
                note,
                FontId::proportional(11.0),
                t.danger,
            );
        } else if !blank && screen.width().min(screen.height()) >= 16.0 {
            let size = (screen.width().min(screen.height()) * 0.28).clamp(10.0, 64.0);
            painter.text(
                screen.center(),
                Align2::CENTER_CENTER,
                &label,
                FontId::proportional(size),
                t.text_secondary,
            );
        }
    }
    painter.rect_stroke(
        screen,
        0.0,
        Stroke::new(1.0, t.border_strong),
        egui::StrokeKind::Middle,
    );
    if screen.width() >= 48.0 {
        let galley = painter.layout_no_wrap(label, FontId::proportional(11.0), t.text_primary);
        let size = galley.size() + egui::vec2(8.0, 4.0);
        let rect = egui::Rect::from_min_size(
            Pos2::new(
                screen.center().x - size.x / 2.0,
                screen.max.y - size.y - 3.0,
            ),
            size,
        );
        painter.rect_filled(rect, 3.0, t.surface_1);
        painter.galley(rect.min + egui::vec2(4.0, 2.0), galley, t.text_primary);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::testing::store_of;
    use spork_session::SliceData;

    /// The products of the booklet recording.
    fn booklet() -> (SliceStore, Vec<Product>) {
        let (store, _) = store_of("booklet-saddle-16");
        let Some(SliceData::Products { products }) =
            store.get(&Slice::Products).and_then(|e| e.data.clone())
        else {
            panic!("products")
        };
        (store, products)
    }

    /// The numbers of the pages on each side of the spreads, 0 for none.
    fn numbers(rows: &[Row<'_>]) -> Vec<(usize, usize)> {
        rows.iter()
            .filter_map(|row| match row {
                Row::Spread { left, right } => {
                    Some((left.map_or(0, |e| e.number), right.map_or(0, |e| e.number)))
                }
                Row::Heading(_) => None,
            })
            .collect()
    }

    #[test]
    fn the_first_page_stands_alone_on_the_right_and_the_others_in_pairs() {
        let (store, products) = booklet();
        let pool = pool_of(&store);
        let rows = rows(&products, &pool);
        assert!(matches!(rows[0], Row::Heading(_)));
        let spreads = numbers(&rows);
        // 16 pages: 1 | 2 3 | 4 5 | … | 14 15 | 16
        assert_eq!(spreads.len(), 9, "{spreads:?}");
        assert_eq!(spreads[0], (0, 1));
        assert_eq!(spreads[1], (2, 3));
        assert_eq!(spreads[7], (14, 15));
        assert_eq!(spreads[8], (16, 0));
    }

    #[test]
    fn a_page_fills_its_place_in_its_own_shape() {
        let place = Rect::new(0.0, 0.0, 600.0, 600.0);
        // A wide page has the whole width and half the height, in the middle of its place.
        assert_eq!(
            fit_in(place, Some((600.0, 300.0))),
            Rect::new(0.0, 150.0, 600.0, 450.0)
        );
        // A tall one the whole height and half the width.
        assert_eq!(
            fit_in(place, Some((300.0, 600.0))),
            Rect::new(150.0, 0.0, 450.0, 600.0)
        );
        // A page of the shape of its place, whatever its size, fills it.
        assert_eq!(fit_in(place, Some((60.0, 60.0))), place);
        // Without a size, or with an empty one, the place is all there is.
        assert_eq!(fit_in(place, None), place);
        assert_eq!(fit_in(place, Some((0.0, 10.0))), place);
    }

    /// The pages of the first spreads of the booklet on a surface of 800 × 600 at `zoom` times
    /// the view that shows the first spread whole, centred on the surface, with `patch` applied
    /// to the page of the pool first: what each page asks of the tile service, by number.
    fn asked_by_number(
        patch: impl Fn(usize, &mut LogicalPage),
        zoom: f64,
    ) -> Vec<(usize, Region, f64, Rect)> {
        // The booklet with the analysis of its source: the sizes of its pages are known.
        let (store, _) = crate::canvas::testing::booklet();
        let Some(SliceData::Products { products }) =
            store.get(&Slice::Products).and_then(|e| e.data.clone())
        else {
            panic!("products")
        };
        let mut owned: Vec<LogicalPage> = pool_of(&store).values().map(|p| (*p).clone()).collect();
        for (i, id) in products[0].parts[0].pages.iter().enumerate() {
            if let Some(page) = owned.iter_mut().find(|p| p.id == *id) {
                patch(i + 1, page);
            }
        }
        let pool: HashMap<PageId, &LogicalPage> = owned.iter().map(|p| (p.id, p)).collect();
        let rows = rows(&products, &pool);
        let sources = [
            Slice::Sources,
            Slice::Analysis {
                source: source_of(&owned),
            },
        ];
        let mut pages = Pages::of(&store, &sources);
        let metrics = Metrics {
            width: 419.53,
            height: 595.28,
        };
        let full = egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
        let size = ScreenSize::new(800.0, 600.0);
        let mut viewport = fresh(size, metrics);
        settle(&mut viewport, metrics, metrics.total(&rows));
        if zoom > 1.0 {
            // Zoomed in on the middle of page 1.
            let (all, _) = lay_out(&rows, metrics, Rect::new(-1000.0, -1.0e9, 1000.0, 1.0e9));
            let target = all
                .iter()
                .find(|p| p.entry.number == 1)
                .unwrap()
                .rect
                .center();
            viewport.zoom_at(viewport.zoom * zoom, size.center());
            let at = viewport.to_screen(target);
            viewport.pan_by(size.w / 2.0 - at.x, size.h / 2.0 - at.y);
        }
        let (mut laid, _) = lay_out(&rows, metrics, viewport.visible());
        fit_pages(&mut laid, |page| size_of(&pages, page));
        let (frame, asked) = ask_for_pages(&laid, &mut pages, &viewport, full, 1.0);
        asked
            .iter()
            .map(|ask| {
                let page = laid.iter().find(|p| p.entry.id == ask.id).unwrap();
                (
                    page.entry.number,
                    frame.visible[ask.at].region,
                    frame.visible[ask.at].needed_edge,
                    page.shown,
                )
            })
            .collect()
    }

    fn source_of(pages: &[LogicalPage]) -> SourceId {
        pages
            .iter()
            .find_map(|p| match p.kind {
                PageKind::Content { source, .. } => Some(source),
                _ => None,
            })
            .expect("a page of a source")
    }

    #[test]
    fn a_page_that_is_zoomed_into_asks_for_the_visible_part_only() {
        // The whole spread is on the surface: every page is asked for whole.
        for (number, region, _, _) in asked_by_number(|_, _| {}, 1.0) {
            assert_eq!(region, Region::WHOLE, "page {number}");
        }
        // Zoomed in, the pages reach beyond the surface: each asks for the part on it.
        let asked = asked_by_number(|_, _| {}, 6.0);
        assert!(!asked.is_empty());
        for (number, region, _, _) in &asked {
            assert_ne!(*region, Region::WHOLE, "page {number}");
            assert!(
                (0.0..=1.0).contains(&region.x0)
                    && (0.0..=1.0).contains(&region.x1)
                    && (0.0..=1.0).contains(&region.y0)
                    && (0.0..=1.0).contains(&region.y1)
                    && region.x0 < region.x1
                    && region.y0 < region.y1,
                "page {number}: {region:?}"
            );
        }
        // The edge is the one of the whole page at this zoom, as the part is cut from it.
        let before = asked_by_number(|_, _| {}, 1.0);
        let (first, after) = (before[0].2, asked[0].2);
        assert!((after / first - 6.0).abs() < 0.01, "{first} -> {after}");
    }

    #[test]
    fn half_of_a_split_spread_shows_its_half_of_the_image() {
        use spork_model::job::SpreadHalf;

        // Page 1 is the left half of its source page.
        let left = asked_by_number(
            |number, page| {
                if number == 1 {
                    page.adjust.spread_half = Some(SpreadHalf::Left);
                }
            },
            1.0,
        );
        let (_, region, _, shown) = left.iter().find(|a| a.0 == 1).copied().unwrap();
        assert_eq!(
            region,
            Region {
                x0: 0.0,
                y0: 0.0,
                x1: 0.5,
                y1: 1.0
            }
        );
        // The half is as wide as half an A5 page is, in the shape of that.
        let shape = shown.width() / shown.height();
        assert!(
            (shape - 0.5 * 419.53 / 595.28).abs() < 1e-3,
            "{shape:.3}: {shown:?}"
        );

        let right = asked_by_number(
            |number, page| {
                if number == 1 {
                    page.adjust.spread_half = Some(SpreadHalf::Right);
                }
            },
            1.0,
        );
        let (_, region, _, _) = right.iter().find(|a| a.0 == 1).copied().unwrap();
        assert_eq!(
            region,
            Region {
                x0: 0.5,
                y0: 0.0,
                x1: 1.0,
                y1: 1.0
            }
        );
    }

    #[test]
    fn the_middle_of_the_list_stays_on_its_spread_when_the_pages_change_size() {
        let (store, products) = booklet();
        let pool = pool_of(&store);
        let rows = rows(&products, &pool);
        let everything = Rect::new(-1000.0, -1.0e9, 1000.0, 1.0e9);
        // The pages under the middle of the surface, and how far down the list that is in pages.
        let middle = |viewport: &Viewport, metrics: Metrics| {
            let world = viewport.to_world(viewport.size.center());
            let (all, _) = lay_out(&rows, metrics, everything);
            let mut numbers: Vec<usize> = all
                .iter()
                .filter(|p| p.rect.y0 <= world.y && world.y <= p.rect.y1)
                .map(|p| p.entry.number)
                .collect();
            numbers.sort_unstable();
            (numbers, world.y / metrics.height)
        };

        let old = Metrics {
            width: 100.0,
            height: 200.0,
        };
        let size = ScreenSize::new(800.0, 600.0);
        let mut viewport = fresh(size, old);
        // Read down to the spread of pages 8 and 9.
        let (all, _) = lay_out(&rows, old, everything);
        let target = all
            .iter()
            .find(|p| p.entry.number == 8)
            .unwrap()
            .rect
            .center();
        let at = viewport.to_screen(target);
        viewport.pan_by(size.w / 2.0 - at.x, size.h / 2.0 - at.y);
        settle(&mut viewport, old, old.total(&rows));
        let (before, depth) = middle(&viewport, old);
        assert_eq!(before, [8, 9]);

        // Another source with larger pages is analysed, then pages that are smaller than the
        // first ones are, then the analysis of the larger ones is gone from the store again.
        let mut current = old;
        for next in [
            Metrics {
                width: 150.0,
                height: 400.0,
            },
            Metrics {
                width: 60.0,
                height: 80.0,
            },
            old,
        ] {
            rescale(&mut viewport, current, next);
            settle(&mut viewport, next, next.total(&rows));
            let (after, now) = middle(&viewport, next);
            assert_eq!(after, before, "{next:?}");
            assert!((now - depth).abs() < 1e-6, "{next:?}: {depth} -> {now}");
            current = next;
        }
    }

    #[test]
    fn the_state_keeps_the_middle_from_one_frame_to_the_next() {
        let (store, products) = booklet();
        let pool = pool_of(&store);
        let rows = rows(&products, &pool);
        let old = Metrics {
            width: 100.0,
            height: 200.0,
        };
        let size = ScreenSize::new(800.0, 600.0);
        let mut viewport = fresh(size, old);
        viewport.pan_by(0.0, -700.0);
        settle(&mut viewport, old, old.total(&rows));
        let mut state = State::default();
        // The first frame has nothing to compare with.
        state.follow(&mut viewport, old);
        let before = viewport.to_world(size.center()).y / old.height;
        // The next one has pages twice as tall.
        let new = Metrics {
            width: 100.0,
            height: 400.0,
        };
        state.follow(&mut viewport, new);
        settle(&mut viewport, new, new.total(&rows));
        let after = viewport.to_world(size.center()).y / new.height;
        assert!((after - before).abs() < 1e-9, "{before} -> {after}");
        // The same metrics change nothing.
        let pan = viewport.pan;
        state.follow(&mut viewport, new);
        assert_eq!(viewport.pan, pan);
    }

    #[test]
    fn a_size_that_was_known_is_still_told_when_the_analysis_is_gone() {
        let (analysed, _) = crate::canvas::testing::booklet();
        let (bare, products) = booklet();
        let pool = pool_of(&bare);
        let page = pool[&products[0].parts[0].pages[0]];
        let source = source_of(std::slice::from_ref(page));
        let mut kept = HashMap::new();

        // Without an analysis and without the memory of one, the size is not known.
        let without = Pages::of(&bare, &[Slice::Sources, Slice::Analysis { source }]);
        assert_eq!(known_size(&without, &mut kept, page), None);

        // The analysis comes: the size is told and remembered.
        let with = Pages::of(&analysed, &[Slice::Sources, Slice::Analysis { source }]);
        let size = known_size(&with, &mut kept, page).expect("the size of A5");
        assert!((size.0 - 419.53).abs() < 1e-6 && (size.1 - 595.28).abs() < 1e-6);

        // The store drops the analysis: the size stays.
        assert_eq!(known_size(&without, &mut kept, page), Some(size));
    }

    #[test]
    fn reading_from_right_to_left_mirrors_every_spread() {
        let (store, mut products) = booklet();
        for product in &mut products {
            product.reading_direction = ReadingDirection::Rtl;
        }
        let pool = pool_of(&store);
        let spreads = numbers(&rows(&products, &pool));
        assert_eq!(spreads[0], (1, 0));
        assert_eq!(spreads[1], (3, 2));
        assert_eq!(spreads[8], (0, 16));
    }

    #[test]
    fn the_pool_gives_each_entry_its_page() {
        let (store, products) = booklet();
        let pool = pool_of(&store);
        let rows = rows(&products, &pool);
        let Row::Spread { right, .. } = &rows[1] else {
            panic!("a spread");
        };
        let entry = right.expect("page 1");
        assert!(matches!(
            entry.page.map(|p| &p.kind),
            Some(PageKind::Content { .. })
        ));
    }

    #[test]
    fn rows_outside_the_view_are_left_out_but_their_height_counts() {
        let (store, products) = booklet();
        let pool = pool_of(&store);
        let rows = rows(&products, &pool);
        let metrics = Metrics {
            width: 100.0,
            height: 200.0,
        };
        let everything = Rect::new(-1000.0, -1.0e9, 1000.0, 1.0e9);
        let (all, headings) = lay_out(&rows, metrics, everything);
        assert_eq!(all.len(), 16);
        assert_eq!(headings.len(), 1);
        // A view of the first two rows (heading and first spread) holds page 1 only.
        let top = Rect::new(
            -1000.0,
            -metrics.heading() - metrics.gap() - 50.0,
            1000.0,
            0.0,
        );
        let (some, _) = lay_out(&rows, metrics, top);
        assert_eq!(some.iter().map(|p| p.entry.number).collect::<Vec<_>>(), [1]);
        // The list is as tall as its rows and the gaps between them.
        let spreads = 9.0;
        let expected = metrics.heading() + spreads * metrics.height + spreads * metrics.gap();
        assert!((metrics.total(&rows) - expected).abs() < 1e-9);
        // The left page of a spread ends where the right one starts.
        let two = all.iter().find(|p| p.entry.number == 2).unwrap();
        let three = all.iter().find(|p| p.entry.number == 3).unwrap();
        assert!((two.rect.x1 - three.rect.x0).abs() < 1e-9);
        assert!((two.rect.y0 - three.rect.y0).abs() < 1e-9);
    }

    #[test]
    fn the_list_is_centred_and_cannot_be_pushed_past_its_ends() {
        let size = ScreenSize::new(1000.0, 700.0);
        let metrics = Metrics {
            width: 300.0,
            height: 400.0,
        };
        let mut viewport = fresh(size, metrics);
        // The first spread fits the surface, with its heading, and keeps a margin.
        assert!(2.0 * metrics.width * viewport.zoom <= size.w - 2.0 * MARGIN + 1e-6);
        assert!(
            (metrics.height + metrics.heading() + metrics.gap()) * viewport.zoom
                <= size.h - 2.0 * MARGIN + 1e-6
        );
        let total = metrics.total(&[]) + 50.0 * metrics.height;
        viewport.pan_by(500.0, 500.0);
        settle(&mut viewport, metrics, total);
        assert_eq!((viewport.pan.x, viewport.pan.y), (size.w / 2.0, MARGIN));
        viewport.pan_by(0.0, -1.0e9);
        settle(&mut viewport, metrics, total);
        let end = viewport.pan.y + total * viewport.zoom;
        assert!((end - (size.h - MARGIN)).abs() < 1e-6, "{end}");
    }
}
