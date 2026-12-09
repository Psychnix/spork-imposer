// SPDX-License-Identifier: GPL-3.0-or-later

//! The exports besides the PDF: JDF/XJDF, CIP3, cut data, report, proofs (spec `cli` 3, step 8
//! of `impose` and `export-data`, spec `exporte`).
//!
//! **Hand-over.** This module holds the data flow and the argument handling; the two
//! functions that write files are stubs marked `STUB`. To wire them, call the writers of
//! `spork_exports` with what [`ExportRun`] carries and return one [`FileReport`] per file:
//!
//! * `impose` (step 8) calls [`write_job_exports`] after the PDFs are written. It writes the
//!   exports that `job.exports` switches on (`jdf`, `cip3`, `cut_data`, `report`) into
//!   `out_dir`, the folder of the PDFs. The names come from the file name templates of the
//!   settings, rendered with `spork_engine::output::file_name` (their `FileKey` is the key of
//!   the first PDF); the caller does not number them: this function applies
//!   `job.output.on_conflict` like the PDFs (see `crate::write::paths`).
//! * `export-data` calls [`write_selected_exports`] with the exports named on the command line
//!   (`ExportSelection::kinds`); `ExportSelection::out` is the `-o` argument, a file when one
//!   kind is selected and a folder otherwise. `needs_pdfs` kinds (`--xjdf-zip`,
//!   `--proof-reader`) find the PDFs in `ExportRun::pdfs`; for all other kinds `pdfs` is empty.
//! * Both get the whole imposition in `ExportRun::imposed` (for streamed variable-data jobs
//!   it is made with `plan.impose()` first), the job (`ExportRun::job`, presets embedded in
//!   `job.overrides`, which is also `ExportRun::library`), the render context
//!   (`ExportRun::ctx.context`: `now`, user, host) and the analysis of the sources
//!   (`ExportRun::prepared.analyses`).
//! * Findings go into the returned [`Exported::issues`] (code `W_EXPORT_INCOMPLETE` and so
//!   on). I/O errors are `Failure::io` (exit code 3), a refused combination of options is
//!   `Failure::input` (exit code 2).

use std::path::{Path, PathBuf};

use clap::{Args, ValueEnum};
use spork_model::output::JdfVersion;
use spork_model::{ImposedJob, Issue, Job, LibrarySnapshots};

use crate::common::{Ctx, Failure, FileReport};
use crate::run::Prepared;
use crate::write::WrittenPdf;

/// What an export function needs of the run.
#[derive(Debug)]
#[allow(dead_code)] // read by the export wiring (see the module docs)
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
    if !job_exports_enabled(run.job) {
        return Ok(Exported::default());
    }
    // STUB: filled in with the calls of `spork_exports`.
    let _ = out_dir;
    Err(Failure::input(
        "exports are not wired yet: switch them off in the job or wait for the exports",
    ))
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
    /// Proof for the reader: the sheets with the pages marked.
    ProofReader,
    /// Proof of the scheme: the folding scheme with page numbers.
    ProofScheme,
    /// Folding dummy.
    ProofDummy,
}

impl ExportKind {
    /// Whether the export needs the written PDFs.
    #[must_use]
    pub fn needs_pdfs(self) -> bool {
        matches!(self, Self::XjdfZip | Self::ProofReader)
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
    /// Proof sheets for the reader.
    #[arg(long = "proof-reader")]
    pub proof_reader: bool,
    /// Proof of the folding scheme.
    #[arg(long = "proof-scheme")]
    pub proof_scheme: bool,
    /// Folding dummy.
    #[arg(long = "proof-dummy")]
    pub proof_dummy: bool,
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
#[allow(dead_code)] // read by the export wiring (see the module docs)
pub struct ExportSelection {
    /// The exports, in a fixed order.
    pub kinds: Vec<ExportKind>,
    /// Version of `Xjdf` (default XJDF 2.2).
    pub jdf_version: JdfVersion,
    /// Paper of `ProofDummy` (default A4).
    pub printer: Printer,
    /// The `-o` argument: a file for one kind, a folder for several; without it the folder of
    /// the job.
    pub out: Option<PathBuf>,
}

impl ExportSelection {
    /// Checks the flags.
    ///
    /// # Errors
    /// Exit code 2: no export selected, or an option that goes with an export that is not
    /// selected.
    pub fn new(flags: &ExportFlags, out: Option<PathBuf>) -> Result<Self, Failure> {
        let kinds = flags.kinds();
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
            out,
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
    // STUB: filled in with the calls of `spork_exports`.
    let _ = (run, selection);
    Err(Failure::input(
        "exports are not wired yet: export-data has nothing to write",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_checks_the_flags() {
        let none = ExportFlags::default();
        assert!(ExportSelection::new(&none, None).is_err());
        let one = ExportFlags {
            cip3: true,
            report: true,
            ..ExportFlags::default()
        };
        let selection = ExportSelection::new(&one, None).unwrap();
        assert_eq!(selection.kinds, [ExportKind::Cip3, ExportKind::Report]);
        assert_eq!(selection.jdf_version, JdfVersion::Xjdf22);
        assert!(!selection.needs_pdfs());
        let wrong = ExportFlags {
            jdf_version: Some(JdfVersionArg::V21),
            ..one.clone()
        };
        assert!(ExportSelection::new(&wrong, None).is_err());
        let proof = ExportFlags {
            proof_reader: true,
            xjdf: true,
            jdf_version: Some(JdfVersionArg::V17),
            ..ExportFlags::default()
        };
        let selection = ExportSelection::new(&proof, None).unwrap();
        assert_eq!(selection.jdf_version, JdfVersion::Jdf17);
        assert!(selection.needs_pdfs());
    }
}
