// SPDX-License-Identifier: GPL-3.0-or-later

//! The link of the app to the hot folders (spec `hotfolder.md` 9.2, 9.3, 11.1).
//!
//! The app looks for a service once at the start, without a word when none answers. Once the
//! automation workspace is open, or a service answered, the link is wanted: the status bar
//! shows its state, and while nothing answers the app tries again every 10 seconds. A link
//! ends when its notifications end (the service stopped or the connection broke).
//!
//! Connecting, starting the runtime in the app and following the notifications happen on
//! threads of their own; the frame only takes their messages.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use egui::Context;
use spork_automation::config::CONFIG_SCHEMA_VERSION;
use spork_automation::control::{AutomationClient, Notification, Status};
use spork_automation::ipc::Address;
use spork_automation::runtime::FolderState;

/// How long the app waits before it tries again (spec 9.3).
pub const RETRY: Duration = Duration::from_secs(10);
/// How long after a start of the service the app looks for it.
pub const AFTER_START: Duration = Duration::from_secs(1);

/// Where the hot folders run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The service of the system (Windows service, systemd system unit, LaunchDaemon).
    Service,
    /// The service of the user, or `spork hotfolder run` in a terminal.
    User,
    /// The runtime in the app ("Im Programm ausführen"); it ends with the app.
    InApp,
}

impl Mode {
    /// The Fluent key of its name.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Service => "ui-hotfolder-mode-service",
            Self::User => "ui-hotfolder-mode-user",
            Self::InApp => "ui-hotfolder-mode-in-app",
        }
    }
}

/// The state in the status bar (spec 11.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    /// Connected, and every hot folder is watched.
    Watching,
    /// Connected, and at least one hot folder is paused.
    Paused,
    /// Connected, and at least one input folder cannot be read.
    Error,
    /// Not connected.
    Offline,
}

impl Badge {
    /// The state of `status`; a disabled hot folder does not count as paused.
    #[must_use]
    pub fn of(status: Option<&Status>) -> Self {
        let Some(status) = status else {
            return Self::Offline;
        };
        if status
            .hotfolders
            .iter()
            .any(|h| h.state == FolderState::Error)
        {
            Self::Error
        } else if status
            .hotfolders
            .iter()
            .any(|h| h.enabled && h.state == FolderState::Paused)
        {
            Self::Paused
        } else {
            Self::Watching
        }
    }

    /// The Fluent key of its text.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Watching => "ui-hotfolder-state-watching",
            Self::Paused => "ui-hotfolder-state-paused",
            Self::Error => "ui-hotfolder-state-error",
            Self::Offline => "ui-hotfolder-state-offline",
        }
    }
}

/// Ends the runtime in the app.
pub type Halt = Box<dyn FnOnce() + Send>;

/// A connection as a [`Connect`] makes it.
pub struct Connected {
    /// The calls of spec 10.1.
    pub client: Arc<dyn AutomationClient>,
    /// Where the hot folders run.
    pub mode: Mode,
    /// Version of the service program.
    pub version: String,
    /// The status when the connection was made.
    pub status: Status,
    /// What changes from then on; it ends with the connection.
    pub notifications: Receiver<Notification>,
    /// Ends the runtime in the app; `None` for a service.
    pub halt: Option<Halt>,
}

impl std::fmt::Debug for Connected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connected")
            .field("mode", &self.mode)
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

/// Makes a connection, on a thread of the link: the error is a text for the user.
pub type Connect = Arc<dyn Fn() -> Result<Connected, String> + Send + Sync>;

/// The connection in use.
pub struct Live {
    /// The calls of spec 10.1.
    pub client: Arc<dyn AutomationClient>,
    /// Where the hot folders run.
    pub mode: Mode,
    /// Version of the service program.
    pub version: String,
    /// The latest status.
    pub status: Status,
    halt: Option<Halt>,
    generation: u64,
}

impl std::fmt::Debug for Live {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Live")
            .field("mode", &self.mode)
            .field("version", &self.version)
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

/// What the link tells the shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A connection was made.
    Connected(Mode),
    /// The connection ended.
    Lost(Mode),
    /// The runtime in the app did not start.
    InAppFailed(String),
}

/// Messages of the threads.
enum Message {
    /// A connector finished.
    Attempt {
        in_app: bool,
        result: Result<Connected, String>,
    },
    /// A notification of the connection `generation`.
    Note(u64, Notification),
    /// The notifications of the connection `generation` ended.
    Gone(u64),
}

/// Why the runtime cannot be started in the app now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The hot folders already run somewhere.
    Running,
    /// A connection is being made.
    Busy,
    /// This app cannot run them (no connector).
    Unavailable,
}

/// The link of the app to the hot folders.
pub struct Link {
    connect: Option<Connect>,
    in_app: Option<Connect>,
    live: Option<Live>,
    trying: bool,
    retry_at: Option<Instant>,
    wanted: bool,
    started: bool,
    error: Option<String>,
    generation: u64,
    sender: Sender<Message>,
    receiver: Receiver<Message>,
}

impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Link")
            .field("mode", &self.live.as_ref().map(|l| l.mode))
            .field("trying", &self.trying)
            .field("wanted", &self.wanted)
            .finish_non_exhaustive()
    }
}

impl Default for Link {
    /// A link that never connects (tests, and apps without the hot folder programs).
    fn default() -> Self {
        Self::new(None, None)
    }
}

impl Link {
    /// A link that connects with `connect` and runs the hot folders in the app with `in_app`.
    #[must_use]
    pub fn new(connect: Option<Connect>, in_app: Option<Connect>) -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            connect,
            in_app,
            live: None,
            trying: false,
            retry_at: None,
            wanted: false,
            started: false,
            error: None,
            generation: 0,
            sender,
            receiver,
        }
    }

    /// Once per frame: takes the messages of the threads and tries again when it is time.
    /// `wanted` says that an automation panel is shown.
    pub fn frame(&mut self, ctx: &Context, now: Instant, wanted: bool) -> Vec<Event> {
        let mut events = Vec::new();
        if !self.started {
            self.started = true;
            self.attempt(ctx, false);
        }
        if wanted && !self.wanted {
            self.wanted = true;
            if self.live.is_none() && !self.trying {
                self.retry_at = Some(now);
            }
        }
        while let Ok(message) = self.receiver.try_recv() {
            self.take(ctx, now, message, &mut events);
        }
        if self.live.is_none() && !self.trying && self.wanted {
            match self.retry_at {
                Some(at) if at <= now => {
                    self.retry_at = None;
                    self.attempt(ctx, false);
                }
                Some(at) => ctx.request_repaint_after(at - now),
                None => self.retry_at = Some(now + RETRY),
            }
        }
        events
    }

    fn take(&mut self, ctx: &Context, now: Instant, message: Message, events: &mut Vec<Event>) {
        match message {
            Message::Attempt { in_app, result } => {
                self.trying = false;
                match result {
                    Ok(connected) if self.live.is_some() => {
                        // Two attempts met; the first one stays.
                        if let Some(halt) = connected.halt {
                            halt();
                        }
                    }
                    Ok(connected) => {
                        self.generation += 1;
                        let generation = self.generation;
                        self.follow(ctx, generation, connected.notifications);
                        events.push(Event::Connected(connected.mode));
                        self.live = Some(Live {
                            client: connected.client,
                            mode: connected.mode,
                            version: connected.version,
                            status: connected.status,
                            halt: connected.halt,
                            generation,
                        });
                        self.error = None;
                        self.wanted = true;
                        self.retry_at = None;
                    }
                    Err(error) => {
                        if in_app {
                            events.push(Event::InAppFailed(error));
                        } else {
                            self.error = Some(error);
                        }
                        self.retry_at = Some(now + RETRY);
                    }
                }
            }
            Message::Note(generation, note) => {
                if let Some(live) = self.live.as_mut().filter(|l| l.generation == generation)
                    && let Notification::StatusChanged { status } = note
                {
                    live.status = status;
                }
            }
            Message::Gone(generation) => {
                if self
                    .live
                    .as_ref()
                    .is_some_and(|l| l.generation == generation)
                    && let Some(live) = self.live.take()
                {
                    events.push(Event::Lost(live.mode));
                    self.retry_at = Some(now + RETRY);
                }
            }
        }
    }

    /// Starts a connector on a thread of its own.
    fn attempt(&mut self, ctx: &Context, in_app: bool) {
        let connector = if in_app { &self.in_app } else { &self.connect };
        let Some(connector) = connector.clone() else {
            return;
        };
        self.trying = true;
        let sender = self.sender.clone();
        let ctx = ctx.clone();
        let spawned = thread::Builder::new()
            .name("spork-hotfolder-link".to_owned())
            .spawn(move || {
                let result = connector();
                let _ = sender.send(Message::Attempt { in_app, result });
                ctx.request_repaint();
            });
        if spawned.is_err() {
            self.trying = false;
        }
    }

    /// Hands the notifications of the connection `generation` to the frame.
    fn follow(&self, ctx: &Context, generation: u64, notifications: Receiver<Notification>) {
        let sender = self.sender.clone();
        let ctx = ctx.clone();
        let spawned = thread::Builder::new()
            .name("spork-hotfolder-notes".to_owned())
            .spawn(move || {
                for note in notifications {
                    if sender.send(Message::Note(generation, note)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
                let _ = sender.send(Message::Gone(generation));
                ctx.request_repaint();
            });
        if let Err(e) = spawned {
            tracing::warn!("no thread for the hot folder notifications: {e}");
        }
    }

    /// Starts the runtime in the app ("Im Programm ausführen", spec 9.2).
    ///
    /// # Errors
    /// The hot folders already run, a connection is being made, or this app cannot run them.
    pub fn run_in_app(&mut self, ctx: &Context) -> Result<(), Refusal> {
        if self.live.is_some() {
            return Err(Refusal::Running);
        }
        if self.trying {
            return Err(Refusal::Busy);
        }
        if self.in_app.is_none() {
            return Err(Refusal::Unavailable);
        }
        self.wanted = true;
        self.attempt(ctx, true);
        Ok(())
    }

    /// Ends the runtime in the app; `false` when the hot folders do not run in the app.
    pub fn halt_in_app(&mut self, now: Instant) -> bool {
        if self.live.as_ref().is_none_or(|l| l.mode != Mode::InApp) {
            return false;
        }
        if let Some(halt) = self.live.take().and_then(|mut l| l.halt.take()) {
            // Halting waits for the running jobs to be cancelled.
            let spawned = thread::Builder::new()
                .name("spork-hotfolder-halt".to_owned())
                .spawn(halt);
            if let Err(e) = spawned {
                tracing::warn!("no thread to halt the hot folders: {e}");
            }
        }
        self.retry_at = Some(now + RETRY);
        true
    }

    /// Looks for the service soon, after it was started.
    pub fn look_soon(&mut self, now: Instant) {
        if self.live.is_none() {
            self.wanted = true;
            self.retry_at = Some(now + AFTER_START);
        }
    }

    /// The connection in use.
    #[must_use]
    pub fn live(&self) -> Option<&Live> {
        self.live.as_ref()
    }

    /// Where the hot folders run, when connected.
    #[must_use]
    pub fn mode(&self) -> Option<Mode> {
        self.live.as_ref().map(|l| l.mode)
    }

    /// The state for the status bar; `None` while the link is not wanted (the field is hidden).
    #[must_use]
    pub fn badge(&self) -> Option<Badge> {
        self.wanted
            .then(|| Badge::of(self.live.as_ref().map(|l| &l.status)))
    }

    /// A connection is being made.
    #[must_use]
    pub fn trying(&self) -> bool {
        self.trying
    }

    /// Why the last attempt failed, while not connected.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

impl Drop for Link {
    /// The runtime in the app ends with the app (spec 9.2).
    fn drop(&mut self) {
        if let Some(halt) = self.live.take().and_then(|mut l| l.halt.take()) {
            halt();
        }
    }
}

/// The connector of the services: the service of the system first, then the one of the user.
#[must_use]
pub fn services(client_version: &str) -> Connect {
    let client_version = client_version.to_owned();
    Arc::new(move || {
        let client = spork_hotfolderd::connect(None, &client_version).map_err(|e| e.message())?;
        let mode = if *client.address() == Address::service() {
            Mode::Service
        } else {
            Mode::User
        };
        let version = client.welcome().server_version.clone();
        // Subscribing first: a change between the two calls is not lost.
        let notifications = client.subscribe();
        let status = client.status().map_err(|e| e.to_string())?;
        Ok(Connected {
            client: Arc::new(client),
            mode,
            version,
            status,
            notifications,
            halt: None,
        })
    })
}

/// The connector of the runtime in the app: the configuration of the user (created empty when
/// there is none), the `spork` program next to the app and the library of the user.
#[must_use]
pub fn in_app() -> Connect {
    Arc::new(|| {
        let config = spork_hotfolderd::default_config(false)
            .ok_or_else(|| "the configuration folder of the user is unknown".to_owned())?;
        ensure_config(&config).map_err(|e| format!("{}: {e}", config.display()))?;
        let options = spork_hotfolderd::RunOptions {
            config,
            service: false,
            // Not served: the app talks to the runtime directly.
            address: Address::new(PathBuf::new()),
            cli: spork_hotfolderd::sibling_cli(),
            library_dirs: Vec::new(),
            no_user_library: false,
            log_to_stderr: false,
        };
        let service =
            Arc::new(spork_hotfolderd::start_in_process(&options).map_err(|e| e.message())?);
        let notifications = service.subscribe();
        let status = service.status().map_err(|e| e.to_string())?;
        let halting = Arc::clone(&service);
        Ok(Connected {
            client: service,
            mode: Mode::InApp,
            version: spork_hotfolderd::VERSION.to_owned(),
            status,
            notifications,
            halt: Some(Box::new(move || halting.halt())),
        })
    })
}

/// Writes a configuration without hot folders when `path` does not exist, so that the runtime
/// starts and the rule editor has a file to save into.
///
/// # Errors
/// The folder or the file cannot be written.
pub fn ensure_config(path: &Path) -> std::io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, format!("schema_version = {CONFIG_SCHEMA_VERSION}\n"))
}

#[cfg(test)]
#[path = "link_tests.rs"]
mod tests;
