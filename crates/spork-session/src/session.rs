// SPDX-License-Identifier: GPL-3.0-or-later

//! The session: open documents (tabs), each with its own history (plan 4.9).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;
use spork_data::DataSet;
use spork_engine::{Input, MonoMeasure, Records};
use spork_geom::{Length, Size};
use spork_library::{InputFile, instantiate};
use spork_model::data::DataSource;
use spork_model::job::{PageAdjust, PageKind, SourceKind};
use spork_model::output::OutputMedia;
use spork_model::suggest::{Suggestion, Suggestions};
use spork_model::{
    Asset, AssetRef, ImposedSheet, Issue, Layout, LayoutId, LogicalPage, PageId, SeededIdGen,
    SourceId,
};

use spork_geom::Side;
use spork_library::{Layer, Library, LibraryDirs, SaveError, TeamDir};
use spork_model::analysis::{SourceAnalysis, sha256_of};
use spork_model::job::{JobMeta, SecretRef, SourceDoc, SourceStatus};
use spork_model::library::{JobTemplate, TemplateParameter};
use spork_model::load_job;
use spork_model::{
    AssetId, AssetKind, EntityPath, IdGen, Job, PropertyPath, RenderContext, validate,
};
use uuid::Uuid;

use crate::analysis::AnalysisCache;
use crate::assign::{self, Plan};
use crate::changes::Changes;
use crate::command::{Command, CommandError, Label};
use crate::document::{DocId, Document, OpenMode, SessionError};
use crate::engine::EngineState;
use crate::engine::{prepare, with_overrides};
use crate::history::HistoryLimits;
use crate::links::{self, SourceCandidate};
use crate::lock::{JobLock, LockError, LockInfo};
use crate::pack;
use crate::recovery::{self, RecoveryMeta};
use crate::rpc::{
    AssetInfo, DocumentInfo, Event, LibraryLayer, LibraryProblem, MissingFiles, Request, Response,
    RpcError, Slice, SliceData, SourceCheck, TeamLibraryStatus, TemplateInfo, UserLibraryStatus,
};
use crate::secrets::{Remember, Secret, SecretStore, keyring_ref};
use crate::settings::{SETTINGS_FILE, Settings, SettingsStore};
use crate::tasks::{
    Cancel, ExportJob, ExportKind, Exported, TaskId, TaskInfo, TaskOutcome, TaskSpec, Throttle,
    Workers, task_error,
};
use crate::template_job::keep_content;
use crate::view::{self, SelectScope, SelectionItem, Similar, ViewChange, ViewState};

/// Every kind of asset, for `library_changed` after a reload.
const ASSET_KINDS: [AssetKind; 7] = [
    AssetKind::Press,
    AssetKind::Paper,
    AssetKind::SheetFormat,
    AssetKind::FoldScheme,
    AssetKind::MarkDef,
    AssetKind::MarkSet,
    AssetKind::OutputProfile,
];

/// Ids for interactive work: UUID v7 (time-ordered, random). Templates and the command line
/// use [`spork_model::SeededIdGen`] instead, so their output is reproducible.
#[derive(Clone, Copy, Debug, Default)]
pub struct InteractiveIdGen;

impl IdGen for InteractiveIdGen {
    fn next_uuid(&mut self) -> Uuid {
        Uuid::now_v7()
    }
}

/// Who works in this session; written into lock files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    /// User name.
    pub user: String,
    /// Computer name.
    pub host: String,
}

/// Where the render context of a newly opened document comes from (spec `session-rpc` 6.3).
pub type ContextSource = Box<dyn Fn() -> RenderContext + Send>;

/// All open documents of the program.
pub struct Session {
    library: Arc<Library>,
    /// The user's library folder, once the session loads the library itself
    /// ([`Session::with_library_dirs`]).
    library_user: Option<Option<PathBuf>>,
    identity: Identity,
    limits: HistoryLimits,
    ids: Box<dyn IdGen + Send>,
    docs: BTreeMap<DocId, Document>,
    engines: BTreeMap<DocId, EngineState>,
    analyses: AnalysisCache,
    /// Folder of the preview files; removed with the session.
    previews: Option<tempfile::TempDir>,
    /// Previews made so far.
    preview_count: u64,
    context: ContextSource,
    next_doc: u64,
    events: Vec<Event>,
    settings: SettingsStore,
    workers: Option<Arc<dyn Workers>>,
    tasks: BTreeMap<TaskId, Running>,
    next_task: u64,
    task_updates: (Sender<TaskUpdate>, Receiver<TaskUpdate>),
    task_waker: Option<TaskWaker>,
    /// The records read per document, with the data source they were read for. They count
    /// only while the job names that same source: undo, redo or any other change of `/data`
    /// leaves them behind (`no-data` until `open_data` reads the source again).
    records: BTreeMap<DocId, (DataSource, Arc<DataSet>)>,
    /// Passwords of protected sources that were entered for the session (plan 4.9), by
    /// document, source and the hash of the file they open. The hash keeps the text of a
    /// replaced file where undo finds it again. They are never part of a job, an event, a
    /// log or a diagnostic package.
    secrets: BTreeMap<(DocId, SourceId, String), Secret>,
    secret_store: Option<Arc<dyn SecretStore>>,
    /// Folder of the recovery files.
    recovery_dir: Option<PathBuf>,
    /// The recovery entry each document wrote or was opened from: what a save or close of
    /// that document removes.
    recovery_entries: BTreeMap<DocId, String>,
}

/// Called from a task's thread when it has news for the session thread.
pub type TaskWaker = Arc<dyn Fn() + Send + Sync>;

/// A task that runs.
struct Running {
    spec: TaskSpec,
    cancel: Cancel,
    done: u64,
    total: u64,
    step: String,
}

/// News from a task's thread.
enum TaskUpdate {
    Progress {
        task: TaskId,
        done: u64,
        total: u64,
        step: &'static str,
    },
    Finished {
        task: TaskId,
        result: Result<TaskResult, RpcError>,
    },
}

/// What a task's thread produced; applied on the session thread.
enum TaskResult {
    /// A package was written.
    Packed(PathBuf),
    Analysed(Vec<(PathBuf, SourceAnalysis)>),
    Suggested(Box<Suggestions>),
    Exported(Exported),
    /// The files of a sheet preview, with the size of the page they show, in points.
    Previewed(Exported, (f64, f64)),
    /// The table read, with the data source it was read for.
    Data(DataSource, Arc<DataSet>),
}

/// Reports progress: steps done, steps in all (0: not known), Fluent id of the step.
type Progress<'a> = &'a mut dyn FnMut(u64, u64, &'static str);

/// The work of a task, run on its own thread.
type Work = Box<dyn FnOnce(Progress<'_>, &Cancel) -> Result<TaskResult, RpcError> + Send>;

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("identity", &self.identity)
            .field("docs", &self.docs.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl Session {
    /// A session without documents.
    #[must_use]
    pub fn new(library: Arc<Library>, identity: Identity) -> Self {
        let (user, host) = (identity.user.clone(), identity.host.clone());
        Self {
            library,
            library_user: None,
            identity,
            limits: HistoryLimits::default(),
            ids: Box::new(InteractiveIdGen),
            docs: BTreeMap::new(),
            engines: BTreeMap::new(),
            analyses: AnalysisCache::in_memory(),
            previews: None,
            preview_count: 0,
            context: Box::new(move || RenderContext {
                now: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX)),
                utc_offset_minutes: 0,
                user: user.clone(),
                host: host.clone(),
            }),
            next_doc: 1,
            events: Vec::new(),
            settings: SettingsStore::default(),
            workers: None,
            tasks: BTreeMap::new(),
            next_task: 1,
            task_updates: mpsc::channel(),
            task_waker: None,
            records: BTreeMap::new(),
            secrets: BTreeMap::new(),
            secret_store: None,
            recovery_dir: None,
            recovery_entries: BTreeMap::new(),
        }
    }

    /// Uses another source for the render context of new documents, e.g. a fixed one in tests
    /// and recordings, or one with the local time zone.
    #[must_use]
    pub fn with_context(mut self, context: impl Fn() -> RenderContext + Send + 'static) -> Self {
        self.context = Box::new(context);
        self
    }

    /// Uses an analysis cache, e.g. one on disk.
    #[must_use]
    pub fn with_analysis_cache(mut self, analyses: AnalysisCache) -> Self {
        self.analyses = analyses;
        self
    }

    /// Keeps the recovery files in `dir` (spec 10a).
    #[must_use]
    pub fn with_recovery_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.recovery_dir = Some(dir.into());
        self
    }

    /// Loads the library itself from the built-in assets, the team folders of the settings and
    /// the folder `user` (spec 9). Reads the folders now and again when the team folders of the
    /// settings change or on `reload_library`. Call it after [`Session::with_config_dir`].
    #[must_use]
    pub fn with_library_dirs(mut self, user: Option<PathBuf>) -> Self {
        self.library_user = Some(user);
        if let Some(library) = self.load_library() {
            self.library = Arc::new(library);
        }
        self
    }

    fn load_library(&self) -> Option<Library> {
        let user = self.library_user.clone()?;
        let team = self
            .settings
            .get()
            .team_libraries
            .iter()
            .map(|dir| TeamDir {
                path: PathBuf::from(&dir.path),
                read_only: dir.read_only,
            })
            .collect();
        Some(Library::load(&LibraryDirs { team, user }))
    }

    /// Reads the folders again. Tells the clients only when the entries or the problems
    /// differ, so that a reload on focus computes nothing again.
    fn reload_library(&mut self) {
        let Some(library) = self.load_library() else {
            return;
        };
        let changed = library.content() != self.library.content()
            || library.problems() != self.library.problems();
        // Also without a change: the new library knows the files as they are on disk now.
        self.library = Arc::new(library);
        if changed {
            self.library_changed(ASSET_KINDS.to_vec(), true);
        }
    }

    fn library_status(&self) -> Response {
        let count = |layer| u64::try_from(self.library.count(layer)).unwrap_or(u64::MAX);
        let user = self
            .library_user
            .as_ref()
            .and_then(Option::as_ref)
            .map(|path| UserLibraryStatus {
                path: path.display().to_string(),
                assets: count(Layer::User),
            });
        let teams = self
            .settings
            .get()
            .team_libraries
            .iter()
            .enumerate()
            .map(|(i, dir)| TeamLibraryStatus {
                path: dir.path.clone(),
                read_only: dir.read_only,
                reachable: std::fs::read_dir(&dir.path).is_ok(),
                assets: count(Layer::Team(i)),
            })
            .collect();
        let problems = self
            .library
            .problems()
            .iter()
            .map(|p| LibraryProblem {
                layer: p.layer.into(),
                file: p.file.clone(),
                message: p.message.clone(),
            })
            .collect();
        Response::LibraryStatus {
            user,
            teams,
            problems,
        }
    }

    /// Removes the analysis cache files; analyses of the sources of open documents stay in
    /// memory.
    fn clear_caches(&mut self, analysis: bool) -> u64 {
        if !analysis {
            return 0;
        }
        let keep = self
            .docs
            .values()
            .flat_map(|d| d.job().sources.iter().map(|s| s.sha256.clone()))
            .collect();
        self.analyses.clear_except(&keep)
    }

    /// Removes the cache entries that were not read for `cache_max_age_days` (`files.md` A3).
    /// [`crate::SessionHandle`] does this at its start.
    pub fn prune_caches(&mut self) {
        let days = u64::from(self.settings.get().cache_max_age_days);
        if days > 0 {
            self.analyses
                .prune(Duration::from_secs(days * 24 * 60 * 60), SystemTime::now());
        }
    }

    fn recovery_dir(&self) -> Result<&Path, SessionError> {
        self.recovery_dir
            .as_deref()
            .ok_or_else(|| SessionError::Io {
                path: PathBuf::from("recovery"),
                source: std::io::Error::other("there is no recovery folder"),
            })
    }

    fn write_recovery(&mut self, doc: DocId, now: i64) -> Result<String, SessionError> {
        let dir = self.recovery_dir()?.to_owned();
        let document = self.document(doc)?;
        if document.in_tx() {
            return Err(SessionError::TxOpen);
        }
        let (_, text, _) = document.file_content(&self.library);
        let job = document.job();
        let entry = self.recovery_entry_for(doc, &dir, &job.id.0.hyphenated().to_string());
        let meta = RecoveryMeta {
            job_id: job.id,
            name: job.meta.name.clone(),
            // Absolute, so that a later process with another working folder finds the same file.
            path: document
                .path()
                .map(|p| std::path::absolute(p).unwrap_or_else(|_| p.to_owned()))
                .map(|p| p.display().to_string()),
            revision: document.revision(),
            written: now,
            pid: std::process::id(),
            host: self.identity.host.clone(),
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            disk_hash: document
                .disk_hash()
                .map(|hash| blake3::Hash::from(hash).to_hex().to_string()),
        };
        recovery::write(&dir, &entry, &text, &meta).map_err(|source| SessionError::Io {
            path: recovery::job_file(&dir, &entry),
            source,
        })?;
        self.recovery_entries.insert(doc, entry.clone());
        Ok(entry)
    }

    /// The entry a document writes to: the one it wrote or was opened from, else the job id,
    /// unless another open document uses that name or files of an earlier run lie there (not yet
    /// restored); then the job id with `-2`, `-3` … Two open copies of a job (saved under
    /// another name and the original opened again) so keep their own entries.
    fn recovery_entry_for(&self, doc: DocId, dir: &Path, job_id: &str) -> String {
        if let Some(entry) = self.recovery_entries.get(&doc) {
            return entry.clone();
        }
        let taken = |entry: &str| {
            self.recovery_entries.values().any(|other| other == entry)
                || recovery::exists(dir, entry)
        };
        std::iter::once(job_id.to_owned())
            .chain((2..=9999).map(|n| format!("{job_id}-{n}")))
            .find(|entry| !taken(entry))
            .unwrap_or_else(|| job_id.to_owned())
    }

    /// Removes the recovery entry of a document that was saved or closed, unless another open
    /// document wrote or uses the same one. A file that cannot be removed is offered again at
    /// the next start.
    fn drop_recovery(&mut self, doc: DocId) {
        let Some(entry) = self.recovery_entries.remove(&doc) else {
            return;
        };
        if let Some(dir) = &self.recovery_dir
            && !self.recovery_entries.values().any(|other| *other == entry)
        {
            let _ = recovery::remove(dir, &entry);
        }
    }

    fn open_recovery(&mut self, entry: &str) -> Result<Response, SessionError> {
        let dir = self.recovery_dir()?.to_owned();
        let meta = recovery::is_entry(entry)
            .then(|| recovery::read_meta(&dir, entry))
            .flatten();
        // Missing or unreadable content reads as empty, which does not load.
        let text = meta
            .as_ref()
            .and_then(|_| std::fs::read_to_string(recovery::job_file(&dir, entry)).ok())
            .unwrap_or_default();
        let loaded = load_job(&text)?;
        let meta = meta.unwrap_or_else(|| unreachable!("a job loaded from an entry"));
        let mut lock_holder = None;
        let mut file = None;
        if let Some(path) = meta.path.as_deref().map(PathBuf::from) {
            let info = self.lock_info();
            // The lock the writer of the entry left behind when it ended is no one's.
            let left_behind = |holder: &LockInfo| {
                holder.pid == meta.pid
                    && holder.pid != info.pid
                    && holder.host == info.host
                    && meta.host == info.host
            };
            let taken = match JobLock::acquire(&path, &info) {
                Err(LockError::Locked(Some(holder))) if left_behind(&holder) => {
                    JobLock::take_over(&path, &info)
                }
                other => other,
            };
            match taken {
                Ok(lock) => file = Some((path, lock)),
                Err(LockError::Locked(holder)) => {
                    lock_holder = Some(holder.unwrap_or(LockInfo {
                        user: String::new(),
                        host: String::new(),
                        pid: 0,
                        since: 0,
                    }));
                }
                // The folder of the file is gone or may not be written: no file.
                Err(LockError::Io { .. }) => {}
            }
        }
        let issues = validate(&loaded.doc);
        let migrated_from = (loaded.from != spork_model::SCHEMA_VERSION).then_some(loaded.from);
        let limits = self.limits;
        let disk_hash = meta
            .disk_hash
            .as_deref()
            .and_then(|hex| blake3::Hash::from_hex(hex).ok())
            .map(|hash| *hash.as_bytes());
        let doc = self.add(|id| Document::recovered(id, loaded.doc, file, disk_hash, limits));
        self.recovery_entries.insert(doc, entry.to_owned());
        // The entry belongs to this process now: another instance started later does not offer
        // it again (its writer runs). A failure leaves the old owner; the next write sets it.
        let claimed = RecoveryMeta {
            pid: std::process::id(),
            host: self.identity.host.clone(),
            ..meta
        };
        let _ = recovery::write_meta(&dir, entry, &claimed);
        let document = self.document(doc)?;
        Ok(Response::Opened {
            doc,
            revision: document.revision(),
            migrated_from,
            read_only: document.read_only(),
            issues,
            lock_holder,
            pack: None,
        })
    }

    /// Adds the analysis of a source file; documents using it are computed again.
    pub fn add_analysis(&mut self, analysis: SourceAnalysis) {
        let sha = analysis.sha256.clone();
        // A cache on disk that cannot be written still keeps the analysis in memory.
        let _ = self.analyses.put(analysis);
        for (doc, document) in &self.docs {
            if document.job().sources.iter().any(|s| s.sha256 == sha)
                && let Some(engine) = self.engines.get_mut(doc)
            {
                engine.outdated = true;
            }
        }
    }

    /// Reads and writes the program settings in `dir` (`settings.json`, spec 10). Without
    /// it the settings live in memory only.
    #[must_use]
    pub fn with_config_dir(mut self, dir: &Path) -> Self {
        self.settings = SettingsStore::load(dir);
        self
    }

    /// The program settings.
    #[must_use]
    pub fn settings(&self) -> &Settings {
        self.settings.get()
    }

    /// Uses these worker processes for tasks (spec 8.3). Without them, tasks that read or
    /// write PDFs fail with `no-workers`.
    #[must_use]
    pub fn with_workers(mut self, workers: Arc<dyn Workers>) -> Self {
        self.workers = Some(workers);
        self
    }

    /// Uses the key store of the operating system for passwords that are to be remembered
    /// there (`Remember::Keyring`). Without one, such a request is refused.
    #[must_use]
    pub fn with_secret_store(mut self, store: Arc<dyn SecretStore>) -> Self {
        self.secret_store = Some(store);
        self
    }

    /// Called from a task's thread when it has news; the session thread then calls
    /// [`Session::poll_tasks`]. [`crate::SessionHandle`] sets this.
    pub fn set_task_waker(&mut self, waker: TaskWaker) {
        self.task_waker = Some(waker);
    }

    /// Whether tasks run.
    #[must_use]
    pub fn has_tasks(&self) -> bool {
        !self.tasks.is_empty()
    }

    /// Applies what the tasks reported so far: progress becomes `task_progress`, a finished
    /// task's result becomes a step of the history and `task_finished`.
    pub fn poll_tasks(&mut self) {
        while let Ok(update) = self.task_updates.1.try_recv() {
            self.apply_update(update);
        }
    }

    /// Waits until every task has finished, at most `timeout`; for tests, recordings and
    /// tools without a session thread. Returns whether all finished.
    pub fn wait_for_tasks(&mut self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        self.poll_tasks();
        while !self.tasks.is_empty() {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.task_updates.1.recv_timeout(left) {
                Ok(update) => self.apply_update(update),
                Err(_) => return false,
            }
        }
        true
    }

    /// Uses another id generator, e.g. a seeded one in tests.
    #[must_use]
    pub fn with_id_gen(mut self, ids: impl IdGen + Send + 'static) -> Self {
        self.ids = Box::new(ids);
        self
    }

    /// Sets the history limits for documents opened from now on.
    #[must_use]
    pub fn with_limits(mut self, limits: HistoryLimits) -> Self {
        self.limits = limits;
        self
    }

    /// The library.
    #[must_use]
    pub fn library(&self) -> &Arc<Library> {
        &self.library
    }

    /// Replaces the library, e.g. after a change in the preset manager.
    pub fn set_library(&mut self, library: Arc<Library>) {
        self.library = library;
    }

    /// The next id for a new entity.
    pub fn next_id<T: From<Uuid>>(&mut self) -> T {
        T::from(self.ids.next_uuid())
    }

    /// An open document.
    ///
    /// # Errors
    /// When there is no such document.
    pub fn document(&self, doc: DocId) -> Result<&Document, SessionError> {
        self.docs.get(&doc).ok_or(SessionError::NoSuchDocument(doc))
    }

    fn document_mut(&mut self, doc: DocId) -> Result<&mut Document, SessionError> {
        self.docs
            .get_mut(&doc)
            .ok_or(SessionError::NoSuchDocument(doc))
    }

    /// Events since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    fn lock_info(&self) -> LockInfo {
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
        LockInfo {
            user: self.identity.user.clone(),
            host: self.identity.host.clone(),
            pid: std::process::id(),
            since,
        }
    }

    fn add(&mut self, document: impl FnOnce(DocId) -> Document) -> DocId {
        let id = DocId(self.next_doc);
        self.next_doc += 1;
        self.docs.insert(id, document(id));
        self.engines.insert(id, EngineState::new((self.context)()));
        self.events.push(Event::DocumentOpened { doc: id });
        id
    }

    fn changed(&mut self, doc: DocId, changes: Option<Changes>) -> Result<u64, SessionError> {
        // Back at the saved state (undo): the entry holds changes that were taken back.
        if !self.document(doc)?.is_dirty() {
            self.drop_recovery(doc);
        }
        let document = self.document(doc)?;
        let revision = document.revision();
        if let Some(changes) = changes {
            self.events.push(Event::JobChanged {
                doc,
                job_id: document.job().id,
                revision,
                changes,
            });
        }
        Ok(revision)
    }

    /// Computes the engine result of every document whose job changed and sends
    /// `imposed_changed`, then `view_changed` where the active sheet had to move. The session
    /// thread calls this when no request waits (spec `session-rpc` 6.1).
    pub fn settle(&mut self) {
        let docs: Vec<DocId> = self.docs.keys().copied().collect();
        for doc in docs {
            self.ensure(doc);
        }
    }

    /// Whether a document's engine result is older than its job.
    #[must_use]
    pub fn is_settled(&self) -> bool {
        self.docs.iter().all(|(id, d)| {
            self.engines
                .get(id)
                .is_some_and(|e| e.is_current(d.revision()))
        })
    }

    /// Computes the engine result of `doc` if it is stale.
    fn ensure(&mut self, doc: DocId) {
        let (Some(document), Some(engine)) = (self.docs.get_mut(&doc), self.engines.get_mut(&doc))
        else {
            return;
        };
        let revision = document.revision();
        let Some(layouts) = engine.compute(
            document.job(),
            revision,
            &self.library,
            &mut self.analyses,
            loaded(&self.records, doc, document.job()),
        ) else {
            return;
        };
        let Some(computed) = engine.computed.as_ref() else {
            return;
        };
        self.events.push(Event::ImposedChanged {
            doc,
            revision,
            layouts,
            sheets: u32::try_from(computed.plan.len()).unwrap_or(u32::MAX),
        });
        let mut view = document.view().clone();
        if let Some(layout) = view.active_layout {
            let count = computed.sheet_count(layout);
            view.active_sheet = view.active_sheet.min(count.saturating_sub(1));
        }
        if view != *document.view() {
            document.set_view(view.clone());
            self.events.push(Event::ViewChanged { doc, view });
        }
    }

    fn check_revision(&self, doc: DocId, expected: Option<u64>) -> Result<(), SessionError> {
        let revision = self.document(doc)?.revision();
        match expected {
            Some(expected) if expected != revision => Err(SessionError::Stale {
                expected,
                actual: revision,
            }),
            _ => Ok(()),
        }
    }

    /// Handles a request.
    ///
    /// # Errors
    /// When the request fails; nothing changes then.
    pub fn handle(&mut self, request: Request) -> Result<Response, RpcError> {
        self.handle_inner(request).map_err(|e| RpcError {
            code: e.code().to_owned(),
            message: e.to_string(),
            missing: match &e {
                SessionError::SourceMissing(files) => Some(Box::new(MissingFiles(files.clone()))),
                _ => None,
            },
            holder: match e {
                SessionError::Lock(LockError::Locked(holder)) => holder,
                _ => None,
            },
        })
    }

    #[allow(clippy::too_many_lines)]
    fn handle_inner(&mut self, request: Request) -> Result<Response, SessionError> {
        Ok(match request {
            Request::ListDocuments => Response::Documents {
                documents: self
                    .docs
                    .values()
                    .map(|d| DocumentInfo {
                        doc: d.id(),
                        job_id: d.job().id,
                        name: d.job().meta.name.clone(),
                        path: d.path().map(|p| p.display().to_string()),
                        dirty: d.is_dirty(),
                        read_only: d.read_only(),
                        revision: d.revision(),
                    })
                    .collect(),
            },
            Request::New { name } => {
                let mut job = Job::new(self.ids.next_uuid().into());
                job.meta.name = name;
                let limits = self.limits;
                let doc = self.add(|id| Document::new(id, job, limits));
                let document = self.document(doc)?;
                Response::Opened {
                    doc,
                    revision: document.revision(),
                    migrated_from: None,
                    read_only: false,
                    issues: Vec::new(),
                    lock_holder: None,
                    pack: None,
                }
            }
            Request::Open {
                path,
                read_only,
                take_over_lock,
                unpack_to,
            } => {
                let mode = match (read_only, take_over_lock) {
                    (true, _) => OpenMode::ReadOnly,
                    (false, true) => OpenMode::TakeOver,
                    (false, false) => OpenMode::Exclusive,
                };
                let mut file = absolute_if_pack(Path::new(&path));
                let mut pack = None;
                if pack::is_pack(&file) {
                    let unpacked = pack::open(&file, unpack_to.as_deref().map(Path::new))?;
                    file = unpacked.job;
                    pack = Some(unpacked.opened);
                }
                let id = DocId(self.next_doc);
                let opened = Document::open(id, &file, mode, &self.lock_info(), self.limits)?;
                let (migrated_from, issues) = (opened.migrated_from, opened.issues);
                let doc = self.add(|_| opened.document);
                let document = self.document(doc)?;
                Response::Opened {
                    doc,
                    revision: document.revision(),
                    migrated_from,
                    read_only: document.read_only(),
                    issues,
                    lock_holder: None,
                    pack,
                }
            }
            Request::WriteRecovery { doc, now } => Response::RecoveryWritten {
                entry: self.write_recovery(doc, now)?,
            },
            Request::ListRecovery => {
                let dir = self.recovery_dir()?;
                Response::Recovery {
                    items: recovery::list(dir).map_err(|source| SessionError::Io {
                        path: dir.to_owned(),
                        source,
                    })?,
                }
            }
            Request::OpenRecovery { entry } => self.open_recovery(&entry)?,
            Request::DiscardRecovery { entry } => {
                let dir = self.recovery_dir()?;
                recovery::remove(dir, &entry).map_err(|source| SessionError::Io {
                    path: dir.to_owned(),
                    source,
                })?;
                self.recovery_entries.retain(|_, e| *e != entry);
                Response::RecoveryDiscarded { entry }
            }
            Request::Save { doc, force } => {
                let library = self.library.clone();
                let document = self.document_mut(doc)?;
                let saved = document.save(&library, force)?;
                let path = document
                    .path()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                self.changed(doc, saved.changes)?;
                self.drop_recovery(doc);
                let issues = saved.issues;
                self.events.push(Event::DocumentSaved {
                    doc,
                    path: path.clone(),
                });
                Response::Saved { path, issues }
            }
            Request::SaveAs { doc, path } => {
                let library = self.library.clone();
                let lock = self.lock_info();
                let saved = self
                    .document_mut(doc)?
                    .save_as(Path::new(&path), &library, &lock)?;
                self.changed(doc, saved.changes)?;
                self.drop_recovery(doc);
                let issues = saved.issues;
                self.events.push(Event::DocumentSaved {
                    doc,
                    path: path.clone(),
                });
                Response::Saved { path, issues }
            }
            Request::Close { doc, discard } => {
                if self.document(doc)?.is_dirty() && !discard {
                    return Err(SessionError::Unsaved);
                }
                self.docs.remove(&doc);
                self.drop_recovery(doc);
                self.engines.remove(&doc);
                self.records.remove(&doc);
                self.secrets.retain(|(d, _, _), _| *d != doc);
                let tasks: Vec<TaskId> = self
                    .tasks
                    .iter()
                    .filter(|(_, r)| r.spec.doc() == Some(doc))
                    .map(|(t, _)| *t)
                    .collect();
                for task in tasks {
                    if let Some(running) = self.tasks.remove(&task) {
                        running.cancel.cancel();
                        self.events.push(Event::TaskFinished {
                            task,
                            outcome: TaskOutcome::Cancelled,
                        });
                    }
                }
                self.events.push(Event::DocumentClosed { doc });
                Response::Closed
            }
            Request::Dispatch {
                doc,
                command,
                if_revision,
            } => {
                self.check_revision(doc, if_revision)?;
                let changes = self.document_mut(doc)?.dispatch(command)?;
                Response::Done {
                    revision: self.changed(doc, Some(changes))?,
                }
            }
            Request::BeginTx {
                doc,
                label,
                if_revision,
            } => {
                self.check_revision(doc, if_revision)?;
                self.document_mut(doc)?.begin_tx(label)?;
                Response::Done {
                    revision: self.changed(doc, None)?,
                }
            }
            Request::CommitTx { doc } => {
                self.document_mut(doc)?.commit_tx()?;
                Response::Done {
                    revision: self.changed(doc, None)?,
                }
            }
            Request::CancelTx { doc } => {
                let changes = self.document_mut(doc)?.cancel_tx()?;
                Response::Done {
                    revision: self.changed(doc, Some(changes))?,
                }
            }
            Request::ReplaceLast {
                doc,
                commands,
                label,
                if_revision,
            } => {
                self.check_revision(doc, if_revision)?;
                let changes = self
                    .document_mut(doc)?
                    .replace_last_named(commands, label)?;
                Response::Done {
                    revision: self.changed(doc, Some(changes))?,
                }
            }
            Request::Undo { doc } => {
                let changes = self.document_mut(doc)?.undo()?;
                Response::Done {
                    revision: self.changed(doc, changes)?,
                }
            }
            Request::Redo { doc } => {
                let changes = self.document_mut(doc)?.redo()?;
                Response::Done {
                    revision: self.changed(doc, changes)?,
                }
            }
            Request::GotoHistory { doc, position } => {
                let changes = self.document_mut(doc)?.goto(position)?;
                Response::Done {
                    revision: self.changed(doc, changes)?,
                }
            }
            Request::AssignPages {
                doc,
                layout,
                sheet,
                pages,
                targets,
                if_revision,
            } => {
                self.check_revision(doc, if_revision)?;
                self.plan_and_apply(doc, layout, sheet, |job, layout, sheet| {
                    assign::assign_pages(job, layout, sheet, &pages, &targets)
                })?
            }
            Request::SwapSlots {
                doc,
                layout,
                sheet,
                a,
                b,
                if_revision,
            } => {
                self.check_revision(doc, if_revision)?;
                self.plan_and_apply(doc, layout, sheet, |job, layout, sheet| {
                    assign::swap_slots(job, layout, sheet, a, b)
                })?
            }
            Request::InstantiateTemplate {
                doc,
                template,
                params,
            } => {
                let revision = self.document(doc)?.revision();
                let job = self.instantiate_template(doc, &template, &params)?;
                Response::Job {
                    job: Box::new(job),
                    revision,
                }
            }
            Request::PreviewSuggestion { doc, suggestion } => Response::Sheet {
                sheet: Box::new(self.preview_suggestion(doc, &suggestion)?),
            },
            Request::SplitLayoutBySize {
                doc,
                layout,
                if_revision,
            } => {
                self.check_revision(doc, if_revision)?;
                self.split_layout_by_size(doc, layout)?
            }
            Request::CalibrateRegistration {
                doc,
                layout,
                readings,
            } => {
                let sheet = self.registration_sheet(doc, layout, ["Front", "Back"])?;
                let (offset, residual) = crate::calibrate_readings(&sheet, &readings)?;
                Response::Registration { offset, residual }
            }
            Request::LocatePages { doc, pages } => {
                let revision = self.document(doc)?.revision();
                self.ensure(doc);
                let computed = self
                    .engines
                    .get_mut(&doc)
                    .and_then(|e| e.computed.as_mut())
                    .ok_or(SessionError::NoSuchDocument(doc))?;
                Response::PageLocations {
                    revision,
                    pages: computed.locate(&pages),
                }
            }
            Request::GetHistory { doc } => {
                let history = self.document(doc)?.history();
                Response::History {
                    items: history.items(),
                    cursor: history.cursor(),
                    dropped: history.dropped(),
                }
            }
            Request::GetSlice { doc, slice } => {
                let revision = self.document(doc)?.revision();
                let data = if slice.is_imposed() {
                    self.ensure(doc);
                    self.imposed_slice(doc, &slice)?
                } else if let Slice::Records { start, count } = slice {
                    self.records_slice(doc, start, count)?
                } else if let Slice::OutputFiles { dir } = &slice {
                    self.ensure(doc);
                    self.output_files_slice(doc, dir.as_deref())?
                } else if let Slice::Analysis { source } = slice {
                    self.analysis_slice(doc, source)?
                } else if slice == Slice::History {
                    let history = self.document(doc)?.history();
                    SliceData::History {
                        items: history.items(),
                        cursor: history.cursor(),
                        dropped: history.dropped(),
                    }
                } else {
                    slice_data(self.document(doc)?.job(), &slice)?
                };
                Response::Slice { revision, data }
            }
            Request::Validate { doc } => {
                let document = self.document(doc)?;
                let (issues, _) = with_overrides(
                    &validate(document.job()),
                    &self.settings.get().severity_overrides,
                );
                Response::Issues {
                    revision: document.revision(),
                    issues,
                }
            }
            Request::GetView { doc } => Response::View {
                view: self.document(doc)?.view().clone(),
            },
            Request::UpdateView { doc, change } => {
                self.update_view(doc, change)?;
                Response::View {
                    view: self.document(doc)?.view().clone(),
                }
            }
            Request::CheckSources { doc } => self.check_sources(doc)?,
            Request::FindSources { doc, dir } => Response::SourceCandidates {
                items: self.find_sources(doc, Path::new(&dir))?,
            },
            Request::ListAssets { kind, query, layer } => Response::Assets {
                items: self.list_assets(kind, query.as_deref(), layer),
            },
            Request::GetAsset { reference } => {
                let found = self
                    .library
                    .resolve(&reference)
                    .ok_or_else(|| SessionError::NoSuchAsset(reference.id.to_string()))?;
                Response::Asset {
                    asset: Box::new(found.doc.clone()),
                    layer: found.layer.into(),
                }
            }
            Request::SaveAsset { asset, layer } => {
                let kind = asset.asset_ref().kind;
                let path = Arc::make_mut(&mut self.library).save(*asset, layer.into())?;
                self.library_changed(vec![kind], false);
                Response::AssetSaved {
                    path: path.display().to_string(),
                }
            }
            Request::DeleteAsset { reference, layer } => {
                let path = Arc::make_mut(&mut self.library).delete(&reference, layer.into())?;
                self.library_changed(vec![reference.kind], false);
                Response::AssetSaved {
                    path: path.display().to_string(),
                }
            }
            Request::ImportAsset {
                file,
                layer,
                id,
                replace,
            } => self.import_asset(Path::new(&file), layer, id, replace)?,
            Request::ExportAsset { reference, file } => {
                let found = self
                    .library
                    .resolve(&reference)
                    .ok_or_else(|| SessionError::NoSuchAsset(reference.id.to_string()))?;
                pack::write_asset_file(found.doc, Path::new(&file))?;
                Response::AssetSaved { path: file }
            }
            Request::ReloadLibrary => {
                self.reload_library();
                self.library_status()
            }
            Request::LibraryStatus => self.library_status(),
            Request::ClearCaches { analysis } => Response::CachesCleared {
                bytes: self.clear_caches(analysis),
            },
            Request::ListTemplates => Response::Templates {
                items: self
                    .library
                    .templates()
                    .into_iter()
                    .map(|t| TemplateInfo {
                        id: t.doc.id.clone(),
                        name: t.doc.name.clone(),
                        layer: t.layer.into(),
                        parameters: t.doc.parameters.clone(),
                        auto_layout: t.doc.auto_layout,
                    })
                    .collect(),
            },
            Request::SaveTemplate {
                doc,
                id,
                name,
                parameters,
                layer,
            } => {
                let template = template_of(self.document(doc)?.job(), id, name, parameters);
                check_template(&template, &self.library)?;
                let path =
                    Arc::make_mut(&mut self.library).save_template(template, layer.into())?;
                self.library_changed(Vec::new(), true);
                Response::AssetSaved {
                    path: path.display().to_string(),
                }
            }
            Request::StartTask { task } => Response::TaskStarted {
                task: self.start_task(*task)?,
            },
            Request::CancelTask { task } => {
                let running = self
                    .tasks
                    .remove(&task)
                    .ok_or(SessionError::NoSuchTask(task.0))?;
                running.cancel.cancel();
                self.events.push(Event::TaskFinished {
                    task,
                    outcome: TaskOutcome::Cancelled,
                });
                Response::TaskCancelled { task }
            }
            Request::ListTasks => Response::Tasks {
                items: self
                    .tasks
                    .iter()
                    .map(|(task, r)| TaskInfo {
                        task: *task,
                        kind: r.spec.kind().to_owned(),
                        doc: r.spec.doc(),
                        done: r.done,
                        total: r.total,
                        step: r.step.clone(),
                    })
                    .collect(),
            },
            Request::GetSettings => Response::Settings {
                settings: Box::new(self.settings.get().clone()),
            },
            Request::SetSettings { settings } => {
                let team = self.settings.get().team_libraries.clone();
                self.settings
                    .set(*settings)
                    .map_err(|source| SessionError::Io {
                        path: SETTINGS_FILE.into(),
                        source,
                    })?;
                let settings = Box::new(self.settings.get().clone());
                self.events.push(Event::SettingsChanged {
                    settings: settings.clone(),
                });
                if settings.team_libraries != team {
                    self.reload_library();
                }
                Response::Settings { settings }
            }
            Request::SetView { doc, view } => {
                let document = self.document_mut(doc)?;
                document.set_view(view);
                let view = document.view().clone();
                self.events.push(Event::ViewChanged {
                    doc,
                    view: view.clone(),
                });
                Response::View { view }
            }
        })
    }
}

/// The path of a package as an absolute one, so that the folder it is unpacked into and the
/// paths written into the job do not depend on the working folder.
fn absolute_if_pack(path: &Path) -> PathBuf {
    if pack::is_pack(path) {
        absolute(path)
    } else {
        path.to_path_buf()
    }
}

impl Session {
    /// Reads an asset file and saves it into a layer (spec `session-rpc` 9).
    fn import_asset(
        &mut self,
        file: &Path,
        layer: LibraryLayer,
        id: Option<AssetId>,
        replace: bool,
    ) -> Result<Response, SessionError> {
        let layer = Layer::from(layer);
        let writable = self.library.writable_layers().contains(&layer);
        let path = match pack::read_asset_file(file)? {
            pack::ImportedFile::Asset(mut asset) => {
                if let Some(id) = id {
                    pack::set_asset_id(&mut asset, id);
                }
                let reference = asset.asset_ref();
                let taken = self
                    .library
                    .entries(reference.kind)
                    .iter()
                    .any(|e| e.layer == layer && e.asset.asset_ref() == reference);
                if writable && taken && !replace {
                    return Err(SessionError::Library(SaveError::NameTaken {
                        path: file.to_path_buf(),
                    }));
                }
                let path = Arc::make_mut(&mut self.library).save(*asset, layer)?;
                self.library_changed(vec![reference.kind], false);
                path
            }
            pack::ImportedFile::Template(mut template) => {
                if let Some(id) = id {
                    template.id = id;
                }
                if writable && self.library.has_template(&template.id, layer) && !replace {
                    return Err(SessionError::Library(SaveError::NameTaken {
                        path: file.to_path_buf(),
                    }));
                }
                let path = Arc::make_mut(&mut self.library).save_template(*template, layer)?;
                self.library_changed(Vec::new(), true);
                path
            }
        };
        Ok(Response::AssetSaved {
            path: path.display().to_string(),
        })
    }

    /// Starts a task on its own thread with a frozen copy of what it needs (spec 8.1).
    fn start_task(&mut self, spec: TaskSpec) -> Result<TaskId, SessionError> {
        if let Some(doc) = spec.doc() {
            let document = self.document(doc)?;
            if spec.changes_job() && document.read_only() {
                return Err(SessionError::ReadOnly);
            }
        }
        if spec.is_export()
            && self
                .tasks
                .values()
                .any(|r| r.spec.is_export() && r.spec.doc() == spec.doc())
        {
            return Err(SessionError::Busy);
        }
        let work = self.work(&spec)?;
        let task = TaskId(self.next_task);
        self.next_task += 1;
        let cancel = Cancel::default();
        let sender = self.task_updates.0.clone();
        let waker = self.task_waker.clone();
        let stop = cancel.clone();
        std::thread::Builder::new()
            .name(format!("spork-task-{}", task.0))
            .spawn(move || {
                let wake = || {
                    if let Some(waker) = &waker {
                        waker();
                    }
                };
                let mut throttle = Throttle::new();
                let mut progress = |done: u64, total: u64, step: &'static str| {
                    if !stop.is_cancelled() && throttle.pass(done, total) {
                        let _ = sender.send(TaskUpdate::Progress {
                            task,
                            done,
                            total,
                            step,
                        });
                        wake();
                    }
                };
                let result = work(&mut progress, &stop);
                let _ = sender.send(TaskUpdate::Finished { task, result });
                wake();
            })
            .map_err(|source| SessionError::Io {
                path: PathBuf::from("spork-task"),
                source,
            })?;
        self.tasks.insert(
            task,
            Running {
                spec,
                cancel,
                done: 0,
                total: 0,
                step: String::new(),
            },
        );
        Ok(task)
    }

    /// The work of [`TaskSpec::AnalyzeSources`]: the files of the sources without an analysis
    /// that are there with the content the job remembers.
    fn analyse_missing(&mut self, doc: DocId) -> Result<Work, SessionError> {
        let document = self.document(doc)?;
        let base = document
            .path()
            .and_then(Path::parent)
            .map(Path::to_path_buf);
        let job = Arc::clone(document.job());
        let mut files = Vec::new();
        let mut passwords = BTreeMap::new();
        for source in &job.sources {
            if self.analyses.get(&source.sha256).is_some() {
                continue;
            }
            let file = source_file(source, base.as_deref());
            if !same_content(source, &file) {
                continue;
            }
            if let Some(secret) = self.stored_password(doc, source) {
                passwords.insert(absolute(&file), secret);
            }
            files.push(file);
        }
        Ok(analyse_files(self.workers()?, files, passwords))
    }

    fn workers(&self) -> Result<Arc<dyn Workers>, SessionError> {
        self.workers.clone().ok_or(SessionError::NoWorkers)
    }

    /// The work of a task, with everything it reads copied now.
    fn work(&mut self, spec: &TaskSpec) -> Result<Work, SessionError> {
        Ok(match spec {
            TaskSpec::AddSources {
                files,
                passwords,
                remember,
                ..
            } => {
                self.check_remember(*remember, !passwords.is_empty())?;
                analyse_files(
                    self.workers()?,
                    files.iter().map(PathBuf::from).collect(),
                    absolute_passwords(passwords),
                )
            }
            TaskSpec::NewFromTemplate {
                files, template, ..
            } => {
                if self.library.template(template).is_none() {
                    return Err(SessionError::NoSuchAsset(template.to_string()));
                }
                analyse_files(
                    self.workers()?,
                    files.iter().map(PathBuf::from).collect(),
                    BTreeMap::new(),
                )
            }
            TaskSpec::ReplaceSource {
                doc,
                source,
                file,
                password,
                remember,
            } => {
                self.check_remember(*remember, password.is_some())?;
                let Some(known) = self.document(*doc)?.job().source(*source) else {
                    return Err(SessionError::Command(CommandError::NotFound(format!(
                        "source {source}"
                    ))));
                };
                // Without a new password, the one held for the source is tried.
                let password = password
                    .clone()
                    .or_else(|| self.stored_password(*doc, known));
                let file = PathBuf::from(file);
                let passwords = password
                    .map(|p| BTreeMap::from([(absolute(&file), p)]))
                    .unwrap_or_default();
                analyse_files(self.workers()?, vec![file], passwords)
            }
            TaskSpec::RelinkSources { doc, items } => {
                let mut seen = std::collections::BTreeSet::new();
                if items.is_empty() || !items.iter().all(|i| seen.insert(i.source)) {
                    return Err(SessionError::Command(CommandError::NotFound(
                        "one file for each source".to_owned(),
                    )));
                }
                let mut files = Vec::new();
                let mut passwords = BTreeMap::new();
                for item in items {
                    let Some(known) = self.document(*doc)?.job().source(item.source) else {
                        return Err(SessionError::Command(CommandError::NotFound(format!(
                            "source {}",
                            item.source
                        ))));
                    };
                    let file = PathBuf::from(&item.file);
                    if let Some(secret) = self.stored_password(*doc, known) {
                        passwords.insert(absolute(&file), secret);
                    }
                    files.push(file);
                }
                analyse_files(self.workers()?, files, passwords)
            }
            TaskSpec::Suggest { doc, request } => {
                let job = Arc::clone(self.document(*doc)?.job());
                let mut prepared = prepare(&job, &self.library, &mut self.analyses);
                // The planning chooses among every press, paper, sheet format and fold scheme
                // of the library (as `spork suggest` does); presets the job embeds win.
                for kind in [
                    AssetKind::Press,
                    AssetKind::Paper,
                    AssetKind::SheetFormat,
                    AssetKind::FoldScheme,
                ] {
                    for entry in self.library.list(kind) {
                        if !prepared.embedded.overrides.contains(&entry.doc.asset_ref()) {
                            prepared.embedded.overrides.insert(entry.doc.clone());
                        }
                    }
                }
                let context = (self.context)();
                let request = request.clone();
                Box::new(move |progress, _| {
                    progress(0, 1, "task-step-suggest");
                    let suggestions = spork_engine::suggest::suggest(
                        &Input {
                            job: &prepared.embedded,
                            sources: &prepared.metas,
                            library: &prepared.embedded.overrides,
                            context: &context,
                            measure: Arc::new(MonoMeasure),
                            mark_files: &BTreeMap::new(),
                            records: None,
                        },
                        &request,
                    );
                    progress(1, 1, "task-step-suggest");
                    Ok(TaskResult::Suggested(Box::new(suggestions)))
                })
            }
            TaskSpec::Export {
                doc,
                profile,
                dir,
                on_conflict,
            } => {
                let mut job = self.frozen_job(*doc)?;
                if let Some(id) = profile {
                    let reference = AssetRef::new(AssetKind::OutputProfile, id.clone());
                    let Some(Asset::OutputProfile(found)) = self.library.get(&reference) else {
                        return Err(SessionError::NoSuchAsset(id.to_string()));
                    };
                    job.output = found.output.clone();
                    job.output.profile = Some(id.clone());
                    job.exports = found.exports.clone();
                }
                let mut export = self.export_job(*doc, ExportKind::Output, dir.as_deref())?;
                export.on_conflict = *on_conflict;
                export_work(self.workers()?, job, export)
            }
            TaskSpec::ExportData { doc, formats, dir } => {
                let job = self.frozen_job(*doc)?;
                let export =
                    self.export_job(*doc, ExportKind::Data(formats.clone()), Some(dir.as_str()))?;
                export_work(self.workers()?, job, export)
            }
            TaskSpec::ExportProof { doc, proof, file } => {
                let job = self.frozen_job(*doc)?;
                let export =
                    self.export_job(*doc, ExportKind::Proof(*proof), Some(file.as_str()))?;
                export_work(self.workers()?, job, export)
            }
            TaskSpec::ExportRegistrationTest { doc, layout, file } => {
                // The same checks the command line program makes, so that the caller sees
                // `no-press`, `no-sheet` and `test-sheet-too-small` at once.
                self.registration_sheet(*doc, *layout, ["", ""])?;
                let job = self.frozen_job(*doc)?;
                let export = self.export_job(
                    *doc,
                    ExportKind::RegistrationTest(*layout),
                    Some(file.as_str()),
                )?;
                export_work(self.workers()?, job, export)
            }
            TaskSpec::PreviewSheet { doc, layout, sheet } => {
                self.document(*doc)?;
                self.ensure(*doc);
                let position = self
                    .engines
                    .get_mut(doc)
                    .and_then(|e| e.computed.as_mut())
                    .ok_or(SessionError::NoSuchDocument(*doc))?
                    .position(*layout, *sheet)
                    .and_then(|p| u32::try_from(p).ok())
                    .ok_or(SessionError::NoSuchSheet {
                        layout: *layout,
                        index: *sheet,
                    })?;
                let job = self.frozen_job(*doc)?;
                // The page of the file is the paper or the plate, as the job's output says.
                let media = self
                    .engines
                    .get_mut(doc)
                    .and_then(|e| e.computed.as_mut())
                    .and_then(|c| c.sheet(position as usize))
                    .map(|placed| {
                        let sheet = &placed.0;
                        let media = match (job.output.media, sheet.plate_rect) {
                            (OutputMedia::Plate, Some(plate)) => plate,
                            _ => sheet.paper_rect,
                        };
                        (media.width(), media.height())
                    })
                    .ok_or(SessionError::NoSuchSheet {
                        layout: *layout,
                        index: *sheet,
                    })?;
                let dir = self.preview_dir().map_err(|path| SessionError::Io {
                    source: std::io::Error::other("no folder for the preview"),
                    path,
                })?;
                let export = self.export_job(
                    *doc,
                    ExportKind::Sheet(position),
                    Some(dir.display().to_string().as_str()),
                )?;
                let work = export_work(self.workers()?, job, export);
                Box::new(move |progress, cancel| match work(progress, cancel)? {
                    TaskResult::Exported(exported) => Ok(TaskResult::Previewed(exported, media)),
                    other => Ok(other),
                })
            }
            TaskSpec::Pack {
                doc,
                file,
                allow_missing,
            } => {
                let document = self.document(*doc)?;
                // What a save would write now, unsaved changes included.
                let (job, _, _) = document.file_content(&self.library);
                let base = document
                    .path()
                    .and_then(Path::parent)
                    .map(Path::to_path_buf);
                let file = PathBuf::from(file);
                let allow_missing = *allow_missing;
                Box::new(move |progress, cancel| {
                    pack::write(job, base.as_deref(), &file, allow_missing, progress, cancel)?;
                    Ok(TaskResult::Packed(file))
                })
            }
            TaskSpec::AnalyzeSources { doc } => self.analyse_missing(*doc)?,
            TaskSpec::OpenData { doc } => {
                let document = self.document(*doc)?;
                let data = document.job().data.clone().ok_or(SessionError::NoData)?;
                let base = document
                    .path()
                    .and_then(Path::parent)
                    .map(Path::to_path_buf);
                let path = data_file(&data, base.as_deref());
                Box::new(move |progress, _| {
                    progress(0, 1, "task-step-read-data");
                    let set = DataSet::open(&path, &data.format).map_err(|e| {
                        task_error("task-failed", format!("{}: {e}", path.display()))
                    })?;
                    progress(1, 1, "task-step-read-data");
                    Ok(TaskResult::Data(data, Arc::new(set)))
                })
            }
        })
    }

    /// A new empty folder for the files of one preview. All of them live in one folder of the
    /// session that is removed when the session ends. On failure the folder that could not be
    /// made.
    fn preview_dir(&mut self) -> Result<PathBuf, PathBuf> {
        if self.previews.is_none() {
            let root = tempfile::Builder::new()
                .prefix("spork-preview-")
                .tempdir()
                .map_err(|_| std::env::temp_dir())?;
            self.previews = Some(root);
        }
        let root = self.previews.as_ref().map(tempfile::TempDir::path);
        let root = root.ok_or_else(std::env::temp_dir)?;
        self.preview_count += 1;
        let dir = root.join(self.preview_count.to_string());
        std::fs::create_dir_all(&dir).map_err(|_| dir.clone())?;
        Ok(dir)
    }

    /// The job as the export sees it: presets embedded, source and data paths resolved.
    fn frozen_job(&mut self, doc: DocId) -> Result<Job, SessionError> {
        let document = self.document(doc)?;
        let base = document
            .path()
            .and_then(Path::parent)
            .map(Path::to_path_buf);
        let job = Arc::clone(document.job());
        let mut job = prepare(&job, &self.library, &mut self.analyses).embedded;
        for source in &mut job.sources {
            source.path_abs = source_file(source, base.as_deref()).display().to_string();
            source.path_rel = None;
        }
        if let Some(data) = &mut job.data {
            data.path_abs = data_file(data, base.as_deref()).display().to_string();
            data.path_rel = None;
        }
        Ok(job)
    }

    fn export_job(
        &self,
        doc: DocId,
        kind: ExportKind,
        output: Option<&str>,
    ) -> Result<ExportJob, SessionError> {
        let document = self.document(doc)?;
        let job_file = document.path().map(Path::to_path_buf);
        if output.is_none() && job_file.is_none() {
            return Err(SessionError::NoPath);
        }
        let passwords = document
            .job()
            .sources
            .iter()
            .filter_map(|source| Some((source.id, self.stored_password(doc, source)?)))
            .collect();
        Ok(ExportJob {
            kind,
            output: output.map(PathBuf::from),
            job_file,
            // A fresh time for every export (spec 6.3).
            context: (self.context)(),
            language: self.settings.get().language,
            passwords,
            on_conflict: None,
        })
    }

    /// Refuses to remember in the key store when the program has none.
    fn check_remember(&self, remember: Remember, has_password: bool) -> Result<(), SessionError> {
        if has_password && remember == Remember::Keyring && self.secret_store.is_none() {
            return Err(SessionError::NoSecretStore);
        }
        Ok(())
    }

    /// The password the session or the key store holds for a source of a document.
    fn stored_password(&self, doc: DocId, source: &SourceDoc) -> Option<Secret> {
        match source.password.as_ref()? {
            SecretRef::Session => self
                .secrets
                .get(&(doc, source.id, source.sha256.clone()))
                .cloned(),
            SecretRef::Keyring { service, account } => self
                .secret_store
                .as_ref()?
                .get(service, account)
                .ok()
                .flatten(),
            // Only the hotfolder service reads variables.
            SecretRef::EnvVar { .. } => None,
        }
    }

    /// Keeps a password where `remember` says and names that place for the job.
    fn keep_password(
        &mut self,
        doc: DocId,
        source: SourceId,
        sha256: &str,
        secret: &Secret,
        remember: Remember,
    ) -> Result<SecretRef, SessionError> {
        match remember {
            Remember::Session => {
                self.secrets
                    .insert((doc, source, sha256.to_owned()), secret.clone());
                Ok(SecretRef::Session)
            }
            Remember::Keyring => {
                let store = self
                    .secret_store
                    .clone()
                    .ok_or(SessionError::NoSecretStore)?;
                let entry = keyring_ref(sha256);
                if let SecretRef::Keyring { service, account } = &entry {
                    store
                        .set(service, account, secret)
                        .map_err(|e| SessionError::SecretStore(e.0))?;
                }
                Ok(entry)
            }
        }
    }

    fn apply_update(&mut self, update: TaskUpdate) {
        match update {
            TaskUpdate::Progress {
                task,
                done,
                total,
                step,
            } => {
                if let Some(running) = self.tasks.get_mut(&task) {
                    running.done = done;
                    running.total = total;
                    step.clone_into(&mut running.step);
                    self.events.push(Event::TaskProgress {
                        task,
                        done,
                        total,
                        step: step.to_owned(),
                    });
                }
            }
            TaskUpdate::Finished { task, result } => {
                // A cancelled task was already reported.
                let Some(running) = self.tasks.remove(&task) else {
                    return;
                };
                let outcome = match result {
                    Err(error) if error.code == "cancelled" => TaskOutcome::Cancelled,
                    Err(error) => TaskOutcome::Failed { error },
                    Ok(result) => match self.finish(&running.spec, result) {
                        Ok(outcome) => outcome,
                        Err(e) => TaskOutcome::Failed {
                            error: task_error(e.code(), e.to_string()),
                        },
                    },
                };
                self.events.push(Event::TaskFinished { task, outcome });
            }
        }
    }

    /// Applies the result of a task on the session thread.
    fn finish(&mut self, spec: &TaskSpec, result: TaskResult) -> Result<TaskOutcome, SessionError> {
        let done = |result: Value| TaskOutcome::Done {
            files: Vec::new(),
            issues: Vec::new(),
            result: Some(result),
        };
        Ok(match (spec, result) {
            (
                TaskSpec::AddSources {
                    doc,
                    part,
                    at,
                    after,
                    passwords,
                    remember,
                    ..
                },
                TaskResult::Analysed(found),
            ) => {
                let passwords = absolute_passwords(passwords);
                let mut sources = Vec::new();
                let mut pages = Vec::new();
                for (path, analysis) in &found {
                    let id = SourceId(self.ids.next_uuid());
                    for index in 0..analysis.meta.pages.len() {
                        pages.push(LogicalPage {
                            id: PageId(self.ids.next_uuid()),
                            kind: PageKind::Content {
                                source: id,
                                page_index: u32::try_from(index).unwrap_or(u32::MAX),
                            },
                            label: None,
                            adjust: PageAdjust::default(),
                        });
                    }
                    let mut source = source_doc(id, path, analysis);
                    if let Some(secret) = passwords.get(path)
                        && needs_password(analysis)
                    {
                        source.password = Some(self.keep_password(
                            *doc,
                            id,
                            &analysis.sha256,
                            secret,
                            *remember,
                        )?);
                    }
                    sources.push(source);
                }
                for (_, analysis) in found {
                    self.add_analysis(analysis);
                }
                let ids: Vec<SourceId> = sources.iter().map(|s| s.id).collect();
                let count = pages.len();
                let mut commands: Vec<Command> = sources
                    .into_iter()
                    .map(|source| Command::AddSource { source })
                    .collect();
                // `add_pages` appends to the pool; the pages move behind `after` in the same step.
                let behind = after.and_then(|after| {
                    let job = self.document(*doc).ok()?.job();
                    job.pages.iter().position(|p| p.id == after)
                });
                let added: Vec<PageId> = pages.iter().map(|p| p.id).collect();
                commands.push(Command::AddPages {
                    pages,
                    part: *part,
                    at: *at,
                });
                if let Some(index) = behind
                    && !added.is_empty()
                {
                    commands.push(Command::MovePages {
                        pages: added,
                        to: u32::try_from(index + 1).unwrap_or(u32::MAX),
                    });
                }
                let label = Label::new("history-add-sources").arg("count", ids.len());
                self.apply_step(*doc, label, commands)?;
                done(serde_json::json!({ "sources": ids, "pages": count }))
            }
            (
                TaskSpec::ReplaceSource {
                    doc,
                    source,
                    password,
                    remember,
                    ..
                },
                TaskResult::Analysed(mut found),
            ) => {
                let Some((path, analysis)) = found.pop() else {
                    return Err(SessionError::NoSuchAsset(source.to_string()));
                };
                let (commands, result) =
                    self.replacement(*doc, *source, &path, analysis, password.as_ref(), *remember)?;
                self.apply_step(*doc, Label::new("history-replace-source"), commands)?;
                done(result)
            }
            (TaskSpec::RelinkSources { doc, items }, TaskResult::Analysed(found)) => {
                let mut commands = Vec::new();
                let mut results = Vec::new();
                for (item, (path, analysis)) in items.iter().zip(found) {
                    let (more, result) = self.replacement(
                        *doc,
                        item.source,
                        &path,
                        analysis,
                        None,
                        Remember::Session,
                    )?;
                    commands.extend(more);
                    results.push(result);
                }
                let label = Label::new("history-relink-sources").arg("count", results.len());
                self.apply_step(*doc, label, commands)?;
                done(serde_json::json!({ "sources": results }))
            }
            (
                TaskSpec::NewFromTemplate {
                    template, params, ..
                },
                TaskResult::Analysed(found),
            ) => {
                let template = self
                    .library
                    .template(template)
                    .ok_or_else(|| SessionError::NoSuchAsset(template.to_string()))?
                    .doc
                    .clone();
                let mut seed = String::new();
                let mut inputs = Vec::new();
                for (path, analysis) in &found {
                    seed.push_str(&analysis.sha256);
                    inputs.push(input_file(path, analysis));
                }
                let mut ids = SeededIdGen::new(template.id.as_str(), seed.as_bytes());
                let job = instantiate(&template, params, &inputs, &mut ids, &self.library)
                    .map_err(|e| SessionError::Template(e.to_string()))?;
                for (_, analysis) in found {
                    self.add_analysis(analysis);
                }
                let limits = self.limits;
                let doc = self.add(|id| Document::new(id, job, limits));
                self.events.push(Event::DocumentOpened { doc });
                done(serde_json::json!({ "doc": doc }))
            }
            (TaskSpec::Suggest { .. }, TaskResult::Suggested(suggestions)) => {
                done(serde_json::to_value(&*suggestions).unwrap_or_default())
            }
            (_, TaskResult::Exported(exported)) => TaskOutcome::Done {
                files: exported.files,
                issues: exported.issues,
                result: None,
            },
            (_, TaskResult::Previewed(exported, (w, h))) => TaskOutcome::Done {
                files: exported.files,
                issues: exported.issues,
                result: Some(serde_json::json!({ "media": { "w": w, "h": h } })),
            },
            (TaskSpec::Pack { .. }, TaskResult::Packed(file)) => TaskOutcome::Done {
                files: vec![file.display().to_string()],
                issues: Vec::new(),
                result: None,
            },
            (TaskSpec::AnalyzeSources { .. }, TaskResult::Analysed(found)) => {
                let count = found.len();
                for (_, analysis) in found {
                    self.add_analysis(analysis);
                }
                done(serde_json::json!({ "analysed": count }))
            }
            (TaskSpec::OpenData { doc }, TaskResult::Data(source, set)) => {
                // A table read for a source the job no longer names (it was changed while the
                // task ran) is dropped as if cancelled: an earlier, slower read must not replace
                // the one for the source that is set now.
                let current = self.document(*doc)?.job().data.as_ref();
                if !current.is_some_and(|data| same_table(data, &source)) {
                    return Ok(TaskOutcome::Cancelled);
                }
                let result = serde_json::json!({ "fields": set.fields(), "records": set.len() });
                self.records.insert(*doc, (source, set));
                if let Some(engine) = self.engines.get_mut(doc) {
                    engine.outdated = true;
                    engine.records_read = true;
                }
                done(result)
            }
            _ => unreachable!("every task produces its own kind of result"),
        })
    }

    /// Runs commands as one step of the history and reports the change.
    /// Applies `commands` as one step of the history of `doc`, and answers with its revision.
    fn apply_step(
        &mut self,
        doc: DocId,
        label: Label,
        commands: Vec<Command>,
    ) -> Result<u64, SessionError> {
        let document = self.document_mut(doc)?;
        let old = Arc::clone(document.job());
        document.begin_tx(Some(label))?;
        for command in commands {
            if let Err(e) = document.dispatch(command) {
                let _ = document.cancel_tx();
                return Err(e);
            }
        }
        document.commit_tx()?;
        let changes = Changes::between(&old, document.job());
        self.changed(doc, Some(changes))
    }

    /// The commands that put an analysed file in place of a source, and the result of the
    /// task for it: `source`, the new `pages` and `sha256`, and the `previous` ones.
    fn replacement(
        &mut self,
        doc: DocId,
        source: SourceId,
        path: &Path,
        analysis: SourceAnalysis,
        password: Option<&Secret>,
        remember: Remember,
    ) -> Result<(Vec<Command>, Value), SessionError> {
        let new = source_doc(source, path, &analysis);
        let Some(old) = self.document(doc)?.job().source(source).cloned() else {
            return Err(SessionError::Command(CommandError::NotFound(format!(
                "source {source}"
            ))));
        };
        // Without a password given now, the analysis used the one held for the old file; the
        // new file is held under it as well, and the old file keeps its own text for undo.
        if password.is_none()
            && needs_password(&analysis)
            && old.password == Some(SecretRef::Session)
            && let Some(held) = self.stored_password(doc, &old)
        {
            self.secrets
                .insert((doc, source, analysis.sha256.clone()), held);
        }
        // A password given now is kept as asked; without one, a file that needs a password
        // keeps the place of the old one and any other file drops it.
        let kept = match password {
            Some(secret) if needs_password(&analysis) => Some(Some(self.keep_password(
                doc,
                source,
                &analysis.sha256,
                secret,
                remember,
            )?)),
            _ if needs_password(&analysis) => None,
            _ => Some(None),
        };
        self.add_analysis(analysis);
        let result = serde_json::json!({
            "source": source,
            "pages": new.page_count,
            "sha256": new.sha256,
            "previous": { "pages": old.page_count, "sha256": old.sha256 },
        });
        let set = |pointer: &str, value: Value| Command::SetProperty {
            path: PropertyPath {
                target: EntityPath::Source { id: source },
                pointer: pointer.to_owned(),
            },
            value,
        };
        let mut commands = vec![
            set("/kind", serde_json::to_value(new.kind).unwrap_or_default()),
            set("/path_abs", Value::String(new.path_abs)),
            set("/path_rel", Value::Null),
            set("/sha256", Value::String(new.sha256)),
            set("/size", new.size.into()),
            set("/mtime", new.mtime.map_or(Value::Null, Value::from)),
            set("/page_count", new.page_count.into()),
            set(
                "/status",
                serde_json::to_value(SourceStatus::Ok).unwrap_or_default(),
            ),
        ];
        if let Some(reference) = kept {
            commands.push(set(
                "/password",
                serde_json::to_value(reference).unwrap_or_default(),
            ));
        }
        Ok((commands, result))
    }

    /// The analysis of a source from the cache, found by the hash of its file.
    fn analysis_slice(&mut self, doc: DocId, source: SourceId) -> Result<SliceData, SessionError> {
        let sha256 = self
            .document(doc)?
            .job()
            .sources
            .iter()
            .find(|s| s.id == source)
            .map(|s| s.sha256.clone())
            .ok_or_else(|| CommandError::NotFound(format!("source {source}")))?;
        let analysis = self
            .analyses
            .get(&sha256)
            .ok_or(SessionError::NoAnalysis(source))?;
        Ok(SliceData::Analysis {
            source,
            meta: Box::new(analysis.meta.clone()),
            report: Box::new(analysis.report.clone()),
        })
    }

    /// The job a template makes of the sources and pages of `doc` (L2). The document stays as
    /// it is; the result has its id, keeps its descriptive data unless a value of the
    /// template wrote it, and keeps its sources (with their password references) and its
    /// pages (deleted ones stay deleted, adjustments and labels stay).
    fn instantiate_template(
        &mut self,
        doc: DocId,
        template: &AssetId,
        params: &BTreeMap<String, String>,
    ) -> Result<Job, SessionError> {
        let old = Arc::clone(self.document(doc)?.job());
        let template = self
            .library
            .template(template)
            .ok_or_else(|| SessionError::NoSuchAsset(template.to_string()))?
            .doc
            .clone();
        let mut seed = String::new();
        let mut inputs = Vec::new();
        for source in &old.sources {
            let analysis = self
                .analyses
                .get(&source.sha256)
                .ok_or(SessionError::NoAnalysis(source.id))?;
            seed.push_str(&source.sha256);
            inputs.push(input_of(source, &analysis));
        }
        let mut ids = SeededIdGen::new(template.id.as_str(), seed.as_bytes());
        let mut job = instantiate(&template, params, &inputs, &mut ids, &self.library)
            .map_err(|e| SessionError::Template(e.to_string()))?;
        job.id = old.id;
        keep_meta(&mut job.meta, &template.parameters, &old.meta);
        keep_content(&mut job, &old);
        Ok(job)
    }

    /// The first sheet of the layout `suggestion` would add, imposed from a copy of the job
    /// (PC8). The document stays as it is.
    fn preview_suggestion(
        &mut self,
        doc: DocId,
        suggestion: &Suggestion,
    ) -> Result<ImposedSheet, SessionError> {
        let mut copy = (**self.document(doc)?.job()).clone();
        spork_engine::suggest::apply(&mut copy, suggestion);
        self.ensure(doc);
        let layout = suggestion.layout.id;
        let engine = self
            .engines
            .get(&doc)
            .ok_or(SessionError::NoSuchDocument(doc))?;
        engine
            .place(
                &copy,
                &self.library,
                &mut self.analyses,
                loaded(&self.records, doc, &copy),
                layout,
                0,
            )
            .ok_or(SessionError::NoSuchSheet { layout, index: 0 })
    }

    /// Replaces `layout` by one layout per trimmed size of its pages (PC1), as one step.
    fn split_layout_by_size(
        &mut self,
        doc: DocId,
        layout: LayoutId,
    ) -> Result<Response, SessionError> {
        let old = Arc::clone(self.document(doc)?.job());
        let at = old
            .layouts
            .iter()
            .position(|l| l.id == layout)
            .ok_or_else(|| CommandError::NotFound(format!("layout {layout}")))?;
        self.ensure(doc);
        let split = {
            let engine = self
                .engines
                .get(&doc)
                .ok_or(SessionError::NoSuchDocument(doc))?;
            engine.split_by_size(
                &old,
                &self.library,
                &mut self.analyses,
                loaded(&self.records, doc, &old),
                layout,
                &mut *self.ids,
            )
        }
        .ok_or(SessionError::NothingToSplit(layout))?;
        let document = self.document_mut(doc)?;
        document.begin_tx(Some(Label::new("history-split-by-size")))?;
        let mut commands = vec![Command::RemoveLayout { id: layout }];
        commands.extend(
            split
                .into_iter()
                .zip(0u32..)
                .map(|(l, i)| Command::AddLayout {
                    layout: Box::new(l),
                    at: u32::try_from(at).ok().map(|at| at + i),
                }),
        );
        for command in commands {
            if let Err(e) = document.dispatch(command) {
                let _ = document.cancel_tx();
                return Err(e);
            }
        }
        document.commit_tx()?;
        let changes = Changes::between(&old, document.job());
        Ok(Response::Done {
            revision: self.changed(doc, Some(changes))?,
        })
    }

    fn plan_and_apply(
        &mut self,
        doc: DocId,
        layout: LayoutId,
        sheet: u32,
        plan: impl FnOnce(&Job, &Layout, &ImposedSheet) -> Result<Plan, assign::Impossible>,
    ) -> Result<Response, SessionError> {
        self.document(doc)?;
        self.ensure(doc);
        let no_sheet = SessionError::NoSuchSheet {
            layout,
            index: sheet,
        };
        let placed = {
            let computed = self
                .engines
                .get_mut(&doc)
                .and_then(|e| e.computed.as_mut())
                .ok_or(SessionError::NoSuchDocument(doc))?;
            let i = computed.position(layout, sheet).ok_or(no_sheet)?;
            computed.sheet(i).ok_or(SessionError::NoSuchSheet {
                layout,
                index: sheet,
            })?
        };
        let old = Arc::clone(self.document(doc)?.job());
        let target = old
            .layouts
            .iter()
            .find(|l| l.id == layout)
            .ok_or_else(|| CommandError::NotFound(format!("layout {layout}")))?;
        let plan = plan(&old, target, &placed.0).map_err(SessionError::AssignImpossible)?;
        if plan.commands.is_empty() {
            return Ok(Response::Done {
                revision: self.document(doc)?.revision(),
            });
        }
        // The sheet after the change must show what was asked for.
        let mut changed = (*old).clone();
        for command in &plan.commands {
            command.apply(&mut changed)?;
        }
        let shown = self.engines.get(&doc).and_then(|engine| {
            engine.place(
                &changed,
                &self.library,
                &mut self.analyses,
                loaded(&self.records, doc, &changed),
                layout,
                sheet,
            )
        });
        assign::kept(shown.as_ref(), &plan).map_err(SessionError::AssignImpossible)?;
        let Plan {
            label, commands, ..
        } = plan;
        let document = self.document_mut(doc)?;
        document.begin_tx(Some(label))?;
        for command in commands {
            if let Err(e) = document.dispatch(command) {
                let _ = document.cancel_tx();
                return Err(e);
            }
        }
        document.commit_tx()?;
        let changes = Changes::between(&old, document.job());
        Ok(Response::Done {
            revision: self.changed(doc, Some(changes))?,
        })
    }

    fn records_slice(&self, doc: DocId, start: u64, count: u32) -> Result<SliceData, SessionError> {
        let set = loaded_set(&self.records, doc, self.document(doc)?.job())
            .ok_or(SessionError::NoData)?;
        let end = start
            .saturating_add(u64::from(count.min(MAX_RECORDS)))
            .min(set.len());
        let mut records = Vec::new();
        for index in start..end {
            records.push(set.record(index).map_err(|e| SessionError::Io {
                path: PathBuf::from("data"),
                source: std::io::Error::other(e.to_string()),
            })?);
        }
        Ok(SliceData::Records {
            fields: set.fields().to_vec(),
            start,
            records,
            total: set.len(),
        })
    }

    /// Checks the files of the sources (spec 3). Statuses that changed are set in one step
    /// of the history; while a transaction is open they are only reported. A file that is
    /// missing but lies under its name in the folder of the job with the same content is
    /// linked there in the same step (`files.md` A8); not in a read-only job or during a
    /// transaction, where it stays missing.
    fn check_sources(&mut self, doc: DocId) -> Result<Response, SessionError> {
        let document = self.document(doc)?;
        let base = document
            .path()
            .and_then(Path::parent)
            .map(Path::to_path_buf);
        let old = Arc::clone(document.job());
        // A file found by its name in the folder of the job only counts when the job can take
        // the new path now: everything else (export, previews) reads the stored paths.
        let can_link = !document.read_only() && !document.in_tx();
        let mut sources = Vec::new();
        let mut changed: Vec<(SourceId, &'static str, Value)> = Vec::new();
        for source in &old.sources {
            let mut path = source_file(source, base.as_deref());
            let mut status = file_status(source, &path);
            if status == SourceStatus::Missing
                && can_link
                && let Some(base) = &base
                && let Some(name) = Path::new(&source.path_abs).file_name()
            {
                let candidate = base.join(name);
                if same_content(source, &candidate) {
                    status = SourceStatus::Ok;
                    path = candidate;
                    let text = |p: &Path| Value::String(p.display().to_string());
                    changed.push((source.id, "/path_abs", text(&path)));
                    changed.push((source.id, "/path_rel", text(Path::new(name))));
                }
            }
            if status != source.status {
                let value = serde_json::to_value(status).unwrap_or_default();
                changed.push((source.id, "/status", value));
            }
            let meta = std::fs::metadata(&path)
                .ok()
                .filter(std::fs::Metadata::is_file);
            sources.push(SourceCheck {
                id: source.id,
                status,
                path: path.display().to_string(),
                size: meta.as_ref().map(std::fs::Metadata::len),
                modified: meta
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .and_then(|d| i64::try_from(d.as_millis()).ok()),
            });
        }
        let document = self.document_mut(doc)?;
        if changed.is_empty() || document.in_tx() || document.read_only() {
            return Ok(Response::SourcesChecked {
                revision: document.revision(),
                sources,
            });
        }
        document.begin_tx(Some(Label::new("history-check-sources")))?;
        for (id, pointer, value) in changed {
            let command = Command::SetProperty {
                path: PropertyPath {
                    target: EntityPath::Source { id },
                    pointer: pointer.to_owned(),
                },
                value,
            };
            if let Err(e) = document.dispatch(command) {
                let _ = document.cancel_tx();
                return Err(e);
            }
        }
        document.commit_tx()?;
        let changes = Changes::between(&old, document.job());
        Ok(Response::SourcesChecked {
            revision: self.changed(doc, Some(changes))?,
            sources,
        })
    }

    /// Candidates under `dir` for the sources whose file is missing or changed.
    fn find_sources(&self, doc: DocId, dir: &Path) -> Result<Vec<SourceCandidate>, SessionError> {
        let document = self.document(doc)?;
        let base = document.path().and_then(Path::parent);
        let sought: Vec<links::Sought> = document
            .job()
            .sources
            .iter()
            .filter_map(|source| {
                let current = source_file(source, base);
                (file_status(source, &current) != SourceStatus::Ok).then(|| links::Sought {
                    id: source.id,
                    name: Path::new(&source.path_abs)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(str::to_owned),
                    size: source.size,
                    sha256: source.sha256.clone(),
                    current,
                })
            })
            .collect();
        links::find(dir, &sought).map_err(|source| SessionError::Io {
            path: dir.to_owned(),
            source,
        })
    }

    fn list_assets(
        &self,
        kind: AssetKind,
        query: Option<&str>,
        layer: Option<LibraryLayer>,
    ) -> Vec<AssetInfo> {
        let query = query.map(str::to_lowercase);
        let writable = self.library.writable_layers();
        self.library
            .entries(kind)
            .into_iter()
            .filter(|e| layer.is_none_or(|l| Layer::from(l) == e.layer))
            .filter(|e| {
                query.as_deref().is_none_or(|q| {
                    e.asset.name().to_lowercase().contains(q)
                        || e.asset
                            .asset_ref()
                            .id
                            .to_string()
                            .to_lowercase()
                            .contains(q)
                })
            })
            .map(|e| AssetInfo {
                reference: e.asset.asset_ref(),
                layer: e.layer.into(),
                name: e.asset.name().to_owned(),
                hidden: e.hidden,
                writable: writable.contains(&e.layer),
            })
            .collect()
    }

    /// Tells every window and computes the documents again (spec 9). Only layouts whose
    /// result changed are reported.
    fn library_changed(&mut self, kinds: Vec<AssetKind>, templates: bool) {
        for engine in self.engines.values_mut() {
            engine.outdated = true;
        }
        self.events.push(Event::LibraryChanged { kinds, templates });
    }

    /// The registration test sheet of `layout` as the job's output would print it.
    fn registration_sheet(
        &mut self,
        doc: DocId,
        layout: LayoutId,
        titles: [&str; 2],
    ) -> Result<crate::RegistrationSheet, SessionError> {
        self.ensure(doc);
        let job = Arc::clone(self.document(doc)?.job());
        let embedded = prepare(&job, &self.library, &mut self.analyses).embedded;
        let outlines = self
            .engines
            .get(&doc)
            .and_then(|e| e.computed.as_ref())
            .ok_or(SessionError::NoSuchDocument(doc))?
            .plan
            .outlines();
        Ok(crate::registration_sheet(
            &embedded, layout, &outlines, titles,
        )?)
    }

    /// The slice `output_files`: the files the job would write, named as the command line
    /// program names them.
    fn output_files_slice(
        &mut self,
        doc: DocId,
        dir: Option<&str>,
    ) -> Result<SliceData, SessionError> {
        let job = Arc::clone(self.document(doc)?.job());
        let embedded = prepare(&job, &self.library, &mut self.analyses).embedded;
        let engine = self
            .engines
            .get(&doc)
            .ok_or(SessionError::NoSuchDocument(doc))?;
        let outlines = engine
            .computed
            .as_ref()
            .ok_or(SessionError::NoSuchDocument(doc))?
            .plan
            .outlines();
        // Named with a fresh time, as the next export names them (`export_job`): with `{date}`
        // or `{time}` in the template, the files asked about are the files it writes.
        let context = (self.context)();
        Ok(SliceData::OutputFiles {
            files: crate::output_files(&embedded, &context, &outlines, dir.map(Path::new)),
        })
    }

    /// A slice from the engine result; the result must be current.
    fn imposed_slice(&mut self, doc: DocId, slice: &Slice) -> Result<SliceData, SessionError> {
        let overrides = &self.settings.get().severity_overrides;
        let computed = self
            .engines
            .get_mut(&doc)
            .and_then(|e| e.computed.as_mut())
            .ok_or(SessionError::NoSuchDocument(doc))?;
        Ok(match slice {
            Slice::Issues => {
                let (issues, hidden) = with_overrides(&computed.all_issues(), overrides);
                SliceData::Issues { issues, hidden }
            }
            Slice::Imposed { layout } => SliceData::Imposed {
                sheets: computed.summaries(*layout),
            },
            Slice::Sheet { layout, index } => {
                let missing = SessionError::NoSuchSheet {
                    layout: *layout,
                    index: *index,
                };
                let i = computed.position(*layout, *index).ok_or(missing)?;
                let placed = computed.sheet(i).ok_or(SessionError::NoSuchSheet {
                    layout: *layout,
                    index: *index,
                })?;
                let key = placed.0.id;
                let issues: Vec<Issue> = computed
                    .all_issues()
                    .iter()
                    .filter(|issue| crate::engine::names_sheet(issue, key))
                    .cloned()
                    .collect();
                let (issues, _) = with_overrides(&issues, overrides);
                SliceData::Sheet {
                    sheet: Box::new(placed.0.clone()),
                    issues,
                }
            }
            Slice::Stats => SliceData::Stats {
                stats: computed.plan.stats(),
            },
            Slice::SignaturePlan => SliceData::SignaturePlan {
                signatures: computed.plan.signature_plan().to_vec(),
                spines: computed.plan.spines(),
            },
            Slice::CutPlans => SliceData::CutPlans {
                plans: computed.plan.cut_plans(),
            },
            Slice::GangPlans => SliceData::GangPlans {
                plans: computed.plan.gang_plans().to_vec(),
            },
            _ => unreachable!("not an engine slice"),
        })
    }

    /// Applies one change of the view state and sends `view_changed` if it changed.
    fn update_view(&mut self, doc: DocId, change: ViewChange) -> Result<(), SessionError> {
        if matches!(
            change,
            ViewChange::SelectAll {
                scope: SelectScope::SlotsOfSheet
            } | ViewChange::InvertSelection {
                scope: SelectScope::SlotsOfSheet
            } | ViewChange::SelectSimilar { .. }
                | ViewChange::Show { .. }
                | ViewChange::StepSheet { .. }
                | ViewChange::FirstSheet
                | ViewChange::LastSheet
        ) {
            self.ensure(doc);
        }
        let document = self
            .docs
            .get(&doc)
            .ok_or(SessionError::NoSuchDocument(doc))?;
        let job = document.job().clone();
        let mut view = document.view().clone();
        let computed = self.engines.get_mut(&doc).and_then(|e| e.computed.as_mut());
        match change {
            ViewChange::Select { items, mode } => view::select(&mut view, &job, &items, mode),
            ViewChange::SelectAll { scope } => {
                let items = scope_items(&view, &job, computed, scope);
                view::select(&mut view, &job, &items, view::SelectMode::Replace);
            }
            ViewChange::InvertSelection { scope } => {
                let items: Vec<SelectionItem> = scope_items(&view, &job, computed, scope)
                    .into_iter()
                    .filter(|i| !view.selection.contains(i))
                    .collect();
                view::select(&mut view, &job, &items, view::SelectMode::Replace);
            }
            ViewChange::SelectSimilar { to } => {
                let items = similar(&view, computed, to);
                view::select(&mut view, &job, &items, view::SelectMode::Replace);
            }
            ViewChange::Show {
                layout,
                sheet,
                side,
            } => {
                if !job.layouts.iter().any(|l| l.id == layout) {
                    return Err(CommandError::NotFound(format!("layout {layout}")).into());
                }
                let count = computed.map_or(0, |c| c.sheet_count(layout));
                view.active_layout = Some(layout);
                view.active_sheet = sheet.min(count.saturating_sub(1));
                view.active_side = side;
            }
            ViewChange::StepSheet { delta } => {
                if let Some(c) = computed {
                    step(&mut view, c, |at, len| {
                        let to = i64::try_from(at).unwrap_or(0) + i64::from(delta);
                        usize::try_from(to.clamp(0, i64::try_from(len).unwrap_or(0) - 1))
                            .unwrap_or(0)
                    });
                }
            }
            ViewChange::FirstSheet => {
                if let Some(c) = computed {
                    step(&mut view, c, |_, _| 0);
                }
            }
            ViewChange::LastSheet => {
                if let Some(c) = computed {
                    step(&mut view, c, |_, len| len.saturating_sub(1));
                }
            }
            ViewChange::FlipSide => {
                view.active_side = match view.active_side {
                    Side::Front => Side::Back,
                    Side::Back => Side::Front,
                };
            }
            ViewChange::Tool { tool } => view.tool = tool,
        }
        let document = self.document_mut(doc)?;
        if view != *document.view() {
            document.set_view(view.clone());
            self.events.push(Event::ViewChanged { doc, view });
        }
        Ok(())
    }
}

/// Moves the active sheet to the position `to(current, sheets)` in output order.
fn step(
    view: &mut ViewState,
    computed: &mut crate::engine::Computed,
    to: impl Fn(usize, usize) -> usize,
) {
    let len = computed.plan.len();
    if len == 0 {
        return;
    }
    let at = view
        .active_layout
        .and_then(|l| computed.position(l, view.active_sheet))
        .unwrap_or(0);
    if let Some(head) = computed.plan.head(to(at, len)) {
        view.active_layout = Some(head.outline.id.layout);
        view.active_sheet = head.outline.id.index;
    }
}

/// The active sheet, placed.
fn active_sheet(
    view: &ViewState,
    computed: &mut crate::engine::Computed,
) -> Option<crate::engine::Placed> {
    let i = computed.position(view.active_layout?, view.active_sheet)?;
    computed.sheet(i)
}

/// The placements of the side shown of the active sheet.
fn shown_placements(view: &ViewState, sheet: &ImposedSheet) -> Vec<spork_model::Placement> {
    match view.active_side {
        Side::Front => sheet.front.placements.clone(),
        Side::Back => sheet
            .back
            .as_ref()
            .map(|b| b.placements.clone())
            .unwrap_or_default(),
    }
}

fn slot_item(sheet: &ImposedSheet, p: &spork_model::Placement) -> SelectionItem {
    SelectionItem::Slot {
        layout: sheet.id.layout,
        sheet: sheet.id.index,
        slot: p.slot,
    }
}

/// Everything of a scope, in its natural order.
fn scope_items(
    view: &ViewState,
    job: &Job,
    computed: Option<&mut crate::engine::Computed>,
    scope: SelectScope,
) -> Vec<SelectionItem> {
    match scope {
        SelectScope::Pages => job
            .pages
            .iter()
            .map(|p| SelectionItem::Page { id: p.id })
            .collect(),
        SelectScope::MarksOfLayout => view
            .active_layout
            .and_then(|id| job.layouts.iter().find(|l| l.id == id))
            .map(|l| {
                l.marks
                    .iter()
                    .map(|m| SelectionItem::Mark {
                        layout: l.id,
                        id: m.id,
                    })
                    .collect()
            })
            .unwrap_or_default(),
        SelectScope::SlotsOfSheet => {
            let Some(sheet) = computed.and_then(|c| active_sheet(view, c)) else {
                return Vec::new();
            };
            shown_placements(view, &sheet.0)
                .iter()
                .map(|p| slot_item(&sheet.0, p))
                .collect()
        }
    }
}

/// Items similar to the selection (spec `session-rpc` 7.3), ordered by sheet, side and slot.
fn similar(
    view: &ViewState,
    computed: Option<&mut crate::engine::Computed>,
    to: Similar,
) -> Vec<SelectionItem> {
    const TOLERANCE: f64 = 0.5;
    let Some(computed) = computed else {
        return Vec::new();
    };
    let Some(layout) = view.active_layout else {
        return Vec::new();
    };
    let selected: Vec<(u32, spork_model::layout::SlotKey)> = view
        .selection
        .iter()
        .filter_map(|item| match *item {
            SelectionItem::Slot {
                layout: l,
                sheet,
                slot,
            } if l == layout => Some((sheet, slot)),
            _ => None,
        })
        .collect();
    let mut out: Vec<SelectionItem> = Vec::new();
    match to {
        Similar::SamePage | Similar::Overrides => {
            let mut pages = Vec::new();
            for (sheet, slot) in &selected {
                if let Some(i) = computed.position(layout, *sheet)
                    && let Some(placed) = computed.sheet(i)
                {
                    let all = placed
                        .0
                        .front
                        .placements
                        .iter()
                        .chain(placed.0.back.iter().flat_map(|b| b.placements.iter()));
                    pages.extend(
                        all.filter(|p| p.slot == *slot)
                            .filter_map(|p| p.logical_page),
                    );
                }
            }
            for index in 0..computed.sheet_count(layout) {
                let Some(i) = computed.position(layout, index) else {
                    continue;
                };
                let Some(placed) = computed.sheet(i) else {
                    continue;
                };
                let sheet = &placed.0;
                let all = sheet
                    .front
                    .placements
                    .iter()
                    .chain(sheet.back.iter().flat_map(|b| b.placements.iter()));
                for p in all {
                    let hit = match to {
                        Similar::SamePage => p.logical_page.is_some_and(|id| pages.contains(&id)),
                        _ => p.is_override,
                    };
                    if hit {
                        out.push(SelectionItem::Slot {
                            layout,
                            sheet: index,
                            slot: p.slot,
                        });
                    }
                }
            }
        }
        Similar::SameRow | Similar::SameColumn | Similar::WithIssues => {
            let Some(placed) = active_sheet(view, computed) else {
                return Vec::new();
            };
            let sheet = &placed.0;
            let shown = shown_placements(view, sheet);
            let centres: Vec<f64> = shown
                .iter()
                .filter(|p| selected.contains(&(sheet.id.index, p.slot)))
                .map(|p| {
                    let c = p.trim_rect.center();
                    if to == Similar::SameRow { c.y } else { c.x }
                })
                .collect();
            let issues = computed.all_issues();
            for p in &shown {
                let c = p.trim_rect.center();
                let v = if to == Similar::SameRow { c.y } else { c.x };
                let hit = match to {
                    Similar::WithIssues => issues.iter().any(|i| {
                        matches!(i.location, spork_model::IssueLoc::Slot { layout: l, sheet: s, slot }
                            if l == sheet.id.layout && s == sheet.id.index && slot == p.slot)
                    }),
                    _ => centres.iter().any(|x| (x - v).abs() <= TOLERANCE),
                };
                if hit {
                    out.push(slot_item(sheet, p));
                }
            }
        }
    }
    out.sort_by_key(|item| match item {
        SelectionItem::Slot { sheet, slot, .. } => (*sheet, slot.side == Side::Back, slot.index),
        _ => (0, false, 0),
    });
    out.dedup();
    out
}

fn slice_data(job: &Job, slice: &Slice) -> Result<SliceData, SessionError> {
    Ok(match slice {
        Slice::Job => SliceData::Job {
            job: Box::new(job.clone()),
        },
        Slice::Meta => SliceData::Meta {
            meta: job.meta.clone(),
        },
        Slice::Sources => SliceData::Sources {
            sources: job.sources.iter().cloned().collect(),
        },
        Slice::Pages { start, count } => SliceData::Pages {
            total: u32::try_from(job.pages.len()).unwrap_or(u32::MAX),
            start: *start,
            pages: job
                .pages
                .iter()
                .skip(*start as usize)
                .take(*count as usize)
                .cloned()
                .collect(),
        },
        Slice::Products => SliceData::Products {
            products: job.products.iter().cloned().collect(),
        },
        Slice::Layout { id } => SliceData::Layout {
            layout: Box::new(
                job.layouts
                    .iter()
                    .find(|l| l.id == *id)
                    .cloned()
                    .ok_or_else(|| CommandError::NotFound(format!("layout {id}")))?,
            ),
        },
        Slice::Layouts => SliceData::Layouts {
            layouts: job.layouts.iter().map(|l| l.id).collect(),
        },
        _ => unreachable!("engine slices and the history are answered by the session"),
    })
}

/// The file of a source: the path relative to the job file if that file exists, else the
/// absolute path.
pub(crate) fn source_file(source: &SourceDoc, base: Option<&Path>) -> PathBuf {
    if let (Some(base), Some(rel)) = (base, &source.path_rel) {
        let candidate = base.join(rel);
        if candidate.exists() {
            return candidate;
        }
    }
    PathBuf::from(&source.path_abs)
}

/// Whether the file at `path` is the one the source remembers.
fn same_content(source: &SourceDoc, path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == source.size)
        && std::fs::File::open(path)
            .and_then(sha256_of)
            .is_ok_and(|(sha, _)| sha == source.sha256)
}

/// Whether the file is there and unchanged: size and time first, the hash only when they
/// differ from what the job remembers.
fn file_status(source: &SourceDoc, path: &Path) -> SourceStatus {
    let Ok(meta) = std::fs::metadata(path) else {
        return SourceStatus::Missing;
    };
    if !meta.is_file() {
        return SourceStatus::Missing;
    }
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .and_then(|d| i64::try_from(d.as_secs()).ok());
    if meta.len() == source.size && source.mtime.is_some() && mtime == source.mtime {
        return SourceStatus::Ok;
    }
    match std::fs::File::open(path).and_then(sha256_of) {
        Ok((sha, size)) if sha == source.sha256 && size == source.size => SourceStatus::Ok,
        Ok(_) => SourceStatus::Changed,
        Err(_) => SourceStatus::Missing,
    }
}

/// A template from a job: without its sources and pages (spec 9).
fn template_of(
    job: &Job,
    id: AssetId,
    name: String,
    parameters: Vec<TemplateParameter>,
) -> JobTemplate {
    let mut job = job.clone();
    job.sources.clear();
    job.pages.clear();
    for product in &mut job.products {
        for part in &mut product.parts {
            part.pages.clear();
        }
    }
    JobTemplate {
        schema_version: 1,
        id,
        name,
        job,
        parameters,
        input_mapping: Default::default(),
        auto_layout: false,
        preview_png: None,
    }
}

/// A template is saved only when it makes a job: with its defaults, and with every entry of each
/// choice. A binding to an object the job no longer has, or an entry that is not a whole value
/// for its field, is refused here instead of on every later use.
fn check_template(template: &JobTemplate, library: &Library) -> Result<(), SessionError> {
    let raw = |value: &Value| match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let mut tries = vec![BTreeMap::new()];
    for parameter in &template.parameters {
        for choice in &parameter.choices {
            tries.push(BTreeMap::from([(parameter.name.clone(), raw(choice))]));
        }
    }
    for values in tries {
        let mut ids = SeededIdGen::new(template.id.as_str(), b"check");
        instantiate(template, &values, &[], &mut ids, library)
            .map_err(|e| SessionError::Template(e.to_string()))?;
    }
    Ok(())
}

/// Most records of one `records` slice (spec 5.2).
const MAX_RECORDS: u32 = 1_000;

/// A path made absolute, as the analysis names the files it reads.
fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Passwords by file path as given, by absolute path.
fn absolute_passwords(passwords: &BTreeMap<String, Secret>) -> BTreeMap<PathBuf, Secret> {
    passwords
        .iter()
        .map(|(file, secret)| (absolute(Path::new(file)), secret.clone()))
        .collect()
}

/// Whether opening the file needed a password; only then the session keeps one.
fn needs_password(analysis: &SourceAnalysis) -> bool {
    analysis
        .report
        .encryption
        .as_ref()
        .is_some_and(|e| e.user_password)
}

/// Analyses files one after another; progress counts files, 1,000 steps each. A file with an
/// entry in `passwords` (by absolute path) is opened with it.
fn analyse_files(
    workers: Arc<dyn Workers>,
    files: Vec<PathBuf>,
    passwords: BTreeMap<PathBuf, Secret>,
) -> Work {
    Box::new(move |progress, cancel| {
        let total = files.len() as u64 * 1_000;
        let mut found = Vec::new();
        for (i, file) in files.into_iter().enumerate() {
            if cancel.is_cancelled() {
                return Err(task_error("cancelled", "cancelled"));
            }
            let file = absolute(&file);
            let base = i as u64 * 1_000;
            progress(base, total, "task-step-analyze");
            let password = passwords.get(&file);
            let analysis = workers.analyze(&file, password, None, &mut |done, all| {
                let part = (done.min(all) * 1_000).checked_div(all).unwrap_or(0);
                progress(base + part, total, "task-step-analyze");
            })?;
            found.push((file, analysis));
        }
        progress(total, total, "task-step-analyze");
        Ok(TaskResult::Analysed(found))
    })
}

fn export_work(workers: Arc<dyn Workers>, job: Job, export: ExportJob) -> Work {
    Box::new(move |progress, cancel| {
        progress(0, 0, "task-step-export");
        let exported = workers.export(&job, &export, cancel)?;
        Ok(TaskResult::Exported(exported))
    })
}

/// A source from an analysed file.
fn source_doc(id: SourceId, path: &Path, analysis: &SourceAnalysis) -> SourceDoc {
    let mtime = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .and_then(|d| i64::try_from(d.as_secs()).ok());
    SourceDoc {
        id,
        kind: if analysis.meta.image.is_some() {
            SourceKind::Image
        } else {
            SourceKind::Pdf
        },
        path_abs: path.display().to_string(),
        path_rel: None,
        sha256: analysis.sha256.clone(),
        size: analysis.size,
        mtime,
        page_count: u32::try_from(analysis.meta.pages.len()).unwrap_or(u32::MAX),
        fallback_dpi: None,
        password: None,
        color_info_cache_key: None,
        status: SourceStatus::Ok,
    }
}

/// A source of the job as an incoming file of a template, from its analysis.
fn input_of(source: &SourceDoc, analysis: &SourceAnalysis) -> InputFile {
    InputFile {
        name: source
            .path_abs
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&source.path_abs)
            .to_owned(),
        path: source.path_abs.clone(),
        kind: source.kind,
        sha256: source.sha256.clone(),
        size: source.size,
        mtime: source.mtime,
        pages: analysis
            .meta
            .pages
            .iter()
            .map(|page| {
                let trim = page.boxes.effective().trim.size();
                Size::new(Length::pt(trim.w), Length::pt(trim.h))
            })
            .collect(),
    }
}

/// The descriptive data of the open job stays unless a parameter of the template is bound to
/// the field: the template then writes it, even with a value equal to its own.
fn keep_meta(made: &mut JobMeta, parameters: &[TemplateParameter], old: &JobMeta) {
    // The fields a parameter writes: `/meta/<field>` of the job, or the whole of `/meta`, of
    // the job, or an empty pointer.
    let bound = |field: &str| {
        parameters
            .iter()
            .flat_map(|p| &p.bindings)
            .any(|path| path.target == EntityPath::Job && binds_meta_field(&path.pointer, field))
    };
    if !bound("name") {
        made.name.clone_from(&old.name);
    }
    if !bound("customer") {
        made.customer.clone_from(&old.customer);
    }
    if !bound("order_number") {
        made.order_number.clone_from(&old.order_number);
    }
    if !bound("notes") {
        made.notes.clone_from(&old.notes);
    }
    if !bound("due_date") {
        made.due_date.clone_from(&old.due_date);
    }
    if !bound("tags") {
        made.tags.clone_from(&old.tags);
    }
}

/// Whether a JSON pointer of the job writes the descriptive field `field`: the pointer of the
/// field itself or inside it, or one above it (`/meta`, the whole job).
fn binds_meta_field(pointer: &str, field: &str) -> bool {
    if pointer.is_empty() || pointer == "/meta" {
        return true;
    }
    pointer
        .strip_prefix("/meta/")
        .is_some_and(|rest| rest.split('/').next() == Some(field))
}

/// An analysed file for a template.
fn input_file(path: &Path, analysis: &SourceAnalysis) -> InputFile {
    let source = source_doc(SourceId(Uuid::nil()), path, analysis);
    InputFile {
        name: path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
        path: source.path_abs,
        kind: source.kind,
        sha256: source.sha256,
        size: source.size,
        mtime: source.mtime,
        pages: analysis
            .meta
            .pages
            .iter()
            .map(|page| {
                let trim = page.boxes.effective().trim.size();
                Size::new(Length::pt(trim.w), Length::pt(trim.h))
            })
            .collect(),
    }
}

/// The data file of a job: relative to the job file if there, else the absolute path.
pub(crate) fn data_file(data: &DataSource, base: Option<&Path>) -> PathBuf {
    if let (Some(base), Some(rel)) = (base, &data.path_rel) {
        let candidate = base.join(rel);
        if candidate.exists() {
            return candidate;
        }
    }
    PathBuf::from(&data.path_abs)
}

/// The records of `doc` as the engine takes them, if they were read for the data source `job`
/// names.
fn loaded(
    records: &BTreeMap<DocId, (DataSource, Arc<DataSet>)>,
    doc: DocId,
    job: &Job,
) -> Option<Arc<dyn Records>> {
    loaded_set(records, doc, job).map(|set| Arc::clone(set) as Arc<dyn Records>)
}

/// The table read for `doc`, if it was read for the data source `job` names.
fn loaded_set<'a>(
    records: &'a BTreeMap<DocId, (DataSource, Arc<DataSet>)>,
    doc: DocId,
    job: &Job,
) -> Option<&'a Arc<DataSet>> {
    records
        .get(&doc)
        .filter(|(source, _)| {
            job.data
                .as_ref()
                .is_some_and(|data| same_table(data, source))
        })
        .map(|(_, set)| set)
}

/// Whether a table read for `read` is the table of `data`: the file and how it is read. The
/// range of records (`first`, `count`) is applied when the job is computed, so a change of the
/// range keeps the table.
fn same_table(data: &DataSource, read: &DataSource) -> bool {
    data.path_abs == read.path_abs && data.path_rel == read.path_rel && data.format == read.format
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_field_a_parameter_is_bound_to_comes_from_the_template() {
        use spork_model::library::ParamKind;
        let parameter = |pointer: &str| TemplateParameter {
            name: "p".to_owned(),
            label: "p".to_owned(),
            kind: ParamKind::Text,
            default: serde_json::json!(""),
            min: None,
            max: None,
            choices: Vec::new(),
            bindings: vec![PropertyPath {
                target: EntityPath::Job,
                pointer: pointer.to_owned(),
            }],
        };
        let old = JobMeta {
            name: "Mein Auftrag".to_owned(),
            customer: "Kundin".to_owned(),
            tags: vec!["eilig".to_owned()],
            ..JobMeta::default()
        };
        // The template writes the customer, even where its value equals the template's own.
        let mut made = JobMeta {
            name: "Vorlage".to_owned(),
            ..JobMeta::default()
        };
        keep_meta(&mut made, &[parameter("/meta/customer")], &old);
        assert_eq!(made.name, "Mein Auftrag");
        assert_eq!(made.customer, "");
        assert_eq!(made.tags, ["eilig"]);
        // A pointer into a tag, the whole of the meta data and an empty pointer bind as well.
        assert!(binds_meta_field("/meta/tags/0", "tags"));
        assert!(!binds_meta_field("/meta/tags/0", "notes"));
        assert!(binds_meta_field("/meta", "notes"));
        assert!(binds_meta_field("", "notes"));
        assert!(!binds_meta_field("/meta/customers", "customer"));
        assert!(!binds_meta_field("/output/media", "name"));
    }

    #[test]
    fn closing_a_document_forgets_its_session_passwords_and_only_those() {
        let mut s = Session::new(Arc::new(Library::builtin()), Identity::default());
        let open = |s: &mut Session| {
            let Response::Opened { doc, .. } = s
                .handle(Request::New {
                    name: String::new(),
                })
                .unwrap()
            else {
                panic!("not opened");
            };
            doc
        };
        let (a, b) = (open(&mut s), open(&mut s));
        let source = SourceId(Uuid::from_u128(1));
        s.secrets
            .insert((a, source, "x".repeat(64)), Secret::new("eins"));
        s.secrets
            .insert((b, source, "x".repeat(64)), Secret::new("zwei"));
        s.handle(Request::Close {
            doc: a,
            discard: true,
        })
        .unwrap();
        assert_eq!(s.secrets.len(), 1);
        assert_eq!(s.secrets[&(b, source, "x".repeat(64))].expose(), "zwei");
    }
}
