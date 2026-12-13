// SPDX-License-Identifier: GPL-3.0-or-later

//! The finished size of a product from its first page (`docs/specs/ui/panels-core.md` 5.3.2):
//! the page as the engine places it, and for a folded product one panel of the open sheet.

use spork_engine::page::PageFrame;
use spork_geom::{Length, Size};
use spork_model::job::{PageAdjust, PageKind, Product, ProductKind};
use spork_model::marks::{FoldScheme, PanelWidth};
use spork_model::{AssetId, SourceId};
use spork_session::SliceData;

use super::Pool;
use crate::session::{SliceState, SliceStore, State};
use spork_session::Slice;

/// Where the first page of a product is.
pub(super) enum First<'a> {
    /// The product has no page, or its first page is not a page of a source (a blank).
    Nothing,
    /// A page of a source, with what the product changed on it.
    Content(SourceId, u32, &'a PageAdjust),
    /// A placeholder, which has the size it was given.
    Placeholder(Size<Length>),
    /// The page is not in the chunks of the pool that are loaded.
    Unplaced,
}

/// The first page of `product` in the loaded part of the pool.
pub(super) fn first_page_of<'a>(product: &Product, pool: &Pool<'a>) -> First<'a> {
    let Some(first) = product.parts.iter().find_map(|part| part.pages.front()) else {
        return First::Nothing;
    };
    match pool.pages.iter().find(|page| page.id == *first) {
        Some(page) => match page.kind {
            PageKind::Content { source, page_index } => {
                First::Content(source, page_index, &page.adjust)
            }
            PageKind::Placeholder { size } => First::Placeholder(size),
            PageKind::Blank => First::Nothing,
        },
        None if pool.complete() => First::Nothing,
        None => First::Unplaced,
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

/// The size of the first page of a product, and whether it is still on its way (the page, its
/// analysis or the fold scheme is not loaded yet). The page is framed as the engine frames a
/// source page: with its `/Rotate`, the user unit and what the product changed on it.
pub(super) fn size_of_first_page(
    store: &SliceStore,
    product: &Product,
    pool: &Pool<'_>,
    scheme: Scheme<'_>,
) -> (Option<Size<Length>>, bool) {
    let open = match first_page_of(product, pool) {
        First::Nothing => return (None, false),
        First::Unplaced => return (None, true),
        First::Placeholder(size) => (size.w.to_pt(), size.h.to_pt()),
        First::Content(source, index, adjust) => {
            let Some(entry) = store.get(&Slice::Analysis { source }) else {
                return (None, true);
            };
            let Some(SliceData::Analysis { meta, .. }) = entry.data.as_ref() else {
                return (None, !matches!(entry.state, SliceState::Error(_)));
            };
            let Some(page) = meta.pages.get(index as usize) else {
                return (None, false);
            };
            let size = PageFrame::of_source(&page.boxes, adjust).trim.size();
            (size.w, size.h)
        }
    };
    let (w, h) = match (&product.kind, scheme) {
        (ProductKind::Folded { .. }, Scheme::Loading) => return (None, true),
        (ProductKind::Folded { .. }, Scheme::Missing) => return (None, false),
        (ProductKind::Folded { .. }, Scheme::Known(scheme)) => closed_size(scheme, open),
        _ => open,
    };
    (Some(Size::new(Length::pt(w), Length::pt(h))), false)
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
