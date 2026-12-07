// SPDX-License-Identifier: GPL-3.0-or-later

//! The application shell: top bar, docked panels, palette, second window, benchmark.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use egui::{
    Context, Id, Key, Modifiers, RichText, Role, ScrollArea, Ui, UiBuilder, ViewportBuilder,
    ViewportCommand, ViewportId, WidgetInfo,
};
use egui_dock::{DockArea, DockState, NodeIndex, Style, TabViewer};
use spike_core::commands::{Action, Panel};
use spike_core::measure::{Benchmark, Pose, Report, since_start};
use spike_core::session::{PLACEMENTS, Session, Theme};
use spike_core::thumbs;

use crate::camera::Camera;
use crate::number_field::NumberField;
use crate::palette::Palette;
use crate::sheet_view::{self, Params};
use crate::texts;
use crate::textures::SharedTextures;

/// Viewport id of the second window.
#[must_use]
pub fn second_viewport() -> ViewportId {
    ViewportId::from_hash_of("spike-second-window")
}

/// State of the second window (own camera).
#[derive(Debug, Default)]
struct Second {
    open: bool,
    camera: Camera,
}

/// What both windows share.
#[derive(Debug, Clone)]
pub struct Shared {
    /// Selection, gutter, theme, scale.
    pub session: Session,
    /// Thumbnail textures.
    pub textures: SharedTextures,
    second: Arc<Mutex<Second>>,
}

impl Shared {
    /// Fresh shared state with the given session.
    #[must_use]
    pub fn new(session: Session) -> Self {
        Self {
            session,
            textures: SharedTextures::new(PLACEMENTS),
            second: Arc::new(Mutex::new(Second::default())),
        }
    }

    fn second(&self) -> MutexGuard<'_, Second> {
        self.second.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the second window is meant to be open.
    #[must_use]
    pub fn second_open(&self) -> bool {
        self.second().open
    }
}

/// Options of the shell.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// `--bench`: measure automatically and exit.
    pub bench_mode: bool,
    /// Length of the drive.
    pub bench_seconds: f64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            bench_mode: false,
            bench_seconds: 5.0,
        }
    }
}

/// The whole application of the main window.
#[derive(Debug)]
pub struct Shell {
    shared: Shared,
    dock: DockState<Panel>,
    palette: Palette,
    gutter: NumberField,
    camera: Camera,
    options: Options,
    receiver: Option<Receiver<thumbs::Event>>,
    report: Report,
    status: String,
    focus_gutter: bool,
    bench: Option<Benchmark>,
    pose: Option<Pose>,
    first_image_pending: bool,
    /// The first frame was laid out; stamped at the start of the next one.
    first_frame_pending: bool,
    loader_done: bool,
    applied: Option<(Theme, u16)>,
    last_selected: Option<usize>,
    exit_after_report: bool,
}

fn initial_dock() -> DockState<Panel> {
    let mut dock = DockState::new(vec![Panel::Sheet]);
    let tree = dock.main_surface_mut();
    let [old, _] = tree.split_left(NodeIndex::root(), 0.22, vec![Panel::Pages]);
    tree.split_right(old, 0.76, vec![Panel::Inspector]);
    dock
}

impl Shell {
    /// Builds the shell. `receiver` is the thumbnail loader, `None` in tests.
    #[must_use]
    pub fn new(
        shared: Shared,
        receiver: Option<Receiver<thumbs::Event>>,
        renderer: String,
        scale_factor: f32,
        options: Options,
    ) -> Self {
        let gutter = NumberField::new(shared.session.snapshot().gutter_pt);
        let report = Report {
            toolkit: "egui",
            renderer,
            scale_factor,
            ..Report::default()
        };
        Self {
            shared,
            dock: initial_dock(),
            palette: Palette::default(),
            gutter,
            camera: Camera::new(),
            options,
            report,
            status: texts::LOADER_WAITING.to_owned(),
            receiver,
            focus_gutter: false,
            bench: None,
            pose: None,
            first_image_pending: false,
            first_frame_pending: false,
            loader_done: false,
            applied: None,
            last_selected: None,
            exit_after_report: false,
        }
    }

    /// The shared state (session, textures).
    #[must_use]
    pub fn shared(&self) -> &Shared {
        &self.shared
    }

    /// The report collected so far.
    #[must_use]
    pub fn report(&self) -> &Report {
        &self.report
    }

    /// Whether a panel is currently docked somewhere.
    #[must_use]
    pub fn panel_visible(&self, panel: Panel) -> bool {
        self.dock.find_tab(&panel).is_some()
    }

    /// Whether the palette is open.
    #[must_use]
    pub fn palette_open(&self) -> bool {
        self.palette.is_open()
    }

    /// Registers a listener that repaints every window when the session changes.
    pub fn wake_on_session_change(session: &Session, ctx: &Context) {
        let ctx = ctx.clone();
        session.subscribe(move || {
            ctx.request_repaint_of(ViewportId::ROOT);
            ctx.request_repaint_of(second_viewport());
        });
    }

    /// Before each `ui` pass: theme and scale, loader events, benchmark bookkeeping.
    pub fn logic(&mut self, ctx: &Context) {
        let state = self.shared.session.snapshot();
        if self.applied != Some((state.theme, state.ui_scale)) {
            ctx.set_theme(match state.theme {
                Theme::Dark => egui::ThemePreference::Dark,
                Theme::Light => egui::ThemePreference::Light,
            });
            ctx.set_zoom_factor(f32::from(state.ui_scale) / 100.0);
            self.applied = Some((state.theme, state.ui_scale));
            ctx.request_repaint_of(second_viewport());
        }
        if let Some(scale) = ctx.native_pixels_per_point() {
            self.report.scale_factor = scale;
        }
        self.poll_loader(ctx);
        if self.first_frame_pending {
            self.first_frame_pending = false;
            if self.report.first_frame.is_none() {
                self.report.first_frame = Some(since_start());
            }
        }
        if self.first_image_pending {
            self.first_image_pending = false;
            if self.report.first_image.is_none() {
                self.report.first_image = Some(since_start());
            }
        }
        if self.options.bench_mode && self.bench.is_none() && self.report.frames.is_none() {
            let loaded = self.shared.textures.lock().loaded();
            let ready = (loaded >= PLACEMENTS && self.report.first_image.is_some())
                || self.report.loader_error.is_some()
                || since_start() > Duration::from_secs(15);
            if ready {
                self.start_benchmark(ctx);
            } else {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }
    }

    fn poll_loader(&mut self, ctx: &Context) {
        let Some(rx) = &self.receiver else {
            return;
        };
        let mut uploaded = false;
        loop {
            match rx.try_recv() {
                Ok(thumbs::Event::Opened { pages, at }) => {
                    self.report.worker_ready = Some(at);
                    self.status = format!("Vorschau: Dokument mit {pages} Seiten geöffnet");
                }
                Ok(thumbs::Event::Thumb { slot, image, .. }) => {
                    let mut textures = self.shared.textures.lock();
                    if textures.upload(ctx, slot, &image) {
                        uploaded = true;
                        self.status =
                            texts::loader_progress(textures.loaded(), textures.capacity());
                        if textures.loaded() >= textures.capacity()
                            && self.report.all_images.is_none()
                        {
                            self.report.all_images = Some(since_start());
                        }
                    }
                }
                Ok(thumbs::Event::Finished { .. }) => self.loader_done = true,
                Ok(thumbs::Event::Failed(message)) => {
                    self.status = texts::loader_failed(&message);
                    self.report.loader_error = Some(message);
                    self.loader_done = true;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.receiver = None;
                    break;
                }
            }
        }
        if uploaded {
            ctx.request_repaint_of(second_viewport());
        }
    }

    fn start_benchmark(&mut self, ctx: &Context) {
        if self.bench.is_none() {
            self.report.drive_images = Some(self.shared.textures.lock().loaded());
            self.bench = Some(Benchmark::new(self.options.bench_seconds));
            self.status = texts::MEASURING.to_owned();
            ctx.request_repaint();
        }
    }

    /// Runs one benchmark frame; ends the drive when it is over.
    fn bench_frame(&mut self, ctx: &Context) {
        let Some(bench) = &mut self.bench else {
            return;
        };
        match bench.frame() {
            Some(pose) => {
                self.pose = Some(pose);
                ctx.request_repaint();
            }
            None => {
                self.report.frames = Some(bench.stats());
                self.bench = None;
                self.pose = None;
                self.camera.set_fit();
                self.status = "Messung beendet".to_owned();
                if self.options.bench_mode {
                    self.exit_after_report = true;
                }
            }
        }
    }

    /// Executes a command in the main window.
    pub fn execute(&mut self, ctx: &Context, action: Action) {
        match action {
            Action::ZoomFit | Action::Zoom100 => {
                sheet_view::apply_view_action(action, &mut self.camera, &self.shared.session);
            }
            Action::SelectNext => self.shared.session.select_step(1),
            Action::SelectPrevious => self.shared.session.select_step(-1),
            Action::SelectNone => self.shared.session.update(|s| s.selected = None),
            Action::OpenSecondWindow => {
                let mut second = self.shared.second();
                if second.open {
                    ctx.send_viewport_cmd_to(second_viewport(), ViewportCommand::Focus);
                } else {
                    second.open = true;
                }
                ctx.request_repaint();
            }
            Action::FocusGutter => {
                self.show_panel(Panel::Inspector);
                self.focus_gutter = true;
                ctx.request_repaint();
            }
            Action::ToggleTheme => self.shared.session.update(|s| {
                s.theme = match s.theme {
                    Theme::Dark => Theme::Light,
                    Theme::Light => Theme::Dark,
                };
            }),
            Action::UiScale(percent) => self.shared.session.update(|s| s.ui_scale = percent),
            Action::StartBenchmark => self.start_benchmark(ctx),
            Action::TogglePanel(panel) => {
                if self.panel_visible(panel) {
                    self.hide_panel(panel);
                } else {
                    self.show_panel(panel);
                }
            }
        }
    }

    fn hide_panel(&mut self, panel: Panel) {
        if panel == Panel::Sheet {
            return;
        }
        if let Some(path) = self.dock.find_tab(&panel) {
            self.dock.remove_tab(path);
        }
    }

    /// Docks the panel again (if hidden) and makes its tab the active one.
    fn show_panel(&mut self, panel: Panel) {
        if self.dock.find_tab(&panel).is_none() {
            let tree = self.dock.main_surface_mut();
            match panel {
                Panel::Pages => {
                    tree.split_left(NodeIndex::root(), 0.22, vec![panel]);
                }
                Panel::Inspector => {
                    tree.split_right(NodeIndex::root(), 0.76, vec![panel]);
                }
                Panel::Sheet => self.dock.push_to_first_leaf(panel),
            }
        }
        if let Some(path) = self.dock.find_tab(&panel) {
            let _ = self.dock.set_active_tab(path);
            self.dock.set_focused_node_and_surface(path.node_path());
        }
    }

    fn shortcuts(&mut self, ctx: &Context) {
        let (palette, benchmark) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::COMMAND, Key::K),
                i.consume_key(Modifiers::NONE, Key::F9),
            )
        });
        if palette {
            if self.palette.is_open() {
                self.palette.close(ctx);
            } else {
                self.palette.open(ctx);
            }
        }
        if benchmark {
            self.start_benchmark(ctx);
        }
        sheet_view::view_shortcuts(ctx, &mut self.camera, &self.shared.session);
        // Esc clears the selection unless something else owns it (palette, number field).
        if !self.palette.is_open() {
            let in_field = ctx.memory(|m| {
                m.has_focus(NumberField::field_id())
                    || m.had_focus_last_frame(NumberField::field_id())
            });
            if !in_field && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                self.execute(ctx, Action::SelectNone);
            }
        }
    }

    /// One frame of the main window.
    pub fn ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.shortcuts(&ctx);
        self.bench_frame(&ctx);

        egui::Panel::top("top-bar").show(ui, |ui| self.top_bar(ui, &ctx));
        egui::CentralPanel::default().show(ui, |ui| self.dock_area(ui));

        if let Some(action) = self.palette.show(&ctx) {
            self.execute(&ctx, action);
        }
        self.show_second_window(&ctx);

        let state = self.shared.session.snapshot();
        if state.selected != self.last_selected {
            self.last_selected = state.selected;
            ctx.request_repaint_of(second_viewport());
        }
        if self.exit_after_report {
            self.finish_bench_run();
        }
    }

    /// Prints the report and exits; nonzero if the run measured no complete sheet, so CI fails.
    fn finish_bench_run(&self) -> ! {
        use std::io::Write as _;
        let mut out = std::io::stdout().lock();
        let _ = write!(out, "{}", self.report);
        let _ = writeln!(out, "{}", self.report.result_line());
        let _ = out.flush();
        let expected = self.shared.textures.lock().capacity();
        match self.report.bench_failure(expected) {
            None => std::process::exit(0),
            Some(reason) => {
                eprintln!("Messung ungültig: {reason}");
                std::process::exit(1);
            }
        }
    }

    fn top_bar(&mut self, ui: &mut Ui, ctx: &Context) {
        ui.horizontal(|ui| {
            if ui.button(texts::PALETTE_BUTTON).clicked() {
                self.palette.open(ctx);
            }
            let theme = self.shared.session.snapshot().theme;
            let label = match theme {
                Theme::Dark => texts::THEME_TO_LIGHT,
                Theme::Light => texts::THEME_TO_DARK,
            };
            let toggle = ui.button(label);
            toggle
                .widget_info(|| WidgetInfo::labeled(Role::Button, true, texts::THEME_TOGGLE_NAME));
            if toggle.clicked() {
                self.execute(ctx, Action::ToggleTheme);
            }
            ui.separator();
            ui.label(RichText::new(&self.status).weak());
        });
    }

    fn dock_area(&mut self, ui: &mut Ui) {
        let mut viewer = Tabs {
            shared: &self.shared,
            camera: &mut self.camera,
            pose: self.pose,
            gutter: &mut self.gutter,
            focus_gutter: &mut self.focus_gutter,
            report_text: self.report.to_string(),
            bench_running: self.bench.is_some(),
            actions: Vec::new(),
            drawn: 0,
            last_selected: self.last_selected,
        };
        let style = Style::from_egui(ui.style().as_ref());
        DockArea::new(&mut self.dock)
            .style(style)
            .show_inside(ui, &mut viewer);
        let drawn = viewer.drawn;
        let actions = std::mem::take(&mut viewer.actions);
        let ctx = ui.ctx().clone();
        if self.report.first_frame.is_none() && !self.first_frame_pending {
            // Same as below: stamped by the next `logic` call, at most one frame late.
            self.first_frame_pending = true;
            ctx.request_repaint();
        }
        if drawn > 0 && self.report.first_image.is_none() && !self.first_image_pending {
            // The frame that drew the first texture is presented after this pass; the next
            // `logic` call (one frame later) stamps the time.
            self.first_image_pending = true;
            ctx.request_repaint();
        }
        for action in actions {
            self.execute(&ctx, action);
        }
    }

    fn show_second_window(&mut self, ctx: &Context) {
        if !self.shared.second_open() {
            return;
        }
        let shared = self.shared.clone();
        let builder = ViewportBuilder::default()
            .with_title(texts::SECOND_TITLE)
            .with_app_id("spork-imposer-spike-egui")
            .with_inner_size([900.0, 700.0]);
        ctx.show_viewport_deferred(second_viewport(), builder, move |ui, _class| {
            second_window_ui(ui, &shared);
        });
    }
}

/// Content of the second window (deferred viewport callback).
pub fn second_window_ui(ui: &mut Ui, shared: &Shared) {
    let ctx = ui.ctx().clone();
    if ctx.input(|i| i.viewport().close_requested()) {
        shared.second().open = false;
        ctx.request_repaint_of(ViewportId::ROOT);
        return;
    }
    let mut second = shared.second();
    sheet_view::view_shortcuts(&ctx, &mut second.camera, &shared.session);
    egui::CentralPanel::default().show(ui, |ui| {
        let params = Params {
            session: &shared.session,
            textures: &shared.textures,
            pose: None,
            salt: "second",
        };
        ui.scope_builder(UiBuilder::new().id_salt("second-sheet"), |ui| {
            sheet_view::show(ui, &params, &mut second.camera);
        });
    });
}

/// The three panels as dock tabs.
struct Tabs<'a> {
    shared: &'a Shared,
    camera: &'a mut Camera,
    pose: Option<Pose>,
    gutter: &'a mut NumberField,
    focus_gutter: &'a mut bool,
    report_text: String,
    bench_running: bool,
    actions: Vec<Action>,
    drawn: usize,
    last_selected: Option<usize>,
}

impl TabViewer for Tabs<'_> {
    type Tab = Panel;

    fn id(&mut self, tab: &mut Panel) -> Id {
        Id::unique(("panel", tab.title()))
    }

    fn title(&mut self, tab: &mut Panel) -> egui::WidgetText {
        tab.title().into()
    }

    fn is_closeable(&self, tab: &Panel) -> bool {
        *tab != Panel::Sheet
    }

    fn scroll_bars(&self, _tab: &Panel) -> [bool; 2] {
        [false, false]
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut Panel) {
        // The panel's title is its accessible name.
        let title = tab.title();
        ui.ctx().accesskit_node_builder(ui.unique_id(), |n| {
            n.set_role(Role::Group);
            n.set_label(title);
        });
        match tab {
            Panel::Pages => self.pages(ui),
            Panel::Sheet => {
                let params = Params {
                    session: &self.shared.session,
                    textures: &self.shared.textures,
                    pose: self.pose,
                    salt: "main",
                };
                self.drawn = sheet_view::show(ui, &params, self.camera).drawn_textures;
            }
            Panel::Inspector => self.inspector(ui),
        }
    }
}

impl Tabs<'_> {
    fn pages(&mut self, ui: &mut Ui) {
        let session = &self.shared.session;
        let selected = session.snapshot().selected;
        let changed_elsewhere = selected != self.last_selected;
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for i in 0..PLACEMENTS {
                    let name = texts::placement(i, i + 1);
                    let response = ui.selectable_label(selected == Some(i), &name);
                    if changed_elsewhere && selected == Some(i) {
                        response.scroll_to_me(None);
                    }
                    if response.clicked() {
                        session.update(|s| s.selected = Some(i));
                    }
                }
            });
    }

    fn inspector(&mut self, ui: &mut Ui) {
        let session = &self.shared.session;
        let state = session.snapshot();
        ui.add_space(4.0);
        ui.label(texts::path_line(state.selected));
        ui.label(texts::page_line(state.selected));
        ui.add_space(8.0);
        let focus = std::mem::take(self.focus_gutter);
        self.gutter.show(ui, session, focus);

        ui.add_space(12.0);
        ui.label(RichText::new(texts::UI_SCALE).strong());
        ui.horizontal(|ui| {
            for percent in [100_u16, 150, 200] {
                let label = format!("{percent} %");
                let response = ui.selectable_label(state.ui_scale == percent, &label);
                response.widget_info(|| {
                    WidgetInfo::selected(
                        Role::RadioButton,
                        true,
                        state.ui_scale == percent,
                        format!("UI-Skalierung {label}"),
                    )
                });
                if response.clicked() {
                    self.actions.push(Action::UiScale(percent));
                }
            }
        });

        ui.add_space(12.0);
        ui.label(RichText::new(texts::MEASUREMENT).strong());
        let button = ui.add_enabled(
            !self.bench_running,
            egui::Button::new(texts::START_MEASUREMENT),
        );
        if button.clicked() {
            self.actions.push(Action::StartBenchmark);
        }
        ui.add_space(4.0);
        ui.label(RichText::new(&self.report_text).monospace().small());
    }
}
