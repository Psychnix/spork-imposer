// SPDX-License-Identifier: GPL-3.0-or-later

//! What the app knows of the session: open documents, view states, settings, slices and tasks
//! (spec `shell.md` 13). Events and answers change it; panels only read it.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use spork_model::layout::DuplexOffset;
use spork_model::marks::FoldScheme;
use spork_model::{Asset, AssetId, AssetKind, AssetRef};
use spork_session::{
    AssetInfo, DocId, DocumentInfo, Event, LibraryLayer, LibraryProblem, Request, Response,
    RpcError, Settings, Slice, SliceData, TaskId, TaskSpec, TeamLibraryStatus, TemplateInfo,
    UserLibraryStatus, ViewState,
};

use super::connection::Callback;
use super::store::{SliceState, SliceStore};
use super::tasks::TaskStore;

/// Something the user should be told, shown as a toast (`shell.md` 9.2).
#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    /// A request failed; the text is `session-error-<code>`.
    Error(RpcError),
    /// Something went through; the text is in the language of the interface already.
    Info(String),
}

/// The first sheet of a suggestion as the session laid it out (`preview_suggestion`, PC8).
#[derive(Clone, Debug, PartialEq)]
pub enum SuggestionPreview {
    /// Asked for; no answer yet.
    Asked,
    /// The sheet.
    Sheet(Box<spork_model::imposed::ImposedSheet>),
    /// The session could not lay it out.
    Failed,
}

/// How an action of the template gallery or of the page "Vorlage speichern" went
/// (`panels-core.md` 7.4, 7.5), by the number the panel gave it.
#[derive(Clone, Debug, PartialEq)]
pub enum TemplateRun {
    /// The task that makes the new job is running (`new_from_template`); the task store follows
    /// it.
    Started(TaskId),
    /// The template was applied to the job, or saved: the path of the file when it was saved.
    Done(Option<String>),
    /// The session refused.
    Failed(RpcError),
}

/// What hears of the outcome of a transaction.
/// How a transaction ended: with the revision the last answer named (`done`), or refused.
pub(super) type Finish = Box<dyn FnOnce(&mut State, Result<Option<u64>, RpcError>) + Send>;

/// Requests of one transaction still to be sent, see [`State::transact`].
pub(super) struct Transaction {
    pub(super) doc: DocId,
    pub(super) requests: Vec<Request>,
    /// Whether the session has accepted the `begin_tx`.
    pub(super) open: bool,
    pub(super) finish: Finish,
}

impl std::fmt::Debug for Transaction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Transaction")
            .field("doc", &self.doc)
            .field("requests", &self.requests)
            .field("open", &self.open)
            .finish_non_exhaustive()
    }
}

/// The folders of the library as the session reports them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryFolders {
    /// The user's folder.
    pub user: Option<UserLibraryStatus>,
    /// The team folders, lowest first.
    pub teams: Vec<TeamLibraryStatus>,
    /// Files that could not be loaded.
    pub problems: Vec<LibraryProblem>,
}

/// Everything the session told the app.
#[derive(Debug, Default)]
pub struct State {
    /// Documents with an open transaction, as far as the requests of the app tell.
    pub(super) open_transactions: HashSet<DocId>,
    /// Open documents, in tab order.
    pub documents: Vec<DocumentInfo>,
    /// View state of each document (selection, active sheet, tool).
    pub views: HashMap<DocId, ViewState>,
    /// Number of sheets of each document, from `imposed_changed`.
    pub sheets: HashMap<DocId, u32>,
    /// The program settings.
    pub settings: Settings,
    /// Counts `settings_changed`; windows compare it to know when to apply them again.
    pub settings_generation: u64,
    /// Counts `library_changed`; the palette and panels compare it to refresh their lists.
    pub library_generation: u64,
    /// Assets of the library by kind, as far as a panel asked for them (`list_assets`); a
    /// `library_changed` empties it so the next look asks again.
    pub assets: HashMap<AssetKind, Vec<AssetInfo>>,
    /// The kinds whose list is on its way.
    pub(super) assets_requested: HashSet<AssetKind>,
    /// Fold schemes of the library by id, as far as a panel asked for them (`get_asset`); `None`
    /// is one the session could not give. A `library_changed` empties it.
    pub fold_schemes: HashMap<AssetId, Option<FoldScheme>>,
    /// The fold schemes that are on their way.
    pub(super) fold_schemes_requested: HashSet<AssetId>,
    /// Assets of the library with the layer they come from, as far as a panel asked for them
    /// (`get_asset`); `None` is one the session could not give. A `library_changed` empties it.
    pub asset_details: HashMap<AssetRef, Option<(Asset, LibraryLayer)>>,
    /// The assets that are on their way.
    pub(super) asset_details_requested: HashSet<AssetRef>,
    /// How the saves of the library editor ended, by the number the editor gave them: `true`
    /// when the session saved the asset.
    pub library_saves: BTreeMap<u64, bool>,
    /// The error code of the refused saves, by the same number.
    pub library_save_errors: BTreeMap<u64, String>,
    /// The folders of the library (`library_status`), once a panel asked for them; a
    /// `library_changed` or new team folders empty it.
    pub library_folders: Option<LibraryFolders>,
    /// `library_status` is on its way.
    pub(super) library_folders_requested: bool,
    /// The answers to `calibrate_registration` by the number the panel gave the calculation:
    /// the correction and the residual in millimetres, or the refusal.
    pub calibrations: BTreeMap<(DocId, u64), Result<(DuplexOffset, f64), RpcError>>,
    /// Corrections saved in a press that the shell has not told about yet.
    pub(crate) press_saves: Vec<PressSaved>,
    /// The templates of the library (`list_templates`), once a panel asked for them; a
    /// `library_changed` empties it so the next look asks again.
    pub templates: Option<Vec<TemplateInfo>>,
    /// The list of templates is on its way.
    pub(super) templates_requested: bool,
    /// How the actions of the template gallery and of the page "Vorlage speichern" went.
    pub template_runs: BTreeMap<u64, TemplateRun>,
    /// The steps of the quick start the session has answered, under the number the panel gave
    /// each, with the revision each was committed at (`None` for a step without one).
    pub committed: BTreeMap<u64, Option<u64>>,
    /// The steps of the quick start the session refused or that were cancelled, under the
    /// number the panel gave each.
    pub failed_steps: BTreeSet<u64>,
    /// Documents whose job a template replaced since the shell last looked: their shared
    /// parameters name objects that are gone.
    pub replaced_jobs: Vec<DocId>,
    /// The sheets of suggestions the panel "Layout suggestions" asked for
    /// (`preview_suggestion`), by document, id of the suggested layouts and place in the list.
    pub suggestion_previews: BTreeMap<(DocId, spork_model::LayoutId, usize), SuggestionPreview>,
    /// Background tasks.
    pub tasks: TaskStore,
    /// Failed requests waiting to become toasts.
    pub notices: VecDeque<Notice>,
    /// Documents opened since the app last looked (it switches workspace for them).
    pub opened: Vec<DocId>,
    /// Documents the app made for the quick start: they stay in the start workspace, where the
    /// quick start is, until it is done.
    pub start_docs: Vec<DocId>,
    /// Documents the session closed since the app last looked: what is kept per document
    /// outside this state is dropped by them.
    pub closed: Vec<DocId>,
    /// Tasks that wait for a document the app asked for (`new`): started in the next frame.
    pub queued_tasks: Vec<TaskSpec>,
    /// The data source each `open_data` task read, as the job named it when the task started:
    /// a failure belongs to that source only.
    pub data_reads: BTreeMap<TaskId, spork_model::DataSource>,
    pub(super) stores: HashMap<DocId, SliceStore>,
    pub(super) documents_stale: bool,
    pub(super) documents_in_flight: bool,
    pub(super) tasks_stale: bool,
    pub(super) tasks_in_flight: bool,
    pub(super) views_wanted: Vec<DocId>,
    /// Requests an answer calls for; the connection sends them in its next [`pump`].
    ///
    /// [`pump`]: super::Connection::pump
    pub(super) followups: Vec<Request>,
    /// Chains an answer calls for (a transaction): the connection sends the first request and the
    /// others once the session has accepted it.
    pub(super) chains: Vec<Vec<Request>>,
    /// Transactions an answer calls for whose outcome the caller wants to hear of.
    pub(super) transactions: Vec<Transaction>,
    pub(super) views_requested: HashSet<DocId>,
    /// Requests an answer calls for that want to hear their own answer.
    pub(super) asks: Vec<Ask>,
}

/// A request an answer calls for, with what takes its answer.
pub(super) struct Ask {
    pub(super) request: Request,
    pub(super) then: Callback,
}

impl std::fmt::Debug for Ask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ask")
            .field("request", &self.request)
            .finish_non_exhaustive()
    }
}

/// A correction saved in a press.
#[derive(Clone, Debug)]
pub(crate) struct PressSaved {
    /// The press as it was, for "Undo".
    pub previous: Box<Asset>,
    /// The layer it came from.
    pub layer: LibraryLayer,
    /// The job holds its own copy of the press.
    pub job_copy: bool,
}

impl State {
    /// Whether a transaction of the document is open.
    #[must_use]
    pub fn in_transaction(&self, doc: DocId) -> bool {
        self.open_transactions.contains(&doc)
    }

    /// Asks for `request` once the answer that called for it is dealt with. A failure of the
    /// request becomes a toast.
    pub fn follow_with(&mut self, request: Request) {
        self.followups.push(request);
    }

    /// [`Self::follow_with`] for a request whose answer is needed: `then` gets it.
    pub fn follow_then(
        &mut self,
        request: Request,
        then: impl FnOnce(&mut State, Result<Response, RpcError>) + Send + 'static,
    ) {
        self.asks.push(Ask {
            request,
            then: Box::new(then),
        });
    }

    /// Asks for `requests` as a chain once the answer that called for it is dealt with: the first
    /// is a `begin_tx` and the others follow only if the session accepts it (a refusal, such as
    /// another gesture's open transaction, drops them and is reported).
    pub fn chain_with(&mut self, requests: Vec<Request>) {
        self.chains.push(requests);
    }

    /// Asks for `requests` one after the other once the answer that called for it is dealt with:
    /// the first is a `begin_tx` of `doc`, the last a `commit_tx`. Each is sent only once the
    /// session has accepted the one before; `finish` hears `Ok` once the commit is accepted, or
    /// the first refusal. A refusal after the transaction was opened cancels it.
    pub fn transact(
        &mut self,
        doc: DocId,
        requests: Vec<Request>,
        finish: impl FnOnce(&mut State, Result<Option<u64>, RpcError>) + Send + 'static,
    ) {
        self.transactions.push(Transaction {
            doc,
            requests,
            open: false,
            finish: Box::new(finish),
        });
    }

    /// The slice store of `doc`, made on first use.
    pub fn store(&mut self, doc: DocId) -> &mut SliceStore {
        self.stores.entry(doc).or_default()
    }

    /// The slice store of `doc`, if one exists.
    #[must_use]
    pub fn store_of(&self, doc: DocId) -> Option<&SliceStore> {
        self.stores.get(&doc)
    }

    /// The document with this number.
    #[must_use]
    pub fn document(&self, doc: DocId) -> Option<&DocumentInfo> {
        self.documents.iter().find(|d| d.doc == doc)
    }

    /// The view state of `doc`.
    #[must_use]
    pub fn view(&self, doc: DocId) -> Option<&ViewState> {
        self.views.get(&doc)
    }

    /// The assets of a kind: the list when it is there; else `None`, and the kind is marked as
    /// wanted (the caller of [`State::want_assets`] sends the request).
    #[must_use]
    pub fn assets_of(&self, kind: AssetKind) -> Option<&[AssetInfo]> {
        self.assets.get(&kind).map(Vec::as_slice)
    }

    /// Whether the list of `kind` has to be asked for; marks it as on its way.
    pub fn want_assets(&mut self, kind: AssetKind) -> bool {
        !self.assets.contains_key(&kind) && self.assets_requested.insert(kind)
    }

    /// The answer to `list_assets`.
    pub fn set_assets(&mut self, kind: AssetKind, items: Vec<AssetInfo>) {
        self.assets_requested.remove(&kind);
        self.assets.insert(kind, items);
    }

    /// The fold scheme `id`: `None` while it is not there, `Some(None)` when the session could
    /// not give it.
    #[must_use]
    pub fn fold_scheme(&self, id: &AssetId) -> Option<Option<&FoldScheme>> {
        self.fold_schemes.get(id).map(Option::as_ref)
    }

    /// Whether the fold scheme `id` has to be asked for; marks it as on its way.
    pub fn want_fold_scheme(&mut self, id: &AssetId) -> bool {
        !self.fold_schemes.contains_key(id) && self.fold_schemes_requested.insert(id.clone())
    }

    /// The answer to `get_asset` for a fold scheme (`None` for a failure).
    pub fn set_fold_scheme(&mut self, id: AssetId, scheme: Option<FoldScheme>) {
        self.fold_schemes_requested.remove(&id);
        self.fold_schemes.insert(id, scheme);
    }

    /// The asset `reference` from the highest layer that has it: `None` while it is not there,
    /// `Some(None)` when the session could not give it.
    #[must_use]
    pub fn asset(&self, reference: &AssetRef) -> Option<Option<&(Asset, LibraryLayer)>> {
        self.asset_details.get(reference).map(Option::as_ref)
    }

    /// Whether the asset `reference` has to be asked for; marks it as on its way.
    pub fn want_asset(&mut self, reference: &AssetRef) -> bool {
        !self.asset_details.contains_key(reference)
            && self.asset_details_requested.insert(reference.clone())
    }

    /// The answer to `get_asset` (`None` for a failure).
    pub fn set_asset(&mut self, reference: AssetRef, asset: Option<(Asset, LibraryLayer)>) {
        self.asset_details_requested.remove(&reference);
        self.asset_details.insert(reference, asset);
    }

    /// How the save `ticket` of the library editor ended; `None` while it is on its way.
    #[must_use]
    pub fn save_outcome(&self, ticket: u64) -> Option<bool> {
        self.library_saves.get(&ticket).copied()
    }

    /// Whether the folders of the library have to be asked for; marks them as on their way.
    /// With `again` they are asked for also when they are known.
    pub fn want_library_folders(&mut self, again: bool) -> bool {
        if (self.library_folders.is_some() && !again) || self.library_folders_requested {
            return false;
        }
        self.library_folders_requested = true;
        true
    }

    /// The answer to `library_status` or `reload_library`.
    pub fn set_library_folders(&mut self, folders: Option<LibraryFolders>) {
        self.library_folders_requested = false;
        if folders.is_some() {
            self.library_folders = folders;
        }
    }

    /// The library changed: the lists and assets are asked for again when they are looked at.
    pub fn forget_library(&mut self) {
        self.library_generation += 1;
        self.library_folders = None;
        self.library_folders_requested = false;
        self.assets.clear();
        self.assets_requested.clear();
        self.fold_schemes.clear();
        self.fold_schemes_requested.clear();
        self.asset_details.clear();
        self.asset_details_requested.clear();
        self.templates = None;
        self.templates_requested = false;
    }

    /// Whether the list of templates has to be asked for; marks it as on its way.
    pub fn want_templates(&mut self) -> bool {
        if self.templates.is_some() || self.templates_requested {
            return false;
        }
        self.templates_requested = true;
        true
    }

    /// The answer to `list_templates` (an empty list when it failed: the failure is reported, and
    /// a change of the library asks again).
    pub fn set_templates(&mut self, items: Vec<TemplateInfo>) {
        self.templates_requested = false;
        self.templates = Some(items);
    }

    /// Records a message for the toast area.
    pub fn tell(&mut self, text: String) {
        self.notices.push_back(Notice::Info(text));
    }

    /// Records a failed request for the toast area.
    pub fn report(&mut self, error: RpcError) {
        self.notices.push_back(Notice::Error(error));
    }

    /// The new list of documents (answer to `list_documents`).
    pub(super) fn set_documents(&mut self, documents: Vec<DocumentInfo>) {
        for info in &documents {
            if !self.views.contains_key(&info.doc) && self.views_requested.insert(info.doc) {
                self.views_wanted.push(info.doc);
            }
        }
        self.documents = documents;
    }

    /// A task was started: an `open_data` task keeps the data source the job names now. Only a
    /// fresh copy of the job tells it: after a change of the source the copy the app holds is the
    /// old one until it is fetched again, and the read is then left without a source (it counts
    /// for whatever source is set, as before this record existed).
    pub(super) fn task_started(&mut self, task: TaskId, spec: &TaskSpec) {
        let TaskSpec::OpenData { doc } = spec else {
            return;
        };
        let data = self
            .stores
            .get(doc)
            .and_then(|store| store.get(&Slice::Job))
            .filter(|entry| entry.state == SliceState::Fresh)
            .and_then(|entry| match entry.data.as_ref()? {
                SliceData::Job { job } => job.data.clone(),
                _ => None,
            });
        if let Some(data) = data {
            self.data_reads.insert(task, data);
        }
    }

    /// Applies an event of the session.
    pub(super) fn on_event(&mut self, event: Event) {
        match event {
            Event::JobChanged {
                doc,
                revision,
                changes,
                ..
            } => {
                self.store(doc).job_changed(revision, &changes);
                self.documents_stale = true;
            }
            Event::ImposedChanged {
                doc,
                revision,
                layouts,
                sheets,
            } => {
                self.store(doc).imposed_changed(revision, &layouts);
                self.sheets.insert(doc, sheets);
            }
            Event::ViewChanged { doc, view } => {
                self.views.insert(doc, view);
            }
            Event::DocumentOpened { doc } => {
                self.opened.push(doc);
                self.documents_stale = true;
                self.tasks_stale = true;
                if self.views_requested.insert(doc) {
                    self.views_wanted.push(doc);
                }
            }
            Event::DocumentSaved { .. } => self.documents_stale = true,
            Event::DocumentClosed { doc } => {
                self.closed.push(doc);
                self.stores.remove(&doc);
                self.views.remove(&doc);
                self.sheets.remove(&doc);
                self.views_requested.remove(&doc);
                self.opened.retain(|d| *d != doc);
                self.start_docs.retain(|d| *d != doc);
                self.suggestion_previews.retain(|(d, _, _), _| *d != doc);
                self.documents_stale = true;
            }
            Event::LibraryChanged { .. } => self.forget_library(),
            Event::SettingsChanged { settings } => {
                if settings.team_libraries != self.settings.team_libraries {
                    // Folders, order and write protection change what the lists say (which
                    // layer wins, whether an asset can be written), even with the same content.
                    self.forget_library();
                }
                if settings.severity_overrides != self.settings.severity_overrides {
                    for store in self.stores.values_mut() {
                        store.overrides_changed();
                    }
                }
                self.settings = *settings;
                self.settings_generation += 1;
            }
            Event::TaskProgress {
                task,
                done,
                total,
                step,
            } => self.tasks.progress(task, done, total, &step),
            Event::TaskFinished { task, outcome } => {
                // The records of the data source are those of the table that was just read
                // (or that could not be).
                let opened = self
                    .tasks
                    .get(task)
                    .filter(|t| t.kind == "open_data")
                    .and_then(|t| t.doc);
                self.tasks.finished(task, outcome);
                if let Some(store) = opened.and_then(|doc| self.stores.get_mut(&doc)) {
                    store.refresh_records();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use spork_model::data::{DataFormat, DataSource};
    use spork_session::Changes;

    use super::*;

    fn job_with(data: &DataSource) -> SliceData {
        let mut job = spork_model::Job::new(spork_model::JobId(uuid::Uuid::nil()));
        job.data = Some(data.clone());
        SliceData::Job { job: Box::new(job) }
    }

    #[test]
    fn a_read_started_before_the_changed_job_arrived_is_left_without_a_source() {
        let doc = DocId(1);
        let old = DataSource::new("a.csv", DataFormat::delimited());
        let mut state = State::default();
        let store = state.store(doc);
        store.want(&Slice::Job, Instant::now());
        store.apply(&Slice::Job, Ok((1, job_with(&old))));
        state.task_started(TaskId(1), &TaskSpec::OpenData { doc });
        assert_eq!(state.data_reads.get(&TaskId(1)), Some(&old));

        // The source was changed: the job the app holds is the old one until fetched again.
        let changes = Changes {
            meta: true,
            ..Changes::default()
        };
        state.store(doc).job_changed(2, &changes);
        state.task_started(TaskId(2), &TaskSpec::OpenData { doc });
        assert_eq!(state.data_reads.get(&TaskId(2)), None);
    }
}
