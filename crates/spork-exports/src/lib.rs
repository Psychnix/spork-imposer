// SPDX-License-Identifier: GPL-3.0-or-later

//! JDF, XJDF, CIP3 PPF, cutting data, proofs and the job report (spec
//! `docs/specs/exporte.md`).
//!
//! Pure Rust: no qpdf, no PDFium. Drawings ([`spork_model::drawing::Drawing`]) become PDF in
//! `spork_pdf::drawing`, which runs in the CLI or the worker (ADR-0014). Every export is
//! deterministic (ADR-0016): the same input gives the same bytes; time comes only from
//! [`RenderContext::now`].

pub mod cut;
pub mod jdf;
pub mod names;
pub mod num;
pub mod ppf;
pub mod proof;
pub mod report;
pub mod xjdf;
mod xml;
pub mod zip;

use spork_geom::Side;
use spork_model::{
    ImposedJob, Issue, IssueCode, IssueLoc, Job, LibrarySnapshots, RenderContext, SheetKey,
};

/// Everything an export reads.
#[derive(Clone, Copy, Debug)]
pub struct ExportInput<'a> {
    /// The job.
    pub job: &'a Job,
    /// The imposed job, as the engine computed it.
    pub imposed: &'a ImposedJob,
    /// Library snapshots the job refers to (papers, presses, fold schemes, marks).
    pub library: &'a LibrarySnapshots,
    /// Time, user and host.
    pub context: &'a RenderContext,
    /// Name and version of the writing program, e.g. `"Spork Imposer 0.1.0"`; split with
    /// [`names::agent`].
    pub producer: &'a str,
    /// The PDF files written for this job, in output order.
    pub outputs: &'a [OutputRef],
}

/// A PDF file written for the job.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OutputRef {
    /// Location as it is written into the export: relative to the export file in the CLI,
    /// otherwise a `file://` URL.
    pub url: String,
    /// Page *i* of the file carries `sides[i]`.
    pub sides: Vec<(SheetKey, Side)>,
}

impl OutputRef {
    /// The file and the page index (from 0) that carry a sheet side, if any output does.
    #[must_use]
    pub fn find<'a>(outputs: &'a [Self], key: &SheetKey, side: Side) -> Option<(&'a Self, usize)> {
        outputs.iter().find_map(|o| {
            o.sides
                .iter()
                .position(|(k, s)| k == key && *s == side)
                .map(|i| (o, i))
        })
    }
}

/// Result of an export.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Export {
    /// File content.
    pub bytes: Vec<u8>,
    /// What is missing; exports do not fail on missing data, they leave elements out.
    pub issues: Vec<Issue>,
}

/// Collects `W_EXPORT_INCOMPLETE` findings for one export format, without duplicates.
// Used by the export modules that are filled in during M6a.
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub(crate) struct Gaps {
    format: &'static str,
    issues: Vec<Issue>,
}

#[allow(dead_code)]
impl Gaps {
    /// Findings for `format`, e.g. `"JDF 1.7"`.
    pub(crate) fn new(format: &'static str) -> Self {
        Self {
            format,
            issues: Vec::new(),
        }
    }

    /// Notes that `what` is missing at `location`. `what` is one of the selectors of the
    /// message text (`media`, `device`, `fold_catalog`, `cut_plan`, `fold`) or free text.
    pub(crate) fn missing(&mut self, what: &str, location: IssueLoc) {
        let issue = Issue::new(IssueCode::ExportIncomplete, location)
            .arg("format", self.format)
            .arg("what", what);
        if !self.issues.contains(&issue) {
            self.issues.push(issue);
        }
    }

    /// The findings in the order they were noted.
    pub(crate) fn into_issues(self) -> Vec<Issue> {
        self.issues
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spork_model::common::LayoutId;

    #[test]
    fn gaps_are_noted_once() {
        let mut gaps = Gaps::new("JDF 1.7");
        gaps.missing("media", IssueLoc::Job);
        gaps.missing("media", IssueLoc::Job);
        gaps.missing("device", IssueLoc::Job);
        let issues = gaps.into_issues();
        assert_eq!(issues.len(), 2);
        assert_eq!(issues[0].args["format"], "JDF 1.7");
        assert_eq!(issues[0].args["what"], "media");
    }

    #[test]
    fn finds_the_page_of_a_side() {
        let key = |i| SheetKey {
            layout: LayoutId::from(uuid::Uuid::from_u128(1)),
            index: i,
        };
        let outputs = [
            OutputRef {
                url: "a.pdf".into(),
                sides: vec![(key(0), Side::Front), (key(0), Side::Back)],
            },
            OutputRef {
                url: "b.pdf".into(),
                sides: vec![(key(1), Side::Front)],
            },
        ];
        let (o, i) = OutputRef::find(&outputs, &key(0), Side::Back).expect("found");
        assert_eq!((o.url.as_str(), i), ("a.pdf", 1));
        let (o, i) = OutputRef::find(&outputs, &key(1), Side::Front).expect("found");
        assert_eq!((o.url.as_str(), i), ("b.pdf", 0));
        assert!(OutputRef::find(&outputs, &key(1), Side::Back).is_none());
    }
}
