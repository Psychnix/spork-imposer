// SPDX-License-Identifier: GPL-3.0-or-later

//! An open job: live state, history, transactions, view state and its file.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use spork_library::{Library, SaveError, embed_snapshots};
use spork_model::{Issue, Job, LibrarySnapshots, LoadError, load_job, to_file_string, validate};

use crate::changes::Changes;
use crate::command::{Command, CommandError, Label};
use crate::history::{History, HistoryLimits};
use crate::lock::{JobLock, LockError, LockInfo};
use crate::view::ViewState;

/// Number of an open document in a session.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct DocId(pub u64);

/// Why a session operation failed.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    /// No open document with this number.
    #[error("no open document {0:?}")]
    NoSuchDocument(DocId),
    /// A command failed; the job is unchanged.
    #[error(transparent)]
    Command(#[from] CommandError),
    /// A transaction is open.
    #[error("a transaction is open")]
    TxOpen,
    /// No transaction is open.
    #[error("no transaction is open")]
    NoTx,
    /// There is no current newest step to replace.
    #[error("there is no newest step to change")]
    NoLastStep,
    /// The document is read-only.
    #[error("the document is open read-only")]
    ReadOnly,
    /// The document has no file yet.
    #[error("the document has not been saved yet")]
    NoPath,
    /// The file changed on disk since it was loaded or saved.
    #[error("{} was changed by another program", path.display())]
    ChangedOnDisk {
        /// The file.
        path: PathBuf,
    },
    /// The document has unsaved changes.
    #[error("the document has unsaved changes")]
    Unsaved,
    /// A package or its content breaks a rule of the format (spec `session-rpc` 10b).
    #[error("the package is not valid: {0}")]
    PackInvalid(String),
    /// Files a package needs are not there.
    #[error("files are missing: {}", .0.join(", "))]
    SourceMissing(Vec<String>),
    /// Loading failed.
    #[error(transparent)]
    Load(#[from] LoadError),
    /// The lock could not be taken.
    #[error(transparent)]
    Lock(#[from] LockError),
    /// The document is not at the revision the request expects.
    #[error("the document is at revision {actual}, not {expected}")]
    Stale {
        /// Revision the request expects.
        expected: u64,
        /// Current revision.
        actual: u64,
    },
    /// The layout has no sheet with this index.
    #[error("layout {layout} has no sheet {index}")]
    NoSuchSheet {
        /// Layout.
        layout: spork_model::LayoutId,
        /// Sheet index.
        index: u32,
    },
    /// The source has no analysis in the cache of the session.
    #[error("source {0} has not been analysed")]
    NoAnalysis(spork_model::SourceId),
    /// Pages cannot be assigned or slots swapped here (spec `canvas` 9).
    #[error("{}", .0.reason())]
    AssignImpossible(crate::assign::Impossible),
    /// The pages of the layout have a single size, or the layout takes no pages.
    #[error("layout {0} has nothing to split by size")]
    NothingToSplit(spork_model::LayoutId),
    /// A password was to go to the key store, but the program has none.
    #[error("there is no key store for passwords")]
    NoSecretStore,
    /// The key store refused a password.
    #[error("the key store failed: {0}")]
    SecretStore(String),
    /// An export of the document is running (spec 8.2).
    #[error("an export of the document is running")]
    Busy,
    /// No task with this id runs.
    #[error("no task {0} runs")]
    NoSuchTask(u64),
    /// The session has no worker processes.
    #[error("the session has no worker processes")]
    NoWorkers,
    /// The job has no data source, or it was not opened.
    #[error("the job has no open data source")]
    NoData,
    /// A template could not be applied.
    #[error("the template cannot be applied: {0}")]
    Template(String),
    /// The library has no such asset or template.
    #[error("the library has no {0}")]
    NoSuchAsset(String),
    /// Saving into or deleting from the library failed.
    #[error(transparent)]
    Library(#[from] SaveError),
    /// The registration test sheet or its calibration is impossible.
    #[error(transparent)]
    Registration(#[from] crate::registration::RegistrationError),
    /// Reading or writing failed.
    #[error("{}: {source}", path.display())]
    Io {
        /// The file.
        path: PathBuf,
        /// Cause.
        source: io::Error,
    },
}

impl SessionError {
    /// Stable code for transports and Fluent texts (`session-error-<code>`).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            SessionError::NoSuchDocument(_) => "no-such-document",
            SessionError::Command(_) => "command-failed",
            SessionError::TxOpen => "tx-open",
            SessionError::NoTx => "no-tx",
            SessionError::NoLastStep => "no-last-step",
            SessionError::ReadOnly => "read-only",
            SessionError::NoPath => "no-path",
            SessionError::ChangedOnDisk { .. } => "changed-on-disk",
            SessionError::Unsaved => "unsaved",
            SessionError::Stale { .. } => "stale",
            SessionError::NoSuchSheet { .. } => "no-such-sheet",
            SessionError::NoAnalysis(_) => "no-analysis",
            SessionError::AssignImpossible(_) => "assign-impossible",
            SessionError::NothingToSplit(_) => "nothing-to-split",
            SessionError::NoSecretStore => "no-secret-store",
            SessionError::SecretStore(_) => "secret-store",
            SessionError::Load(_) => "load-failed",
            SessionError::PackInvalid(_) => "pack-invalid",
            SessionError::SourceMissing(_) => "source-missing",
            SessionError::Busy => "busy",
            SessionError::NoSuchTask(_) => "no-such-task",
            SessionError::NoWorkers => "no-workers",
            SessionError::NoData => "no-data",
            SessionError::Registration(e) => e.code(),
            SessionError::Template(_) => "template-failed",
            SessionError::NoSuchAsset(_) | SessionError::Library(SaveError::NotInLayer { .. }) => {
                "no-such-asset"
            }
            SessionError::Library(SaveError::ReadOnly(_) | SaveError::NoSuchLayer(_)) => {
                "read-only"
            }
            SessionError::Library(SaveError::ChangedOnDisk { .. }) => "changed-on-disk",
            SessionError::Library(SaveError::NameTaken { .. }) => "name-taken",
            SessionError::Library(SaveError::Io { .. }) => "io",
            SessionError::Lock(LockError::Locked(_)) => "locked",
            SessionError::Lock(LockError::Io { .. }) | SessionError::Io { .. } => "io",
        }
    }
}

/// How to open a job file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OpenMode {
    /// Take the lock; fail if someone holds it.
    #[default]
    Exclusive,
    /// Remove a stale lock and take it (after the user confirmed).
    TakeOver,
    /// Open without lock; changes and saving are refused until `save_as`.
    ReadOnly,
}

#[derive(Debug)]
struct FileState {
    path: PathBuf,
    disk_hash: Option<[u8; 32]>,
    lock: Option<JobLock>,
}

#[derive(Debug)]
struct Tx {
    label: Option<Label>,
    before: Arc<Job>,
    commands: Vec<Command>,
}

/// Result of opening a file.
#[derive(Debug)]
pub struct Opened {
    /// The document.
    pub document: Document,
    /// Format version in the file, if it was migrated.
    pub migrated_from: Option<u32>,
    /// Findings of the structural check.
    pub issues: Vec<Issue>,
}

/// Result of saving.
#[derive(Debug)]
pub struct Saved {
    /// Findings while embedding the presets.
    pub issues: Vec<Issue>,
    /// Set when the open job took over presets embedded by this save.
    pub changes: Option<Changes>,
}

/// An open job.
#[derive(Debug)]
pub struct Document {
    id: DocId,
    live: Arc<Job>,
    history: History,
    tx: Option<Tx>,
    revision: u64,
    view: ViewState,
    file: Option<FileState>,
    saved: Option<Arc<Job>>,
    /// Preset versions read from or written to the file. Saving takes a preset from here
    /// before it asks the library, so a changed library never slips into the file unasked.
    pinned: LibrarySnapshots,
}

fn hash_bytes(bytes: &[u8]) -> [u8; 32] {
    *blake3::hash(bytes).as_bytes()
}

fn io_error(path: &Path) -> impl Fn(io::Error) -> SessionError + '_ {
    move |source| SessionError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Writes a file atomically: temporary file in the same folder, then rename.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), SessionError> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = dir.join(format!(".{name}.tmp"));
    fs::write(&tmp, bytes).map_err(io_error(&tmp))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        io_error(path)(e)
    })
}

impl Document {
    /// A new, unsaved document.
    #[must_use]
    pub fn new(id: DocId, job: Job, limits: HistoryLimits) -> Self {
        let live = Arc::new(job);
        let mut view = ViewState::default();
        view.prune(&live);
        Self {
            id,
            history: History::new(live.clone(), limits),
            live,
            tx: None,
            revision: 1,
            view,
            file: None,
            saved: None,
            pinned: LibrarySnapshots::default(),
        }
    }

    /// Opens a job file.
    ///
    /// # Errors
    /// When the file cannot be read or parsed, or the lock is held.
    pub fn open(
        id: DocId,
        path: &Path,
        mode: OpenMode,
        lock: &LockInfo,
        limits: HistoryLimits,
    ) -> Result<Opened, SessionError> {
        let bytes = fs::read(path).map_err(io_error(path))?;
        let text = String::from_utf8_lossy(&bytes);
        let loaded = load_job(&text)?;
        let lock = match mode {
            OpenMode::Exclusive => Some(JobLock::acquire(path, lock)?),
            OpenMode::TakeOver => Some(JobLock::take_over(path, lock)?),
            OpenMode::ReadOnly => None,
        };
        let issues = validate(&loaded.doc);
        let pinned = loaded.doc.overrides.clone();
        let mut document = Self::new(id, loaded.doc, limits);
        document.pinned = pinned;
        let migrated = loaded.from != spork_model::SCHEMA_VERSION;
        document.saved = (!migrated).then(|| document.live.clone());
        document.file = Some(FileState {
            path: path.to_path_buf(),
            disk_hash: Some(hash_bytes(&bytes)),
            lock,
        });
        Ok(Opened {
            document,
            migrated_from: migrated.then_some(loaded.from),
            issues,
        })
    }

    /// A document with the content of a recovery file (`files.md` 3.4): unsaved, with an empty
    /// history. `lock` is the lock of `path`, the file the content belongs to; without one the
    /// document has no file.
    pub(crate) fn recovered(
        id: DocId,
        job: Job,
        file: Option<(PathBuf, JobLock)>,
        disk_hash: Option<[u8; 32]>,
        limits: HistoryLimits,
    ) -> Self {
        let pinned = job.overrides.clone();
        let mut document = Self::new(id, job, limits);
        document.pinned = pinned;
        document.file = file.map(|(path, lock)| FileState {
            // The state the content was based on, else the file as it is now.
            disk_hash: disk_hash.or_else(|| fs::read(&path).ok().map(|bytes| hash_bytes(&bytes))),
            path,
            lock: Some(lock),
        });
        document
    }

    /// BLAKE3 of the file as this document last read or wrote it.
    pub(crate) fn disk_hash(&self) -> Option<[u8; 32]> {
        self.file.as_ref().and_then(|file| file.disk_hash)
    }

    /// Number in the session.
    #[must_use]
    pub fn id(&self) -> DocId {
        self.id
    }

    /// The job as it is now, including an open transaction.
    #[must_use]
    pub fn job(&self) -> &Arc<Job> {
        &self.live
    }

    /// Increases with every change, also by undo; answers about older revisions are stale.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The history.
    #[must_use]
    pub fn history(&self) -> &History {
        &self.history
    }

    /// The view state.
    #[must_use]
    pub fn view(&self) -> &ViewState {
        &self.view
    }

    /// Replaces the view state; items that do not exist are dropped.
    pub fn set_view(&mut self, mut view: ViewState) {
        view.prune(&self.live);
        self.view = view;
    }

    /// The file, if saved or opened from one.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        self.file.as_ref().map(|f| f.path.as_path())
    }

    /// Whether saving is refused.
    #[must_use]
    pub fn read_only(&self) -> bool {
        self.file.as_ref().is_some_and(|f| f.lock.is_none())
    }

    /// Whether the job differs from the saved file.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        !self
            .saved
            .as_ref()
            .is_some_and(|s| Arc::ptr_eq(s, &self.live))
    }

    /// Whether a transaction is open.
    #[must_use]
    pub fn in_tx(&self) -> bool {
        self.tx.is_some()
    }

    fn set_live(&mut self, job: Arc<Job>) -> Changes {
        let changes = Changes::between(&self.live, &job);
        self.live = job;
        self.revision += 1;
        self.view.prune(&self.live);
        changes
    }

    fn applied(&self, commands: &[Command]) -> Result<Arc<Job>, SessionError> {
        let mut job = (*self.live).clone();
        for command in commands {
            command.apply(&mut job)?;
        }
        Ok(Arc::new(job))
    }

    /// Fails when the document was opened read-only: it takes no changes until `save_as`.
    fn check_writable(&self) -> Result<(), SessionError> {
        if self.read_only() {
            return Err(SessionError::ReadOnly);
        }
        Ok(())
    }

    /// Applies a command: one undo step, or part of the open transaction.
    ///
    /// # Errors
    /// When the document is read-only or the command fails; nothing changes then.
    pub fn dispatch(&mut self, command: Command) -> Result<Changes, SessionError> {
        self.check_writable()?;
        let next = self.applied(std::slice::from_ref(&command))?;
        if let Some(tx) = &mut self.tx {
            tx.commands.push(command);
        } else {
            self.history
                .push(command.label(), vec![command], next.clone());
        }
        Ok(self.set_live(next))
    }

    /// Starts a gesture: following commands show at once but become one undo step.
    ///
    /// # Errors
    /// When the document is read-only or a transaction is open.
    pub fn begin_tx(&mut self, label: Option<Label>) -> Result<(), SessionError> {
        self.check_writable()?;
        if self.tx.is_some() {
            return Err(SessionError::TxOpen);
        }
        self.tx = Some(Tx {
            label,
            before: self.live.clone(),
            commands: Vec::new(),
        });
        Ok(())
    }

    /// Ends the gesture with one undo step (none if nothing changed).
    ///
    /// # Errors
    /// When no transaction is open.
    pub fn commit_tx(&mut self) -> Result<(), SessionError> {
        let tx = self.tx.take().ok_or(SessionError::NoTx)?;
        if !tx.commands.is_empty() && *tx.before != *self.live {
            let label = tx
                .label
                .or_else(|| tx.commands.last().map(Command::label))
                .unwrap_or_default();
            self.history.push(label, tx.commands, self.live.clone());
        } else {
            // No net change: back to the very state before, so a saved document stays clean.
            self.live = tx.before;
        }
        Ok(())
    }

    /// Cancels the gesture and restores the state before it.
    ///
    /// # Errors
    /// When no transaction is open.
    pub fn cancel_tx(&mut self) -> Result<Changes, SessionError> {
        let tx = self.tx.take().ok_or(SessionError::NoTx)?;
        Ok(self.set_live(tx.before))
    }

    /// Changes the values of the newest step: its commands are replaced and it stays one step.
    ///
    /// # Errors
    /// When the document is read-only, a transaction is open, the newest step is not the current
    /// one, or a command fails.
    pub fn replace_last(&mut self, commands: Vec<Command>) -> Result<Changes, SessionError> {
        self.replace_last_named(commands, None)
    }

    /// [`Self::replace_last`] with the name of the step; without one, the name of the last
    /// command (the step of a transaction keeps the name of its transaction).
    ///
    /// # Errors
    /// As [`Self::replace_last`].
    pub fn replace_last_named(
        &mut self,
        commands: Vec<Command>,
        label: Option<Label>,
    ) -> Result<Changes, SessionError> {
        self.check_writable()?;
        if self.tx.is_some() {
            return Err(SessionError::TxOpen);
        }
        let before = self
            .history
            .before_last()
            .ok_or(SessionError::NoLastStep)?
            .clone();
        let mut job = (*before).clone();
        for command in &commands {
            command.apply(&mut job)?;
        }
        let next = Arc::new(job);
        let label =
            label.unwrap_or_else(|| commands.last().map(Command::label).unwrap_or_default());
        self.history.replace_last(label, commands, next.clone());
        Ok(self.set_live(next))
    }

    fn after_move(&mut self, moved: bool) -> Option<Changes> {
        moved.then(|| {
            let current = self.history.current().clone();
            self.set_live(current)
        })
    }

    /// One step back; `None` at the start.
    ///
    /// # Errors
    /// When the document is read-only or a transaction is open.
    pub fn undo(&mut self) -> Result<Option<Changes>, SessionError> {
        self.check_writable()?;
        if self.tx.is_some() {
            return Err(SessionError::TxOpen);
        }
        let moved = self.history.undo();
        Ok(self.after_move(moved))
    }

    /// One step forward; `None` at the end.
    ///
    /// # Errors
    /// When the document is read-only or a transaction is open.
    pub fn redo(&mut self) -> Result<Option<Changes>, SessionError> {
        self.check_writable()?;
        if self.tx.is_some() {
            return Err(SessionError::TxOpen);
        }
        let moved = self.history.redo();
        Ok(self.after_move(moved))
    }

    /// Jumps to a position of the history.
    ///
    /// # Errors
    /// When the document is read-only or a transaction is open.
    pub fn goto(&mut self, position: usize) -> Result<Option<Changes>, SessionError> {
        self.check_writable()?;
        if self.tx.is_some() {
            return Err(SessionError::TxOpen);
        }
        let moved = self.history.goto(position);
        Ok(self.after_move(moved))
    }

    /// Whether the file was changed by another program since it was loaded or saved.
    ///
    /// # Errors
    /// When the file cannot be read (a deleted file counts as changed).
    pub fn changed_on_disk(&self) -> Result<bool, SessionError> {
        let Some(file) = &self.file else {
            return Ok(false);
        };
        match fs::read(&file.path) {
            Ok(bytes) => Ok(Some(hash_bytes(&bytes)) != file.disk_hash),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
            Err(e) => Err(io_error(&file.path)(e)),
        }
    }

    /// Saves to the document's file with the used presets embedded. A file changed by
    /// another program is only overwritten with `force`.
    ///
    /// # Errors
    /// When read-only, unsaved before, changed on disk, in a transaction, or writing fails.
    pub fn save(&mut self, library: &Library, force: bool) -> Result<Saved, SessionError> {
        if self.tx.is_some() {
            return Err(SessionError::TxOpen);
        }
        let path = self.file.as_ref().ok_or(SessionError::NoPath)?.path.clone();
        if self.read_only() {
            return Err(SessionError::ReadOnly);
        }
        if !force && self.changed_on_disk()? {
            return Err(SessionError::ChangedOnDisk { path });
        }
        let (saved, disk_hash) = self.write(&path, library)?;
        if let Some(file) = &mut self.file {
            file.disk_hash = Some(disk_hash);
        }
        Ok(saved)
    }

    /// Saves to a new file and takes its lock. The old file and its lock are kept until
    /// the new file is written.
    ///
    /// # Errors
    /// When the new file is locked, in a transaction, or writing fails.
    pub fn save_as(
        &mut self,
        path: &Path,
        library: &Library,
        lock: &LockInfo,
    ) -> Result<Saved, SessionError> {
        if self.tx.is_some() {
            return Err(SessionError::TxOpen);
        }
        let same = self
            .file
            .as_ref()
            .is_some_and(|f| f.path == path && f.lock.is_some());
        // Dropped, and so released, if writing fails.
        let new_lock = if same {
            None
        } else {
            Some(JobLock::acquire(path, lock)?)
        };
        let (saved, disk_hash) = self.write(path, library)?;
        match (new_lock, &mut self.file) {
            (None, Some(file)) => file.disk_hash = Some(disk_hash),
            (new_lock, _) => {
                self.file = Some(FileState {
                    path: path.to_path_buf(),
                    disk_hash: Some(disk_hash),
                    lock: new_lock,
                });
            }
        }
        Ok(saved)
    }

    /// Writes the job with its presets embedded; on success the open job keeps the
    /// embedded versions, without an undo step.
    fn write(&mut self, path: &Path, library: &Library) -> Result<(Saved, [u8; 32]), SessionError> {
        let (job, text, issues) = self.file_content(library);
        write_atomic(path, text.as_bytes())?;

        for r in job.overrides.refs() {
            if let Some(asset) = job.overrides.get(&r) {
                self.pinned.insert(asset);
            }
        }
        let changes = (job.overrides != self.live.overrides).then(|| {
            let job = Arc::new(job);
            self.history.set_current(job.clone());
            self.set_live(job)
        });
        self.saved = Some(self.live.clone());
        Ok((Saved { issues, changes }, hash_bytes(text.as_bytes())))
    }

    /// What a save writes: the job with the used presets embedded, the text of its file and
    /// the findings about the presets. The open job stays as it is.
    pub(crate) fn file_content(&self, library: &Library) -> (Job, String, Vec<Issue>) {
        let mut job = (*self.live).clone();
        for r in self.pinned.refs() {
            if !job.overrides.contains(&r)
                && let Some(asset) = self.pinned.get(&r)
            {
                job.overrides.insert(asset);
            }
        }
        let issues = embed_snapshots(&mut job, library);
        let text = to_file_string(&job);
        (job, text, issues)
    }
}
