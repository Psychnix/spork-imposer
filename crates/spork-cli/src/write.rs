// SPDX-License-Identifier: GPL-3.0-or-later

//! Step 7 of `impose` (spec `cli` 3 and 6): plan the output files, name them, decide what to
//! do with files that exist, and compose the PDFs in this process.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use spork_engine::output::{PlannedFile, plan_output, press_output};
use spork_model::compose::{ComposeFile, ComposeRequest, ComposeSource};
use spork_model::output::{CutDataFormat, FileConflict, SheetOrder, SplitMode};
use spork_model::{ImposedJob, Issue};
use spork_pdf::compose::{ComposeError, compose, compose_stream};

use crate::common::{Ctx, Failure, FileReport};
use crate::run::{Planned, Prepared};

/// A PDF written by the run, with what the exports need to know about it.
#[derive(Clone, Debug)]
pub struct WrittenPdf {
    /// Where it is.
    pub path: PathBuf,
    /// The planned file: key and pages.
    pub planned: PlannedFile,
    /// The report entry (kind `pdf`, pages, hash).
    pub report: FileReport,
}

/// What writing the PDFs gave.
#[derive(Debug, Default)]
pub struct Written {
    /// The files, in output order.
    pub files: Vec<WrittenPdf>,
    /// Findings of the composition: of single sheets (variable data) and of the PDF/X checks.
    pub issues: Vec<Issue>,
}

/// How an existing file is treated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conflict {
    /// Replace it.
    Overwrite,
    /// Write `name-2.pdf` instead.
    Number,
    /// Stop (exit code 3).
    Fail,
}

impl Conflict {
    /// The setting of the job; a job that would ask fails in a headless run.
    #[must_use]
    pub fn of(setting: FileConflict) -> Self {
        match setting {
            FileConflict::Overwrite => Self::Overwrite,
            FileConflict::Number => Self::Number,
            FileConflict::Ask => Self::Fail,
        }
    }
}

/// The product of the file name templates of a planned output, repeated names numbered
/// (the same function names the files of the slice `output_files`).
#[must_use]
pub fn names(ctx: &Ctx, prepared: &Prepared, files: &[PlannedFile]) -> Vec<String> {
    spork_session::file_names(&prepared.job, &ctx.context, files)
}

fn numbered_path(path: &Path, n: u32) -> PathBuf {
    let name = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    path.with_file_name(spork_session::numbered_name(&name, n))
}

/// The paths of the output files: `-o` is the file itself when exactly one file results and
/// `-o` is no folder, else a folder; without `-o` the files go to `default_dir`. The folder is
/// created when missing. Files that exist are treated by `conflict`.
///
/// # Errors
/// Exit code 3: a folder that cannot be created, or a file that exists with `Fail`.
pub fn paths(
    names: &[String],
    out: Option<&Path>,
    default_dir: &Path,
    conflict: Conflict,
) -> Result<Vec<PathBuf>, Failure> {
    let chosen = planned_paths(names, out, default_dir, conflict)?;
    for path in &chosen {
        let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) else {
            continue;
        };
        std::fs::create_dir_all(dir)
            .map_err(|e| Failure::io(format!("cannot create folder {}: {e}", dir.display())))?;
    }
    Ok(chosen)
}

/// The paths [`paths`] would give, without creating a folder or touching a file (`--dry-run`).
///
/// # Errors
/// Exit code 3: a file that exists with `Fail`.
pub fn planned_paths(
    names: &[String],
    out: Option<&Path>,
    default_dir: &Path,
    conflict: Conflict,
) -> Result<Vec<PathBuf>, Failure> {
    planned_paths_after(names, out, default_dir, conflict, &BTreeSet::new())
}

/// [`planned_paths`] as if the files of `reserved` existed already: the PDFs a dry run plans
/// before the exports, which the real run has written by then.
///
/// # Errors
/// Exit code 3: a file that exists or is reserved, with `Fail`.
pub fn planned_paths_after(
    names: &[String],
    out: Option<&Path>,
    default_dir: &Path,
    conflict: Conflict,
    reserved: &BTreeSet<PathBuf>,
) -> Result<Vec<PathBuf>, Failure> {
    let exists = |path: &Path| path.exists() || reserved.contains(path);
    let as_file = match out {
        Some(path) if names.len() == 1 => {
            let folder = path.is_dir()
                || path
                    .as_os_str()
                    .to_string_lossy()
                    .ends_with(['/', std::path::MAIN_SEPARATOR]);
            (!folder).then(|| path.to_path_buf())
        }
        _ => None,
    };
    let mut chosen: Vec<PathBuf> = match as_file {
        Some(file) => vec![file],
        None => {
            let dir = out.unwrap_or(default_dir);
            names.iter().map(|n| dir.join(n)).collect()
        }
    };
    let mut taken: BTreeSet<PathBuf> = BTreeSet::new();
    for path in &mut chosen {
        if exists(path) {
            match conflict {
                Conflict::Overwrite => {}
                Conflict::Fail => {
                    return Err(Failure::io(format!(
                        "{} exists already (--on-conflict fail)",
                        path.display()
                    )));
                }
                Conflict::Number => {
                    let mut n = 2;
                    let mut candidate = numbered_path(path, n);
                    while exists(&candidate) || taken.contains(&candidate) {
                        n += 1;
                        candidate = numbered_path(path, n);
                    }
                    *path = candidate;
                }
            }
        }
        taken.insert(path.clone());
    }
    Ok(chosen)
}

/// The sources of the job as the composition needs them.
pub fn compose_sources(prepared: &Prepared) -> Vec<ComposeSource> {
    prepared
        .job
        .sources
        .iter()
        .filter_map(|source| {
            let analysed = prepared.analyses.get(&source.id)?;
            Some(ComposeSource {
                id: source.id,
                path: analysed.path.display().to_string(),
                kind: source.kind,
                fallback_dpi: source.fallback_dpi,
                analysis: analysed.analysis.clone(),
            })
        })
        .collect()
}

/// The request that writes the planned files to `paths` (one path per planned file). Streamed
/// output leaves `sheets` empty and sets the headers.
#[must_use]
pub fn request(
    ctx: &Ctx,
    prepared: &Prepared,
    planned: &Planned,
    files: &[PlannedFile],
    paths: &[PathBuf],
    imposed: Option<&ImposedJob>,
) -> ComposeRequest {
    let mut request = ComposeRequest {
        title: prepared.job.meta.name.clone(),
        producer: format!("Spork Imposer {}", env!("CARGO_PKG_VERSION")),
        context: ctx.context.clone(),
        settings: prepared.job.output.clone(),
        sources: compose_sources(prepared),
        sheets: imposed.map_or_else(Vec::new, |i| i.sheets.clone()),
        files: files
            .iter()
            .zip(paths)
            .map(|(file, path)| ComposeFile {
                path: path.display().to_string(),
                pages: file.pages.clone(),
                content: file.key.content,
                header: None,
            })
            .collect(),
        output_intent: None,
        // Cut data as a PDF layer (`job.exports.cut_data`, format `pdf_layer`).
        cut_layer: prepared
            .job
            .exports
            .cut_data
            .as_ref()
            .is_some_and(|c| c.format == CutDataFormat::PdfLayer),
    };
    if imposed.is_none() {
        planned.plan.set_headers(&mut request);
    }
    request
}

/// Plans the output files of the job.
#[must_use]
pub fn plan_files(prepared: &Prepared, planned: &Planned) -> Vec<PlannedFile> {
    spork_session::plan_files(&prepared.job, &planned.plan.outlines())
}

/// The file of the preview of one sheet: one file with the front and then the back, whatever
/// the job says about splitting its output into files or ordering the sides. The window that
/// shows the preview reads the front as page 1 and the back as page 2 of the one file it is
/// given. The pages themselves (turns, registration) are those of the full output.
fn plan_sheet_files(prepared: &Prepared, planned: &Planned) -> Vec<PlannedFile> {
    let settings = spork_model::output::OutputSettings {
        split: SplitMode::Single,
        sheet_order: SheetOrder::Ascending,
        separate_variable_data: false,
        ..prepared.job.output.clone()
    };
    plan_output(&planned.plan.outlines(), &settings, &|s| {
        press_output(&prepared.job, &prepared.job.overrides, s.id.layout)
    })
}

/// Whether the job's records go through the streaming output (spec `vdp` 8).
#[must_use]
pub fn streams(prepared: &Prepared) -> bool {
    prepared.records.is_some() && prepared.job.layouts.iter().any(|l| l.variable_data)
}

/// The files of the output reduced to the pages of sheet `only` (job order, from 0): files
/// without a page of it drop out, and the pages refer to the one sheet kept.
fn restrict(files: Vec<PlannedFile>, only: usize) -> Vec<PlannedFile> {
    files
        .into_iter()
        .filter_map(|mut file| {
            file.pages.retain(|page| page.sheet as usize == only);
            for page in &mut file.pages {
                page.sheet = 0;
            }
            (!file.pages.is_empty()).then_some(file)
        })
        .collect()
}

/// The planned files of a run, and for the preview of one sheet the imposition of just that
/// sheet (see [`write_pdfs`]).
///
/// # Errors
/// Exit code 2 for a sheet that does not exist, or a single sheet with variable data.
fn output_files(
    prepared: &Prepared,
    planned: &Planned,
    imposed: Option<&ImposedJob>,
    only_sheet: Option<usize>,
) -> Result<(Vec<PlannedFile>, Option<ImposedJob>), Failure> {
    let mut files = if only_sheet.is_some() {
        plan_sheet_files(prepared, planned)
    } else {
        plan_files(prepared, planned)
    };
    // The one sheet of a preview, as the whole imposition of a job of one sheet.
    let single: Option<ImposedJob> = match (only_sheet, imposed) {
        (Some(n), Some(all)) => {
            let sheet = all
                .sheets
                .get(n)
                .ok_or_else(|| Failure::input(format!("the job has no sheet {}", n + 1)))?;
            files = restrict(files, n);
            Some(ImposedJob {
                sheets: vec![sheet.clone()],
                ..ImposedJob::default()
            })
        }
        (Some(_), None) => {
            return Err(Failure::input(
                "a single sheet cannot be written with variable data",
            ));
        }
        (None, _) => None,
    };
    Ok((files, single))
}

/// The PDFs [`write_pdfs`] would write, with their paths; nothing is created (`--dry-run`).
///
/// # Errors
/// Those of [`write_pdfs`] that do not come from composing.
pub fn planned_pdfs(
    ctx: &Ctx,
    prepared: &Prepared,
    planned: &Planned,
    imposed: Option<&ImposedJob>,
    out: Option<&Path>,
    conflict: Conflict,
    only_sheet: Option<usize>,
) -> Result<Vec<(PathBuf, PlannedFile)>, Failure> {
    let (files, _) = output_files(prepared, planned, imposed, only_sheet)?;
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let names = names(ctx, prepared, &files);
    let paths = planned_paths(&names, out, &prepared.default_dir, conflict)?;
    Ok(paths.into_iter().zip(files).collect())
}

/// Composes the PDFs.
///
/// `imposed` is the whole imposition for ordinary jobs and `None` for variable data, whose
/// sheets are made one at a time while the files are written. With `only_sheet` (from 0, in
/// job order: the layouts one after the other, whatever `sheet_order` does to the files) only
/// the pages of that sheet are written, as the preview of a sheet, in one file with the front
/// first whatever the split of the job; it needs `imposed`.
///
/// # Errors
/// Exit code 3 when a file cannot be written, 2 for a source that needs a password, 4 for the
/// rest.
pub fn write_pdfs(
    ctx: &Ctx,
    prepared: &Prepared,
    planned: &Planned,
    imposed: Option<&ImposedJob>,
    out: Option<&Path>,
    conflict: Conflict,
    only_sheet: Option<usize>,
) -> Result<Written, Failure> {
    let (files, single) = output_files(prepared, planned, imposed, only_sheet)?;
    let imposed = single.as_ref().or(imposed);
    if files.is_empty() {
        return Ok(Written::default());
    }
    let names = names(ctx, prepared, &files);
    let paths = paths(&names, out, &prepared.default_dir, conflict)?;
    let request = request(ctx, prepared, planned, &files, &paths, imposed);

    let mut issues = Vec::new();
    let result = match imposed {
        Some(_) => compose(&request, &prepared.passwords, &mut |_, _| true),
        None => compose_stream(
            &request,
            &prepared.passwords,
            &mut |index| {
                let (sheet, found) = planned
                    .plan
                    .sheet(index as usize)
                    .ok_or_else(|| ComposeError::Missing(format!("sheet {index}")))?;
                issues.extend(found);
                Ok(sheet)
            },
            &mut |_, _| true,
        ),
    }
    .map_err(compose_failure)?;
    issues.extend(result.issues);

    let mut written = Written {
        files: Vec::new(),
        issues: dedup(issues),
    };
    for (planned_file, path) in files.into_iter().zip(paths) {
        let pages = planned_file.pages.len() as u64;
        let report = FileReport::of(&path, "pdf", Some(pages))?;
        written.files.push(WrittenPdf {
            path,
            planned: planned_file,
            report,
        });
    }
    Ok(written)
}

fn dedup(issues: Vec<Issue>) -> Vec<Issue> {
    let mut seen: Vec<Issue> = Vec::new();
    for issue in issues {
        if !seen.contains(&issue) {
            seen.push(issue);
        }
    }
    seen
}

/// The exit code of a composition error.
pub fn compose_failure(error: ComposeError) -> Failure {
    match error {
        ComposeError::Io { .. } | ComposeError::Write(_) => Failure::io(error.to_string()),
        ComposeError::Password(_)
        | ComposeError::OutputIsSource(_)
        | ComposeError::Image { .. }
        | ComposeError::MarkFile { .. } => Failure::input(error.to_string()),
        other => Failure::internal(format!("composing the output failed: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_files_follow_the_conflict_setting() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.pdf"), b"x").unwrap();
        std::fs::write(dir.path().join("a-2.pdf"), b"x").unwrap();
        let names = vec!["a.pdf".to_owned(), "b.pdf".to_owned()];
        let over = paths(
            &names,
            Some(dir.path()),
            Path::new("."),
            Conflict::Overwrite,
        )
        .unwrap();
        assert_eq!(over, [dir.path().join("a.pdf"), dir.path().join("b.pdf")]);
        let numbered = paths(&names, Some(dir.path()), Path::new("."), Conflict::Number).unwrap();
        assert_eq!(
            numbered,
            [dir.path().join("a-3.pdf"), dir.path().join("b.pdf")]
        );
        let failure = paths(&names, Some(dir.path()), Path::new("."), Conflict::Fail).unwrap_err();
        assert_eq!(failure.code, crate::common::EXIT_IO);
    }

    #[test]
    fn one_file_may_be_named_by_the_output_argument() {
        let dir = tempfile::tempdir().unwrap();
        let one = vec!["job.pdf".to_owned()];
        let file = dir.path().join("mine.pdf");
        assert_eq!(
            paths(&one, Some(&file), Path::new("."), Conflict::Overwrite).unwrap(),
            [file]
        );
        // An existing folder gets the computed name.
        assert_eq!(
            paths(&one, Some(dir.path()), Path::new("."), Conflict::Overwrite).unwrap(),
            [dir.path().join("job.pdf")]
        );
        // Several files go into a folder that is made.
        let two = vec!["a.pdf".to_owned(), "b.pdf".to_owned()];
        let folder = dir.path().join("neu");
        assert_eq!(
            paths(&two, Some(&folder), Path::new("."), Conflict::Overwrite).unwrap(),
            [folder.join("a.pdf"), folder.join("b.pdf")]
        );
        assert!(folder.is_dir());
        // Without -o the default folder is used.
        assert_eq!(
            paths(&one, None, dir.path(), Conflict::Overwrite).unwrap(),
            [dir.path().join("job.pdf")]
        );
    }
}
