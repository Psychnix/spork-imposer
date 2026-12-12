// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork template list|show|apply` (spec `cli` 3 and 5).

use std::path::{Component, Path, PathBuf};

use clap::{Args, Subcommand};
use serde_json::{Value, json};
use spork_library::{Layer, describe_choice};
use spork_model::library::{InputMatcher, TemplateParameter};
use spork_model::{JobTemplate, to_file_string};

use crate::common::{Ctx, Failure, FileReport, Outcome, count_line, dedup_issues, has_errors};
use crate::run::{Inputs, prepare, resolve_template};

/// The `template` subcommands.
#[derive(Debug, Subcommand)]
pub enum TemplateCommand {
    /// List the templates of the library.
    List,
    /// Show the parameters and the input mapping of a template.
    Show {
        /// Template id or path of a *.spork-template.
        #[arg(value_name = "TEMPLATE")]
        template: String,
    },
    /// Make a job file from a template.
    Apply(ApplyArgs),
}

/// Arguments of `spork template apply`.
#[derive(Debug, Args)]
pub struct ApplyArgs {
    /// Template id or path of a *.spork-template.
    #[arg(value_name = "TEMPLATE")]
    pub template: String,
    /// Input files that feed the template.
    #[arg(value_name = "INPUT")]
    pub inputs: Vec<PathBuf>,
    /// The job file to write.
    #[arg(short, long, value_name = "FILE")]
    pub output: PathBuf,
    /// Parameter value name=value; may be repeated.
    #[arg(long = "set", value_name = "NAME=VALUE")]
    pub set: Vec<String>,
    /// Output profile (library id) to take the output settings from.
    #[arg(long, value_name = "ID")]
    pub profile: Option<String>,
    /// File with lines `<file name><TAB><password>` for encrypted inputs; `-` reads the lines from the standard input.
    #[arg(long = "password-file", value_name = "FILE")]
    pub password_file: Option<PathBuf>,
}

/// `spork template …`.
///
/// # Errors
/// See spec `cli` 2.
pub fn run(ctx: &Ctx, command: &TemplateCommand) -> Result<Outcome, Failure> {
    match command {
        TemplateCommand::List => list(ctx),
        TemplateCommand::Show { template } => show(ctx, template),
        TemplateCommand::Apply(args) => apply(ctx, args),
    }
}

fn layer_name(layer: Layer) -> String {
    layer.to_string()
}

fn list(ctx: &Ctx) -> Result<Outcome, Failure> {
    let library = ctx.library();
    let mut outcome = Outcome::default();
    let mut templates = Vec::new();
    for entry in library.templates() {
        let t = entry.doc;
        let names: Vec<&str> = t.parameters.iter().map(|p| p.name.as_str()).collect();
        outcome.line(format!(
            "{}  {}  [{}]  parameters: {}",
            t.id,
            t.name,
            layer_name(entry.layer),
            if names.is_empty() {
                "-".to_owned()
            } else {
                names.join(", ")
            }
        ));
        templates.push(json!({
            "id": t.id,
            "name": t.name,
            "layer": layer_name(entry.layer),
            "parameters": t.parameters.iter().map(|p| json!({
                "name": p.name, "label": p.label, "kind": p.kind,
            })).collect::<Vec<_>>(),
        }));
    }
    if templates.is_empty() {
        outcome.line("The library has no templates.");
    }
    outcome.field("templates", Value::Array(templates));
    Ok(outcome)
}

fn bound(parameter: &TemplateParameter) -> Vec<String> {
    parameter
        .bindings
        .iter()
        .map(|b| format!("{:?} {}", b.target, b.pointer))
        .collect()
}

fn matcher_text(matcher: &InputMatcher) -> String {
    match matcher {
        InputMatcher::FilePattern { pattern } => format!("file name {pattern}"),
        InputMatcher::PageRange { range } => format!("pages {}", range.canonical()),
        InputMatcher::PageSize { size, tolerance } => {
            format!("page size {} x {} (+/- {})", size.w, size.h, tolerance)
        }
    }
}

fn show(ctx: &Ctx, reference: &str) -> Result<Outcome, Failure> {
    let library = ctx.library();
    let template = resolve_template(&library, reference)?;
    let mut outcome = Outcome::default();
    outcome.line(format!("{}  {}", template.id, template.name));
    outcome.line("Parameters:");
    if template.parameters.is_empty() {
        outcome.line("  none");
    }
    for p in &template.parameters {
        let mut line = format!(
            "  {} ({:?}, {}): default {}",
            p.name,
            p.kind,
            p.label,
            describe_choice(&p.default)
        );
        if let Some(min) = &p.min {
            line.push_str(&format!(", min {}", describe_choice(min)));
        }
        if let Some(max) = &p.max {
            line.push_str(&format!(", max {}", describe_choice(max)));
        }
        if !p.choices.is_empty() {
            let choices: Vec<String> = p.choices.iter().map(describe_choice).collect();
            line.push_str(&format!(", choices {}", choices.join(" | ")));
        }
        outcome.line(line);
        for binding in bound(p) {
            outcome.line(format!("      sets {binding}"));
        }
    }
    outcome.line("Input mapping:");
    if template.input_mapping.rules.is_empty() {
        outcome.line("  all pages go to the first part");
    }
    for rule in &template.input_mapping.rules {
        outcome.line(format!(
            "  {} -> part {}",
            matcher_text(&rule.matcher),
            rule.part
        ));
    }
    outcome.field("template", template_json(&template));
    Ok(outcome)
}

fn template_json(template: &JobTemplate) -> Value {
    json!({
        "id": template.id,
        "name": template.name,
        "auto_layout": template.auto_layout,
        "parameters": template.parameters,
        "input_mapping": template.input_mapping,
    })
}

/// The path of `target` relative to the folder `base`, both made absolute first.
pub fn relative_to(base: &Path, target: &Path) -> Option<PathBuf> {
    // An empty folder is the working folder.
    let base = if base.as_os_str().is_empty() {
        Path::new(".")
    } else {
        base
    };
    let base = std::path::absolute(base).ok()?;
    let target = std::path::absolute(target).ok()?;
    let base: Vec<Component<'_>> = base.components().collect();
    let target: Vec<Component<'_>> = target.components().collect();
    let common = base.iter().zip(&target).take_while(|(a, b)| a == b).count();
    if common == 0 {
        return None;
    }
    let mut out = PathBuf::new();
    for _ in common..base.len() {
        out.push("..");
    }
    for component in &target[common..] {
        out.push(component);
    }
    Some(out)
}

fn apply(ctx: &Ctx, args: &ApplyArgs) -> Result<Outcome, Failure> {
    let library = ctx.library();
    let mut prepared = prepare(
        ctx,
        &library,
        &Inputs {
            template: Some(&args.template),
            files: &args.inputs,
            set: &args.set,
            profile: args.profile.as_deref(),
            password_file: args.password_file.as_deref(),
            ..Inputs::default()
        },
    )?;
    let issues = dedup_issues(prepared.issues.clone());
    if has_errors(&issues) {
        return Err(Failure::check(issues));
    }
    // Relative paths of the sources, so that the folder can move.
    let out_dir = args
        .output
        .parent()
        .map_or_else(PathBuf::new, Path::to_path_buf);
    for source in &mut prepared.job.sources {
        source.path_rel = relative_to(&out_dir, Path::new(&source.path_abs))
            .map(|p| p.to_string_lossy().replace('\\', "/"));
    }
    if !out_dir.as_os_str().is_empty() {
        std::fs::create_dir_all(&out_dir)
            .map_err(|e| Failure::io(format!("cannot create {}: {e}", out_dir.display())))?;
    }
    std::fs::write(&args.output, to_file_string(&prepared.job))
        .map_err(|e| Failure::io(format!("cannot write {}: {e}", args.output.display())))?;
    let mut outcome = Outcome::default();
    outcome
        .files
        .push(FileReport::of(&args.output, "job", None)?);
    outcome.line(format!(
        "Wrote {} from {} ({} source(s), {} page(s))",
        args.output.display(),
        args.template,
        prepared.job.sources.len(),
        prepared.job.pages.len()
    ));
    outcome.line(format!("Findings: {}", count_line(&issues)));
    outcome.issues = issues;
    Ok(outcome)
}
