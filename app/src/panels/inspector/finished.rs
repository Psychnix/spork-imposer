// SPDX-License-Identifier: GPL-3.0-or-later

//! The finished size of a product from its first page (`docs/specs/ui/panels-core.md` 5.3.2):
//! the page as the engine places it, and for a folded product one panel of the open sheet.

use std::collections::{HashMap, HashSet};

use spork_engine::page::PageFrame;
use spork_geom::{Length, Size};
use spork_model::job::{PageAdjust, PageKind, PartKind, Product, ProductKind, ProductPart};
use spork_model::marks::{FoldScheme, PanelWidth};
use spork_model::{AssetId, LogicalPage, PageId, SourceId};
use spork_session::SliceData;

use super::{POOL, Pool};
use crate::session::{SliceState, SliceStore, State};
use spork_session::Slice;

/// One page of a product, as far as its size is concerned.
pub(super) enum Page<'a> {
    /// A page of a source, with what the product changed on it.
    Content(SourceId, u32, &'a PageAdjust),
    /// A placeholder, which has the size it was given.
    Placeholder(Size<Length>),
    /// A blank, which has no size of its own.
    Blank,
}

/// The pages of a product in the loaded part of the pool, in the order of its parts.
pub(super) struct Pages<'a> {
    pub list: Vec<Page<'a>>,
    /// Some page of the product is not in the chunks of the pool that are loaded.
    pub unplaced: bool,
    /// The last chunk of the pool a page of the product was found in (0 for the first). The
    /// chunks up to it stay wanted, so that they are refreshed when the pages change and are
    /// not forgotten by the store.
    pub last_chunk: u32,
}

impl Pages<'_> {
    /// The sources the content pages come from, each once, in the order of first use.
    pub fn sources(&self) -> Vec<SourceId> {
        let mut seen = HashSet::new();
        self.list
            .iter()
            .filter_map(|page| match page {
                Page::Content(source, ..) => Some(*source),
                _ => None,
            })
            .filter(|source| seen.insert(*source))
            .collect()
    }
}

/// The pages of `product` the size comes from, in the loaded part of the pool. These are the
/// pages of its body: a cover or a jacket is bound around the body and has the size of the open
/// sheet, and the engine takes the closed size from the body. A product that has nothing else
/// than covers and jackets takes their pages. A page that is not in the pool at all (the pool is
/// complete) is a missing page, which has no size.
pub(super) fn pages_of<'a>(product: &Product, pool: &Pool<'a>) -> Pages<'a> {
    let by_id: HashMap<PageId, (usize, &'a LogicalPage)> = pool
        .pages
        .iter()
        .enumerate()
        .map(|(at, &page)| (page.id, (at, page)))
        .collect();
    let mut unplaced = false;
    let mut last = 0;
    let is_wrap = |part: &ProductPart| matches!(part.kind, PartKind::Cover | PartKind::Jacket);
    let has_body = product.parts.iter().any(|part| !is_wrap(part));
    let list = product
        .parts
        .iter()
        .filter(|part| !has_body || !is_wrap(part))
        .flat_map(|part| part.pages.iter())
        .filter_map(|id| match by_id.get(id) {
            Some(&(at, page)) => {
                last = last.max(at);
                Some(match page.kind {
                    PageKind::Content { source, page_index } => {
                        Page::Content(source, page_index, &page.adjust)
                    }
                    PageKind::Placeholder { size } => Page::Placeholder(size),
                    PageKind::Blank => Page::Blank,
                })
            }
            None => {
                unplaced |= !pool.complete();
                None
            }
        })
        .collect();
    Pages {
        list,
        unplaced,
        last_chunk: u32::try_from(last).map_or(0, |at| at / POOL),
    }
}

/// The fold scheme of a folded product, as far as the app knows it.
#[derive(Clone, Copy)]
pub(super) enum Scheme<'a> {
    /// The product is not folded.
    NotFolded,
    /// The scheme is on its way.
    Loading,
    /// The session could not give it.
    Missing,
    /// The scheme.
    Known(&'a FoldScheme),
}

/// The fold scheme `fold` of a job: the copy the job carries comes first, as the engine imposes
/// with it, and the library is the fallback. The second part is the scheme to ask the library
/// for.
pub(super) fn scheme_of<'a>(
    state: &'a State,
    store: &'a SliceStore,
    fold: &AssetId,
) -> (Scheme<'a>, Option<AssetId>) {
    let job = store.get(&Slice::Job);
    match job.and_then(|entry| entry.data.as_ref()) {
        Some(SliceData::Job { job }) => {
            if let Some(scheme) = job.overrides.fold_schemes.get(fold) {
                return (Scheme::Known(scheme), None);
            }
        }
        // The job did not come: the library is all there is.
        _ if job.is_some_and(|entry| matches!(entry.state, SliceState::Error(_))) => {}
        _ => return (Scheme::Loading, None),
    }
    match state.fold_scheme(fold) {
        None => (Scheme::Loading, Some(fold.clone())),
        Some(None) => (Scheme::Missing, None),
        Some(Some(scheme)) => (Scheme::Known(scheme), None),
    }
}

/// The size the engine takes for a product without a fixed size, and whether it is still on its
/// way (a page, the analysis of a source or the fold scheme is not loaded yet). Every page is
/// framed as the engine frames a source page: with its `/Rotate`, the user unit and what the
/// product changed on it. The size is the one most pages share (see [`common_size`]), blanks and
/// pages the session could not give have none, and for a folded product it is one panel of the
/// open sheet.
pub(super) fn size_of_pages(
    store: &SliceStore,
    product: &Product,
    pages: &Pages<'_>,
    scheme: Scheme<'_>,
) -> (Option<Size<Length>>, bool) {
    let mut sizes: Vec<(f64, f64)> = Vec::new();
    let mut pending = pages.unplaced;
    for page in &pages.list {
        match page {
            Page::Blank => {}
            Page::Placeholder(size) => sizes.push((size.w.to_pt(), size.h.to_pt())),
            Page::Content(source, index, adjust) => {
                let Some(entry) = store.get(&Slice::Analysis { source: *source }) else {
                    pending = true;
                    continue;
                };
                let Some(SliceData::Analysis { meta, .. }) = entry.data.as_ref() else {
                    pending |= !matches!(entry.state, SliceState::Error(_));
                    continue;
                };
                if let Some(page) = meta.pages.get(*index as usize) {
                    let size = PageFrame::of_source(&page.boxes, adjust).trim.size();
                    sizes.push((size.w, size.h));
                }
            }
        }
    }
    if pending {
        return (None, true);
    }
    let Some(open) = common_size(&sizes) else {
        return (None, false);
    };
    let (w, h) = match (&product.kind, scheme) {
        (ProductKind::Folded { .. }, Scheme::Loading) => return (None, true),
        (ProductKind::Folded { .. }, Scheme::Missing) => return (None, false),
        (ProductKind::Folded { .. }, Scheme::Known(scheme)) => closed_size(scheme, open),
        _ => open,
    };
    (Some(Size::new(Length::pt(w), Length::pt(h))), false)
}

/// The size most of `sizes` (points) share, the first one on a tie: the rule of the engine
/// (`pipeline::common_size`), which counts the sizes that differ by less than 0.01 pt as one.
/// Equal sizes are counted once and for all, so that a product with thousands of pages of the
/// same size costs no more than one with a few.
fn common_size(sizes: &[(f64, f64)]) -> Option<(f64, f64)> {
    let same = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01;
    let mut distinct: Vec<((f64, f64), usize)> = Vec::new();
    let mut at: HashMap<(u64, u64), usize> = HashMap::new();
    for &size in sizes {
        let slot = *at
            .entry((size.0.to_bits(), size.1.to_bits()))
            .or_insert_with(|| {
                distinct.push((size, 0));
                distinct.len() - 1
            });
        distinct[slot].1 += 1;
    }
    let mut best: Option<((f64, f64), usize)> = None;
    for &(a, _) in &distinct {
        let n: usize = distinct
            .iter()
            .filter(|&&(b, _)| same(a, b))
            .map(|&(_, count)| count)
            .sum();
        if best.is_none_or(|(_, m)| n > m) {
            best = Some((a, n));
        }
    }
    best.map(|(size, _)| size)
}

/// The closed size of a folded product whose pages are the open sheet `open` (points): the
/// width every panel of equal width has, so that all panels add up to the open width. This is
/// the size the engine takes for a folded product without a fixed size.
fn closed_size(scheme: &FoldScheme, open: (f64, f64)) -> (f64, f64) {
    let cols = scheme.grid.cols.max(1);
    let rows = scheme.grid.rows.max(1);
    let mut rules = vec![PanelWidth::Equal; cols as usize];
    for rule in &scheme.panels {
        if let Some(r) = rules.get_mut(rule.panel as usize) {
            *r = rule.width;
        }
    }
    let (mut fixed, mut shorter, mut free) = (0.0, 0.0, 0u32);
    for rule in rules {
        match rule {
            PanelWidth::Equal => free += 1,
            PanelWidth::Shorter { by } => {
                free += 1;
                shorter += by.to_pt();
            }
            PanelWidth::Fixed { width } => fixed += width.to_pt(),
        }
    }
    let w = if free == 0 {
        open.0 / f64::from(cols)
    } else {
        (open.0 - fixed + shorter) / f64::from(free)
    };
    (w, open.1 / f64::from(rows))
}

#[cfg(test)]
mod tests {
    use spork_model::AssetId;
    use spork_model::common::Grid;
    use spork_model::marks::PanelWidthRule;

    use super::*;

    fn scheme(cols: u32, rows: u32, panels: Vec<PanelWidthRule>) -> FoldScheme {
        FoldScheme {
            id: AssetId::new("fold.test").expect("an id"),
            name: "Test".to_owned(),
            pages: 6,
            grid: Grid { cols, rows },
            folds: Vec::new(),
            panels,
            spine_fold_index: None,
            jdf_name: None,
        }
    }

    #[test]
    fn the_size_most_pages_share_wins_and_the_first_wins_a_tie() {
        let a = (300.0, 400.0);
        let b = (200.0, 300.0);
        assert_eq!(common_size(&[]), None);
        assert_eq!(common_size(&[a, b, b]), Some(b));
        assert_eq!(common_size(&[a, b]), Some(a));
        assert_eq!(common_size(&[b, a, a, b]), Some(b));
    }

    #[test]
    fn sizes_less_than_a_hundredth_of_a_point_apart_count_as_one() {
        let a = (300.0, 400.0);
        let near = (300.004, 400.0);
        let b = (200.0, 300.0);
        // `near` and `a` are two against one `b`, whichever comes first.
        assert_eq!(common_size(&[b, a, near]), Some(a));
        assert_eq!(common_size(&[b, near, a]), Some(near));
        assert_eq!(common_size(&[a, (300.02, 400.0), b]), Some(a));
    }

    #[test]
    fn equal_panels_share_the_open_width() {
        let (w, h) = closed_size(&scheme(3, 2, Vec::new()), (600.0, 400.0));
        assert!((w - 200.0).abs() < 1e-9);
        assert!((h - 200.0).abs() < 1e-9);
    }

    #[test]
    fn a_fixed_panel_is_taken_off_and_a_shorter_one_is_added_back() {
        // Three panels: one of 100 pt, one shorter by 10 pt, one equal: the equal share is
        // (600 - 100 + 10) / 2.
        let rules = vec![
            PanelWidthRule {
                panel: 0,
                width: PanelWidth::Fixed {
                    width: Length::pt(100.0),
                },
            },
            PanelWidthRule {
                panel: 1,
                width: PanelWidth::Shorter {
                    by: Length::pt(10.0),
                },
            },
        ];
        let (w, _) = closed_size(&scheme(3, 1, rules), (600.0, 400.0));
        assert!((w - 255.0).abs() < 1e-9);
    }
}
