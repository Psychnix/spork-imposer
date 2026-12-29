// SPDX-License-Identifier: GPL-3.0-or-later

//! A client and connectors for the tests of the link and of the shell.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};

use spork_automation::Finding;
use spork_automation::control::{
    AutomationClient, ConfigText, ControlError, ErrorCode, FileTest, HotfolderInfo, JobDetail,
    JobList, JobQuery, Notification, Saved, Status,
};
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
                client: Arc::new(Fake),
                mode,
                version: "1.2.3".to_owned(),
                status: status(&[folder("a", true, FolderState::Watching)]),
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
