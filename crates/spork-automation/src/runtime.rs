// SPDX-License-Identifier: GPL-3.0-or-later

//! The hotfolder runtime (spec `hotfolder` 4, 5, 6.1 and 9.1).
//!
//! One control thread looks at the input folders, keeps the journals and the queue and takes
//! over the results. Each running job has a worker thread that calls the command line. Only
//! the control thread writes journals and moves files.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::actions::{self, Context as ActionContext, Subject};
use crate::clock::Clock;
use crate::config::{Action, Config, Done, HotfolderConfig, Language, Mode, ServiceConfig};
use crate::control::{ControlError, ErrorCode};
use crate::exec::{self, AttemptResult, JobSpec, Limits, Report};
use crate::finding::{Finding, codes};
use crate::group::{Batcher, group_key};
use crate::journal::{
    ActionResult, Entry, InputRecord, JobError, JobState, Journal, JournalListener, MovedFile,
    actions_unfinished, format_utc, last_states, new_job_id, parse_utc, sha256_file,
};
use crate::names::{Vars, expand_pattern};
use crate::owner::OwnerLock;
use crate::params::{self, Origin, sidecar_path};
use crate::queue::Scheduler;
use crate::retention;
use crate::retry::{Decision, Outcome, decide, input_code};
use crate::scan;
use crate::stability::{self, StabilityTracker, Verdict};
use crate::watch::Watcher;

/// Name of the program in the owner lock.
const PROGRAM: &str = "spork-hotfolderd";
/// Folder for the attempts, below the output folder.
const STAGING: &str = ".spork-staging";
/// Left in the staging folder of an attempt that a stop ended.
const STOPPED: &str = "stopped";
/// The output subfolder of the attempt, kept in its staging folder so that a restart delivers
/// its results to the same place whatever the sidecar and data source say by then.
const SUBDIR: &str = "subdir";
/// More attempts in a row without a result than this end the job: a job that crashes the
/// service must not do so for ever.
const MAX_INTERRUPTED: usize = 3;
/// Events that [`RuntimeHandle::history`] keeps.
const MAX_HISTORY: usize = 10_000;
/// Waiting time after the journal could not be written.
const JOURNAL_RETRY: Duration = Duration::from_secs(5);

/// How often old files are deleted (spec 8).
const SWEEP_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// The window of `done_24h` and `errors_24h` (spec 10.1), in seconds.
const DAY: i64 = 24 * 60 * 60;
/// How long a control call waits for the control thread.
const CALL_TIMEOUT: Duration = Duration::from_secs(30);

/// What the runtime tells a [`Listener`] (spec 10.1 `subscribe`).
#[derive(Clone, Debug)]
pub enum RuntimeEvent {
    /// A journal line was written.
    Job {
        /// Name of the hotfolder.
        hotfolder: String,
        /// The line as written.
        entry: Box<Entry>,
    },
    /// The state of the hotfolders changed.
    Status(Snapshot),
}

/// Told of journal lines and changes of state, on the control thread: it must return quickly.
pub type Listener = Arc<dyn Fn(RuntimeEvent) + Send + Sync>;

/// How the runtime runs.
#[derive(Clone)]
pub struct RuntimeOptions {
    /// The `spork` program.
    pub cli: PathBuf,
    /// The source of time.
    pub clock: Arc<dyn Clock>,
    /// Whether to watch for file system events; polling always runs.
    pub events: bool,
    /// Arguments added to every call of the command line.
    pub extra_args: Vec<String>,
    /// Pause between two rounds of the control thread.
    pub tick: Duration,
    /// Told of journal lines and changes of state.
    pub listener: Option<Listener>,
}

impl RuntimeOptions {
    /// Events on, no extra arguments, a round every 100 ms.
    #[must_use]
    pub fn new(cli: PathBuf, clock: Arc<dyn Clock>) -> Self {
        Self {
            cli,
            clock,
            events: true,
            extra_args: Vec::new(),
            tick: Duration::from_millis(100),
            listener: None,
        }
    }
}

impl std::fmt::Debug for RuntimeOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RuntimeOptions")
            .field("cli", &self.cli)
            .field("events", &self.events)
            .field("extra_args", &self.extra_args)
            .field("tick", &self.tick)
            .finish_non_exhaustive()
    }
}

/// One change of state, as the journal got it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEvent {
    /// Name of the hotfolder.
    pub hotfolder: String,
    /// Id of the job.
    pub job: String,
    /// The new state.
    pub state: JobState,
    /// Attempt.
    pub attempt: u32,
}

/// What a hotfolder does (spec 10.1 `status`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FolderState {
    /// File system events and polling.
    #[default]
    Watching,
    /// Not looking at the input folder (`pause`); queued and running jobs go on.
    Paused,
    /// Polling only (`polling_only`, or the system gives no events).
    Polling,
    /// The input folder cannot be read.
    Error,
}

/// The state of one hotfolder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HotfolderStatus {
    /// What the hotfolder does.
    pub state: FolderState,
    /// Jobs that wait for a slot or for their next attempt.
    pub waiting: usize,
    /// Running jobs.
    pub running: usize,
    /// Finished jobs in the journal.
    pub done: usize,
    /// Failed jobs in the journal.
    pub error: usize,
    /// Jobs finished in the last 24 hours.
    pub done_24h: usize,
    /// Jobs failed in the last 24 hours.
    pub errors_24h: usize,
    /// The last problem with files or the journal.
    pub last_error: Option<String>,
}

/// The state of all watched hotfolders by name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// Enabled hotfolders.
    pub hotfolders: BTreeMap<String, HotfolderStatus>,
}

#[derive(Debug, Default)]
struct Shared {
    history: Mutex<VecDeque<HistoryEvent>>,
    snapshot: Mutex<Snapshot>,
    max_running: AtomicUsize,
}

/// A call from a control client, answered by the control thread.
enum Command {
    Pause { hotfolder: String, paused: bool },
    Cancel { hotfolder: String, job: String },
    Retry { hotfolder: String, job: String },
    RetryActions { hotfolder: String, job: String },
}

/// The answer to a [`Command`]: a new job id for `Retry`.
type Reply = Result<Option<String>, ControlError>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The running runtime. Dropping it stops it.
#[derive(Debug)]
pub struct RuntimeHandle {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    shared: Arc<Shared>,
    commands: Sender<(Command, Sender<Reply>)>,
}

impl RuntimeHandle {
    /// Ends the runtime. Running jobs are ended and stay `running` in the journal, so the next
    /// start tries them again (spec 5.5). The owner lock is free afterwards.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }

    /// The changes of state since the start, the oldest first (at most the last 10 000).
    #[must_use]
    pub fn history(&self) -> Vec<HistoryEvent> {
        lock(&self.shared.history).iter().cloned().collect()
    }

    /// The most jobs that ran at the same time.
    #[must_use]
    pub fn max_running_seen(&self) -> usize {
        self.shared.max_running.load(Ordering::SeqCst)
    }

    /// The state of the hotfolders as of the last round.
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        lock(&self.shared.snapshot).clone()
    }

    fn call(&self, command: Command) -> Reply {
        let gone = || ControlError::new(ErrorCode::Unavailable, "the runtime has ended");
        let (sender, receiver) = channel();
        self.commands.send((command, sender)).map_err(|_| gone())?;
        receiver.recv_timeout(CALL_TIMEOUT).map_err(|_| gone())?
    }

    /// Stops or starts looking at the input folder of a hotfolder (`pause`/`resume`, spec
    /// 10.1). Queued and running jobs go on.
    ///
    /// # Errors
    /// `no-such-hotfolder`, or `unavailable` if the runtime has ended.
    pub fn pause(&self, hotfolder: &str, paused: bool) -> Result<(), ControlError> {
        self.call(Command::Pause {
            hotfolder: hotfolder.to_owned(),
            paused,
        })
        .map(|_| ())
    }

    /// Ends a waiting or running job on the error path with `E_HF_CANCELLED` (spec 10.1). A
    /// running job ends once its child has ended.
    ///
    /// # Errors
    /// `no-such-hotfolder`, `no-such-job`, `not-allowed` for a finished job or one whose
    /// results are being taken over, `unavailable`.
    pub fn cancel(&self, hotfolder: &str, job: &str) -> Result<(), ControlError> {
        self.call(Command::Cancel {
            hotfolder: hotfolder.to_owned(),
            job: job.to_owned(),
        })
        .map(|_| ())
    }

    /// Moves the inputs of a failed job from the error folder back into the input folder; the
    /// new job that they make gets the returned id and names the old one (`retry`, spec 10.1).
    ///
    /// # Errors
    /// `no-such-hotfolder`, `no-such-job`, `not-allowed` if the job did not fail, its error
    /// actions still run or an input is no longer in the error folder, `io`, `unavailable`.
    pub fn retry(&self, hotfolder: &str, job: &str) -> Result<String, ControlError> {
        self.call(Command::Retry {
            hotfolder: hotfolder.to_owned(),
            job: job.to_owned(),
        })?
        .ok_or_else(|| ControlError::new(ErrorCode::Io, "no job id"))
    }

    /// Runs the failed post or error actions of a job again (`retry_actions`, spec 10.1).
    ///
    /// # Errors
    /// `no-such-hotfolder`, `no-such-job`, `not-allowed` if no action failed or the actions
    /// still run, `io`, `unavailable`.
    pub fn retry_actions(&self, hotfolder: &str, job: &str) -> Result<(), ControlError> {
        self.call(Command::RetryActions {
            hotfolder: hotfolder.to_owned(),
            job: job.to_owned(),
        })
        .map(|_| ())
    }
}

impl Drop for RuntimeHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// A job that is not finished.
#[derive(Debug)]
struct Job {
    hotfolder: String,
    id: String,
    inputs: Vec<InputRecord>,
    paths: Vec<PathBuf>,
    /// Sidecar and data sources; they move with the inputs.
    extras: Vec<PathBuf>,
    data: Option<PathBuf>,
    /// SHA-256 of the data source when the job was made or released; an attempt does not run
    /// on another content.
    data_sha: Option<String>,
    template: String,
    profile: Option<String>,
    params: BTreeMap<String, (String, Origin)>,
    pages: BTreeMap<String, String>,
    output_pattern: Option<String>,
    subdir: Option<String>,
    now: i64,
    attempt: u32,
    commit_tries: u32,
    /// Arguments of the last command line call, for the log.
    call: Vec<String>,
    /// The failed job whose inputs this job runs again.
    retry_of: Option<String>,
}

impl Job {
    fn spec(&self) -> JobSpec {
        JobSpec {
            hotfolder: self.hotfolder.clone(),
            job: self.id.clone(),
            inputs: self.paths.clone(),
            template: self.template.clone(),
            params: self
                .params
                .iter()
                .map(|(k, (v, _))| (k.clone(), v.clone()))
                .collect(),
            profile: self.profile.clone(),
            data: self.data.clone(),
            pages: self.pages.clone(),
            output_pattern: self.output_pattern.clone(),
            now: self.now,
            attempt: self.attempt,
            output_subdir: self.subdir.clone(),
            source_dir: None,
        }
    }
}

/// Files that still have to leave the input folder.
#[derive(Debug)]
struct Leftover {
    /// Inputs with their SHA-256; an empty one is not compared.
    inputs: Vec<(PathBuf, String)>,
    extras: Vec<PathBuf>,
    /// `None`: delete.
    target: Option<PathBuf>,
    /// Error actions that wait for the inputs to reach the error folder.
    then: Option<Deferred>,
}

/// Error actions of a job whose inputs are still on the way to the error folder.
#[derive(Debug)]
struct Deferred {
    entry: Entry,
    log: Option<PathBuf>,
    /// Inputs that reached the error folder already, by earlier attempts.
    arrived: Vec<PathBuf>,
}

/// What a restored job does once its sidecar and data source are stable.
#[derive(Debug, Clone, Copy)]
struct Held {
    /// A stop ended its last attempt: back to waiting in the journal.
    stopped: bool,
    /// Too many attempts ended without a stop.
    interrupted: bool,
}

/// A candidate that is no job yet.
#[derive(Debug)]
struct Pending {
    first: Duration,
    batched: bool,
}

struct Folder {
    config: HotfolderConfig,
    input_dir: PathBuf,
    output_dir: PathBuf,
    error_dir: PathBuf,
    journal: Journal,
    tracker: StabilityTracker,
    batcher: Batcher,
    pending: BTreeMap<PathBuf, Pending>,
    watcher: Watcher,
    leftovers: Vec<Leftover>,
    /// Restored jobs that wait for their sidecar and data source to be stable again.
    held: BTreeMap<String, Held>,
    /// Error actions whose inputs arrived in the error folder, with where they are now.
    ready: Vec<(Deferred, Vec<PathBuf>)>,
    done: usize,
    error: usize,
    last_error: Option<String>,
    /// `pause`: the input folder is not looked at.
    paused: bool,
    /// The input folder could not be read in the last look.
    unreachable: bool,
    /// When jobs ended in the last 24 hours (Unix seconds) and whether they failed.
    recent: VecDeque<(i64, bool)>,
    /// Inputs that `retry` put back, by file name.
    claims: BTreeMap<String, Claim>,
}

/// An input that `retry` put back.
#[derive(Clone, Debug)]
struct Claim {
    /// The id of the job it makes.
    id: String,
    /// The job it comes from.
    retry_of: String,
    /// What the file was: another file of the same name does not take the claim.
    record: InputRecord,
}

impl Claim {
    /// Whether an input is the file that was put back: the same content, or, where one side
    /// was never read (a rejected input), the same size.
    fn holds(&self, input: &InputRecord) -> bool {
        if self.record.sha256.is_empty() || input.sha256.is_empty() {
            self.record.size == input.size
        } else {
            self.record.sha256 == input.sha256
        }
    }
}

impl Folder {
    fn staging(&self, job: &str) -> PathBuf {
        self.output_dir.join(STAGING).join(job)
    }

    fn done_dir(&self) -> Option<PathBuf> {
        match &self.config.done {
            Done::Delete => None,
            Done::Dir(dir) => Some(absolute(dir)),
        }
    }

    fn note(&mut self, what: &str, error: &io::Error) {
        self.last_error = Some(format!("{what}: {error}"));
    }

    fn state(&self) -> FolderState {
        if self.paused {
            FolderState::Paused
        } else if self.unreachable {
            FolderState::Error
        } else if self.watcher.uses_events() {
            FolderState::Watching
        } else {
            FolderState::Polling
        }
    }

    /// The subject of the actions of `entry` that have not run: where its files are now.
    fn subject_of(&self, entry: &Entry) -> Subject {
        let base = match &entry.action_base {
            Some(base) => PathBuf::from(base),
            None if entry.state == JobState::Error => self.error_dir.clone(),
            None => self.output_dir.clone(),
        };
        let files: Vec<PathBuf> = entry.action_files.iter().map(PathBuf::from).collect();
        let names = if entry.action_names.len() == files.len() {
            entry.action_names.clone()
        } else {
            Vec::new()
        };
        Subject { base, files, names }
    }
}

/// What happens later.
#[derive(Debug)]
enum Later {
    /// Queue the job again.
    Queue,
    /// Take over the results again.
    Commit(Box<Value>, Duration),
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// A template given as a path must not depend on the working folder of the call.
fn template_reference(text: &str) -> String {
    if text.contains(['/', '\\']) || text.ends_with(".spork-template") {
        absolute(Path::new(text)).display().to_string()
    } else {
        text.to_owned()
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// What the files of a job say about it, beside the inputs themselves.
struct Details {
    extras: Vec<PathBuf>,
    data: Option<PathBuf>,
    template: Option<String>,
    profile: Option<String>,
    params: BTreeMap<String, (String, Origin)>,
    pages: BTreeMap<String, String>,
    subdir: Option<String>,
}

/// Sidecar and data sources next to the inputs.
fn extras_of(
    config: &HotfolderConfig,
    input_dir: &Path,
    paths: &[PathBuf],
) -> (Vec<PathBuf>, Option<PathBuf>) {
    let mut extras = BTreeSet::new();
    let mut data: Option<PathBuf> = None;
    for path in paths {
        if config.sidecar {
            let sidecar = sidecar_path(path);
            if stability::probe(&sidecar).is_some() {
                extras.insert(sidecar);
            }
        }
        if let Some(name) = scan::data_source_name(&file_name(path), config) {
            let source = input_dir.join(name);
            if source != *path && stability::probe(&source).is_some() {
                data.get_or_insert_with(|| source.clone());
                extras.insert(source);
            }
        }
    }
    (extras.into_iter().collect(), data)
}

fn details(
    config: &HotfolderConfig,
    input_dir: &Path,
    paths: &[PathBuf],
) -> Result<Details, Finding> {
    let sidecar = if config.sidecar {
        params::load_sidecar(paths)?.map(|(_, sidecar)| sidecar)
    } else {
        None
    };
    let first = paths.first().map(|p| file_name(p)).unwrap_or_default();
    let (extras, data) = extras_of(config, input_dir, paths);
    // One run takes one data source: a batch whose inputs name several cannot be split here.
    let sources: BTreeSet<String> = paths
        .iter()
        .filter_map(|p| scan::data_source_name(&file_name(p), config))
        .collect();
    if sources.len() > 1 {
        let names: Vec<&str> = sources.iter().map(String::as_str).collect();
        return Err(Finding::new(codes::DATA_CONFLICT).arg("sources", names.join(", ")));
    }
    // A data source that the configuration asks for and that is gone is not "no data": the
    // run would make output without the records (also after a restart).
    if let Some(name) = sources.first()
        && data.is_none()
    {
        return Err(Finding::new(codes::DATA_MISSING).arg("source", name.clone()));
    }
    Ok(Details {
        extras,
        data,
        params: params::resolve(config, &first, sidecar.as_ref()),
        template: sidecar.as_ref().and_then(|s| s.template.clone()),
        profile: sidecar
            .as_ref()
            .and_then(|s| s.profile.clone())
            .or_else(|| Some(config.profile.clone()).filter(|p| !p.is_empty())),
        pages: sidecar
            .as_ref()
            .map(|s| s.pages.clone())
            .unwrap_or_default(),
        subdir: sidecar.and_then(|s| s.output_subdir),
    })
}

/// When each job reached the end state it is in, and whether that is an error. Later lines
/// in the same state (action results, retried actions) do not move the time.
fn ended_at(entries: &[Entry]) -> Vec<(i64, bool)> {
    let mut last: BTreeMap<&str, (JobState, &str)> = BTreeMap::new();
    for e in entries {
        match last.get_mut(e.job.as_str()) {
            Some((state, _)) if *state == e.state => {}
            Some(slot) => *slot = (e.state, e.at.as_str()),
            None => {
                last.insert(e.job.as_str(), (e.state, e.at.as_str()));
            }
        }
    }
    last.into_values()
        .filter(|(state, _)| matches!(state, JobState::Done | JobState::Error))
        .filter_map(|(state, at)| Some((parse_utc(at)?, state == JobState::Error)))
        .collect()
}

/// Makes the folders and files of the service settings absolute: the command line runs in
/// the staging folder of its job.
pub fn absolute_paths(service: &mut ServiceConfig) {
    service.state_dir = absolute(&service.state_dir);
    service.library_dirs = service.library_dirs.iter().map(|d| absolute(d)).collect();
    if !service.password_file.as_os_str().is_empty() {
        service.password_file = absolute(&service.password_file);
    }
}

/// The request a job of these inputs would make, as the runtime builds it: sidecar, data
/// source, parameters, `output_pattern` and `output_subdir` (`test_file`).
///
/// # Errors
/// What would send the job to the error path before a run (`E_HF_SIDECAR_INVALID`,
/// `E_HF_DATA_MISSING`, …).
pub fn plan_spec(
    config: &HotfolderConfig,
    input_dir: &Path,
    paths: Vec<PathBuf>,
    now: i64,
) -> Result<JobSpec, Finding> {
    let found = details(config, input_dir, &paths)?;
    if let Some(subdir) = &found.subdir
        && exec::subdir_escapes(&config.output_dir, subdir)
    {
        return Err(Finding::new(codes::SIDECAR_INVALID).arg("field", "output_subdir"));
    }
    let mut job = Job {
        hotfolder: config.name.clone(),
        id: new_job_id(),
        inputs: Vec::new(),
        paths,
        extras: found.extras,
        data: found.data,
        data_sha: None,
        template: found
            .template
            .unwrap_or_else(|| template_reference(&config.template)),
        profile: found.profile,
        params: found.params,
        pages: found.pages,
        output_pattern: None,
        subdir: found.subdir,
        now,
        attempt: 1,
        commit_tries: 0,
        call: Vec::new(),
        retry_of: None,
    };
    job.output_pattern = output_name(config, &job)?;
    Ok(job.spec())
}

/// Like [`exec::move_into`], and notes the name of every file before and after.
fn move_noting(
    paths: &[PathBuf],
    dir: &Path,
    moved: &mut Vec<PathBuf>,
    noted: &mut Vec<MovedFile>,
) -> io::Result<()> {
    for path in paths {
        let before = moved.len();
        let result = exec::move_into(std::slice::from_ref(path), dir, moved);
        if let Some(to) = moved.get(before) {
            noted.push(MovedFile {
                name: file_name(path),
                to: file_name(to),
            });
        }
        result?;
    }
    Ok(())
}

/// A file in the error folder with its name in the input folder.
type Back = (PathBuf, String);

/// The inputs and the sidecars and data source of a failed job in the error folder, each
/// with its name in the input folder (`retry`). An input must still have the content the job
/// read.
fn retry_files(folder: &Folder, entry: &Entry) -> Result<(Vec<Back>, Vec<Back>), ControlError> {
    let gone = |name: &str| {
        ControlError::new(
            ErrorCode::NotAllowed,
            format!("{name} is no longer in the error folder"),
        )
    };
    let place = |name: &str| {
        entry
            .error_files
            .iter()
            .find(|f| f.name == name)
            .map_or_else(|| name.to_owned(), |f| f.to.clone())
    };
    let mut inputs = Vec::new();
    for input in &entry.inputs {
        let at = folder.error_dir.join(place(&input.name));
        let Some(probe) = stability::probe(&at) else {
            return Err(gone(&input.name));
        };
        // A rejected input was not read: its size is all that is known.
        let same = if input.sha256.is_empty() {
            probe.size == input.size
        } else {
            sha256_file(&at).is_ok_and(|sha| sha == input.sha256)
        };
        if !same {
            return Err(gone(&input.name));
        }
        inputs.push((at, input.name.clone()));
    }
    let names: BTreeSet<&str> = entry.inputs.iter().map(|i| i.name.as_str()).collect();
    let mut extras: Vec<Back> = entry
        .error_files
        .iter()
        .filter(|f| !names.contains(f.name.as_str()))
        .map(|f| (folder.error_dir.join(&f.to), f.name.clone()))
        .filter(|(at, _)| stability::probe(at).is_some())
        .collect();
    // An older journal line names no files: the sidecars keep their names.
    if entry.error_files.is_empty() {
        for (at, name) in &inputs {
            let sidecar = sidecar_path(at);
            if stability::probe(&sidecar).is_some() {
                extras.push((sidecar, file_name(&sidecar_path(Path::new(name)))));
            }
        }
    }
    Ok((inputs, extras))
}

/// Fills the hotfolder variables into `output_pattern`.
fn output_name(config: &HotfolderConfig, job: &Job) -> Result<Option<String>, Finding> {
    if config.output_pattern.is_empty() {
        return Ok(None);
    }
    let first = job.paths.first().map(|p| file_name(p)).unwrap_or_default();
    let params = job
        .params
        .iter()
        .map(|(k, (v, _))| (k.clone(), v.clone()))
        .collect();
    let vars = vars_of(config, &job.id, &first, job.now, params);
    expand_pattern(&config.output_pattern, &vars).map(Some)
}

/// The hotfolder variables of a job whose first input is called `first`.
fn vars_of(
    config: &HotfolderConfig,
    job: &str,
    first: &str,
    now: i64,
    params: BTreeMap<String, String>,
) -> Vars {
    let part = |s: Option<&std::ffi::OsStr>| {
        s.map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let group = match &config.mode {
        Mode::Batch { group: Some(_), .. } => group_key(first, &config.mode).unwrap_or_default(),
        _ => String::new(),
    };
    Vars {
        name: part(Path::new(first).file_stem()),
        ext: part(Path::new(first).extension()),
        hotfolder: config.name.clone(),
        job_id: job.to_owned(),
        now,
        params,
        group,
        ..Vars::default()
    }
}

/// The name of action `index` of a run, as the configuration has it now.
fn folder_action_kind(
    folders: &BTreeMap<String, Folder>,
    run: &ActionRun,
    index: usize,
) -> &'static str {
    folders
        .get(&run.hotfolder)
        .and_then(|folder| {
            let list = if run.on_error {
                &folder.config.on_error
            } else {
                &folder.config.post_actions
            };
            list.get(index)
        })
        .map_or("?", actions::kind)
}

fn sizes_of(job: &Job) -> Vec<(String, u64)> {
    job.inputs
        .iter()
        .map(|i| (i.name.clone(), i.size))
        .collect()
}

fn lossy(paths: &[PathBuf]) -> Vec<String> {
    paths
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

/// The files that unfinished actions of any of `configs` still work on: their `action_files`,
/// and for error actions the inputs in the error folder. Hotfolders may share a done or error
/// folder, so one sweep keeps the files of all of them (spec 8).
fn pending_files<'a>(
    state_dir: &Path,
    configs: impl IntoIterator<Item = &'a HotfolderConfig>,
) -> BTreeSet<PathBuf> {
    let mut keep = BTreeSet::new();
    for config in configs {
        let Ok((entries, _)) = Journal::load(state_dir, &config.name) else {
            continue;
        };
        let error_dir = absolute(&config.error_dir);
        for entry in last_states(&entries)
            .iter()
            .filter(|e| actions_unfinished(e))
        {
            keep.extend(entry.action_files.iter().map(PathBuf::from));
            if entry.state == JobState::Error {
                keep.extend(entry.inputs.iter().map(|i| error_dir.join(&i.name)));
            }
        }
    }
    keep
}

/// Deletes the old files of a hotfolder in its done and error folders and its logs (spec 8),
/// except those in `keep` (see [`pending_files`]). Problems go to the service log only.
/// `false` if an old file of the hotfolder is left: the journal must then not be compacted, or
/// the file would no longer count as its own.
fn sweep(
    state_dir: &Path,
    config: &HotfolderConfig,
    retention_days: u32,
    now_unix: i64,
    keep: &BTreeSet<PathBuf>,
) -> bool {
    let Some(limit) = retention::limit(retention_days, now_unix) else {
        return true;
    };
    let entries = match Journal::load(state_dir, &config.name) {
        Ok((entries, _)) => entries,
        Err(e) => {
            tracing::warn!(hotfolder = %config.name, "retention: journal unreadable: {e}");
            return false;
        }
    };
    let mut names = BTreeSet::new();
    for input in entries.iter().flat_map(|e| &e.inputs) {
        let path = Path::new(&input.name);
        names.insert(file_name(path));
        names.insert(file_name(&sidecar_path(path)));
    }
    let owned = retention::Owned::new(names);
    // The names of the jobs that a compaction keeps: a file of only the other jobs would no
    // longer count as the hotfolder's own once the journal forgets them.
    let mut lasting = BTreeSet::new();
    for entry in last_states(&entries).iter().filter(|e| {
        !matches!(e.state, JobState::Done | JobState::Error)
            || parse_utc(&e.at).is_none_or(|at| at >= limit)
            || actions_unfinished(e)
    }) {
        for input in &entry.inputs {
            let path = Path::new(&input.name);
            lasting.insert(file_name(path));
            lasting.insert(file_name(&sidecar_path(path)));
        }
    }
    let lasting = retention::Owned::new(lasting);
    let mut folders = vec![absolute(&config.error_dir)];
    if let Done::Dir(dir) = &config.done {
        folders.push(absolute(dir));
    }
    let mut clean = true;
    for folder in folders.iter().filter(|f| f.is_dir()) {
        if let Err(e) = retention::sweep_folder(folder, &owned, keep, limit) {
            tracing::warn!(hotfolder = %config.name, "retention: {}: {e}", folder.display());
        }
        // Every own file that is left, old or younger than its job (an input that reached the
        // folder late), must keep an owner in the journal.
        match retention::expired(folder, &owned, keep, i64::MAX) {
            Ok(left) => {
                let orphans = left
                    .iter()
                    .filter(|path| {
                        path.file_name()
                            .and_then(|name| name.to_str())
                            .is_some_and(|name| !lasting.contains(name))
                    })
                    .count();
                if orphans > 0 {
                    tracing::warn!(
                        hotfolder = %config.name,
                        "retention: {orphans} file(s) of old jobs left in {}; the journal keeps them",
                        folder.display()
                    );
                    clean = false;
                }
            }
            Err(_) => clean = false,
        }
    }
    let logs = state_dir.join("logs").join(&config.name);
    if logs.is_dir()
        && let Err(e) = retention::sweep_logs(&logs, limit)
    {
        tracing::warn!(hotfolder = %config.name, "retention: logs: {e}");
    }
    clean
}

/// Runs actions one after the other until the end or a stop.
fn run_actions(
    job: &str,
    list: &[(usize, Action)],
    mut subject: Subject,
    context: &ActionContext,
    cancel: &AtomicBool,
    sender: &Sender<ActionEvent>,
) {
    for (index, action) in list {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let Some(outcome) = actions::perform(action, &mut subject, context, cancel) else {
            break;
        };
        let _ = sender.send(ActionEvent::Step {
            job: job.to_owned(),
            index: *index,
            outcome,
            files: subject.files.clone(),
            base: subject.base.clone(),
            names: subject.names.clone(),
        });
    }
    let _ = sender.send(ActionEvent::End {
        job: job.to_owned(),
    });
}

struct Runtime {
    service: ServiceConfig,
    options: RuntimeOptions,
    folders: BTreeMap<String, Folder>,
    /// Unfinished jobs by id.
    jobs: BTreeMap<String, Job>,
    scheduler: Scheduler,
    later: Vec<(Duration, String, Later)>,
    workers: BTreeMap<String, JoinHandle<()>>,
    sender: Sender<(String, AttemptResult)>,
    cancel: Arc<AtomicBool>,
    shared: Arc<Shared>,
    /// Jobs whose post or error actions run, by id.
    action_runs: BTreeMap<String, ActionRun>,
    action_sender: Sender<ActionEvent>,
    action_receiver: Receiver<ActionEvent>,
    /// Input folders of all hotfolders, for `chain`.
    input_dirs: BTreeMap<String, PathBuf>,
    /// When old files were last deleted.
    last_sweep: Duration,
    /// Action results whose journal line could not be written yet, by job.
    unwritten: BTreeMap<String, (String, Entry)>,
    /// Calls of control clients.
    commands: Receiver<(Command, Sender<Reply>)>,
    /// The stop of each running attempt, by job.
    stops: BTreeMap<String, Arc<AtomicBool>>,
    /// Running jobs that `cancel` ends.
    cancelling: BTreeSet<String>,
}

/// The actions of one job, run by a thread of their own.
struct ActionRun {
    /// The last journal entry of the job; every result is added to it.
    entry: Entry,
    hotfolder: String,
    /// `on_error` instead of `post_actions`.
    on_error: bool,
    log: Option<PathBuf>,
    thread: Option<JoinHandle<()>>,
}

/// What the thread of an [`ActionRun`] reports.
enum ActionEvent {
    Step {
        job: String,
        index: usize,
        outcome: actions::Outcome,
        /// Where the files are after the action.
        files: Vec<PathBuf>,
        /// The folder they are named relative to, after a `move` its target.
        base: PathBuf,
        /// Their names, once a `move` moved them.
        names: Vec<String>,
    },
    End {
        job: String,
    },
}

/// Starts the runtime. The caller has checked the configuration.
///
/// # Errors
/// `E_HF_OWNED` if another program owns the state folder, `E_HF_IO` if the state folder or a
/// journal cannot be used.
pub fn start(config: Config, options: RuntimeOptions) -> Result<RuntimeHandle, Finding> {
    let failed =
        |detail: String| -> Finding { Finding::new(codes::IO).arg("detail", detail.as_str()) };
    let Config {
        mut service,
        hotfolders,
        ..
    } = config;
    if service.state_dir.as_os_str().is_empty() {
        return Err(failed("no state folder".to_owned()));
    }
    let state_dir = absolute(&service.state_dir);
    let lock_file = OwnerLock::acquire(&state_dir, PROGRAM, options.clock.as_ref())?;
    absolute_paths(&mut service);
    let cores = thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let mut scheduler = Scheduler::new(service.effective_max_parallel(cores) as usize);
    let cancel = Arc::new(AtomicBool::new(false));
    let shared = Arc::new(Shared::default());
    let (sender, receiver) = channel();
    let mut options = options;
    options.cli = absolute(&options.cli);

    let input_dirs: BTreeMap<String, PathBuf> = hotfolders
        .iter()
        .map(|h| (h.name.clone(), absolute(&h.input_dir)))
        .collect();
    let mut folders = BTreeMap::new();
    let mut histories = BTreeMap::new();
    let pending = pending_files(&state_dir, &hotfolders);
    for config in hotfolders.into_iter().filter(|h| h.enabled) {
        let name = config.name.clone();
        // Before compacting: the journal names the files that may go.
        let now = options.clock.now_unix();
        let clean = sweep(&state_dir, &config, service.retention_days, now, &pending);
        let journal = Journal::open(&state_dir, &name)
            .and_then(|j| {
                if clean {
                    j.compact(service.retention_days, now)
                } else {
                    Ok(j)
                }
            })
            .map_err(|e| failed(format!("journal of {name}: {e}")))?;
        let mut journal = journal;
        if let Some(listener) = &options.listener {
            let listener = Arc::clone(listener);
            journal.set_listener(Some(JournalListener(Arc::new(move |hotfolder, entry| {
                listener(RuntimeEvent::Job {
                    hotfolder: hotfolder.to_owned(),
                    entry: Box::new(entry.clone()),
                });
            }))));
        }
        let (entries, _) = Journal::load(&state_dir, &name)
            .map_err(|e| failed(format!("journal of {name}: {e}")))?;
        let since = now - DAY;
        let recent: VecDeque<(i64, bool)> = ended_at(&entries)
            .into_iter()
            .filter(|(at, _)| *at >= since)
            .collect();
        let input_dir = absolute(&config.input_dir);
        scheduler.set_concurrency(&name, config.concurrency as usize);
        let watcher = Watcher::new(
            &input_dir,
            Duration::try_from_secs_f64(service.poll_seconds).unwrap_or(Duration::from_secs(5)),
            options.events && !config.polling_only,
        );
        folders.insert(
            name.clone(),
            Folder {
                output_dir: absolute(&config.output_dir),
                error_dir: absolute(&config.error_dir),
                journal,
                tracker: StabilityTracker::new(&config.stability),
                batcher: Batcher::new(),
                pending: BTreeMap::new(),
                watcher,
                leftovers: Vec::new(),
                ready: Vec::new(),
                held: BTreeMap::new(),
                done: 0,
                error: 0,
                last_error: None,
                paused: false,
                unreachable: false,
                recent,
                claims: BTreeMap::new(),
                input_dir,
                config,
            },
        );
        histories.insert(name, entries);
    }
    let (action_sender, action_receiver) = channel();
    let (commands, command_receiver) = channel();
    let last_sweep = options.clock.monotonic();
    let mut runtime = Runtime {
        service,
        options,
        folders,
        jobs: BTreeMap::new(),
        scheduler,
        later: Vec::new(),
        workers: BTreeMap::new(),
        sender,
        cancel: Arc::clone(&cancel),
        shared: Arc::clone(&shared),
        action_runs: BTreeMap::new(),
        unwritten: BTreeMap::new(),
        action_sender,
        action_receiver,
        input_dirs,
        last_sweep,
        commands: command_receiver,
        stops: BTreeMap::new(),
        cancelling: BTreeSet::new(),
    };
    for (name, entries) in histories {
        runtime.recover(&name, &entries);
    }
    runtime.publish();
    let thread = thread::Builder::new()
        .name("hotfolder".to_owned())
        .spawn(move || {
            runtime.run(&receiver);
            drop(lock_file);
        })
        .map_err(|e| failed(e.to_string()))?;
    Ok(RuntimeHandle {
        stop: cancel,
        thread: Some(thread),
        shared,
        commands,
    })
}

impl Runtime {
    // Control calls (spec 10.1).

    fn command(&mut self, command: Command) -> Reply {
        match command {
            Command::Pause { hotfolder, paused } => {
                let folder = self.folder_mut(&hotfolder)?;
                folder.paused = paused;
                self.publish();
                Ok(None)
            }
            Command::Cancel { hotfolder, job } => self.cancel_job(&hotfolder, &job).map(|()| None),
            Command::Retry { hotfolder, job } => self.retry_job(&hotfolder, &job).map(Some),
            Command::RetryActions { hotfolder, job } => {
                self.retry_actions(&hotfolder, &job).map(|()| None)
            }
        }
    }

    fn folder_mut(&mut self, hotfolder: &str) -> Result<&mut Folder, ControlError> {
        self.folders
            .get_mut(hotfolder)
            .ok_or_else(|| ControlError::new(ErrorCode::NoSuchHotfolder, hotfolder.to_owned()))
    }

    /// The last journal entry of a job that the runtime no longer holds.
    fn last_entry(&self, hotfolder: &str, job: &str) -> Result<Entry, ControlError> {
        let (entries, _) = Journal::load(&self.service.state_dir, hotfolder)
            .map_err(|e| ControlError::new(ErrorCode::Io, e.to_string()))?;
        last_states(&entries)
            .into_iter()
            .find(|e| e.job == job)
            .ok_or_else(|| ControlError::new(ErrorCode::NoSuchJob, job.to_owned()))
    }

    fn cancel_job(&mut self, hotfolder: &str, id: &str) -> Result<(), ControlError> {
        self.folder_mut(hotfolder)?;
        let not_allowed = |why: &str| ControlError::new(ErrorCode::NotAllowed, why.to_owned());
        if !self.jobs.get(id).is_some_and(|j| j.hotfolder == hotfolder) {
            let entry = self.last_entry(hotfolder, id)?;
            return Err(not_allowed(
                &format!("the job is {:?}", entry.state).to_lowercase(),
            ));
        }
        if let Some(stop) = self.stops.get(id) {
            stop.store(true, Ordering::SeqCst);
            self.cancelling.insert(id.to_owned());
            return Ok(());
        }
        if self
            .later
            .iter()
            .any(|(_, later, what)| later == id && matches!(what, Later::Commit(..)))
        {
            return Err(not_allowed("its results are being taken over"));
        }
        let Some(mut job) = self.jobs.remove(id) else {
            return Err(ControlError::new(ErrorCode::NoSuchJob, id.to_owned()));
        };
        self.scheduler.remove(hotfolder, id);
        self.later.retain(|(_, later, _)| later != id);
        if let Some(folder) = self.folders.get_mut(hotfolder)
            && folder.held.remove(id).is_some()
        {
            // A restored job not yet released has no sidecar or data source collected: they
            // go with it, or a later file of the same name would take them.
            job.extras = extras_of(&folder.config, &folder.input_dir, &job.paths).0;
        }
        self.fail(&job, codes::CANCELLED, BTreeMap::new(), None);
        self.publish();
        Ok(())
    }

    fn retry_job(&mut self, hotfolder: &str, id: &str) -> Result<String, ControlError> {
        self.folder_mut(hotfolder)?;
        let not_allowed = |why: String| ControlError::new(ErrorCode::NotAllowed, why);
        if self.jobs.contains_key(id) {
            return Err(not_allowed("the job has not ended".to_owned()));
        }
        let entry = self.last_entry(hotfolder, id)?;
        if entry.state != JobState::Error {
            return Err(not_allowed("the job did not fail".to_owned()));
        }
        if self.action_runs.contains_key(id) || entry.actions_wait {
            return Err(not_allowed("its error actions have not ended".to_owned()));
        }
        // A line still to be written would follow the hand-over and hide it after a restart.
        if self.unwritten.contains_key(id) {
            return Err(not_allowed(
                "its journal line is not written yet".to_owned(),
            ));
        }
        let at = format_utc(self.options.clock.now_unix());
        let folder = self.folder_mut(hotfolder)?;
        let _placing = exec::placing();
        let (inputs, extras) = retry_files(folder, &entry)?;
        // Nothing moves before every file can: a name taken in the input folder would lose
        // the sidecar or data source its input needs.
        // Only a data source may already be there: other jobs can share it. A sidecar there
        // belongs to another delivery and would set the template and parameters.
        let shared: BTreeSet<String> = entry
            .inputs
            .iter()
            .filter_map(|i| scan::data_source_name(&i.name, &folder.config))
            .collect();
        // An input name is never shared, even where `data.pattern` names the input itself: a
        // newer delivery there would be replaced.
        let taken = |name: &String| exec::exists(&folder.input_dir.join(name));
        for (_, name) in &inputs {
            if taken(name) {
                return Err(not_allowed(format!("{name} is in the input folder")));
            }
        }
        for (_, name) in &extras {
            if !shared.contains(name) && taken(name) {
                return Err(not_allowed(format!("{name} is in the input folder")));
            }
        }
        // A move of the failed job still pending would take a restored file back to the error
        // folder: the retry waits until it is done.
        let pending: BTreeSet<&PathBuf> = folder
            .leftovers
            .iter()
            .flat_map(|l| l.inputs.iter().map(|(path, _)| path).chain(&l.extras))
            .collect();
        for (_, name) in inputs.iter().chain(&extras) {
            if pending.contains(&folder.input_dir.join(name)) {
                return Err(not_allowed(format!("{name} is still being moved")));
            }
        }
        let new_id = new_job_id();
        // Journaled first: a restart before the new job is made keeps the inputs in the
        // input folder for it, instead of finishing an error move.
        let mut handed = entry.clone();
        handed.retried = Some(new_id.clone());
        handed.at = at;
        folder
            .journal
            .append(handed.clone())
            .map_err(|e| ControlError::new(ErrorCode::Io, e.to_string()))?;
        let moved = Self::put_back(folder, id, &new_id, &entry, &inputs, &extras);
        if moved.is_err() {
            // Nothing for a new job: the files stay where a later retry finds them.
            handed.retried = None;
            if let Err(e) = folder.journal.append(handed) {
                folder.note("journal", &e);
            }
        }
        moved.map(|()| new_id)
    }

    /// Moves the files of a failed job back into the input folder and claims its inputs.
    fn put_back(
        folder: &mut Folder,
        id: &str,
        new_id: &str,
        entry: &Entry,
        inputs: &[Back],
        extras: &[Back],
    ) -> Result<(), ControlError> {
        // Sidecars and the data source first: the inputs must not be found without them. A
        // data source already in the input folder stays.
        let mut moves: Vec<(PathBuf, PathBuf)> = extras
            .iter()
            .map(|(from, name)| (from.clone(), folder.input_dir.join(name)))
            .filter(|(_, to)| !exec::exists(to))
            .collect();
        let mut claimed = Vec::new();
        for (from, name) in inputs {
            let Some(record) = entry.inputs.iter().find(|i| &i.name == name) else {
                continue;
            };
            claimed.push(name.clone());
            moves.push((from.clone(), folder.input_dir.join(name)));
            let claim = Claim {
                id: new_id.to_owned(),
                retry_of: id.to_owned(),
                record: record.clone(),
            };
            folder.claims.insert(name.clone(), claim);
        }
        let moved = move_all(&moves);
        if let Err((e, stuck)) = moved {
            // All or nothing: the files moved so far go back, so a later retry finds the whole
            // job in the error folder and discovery does not take a part of it.
            for name in &claimed {
                folder.claims.remove(name);
            }
            for (path, why) in stuck {
                let what = format!("retry: {} could not go back", path.display());
                folder.note(&what, &why);
            }
            return Err(ControlError::new(ErrorCode::Io, e.to_string()));
        }
        Ok(())
    }

    fn retry_actions(&mut self, hotfolder: &str, id: &str) -> Result<(), ControlError> {
        self.folder_mut(hotfolder)?;
        let not_allowed = |why: &str| ControlError::new(ErrorCode::NotAllowed, why.to_owned());
        if self.action_runs.contains_key(id) || self.unwritten.contains_key(id) {
            return Err(not_allowed("the actions have not ended"));
        }
        if self.jobs.contains_key(id) {
            return Err(not_allowed("the job has not ended"));
        }
        let mut entry = self.last_entry(hotfolder, id)?;
        if entry.actions_wait {
            return Err(not_allowed("the error actions wait for the inputs"));
        }
        if !entry.actions.iter().any(|a| !a.ok) {
            return Err(not_allowed("no action failed"));
        }
        entry.actions.retain(|a| a.ok);
        // Journaled first: a retry that a stop interrupts runs again after the restart.
        entry.at = format_utc(self.options.clock.now_unix());
        let folder = self.folder_mut(hotfolder)?;
        folder
            .journal
            .append(entry.clone())
            .map_err(|e| ControlError::new(ErrorCode::Io, e.to_string()))?;
        let log = exec::log_path(&self.service.state_dir, hotfolder, entry.now, &entry.job);
        let log = log.exists().then_some(log);
        let folder = self.folder_mut(hotfolder)?;
        let subject = folder.subject_of(&entry);
        self.begin_actions(hotfolder, entry, subject, log);
        if self.action_runs.contains_key(id) {
            Ok(())
        } else {
            Err(ControlError::new(
                ErrorCode::Io,
                "the actions did not start",
            ))
        }
    }

    fn run(mut self, receiver: &Receiver<(String, AttemptResult)>) {
        while !self.cancel.load(Ordering::SeqCst) {
            self.tick();
            match receiver.recv_timeout(self.options.tick) {
                Ok((job, result)) => {
                    self.finished(&job, result);
                    while let Ok((job, result)) = receiver.try_recv() {
                        self.finished(&job, result);
                    }
                }
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {}
            }
        }
        self.wind_down(receiver);
    }

    /// Waits for the workers, which end their children. Results stay where they are: a
    /// successful attempt left its report, the others are tried again.
    fn wind_down(&mut self, receiver: &Receiver<(String, AttemptResult)>) {
        for stop in self.stops.values() {
            stop.store(true, Ordering::SeqCst);
        }
        for (_, worker) in std::mem::take(&mut self.workers) {
            let _ = worker.join();
        }
        for (id, result) in receiver.try_iter() {
            if self.cancelling.contains(&id) {
                // An acknowledged `cancel` ends in the error path, not in a restart.
                self.finished(&id, result);
            } else if result.outcome == Outcome::Cancelled {
                self.mark_stopped(&id);
            }
        }
        // Actions see the stop too; what they finished is recorded.
        let threads: Vec<JoinHandle<()>> = self
            .action_runs
            .values_mut()
            .filter_map(|run| run.thread.take())
            .collect();
        for thread in threads {
            let _ = thread.join();
        }
        self.collect_actions();
        self.write_unwritten();
    }

    /// Notes in the staging folder that a stop, not a crash, ended the attempt.
    fn mark_stopped(&self, id: &str) {
        if let Some(job) = self.jobs.get(id)
            && let Some(folder) = self.folders.get(&job.hotfolder)
        {
            let _ = fs::write(folder.staging(id).join(STOPPED), b"");
        }
    }

    fn tick(&mut self) {
        let at = self.options.clock.monotonic();
        while let Ok((command, reply)) = self.commands.try_recv() {
            let answer = self.command(command);
            let _ = reply.send(answer);
        }
        self.collect_actions();
        self.start_ready();
        self.write_unwritten();
        if at >= self.last_sweep + SWEEP_EVERY {
            self.last_sweep = at;
            self.sweep_all();
        }
        self.run_later(at);
        let names: Vec<String> = self.folders.keys().cloned().collect();
        for name in &names {
            // Jobs the journal already holds go on during a pause; new inputs wait.
            self.release(name, at);
            if let Some(folder) = self.folders.get_mut(name)
                && folder.paused
            {
                // So do the moves that ended jobs could not finish yet.
                if !folder.leftovers.is_empty() && folder.watcher.due_poll(at) {
                    retry_leftovers(folder);
                }
                continue;
            }
            self.look(name, at);
            self.follow(name, at);
        }
        self.dispatch();
        self.publish();
    }

    fn publish(&mut self) {
        let since = self.options.clock.now_unix() - DAY;
        for folder in self.folders.values_mut() {
            // Recovered times are in the order the jobs were made, not finished.
            folder.recent.retain(|(at, _)| *at >= since);
        }
        let mut snapshot = Snapshot::default();
        for (name, folder) in &self.folders {
            let running = self
                .workers
                .keys()
                .filter(|id| self.jobs.get(*id).is_some_and(|j| j.hotfolder == *name))
                .count();
            let jobs = self.jobs.values().filter(|j| j.hotfolder == *name).count();
            snapshot.hotfolders.insert(
                name.clone(),
                HotfolderStatus {
                    state: folder.state(),
                    waiting: jobs.saturating_sub(running),
                    running,
                    done: folder.done,
                    error: folder.error,
                    done_24h: folder.recent.iter().filter(|(_, e)| !e).count(),
                    errors_24h: folder.recent.iter().filter(|(_, e)| *e).count(),
                    last_error: folder.last_error.clone(),
                },
            );
        }
        let changed = {
            let mut shared = lock(&self.shared.snapshot);
            let changed = *shared != snapshot;
            if changed {
                shared.clone_from(&snapshot);
            }
            changed
        };
        if changed && let Some(listener) = &self.options.listener {
            listener(RuntimeEvent::Status(snapshot));
        }
    }

    /// Writes the journal line of a job.
    fn journal(
        &mut self,
        job: &Job,
        state: JobState,
        change: impl FnOnce(&mut Entry),
    ) -> io::Result<Entry> {
        let Some(folder) = self.folders.get_mut(&job.hotfolder) else {
            return Err(io::Error::other("no hotfolder"));
        };
        let mut entry = Entry {
            seq: 0,
            at: format_utc(self.options.clock.now_unix()),
            job: job.id.clone(),
            state,
            attempt: job.attempt,
            inputs: job.inputs.clone(),
            now: job.now,
            params: job
                .params
                .iter()
                .map(|(k, (v, _))| (k.clone(), v.clone()))
                .collect(),
            template: job.template.clone(),
            outputs: Vec::new(),
            exit_code: None,
            error: None,
            issues: None,
            duration_ms: None,
            actions: Vec::new(),
            actions_planned: None,
            action_files: Vec::new(),
            action_base: None,
            action_names: Vec::new(),
            actions_wait: false,
            params_cut: Vec::new(),
            retry_of: job.retry_of.clone(),
            error_files: Vec::new(),
            retried: None,
        };
        change(&mut entry);
        if let Err(e) = folder.journal.append(entry.clone()) {
            folder.note("journal", &e);
            return Err(e);
        }
        if matches!(state, JobState::Done | JobState::Error) {
            folder
                .recent
                .push_back((self.options.clock.now_unix(), state == JobState::Error));
        }
        let mut history = lock(&self.shared.history);
        if history.len() == MAX_HISTORY {
            history.pop_front();
        }
        history.push_back(HistoryEvent {
            hotfolder: job.hotfolder.clone(),
            job: job.id.clone(),
            state,
            attempt: job.attempt,
        });
        Ok(entry)
    }

    // Candidates.

    /// Reads the input folder if something may have changed.
    fn look(&mut self, name: &str, at: Duration) {
        let Some(folder) = self.folders.get_mut(name) else {
            return;
        };
        let due = folder.watcher.due_poll(at);
        if !folder.watcher.take_dirty() && !due {
            return;
        }
        if due {
            retry_leftovers(folder);
        }
        let listed = match scan::list_candidates(&folder.input_dir, &folder.config) {
            Ok(listed) => listed,
            Err(e) => {
                folder.note("input folder", &e);
                folder.unreachable = true;
                return;
            }
        };
        folder.unreachable = false;
        let known: BTreeSet<&PathBuf> = self
            .jobs
            .values()
            .filter(|j| j.hotfolder == name)
            .flat_map(|j| &j.paths)
            .chain(
                folder
                    .leftovers
                    .iter()
                    .flat_map(|l| l.inputs.iter().map(|(path, _)| path)),
            )
            .collect();
        for path in listed {
            if !known.contains(&path) {
                folder.pending.entry(path).or_insert(Pending {
                    first: at,
                    batched: false,
                });
            }
        }
    }

    /// Looks at every candidate and makes jobs from those that are complete.
    fn follow(&mut self, name: &str, at: Duration) {
        let Some(folder) = self.folders.get_mut(name) else {
            return;
        };
        let mut ready: Vec<Vec<PathBuf>> = Vec::new();
        let mut failed: Vec<(PathBuf, &'static str)> = Vec::new();
        let max_wait = Duration::try_from_secs_f64(folder.config.stability.max_wait_minutes * 60.0)
            .unwrap_or(Duration::MAX);
        let candidates: Vec<PathBuf> = folder.pending.keys().cloned().collect();
        for path in candidates {
            let probe = stability::probe(&path);
            if probe.is_some_and(|p| scan::too_large(p.size, &folder.config)) {
                failed.push((path, codes::TOO_LARGE));
                continue;
            }
            match folder.tracker.observe(&path, probe, at) {
                Verdict::Gone => {
                    // A file of the same name that comes later is another delivery.
                    folder.claims.remove(&file_name(&path));
                    folder.pending.remove(&path);
                    folder.batcher.remove(&path);
                    continue;
                }
                Verdict::Unstable => {
                    failed.push((path, codes::UNSTABLE));
                    continue;
                }
                Verdict::Pending => {
                    if let Some(pending) = folder.pending.get_mut(&path)
                        && pending.batched
                    {
                        pending.batched = false;
                        folder.batcher.remove(&path);
                    }
                    continue;
                }
                Verdict::Stable => {}
            }
            let Some(pending) = folder.pending.get_mut(&path) else {
                continue;
            };
            // The sidecar and the data source have to be complete as well, also while the
            // input waits in a batch.
            let mut complete = true;
            let mut unstable = false;
            if folder.config.sidecar {
                let sidecar = sidecar_path(&path);
                if let Some(probe) = stability::probe(&sidecar) {
                    match folder.tracker.observe(&sidecar, Some(probe), at) {
                        Verdict::Stable => {}
                        Verdict::Unstable => unstable = true,
                        _ => complete = false,
                    }
                }
            }
            if let Some(source) = scan::data_source_name(&file_name(&path), &folder.config) {
                let source = folder.input_dir.join(source);
                match stability::probe(&source) {
                    Some(probe) => match folder.tracker.observe(&source, Some(probe), at) {
                        Verdict::Stable => {}
                        Verdict::Unstable => unstable = true,
                        _ => complete = false,
                    },
                    None if at.saturating_sub(pending.first) >= max_wait => {
                        failed.push((path, codes::DATA_MISSING));
                        continue;
                    }
                    None => complete = false,
                }
            }
            if unstable {
                failed.push((path, codes::UNSTABLE));
            } else if !complete {
                if pending.batched {
                    pending.batched = false;
                    folder.batcher.remove(&path);
                }
            } else if !pending.batched {
                if matches!(folder.config.mode, Mode::PerFile) {
                    ready.push(vec![path]);
                } else {
                    pending.batched = true;
                    let name = file_name(&path);
                    // Inputs that `retry` put back stay among themselves: their job keeps the
                    // id the retry announced.
                    let key = group_key(&name, &folder.config.mode).map(|key| {
                        match folder.claims.get(&name) {
                            Some(claim) => format!("{key}\n{}", claim.id),
                            None => key,
                        }
                    });
                    folder.batcher.add(&path, key, at);
                }
            }
        }
        if let Mode::Batch { quiet_seconds, .. } = folder.config.mode {
            let quiet = Duration::try_from_secs_f64(quiet_seconds).unwrap_or(Duration::MAX);
            ready.extend(folder.batcher.due(at, quiet));
        }
        for (path, code) in failed {
            self.reject(name, path, code);
        }
        for paths in ready {
            self.create(name, paths);
        }
    }

    /// Takes candidates out of the list of pending files.
    fn forget(&mut self, name: &str, paths: &[PathBuf]) {
        let Some(folder) = self.folders.get_mut(name) else {
            return;
        };
        for path in paths {
            folder.pending.remove(path);
            folder.batcher.remove(path);
            folder.tracker.forget(path);
            folder.tracker.forget(&sidecar_path(path));
            if let Some(source) = scan::data_source_name(&file_name(path), &folder.config) {
                folder.tracker.forget(&folder.input_dir.join(source));
            }
        }
    }

    fn new_job(&self, name: &str, inputs: Vec<InputRecord>, paths: Vec<PathBuf>) -> Option<Job> {
        let folder = self.folders.get(name)?;
        Some(Job {
            hotfolder: name.to_owned(),
            id: new_job_id(),
            inputs,
            paths,
            extras: Vec::new(),
            data: None,
            data_sha: None,
            template: template_reference(&folder.config.template),
            profile: None,
            params: BTreeMap::new(),
            pages: BTreeMap::new(),
            output_pattern: None,
            subdir: None,
            now: self.options.clock.now_unix(),
            attempt: 0,
            commit_tries: 0,
            call: Vec::new(),
            retry_of: None,
        })
    }

    /// Inputs that `retry` put back make the job it announced, also on the error path. Every
    /// claim of the batch goes, or a later file of the same name would take its id.
    fn claim(&mut self, job: &mut Job) {
        let Some(folder) = self.folders.get_mut(&job.hotfolder) else {
            return;
        };
        let claimed: Vec<Claim> = job
            .inputs
            .iter()
            .filter_map(|i| folder.claims.remove(&i.name).filter(|c| c.holds(i)))
            .collect();
        let ids: BTreeSet<&String> = claimed.iter().map(|c| &c.id).collect();
        let retried: BTreeSet<&String> = claimed.iter().map(|c| &c.retry_of).collect();
        if let [of] = retried.into_iter().collect::<Vec<_>>()[..] {
            job.retry_of = Some(of.clone());
        }
        // The announced id only for exactly the inputs it was announced for: a job of other
        // inputs too, or of a part of them (the mode changed since), gets its own, so no two
        // jobs share one.
        if let [id] = ids.into_iter().collect::<Vec<_>>()[..]
            && claimed.len() == job.inputs.len()
            && !folder.claims.values().any(|c| &c.id == id)
            && !self.jobs.contains_key(id)
        {
            job.id = id.clone();
        }
    }

    /// A candidate that goes to the error path without a run.
    fn reject(&mut self, name: &str, path: PathBuf, code: &'static str) {
        self.forget(name, std::slice::from_ref(&path));
        let Some(folder) = self.folders.get(name) else {
            return;
        };
        let (extras, _) = extras_of(
            &folder.config,
            &folder.input_dir,
            std::slice::from_ref(&path),
        );
        let probe = stability::probe(&path);
        // A file that is too large or still changes is not read.
        let record = InputRecord {
            name: file_name(&path),
            size: probe.map_or(0, |p| p.size),
            mtime_ns: probe.map_or(0, |p| p.mtime_ns),
            sha256: String::new(),
        };
        let Some(mut job) = self.new_job(name, vec![record], vec![path]) else {
            return;
        };
        job.extras = extras;
        self.claim(&mut job);
        self.fail(&job, code, BTreeMap::new(), None);
    }

    /// Makes a job from stable files and queues it.
    fn create(&mut self, name: &str, paths: Vec<PathBuf>) {
        let mut inputs = Vec::new();
        for path in &paths {
            let record = stability::probe(path).and_then(|probe| {
                Some(InputRecord {
                    name: file_name(path),
                    size: probe.size,
                    mtime_ns: probe.mtime_ns,
                    sha256: sha256_file(path).ok()?,
                })
            });
            match record {
                Some(record) => inputs.push(record),
                // Gone or locked: the next scan finds what is left.
                None => return self.forget(name, &paths),
            }
        }
        self.forget(name, &paths);
        let Some(mut job) = self.new_job(name, inputs, paths) else {
            return;
        };
        self.claim(&mut job);
        if let Err(finding) = self.complete(&mut job) {
            let code = codes::ALL
                .into_iter()
                .find(|c| *c == finding.code)
                .unwrap_or(codes::INTERNAL);
            self.fail(&job, code, finding.args, None);
            return;
        }
        // Without the journal line there is no job; the files are found again.
        if self.journal(&job, JobState::Waiting, |_| {}).is_ok() {
            self.scheduler.push(name, &job.id, job.now);
            self.jobs.insert(job.id.clone(), job);
        }
    }

    /// Fills in what sidecar, file names and configuration say.
    fn complete(&self, job: &mut Job) -> Result<(), Finding> {
        let Some(folder) = self.folders.get(&job.hotfolder) else {
            return Ok(());
        };
        let found = details(&folder.config, &folder.input_dir, &job.paths);
        let found = match found {
            Ok(found) => found,
            Err(finding) => {
                job.extras = extras_of(&folder.config, &folder.input_dir, &job.paths).0;
                return Err(finding);
            }
        };
        job.extras = found.extras;
        job.data_sha = found
            .data
            .as_deref()
            .and_then(|data| sha256_file(data).ok());
        job.data = found.data;
        if let Some(template) = found.template {
            job.template = template;
        }
        job.profile = found.profile;
        job.params = found.params;
        job.pages = found.pages;
        if let Some(subdir) = &found.subdir
            && exec::subdir_escapes(&folder.config.output_dir, subdir)
        {
            return Err(Finding::new(codes::SIDECAR_INVALID).arg("field", "output_subdir"));
        }
        job.subdir = found.subdir;
        job.output_pattern = output_name(&folder.config, job)?;
        Ok(())
    }

    // Running.

    fn dispatch(&mut self) {
        let mut refused = Vec::new();
        while let Some((name, id)) = self.scheduler.next() {
            if !self.start_attempt(&id) {
                refused.push((name, id));
            }
        }
        // Outside the loop, or the same job would be next again.
        let due = self.options.clock.monotonic() + JOURNAL_RETRY;
        for (name, id) in refused {
            self.scheduler.finish(&name);
            self.later.push((due, id, Later::Queue));
        }
        self.shared
            .max_running
            .fetch_max(self.workers.len(), Ordering::SeqCst);
    }

    fn start_attempt(&mut self, id: &str) -> bool {
        let Some(mut job) = self.jobs.remove(id) else {
            return false;
        };
        job.attempt += 1;
        if self.journal(&job, JobState::Running, |_| {}).is_err() {
            job.attempt -= 1;
            self.jobs.insert(job.id.clone(), job);
            return false;
        }
        let Some(folder) = self.folders.get(&job.hotfolder) else {
            return false;
        };
        let staging = folder.staging(&job.id);
        let spec = JobSpec {
            source_dir: Some(
                folder
                    .done_dir()
                    .unwrap_or_else(|| folder.input_dir.clone()),
            ),
            ..job.spec()
        };
        let command = exec::command(
            &self.service,
            &self.options.cli,
            &self.options.extra_args,
            &spec,
            &staging,
        );
        job.call = command
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let limits = Limits {
            timeout: Duration::try_from_secs_f64(folder.config.timeout_minutes * 60.0)
                .unwrap_or(Duration::MAX),
            memory_mb: folder.config.memory_mb,
        };
        let expected: Vec<(PathBuf, String)> = job
            .paths
            .iter()
            .cloned()
            .zip(job.inputs.iter().map(|i| i.sha256.clone()))
            .collect();
        let sender = self.sender.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.stops.insert(job.id.clone(), Arc::clone(&cancel));
        let output_dir = folder.output_dir.clone();
        let subdir = job.subdir.clone();
        let data = job.data.clone().zip(job.data_sha.clone());
        let id = job.id.clone();
        self.jobs.insert(id.clone(), job);
        let worker_id = id.clone();
        let worker = thread::Builder::new().spawn(move || {
            let result = if expected
                .iter()
                .any(|(path, sha)| sha256_file(path).ok().as_ref() != Some(sha))
            {
                AttemptResult::without_run(Outcome::InputChanged)
            } else if data
                .as_ref()
                .is_some_and(|(path, sha)| sha256_file(path).ok().as_ref() != Some(sha))
            {
                AttemptResult::without_run(Outcome::DataChanged)
            } else if prepare(&output_dir, &staging)
                .and_then(|()| match &subdir {
                    Some(subdir) => fs::write(staging.join(SUBDIR), subdir),
                    None => Ok(()),
                })
                .is_err()
            {
                AttemptResult::without_run(Outcome::Exit(3))
            } else {
                exec::run(command, &staging, limits, &cancel)
            };
            let _ = sender.send((worker_id, result));
        });
        match worker {
            Ok(worker) => {
                self.workers.insert(id, worker);
            }
            Err(_) => {
                let _ = self
                    .sender
                    .send((id, AttemptResult::without_run(Outcome::Crashed)));
            }
        }
        true
    }

    fn finished(&mut self, id: &str, result: AttemptResult) {
        if let Some(worker) = self.workers.remove(id) {
            let _ = worker.join();
        }
        self.stops.remove(id);
        if self.cancelling.remove(id) {
            // `cancel`: the error path, whatever the child did meanwhile.
            if let Some(job) = self.jobs.remove(id) {
                self.scheduler.finish(&job.hotfolder);
                self.fail(&job, codes::CANCELLED, BTreeMap::new(), None);
            }
            return;
        }
        // Otherwise only a stop cancels; the job stays as it is.
        if result.outcome == Outcome::Cancelled {
            self.mark_stopped(id);
            return;
        }
        let Some(mut job) = self.jobs.remove(id) else {
            return;
        };
        self.scheduler.finish(&job.hotfolder);
        if result.outcome == Outcome::DataChanged {
            // Not an attempt: back to waiting until the data source is stable again.
            job.attempt = job.attempt.saturating_sub(1);
            let _ = self.journal(&job, JobState::Waiting, |_| {});
            if let Some(folder) = self.folders.get_mut(&job.hotfolder) {
                folder.held.insert(
                    job.id.clone(),
                    Held {
                        stopped: false,
                        interrupted: false,
                    },
                );
            }
            self.jobs.insert(job.id.clone(), job);
            return;
        }
        if result.outcome == Outcome::Exit(0)
            && let Some(json) = result.json
        {
            self.finalize(job, json, result.duration);
            return;
        }
        match decide(result.outcome, job.attempt) {
            Decision::Retry { after } => {
                let exit_code = exit_code(result.outcome);
                let millis = millis(result.duration);
                // Also tells a restart that this attempt ended. If the line cannot be written,
                // the restart counts the attempt as interrupted.
                let _ = self.journal(&job, JobState::Waiting, |e| {
                    e.exit_code = exit_code;
                    e.duration_ms = Some(millis);
                });
                let due = self.options.clock.monotonic() + after;
                self.later.push((due, job.id.clone(), Later::Queue));
                self.jobs.insert(job.id.clone(), job);
            }
            Decision::Fail { code } => {
                let code = if result.outcome == Outcome::Exit(2) {
                    input_code(result.json.as_ref().is_some_and(exec::is_encrypted))
                } else {
                    code
                };
                self.fail(&job, code, BTreeMap::new(), Some(&result));
            }
        }
    }

    fn run_later(&mut self, at: Duration) {
        let mut due = Vec::new();
        let mut index = 0;
        while index < self.later.len() {
            if self.later[index].0 <= at {
                due.push(self.later.remove(index));
            } else {
                index += 1;
            }
        }
        for (_, id, what) in due {
            match what {
                Later::Queue => {
                    if let Some(job) = self.jobs.get(&id) {
                        self.scheduler.push(&job.hotfolder, &id, job.now);
                    }
                }
                Later::Commit(json, duration) => {
                    if let Some(job) = self.jobs.remove(&id) {
                        self.finalize(job, *json, duration);
                    }
                }
            }
        }
    }

    // Ends.

    /// Takes over the results of a successful attempt.
    fn finalize(&mut self, mut job: Job, json: Value, duration: Duration) {
        let Some(folder) = self.folders.get_mut(&job.hotfolder) else {
            return;
        };
        let staging = folder.staging(&job.id);
        let taken = exec::commit(&staging, &folder.output_dir, job.subdir.as_deref(), &json);
        let outputs = match taken {
            Ok(outputs) => outputs,
            Err(e) => {
                folder.note("results", &e);
                job.commit_tries += 1;
                match decide(Outcome::Exit(3), job.commit_tries) {
                    Decision::Retry { after } => {
                        let due = self.options.clock.monotonic() + after;
                        let what = Later::Commit(Box::new(json), duration);
                        self.later.push((due, job.id.clone(), what));
                        self.jobs.insert(job.id.clone(), job);
                    }
                    Decision::Fail { code } => {
                        let args = BTreeMap::from([("detail".to_owned(), e.to_string())]);
                        self.fail(&job, code, args, None);
                    }
                }
                return;
            }
        };
        let issues = exec::count_issues(&json);
        let output_dir = folder.output_dir.clone();
        let planned = folder.config.post_actions.len();
        let files: Vec<PathBuf> = outputs.iter().map(|o| output_dir.join(o)).collect();
        let written = self.journal(&job, JobState::Done, |e| {
            e.outputs.clone_from(&outputs);
            e.exit_code = Some(0);
            e.issues = Some(issues);
            e.duration_ms = Some(millis(duration));
            if planned > 0 {
                e.actions_planned = Some(planned);
                e.action_files = lossy(&files);
            }
        });
        let Ok(entry) = written else {
            let due = self.options.clock.monotonic() + JOURNAL_RETRY;
            let what = Later::Commit(Box::new(json), duration);
            self.later.push((due, job.id.clone(), what));
            self.jobs.insert(job.id.clone(), job);
            return;
        };
        let extras = self.own_extras(&job);
        let Some(folder) = self.folders.get_mut(&job.hotfolder) else {
            return;
        };
        folder.done += 1;
        let inputs = job
            .paths
            .iter()
            .cloned()
            .zip(job.inputs.iter().map(|i| i.sha256.clone()))
            .collect();
        let target = folder.done_dir();
        folder.leftovers.push(Leftover {
            inputs,
            extras,
            target,
            then: None,
        });
        retry_leftovers(folder);
        let _ = fs::remove_dir_all(&staging);
        let sizes = sizes_of(&job);
        let no_args = BTreeMap::new();
        let report = Report {
            code: None,
            args: &no_args,
            inputs: &sizes,
            template: &job.template,
            params: &job.params,
            call: &job.call,
            exit_code: Some(0),
            json: Some(&json),
            outputs: &outputs,
            duration_ms: Some(millis(duration)),
            language: self.service.language,
            without_texts: job.data.is_some(),
        };
        let text = report.text();
        let log = self.save_log(&job.hotfolder, job.now, &job.id, &text);
        let subject = Subject {
            base: output_dir,
            files,
            names: Vec::new(),
        };
        self.begin_actions(&job.hotfolder, entry, subject, log);
    }

    /// The sidecar and data sources of a job that no other job and no other candidate in the
    /// input folder needs.
    fn own_extras(&self, job: &Job) -> Vec<PathBuf> {
        let needed = self
            .folders
            .get(&job.hotfolder)
            .map(|folder| needed_by_others(folder, &job.paths))
            .unwrap_or_default();
        job.extras
            .iter()
            .filter(|path| {
                !needed.contains(*path)
                    && !self.jobs.values().any(|other| other.extras.contains(path))
            })
            .cloned()
            .collect()
    }

    /// The error path (spec 5.3.6). `job` is not in the list of jobs.
    fn fail(
        &mut self,
        job: &Job,
        code: &'static str,
        args: BTreeMap<String, String>,
        result: Option<&AttemptResult>,
    ) {
        let mut extras = self.own_extras(job);
        let Some(folder) = self.folders.get_mut(&job.hotfolder) else {
            return;
        };
        // A file replaced at the same path is a new candidate: it stays, and so do the sidecar
        // and data source it needs.
        let own: Vec<PathBuf> = job
            .paths
            .iter()
            .zip(&job.inputs)
            // A rejected input has no hash: it was not read on purpose, and nothing replaces it.
            .filter(|(path, input)| {
                input.sha256.is_empty() || sha256_file(path).is_ok_and(|sha| sha == input.sha256)
            })
            .map(|(path, _)| path.clone())
            .collect();
        let needed = needed_by_others(folder, &own);
        extras.retain(|path| !needed.contains(path));
        // Inputs first: after a crash in between, the job is not run without its sidecar.
        // What arrived counts even if a later file fails.
        let mut moved = Vec::new();
        let mut placed = Vec::new();
        let transfer = move_noting(&own, &folder.error_dir, &mut moved, &mut placed)
            .and_then(|()| move_noting(&extras, &folder.error_dir, &mut Vec::new(), &mut placed));
        let waiting = transfer.is_err();
        match transfer {
            Ok(()) => {}
            Err(e) => {
                folder.note("error folder", &e);
                let inputs = job
                    .paths
                    .iter()
                    .cloned()
                    .zip(job.inputs.iter().map(|i| i.sha256.clone()))
                    .collect();
                let target = Some(folder.error_dir.clone());
                folder.leftovers.push(Leftover {
                    inputs,
                    extras,
                    target,
                    then: None,
                });
            }
        }
        let exit = result.and_then(|r| exit_code(r.outcome));
        let json = result.and_then(|r| r.json.as_ref());
        let sizes = sizes_of(job);
        let duration = result.map(|r| millis(r.duration));
        let name = moved
            .first()
            .map(|p| file_name(p))
            .or_else(|| job.inputs.first().map(|i| i.name.clone()))
            .unwrap_or_else(|| job.id.clone());
        let report = Report {
            code: Some(code),
            args: &args,
            inputs: &sizes,
            template: &job.template,
            params: &job.params,
            call: &job.call,
            exit_code: exit,
            json,
            outputs: &[],
            duration_ms: duration,
            language: self.service.language,
            without_texts: job.data.is_some(),
        };
        let text = report.text();
        if let Err(e) = exec::write_error_files(&folder.error_dir, &name, &report, &text) {
            folder.note("error files", &e);
        }
        folder.error += 1;
        let staging = folder.staging(&job.id);
        let error_dir = folder.error_dir.clone();
        let planned = folder.config.on_error.len();
        let issues = json.map(exec::count_issues);
        let journaled = self.journal(job, JobState::Error, |e| {
            e.error = Some(JobError {
                code: code.to_owned(),
                args,
            });
            e.exit_code = exit;
            e.issues = issues;
            e.duration_ms = duration;
            e.error_files = placed;
            if planned > 0 {
                e.actions_planned = Some(planned);
                e.action_files = lossy(&moved);
                e.actions_wait = waiting;
            }
        });
        let _ = fs::remove_dir_all(&staging);
        let log = self.save_log(&job.hotfolder, job.now, &job.id, &text);
        if let Ok(entry) = journaled {
            if waiting {
                // The actions work on the inputs: they start once the inputs got there.
                if let Some(leftover) = self
                    .folders
                    .get_mut(&job.hotfolder)
                    .and_then(|f| f.leftovers.last_mut())
                {
                    leftover.then = Some(Deferred {
                        entry,
                        log,
                        arrived: moved,
                    });
                }
            } else {
                let subject = Subject {
                    base: error_dir,
                    files: moved,
                    names: Vec::new(),
                };
                self.begin_actions(&job.hotfolder, entry, subject, log);
            }
        }
    }

    // Actions and logs.

    /// Writes the log of a job; `None` if it cannot be written.
    fn save_log(&mut self, hotfolder: &str, now: i64, job: &str, text: &str) -> Option<PathBuf> {
        let path = exec::log_path(&self.service.state_dir, hotfolder, now, job);
        match exec::write_log(&path, text) {
            Ok(()) => Some(path),
            Err(e) => {
                if let Some(folder) = self.folders.get_mut(hotfolder) {
                    folder.note("log", &e);
                }
                tracing::warn!(hotfolder, job, "log: {e}");
                None
            }
        }
    }

    /// Starts the actions of `entry` that have no result yet, in a thread of their own.
    fn begin_actions(
        &mut self,
        hotfolder: &str,
        entry: Entry,
        subject: Subject,
        log: Option<PathBuf>,
    ) {
        let Some(folder) = self.folders.get(hotfolder) else {
            return;
        };
        let on_error = entry.state == JobState::Error;
        let all = if on_error {
            &folder.config.on_error
        } else {
            &folder.config.post_actions
        };
        let planned = entry.actions_planned.unwrap_or(0);
        let list: Vec<(usize, Action)> = all
            .iter()
            .enumerate()
            .take(planned)
            .filter(|(index, _)| !entry.actions.iter().any(|a| a.index == *index))
            .map(|(index, action)| (index, action.clone()))
            .collect();
        if list.is_empty() || self.action_runs.contains_key(&entry.job) {
            return;
        }
        let first = entry
            .inputs
            .first()
            .map(|i| i.name.clone())
            .unwrap_or_default();
        let context = ActionContext {
            hotfolder: hotfolder.to_owned(),
            job: entry.job.clone(),
            state: entry.state,
            inputs: entry.inputs.iter().map(|i| i.name.clone()).collect(),
            issues: entry.issues.unwrap_or_default(),
            error: entry.error.clone(),
            vars: vars_of(
                &folder.config,
                &entry.job,
                &first,
                entry.now,
                entry.params.clone(),
            ),
            input_dirs: self.input_dirs.clone(),
            params_cut: entry.params_cut.clone(),
        };
        let cancel = Arc::clone(&self.cancel);
        let sender = self.action_sender.clone();
        let job = entry.job.clone();
        let thread = thread::Builder::new()
            .name("hotfolder-actions".to_owned())
            .spawn(move || run_actions(&job, &list, subject, &context, &cancel, &sender));
        match thread {
            Ok(thread) => {
                self.action_runs.insert(
                    entry.job.clone(),
                    ActionRun {
                        hotfolder: hotfolder.to_owned(),
                        on_error,
                        log,
                        thread: Some(thread),
                        entry,
                    },
                );
            }
            // They run after the next start.
            Err(e) => tracing::warn!(hotfolder, "actions: {e}"),
        }
    }

    /// Records what the action threads report.
    fn collect_actions(&mut self) {
        while let Ok(event) = self.action_receiver.try_recv() {
            match event {
                ActionEvent::Step {
                    job,
                    index,
                    outcome,
                    files,
                    base,
                    names,
                } => {
                    let Some(run) = self.action_runs.get_mut(&job) else {
                        continue;
                    };
                    run.entry.actions.retain(|a| a.index != index);
                    run.entry.actions.push(ActionResult {
                        index,
                        ok: outcome.ok,
                        message: outcome.message.clone(),
                    });
                    run.entry.action_files = lossy(&files);
                    run.entry.action_base = Some(base.to_string_lossy().into_owned());
                    run.entry.action_names = names;
                    run.entry.at = format_utc(self.options.clock.now_unix());
                    let german = self.service.language == Language::De;
                    let what = match (run.on_error, german) {
                        (false, true) => "Nachaktion",
                        (false, false) => "Post action",
                        (true, true) => "Fehleraktion",
                        (true, false) => "Error action",
                    };
                    let state = match (outcome.ok, german) {
                        (true, _) => "ok",
                        (false, true) => "gescheitert",
                        (false, false) => "failed",
                    };
                    if let Some(folder) = self.folders.get_mut(&run.hotfolder) {
                        // A line that cannot be written is tried again; else a restart would
                        // repeat the action on the files' old places.
                        match folder.journal.append(run.entry.clone()) {
                            Ok(()) => {
                                self.unwritten.remove(&job);
                            }
                            Err(e) => {
                                folder.note("journal", &e);
                                self.unwritten.insert(
                                    job.clone(),
                                    (run.hotfolder.clone(), run.entry.clone()),
                                );
                            }
                        }
                        if !outcome.ok {
                            folder.last_error =
                                Some(format!("{what} {}: {}", index + 1, outcome.message));
                            tracing::warn!(
                                hotfolder = %run.hotfolder,
                                job = %job,
                                "{what} {} failed: {}",
                                index + 1,
                                outcome.message
                            );
                        }
                    }
                    if let Some(log) = &run.log {
                        let kind = folder_action_kind(&self.folders, run, index);
                        let mut line = format!(
                            "{what} {} ({kind}): {state} – {}\n",
                            index + 1,
                            outcome.message
                        );
                        for detail in outcome.detail.lines() {
                            line.push_str("  ");
                            line.push_str(detail);
                            line.push('\n');
                        }
                        let _ = exec::append_log(log, &line);
                    }
                }
                ActionEvent::End { job } => {
                    if let Some(mut run) = self.action_runs.remove(&job)
                        && let Some(thread) = run.thread.take()
                    {
                        let _ = thread.join();
                    }
                }
            }
        }
    }

    /// Writes the journal lines of action results that failed before.
    fn write_unwritten(&mut self) {
        let unwritten = std::mem::take(&mut self.unwritten);
        for (job, (hotfolder, entry)) in unwritten {
            let Some(folder) = self.folders.get_mut(&hotfolder) else {
                continue;
            };
            // A newer result of a running job replaces this line anyway.
            if self
                .action_runs
                .get(&job)
                .is_some_and(|run| run.entry.at != entry.at)
            {
                continue;
            }
            if let Err(e) = folder.journal.append(entry.clone()) {
                folder.note("journal", &e);
                self.unwritten.insert(job, (hotfolder, entry));
            }
        }
    }

    /// Starts the error actions whose inputs reached the error folder.
    fn start_ready(&mut self) {
        let now = format_utc(self.options.clock.now_unix());
        let mut ready = Vec::new();
        for (name, folder) in &mut self.folders {
            for (deferred, files) in std::mem::take(&mut folder.ready) {
                ready.push((name.clone(), folder.error_dir.clone(), deferred, files));
            }
        }
        for (name, error_dir, deferred, files) in ready {
            let mut entry = deferred.entry;
            entry.actions_wait = false;
            entry.action_files = lossy(&files);
            entry.at.clone_from(&now);
            if let Some(folder) = self.folders.get_mut(&name)
                && let Err(e) = folder.journal.append(entry.clone())
            {
                folder.note("journal", &e);
                self.unwritten
                    .insert(entry.job.clone(), (name.clone(), entry.clone()));
            }
            let subject = Subject {
                base: error_dir,
                files,
                names: Vec::new(),
            };
            self.begin_actions(&name, entry, subject, deferred.log);
        }
    }

    /// Deletes old files of every hotfolder and compacts the journals (spec 8).
    fn sweep_all(&mut self) {
        let now = self.options.clock.now_unix();
        let days = self.service.retention_days;
        let pending = pending_files(
            &self.service.state_dir,
            self.folders.values().map(|f| &f.config),
        );
        for folder in self.folders.values_mut() {
            if sweep(&self.service.state_dir, &folder.config, days, now, &pending)
                && let Err(e) = folder.journal.compact_open(days, now)
            {
                folder.note("journal", &e);
            }
        }
    }

    // Restart.

    /// Brings the jobs of a journal back (spec 5.5).
    fn recover(&mut self, name: &str, entries: &[Entry]) {
        let lasts = last_states(entries);
        // The newest job of each input name decides what happens to a file with that name.
        let mut newest: BTreeMap<&str, &str> = BTreeMap::new();
        for entry in &lasts {
            for input in &entry.inputs {
                newest.insert(&input.name, &entry.job);
            }
        }
        for entry in &lasts {
            match entry.state {
                JobState::Waiting | JobState::Running => self.resume(name, entry, entries),
                JobState::Done | JobState::Error => {
                    let Some(folder) = self.folders.get_mut(name) else {
                        return;
                    };
                    let _ = fs::remove_dir_all(folder.staging(&entry.job));
                    // A failed job whose inputs did not reach the error folder finishes its
                    // move without running again.
                    let target = if entry.state == JobState::Error {
                        folder.error += 1;
                        Some(folder.error_dir.clone())
                    } else {
                        folder.done += 1;
                        folder.done_dir()
                    };
                    // Inputs that `retry` put back wait for their new job, under its id.
                    let mut kept = BTreeSet::new();
                    if entry.retried.is_some()
                        && entry
                            .inputs
                            .iter()
                            .all(|i| newest.get(i.name.as_str()) == Some(&entry.job.as_str()))
                        && let Err(e) = finish_retry(&folder.input_dir, &folder.error_dir, entry)
                    {
                        // Back to the error folder as a whole: a later retry takes it again.
                        folder.note("retry after a restart", &e);
                    }
                    if let Some(new_id) = &entry.retried
                        && entry
                            .inputs
                            .iter()
                            .all(|i| stability::probe(&folder.input_dir.join(&i.name)).is_some())
                    {
                        for input in &entry.inputs {
                            let path = folder.input_dir.join(&input.name);
                            if newest.get(input.name.as_str()) == Some(&entry.job.as_str())
                                && stability::probe(&path).is_some()
                            {
                                let claim = Claim {
                                    id: new_id.clone(),
                                    retry_of: entry.job.clone(),
                                    record: input.clone(),
                                };
                                folder.claims.insert(input.name.clone(), claim);
                                kept.insert(input.name.as_str());
                            }
                        }
                    }
                    // Still the same file: same content and not written again since.
                    let left: Vec<(PathBuf, String)> = entry
                        .inputs
                        .iter()
                        .filter(|i| !kept.contains(i.name.as_str()))
                        .filter(|i| newest.get(i.name.as_str()) == Some(&entry.job.as_str()))
                        .filter(|i| {
                            let path = folder.input_dir.join(&i.name);
                            // A rejected input has no hash (too large): size and time decide.
                            stability::probe(&path).is_some_and(|p| {
                                p.mtime_ns == i.mtime_ns
                                    && (!i.sha256.is_empty() || p.size == i.size)
                            }) && (i.sha256.is_empty()
                                || sha256_file(&path).is_ok_and(|sha| sha == i.sha256))
                        })
                        .map(|i| (folder.input_dir.join(&i.name), i.sha256.clone()))
                        .collect();
                    // Inputs already moved, whose sidecar or data source may not have followed.
                    let gone: Vec<PathBuf> = entry
                        .inputs
                        .iter()
                        .filter(|_| entry.retried.is_none())
                        .filter(|i| newest.get(i.name.as_str()) == Some(&entry.job.as_str()))
                        .map(|i| folder.input_dir.join(&i.name))
                        .filter(|path| stability::probe(path).is_none())
                        .collect();
                    let paths: Vec<PathBuf> = left.iter().map(|(p, _)| p.clone()).collect();
                    let (mut extras, _) = extras_of(&folder.config, &folder.input_dir, &paths);
                    // Only what was there when the job was made: a newer sidecar or data source
                    // belongs to a file still to come.
                    let made = i128::from(entry.now.saturating_add(1)) * 1_000_000_000;
                    let (stale, _) = extras_of(&folder.config, &folder.input_dir, &gone);
                    for path in stale {
                        if !extras.contains(&path)
                            && stability::probe(&path).is_some_and(|p| p.mtime_ns < made)
                        {
                            extras.push(path);
                        }
                    }
                    let log = exec::log_path(&self.service.state_dir, name, entry.now, &entry.job);
                    let log = log.exists().then_some(log);
                    // Error actions that waited for inputs still in the input folder wait on.
                    let wait = entry.actions_wait && !left.is_empty();
                    let mut entry = entry.clone();
                    if entry.actions_wait && left.is_empty() {
                        // The inputs got there before the restart: those the journal knows,
                        // and the others under their own names. The actions wait no longer.
                        entry.actions_wait = false;
                        for input in &entry.inputs {
                            let path = folder.error_dir.join(&input.name);
                            // `x-2.pdf` is `x.pdf` placed under a number: not the file of
                            // another job under the plain name.
                            let known = entry.action_files.iter().any(|f| {
                                let placed = file_name(Path::new(f));
                                placed == input.name
                                    || retention::unnumbered(&placed).as_deref()
                                        == Some(input.name.as_str())
                            });
                            if !known && path.exists() {
                                entry.action_files.push(path.to_string_lossy().into_owned());
                            }
                        }
                        if let Err(e) = folder.journal.append(entry.clone()) {
                            folder.note("journal", &e);
                        }
                    }
                    if !left.is_empty() || !extras.is_empty() {
                        let then = wait.then(|| Deferred {
                            entry: entry.clone(),
                            log: log.clone(),
                            arrived: entry.action_files.iter().map(PathBuf::from).collect(),
                        });
                        folder.leftovers.push(Leftover {
                            inputs: left,
                            extras,
                            target,
                            then,
                        });
                        retry_leftovers(folder);
                    }
                    // The actions the journal does not list as done.
                    if entry.actions_planned.is_some() && !wait {
                        let subject = folder.subject_of(&entry);
                        self.begin_actions(name, entry, subject, log);
                    }
                }
            }
        }
    }

    /// A waiting or running job of the journal.
    fn resume(&mut self, name: &str, entry: &Entry, entries: &[Entry]) {
        let Some(folder) = self.folders.get(name) else {
            return;
        };
        let staging = folder.staging(&entry.job);
        let paths = entry
            .inputs
            .iter()
            .map(|i| folder.input_dir.join(&i.name))
            .collect();
        let Some(mut job) = self.new_job(name, entry.inputs.clone(), paths) else {
            return;
        };
        job.id.clone_from(&entry.job);
        job.retry_of.clone_from(&entry.retry_of);
        job.now = entry.now;
        job.attempt = entry.attempt;
        if entry.state == JobState::Running
            && let Some(json) = exec::read_result(&staging)
        {
            // The attempt succeeded. The journal holds cut values only; the files say the
            // rest, and if they cannot, the job still keeps its results. They go where the
            // attempt was to put them.
            let _ = self.complete(&mut job);
            job.subdir = fs::read_to_string(staging.join(SUBDIR)).ok();
            job.template.clone_from(&entry.template);
            self.finalize(job, json, Duration::ZERO);
            return;
        }
        job.template.clone_from(&entry.template);
        let mut held = Held {
            stopped: false,
            interrupted: false,
        };
        if entry.state == JobState::Running {
            if staging.join(STOPPED).exists() {
                // A stop is not an interruption to count.
                held.stopped = true;
            } else {
                let interrupted = entries
                    .iter()
                    .rev()
                    .filter(|e| e.job == entry.job)
                    .take_while(|e| e.state == JobState::Running)
                    .count();
                held.interrupted = interrupted > MAX_INTERRUPTED;
            }
        }
        // Sidecar and data source may have changed while the service was stopped: the job is
        // queued once they are stable again (`release`).
        if let Some(folder) = self.folders.get_mut(name) {
            folder.held.insert(job.id.clone(), held);
        }
        self.jobs.insert(job.id.clone(), job);
    }

    /// Queues the restored jobs whose sidecar and data source are stable.
    fn release(&mut self, name: &str, at: Duration) {
        let Some(folder) = self.folders.get_mut(name) else {
            return;
        };
        if folder.held.is_empty() {
            return;
        }
        let mut decided: Vec<(String, Held, bool)> = Vec::new();
        for (id, held) in &folder.held {
            let Some(job) = self.jobs.get(id) else {
                decided.push((id.clone(), *held, false));
                continue;
            };
            let mut ready = true;
            let mut unstable = false;
            for path in &job.paths {
                let mut deps = Vec::new();
                if folder.config.sidecar {
                    deps.push(sidecar_path(path));
                }
                if let Some(source) = scan::data_source_name(&file_name(path), &folder.config) {
                    deps.push(folder.input_dir.join(source));
                }
                for dep in deps {
                    // A missing file is for `complete` to judge.
                    if let Some(probe) = stability::probe(&dep) {
                        match folder.tracker.observe(&dep, Some(probe), at) {
                            Verdict::Stable => {}
                            Verdict::Unstable => unstable = true,
                            _ => ready = false,
                        }
                    }
                }
            }
            if unstable {
                decided.push((id.clone(), *held, true));
            } else if ready {
                decided.push((id.clone(), *held, false));
            }
        }
        for (id, _, _) in &decided {
            folder.held.remove(id);
        }
        for (id, held, unstable) in decided {
            let Some(mut job) = self.jobs.remove(&id) else {
                continue;
            };
            if let Some(folder) = self.folders.get_mut(name) {
                for path in &job.paths {
                    folder.tracker.forget(&sidecar_path(path));
                    if let Some(source) = scan::data_source_name(&file_name(path), &folder.config) {
                        folder.tracker.forget(&folder.input_dir.join(source));
                    }
                }
            }
            let template = job.template.clone();
            let completed = self.complete(&mut job);
            job.template = template;
            if unstable {
                self.fail(&job, codes::UNSTABLE, BTreeMap::new(), None);
                continue;
            }
            if let Err(finding) = completed {
                let code = codes::ALL
                    .into_iter()
                    .find(|c| *c == finding.code)
                    .unwrap_or(codes::INTERNAL);
                self.fail(&job, code, finding.args, None);
                continue;
            }
            if held.interrupted {
                self.fail(&job, codes::INTERNAL, BTreeMap::new(), None);
                continue;
            }
            if held.stopped {
                let _ = self.journal(&job, JobState::Waiting, |_| {});
            }
            self.scheduler.push(name, &job.id, job.now);
            self.jobs.insert(job.id.clone(), job);
        }
    }
}

/// Creates the empty staging folder of an attempt.
fn prepare(output_dir: &Path, staging: &Path) -> io::Result<()> {
    match fs::remove_dir_all(staging) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    // An output folder that is gone, such as a share, is not created again.
    fs::metadata(output_dir)?;
    fs::create_dir_all(exec::out_dir(staging))
}

/// The sidecars and data sources that the candidates in the input folder need, other than
/// `own`: such a file stays where it is when a job with the same one ends.
fn needed_by_others(folder: &Folder, own: &[PathBuf]) -> BTreeSet<PathBuf> {
    let mut needed = BTreeSet::new();
    let others = scan::list_candidates(&folder.input_dir, &folder.config)
        .unwrap_or_default()
        .into_iter()
        .chain(folder.pending.keys().cloned())
        .filter(|path| !own.contains(path));
    for path in others {
        needed.insert(sidecar_path(&path));
        if let Some(source) = scan::data_source_name(&file_name(&path), &folder.config) {
            needed.insert(folder.input_dir.join(source));
        }
    }
    needed
}

/// Moves or deletes what still lies in the input folder.
fn retry_leftovers(folder: &mut Folder) {
    let mut left = Vec::new();
    for mut leftover in std::mem::take(&mut folder.leftovers) {
        // A file with another content is a new candidate.
        leftover.inputs.retain(|(path, sha)| {
            stability::probe(path).is_some()
                && (sha.is_empty() || sha256_file(path).is_ok_and(|now| now == *sha))
        });
        let inputs: Vec<PathBuf> = leftover.inputs.iter().map(|(p, _)| p.clone()).collect();
        // A replaced input or another job may need the same sidecar or data source.
        let needed = needed_by_others(folder, &inputs);
        leftover.extras.retain(|path| !needed.contains(path));
        // Sidecar and data first: what stays behind after a crash is found by the input.
        let mut moved = Vec::new();
        let done = match &leftover.target {
            Some(dir) => exec::move_inputs(&leftover.extras, dir)
                .and_then(|_| exec::move_into(&inputs, dir, &mut moved)),
            None => {
                exec::delete_inputs(&leftover.extras).and_then(|()| exec::delete_inputs(&inputs))
            }
        };
        // Waiting error actions remember every input that arrived, in the journal too.
        if let Some(then) = &mut leftover.then
            && !moved.is_empty()
        {
            then.arrived.append(&mut moved);
            then.entry.action_files = lossy(&then.arrived);
            // Also on success: a stop before the actions start must not lose a numbered name.
            if let Err(e) = folder.journal.append(then.entry.clone()) {
                folder.note("journal", &e);
            }
        }
        match done {
            Ok(()) => {
                if let Some(then) = leftover.then {
                    let files = then.arrived.clone();
                    folder.ready.push((then, files));
                }
            }
            Err(e) => {
                folder.note("done or error folder", &e);
                left.push(leftover);
            }
        }
    }
    folder.leftovers = left;
}

fn exit_code(outcome: Outcome) -> Option<i32> {
    match outcome {
        Outcome::Exit(code) => Some(code),
        _ => None,
    }
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// Completes a retry that a stop interrupted: the files of `entry` still in the error folder
/// follow those already back in the input folder. When a move fails, the inputs go back to
/// the error folder instead, so the job is never taken in part.
fn finish_retry(input_dir: &Path, error_dir: &Path, entry: &Entry) -> io::Result<()> {
    let place = |name: &str| {
        entry
            .error_files
            .iter()
            .find(|f| f.name == name)
            .map_or_else(|| name.to_owned(), |f| f.to.clone())
    };
    let names: BTreeSet<&str> = entry.inputs.iter().map(|i| i.name.as_str()).collect();
    let extras = entry
        .error_files
        .iter()
        .filter(|f| !names.contains(f.name.as_str()))
        .map(|f| (f.to.clone(), f.name.clone()));
    let inputs = entry
        .inputs
        .iter()
        .map(|i| (place(&i.name), i.name.clone()));
    let moves: Vec<(PathBuf, PathBuf)> = extras
        .chain(inputs)
        .map(|(from, to)| (error_dir.join(from), input_dir.join(to)))
        .filter(|(from, to)| exec::exists(from) && !exec::exists(to))
        .collect();
    let Err((e, _)) = move_all(&moves) else {
        return Ok(());
    };
    let back: Vec<(PathBuf, PathBuf)> = entry
        .inputs
        .iter()
        .map(|i| (input_dir.join(&i.name), error_dir.join(place(&i.name))))
        .filter(|(from, to)| exec::exists(from) && !exec::exists(to))
        .collect();
    // Undone moves are back already; what cannot move stays for discovery to judge.
    let _ = move_all(&back);
    Err(e)
}

/// Moves each `(from, to)` in order. When one fails, the moves made so far are undone in
/// reverse; the error comes back with the files that could not be moved back.
fn move_all(moves: &[(PathBuf, PathBuf)]) -> Result<(), (io::Error, Vec<(PathBuf, io::Error)>)> {
    for (done, (from, to)) in moves.iter().enumerate() {
        if let Err(e) = exec::move_file(from, to) {
            let stuck = moves[..done]
                .iter()
                .rev()
                .filter_map(|(from, to)| exec::move_file(to, from).err().map(|e| (to.clone(), e)))
                .collect();
            return Err((e, stuck));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(job: &str, state: &str, at: &str) -> Entry {
        serde_json::from_value(serde_json::json!({
            "seq": 0, "at": at, "job": job, "state": state, "attempt": 0,
            "inputs": [], "now": 0, "template": "t",
        }))
        .expect("entry")
    }

    /// Later lines in the same end state (action results) keep the time of the end.
    #[test]
    fn counts_use_the_time_a_job_ended() {
        let entries = [
            line("a", "running", "2026-01-01T00:00:00Z"),
            line("a", "done", "2026-01-01T00:01:00Z"),
            line("a", "done", "2026-01-03T00:00:00Z"),
            line("b", "error", "2026-01-01T00:02:00Z"),
            line("b", "waiting", "2026-01-02T00:00:00Z"),
            line("b", "error", "2026-01-02T00:05:00Z"),
            line("c", "running", "2026-01-03T00:00:00Z"),
        ];
        let mut ended = ended_at(&entries);
        ended.sort_unstable();
        let at = |t| parse_utc(t).expect("time");
        assert_eq!(
            ended,
            vec![
                (at("2026-01-01T00:01:00Z"), false),
                (at("2026-01-02T00:05:00Z"), true)
            ]
        );
    }

    /// A move that fails puts the earlier ones back.
    #[test]
    fn a_failed_move_undoes_the_earlier_ones() {
        let dir = tempfile::tempdir().expect("dir");
        let (errors, input) = (dir.path().join("e"), dir.path().join("in"));
        fs::create_dir_all(&errors).expect("errors");
        fs::create_dir_all(&input).expect("input");
        fs::write(errors.join("a.pdf"), b"a").expect("a");
        fs::write(errors.join("b.pdf"), b"b").expect("b");
        let moves = [
            (errors.join("a.pdf"), input.join("a.pdf")),
            (errors.join("b.pdf"), input.join("b.pdf")),
            (errors.join("gone.pdf"), input.join("gone.pdf")),
        ];
        let (_, stuck) = move_all(&moves).expect_err("fails");
        assert!(stuck.is_empty());
        assert!(errors.join("a.pdf").exists() && errors.join("b.pdf").exists());
        assert_eq!(fs::read_dir(&input).expect("input").count(), 0);
        move_all(&moves[..2]).expect("moves");
        assert!(input.join("b.pdf").exists());
    }

    /// A retry that a stop interrupted brings the rest of the job back after the restart.
    #[test]
    fn an_interrupted_retry_finishes_its_moves() {
        let dir = tempfile::tempdir().expect("dir");
        let (errors, input) = (dir.path().join("e"), dir.path().join("in"));
        fs::create_dir_all(&errors).expect("errors");
        fs::create_dir_all(&input).expect("input");
        fs::write(input.join("a.pdf"), b"a").expect("a");
        fs::write(errors.join("b-2.pdf"), b"b").expect("b");
        fs::write(errors.join("b.xml"), b"s").expect("sidecar");
        let mut entry = line("j", "error", "2026-01-01T00:00:00Z");
        for name in ["a.pdf", "b.pdf"] {
            entry.inputs.push(InputRecord {
                name: name.to_owned(),
                size: 1,
                mtime_ns: 0,
                sha256: String::new(),
            });
        }
        let moved = |name: &str, to: &str| MovedFile {
            name: name.to_owned(),
            to: to.to_owned(),
        };
        entry.error_files = vec![moved("b.pdf", "b-2.pdf"), moved("b.xml", "b.xml")];
        finish_retry(&input, &errors, &entry).expect("finishes");
        assert!(input.join("a.pdf").exists() && input.join("b.pdf").exists());
        assert!(input.join("b.xml").exists());
        assert_eq!(fs::read_dir(&errors).expect("errors").count(), 0);
    }
}
