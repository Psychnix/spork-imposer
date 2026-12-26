// SPDX-License-Identifier: GPL-3.0-or-later

//! Requests, responses and events of the session, independent of the transport (ADR-0015).
//! The app calls [`crate::Session::handle`] in-process; socket and REST adapters serialize the
//! same types as JSON.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use spork_library::Layer;
use spork_model::analysis::{PreflightReport, SourceMeta};
use spork_model::imposed::{CutPlan, GangPlan, SigInfo, SpineInfo};
use spork_model::job::JobMeta;
use spork_model::job::SourceStatus;
use spork_model::layout::{DuplexOffset, Layout, SlotKey};
use spork_model::library::TemplateParameter;
use spork_model::{
    Asset, AssetId, AssetKind, AssetRef, ImposedSheet, Issue, JobId, JobStats, LayoutId,
    LogicalPage, PageId, Product, SourceDoc, SourceId,
};

use crate::changes::Changes;
use crate::command::{Command, Label};
use crate::document::DocId;
use crate::engine::{PageLocations, SheetSummary};
use crate::history::HistoryItem;
use crate::links::SourceCandidate;
use crate::lock::LockInfo;
use crate::recovery::RecoveryItem;
use crate::settings::Settings;
use crate::tasks::{TaskId, TaskInfo, TaskOutcome, TaskSpec};
use crate::view::{ViewChange, ViewState};

/// A request to the session.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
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
        /// Folder a `.sporkpack` file is unpacked into; it must be missing or empty. Without
        /// one, a folder next to the package is used. Ignored for job files.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unpack_to: Option<String>,
    },
    /// Writes the recovery file of a document (spec 10a); the document stays as it is.
    WriteRecovery {
        /// Document.
        doc: DocId,
        /// Unix seconds, from the app.
        now: i64,
    },
    /// Lists the recovery files.
    ListRecovery,
    /// Opens the content of a recovery file as an unsaved document.
    OpenRecovery {
        /// Entry of `list_recovery`.
        entry: String,
    },
    /// Removes a recovery file.
    DiscardRecovery {
        /// Entry of `list_recovery`.
        entry: String,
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
        /// Fails with `stale` unless the document is at this revision (spec 4.1).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        if_revision: Option<u64>,
    },
    /// Starts a gesture.
    BeginTx {
        /// Document.
        doc: DocId,
        /// History text; the last command's text if missing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<Label>,
        /// Fails with `stale` unless the document is at this revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        if_revision: Option<u64>,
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
        /// Name of the step in the history; without one, the name of the last command.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<Label>,
        /// Fails with `stale` unless the document is at this revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        if_revision: Option<u64>,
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
    /// Puts pages on slots of a sheet: the pages in order onto the targets in order, in one
    /// step of the history (spec `canvas` 9). Pages left over are ignored. Fails with
    /// `assign-impossible` for gang forms, tiles, variable data and slots that show no page.
    AssignPages {
        /// Document.
        doc: DocId,
        /// Layout.
        layout: LayoutId,
        /// Sheet index in the layout.
        sheet: u32,
        /// Pages in drop order.
        pages: Vec<PageId>,
        /// Target slots in selection order.
        targets: Vec<SlotKey>,
        /// Fails with `stale` unless the document is at this revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        if_revision: Option<u64>,
    },
    /// Swaps what two slots of a sheet show, in one step of the history (spec `canvas` 9).
    SwapSlots {
        /// Document.
        doc: DocId,
        /// Layout.
        layout: LayoutId,
        /// Sheet index in the layout.
        sheet: u32,
        /// One slot.
        a: SlotKey,
        /// The other slot.
        b: SlotKey,
        /// Fails with `stale` unless the document is at this revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        if_revision: Option<u64>,
    },
    /// The first sheet a suggestion of the auto-planning would give (`panels-core` 1.3 PC8): the
    /// suggestion is applied to a copy of the job and only the new layout is imposed. The
    /// document does not change. Fails with `no-such-sheet` when the layout gets no sheet.
    PreviewSuggestion {
        /// Document.
        doc: DocId,
        /// The suggestion.
        suggestion: Box<spork_model::suggest::Suggestion>,
    },
    /// Replaces a layout by one layout per trimmed size of its pages, in one step of the history
    /// (`panels-core` 1.3 PC1): the first keeps the layout's identity and place, the others
    /// follow right behind it. Each takes the pages of its size by a `page_size` rule. Fails
    /// with `nothing-to-split` when the pages have a single size.
    SplitLayoutBySize {
        /// Document.
        doc: DocId,
        /// Layout.
        layout: LayoutId,
        /// Fails with `stale` unless the document is at this revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        if_revision: Option<u64>,
    },
    /// Asks where logical pages sit on the sheets (spec 5.2): one request for all pages in
    /// view. Pages that no layout places get an empty list.
    LocatePages {
        /// Document.
        doc: DocId,
        /// Pages.
        pages: Vec<PageId>,
    },
    /// Computes the correction of the back of a duplex layout from the readings taken on its
    /// printed registration test sheet (spec 4.9). Changes nothing; applying the result is
    /// a `set_property` of `/sheet/back_registration` on the layout. Errors: `no-press`,
    /// `no-sheet`, `test-sheet-too-small`, `too-few-readings`, `degenerate`.
    CalibrateRegistration {
        /// Document.
        doc: DocId,
        /// Layout the test sheet was printed for.
        layout: LayoutId,
        /// What was read at the measuring points; points left out count as not read.
        readings: Vec<crate::RegistrationReading>,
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
    /// Replaces the view state; for restoring it.
    SetView {
        /// Document.
        doc: DocId,
        /// New state.
        view: ViewState,
    },
    /// Changes the view state by one step (spec 7.2).
    UpdateView {
        /// Document.
        doc: DocId,
        /// The change.
        change: ViewChange,
    },
    /// Checks whether the files of the sources are still there and unchanged (spec 3).
    CheckSources {
        /// Document.
        doc: DocId,
    },
    /// Looks for the files of missing and changed sources under a folder (`files.md` A6).
    FindSources {
        /// Document.
        doc: DocId,
        /// Folder.
        dir: String,
    },
    /// Assets of a kind in every layer (spec 9).
    ListAssets {
        /// Kind.
        kind: AssetKind,
        /// Only assets whose id or name contains this text, case ignored.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        query: Option<String>,
        /// Only this layer.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layer: Option<LibraryLayer>,
    },
    /// One asset, from the highest layer that has it.
    GetAsset {
        /// Asset.
        reference: AssetRef,
    },
    /// Saves an asset into the team or user layer.
    SaveAsset {
        /// Asset.
        asset: Box<Asset>,
        /// Layer.
        layer: LibraryLayer,
    },
    /// Deletes an asset from the team or user layer.
    DeleteAsset {
        /// Asset.
        reference: AssetRef,
        /// Layer.
        layer: LibraryLayer,
    },
    /// Applies a template to the sources and pages of the open document (`commands` 14 L2) and
    /// answers with the resulting job; the document does not change. The job has the id of the
    /// document, so the client adopts it with `ReplaceJob` inside a transaction labelled
    /// `history-apply-template`. The name, customer, order number, notes, due date and tags stay
    /// as they are unless a value of the template writes them. Fails with `no-such-asset` for an
    /// unknown template, `template-failed` for a value that does not fit and `no-analysis`
    /// when a source of the document has not been analysed.
    InstantiateTemplate {
        /// Document.
        doc: DocId,
        /// Template.
        template: AssetId,
        /// Values by parameter name, as typed.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        params: BTreeMap<String, String>,
    },
    /// Reads an asset file (library JSON or `.spork-template`) and saves it into the team or
    /// user layer. Fails with `load-failed` for a file that the library would not load and
    /// with `name-taken` when the layer has the asset and `replace` is not set.
    ImportAsset {
        /// The file.
        file: String,
        /// Layer.
        layer: LibraryLayer,
        /// Id to save under, for a copy; the name stays.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<AssetId>,
        /// Replace an asset of the same kind and id.
        #[serde(default)]
        replace: bool,
    },
    /// Writes an asset of the highest layer that has it as a library file.
    ExportAsset {
        /// Asset.
        reference: AssetRef,
        /// The file.
        file: String,
    },
    /// Loads the library folders again, e.g. because team members changed files; answered
    /// with `library_status`.
    ReloadLibrary,
    /// The folders of the library, whether they can be reached and the files that could not be
    /// loaded.
    LibraryStatus,
    /// Removes the files of the analysis cache; open documents keep their analyses.
    ClearCaches {
        /// The analysis cache.
        analysis: bool,
    },
    /// Job templates.
    ListTemplates,
    /// Saves the job of a document as a template, without its sources and pages.
    SaveTemplate {
        /// Document.
        doc: DocId,
        /// Id of the template.
        id: AssetId,
        /// Name.
        name: String,
        /// Values asked for when the template is applied.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        parameters: Vec<TemplateParameter>,
        /// Layer.
        layer: LibraryLayer,
    },
    /// Starts a background task (spec 8).
    StartTask {
        /// What to do.
        task: Box<TaskSpec>,
    },
    /// Cancels a task; `task_finished` follows with `cancelled`.
    CancelTask {
        /// Task.
        task: TaskId,
    },
    /// The running tasks.
    ListTasks,
    /// The program settings (spec 10).
    GetSettings,
    /// Replaces the program settings.
    SetSettings {
        /// Settings.
        settings: Box<Settings>,
    },
}

/// A part of the job that the user interface subscribes to (plan 3.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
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
    /// The ids of all layouts in job order, also those without a sheet.
    Layouts,
    /// All findings (spec 5).
    Issues,
    /// The sheet list, of one layout or all.
    Imposed {
        /// Layout; all layouts when missing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layout: Option<LayoutId>,
    },
    /// One sheet with its placements.
    Sheet {
        /// Layout.
        layout: LayoutId,
        /// Index in the layout.
        index: u32,
    },
    /// Statistics of the job.
    Stats,
    /// Signatures in binding order and spines.
    SignaturePlan,
    /// Guillotine cut plans.
    CutPlans,
    /// Outcome of the gang layouts.
    GangPlans,
    /// The history.
    History,
    /// The output files of the job as `spork impose` would write them (spec 5): name,
    /// content, layout, sheets and pages. It follows the job, so it is fetched again after
    /// `job_changed`.
    OutputFiles {
        /// Folder to check for files of the same name (`exists`); not checked when missing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dir: Option<String>,
    },
    /// What the analysis found out about one source: page frames, formats, colours and fonts
    /// (spec 5). The source must have been analysed; the cache of the session holds the
    /// result under the file's hash.
    Analysis {
        /// Source.
        source: SourceId,
    },
    /// Records of the data source; needs `open_data` first (spec 5), and again after `/data`
    /// changed (also by undo or redo): records count only for the source they were read for.
    Records {
        /// First record, from 0.
        start: u64,
        /// Most records, at most 1,000.
        count: u32,
    },
}

impl Request {
    /// The request as it may be written down (a recording, a report): the passwords of a task
    /// are replaced by [`Secret::redacted`](crate::Secret::redacted). Live requests keep
    /// their text; only what is stored or compared goes through this.
    #[must_use]
    pub fn without_secrets(&self) -> Self {
        match self {
            Self::StartTask { task } => Self::StartTask {
                task: Box::new(task.without_secrets()),
            },
            other => other.clone(),
        }
    }
}

impl Slice {
    /// Whether the slice comes from the engine result: it is fetched again after
    /// `imposed_changed`, not after `job_changed` (spec 5.1).
    #[must_use]
    pub fn is_imposed(&self) -> bool {
        matches!(
            self,
            Slice::Issues
                | Slice::Imposed { .. }
                | Slice::Sheet { .. }
                | Slice::Stats
                | Slice::SignaturePlan
                | Slice::CutPlans
                | Slice::GangPlans
        )
    }
}

/// Content of a slice.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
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
    /// The layouts in job order.
    Layouts {
        /// Ids of the layouts.
        layouts: Vec<LayoutId>,
    },
    /// All findings with the severities of the settings (`severity_overrides`), sorted.
    Issues {
        /// Findings.
        issues: Vec<Issue>,
        /// Findings left out because their code is set to "off".
        #[serde(default, skip_serializing_if = "is_zero")]
        hidden: usize,
    },
    /// The sheet list.
    Imposed {
        /// Sheets in output order.
        sheets: Vec<SheetSummary>,
    },
    /// One sheet.
    Sheet {
        /// The sheet.
        sheet: Box<ImposedSheet>,
        /// Findings of the job that name the sheet or a slot on it.
        issues: Vec<Issue>,
    },
    /// Statistics.
    Stats {
        /// Statistics.
        stats: JobStats,
    },
    /// Signatures and spines.
    SignaturePlan {
        /// Signatures in binding order.
        signatures: Vec<SigInfo>,
        /// Spine of each bound product that has one.
        spines: Vec<SpineInfo>,
    },
    /// Cut plans.
    CutPlans {
        /// One per form that can be cut.
        plans: Vec<CutPlan>,
    },
    /// Gang outcomes.
    GangPlans {
        /// One per gang layout.
        plans: Vec<GangPlan>,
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
    /// The output files.
    OutputFiles {
        /// The files in output order.
        files: Vec<crate::OutputFile>,
    },
    /// The analysis of a source.
    Analysis {
        /// Source.
        source: SourceId,
        /// What the engine needs: pages with their boxes, spot colours, image data.
        meta: Box<SourceMeta>,
        /// What the source checks need: fonts, colours, layers, encryption.
        report: Box<PreflightReport>,
    },
    /// Records of the data source.
    Records {
        /// Field names.
        fields: Vec<String>,
        /// Index of the first record.
        start: u64,
        /// One text per field and record.
        records: Vec<Vec<String>>,
        /// Records in the file.
        total: u64,
    },
}

/// An open document as listed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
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
        /// `open_recovery` only: who has the file of the job open, so the document has no
        /// file. A lock file that cannot be read gives an empty user and host.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lock_holder: Option<LockInfo>,
        /// What a `.sporkpack` file brought with it; only for those.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pack: Option<crate::PackOpened>,
    },
    /// The recovery file was written.
    RecoveryWritten {
        /// Its entry.
        entry: String,
    },
    /// The recovery files, the newest first.
    Recovery {
        /// Entries.
        items: Vec<RecoveryItem>,
    },
    /// The recovery file is gone.
    RecoveryDiscarded {
        /// Its entry.
        entry: String,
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
    /// The correction computed from the readings of a registration test sheet.
    Registration {
        /// The new correction of the back; it replaces the one printed on the test sheet.
        offset: DuplexOffset,
        /// Largest distance of a reading from the computed model, in millimetres.
        residual: f64,
    },
    /// Where the pages asked for are placed, in the order asked for.
    PageLocations {
        /// Revision of the engine result.
        revision: u64,
        /// One entry per page.
        pages: Vec<PageLocations>,
    },
    /// The view state.
    View {
        /// State.
        view: ViewState,
    },
    /// Closed.
    Closed,
    /// Result of checking the sources.
    SourcesChecked {
        /// Revision after the check (a changed status is a step of the history).
        revision: u64,
        /// Every source.
        sources: Vec<SourceCheck>,
    },
    /// Files found for missing and changed sources, per source: equal content first.
    SourceCandidates {
        /// Candidates.
        items: Vec<SourceCandidate>,
    },
    /// Assets.
    Assets {
        /// Assets.
        items: Vec<AssetInfo>,
    },
    /// One asset.
    Asset {
        /// Asset.
        asset: Box<Asset>,
        /// Its layer.
        layer: LibraryLayer,
    },
    /// An asset or template was saved, or an asset deleted.
    AssetSaved {
        /// File.
        path: String,
    },
    /// One sheet: the answer to `PreviewSuggestion`.
    Sheet {
        /// The sheet.
        sheet: Box<ImposedSheet>,
    },
    /// A job: the answer to `InstantiateTemplate`.
    Job {
        /// The job.
        job: Box<spork_model::Job>,
        /// The revision of the document the job was made from: a replacement sent with it as
        /// `if_revision` is refused when the document has changed since.
        #[serde(default)]
        revision: u64,
    },
    /// The folders of the library.
    LibraryStatus {
        /// The user's folder; missing when the session was given none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        user: Option<UserLibraryStatus>,
        /// The team folders of the settings, lowest first.
        teams: Vec<TeamLibraryStatus>,
        /// Files that could not be loaded.
        problems: Vec<LibraryProblem>,
    },
    /// The caches were cleared.
    CachesCleared {
        /// Bytes freed on disk.
        bytes: u64,
    },
    /// Job templates.
    Templates {
        /// Templates.
        items: Vec<TemplateInfo>,
    },
    /// The program settings.
    Settings {
        /// Settings.
        settings: Box<Settings>,
    },
    /// A task was started.
    TaskStarted {
        /// Task.
        task: TaskId,
    },
    /// A task was cancelled.
    TaskCancelled {
        /// Task.
        task: TaskId,
    },
    /// The running tasks.
    Tasks {
        /// Tasks.
        items: Vec<TaskInfo>,
    },
}

/// The state of a source's file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SourceCheck {
    /// Source.
    pub id: SourceId,
    /// State.
    pub status: SourceStatus,
    /// The file that was checked.
    pub path: String,
    /// Size of the file, when it is there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// Modification time of the file in milliseconds since 1970, when it is there. With the
    /// size it tells one change of a file from the next.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<i64>,
}

/// A layer of the library.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum LibraryLayer {
    /// Shipped with the program, read-only.
    Builtin,
    /// A team folder, by position.
    Team(usize),
    /// The user's folder.
    User,
}

impl From<Layer> for LibraryLayer {
    fn from(layer: Layer) -> Self {
        match layer {
            Layer::Builtin => Self::Builtin,
            Layer::Team(i) => Self::Team(i),
            Layer::User => Self::User,
        }
    }
}

impl From<LibraryLayer> for Layer {
    fn from(layer: LibraryLayer) -> Self {
        match layer {
            LibraryLayer::Builtin => Self::Builtin,
            LibraryLayer::Team(i) => Self::Team(i),
            LibraryLayer::User => Self::User,
        }
    }
}

/// The user's library folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UserLibraryStatus {
    /// The folder.
    pub path: String,
    /// Assets and templates loaded from it.
    pub assets: u64,
}

/// A team folder of the settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TeamLibraryStatus {
    /// The folder.
    pub path: String,
    /// Whether the program may not write there.
    pub read_only: bool,
    /// Whether the folder is there and can be read.
    pub reachable: bool,
    /// Assets and templates loaded from it.
    pub assets: u64,
}

/// A library file that could not be loaded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LibraryProblem {
    /// Layer.
    pub layer: LibraryLayer,
    /// Path relative to the folder of the layer, with `/`; empty when the folder itself
    /// cannot be read.
    pub file: String,
    /// What went wrong (technical, English).
    pub message: String,
}

/// An asset in a list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AssetInfo {
    /// Asset.
    pub reference: AssetRef,
    /// Layer.
    pub layer: LibraryLayer,
    /// Name.
    pub name: String,
    /// A higher layer has an asset with the same id.
    pub hidden: bool,
    /// The layer can be written.
    pub writable: bool,
}

/// A job template in a list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TemplateInfo {
    /// Id.
    pub id: AssetId,
    /// Name.
    pub name: String,
    /// Layer.
    pub layer: LibraryLayer,
    /// Values asked for when it is applied.
    pub parameters: Vec<TemplateParameter>,
    /// Automatic planning chooses sheet and scheme.
    pub auto_layout: bool,
}

/// Something that happened, for all subscribers (all windows, remote clients).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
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
    /// The engine result of a revision is ready (spec 5.1).
    ImposedChanged {
        /// Document.
        doc: DocId,
        /// Revision.
        revision: u64,
        /// Layouts whose sheets may have changed.
        layouts: Vec<LayoutId>,
        /// Sheets in all.
        sheets: u32,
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
    /// Assets or templates of the library changed (spec 9).
    LibraryChanged {
        /// Kinds of assets that changed.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        kinds: Vec<AssetKind>,
        /// Templates changed.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        templates: bool,
    },
    /// The program settings changed.
    SettingsChanged {
        /// Settings.
        settings: Box<Settings>,
    },
    /// A task made progress (at most ten times a second).
    TaskProgress {
        /// Task.
        task: TaskId,
        /// Steps done.
        done: u64,
        /// Steps in all; 0 when not known.
        total: u64,
        /// Fluent id of the step.
        step: String,
    },
    /// A task ended; exactly once per task.
    TaskFinished {
        /// Task.
        task: TaskId,
        /// How.
        outcome: TaskOutcome,
    },
}

/// Files a package lacks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(transparent)]
pub struct MissingFiles(
    /// The files as they were looked for.
    pub Vec<String>,
);

/// A failed request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RpcError {
    /// Stable code (`session-error-<code>` in Fluent).
    pub code: String,
    /// Technical details (English).
    pub message: String,
    /// Holder of the lock, for code `locked`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holder: Option<LockInfo>,
    /// The files a package lacks, with the code `source-missing`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<Box<MissingFiles>>,
}

/// Whether a count is zero (serde: such a count is left out).
#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(n: &usize) -> bool {
    *n == 0
}
