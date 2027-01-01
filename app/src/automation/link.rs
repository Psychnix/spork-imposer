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

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use egui::Context;
use jiff::Timestamp;
use spork_automation::config::CONFIG_SCHEMA_VERSION;
use spork_automation::control::{
    AutomationClient, ConfigText, ControlError, ErrorCode, FileTest, JobDetail, JobSummary,
    Notification, Saved, Status,
};
use spork_automation::ipc::Address;
use spork_automation::runtime::FolderState;

use super::cli::CliForm;
use super::desk::{self, Act, Ask, Desk, Filter, FolderStats, Folders};
use super::rules::Rules;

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
    /// An action of the panels was carried out: the id of a new job for `retry`, or why it
    /// failed.
    Acted(Act, Result<Option<String>, String>),
    /// The rule editor saved the configuration, or deleted the named hot folder from it; or
    /// why that failed (a conflict is shown in the editor instead).
    Saved(Option<String>, Result<(), String>),
}

/// The kinds of questions of the panels, each at most once on its way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// The configuration.
    Config,
    /// The queue.
    Queue,
    /// A page of the log.
    Log,
    /// The details of a job.
    Job,
    /// The statistics.
    Stats,
}

/// An answer to a question of the panels.
enum Answer {
    Config(Result<(ConfigText, Folders), ControlError>),
    Checked {
        ticket: u64,
        toml: String,
        result: Result<Vec<spork_automation::Finding>, ControlError>,
    },
    Saved {
        toml: String,
        deleted: Option<String>,
        result: Result<Saved, ControlError>,
    },
    Tested {
        ticket: u64,
        hotfolder: String,
        result: Result<FileTest, ControlError>,
    },
    Queue(Result<(Vec<JobSummary>, bool), ControlError>),
    Log {
        ticket: u64,
        filter: Filter,
        since: Option<String>,
        append: bool,
        result: Result<(Vec<JobSummary>, bool), ControlError>,
    },
    Job {
        ticket: u64,
        result: Result<JobDetail, ControlError>,
    },
    Stats(Result<(Vec<FolderStats>, String, bool), ControlError>),
    Acted(Act, Result<Option<String>, ControlError>),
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
    /// The answer to a question of the panels on the connection `generation`.
    Answer(u64, Answer),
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
    /// What the panels show.
    desk: Desk,
    /// The questions on their way.
    pending: BTreeSet<Kind>,
    /// The questions to ask again once their answer is there (something changed meanwhile).
    again: BTreeSet<Kind>,
    /// Why the last question of a kind failed; it is not asked by itself again.
    failures: BTreeMap<Kind, String>,
    /// The number of the latest page of the log asked for: older answers are dropped.
    log_ticket: u64,
    /// The job notifications that came while the queue or the log was read: they are taken
    /// again into the list that answers, which may have been read before them.
    held: Vec<(String, spork_automation::journal::Entry)>,
    /// The number of the latest details asked for.
    job_ticket: u64,
    /// The job whose details were asked for last: a notification about it reads them again.
    wanted_job: Option<(String, String)>,
    /// The draft of the rule editor; it outlasts a lost connection.
    rules: Option<Rules>,
    /// The settings of the notification area (`hotfolder.md` 11.2).
    tray: super::tray::Tray,
    /// The number of the latest check of the draft: older answers are dropped.
    check_ticket: u64,
    /// The number of the latest file test: an answer to an earlier one is dropped.
    test_ticket: u64,
    /// What the command line generator is filled in with.
    pub cli: CliForm,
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
            desk: Desk::default(),
            pending: BTreeSet::new(),
            again: BTreeSet::new(),
            failures: BTreeMap::new(),
            log_ticket: 0,
            job_ticket: 0,
            held: Vec::new(),
            wanted_job: None,
            rules: None,
            tray: super::tray::Tray::default(),
            cli: CliForm::default(),
            check_ticket: 0,
            test_ticket: 0,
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
                        self.forget();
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
                if self
                    .live
                    .as_ref()
                    .is_some_and(|l| l.generation == generation)
                {
                    self.note(ctx, note);
                }
            }
            Message::Answer(generation, answer) => {
                if self
                    .live
                    .as_ref()
                    .is_some_and(|l| l.generation == generation)
                {
                    self.answer(ctx, answer, events);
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
                    self.forget();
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

    /// Drops what the panels showed of a connection.
    fn forget(&mut self) {
        self.desk = Desk::default();
        self.pending.clear();
        self.again.clear();
        self.failures.clear();
        self.held.clear();
        self.wanted_job = None;
        // The answer of a save on the lost connection is dropped: the draft may be saved again.
        if let Some(rules) = self.rules.as_mut() {
            rules.saving = false;
            // A check on its way is dropped with the connection: the kept draft is checked
            // again once there is a link.
            if rules.dirty() && rules.changed_at.is_none() {
                rules.changed_at = Some(Instant::now());
            }
        }
    }

    /// Takes a notification of the connection in use.
    fn note(&mut self, ctx: &Context, note: Notification) {
        match note {
            Notification::StatusChanged { status } => {
                let Some(live) = self.live.as_mut() else {
                    return;
                };
                let changed = live.status.config_hash != status.config_hash;
                live.status = status;
                if changed {
                    // A saved configuration restarts the service: hot folders may be gone and
                    // their jobs with them, without a notification for each.
                    self.refresh(ctx);
                }
            }
            Notification::JobChanged { hotfolder, entry } => {
                if self.pending.contains(&Kind::Queue) || self.pending.contains(&Kind::Log) {
                    self.held.push((hotfolder.clone(), (*entry).clone()));
                }
                self.desk.take(&hotfolder, &entry);
                if self
                    .wanted_job
                    .as_ref()
                    .is_some_and(|(h, j)| *h == hotfolder && *j == entry.job)
                {
                    self.ask(
                        ctx,
                        Ask::Job {
                            hotfolder,
                            job: entry.job,
                        },
                    );
                }
            }
        }
    }

    /// Takes an answer to a question of the panels.
    fn answer(&mut self, ctx: &Context, answer: Answer, events: &mut Vec<Event>) {
        let kind = match &answer {
            Answer::Config(_) => Some(Kind::Config),
            Answer::Queue(_) => Some(Kind::Queue),
            Answer::Stats(_) => Some(Kind::Stats),
            Answer::Log { .. }
            | Answer::Job { .. }
            | Answer::Acted(..)
            | Answer::Checked { .. }
            | Answer::Saved { .. }
            | Answer::Tested { .. } => None,
        };
        if let Some(kind) = kind {
            self.pending.remove(&kind);
        }
        match answer {
            Answer::Config(result) => match result {
                Ok((text, folders)) => {
                    self.failures.remove(&Kind::Config);
                    self.desk.folders = Some(folders);
                    let before = self.rules.as_ref().map(|r| r.base.hash.clone());
                    Rules::adopt(&mut self.rules, text);
                    if self.rules.as_ref().map(|r| r.base.hash.clone()) != before {
                        // A file test on its way ran against the settings before.
                        self.test_ticket += 1;
                    }
                }
                Err(e) => {
                    self.failures.insert(Kind::Config, e.to_string());
                }
            },
            Answer::Queue(result) => match result {
                Ok((jobs, more)) => {
                    self.failures.remove(&Kind::Queue);
                    self.desk.queue = Some(jobs);
                    self.desk.queue_more = more;
                    for (hotfolder, entry) in &self.held {
                        self.desk.take_queue(hotfolder, entry);
                    }
                }
                Err(e) => {
                    self.failures.insert(Kind::Queue, e.to_string());
                }
            },
            Answer::Log {
                ticket,
                filter,
                since,
                append,
                result,
            } => {
                if ticket != self.log_ticket {
                    return;
                }
                self.pending.remove(&Kind::Log);
                self.desk.log_busy = false;
                match result {
                    Ok((jobs, more)) => {
                        self.failures.remove(&Kind::Log);
                        let log = &mut self.desk.log;
                        if append {
                            log.jobs.extend(jobs);
                        } else {
                            let text = std::mem::take(&mut log.filter.text);
                            log.filter = Filter { text, ..filter };
                            log.asked = None;
                            log.since = since;
                            log.jobs = jobs;
                        }
                        log.more = more;
                        log.loaded = true;
                        for (hotfolder, entry) in &self.held {
                            self.desk.take_log(hotfolder, entry);
                        }
                    }
                    Err(e) => {
                        self.failures.insert(Kind::Log, e.to_string());
                    }
                }
            }
            Answer::Job { ticket, result } => {
                if ticket != self.job_ticket {
                    return;
                }
                self.pending.remove(&Kind::Job);
                match result {
                    Ok(detail) => {
                        self.failures.remove(&Kind::Job);
                        self.desk.detail = Some(detail);
                    }
                    Err(e) => {
                        self.desk.detail = None;
                        self.failures.insert(Kind::Job, e.to_string());
                    }
                }
            }
            Answer::Stats(result) => {
                self.desk.stats_busy = false;
                match result {
                    Ok((stats, at, partial)) => {
                        self.failures.remove(&Kind::Stats);
                        self.desk.stats = Some((stats, at));
                        self.desk.stats_partial = partial;
                    }
                    Err(e) => {
                        self.failures.insert(Kind::Stats, e.to_string());
                    }
                }
            }
            Answer::Acted(act, result) => {
                events.push(Event::Acted(act, result.map_err(|e| e.to_string())));
            }
            Answer::Checked {
                ticket,
                toml,
                result,
            } => {
                if ticket == self.check_ticket
                    && let Some(rules) = self.rules.as_mut()
                {
                    match result {
                        Ok(findings) => rules.checked = Some((toml, findings)),
                        Err(e) => tracing::warn!("the draft could not be checked: {e}"),
                    }
                }
            }
            Answer::Saved {
                toml,
                deleted,
                result,
            } => self.saved(ctx, toml, deleted, result, events),
            Answer::Tested {
                ticket,
                hotfolder,
                result,
            } => {
                if ticket == self.test_ticket
                    && let Some(rules) = self.rules.as_mut()
                {
                    rules.test = Some((hotfolder, result.map_err(|e| e.to_string())));
                }
            }
        }
        if !self.pending.contains(&Kind::Queue) && !self.pending.contains(&Kind::Log) {
            self.held.clear();
        }
        if let Some(kind) = kind
            && self.again.remove(&kind)
        {
            match kind {
                Kind::Config => self.ask(ctx, Ask::Config),
                Kind::Queue => self.ask(ctx, Ask::Queue),
                Kind::Stats => self.ask(ctx, Ask::Stats),
                Kind::Log | Kind::Job => {}
            }
        }
    }

    /// Takes the answer to a save of the rule editor.
    fn saved(
        &mut self,
        ctx: &Context,
        toml: String,
        deleted: Option<String>,
        result: Result<Saved, ControlError>,
        events: &mut Vec<Event>,
    ) {
        let Some(rules) = self.rules.as_mut() else {
            return;
        };
        rules.saving = false;
        match result {
            Ok(saved) => {
                rules.saved(toml, saved.hash, saved.findings, deleted.as_deref());
                // A check still on its way is about a text before the save: its answer is
                // dropped, the save brought its own findings. So is a file test on its way: it
                // ran against the settings before the save.
                self.check_ticket += 1;
                self.test_ticket += 1;
                if deleted.is_some() && rules.dirty() {
                    // The kept draft lost a hot folder: its findings are checked again.
                    rules.checked = None;
                    rules.changed(Instant::now());
                }
                events.push(Event::Saved(deleted, Ok(())));
                // The folders of the other panels follow the saved file.
                self.ask(ctx, Ask::Config);
            }
            Err(e) => {
                match e.code {
                    ErrorCode::Conflict => {
                        rules.conflict = true;
                        // The newer file, for "Entwurf behalten".
                        self.ask(ctx, Ask::Config);
                    }
                    ErrorCode::InvalidConfig => {
                        rules.checked = Some((toml, e.findings.clone()));
                        rules.refused = Some(e.to_string());
                    }
                    _ => rules.refused = Some(e.to_string()),
                }
                if e.code != ErrorCode::Conflict {
                    events.push(Event::Saved(deleted, Err(e.to_string())));
                }
            }
        }
    }

    /// The link with the settings of the notification area at their places.
    #[must_use]
    pub fn with_tray(mut self, tray: super::tray::Tray) -> Self {
        self.tray = tray;
        self
    }

    /// The settings of the notification area (`hotfolder.md` 11.2).
    #[must_use]
    pub fn tray(&self) -> &super::tray::Tray {
        &self.tray
    }

    /// Changes a setting of the notification area.
    pub fn tray_op(&mut self, op: super::tray::TrayOp) {
        self.tray.apply(op);
    }

    /// The draft of the rule editor, once the configuration was read.
    #[must_use]
    pub fn rules(&self) -> Option<&Rules> {
        self.rules.as_ref()
    }

    /// The draft of the rule editor, to be edited.
    pub fn rules_mut(&mut self) -> Option<&mut Rules> {
        self.rules.as_mut()
    }

    /// Once per frame of the rule editor: checks the draft once the delay after the last
    /// change has passed.
    pub fn tick_rules(&mut self, ctx: &Context, now: Instant) {
        // Offline the check waits: the change stays due until the link is back.
        if self.live.is_none() {
            return;
        }
        let Some(rules) = self.rules.as_mut() else {
            return;
        };
        if let Some(changed) = rules.changed_at {
            let wait = super::rules::CHECK_DELAY.saturating_sub(now.duration_since(changed));
            if !wait.is_zero() {
                ctx.request_repaint_after(wait);
                return;
            }
        }
        if let Some(toml) = rules.due(now) {
            self.ask(ctx, Ask::Check(toml));
        }
    }

    /// Saves the draft of the rule editor.
    pub fn save_rules(&mut self, ctx: &Context) {
        let Some(rules) = self.rules.as_mut() else {
            return;
        };
        if rules.saving || self.live.is_none() {
            return;
        }
        match rules.text() {
            Ok(toml) => {
                rules.saving = true;
                rules.refused = None;
                let base_hash = rules.base.hash.clone();
                self.ask(
                    ctx,
                    Ask::Save {
                        toml,
                        base_hash,
                        deleted: None,
                    },
                );
            }
            Err(finding) => rules.refused = Some(finding.code),
        }
    }

    /// Deletes a hot folder from the saved configuration (12.1); a new one that was never
    /// saved only leaves the draft.
    pub fn delete_hotfolder(&mut self, ctx: &Context, name: &str) {
        let Some(rules) = self.rules.as_mut() else {
            return;
        };
        if rules.saving {
            return;
        }
        let saved = Rules::read(rules.base.clone()).is_some_and(|r| r.position(name).is_some());
        if !saved {
            if let Some(at) = rules.position(name) {
                rules.remove(at);
                rules.changed(Instant::now());
            }
            return;
        }
        if self.live.is_none() {
            return;
        }
        match rules.without(name) {
            Ok(toml) => {
                rules.saving = true;
                rules.refused = None;
                let base_hash = rules.base.hash.clone();
                self.ask(
                    ctx,
                    Ask::Save {
                        toml,
                        base_hash,
                        deleted: Some(name.to_owned()),
                    },
                );
            }
            Err(finding) => rules.refused = Some(finding.code),
        }
    }

    /// Throws the changes of the draft away and reads the file again.
    pub fn discard_rules(&mut self, ctx: &Context) {
        // A save on its way becomes the draft when it answers: nothing to throw away before.
        if self.rules.as_ref().is_some_and(|r| r.saving) {
            return;
        }
        Rules::discard(&mut self.rules);
        // A check still on its way is about the thrown-away draft: its answer is dropped.
        self.check_ticket += 1;
        self.ask(ctx, Ask::Config);
    }

    /// Asks the service how a hot folder would take a file.
    pub fn test_file(&mut self, ctx: &Context, hotfolder: &str, path: PathBuf) {
        if let Some(rules) = self.rules.as_mut() {
            rules.test = None;
        }
        self.ask(
            ctx,
            Ask::Test {
                hotfolder: hotfolder.to_owned(),
                path,
            },
        );
    }

    /// Asks the client for what a panel shows, on a thread of its own. Without a connection
    /// nothing happens. A question of a kind that is on its way is asked again once its answer
    /// is there; a newer page of the log or newer details replace the older ones.
    pub fn ask(&mut self, ctx: &Context, ask: Ask) {
        let Some(live) = self.live.as_ref() else {
            return;
        };
        let client = Arc::clone(&live.client);
        let generation = live.generation;
        let names: Vec<String> = live
            .status
            .hotfolders
            .iter()
            .map(|h| h.name.clone())
            .collect();
        let kind = match &ask {
            Ask::Config => Some(Kind::Config),
            Ask::Queue => Some(Kind::Queue),
            Ask::Stats => Some(Kind::Stats),
            Ask::Log(_)
            | Ask::More
            | Ask::Job { .. }
            | Ask::Act(_)
            | Ask::Check(_)
            | Ask::Save { .. }
            | Ask::Test { .. } => None,
        };
        if let Some(kind) = kind {
            if self.pending.contains(&kind) {
                self.again.insert(kind);
                return;
            }
            self.pending.insert(kind);
        }
        let now = Timestamp::now();
        let work: Box<dyn FnOnce() -> Answer + Send> = match ask {
            Ask::Config => Box::new(move || {
                Answer::Config(client.get_config().and_then(|text| {
                    let findings = client.validate_config(&text.toml)?;
                    let folders = Folders::read(&text, findings);
                    Ok((text, folders))
                }))
            }),
            Ask::Queue => Box::new(move || Answer::Queue(desk::read_queue(&*client, &names))),
            Ask::Log(filter) => {
                self.desk.log.asked = Some(filter.clone());
                self.log_ticket += 1;
                self.pending.insert(Kind::Log);
                self.desk.log_busy = true;
                let ticket = self.log_ticket;
                let query = filter.query(now);
                Box::new(move || Answer::Log {
                    ticket,
                    since: query.since.clone(),
                    append: false,
                    result: desk::next_page(&*client, &query, &[], &names),
                    filter,
                })
            }
            Ask::More => {
                if self.pending.contains(&Kind::Log) || !self.desk.log.more {
                    return;
                }
                self.log_ticket += 1;
                self.pending.insert(Kind::Log);
                self.desk.log_busy = true;
                let ticket = self.log_ticket;
                let log = &self.desk.log;
                let mut query = log.filter.query(now);
                query.since.clone_from(&log.since);
                let shown = log.jobs.clone();
                let filter = log.filter.clone();
                let since = log.since.clone();
                Box::new(move || Answer::Log {
                    ticket,
                    filter,
                    since,
                    append: true,
                    result: desk::next_page(&*client, &query, &shown, &names),
                })
            }
            Ask::Job { hotfolder, job } => {
                self.wanted_job = Some((hotfolder.clone(), job.clone()));
                self.job_ticket += 1;
                self.pending.insert(Kind::Job);
                let ticket = self.job_ticket;
                Box::new(move || Answer::Job {
                    ticket,
                    result: client.get_job(&hotfolder, &job),
                })
            }
            Ask::Stats => {
                self.desk.stats_busy = true;
                Box::new(move || {
                    Answer::Stats(
                        desk::read_month(&*client, &names, now).map(|(jobs, partial)| {
                            (desk::stats(&jobs, &names, now), desk::stamp(now), partial)
                        }),
                    )
                })
            }
            Ask::Act(act) => Box::new(move || {
                let result = act.run(&*client);
                Answer::Acted(act, result)
            }),
            Ask::Check(toml) => {
                self.check_ticket += 1;
                let ticket = self.check_ticket;
                Box::new(move || Answer::Checked {
                    ticket,
                    result: client.validate_config(&toml),
                    toml,
                })
            }
            Ask::Save {
                toml,
                base_hash,
                deleted,
            } => Box::new(move || Answer::Saved {
                result: client.save_config(&toml, &base_hash),
                toml,
                deleted,
            }),
            Ask::Test { hotfolder, path } => {
                self.test_ticket += 1;
                let ticket = self.test_ticket;
                Box::new(move || Answer::Tested {
                    ticket,
                    result: client.test_file(&hotfolder, &path),
                    hotfolder,
                })
            }
        };
        let sender = self.sender.clone();
        let ctx = ctx.clone();
        let spawned = thread::Builder::new()
            .name("spork-hotfolder-ask".to_owned())
            .spawn(move || {
                let _ = sender.send(Message::Answer(generation, work()));
                ctx.request_repaint();
            });
        if let Err(e) = spawned {
            tracing::warn!("no thread for a hot folder question: {e}");
            if let Some(kind) = kind {
                self.pending.remove(&kind);
            }
        }
    }

    /// Sets the text the log looks for in the names of the inputs; it asks nothing.
    pub fn find_in_log(&mut self, text: &str) {
        text.clone_into(&mut self.desk.log.filter.text);
    }

    /// Forgets the failures, so that the panels ask again (`F5`).
    pub fn reload(&mut self, ctx: &Context) {
        self.failures.clear();
        self.refresh(ctx);
    }

    /// Reads again what the panels show.
    fn refresh(&mut self, ctx: &Context) {
        if self.desk.folders.is_some() {
            self.ask(ctx, Ask::Config);
        }
        if self.desk.queue.is_some() {
            self.ask(ctx, Ask::Queue);
        }
        if self.desk.log.loaded {
            let filter = self.desk.log.wanted();
            self.ask(ctx, Ask::Log(filter));
        }
        if self.desk.stats.is_some() {
            self.ask(ctx, Ask::Stats);
        }
        if let Some((hotfolder, job)) = self.wanted_job.clone() {
            self.ask(ctx, Ask::Job { hotfolder, job });
        }
    }

    /// What the panels show.
    #[must_use]
    pub fn desk(&self) -> &Desk {
        &self.desk
    }

    /// A question of this kind is on its way.
    #[must_use]
    pub fn asking(&self, kind: Kind) -> bool {
        self.pending.contains(&kind)
    }

    /// Why the last question of this kind failed.
    #[must_use]
    pub fn failure(&self, kind: Kind) -> Option<&str> {
        self.failures.get(&kind).map(String::as_str)
    }

    /// Whether a panel should ask for this kind now: connected, never read, not on its way and
    /// not failed.
    #[must_use]
    pub fn needs(&self, kind: Kind) -> bool {
        if self.live.is_none() || self.pending.contains(&kind) || self.failures.contains_key(&kind)
        {
            return false;
        }
        match kind {
            Kind::Config => self.desk.folders.is_none(),
            Kind::Queue => self.desk.queue.is_none(),
            Kind::Log => !self.desk.log.loaded,
            Kind::Stats => self.desk.stats.is_none(),
            Kind::Job => false,
        }
    }

    /// Ends the runtime in the app; `false` when the hot folders do not run in the app.
    pub fn halt_in_app(&mut self, now: Instant) -> bool {
        if self.live.as_ref().is_none_or(|l| l.mode != Mode::InApp) {
            return false;
        }
        self.forget();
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
