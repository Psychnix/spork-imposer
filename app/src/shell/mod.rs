// SPDX-License-Identifier: GPL-3.0-or-later

//! The shell: the window of the application (`docs/specs/ui/shell.md`).
//!
//! M7a gave the shell the session connection, the design, the start-up measurement and the window
//! state; M7b to M7d the commands, the chrome, the docks and workspaces and the windows of their
//! own. It is what `spork-app` starts (since M7d); the viewer of M4 stays behind `--viewer`.
//!
//! Usage: `spork-app [--startup-report <file>] [--config-dir <dir>] [--data-dir <dir>]
//! [--lang de|en] [--pdf-worker <spork>] [--worker <render-worker>] [--pdfium <library>]
//! [files…]`. A second instance of the user hands its files to the first one and ends
//! (`crate::instance`, `files.md` 13).

pub mod areas;
pub mod caches;
pub mod chrome;
pub mod confirmations;
pub mod dirs;
pub mod examples;
pub mod files;
pub mod first_run;
pub mod hints;
pub mod native_menu;
pub mod open_pages;
pub mod recent;
pub mod recovery;
pub mod resources;
pub mod reveal;
pub mod rows;
pub mod save_as;
pub mod screens;
pub mod startup;
pub mod statusbar;
pub mod support;
pub mod titlebar;
pub mod toasts;
pub mod toolbar;
pub mod tour;
pub mod view_states;
pub mod widgets;
pub mod window_state;
pub mod windows;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use spork_i18n::Lang;
use spork_library::Library;
use spork_render::RenderWorker;
use spork_session::{
    AnalysisCache, Identity, Language, ProcessWorkers, Session, SessionClient, SessionHandle,
    Settings,
};

use crate::commands::keymap::Os;
use crate::crash::{self, RunMarker};
use crate::design;
use crate::session::Connection;
use crate::texts::Texts;
use crate::workers::{self, Paths};
use crate::{instance, logging, platform};
use chrome::Shell;
use native_menu::NativeMenu;
use startup::{Startup, phase};
use window_state::WindowState;

/// Command line of the shell.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Args {
    /// Where to write the start-up phases; the app closes after the first frame.
    pub startup_report: Option<PathBuf>,
    /// Configuration folder instead of the one of the system.
    pub config_dir: Option<PathBuf>,
    /// Data folder instead of the one of the system.
    pub data_dir: Option<PathBuf>,
    /// Language instead of the one of the settings.
    pub lang: Option<Lang>,
    /// The `spork` executable.
    pub pdf_worker: Option<PathBuf>,
    /// The render worker executable.
    pub render_worker: Option<PathBuf>,
    /// The PDFium library.
    pub pdfium: Option<PathBuf>,
    /// The files to open, as typed.
    pub files: Vec<String>,
    /// The workspace to show, one that needs no job (`--workspace automation`, from the
    /// notification area of the hotfolder service).
    pub workspace: Option<String>,
}

const USAGE: &str = "Usage: spork-app [--startup-report <file>] [--config-dir <dir>] \
[--data-dir <dir>] [--lang de|en] [--pdf-worker <spork>] [--worker <spork-render-worker>] [--pdfium <library>] \
[--workspace start|automation] [files...]";

impl Args {
    /// Parses the command line.
    ///
    /// # Errors
    /// With the message to print when an option is unknown or lacks its value.
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut out = Self::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let mut value = || {
                args.next()
                    .ok_or_else(|| format!("{arg}: value missing. {USAGE}"))
            };
            match arg.as_str() {
                "--startup-report" => out.startup_report = Some(PathBuf::from(value()?)),
                "--config-dir" => out.config_dir = Some(PathBuf::from(value()?)),
                "--data-dir" => out.data_dir = Some(PathBuf::from(value()?)),
                "--lang" => {
                    let tag = value()?;
                    out.lang = Some(
                        Lang::from_tag(&tag)
                            .ok_or_else(|| format!("--lang {tag}: de or en only. {USAGE}"))?,
                    );
                }
                "--pdf-worker" => out.pdf_worker = Some(PathBuf::from(value()?)),
                "--worker" => out.render_worker = Some(PathBuf::from(value()?)),
                "--pdfium" => out.pdfium = Some(PathBuf::from(value()?)),
                "--workspace" => {
                    let id = value()?;
                    if !crate::workspaces::without_doc(&id) {
                        return Err(format!(
                            "--workspace {id}: start or automation only. {USAGE}"
                        ));
                    }
                    out.workspace = Some(id);
                }
                "--help" | "-h" => return Err(USAGE.to_owned()),
                other if other.starts_with('-') => {
                    return Err(format!("Unknown argument {other}. {USAGE}"));
                }
                _ => out.files.push(arg),
            }
        }
        Ok(out)
    }
}

/// Whether a command line is for the viewer of M4 and not for the shell: `--viewer`, or
/// `--check` (the whole pipeline without a window). A file that is named without an option is
/// for the shell.
#[must_use]
pub fn belongs_to_viewer(args: &[String]) -> bool {
    const WITH_VALUE: [&str; 7] = [
        "--startup-report",
        "--config-dir",
        "--data-dir",
        "--lang",
        "--pdf-worker",
        "--worker",
        "--pdfium",
    ];
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--viewer" | "--check" => return true,
            option if WITH_VALUE.contains(&option) => {
                args.next();
            }
            _ => {}
        }
    }
    false
}

/// The files of the command line with absolute paths: what another instance is handed, and what
/// this one opens.
fn absolute_files(files: &[String]) -> Vec<String> {
    files
        .iter()
        .map(|file| {
            std::path::absolute(file)
                .map_or_else(|_| file.clone(), |path| path.to_string_lossy().into_owned())
        })
        .collect()
}

/// Meets the other instances of the user (`files.md` 13). The first one listens and collects
/// what later ones send; `Err` is the exit code of a start that ends here.
fn meet_instances(
    explicit_data: Option<&Path>,
    data: Option<&Path>,
    wish: &instance::Wish,
    context: &Arc<OnceLock<egui::Context>>,
) -> Result<Option<Receiver<instance::Wish>>, ExitCode> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    let Some(address) = instance::address(explicit_data, data, runtime) else {
        return Ok(None);
    };
    let (sender, receiver) = mpsc::channel();
    let context = Arc::clone(context);
    let deliver = Box::new(move |wish| {
        let _ = sender.send(wish);
        if let Some(ctx) = context.get() {
            ctx.request_repaint();
        }
    });
    match instance::start(&address, wish, deliver) {
        instance::Start::Handed => Err(ExitCode::SUCCESS),
        instance::Start::Refused(reason) => {
            eprintln!("The files were not opened: {reason}");
            Err(ExitCode::FAILURE)
        }
        instance::Start::Listening => Ok(Some(receiver)),
        instance::Start::Alone(reason) => {
            if let Some(reason) = reason {
                eprintln!("No channel to other instances: {reason}");
            }
            Ok(None)
        }
    }
}

/// The language the settings ask for. `None` follows the system language (from the locale
/// variables), else English.
#[must_use]
pub fn language_of(settings: &Settings, var: impl Fn(&str) -> Option<String>) -> Lang {
    match settings.language {
        Some(Language::De) => Lang::De,
        Some(Language::En) => Lang::En,
        None => ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|name| var(name))
            .find(|v| !v.is_empty())
            .and_then(|v| Lang::from_tag(v.split(['.', '@', '_']).next().unwrap_or_default()))
            .unwrap_or(Lang::En),
    }
}

/// What the render worker thread reports.
struct RenderStart {
    start: Instant,
    end: Instant,
    worker: Result<RenderWorker, String>,
}

/// Starts the render worker in a thread of its own, before the window exists, so the tile
/// service does not wait for the window (ADR-0013). When the answer is there, the window
/// (once it exists, `context`) is woken, so a failure shows without another window event.
fn start_render_worker(
    paths: Paths,
    context: Arc<OnceLock<egui::Context>>,
) -> Receiver<RenderStart> {
    let (sender, receiver) = mpsc::channel();
    let spawned = thread::Builder::new()
        .name("render-worker-start".to_owned())
        .spawn(move || {
            let _span = tracing::info_span!("startup", phase = phase::RENDER_WORKER).entered();
            let start = Instant::now();
            let worker = workers::spawn_render_worker(&paths).and_then(|mut worker| {
                worker
                    .ping()
                    .map(|()| worker)
                    .map_err(|e| format!("{}: {e}", paths.render_worker.display()))
            });
            let _ = sender.send(RenderStart {
                start,
                end: Instant::now(),
                worker,
            });
            // After the send, so the frame that this wakes finds the answer. A window that
            // does not exist yet collects the answer in its first frame.
            if let Some(ctx) = context.get() {
                ctx.request_repaint();
            }
        });
    if let Err(error) = spawned {
        tracing::warn!("render worker thread did not start: {error}");
    }
    receiver
}

/// How long a start-up report waits for the render worker before it records a failure.
const RENDER_WAIT: Duration = Duration::from_secs(5);

/// Where the render worker start-up stands.
enum Render {
    /// No answer yet.
    Pending,
    /// The worker runs.
    Ready(RenderWorker),
    /// The worker is not running; the reason is for the user and the report.
    Failed(String),
}

/// Reads the answer of the render worker thread and records the phase `render-worker` for
/// every outcome that is final: the worker answered, it failed, or the thread ended or did
/// not answer within `wait`. Without `wait` it only looks (`Pending` while nothing is
/// there). A phase that never ends must show in the report as a failed phase, not vanish.
fn settle_render(
    startup: &mut Startup,
    receiver: &Receiver<RenderStart>,
    wait: Option<Duration>,
) -> Render {
    let received = match wait {
        Some(limit) => receiver.recv_timeout(limit),
        None => receiver.try_recv().map_err(|e| match e {
            TryRecvError::Empty => RecvTimeoutError::Timeout,
            TryRecvError::Disconnected => RecvTimeoutError::Disconnected,
        }),
    };
    let origin = startup.origin();
    let fail = |startup: &mut Startup, reason: String| {
        startup.record(
            phase::RENDER_WORKER,
            origin,
            Instant::now(),
            Some(reason.clone()),
        );
        Render::Failed(reason)
    };
    match received {
        Ok(RenderStart { start, end, worker }) => match worker {
            Ok(worker) => {
                startup.record(phase::RENDER_WORKER, start, end, None);
                Render::Ready(worker)
            }
            Err(reason) => {
                startup.record(phase::RENDER_WORKER, start, end, Some(reason.clone()));
                Render::Failed(reason)
            }
        },
        Err(RecvTimeoutError::Timeout) => match wait {
            None => Render::Pending,
            Some(limit) => fail(
                startup,
                format!("no answer within {} s", limit.as_secs_f64()),
            ),
        },
        Err(RecvTimeoutError::Disconnected) => fail(
            startup,
            "the start-up thread ended without an answer".to_owned(),
        ),
    }
}

/// The connection to a session that runs in a thread of its own. `waker` repaints the window
/// when the session has news.
fn connect(
    paths: &Paths,
    folders: &Folders,
    identity: Identity,
    waker: impl Fn() + Send + 'static,
) -> Connection {
    let mut session = Session::new(Arc::new(Library::builtin()), identity).with_workers(Arc::new(
        ProcessWorkers {
            cli: paths.pdf_worker.clone(),
            render: Some(paths.render_worker.clone()),
            pdfium: paths.pdfium.clone(),
        },
    ));
    if let Some(dir) = &folders.config {
        session = session.with_config_dir(dir);
    }
    if let Some(cache) = &folders.cache {
        session = session.with_analysis_cache(AnalysisCache::with_dir(cache.join("analysis")));
    }
    if let Some(data) = &folders.data {
        session = session
            .with_recovery_dir(data.join("recovery"))
            .with_library_dirs(Some(data.join("library")));
        for problem in session.library().problems() {
            tracing::warn!("library file left out: {problem:?}");
        }
    }
    let client: Box<dyn SessionClient + Send> = Box::new(SessionHandle::spawn(session, waker));
    Connection::new(client, Instant::now())
}

/// The folders of the user the session works in; `None` leaves what would be kept there alone.
struct Folders {
    config: Option<PathBuf>,
    data: Option<PathBuf>,
    cache: Option<PathBuf>,
}

/// Asks for the settings and waits (at most `timeout`) until they are there, so the first
/// frame already has the right theme and language. Returns whether they arrived.
pub fn await_settings(connection: &mut Connection, timeout: Duration) -> bool {
    connection.bootstrap();
    let deadline = Instant::now() + timeout;
    loop {
        connection.pump(Instant::now());
        if connection.state().settings_generation > 0 {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(1));
    }
}

/// Graphics setup. Windows uses DirectX 12 only (ADR-0013); elsewhere wgpu chooses.
fn graphics() -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};
    let mut config = WgpuConfiguration::default();
    if cfg!(windows) {
        let mut setup = WgpuSetupCreateNew::without_display_handle();
        setup.instance_descriptor.backends = eframe::wgpu::Backends::DX12;
        config.wgpu_setup = WgpuSetup::CreateNew(setup);
    }
    config
}

/// Runs the shell with its command line.
pub fn run(args: impl IntoIterator<Item = String>) -> ExitCode {
    let mut startup = Startup::new();
    let args = match Args::parse(args) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(64);
        }
    };
    let wish = instance::Wish {
        files: absolute_files(&args.files),
        workspace: args.workspace,
    };
    let context = Arc::new(OnceLock::<egui::Context>::new());
    let explicit_data = args.data_dir.clone();
    let config_dir = args.config_dir.or_else(dirs::config_dir);
    // Measuring runs leave what the user keeps alone (the state of the windows of documents too).
    let data_dir = if args.startup_report.is_some() {
        None
    } else {
        args.data_dir.or_else(dirs::data_dir)
    };
    // Before the log and the run marker: a second instance leaves both alone and needs no
    // session. A measuring run neither hands over nor listens.
    let messages = if args.startup_report.is_some() {
        None
    } else {
        match meet_instances(
            explicit_data.as_deref(),
            data_dir.as_deref(),
            &wish,
            &context,
        ) {
            Ok(messages) => messages,
            Err(code) => return code,
        }
    };
    let paths = Paths::discover(args.pdf_worker, args.render_worker, args.pdfium);
    let identity = Identity {
        user: platform::user_name(),
        host: platform::host_name(),
    };
    // Log, crash files and the run marker, before anything can fail (`files.md` 3.3, 9.1).
    let marker = data_dir.as_deref().map(|data| {
        logging::init(data.join("logs"));
        crash::install_panic_hook(data.join("crash"));
        tracing::info!("started, version {}", env!("CARGO_PKG_VERSION"));
        RunMarker::start(data, &identity.host)
    });
    let unexpected_end = marker.as_ref().is_some_and(|(_, unexpected)| *unexpected);
    if unexpected_end {
        tracing::warn!("the run before ended unexpectedly");
    }
    let host = identity.host.clone();
    let folders = Folders {
        config: config_dir.clone(),
        data: data_dir.clone(),
        cache: args
            .startup_report
            .is_none()
            .then(dirs::cache_dir)
            .flatten(),
    };
    let worker_found = paths.render_worker.is_file();
    let render = start_render_worker(paths.clone(), Arc::clone(&context));
    let mut connection = startup.measure(phase::SETTINGS, || {
        let waker = Arc::clone(&context);
        let mut connection = connect(&paths, &folders, identity, move || {
            if let Some(ctx) = waker.get() {
                ctx.request_repaint();
            }
        });
        if !await_settings(&mut connection, Duration::from_secs(2)) {
            tracing::warn!("the session did not answer GetSettings in time");
        }
        connection
    });
    let forced_language = args.lang.is_some();
    let lang = args
        .lang
        .unwrap_or_else(|| language_of(&connection.state().settings, |n| std::env::var(n).ok()));
    let texts = Texts::new(lang);
    let window = if args.startup_report.is_some() {
        // Measuring runs leave the window state of the user alone.
        WindowState::default()
    } else {
        config_dir
            .as_deref()
            .map(WindowState::load)
            .unwrap_or_default()
    };
    connection.pump(Instant::now());

    let title = texts.get("ui-app-title");
    // Windows and Linux draw their own title bar (`shell.md` 2.2).
    let os = Os::current();
    let custom_title = os != Os::Mac;
    let options = eframe::NativeOptions {
        viewport: window.apply(
            egui::ViewportBuilder::default()
                .with_title(&title)
                .with_app_id("spork-imposer")
                .with_decorations(!custom_title),
        ),
        centered: window.centred(),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: graphics(),
        ..eframe::NativeOptions::default()
    };
    // The page images of the canvas: workers started on demand, cache in the cache folder of
    // the user (spec `canvas.md` 3.3).
    let render_setup = crate::canvas::Render {
        backend: Some(Arc::new(crate::render::pool::ProcessBackend::new(
            paths.clone(),
        ))),
        cache_dir: dirs::cache_dir().unwrap_or_else(|| std::env::temp_dir().join("spork-imposer")),
    };
    let report_failed = Arc::new(AtomicBool::new(false));
    let failed = Arc::clone(&report_failed);
    let window_started = Instant::now();
    let report = args.startup_report;
    let result = eframe::run_native(
        &title,
        options,
        Box::new(move |cc| {
            let _ = context.set(cc.egui_ctx.clone());
            startup.finish(phase::WINDOW, window_started, None);
            let fonts_started = Instant::now();
            design::fonts::install(&cc.egui_ctx);
            design::sync(&cc.egui_ctx, &connection.state().settings);
            startup.finish(phase::FONTS, fonts_started, None);
            // The system draws the menu bar where it can (macOS).
            let native_menu = NativeMenu::install(&cc.egui_ctx);
            let mut shell = Shell::new(connection, texts, config_dir.clone(), os)
                .with_data_dir(data_dir)
                .with_forced_language(forced_language)
                .with_resources(resources::Resources::discover())
                .with_automation(
                    crate::automation::Link::new(
                        Some(crate::automation::link::services(env!("CARGO_PKG_VERSION"))),
                        Some(crate::automation::link::in_app()),
                    )
                    .with_tray(crate::automation::tray::Tray::for_user()),
                );
            shell.open_files(wish.files);
            if let Some(workspace) = wish.workspace {
                shell.show_workspace(workspace);
            }
            if let Some(messages) = messages {
                shell = shell.with_instance(messages);
            }
            // A report of the start takes the first screen.
            if report.is_none() {
                shell = shell.with_first_run();
            }
            if folders.data.is_some() {
                shell = shell.with_recovery(recovery::Options {
                    host,
                    unexpected_end,
                    interval: None,
                });
            }
            if let Some(state) = &cc.wgpu_render_state {
                let info = state.adapter.get_info();
                shell.set_graphics(crate::diagnostics::package::Graphics {
                    adapter: info.name,
                    backend: format!("{:?}", info.backend),
                });
            }
            shell.set_native_menu(native_menu.is_some());
            shell.set_render(render_setup);
            Ok(Box::new(ShellApp {
                shell: Arc::new(Mutex::new(shell)),
                native_menu,
                startup,
                report,
                report_failed: failed,
                render,
                render_worker: None,
                render_error: None,
                render_settled: false,
                worker_found,
                first_frame: Instant::now(),
                first_frame_done: false,
                window,
                window_dirty: false,
                config_dir,
                saved: Instant::now(),
            }))
        }),
    );
    // The window is closed in the regular way: the marker of this run goes.
    if let Some((marker, _)) = marker {
        marker.finish();
    }
    match result {
        Ok(()) if !report_failed.load(Ordering::Relaxed) => ExitCode::SUCCESS,
        Ok(()) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("The user interface could not start: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The application state of the shell window.
struct ShellApp {
    /// Shared with the callbacks of the windows of their own (deferred viewports, ADR-0013).
    shell: Arc<Mutex<Shell>>,
    /// The menu bar of the system, where there is one (it belongs to the thread of the window,
    /// so it is not in the shell).
    native_menu: Option<NativeMenu>,
    startup: Startup,
    report: Option<PathBuf>,
    report_failed: Arc<AtomicBool>,
    render: Receiver<RenderStart>,
    /// The running render worker, for the tile service (M8).
    render_worker: Option<RenderWorker>,
    /// Why the render worker is not running, for the user.
    render_error: Option<String>,
    /// The start-up of the render worker has an outcome.
    render_settled: bool,
    /// The program of the render worker is there.
    worker_found: bool,
    first_frame: Instant,
    first_frame_done: bool,
    window: WindowState,
    /// The window state differs from the file.
    window_dirty: bool,
    config_dir: Option<PathBuf>,
    saved: Instant,
}

/// The shell of the application. A callback that panicked leaves the data as it was.
fn lock(shell: &Mutex<Shell>) -> MutexGuard<'_, Shell> {
    shell.lock().unwrap_or_else(PoisonError::into_inner)
}

impl ShellApp {
    /// What the user chose in the menu bar of the system runs in the frame that follows.
    fn native_menu_calls(&mut self, ctx: &egui::Context) {
        let Some(menu) = self.native_menu.as_mut() else {
            return;
        };
        let calls = menu.take_calls();
        if !calls.is_empty() {
            lock(&self.shell).run_native(ctx, calls);
        }
    }

    /// The menu bar of the system shows the menus of the frame. If it cannot, the window draws
    /// its own menu bar from the next frame on.
    fn native_menu_show(&mut self) {
        let Some(menu) = self.native_menu.as_mut() else {
            return;
        };
        let mut shell = lock(&self.shell);
        let Some(menus) = shell.take_native_menus() else {
            return;
        };
        if !menu.show(&menus) {
            shell.set_native_menu(false);
            drop(shell);
            self.native_menu = None;
        }
    }

    /// Takes the outcome of the render worker start-up once it is final (see
    /// [`settle_render`]). With `wait`, waits for it, because the report must contain it.
    /// What the diagnostics say about the start of the render worker.
    fn report_worker(&mut self, version: Option<String>, result: String) {
        lock(&self.shell).set_worker_report(crate::diagnostics::package::WorkerReport {
            found: self.worker_found,
            version,
            result,
        });
    }

    fn collect_render_worker(&mut self, wait: Option<Duration>) {
        if self.render_settled {
            return;
        }
        match settle_render(&mut self.startup, &self.render, wait) {
            Render::Pending => {}
            Render::Ready(worker) => {
                self.report_worker(Some(worker.program().to_owned()), "ok".to_owned());
                self.render_worker = Some(worker);
                self.render_settled = true;
            }
            Render::Failed(reason) => {
                tracing::warn!("render worker: {reason}");
                self.report_worker(None, reason.clone());
                self.render_error = Some(reason);
                self.render_settled = true;
            }
        }
    }

    /// Writes the window state when it changed: at most once a second while the window moves,
    /// and always at exit (`force`).
    fn save_window_state(&mut self, ctx: Option<&egui::Context>, force: bool) {
        if self.report.is_some() || !self.window_dirty {
            return;
        }
        let Some(dir) = &self.config_dir else {
            return;
        };
        if !force && self.saved.elapsed() < Duration::from_secs(1) {
            if let Some(ctx) = ctx {
                ctx.request_repaint_after(Duration::from_secs(1));
            }
            return;
        }
        match self.window.save(dir) {
            Ok(()) => self.window_dirty = false,
            Err(error) => tracing::warn!("window state not saved: {error}"),
        }
        self.saved = Instant::now();
    }
}

/// Shows the windows of their own as deferred viewports: the window system calls each callback
/// when the window needs a new frame, and the shell is shared with the main window (ADR-0013).
/// A window that is left out of a frame is closed by the window system.
///
/// The session is pumped in the frames of the main window, which the session wakes. A window of
/// its own is not woken by it, so each frame of the main window asks the windows for one too: a
/// popped-out panel shows the same state as the main window (`shell.md` 10).
fn show_windows(shell: &Arc<Mutex<Shell>>, ctx: &egui::Context) {
    let plans = lock(shell).plans();
    for plan in plans {
        let shared = Arc::clone(shell);
        let key = plan.key.clone();
        let viewport = plan.key.viewport();
        ctx.show_viewport_deferred(viewport, plan.builder, move |ui, _class| {
            lock(&shared).window_ui(ui, &key);
        });
        ctx.request_repaint_of(viewport);
    }
}

impl eframe::App for ShellApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        if self
            .window
            .update(&ctx.input(|i| i.viewport().clone()), ctx.zoom_factor())
        {
            self.window_dirty = true;
        }
        self.save_window_state(Some(&ctx), false);
        // A report waits for the worker in the first frame; otherwise a frame only looks.
        let wait = (!self.first_frame_done && self.report.is_some()).then_some(RENDER_WAIT);
        self.collect_render_worker(wait);

        // The work area: until the docks and the canvas arrive (M7d, M8) it says what is missing.
        let (has_document, nothing, render_problem) = {
            let shell = lock(&self.shell);
            let render_problem = self.render_error.as_ref().map(|reason| {
                shell
                    .texts()
                    .fmt("ui-render-worker-missing", &[("reason", reason)])
            });
            (
                shell.active().is_some(),
                shell.texts().get("ui-no-document"),
                render_problem,
            )
        };
        self.native_menu_calls(&ctx);
        lock(&self.shell).ui(ui, &mut |ui, t| {
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() / 3.0);
                if !has_document {
                    ui.colored_label(t.text_secondary, &nothing);
                }
                if let Some(text) = &render_problem {
                    ui.colored_label(t.danger, text);
                }
            });
        });

        self.native_menu_show();
        show_windows(&self.shell, &ctx);

        if !self.first_frame_done {
            self.first_frame_done = true;
            self.startup
                .finish(phase::FIRST_FRAME, self.first_frame, None);
            if let Some(path) = &self.report {
                if let Err(error) = self.startup.write(path) {
                    eprintln!("{}: {error}", path.display());
                    self.report_failed.store(true, Ordering::Relaxed);
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn on_exit(&mut self) {
        lock(&self.shell).save_workspaces();
        self.save_window_state(None, true);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn parse(args: &[&str]) -> Result<Args, String> {
        Args::parse(args.iter().map(|a| (*a).to_owned()))
    }

    fn viewer(args: &[&str]) -> bool {
        belongs_to_viewer(&args.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>())
    }

    #[test]
    fn the_shell_starts_unless_the_viewer_is_asked_for_or_needed() {
        assert!(!viewer(&[]));
        assert!(!viewer(&["--shell"]));
        assert!(!viewer(&[
            "--lang",
            "en",
            "--config-dir",
            "cfg",
            "--startup-report",
            "r.json"
        ]));
        assert!(!viewer(&[
            "--pdf-worker",
            "spork",
            "--worker",
            "rw",
            "--pdfium",
            "lib"
        ]));
        // What the value of an option looks like does not matter.
        assert!(!viewer(&["--config-dir", "book.pdf"]));
        assert!(viewer(&["--viewer"]));
        assert!(viewer(&["--lang", "en", "--viewer"]));
        assert!(viewer(&["--check", "book.pdf"]));
        assert!(!viewer(&["book.pdf"]));
        assert!(!viewer(&["--lang", "en", "book.pdf"]));
    }

    #[test]
    fn a_workspace_that_needs_no_job_can_be_asked_for() {
        let args = parse(&["--workspace", "automation"]).expect("parsed");
        assert_eq!(args.workspace.as_deref(), Some("automation"));
        assert_eq!(
            parse(&["--workspace", "start"])
                .expect("parsed")
                .workspace
                .as_deref(),
            Some("start")
        );
        let error = parse(&["--workspace", "impose"]).expect_err("refused");
        assert!(error.contains("start or automation only"), "{error}");
        assert!(parse(&["--workspace"]).is_err());
    }

    #[test]
    fn parses_the_options() {
        let args = parse(&[
            "--startup-report",
            "r.json",
            "--config-dir",
            "cfg",
            "--data-dir",
            "data",
            "--lang",
            "en",
            "--worker",
            "rw",
            "--pdfium",
            "lib",
            "--pdf-worker",
            "spork",
        ])
        .expect("valid");
        assert_eq!(args.startup_report, Some(PathBuf::from("r.json")));
        assert_eq!(args.config_dir, Some(PathBuf::from("cfg")));
        assert_eq!(args.data_dir, Some(PathBuf::from("data")));
        assert_eq!(args.lang, Some(Lang::En));
        assert_eq!(args.render_worker, Some(PathBuf::from("rw")));
        assert_eq!(args.pdfium, Some(PathBuf::from("lib")));
        assert_eq!(args.pdf_worker, Some(PathBuf::from("spork")));
        assert_eq!(parse(&[]).expect("empty"), Args::default());
    }

    #[test]
    fn every_argument_without_a_dash_is_a_file_to_open() {
        let args = parse(&["a.spork", "--lang", "de", "b.pdf"]).expect("parsed");
        assert_eq!(args.files, ["a.spork", "b.pdf"]);
        let absolute = absolute_files(&args.files);
        assert!(absolute.iter().all(|p| Path::new(p).is_absolute()));
    }

    #[test]
    fn rejects_unknown_options_and_missing_values() {
        assert!(parse(&["--nope"]).is_err());
        assert!(parse(&["--lang"]).is_err());
        assert!(parse(&["--lang", "fr"]).is_err());
        assert!(parse(&["--startup-report"]).is_err());
    }

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        move |name| map.get(name).cloned()
    }

    #[test]
    fn the_language_follows_the_setting_then_the_system_then_english() {
        let mut settings = Settings {
            language: Some(Language::De),
            ..Settings::default()
        };
        assert_eq!(
            language_of(&settings, env(&[("LANG", "en_US.UTF-8")])),
            Lang::De
        );
        settings.language = None;
        assert_eq!(
            language_of(&settings, env(&[("LANG", "de_DE.UTF-8")])),
            Lang::De
        );
        assert_eq!(
            language_of(
                &settings,
                env(&[("LC_ALL", "en_GB.UTF-8"), ("LANG", "de_DE")])
            ),
            Lang::En
        );
        assert_eq!(
            language_of(&settings, env(&[("LC_ALL", ""), ("LANG", "de")])),
            Lang::De
        );
        assert_eq!(
            language_of(&settings, env(&[("LANG", "fr_FR.UTF-8")])),
            Lang::En
        );
        assert_eq!(language_of(&settings, env(&[])), Lang::En);
    }

    #[test]
    fn the_settings_are_awaited_from_a_session() {
        let session = spork_session::MockSession::from_json(include_str!(
            "../../../fixtures/mock-session/empty.json"
        ))
        .expect("recording");
        let mut connection = Connection::new(Box::new(session), Instant::now());
        assert!(await_settings(&mut connection, Duration::from_secs(2)));
        assert!(connection.state().settings_generation > 0);
    }

    #[test]
    fn the_window_is_woken_when_the_render_worker_answers() {
        let ctx = egui::Context::default();
        // A new context still wants a few frames; let it have them, so that a repaint
        // request seen later comes from the worker thread.
        for _ in 0..10 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
            output.textures_delta.clear();
            if !ctx.has_requested_repaint() {
                break;
            }
        }
        assert!(!ctx.has_requested_repaint(), "the context did not settle");
        let context = Arc::new(OnceLock::new());
        context.set(ctx.clone()).expect("empty");
        let missing = Paths {
            pdf_worker: PathBuf::from("no-such-spork"),
            render_worker: PathBuf::from("no-such-render-worker"),
            pdfium: None,
        };
        let receiver = start_render_worker(missing, context);
        let answer = receiver
            .recv_timeout(Duration::from_secs(10))
            .expect("the thread answers");
        assert!(answer.worker.is_err(), "the program does not exist");
        let deadline = Instant::now() + Duration::from_secs(10);
        while !ctx.has_requested_repaint() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(ctx.has_requested_repaint(), "no repaint was requested");
    }

    fn report_phases(startup: &Startup) -> Vec<startup::Phase> {
        startup.phases()
    }

    #[test]
    fn a_render_worker_that_does_not_answer_is_a_failed_phase_in_the_report() {
        let (_keep_open, receiver) = mpsc::channel::<RenderStart>();
        let mut startup = Startup::new();
        let outcome = settle_render(&mut startup, &receiver, Some(Duration::from_millis(30)));
        assert!(matches!(outcome, Render::Failed(ref r) if r.contains("no answer")));
        let phases = report_phases(&startup);
        assert_eq!(phases.len(), 1);
        assert_eq!(phases[0].name, "render-worker");
        assert!(
            phases[0]
                .error
                .as_deref()
                .is_some_and(|e| e.contains("no answer"))
        );
    }

    #[test]
    fn a_thread_that_ended_without_an_answer_is_a_failed_phase_too() {
        let (sender, receiver) = mpsc::channel::<RenderStart>();
        drop(sender);
        let mut startup = Startup::new();
        // Looking is enough: a closed channel is final.
        let outcome = settle_render(&mut startup, &receiver, None);
        assert!(matches!(outcome, Render::Failed(_)));
        assert_eq!(report_phases(&startup).len(), 1);
        assert!(report_phases(&startup)[0].error.is_some());
    }

    #[test]
    fn looking_at_a_worker_that_is_still_starting_records_nothing() {
        let (_keep_open, receiver) = mpsc::channel::<RenderStart>();
        let mut startup = Startup::new();
        assert!(matches!(
            settle_render(&mut startup, &receiver, None),
            Render::Pending
        ));
        assert!(report_phases(&startup).is_empty());
    }

    #[test]
    fn a_failed_start_keeps_its_own_times_and_reason() {
        let (sender, receiver) = mpsc::channel();
        let start = Instant::now();
        sender
            .send(RenderStart {
                start,
                end: start + Duration::from_millis(12),
                worker: Err("no pdfium".to_owned()),
            })
            .expect("send");
        let mut startup = Startup::from(start);
        let outcome = settle_render(&mut startup, &receiver, None);
        assert!(matches!(outcome, Render::Failed(ref r) if r == "no pdfium"));
        let phase = &report_phases(&startup)[0];
        assert!((phase.ms - 12.0).abs() < 1e-6, "{phase:?}");
        assert_eq!(phase.error.as_deref(), Some("no pdfium"));
    }

    #[test]
    fn a_silent_session_times_out() {
        struct Silent;
        impl SessionClient for Silent {
            fn request(&self, _: spork_session::Request) -> spork_session::RequestId {
                spork_session::RequestId(1)
            }
            fn try_recv(&self) -> Option<spork_session::Message> {
                None
            }
        }
        let mut connection = Connection::new(Box::new(Silent), Instant::now());
        assert!(!await_settings(&mut connection, Duration::from_millis(20)));
    }
}
