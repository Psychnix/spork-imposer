// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork info` (spec `cli` 3): what the analysis finds in PDF files and images.

use std::path::{Path, PathBuf};

use clap::Args;
use serde_json::{Value, json};
use spork_geom::{PageBoxes, Rect};
use spork_model::analysis::{CheckOptions, SourceAnalysis};
use spork_model::{Issue, IssueLoc, SourceId};

use crate::common::{Ctx, Failure, Outcome, count_line, dedup_issues};
use crate::run::analyse;

/// Arguments of `spork info`.
#[derive(Debug, Args)]
pub struct InfoArgs {
    /// PDF files or images.
    #[arg(value_name = "FILE", required = true)]
    pub files: Vec<PathBuf>,
    /// File with lines `<file name><TAB><password>` for encrypted files; `-` reads the lines from the standard input.
    #[arg(long = "password-file", value_name = "FILE")]
    pub password_file: Option<PathBuf>,
}

/// `spork info`.
///
/// # Errors
/// Exit code 2 for a file that cannot be read.
pub fn run(ctx: &Ctx, args: &InfoArgs) -> Result<Outcome, Failure> {
    let passwords = match &args.password_file {
        Some(path) => crate::run::read_passwords(path)?,
        None => std::collections::BTreeMap::new(),
    };
    let mut outcome = Outcome::default();
    let mut sources = Vec::new();
    let mut all_issues = Vec::new();
    for path in &args.files {
        let password = crate::run::password_for(&passwords, path);
        let analysis = analyse(path, password.as_deref(), None, None)?;
        let mut issues = analysis.issues(SourceId(uuid::Uuid::nil()), &CheckOptions::default());
        for issue in &mut issues {
            // The nil id stands for "this file": say the file instead.
            issue.location = IssueLoc::Job;
            issue
                .args
                .insert("file".to_owned(), path.display().to_string());
        }
        text_of(&mut outcome, path, &analysis, &issues);
        sources.push(source_json(path, &analysis, &issues));
        all_issues.extend(issues);
    }
    outcome.issues = dedup_issues(all_issues);
    outcome.field("sources", Value::Array(sources));
    let summary = count_line(&outcome.issues);
    outcome.line(format!("Findings: {summary}"));
    let _ = ctx;
    Ok(outcome)
}

/// The pages of one group of equal boxes as ranges: `1-3, 5`.
fn ranges(pages: &[usize]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;
    while i < pages.len() {
        let mut j = i;
        while j + 1 < pages.len() && pages[j + 1] == pages[j] + 1 {
            j += 1;
        }
        parts.push(if i == j {
            (pages[i] + 1).to_string()
        } else {
            format!("{}-{}", pages[i] + 1, pages[j] + 1)
        });
        i = j + 1;
    }
    parts.join(", ")
}

/// The pages grouped by equal boxes, in the order of their first page.
fn box_groups(analysis: &SourceAnalysis) -> Vec<(PageBoxes, Vec<usize>)> {
    let mut groups: Vec<(PageBoxes, Vec<usize>)> = Vec::new();
    for (index, page) in analysis.meta.pages.iter().enumerate() {
        match groups.iter_mut().find(|(boxes, _)| *boxes == page.boxes) {
            Some((_, pages)) => pages.push(index),
            None => groups.push((page.boxes, vec![index])),
        }
    }
    groups
}

fn mm(v: f64) -> f64 {
    ((v * 25.4 / 72.0) * 100.0).round() / 100.0
}

fn rect_mm(r: Rect) -> String {
    format!(
        "{} x {} mm at ({}, {})",
        mm(r.width()),
        mm(r.height()),
        mm(r.x0),
        mm(r.y0)
    )
}

fn colors(analysis: &SourceAnalysis) -> (Vec<String>, Vec<String>) {
    let mut families = std::collections::BTreeSet::new();
    for page in &analysis.report.pages {
        families.extend(page.colors.families.iter().copied());
    }
    let families = families
        .into_iter()
        .map(|f| {
            serde_json::to_value(f)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default()
        })
        .collect();
    (families, analysis.meta.spot_colors.clone())
}

fn source_json(path: &Path, analysis: &SourceAnalysis, issues: &[Issue]) -> Value {
    let groups: Vec<Value> = box_groups(analysis)
        .into_iter()
        .map(|(boxes, pages)| {
            let effective = boxes.effective();
            json!({
                "pages": ranges(&pages),
                "boxes": boxes,
                "trim_size_mm": [mm(effective.trim.width()), mm(effective.trim.height())],
            })
        })
        .collect();
    let (families, spots) = colors(analysis);
    let report = &analysis.report;
    json!({
        "path": path.display().to_string(),
        "kind": if analysis.meta.image.is_some() { "image" } else { "pdf" },
        "pages": analysis.meta.pages.len(),
        "pdf_version": analysis.meta.pdf_version,
        "size": analysis.size,
        "sha256": analysis.sha256,
        "boxes": groups,
        "color_families": families,
        "spot_colors": spots,
        "fonts": report.fonts.iter().map(|f| json!({
            "name": f.name, "kind": f.kind, "embedded": f.embedded, "subset": f.subset,
        })).collect::<Vec<_>>(),
        "pdfx_version": report.pdfx_version,
        "output_intents": report.output_intents.iter().map(|i| json!({
            "subtype": i.subtype,
            "condition_identifier": i.condition_identifier,
            "condition": i.condition,
            "profile": i.profile.as_ref().map(|p| p.description.clone()),
        })).collect::<Vec<_>>(),
        "encryption": report.encryption.as_ref().map(|e| json!({ "user_password": e.user_password })),
        "repairs": report.repairs,
        "image": analysis.meta.image.as_ref().map(|i| json!({
            "width_px": i.width_px,
            "height_px": i.height_px,
            "dpi": i.dpi,
            "dpi_from_file": i.dpi_from_file,
        })),
        "issue_count": issues.len(),
    })
}

fn text_of(outcome: &mut Outcome, path: &Path, analysis: &SourceAnalysis, issues: &[Issue]) {
    let kind = if analysis.meta.image.is_some() {
        "image"
    } else {
        "PDF"
    };
    outcome.line(format!(
        "{}: {kind}, {} page(s), PDF {}, {} bytes",
        path.display(),
        analysis.meta.pages.len(),
        analysis.meta.pdf_version,
        analysis.size
    ));
    for (boxes, pages) in box_groups(analysis) {
        let e = boxes.effective();
        outcome.line(format!(
            "  pages {}: media {}, trim {}{}{}",
            ranges(&pages),
            rect_mm(e.media),
            rect_mm(e.trim),
            if e.given.bleed {
                format!(", bleed box {}", rect_mm(e.bleed))
            } else {
                String::new()
            },
            if boxes.rotate == spork_geom::Quadrant::R0 {
                String::new()
            } else {
                format!(", rotated {:?}", boxes.rotate)
            }
        ));
    }
    let (families, spots) = colors(analysis);
    if !families.is_empty() || !spots.is_empty() {
        outcome.line(format!(
            "  colour spaces: {}{}",
            families.join(", "),
            if spots.is_empty() {
                String::new()
            } else {
                format!("; spot colours: {}", spots.join(", "))
            }
        ));
    }
    let fonts = &analysis.report.fonts;
    if !fonts.is_empty() {
        let embedded = fonts.iter().filter(|f| f.embedded).count();
        let subset = fonts.iter().filter(|f| f.subset).count();
        outcome.line(format!(
            "  fonts: {} ({embedded} embedded, {subset} subset)",
            fonts.len()
        ));
    }
    if let Some(version) = &analysis.report.pdfx_version {
        outcome.line(format!("  PDF/X: {version}"));
    }
    for intent in &analysis.report.output_intents {
        outcome.line(format!(
            "  output intent: {} ({})",
            intent.condition_identifier, intent.subtype
        ));
    }
    if let Some(e) = &analysis.report.encryption {
        outcome.line(format!(
            "  encrypted (user password: {})",
            if e.user_password { "yes" } else { "no" }
        ));
    }
    if !analysis.report.repairs.is_empty() {
        outcome.line(format!("  repairs: {}", analysis.report.repairs.len()));
    }
    let _ = issues;
}

#[cfg(test)]
mod tests {
    use super::ranges;

    #[test]
    fn page_ranges_are_written_from_one() {
        assert_eq!(ranges(&[0, 1, 2, 4]), "1-3, 5");
        assert_eq!(ranges(&[3]), "4");
        assert_eq!(ranges(&[0, 2, 4]), "1, 3, 5");
    }
}
