// SPDX-License-Identifier: GPL-3.0-or-later

//! Slint prototype of the M1 toolkit spike. The UI is in `ui/*.slint`; this file connects it
//! to the shared `spike-core` (session, commands, units, thumbnails, measurements).
//!
//! Slint keeps one copy of every global per window. The `Ui` global therefore carries the
//! per-window view state (camera) and a mirror of the session; [`App::refresh`] copies the
//! session into every open window.

mod gl;
pub mod texts;

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use slint::{
    ComponentHandle, Global, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString,
    VecModel,
};
use spike_core::commands::{self, Action, Command, Panel};
use spike_core::config::Config;
use spike_core::measure::{self, Benchmark, Pose, Report};
use spike_core::session::{PLACEMENTS, Session, Theme as SessionTheme};
use spike_core::sheet::{self, Layout, Rect};
use spike_core::thumbs::{self, Event};
use spike_core::units::{self, PT_PER_MM, Unit};

#[allow(
    unused_qualifications,
    missing_debug_implementations,
    clippy::all,
    clippy::pedantic
)]
mod generated {
    slint::include_modules!();
}
pub use generated::*;

/// Logical pixels per point at 100 % zoom (96 dpi).
const PX_PER_PT_100: f64 = 96.0 / 72.0;
/// Space around the sheet in "fit" in logical pixels.
const FIT_MARGIN_PX: f64 = 24.0;

thread_local! {
    static APP: RefCell<Weak<App>> = const { RefCell::new(Weak::new()) };
}

fn with_app(f: impl FnOnce(&Rc<App>)) {
    if let Some(app) = APP.with(|a| a.borrow().upgrade()) {
        f(&app);
    }
}

/// Runs `$body` once per open window with `$w` bound to it.
macro_rules! each_window {
    ($app:expr, $w:ident => $body:block) => {{
        {
            let $w = &$app.main;
            $body
        }
        if let Some($w) = $app.second.borrow().as_ref() {
            $body
        }
    }};
}

/// Scale state of one window: the monitor scale the system set and the factor last set
/// from it.
#[derive(Debug, Clone, Copy)]
struct WindowScale {
    base: f32,
    applied: f32,
}

/// Sets `window` to its monitor scale × `percent` %. If the factor differs from the one
/// set last time, the system changed it (other monitor, display settings) and it becomes
/// the new monitor scale. Hidden windows are skipped: before `show()` their factor is not
/// the monitor's yet.
fn scale_window(window: &slint::Window, state: &Cell<Option<WindowScale>>, percent: u16) {
    if !window.is_visible() {
        return;
    }
    let current = window.scale_factor();
    let base = match state.get() {
        Some(last) if (current - last.applied).abs() <= 1e-3 => last.base,
        _ => current,
    };
    let target = base * f32::from(percent) / 100.0;
    if (current - target).abs() > 1e-3 {
        window.dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
            scale_factor: target,
        });
    }
    state.set(Some(WindowScale {
        base,
        applied: target,
    }));
}

/// Connects the callbacks of `Ui` of `window` (a `MainWindow` or `SecondWindow`) to the app.
fn wire<C: ComponentHandle + 'static>(app: &Rc<App>, window: &C)
where
    for<'a> Ui<'a>: Global<'a, C>,
{
    let ui = window.global::<Ui>();
    let weak_app = Rc::downgrade(app);
    macro_rules! on {
        ($method:ident, |$a:ident $(, $p:ident)*| $body:expr) => {{
            let weak_app = weak_app.clone();
            ui.$method(move |$($p),*| {
                if let Some($a) = weak_app.upgrade() {
                    $body
                }
            });
        }};
        ($method:ident, window |$a:ident, $w:ident $(, $p:ident)*| $body:expr) => {{
            let weak_app = weak_app.clone();
            let weak_window = window.as_weak();
            ui.$method(move |$($p),*| {
                if let (Some($a), Some($w)) = (weak_app.upgrade(), weak_window.upgrade()) {
                    $body
                }
            });
        }};
    }
    on!(on_select, |a, i| a.select(usize::try_from(i).ok()));
    on!(on_select_step, |a, step| a
        .session
        .select_step(step as isize));
    on!(on_select_none, |a| a.select(None));
    on!(on_cell_clicked, |a, x, y| a
        .click_sheet(f64::from(x), f64::from(y)));
    on!(on_gutter_commit, |a, text| a.commit_gutter(text.as_str()));
    on!(on_gutter_revert, |a| a.revert_gutter());
    on!(on_set_scale, |a, pct| a
        .set_scale(u16::try_from(pct).unwrap_or(100)));
    on!(on_toggle_theme, |a| a.execute(Action::ToggleTheme));
    on!(on_toggle_panel, |a, i| a.toggle_panel(i));
    on!(on_open_palette, |a| a.open_palette());
    on!(on_close_palette, |a| a.close_palette());
    on!(on_palette_query, |a, q| a.palette_query(q.as_str()));
    on!(on_palette_run, |a, i| a
        .palette_run(usize::try_from(i).unwrap_or(usize::MAX)));
    on!(on_start_benchmark, |a| a.start_benchmark());
    on!(on_zoom_fit, window | a, w | a.fit_camera(&w));
    on!(on_zoom_100, window | a, w | a.zoom_100(&w));
    on!(
        on_resized,
        window | a,
        w | {
            if w.global::<Ui>().get_fit_mode() {
                a.fit_camera(&w);
            }
        }
    );
}

/// A thumbnail that arrived: the image is created once and cloned (cheaply) into models.
#[derive(Clone)]
struct Thumb {
    image: Image,
    width: u32,
    height: u32,
    page: u32,
}

#[derive(Default)]
struct Progress {
    pages: u32,
    loaded: usize,
    finished: bool,
    failed: bool,
}

/// The application: windows, shared models and session link.
pub struct App {
    config: Config,
    session: Session,
    main: MainWindow,
    second: RefCell<Option<SecondWindow>>,
    cells: Rc<VecModel<CellData>>,
    rows: Rc<VecModel<SharedString>>,
    palette_items: Rc<VecModel<PaletteRow>>,
    palette_hits: RefCell<Vec<&'static Command>>,
    thumbs: RefCell<Vec<Option<Thumb>>>,
    layout: RefCell<Layout>,
    shown_revision: Cell<u64>,
    shown_gutter: Cell<f64>,
    panels: Cell<[bool; 3]>,
    receiver: RefCell<Option<Receiver<Event>>>,
    progress: RefCell<Progress>,
    report: RefCell<Report>,
    bench: RefCell<Option<Benchmark>>,
    bench_requested: Cell<bool>,
    pending: Cell<Option<BenchStep>>,
    pending_first: Cell<bool>,
    pending_all: Cell<bool>,
    main_scale: Cell<Option<WindowScale>>,
    second_scale: Cell<Option<WindowScale>>,
    timers: RefCell<Vec<slint::Timer>>,
    exit_code: Cell<u8>,
}

#[derive(Clone, Copy)]
enum BenchStep {
    Pose(Pose),
    Done(measure::FrameStats),
}

impl std::fmt::Debug for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App")
            .field("session", &self.session)
            .finish_non_exhaustive()
    }
}

impl App {
    /// Creates the main window on `session`. No thumbnail loader is started; see
    /// [`App::start_loader`] and [`App::handle_event`].
    ///
    /// # Errors
    /// If Slint cannot create the window.
    pub fn new(session: Session, config: Config) -> Result<Rc<Self>, slint::PlatformError> {
        let main = MainWindow::new()?;
        let layout = sheet::layout(session.snapshot().gutter_pt);
        let app = Rc::new(Self {
            config,
            session,
            main,
            second: RefCell::new(None),
            cells: Rc::new(VecModel::default()),
            rows: Rc::new(VecModel::default()),
            palette_items: Rc::new(VecModel::default()),
            palette_hits: RefCell::new(Vec::new()),
            thumbs: RefCell::new(vec![None; PLACEMENTS]),
            layout: RefCell::new(layout),
            shown_revision: Cell::new(u64::MAX),
            shown_gutter: Cell::new(f64::NAN),
            panels: Cell::new([true; 3]),
            receiver: RefCell::new(None),
            progress: RefCell::new(Progress::default()),
            report: RefCell::new(Report {
                toolkit: "slint",
                scale_factor: 1.0,
                ..Report::default()
            }),
            bench: RefCell::new(None),
            bench_requested: Cell::new(false),
            pending: Cell::new(None),
            pending_first: Cell::new(false),
            pending_all: Cell::new(false),
            main_scale: Cell::new(None),
            second_scale: Cell::new(None),
            timers: RefCell::new(Vec::new()),
            exit_code: Cell::new(0),
        });
        APP.with(|a| *a.borrow_mut() = Rc::downgrade(&app));
        for slot in 0..PLACEMENTS {
            app.cells.push(app.cell_data(slot));
            app.rows
                .push(texts::page_row(slot, u32::try_from(slot).unwrap_or(0)).into());
        }
        app.bind_models(&app.main);
        wire(&app, &app.main);
        let weak = Rc::downgrade(&app);
        app.main.window().on_close_requested(move || {
            if weak.upgrade().is_some() {
                let _ = slint::quit_event_loop();
            }
            slint::CloseRequestResponse::HideWindow
        });
        app.main
            .global::<Ui>()
            .set_status(texts::STATUS_STARTING.into());
        let weak = Rc::downgrade(&app);
        app.session.subscribe(|| {
            let _ = slint::invoke_from_event_loop(|| with_app(|a| a.refresh()));
        });
        drop(weak);
        app.refresh();
        app.refresh_report_text();
        Ok(app)
    }

    /// The main window.
    #[must_use]
    pub fn main_window(&self) -> &MainWindow {
        &self.main
    }

    /// The second window, if it was opened.
    #[must_use]
    pub fn second_window(&self) -> Option<SecondWindow> {
        self.second
            .borrow()
            .as_ref()
            .map(ComponentHandle::clone_strong)
    }

    /// The shared session.
    #[must_use]
    pub fn session(&self) -> &Session {
        &self.session
    }

    /// Starts the thumbnail loader. Its `notify` closure wakes the event loop, which then
    /// drains the channel.
    pub fn start_loader(&self) {
        let rx = thumbs::load(
            self.config.sources.clone(),
            self.config.count,
            self.config.edge,
            || {
                let _ = slint::invoke_from_event_loop(|| with_app(|a| a.drain_loader()));
            },
        );
        *self.receiver.borrow_mut() = Some(rx);
    }

    fn bind_models(&self, window: &impl BindModels) {
        window.bind(self);
    }

    // ----- loader -------------------------------------------------------------------------

    fn drain_loader(&self) {
        loop {
            let event = {
                let receiver = self.receiver.borrow();
                match receiver.as_ref().map(Receiver::try_recv) {
                    Some(Ok(event)) => event,
                    Some(Err(TryRecvError::Empty | TryRecvError::Disconnected)) | None => break,
                }
            };
            self.handle_event(event);
        }
    }

    /// Applies one loader event (also used by tests to inject thumbnails).
    pub fn handle_event(&self, event: Event) {
        match event {
            Event::Opened { pages, at } => {
                self.report.borrow_mut().worker_ready = Some(at);
                self.progress.borrow_mut().pages = pages;
                self.set_status(&texts::status_loading(0, PLACEMENTS));
            }
            Event::Thumb {
                slot, page, image, ..
            } => {
                if slot >= PLACEMENTS || image.width == 0 || image.height == 0 {
                    return;
                }
                let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                    &image.rgba,
                    image.width,
                    image.height,
                );
                self.thumbs.borrow_mut()[slot] = Some(Thumb {
                    image: Image::from_rgba8(buffer),
                    width: image.width,
                    height: image.height,
                    page,
                });
                self.cells.set_row_data(slot, self.cell_data(slot));
                self.rows
                    .set_row_data(slot, texts::page_row(slot, page).into());
                let loaded = {
                    let mut progress = self.progress.borrow_mut();
                    progress.loaded += 1;
                    progress.loaded
                };
                {
                    let report = self.report.borrow();
                    if report.first_image.is_none() {
                        self.pending_first.set(true);
                    }
                    if loaded == self.config.count && report.all_images.is_none() {
                        self.pending_all.set(true);
                    }
                }
                self.set_status(&texts::status_loading(loaded, self.config.count));
                self.refresh_selection_lines();
            }
            Event::Finished { .. } => {
                self.progress.borrow_mut().finished = true;
                self.set_status(&texts::status_ready(self.config.count));
                self.maybe_auto_benchmark();
            }
            Event::Failed(message) => {
                self.progress.borrow_mut().failed = true;
                self.report.borrow_mut().loader_error = Some(message.clone());
                self.set_status(&texts::status_failed(&message));
                self.refresh_report_text();
                self.maybe_auto_benchmark();
            }
        }
    }

    fn set_status(&self, text: &str) {
        each_window!(self, w => {
            w.global::<Ui>().set_status(text.into());
        });
    }

    // ----- models -------------------------------------------------------------------------

    fn cell_data(&self, slot: usize) -> CellData {
        let layout = self.layout.borrow();
        let cell = layout.cells[slot];
        let thumb = self.thumbs.borrow().get(slot).cloned().flatten();
        let page = thumb
            .as_ref()
            .map_or(u32::try_from(slot).unwrap_or(0), |t| t.page);
        let (fit, image, has_image) = match thumb {
            Some(t) => (
                cell.fit(f64::from(t.width), f64::from(t.height)),
                t.image,
                true,
            ),
            None => (cell, Image::default(), false),
        };
        CellData {
            x: cell.x as f32,
            y: cell.y as f32,
            w: cell.w as f32,
            h: cell.h as f32,
            ix: fit.x as f32,
            iy: fit.y as f32,
            iw: fit.w as f32,
            ih: fit.h as f32,
            image,
            has_image,
            label: texts::cell_label(slot).into(),
            placeholder: texts::placeholder(page).into(),
        }
    }

    // ----- session ------------------------------------------------------------------------

    /// Copies the session into every window. Cheap when nothing changed.
    pub fn refresh(&self) {
        let state = self.session.snapshot();
        if state.revision == self.shown_revision.get() {
            return;
        }
        self.shown_revision.set(state.revision);
        let gutter_changed = (state.gutter_pt - self.shown_gutter.get()).abs() > 1e-9
            || self.shown_gutter.get().is_nan();
        if gutter_changed {
            self.shown_gutter.set(state.gutter_pt);
            *self.layout.borrow_mut() = sheet::layout(state.gutter_pt);
            for slot in 0..PLACEMENTS {
                self.cells.set_row_data(slot, self.cell_data(slot));
            }
        }
        let sheet_rect = self.layout.borrow().sheet;
        let selected = state.selected;
        let page = selected.and_then(|i| self.thumbs.borrow()[i].as_ref().map(|t| t.page));
        let gutter_text = units::format_length(state.gutter_pt, Unit::Mm);
        let panels = self.panels.get();
        each_window!(self, w => {
            let ui = w.global::<Ui>();
            w.global::<Theme>().set_dark(state.theme == SessionTheme::Dark);
            ui.set_selected(selected.map_or(-1, |i| i as i32));
            ui.set_ui_scale(i32::from(state.ui_scale));
            ui.set_sheet_w(sheet_rect.w as f32);
            ui.set_sheet_h(sheet_rect.h as f32);
            ui.set_path_line(texts::path_line(selected).into());
            ui.set_selected_line(texts::selected_line(selected, page).into());
            if gutter_changed {
                ui.set_gutter_text(gutter_text.clone().into());
                ui.set_gutter_token(ui.get_gutter_token() + 1);
                ui.set_gutter_error("".into());
            }
            ui.set_show_pages(panels[0]);
            ui.set_show_sheet(panels[1]);
            ui.set_show_inspector(panels[2]);
        });
        self.apply_scale();
        if gutter_changed {
            each_window!(self, w => {
                if w.global::<Ui>().get_fit_mode() {
                    self.fit_camera(w);
                }
            });
        }
    }

    fn refresh_selection_lines(&self) {
        let selected = self.session.snapshot().selected;
        let page = selected.and_then(|i| self.thumbs.borrow()[i].as_ref().map(|t| t.page));
        each_window!(self, w => {
            w.global::<Ui>().set_selected_line(texts::selected_line(selected, page).into());
        });
    }

    fn select(&self, selected: Option<usize>) {
        let selected = selected.filter(|&i| i < PLACEMENTS);
        self.session.update(|s| s.selected = selected);
        self.refresh();
    }

    fn click_sheet(&self, x: f64, y: f64) {
        let hit = self.layout.borrow().hit(x, y);
        self.select(hit);
    }

    fn set_scale(&self, percent: u16) {
        self.session
            .update(|s| s.ui_scale = percent.clamp(100, 200));
        self.refresh();
    }

    /// Sets the logical scale factor of every shown window to its own monitor scale × the
    /// UI scale (see [`scale_window`]). A window moved to another monitor gets the UI
    /// scale on top of the new monitor scale at the next refresh.
    fn apply_scale(&self) {
        let percent = self.session.snapshot().ui_scale;
        scale_window(self.main.window(), &self.main_scale, percent);
        if let Some(second) = self.second.borrow().as_ref() {
            scale_window(second.window(), &self.second_scale, percent);
        }
        self.report.borrow_mut().scale_factor = self.main.window().scale_factor();
    }

    fn commit_gutter(&self, text: &str) {
        let points = match units::eval_length(text, Unit::Mm) {
            Ok(points) if (0.0..=sheet::MAX_GUTTER_MM * PT_PER_MM + 1e-9).contains(&points) => {
                points
            }
            Ok(_) => return self.show_gutter_error(texts::GUTTER_RANGE),
            Err(error) => return self.show_gutter_error(&error.to_string()),
        };
        self.session.update(|s| s.gutter_pt = points);
        self.refresh();
        // Show the formatted value even if nothing changed (e.g. "5" -> "5 mm").
        self.adopt_gutter_text(true);
    }

    /// Shows `message` below the gutter field; the session and the typed text stay.
    fn show_gutter_error(&self, message: &str) {
        each_window!(self, w => {
            w.global::<Ui>().set_gutter_error(message.into());
        });
    }

    fn revert_gutter(&self) {
        self.adopt_gutter_text(true);
    }

    fn adopt_gutter_text(&self, force: bool) {
        let text = units::format_length(self.session.snapshot().gutter_pt, Unit::Mm);
        each_window!(self, w => {
            let ui = w.global::<Ui>();
            if force || ui.get_gutter_text() != text.as_str() {
                ui.set_gutter_text(text.clone().into());
                ui.set_gutter_token(ui.get_gutter_token() + 1);
            }
            ui.set_gutter_error("".into());
        });
    }

    // ----- panels, palette, commands -----------------------------------------------------

    fn toggle_panel(&self, index: i32) {
        let mut panels = self.panels.get();
        if let Some(flag) = usize::try_from(index).ok().and_then(|i| panels.get_mut(i)) {
            *flag = !*flag;
        }
        self.panels.set(panels);
        let ui = self.main.global::<Ui>();
        ui.set_show_pages(panels[0]);
        ui.set_show_sheet(panels[1]);
        ui.set_show_inspector(panels[2]);
    }

    fn show_panel(&self, panel: Panel) {
        let index = Panel::ALL.iter().position(|&p| p == panel).unwrap_or(0);
        let mut panels = self.panels.get();
        panels[index] = true;
        self.panels.set(panels);
        let ui = self.main.global::<Ui>();
        ui.set_show_pages(panels[0]);
        ui.set_show_sheet(panels[1]);
        ui.set_show_inspector(panels[2]);
    }

    fn open_palette(&self) {
        self.palette_query("");
        let ui = self.main.global::<Ui>();
        ui.set_palette_open(true);
    }

    fn close_palette(&self) {
        self.main.global::<Ui>().set_palette_open(false);
        self.main.invoke_focus_root();
    }

    fn palette_query(&self, query: &str) {
        let hits = commands::search(query);
        self.palette_items.set_vec(
            hits.iter()
                .map(|c| PaletteRow {
                    title: c.title.into(),
                    shortcut: c.shortcut.unwrap_or("").into(),
                })
                .collect::<Vec<_>>(),
        );
        *self.palette_hits.borrow_mut() = hits;
        self.main.global::<Ui>().set_palette_index(0);
    }

    fn palette_run(&self, index: usize) {
        let hit = self.palette_hits.borrow().get(index).copied();
        if let Some(command) = hit {
            self.close_palette();
            self.execute(command.action);
        }
    }

    /// Executes a command.
    pub fn execute(&self, action: Action) {
        match action {
            Action::ZoomFit => self.fit_camera(&self.main),
            Action::Zoom100 => self.zoom_100(&self.main),
            Action::SelectNext => self.session.select_step(1),
            Action::SelectPrevious => self.session.select_step(-1),
            Action::SelectNone => self.select(None),
            Action::OpenSecondWindow => self.open_second_window(),
            Action::FocusGutter => {
                self.show_panel(Panel::Inspector);
                self.main.invoke_focus_gutter();
            }
            Action::ToggleTheme => self.session.update(|s| {
                s.theme = match s.theme {
                    SessionTheme::Dark => SessionTheme::Light,
                    SessionTheme::Light => SessionTheme::Dark,
                };
            }),
            Action::UiScale(percent) => self
                .session
                .update(|s| s.ui_scale = percent.clamp(100, 200)),
            Action::StartBenchmark => self.start_benchmark(),
            Action::TogglePanel(panel) => {
                let index = Panel::ALL.iter().position(|&p| p == panel).unwrap_or(0);
                self.toggle_panel(i32::try_from(index).unwrap_or(0));
            }
        }
        self.refresh();
    }

    fn open_second_window(&self) {
        let existing = self.second.borrow().is_some();
        if !existing {
            let Ok(window) = SecondWindow::new() else {
                self.set_status("Zweites Fenster konnte nicht geöffnet werden");
                return;
            };
            if let Some(app) = APP.with(|a| a.borrow().upgrade()) {
                wire(&app, &window);
            }
            window.bind(self);
            *self.second.borrow_mut() = Some(window);
            self.second_scale.set(None);
            // Bring the new window up to date (selection, theme, sheet size, gutter).
            self.shown_revision.set(u64::MAX);
            self.shown_gutter.set(f64::NAN);
            self.refresh();
            self.set_status(self.main.global::<Ui>().get_status().as_ref());
        }
        if let Some(window) = self.second.borrow().as_ref() {
            let _ = window.show();
        }
        // The monitor scale is known only once the window is shown.
        self.apply_scale();
    }

    // ----- camera -------------------------------------------------------------------------

    fn canvas<C: ComponentHandle>(c: &C) -> (f64, f64)
    where
        for<'a> Ui<'a>: Global<'a, C>,
    {
        let ui = c.global::<Ui>();
        (f64::from(ui.get_canvas_w()), f64::from(ui.get_canvas_h()))
    }

    fn fit_zoom(&self, cw: f64, ch: f64) -> f64 {
        let sheet: Rect = self.layout.borrow().sheet;
        ((cw - 2.0 * FIT_MARGIN_PX) / sheet.w)
            .min((ch - 2.0 * FIT_MARGIN_PX) / sheet.h)
            .max(0.001)
    }

    /// "Fit": the whole sheet visible with a small margin.
    fn fit_camera<C: ComponentHandle>(&self, c: &C)
    where
        for<'a> Ui<'a>: Global<'a, C>,
    {
        let (cw, ch) = Self::canvas(c);
        if cw < 1.0 || ch < 1.0 {
            return;
        }
        let sheet = self.layout.borrow().sheet;
        let zoom = self.fit_zoom(cw, ch);
        let ui = c.global::<Ui>();
        ui.set_zoom(zoom as f32);
        ui.set_pan_x(((cw - sheet.w * zoom) / 2.0) as f32);
        ui.set_pan_y(((ch - sheet.h * zoom) / 2.0) as f32);
        ui.set_fit_mode(true);
    }

    /// 100 %: 1 pt is 96/72 logical pixels, around the centre of the view.
    fn zoom_100<C: ComponentHandle>(&self, c: &C)
    where
        for<'a> Ui<'a>: Global<'a, C>,
    {
        let (cw, ch) = Self::canvas(c);
        let ui = c.global::<Ui>();
        let old = f64::from(ui.get_zoom()).max(1e-6);
        let ratio = PX_PER_PT_100 / old;
        let pan_x = f64::from(ui.get_pan_x());
        let pan_y = f64::from(ui.get_pan_y());
        ui.set_pan_x((cw / 2.0 - (cw / 2.0 - pan_x) * ratio) as f32);
        ui.set_pan_y((ch / 2.0 - (ch / 2.0 - pan_y) * ratio) as f32);
        ui.set_zoom(PX_PER_PT_100 as f32);
        ui.set_fit_mode(false);
    }

    fn apply_pose(&self, pose: Pose) {
        let (cw, ch) = Self::canvas(&self.main);
        let sheet = self.layout.borrow().sheet;
        let zoom = self.fit_zoom(cw, ch) * pose.zoom;
        let ui = self.main.global::<Ui>();
        ui.set_zoom(zoom as f32);
        ui.set_pan_x((cw / 2.0 - pose.center.0 * sheet.w * zoom) as f32);
        ui.set_pan_y((ch / 2.0 - pose.center.1 * sheet.h * zoom) as f32);
        ui.set_fit_mode(false);
    }

    // ----- measurement --------------------------------------------------------------------

    /// Shows the report in the inspector after the current frame; properties should not
    /// change while a frame is being drawn.
    fn refresh_report_later() {
        let _ = slint::invoke_from_event_loop(|| with_app(|a| a.refresh_report_text()));
    }

    fn refresh_report_text(&self) {
        let text = self.report.borrow().to_string();
        each_window!(self, w => {
            w.global::<Ui>().set_report_text(text.trim_end().into());
        });
    }

    /// A copy of the current report.
    #[must_use]
    pub fn report(&self) -> Report {
        self.report.borrow().clone()
    }

    fn maybe_auto_benchmark(&self) {
        if self.config.bench {
            self.start_benchmark();
        }
    }

    /// Starts the pan/zoom drive; one step per presented frame of the main window.
    pub fn start_benchmark(&self) {
        if self.bench.borrow().is_some() {
            return;
        }
        self.bench_requested.set(true);
        *self.bench.borrow_mut() = Some(Benchmark::new(self.config.bench_seconds));
        self.set_status(texts::STATUS_MEASURING);
        self.main.global::<Ui>().set_benchmark_running(true);
        self.main.window().request_redraw();
    }

    fn bench_tick(&self) {
        match self.pending.take() {
            Some(BenchStep::Pose(pose)) => {
                self.apply_pose(pose);
                self.main.window().request_redraw();
            }
            Some(BenchStep::Done(stats)) => self.finish_benchmark(stats),
            None => {}
        }
    }

    fn finish_benchmark(&self, stats: measure::FrameStats) {
        *self.bench.borrow_mut() = None;
        self.main.global::<Ui>().set_benchmark_running(false);
        {
            let mut report = self.report.borrow_mut();
            report.frames = Some(stats);
            report.scale_factor = self.main.window().scale_factor();
        }
        self.refresh_report_text();
        self.fit_camera(&self.main);
        let status = self.progress.borrow();
        let text = if status.failed {
            texts::status_failed(self.report.borrow().loader_error.as_deref().unwrap_or(""))
        } else {
            texts::status_ready(self.config.count)
        };
        drop(status);
        self.set_status(&text);
        if self.config.bench {
            let report = self.report();
            println!("{report}");
            println!("{}", report.result_line());
            use std::io::Write;
            let _ = std::io::stdout().flush();
            let _ = slint::quit_event_loop();
        }
    }

    /// Called from the rendering notifier of the main window.
    fn on_render(&self, state: &slint::RenderingState, api: &slint::GraphicsAPI<'_>) {
        match state {
            slint::RenderingState::RenderingSetup => {
                let renderer = match api {
                    slint::GraphicsAPI::NativeOpenGL { get_proc_address } => {
                        format!("Slint femtovg · {}", gl::describe(get_proc_address))
                    }
                    _ => "Slint femtovg · unbekannte Grafik-API".to_owned(),
                };
                self.report.borrow_mut().renderer = renderer;
                self.report.borrow_mut().scale_factor = self.main.window().scale_factor();
                Self::refresh_report_later();
            }
            slint::RenderingState::AfterRendering => {
                // Frame N has been drawn (the swap follows right after this call).
                let mut changed = false;
                if self.report.borrow().first_frame.is_none() {
                    self.report.borrow_mut().first_frame = Some(measure::since_start());
                    changed = true;
                }
                if self.pending_first.replace(false) {
                    self.report.borrow_mut().first_image = Some(measure::since_start());
                    changed = true;
                }
                if self.pending_all.replace(false) {
                    self.report.borrow_mut().all_images = Some(measure::since_start());
                    changed = true;
                }
                if changed {
                    Self::refresh_report_later();
                }
                let step = self.bench.borrow_mut().as_mut().map(|b| {
                    b.frame()
                        .map(BenchStep::Pose)
                        .unwrap_or_else(|| BenchStep::Done(b.stats()))
                });
                if let Some(step) = step {
                    self.pending.set(Some(step));
                    let _ = slint::invoke_from_event_loop(|| with_app(|a| a.bench_tick()));
                }
            }
            _ => {}
        }
    }

    // ----- life cycle ---------------------------------------------------------------------

    /// Shows the main window and installs the rendering notifier.
    ///
    /// # Errors
    /// If the window cannot be shown.
    pub fn show(self: &Rc<Self>) -> Result<(), slint::PlatformError> {
        let weak = Rc::downgrade(self);
        // Unsupported by the headless test platform; only the measurement needs it.
        let _ = self
            .main
            .window()
            .set_rendering_notifier(move |state, api| {
                if let Some(app) = weak.upgrade() {
                    app.on_render(&state, api);
                }
            });
        self.main.show()?;
        self.apply_scale();
        Ok(())
    }

    /// Applies a comma separated list of demo steps (screenshots): `light`, `scale150`,
    /// `scale200`, `palette`, `second`, `error`, `hide-pages`.
    pub fn apply_demo(self: &Rc<Self>, demo: &str) {
        for step in demo.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            match step {
                "light" => self.execute(Action::ToggleTheme),
                "scale150" => self.execute(Action::UiScale(150)),
                "scale200" => self.execute(Action::UiScale(200)),
                "second" => self.execute(Action::OpenSecondWindow),
                "palette" => {
                    self.open_palette();
                    self.palette_query("bund");
                    let weak = Rc::downgrade(self);
                    let timer = slint::Timer::default();
                    timer.start(
                        slint::TimerMode::SingleShot,
                        Duration::from_millis(300),
                        move || {
                            if let Some(app) = weak.upgrade() {
                                app.main.global::<Ui>().set_palette_index(0);
                            }
                        },
                    );
                    self.timers.borrow_mut().push(timer);
                }
                "error" => {
                    self.execute(Action::FocusGutter);
                    self.commit_gutter("2 furlong");
                }
                "hide-pages" => self.execute(Action::TogglePanel(Panel::Pages)),
                _ => {}
            }
        }
    }
}

/// Binds the shared models to a window's `Ui` global.
trait BindModels {
    fn bind(&self, app: &App);
}

macro_rules! impl_bind {
    ($($window:ty),*) => {$(
        impl BindModels for $window {
            fn bind(&self, app: &App) {
                let ui = self.global::<Ui>();
                ui.set_cells(ModelRc::from(app.cells.clone()));
                ui.set_page_rows(ModelRc::from(app.rows.clone()));
                ui.set_palette_items(ModelRc::from(app.palette_items.clone()));
            }
        }
    )*};
}
impl_bind!(MainWindow, SecondWindow);

/// Runs the application until the main window closes (or the benchmark ends).
///
/// # Errors
/// If a window cannot be created.
pub fn run(config: Config, demo: &str) -> Result<u8, String> {
    let bench = config.bench;
    if bench {
        // Hard limit of the benchmark mode.
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(90));
            eprintln!("Zeitlimit von 90 s überschritten");
            std::process::exit(2);
        });
    }
    let session = Session::new();
    let app = App::new(session, config).map_err(|e| e.to_string())?;
    app.show().map_err(|e| e.to_string())?;
    app.apply_demo(demo);
    app.start_loader();
    let timer = slint::Timer::default();
    if bench {
        // Start after at most 15 s even if the loader has not finished.
        let weak = Rc::downgrade(&app);
        timer.start(
            slint::TimerMode::SingleShot,
            Duration::from_secs(15),
            move || {
                if let Some(app) = weak.upgrade() {
                    app.start_benchmark();
                }
            },
        );
    }
    slint::run_event_loop_until_quit().map_err(|e| e.to_string())?;
    drop(timer);
    Ok(app.exit_code.get())
}
