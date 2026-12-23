// SPDX-License-Identifier: GPL-3.0-or-later

//! What the panel "Schnittplan" shows (`docs/specs/ui/panels-domain.md` 10), without drawing:
//! the form of the active sheet, the names of the forms and the direction of a cut.

use spork_model::SheetKey;
use spork_model::imposed::{Cut, CutPlan};

/// The plan whose sheets hold `sheet`, with its position among the plans.
#[must_use]
pub fn form_of(plans: &[CutPlan], sheet: SheetKey) -> Option<(usize, &CutPlan)> {
    plans
        .iter()
        .enumerate()
        .find(|(_, p)| p.sheets.contains(&sheet))
}

/// The sheets of a form as the numbers people read (from 1): the first and the last.
#[must_use]
pub fn sheet_range(plan: &CutPlan) -> Option<(u32, u32)> {
    let first = plan.sheets.iter().map(|s| s.index).min()?;
    let last = plan.sheets.iter().map(|s| s.index).max()?;
    Some((first + 1, last + 1))
}

/// The first sheet of a form in output order: the one "Form wählen" shows.
#[must_use]
pub fn first_sheet(plan: &CutPlan) -> Option<SheetKey> {
    plan.sheets
        .iter()
        .min_by_key(|s| (s.layout, s.index))
        .copied()
}

/// The blade runs from top to bottom (a vertical cut).
#[must_use]
pub fn vertical(cut: &Cut) -> bool {
    (cut.line.to.x - cut.line.from.x).abs() < (cut.line.to.y - cut.line.from.y).abs()
}

/// The positions of the plans whose name contains `query` (case ignored); all for an empty one.
#[must_use]
pub fn matching(names: &[String], query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    names
        .iter()
        .enumerate()
        .filter(|(_, n)| query.is_empty() || n.to_lowercase().contains(&query))
        .map(|(i, _)| i)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use spork_geom::Point;
    use spork_model::LayoutId;
    use spork_model::imposed::Line;

    fn key(index: u32) -> SheetKey {
        SheetKey {
            layout: LayoutId::from(uuid::Uuid::from_u128(1)),
            index,
        }
    }

    fn cut(from: (f64, f64), to: (f64, f64)) -> Cut {
        Cut {
            number: 1,
            line: Line {
                from: Point::new(from.0, from.1),
                to: Point::new(to.0, to.1),
            },
            measure: 10.0,
            turned: false,
            waste: false,
        }
    }

    #[test]
    fn the_form_holds_the_active_sheet() {
        let plans = vec![
            CutPlan {
                sheets: vec![key(0)],
                cuts: Vec::new(),
                turns: 0,
            },
            CutPlan {
                sheets: vec![key(1), key(2), key(3)],
                cuts: Vec::new(),
                turns: 0,
            },
        ];
        let (at, plan) = form_of(&plans, key(2)).expect("found");
        assert_eq!(at, 1);
        assert_eq!(sheet_range(plan), Some((2, 4)));
        assert_eq!(first_sheet(plan), Some(key(1)));
        assert!(form_of(&plans, key(9)).is_none());
    }

    #[test]
    fn direction_follows_the_line() {
        assert!(vertical(&cut((5.0, 0.0), (5.0, 100.0))));
        assert!(!vertical(&cut((0.0, 5.0), (100.0, 5.0))));
    }

    #[test]
    fn the_search_ignores_case() {
        let names = vec![
            "Form 1 · Bogen 1".to_owned(),
            "Form 12 · Bogen 12".to_owned(),
        ];
        assert_eq!(matching(&names, ""), vec![0, 1]);
        assert_eq!(matching(&names, "form 12"), vec![1]);
    }
}
