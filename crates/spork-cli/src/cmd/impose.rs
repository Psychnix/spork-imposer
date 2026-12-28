// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork impose` and `spork export-data` (spec `cli` 3).

use std::path::{Path, PathBuf};

use clap::{Args, ValueEnum};
use spork_model::output::FileConflict;
use spork_model::{ImposedJob, Issue};

use crate::common::{Ctx, Failure, FileReport, Outcome, count_line, dedup_issues, has_errors};
use crate::exports::{
    ExportFlags, ExportRun, ExportSelection, job_exports_enabled, planned_job_exports,
    write_job_exports, write_registration_test, write_selected_exports,
};
use crate::run::{Inputs, Planned, Prepared, plan, prepare};
use crate::write::{Conflict, Written, planned_pdfs, streams, write_pdfs};

/// How an output file that exists is treated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum ConflictArg {
    /// Replace it.
    Overwrite,
    /// Write `name-2.pdf` instead.
    Number,
    /// Stop with exit code 3.
    Fail,
}

impl From<ConflictArg> for Conflict {
    fn from(arg: ConflictArg) -> Self {
        match arg {
            ConflictArg::Overwrite => Self::Overwrite,
            ConflictArg::Number => Self::Number,
            ConflictArg::Fail => Self::Fail,
        }
    }
}

/// Arguments of `spork impose`.
#[derive(Debug, Args)]
pub struct ImposeArgs {
    /// The job file, then input files that replace its sources in order; with --template only
    /// input files.
    #[arg(value_name = "JOB|INPUT")]
    pub inputs: Vec<PathBuf>,
    /// Make the job from a template: its id or the path of a *.spork-template.
    #[arg(long, value_name = "ID|FILE")]
    pub template: Option<String>,
    /// Output file (one file results) or folder (several); default: next to the job or the
    /// first input.
    #[arg(short, long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Change the job: name=value for a template, <json-pointer>=<json> for a job; may be
    /// repeated.
    #[arg(long = "set", value_name = "K=V")]
    pub set: Vec<String>,
    /// Output profile (library id) to take the output settings from.
    #[arg(long, value_name = "ID")]
    pub profile: Option<String>,
    /// Data file (CSV or spreadsheet) for variable data; replaces the data of the job.
    #[arg(long, value_name = "FILE")]
    pub data: Option<PathBuf>,
    /// File with lines `<file name><TAB><password>` for encrypted sources; `-` reads the lines from the standard input.
    #[arg(long = "password-file", value_name = "FILE")]
    pub password_file: Option<PathBuf>,
    /// What to do with output files that exist (default: the setting of the job).
    #[arg(long = "on-conflict", value_enum, value_name = "MODE")]
    pub on_conflict: Option<ConflictArg>,
    /// Write only the pages of sheet N (counted from 1 over the sheets of the job, layout after
    /// layout; the order of the sheets in the files does not change the number) and none of the
    /// exports of the job, for a preview. Not with variable data.
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
    pub sheet: Option<u32>,
    /// Use only these pages of an input file, e.g. `book.pdf=1-8, 13`; may be repeated. The
    /// file is named as given or by its name. Only with --template.
    #[arg(long = "pages", value_name = "FILE=RANGE")]
    pub pages: Vec<String>,
    /// Check the job and name the output files without writing anything.
    #[arg(long = "dry-run")]
    pub dry_run: bool,
    /// Folder where the input files will lie after the run, for a service that moves them:
    /// job tickets name each source by its file name in this folder, as an absolute path.
    #[arg(long = "source-dir", value_name = "DIR")]
    pub source_dir: Option<PathBuf>,
}

/// Arguments of `spork export-data`.
#[derive(Debug, Args)]
pub struct ExportDataArgs {
    /// The job file.
    #[arg(value_name = "JOB")]
    pub job: PathBuf,
    /// The exports to write.
    #[command(flatten)]
    pub flags: ExportFlags,
    /// Output file (one export) or folder (several); default: next to the job.
    #[arg(short, long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Change the job: <json-pointer>=<json>; may be repeated.
    #[arg(long = "set", value_name = "K=V")]
    pub set: Vec<String>,
    /// Data file for variable data.
    #[arg(long, value_name = "FILE")]
    pub data: Option<PathBuf>,
    /// File with lines `<file name><TAB><password>` for encrypted sources; `-` reads the lines from the standard input.
    #[arg(long = "password-file", value_name = "FILE")]
    pub password_file: Option<PathBuf>,
}

/// Prepares and plans; the findings so far.
fn load_and_plan(ctx: &Ctx, inputs: &Inputs<'_>) -> Result<(Prepared, Planned), Failure> {
    let library = ctx.library();
    let prepared = prepare(ctx, &library, inputs)?;
    let planned = plan(ctx, &prepared);
    Ok((prepared, planned))
}

fn split_inputs(args: &ImposeArgs) -> Result<(Option<&Path>, &[PathBuf]), Failure> {
    if args.template.is_some() {
        return Ok((None, &args.inputs));
    }
    match args.inputs.split_first() {
        Some((job, rest)) => Ok((Some(job.as_path()), rest)),
        None => Err(Failure::input(
            "give a job file or --template (see `spork impose --help`)",
        )),
    }
}

/// `spork impose`.
///
/// # Errors
/// See spec `cli` 2.
pub fn run(ctx: &Ctx, args: &ImposeArgs) -> Result<Outcome, Failure> {
    let (job, files) = split_inputs(args)?;
    let (mut prepared, planned) = load_and_plan(
        ctx,
        &Inputs {
            job,
            template: args.template.as_deref(),
            files,
            set: &args.set,
            profile: args.profile.as_deref(),
            data: args.data.as_deref(),
            password_file: args.password_file.as_deref(),
            pages: &args.pages,
            auto_layout: true,
        },
    )?;
    if let Some(mode) = args.on_conflict {
        prepared.job.output.on_conflict = match mode {
            ConflictArg::Overwrite => FileConflict::Overwrite,
            ConflictArg::Number => FileConflict::Number,
            ConflictArg::Fail => FileConflict::Ask,
        };
    }
    let conflict = Conflict::of(prepared.job.output.on_conflict);

    // Steps 6 and 7: plan, stop on errors, compose.
    let mut issues = prepared.issues.clone();
    let streamed = streams(&prepared);
    let imposed = if streamed {
        issues.extend(planned.issues.clone());
        None
    } else {
        let imposed = planned.plan.impose();
        issues.extend(imposed.issues.clone());
        Some(imposed)
    };
    let issues = dedup_issues(issues);
    if has_errors(&issues) {
        return Err(Failure::check(issues));
    }
    let only_sheet = match args.sheet {
        None => None,
        Some(_) if streamed => {
            return Err(Failure::input("--sheet cannot be used with variable data"));
        }
        Some(n) => {
            let n = (n - 1) as usize;
            let count = planned.plan.len();
            if n >= count {
                return Err(Failure::input(format!(
                    "the job has {count} sheet(s); --sheet {} is too large",
                    n + 1
                )));
            }
            Some(n)
        }
    };
    if args.dry_run {
        return dry_run(
            ctx, args, &prepared, &planned, imposed, issues, conflict, only_sheet,
        );
    }
    let written = write_pdfs(
        ctx,
        &prepared,
        &planned,
        imposed.as_ref(),
        args.output.as_deref(),
        conflict,
        only_sheet,
    )?;
    let mut outcome = Outcome {
        stats: Some(planned.plan.stats()),
        ..Outcome::default()
    };
    outcome.issues = dedup_issues(issues.into_iter().chain(written.issues.iter().cloned()));
    outcome.files = written.files.iter().map(|f| f.report.clone()).collect();

    // Step 8: the exports the job switches on; a preview of one sheet writes none.
    if only_sheet.is_none() && job_exports_enabled(&prepared.job) {
        let imposed = imposed.unwrap_or_else(|| planned.plan.impose());
        let out_dir = written
            .files
            .first()
            .and_then(|f| f.path.parent())
            .map_or_else(|| prepared.default_dir.clone(), Path::to_path_buf);
        let sources = prepared.metas();
        let exported = write_job_exports(
            &ExportRun {
                ctx,
                prepared: &prepared,
                job: &prepared.job,
                imposed: &imposed,
                library: &prepared.job.overrides,
                pdfs: &written.files,
                sources: &sources,
                source_dir: args.source_dir.as_deref(),
            },
            &out_dir,
        )?;
        outcome.files.extend(exported.files);
        outcome.issues = dedup_issues(outcome.issues.into_iter().chain(exported.issues));
    }
    describe(&mut outcome, &written);
    Ok(outcome)
}

/// `--dry-run`: the files the run would write, in the same shape, without hashes.
#[allow(clippy::too_many_arguments)] // the state of `run` after step 6
fn dry_run(
    ctx: &Ctx,
    args: &ImposeArgs,
    prepared: &Prepared,
    planned: &Planned,
    imposed: Option<ImposedJob>,
    issues: Vec<Issue>,
    conflict: Conflict,
    only_sheet: Option<usize>,
) -> Result<Outcome, Failure> {
    let pdfs = planned_pdfs(
        ctx,
        prepared,
        planned,
        imposed.as_ref(),
        args.output.as_deref(),
        conflict,
        only_sheet,
    )?;
    let mut outcome = Outcome {
        stats: Some(planned.plan.stats()),
        issues,
        ..Outcome::default()
    };
    outcome.files = pdfs
        .iter()
        .map(|(path, file)| FileReport::planned(path, "pdf", Some(file.pages.len() as u64)))
        .collect();
    if only_sheet.is_none() && job_exports_enabled(&prepared.job) {
        let imposed = imposed.unwrap_or_else(|| planned.plan.impose());
        let out_dir = pdfs
            .first()
            .and_then(|(path, _)| path.parent())
            .map_or_else(|| prepared.default_dir.clone(), Path::to_path_buf);
        let sources = prepared.metas();
        let exports = planned_job_exports(
            &ExportRun {
                ctx,
                prepared,
                job: &prepared.job,
                imposed: &imposed,
                library: &prepared.job.overrides,
                pdfs: &[],
                sources: &sources,
                source_dir: args.source_dir.as_deref(),
            },
            pdfs.first().map(|(_, file)| file.key),
            &out_dir,
            &pdfs.iter().map(|(path, _)| path.clone()).collect(),
        )?;
        outcome.files.extend(exports);
    }
    outcome.text = outcome.files.iter().map(|f| f.path.clone()).collect();
    Ok(outcome)
}

fn describe(outcome: &mut Outcome, written: &Written) {
    if outcome.files.is_empty() {
        outcome.line("The job gives no output files.");
    } else {
        outcome.line(format!("Wrote {} file(s):", outcome.files.len()));
        let lines: Vec<String> = outcome
            .files
            .iter()
            .map(|f| match f.pages {
                Some(pages) => format!("  {} ({}, {pages} page(s))", f.path, f.kind),
                None => format!("  {} ({})", f.path, f.kind),
            })
            .collect();
        outcome.text.extend(lines);
    }
    let _ = written;
    let summary = count_line(&outcome.issues);
    outcome.line(format!("Findings: {summary}"));
}

/// `spork export-data`.
///
/// # Errors
/// See spec `cli` 2.
pub fn run_export_data(ctx: &Ctx, args: &ExportDataArgs) -> Result<Outcome, Failure> {
    let stem = args
        .job
        .file_stem()
        .map_or_else(|| "job".to_owned(), |s| s.to_string_lossy().into_owned());
    let selection = ExportSelection::new(&args.flags, args.output.clone(), &stem)?;
    let (prepared, planned) = load_and_plan(
        ctx,
        &Inputs {
            job: Some(&args.job),
            files: &[],
            set: &args.set,
            data: args.data.as_deref(),
            password_file: args.password_file.as_deref(),
            ..Inputs::default()
        },
    )?;
    let imposed = planned.plan.impose();
    let issues = dedup_issues(
        prepared
            .issues
            .iter()
            .cloned()
            .chain(imposed.issues.clone()),
    );
    if has_errors(&issues) {
        return Err(Failure::check(issues));
    }
    if let Some(layout) = selection.registration {
        let sources = prepared.metas();
        let exported = write_registration_test(
            &ExportRun {
                ctx,
                prepared: &prepared,
                job: &prepared.job,
                imposed: &imposed,
                library: &prepared.job.overrides,
                pdfs: &[],
                sources: &sources,
                source_dir: None,
            },
            &planned.plan.outlines(),
            layout,
            &selection,
        )?;
        let mut outcome = Outcome {
            stats: Some(planned.plan.stats()),
            files: exported.files,
            ..Outcome::default()
        };
        outcome.issues = dedup_issues(issues.into_iter().chain(exported.issues));
        describe(&mut outcome, &Written::default());
        return Ok(outcome);
    }
    // The PDFs only for the package that holds them: alone in a temporary folder, with other
    // exports into their folder.
    let temporary = if selection.needs_pdfs() && selection.kinds.len() == 1 {
        Some(
            tempfile::tempdir()
                .map_err(|e| Failure::io(format!("cannot create a temporary folder: {e}")))?,
        )
    } else {
        None
    };
    let written = if selection.needs_pdfs() {
        let folder = match (&temporary, &selection.out) {
            (Some(dir), _) => dir.path().to_path_buf(),
            (None, Some(out)) => out.clone(),
            (None, None) => prepared.default_dir.clone(),
        };
        std::fs::create_dir_all(&folder)
            .map_err(|e| Failure::io(format!("cannot create folder {}: {e}", folder.display())))?;
        write_pdfs(
            ctx,
            &prepared,
            &planned,
            Some(&imposed),
            Some(&folder),
            Conflict::of(prepared.job.output.on_conflict),
            None,
        )?
    } else {
        Written::default()
    };
    let sources = prepared.metas();
    let exported = write_selected_exports(
        &ExportRun {
            ctx,
            prepared: &prepared,
            job: &prepared.job,
            imposed: &imposed,
            library: &prepared.job.overrides,
            pdfs: &written.files,
            sources: &sources,
            source_dir: None,
        },
        &selection,
    )?;
    let mut outcome = Outcome {
        stats: Some(planned.plan.stats()),
        ..Outcome::default()
    };
    // PDFs in a temporary folder are only inside the package.
    outcome.files = written
        .files
        .iter()
        .filter(|_| temporary.is_none())
        .map(|f| f.report.clone())
        .chain(exported.files)
        .collect();
    outcome.issues = dedup_issues(
        issues
            .into_iter()
            .chain(written.issues.iter().cloned())
            .chain(exported.issues),
    );
    describe(&mut outcome, &written);
    Ok(outcome)
}
