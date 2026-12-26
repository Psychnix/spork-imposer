// SPDX-License-Identifier: GPL-3.0-or-later

//! Open jobs, undo/redo, commands, incremental cache keys and the transport-independent
//! session interface (plan 3.4 and 4.9, ADR-0015).
//!
//! Every change of a job is a [`Command`]. A [`Document`] keeps the job as immutable snapshots;
//! undo returns to an earlier snapshot. Gestures such as dragging run in a transaction and
//! become one undo step. The [`Session`] holds several documents and answers [`Request`]s.

mod analysis;
pub mod assign;
mod cache;
mod changes;
mod client;
mod command;
pub mod defaults;
mod document;
mod engine;
mod history;
mod links;
mod lock;
mod output;
mod output_files;
pub mod pack;
mod pointer;
mod recovery;
pub mod registration;
mod rpc;
mod schema;
mod secrets;
mod session;
mod settings;
mod tasks;
mod template_job;
mod view;

pub use analysis::{AnalysisCache, AnalysisError, analyze_in_workers};
pub use cache::{CacheKey, layout_key};
pub use changes::Changes;
pub use client::{
    Exchange, Message, MockSession, Recorder, Recording, RequestId, SessionClient, SessionHandle,
};
pub use command::{Command, CommandError, LABEL_KEYS, Label, SpreadSplit, splittable};
pub use document::{DocId, Document, OpenMode, Opened, Saved, SessionError};
pub use engine::{PageLocations, PagePlace, SheetSummary};
pub use history::{History, HistoryItem, HistoryLimits};
pub use links::{MatchKind, SourceCandidate};
pub use lock::{JobLock, LockError, LockInfo};
pub use output::{OutputError, compose_in_worker, compose_stream_in_worker};
pub use output_files::{
    OutputFile, file_names, numbered_name, output_files, plan_files, unique_names,
};
pub use pack::{PackOpened, PackPreset};
pub use recovery::{RecoveryItem, RecoveryMeta};
pub use registration::{
    RegistrationError, RegistrationPoint, RegistrationReading, RegistrationSheet,
    calibrate_readings, registration_sheet,
};
pub use rpc::{
    AssetInfo, DocumentInfo, Event, LibraryLayer, LibraryProblem, MissingFiles, Request, Response,
    RpcError, Slice, SliceData, SourceCheck, TeamLibraryStatus, TemplateInfo, UserLibraryStatus,
};
pub use schema::session_schema;
pub use secrets::{KEYRING_SERVICE, Remember, Secret, SecretError, SecretStore, keyring_ref};
pub use session::{ContextSource, Identity, InteractiveIdGen, Session, TaskWaker};
pub use settings::{
    Accent, Accents, Density, Keymap, Language, RECENT_FILES, RulerBox, RulerCorner, RulerOrigin,
    SETTINGS_FILE, Settings, SeverityOverride, TeamLibrary, Theme, Units,
};
pub use tasks::{
    Cancel, DataExport, ExportJob, ExportKind, Exported, ProcessWorkers, Proof, RelinkItem, TaskId,
    TaskInfo, TaskOutcome, TaskSpec, Workers, task_error,
};
pub use view::{SelectMode, SelectScope, SelectionItem, Similar, Tool, ViewChange, ViewState};
