// SPDX-License-Identifier: GPL-3.0-or-later

//! Montage pages: folded products without binding (plan 5.21) and cover spreads of bound
//! products (plan 5.4). Fold lines at the panel boundaries of montage pages, and the check of a
//! montage page against its panels. Single panels and single cover pages go through the
//! signature generator instead.

use spork_geom::{Point, Size, Transform};
use spork_model::imposed::{FoldLine, Line};
use spork_model::job::{
    CoverSource, Product, ProductKind, ProductPart, ReadingDirection, SizeSpec,
};
use spork_model::marks::{FoldDirection, FoldScheme, PanelWidth};
use spork_model::{Issue, IssueCode, IssueLoc, LibrarySnapshots, PageId};

use crate::fold::{self, Panels, SpineSide};
use crate::form::Slot;
use crate::generator;
use crate::page::hundredths;
use crate::resolve::Resolved;
use crate::spine::{self, SPINE_TOLERANCE};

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
    /// A cover spread: only its pages are montage pages.
    cover: Option<CoverSpread>,
}

/// The pages of a cover spread and the widths its check needs, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
struct CoverSpread {
    outside: PageId,
    inside: Option<PageId>,
    /// Spine width.
    spine: f64,
    /// Both covers and the flaps: the open width without the spine.
    rest: f64,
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
            cover: None,
        })
    }

    /// The montage of a cover delivered as a spread (spec 7g): from the left U4, spine, U1
    /// (right to left: U1, spine, U4), the flaps beside them; `closed` is the trimmed size of
    /// the body and `spine` the spine width. `None` for any other part.
    pub fn cover(product: &Product, part: &ProductPart, closed: Size, spine: f64) -> Option<Self> {
        let spec = part.cover.as_ref()?;
        let CoverSource::Spread { outside, inside } = &spec.source else {
            return None;
        };
        let flaps = spec.flaps.unwrap_or_default();
        // Panels from the left, with whether each is the spine; flaps without width drop out.
        let (left, right) = match product.reading_direction {
            ReadingDirection::Ltr => (flaps.back.to_pt(), flaps.front.to_pt()),
            ReadingDirection::Rtl => (flaps.front.to_pt(), flaps.back.to_pt()),
        };
        let panels: Vec<(f64, bool)> = [
            (left, false),
            (closed.w, false),
            (spine, true),
            (closed.w, false),
            (right, false),
        ]
        .into_iter()
        .filter(|&(w, is_spine)| w > 0.0 || is_spine)
        .collect();
        // A crease between every two panels: order 1 at the spine, 2 at the flaps.
        let mut outside_lines = Vec::new();
        let mut x = 0.0;
        for pair in panels.windows(2) {
            x += pair[0].0;
            outside_lines.push(FoldLine {
                line: Line {
                    from: Point::new(x, 0.0),
                    to: Point::new(x, closed.h),
                },
                direction: FoldDirection::Under,
                order: if pair[0].1 || pair[1].1 { 1 } else { 2 },
            });
        }
        x += panels.last().map_or(0.0, |p| p.0);
        let open = Size::new(x, closed.h);
        let inside_lines = outside_lines
            .iter()
            .map(|f| FoldLine {
                line: Line {
                    from: Point::new(open.w - f.line.from.x, f.line.from.y),
                    to: Point::new(open.w - f.line.to.x, f.line.to.y),
                },
                direction: FoldDirection::Over,
                order: f.order,
            })
            .collect();
        Some(Self {
            open,
            checked: true,
            outside: outside_lines,
            inside: inside_lines,
            cover: Some(CoverSpread {
                outside: *outside,
                inside: *inside,
                spine,
                rest: open.w - spine,
            }),
        })
    }

    /// Which side `page` shows: odd pages of a folded product the outside, even pages the
    /// inside; of a cover spread its named pages. `None` when it is no montage page.
    fn shows_outside(&self, page: &Resolved) -> Option<bool> {
        match &self.cover {
            Some(c) if page.id == c.outside => Some(true),
            Some(c) if Some(page.id) == c.inside => Some(false),
            Some(_) => None,
            None => page.folio.map(|f| f % 2 == 1),
        }
    }

    /// Fold lines on the sheet for `page` in `slot`.
    pub fn lines(&self, page: &Resolved, slot: &Slot) -> impl Iterator<Item = FoldLine> + '_ {
        let lines: &[FoldLine] = match self.shows_outside(page) {
            Some(true) => &self.outside,
            Some(false) => &self.inside,
            None => &[],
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
    /// and high as the panels side by side. A cover spread is checked in its height only, and
    /// reports a width off by more than [`SPINE_TOLERANCE`] as `W_SPINE_WIDTH_MISMATCH`.
    pub fn check(&self, page: &Resolved, trim: Size) -> Vec<Issue> {
        let at = || IssueLoc::Page { id: page.id };
        let (dw, dh) = (trim.w - self.open.w, trim.h - self.open.h);
        let size = |dw: f64, dh: f64| {
            Issue::new(IssueCode::PageSizeMismatch, at())
                .arg("dw", hundredths(dw))
                .arg("dh", hundredths(dh))
        };
        let Some(cover) = &self.cover else {
            return (self.checked && (dw.abs() > WIDTH_TOLERANCE || dh.abs() > WIDTH_TOLERANCE))
                .then(|| size(dw, dh))
                .into_iter()
                .collect();
        };
        if self.shows_outside(page).is_none() {
            return Vec::new();
        }
        let mut out = Vec::new();
        if dh.abs() > WIDTH_TOLERANCE {
            out.push(size(dw, dh));
        }
        if dw.abs() > SPINE_TOLERANCE {
            let actual = trim.w - cover.rest;
            out.push(
                Issue::new(IssueCode::SpineWidthMismatch, at())
                    .arg("expected", spine::mm(cover.spine))
                    .arg("actual", spine::mm(actual))
                    .arg("diff", spine::mm(actual - cover.spine)),
            );
        }
        out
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
