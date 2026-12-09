// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork validate` (spec `cli` 3): structural checks, presets, and the findings of planning.

use std::collections::BTreeMap;
use std::path::PathBuf;

use clap::Args;
use spork_library::{Library, changed_presets, instantiate};
use spork_model::job::SourceStatus;
use spork_model::{
    AssetId, Issue, IssueCode, IssueLoc, Job, JobTemplate, SeededIdGen, load_job, load_template,
    validate,
};

use crate::common::{Ctx, Failure, Outcome, count_line, dedup_issues, read_text};
use crate::run::{Inputs, plan, prepare};

/// Arguments of `spork validate`.
#[derive(Debug, Args)]
pub struct ValidateArgs {
    /// A job (*.spork), a template (*.spork-template) or the id of a template of the library.
    #[arg(value_name = "FILE")]
    pub file: PathBuf,
}

/// The file is a job or a template.
enum Document {
    Job(Box<Job>),
    Template(Box<JobTemplate>),
}

fn load(library: &Library, args: &ValidateArgs) -> Result<Document, Failure> {
    // A template of the library by its id.
    if !args.file.exists()
        && let Some(id) = args.file.to_str().and_then(|s| AssetId::new(s).ok())
        && let Some(found) = library.template(&id)
    {
        return Ok(Document::Template(Box::new(found.doc.clone())));
    }
    let text = read_text(&args.file, "file")?;
    let is_template_name = args
        .file
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("spork-template"));
    if !is_template_name && let Ok(job) = load_job(&text) {
        return Ok(Document::Job(Box::new(job.doc)));
    }
    match load_template(&text) {
        Ok(template) => Ok(Document::Template(Box::new(template.doc))),
        Err(template_error) if is_template_name => Err(Failure::input(format!(
            "{}: {template_error}",
            args.file.display()
        ))),
        Err(_) => load_job(&text)
            .map(|job| Document::Job(Box::new(job.doc)))
            .map_err(|e| Failure::input(format!("{}: {e}", args.file.display()))),
    }
}

/// `spork validate`.
///
/// # Errors
/// Exit code 2 when the file cannot be read.
pub fn run(ctx: &Ctx, args: &ValidateArgs) -> Result<Outcome, Failure> {
    let library = ctx.library();
    let mut issues = match load(&library, args)? {
        Document::Job(job) => validate_job(ctx, &library, args, &job)?,
        Document::Template(template) => validate_template(&library, &template),
    };
    issues = dedup_issues(issues);
    let mut outcome = Outcome::default();
    outcome.line(format!("{}: {}", args.file.display(), count_line(&issues)));
    outcome.issues = issues;
    Ok(outcome)
}

fn validate_job(
    ctx: &Ctx,
    library: &Library,
    args: &ValidateArgs,
    job: &Job,
) -> Result<Vec<Issue>, Failure> {
    let mut issues = validate(job);
    let (_, preset_issues) = changed_presets(job, library);
    issues.extend(preset_issues);
    // The findings of planning need every source.
    let prepared = prepare(
        ctx,
        library,
        &Inputs {
            job: Some(&args.file),
            ..Inputs::default()
        },
    )?;
    let all_present = prepared
        .job
        .sources
        .iter()
        .all(|s| s.status != SourceStatus::Missing)
        && prepared.job.sources.len() == prepared.analyses.len();
    if all_present && !prepared.job.sources.is_empty() {
        issues.extend(
            prepared
                .issues
                .iter()
                .filter(|i| {
                    // Presets are reported above, from the job as stored.
                    !matches!(
                        i.code,
                        IssueCode::PresetMissing
                            | IssueCode::PresetNotEmbedded
                            | IssueCode::PresetChanged
                    )
                })
                .cloned(),
        );
        let planned = plan(ctx, &prepared);
        issues.extend(planned.plan.impose().issues);
    }
    Ok(issues)
}

/// A template is checked by making a job from it with the defaults.
fn validate_template(library: &Library, template: &JobTemplate) -> Vec<Issue> {
    let mut issues = validate(&template.job);
    let mut ids = SeededIdGen::new(template.id.as_str(), b"validate");
    match instantiate(template, &BTreeMap::new(), &[], &mut ids, library) {
        Ok(_) => {}
        Err(e) => issues.push(
            Issue::new(IssueCode::InvalidValue, IssueLoc::Job)
                .arg("field", "parameters")
                .arg("reason", e.to_string()),
        ),
    }
    issues
}
