// SPDX-License-Identifier: GPL-3.0-or-later

//! Cache keys for incremental recomputation (plan 4.9): a layout is computed again only when
//! something it depends on changed.

use std::collections::BTreeSet;
use std::fmt;

use serde::Serialize;
use spork_model::job::{CoverSource, PageKind, ProductKind};
use spork_model::layout::{BackPattern, Generator, Layout, SlotContent};
use spork_model::library::MarkSet;
use spork_model::{Asset, AssetId, AssetKind, AssetRef, Job, LayoutId, PageId, PartId, SourceId};

/// Key of a computed layout.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CacheKey([u8; 32]);

impl CacheKey {
    /// The key as hex.
    #[must_use]
    pub fn to_hex(&self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }
}

impl fmt::Debug for CacheKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CacheKey({})", &self.to_hex()[..16])
    }
}

struct KeyHasher(blake3::Hasher);

impl KeyHasher {
    fn new(context: &str) -> Self {
        Self(blake3::Hasher::new_derive_key(context))
    }

    /// Adds a labelled value as length-prefixed JSON, so different splits never collide.
    fn add<T: Serialize + ?Sized>(&mut self, tag: &str, value: &T) {
        // Model values are plain data; serializing them cannot fail.
        let bytes = serde_json::to_vec(value).unwrap_or_default();
        for part in [tag.as_bytes(), &bytes] {
            self.0.update(&(part.len() as u64).to_le_bytes());
            self.0.update(part);
        }
    }

    fn finish(&self) -> CacheKey {
        CacheKey(*self.0.finalize().as_bytes())
    }
}

/// The key of a layout: the layout itself, the job's descriptive data (used by text marks),
/// the products and parts it places with their pages and sources, and the preset snapshots
/// it uses. `None` if the layout does not exist.
#[must_use]
pub fn layout_key(job: &Job, id: LayoutId) -> Option<CacheKey> {
    let layout = job.layouts.iter().find(|l| l.id == id)?;
    let mut h = KeyHasher::new("spork-imposer layout cache v1");
    // Guides only help placing in the canvas: they do not change the result.
    if layout.guides.is_empty() {
        h.add("layout", layout);
    } else {
        let mut bare = layout.clone();
        bare.guides.clear();
        h.add("layout", &bare);
    }
    h.add("meta", &job.meta);
    h.add("mark_sets", &job.mark_sets);

    let mut parts: BTreeSet<PartId> = layout.parts.iter().copied().collect();
    if let Generator::Gang { items, .. } = &layout.generator {
        for item in items {
            if let Some(product) = job.products.iter().find(|p| p.id == item.product) {
                parts.extend(product.parts.iter().map(|p| p.id));
            }
        }
    }
    // Every page the layout reaches: the pages and cover spreads of its parts, and pages it
    // names itself.
    let mut pages = direct_pages(layout);
    for product in &job.products {
        if !product.parts.iter().any(|p| parts.contains(&p.id)) {
            continue;
        }
        // The product without its parts, then only the parts this layout places.
        let mut head = product.clone();
        head.parts.clear();
        h.add("product", &head);
        for part in product.parts.iter().filter(|p| parts.contains(&p.id)) {
            h.add("part", part);
            pages.extend(part.pages.iter().copied());
            if let Some(cover) = &part.cover
                && let CoverSource::Spread { outside, inside } = cover.source
            {
                pages.insert(outside);
                pages.extend(inside);
            }
        }
    }
    let mut sources: BTreeSet<SourceId> = BTreeSet::new();
    for page in pages.iter().filter_map(|id| job.page(*id)) {
        h.add("page", page);
        if let PageKind::Content { source, .. } = page.kind {
            sources.insert(source);
        }
    }
    for source in sources.iter().filter_map(|id| job.source(*id)) {
        h.add(
            "source",
            &(source.id, &source.sha256, source.page_count, source.status),
        );
    }

    let mut presets = layout_presets(job, layout);
    for product in job
        .products
        .iter()
        .filter(|p| p.parts.iter().any(|q| parts.contains(&q.id)))
    {
        if let ProductKind::Folded { fold } = &product.kind {
            presets.insert(AssetRef::new(AssetKind::FoldScheme, fold.clone()));
        }
        for part in product.parts.iter().filter(|q| parts.contains(&q.id)) {
            if let Some(paper) = &part.paper {
                presets.insert(AssetRef::new(AssetKind::Paper, paper.clone()));
            }
        }
    }
    let mut todo: Vec<AssetRef> = presets.iter().cloned().collect();
    while let Some(r) = todo.pop() {
        if let Some(asset) = job.overrides.get(&r) {
            for next in asset.asset_refs() {
                if presets.insert(next.clone()) {
                    todo.push(next);
                }
            }
        }
    }
    for r in &presets {
        h.add("preset", &(r, job.overrides.get(r)));
    }
    Some(h.finish())
}

/// Pages a layout names itself rather than through its parts: pages in manual slots and the
/// fixed back page of step and repeat.
fn direct_pages(layout: &Layout) -> BTreeSet<PageId> {
    match &layout.generator {
        Generator::StepRepeat {
            back: BackPattern::SamePage { page },
            ..
        } => BTreeSet::from([*page]),
        Generator::Manual { slots } => slots
            .iter()
            .filter_map(|slot| match slot.content {
                SlotContent::Page { page } => Some(page),
                _ => None,
            })
            .collect(),
        _ => BTreeSet::new(),
    }
}

/// Presets a layout uses directly: press, paper, fold schemes, its marks and the job's mark
/// sets.
fn layout_presets(job: &Job, layout: &Layout) -> BTreeSet<AssetRef> {
    let mut out = BTreeSet::new();
    if let Some(id) = &layout.sheet.press {
        out.insert(AssetRef::new(AssetKind::Press, id.clone()));
    }
    if let Some(id) = &layout.sheet.paper {
        out.insert(AssetRef::new(AssetKind::Paper, id.clone()));
    }
    if let Generator::Signature {
        scheme,
        signature_plan,
        ..
    } = &layout.generator
    {
        out.insert(AssetRef::new(AssetKind::FoldScheme, scheme.clone()));
        out.extend(
            signature_plan
                .schemes()
                .iter()
                .map(|s| AssetRef::new(AssetKind::FoldScheme, s.clone())),
        );
    }
    for id in &job.mark_sets {
        out.insert(AssetRef::new(AssetKind::MarkSet, id.clone()));
    }
    // The layout's marks seen as a mark set give the presets they use.
    if let Ok(id) = AssetId::new("layout") {
        let marks = Asset::MarkSet(MarkSet {
            id,
            name: String::new(),
            marks: layout.marks.iter().map(|m| m.def.clone()).collect(),
        });
        out.extend(marks.asset_refs());
    }
    out
}
