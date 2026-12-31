// SPDX-License-Identifier: GPL-3.0-or-later

//! A client and connectors for the tests of the link and of the shell.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};

use spork_automation::Finding;
use spork_automation::control::{
    AutomationClient, ConfigText, ControlError, ErrorCode, FileTest, HotfolderInfo, JobDetail,
    JobList, JobQuery, JobSummary, Notification, Saved, Status,
};
use spork_automation::journal::{Entry, InputRecord, JobState};
use spork_automation::runtime::FolderState;

use super::link::{Connect, Connected, Halt, Mode};

/// A client that only answers `status`.
pub struct Fake;

fn refused() -> ControlError {
    ControlError::new(ErrorCode::Unavailable, "fake")
}

impl AutomationClient for Fake {
    fn status(&self) -> Result<Status, ControlError> {
        Ok(status(&[]))
    }
    fn list_jobs(&self, _: &JobQuery) -> Result<JobList, ControlError> {
        Err(refused())
    }
    fn get_job(&self, _: &str, _: &str) -> Result<JobDetail, ControlError> {
        Err(refused())
    }
    fn pause(&self, _: &str) -> Result<(), ControlError> {
        Err(refused())
    }
    fn resume(&self, _: &str) -> Result<(), ControlError> {
        Err(refused())
    }
    fn cancel(&self, _: &str, _: &str) -> Result<(), ControlError> {
        Err(refused())
    }
    fn retry(&self, _: &str, _: &str) -> Result<String, ControlError> {
        Err(refused())
    }
    fn retry_actions(&self, _: &str, _: &str) -> Result<(), ControlError> {
        Err(refused())
    }
    fn get_config(&self) -> Result<ConfigText, ControlError> {
        Err(refused())
    }
    fn validate_config(&self, _: &str) -> Result<Vec<Finding>, ControlError> {
        Err(refused())
    }
    fn save_config(&self, _: &str, _: &str) -> Result<Saved, ControlError> {
        Err(refused())
    }
    fn test_file(&self, _: &str, _: &Path) -> Result<FileTest, ControlError> {
        Err(refused())
    }
    fn subscribe(&self) -> Receiver<Notification> {
        mpsc::channel().1
    }
}

pub fn folder(name: &str, enabled: bool, state: FolderState) -> HotfolderInfo {
    HotfolderInfo {
        name: name.to_owned(),
        enabled,
        state,
        waiting: 0,
        running: 0,
        done_24h: 0,
        errors_24h: 0,
        last_error: None,
    }
}

pub fn status(folders: &[HotfolderInfo]) -> Status {
    Status {
        owner: None,
        config_path: "hotfolders.toml".to_owned(),
        config_hash: String::new(),
        state_dir: None,
        hotfolders: folders.to_vec(),
    }
}

/// A connector that answers with a connection whose notifications the test sends, and counts
/// its calls.
pub struct Scripted {
    calls: Arc<AtomicUsize>,
    notes: Arc<Mutex<Option<Sender<Notification>>>>,
    /// The runtime in the app was halted.
    pub halted: Arc<AtomicBool>,
    /// While set, connection attempts wait (see [`Scripted::hold`]).
    held: Arc<(Mutex<bool>, Condvar)>,
}

impl Scripted {
    #[must_use]
    pub fn new() -> Self {
        Self {
            calls: Arc::new(AtomicUsize::new(0)),
            notes: Arc::new(Mutex::new(None)),
            halted: Arc::new(AtomicBool::new(false)),
            held: Arc::new((Mutex::new(false), Condvar::new())),
        }
    }

    /// Makes connection attempts wait until [`Scripted::release`], so that a test sees an
    /// attempt in flight however fast the thread runs.
    pub fn hold(&self) {
        *self.held.0.lock().unwrap() = true;
    }

    /// Lets waiting and later connection attempts go on.
    pub fn release(&self) {
        *self.held.0.lock().unwrap() = false;
        self.held.1.notify_all();
    }

    #[must_use]
    pub fn connect(&self, mode: Mode, answer: bool) -> Connect {
        self.connect_to(mode, answer, Arc::new(Fake), &["a"])
    }

    /// Like [`Scripted::connect`], with `client` and the hot folders `names` in the status.
    #[must_use]
    pub fn connect_to(
        &self,
        mode: Mode,
        answer: bool,
        client: Arc<dyn AutomationClient>,
        names: &[&str],
    ) -> Connect {
        let folders: Vec<HotfolderInfo> = names
            .iter()
            .map(|n| folder(n, true, FolderState::Watching))
            .collect();
        let calls = Arc::clone(&self.calls);
        let notes = Arc::clone(&self.notes);
        let halted = Arc::clone(&self.halted);
        let held = Arc::clone(&self.held);
        Arc::new(move || {
            calls.fetch_add(1, Ordering::SeqCst);
            let (lock, wake) = &*held;
            drop(wake.wait_while(lock.lock().unwrap(), |held| *held).unwrap());
            if !answer {
                return Err("no hotfolder service answers".to_owned());
            }
            let (sender, notifications) = mpsc::channel();
            *notes.lock().unwrap() = Some(sender);
            let halted = Arc::clone(&halted);
            Ok(Connected {
                client: Arc::clone(&client),
                mode,
                version: "1.2.3".to_owned(),
                status: status(&folders),
                notifications,
                halt: (mode == Mode::InApp)
                    .then(|| Box::new(move || halted.store(true, Ordering::SeqCst)) as Halt),
            })
        })
    }

    #[must_use]
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    pub fn send(&self, note: Notification) {
        self.notes
            .lock()
            .unwrap()
            .as_ref()
            .expect("a connection")
            .send(note)
            .unwrap();
    }

    /// Ends the notifications, as a stopped service does.
    pub fn end(&self) {
        self.notes.lock().unwrap().take();
    }
}

impl Default for Scripted {
    fn default() -> Self {
        Self::new()
    }
}

impl Scripted {
    /// The runtime in the app was halted.
    #[must_use]
    pub fn was_halted(&self) -> bool {
        self.halted.load(Ordering::SeqCst)
    }
}

/// A journal line of a job in a test: `at` as the journals write it, inputs by name.
pub fn line(seq: u64, at: &str, job: &str, state: JobState, inputs: &[&str]) -> Entry {
    Entry {
        seq,
        at: at.to_owned(),
        job: job.to_owned(),
        state,
        attempt: u32::from(state != JobState::Waiting),
        inputs: inputs
            .iter()
            .map(|name| InputRecord {
                name: (*name).to_owned(),
                size: 10,
                mtime_ns: 0,
                sha256: String::new(),
            })
            .collect(),
        now: 0,
        params: BTreeMap::new(),
        template: "template.flat-nup".to_owned(),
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
        retry_of: None,
        error_files: Vec::new(),
        retried: None,
    }
}

/// A row of `list_jobs`.
pub fn row(hotfolder: &str, entry: Entry) -> JobSummary {
    JobSummary {
        hotfolder: hotfolder.to_owned(),
        entry,
    }
}

/// A service in memory: `list_jobs` answers from its rows as the runtime does (the newest
/// first, filters, `before_seq`, `limit`), the actions are written down in `calls`.
#[derive(Default)]
pub struct Board {
    /// The last line of every job.
    pub rows: Mutex<Vec<JobSummary>>,
    /// The configuration text; `get_config` fails while it is empty.
    pub toml: Mutex<String>,
    /// The findings `validate_config` gives.
    pub findings: Mutex<Vec<Finding>>,
    /// The hot folders of `status`.
    pub folders: Mutex<Vec<HotfolderInfo>>,
    /// The calls, such as `pause a` or `list_jobs`.
    pub calls: Mutex<Vec<String>>,
    /// The error every action gives, if set.
    pub refuse: Mutex<Option<ControlError>>,
    /// While set, `list_jobs` and `get_job` wait (see [`Board::hold`]).
    pub held: (Mutex<bool>, Condvar),
    /// The number of saves: the hash of the file is `hash` before the first, `hash-N` after.
    pub saves: Mutex<u32>,
    /// The answer of `test_file`; refused while unset.
    pub tested: Mutex<Option<FileTest>>,
}

impl Board {
    fn note(&self, call: String) {
        self.calls.lock().unwrap().push(call);
    }

    fn act(&self, call: String) -> Result<(), ControlError> {
        self.note(call);
        self.refuse.lock().unwrap().clone().map_or(Ok(()), Err)
    }

    /// The hash of the configuration file now.
    #[must_use]
    pub fn hash(&self) -> String {
        match *self.saves.lock().unwrap() {
            0 => "hash".to_owned(),
            n => format!("hash-{n}"),
        }
    }

    /// Another client saves `toml`.
    pub fn saved_elsewhere(&self, toml: &str) {
        toml.clone_into(&mut self.toml.lock().unwrap());
        *self.saves.lock().unwrap() += 1;
    }

    /// The calls so far.
    #[must_use]
    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    /// Makes `list_jobs` and `get_job` wait until [`Board::release`]: its answer is read before what comes
    /// meanwhile.
    pub fn hold(&self) {
        *self.held.0.lock().unwrap() = true;
    }

    /// Lets `list_jobs` and `get_job` answer.
    pub fn release(&self) {
        *self.held.0.lock().unwrap() = false;
        self.held.1.notify_all();
    }
}

impl AutomationClient for Board {
    fn status(&self) -> Result<Status, ControlError> {
        Ok(status(&self.folders.lock().unwrap()))
    }
    fn list_jobs(&self, query: &JobQuery) -> Result<JobList, ControlError> {
        self.note(format!(
            "list_jobs {} {:?} {}",
            query.hotfolder.as_deref().unwrap_or("*"),
            query.before_seq,
            query.limit
        ));
        let snapshot: Vec<JobSummary> = self.rows.lock().unwrap().clone();
        let (lock, wake) = &self.held;
        drop(wake.wait_while(lock.lock().unwrap(), |held| *held).unwrap());
        let mut rows: Vec<JobSummary> = snapshot
            .iter()
            .filter(|r| query.hotfolder.as_ref().is_none_or(|h| *h == r.hotfolder))
            .filter(|r| query.states.is_empty() || query.states.contains(&r.entry.state))
            .filter(|r| query.since.as_ref().is_none_or(|s| r.entry.at >= *s))
            .filter(|r| query.before_seq.is_none_or(|b| r.entry.seq < b))
            .cloned()
            .collect();
        rows.sort_by(|a, b| {
            b.entry
                .at
                .cmp(&a.entry.at)
                .then_with(|| b.entry.seq.cmp(&a.entry.seq))
        });
        let more = rows.len() > query.limit;
        rows.truncate(query.limit);
        Ok(JobList { jobs: rows, more })
    }
    fn get_job(&self, hotfolder: &str, job: &str) -> Result<JobDetail, ControlError> {
        self.note(format!("get_job {hotfolder} {job}"));
        let (lock, wake) = &self.held;
        drop(wake.wait_while(lock.lock().unwrap(), |held| *held).unwrap());
        let rows = self.rows.lock().unwrap();
        let row = rows
            .iter()
            .find(|r| r.hotfolder == hotfolder && r.entry.job == job)
            .ok_or_else(|| ControlError::new(ErrorCode::NoSuchJob, job))?;
        Ok(JobDetail {
            hotfolder: hotfolder.to_owned(),
            job: job.to_owned(),
            entries: vec![row.entry.clone()],
            log: Some(format!("log of {job}")),
        })
    }
    fn pause(&self, name: &str) -> Result<(), ControlError> {
        self.act(format!("pause {name}"))
    }
    fn resume(&self, name: &str) -> Result<(), ControlError> {
        self.act(format!("resume {name}"))
    }
    fn cancel(&self, hotfolder: &str, job: &str) -> Result<(), ControlError> {
        self.act(format!("cancel {hotfolder} {job}"))
    }
    fn retry(&self, hotfolder: &str, job: &str) -> Result<String, ControlError> {
        self.act(format!("retry {hotfolder} {job}"))
            .map(|()| "new-job".to_owned())
    }
    fn retry_actions(&self, hotfolder: &str, job: &str) -> Result<(), ControlError> {
        self.act(format!("retry_actions {hotfolder} {job}"))
    }
    fn get_config(&self) -> Result<ConfigText, ControlError> {
        self.note("get_config".to_owned());
        if self.toml.lock().unwrap().is_empty() {
            return Err(refused());
        }
        Ok(ConfigText {
            toml: self.toml.lock().unwrap().clone(),
            hash: self.hash(),
            base_dir: None,
        })
    }
    fn validate_config(&self, _: &str) -> Result<Vec<Finding>, ControlError> {
        self.note("validate_config".to_owned());
        Ok(self.findings.lock().unwrap().clone())
    }
    fn save_config(&self, toml: &str, base_hash: &str) -> Result<Saved, ControlError> {
        self.note(format!("save_config {base_hash}"));
        if base_hash != self.hash() {
            return Err(ControlError::new(ErrorCode::Conflict, "changed"));
        }
        let findings = self.findings.lock().unwrap().clone();
        if findings
            .iter()
            .any(|f| f.severity == spork_automation::Severity::Error)
        {
            return Err(ControlError {
                code: ErrorCode::InvalidConfig,
                message: "the configuration has errors".to_owned(),
                findings,
            });
        }
        self.saved_elsewhere(toml);
        Ok(Saved {
            hash: self.hash(),
            findings,
        })
    }
    fn test_file(&self, hotfolder: &str, path: &Path) -> Result<FileTest, ControlError> {
        self.note(format!("test_file {hotfolder} {}", path.display()));
        self.tested.lock().unwrap().clone().ok_or_else(refused)
    }
    fn subscribe(&self) -> Receiver<Notification> {
        mpsc::channel().1
    }
}
