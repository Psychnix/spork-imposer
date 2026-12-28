// SPDX-License-Identifier: GPL-3.0-or-later

//! Templates with `auto_layout` (spec `hotfolder` 6.2): after instantiating, each part of the
//! job is planned with `spork_engine::suggest` and takes the first suggestion.

use std::collections::BTreeMap;
use std::sync::Arc;

use spork_engine::{Input, MonoMeasure};
use spork_library::Library;
use spork_model::analysis::SourceMeta;
use spork_model::common::IdGen;
use spork_model::layout::Generator;
use spork_model::suggest::SuggestRequest;
use spork_model::{AssetKind, Job, LayoutId, LibrarySnapshots, PartId, SeededIdGen, SourceId};

use crate::common::{Ctx, Failure};

/// Adds every preset of the library the planning chooses from to `snapshots`; entries that
/// are there already stay.
pub fn add_library_presets(snapshots: &mut LibrarySnapshots, library: &Library) {
    for kind in [
        AssetKind::Press,
        AssetKind::Paper,
        AssetKind::SheetFormat,
        AssetKind::FoldScheme,
        AssetKind::MarkDef,
        AssetKind::MarkSet,
    ] {
        for entry in library.list(kind) {
            if !snapshots.contains(&entry.doc.asset_ref()) {
                snapshots.insert(entry.doc.clone());
            }
        }
    }
}

/// Plans the layout of every part that has pages and a layout from the template, within the
/// press, fold scheme and work style of that layout, and puts the first suggestion into the
/// job. Marks and output settings stay.
///
/// # Errors
/// Exit code 1 (`cli-auto-layout-none`) when a part has no valid suggestion.
pub fn plan_layouts(
    ctx: &Ctx,
    library: &Library,
    job: &mut Job,
    sources: &BTreeMap<SourceId, SourceMeta>,
) -> Result<(), Failure> {
    let parts: Vec<PartId> = job
        .products
        .iter()
        .flat_map(|p| p.parts.iter())
        .filter(|p| !p.pages.is_empty())
        .map(|p| p.id)
        .collect();
    let mut presets = job.overrides.clone();
    add_library_presets(&mut presets, library);
    for part_id in parts {
        let Some(base) = job
            .layouts
            .iter()
            .find(|l| l.parts.is_empty() || l.parts.contains(&part_id))
        else {
            continue;
        };
        // A layout shared with other parts stays for them, so the new one needs its own id.
        let shared = job
            .products
            .iter()
            .flat_map(|p| p.parts.iter())
            .any(|p| p.id != part_id && (base.parts.is_empty() || base.parts.contains(&p.id)));
        let layout = if shared {
            let mut ids = SeededIdGen::new("spork-cli.auto-layout", part_id.0.as_bytes());
            LayoutId(ids.next_uuid())
        } else {
            base.id
        };
        let mut request = SuggestRequest::new(part_id, layout);
        request.top = 1;
        request.presses = base.sheet.press.iter().cloned().collect();
        if let Generator::Signature { scheme, .. } = &base.generator {
            request.folds = vec![scheme.clone()];
        }
        request.work_styles = vec![base.sheet.work_style];
        request.paper = job.part(part_id).and_then(|(_, p)| p.paper.clone());
        let suggestions = spork_engine::suggest::suggest(
            &Input {
                job,
                sources,
                library: &presets,
                context: &ctx.context,
                measure: Arc::new(MonoMeasure),
                mark_files: &BTreeMap::new(),
                records: None,
            },
            &request,
        );
        let Some(first) = suggestions.list.first() else {
            let part = job.part(part_id).map_or("", |(_, p)| p.name.as_str());
            return Err(Failure::unmet(ctx.i18n.message(
                ctx.lang,
                "cli-auto-layout-none",
                &[("part", part)],
            )));
        };
        spork_engine::suggest::apply(job, first);
    }
    Ok(())
}
