// SPDX-License-Identifier: GPL-3.0-or-later

//! The spine of bound products (plan 5.4, spec `engine-geometrie` 7g): leaves of the body,
//! their thickness from the papers, and the width with allowance or as fixed.

use std::collections::{BTreeMap, BTreeSet};

use spork_model::imposed::{SigInfo, SpineInfo};
use spork_model::job::{Binding, CoverSource, PartKind, Product, SpineWidth};
use spork_model::{Issue, IssueCode, IssueLoc, Job, LibrarySnapshots, PageId, PartId, ProductId};

/// A fixed spine may differ this much from the computed one (0.5 mm, in points).
pub(crate) const SPINE_TOLERANCE: f64 = 0.5 * 72.0 / 25.4;

/// The spine of a product, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Spine {
    /// Leaves of the body.
    pub leaves: u32,
    /// Fixed, or computed plus allowance.
    pub width: Option<f64>,
    /// Leaves times leaf thickness.
    pub computed: Option<f64>,
}

/// Whether `binding` gives a product a spine with a width.
fn has_spine(binding: Binding) -> bool {
    matches!(
        binding,
        Binding::PerfectBound { .. } | Binding::SectionSewn | Binding::LayFlat
    )
}

/// Whether a part belongs to the body: everything but cover and jacket.
fn is_body(kind: PartKind) -> bool {
    !matches!(kind, PartKind::Cover | PartKind::Jacket)
}

/// What the signatures of a part hold.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Signed {
    /// Pages, blanks included.
    pub pages: u32,
    /// The part's pages on them.
    pub placed: BTreeSet<PageId>,
}

/// What the signatures of each part hold.
pub(crate) fn pages_by_part(signatures: &[SigInfo]) -> BTreeMap<PartId, Signed> {
    let mut out: BTreeMap<PartId, Signed> = BTreeMap::new();
    for s in signatures {
        let e = out.entry(s.part).or_default();
        e.pages += u32::try_from(s.pages.len()).unwrap_or(u32::MAX);
        e.placed.extend(s.pages.iter().flatten());
    }
    out
}

/// The spine of every product of `job` that has one. A body part counts the pages of its
/// signatures from `signed` and its own pages outside them.
pub(crate) fn spines(
    job: &Job,
    library: &LibrarySnapshots,
    signed: &BTreeMap<PartId, Signed>,
) -> BTreeMap<ProductId, Spine> {
    let mut out = BTreeMap::new();
    for product in job.products.iter().filter(|p| has_spine(p.binding)) {
        let mut leaves = 0u32;
        let mut computed = Some(0.0_f64);
        for part in product.parts.iter().filter(|p| is_body(p.kind)) {
            let pages = match signed.get(&part.id) {
                Some(s) => {
                    let outside = part.pages.iter().filter(|p| !s.placed.contains(p)).count();
                    s.pages
                        .saturating_add(u32::try_from(outside).unwrap_or(u32::MAX))
                }
                None => u32::try_from(part.pages.len()).unwrap_or(u32::MAX),
            };
            let n = pages.div_ceil(2);
            if n == 0 {
                continue;
            }
            leaves += n;
            // A layout that names no part takes every part.
            let paper = part.paper.as_ref().or_else(|| {
                job.layouts
                    .iter()
                    .find(|l| {
                        (l.parts.is_empty() || l.parts.contains(&part.id))
                            && l.sheet.paper.is_some()
                    })
                    .and_then(|l| l.sheet.paper.as_ref())
            });
            let thickness = paper
                .and_then(|id| library.papers.get(id))
                .map(|p| p.thickness.leaf_pt(p.weight_gsm));
            computed = match (computed, thickness) {
                (Some(sum), Some(t)) => Some(sum + f64::from(n) * t),
                _ => None,
            };
        }
        let width = match product.spine {
            SpineWidth::Auto { allowance } => computed.map(|c| c + allowance.to_pt()),
            SpineWidth::Fixed { width } => Some(width.to_pt()),
        };
        out.insert(
            product.id,
            Spine {
                leaves,
                width,
                computed,
            },
        );
    }
    out
}

/// Whether a product with a spine has a cover part, which depends on the spine width.
pub(crate) fn has_cover(job: &Job) -> bool {
    job.products
        .iter()
        .filter(|p| has_spine(p.binding))
        .any(|p| p.parts.iter().any(|part| part.kind == PartKind::Cover))
}

/// The spine width for a layout of `part`, if the part is a cover of single pages of a
/// product with a known spine width.
pub(crate) fn cover_spine(
    job: &Job,
    spines: &BTreeMap<ProductId, Spine>,
    part: Option<PartId>,
) -> Option<f64> {
    let (product, part) = job.part(part?)?;
    let single = part
        .cover
        .as_ref()
        .is_none_or(|c| matches!(c.source, CoverSource::SinglePages));
    (part.kind == PartKind::Cover && single)
        .then(|| spines.get(&product.id)?.width)
        .flatten()
}

/// `W_SPINE_WIDTH_CHANGED` for a fixed spine that the computed width has left behind.
pub(crate) fn changed_issue(product: &Product, spine: &Spine) -> Option<Issue> {
    let SpineWidth::Fixed { width } = product.spine else {
        return None;
    };
    let fixed = width.to_pt();
    let computed = spine.computed?;
    ((computed - fixed).abs() > SPINE_TOLERANCE).then(|| {
        Issue::new(
            IssueCode::SpineWidthChanged,
            IssueLoc::Product { id: product.id },
        )
        .arg("fixed", mm(fixed))
        .arg("computed", mm(computed))
        .arg("diff", mm(computed - fixed))
    })
}

/// Millimetres with two decimals from points; never `-0.00`.
pub(crate) fn mm(pt: f64) -> String {
    let v = (pt * 25.4 / 72.0 * 100.0).round() / 100.0;
    format!("{:.2}", if v == 0.0 { 0.0 } else { v })
}

/// The spines for the output.
pub(crate) fn info(spines: &BTreeMap<ProductId, Spine>) -> Vec<SpineInfo> {
    spines
        .iter()
        .map(|(&product, s)| SpineInfo {
            product,
            leaves: s.leaves,
            width: s.width,
            computed: s.computed,
        })
        .collect()
}
