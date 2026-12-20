// SPDX-License-Identifier: GPL-3.0-or-later

//! Which parts of a job changed between two snapshots, for change events and caches.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use spork_model::{Job, LayoutId, PageId};

use crate::rpc::Slice;

/// Changed slices of a job.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Changes {
    /// Descriptive data.
    pub meta: bool,
    /// Sources.
    pub sources: bool,
    /// Pages added, removed or changed.
    pub pages: Vec<PageId>,
    /// Order of the page pool.
    pub page_order: bool,
    /// Products and parts.
    pub products: bool,
    /// Layouts added, removed or changed.
    pub layouts: Vec<LayoutId>,
    /// Order of the layouts.
    pub layout_order: bool,
    /// Mark sets, data source, output, exports and preset snapshots.
    pub settings: bool,
}

impl Changes {
    /// Whether nothing changed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Everything, for a newly opened document.
    #[must_use]
    pub fn all(job: &Job) -> Self {
        Self {
            meta: true,
            sources: true,
            pages: job.pages.iter().map(|p| p.id).collect(),
            page_order: true,
            products: true,
            layouts: job.layouts.iter().map(|l| l.id).collect(),
            layout_order: true,
            settings: true,
        }
    }

    /// Compares two snapshots. Unchanged lists are recognised by shared storage first, so a
    /// small change of a large job stays cheap.
    #[must_use]
    pub fn between(old: &Job, new: &Job) -> Self {
        let (pages, page_order) = if old.pages.ptr_eq(&new.pages) {
            (Vec::new(), false)
        } else {
            diff(
                old.pages.iter().map(|p| (p.id, p)),
                new.pages.iter().map(|p| (p.id, p)),
            )
        };
        let (layouts, layout_order) = if old.layouts.ptr_eq(&new.layouts) {
            (Vec::new(), false)
        } else {
            diff(
                old.layouts.iter().map(|l| (l.id, l)),
                new.layouts.iter().map(|l| (l.id, l)),
            )
        };
        Self {
            meta: old.meta != new.meta || old.id != new.id,
            sources: !old.sources.ptr_eq(&new.sources) && old.sources != new.sources,
            pages,
            page_order,
            products: !old.products.ptr_eq(&new.products) && old.products != new.products,
            layouts,
            layout_order,
            settings: old.mark_sets != new.mark_sets
                || old.data != new.data
                || old.output != new.output
                || old.exports != new.exports
                || old.overrides != new.overrides,
        }
    }

    /// Whether a slice of the job must be fetched again after `job_changed` (spec 5.1). Slices
    /// of the engine result never are: they follow `imposed_changed`. The history changes with
    /// every step, also one that leaves the job as it was.
    #[must_use]
    pub fn affects(&self, slice: &Slice) -> bool {
        match slice {
            Slice::Job | Slice::OutputFiles { .. } => !self.is_empty(),
            Slice::Meta => self.meta,
            Slice::Sources | Slice::Analysis { .. } => self.sources,
            Slice::Pages { .. } => !self.pages.is_empty() || self.page_order,
            Slice::Products => self.products,
            Slice::Layout { id } => self.layouts.contains(id),
            Slice::Layouts => !self.layouts.is_empty() || self.layout_order,
            Slice::History => true,
            Slice::Records { .. } => self.settings,
            Slice::Issues
            | Slice::Imposed { .. }
            | Slice::Sheet { .. }
            | Slice::Stats
            | Slice::SignaturePlan
            | Slice::CutPlans
            | Slice::GangPlans => false,
        }
    }
}

/// Ids of added, removed or changed items, and whether the order of the common items changed.
fn diff<'a, K: Ord + Copy, V: PartialEq + 'a>(
    old: impl Iterator<Item = (K, &'a V)>,
    new: impl Iterator<Item = (K, &'a V)>,
) -> (Vec<K>, bool) {
    let old: Vec<(K, &V)> = old.collect();
    let new: Vec<(K, &V)> = new.collect();
    let old_map: BTreeMap<K, &V> = old.iter().copied().collect();
    let new_map: BTreeMap<K, &V> = new.iter().copied().collect();
    let mut changed: Vec<K> = Vec::new();
    for (k, v) in &old_map {
        match new_map.get(k) {
            Some(w) if *w == *v => {}
            _ => changed.push(*k),
        }
    }
    changed.extend(new_map.keys().filter(|k| !old_map.contains_key(k)));
    changed.sort();
    let common_old: Vec<K> = old
        .iter()
        .map(|(k, _)| *k)
        .filter(|k| new_map.contains_key(k))
        .collect();
    let common_new: Vec<K> = new
        .iter()
        .map(|(k, _)| *k)
        .filter(|k| old_map.contains_key(k))
        .collect();
    (changed, common_old != common_new)
}
