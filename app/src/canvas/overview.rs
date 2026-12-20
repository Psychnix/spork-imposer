// SPDX-License-Identifier: GPL-3.0-or-later

//! The overview (spec `canvas.md` 2, row "Übersicht"): all sheets in output order as a grid of
//! cells of equal size, the largest paper of the job. A cell shows the front with page images of
//! the smallest level, the number of the sheet, its part and the findings that name it. The
//! sheet of a cell is asked for only while the cell is on the screen, and never for more than
//! [`MAX_CELLS`] cells at once; the others show their paper from the list of sheets, which holds
//! the size and the findings of every sheet. The overview only navigates: a click shows the
//! sheet, a double click shows it in sheet mode.

use std::collections::{BTreeSet, HashMap, HashSet};

use egui::{FontId, Pos2, Response, Stroke, Ui};
use spork_canvas::{Overview, Panel, Scene, ScreenPoint, ScreenSize, Viewport};
use spork_geom::{Point, Rect, Side, Size, Transform};
use spork_model::imposed::Surface;
use spork_model::{ImposedSheet, Issue, SheetKey};
use spork_session::{Request, SheetSummary, Slice, SliceData, ViewChange};

use super::Canvas;
use super::header::{self, Asks};
use super::pages::{self, Pages};
use super::paint::{self, Ctx, SideData};
use super::surface::{self, Env, MARGIN, Status};
use super::window::{Overlay, Overlays, Zoom};
use crate::commands::invocation::Invocation;
use crate::session::SliceStore;

/// The most sheets whose slice is asked for at the same time (spec 2).
pub const MAX_CELLS: usize = 16;

/// Cells across when the overview opens.
const COLUMNS: usize = 4;

/// What the overview keeps between frames.
#[derive(Debug, Default)]
pub struct State {
    /// How the grid lies on the surface; made when the overview is first drawn.
    viewport: Option<Viewport>,
    /// The scenes of the sheets that were drawn, with the revision of the slice they come from.
    scenes: HashMap<SheetKey, (u64, Scene)>,
    /// Where the surface was drawn last, on the screen.
    pub area: Option<egui::Rect>,
    /// The grid of the last frame.
    grid: Option<Overview>,
    /// The slices the cells on the screen need: their sheets, and the sources and analyses of
    /// the pages on them. The shell asks the session for them every frame.
    pub wanted: Vec<Slice>,
}

impl State {
    /// How the grid lies on the surface, once it was drawn.
    #[must_use]
    pub fn viewport(&self) -> Option<&Viewport> {
        self.viewport.as_ref()
    }

    /// The same, to change it.
    pub fn viewport_mut(&mut self) -> Option<&mut Viewport> {
        self.viewport.as_mut()
    }

    /// Where cell `index` lies on the screen, as the last frame drew it.
    #[must_use]
    pub fn cell_rect(&self, index: usize) -> Option<egui::Rect> {
        let (area, viewport, grid) = (self.area?, self.viewport.as_ref()?, self.grid?);
        (index < grid.count).then(|| on_screen(viewport, area.min, grid.cell_rect(index)))
    }
}

/// The overview grid for these sheets: the largest paper is the cell, and the grid is as wide as
/// the surface without its margins.
fn grid_of(sheets: &[SheetSummary], viewport: &Viewport) -> Overview {
    let (w, h) = sheets.iter().fold((1.0_f64, 1.0_f64), |(w, h), s| {
        (w.max(s.paper_rect.width()), h.max(s.paper_rect.height()))
    });
    let inner = Viewport {
        size: ScreenSize::new((viewport.size.w - 2.0 * MARGIN).max(1.0), viewport.size.h),
        ..*viewport
    };
    Overview::new(Size { w, h }, sheets.len(), &inner)
}

/// The viewport the overview starts with: [`COLUMNS`] cells across (fewer for few sheets), and
/// no cell taller than the surface.
fn fresh(size: ScreenSize, cell: Size, count: usize) -> Viewport {
    let mut viewport = Viewport::new(size);
    let gap = 0.1 * cell.w.max(cell.h);
    let columns = count.clamp(1, COLUMNS) as f64;
    let across = (size.w - 2.0 * MARGIN).max(1.0) / (columns * (cell.w + gap));
    let down = (size.h - 2.0 * MARGIN).max(1.0) / cell.h.max(1.0);
    // A little less than the width asks for, so that rounding never takes a column away.
    let zoom = (across * 0.999).min(down);
    viewport.zoom_at(zoom, ScreenPoint::new(0.0, 0.0));
    viewport
}

/// Puts the grid back where it belongs: it cannot be pushed past its first or its last row, and
/// not past its left or its right edge. The grid is as wide as the surface unless a single cell
/// is wider than that; only then is there something to scroll sideways.
fn settle(viewport: &mut Viewport, grid: &Overview) {
    let bounds = grid.bounds();
    let (width, height) = (
        bounds.width() * viewport.zoom,
        bounds.height() * viewport.zoom,
    );
    let (left, right) = (MARGIN, viewport.size.w - MARGIN - width);
    viewport.pan.x = if right >= left {
        left
    } else {
        viewport.pan.x.clamp(right, left)
    };
    let (top, bottom) = (MARGIN, viewport.size.h - MARGIN - height);
    viewport.pan.y = if bottom >= top {
        top
    } else {
        viewport.pan.y.clamp(bottom, top)
    };
}

/// The index of the cell at a point of the world.
fn cell_at(grid: &Overview, point: Point) -> Option<usize> {
    let (w, h) = (grid.cell.w + grid.gap, grid.cell.h + grid.gap);
    if point.x < 0.0 || point.y > 0.0 {
        return None;
    }
    let (col, row) = ((point.x / w).floor(), (-point.y / h).floor());
    if col >= grid.columns as f64 {
        return None;
    }
    let index = (row as usize)
        .saturating_mul(grid.columns)
        .saturating_add(col as usize);
    (index < grid.count && grid.cell_rect(index).contains_point(point)).then_some(index)
}

/// Where the paper of `sheet` lies in cell `index`: in the middle of it.
fn panel_of(grid: &Overview, index: usize, paper: Rect) -> Panel {
    let cell = grid.cell_rect(index);
    let dx = cell.x0 + (cell.width() - paper.width()) / 2.0 - paper.x0;
    let dy = cell.y0 + (cell.height() - paper.height()) / 2.0 - paper.y0;
    Panel {
        side: Side::Front,
        transform: Transform::translate(dx, dy),
        faded: false,
    }
}

/// A rectangle of the world on the surface.
fn on_screen(viewport: &Viewport, origin: Pos2, r: Rect) -> egui::Rect {
    let (a, b) = viewport.rect_to_screen(r);
    egui::Rect::from_two_pos(
        Pos2::new(origin.x + a.x as f32, origin.y + a.y as f32),
        Pos2::new(origin.x + b.x as f32, origin.y + b.y as f32),
    )
}

/// One cell of a frame.
struct Cell<'a> {
    index: usize,
    summary: &'a SheetSummary,
    /// The sheet and the findings, once its slice is there.
    sheet: Option<Loaded<'a>>,
    panel: Panel,
}

struct Loaded<'a> {
    sheet: &'a ImposedSheet,
    issues: &'a [Issue],
    revision: u64,
}

/// The sheet of a cell as the store holds it; the data of a slice that is out of date counts.
fn loaded<'a>(store: &'a SliceStore, key: SheetKey) -> Option<Loaded<'a>> {
    let entry = store.get(&Slice::Sheet {
        layout: key.layout,
        index: key.index,
    })?;
    match entry.data.as_ref()? {
        SliceData::Sheet { sheet, issues } => Some(Loaded {
            sheet,
            issues,
            revision: entry.revision,
        }),
        _ => None,
    }
}

/// The cells to ask the session for: at most [`MAX_CELLS`] of those on the screen, the ones
/// nearest to the middle first.
fn nearest(grid: &Overview, viewport: &Viewport) -> Vec<usize> {
    let centre = viewport.to_world(viewport.size.center());
    let mut visible: Vec<usize> = grid.visible(viewport).collect();
    visible.sort_by(|a, b| {
        let distance = |i: &usize| {
            let c = grid.cell_rect(*i).center();
            (c.x - centre.x).hypot(c.y - centre.y)
        };
        distance(a).total_cmp(&distance(b))
    });
    visible.truncate(MAX_CELLS);
    visible
}

/// What the zoom commands do in the overview: the steps as in the sheet, and "fit" goes back to
/// the cells across that the overview starts with.
fn zoom(viewport: &mut Viewport, command: Zoom, cell: Size, count: usize) {
    let centre = viewport.size.center();
    match command {
        Zoom::In => viewport.step_in(centre),
        Zoom::Out => viewport.step_out(centre),
        Zoom::Actual => viewport.actual_size(),
        Zoom::Fit | Zoom::Selection | Zoom::Mark(_) => {
            *viewport = fresh(viewport.size, cell, count);
        }
    }
}

/// Draws the overview into `full` and tells the shell what a click asks for.
pub fn show(
    ui: &mut Ui,
    full: egui::Rect,
    response: &Response,
    env: &Env<'_>,
    canvas: &mut Canvas,
    asks: &mut Asks,
) -> Status {
    let mut status = Status::default();
    canvas.overview.wanted.clear();
    canvas.overview.area = Some(full);
    let sheets = match header::sheets(env.store) {
        Some(sheets) if !sheets.is_empty() => sheets,
        _ => {
            surface::centred(ui, full, &env.texts.get("canvas-no-sheet"), env.tokens);
            return status;
        }
    };
    let size = ScreenSize::new(f64::from(full.width()), f64::from(full.height()));
    let mut viewport = canvas.overview.viewport.take().unwrap_or_else(|| {
        let cell = grid_of(sheets, &Viewport::new(size)).cell;
        fresh(size, cell, sheets.len())
    });
    viewport.size = size;
    if let Some(command) = canvas.pending_zoom.take() {
        let cell = grid_of(sheets, &viewport).cell;
        zoom(&mut viewport, command, cell, sheets.len());
    }
    surface::navigate(ui, response, &mut viewport, full.min);
    let grid = grid_of(sheets, &viewport);
    settle(&mut viewport, &grid);
    canvas.overview.grid = Some(grid);

    // What is under the pointer, and what a click does.
    let to_cell = |pointer: Pos2| {
        let world = viewport.to_world(ScreenPoint::new(
            f64::from(pointer.x - full.min.x),
            f64::from(pointer.y - full.min.y),
        ));
        cell_at(&grid, world)
    };
    let hovered = response
        .hover_pos()
        .filter(|p| full.contains(*p))
        .and_then(to_cell);
    if hovered.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if let Some(summary) = response
        .interact_pointer_pos()
        .and_then(to_cell)
        .and_then(|index| sheets.get(index))
    {
        if response.clicked() {
            asks.requests.push(Request::UpdateView {
                doc: env.doc,
                change: ViewChange::Show {
                    layout: summary.id.layout,
                    sheet: summary.id.index,
                    side: Side::Front,
                },
            });
        }
        // A click that follows a double click quickly counts as a triple click: still a double one.
        if response.double_clicked() || response.triple_clicked() {
            asks.calls.push(Invocation::new("view.mode.sheet"));
        }
    }

    // The cells on the screen, and the sheets of those that are asked for.
    let visible: Vec<usize> = grid.visible(&viewport).collect();
    let asked: HashSet<usize> = nearest(&grid, &viewport).into_iter().collect();
    let cells: Vec<Cell<'_>> = visible
        .iter()
        .filter_map(|&index| {
            let summary = sheets.get(index)?;
            Some(Cell {
                index,
                summary,
                sheet: loaded(env.store, summary.id),
                panel: panel_of(&grid, index, summary.paper_rect),
            })
        })
        .collect();
    canvas.overview.wanted = cells
        .iter()
        .filter(|cell| asked.contains(&cell.index))
        .map(|cell| Slice::Sheet {
            layout: cell.summary.id.layout,
            index: cell.summary.id.index,
        })
        .collect();
    let fronts: Vec<(Panel, &Surface)> = cells
        .iter()
        .filter_map(|cell| Some((cell.panel, &cell.sheet.as_ref()?.sheet.front)))
        .collect();
    let needed = pages::slices_of(fronts.iter().map(|(_, surface)| *surface));
    canvas.overview.wanted.extend(needed.iter().cloned());

    // Scenes are built once per revision of a sheet, for the sheets that are on the screen.
    let on_screen_now: HashSet<SheetKey> = cells.iter().map(|cell| cell.summary.id).collect();
    canvas
        .overview
        .scenes
        .retain(|key, _| on_screen_now.contains(key));
    for cell in &cells {
        let Some(loaded) = &cell.sheet else { continue };
        let current = canvas
            .overview
            .scenes
            .get(&cell.summary.id)
            .is_some_and(|(revision, _)| *revision == loaded.revision);
        if !current && let Some(scene) = Scene::build(loaded.sheet, Side::Front, &[]) {
            canvas
                .overview
                .scenes
                .insert(cell.summary.id, (loaded.revision, scene));
        }
    }

    // The page images of the smallest level that serves the size of a cell.
    let ppp = ui.ctx().pixels_per_point();
    let mut pages = Pages::of(env.store, &needed);
    let wanted = pages::wanted(&mut pages, &fronts, &viewport, ppp);
    let drawings = surface::tiles(&mut canvas.tiles, ui.ctx(), env.render, env.settings)
        .map(|service| {
            let drawings = service.frame(&wanted.frame);
            status.images_unavailable = service.unavailable().is_some();
            drawings
        })
        .unwrap_or_default();
    status.images_unavailable |= env.render.backend.is_none();
    let shown = pages::shown(&pages, &fronts, &wanted, &drawings);

    let painter = ui.painter_at(full);
    let mut overlays = Overlays::NONE;
    overlays.set(Overlay::Thumbnails, true);
    let paint_ctx = Ctx {
        painter: &painter,
        viewport,
        origin: full.min,
        tokens: env.tokens,
        colours: env.colours,
        overlays,
        unit: spork_canvas::ruler::unit_of(env.settings.units),
        decimal: spork_geom::DecimalStyle::Point,
        texts: env.texts,
        scheme: None,
    };
    let names = |id| pages.file_name(id);
    let mut drawn = 0;
    for cell in &cells {
        let paper = on_screen(
            &viewport,
            full.min,
            cell.panel.transform.apply_rect(cell.summary.paper_rect),
        );
        match (&cell.sheet, canvas.overview.scenes.get(&cell.summary.id)) {
            (Some(loaded), Some((_, scene))) => {
                paint::side(
                    &paint_ctx,
                    &SideData {
                        sheet: loaded.sheet,
                        layout: None,
                        surface: &loaded.sheet.front,
                        scene,
                        panel: cell.panel,
                        issues: loaded.issues,
                        names: &names,
                        shown: &shown[drawn],
                        selection: &[],
                        hidden: &BTreeSet::new(),
                    },
                );
                drawn += 1;
            }
            _ => {
                // The sheet is not there yet: its paper, from the list.
                painter.rect_filled(paper, 0.0, env.tokens.paper);
                painter.rect_stroke(
                    paper,
                    0.0,
                    Stroke::new(1.0, env.tokens.border_strong),
                    egui::StrokeKind::Outside,
                );
            }
        }
        decorate(&painter, env, cell, paper);
        let active = env.view.active_layout == Some(cell.summary.id.layout)
            && env.view.active_sheet == cell.summary.id.index;
        if active {
            painter.rect_stroke(
                paper.expand(2.0),
                0.0,
                Stroke::new(2.0, env.tokens.canvas_selection),
                egui::StrokeKind::Outside,
            );
        } else if hovered == Some(cell.index) {
            painter.rect_stroke(
                paper.expand(1.0),
                0.0,
                Stroke::new(1.0, env.tokens.text_secondary),
                egui::StrokeKind::Outside,
            );
        }
    }

    status.zoom = Some((viewport.percent() / 100.0) as f32);
    if canvas
        .tiles
        .as_ref()
        .is_some_and(crate::render::service::TileService::busy)
    {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(50));
    }
    canvas.overview.viewport = Some(viewport);
    status
}

/// The number of the sheet and its part at the top left of the paper, and the findings that name
/// the sheet at the top right.
fn decorate(painter: &egui::Painter, env: &Env<'_>, cell: &Cell<'_>, paper: egui::Rect) {
    let t = env.tokens;
    let number = (cell.index + 1).to_string();
    let part = cell.summary.part.and_then(|id| {
        env.products()
            .iter()
            .flat_map(|p| p.parts.iter())
            .find(|p| p.id == id)
            .map(|p| p.name.as_str())
    });
    let wide = paper.width() >= 96.0;
    let text = match part {
        Some(part) if wide => env.texts.fmt(
            "canvas-overview-cell",
            &[("number", &number), ("part", part)],
        ),
        _ => number,
    };
    let galley = painter.layout_no_wrap(text, FontId::proportional(11.0), t.text_primary);
    let size = egui::vec2(
        (galley.size().x + 8.0).min((paper.width() * 0.6).max(16.0)),
        galley.size().y + 4.0,
    );
    let rect = egui::Rect::from_min_size(paper.min + egui::vec2(4.0, 4.0), size);
    let chip = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    chip.rect_filled(rect, 3.0, t.surface_1);
    chip.galley(rect.min + egui::vec2(4.0, 2.0), galley, t.text_primary);
    if paper.width() >= 64.0 {
        let counts = cell.summary.issues.map(|n| n as usize);
        paint::counters(
            painter,
            t,
            Pos2::new(paper.max.x - 4.0, paper.min.y + 4.0),
            false,
            counts,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(index: u32, paper: Rect) -> SheetSummary {
        let mut summary = crate::canvas::testing::summary(index);
        summary.paper_rect = paper;
        summary
    }

    fn sheets(count: u32, paper: Rect) -> Vec<SheetSummary> {
        (0..count).map(|i| summary(i, paper)).collect()
    }

    fn a3() -> Rect {
        Rect::new(0.0, 0.0, 841.89, 1190.55)
    }

    #[test]
    fn the_overview_opens_with_four_cells_across_and_fewer_for_few_sheets() {
        let size = ScreenSize::new(1000.0, 700.0);
        let many = sheets(16, a3());
        let viewport = fresh(size, grid_of(&many, &Viewport::new(size)).cell, many.len());
        assert_eq!(grid_of(&many, &viewport).columns, 4);
        // One sheet: one column, and the cell fits the height of the surface.
        let one = sheets(1, a3());
        let viewport = fresh(size, grid_of(&one, &Viewport::new(size)).cell, 1);
        let cell = grid_of(&one, &viewport).cell;
        assert!(cell.h * viewport.zoom <= size.h - 2.0 * MARGIN + 1e-6);
    }

    #[test]
    fn the_cell_is_the_largest_paper() {
        let mut list = sheets(3, Rect::new(0.0, 0.0, 400.0, 300.0));
        list[1].paper_rect = Rect::new(0.0, 0.0, 600.0, 200.0);
        let grid = grid_of(&list, &Viewport::new(ScreenSize::new(1000.0, 700.0)));
        assert_eq!((grid.cell.w, grid.cell.h), (600.0, 300.0));
        assert_eq!(grid.count, 3);
    }

    #[test]
    fn the_grid_cannot_be_pushed_past_its_first_or_last_row() {
        let size = ScreenSize::new(1000.0, 700.0);
        let list = sheets(40, a3());
        let mut viewport = fresh(size, grid_of(&list, &Viewport::new(size)).cell, list.len());
        let grid = grid_of(&list, &viewport);
        // Pulled down from the top: back at the margin.
        viewport.pan_by(300.0, 500.0);
        settle(&mut viewport, &grid);
        assert_eq!((viewport.pan.x, viewport.pan.y), (MARGIN, MARGIN));
        // Pushed far up: the last row ends a margin above the foot of the surface.
        viewport.pan_by(0.0, -1.0e9);
        settle(&mut viewport, &grid);
        let end = viewport.pan.y + grid.bounds().height() * viewport.zoom;
        assert!((end - (size.h - MARGIN)).abs() < 1e-6, "{end}");
    }

    #[test]
    fn a_cell_wider_than_the_surface_can_be_panned_sideways_to_its_edges() {
        let size = ScreenSize::new(1000.0, 700.0);
        let list = sheets(3, a3());
        let mut viewport = fresh(size, grid_of(&list, &Viewport::new(size)).cell, list.len());
        // Zoomed in until one cell is wider than the surface: the grid has one column left.
        viewport.zoom_at(viewport.zoom * 6.0, ScreenPoint::new(0.0, 0.0));
        let grid = grid_of(&list, &viewport);
        let width = grid.bounds().width() * viewport.zoom;
        assert_eq!(grid.columns, 1);
        assert!(width > size.w, "{width}");
        // The grid starts at the margin, the way the overview left it before the zoom.
        viewport.pan.x = MARGIN;
        settle(&mut viewport, &grid);
        assert_eq!(viewport.pan.x, MARGIN);
        // A pan to the left stays where it was put.
        viewport.pan_by(-300.0, 0.0);
        settle(&mut viewport, &grid);
        assert!(
            (viewport.pan.x - (MARGIN - 300.0)).abs() < 1e-9,
            "{}",
            viewport.pan.x
        );
        // Far to the left: the right edge of the cell ends a margin before the right edge.
        viewport.pan_by(-1.0e9, 0.0);
        settle(&mut viewport, &grid);
        assert!(
            (viewport.pan.x + width - (size.w - MARGIN)).abs() < 1e-6,
            "{}",
            viewport.pan.x
        );
        // Far to the right: the left edge is back at the margin.
        viewport.pan_by(1.0e9, 0.0);
        settle(&mut viewport, &grid);
        assert_eq!(viewport.pan.x, MARGIN);
    }

    #[test]
    fn a_point_of_the_world_belongs_to_one_cell_or_to_none() {
        let size = ScreenSize::new(1000.0, 700.0);
        let list = sheets(6, Rect::new(0.0, 0.0, 400.0, 300.0));
        let viewport = fresh(size, grid_of(&list, &Viewport::new(size)).cell, list.len());
        let grid = grid_of(&list, &viewport);
        for index in 0..list.len() {
            let c = grid.cell_rect(index).center();
            assert_eq!(cell_at(&grid, c), Some(index));
        }
        // The gap between two cells, and the world above and left of the grid.
        let gap = Point::new(grid.cell.w + grid.gap / 2.0, -grid.cell.h / 2.0);
        assert_eq!(cell_at(&grid, gap), None);
        assert_eq!(cell_at(&grid, Point::new(-1.0, -1.0)), None);
        assert_eq!(cell_at(&grid, Point::new(1.0, 1.0)), None);
        // Past the last cell of the last row.
        let rows = grid.rows() as f64;
        let past = Point::new(
            (grid.columns as f64 - 1.0) * (grid.cell.w + grid.gap) + 1.0,
            -(rows - 1.0) * (grid.cell.h + grid.gap) - 1.0,
        );
        if grid.count < grid.columns * grid.rows() {
            assert_eq!(cell_at(&grid, past), None);
        }
    }

    #[test]
    fn a_small_paper_lies_in_the_middle_of_its_cell() {
        let list = sheets(1, Rect::new(0.0, 0.0, 400.0, 300.0));
        let grid = grid_of(&list, &Viewport::new(ScreenSize::new(1000.0, 700.0)));
        let small = Rect::new(10.0, 20.0, 210.0, 120.0);
        let panel = panel_of(&grid, 0, small);
        let placed = panel.transform.apply_rect(small);
        let cell = grid.cell_rect(0);
        assert!((placed.center().x - cell.center().x).abs() < 1e-9);
        assert!((placed.center().y - cell.center().y).abs() < 1e-9);
        assert!((placed.width() - 200.0).abs() < 1e-9);
    }

    #[test]
    fn at_most_sixteen_cells_are_asked_for_and_the_ones_in_the_middle_first() {
        // Zoomed far out: a hundred cells are on the screen at once.
        let size = ScreenSize::new(1000.0, 700.0);
        let list = sheets(500, a3());
        let mut viewport = fresh(size, grid_of(&list, &Viewport::new(size)).cell, list.len());
        viewport.zoom_at(viewport.zoom / 8.0, ScreenPoint::new(0.0, 0.0));
        let grid = grid_of(&list, &viewport);
        settle(&mut viewport, &grid);
        let visible = grid.visible(&viewport).count();
        assert!(visible > MAX_CELLS, "{visible}");
        let asked = nearest(&grid, &viewport);
        assert_eq!(asked.len(), MAX_CELLS);
        // The nearest cell is not further from the middle than the sixteenth.
        let centre = viewport.to_world(viewport.size.center());
        let distance = |i: usize| {
            let c = grid.cell_rect(i).center();
            (c.x - centre.x).hypot(c.y - centre.y)
        };
        assert!(distance(asked[0]) <= distance(asked[MAX_CELLS - 1]));
    }
}
