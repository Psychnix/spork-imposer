// SPDX-License-Identifier: GPL-3.0-or-later

//! Pages of mixed trimmed sizes on layouts of their own (plan 5.16, catalog B08).
//!
//! [`size_groups`] sorts the pages a layout takes by trimmed size; [`split_by_size`] turns the
//! layout into one layout per size, each with a size rule. The engine reports a layout whose
//! slots all have one size but whose pages do not with `I_MIXED_PAGE_SIZES`.

use spork_geom::{Length, Size};
use spork_model::common::IdGen;
use spork_model::layout::{AssignRule, Generator};
use spork_model::{Issue, IssueCode, IssueLoc, Layout, LayoutId, PageId};

use crate::pipeline::Input;
use crate::resolve::{self, Resolved};

/// Two trimmed sizes are the same within this distance per side, in points (0.5 mm).
pub const SIZE_TOLERANCE: f64 = 0.5 * 72.0 / 25.4;

/// Pages of one trimmed size.
#[derive(Clone, Debug, PartialEq)]
pub struct SizeGroup {
    /// Trimmed size of the group's first page, in points.
    pub size: Size,
    /// The pages, in the layout's order.
    pub pages: Vec<PageId>,
}

/// The trimmed sizes among the pages `layout` takes by its parts and rules, whatever earlier
/// layouts take: the largest group first, on a tie the one that comes first. Sizes count in
/// the page's own orientation, as the size rule does; blank pages fit any size and are left
/// out. Empty when the layout is missing.
#[must_use]
pub fn size_groups(input: &Input<'_>, layout: LayoutId) -> Vec<SizeGroup> {
    let job = input.job;
    let Some(layout) = job.layouts.iter().find(|l| l.id == layout) else {
        return Vec::new();
    };
    let mut ignored = Vec::new();
    let (pages, index) = resolve::resolve_pages(job, input.sources, &mut ignored);
    let assigned = resolve::candidates(job, layout, &pages, &index, &Default::default());
    groups(&pages, &assigned)
}

/// Groups `assigned` pages by trimmed size.
pub(crate) fn groups(pages: &[Resolved], assigned: &[usize]) -> Vec<SizeGroup> {
    let mut groups: Vec<SizeGroup> = Vec::new();
    for &p in assigned {
        let Some(size) = pages[p].trim_size() else {
            continue;
        };
        let same = |g: &&mut SizeGroup| {
            (g.size.w - size.w).abs() <= SIZE_TOLERANCE + 1e-9
                && (g.size.h - size.h).abs() <= SIZE_TOLERANCE + 1e-9
        };
        match groups.iter_mut().find(same) {
            Some(g) => g.pages.push(pages[p].id),
            None => groups.push(SizeGroup {
                size,
                pages: vec![pages[p].id],
            }),
        }
    }
    // Stable: on a tie the group that came first stays first.
    groups.sort_by_key(|g| std::cmp::Reverse(g.pages.len()));
    groups
}

/// `layout` split into one layout per trimmed size of its pages ([`size_groups`]). The first
/// keeps the layout's id and takes the largest group; each further size gets a copy with an
/// id from `ids` and the size in its name. Every layout gets a size rule for its size within
/// [`SIZE_TOLERANCE`], in place of a size rule it had; generators with a slot size take the
/// trimmed size of their pages, and step and repeat drops row heights and column widths where
/// that size changes. `None` when the layout is missing or its pages have fewer
/// than two sizes. Insert the copies right after the layout, so that they see the same pages.
#[must_use]
pub fn split_by_size(
    input: &Input<'_>,
    layout: LayoutId,
    ids: &mut impl IdGen,
) -> Option<Vec<Layout>> {
    let groups = size_groups(input, layout);
    if groups.len() < 2 {
        return None;
    }
    let original = input.job.layouts.iter().find(|l| l.id == layout)?;
    let mm = |pt: f64| pt * 25.4 / 72.0;
    Some(
        groups
            .iter()
            .enumerate()
            .map(|(i, g)| {
                let mut l = original.clone();
                if i > 0 {
                    l.id = ids.next_id();
                    l.name = format!(
                        "{} ({:.0} × {:.0} mm)",
                        original.name,
                        mm(g.size.w),
                        mm(g.size.h)
                    );
                }
                let size = Size::new(Length::pt(g.size.w), Length::pt(g.size.h));
                l.assignment
                    .rules
                    .retain(|r| !matches!(r, AssignRule::PageSize { .. }));
                l.assignment.rules.push(AssignRule::PageSize {
                    size,
                    tolerance: Length::pt(SIZE_TOLERANCE),
                });
                if let Generator::StepRepeat {
                    slot_size,
                    row_heights,
                    col_widths,
                    ..
                } = &mut l.generator
                {
                    // Rows and columns set for the old slot would keep its size.
                    let same = (slot_size.w.to_pt() - g.size.w).abs() <= SIZE_TOLERANCE + 1e-9
                        && (slot_size.h.to_pt() - g.size.h).abs() <= SIZE_TOLERANCE + 1e-9;
                    if !same {
                        *row_heights = None;
                        *col_widths = None;
                    }
                }
                if let Generator::NUpSequential { slot_size, .. }
                | Generator::StepRepeat { slot_size, .. }
                | Generator::CutStack { slot_size, .. } = &mut l.generator
                {
                    *slot_size = size;
                }
                l
            })
            .collect(),
    )
}

/// `I_MIXED_PAGE_SIZES` for a layout of equal slots that takes pages of several trimmed sizes
/// and has no size rule; `sizes` lists them in millimetres.
pub(crate) fn mixed_sizes_issue(
    layout: &Layout,
    pages: &[Resolved],
    assigned: &[usize],
) -> Option<Issue> {
    let equal_slots = matches!(
        layout.generator,
        Generator::NUpSequential { .. }
            | Generator::StepRepeat { .. }
            | Generator::CutStack { .. }
            | Generator::Signature { .. }
    );
    let sized = layout
        .assignment
        .rules
        .iter()
        .any(|r| matches!(r, AssignRule::PageSize { .. }));
    if !equal_slots || sized {
        return None;
    }
    let groups = groups(pages, assigned);
    if groups.len() < 2 {
        return None;
    }
    let mm = |pt: f64| pt * 25.4 / 72.0;
    let sizes: Vec<String> = groups
        .iter()
        .map(|g| format!("{:.0} × {:.0}", mm(g.size.w), mm(g.size.h)))
        .collect();
    Some(
        Issue::new(
            IssueCode::MixedPageSizes,
            IssueLoc::Layout { id: layout.id },
        )
        .arg("count", groups.len())
        .arg("sizes", sizes.join(", ")),
    )
}
