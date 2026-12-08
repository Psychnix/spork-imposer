// SPDX-License-Identifier: GPL-3.0-or-later

//! Folded products without binding (plan 5.21): fold lines at the panel boundaries of montage
//! pages, and the check of a montage page against the panels of its fold scheme. Single panels
//! go through the signature generator instead.

use spork_geom::{Point, Size, Transform};
use spork_model::imposed::{FoldLine, Line};
use spork_model::job::{Product, ProductKind, SizeSpec};
use spork_model::marks::{FoldDirection, FoldScheme, PanelWidth};
use spork_model::{Issue, IssueCode, IssueLoc, LibrarySnapshots};

use crate::fold::{self, Panels, SpineSide};
use crate::form::Slot;
use crate::generator;
use crate::page::hundredths;
use crate::resolve::Resolved;

/// A montage page may differ this much from the panels side by side (0.1 mm, in points).
const WIDTH_TOLERANCE: f64 = 0.1 * 72.0 / 25.4;

/// The panels of a folded product as its montage pages show them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Montage {
    /// The open product: all panels side by side.
    pub open: Size,
    /// The product's size is given, so the pages are checked against the panels.
    pub checked: bool,
    /// Fold lines of the outside, in the page frame (head up, origin at the lower left).
    outside: Vec<FoldLine>,
    /// Fold lines of the inside, seen on the inside.
    inside: Vec<FoldLine>,
}

impl Montage {
    /// The montage of `product` if it is a folded product. Without a fixed size the closed
    /// size follows from the most common size of its pages `list`. Reports a missing or broken
    /// scheme at `at`.
    pub fn of(
        product: &Product,
        pages: &[Resolved],
        list: &[usize],
        library: &LibrarySnapshots,
        at: &IssueLoc,
        issues: &mut Vec<Issue>,
    ) -> Option<Self> {
        let ProductKind::Folded { fold: id } = &product.kind else {
            return None;
        };
        let Some(scheme) = library.fold_schemes.get(id) else {
            issues.push(Issue::new(IssueCode::PresetMissing, at.clone()).arg("id", id.as_str()));
            return None;
        };
        let (closed, checked) = match product.finished_size {
            SizeSpec::Fixed { size } => (size.to_pt(), true),
            SizeSpec::FromPages => (
                closed_size(scheme, crate::pipeline::common_size(pages, list)?),
                false,
            ),
        };
        let panels = Panels::of(scheme, closed);
        let spine = SpineSide::of(product.reading_direction, false);
        let layout = match fold::simulate_sized(scheme, spine, &panels) {
            Ok(layout) => layout,
            Err(e) => {
                issues.push(
                    Issue::new(IssueCode::InvalidValue, at.clone())
                        .arg("field", "fold")
                        .arg("value", id.as_str())
                        .arg("reason", e.to_string()),
                );
                return None;
            }
        };
        let xs = running(&panels.cols);
        let ys = running(&panels.rows);
        let open = Size::new(xs[xs.len() - 1], ys[ys.len() - 1]);
        let outside: Vec<FoldLine> = generator::fold_lines(&layout.creases, &xs, &ys)
            .into_iter()
            .map(|f| FoldLine {
                line: f.line,
                direction: f.direction,
                order: f.order,
            })
            .collect();
        // The inside is the back of the open sheet, turned over its vertical axis.
        let mirror = |p: Point| Point::new(open.w - p.x, p.y);
        let inside = outside
            .iter()
            .map(|f| FoldLine {
                line: Line {
                    from: mirror(f.line.from),
                    to: mirror(f.line.to),
                },
                direction: match f.direction {
                    FoldDirection::Over => FoldDirection::Under,
                    FoldDirection::Under => FoldDirection::Over,
                },
                order: f.order,
            })
            .collect();
        Some(Self {
            open,
            checked,
            outside,
            inside,
        })
    }

    /// Fold lines on the sheet for a page at `folio` (from 1 in its part) in `slot`: odd pages
    /// show the outside, even pages the inside.
    pub fn lines(&self, folio: u32, slot: &Slot) -> impl Iterator<Item = FoldLine> + '_ {
        let lines = if folio % 2 == 1 {
            &self.outside
        } else {
            &self.inside
        };
        let local = slot.turn.inverse().rotate_size(slot.trim.size());
        let t = Transform::quadrant_in_place(slot.turn, local)
            .then(Transform::translate(slot.trim.x0, slot.trim.y0));
        let t = slot.free_turn().map_or(t, |f| t.then(f));
        lines.iter().map(move |f| FoldLine {
            line: Line {
                from: t.apply(f.line.from),
                to: t.apply(f.line.to),
            },
            ..*f
        })
    }

    /// `W_PAGE_SIZE_MISMATCH` for a montage page of trimmed size `trim` that is not as wide
    /// and high as the panels side by side.
    pub fn check(&self, trim: Size, at: IssueLoc) -> Option<Issue> {
        let (dw, dh) = (trim.w - self.open.w, trim.h - self.open.h);
        (self.checked && (dw.abs() > WIDTH_TOLERANCE || dh.abs() > WIDTH_TOLERANCE)).then(|| {
            Issue::new(IssueCode::PageSizeMismatch, at)
                .arg("dw", hundredths(dw))
                .arg("dh", hundredths(dh))
        })
    }
}

/// The closed size of a product whose montage pages are `open`: the width every panel of
/// equal width has, so that all panels add up to the open width.
fn closed_size(scheme: &FoldScheme, open: Size) -> Size {
    let cols = scheme.grid.cols.max(1);
    let rows = scheme.grid.rows.max(1);
    let mut rules: Vec<PanelWidth> = vec![PanelWidth::Equal; cols as usize];
    for rule in &scheme.panels {
        if let Some(r) = rules.get_mut(rule.panel as usize) {
            *r = rule.width;
        }
    }
    let (mut fixed, mut shorter, mut free) = (0.0, 0.0, 0u32);
    for r in rules {
        match r {
            PanelWidth::Equal => free += 1,
            PanelWidth::Shorter { by } => {
                free += 1;
                shorter += by.to_pt();
            }
            PanelWidth::Fixed { width } => fixed += width.to_pt(),
        }
    }
    let w = if free == 0 {
        open.w / f64::from(cols)
    } else {
        (open.w - fixed + shorter) / f64::from(free)
    };
    Size::new(w, open.h / f64::from(rows))
}

/// Running sums from 0: the boundaries of panels of the given sizes.
fn running(sizes: &[f64]) -> Vec<f64> {
    let mut out = Vec::with_capacity(sizes.len() + 1);
    let mut at = 0.0;
    out.push(at);
    for s in sizes {
        at += s;
        out.push(at);
    }
    out
}
