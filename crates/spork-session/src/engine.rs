// SPDX-License-Identifier: GPL-3.0-or-later

//! The engine result of an open document (spec `session-rpc` 6).
//!
//! A change of the job only marks the result stale. It is computed again when no request waits
//! ([`crate::Session::settle`]) or before a slice needs it. Layouts whose fingerprint changed
//! are reported in `imposed_changed`; sheets are placed on request and the last ones kept.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use spork_engine::{ImposePlan, Input, MonoMeasure, Records};
use spork_geom::Rect;
use spork_library::{Library, embed_snapshots};
use spork_model::analysis::{CheckOptions, SourceAnalysis, SourceMeta};
use spork_model::layout::{SlotKey, WorkStyle};
use spork_model::{
    IdGen, ImposedSheet, Issue, IssueLoc, Job, Layout, LayoutId, PageId, PartId, RenderContext,
    Severity, SheetKey, SourceId,
};

use crate::analysis::AnalysisCache;
use crate::cache::layout_key;
use crate::settings::SeverityOverride;

/// Sheets kept after they were placed.
const KEPT_SHEETS: usize = 64;

/// A placed sheet with the findings of placing it.
pub(crate) type Placed = Arc<(ImposedSheet, Vec<Issue>)>;

/// One sheet in a sheet list (slice `imposed`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SheetSummary {
    /// Address.
    pub id: SheetKey,
    /// Position in output order over all layouts.
    pub position: u32,
    /// Part; none for gang sheets with several parts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<PartId>,
    /// Index in the part, from 0.
    pub index_in_part: u32,
    /// Identical sheets printed.
    pub copies: u64,
    /// Sheets to print with spoilage.
    pub run_length: u64,
    /// Printing method.
    pub work_style: WorkStyle,
    /// Paper.
    pub paper_rect: Rect,
    /// Plate, for presses with plates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plate_rect: Option<Rect>,
    /// The back has a form of its own.
    pub back: bool,
    /// Finished pieces per sheet.
    pub yield_per_sheet: u32,
    /// The layout is bound to variable data.
    pub variable: bool,
    /// Findings of the job that name this sheet or a slot on it, by severity: errors,
    /// warnings, information. Findings of placing the sheet count once it was placed.
    pub issues: [u32; 3],
}

/// Where a logical page sits on a sheet (request `locate_pages`).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct PagePlace {
    /// Layout.
    pub layout: LayoutId,
    /// Sheet index in the layout.
    pub sheet: u32,
    /// Slot with its side.
    pub slot: SlotKey,
}

/// The places of one logical page, in output order, front before back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PageLocations {
    /// The page.
    pub page: PageId,
    /// Where it is placed; empty when no layout places it.
    pub places: Vec<PagePlace>,
}

/// The engine result of one revision.
pub(crate) struct Computed {
    /// Revision it belongs to.
    pub revision: u64,
    /// The plan.
    pub plan: Arc<ImposePlan>,
    /// Findings of the presets, the source checks and the plan, without those of the sheets.
    pub issues: Vec<Issue>,
    /// Fingerprint of each layout.
    prints: BTreeMap<LayoutId, [u8; 32]>,
    /// Index of the first sheet of each layout, and its number of sheets.
    ranges: BTreeMap<LayoutId, (usize, usize)>,
    /// Placed sheets, newest last.
    placed: VecDeque<(usize, Placed)>,
    /// All findings, once every sheet was placed.
    all_issues: Option<Arc<Vec<Issue>>>,
    /// Places of every placed page, once every sheet was placed.
    places: Option<Arc<BTreeMap<PageId, Vec<PagePlace>>>>,
}

impl Computed {
    /// Index of sheet `index` of `layout` in output order.
    pub fn position(&self, layout: LayoutId, index: u32) -> Option<usize> {
        let (first, count) = *self.ranges.get(&layout)?;
        (usize::try_from(index).ok()? < count).then(|| first + index as usize)
    }

    /// Number of sheets of `layout`.
    pub fn sheet_count(&self, layout: LayoutId) -> u32 {
        self.ranges
            .get(&layout)
            .map_or(0, |(_, n)| u32::try_from(*n).unwrap_or(u32::MAX))
    }

    /// Sheet `i` in output order, placed on first use.
    pub fn sheet(&mut self, i: usize) -> Option<Placed> {
        if let Some(at) = self.placed.iter().position(|(j, _)| *j == i) {
            let entry = self.placed.remove(at)?;
            let sheet = entry.1.clone();
            self.placed.push_back(entry);
            return Some(sheet);
        }
        let sheet = Arc::new(self.plan.sheet(i)?);
        if self.placed.len() == KEPT_SHEETS {
            self.placed.pop_front();
        }
        self.placed.push_back((i, sheet.clone()));
        Some(sheet)
    }

    /// Every finding, with those of placing every sheet, sorted (spec `session-rpc` 5).
    pub fn all_issues(&mut self) -> Arc<Vec<Issue>> {
        if let Some(all) = &self.all_issues {
            return all.clone();
        }
        let mut all = self.issues.clone();
        for i in 0..self.plan.len() {
            if let Some((_, found)) = self.plan.sheet(i) {
                all.extend(found);
            }
        }
        let all = Arc::new(sorted(all));
        self.all_issues = Some(all.clone());
        all
    }

    /// The places of `pages`, in the order asked for. The first call places every sheet; the
    /// table then stays until the next revision.
    pub fn locate(&mut self, pages: &[PageId]) -> Vec<PageLocations> {
        let table = if let Some(table) = &self.places {
            table.clone()
        } else {
            let mut table: BTreeMap<PageId, Vec<PagePlace>> = BTreeMap::new();
            for i in 0..self.plan.len() {
                let Some((sheet, _)) = self.plan.sheet(i) else {
                    continue;
                };
                let surfaces = [Some(&sheet.front), sheet.back.as_ref()];
                for surface in surfaces.into_iter().flatten() {
                    for placement in &surface.placements {
                        if let Some(page) = placement.logical_page {
                            table.entry(page).or_default().push(PagePlace {
                                layout: sheet.id.layout,
                                sheet: sheet.id.index,
                                slot: placement.slot,
                            });
                        }
                    }
                }
            }
            let table = Arc::new(table);
            self.places = Some(table.clone());
            table
        };
        pages
            .iter()
            .map(|page| PageLocations {
                page: *page,
                places: table.get(page).cloned().unwrap_or_default(),
            })
            .collect()
    }

    /// The sheet list, `layout` only if given.
    pub fn summaries(&mut self, layout: Option<LayoutId>) -> Vec<SheetSummary> {
        let issues = self.all_issues();
        let mut counts: BTreeMap<SheetKey, [u32; 3]> = BTreeMap::new();
        for issue in issues.iter() {
            if let Some(key) = sheet_of(issue) {
                let slot = match issue.severity {
                    Severity::Error => 0,
                    Severity::Warning => 1,
                    Severity::Info => 2,
                };
                counts.entry(key).or_default()[slot] += 1;
            }
        }
        (0..self.plan.len())
            .filter_map(|i| {
                let head = self.plan.head(i)?;
                let o = head.outline;
                (layout.is_none_or(|l| l == o.id.layout)).then(|| SheetSummary {
                    id: o.id,
                    position: u32::try_from(i).unwrap_or(u32::MAX),
                    part: head.part,
                    index_in_part: head.index_in_part,
                    copies: head.copies,
                    run_length: head.run_length,
                    work_style: o.work_style,
                    paper_rect: o.paper_rect,
                    plate_rect: o.plate_rect,
                    back: o.back,
                    yield_per_sheet: o.yield_per_sheet,
                    variable: o.variable,
                    issues: counts.get(&o.id).copied().unwrap_or_default(),
                })
            })
            .collect()
    }
}

/// Whether a finding names the sheet `key` or a slot on it.
pub(crate) fn names_sheet(issue: &Issue, key: SheetKey) -> bool {
    sheet_of(issue) == Some(key)
}

/// The sheet a finding names, directly or by one of its slots.
fn sheet_of(issue: &Issue) -> Option<SheetKey> {
    match issue.location {
        IssueLoc::Sheet { layout, index } => Some(SheetKey { layout, index }),
        IssueLoc::Slot { layout, sheet, .. } => Some(SheetKey {
            layout,
            index: sheet,
        }),
        _ => None,
    }
}

/// Findings sorted: errors first, then by code, then by place, each once.
pub(crate) fn sorted(mut issues: Vec<Issue>) -> Vec<Issue> {
    let rank = |s: Severity| match s {
        Severity::Error => 0,
        Severity::Warning => 1,
        Severity::Info => 2,
    };
    let key = |i: &Issue| {
        (
            rank(i.severity),
            i.code.as_str().to_owned(),
            i.location.clone(),
            i.args.clone(),
        )
    };
    issues.sort_by_cached_key(key);
    issues.dedup();
    issues
}

/// The findings with the severities the user chose (`severity_overrides`, `panels-core.md` 8.2),
/// sorted again; the codes set to "off" are left out. Returns the findings and how many were
/// left out.
#[must_use]
pub(crate) fn with_overrides(
    issues: &[Issue],
    overrides: &BTreeMap<String, SeverityOverride>,
) -> (Vec<Issue>, usize) {
    if overrides.is_empty() {
        return (issues.to_vec(), 0);
    }
    let mut hidden = 0;
    let mut kept = Vec::with_capacity(issues.len());
    for issue in issues {
        let severity = match overrides.get(issue.code.as_str()) {
            None => issue.severity,
            Some(SeverityOverride::Error) => Severity::Error,
            Some(SeverityOverride::Warning) => Severity::Warning,
            Some(SeverityOverride::Info) => Severity::Info,
            Some(SeverityOverride::Off) => {
                hidden += 1;
                continue;
            }
        };
        kept.push(Issue {
            severity,
            ..issue.clone()
        });
    }
    (sorted(kept), hidden)
}

/// The engine state of a document.
pub(crate) struct EngineState {
    /// Time, user and host for mark texts; set when the document opens (spec 6.3).
    pub context: RenderContext,
    /// The result of the newest computed revision.
    pub computed: Option<Computed>,
    /// Something besides the job changed (library, analyses): compute again, but report
    /// only layouts whose fingerprint changed.
    pub outdated: bool,
    /// The records of the data source were read (again): their content is no part of the
    /// fingerprints, so every layout is reported as changed by the next computation.
    pub records_read: bool,
}

/// What the engine needs besides the job: the job with the library's presets embedded, the
/// analyses of its sources and their findings.
pub(crate) struct Prepared {
    pub embedded: Job,
    pub metas: BTreeMap<SourceId, SourceMeta>,
    pub analysed: BTreeMap<SourceId, Arc<SourceAnalysis>>,
    pub issues: Vec<Issue>,
}

pub(crate) fn prepare(job: &Job, library: &Library, analyses: &mut AnalysisCache) -> Prepared {
    let mut embedded = job.clone();
    let mut issues = embed_snapshots(&mut embedded, library);
    let mut metas = BTreeMap::new();
    let mut analysed = BTreeMap::new();
    for source in &job.sources {
        if let Some(analysis) = analyses.get(&source.sha256) {
            issues.extend(analysis.issues(source.id, &CheckOptions::default()));
            metas.insert(source.id, analysis.meta.clone());
            analysed.insert(source.id, analysis);
        }
    }
    Prepared {
        embedded,
        metas,
        analysed,
        issues,
    }
}

impl EngineState {
    pub fn new(context: RenderContext) -> Self {
        Self {
            context,
            computed: None,
            outdated: false,
            records_read: false,
        }
    }

    /// Whether the result belongs to `revision`.
    pub fn is_current(&self, revision: u64) -> bool {
        !self.outdated
            && self
                .computed
                .as_ref()
                .is_some_and(|c| c.revision == revision)
    }

    /// Sheet `index` of `layout` as the engine would place it for `job`, which is not the job
    /// of the document: nothing of the state changes. The imposition runs for the whole job.
    pub fn place(
        &self,
        job: &Job,
        library: &Library,
        analyses: &mut AnalysisCache,
        records: Option<Arc<dyn Records>>,
        layout: LayoutId,
        index: u32,
    ) -> Option<ImposedSheet> {
        let Prepared {
            embedded, metas, ..
        } = prepare(job, library, analyses);
        let plan = spork_engine::plan(&Input {
            job: &embedded,
            sources: &metas,
            library: &embedded.overrides,
            context: &self.context,
            measure: Arc::new(MonoMeasure),
            mark_files: &BTreeMap::new(),
            records,
        });
        let at = (0..plan.len())
            .filter(|i| {
                plan.head(*i)
                    .is_some_and(|head| head.outline.id.layout == layout)
            })
            .nth(usize::try_from(index).ok()?)?;
        plan.sheet(at).map(|(sheet, _)| sheet)
    }

    /// The layouts `layout` splits into when its pages are grouped by trimmed size
    /// (`spork_engine::sizes::split_by_size`), or `None` when it has a single size or is
    /// missing. The first keeps the identity of `layout`.
    pub fn split_by_size(
        &self,
        job: &Job,
        library: &Library,
        analyses: &mut AnalysisCache,
        records: Option<Arc<dyn Records>>,
        layout: LayoutId,
        ids: &mut (dyn IdGen + Send),
    ) -> Option<Vec<Layout>> {
        struct Ids<'a>(&'a mut (dyn IdGen + Send));
        impl IdGen for Ids<'_> {
            fn next_uuid(&mut self) -> uuid::Uuid {
                self.0.next_uuid()
            }
        }
        let Prepared {
            embedded, metas, ..
        } = prepare(job, library, analyses);
        spork_engine::sizes::split_by_size(
            &Input {
                job: &embedded,
                sources: &metas,
                library: &embedded.overrides,
                context: &self.context,
                measure: Arc::new(MonoMeasure),
                mark_files: &BTreeMap::new(),
                records,
            },
            layout,
            &mut Ids(ids),
        )
    }

    /// Computes the result of `job` at `revision` if it is not current. Returns the layouts
    /// whose fingerprint changed, `None` if nothing was computed.
    pub fn compute(
        &mut self,
        job: &Job,
        revision: u64,
        library: &Library,
        analyses: &mut AnalysisCache,
        records: Option<Arc<dyn Records>>,
    ) -> Option<Vec<LayoutId>> {
        if self.is_current(revision) {
            return None;
        }
        let Prepared {
            embedded,
            metas,
            analysed,
            mut issues,
        } = prepare(job, library, analyses);
        let plan = spork_engine::plan(&Input {
            job: &embedded,
            sources: &metas,
            library: &embedded.overrides,
            context: &self.context,
            measure: Arc::new(MonoMeasure),
            mark_files: &BTreeMap::new(),
            records,
        });
        issues.extend(plan.issues().iter().cloned());

        let spines = serde_json::to_vec(&plan.spines()).unwrap_or_default();
        let data = serde_json::to_vec(&job.data).unwrap_or_default();
        let sources: Vec<(SourceId, bool)> = job
            .sources
            .iter()
            .map(|s| (s.id, analysed.contains_key(&s.id)))
            .collect();
        let sources = serde_json::to_vec(&sources).unwrap_or_default();
        let mut prints = BTreeMap::new();
        for layout in &job.layouts {
            let mut h = blake3::Hasher::new_derive_key("spork-imposer layout fingerprint v1");
            let key = layout_key(&embedded, layout.id).map(|k| k.to_hex());
            for part in [key.unwrap_or_default().as_bytes(), &spines, &data, &sources] {
                h.update(&(part.len() as u64).to_le_bytes());
                h.update(part);
            }
            prints.insert(layout.id, *h.finalize().as_bytes());
        }

        let mut ranges: BTreeMap<LayoutId, (usize, usize)> = BTreeMap::new();
        for i in 0..plan.len() {
            if let Some(head) = plan.head(i) {
                ranges
                    .entry(head.outline.id.layout)
                    .and_modify(|(_, n)| *n += 1)
                    .or_insert((i, 1));
            }
        }

        let changed: Vec<LayoutId> = match &self.computed {
            Some(old) if !self.records_read => prints
                .iter()
                .filter(|(id, print)| old.prints.get(id) != Some(print))
                .map(|(id, _)| *id)
                .collect(),
            _ => prints.keys().copied().collect(),
        };
        self.outdated = false;
        self.records_read = false;
        self.computed = Some(Computed {
            revision,
            plan: Arc::new(plan),
            issues: sorted(issues),
            prints,
            ranges,
            placed: VecDeque::new(),
            all_issues: None,
            places: None,
        });
        Some(changed)
    }
}
