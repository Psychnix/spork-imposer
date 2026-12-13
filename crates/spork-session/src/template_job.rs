// SPDX-License-Identifier: GPL-3.0-or-later

//! The sources and pages of an open job in the job a template made of them (L2).
//!
//! `spork_library::instantiate` knows files and their physical pages. The open job has more:
//! source ids with their password reference and fallback resolution, pages that were deleted,
//! blanks, split halves, labels and page adjustments. This module puts that back, so applying
//! a template changes the layouts, the parts and the values, and the work done on the pages
//! stays.

use std::collections::{BTreeMap, BTreeSet};

use spork_model::job::{LogicalPage, PageKind, SourceDoc};
use spork_model::{Job, PageId, PartId, SourceId};

/// Replaces the sources and pages `instantiate` made of the sources of `old` (the last
/// `old.sources.len()` sources of `made`, in order) by the ones of `old`.
///
/// Every page of `old` keeps its id, its adjustments and its label. Each part of `made` gets
/// the pages of `old` that the template's input rules gave to the physical page they show;
/// blanks and placeholders follow the page before them in their part of `old`, or the next one
/// at its start. Pages that were in no part stay in the pool. Page ranges of the rules count
/// the physical pages of the files in their order, as they do for new files.
pub(crate) fn keep_content(made: &mut Job, old: &Job) {
    let count = old.sources.len();
    if count == 0 || made.sources.len() < count {
        return;
    }
    let at = made.sources.len() - count;
    // The sources `instantiate` made, by the source of `old` they stand for.
    let stand_for: BTreeMap<SourceId, SourceId> = made
        .sources
        .iter()
        .skip(at)
        .zip(old.sources.iter())
        .map(|(new, old)| (new.id, old.id))
        .collect();

    // The part the template gave to each physical page, and the pages made for them.
    let part_of: BTreeMap<PageId, PartId> = made
        .products
        .iter()
        .flat_map(|product| product.parts.iter())
        .flat_map(|part| part.pages.iter().map(move |page| (*page, part.id)))
        .collect();
    let mut target: BTreeMap<(SourceId, u32), PartId> = BTreeMap::new();
    let mut made_pages: BTreeSet<PageId> = BTreeSet::new();
    for page in &made.pages {
        if let PageKind::Content { source, page_index } = &page.kind
            && let Some(old_source) = stand_for.get(source)
        {
            made_pages.insert(page.id);
            if let Some(part) = part_of.get(&page.id) {
                target.insert((*old_source, *page_index), *part);
            }
        }
    }
    let Some(first) = made
        .products
        .iter()
        .flat_map(|product| product.parts.iter())
        .map(|part| part.id)
        .next()
    else {
        return;
    };

    // Out with what `instantiate` made of the files, in with what the job had.
    let own: Vec<SourceDoc> = made.sources.iter().take(at).cloned().collect();
    made.sources = own.into_iter().chain(old.sources.iter().cloned()).collect();
    let own: Vec<LogicalPage> = made
        .pages
        .iter()
        .filter(|page| !made_pages.contains(&page.id))
        .cloned()
        .collect();
    made.pages = own.into_iter().chain(old.pages.iter().cloned()).collect();
    for part in made
        .products
        .iter_mut()
        .flat_map(|product| product.parts.iter_mut())
    {
        let kept: Vec<PageId> = part
            .pages
            .iter()
            .filter(|page| !made_pages.contains(page))
            .copied()
            .collect();
        part.pages = kept.into_iter().collect();
    }

    // The pages of each part of the job, in their order, to the parts of the template.
    let by_id: BTreeMap<PageId, &LogicalPage> = old.pages.iter().map(|p| (p.id, p)).collect();
    let mut placed: BTreeMap<PartId, Vec<PageId>> = BTreeMap::new();
    for old_part in old.products.iter().flat_map(|product| product.parts.iter()) {
        let pages: Vec<PageId> = old_part
            .pages
            .iter()
            .copied()
            .filter(|id| by_id.contains_key(id))
            .collect();
        let mut parts: Vec<Option<PartId>> = pages
            .iter()
            .map(|id| match &by_id[id].kind {
                PageKind::Content { source, page_index } => {
                    target.get(&(*source, *page_index)).copied()
                }
                _ => None,
            })
            .collect();
        // Pages without a place of their own go where the page before them went; at the start
        // of the part, where the next page goes.
        let mut last = None;
        for part in &mut parts {
            if part.is_some() {
                last = *part;
            } else {
                *part = last;
            }
        }
        let mut next = None;
        for part in parts.iter_mut().rev() {
            if part.is_some() {
                next = *part;
            } else {
                *part = next;
            }
        }
        for (page, part) in pages.into_iter().zip(parts) {
            placed.entry(part.unwrap_or(first)).or_default().push(page);
        }
    }
    for part in made
        .products
        .iter_mut()
        .flat_map(|product| product.parts.iter_mut())
    {
        for page in placed.remove(&part.id).unwrap_or_default() {
            part.pages.push_back(page);
        }
    }
}

#[cfg(test)]
mod tests {
    use spork_model::job::{
        PageAdjust, PartKind, Product, ProductKind, ProductPart, SecretRef, SourceKind,
        SourceStatus,
    };
    use spork_model::{JobId, ProductId};
    use uuid::Uuid;

    use super::*;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn source(n: u128, password: Option<SecretRef>) -> SourceDoc {
        SourceDoc {
            id: SourceId(id(n)),
            kind: SourceKind::Pdf,
            path_abs: format!("/test/{n}.pdf"),
            path_rel: None,
            sha256: format!("{n:064}"),
            size: 1,
            mtime: None,
            page_count: 4,
            fallback_dpi: Some(150),
            password,
            color_info_cache_key: None,
            status: SourceStatus::Ok,
        }
    }

    fn content(n: u128, source: u128, index: u32) -> LogicalPage {
        LogicalPage {
            id: PageId(id(n)),
            kind: PageKind::Content {
                source: SourceId(id(source)),
                page_index: index,
            },
            label: None,
            adjust: PageAdjust::default(),
        }
    }

    fn blank(n: u128) -> LogicalPage {
        LogicalPage {
            id: PageId(id(n)),
            kind: PageKind::Blank,
            label: None,
            adjust: PageAdjust::default(),
        }
    }

    fn job_of(parts: &[(u128, &[u128])]) -> Job {
        let mut job = Job::new(JobId(id(0)));
        let mut product = Product::new(ProductId(id(2)), "Produkt", ProductKind::Bound);
        for (part, pages) in parts {
            let mut p = ProductPart::new(PartId(id(*part)), "Teil", PartKind::Body);
            for page in *pages {
                p.pages.push_back(PageId(id(*page)));
            }
            product.parts.push_back(p);
        }
        job.products.push_back(product);
        job
    }

    fn pages_of(job: &Job, part: u128) -> Vec<u128> {
        job.products
            .iter()
            .flat_map(|p| p.parts.iter())
            .find(|p| p.id == PartId(id(part)))
            .unwrap()
            .pages
            .iter()
            .map(|p| p.0.as_u128())
            .collect()
    }

    /// What `instantiate` makes of one file of four pages: the template's parts 10 (pages 1
    /// and 2 by a rule) and 11 (the rest), new ids for the file and its pages.
    fn made() -> Job {
        let mut job = job_of(&[(10, &[501, 502]), (11, &[503, 504])]);
        job.sources.push_back(source(900, None));
        for (i, n) in (501..=504).enumerate() {
            job.pages.push_back(content(n, 900, i as u32));
        }
        job
    }

    /// The open job: the same file, page 2 deleted, a blank after page 3, page 4 turned,
    /// all in one part.
    fn old() -> Job {
        let mut job = job_of(&[(1, &[101, 103, 150, 104])]);
        job.sources.push_back(source(5, Some(SecretRef::Session)));
        job.pages.push_back(content(101, 5, 0));
        job.pages.push_back(content(103, 5, 2));
        job.pages.push_back(blank(150));
        let mut turned = content(104, 5, 3);
        turned.adjust.rotate = spork_geom::Quadrant::R90;
        turned.label = Some("Umschlag".to_owned());
        job.pages.push_back(turned);
        job
    }

    #[test]
    fn the_sources_of_the_job_come_back_with_their_ids_and_references() {
        let mut job = made();
        keep_content(&mut job, &old());
        assert_eq!(job.sources.len(), 1);
        assert_eq!(job.sources[0], source(5, Some(SecretRef::Session)));
    }

    #[test]
    fn deleted_pages_stay_deleted_and_adjustments_and_labels_stay() {
        let mut job = made();
        keep_content(&mut job, &old());
        let ids: Vec<u128> = job.pages.iter().map(|p| p.id.0.as_u128()).collect();
        assert_eq!(
            ids,
            vec![101, 103, 150, 104],
            "no page 2, none of the new ones"
        );
        let turned = job.pages.iter().find(|p| p.id == PageId(id(104))).unwrap();
        assert_eq!(turned.adjust.rotate, spork_geom::Quadrant::R90);
        assert_eq!(turned.label.as_deref(), Some("Umschlag"));
    }

    #[test]
    fn the_rules_of_the_template_decide_the_part_and_blanks_follow_the_page_before() {
        let mut job = made();
        keep_content(&mut job, &old());
        // Physical pages 0 and 1 are the template's part 10, 2 and 3 its part 11.
        assert_eq!(pages_of(&job, 10), vec![101]);
        assert_eq!(pages_of(&job, 11), vec![103, 150, 104]);
    }

    #[test]
    fn a_blank_at_the_start_of_a_part_follows_the_page_after_it() {
        let mut old = old();
        old.pages.push_front(blank(149));
        let mut part = old.products[0].parts[0].clone();
        part.pages.push_front(PageId(id(149)));
        old.products[0].parts.set(0, part);
        let mut job = made();
        keep_content(&mut job, &old);
        assert_eq!(pages_of(&job, 10), vec![149, 101]);
    }

    #[test]
    fn pages_in_no_part_stay_in_the_pool_and_a_job_without_sources_is_left_alone() {
        let mut old = old();
        old.pages.push_back(content(105, 5, 1));
        let mut job = made();
        keep_content(&mut job, &old);
        assert!(job.pages.iter().any(|p| p.id == PageId(id(105))));
        assert!(
            !pages_of(&job, 10)
                .into_iter()
                .chain(pages_of(&job, 11))
                .any(|p| p == 105)
        );

        let mut none = Job::new(JobId(id(0)));
        none.sources.clear();
        let mut job = made();
        let before = job.clone();
        keep_content(&mut job, &none);
        assert_eq!(job, before);
    }
}
