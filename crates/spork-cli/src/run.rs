// SPDX-License-Identifier: GPL-3.0-or-later

//! Steps 1 to 6 of `impose` (spec `cli` 3), shared by `impose`, `export-data`, `render`,
//! `validate`, `suggest` and `template apply`: load the job or make it from a template,
//! analyse the sources, open the data, apply profile and `--set`, embed the presets, plan.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use spork_data::DataSet;
use spork_engine::{ImposePlan, Input, MonoMeasure, Records};
use spork_expr::PageRange;
use spork_geom::{Length, Size};
use spork_library::{InputFile, Library, TemplateError, instantiate, set_pointer};
use spork_model::analysis::{CheckOptions, SourceAnalysis, SourceMeta};
use spork_model::job::{PageKind, SourceKind, SourceStatus};
use spork_model::{
    Asset, AssetId, AssetKind, AssetRef, DataFormat, DataSource, Issue, IssueCode, IssueLoc, Job,
    JobTemplate, SeededIdGen, SourceDoc, SourceId, load_job, load_template,
};
use spork_pdf::analyze::{AnalyzeError, analyze_with};
use spork_pdf::image::ImageOptions;

use crate::auto_layout;
use crate::common::{Ctx, Failure, read_text};

/// What names the job: a job file or a template, the input files and the changes.
#[derive(Clone, Copy, Debug, Default)]
pub struct Inputs<'a> {
    /// The job file.
    pub job: Option<&'a Path>,
    /// Template: id or path of a `*.spork-template`.
    pub template: Option<&'a str>,
    /// Input files; they replace the sources of a job or feed a template.
    pub files: &'a [PathBuf],
    /// `--set` arguments.
    pub set: &'a [String],
    /// `--profile`.
    pub profile: Option<&'a str>,
    /// `--data`.
    pub data: Option<&'a Path>,
    /// `--password-file`.
    pub password_file: Option<&'a Path>,
    /// `--pages <file>=<range>`; only with a template.
    pub pages: &'a [String],
    /// Plan the layouts of a template with `auto_layout` (spec `hotfolder` 6.2).
    pub auto_layout: bool,
}

/// A source with its analysis.
#[derive(Debug)]
pub struct Analysed {
    /// The file to read.
    pub path: PathBuf,
    /// Its analysis.
    pub analysis: SourceAnalysis,
}

/// The job, ready to plan.
pub struct Prepared {
    /// The job with its presets embedded.
    pub job: Job,
    /// The job file, if the job came from one.
    #[allow(dead_code)] // kept for the exports (job file name)
    pub job_file: Option<PathBuf>,
    /// Folder for output without `-o`: next to the job file, else next to the first input.
    pub default_dir: PathBuf,
    /// Analysis of every source that could be read.
    pub analyses: BTreeMap<SourceId, Analysed>,
    /// Passwords of encrypted sources.
    pub passwords: BTreeMap<SourceId, String>,
    /// Findings of the analysis and the presets.
    pub issues: Vec<Issue>,
    /// The records of the data source, if any.
    pub records: Option<Arc<dyn Records>>,
}

impl std::fmt::Debug for Prepared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Prepared")
            .field("job", &self.job.id)
            .field("sources", &self.analyses.len())
            .finish_non_exhaustive()
    }
}

impl Prepared {
    /// The analysis of each source in the form the engine takes.
    #[must_use]
    pub fn metas(&self) -> BTreeMap<SourceId, SourceMeta> {
        self.analyses
            .iter()
            .map(|(id, a)| (*id, a.analysis.meta.clone()))
            .collect()
    }
}

/// The planned job.
pub struct Planned {
    /// The plan.
    pub plan: ImposePlan,
    /// Findings of the engine (without those of single sheets).
    pub issues: Vec<Issue>,
}

impl std::fmt::Debug for Planned {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Planned")
            .field("sheets", &self.plan.len())
            .finish_non_exhaustive()
    }
}

/// Plans the job (step 6).
#[must_use]
pub fn plan(ctx: &Ctx, prepared: &Prepared) -> Planned {
    let metas = prepared.metas();
    let plan = spork_engine::plan(&Input {
        job: &prepared.job,
        sources: &metas,
        library: &prepared.job.overrides,
        context: &ctx.context,
        measure: Arc::new(MonoMeasure),
        mark_files: &BTreeMap::new(),
        records: prepared.records.clone(),
    });
    let issues = plan.issues().to_vec();
    Planned { plan, issues }
}

/// Prepares the job: steps 1 to 5 of `impose` and the embedding of the presets.
///
/// # Errors
/// Exit code 2 for input that cannot be used, with `E_SOURCE_ENCRYPTED` for encrypted sources
/// without password.
pub fn prepare(ctx: &Ctx, library: &Library, inputs: &Inputs<'_>) -> Result<Prepared, Failure> {
    let passwords_by_name = match inputs.password_file {
        Some(path) => read_passwords(path)?,
        None => BTreeMap::new(),
    };
    let mut issues = Vec::new();
    let mut analyses = BTreeMap::new();
    let mut passwords = BTreeMap::new();
    let mut plan_layouts = false;
    if inputs.template.is_none() && !inputs.pages.is_empty() {
        return Err(Failure::input(ctx.i18n.message(
            ctx.lang,
            "cli-pages-needs-template",
            &[],
        )));
    }

    let (mut job, job_file, default_dir) = if let Some(reference) = inputs.template {
        let mut template = resolve_template(library, reference)?;
        if let Some(profile) = inputs.profile {
            apply_profile(&mut template.job, library, profile)?;
        }
        plan_layouts = inputs.auto_layout && template.auto_layout;
        let selections = PageSelections::new(ctx, inputs)?;
        let mut selected: Vec<Option<Vec<u32>>> = Vec::new();
        let mut files = Vec::new();
        let mut seed = String::new();
        let mut found: Vec<(PathBuf, SourceAnalysis, Option<String>)> = Vec::new();
        for (index, path) in inputs.files.iter().enumerate() {
            let password = password_for(&passwords_by_name, path);
            let analysis = analyse(path, password.as_deref(), None, None)?;
            seed.push_str(&analysis.sha256);
            let mut file = input_file(path, &analysis)?;
            let pages = selections.resolve(ctx, index, path, file.pages.len())?;
            if let Some(pages) = &pages {
                file.pages = pages.iter().map(|&p| file.pages[p as usize]).collect();
            }
            selected.push(pages);
            files.push(file);
            found.push((path.clone(), analysis, password));
        }
        // `name=value` sets a template parameter, `/pointer=json` a field of the job made.
        let (pointers, named): (Vec<String>, Vec<String>) =
            inputs.set.iter().cloned().partition(|s| s.starts_with('/'));
        let values = template_values(&named)?;
        let mut ids = SeededIdGen::new(template.id.as_str(), seed.as_bytes());
        let mut job = instantiate(&template, &values, &files, &mut ids, library)
            .map_err(|e| template_failure(&e))?;
        for set in &pointers {
            apply_set(&mut job, set)?;
        }
        // The template counted the selected pages; point them back at the pages of the file.
        let chosen: Vec<(SourceId, Vec<u32>, usize)> = job
            .sources
            .iter()
            .zip(selected)
            .zip(&found)
            .filter_map(|((s, pages), (_, a, _))| Some((s.id, pages?, a.meta.pages.len())))
            .collect();
        for (id, pages, count) in chosen {
            for page in &mut job.pages {
                if let PageKind::Content { source, page_index } = &mut page.kind
                    && *source == id
                {
                    *page_index = pages[*page_index as usize];
                }
            }
            edit_source(&mut job, id, |s| {
                s.page_count = u32::try_from(count).unwrap_or(u32::MAX);
            });
        }
        // Bind each analysis to the source the template made for it, in input order.
        for (source, (path, analysis, password)) in job.sources.iter().zip(found) {
            if let Some(password) = password {
                passwords.insert(source.id, password);
            }
            analyses.insert(source.id, Analysed { path, analysis });
        }
        let dir = inputs
            .files
            .first()
            .map_or_else(PathBuf::new, |p| parent_of(p));
        (job, None, dir)
    } else {
        let path = inputs
            .job
            .ok_or_else(|| Failure::input("no job file and no --template given"))?;
        let mut job = load_job_file(path)?;
        let dir = parent_of(path);
        if !inputs.files.is_empty() {
            if inputs.files.len() != job.sources.len() {
                return Err(Failure::input(format!(
                    "the job has {} source(s), but {} input file(s) were given",
                    job.sources.len(),
                    inputs.files.len()
                )));
            }
            let ids: Vec<SourceId> = job.sources.iter().map(|s| s.id).collect();
            for (id, file) in ids.into_iter().zip(inputs.files) {
                set_source_path(&mut job, id, file);
            }
        }
        for source in job.sources.clone() {
            let path = source_path(&source, &dir, !inputs.files.is_empty());
            if !path.exists() {
                // The engine reports E_SOURCE_MISSING for a source without analysis.
                set_status(&mut job, source.id, SourceStatus::Missing);
                continue;
            }
            let password = password_for(&passwords_by_name, &path);
            let analysis = analyse(
                &path,
                password.as_deref(),
                source.fallback_dpi,
                Some(source.id),
            )?;
            update_source(&mut job, source.id, &analysis);
            if let Some(password) = password {
                passwords.insert(source.id, password);
            }
            analyses.insert(source.id, Analysed { path, analysis });
        }
        (job, Some(path.to_path_buf()), dir)
    };

    if let Some(data) = inputs.data {
        job.data = Some(DataSource::new(
            std::path::absolute(data)
                .unwrap_or_else(|_| data.to_path_buf())
                .display()
                .to_string(),
            data_format(data),
        ));
    }
    if inputs.template.is_none() {
        if let Some(profile) = inputs.profile {
            apply_profile(&mut job, library, profile)?;
        }
        for set in inputs.set {
            apply_set(&mut job, set)?;
        }
    }
    let records = open_data(&job, &default_dir, inputs.job)?;
    if plan_layouts {
        let metas = analyses
            .iter()
            .map(|(id, a): (&SourceId, &Analysed)| (*id, a.analysis.meta.clone()))
            .collect();
        auto_layout::plan_layouts(ctx, library, &mut job, &metas)?;
    }

    for (id, analysed) in &analyses {
        issues.extend(analysed.analysis.issues(*id, &CheckOptions::default()));
    }
    issues.extend(spork_library::embed_snapshots(&mut job, library));
    Ok(Prepared {
        job,
        job_file,
        default_dir,
        analyses,
        passwords,
        issues,
        records,
    })
}

/// The `--pages` arguments, bound to the input files.
struct PageSelections<'a> {
    /// Range by the index of the input file.
    by_input: BTreeMap<usize, (&'a str, PageRange)>,
}

impl<'a> PageSelections<'a> {
    /// Reads `<file>=<range>` items; a file is named like in the input list or by its file
    /// name.
    fn new(ctx: &Ctx, inputs: &Inputs<'a>) -> Result<Self, Failure> {
        let fail =
            |id: &str, args: &[(&str, &str)]| Failure::input(ctx.i18n.message(ctx.lang, id, args));
        let mut by_input = BTreeMap::new();
        for item in inputs.pages {
            let Some((file, range)) = item.rsplit_once('=') else {
                return Err(fail("cli-pages-form", &[("value", item)]));
            };
            let mut matches: Vec<usize> = (0..inputs.files.len())
                .filter(|&i| inputs.files[i].display().to_string() == file)
                .collect();
            if matches.is_empty() {
                matches = (0..inputs.files.len())
                    .filter(|&i| inputs.files[i].file_name().is_some_and(|n| n == file))
                    .collect();
            }
            if matches.is_empty() {
                return Err(fail("cli-pages-unknown-file", &[("file", file)]));
            }
            let parsed = PageRange::parse(range).map_err(|e| {
                let error = ctx.i18n.expr_error(ctx.lang, &e);
                fail("cli-pages-range", &[("value", item), ("error", &error)])
            })?;
            for index in matches {
                if by_input
                    .insert(index, (item.as_str(), parsed.clone()))
                    .is_some()
                {
                    return Err(fail("cli-pages-twice", &[("file", file)]));
                }
            }
        }
        Ok(Self { by_input })
    }

    /// The selected page indices (from 0, in the order written) of input `index` with
    /// `count` pages; `None` without a selection.
    fn resolve(
        &self,
        ctx: &Ctx,
        index: usize,
        path: &Path,
        count: usize,
    ) -> Result<Option<Vec<u32>>, Failure> {
        let Some((item, range)) = self.by_input.get(&index) else {
            return Ok(None);
        };
        let count = u32::try_from(count).unwrap_or(u32::MAX);
        let pages = range.resolve(count).map_err(|e| {
            let error = ctx.i18n.expr_error(ctx.lang, &e);
            Failure::input(ctx.i18n.message(
                ctx.lang,
                "cli-pages-range",
                &[("value", item), ("error", &error)],
            ))
        })?;
        if pages.is_empty() {
            return Err(Failure::input(ctx.i18n.message(
                ctx.lang,
                "cli-pages-empty",
                &[("file", &path.display().to_string()), ("value", item)],
            )));
        }
        Ok(Some(pages.into_iter().map(|p| p - 1).collect()))
    }
}

fn parent_of(path: &Path) -> PathBuf {
    path.parent().map(Path::to_path_buf).unwrap_or_default()
}

/// Loads a job file with migration.
///
/// # Errors
/// Exit code 2: the file is missing, not a job, or of a newer version.
pub fn load_job_file(path: &Path) -> Result<Job, Failure> {
    let text = read_text(path, "job")?;
    load_job(&text)
        .map(|loaded| loaded.doc)
        .map_err(|e| Failure::input(format!("{}: {e}", path.display())))
}

/// Finds a template by path (a file) or id (the library).
///
/// # Errors
/// Exit code 2: unknown template or unreadable file.
pub fn resolve_template(library: &Library, reference: &str) -> Result<JobTemplate, Failure> {
    let as_path = Path::new(reference);
    let is_path = as_path.is_file()
        || reference.ends_with(".spork-template")
        || reference.contains(['/', '\\']);
    if is_path {
        let text = read_text(as_path, "template")?;
        return load_template(&text)
            .map(|loaded| loaded.doc)
            .map_err(|e| Failure::input(format!("{reference}: {e}")));
    }
    let id = AssetId::new(reference).map_err(|_| {
        Failure::input(format!(
            "`{reference}` is neither a template file nor a template id"
        ))
    })?;
    library
        .template(&id)
        .map(|t| t.doc.clone())
        .ok_or_else(|| Failure::input(format!("unknown template `{reference}`")))
}

fn template_failure(error: &TemplateError) -> Failure {
    Failure::input(error.to_string())
}

/// `name=value` arguments of a template.
fn template_values(set: &[String]) -> Result<BTreeMap<String, String>, Failure> {
    let mut values = BTreeMap::new();
    for item in set {
        let (name, value) = item
            .split_once('=')
            .ok_or_else(|| Failure::input(format!("--set {item}: expected name=value")))?;
        values.insert(name.trim().to_owned(), value.to_owned());
    }
    Ok(values)
}

/// Applies `<json-pointer>=<json-value>` to the job.
fn apply_set(job: &mut Job, item: &str) -> Result<(), Failure> {
    let (pointer, value) = split_set(item)?;
    let value: serde_json::Value = serde_json::from_str(value)
        .map_err(|e| Failure::input(format!("--set {pointer}: the value is not JSON: {e}")))?;
    set_pointer(job, pointer, value).map_err(|e| Failure::input(format!("--set {pointer}: {e}")))
}

fn split_set(item: &str) -> Result<(&str, &str), Failure> {
    let (pointer, value) = item.split_once('=').ok_or_else(|| {
        Failure::input(format!(
            "--set {item}: expected <json-pointer>=<json-value>"
        ))
    })?;
    if !pointer.starts_with('/') {
        return Err(Failure::input(format!(
            "--set {item}: a job needs a JSON pointer like /output/split (names are for templates)"
        )));
    }
    Ok((pointer, value))
}

/// Puts the output profile `id` onto the job, replacing its output and export settings.
///
/// # Errors
/// Exit code 2: the library has no such profile.
pub fn apply_profile(job: &mut Job, library: &Library, id: &str) -> Result<(), Failure> {
    let asset_id =
        AssetId::new(id).map_err(|_| Failure::input(format!("invalid profile id `{id}`")))?;
    let Some(Asset::OutputProfile(profile)) =
        library.get(&AssetRef::new(AssetKind::OutputProfile, asset_id.clone()))
    else {
        return Err(Failure::input(format!("unknown output profile `{id}`")));
    };
    job.output = profile.output.clone();
    job.output.profile = Some(asset_id);
    job.exports = profile.exports.clone();
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Sources

/// Reads the password file; `-` reads the standard input, so a program that starts the
/// command line program can pass passwords without a file.
///
/// # Errors
/// Exit code 2 for a file that cannot be read or a line without a tab.
pub fn read_passwords(path: &Path) -> Result<BTreeMap<String, String>, Failure> {
    let text = if path == Path::new("-") {
        let mut text = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin().lock(), &mut text)
            .map_err(|e| Failure::input(format!("cannot read the passwords from stdin: {e}")))?;
        text
    } else {
        read_text(path, "password file")?
    };
    let mut map = BTreeMap::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let Some((name, password)) = line.split_once('\t') else {
            return Err(Failure::input(
                "the password file needs lines `<file name><TAB><password>`",
            ));
        };
        map.insert(
            name.trim().to_owned(),
            password.trim_end_matches('\r').to_owned(),
        );
    }
    Ok(map)
}

pub fn password_for(map: &BTreeMap<String, String>, path: &Path) -> Option<String> {
    let name = path.file_name()?.to_string_lossy();
    map.get(name.as_ref())
        .or_else(|| map.get(&path.display().to_string()))
        .cloned()
}

/// Analyses a source in this process.
///
/// # Errors
/// Exit code 2; `E_SOURCE_ENCRYPTED` for a file that needs a password.
pub fn analyse(
    path: &Path,
    password: Option<&str>,
    fallback_dpi: Option<u32>,
    source: Option<SourceId>,
) -> Result<SourceAnalysis, Failure> {
    let options = ImageOptions {
        fallback_dpi: fallback_dpi.map_or(ImageOptions::default().fallback_dpi, f64::from),
    };
    analyze_with(path, password, &options, &mut |_, _| true).map_err(|e| match e {
        AnalyzeError::Pdf(spork_qpdf::Error::Password(_)) => {
            let location = source.map_or(IssueLoc::Job, |id| IssueLoc::Source { id });
            Failure::input(format!(
                "{} is encrypted; give the password with --password-file",
                path.display()
            ))
            .with_issues(vec![
                Issue::new(IssueCode::SourceEncrypted, location).arg("path", path.display()),
            ])
        }
        other => Failure::input(format!("cannot read {}: {other}", path.display())),
    })
}

pub fn input_file(path: &Path, analysis: &SourceAnalysis) -> Result<InputFile, Failure> {
    let absolute = std::path::absolute(path)
        .map_err(|e| Failure::input(format!("{}: {e}", path.display())))?;
    let pages = analysis
        .meta
        .pages
        .iter()
        .map(|page| {
            let trim = page.boxes.effective().trim.size();
            Size::new(Length::pt(trim.w), Length::pt(trim.h))
        })
        .collect();
    Ok(InputFile {
        name: path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
        path: absolute.display().to_string(),
        kind: source_kind(analysis),
        sha256: analysis.sha256.clone(),
        size: analysis.size,
        mtime: None,
        pages,
    })
}

fn source_kind(analysis: &SourceAnalysis) -> SourceKind {
    if analysis.meta.image.is_some() {
        SourceKind::Image
    } else {
        SourceKind::Pdf
    }
}

/// The file a source is read from: with replaced inputs the path as given, else the relative
/// path (to the job file) if that file exists, else the absolute one.
fn source_path(source: &SourceDoc, job_dir: &Path, replaced: bool) -> PathBuf {
    if !replaced && let Some(rel) = &source.path_rel {
        let candidate = job_dir.join(rel);
        if candidate.exists() {
            return candidate;
        }
    }
    PathBuf::from(&source.path_abs)
}

fn edit_source(job: &mut Job, id: SourceId, edit: impl FnOnce(&mut SourceDoc)) {
    if let Some(i) = job.sources.iter().position(|s| s.id == id) {
        edit(&mut job.sources[i]);
    }
}

fn set_source_path(job: &mut Job, id: SourceId, path: &Path) {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    edit_source(job, id, |s| {
        s.path_abs = absolute.display().to_string();
        s.path_rel = None;
    });
}

fn set_status(job: &mut Job, id: SourceId, status: SourceStatus) {
    edit_source(job, id, |s| s.status = status);
}

fn update_source(job: &mut Job, id: SourceId, analysis: &SourceAnalysis) {
    let pages = u32::try_from(analysis.meta.pages.len()).unwrap_or(u32::MAX);
    edit_source(job, id, |s| {
        s.sha256.clone_from(&analysis.sha256);
        s.size = analysis.size;
        s.page_count = pages;
        s.kind = source_kind(analysis);
        s.status = SourceStatus::Ok;
    });
}

// ---------------------------------------------------------------------------------------------
// Data

/// The format of a data file by its extension.
#[must_use]
pub fn data_format(path: &Path) -> DataFormat {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "xlsx" | "xlsm" | "xls" | "xlsb" | "ods" => DataFormat::spreadsheet(),
        _ => DataFormat::delimited(),
    }
}

fn open_data(
    job: &Job,
    default_dir: &Path,
    job_file: Option<&Path>,
) -> Result<Option<Arc<dyn Records>>, Failure> {
    let Some(data) = &job.data else {
        return Ok(None);
    };
    let base = job_file.map_or_else(|| default_dir.to_path_buf(), parent_of);
    let relative = data.path_rel.as_ref().map(|r| base.join(r));
    let path = relative
        .filter(|p| p.exists())
        .unwrap_or_else(|| PathBuf::from(&data.path_abs));
    if !path.exists() {
        // The engine reports the missing data file.
        return Ok(None);
    }
    DataSet::open(&path, &data.format)
        .map(|set| Some(Arc::new(set) as Arc<dyn Records>))
        .map_err(|e| Failure::input(format!("cannot read data {}: {e}", path.display())))
}
