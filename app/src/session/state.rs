// SPDX-License-Identifier: GPL-3.0-or-later

//! What the app knows of the session: open documents, view states, settings, slices and tasks
//! (spec `shell.md` 13). Events and answers change it; panels only read it.

use std::collections::{HashMap, HashSet, VecDeque};

use spork_model::AssetKind;
use spork_session::{
    AssetInfo, DocId, DocumentInfo, Event, Request, RpcError, Settings, ViewState,
};

use super::store::SliceStore;
use super::tasks::TaskStore;

/// Something the user should be told, shown as a toast (`shell.md` 9.2).
#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    /// A request failed; the text is `session-error-<code>`.
    Error(RpcError),
}

/// Everything the session told the app.
#[derive(Debug, Default)]
pub struct State {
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
    /// Background tasks.
    pub tasks: TaskStore,
    /// Failed requests waiting to become toasts.
    pub notices: VecDeque<Notice>,
    /// Documents opened since the app last looked (it switches workspace for them).
    pub opened: Vec<DocId>,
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
    pub(super) views_requested: HashSet<DocId>,
}

impl State {
    /// Asks for `request` once the answer that called for it is dealt with. A failure of the
    /// request becomes a toast.
    pub fn follow_with(&mut self, request: Request) {
        self.followups.push(request);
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
                self.stores.remove(&doc);
                self.views.remove(&doc);
                self.sheets.remove(&doc);
                self.views_requested.remove(&doc);
                self.opened.retain(|d| *d != doc);
                self.documents_stale = true;
            }
            Event::LibraryChanged { .. } => {
                self.library_generation += 1;
                self.assets.clear();
                self.assets_requested.clear();
            }
            Event::SettingsChanged { settings } => {
                self.settings = *settings;
                self.settings_generation += 1;
            }
            Event::TaskProgress {
                task,
                done,
                total,
                step,
            } => self.tasks.progress(task, done, total, &step),
            Event::TaskFinished { task, outcome } => self.tasks.finished(task, outcome),
        }
    }
}
