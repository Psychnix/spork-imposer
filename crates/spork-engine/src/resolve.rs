// SPDX-License-Identifier: GPL-3.0-or-later

//! Logical pages to page frames (plan 5.1, `resolve_pages`) and pages to layouts (plan 5.16).

use std::collections::{BTreeMap, BTreeSet};

use spork_geom::Size;
use spork_model::analysis::SourceMeta;
use spork_model::imposed::SourcePage;
use spork_model::job::{PageAdjust, PageKind};
use spork_model::layout::AssignRule;
use spork_model::{Issue, IssueCode, IssueLoc, Job, Layout, PageId, PartId, SourceId};

use crate::page::PageFrame;

/// What a logical page shows, as far as placement is concerned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Content {
    /// A source page.
    Source {
        /// Its frame.
        frame: PageFrame,
        /// Where it comes from.
        page: SourcePage,
    },
    /// A placeholder of a fixed trimmed size.
    Placeholder(Size),
    /// A blank page; it takes the size of its slot.
    Blank,
    /// A page whose source is missing; it takes the size of its slot and draws nothing.
    Missing,
}

/// A logical page ready to be placed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Resolved {
    /// Id.
    pub id: PageId,
    /// Content.
    pub content: Content,
    /// Adjustments.
    pub adjust: PageAdjust,
    /// The part the page belongs to first, if any.
    pub part: Option<PartId>,
    /// Position in that part, starting at 1.
    pub folio: Option<u32>,
}

impl Resolved {
    /// Trimmed size in the page's own orientation, if it has one of its own.
    pub fn trim_size(&self) -> Option<Size> {
        match self.content {
            Content::Source { frame, .. } => Some(frame.trim.size()),
            Content::Placeholder(size) => Some(size),
            Content::Blank | Content::Missing => None,
        }
    }

    /// The frame to place, for a slot whose page-oriented size is `slot`.
    pub fn frame(&self, slot: Size) -> PageFrame {
        match self.content {
            Content::Source { frame, .. } => frame,
            Content::Placeholder(size) => PageFrame::empty(size),
            Content::Blank | Content::Missing => PageFrame::empty(slot),
        }
    }

    /// The source page drawn into the slot, if any.
    pub fn source(&self) -> Option<SourcePage> {
        match self.content {
            Content::Source { page, .. } if !self.adjust.skip_output => Some(page),
            _ => None,
        }
    }
}

/// All logical pages of `job`, in pool order, and their positions by id.
pub(crate) fn resolve_pages(
    job: &Job,
    sources: &BTreeMap<SourceId, SourceMeta>,
    issues: &mut Vec<Issue>,
) -> (Vec<Resolved>, BTreeMap<PageId, usize>) {
    let mut part_of: BTreeMap<PageId, (PartId, u32)> = BTreeMap::new();
    for product in &job.products {
        for part in &product.parts {
            for (page, n) in part.pages.iter().zip(1u32..) {
                part_of.entry(*page).or_insert((part.id, n));
            }
        }
    }
    let mut missing: BTreeSet<SourceId> = BTreeSet::new();
    let mut out = Vec::with_capacity(job.pages.len());
    let mut index = BTreeMap::new();
    for page in &job.pages {
        let content = match &page.kind {
            PageKind::Blank => Content::Blank,
            PageKind::Placeholder { size } => Content::Placeholder(size.to_pt()),
            PageKind::Content { source, page_index } => match sources.get(source) {
                None => {
                    if missing.insert(*source) && job.source(*source).is_some() {
                        issues.push(Issue::new(
                            IssueCode::SourceMissing,
                            IssueLoc::Source { id: *source },
                        ));
                    }
                    Content::Missing
                }
                Some(meta) => match usize::try_from(*page_index)
                    .ok()
                    .and_then(|i| meta.pages.get(i))
                {
                    Some(m) => Content::Source {
                        frame: PageFrame::of_source(&m.boxes, &page.adjust),
                        page: SourcePage {
                            source: *source,
                            page_index: *page_index,
                        },
                    },
                    None => {
                        issues.push(
                            Issue::new(
                                IssueCode::PageIndexOutOfRange,
                                IssueLoc::Page { id: page.id },
                            )
                            .arg("index", page_index + 1)
                            .arg("count", meta.pages.len()),
                        );
                        Content::Missing
                    }
                },
            },
        };
        index.entry(page.id).or_insert(out.len());
        out.push(Resolved {
            id: page.id,
            content,
            adjust: page.adjust.clone(),
            part: part_of.get(&page.id).map(|p| p.0),
            folio: part_of.get(&page.id).map(|p| p.1),
        });
    }
    (out, index)
}

/// The pages a layout may take, in order: the pages of its parts (all parts of the job when it
/// names none) that match every rule and that no earlier layout took. `SheetCount` rules are
/// applied later, when the sheets are known.
pub(crate) fn candidates(
    job: &Job,
    layout: &Layout,
    pages: &[Resolved],
    index: &BTreeMap<PageId, usize>,
    taken: &BTreeSet<PageId>,
) -> Vec<usize> {
    let parts: Vec<PartId> = if layout.parts.is_empty() {
        job.products
            .iter()
            .flat_map(|p| p.parts.iter().map(|part| part.id))
            .collect()
    } else {
        layout.parts.clone()
    };
    let mut list: Vec<usize> = Vec::new();
    for id in parts {
        if let Some((_, part)) = job.part(id) {
            list.extend(part.pages.iter().filter_map(|p| index.get(p).copied()));
        }
    }
    // Every rule sees the same list: ranges count positions in it, whatever the other rules
    // keep. The first range sets the order (it may repeat or reorder pages); the others only
    // filter.
    let count = u32::try_from(list.len()).unwrap_or(u32::MAX);
    let mut ranges = layout
        .assignment
        .rules
        .iter()
        .filter_map(|rule| match rule {
            // An invalid range is reported by validation; it then matches nothing.
            AssignRule::PageRange { range } => Some(range.resolve(count).unwrap_or_default()),
            _ => None,
        });
    let order: Vec<usize> = match ranges.next() {
        Some(first) => first
            .into_iter()
            .filter_map(|n| usize::try_from(n).ok()?.checked_sub(1))
            .filter(|&i| i < list.len())
            .collect(),
        None => (0..list.len()).collect(),
    };
    let others: Vec<BTreeSet<usize>> = ranges
        .map(|r| {
            r.into_iter()
                .filter_map(|n| usize::try_from(n).ok()?.checked_sub(1))
                .collect()
        })
        .collect();
    let sizes: Vec<(Size, f64)> = layout
        .assignment
        .rules
        .iter()
        .filter_map(|rule| match rule {
            AssignRule::PageSize { size, tolerance } => {
                Some((size.to_pt(), tolerance.to_pt().abs()))
            }
            _ => None,
        })
        .collect();
    let mut list: Vec<usize> = order
        .into_iter()
        .filter(|i| others.iter().all(|set| set.contains(i)))
        .map(|i| list[i])
        .filter(|&p| {
            sizes.iter().all(|&(want, tol)| {
                pages[p].trim_size().is_none_or(|s| {
                    (s.w - want.w).abs() <= tol + 1e-9 && (s.h - want.h).abs() <= tol + 1e-9
                })
            })
        })
        .collect();
    list.retain(|&i| !taken.contains(&pages[i].id));
    list
}

/// The sheet limit of a layout, if it has one.
pub(crate) fn sheet_limit(layout: &Layout) -> Option<u32> {
    layout
        .assignment
        .rules
        .iter()
        .filter_map(|r| match r {
            AssignRule::SheetCount { first_n_sheets } => Some(*first_n_sheets),
            _ => None,
        })
        .min()
}
