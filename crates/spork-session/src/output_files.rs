// SPDX-License-Identifier: GPL-3.0-or-later

//! The output files of a job: how many there are, what they are called (spec `cli` 6) and
//! what they hold. The command line program names its files with these functions and the
//! slice `output_files` lists them, so the two cannot drift apart.

use std::collections::BTreeSet;
use std::path::Path;

use serde::{Deserialize, Serialize};
use spork_engine::output::{PlannedFile, SheetOutline, file_name, plan_output, press_output};
use spork_geom::Side;
use spork_model::compose::FileContent;
use spork_model::{Job, LayoutId, RenderContext, SheetKey};

/// One output file of the job, as the slice `output_files` lists it (spec `session-rpc` 5).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OutputFile {
    /// File name, unique in the list, as the command line program would write it.
    pub name: String,
    /// What the pages show of their sheets; `background` and `variable` with separate
    /// variable data.
    pub content: FileContent,
    /// Layout of every sheet in the file, if they share one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<LayoutId>,
    /// Sheets the file has pages of.
    pub sheets: u32,
    /// Pages in the file.
    pub pages: u32,
    /// A file of this name exists in the folder given; `false` without a folder.
    pub exists: bool,
    /// The sheet of the first page, for a preview of the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_sheet: Option<SheetKey>,
    /// The side of the sheet on the first page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_side: Option<Side>,
}

/// Plans the output files of `job` for the sheets `outlines`, with the press values of each
/// layout.
#[must_use]
pub fn plan_files(job: &Job, outlines: &[SheetOutline]) -> Vec<PlannedFile> {
    plan_output(outlines, &job.output, &|s| {
        press_output(job, &job.overrides, s.id.layout)
    })
}

/// The names of the planned files: the file name template of the job for each, repeated
/// names numbered.
#[must_use]
pub fn file_names(job: &Job, context: &RenderContext, files: &[PlannedFile]) -> Vec<String> {
    unique_names(
        files
            .iter()
            .map(|f| file_name(&job.output.file_name, &f.key, job, context))
            .collect(),
    )
}

/// Gives repeated names `-2`, `-3` … before the extension.
#[must_use]
pub fn unique_names(names: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    names
        .into_iter()
        .map(|name| {
            let mut candidate = name.clone();
            let mut n = 2;
            while !seen.insert(candidate.clone()) {
                candidate = numbered_name(&name, n);
                n += 1;
            }
            candidate
        })
        .collect()
}

/// `name` with `-n` before the extension: `a.pdf` gives `a-2.pdf`.
#[must_use]
pub fn numbered_name(name: &str, n: u32) -> String {
    match name.rfind('.').filter(|&dot| dot > 0) {
        Some(dot) => format!("{}-{n}{}", &name[..dot], &name[dot..]),
        None => format!("{name}-{n}"),
    }
}

/// The list of output files of `job` for the sheets `outlines`. With `dir`, `exists` tells
/// which names are taken in that folder.
#[must_use]
pub fn output_files(
    job: &Job,
    context: &RenderContext,
    outlines: &[SheetOutline],
    dir: Option<&Path>,
) -> Vec<OutputFile> {
    let files = plan_files(job, outlines);
    let names = file_names(job, context, &files);
    files
        .into_iter()
        .zip(names)
        .map(|(file, name)| {
            let sheets: BTreeSet<u32> = file.pages.iter().map(|p| p.sheet).collect();
            let first = file.pages.first();
            OutputFile {
                first_sheet: first
                    .and_then(|p| outlines.get(usize::try_from(p.sheet).ok()?))
                    .map(|o| o.id),
                first_side: first.map(|p| p.side),
                exists: dir.is_some_and(|dir| dir.join(&name).exists()),
                name,
                content: file.key.content,
                layout: file.key.layout,
                sheets: u32::try_from(sheets.len()).unwrap_or(u32::MAX),
                pages: u32::try_from(file.pages.len()).unwrap_or(u32::MAX),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_names_get_numbers_before_the_extension() {
        let names = unique_names(vec![
            "a.pdf".into(),
            "b.pdf".into(),
            "a.pdf".into(),
            "a.pdf".into(),
            "noext".into(),
            "noext".into(),
            ".hidden".into(),
            ".hidden".into(),
        ]);
        assert_eq!(
            names,
            [
                "a.pdf",
                "b.pdf",
                "a-2.pdf",
                "a-3.pdf",
                "noext",
                "noext-2",
                ".hidden",
                ".hidden-2"
            ]
        );
        // A numbered name that is taken already moves on.
        assert_eq!(
            unique_names(vec!["a-2.pdf".into(), "a.pdf".into(), "a.pdf".into()]),
            ["a-2.pdf", "a.pdf", "a-3.pdf"]
        );
    }
}
