// SPDX-License-Identifier: GPL-3.0-or-later

//! The surface of the canvas in a window: the area the sheet is drawn on, its viewport, and the
//! input that moves it (spec `canvas.md` 1 and 2). Header, rulers and navigator are drawn around
//! it by the caller; gestures on the sheet belong to the tools (M8f).

use std::collections::BTreeSet;
use std::sync::Arc;

use egui::{Align2, FontId, Pos2, Sense, Ui};
use spork_canvas::gesture::Hint;
use spork_canvas::hit::ItemId;
use spork_canvas::{Arrangement, Panel, ScreenPoint, ScreenSize, SideMode, Viewport, ruler};
use spork_geom::{DecimalStyle, Point, Rect, Side};
use spork_model::imposed::{MarkOrigin, Surface};
use spork_model::layout::{Generator, SlotKey};
use spork_model::{ImposedSheet, MarkId, Product};
use spork_session::{DocId, SelectionItem, Settings, Slice, SliceData, Tool, ViewState};

use super::Canvas;
use super::access;
use super::colours::Colours;
use super::drops;
use super::flags::{Flag, Flags};
use super::gestures::{self, Frame};
use super::header::Asks;
use super::interaction::{self, Grips};
use super::navigator::{self, Item, Kind};
use super::overview;
use super::pages::{self, Pages};
use super::paint::{self, Ctx, Scheme, SideData};
use super::preview;
use super::reader;
use super::rulers::{self, Rulers};
use super::scenes::{self, Loaded};
use super::window::{Mode, Overlay, Zoom};
use crate::commands::{Facts, keymap::Keymap};
use crate::design::tokens::Tokens;
use crate::render::pool::Backend;
use crate::render::service::{Drawing, Limits, Region, TileService};
use crate::session::{SliceStore, State};
use crate::texts::Texts;

/// Space kept free around the sheet when it is fitted, in logical pixels (spec 3).
pub const MARGIN: f64 = 24.0;

/// The tile service of the application: how to start workers and where the disk cache lives.
#[derive(Clone)]
pub struct Render {
    /// The workers; `None` when there are none (the images show placeholders).
    pub backend: Option<Arc<dyn Backend>>,
    /// The folder of the disk cache.
    pub cache_dir: std::path::PathBuf,
}

impl std::fmt::Debug for Render {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Render")
            .field("backend", &self.backend.is_some())
            .field("cache_dir", &self.cache_dir)
            .finish()
    }
}

/// No slot or mark: what a side has that nothing is hidden on.
static NO_ITEMS: BTreeSet<ItemId> = BTreeSet::new();

/// What the surface reads of the application in a frame.
#[allow(
    missing_debug_implementations,
    reason = "borrows the state of the session"
)]
pub struct Env<'a> {
    /// The document.
    pub doc: DocId,
    /// Texts of the language.
    pub texts: &'a Texts,
    /// Colours of the look.
    pub tokens: &'a Tokens,
    /// The slices of the document.
    pub store: &'a SliceStore,
    /// What the session says the view is.
    pub view: &'a ViewState,
    /// The settings.
    pub settings: &'a Settings,
    /// The tile service of the application.
    pub render: &'a Render,
    /// Colours of the overlays.
    pub colours: &'a Colours,
    /// The slots and marks the user hid or locked (structure panel).
    pub flags: &'a Flags,
    /// What the context menus read of the command system.
    pub commands: Commands<'a>,
}

/// What the context menus read of the command system: which commands are available now, their
/// keys and the state of their check marks.
#[allow(
    missing_debug_implementations,
    reason = "borrows the state of the shell"
)]
#[derive(Clone, Copy)]
pub struct Commands<'a> {
    /// What the conditions of the commands are decided by.
    pub facts: &'a Facts,
    /// The keys of the commands.
    pub keymap: &'a Keymap,
    /// The state of the session.
    pub state: &'a State,
}

impl Env<'_> {
    /// Whether the job of the window was opened read-only: what would change it is not sent.
    #[must_use]
    pub fn read_only(&self) -> bool {
        self.commands
            .state
            .document(self.doc)
            .is_some_and(|info| info.read_only)
    }

    /// The name of the layout the view shows, once its slice is there.
    #[must_use]
    pub fn layout_name(&self) -> Option<String> {
        let id = self.view.active_layout?;
        match &self.store.get(&Slice::Layout { id })?.data {
            Some(SliceData::Layout { layout }) => Some(layout.name.clone()),
            _ => None,
        }
    }

    /// The products of the job, once their slice is there.
    #[must_use]
    pub fn products(&self) -> &[Product] {
        match self
            .store
            .get(&Slice::Products)
            .and_then(|e| e.data.as_ref())
        {
            Some(SliceData::Products { products }) => products,
            _ => &[],
        }
    }
}

/// What the surface tells the status bar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// The pointer on the sheet in the display unit (x, y).
    pub cursor: Option<(f64, f64)>,
    /// The zoom, 1.0 is 100 %.
    pub zoom: Option<f32>,
    /// The revision of the sheet on the screen: the frame that shows a change has the new one
    /// (the benchmark of spec `canvas.md` 13 waits for it).
    pub sheet_revision: Option<u64>,
    /// Page images cannot be shown (`canvas-render-unavailable`).
    pub images_unavailable: bool,
    /// The last measurement of the tool Measure.
    pub measure: Option<spork_canvas::Measure>,
    /// What the mouse buttons do now (spec 8.3).
    pub hint: Option<Hint>,
}

/// The sides the mode shows, with their panels.
fn sides<'a>(
    canvas: &Canvas,
    loaded: &'a Loaded<'_>,
    active: Side,
    area: ScreenSize,
) -> (Arrangement, Vec<(Panel, &'a Surface)>) {
    let has_back = canvas.scenes.has_back();
    let mode: SideMode = canvas.view.pair.side_mode(active);
    let arrangement = Arrangement::new(
        loaded.sheet.paper_rect,
        loaded.sheet.work_style,
        has_back,
        mode,
        area,
        MARGIN,
    );
    let surfaces = arrangement
        .panels
        .iter()
        .filter_map(|panel| {
            let surface = match panel.side {
                Side::Front => Some(&loaded.sheet.front),
                Side::Back => loaded.sheet.back.as_ref(),
            }?;
            Some((*panel, surface))
        })
        .collect();
    (arrangement, surfaces)
}

/// The order the sides are painted in. A faint side (the back seen through the front) comes last,
/// over the front: the page images have a white ground and would hide it from underneath.
fn paint_order(sides: &[(Panel, &Surface)]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..sides.len()).collect();
    order.sort_by_key(|&index| sides[index].0.faded);
    order
}

/// The selected slots on the sheet that is shown.
pub(super) fn selected_slots(view: &ViewState, loaded: &Loaded<'_>) -> Vec<SlotKey> {
    view.selection
        .iter()
        .filter_map(|item| match item {
            SelectionItem::Slot {
                layout,
                sheet,
                slot,
            } if *layout == loaded.layout.id && *sheet == loaded.sheet.id.index => Some(*slot),
            _ => None,
        })
        .collect()
}

/// The selected marks of the layout that is shown.
pub(super) fn selected_marks(view: &ViewState, loaded: &Loaded<'_>) -> Vec<MarkId> {
    view.selection
        .iter()
        .filter_map(|item| match item {
            SelectionItem::Mark { layout, id } if *layout == loaded.layout.id => Some(*id),
            _ => None,
        })
        .collect()
}

/// A short text in the middle of the area.
pub(super) fn centred(ui: &Ui, area: egui::Rect, text: &str, tokens: &Tokens) {
    ui.painter().text(
        area.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(14.0),
        tokens.text_primary,
    );
}

/// Runs the zoom command that waits.
pub(super) fn zoom(
    viewport: &mut Viewport,
    command: Zoom,
    arrangement: &Arrangement,
    selection: &[Rect],
) {
    let centre = viewport.size.center();
    match command {
        Zoom::In => viewport.step_in(centre),
        Zoom::Out => viewport.step_out(centre),
        Zoom::Actual => viewport.actual_size(),
        Zoom::Fit => viewport.fit(arrangement.bounds, MARGIN),
        Zoom::Selection | Zoom::Mark(_) => {
            let bounds = selection.iter().copied().reduce(Rect::union);
            viewport.fit(bounds.unwrap_or(arrangement.bounds), MARGIN);
        }
    }
}

/// The input that moves the viewport: wheel and pinch zoom about the pointer, scrolling and the
/// middle button pan (spec 3).
pub(super) fn navigate(ui: &Ui, response: &egui::Response, viewport: &mut Viewport, origin: Pos2) {
    let at = |p: Pos2| ScreenPoint::new(f64::from(p.x - origin.x), f64::from(p.y - origin.y));
    if response.hovered() {
        let (scroll, pinch, ctrl, pointer) = ui.input(|i| {
            (
                i.smooth_scroll_delta,
                i.zoom_delta(),
                i.modifiers.command,
                i.pointer.hover_pos(),
            )
        });
        let anchor = pointer.map_or_else(|| viewport.size.center(), at);
        if (pinch - 1.0).abs() > f32::EPSILON {
            viewport.zoom_by(f64::from(pinch), anchor);
        } else if ctrl {
            viewport.scroll_zoom(f64::from(scroll.y), anchor);
        } else if scroll != egui::Vec2::ZERO {
            viewport.pan_by(f64::from(scroll.x), f64::from(scroll.y));
        }
    }
    if response.dragged_by(egui::PointerButton::Middle) {
        let d = response.drag_delta();
        viewport.pan_by(f64::from(d.x), f64::from(d.y));
    }
}

/// The sizes of the caches the settings ask for.
fn limits_of(settings: &Settings) -> Limits {
    Limits {
        ram_mb: settings.render_cache_mb as usize,
        disk_mb: u64::from(settings.disk_cache_mb),
    }
}

/// Draws the pieces of a page image into the rectangle the page has on the screen.
pub(super) fn pieces(painter: &egui::Painter, screen: egui::Rect, drawing: &Drawing) {
    pieces_of_part(painter, screen, Region::WHOLE, drawing);
}

/// Draws the pieces of a page image of which only `part` is shown (the half of a split spread)
/// into `screen`, the rectangle that part has on the screen.
pub(super) fn pieces_of_part(
    painter: &egui::Painter,
    screen: egui::Rect,
    part: Region,
    drawing: &Drawing,
) {
    let whole = whole_of(screen, part);
    let clip = painter.with_clip_rect(screen.intersect(painter.clip_rect()));
    for piece in &drawing.pieces {
        let (r, uv) = (piece.region, piece.uv);
        let at = |fx: f64, fy: f64| {
            Pos2::new(
                whole.min.x + fx as f32 * whole.width(),
                whole.min.y + fy as f32 * whole.height(),
            )
        };
        let mut mesh = egui::Mesh::with_texture(piece.texture);
        mesh.add_rect_with_uv(
            egui::Rect::from_min_max(at(r.x0, r.y0), at(r.x1, r.y1)),
            egui::Rect::from_min_max(
                Pos2::new(uv.x0 as f32, uv.y0 as f32),
                Pos2::new(uv.x1 as f32, uv.y1 as f32),
            ),
            egui::Color32::WHITE,
        );
        clip.add(egui::Shape::mesh(mesh));
    }
}

/// Where the whole image of a page lies when `part` of it fills `screen`.
fn whole_of(screen: egui::Rect, part: Region) -> egui::Rect {
    let (width, height) = (
        f64::from(screen.width()) / (part.x1 - part.x0),
        f64::from(screen.height()) / (part.y1 - part.y0),
    );
    egui::Rect::from_min_size(
        Pos2::new(
            screen.min.x - (part.x0 * width) as f32,
            screen.min.y - (part.y0 * height) as f32,
        ),
        egui::vec2(width as f32, height as f32),
    )
}

/// The tile service of the window, made when the first sheet is drawn and kept at the cache
/// sizes of the settings from then on (a change in the settings reaches it in the next frame).
pub(super) fn tiles<'a>(
    slot: &'a mut Option<TileService>,
    ctx: &egui::Context,
    render: &Render,
    settings: &Settings,
) -> Option<&'a mut TileService> {
    if slot.is_none() {
        let backend = render.backend.as_ref()?;
        *slot = Some(TileService::new(
            ctx,
            backend,
            &render.cache_dir,
            limits_of(settings),
            TileService::default_workers(),
        ));
    }
    let service = slot.as_mut()?;
    let limits = limits_of(settings);
    if service.limits() != limits {
        service.set_limits(limits);
    }
    Some(service)
}

/// A rectangle of a side, in the world: where the panel of that side shows it.
fn world_rect(panel: &Panel, r: Rect) -> Rect {
    let (a, b) = (
        panel.to_world(Point::new(r.x0, r.y0)),
        panel.to_world(Point::new(r.x1, r.y1)),
    );
    Rect::new(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y))
}

/// The trim boxes of the selected slots of `side`, in the world: the arrangement puts the panel
/// of the back beside or below the front, so a slot of the back is not where its sheet
/// coordinates say.
fn selection_in_world(
    canvas: &Canvas,
    side: Side,
    arrangement: &Arrangement,
    keys: &[SlotKey],
) -> Vec<Rect> {
    let (Some(panel), Some(scene)) = (arrangement.panel(side), canvas.scenes.scene(side)) else {
        return Vec::new();
    };
    keys.iter()
        .filter_map(|key| scene.slot(*key))
        .map(|slot| world_rect(panel, slot.trim))
        .collect()
}

/// The boxes of the placed marks `ids` on the sides that are shown, in the world. A mark placed
/// several times (on every slot, say) counts with all its placements.
fn marks_in_world(sheet: &ImposedSheet, arrangement: &Arrangement, ids: &[MarkId]) -> Vec<Rect> {
    let sides = [
        (Side::Front, Some(&sheet.front)),
        (Side::Back, sheet.back.as_ref()),
    ];
    let mut rects = Vec::new();
    for (side, surface) in sides {
        let (Some(surface), Some(panel)) = (surface, arrangement.panel(side)) else {
            continue;
        };
        rects.extend(
            surface
                .marks
                .iter()
                .filter(|placed| {
                    matches!(&placed.origin, MarkOrigin::Instance { id, .. } if ids.contains(id))
                })
                .filter_map(|placed| placed.bounds)
                .map(|bounds| world_rect(panel, bounds)),
        );
    }
    rects
}

/// Whether the sheet places the mark `id` on one of its sides.
fn placed_on(sheet: &ImposedSheet, id: MarkId) -> bool {
    std::iter::once(&sheet.front)
        .chain(sheet.back.as_ref())
        .flat_map(|surface| &surface.marks)
        .any(|placed| matches!(&placed.origin, MarkOrigin::Instance { id: m, .. } if *m == id))
}

/// The rectangles the navigator draws: each paper and its slots, in the world.
fn navigator_items(canvas: &Canvas, loaded: &Loaded<'_>, sides: &[(Panel, &Surface)]) -> Vec<Item> {
    let mut items = Vec::new();
    for (panel, _) in sides {
        items.push(Item {
            rect: world_rect(panel, loaded.sheet.paper_rect),
            kind: Kind::Paper,
        });
        if let Some(scene) = canvas.scenes.scene(panel.side) {
            items.extend(scene.slots.iter().map(|slot| Item {
                rect: world_rect(panel, slot.trim),
                kind: Kind::Slot,
            }));
        }
    }
    items
}

/// Draws the surface into the rest of `ui` and returns what the status bar shows.
pub fn show(ui: &mut Ui, env: &Env<'_>, canvas: &mut Canvas, asks: &mut Asks) -> Status {
    let (full, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    ui.painter().rect_filled(full, 0.0, env.tokens.canvas_bg);
    if canvas.view.mode != Mode::Sheet {
        // A gesture that was running when the mode changed ends with it, and what it still
        // waited for goes out: nothing else takes in the answers while the sheet is not shown.
        canvas.gestures.abandon(env.doc, asks);
        canvas.gestures.drain(asks);
    } else {
        // So does one that started on another layout or sheet than the one the view shows now.
        let shown = env
            .view
            .active_layout
            .map(|layout| (layout, env.view.active_sheet));
        canvas.gestures.keep_to(env.doc, shown, asks);
    }
    // After a gesture that ended with the view, so that what it still sends goes first.
    gestures::layout_guides(env, canvas, asks, ui.input(|i| i.time));
    match canvas.view.mode {
        Mode::Overview => return overview::show(ui, full, &response, env, canvas, asks),
        Mode::Reader => return reader::show(ui, full, &response, env, canvas, asks),
        Mode::OutputPreview => return preview::show(ui, full, &response, env, canvas),
        _ => {}
    }
    let mut status = Status::default();
    if canvas.view.mode == Mode::Separations {
        // The separations come with the optional worker (M14); until then the surface says so.
        centred(
            ui,
            full,
            &env.texts.get("canvas-separations-unavailable"),
            env.tokens,
        );
        return status;
    }
    let Some(loaded) = scenes::load(env.store, env.view) else {
        centred(ui, full, &env.texts.get("canvas-no-sheet"), env.tokens);
        return status;
    };
    canvas.scenes.update(&loaded);
    // The rulers take the top and the left edge; the sheet lives in what is left.
    let rulers_on = canvas.view.overlays.contains(Overlay::Rulers);
    let area = if rulers_on { rulers::inner(full) } else { full };
    canvas.area = Some(area);
    let size = ScreenSize::new(f64::from(area.width()), f64::from(area.height()));
    let active = env.view.active_side;
    let (arrangement, sides) = sides(canvas, &loaded, active, size);
    if sides.is_empty() {
        centred(ui, full, &env.texts.get("canvas-no-sheet"), env.tokens);
        return status;
    }

    // The viewport follows the size of the area; a sheet that was not shown before, or one of
    // another layout, is fitted.
    let key = (loaded.layout.id, canvas.view.pair);
    let mut viewport = canvas.viewport.take().unwrap_or_else(|| {
        let mut v = Viewport::new(size);
        v.fit(arrangement.bounds, MARGIN);
        v
    });
    // The first sheet of a window that was saved lies where it lay; a place of another layout or
    // side mode is no use and is dropped (spec 12).
    if canvas.fitted.is_none()
        && let Some(place) = canvas.restore.take()
        && place.belongs_to(key.0, key.1)
    {
        place.put(&mut viewport, size);
        canvas.fitted = Some(key);
    }
    if canvas.fitted != Some(key) {
        viewport.size = size;
        viewport.fit(arrangement.bounds, MARGIN);
        canvas.fitted = Some(key);
    } else if viewport.size != size {
        // Keep the centre of the view where it was when the area changes.
        let (dx, dy) = (
            (size.w - viewport.size.w) / 2.0,
            (size.h - viewport.size.h) / 2.0,
        );
        viewport.size = size;
        viewport.pan_by(dx, dy);
    }
    if let Some(command) = canvas.pending_zoom.take() {
        // The zoom to a mark takes that mark alone: slots still selected beside it (the new
        // selection reaches the window later) would widen the view or end its wait.
        let selected = match command {
            Zoom::Mark(id) => marks_in_world(loaded.sheet, &arrangement, &[id]),
            _ => {
                let mut selected = selection_in_world(
                    canvas,
                    active,
                    &arrangement,
                    &selected_slots(env.view, &loaded),
                );
                selected.extend(marks_in_world(
                    loaded.sheet,
                    &arrangement,
                    &selected_marks(env.view, &loaded),
                ));
                selected
            }
        };
        let waits = match command {
            Zoom::Mark(id) => selected.is_empty() && placed_on(loaded.sheet, id),
            _ => false,
        };
        if waits {
            // The mark lies on a side that is not shown yet (the request that shows it is on its
            // way): the zoom waits for it. A mark the sheet does not place fits the sheet.
            canvas.pending_zoom = Some(command);
        } else {
            zoom(&mut viewport, command, &arrangement, &selected);
        }
    }
    // The navigator takes the wheel and the pointer where it is, so its input comes first. It is
    // drawn after the sheet, over it.
    let navigator_on = canvas.view.overlays.contains(Overlay::Navigator);
    let over_navigator =
        navigator_on && navigator::input(ui, area, &mut viewport, arrangement.bounds);
    if !over_navigator {
        navigate(ui, &response, &mut viewport, area.min);
    }
    gestures::step(
        &Frame {
            ui,
            env,
            loaded: &loaded,
            arrangement: &arrangement,
            full,
            area,
            free: !over_navigator,
        },
        canvas,
        &mut viewport,
        asks,
    );
    status.hint = canvas.gestures.hint();
    status.measure = canvas
        .gestures
        .measure()
        .map(|measure| ruler::Ruler::new(loaded.sheet, env.settings.ruler_origin).orient(measure));

    let ppp = ui.ctx().pixels_per_point();
    let mut pages = Pages::new(env.store, &loaded);
    // The imposition pattern draws no page images: no tiles are asked for. Page images are only
    // asked for while they are shown: with the thumbnails off the sheet draws wireframes, and no
    // worker should render, upload or cache a page nobody sees. A service that exists gets an
    // empty frame, so that it drops what it has not rendered yet; none is started for it.
    let scheme = (canvas.view.mode == Mode::Scheme).then(|| Scheme {
        open_pages: scenes::open_pages(env.store, &loaded),
    });
    let images = scheme.is_none() && canvas.view.overlays.contains(Overlay::Thumbnails);
    let wanted = if images {
        pages::wanted(&mut pages, &sides, &viewport, ppp)
    } else {
        pages::Wanted::default()
    };
    let service = if images || canvas.tiles.is_some() {
        tiles(&mut canvas.tiles, ui.ctx(), env.render, env.settings)
    } else {
        None
    };
    let drawings = service
        .map(|service| {
            let drawings = service.frame(&wanted.frame);
            if scheme.is_none() {
                status.images_unavailable = service.unavailable().is_some();
            }
            drawings
        })
        .unwrap_or_default();
    if scheme.is_none() {
        status.images_unavailable |= env.render.backend.is_none();
    }
    let shown = pages::shown(&pages, &sides, &wanted, &drawings);

    let selection = selected_slots(env.view, &loaded);
    let hidden = env.flags.by_side(
        Flag::Hidden,
        loaded.layout.id,
        loaded.sheet.id.index,
        canvas.scenes.all(),
    );
    let unit = ruler::unit_of(env.settings.units);
    let mut overlays = canvas.view.overlays;
    if scheme.is_some() {
        // The pattern is the cuts, the folds and where the heads point.
        for overlay in [Overlay::CutLines, Overlay::FoldLines, Overlay::Head] {
            overlays.set(overlay, true);
        }
    }
    let painter = ui.painter_at(area);
    let names = |id| pages.file_name(id);
    let paint_ctx = Ctx {
        painter: &painter,
        viewport,
        origin: area.min,
        tokens: env.tokens,
        colours: env.colours,
        overlays,
        unit,
        decimal: DecimalStyle::Point,
        texts: env.texts,
        scheme,
    };
    for index in paint_order(&sides) {
        let (panel, surface) = &sides[index];
        let Some(scene) = canvas.scenes.scene(panel.side) else {
            continue;
        };
        paint::side(
            &paint_ctx,
            &SideData {
                sheet: loaded.sheet,
                layout: Some(loaded.layout),
                surface,
                scene,
                panel: *panel,
                issues: loaded.issues,
                names: &names,
                shown: &shown[index],
                selection: &selection,
                hidden: hidden.get(&panel.side).unwrap_or(&NO_ITEMS),
            },
        );
    }

    // The dimensions of the sheet lie over the page images, under the grips.
    if canvas.view.overlays.contains(Overlay::Dimensions) {
        canvas.dimensions.paint(&paint_ctx);
    }
    // Grips of the selection and the block, then the preview of the gesture that runs.
    if matches!(env.view.tool, Tool::Select | Tool::Transform)
        && let Some((panel, _)) = sides
            .iter()
            .find(|(panel, _)| panel.side == Side::Front && !panel.faded)
        && let Some(scene) = canvas.scenes.scene(Side::Front)
    {
        let manual = matches!(loaded.layout.generator, Generator::Manual { .. });
        let slots: Vec<SlotKey> = selection
            .iter()
            .filter(|key| manual && key.side == Side::Front)
            .copied()
            .collect();
        let grid = matches!(
            loaded.layout.generator,
            Generator::StepRepeat { .. }
                | Generator::CutStack { .. }
                | Generator::NUpSequential { .. }
        )
        .then_some(scene.form)
        .flatten();
        interaction::grips(
            &paint_ctx,
            &Grips {
                panel: *panel,
                slots: &slots,
                grid,
            },
            &|key| scene.slot(key).map(|slot| slot.trim),
        );
    }
    if let Some(preview) = canvas.gestures.preview() {
        interaction::preview(
            &paint_ctx,
            &arrangement,
            preview,
            loaded.sheet.paper_rect,
            canvas.view.tools.measure_unit.unwrap_or(env.settings.units),
            &ruler::Ruler::new(loaded.sheet, env.settings.ruler_origin),
        );
    }

    if canvas.drops.files_over() {
        drops::paint_files(&paint_ctx, area);
    }
    // A press on the sheet gives it the keyboard: the arrow keys then move the selection. A
    // field that has the keyboard (the editor of a dimension that this frame opened) keeps it.
    if (response.clicked() || response.drag_started())
        && ui
            .ctx()
            .memory(egui::Memory::focused)
            .is_none_or(|id| canvas.access.owns(id))
    {
        response.request_focus();
    }
    // The nodes of the accessibility tree and the ring of the keyboard focus come last: they
    // sense nothing, and `Tab` visits them in the order they are made in. Their keys run with the
    // gestures, on the sheet only (`gestures::step` forgets the nodes in the other modes): the
    // imposition pattern, which this function draws as well, has none, or `Tab` would stop at
    // nodes that do nothing.
    if canvas.view.mode == Mode::Sheet {
        canvas.access.show(
            ui,
            &access::Tree {
                env,
                loaded: &loaded,
                sides: &sides,
                scenes: &canvas.scenes,
                labels: canvas.dimensions.labels(),
                pages: &pages,
                viewport: &viewport,
                selection: &selection,
                marks: canvas.view.overlays.contains(Overlay::Marks),
                area,
                surface: response.id,
            },
        );
    }

    if navigator_on {
        let items = navigator_items(canvas, &loaded, &sides);
        navigator::paint(ui, env.tokens, area, &viewport, arrangement.bounds, &items);
    }

    status.zoom = Some((viewport.percent() / 100.0) as f32);
    status.sheet_revision = Some(loaded.sheet_revision);
    let pointer = response.hover_pos().filter(|p| area.contains(*p));
    let mut ruler_panel = arrangement
        .panel(active)
        .or_else(|| arrangement.panels.first());
    if let Some(pointer) = pointer {
        let world = viewport.to_world(ScreenPoint::new(
            f64::from(pointer.x - area.min.x),
            f64::from(pointer.y - area.min.y),
        ));
        // With the sides next to each other the ruler is the one of the side under the pointer.
        let panel = arrangement
            .panel_at(world, loaded.sheet.paper_rect)
            .or(ruler_panel);
        if let Some(panel) = panel {
            let on_sheet: Point = panel.to_sheet(world);
            let r = ruler::Ruler::new(loaded.sheet, env.settings.ruler_origin).to_ruler(on_sheet);
            status.cursor = Some((unit.from_pt(r.x), unit.from_pt(r.y)));
            ruler_panel = Some(panel);
        }
    }
    if rulers_on && let Some(panel) = ruler_panel {
        let note = ruler::plate_unset(loaded.sheet, env.settings.ruler_origin)
            .then(|| env.texts.get("ui-ruler-plate-unset"));
        rulers::draw(&Rulers {
            painter: ui.painter(),
            area: full,
            viewport: &viewport,
            ruler: ruler::Ruler::new(loaded.sheet, env.settings.ruler_origin),
            panel: *panel,
            unit,
            pointer,
            tokens: env.tokens,
            lang: env.texts.lang(),
            note: note.as_deref(),
        });
    }
    if canvas.tiles.as_ref().is_some_and(TileService::busy) {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(50));
    }
    canvas.viewport = Some(viewport);
    status
}

#[cfg(test)]
mod tests {
    use spork_geom::Transform;

    use super::*;
    use crate::commands::WindowFacts;
    use crate::commands::keymap::{Os, Preset as KeyPreset};
    use crate::render::fake::{Fake, Log};

    fn panel(side: Side, faded: bool) -> Panel {
        Panel {
            side,
            transform: Transform::IDENTITY,
            faded,
        }
    }

    #[test]
    fn a_tile_service_that_exists_follows_the_cache_sizes_of_the_settings() {
        let dir = tempfile::tempdir().expect("dir");
        let render = Render {
            backend: Some(Arc::new(Fake(Arc::new(Log::default())))),
            cache_dir: dir.path().to_owned(),
        };
        let ctx = egui::Context::default();
        let mut settings = Settings::default();
        let mut slot = None;
        let made = tiles(&mut slot, &ctx, &render, &settings)
            .expect("a service")
            .limits();
        assert_eq!(made, limits_of(&settings));
        assert!(made.disk_mb > 0);
        // A change in the settings reaches the service of a canvas that has drawn already.
        settings.render_cache_mb = 64;
        settings.disk_cache_mb = 0;
        let changed = tiles(&mut slot, &ctx, &render, &settings)
            .expect("the same service")
            .limits();
        assert_eq!(
            changed,
            Limits {
                ram_mb: 64,
                disk_mb: 0
            }
        );
    }

    /// Draws the sheet of the booklet on workers that only log what they are asked to render,
    /// one frame every few milliseconds until `done` says enough or `wait` has passed.
    fn draw_booklet(
        canvas: &mut Canvas,
        log: &Arc<Log>,
        wait: std::time::Duration,
        done: impl Fn(&Log) -> bool,
    ) {
        use crate::design::tokens::{self, Look};

        let dir = tempfile::tempdir().expect("dir");
        let (store, view) = crate::canvas::testing::booklet();
        let render = Render {
            backend: Some(Arc::new(Fake(log.clone()))),
            cache_dir: dir.path().to_owned(),
        };
        let tokens = tokens::tokens(Look::Light, tokens::default_accent(Look::Light));
        let texts = Texts::new(spork_i18n::Lang::De);
        let colours = Colours::default();
        let settings = Settings::default();
        let state = State::default();
        let facts = Facts::from_state(&state, Some(DocId(1)), WindowFacts::default());
        let keymap = Keymap::preset(KeyPreset::Standard, Os::Linux);
        let env = Env {
            doc: DocId(1),
            texts: &texts,
            tokens: &tokens,
            store: &store,
            view: &view,
            settings: &settings,
            render: &render,
            colours: &colours,
            flags: Flags::none(),
            commands: Commands {
                facts: &facts,
                keymap: &keymap,
                state: &state,
            },
        };
        let ctx = egui::Context::default();
        crate::design::fonts::install(&ctx);
        let area = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0));
        let start = std::time::Instant::now();
        while start.elapsed() < wait {
            let raw = egui::RawInput {
                screen_rect: Some(area),
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw, |ui| {
                show(ui, &env, canvas, &mut Asks::default());
            });
            // The textures of the fonts are not uploaded in a test.
            output.textures_delta.clear();
            if done(log) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn page_images_are_asked_for_only_while_the_thumbnails_are_shown() {
        use std::time::Duration;

        use crate::canvas::window::Change;

        // With the thumbnails on, the pages on the screen are rendered.
        let log = Arc::new(Log::default());
        let mut canvas = Canvas::new();
        assert!(canvas.view.overlays.contains(Overlay::Thumbnails));
        draw_booklet(&mut canvas, &log, Duration::from_secs(5), |log| {
            !log.rendered.lock().unwrap().is_empty()
        });
        assert!(
            !log.rendered.lock().unwrap().is_empty(),
            "the pages are rendered"
        );
        assert!(canvas.tiles.is_some());

        // With them off the sheet shows wireframes: nothing is rendered, and no worker is
        // started for a service that has no use yet.
        let log = Arc::new(Log::default());
        let mut canvas = Canvas::new();
        canvas.apply(Change::Overlay(Overlay::Thumbnails));
        assert!(!canvas.view.overlays.contains(Overlay::Thumbnails));
        // The fake workers answer at once, so a request would show within these frames.
        draw_booklet(&mut canvas, &log, Duration::from_millis(250), |_| false);
        assert!(
            log.rendered.lock().unwrap().is_empty(),
            "no page is rendered"
        );
        assert_eq!(log.started.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert!(canvas.tiles.is_none(), "no service is made for images");
    }

    #[test]
    fn the_selection_is_zoomed_to_where_the_panel_of_its_side_shows_it() {
        let (store, view) = crate::canvas::testing::store_of("booklet-saddle-16");
        let loaded = scenes::load(&store, &view).unwrap();
        let mut canvas = Canvas::new();
        canvas.scenes.update(&loaded);
        // The back lies beside the front, so its slots are not where their sheet coordinates say.
        let arrangement = Arrangement::new(
            loaded.sheet.paper_rect,
            loaded.sheet.work_style,
            true,
            SideMode::SideBySide,
            ScreenSize::new(800.0, 600.0),
            MARGIN,
        );
        let key = canvas.scenes.scene(Side::Back).unwrap().slots[0].key;
        let selected = selection_in_world(&canvas, Side::Back, &arrangement, &[key]);
        let back = arrangement.panel(Side::Back).expect("the back");
        let back_paper = back.transform.apply_rect(loaded.sheet.paper_rect);
        assert_eq!(selected.len(), 1);
        assert!(
            back_paper.contains_rect(selected[0]),
            "{:?} is not on {back_paper:?}",
            selected[0]
        );
        let front = arrangement.panel(Side::Front).expect("the front");
        let front_paper = front.transform.apply_rect(loaded.sheet.paper_rect);
        assert!(!front_paper.contains_rect(selected[0]));
    }

    #[test]
    fn a_selected_mark_is_zoomed_to_where_the_panel_of_its_side_shows_it() {
        let (store, view) = crate::canvas::testing::store_of("marks-custom");
        let loaded = scenes::load(&store, &view).unwrap();
        let arrangement = Arrangement::new(
            loaded.sheet.paper_rect,
            loaded.sheet.work_style,
            false,
            SideMode::SideBySide,
            ScreenSize::new(800.0, 600.0),
            MARGIN,
        );
        let (id, bounds) = loaded
            .sheet
            .front
            .marks
            .iter()
            .find_map(|placed| match (&placed.origin, placed.bounds) {
                (MarkOrigin::Instance { id, .. }, Some(bounds)) => Some((*id, bounds)),
                _ => None,
            })
            .expect("a placed mark");
        let found = marks_in_world(loaded.sheet, &arrangement, &[id]);
        assert!(!found.is_empty());
        let front = arrangement.panel(Side::Front).expect("the front");
        assert!(found.contains(&world_rect(front, bounds)));
        // A mark that is not selected does not count, and the selection of the view is read.
        assert!(marks_in_world(loaded.sheet, &arrangement, &[]).is_empty());
        let mut view = view;
        view.selection = vec![SelectionItem::Mark {
            layout: loaded.layout.id,
            id,
        }];
        assert_eq!(selected_marks(&view, &loaded), [id]);
        // Fitted to the mark, the view is closer than the fit to the whole sheet.
        let mut whole = Viewport::new(ScreenSize::new(800.0, 600.0));
        zoom(&mut whole, Zoom::Fit, &arrangement, &[]);
        let mut near = Viewport::new(ScreenSize::new(800.0, 600.0));
        zoom(&mut near, Zoom::Selection, &arrangement, &found);
        assert!(near.zoom > whole.zoom, "{} {}", near.zoom, whole.zoom);
    }

    #[test]
    fn the_faint_back_is_painted_over_the_front() {
        let (store, view) = crate::canvas::testing::store_of("booklet-saddle-16");
        let loaded = scenes::load(&store, &view).unwrap();
        let surface = &loaded.sheet.front;
        // The arrangement lists the faint back first, as the side under the front.
        let see_through = [
            (panel(Side::Back, true), surface),
            (panel(Side::Front, false), surface),
        ];
        assert_eq!(paint_order(&see_through), [1, 0]);
        // Sides that are not faint keep their order.
        let beside = [
            (panel(Side::Front, false), surface),
            (panel(Side::Back, false), surface),
        ];
        assert_eq!(paint_order(&beside), [0, 1]);
    }

    #[test]
    fn the_half_of_an_image_fills_its_rectangle_and_the_whole_image_reaches_beyond_it() {
        let screen = egui::Rect::from_min_size(Pos2::new(10.0, 20.0), egui::vec2(100.0, 200.0));
        let half = |x0, x1| {
            whole_of(
                screen,
                Region {
                    x0,
                    y0: 0.0,
                    x1,
                    y1: 1.0,
                },
            )
        };
        // The whole image of a page is the page itself.
        assert_eq!(half(0.0, 1.0), screen);
        // The left half: the image goes on to the right of the rectangle, twice as wide.
        assert_eq!(
            half(0.0, 0.5),
            egui::Rect::from_min_size(Pos2::new(10.0, 20.0), egui::vec2(200.0, 200.0))
        );
        // The right half: the image starts a rectangle's width to the left.
        assert_eq!(
            half(0.5, 1.0),
            egui::Rect::from_min_size(Pos2::new(-90.0, 20.0), egui::vec2(200.0, 200.0))
        );
    }
}
