// SPDX-License-Identifier: GPL-3.0-or-later

//! The exports besides the PDF: JDF/XJDF, CIP3, cut data, report, proofs (spec `cli` 3, step 8
//! of `impose` and `export-data`, spec `exporte`).
//!
//! * `impose` (step 8) calls [`write_job_exports`] after the PDFs are written. It writes the
//!   exports that `job.exports` switches on (`jdf`, `cip3`, `cut_data`, `report`) into
//!   `out_dir`, the folder of the PDFs. The names come from the file name templates of the
//!   settings, rendered with `spork_engine::output::file_name` with the key of the first PDF.
//!   Exports that give one file per sheet or side (CIP3, SVG) take the rendered name without
//!   its extension as stem. Cut data `pdf_layer` is no file: the composition draws the cut
//!   lines on their own layer (`ComposeRequest::cut_layer`).
//! * `export-data` calls [`write_selected_exports`] with the exports named on the command line;
//!   their names start with the stem of the job file (`job.jdf`, `job-report.pdf` …, see
//!   [`ExportKind::names`]). `-o` is the file when exactly one file results, else a folder.
//! * PDFs and sources are referred to by URLs relative to the export file where both share a
//!   folder below the root, else by `file://` URLs (`spork_exports::file_url`). Inside an
//!   XJDF package the PDFs are named bare and the sources by `file://` URLs.
//!   Existing files are treated by `job.output.on_conflict`, like the PDFs.
//! * Findings go into [`Exported::issues`]; I/O errors are `Failure::io` (exit code 3).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use clap::{Args, ValueEnum};
use spork_engine::output::{FileKey, SheetOutline, file_name};
use spork_exports::{ExportInput, OutputRef, cut, jdf, ppf, proof, report, xjdf};
use spork_geom::{Quadrant, Side, Size};
use spork_model::analysis::SourceMeta;
use spork_model::compose::{ComposeFile, ComposePage, ComposeRequest, FileContent};
use spork_model::drawing::Drawing;
use spork_model::output::{CutDataFormat, JdfVersion};
use spork_model::{ImposedJob, Issue, Job, LayoutId, LibrarySnapshots, SourceId};

use crate::common::{Ctx, Failure, FileReport};
use crate::run::Prepared;
use crate::write::{
    Conflict, WrittenPdf, compose_failure, compose_sources, paths, planned_paths_after,
};

/// What an export function needs of the run.
#[derive(Debug)]
pub struct ExportRun<'a> {
    /// Settings of the run: language, time, user, host.
    pub ctx: &'a Ctx,
    /// The prepared job with its sources, analyses and default folder.
    pub prepared: &'a Prepared,
    /// The job (the same as `prepared.job`).
    pub job: &'a Job,
    /// The imposition.
    pub imposed: &'a ImposedJob,
    /// The presets of the job (the same as `job.overrides`).
    pub library: &'a LibrarySnapshots,
    /// The PDFs written so far; empty when none were asked for.
    pub pdfs: &'a [WrittenPdf],
    /// The analysis of each source (`prepared.metas()`).
    pub sources: &'a BTreeMap<SourceId, SourceMeta>,
    /// `--source-dir`: where the sources lie after the run; tickets name them there.
    pub source_dir: Option<&'a Path>,
}

/// What an export function gives back.
#[derive(Debug, Default)]
pub struct Exported {
    /// The files written.
    pub files: Vec<FileReport>,
    /// Findings of the export.
    pub issues: Vec<Issue>,
}

/// Whether `job.exports` switches anything on.
#[must_use]
pub fn job_exports_enabled(job: &Job) -> bool {
    let e = &job.exports;
    e.jdf.is_some() || e.cip3.is_some() || e.cut_data.is_some() || e.report.is_some()
}

/// Step 8 of `impose`: writes the exports `job.exports` switches on into `out_dir`.
///
/// # Errors
/// See the module documentation.
pub fn write_job_exports(run: &ExportRun<'_>, out_dir: &Path) -> Result<Exported, Failure> {
    let key = run.pdfs.first().map(|pdf| pdf.planned.key);
    write_items(run, job_items(run, key), None, out_dir)
}

/// The files [`write_job_exports`] would write, with their kind; nothing is created
/// (`--dry-run`). `first` is the key of the first planned PDF.
///
/// # Errors
/// Exit code 3 for a file that exists with `on_conflict` set to fail.
pub fn planned_job_exports(
    run: &ExportRun<'_>,
    first: Option<FileKey>,
    out_dir: &Path,
    pdfs: &BTreeSet<PathBuf>,
) -> Result<Vec<FileReport>, Failure> {
    let mut items = job_items(run, first);
    // As in `write_items`: a job without sheets gives no DXF file.
    items.retain(|i| !matches!(i.content, Content::Dxf) || !run.imposed.sheets.is_empty());
    let names: Vec<String> = items.iter().map(|i| i.name.clone()).collect();
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let targets = planned_paths_after(
        &names,
        None,
        out_dir,
        Conflict::of(run.job.output.on_conflict),
        pdfs,
    )?;
    Ok(items
        .iter()
        .zip(targets)
        .map(|(item, path)| FileReport::planned(&path, item.content.kind(), None))
        .collect())
}

/// The exports `job.exports` switches on, named after the first PDF (`first`).
fn job_items(run: &ExportRun<'_>, first: Option<FileKey>) -> Vec<Item> {
    let exports = &run.job.exports;
    let key = first.unwrap_or(FileKey {
        index: 0,
        layout: None,
        sheet: None,
        side: None,
        content: FileContent::All,
    });
    let name = |template| file_name(template, &key, run.job, &run.ctx.context);
    let mut items = Vec::new();
    if let Some(jdf) = &exports.jdf {
        items.push(Item::new(name(&jdf.file_name), Content::Jdf(jdf.version)));
    }
    if let Some(cip3) = &exports.cip3 {
        let stem = stem_of(&name(&cip3.file_name));
        items.extend(ppf_items(run, &stem));
    }
    if let Some(cut) = &exports.cut_data {
        let file = name(&cut.file_name);
        match cut.format {
            CutDataFormat::PdfLayer => {}
            CutDataFormat::Dxf => items.push(Item::new(file, Content::Dxf)),
            CutDataFormat::Svg => items.extend(svg_items(run, &stem_of(&file))),
        }
    }
    if let Some(report) = &exports.report {
        let file = name(&report.file_name);
        let html = Path::new(&file)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"));
        let content = if html {
            Content::ReportHtml
        } else {
            Content::Report
        };
        items.push(Item::new(file, content));
    }
    items
}

/// The exports of `spork export-data`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ExportKind {
    /// JDF 1.7.
    Jdf,
    /// XJDF (version from `--jdf-version`).
    Xjdf,
    /// XJDF with the PDFs in one package.
    XjdfZip,
    /// CIP3 PPF.
    Cip3,
    /// Cut data as CSV.
    CutCsv,
    /// Cut data as DXF.
    CutDxf,
    /// Cut data as SVG.
    CutSvg,
    /// The cut plan of the guillotine.
    CutPlan,
    /// Job report as text/PDF.
    Report,
    /// Job report as HTML.
    ReportHtml,
    /// Reader copy: the finished pages as spreads in reading order, trimmed, without marks.
    ProofReader,
    /// Imposition scheme: every sheet side with page numbers, cut and fold lines.
    ProofScheme,
    /// Folding dummy.
    ProofDummy,
}

impl ExportKind {
    /// Whether the export needs the written PDFs: the package holds them.
    #[must_use]
    pub fn needs_pdfs(self) -> bool {
        matches!(self, Self::XjdfZip)
    }
}

/// Paper of the folding dummy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum Printer {
    /// A4.
    #[default]
    #[value(name = "A4")]
    A4,
    /// A3.
    #[value(name = "A3")]
    A3,
    /// US Letter.
    #[value(name = "Letter")]
    Letter,
}

/// The versions `--jdf-version` knows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum JdfVersionArg {
    /// JDF 1.7.
    #[value(name = "1.7")]
    V17,
    /// XJDF 2.1.
    #[value(name = "2.1")]
    V21,
    /// XJDF 2.2.
    #[default]
    #[value(name = "2.2")]
    V22,
}

impl From<JdfVersionArg> for JdfVersion {
    fn from(version: JdfVersionArg) -> Self {
        match version {
            JdfVersionArg::V17 => Self::Jdf17,
            JdfVersionArg::V21 => Self::Xjdf21,
            JdfVersionArg::V22 => Self::Xjdf22,
        }
    }
}

/// The exports named on the command line.
#[derive(Clone, Debug, Default, Args)]
pub struct ExportFlags {
    /// JDF 1.7.
    #[arg(long)]
    pub jdf: bool,
    /// XJDF; the version comes from --jdf-version.
    #[arg(long)]
    pub xjdf: bool,
    /// XJDF with the PDFs in one package.
    #[arg(long = "xjdf-zip")]
    pub xjdf_zip: bool,
    /// CIP3 PPF.
    #[arg(long)]
    pub cip3: bool,
    /// Cut data as CSV.
    #[arg(long = "cut-csv")]
    pub cut_csv: bool,
    /// Cut data as DXF.
    #[arg(long = "cut-dxf")]
    pub cut_dxf: bool,
    /// Cut data as SVG.
    #[arg(long = "cut-svg")]
    pub cut_svg: bool,
    /// Cut plan of the guillotine.
    #[arg(long = "cut-plan")]
    pub cut_plan: bool,
    /// Job report.
    #[arg(long)]
    pub report: bool,
    /// Job report as HTML.
    #[arg(long = "report-html")]
    pub report_html: bool,
    /// Reader copy: the finished pages as spreads in reading order.
    #[arg(long = "proof-reader")]
    pub proof_reader: bool,
    /// Imposition scheme of every sheet side.
    #[arg(long = "proof-scheme")]
    pub proof_scheme: bool,
    /// Folding dummy.
    #[arg(long = "proof-dummy")]
    pub proof_dummy: bool,
    /// Registration test sheet of the layout given with --layout: front and back with scales
    /// for the duplex registration. Alone, with no other export.
    #[arg(long = "registration-test")]
    pub registration_test: bool,
    /// Layout (its id) for --registration-test.
    #[arg(long, value_name = "UUID")]
    pub layout: Option<String>,
    /// Version of --xjdf: 1.7, 2.1 or 2.2.
    #[arg(long = "jdf-version", value_enum, value_name = "VERSION")]
    pub jdf_version: Option<JdfVersionArg>,
    /// Paper of the folding dummy: A4, A3 or Letter.
    #[arg(long, value_enum, value_name = "PAPER")]
    pub printer: Option<Printer>,
}

impl ExportFlags {
    /// The selected exports in a fixed order.
    #[must_use]
    pub fn kinds(&self) -> Vec<ExportKind> {
        [
            (self.jdf, ExportKind::Jdf),
            (self.xjdf, ExportKind::Xjdf),
            (self.xjdf_zip, ExportKind::XjdfZip),
            (self.cip3, ExportKind::Cip3),
            (self.cut_csv, ExportKind::CutCsv),
            (self.cut_dxf, ExportKind::CutDxf),
            (self.cut_svg, ExportKind::CutSvg),
            (self.cut_plan, ExportKind::CutPlan),
            (self.report, ExportKind::Report),
            (self.report_html, ExportKind::ReportHtml),
            (self.proof_reader, ExportKind::ProofReader),
            (self.proof_scheme, ExportKind::ProofScheme),
            (self.proof_dummy, ExportKind::ProofDummy),
        ]
        .into_iter()
        .filter_map(|(on, kind)| on.then_some(kind))
        .collect()
    }
}

/// The checked selection of `export-data`.
#[derive(Clone, Debug)]
pub struct ExportSelection {
    /// The exports, in a fixed order.
    pub kinds: Vec<ExportKind>,
    /// Version of `Xjdf` (default XJDF 2.2).
    pub jdf_version: JdfVersion,
    /// Paper of `ProofDummy` (default A4).
    pub printer: Printer,
    /// The layout of the registration test sheet; then `kinds` is empty.
    pub registration: Option<LayoutId>,
    /// The `-o` argument: a file for one kind, a folder for several; without it the folder of
    /// the job.
    pub out: Option<PathBuf>,
    /// Start of the file names: the name of the job file without extension.
    pub stem: String,
}

impl ExportSelection {
    /// Checks the flags.
    ///
    /// # Errors
    /// Exit code 2: no export selected, or an option that goes with an export that is not
    /// selected.
    pub fn new(flags: &ExportFlags, out: Option<PathBuf>, stem: &str) -> Result<Self, Failure> {
        let kinds = flags.kinds();
        if flags.registration_test {
            if !kinds.is_empty() || flags.jdf_version.is_some() || flags.printer.is_some() {
                return Err(Failure::input(
                    "--registration-test cannot be combined with another export",
                ));
            }
            let Some(text) = flags.layout.as_deref() else {
                return Err(Failure::input("--registration-test needs --layout <UUID>"));
            };
            let layout = uuid::Uuid::parse_str(text)
                .map(LayoutId)
                .map_err(|_| Failure::input(format!("`{text}` is not a layout id")))?;
            return Ok(Self {
                kinds,
                jdf_version: JdfVersion::default(),
                printer: Printer::default(),
                registration: Some(layout),
                out,
                stem: stem.to_owned(),
            });
        }
        if flags.layout.is_some() {
            return Err(Failure::input("--layout goes with --registration-test"));
        }
        if kinds.is_empty() {
            return Err(Failure::input(
                "select at least one export, e.g. --jdf, --xjdf, --cip3, --cut-csv, --report or --proof-reader",
            ));
        }
        if flags.jdf_version.is_some()
            && !kinds.contains(&ExportKind::Xjdf)
            && !kinds.contains(&ExportKind::XjdfZip)
        {
            return Err(Failure::input(
                "--jdf-version goes with --xjdf or --xjdf-zip",
            ));
        }
        if flags.printer.is_some() && !kinds.contains(&ExportKind::ProofDummy) {
            return Err(Failure::input("--printer goes with --proof-dummy"));
        }
        Ok(Self {
            kinds,
            jdf_version: flags.jdf_version.unwrap_or_default().into(),
            printer: flags.printer.unwrap_or_default(),
            registration: None,
            out,
            stem: stem.to_owned(),
        })
    }

    /// Whether any selected export needs the written PDFs.
    #[must_use]
    pub fn needs_pdfs(&self) -> bool {
        self.kinds.iter().any(|k| k.needs_pdfs())
    }
}

/// The exports of `spork export-data`.
///
/// # Errors
/// See the module documentation.
pub fn write_selected_exports(
    run: &ExportRun<'_>,
    selection: &ExportSelection,
) -> Result<Exported, Failure> {
    let stem = &selection.stem;
    let mut items = Vec::new();
    for kind in &selection.kinds {
        match kind {
            ExportKind::Jdf => {
                items.push(Item::new(
                    format!("{stem}.jdf"),
                    Content::Jdf(JdfVersion::Jdf17),
                ));
            }
            ExportKind::Xjdf => {
                let extension = if selection.jdf_version == JdfVersion::Jdf17 {
                    "jdf"
                } else {
                    "xjdf"
                };
                items.push(Item::new(
                    format!("{stem}.{extension}"),
                    Content::Jdf(selection.jdf_version),
                ));
            }
            ExportKind::XjdfZip => items.push(Item::new(
                format!("{stem}.zip"),
                Content::Package(selection.jdf_version),
            )),
            ExportKind::Cip3 => items.extend(ppf_items(run, stem)),
            ExportKind::CutCsv => items.push(Item::new(format!("{stem}.csv"), Content::Csv)),
            ExportKind::CutDxf => items.push(Item::new(format!("{stem}.dxf"), Content::Dxf)),
            ExportKind::CutSvg => items.extend(svg_items(run, stem)),
            ExportKind::CutPlan => {
                items.push(Item::new(format!("{stem}-cutplan.pdf"), Content::CutPlan));
            }
            ExportKind::Report => {
                items.push(Item::new(format!("{stem}-report.pdf"), Content::Report));
            }
            ExportKind::ReportHtml => items.push(Item::new(
                format!("{stem}-report.html"),
                Content::ReportHtml,
            )),
            ExportKind::ProofReader => {
                items.push(Item::new(format!("{stem}-reader.pdf"), Content::Reader));
            }
            ExportKind::ProofScheme => {
                items.push(Item::new(format!("{stem}-scheme.pdf"), Content::Scheme));
            }
            ExportKind::ProofDummy => items.push(Item::new(
                format!("{stem}-dummy.pdf"),
                Content::Dummy(selection.printer.size()),
            )),
        }
    }
    write_items(
        run,
        items,
        selection.out.as_deref(),
        &run.prepared.default_dir,
    )
}

impl Printer {
    /// The page in points, portrait.
    #[must_use]
    pub fn size(self) -> Size {
        match self {
            Self::A4 => Size::new(595.276, 841.89),
            Self::A3 => Size::new(841.89, 1190.551),
            Self::Letter => Size::new(612.0, 792.0),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Writing

/// What one export file holds; made once its path is known.
enum Content {
    /// JDF 1.7 or XJDF.
    Jdf(JdfVersion),
    /// XJDF with the PDFs in a ZIP package.
    Package(JdfVersion),
    /// Bytes made already (CIP3, SVG).
    Bytes(Vec<u8>, Vec<Issue>, &'static str),
    /// Cut data for the guillotine.
    Csv,
    /// All sheets side by side in one DXF file.
    Dxf,
    /// Cut plan of the guillotine as PDF.
    CutPlan,
    /// Job report as PDF.
    Report,
    /// Job report as HTML.
    ReportHtml,
    /// Reader copy, composed from the sources.
    Reader,
    /// Imposition scheme as PDF.
    Scheme,
    /// Folding dummy on pages of this size.
    Dummy(Size),
}

impl Content {
    /// The `kind` of the report entry `write_items` gives for this content.
    fn kind(&self) -> &'static str {
        match self {
            Self::Jdf(JdfVersion::Jdf17) => "jdf",
            Self::Jdf(_) => "xjdf",
            Self::Package(_) => "zip",
            Self::Bytes(_, _, kind) => kind,
            Self::Csv => "csv",
            Self::Dxf => "dxf",
            Self::ReportHtml => "html",
            Self::CutPlan | Self::Report | Self::Reader | Self::Scheme | Self::Dummy(_) => "pdf",
        }
    }
}

/// One file to write.
struct Item {
    name: String,
    content: Content,
}

impl Item {
    fn new(name: String, content: Content) -> Self {
        Self { name, content }
    }
}

/// The name without its extension.
fn stem_of(name: &str) -> String {
    match name.rfind('.').filter(|&dot| dot > 0) {
        Some(dot) => name[..dot].to_owned(),
        None => name.to_owned(),
    }
}

fn producer() -> String {
    format!("Spork Imposer {}", env!("CARGO_PKG_VERSION"))
}

/// The export input with PDF references relative to the folder `base`.
fn input<'a>(
    run: &'a ExportRun<'a>,
    outputs: &'a [OutputRef],
    producer: &'a str,
) -> ExportInput<'a> {
    ExportInput {
        job: run.job,
        imposed: run.imposed,
        library: run.library,
        context: &run.ctx.context,
        producer,
        outputs,
        sources: run.sources,
    }
}

/// The job with its sources where this run read them: `path_abs` absolute, `path_rel` as an
/// export in the folder `base` reaches them (`spork_exports::relative_path`). `None` keeps the
/// absolute paths only, for a package, whose place is not known.
fn located_job(run: &ExportRun<'_>, base: Option<&Path>) -> Job {
    let base = base.map(|b| std::path::absolute(b).unwrap_or_else(|_| b.to_path_buf()));
    let mut job = run.job.clone();
    for source in &mut job.sources {
        let read = run
            .prepared
            .analyses
            .get(&source.id)
            .map_or_else(|| PathBuf::from(&source.path_abs), |a| a.path.clone());
        let path = std::path::absolute(&read).unwrap_or(read);
        if let Some(dir) = run.source_dir {
            // Moved by the service after the run: named where they will be, by absolute path,
            // since the ticket moves as well.
            let dir = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
            let moved = path
                .file_name()
                .map_or_else(|| path.clone(), |name| dir.join(name));
            source.path_abs = moved.display().to_string();
            source.path_rel = None;
            continue;
        }
        source.path_abs = path.display().to_string();
        source.path_rel = base
            .as_deref()
            .and_then(|b| spork_exports::relative_path(&path, b));
    }
    job
}

/// The written PDFs as references from an export in the folder `base`; `named` uses the bare
/// file names (inside a package).
fn outputs(run: &ExportRun<'_>, base: &Path, named: bool) -> Vec<OutputRef> {
    let base = std::path::absolute(base).unwrap_or_else(|_| base.to_path_buf());
    run.pdfs
        .iter()
        .map(|pdf| {
            let url = if named {
                spork_exports::file_url(Path::new(&package_name(&pdf.path)), Path::new(""))
            } else {
                let target = std::path::absolute(&pdf.path).unwrap_or_else(|_| pdf.path.clone());
                spork_exports::file_url(&target, &base)
            };
            let sides = pdf
                .planned
                .pages
                .iter()
                .filter_map(|page| {
                    let sheet = run.imposed.sheets.get(page.sheet as usize)?;
                    Some((sheet.id, page.side))
                })
                .collect();
            OutputRef { url, sides }
        })
        .collect()
}

/// Name of a PDF inside the package.
fn package_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || "output.pdf".to_owned(),
        |n| n.to_string_lossy().into_owned(),
    )
}

fn ppf_items(run: &ExportRun<'_>, stem: &str) -> Vec<Item> {
    let producer = producer();
    let input = input(run, &[], &producer);
    ppf::files(&input, stem)
        .into_iter()
        .map(|(name, export)| Item::new(name, Content::Bytes(export.bytes, export.issues, "ppf")))
        .collect()
}

fn svg_items(run: &ExportRun<'_>, stem: &str) -> Vec<Item> {
    let producer = producer();
    let input = input(run, &[], &producer);
    cut::svg(&input)
        .into_iter()
        .map(|(suffix, export)| {
            Item::new(
                format!("{stem}-{suffix}.svg"),
                Content::Bytes(export.bytes, export.issues, "svg"),
            )
        })
        .collect()
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), Failure> {
    std::fs::write(path, bytes)
        .map_err(|e| Failure::io(format!("cannot write {}: {e}", path.display())))
}

fn write_drawing(
    run: &ExportRun<'_>,
    drawing: &Drawing,
    path: &Path,
) -> Result<FileReport, Failure> {
    spork_pdf::drawing::write(drawing, &run.ctx.context, path)
        .map_err(|e| Failure::io(format!("cannot write {}: {e}", path.display())))?;
    FileReport::of(path, "pdf", Some(drawing.pages.len() as u64))
}

/// Writes the items: their paths from `out` or `default_dir` (as for the PDFs), existing files
/// by `job.output.on_conflict`.
fn write_items(
    run: &ExportRun<'_>,
    items: Vec<Item>,
    out: Option<&Path>,
    default_dir: &Path,
) -> Result<Exported, Failure> {
    let mut exported = Exported::default();
    if items.is_empty() {
        return Ok(exported);
    }
    let names: Vec<String> = items.iter().map(|i| i.name.clone()).collect();
    let targets = paths(
        &names,
        out,
        default_dir,
        Conflict::of(run.job.output.on_conflict),
    )?;
    let producer = producer();
    let (lang, i18n) = (run.ctx.lang, &run.ctx.i18n);
    for (item, path) in items.into_iter().zip(targets) {
        let folder = path.parent().map_or_else(PathBuf::new, Path::to_path_buf);
        let report = match item.content {
            Content::Bytes(bytes, issues, kind) => {
                write_file(&path, &bytes)?;
                exported.issues.extend(issues);
                FileReport::of(&path, kind, None)?
            }
            Content::Jdf(version) => {
                let refs = outputs(run, &folder, false);
                let job = located_job(run, Some(&folder));
                let input = ExportInput {
                    job: &job,
                    ..input(run, &refs, &producer)
                };
                let (export, kind) = if version == JdfVersion::Jdf17 {
                    (jdf::write(&input), "jdf")
                } else {
                    (xjdf::write(&input, version), "xjdf")
                };
                write_file(&path, &export.bytes)?;
                exported.issues.extend(export.issues);
                FileReport::of(&path, kind, None)?
            }
            Content::Package(version) => {
                let refs = outputs(run, &folder, true);
                let job = located_job(run, None);
                let input = ExportInput {
                    job: &job,
                    ..input(run, &refs, &producer)
                };
                let inner = if version == JdfVersion::Jdf17 {
                    format!("{}.jdf", stem_of(&item.name))
                } else {
                    format!("{}.xjdf", stem_of(&item.name))
                };
                let pdfs: Vec<(String, PathBuf)> = run
                    .pdfs
                    .iter()
                    .map(|pdf| (package_name(&pdf.path), pdf.path.clone()))
                    .collect();
                let file = std::fs::File::create(&path)
                    .map_err(|e| Failure::io(format!("cannot write {}: {e}", path.display())))?;
                let issues = xjdf::package(
                    std::io::BufWriter::new(file),
                    &input,
                    version,
                    &inner,
                    &pdfs,
                )
                .map_err(|e| Failure::io(format!("cannot write {}: {e}", path.display())))?;
                exported.issues.extend(issues);
                FileReport::of(&path, "zip", None)?
            }
            Content::Csv => {
                let export = cut::csv(&input(run, &[], &producer));
                write_file(&path, &export.bytes)?;
                exported.issues.extend(export.issues);
                FileReport::of(&path, "csv", None)?
            }
            Content::Dxf => {
                let files = cut::dxf(&input(run, &[], &producer), cut::DxfMode::SideBySide);
                let Some((_, export)) = files.into_iter().next() else {
                    continue;
                };
                write_file(&path, &export.bytes)?;
                exported.issues.extend(export.issues);
                FileReport::of(&path, "dxf", None)?
            }
            Content::CutPlan => {
                let (drawing, issues) = cut::plan_drawing(&input(run, &[], &producer), lang, i18n);
                exported.issues.extend(issues);
                if drawing.pages.is_empty() {
                    continue;
                }
                write_drawing(run, &drawing, &path)?
            }
            Content::Report | Content::ReportHtml => {
                let refs = outputs(run, &folder, false);
                let input = input(run, &refs, &producer);
                let data = report::data(&input, lang, i18n, None);
                if matches!(item.content, Content::ReportHtml) {
                    let html = report::html(&data, None).map_err(|e| {
                        Failure::internal(format!("the report template failed: {e}"))
                    })?;
                    write_file(&path, html.as_bytes())?;
                    FileReport::of(&path, "html", None)?
                } else {
                    write_drawing(run, &report::drawing(&data, lang, i18n), &path)?
                }
            }
            Content::Scheme => {
                let drawing = proof::scheme_drawing(&input(run, &[], &producer), lang, i18n);
                write_drawing(run, &drawing, &path)?
            }
            Content::Dummy(printer) => {
                let drawing =
                    proof::dummy_drawing(&input(run, &[], &producer), printer, lang, i18n);
                write_drawing(run, &drawing, &path)?
            }
            Content::Reader => {
                let Some(report) = write_reader(run, &path)? else {
                    continue;
                };
                report
            }
        };
        exported.files.push(report);
    }
    Ok(exported)
}

/// Writes the registration test sheet of `layout` (spec `engine-passer` 4): front and back
/// as the two pages of one PDF, with the correction in force for the layout printed with it.
/// The file is `-o` or `<stem>-registration.pdf` next to the job; an existing file is treated
/// by `job.output.on_conflict`.
///
/// # Errors
/// Exit code 2 for a layout without press or sheet or a sheet too small, 3 for a file that
/// cannot be written.
pub fn write_registration_test(
    run: &ExportRun<'_>,
    outlines: &[SheetOutline],
    layout: LayoutId,
    selection: &ExportSelection,
) -> Result<Exported, Failure> {
    let (lang, i18n) = (run.ctx.lang, &run.ctx.i18n);
    let titles = [
        i18n.message(lang, "registration-title-front", &[]),
        i18n.message(lang, "registration-title-back", &[]),
    ];
    let sheet = spork_session::registration_sheet(
        run.job,
        layout,
        outlines,
        [titles[0].as_str(), titles[1].as_str()],
    )
    .map_err(|e| Failure::input(format!("{e} ({})", e.code())))?;
    let names = [format!("{}-registration.pdf", selection.stem)];
    let targets = paths(
        &names,
        selection.out.as_deref(),
        &run.prepared.default_dir,
        Conflict::of(run.job.output.on_conflict),
    )?;
    let path = &targets[0];
    let count = sheet.pages.len() as u64;
    let request = ComposeRequest {
        title: run.job.meta.name.clone(),
        producer: producer(),
        context: run.ctx.context.clone(),
        settings: sheet.settings.clone(),
        sources: Vec::new(),
        sheets: sheet.imposed.sheets.clone(),
        files: vec![ComposeFile {
            path: path.display().to_string(),
            pages: sheet.pages.clone(),
            content: FileContent::All,
            header: None,
        }],
        output_intent: None,
        cut_layer: false,
    };
    spork_pdf::compose::compose(&request, &BTreeMap::new(), &mut |_, _| true)
        .map_err(compose_failure)?;
    Ok(Exported {
        files: vec![FileReport::of(path, "pdf", Some(count))?],
        issues: Vec::new(),
    })
}

/// Composes the reader copy into `path`: the spreads of `proof::reader_sheets`, one page
/// each, from the sources. `None` when the job has no finished pages.
fn write_reader(run: &ExportRun<'_>, path: &Path) -> Result<Option<FileReport>, Failure> {
    let sheets = proof::reader_sheets(run.job, run.imposed);
    if sheets.is_empty() {
        return Ok(None);
    }
    let pages = (0..sheets.len())
        .map(|i| ComposePage {
            sheet: u32::try_from(i).unwrap_or(u32::MAX),
            side: Side::Front,
            turn: Quadrant::R0,
            registration: None,
            label: None,
        })
        .collect();
    let count = sheets.len() as u64;
    let mut settings = run.job.output.clone();
    // The page is the spread itself, never a plate.
    settings.media = spork_model::output::OutputMedia::Paper;
    let request = ComposeRequest {
        title: run.job.meta.name.clone(),
        producer: producer(),
        context: run.ctx.context.clone(),
        settings,
        sources: compose_sources(run.prepared),
        sheets,
        files: vec![ComposeFile {
            path: path.display().to_string(),
            pages,
            content: FileContent::All,
            header: None,
        }],
        output_intent: None,
        cut_layer: false,
    };
    spork_pdf::compose::compose(&request, &run.prepared.passwords, &mut |_, _| true)
        .map_err(compose_failure)?;
    Ok(Some(FileReport::of(path, "pdf", Some(count))?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registration_test_is_exclusive_and_needs_a_layout() {
        let id = "00000000-0000-0000-0000-000000000001";
        let alone = ExportFlags {
            registration_test: true,
            layout: Some(id.to_owned()),
            ..ExportFlags::default()
        };
        let selection = ExportSelection::new(&alone, None, "job").unwrap();
        assert!(selection.kinds.is_empty());
        assert_eq!(selection.registration.unwrap().to_string(), id);
        for wrong in [
            ExportFlags {
                report: true,
                ..alone.clone()
            },
            ExportFlags {
                layout: None,
                ..alone.clone()
            },
            ExportFlags {
                registration_test: false,
                ..alone.clone()
            },
            ExportFlags {
                layout: Some("not-an-id".to_owned()),
                ..alone.clone()
            },
        ] {
            let failure = ExportSelection::new(&wrong, None, "job").unwrap_err();
            assert_eq!(failure.code, crate::common::EXIT_INPUT);
        }
    }

    #[test]
    fn selection_checks_the_flags() {
        let none = ExportFlags::default();
        assert!(ExportSelection::new(&none, None, "job").is_err());
        let one = ExportFlags {
            cip3: true,
            report: true,
            ..ExportFlags::default()
        };
        let selection = ExportSelection::new(&one, None, "job").unwrap();
        assert_eq!(selection.kinds, [ExportKind::Cip3, ExportKind::Report]);
        assert_eq!(selection.jdf_version, JdfVersion::Xjdf22);
        assert!(!selection.needs_pdfs());
        let wrong = ExportFlags {
            jdf_version: Some(JdfVersionArg::V21),
            ..one.clone()
        };
        assert!(ExportSelection::new(&wrong, None, "job").is_err());
        let proof = ExportFlags {
            proof_reader: true,
            xjdf: true,
            jdf_version: Some(JdfVersionArg::V17),
            ..ExportFlags::default()
        };
        let selection = ExportSelection::new(&proof, None, "job").unwrap();
        assert_eq!(selection.jdf_version, JdfVersion::Jdf17);
        assert!(!selection.needs_pdfs());
        let zip = ExportFlags {
            xjdf_zip: true,
            ..ExportFlags::default()
        };
        assert!(
            ExportSelection::new(&zip, None, "job")
                .unwrap()
                .needs_pdfs()
        );
    }
}
