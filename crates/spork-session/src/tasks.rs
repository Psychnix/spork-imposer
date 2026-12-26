// SPDX-License-Identifier: GPL-3.0-or-later

//! Background tasks (spec `session-rpc` 8): analysing files, suggestions, exports, data.
//!
//! A task works on a frozen copy of what it needs, on its own thread, and reports progress
//! and its result through a channel to the session thread, which applies the result as one
//! step of the history. PDFs are only read and written in worker processes (ADR-0014): the
//! analysis in `spork __worker pdf` and the render worker, the exports in the command line
//! program, which writes every file atomically.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command as Process, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use spork_ipc::Worker;
use spork_model::analysis::SourceAnalysis;
use spork_model::output::FileConflict;
use spork_model::suggest::SuggestRequest;
use spork_model::{
    AssetId, Issue, Job, LayoutId, PageId, PartId, RenderContext, SourceId, to_file_string,
};
use spork_render::RenderWorker;

use crate::analysis::{AnalysisError, analyze_in_workers};
use crate::document::DocId;
use crate::rpc::RpcError;
use crate::secrets::{Remember, Secret};
use crate::settings::Language;

/// Id of a running task, unique in the session.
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
    Default,
    schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct TaskId(pub u64);

/// A data export (spec `exporte`).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DataExport {
    /// JDF 1.7.
    Jdf,
    /// XJDF 2.x.
    Xjdf,
    /// XJDF package (zip).
    XjdfZip,
    /// CIP3 PPF.
    Ppf,
    /// Cut data as CSV.
    CutCsv,
    /// Cut data as DXF.
    CutDxf,
    /// Cut data as SVG.
    CutSvg,
    /// Cut plan as PDF.
    CutPlan,
    /// Job report as PDF.
    Report,
    /// Job report as HTML.
    ReportHtml,
}

impl DataExport {
    /// Every data export, in the order of the command line flags.
    pub const ALL: [DataExport; 10] = [
        Self::Jdf,
        Self::Xjdf,
        Self::XjdfZip,
        Self::Ppf,
        Self::CutCsv,
        Self::CutDxf,
        Self::CutSvg,
        Self::CutPlan,
        Self::Report,
        Self::ReportHtml,
    ];

    /// The flag of `spork export-data` that writes this export.
    #[must_use]
    pub fn flag(self) -> &'static str {
        match self {
            Self::Jdf => "--jdf",
            Self::Xjdf => "--xjdf",
            Self::XjdfZip => "--xjdf-zip",
            Self::Ppf => "--cip3",
            Self::CutCsv => "--cut-csv",
            Self::CutDxf => "--cut-dxf",
            Self::CutSvg => "--cut-svg",
            Self::CutPlan => "--cut-plan",
            Self::Report => "--report",
            Self::ReportHtml => "--report-html",
        }
    }
}

/// A proof (spec `exporte` 9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Proof {
    /// Reader spreads.
    Reader,
    /// Imposition scheme.
    Scheme,
    /// Folding dummy.
    Dummy,
}

impl Proof {
    fn flag(self) -> &'static str {
        match self {
            Self::Reader => "--proof-reader",
            Self::Scheme => "--proof-scheme",
            Self::Dummy => "--proof-dummy",
        }
    }
}

/// A source and the file that takes its place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RelinkItem {
    /// Source.
    pub source: SourceId,
    /// New file.
    pub file: String,
}

/// What a task does (spec 8.2).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TaskSpec {
    /// Analyses files and adds them with all their pages.
    AddSources {
        /// Document.
        doc: DocId,
        /// Files.
        files: Vec<String>,
        /// Part for the pages; when missing the pages only join the pool of the job and no
        /// layout places them.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        part: Option<PartId>,
        /// Position in the part; the end when missing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<u32>,
        /// Page of the pool behind which the new pages stand there. `at` places them in the
        /// part only; without this, or when the page is gone by the time the files are
        /// analysed, they stand at the end of the pool.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<PageId>,
        /// Passwords of protected files, by the path as given in `files`. A password the
        /// file does not need is dropped; the job never holds one (plan 4.9).
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        passwords: BTreeMap<String, Secret>,
        /// Where the session keeps the passwords.
        #[serde(default, skip_serializing_if = "Remember::is_session")]
        remember: Remember,
    },
    /// Analyses a file and puts it in place of a source.
    ReplaceSource {
        /// Document.
        doc: DocId,
        /// Source.
        source: SourceId,
        /// New file.
        file: String,
        /// Password of the new file; when missing, the one the session or the key store
        /// holds for the source is used.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        password: Option<Secret>,
        /// Where the session keeps the password.
        #[serde(default, skip_serializing_if = "Remember::is_session")]
        remember: Remember,
    },
    /// Like `replace_source` for several sources, as one step of the history
    /// (`files.md` A7).
    RelinkSources {
        /// Document.
        doc: DocId,
        /// Sources and their new files.
        items: Vec<RelinkItem>,
    },
    /// Makes a new document from a template and files.
    NewFromTemplate {
        /// Template.
        template: AssetId,
        /// Values of the template's parameters.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        params: BTreeMap<String, String>,
        /// Files.
        files: Vec<String>,
    },
    /// Automatic planning (spec `engine-planung`).
    Suggest {
        /// Document.
        doc: DocId,
        /// What to plan.
        request: Box<SuggestRequest>,
    },
    /// Writes the output files.
    Export {
        /// Document.
        doc: DocId,
        /// Output profile to take the settings from; the job's own when missing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<AssetId>,
        /// Folder; next to the job file when missing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dir: Option<String>,
        /// What to do with files that exist, for this run instead of the job's
        /// `output.on_conflict` (spec `panels-domain` PD10).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_conflict: Option<FileConflict>,
    },
    /// Analyses the sources of a document that have no analysis yet: a job opened on a
    /// computer that never read its files. Changes nothing in the job. Files that are missing
    /// or changed are left out.
    AnalyzeSources {
        /// Document.
        doc: DocId,
    },
    /// Writes data exports.
    ExportData {
        /// Document.
        doc: DocId,
        /// Exports.
        formats: Vec<DataExport>,
        /// Folder, or the file when there is one export.
        dir: String,
    },
    /// Writes a proof.
    ExportProof {
        /// Document.
        doc: DocId,
        /// Proof.
        proof: Proof,
        /// File.
        file: String,
    },
    /// Writes the registration test sheet of a layout as one PDF (spec `engine-passer` 6).
    ExportRegistrationTest {
        /// Document.
        doc: DocId,
        /// Layout whose press and sheet size the test sheet takes.
        layout: LayoutId,
        /// The file.
        file: String,
    },
    /// Writes a package (`.sporkpack`) with the job, its files and the presets it uses
    /// (spec `session-rpc` 10b).
    Pack {
        /// Document.
        doc: DocId,
        /// The package file.
        file: String,
        /// Write the package although files are missing; the manifest marks them.
        allow_missing: bool,
    },
    /// Reads the data source of the job for variable data.
    OpenData {
        /// Document.
        doc: DocId,
    },
    /// Composes one sheet as a PDF for the output preview (spec `canvas` 2): the pages of the
    /// sheet as the output of the job would hold them, in a folder of the session that is
    /// emptied when the session ends. The output stays as it is; a preview writes no exports.
    PreviewSheet {
        /// Document.
        doc: DocId,
        /// Layout.
        layout: LayoutId,
        /// Sheet index in the layout.
        sheet: u32,
    },
}

impl TaskSpec {
    /// The document the task belongs to.
    #[must_use]
    pub fn doc(&self) -> Option<DocId> {
        match self {
            Self::AddSources { doc, .. }
            | Self::ReplaceSource { doc, .. }
            | Self::RelinkSources { doc, .. }
            | Self::Suggest { doc, .. }
            | Self::Export { doc, .. }
            | Self::ExportData { doc, .. }
            | Self::ExportProof { doc, .. }
            | Self::ExportRegistrationTest { doc, .. }
            | Self::OpenData { doc }
            | Self::AnalyzeSources { doc }
            | Self::Pack { doc, .. }
            | Self::PreviewSheet { doc, .. } => Some(*doc),
            Self::NewFromTemplate { .. } => None,
        }
    }

    /// The task as it may be written down (a recording, a report): the passwords are
    /// replaced by [`Secret::redacted`], everything else stays.
    #[must_use]
    pub fn without_secrets(&self) -> Self {
        let mut spec = self.clone();
        match &mut spec {
            Self::AddSources { passwords, .. } => {
                for secret in passwords.values_mut() {
                    *secret = Secret::redacted();
                }
            }
            Self::ReplaceSource {
                password: Some(secret),
                ..
            } => *secret = Secret::redacted(),
            _ => {}
        }
        spec
    }

    /// Whether the task changes the job of its document when it finishes.
    #[must_use]
    pub fn changes_job(&self) -> bool {
        matches!(
            self,
            Self::AddSources { .. } | Self::ReplaceSource { .. } | Self::RelinkSources { .. }
        )
    }

    /// Whether the task writes files of a document; one at a time per document (U9).
    #[must_use]
    pub fn is_export(&self) -> bool {
        matches!(
            self,
            Self::Export { .. }
                | Self::ExportData { .. }
                | Self::ExportProof { .. }
                | Self::ExportRegistrationTest { .. }
        )
    }

    /// The kind, as in JSON.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::AddSources { .. } => "add_sources",
            Self::ReplaceSource { .. } => "replace_source",
            Self::RelinkSources { .. } => "relink_sources",
            Self::NewFromTemplate { .. } => "new_from_template",
            Self::Suggest { .. } => "suggest",
            Self::Export { .. } => "export",
            Self::ExportData { .. } => "export_data",
            Self::ExportProof { .. } => "export_proof",
            Self::ExportRegistrationTest { .. } => "export_registration_test",
            Self::OpenData { .. } => "open_data",
            Self::AnalyzeSources { .. } => "analyze_sources",
            Self::Pack { .. } => "pack",
            Self::PreviewSheet { .. } => "preview_sheet",
        }
    }
}

/// How a task ended.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TaskOutcome {
    /// Finished.
    Done {
        /// Files written.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<String>,
        /// Findings.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        issues: Vec<Issue>,
        /// Kind-specific result (spec 8.2).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        result: Option<Value>,
    },
    /// Failed; nothing was changed.
    Failed {
        /// Why.
        error: RpcError,
    },
    /// Cancelled; nothing was changed.
    Cancelled,
}

/// A running task.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TaskInfo {
    /// Id.
    pub task: TaskId,
    /// Kind (`add_sources`, `export` …).
    pub kind: String,
    /// Document.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doc: Option<DocId>,
    /// Steps done.
    pub done: u64,
    /// Steps in all; 0 when not known.
    pub total: u64,
    /// Fluent id of the current step.
    pub step: String,
}

/// The stop flag of a task.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    /// Whether the task should stop.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    /// Asks the task to stop.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// What a data or output export writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportKind {
    /// The PDF output and the exports the job asks for.
    Output,
    /// Data exports.
    Data(Vec<DataExport>),
    /// A proof.
    Proof(Proof),
    /// The PDF pages of one sheet, the sheet at this position (from 0) in output order.
    Sheet(u32),
    /// The registration test sheet of a layout.
    RegistrationTest(LayoutId),
}

/// An export for [`Workers::export`].
#[derive(Clone, Debug, PartialEq)]
pub struct ExportJob {
    /// What to write.
    pub kind: ExportKind,
    /// Folder or file; for [`ExportKind::Output`] `None` means next to the job file.
    pub output: Option<PathBuf>,
    /// The job file, for relative paths.
    pub job_file: Option<PathBuf>,
    /// Time, user and computer for marks and metadata.
    pub context: RenderContext,
    /// Language of texts in reports; the command line program's choice when missing.
    pub language: Option<Language>,
    /// Passwords of protected sources that the session or the key store holds. They go to
    /// the command line program through its standard input, never into a file or an
    /// argument.
    pub passwords: BTreeMap<SourceId, Secret>,
    /// What to do with files that exist, instead of the job's setting; [`ExportKind::Output`]
    /// only.
    pub on_conflict: Option<FileConflict>,
}

/// What an export wrote.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Exported {
    /// Files.
    pub files: Vec<String>,
    /// Findings.
    pub issues: Vec<Issue>,
}

/// The worker processes the tasks use (spec 8.3). The app gives [`ProcessWorkers`]; tests
/// give their own.
pub trait Workers: Send + Sync {
    /// Analyses a file. `progress` gets steps done and steps in all. A task that is
    /// cancelled may finish its analysis; the session drops the result.
    ///
    /// # Errors
    /// With a code of spec 12: `password-required`, `worker-crashed`, `task-failed`.
    fn analyze(
        &self,
        file: &Path,
        password: Option<&Secret>,
        fallback_dpi: Option<u32>,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<SourceAnalysis, RpcError>;

    /// Writes the files of `export` for `job`. On `cancel` the export stops and leaves every
    /// destination as it was.
    ///
    /// # Errors
    /// With a code of spec 12: `cancelled`, `worker-crashed`, `task-failed`.
    fn export(&self, job: &Job, export: &ExportJob, cancel: &Cancel) -> Result<Exported, RpcError>;
}

/// An [`RpcError`] with a code of spec 12.
#[must_use]
pub fn task_error(code: &str, message: impl Into<String>) -> RpcError {
    RpcError {
        code: code.to_owned(),
        message: message.into(),
        holder: None,
        missing: None,
    }
}

/// The worker processes of the installed program.
#[derive(Clone, Debug)]
pub struct ProcessWorkers {
    /// The command line program (`spork`), also the PDF worker.
    pub cli: PathBuf,
    /// The render worker, for the object level of the analysis; without it, images are not
    /// checked for resolution.
    pub render: Option<PathBuf>,
    /// The PDFium library for the render worker, if not next to it.
    pub pdfium: Option<PathBuf>,
}

impl Workers for ProcessWorkers {
    fn analyze(
        &self,
        file: &Path,
        password: Option<&Secret>,
        fallback_dpi: Option<u32>,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<SourceAnalysis, RpcError> {
        let mut command = Process::new(&self.cli);
        command.args(["__worker", "pdf"]);
        let mut pdf = Worker::spawn(command, spork_ipc::pdf::PROTOCOL)
            .map_err(|e| task_error("worker-crashed", e.to_string()))?;
        let mut render = match &self.render {
            Some(program) => Some(
                RenderWorker::spawn(program, self.pdfium.as_deref())
                    .map_err(|e| task_error("worker-crashed", e.to_string()))?,
            ),
            None => None,
        };
        let result = analyze_in_workers(
            &mut pdf,
            render.as_mut(),
            file,
            password.map(Secret::expose),
            fallback_dpi,
            progress,
        );
        let _ = pdf.shutdown();
        if let Some(render) = render {
            let _ = render.shutdown();
        }
        result.map_err(|e| match e {
            AnalysisError::PasswordRequired(message) => task_error("password-required", message),
            AnalysisError::Worker(_) | AnalysisError::Render(_) => {
                task_error("worker-crashed", e.to_string())
            }
            _ => task_error("task-failed", e.to_string()),
        })
    }

    fn export(&self, job: &Job, export: &ExportJob, cancel: &Cancel) -> Result<Exported, RpcError> {
        let failed = |e: std::io::Error| task_error("task-failed", e.to_string());
        let dir = tempfile::tempdir().map_err(failed)?;
        let job_file = dir.path().join("job.spork");
        std::fs::write(&job_file, to_file_string(job)).map_err(failed)?;
        let mut args: Vec<OsString> = Vec::new();
        match &export.kind {
            ExportKind::Output => args.push("impose".into()),
            ExportKind::Data(formats) => {
                args.push("export-data".into());
                args.extend(formats.iter().map(|f| f.flag().into()));
            }
            ExportKind::Proof(proof) => {
                args.push("export-data".into());
                args.push(proof.flag().into());
            }
            ExportKind::Sheet(_) => args.push("impose".into()),
            ExportKind::RegistrationTest(layout) => {
                args.push("export-data".into());
                args.extend([
                    "--registration-test".into(),
                    "--layout".into(),
                    layout.to_string().into(),
                ]);
            }
        }
        args.push(job_file.into_os_string());
        let output = export.output.clone().or_else(|| {
            // Next to the job file, as the job would be written there.
            export
                .job_file
                .as_ref()
                .and_then(|f| f.parent())
                .map(Path::to_path_buf)
        });
        let Some(output) = output else {
            return Err(task_error(
                "no-path",
                "the job has no file and no folder was given",
            ));
        };
        args.push("--output".into());
        args.push(output.into_os_string());
        args.extend(["--json", "--no-user-library"].map(OsString::from));
        let passwords = password_lines(job, &export.passwords)?;
        if passwords.is_some() {
            // The standard input carries them; no file and no argument holds a password.
            args.extend(["--password-file".into(), "-".into()]);
        }
        if let ExportKind::Sheet(position) = export.kind {
            // The program counts sheets from 1; a preview replaces its own earlier file.
            args.extend([
                "--sheet".into(),
                (u64::from(position) + 1).to_string().into(),
                "--on-conflict".into(),
                "overwrite".into(),
            ]);
        }
        if let (ExportKind::Output, Some(conflict)) = (&export.kind, export.on_conflict) {
            args.extend([
                "--on-conflict".into(),
                match conflict {
                    FileConflict::Overwrite => "overwrite",
                    FileConflict::Number => "number",
                    // Headless runs cannot ask; the program stops (spec `cli` 3).
                    FileConflict::Ask => "fail",
                }
                .into(),
            ]);
        }
        if let Some(language) = export.language {
            args.push("--lang".into());
            args.push(
                match language {
                    Language::De => "de",
                    Language::En => "en",
                }
                .into(),
            );
        }
        if !export.context.user.is_empty() {
            args.extend(["--user".into(), export.context.user.clone().into()]);
        }
        if !export.context.host.is_empty() {
            args.extend(["--host".into(), export.context.host.clone().into()]);
        }
        let mut command = Process::new(&self.cli);
        command
            .args(&args)
            .env("SOURCE_DATE_EPOCH", export.context.now.to_string())
            .stdin(if passwords.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        run_cli(command, passwords, cancel)
    }
}

/// The lines `<path><TAB><password>` of the password file format (spec `cli` 4), for the
/// sources of `job` that have a password; `None` without any.
///
/// # Errors
/// `task-failed` for a path or password the format cannot hold (a line break; a tab in the
/// path). The message never names a password.
fn password_lines(
    job: &Job,
    passwords: &BTreeMap<SourceId, Secret>,
) -> Result<Option<String>, RpcError> {
    let mut text = String::new();
    for source in &job.sources {
        let Some(secret) = passwords.get(&source.id) else {
            continue;
        };
        let line = secret.expose();
        if line.contains(['\n', '\r']) || source.path_abs.contains(['\n', '\r', '\t']) {
            return Err(task_error(
                "task-failed",
                format!(
                    "the password of {} cannot be passed to the export: it has a line break",
                    source.path_abs
                ),
            ));
        }
        text.push_str(&source.path_abs);
        text.push('\t');
        text.push_str(line);
        text.push('\n');
    }
    Ok((!text.is_empty()).then_some(text))
}

/// Runs the command line program and reads its JSON answer (spec `cli` 4). Cancelling ends
/// the program; it writes every file through a temporary file, so destinations stay as they
/// were.
fn run_cli(
    mut command: Process,
    stdin: Option<String>,
    cancel: &Cancel,
) -> Result<Exported, RpcError> {
    let mut child = command
        .spawn()
        .map_err(|e| task_error("worker-crashed", e.to_string()))?;
    if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
        // On a thread, so a program that ends before it reads cannot block the task.
        std::thread::spawn(move || {
            let _ = std::io::Write::write_all(&mut pipe, text.as_bytes());
        });
    }
    let mut stdout = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(out) = stdout.as_mut() {
            let _ = std::io::Read::read_to_string(out, &mut text);
        }
        text
    });
    let status = loop {
        if cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(task_error("cancelled", "cancelled"));
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(task_error("worker-crashed", e.to_string())),
        }
    };
    let text = reader.join().unwrap_or_default();
    let answer: Value = serde_json::from_str(&text).map_err(|_| {
        task_error(
            "worker-crashed",
            format!("the command line program ended with {status} without an answer"),
        )
    })?;
    let issues: Vec<Issue> = answer
        .get("issues")
        .and_then(|i| serde_json::from_value(i.clone()).ok())
        .unwrap_or_default();
    if answer.get("ok") != Some(&Value::Bool(true)) {
        let message = answer
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("the export failed")
            .to_owned();
        return Err(task_error("task-failed", message));
    }
    let files = answer
        .get("files")
        .and_then(Value::as_array)
        .map(|files| {
            files
                .iter()
                .filter_map(|f| f.get("path").and_then(Value::as_str).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    Ok(Exported { files, issues })
}

/// Passes progress on at most ten times a second, and always the last step.
pub(crate) struct Throttle {
    last: Option<Instant>,
}

impl Throttle {
    pub fn new() -> Self {
        Self { last: None }
    }

    pub fn pass(&mut self, done: u64, total: u64) -> bool {
        let now = Instant::now();
        let due = self
            .last
            .is_none_or(|last| now.duration_since(last) >= Duration::from_millis(100));
        if due || done >= total {
            self.last = Some(now);
            true
        } else {
            false
        }
    }
}
