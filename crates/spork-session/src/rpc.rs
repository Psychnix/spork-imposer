// SPDX-License-Identifier: GPL-3.0-or-later

//! Requests, responses and events of the session, independent of the transport (ADR-0015).
//! The app calls [`crate::Session::handle`] in-process; socket and REST adapters serialize the
//! same types as JSON.

use serde::{Deserialize, Serialize};
use spork_model::job::JobMeta;
use spork_model::layout::Layout;
use spork_model::{Issue, JobId, LayoutId, LogicalPage, Product, SourceDoc};

use crate::changes::Changes;
use crate::command::{Command, Label};
use crate::document::DocId;
use crate::history::HistoryItem;
use crate::lock::LockInfo;
use crate::view::ViewState;

/// A request to the session.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Request {
    /// Lists the open documents.
    ListDocuments,
    /// Creates an empty job.
    New {
        /// Job name.
        name: String,
    },
    /// Opens a job file.
    Open {
        /// Path.
        path: String,
        /// Open without lock.
        #[serde(default)]
        read_only: bool,
        /// Remove a stale lock first.
        #[serde(default)]
        take_over_lock: bool,
    },
    /// Saves a document to its file.
    Save {
        /// Document.
        doc: DocId,
        /// Overwrite a file changed by another program.
        #[serde(default)]
        force: bool,
    },
    /// Saves a document to a new file.
    SaveAs {
        /// Document.
        doc: DocId,
        /// New path.
        path: String,
    },
    /// Closes a document.
    Close {
        /// Document.
        doc: DocId,
        /// Close even with unsaved changes.
        #[serde(default)]
        discard: bool,
    },
    /// Applies a command.
    Dispatch {
        /// Document.
        doc: DocId,
        /// Command.
        command: Command,
    },
    /// Starts a gesture.
    BeginTx {
        /// Document.
        doc: DocId,
        /// History text; the last command's text if missing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<Label>,
    },
    /// Ends a gesture as one undo step.
    CommitTx {
        /// Document.
        doc: DocId,
    },
    /// Cancels a gesture.
    CancelTx {
        /// Document.
        doc: DocId,
    },
    /// Changes the values of the newest step.
    ReplaceLast {
        /// Document.
        doc: DocId,
        /// Commands of the step.
        commands: Vec<Command>,
    },
    /// One step back.
    Undo {
        /// Document.
        doc: DocId,
    },
    /// One step forward.
    Redo {
        /// Document.
        doc: DocId,
    },
    /// Jumps to a position of the history.
    GotoHistory {
        /// Document.
        doc: DocId,
        /// Position, 0 before the first step.
        position: usize,
    },
    /// Returns the history.
    GetHistory {
        /// Document.
        doc: DocId,
    },
    /// Returns a slice of the job.
    GetSlice {
        /// Document.
        doc: DocId,
        /// Which slice.
        slice: Slice,
    },
    /// Checks the job structurally.
    Validate {
        /// Document.
        doc: DocId,
    },
    /// Returns the view state.
    GetView {
        /// Document.
        doc: DocId,
    },
    /// Replaces the view state.
    SetView {
        /// Document.
        doc: DocId,
        /// New state.
        view: ViewState,
    },
}

/// A part of the job that the user interface subscribes to (plan 3.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Slice {
    /// The whole job (small jobs, tests, export).
    Job,
    /// Descriptive data.
    Meta,
    /// Sources.
    Sources,
    /// A range of the page pool.
    Pages {
        /// First index.
        start: u32,
        /// Most pages.
        count: u32,
    },
    /// Products and parts.
    Products,
    /// One layout.
    Layout {
        /// Layout.
        id: LayoutId,
    },
}

/// Content of a slice.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SliceData {
    /// The whole job.
    Job {
        /// Job.
        job: Box<spork_model::Job>,
    },
    /// Descriptive data.
    Meta {
        /// Data.
        meta: JobMeta,
    },
    /// Sources.
    Sources {
        /// Sources.
        sources: Vec<SourceDoc>,
    },
    /// Pages.
    Pages {
        /// Pages in the pool.
        total: u32,
        /// Index of the first returned page.
        start: u32,
        /// The pages.
        pages: Vec<LogicalPage>,
    },
    /// Products.
    Products {
        /// Products.
        products: Vec<Product>,
    },
    /// A layout.
    Layout {
        /// Layout.
        layout: Box<Layout>,
    },
}

/// An open document as listed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentInfo {
    /// Document.
    pub doc: DocId,
    /// Job id.
    pub job_id: JobId,
    /// Job name.
    pub name: String,
    /// File, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Unsaved changes.
    pub dirty: bool,
    /// Opened read-only.
    pub read_only: bool,
    /// Current revision.
    pub revision: u64,
}

/// The answer to a request.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Response {
    /// Open documents.
    Documents {
        /// Documents.
        documents: Vec<DocumentInfo>,
    },
    /// A document was created or opened.
    Opened {
        /// Document.
        doc: DocId,
        /// Revision.
        revision: u64,
        /// Format version of the file, if migrated.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        migrated_from: Option<u32>,
        /// Opened without lock.
        read_only: bool,
        /// Findings of the structural check.
        issues: Vec<Issue>,
    },
    /// Saved; findings about presets.
    Saved {
        /// Path.
        path: String,
        /// Findings.
        issues: Vec<Issue>,
    },
    /// Done; the revision after the request.
    Done {
        /// Revision.
        revision: u64,
    },
    /// The history.
    History {
        /// Steps, oldest first.
        items: Vec<HistoryItem>,
        /// Current position.
        cursor: usize,
        /// Steps dropped because of the limits.
        dropped: usize,
    },
    /// A slice.
    Slice {
        /// Revision the slice belongs to.
        revision: u64,
        /// Content.
        data: SliceData,
    },
    /// Findings.
    Issues {
        /// Revision.
        revision: u64,
        /// Findings.
        issues: Vec<Issue>,
    },
    /// The view state.
    View {
        /// State.
        view: ViewState,
    },
    /// Closed.
    Closed,
}

/// Something that happened, for all subscribers (all windows, remote clients).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// The job changed.
    JobChanged {
        /// Document.
        doc: DocId,
        /// Job id.
        job_id: JobId,
        /// New revision.
        revision: u64,
        /// What changed.
        changes: Changes,
    },
    /// The view state changed.
    ViewChanged {
        /// Document.
        doc: DocId,
        /// New state.
        view: ViewState,
    },
    /// A document was opened or created.
    DocumentOpened {
        /// Document.
        doc: DocId,
    },
    /// A document was saved.
    DocumentSaved {
        /// Document.
        doc: DocId,
        /// Path.
        path: String,
    },
    /// A document was closed.
    DocumentClosed {
        /// Document.
        doc: DocId,
    },
}

/// A failed request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RpcError {
    /// Stable code (`session-error-<code>` in Fluent).
    pub code: String,
    /// Technical details (English).
    pub message: String,
    /// Holder of the lock, for code `locked`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holder: Option<LockInfo>,
}
