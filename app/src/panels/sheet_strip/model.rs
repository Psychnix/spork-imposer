// SPDX-License-Identifier: GPL-3.0-or-later

//! What the sheet strip shows, made from the list of sheets (spec `ui/panels-core.md` 4): which
//! sheets pass the filter, how they fall into groups, where a jump or a step lands, and how a
//! selection of several sheets grows. No drawing here.

use std::ops::Range;

use spork_model::{LayoutId, PartId, Severity};
use spork_session::SheetSummary;

/// The edges of a thumbnail in the three sizes (S, M, L), in points.
pub const EDGES: [f32; 3] = [64.0, 96.0, 128.0];

/// Which sheets the strip lists (spec 4.2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    /// All sheets.
    #[default]
    All,
    /// Sheets with at least one finding.
    Findings,
}

/// How the sheets fall into groups (spec 4.2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Grouping {
    /// One group for each layout.
    #[default]
    Layout,
    /// One group for each part.
    Part,
    /// No groups, no headers.
    None,
}

/// The size of the thumbnails (spec 4.2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Size {
    /// 64 points.
    Small,
    /// 96 points.
    #[default]
    Medium,
    /// 128 points.
    Large,
}

impl Size {
    /// The height of a thumbnail, in points.
    #[must_use]
    pub fn edge(self) -> f32 {
        match self {
            Self::Small => EDGES[0],
            Self::Medium => EDGES[1],
            Self::Large => EDGES[2],
        }
    }
}

/// The findings that name a sheet, all severities.
#[must_use]
pub fn findings(sheet: &SheetSummary) -> u32 {
    sheet.issues.iter().sum()
}

/// The severity a sheet shows with its findings: the highest one it has.
#[must_use]
pub fn worst(counts: [u32; 3]) -> Option<Severity> {
    let [errors, warnings, info] = counts;
    if errors > 0 {
        Some(Severity::Error)
    } else if warnings > 0 {
        Some(Severity::Warning)
    } else if info > 0 {
        Some(Severity::Info)
    } else {
        None
    }
}

/// The sheets that pass the filter, as indices into the list of sheets, in output order.
#[must_use]
pub fn shown(sheets: &[SheetSummary], filter: Filter) -> Vec<usize> {
    sheets
        .iter()
        .enumerate()
        .filter(|(_, sheet)| match filter {
            Filter::All => true,
            Filter::Findings => findings(sheet) > 0,
        })
        .map(|(index, _)| index)
        .collect()
}

/// The sheet `delta` places on from the one that is active, among the shown sheets. When the
/// active sheet is not shown (it is filtered out) the step goes to the nearest shown sheet in that
/// direction. `None` where there is none (the ends of the list).
#[must_use]
pub fn neighbour(shown: &[usize], active: Option<usize>, delta: i32) -> Option<usize> {
    if delta == 0 || shown.is_empty() {
        return None;
    }
    let Some(active) = active else {
        return if delta > 0 {
            shown.first().copied()
        } else {
            shown.last().copied()
        };
    };
    if delta > 0 {
        shown
            .iter()
            .copied()
            .filter(|&i| i > active)
            .nth(delta.unsigned_abs() as usize - 1)
    } else {
        shown
            .iter()
            .rev()
            .copied()
            .filter(|&i| i < active)
            .nth(delta.unsigned_abs() as usize - 1)
    }
}

/// The index of the sheet with this number (from 1, the position over all layouts); a number
/// beyond the last sheet lands on the last one, `0` on the first. `None` without sheets.
#[must_use]
pub fn by_number(sheets: &[SheetSummary], number: u32) -> Option<usize> {
    let last = sheets.len().checked_sub(1)?;
    Some((number.saturating_sub(1) as usize).min(last))
}

/// The number of a sheet as it is shown: its position over all layouts, from 1. It stays the
/// real one when the filter leaves sheets out.
#[must_use]
pub fn number(sheet: &SheetSummary) -> u32 {
    sheet.position + 1
}

/// What makes a group: the layout, or the part, depending on the grouping.
pub type GroupKey = (Option<LayoutId>, Option<PartId>);

/// A run of sheets with the same layout or part, in the list of shown sheets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// What the sheets have in common; `(None, None)` for the one group without headers.
    pub key: GroupKey,
    /// The layout of all the sheets of the group, if it is one.
    pub layout: Option<LayoutId>,
    /// The part of all the sheets of the group, if it is one.
    pub part: Option<PartId>,
    /// The sheets, as places in the list of shown sheets.
    pub members: Range<usize>,
}

/// The groups of the shown sheets (consecutive sheets with the same layout, or the same part).
#[must_use]
pub fn groups(sheets: &[SheetSummary], shown: &[usize], grouping: Grouping) -> Vec<Group> {
    let key_of = |index: usize| -> GroupKey {
        let sheet = &sheets[index];
        match grouping {
            Grouping::Layout => (Some(sheet.id.layout), None),
            Grouping::Part => (None, sheet.part),
            Grouping::None => (None, None),
        }
    };
    let mut out: Vec<Group> = Vec::new();
    for (place, &index) in shown.iter().enumerate() {
        let key = key_of(index);
        let sheet = &sheets[index];
        match out.last_mut() {
            Some(group) if group.key == key => {
                group.members.end = place + 1;
                if group.layout != Some(sheet.id.layout) {
                    group.layout = None;
                }
                if group.part != sheet.part {
                    group.part = None;
                }
            }
            _ => out.push(Group {
                key,
                layout: Some(sheet.id.layout),
                part: sheet.part,
                members: place..place + 1,
            }),
        }
    }
    out
}

/// The sheets from `anchor` to `to` (a shift click), as places in the list of shown sheets,
/// the ends included, in the order of the list.
#[must_use]
pub fn span(shown: &[usize], anchor: usize, to: usize) -> Vec<usize> {
    let (from, to) = (anchor.min(to), anchor.max(to));
    shown
        .iter()
        .copied()
        .filter(|index| (from..=to).contains(index))
        .collect()
}

#[cfg(test)]
mod tests {
    use spork_geom::Rect;
    use spork_model::SheetKey;
    use spork_model::layout::WorkStyle;

    use super::*;

    fn layout(n: u128) -> LayoutId {
        LayoutId(uuid::Uuid::from_u128(n))
    }

    fn part(n: u128) -> PartId {
        PartId(uuid::Uuid::from_u128(n))
    }

    fn sheet(
        position: u32,
        layout_id: u128,
        part_id: Option<u128>,
        issues: [u32; 3],
    ) -> SheetSummary {
        SheetSummary {
            id: SheetKey {
                layout: layout(layout_id),
                index: position,
            },
            position,
            part: part_id.map(part),
            index_in_part: position,
            copies: 1,
            run_length: 1,
            work_style: WorkStyle::Simplex,
            paper_rect: Rect::new(0.0, 0.0, 100.0, 100.0),
            plate_rect: None,
            back: false,
            yield_per_sheet: 1,
            variable: false,
            issues,
        }
    }

    /// Ten sheets: two layouts, two parts; findings on 3, 6 and 9 (numbers from 1).
    fn ten() -> Vec<SheetSummary> {
        (0..10)
            .map(|i| {
                let issues = match i {
                    2 => [0, 1, 0],
                    5 => [1, 0, 2],
                    8 => [0, 0, 1],
                    _ => [0, 0, 0],
                };
                sheet(
                    i,
                    if i < 6 { 1 } else { 2 },
                    Some(if i < 4 { 10 } else { 11 }),
                    issues,
                )
            })
            .collect()
    }

    #[test]
    fn the_filter_keeps_the_sheets_with_findings_in_order() {
        let sheets = ten();
        assert_eq!(shown(&sheets, Filter::All), (0..10).collect::<Vec<_>>());
        assert_eq!(shown(&sheets, Filter::Findings), vec![2, 5, 8]);
    }

    #[test]
    fn a_sheet_keeps_its_real_number_when_the_filter_leaves_others_out() {
        let sheets = ten();
        let numbers: Vec<u32> = shown(&sheets, Filter::Findings)
            .into_iter()
            .map(|i| number(&sheets[i]))
            .collect();
        assert_eq!(numbers, vec![3, 6, 9]);
    }

    #[test]
    fn the_worst_severity_of_a_sheet_is_the_highest_it_has() {
        assert_eq!(worst([0, 0, 0]), None);
        assert_eq!(worst([0, 0, 2]), Some(Severity::Info));
        assert_eq!(worst([0, 3, 2]), Some(Severity::Warning));
        assert_eq!(worst([1, 3, 2]), Some(Severity::Error));
    }

    #[test]
    fn steps_go_to_the_next_shown_sheet_and_stop_at_the_ends() {
        let shown = vec![2, 5, 8];
        assert_eq!(neighbour(&shown, Some(2), 1), Some(5));
        assert_eq!(neighbour(&shown, Some(5), -1), Some(2));
        assert_eq!(neighbour(&shown, Some(8), 1), None);
        assert_eq!(neighbour(&shown, Some(2), -1), None);
        // A sheet that is filtered out: the nearest shown one in the direction of the step.
        assert_eq!(neighbour(&shown, Some(4), 1), Some(5));
        assert_eq!(neighbour(&shown, Some(4), -1), Some(2));
        assert_eq!(neighbour(&shown, Some(0), -1), None);
        // Nothing active: the first for a step on, the last for a step back.
        assert_eq!(neighbour(&shown, None, 1), Some(2));
        assert_eq!(neighbour(&shown, None, -1), Some(8));
        assert_eq!(neighbour(&[], Some(1), 1), None);
        // More than one place.
        assert_eq!(neighbour(&shown, Some(2), 2), Some(8));
        assert_eq!(neighbour(&shown, Some(2), 3), None);
    }

    #[test]
    fn a_number_lands_on_a_sheet_and_is_held_to_the_ends() {
        let sheets = ten();
        assert_eq!(by_number(&sheets, 1), Some(0));
        assert_eq!(by_number(&sheets, 10), Some(9));
        assert_eq!(by_number(&sheets, 0), Some(0));
        assert_eq!(by_number(&sheets, 99), Some(9));
        assert_eq!(by_number(&[], 1), None);
    }

    #[test]
    fn groups_follow_the_layout_or_the_part_in_output_order() {
        let sheets = ten();
        let all = shown(&sheets, Filter::All);
        let by_layout = groups(&sheets, &all, Grouping::Layout);
        assert_eq!(
            by_layout
                .iter()
                .map(|g| g.members.clone())
                .collect::<Vec<_>>(),
            vec![0..6, 6..10]
        );
        // The layout of a group is the layout of all its sheets; the part only when it is one.
        assert_eq!(by_layout[0].layout, Some(layout(1)));
        assert_eq!(by_layout[0].part, None, "the first layout holds two parts");
        assert_eq!(by_layout[1].part, Some(part(11)));
        let by_part = groups(&sheets, &all, Grouping::Part);
        assert_eq!(
            by_part
                .iter()
                .map(|g| g.members.clone())
                .collect::<Vec<_>>(),
            vec![0..4, 4..10]
        );
        assert_eq!(by_part[1].layout, None, "the second part is on two layouts");
        let none = groups(&sheets, &all, Grouping::None);
        assert_eq!(none.len(), 1);
        assert_eq!(none[0].members, 0..10);
    }

    #[test]
    fn groups_count_only_the_shown_sheets() {
        let sheets = ten();
        let flagged = shown(&sheets, Filter::Findings);
        let by_layout = groups(&sheets, &flagged, Grouping::Layout);
        assert_eq!(
            by_layout
                .iter()
                .map(|g| g.members.len())
                .collect::<Vec<_>>(),
            vec![2, 1]
        );
        assert!(groups(&sheets, &[], Grouping::Layout).is_empty());
    }

    #[test]
    fn a_span_of_sheets_covers_the_shown_ones_between_two_ends_either_way() {
        let shown = vec![2, 5, 8, 9];
        assert_eq!(span(&shown, 2, 8), vec![2, 5, 8]);
        assert_eq!(span(&shown, 8, 2), vec![2, 5, 8]);
        assert_eq!(span(&shown, 5, 5), vec![5]);
    }

    #[test]
    fn the_sizes_are_64_96_and_128_points() {
        assert_eq!(
            [Size::Small, Size::Medium, Size::Large].map(Size::edge),
            [64.0, 96.0, 128.0]
        );
    }
}
