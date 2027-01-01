// SPDX-License-Identifier: GPL-3.0-or-later

//! Control of a hotfolder runtime (spec `hotfolder` 10.1): the calls of [`AutomationClient`],
//! answered in the process by [`Service`]. The IPC layer carries the same calls as JSON-RPC;
//! the app in "run in the program" mode calls a [`Service`] directly.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::{self, Config, HotfolderConfig};
use crate::exec::{self, JobSpec, Limits};
use crate::finding::{Finding, Severity};
use crate::journal::{Entry, JobState, Journal, last_states, new_job_id, parse_utc};
use crate::owner::read_owner;
use crate::params::{self, Origin};
use crate::retry::Outcome;
use crate::runtime::{self, FolderState, Listener, RuntimeEvent, RuntimeHandle, RuntimeOptions};
use crate::scan::{self, Skip};
use crate::stability;

/// Version of the protocol (`hello`).
pub const PROTOCOL: u32 = 1;
/// Most jobs that one `list_jobs` call returns.
pub const MAX_LIST: usize = 500;
/// How long the planned outputs of `test_file` may take.
const TEST_TIMEOUT: Duration = Duration::from_secs(120);

/// Kind of a failed call (`data.code` of the JSON-RPC error, texts `hotfolder-error-<code>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ErrorCode {
    /// `save_config` with a hash other than that of the file.
    Conflict,
    /// The configuration has errors.
    InvalidConfig,
    /// No hotfolder of that name.
    NoSuchHotfolder,
    /// No job of that id.
    NoSuchJob,
    /// The state does not allow the call.
    NotAllowed,
    /// A file could not be read or written.
    Io,
    /// The parameters of the call are wrong.
    InvalidParams,
    /// The runtime does not run (any more).
    Unavailable,
}

impl ErrorCode {
    /// The code as text, as in `data.code`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Conflict => "conflict",
            Self::InvalidConfig => "invalid-config",
            Self::NoSuchHotfolder => "no-such-hotfolder",
            Self::NoSuchJob => "no-such-job",
            Self::NotAllowed => "not-allowed",
            Self::Io => "io",
            Self::InvalidParams => "invalid-params",
            Self::Unavailable => "unavailable",
        }
    }
}

/// A failed call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlError {
    /// What kind of failure.
    pub code: ErrorCode,
    /// Detail for the log, in English.
    pub message: String,
    /// The findings of an invalid configuration.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<Finding>,
}

impl ControlError {
    /// An error without findings.
    #[must_use]
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            findings: Vec::new(),
        }
    }

    fn io(error: &io::Error) -> Self {
        Self::new(ErrorCode::Io, error.to_string())
    }
}

impl fmt::Display for ControlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code.as_str(), self.message)
    }
}

impl std::error::Error for ControlError {}

/// One hotfolder in [`Status`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotfolderInfo {
    /// Name.
    pub name: String,
    /// `enabled` of the configuration.
    pub enabled: bool,
    /// What it does; a disabled hotfolder counts as paused.
    pub state: FolderState,
    /// Jobs that wait.
    pub waiting: usize,
    /// Running jobs.
    pub running: usize,
    /// Finished in the last 24 hours.
    pub done_24h: usize,
    /// Failed in the last 24 hours.
    pub errors_24h: usize,
    /// The last problem with files, the journal or an action.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

/// Answer of `status`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// What the owner of the state folder wrote (program, PID, machine, start).
    pub owner: Option<String>,
    /// The configuration file, absolute.
    pub config_path: String,
    /// SHA-256 of the configuration in use.
    pub config_hash: String,
    /// The state folder in use, absolute, as the service resolved it (its `logs` folder holds
    /// the logs); older services leave it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_dir: Option<String>,
    /// All hotfolders of the configuration.
    pub hotfolders: Vec<HotfolderInfo>,
}

fn default_limit() -> usize {
    100
}

/// Parameters of `list_jobs`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobQuery {
    /// Only this hotfolder.
    #[serde(default)]
    pub hotfolder: Option<String>,
    /// Only jobs whose last state is one of these.
    #[serde(default)]
    pub states: Vec<JobState>,
    /// Only jobs whose last line is at or after this time (UTC, `2026-01-01T00:00:00Z`).
    #[serde(default)]
    pub since: Option<String>,
    /// Only jobs whose last line has a smaller `seq`; needs `hotfolder` (seq counts per
    /// hotfolder).
    #[serde(default)]
    pub before_seq: Option<u64>,
    /// At most this many, at most [`MAX_LIST`].
    #[serde(default = "default_limit")]
    pub limit: usize,
}

impl Default for JobQuery {
    fn default() -> Self {
        Self {
            hotfolder: None,
            states: Vec::new(),
            since: None,
            before_seq: None,
            limit: default_limit(),
        }
    }
}

/// A job in [`JobList`]: its last journal line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JobSummary {
    /// Name of the hotfolder.
    pub hotfolder: String,
    /// The last line.
    #[serde(flatten)]
    pub entry: Entry,
}

/// Answer of `list_jobs`, the newest first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JobList {
    /// The jobs.
    pub jobs: Vec<JobSummary>,
    /// More jobs match than were returned.
    pub more: bool,
}

/// Answer of `get_job`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JobDetail {
    /// Name of the hotfolder.
    pub hotfolder: String,
    /// Id of the job.
    pub job: String,
    /// All its journal lines, the oldest first.
    pub entries: Vec<Entry>,
    /// The text of its log, if there is one.
    pub log: Option<String>,
}

/// Answer of `get_config`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigText {
    /// The file as it is.
    pub toml: String,
    /// Its SHA-256, the `base_hash` of `save_config`.
    pub hash: String,
    /// The working folder of the service, against which it resolves relative folder paths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_dir: Option<PathBuf>,
}

/// Answer of `save_config`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    /// SHA-256 of the saved file.
    pub hash: String,
    /// The warnings of the check.
    pub findings: Vec<Finding>,
}

/// A parameter value of `test_file` with where it comes from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParamValue {
    /// The value.
    pub value: String,
    /// `sidecar`, `file_name` or `hotfolder`.
    pub origin: String,
}

/// Answer of `test_file`: "this file would be processed as …".
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileTest {
    /// Whether the hotfolder would take the file.
    pub candidate: bool,
    /// Why not, or what is in the way: `not-direct-child`, `not-regular-file`, `not-unicode`,
    /// `outside-input`, `hidden`, `temporary`, `sidecar`, `no-glob-match`, `no-regex-match`,
    /// `too-large`, `locked`, `sidecar-invalid`.
    pub reasons: Vec<String>,
    /// The parameters with their origin.
    pub params: BTreeMap<String, ParamValue>,
    /// The template the job would use.
    pub template: String,
    /// The sidecar file, if there is one.
    pub sidecar: Option<String>,
    /// The files the command line would write (`spork impose --dry-run`); `None` if that
    /// could not be asked.
    pub outputs: Option<Vec<String>>,
    /// The findings of the dry run, if it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_error: Option<serde_json::Value>,
}

/// What `subscribe` delivers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Notification {
    /// A journal line was written.
    JobChanged {
        /// Name of the hotfolder.
        hotfolder: String,
        /// The line.
        entry: Box<Entry>,
    },
    /// The state of a hotfolder changed.
    StatusChanged {
        /// The whole status.
        status: Status,
    },
}

/// The calls of spec 10.1. A [`Service`] answers them in the process; the IPC client of the
/// service answers them through the socket or pipe.
pub trait AutomationClient: Send + Sync {
    /// Overview of all hotfolders.
    ///
    /// # Errors
    /// `unavailable` if the service cannot be reached.
    fn status(&self) -> Result<Status, ControlError>;
    /// Jobs by their last journal line, the newest first.
    ///
    /// # Errors
    /// `no-such-hotfolder`, `invalid-params`, `io`.
    fn list_jobs(&self, query: &JobQuery) -> Result<JobList, ControlError>;
    /// All lines and the log of one job.
    ///
    /// # Errors
    /// `no-such-hotfolder`, `no-such-job`, `io`.
    fn get_job(&self, hotfolder: &str, job: &str) -> Result<JobDetail, ControlError>;
    /// Stops looking at the input folder; running jobs end as usual.
    ///
    /// # Errors
    /// `no-such-hotfolder`, `not-allowed` for a disabled hotfolder.
    fn pause(&self, hotfolder: &str) -> Result<(), ControlError>;
    /// Looks at the input folder again.
    ///
    /// # Errors
    /// As [`AutomationClient::pause`].
    fn resume(&self, hotfolder: &str) -> Result<(), ControlError>;
    /// Ends a waiting or running job on the error path (`E_HF_CANCELLED`).
    ///
    /// # Errors
    /// `no-such-hotfolder`, `no-such-job`, `not-allowed`.
    fn cancel(&self, hotfolder: &str, job: &str) -> Result<(), ControlError>;
    /// Puts the inputs of a failed job back into the queue; the id of the new job.
    ///
    /// # Errors
    /// `no-such-hotfolder`, `no-such-job`, `not-allowed`, `io`.
    fn retry(&self, hotfolder: &str, job: &str) -> Result<String, ControlError>;
    /// Runs the failed actions of a job again.
    ///
    /// # Errors
    /// `no-such-hotfolder`, `no-such-job`, `not-allowed`, `io`.
    fn retry_actions(&self, hotfolder: &str, job: &str) -> Result<(), ControlError>;
    /// The configuration file.
    ///
    /// # Errors
    /// `io`.
    fn get_config(&self) -> Result<ConfigText, ControlError>;
    /// Checks a configuration without saving it.
    ///
    /// # Errors
    /// None in the process; the IPC client may fail with `unavailable`.
    fn validate_config(&self, toml: &str) -> Result<Vec<Finding>, ControlError>;
    /// Saves a configuration and runs it, if it has no errors.
    ///
    /// # Errors
    /// `conflict` if the file is no longer `base_hash`, `invalid-config` with the findings,
    /// `io`.
    fn save_config(&self, toml: &str, base_hash: &str) -> Result<Saved, ControlError>;
    /// How the hotfolder would take a file.
    ///
    /// # Errors
    /// `no-such-hotfolder`.
    fn test_file(&self, hotfolder: &str, path: &Path) -> Result<FileTest, ControlError>;
    /// Journal lines and changes of state from now on.
    fn subscribe(&self) -> Receiver<Notification>;
}

/// SHA-256 of a text, lowercase hex.
#[must_use]
pub fn text_hash(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Checks a parsed configuration; the caller supplies the templates of its library.
pub type Validator = Arc<dyn Fn(&Config) -> Vec<Finding> + Send + Sync>;

/// How a [`Service`] runs.
#[derive(Clone)]
pub struct ServiceOptions {
    /// `hotfolders.toml`.
    pub config_path: PathBuf,
    /// The state folder when the configuration names none (the default of the operating
    /// mode, spec 3.1).
    pub default_state_dir: PathBuf,
    /// Options of the runtime; its `listener` is set by the service.
    pub runtime: RuntimeOptions,
    /// The checks of spec 3.3.
    pub validate: Validator,
}

impl fmt::Debug for ServiceOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServiceOptions")
            .field("config_path", &self.config_path)
            .field("default_state_dir", &self.default_state_dir)
            .field("runtime", &self.runtime)
            .finish_non_exhaustive()
    }
}

/// What a status is made of besides the runtime's snapshot.
#[derive(Debug, Default)]
struct Base {
    config_path: String,
    hash: String,
    state_dir: String,
    /// All hotfolders with `enabled`, in the order of the file.
    hotfolders: Vec<(String, bool)>,
    owner: Option<String>,
}

#[derive(Debug, Default)]
struct Shared {
    subscribers: Mutex<Vec<Sender<Notification>>>,
    base: Mutex<Base>,
}

/// `path` against the working folder of the service, as the runtime resolves it.
fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn send(&self, notification: &Notification) {
        lock(&self.subscribers).retain(|s| s.send(notification.clone()).is_ok());
    }

    fn status(&self, snapshot: &runtime::Snapshot) -> Status {
        let base = lock(&self.base);
        let hotfolders = base
            .hotfolders
            .iter()
            .map(|(name, enabled)| {
                let found = snapshot.hotfolders.get(name);
                HotfolderInfo {
                    name: name.clone(),
                    enabled: *enabled,
                    state: found.map_or(FolderState::Paused, |s| s.state),
                    waiting: found.map_or(0, |s| s.waiting),
                    running: found.map_or(0, |s| s.running),
                    done_24h: found.map_or(0, |s| s.done_24h),
                    errors_24h: found.map_or(0, |s| s.errors_24h),
                    last_error: found.and_then(|s| s.last_error.clone()),
                }
            })
            .collect();
        Status {
            owner: base.owner.clone(),
            config_path: base.config_path.clone(),
            config_hash: base.hash.clone(),
            state_dir: (!base.state_dir.is_empty()).then(|| base.state_dir.clone()),
            hotfolders,
        }
    }
}

struct Inner {
    config: Config,
    handle: Option<RuntimeHandle>,
    /// Set by [`Service::halt`]: nothing starts the runtime again.
    halted: bool,
}

/// A runtime with its configuration file: answers [`AutomationClient`] in the process and
/// starts the runtime again after `save_config`.
pub struct Service {
    options: ServiceOptions,
    inner: Mutex<Inner>,
    shared: Arc<Shared>,
}

impl fmt::Debug for Service {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Service")
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

/// Error findings of a text: the syntax or the checks.
fn check(text: &str, validate: &Validator) -> (Option<Config>, Vec<Finding>) {
    match config::parse(text) {
        Ok(config) => {
            let findings = validate(&config);
            (Some(config), findings)
        }
        Err(finding) => (None, vec![finding]),
    }
}

fn has_errors(findings: &[Finding]) -> bool {
    findings.iter().any(|f| f.severity == Severity::Error)
}

impl Service {
    /// Reads, checks and runs the configuration file.
    ///
    /// # Errors
    /// The findings with errors: of the file (`E_HF_IO` if it cannot be read), of the checks,
    /// or of the start (`E_HF_OWNED`, `E_HF_IO`).
    pub fn start(mut options: ServiceOptions) -> Result<Self, Vec<Finding>> {
        // As the runtime does: the test run starts the program in another folder.
        if let Ok(cli) = std::path::absolute(&options.runtime.cli) {
            options.runtime.cli = cli;
        }
        let text = fs::read_to_string(&options.config_path).map_err(|e| {
            vec![
                Finding::new(crate::finding::codes::IO)
                    .arg("detail", format!("{}: {e}", options.config_path.display())),
            ]
        })?;
        let (config, findings) = check(&text, &options.validate);
        let Some(config) = config.filter(|_| !has_errors(&findings)) else {
            return Err(findings);
        };
        let shared = Arc::new(Shared::default());
        let service = Self {
            options,
            inner: Mutex::new(Inner {
                config: config.clone(),
                handle: None,
                halted: false,
            }),
            shared,
        };
        let handle = service.run(config, &text).map_err(|f| vec![f])?;
        lock(&service.inner).handle = Some(handle);
        Ok(service)
    }

    /// The state folder of the running configuration (spec 3.1).
    #[must_use]
    pub fn current_state_dir(&self) -> PathBuf {
        let inner = lock(&self.inner);
        self.state_dir(&inner.config)
    }

    fn state_dir(&self, config: &Config) -> PathBuf {
        if config.service.state_dir.as_os_str().is_empty() {
            self.options.default_state_dir.clone()
        } else {
            config.service.state_dir.clone()
        }
    }

    /// Starts the runtime on `config`, whose file text is `text`.
    fn run(&self, mut config: Config, text: &str) -> Result<RuntimeHandle, Finding> {
        let state_dir = self.state_dir(&config);
        config.service.state_dir.clone_from(&state_dir);
        {
            let mut base = lock(&self.shared.base);
            // Absolute, so a client in another working folder finds the same files.
            base.config_path = absolute(&self.options.config_path).display().to_string();
            base.state_dir = absolute(&state_dir).display().to_string();
            base.hash = text_hash(text);
            base.hotfolders = config
                .hotfolders
                .iter()
                .map(|h| (h.name.clone(), h.enabled))
                .collect();
        }
        let shared = Arc::clone(&self.shared);
        let listener: Listener = Arc::new(move |event| match event {
            RuntimeEvent::Job { hotfolder, entry } => {
                shared.send(&Notification::JobChanged { hotfolder, entry });
            }
            RuntimeEvent::Status(snapshot) => {
                let status = shared.status(&snapshot);
                shared.send(&Notification::StatusChanged { status });
            }
        });
        // `cli` of the configuration wins over the program next to the service (spec 3.2).
        let mut options = self.runtime_for(&config);
        options.listener = Some(listener);
        let handle = runtime::start(config, options)?;
        lock(&self.shared.base).owner = read_owner(&state_dir);
        Ok(handle)
    }

    /// Ends the runtime (spec 5.5: running attempts are tried again at the next start).
    pub fn stop(self) {
        self.halt();
    }

    /// Ends the runtime of a shared service (the IPC server holds it too); calls after this
    /// answer `unavailable`.
    pub fn halt(&self) {
        let handle = {
            let mut inner = lock(&self.inner);
            inner.halted = true;
            inner.handle.take()
        };
        if let Some(handle) = handle {
            handle.stop();
        }
    }

    fn with_handle<T>(
        &self,
        call: impl FnOnce(&RuntimeHandle, &Config) -> Result<T, ControlError>,
    ) -> Result<T, ControlError> {
        let inner = lock(&self.inner);
        let handle = inner
            .handle
            .as_ref()
            .ok_or_else(|| ControlError::new(ErrorCode::Unavailable, "the runtime does not run"))?;
        call(handle, &inner.config)
    }

    fn hotfolder<'a>(config: &'a Config, name: &str) -> Result<&'a HotfolderConfig, ControlError> {
        config
            .hotfolders
            .iter()
            .find(|h| h.name == name)
            .ok_or_else(|| ControlError::new(ErrorCode::NoSuchHotfolder, name.to_owned()))
    }

    fn enabled<'a>(config: &'a Config, name: &str) -> Result<&'a HotfolderConfig, ControlError> {
        let hotfolder = Self::hotfolder(config, name)?;
        if hotfolder.enabled {
            Ok(hotfolder)
        } else {
            Err(ControlError::new(
                ErrorCode::NotAllowed,
                format!("{name} is disabled"),
            ))
        }
    }

    /// The runtime options with the `cli` of `config` (spec 3.2).
    fn runtime_for(&self, config: &Config) -> RuntimeOptions {
        let mut options = self.options.runtime.clone();
        if !config.service.cli.as_os_str().is_empty() {
            options.cli =
                std::path::absolute(&config.service.cli).unwrap_or(config.service.cli.clone());
        }
        options
    }

    fn config_and_state(&self) -> (Config, PathBuf) {
        let inner = lock(&self.inner);
        let state_dir = self.state_dir(&inner.config);
        (inner.config.clone(), state_dir)
    }
}

/// The text of a skip reason in [`FileTest::reasons`].
fn skip_reason(skip: &Skip) -> &'static str {
    match skip {
        Skip::NotDirectChild => "not-direct-child",
        Skip::NotRegularFile => "not-regular-file",
        Skip::NotUnicode => "not-unicode",
        Skip::OutsideInput => "outside-input",
        Skip::Hidden => "hidden",
        Skip::Temporary => "temporary",
        Skip::Sidecar => "sidecar",
        Skip::NoGlobMatch => "no-glob-match",
        Skip::NoRegexMatch => "no-regex-match",
    }
}

fn origin_text(origin: Origin) -> &'static str {
    match origin {
        Origin::Sidecar => "sidecar",
        Origin::FileName => "file_name",
        Origin::Hotfolder => "hotfolder",
    }
}

impl AutomationClient for Service {
    fn status(&self) -> Result<Status, ControlError> {
        self.with_handle(|handle, _| Ok(self.shared.status(&handle.snapshot())))
    }

    fn list_jobs(&self, query: &JobQuery) -> Result<JobList, ControlError> {
        let (config, state_dir) = self.config_and_state();
        if query.limit > MAX_LIST {
            return Err(ControlError::new(
                ErrorCode::InvalidParams,
                format!("limit is at most {MAX_LIST}"),
            ));
        }
        if query.before_seq.is_some() && query.hotfolder.is_none() {
            return Err(ControlError::new(
                ErrorCode::InvalidParams,
                "before_seq needs hotfolder",
            ));
        }
        let names: Vec<String> = match &query.hotfolder {
            Some(name) => vec![Self::hotfolder(&config, name)?.name.clone()],
            None => config.hotfolders.iter().map(|h| h.name.clone()).collect(),
        };
        let since = match &query.since {
            Some(text) => Some(parse_utc(text).ok_or_else(|| {
                ControlError::new(ErrorCode::InvalidParams, format!("since: {text}"))
            })?),
            None => None,
        };
        let mut jobs = Vec::new();
        for name in names {
            let (entries, _) =
                Journal::load(&state_dir, &name).map_err(|e| ControlError::io(&e))?;
            for entry in last_states(&entries) {
                let wanted = (query.states.is_empty() || query.states.contains(&entry.state))
                    && since.is_none_or(|since| parse_utc(&entry.at).is_some_and(|at| at >= since))
                    && query.before_seq.is_none_or(|before| entry.seq < before);
                if wanted {
                    jobs.push(JobSummary {
                        hotfolder: name.clone(),
                        entry,
                    });
                }
            }
        }
        // The newest first: by time, then by the order of the journal.
        jobs.sort_by(|a, b| {
            (&b.entry.at, b.entry.seq, &b.hotfolder).cmp(&(&a.entry.at, a.entry.seq, &a.hotfolder))
        });
        let more = jobs.len() > query.limit;
        jobs.truncate(query.limit);
        Ok(JobList { jobs, more })
    }

    fn get_job(&self, hotfolder: &str, job: &str) -> Result<JobDetail, ControlError> {
        let (config, state_dir) = self.config_and_state();
        let name = Self::hotfolder(&config, hotfolder)?.name.clone();
        let (entries, _) = Journal::load(&state_dir, &name).map_err(|e| ControlError::io(&e))?;
        let entries: Vec<Entry> = entries.into_iter().filter(|e| e.job == job).collect();
        let Some(first) = entries.first() else {
            return Err(ControlError::new(ErrorCode::NoSuchJob, job.to_owned()));
        };
        let log = fs::read_to_string(exec::log_path(&state_dir, &name, first.now, job)).ok();
        Ok(JobDetail {
            hotfolder: name,
            job: job.to_owned(),
            entries,
            log,
        })
    }

    fn pause(&self, hotfolder: &str) -> Result<(), ControlError> {
        self.with_handle(|handle, config| {
            Self::enabled(config, hotfolder)?;
            handle.pause(hotfolder, true)
        })
    }

    fn resume(&self, hotfolder: &str) -> Result<(), ControlError> {
        self.with_handle(|handle, config| {
            Self::enabled(config, hotfolder)?;
            handle.pause(hotfolder, false)
        })
    }

    fn cancel(&self, hotfolder: &str, job: &str) -> Result<(), ControlError> {
        self.with_handle(|handle, config| {
            Self::enabled(config, hotfolder)?;
            handle.cancel(hotfolder, job)
        })
    }

    fn retry(&self, hotfolder: &str, job: &str) -> Result<String, ControlError> {
        self.with_handle(|handle, config| {
            Self::enabled(config, hotfolder)?;
            handle.retry(hotfolder, job)
        })
    }

    fn retry_actions(&self, hotfolder: &str, job: &str) -> Result<(), ControlError> {
        self.with_handle(|handle, config| {
            Self::enabled(config, hotfolder)?;
            handle.retry_actions(hotfolder, job)
        })
    }

    fn get_config(&self) -> Result<ConfigText, ControlError> {
        let toml =
            fs::read_to_string(&self.options.config_path).map_err(|e| ControlError::io(&e))?;
        let hash = text_hash(&toml);
        Ok(ConfigText {
            toml,
            hash,
            base_dir: std::env::current_dir().ok(),
        })
    }

    fn validate_config(&self, toml: &str) -> Result<Vec<Finding>, ControlError> {
        Ok(check(toml, &self.options.validate).1)
    }

    fn save_config(&self, toml: &str, base_hash: &str) -> Result<Saved, ControlError> {
        let mut inner = lock(&self.inner);
        if inner.halted {
            return Err(ControlError::new(
                ErrorCode::Unavailable,
                "the runtime does not run",
            ));
        }
        let current =
            fs::read_to_string(&self.options.config_path).map_err(|e| ControlError::io(&e))?;
        if text_hash(&current) != base_hash {
            return Err(ControlError::new(
                ErrorCode::Conflict,
                "the file changed since it was read",
            ));
        }
        let (config, findings) = check(toml, &self.options.validate);
        let Some(config) = config.filter(|_| !has_errors(&findings)) else {
            return Err(ControlError {
                code: ErrorCode::InvalidConfig,
                message: "the configuration has errors".to_owned(),
                findings,
            });
        };
        write_atomic(&self.options.config_path, toml).map_err(|e| ControlError::io(&e))?;
        // The new configuration runs from now on; running attempts are tried again (5.5).
        if let Some(handle) = inner.handle.take() {
            handle.stop();
        }
        match self.run(config.clone(), toml) {
            Ok(handle) => {
                inner.handle = Some(handle);
                inner.config = config;
            }
            Err(finding) => {
                // The old configuration goes on; the file holds the new one.
                let old = inner.config.clone();
                inner.handle = self.run(old, &current).ok();
                return Err(ControlError {
                    code: ErrorCode::Io,
                    message: "the new configuration did not start".to_owned(),
                    findings: vec![finding],
                });
            }
        }
        Ok(Saved {
            hash: text_hash(toml),
            findings,
        })
    }

    fn test_file(&self, hotfolder: &str, path: &Path) -> Result<FileTest, ControlError> {
        let (config, state_dir) = self.config_and_state();
        let folder = Self::hotfolder(&config, hotfolder)?;
        let input_dir =
            std::path::absolute(&folder.input_dir).unwrap_or_else(|_| folder.input_dir.clone());
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        let mut reasons = Vec::new();
        if let Err(skip) = scan::classify(&input_dir, &path, folder) {
            reasons.push(skip_reason(&skip).to_owned());
        } else if path.exists()
            && scan::list_candidates(&input_dir, folder).is_ok_and(|c| !c.contains(&path))
        {
            // The data source of another input: discovery leaves it out.
            reasons.push("data-source".to_owned());
        }
        match stability::probe(&path) {
            Some(probe) => {
                if scan::too_large(probe.size, folder) {
                    reasons.push("too-large".to_owned());
                }
                if !probe.openable {
                    reasons.push("locked".to_owned());
                }
            }
            None if reasons.is_empty() => reasons.push("not-regular-file".to_owned()),
            None => {}
        }
        let first = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let paths = vec![path.clone()];
        let (sidecar_file, sidecar) = if folder.sidecar {
            match params::load_sidecar(&paths) {
                Ok(Some((file, sidecar))) => (Some(file), Some(sidecar)),
                Ok(None) => (None, None),
                Err(_) => {
                    reasons.push("sidecar-invalid".to_owned());
                    (Some(params::sidecar_path(&path)), None)
                }
            }
        } else {
            (None, None)
        };
        let resolved = params::resolve(folder, &first, sidecar.as_ref());
        let template = sidecar
            .as_ref()
            .and_then(|s| s.template.clone())
            .unwrap_or_else(|| folder.template.clone());
        let candidate = reasons.is_empty();
        let (outputs, output_error) = if candidate {
            let now = self.options.runtime.clock.now_unix();
            match runtime::plan_spec(folder, &input_dir, vec![path.clone()], now) {
                Ok(spec) => planned_outputs(
                    &self.runtime_for(&config),
                    &config,
                    &state_dir,
                    folder,
                    &spec,
                ),
                Err(finding) => (None, serde_json::to_value(&finding).ok()),
            }
        } else {
            (None, None)
        };
        Ok(FileTest {
            candidate,
            reasons,
            params: resolved
                .into_iter()
                .map(|(name, (value, origin))| {
                    (
                        name,
                        ParamValue {
                            value,
                            origin: origin_text(origin).to_owned(),
                        },
                    )
                })
                .collect(),
            template,
            sidecar: sidecar_file.map(|p| p.display().to_string()),
            outputs,
            output_error,
        })
    }

    fn subscribe(&self) -> Receiver<Notification> {
        let (sender, receiver) = channel();
        lock(&self.shared.subscribers).push(sender);
        receiver
    }
}

/// The output names of a dry run of the command line (lücke H2) with the request the runtime
/// would make, relative to the output folder (with the sidecar's `output_subdir`).
fn planned_outputs(
    runtime: &RuntimeOptions,
    config: &Config,
    state_dir: &Path,
    folder: &HotfolderConfig,
    spec: &JobSpec,
) -> (Option<Vec<String>>, Option<serde_json::Value>) {
    let staging = state_dir.join("test").join(new_job_id());
    let staging = std::path::absolute(&staging).unwrap_or(staging);
    let out = exec::out_dir(&staging);
    if fs::create_dir_all(&out).is_err() {
        return (None, None);
    }
    let mut service = config.service.clone();
    service.state_dir = state_dir.to_path_buf();
    runtime::absolute_paths(&mut service);
    let mut extra = runtime.extra_args.clone();
    extra.push("--dry-run".to_owned());
    let command = exec::command(&service, &runtime.cli, &extra, spec, &staging);
    let limits = Limits {
        timeout: TEST_TIMEOUT,
        memory_mb: folder.memory_mb,
    };
    let result = exec::run(command, &staging, limits, &AtomicBool::new(false));
    let _ = fs::remove_dir_all(&staging);
    let Some(json) = result.json else {
        return (None, None);
    };
    if result.outcome != Outcome::Exit(0) {
        return (None, Some(json));
    }
    let names = json.get("files").and_then(|f| f.as_array()).map(|files| {
        files
            .iter()
            .filter_map(|f| f.get("path")?.as_str())
            .map(|p| {
                let p = Path::new(p);
                let name = p
                    .strip_prefix(&out)
                    .unwrap_or(p)
                    .to_string_lossy()
                    .replace('\\', "/");
                match &spec.output_subdir {
                    Some(subdir) => format!("{}/{name}", subdir.trim_end_matches(['/', '\\'])),
                    None => name,
                }
            })
            .collect()
    });
    (names, None)
}

/// Writes a file through a temporary file in the same folder.
fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temporary = dir.join(format!(".{name}.{}.tmp", new_job_id()));
    fs::write(&temporary, text)?;
    fs::rename(&temporary, path).inspect_err(|_| {
        let _ = fs::remove_file(&temporary);
    })
}
