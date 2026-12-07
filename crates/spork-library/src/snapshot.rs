// SPDX-License-Identifier: GPL-3.0-or-later

//! Snapshots of the used presets in the job (plan 4.7).
//!
//! A job computes with its own snapshots, so it gives the same result on every computer.
//! Presets the job does not have yet come from the library. When the library version differs
//! from the snapshot, the user decides whether to adopt it.

use std::collections::BTreeSet;

use spork_model::{Asset, AssetRef, Issue, IssueCode, IssueLoc, Job, LibrarySnapshots};

use crate::{ContentHash, Layer, Library};

/// Looks up presets for a job: its snapshots first, then the library.
#[derive(Clone, Copy, Debug)]
pub struct Resolver<'a> {
    snapshots: &'a LibrarySnapshots,
    library: &'a Library,
}

impl<'a> Resolver<'a> {
    /// A resolver for a job.
    #[must_use]
    pub fn new(job: &'a Job, library: &'a Library) -> Self {
        Self {
            snapshots: &job.overrides,
            library,
        }
    }

    /// The preset the job computes with.
    #[must_use]
    pub fn get(&self, r: &AssetRef) -> Option<Asset> {
        self.snapshots
            .get(r)
            .or_else(|| self.library.get(r).cloned())
    }

    /// All presets the job uses, directly or through other presets, in order. Presets that
    /// neither the job nor the library has are included.
    #[must_use]
    pub fn closure(&self, job: &Job) -> BTreeSet<AssetRef> {
        let mut done = BTreeSet::new();
        let mut todo: Vec<AssetRef> = job.asset_refs().into_iter().rev().collect();
        while let Some(r) = todo.pop() {
            if !done.insert(r.clone()) {
                continue;
            }
            if let Some(asset) = self.get(&r) {
                todo.extend(asset.asset_refs().into_iter().filter(|x| !done.contains(x)));
            }
        }
        done
    }
}

/// Makes the snapshots match the presets the job uses: missing ones are copied from the
/// library, unused ones are removed, existing ones are kept. Run before saving.
///
/// Returns `E_PRESET_MISSING` for presets that neither the job nor the library has.
pub fn embed_snapshots(job: &mut Job, library: &Library) -> Vec<Issue> {
    let resolver = Resolver::new(job, library);
    let used = resolver.closure(job);
    let mut snapshots = LibrarySnapshots::default();
    let mut issues = Vec::new();
    for r in &used {
        match resolver.get(r) {
            Some(asset) => snapshots.insert(asset),
            None => issues.push(missing(r)),
        }
    }
    job.overrides = snapshots;
    issues
}

fn missing(r: &AssetRef) -> Issue {
    Issue::new(IssueCode::PresetMissing, IssueLoc::Job)
        .arg("kind", format!("{:?}", r.kind))
        .arg("id", &r.id)
}

/// A snapshot that differs from the library.
#[derive(Clone, Debug, PartialEq)]
pub struct PresetChange {
    /// The preset.
    pub asset: AssetRef,
    /// Name in the library.
    pub name: String,
    /// Layer the library version comes from.
    pub layer: Layer,
    /// Hash of the snapshot.
    pub snapshot: ContentHash,
    /// Hash of the library version.
    pub library: ContentHash,
}

/// Snapshots whose library version differs, for the question on opening a job. Presets the
/// job uses without a snapshot give `W_PRESET_NOT_EMBEDDED`, unknown ones `E_PRESET_MISSING`.
#[must_use]
pub fn changed_presets(job: &Job, library: &Library) -> (Vec<PresetChange>, Vec<Issue>) {
    let resolver = Resolver::new(job, library);
    let mut changes = Vec::new();
    let mut issues = Vec::new();
    for r in resolver.closure(job) {
        let snapshot = job.overrides.get(&r);
        let current = library.resolve(&r);
        match (snapshot, current) {
            (Some(snap), Some(lib)) => {
                let (a, b) = (ContentHash::of_asset(&snap), ContentHash::of_asset(lib.doc));
                if a != b {
                    issues.push(
                        Issue::new(IssueCode::PresetChanged, IssueLoc::Job)
                            .arg("kind", format!("{:?}", r.kind))
                            .arg("id", &r.id)
                            .arg("name", lib.doc.name()),
                    );
                    changes.push(PresetChange {
                        name: lib.doc.name().to_owned(),
                        asset: r,
                        layer: lib.layer,
                        snapshot: a,
                        library: b,
                    });
                }
            }
            (Some(_), None) => {}
            (None, Some(_)) => issues.push(
                Issue::new(IssueCode::PresetNotEmbedded, IssueLoc::Job)
                    .arg("kind", format!("{:?}", r.kind))
                    .arg("id", &r.id),
            ),
            (None, None) => issues.push(missing(&r)),
        }
    }
    (changes, issues)
}

/// Replaces the snapshots of the given presets with their library versions and then embeds
/// what the new versions use.
pub fn adopt_library_versions(
    job: &mut Job,
    library: &Library,
    presets: &[AssetRef],
) -> Vec<Issue> {
    for r in presets {
        if let Some(asset) = library.get(r) {
            job.overrides.insert(asset.clone());
        }
    }
    embed_snapshots(job, library)
}
