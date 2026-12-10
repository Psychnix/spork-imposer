// SPDX-License-Identifier: GPL-3.0-or-later

//! The pipeline (plan 5.1). [`plan`] works out the sheets, their forms and what each slot
//! shows, with statistics and findings; [`ImposePlan::sheet`] computes the placements of one
//! sheet on request (plan 4.8), so that long runs never hold every sheet in memory.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spork_geom::{Edge, Insets, Point, Quadrant, Rect, Side, Size, Transform};
use spork_model::analysis::SourceMeta;
use spork_model::compose::{ComposeRequest, StreamHeader};
use spork_model::imposed::{
    BleedFrame, BleedGen, Cut, CutPlan, FoldLine, GangOutcome, GangPlan, Label, LabelKind, Path,
    SigInfo, SpineInfo,
};
use spork_model::job::{BleedChoice, PartKind, Product, ProductKind, SizeSpec};
use spork_model::layout::{CreepMethod, DuplexMode, Generator, WorkStyle};
use spork_model::library::Press;
use spork_model::output::OutputMedia;
use spork_model::{
    ImposedJob, ImposedSheet, Issue, IssueCode, IssueLoc, Job, JobStats, LayoutId,
    LibrarySnapshots, PageId, PartId, Placement, ProductId, RenderContext, SheetKey, SourceId,
    Surface,
};

use crate::cutplan;
use crate::data::{Binding, Records, SheetData, Source};
use crate::folded::Montage;
use crate::form::{self, Form, Setup, Slot};
use crate::generator::{self, Fill, GenGang};
use crate::lines;
use crate::marks::{self, MarkData, Piece, SheetCtx, SideCtx, TextMeasure};
use crate::output::{SheetHead, SheetOutline};
use crate::page::{self, SlotGeom};
use crate::resolve::{self, Content, Resolved};
use crate::sizes;
use crate::spine::{self, Spine};

/// What the engine computes from.
#[derive(Clone)]
pub struct Input<'a> {
    /// The job.
    pub job: &'a Job,
    /// Analysis of each source, by id.
    pub sources: &'a BTreeMap<SourceId, SourceMeta>,
    /// Library assets the job may use: its own snapshots first, then the library.
    pub library: &'a LibrarySnapshots,
    /// Time, user and host for marks.
    pub context: &'a RenderContext,
    /// Measures mark texts; the same fonts as the composition (spec `engine-marken` 9).
    pub measure: Arc<dyn TextMeasure>,
    /// Analysis of the files of image and PDF marks, by the path the mark names (spec
    /// `engine-marken` 7.13).
    pub mark_files: &'a BTreeMap<String, SourceMeta>,
    /// The records of the job's data source, if it could be opened (Spec VDP 2).
    pub records: Option<Arc<dyn Records>>,
}

impl std::fmt::Debug for Input<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Input")
            .field("job", &self.job.id)
            .field("sources", &self.sources.len())
            .finish_non_exhaustive()
    }
}

/// A planned sheet: its form and what each slot shows.
#[derive(Clone, Debug, PartialEq)]
struct SheetPlan {
    key: SheetKey,
    part: Option<PartId>,
    index_in_part: u32,
    copies: u64,
    run_length: u64,
    yield_per_sheet: u32,
    work_style: WorkStyle,
    form: usize,
    /// Creep scales the content instead of shifting it.
    creep_scale: bool,
    /// Pages of folded products are montage pages: their slots get the fold lines of their
    /// panels (plan 5.21). Signature layouts place single panels instead.
    montage: bool,
    /// The layout's product is folded: its folds stay closed, so pages joined at any fold have
    /// no bleed there by design (plan 5.21), not only at the spine.
    closed_folds: bool,
    front: Vec<Fill>,
    back: Vec<Fill>,
}

/// What the cost model counts of one planned sheet (spec `engine-planung` 5).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SheetCount {
    /// Copies.
    pub copies: u64,
    /// Copies with spoilage.
    pub run_length: u64,
    /// Copies of the product per sheet.
    pub yield_per_sheet: u32,
    /// The back has a form of its own.
    pub has_back: bool,
    /// One form prints both sides (work and turn, work and tumble).
    pub doubled: bool,
    /// Cuts of the form.
    pub cuts: u32,
    /// Signature sheets of the work side, one per piece: the index of their signature in the
    /// part and the sheet with its margins. The sheets of a section count one by one.
    pub signatures: Vec<(u32, Rect)>,
}

/// The planned job: sheet structure, statistics and findings.
#[derive(Clone, Debug, PartialEq)]
pub struct ImposePlan {
    pages: Vec<Resolved>,
    forms: Vec<Form>,
    sheets: Vec<SheetPlan>,
    issues: Vec<Issue>,
    stats: JobStats,
    signatures: Vec<SigInfo>,
    marks: MarkData,
    /// Panels of the montage pages of folded products and cover spreads, by part.
    montages: BTreeMap<PartId, Montage>,
    /// Spines of bound products.
    spines: BTreeMap<ProductId, Spine>,
    /// Guillotine cuts and turns of each form; `None` when it cannot be cut.
    cuts: Vec<Option<(Vec<Cut>, u32)>>,
    /// Outcome of each gang layout.
    gang_plans: Vec<GangPlan>,
    /// The records of the variable-data layouts.
    records: Option<Source>,
    /// How each variable-data layout uses them.
    bindings: BTreeMap<LayoutId, Binding>,
}

/// Plans `input.job` (plan 5.1): validation, pages, and per layout the sheets with their forms
/// and content.
///
/// Covers depend on the spine width, which counts the blank pages the signature plans of the
/// body add: when those change the width, the job is planned a second time with it (spec
/// `engine-geometrie` 7g).
#[must_use]
pub fn plan(input: &Input<'_>) -> ImposePlan {
    let job = input.job;
    let estimate = spine::spines(job, input.library, &BTreeMap::new());
    let plan = plan_pass(input, &estimate);
    let spines = spine::spines(job, input.library, &spine::pages_by_part(&plan.signatures));
    if spines != estimate && spine::has_cover(job) {
        return plan_with_spines(input, spines);
    }
    finish(job, plan, spines)
}

/// Plans `input.job` with the spines of another plan: a suggestion plans its candidate alone,
/// with the spines of the whole job (spec `engine-planung` 4).
pub(crate) fn plan_with_spines(
    input: &Input<'_>,
    spines: BTreeMap<ProductId, Spine>,
) -> ImposePlan {
    let plan = plan_pass(input, &spines);
    finish(input.job, plan, spines)
}

/// Adds the spines and their issues to a planned pass.
fn finish(job: &Job, mut plan: ImposePlan, spines: BTreeMap<ProductId, Spine>) -> ImposePlan {
    for product in &job.products {
        if let Some(s) = spines.get(&product.id) {
            plan.issues.extend(spine::changed_issue(product, s));
        }
    }
    plan.spines = spines;
    plan
}

impl ImposePlan {
    /// The spines the plan used.
    pub(crate) fn spine_inputs(&self) -> &BTreeMap<ProductId, Spine> {
        &self.spines
    }
}

/// One pass of [`plan`] with the given spines.
fn plan_pass(input: &Input<'_>, spines: &BTreeMap<ProductId, Spine>) -> ImposePlan {
    let job = input.job;
    let mut issues = spork_model::validate(job);
    let (pages, index) = resolve::resolve_pages(job, input.sources, &mut issues);
    issues.extend(resolve::detect_spreads(job, &pages, &index));
    let mut marks = MarkData::new(
        job,
        input.library,
        input.context,
        Arc::clone(&input.measure),
        &mut issues,
    );
    marks.add_files(input.sources, input.mark_files);
    let mut taken: BTreeSet<PageId> = BTreeSet::new();
    let mut in_part: BTreeMap<Option<PartId>, u32> = BTreeMap::new();
    let mut sigs_in_part: BTreeMap<PartId, u32> = BTreeMap::new();
    let mut pairs_in_part: BTreeMap<Option<PartId>, u32> = BTreeMap::new();
    let mut forms: Vec<Form> = Vec::new();
    let mut cuts: Vec<Option<(Vec<Cut>, u32)>> = Vec::new();
    let mut gang_plans: Vec<GangPlan> = Vec::new();
    let mut sheets: Vec<SheetPlan> = Vec::new();
    let mut signatures: Vec<SigInfo> = Vec::new();
    let mut blanks = 0u32;
    let mut montages: BTreeMap<PartId, Option<Montage>> = BTreeMap::new();
    let mut bindings: BTreeMap<LayoutId, Binding> = BTreeMap::new();

    for layout in &job.layouts {
        let assigned = resolve::candidates(job, layout, &pages, &index, &taken);
        issues.extend(sizes::mixed_sizes_issue(layout, &pages, &assigned));
        // A variable-data layout without records stays empty, its pages free (Spec VDP 3).
        let binding = if layout.variable_data {
            let Some(b) = bind(input, layout, &assigned, &mut issues) else {
                continue;
            };
            bindings.insert(layout.id, b);
            Some(b)
        } else {
            None
        };
        let press = layout
            .sheet
            .press
            .as_ref()
            .and_then(|id| input.library.presses.get(id));
        let setup = Setup::new(&layout.sheet, press, layout.alignment);
        let product = product_of(job, layout, &pages, &assigned);
        let ctx = generator::Context {
            layout,
            pages: &pages,
            index: &index,
            assigned: &assigned,
            library: input.library,
            product,
            products: &job.products,
            paper: setup.fixed_paper(),
            area: setup.area(),
            work_style: setup.work_style,
            outer_pairs: pairs_in_part
                .get(&generator::common_part(&pages, &assigned))
                .copied()
                .unwrap_or(0),
            cover_spine: spine::cover_spine(job, spines, generator::common_part(&pages, &assigned)),
            pieces: binding.map(|b| b.count),
        };
        let mut generated = generator::run(&ctx, &mut issues);
        // A generator that finds no room for a single slot gives no sheets; the pages stay
        // free for later layouts.
        if !assigned.is_empty() && generated.blocks.iter().all(|b| b.slots.is_empty()) {
            if !generated.blocks.is_empty() {
                issues.push(Issue::new(
                    IssueCode::SheetTooSmall,
                    IssueLoc::Layout { id: layout.id },
                ));
            }
            continue;
        }
        let limit = resolve::sheet_limit(layout);
        if let Some(n) = limit {
            generated
                .sheets
                .truncate(usize::try_from(n).unwrap_or(usize::MAX));
            generated.signatures.retain(|s| s.sheet < n);
            // A limit through a section keeps the spine pairs of its printed sheets only.
            for s in &mut generated.signatures {
                s.pairs.retain(|&(sheet, _)| sheet < n);
            }
        }
        // A single-sided work style has no place for backing content: report it instead of
        // dropping those pages.
        if !setup.doubled()
            && !setup.has_back()
            && generated
                .sheets
                .iter()
                .any(|s| s.back.iter().any(|f| f.page.is_some() || f.sig.is_some()))
        {
            issues.push(
                Issue::new(IssueCode::InvalidValue, IssueLoc::Layout { id: layout.id })
                    .arg("field", "work_style")
                    .arg("value", marks::vars::work_style(setup.work_style)),
            );
            continue;
        }
        // Pages this layout took: the assigned pages it placed on the kept sheets.
        let placed: BTreeSet<usize> = generated
            .sheets
            .iter()
            .flat_map(|s| s.front.iter().chain(&s.back))
            .filter_map(|f| f.page)
            .collect();
        taken.extend(
            assigned
                .iter()
                .filter(|p| placed.contains(p))
                .map(|&p| pages[p].id),
        );
        // Montage pages of folded products: one montage per part, each page checked against
        // the panels once.
        let montage = !matches!(layout.generator, Generator::Signature { .. });
        let closed_folds = product.is_some_and(|p| matches!(p.kind, ProductKind::Folded { .. }));
        if montage {
            for &p in &placed {
                let Some(part) = pages[p].part else {
                    continue;
                };
                let m = montages.entry(part).or_insert_with(|| {
                    let (product, prod_part) = job.part(part)?;
                    let list: Vec<usize> = prod_part
                        .pages
                        .iter()
                        .filter_map(|id| index.get(id).copied())
                        .collect();
                    let at = IssueLoc::Layout { id: layout.id };
                    Montage::of(product, &pages, &list, input.library, &at, &mut issues).or_else(
                        || {
                            let width = spines.get(&product.id)?.width?;
                            let closed = body_size(product, &pages, &index)?;
                            Montage::cover(product, prod_part, closed, width)
                        },
                    )
                });
                if let (Some(m), Some(trim)) = (m, pages[p].trim_size()) {
                    issues.extend(m.check(&pages[p], trim));
                }
            }
        }
        if generated.blanks > 0 {
            blanks += generated.blanks;
            issues.push(
                Issue::new(IssueCode::BlanksAdded, IssueLoc::Layout { id: layout.id })
                    .arg("n", generated.blanks),
            );
        }

        let base = forms.len();
        let first_sheet: Vec<u32> = (0..generated.blocks.len())
            .map(|b| {
                generated
                    .sheets
                    .iter()
                    .position(|s| s.block == b)
                    .map_or(0, |i| u32::try_from(i).unwrap_or(u32::MAX))
            })
            .collect();
        for (b, block) in generated.blocks.iter().enumerate() {
            let (form, fits) = form::build(block, &setup, &layout.overrides);
            if !fits {
                issues.push(
                    Issue::new(IssueCode::SheetTooSmall, IssueLoc::Layout { id: layout.id })
                        .arg("w", format!("{:.2}", block.size.w))
                        .arg("h", format!("{:.2}", block.size.h)),
                );
            }
            check_form(&form, layout.id, first_sheet[b], &mut issues);
            let plan = cutplan::plan(form.paper, &cut_pieces(&form)).ok();
            if plan.is_none() {
                issues.push(Issue::new(
                    IssueCode::NotGuillotineCuttable,
                    IssueLoc::Layout { id: layout.id },
                ));
            }
            cuts.push(plan);
            forms.push(form);
        }

        let part = generator::common_part(&pages, &assigned);
        // Only the signatures on the kept sheets wrap the sections of later layouts.
        *pairs_in_part.entry(part).or_default() += generated
            .signatures
            .iter()
            .flat_map(|s| &s.pairs)
            .map(|&(_, pairs)| pairs)
            .sum::<u32>();
        marks.add_layout(layout, part, input.library, &mut issues);
        if let (Some(_), Some(records)) = (binding, &input.records) {
            marks.check_fields(layout.id, records.fields(), &mut issues);
        }
        marks.count_signatures(
            layout.id,
            part,
            u32::try_from(generated.signatures.len()).unwrap_or(u32::MAX),
        );
        // Signatures count through the part (plan 5.16): local indices become part indices.
        let sig_base = part.map_or(0, |p| sigs_in_part.get(&p).copied().unwrap_or(0));
        let mut next_seq = 0u64;
        let creep_scale = matches!(layout.creep.method, CreepMethod::Scale);
        for (s, g) in generated.sheets.into_iter().enumerate() {
            let form_index = base + g.block;
            let form = &forms[form_index];
            let n = form.front.len();
            let (mut front, mut back) = if form.doubled {
                let half = n / 2;
                let mut front = padded(g.front, half);
                front.extend(padded(g.back, half));
                (front, Vec::new())
            } else if form.back.is_some() {
                (padded(g.front, n), padded(g.back, n))
            } else {
                (padded(g.front, n), Vec::new())
            };
            for f in front.iter_mut().chain(back.iter_mut()) {
                if let Some(sig) = &mut f.sig {
                    sig.index += sig_base;
                }
            }
            number(&mut front, &mut back, form.doubled, &mut next_seq);
            marks.count_sheet(layout.id, part);
            let back_slots = form.back.as_deref().unwrap_or(&[]);
            let doubling = if form.doubled { 2 } else { 1 };
            let (yield_per_sheet, copies) = match g.copies {
                // Each sheet of variable data is printed once; its yield is its pieces with a
                // record (Spec VDP 3). Its form is never doubled (see `bind`).
                _ if binding.is_some() => {
                    let pieces: u32 = form
                        .front
                        .iter()
                        .zip(&front)
                        .filter(|(slot, fill)| !slot.hidden && fill.page.is_some())
                        .filter_map(|(_, fill)| fill.seq)
                        .map(|seq| binding.map_or(0, |b| b.filled(seq)))
                        .sum();
                    (pieces, 1)
                }
                // A gang run plans its runs; every visible piece of the work half counts.
                Some(run) => {
                    let work = if form.doubled { n / 2 } else { n };
                    let shown = form
                        .front
                        .iter()
                        .zip(&front)
                        .take(work)
                        .filter(|(slot, fill)| !slot.hidden && fill.page.is_some())
                        .count();
                    (u32::try_from(shown).unwrap_or(u32::MAX) * doubling, run)
                }
                None => {
                    let yield_per_sheet = visible_yield(
                        g.yield_per_sheet,
                        [(&form.front[..], &front[..]), (back_slots, &back[..])],
                    ) * doubling;
                    let quantity = sheet_quantity(job, &pages, &front, &back, product);
                    (
                        yield_per_sheet,
                        quantity.div_ceil(u64::from(yield_per_sheet.max(1))).max(1),
                    )
                }
            };
            let counter = in_part.entry(part).or_default();
            let index_in_part = *counter;
            *counter += 1;
            sheets.push(SheetPlan {
                key: SheetKey {
                    layout: layout.id,
                    index: u32::try_from(s).unwrap_or(u32::MAX),
                },
                part,
                index_in_part,
                copies,
                run_length: if binding.is_some() {
                    copies
                } else {
                    copies + waste(press, copies)
                },
                yield_per_sheet,
                work_style: setup.work_style,
                form: form_index,
                creep_scale,
                montage,
                closed_folds,
                front,
                back,
            });
        }
        let first = sheets.len()
            - sheets
                .iter()
                .rev()
                .take_while(|s| s.key.layout == layout.id)
                .count();
        if let Some(gang) = &generated.gang {
            cover_hidden(
                input.job,
                layout,
                gang,
                &forms,
                &mut sheets[first..],
                press,
                &mut issues,
            );
            gang_plans.push(gang_plan(layout.id, gang, &forms, &sheets[first..]));
        }
        if let Some(part) = part {
            for sig in generated.signatures {
                // Signatures count through the part across layouts (plan 5.16).
                let counter = sigs_in_part.entry(part).or_default();
                let index = *counter;
                *counter += 1;
                signatures.push(SigInfo {
                    part,
                    index,
                    sheet: sheets
                        .get(first + usize::try_from(sig.sheet).unwrap_or(usize::MAX))
                        .map_or(
                            SheetKey {
                                layout: layout.id,
                                index: sig.sheet,
                            },
                            |s| s.key,
                        ),
                    fold_scheme: sig.scheme,
                    pages: sig.pages.iter().map(|p| p.map(|i| pages[i].id)).collect(),
                    creep_range: sig.creep_range,
                });
            }
        }
    }

    let stats = stats(&forms, &cuts, &sheets, &pages, job, blanks, &signatures);
    ImposePlan {
        pages,
        forms,
        sheets,
        issues,
        stats,
        signatures,
        marks,
        montages: montages
            .into_iter()
            .filter_map(|(part, m)| Some((part, m?)))
            .collect(),
        spines: BTreeMap::new(),
        cuts,
        gang_plans,
        records: input
            .records
            .as_ref()
            .zip(job.data.as_ref())
            .map(|(records, data)| Source {
                records: Arc::clone(records),
                path: data.path_abs.clone(),
            }),
        bindings,
    }
}

/// How a variable-data layout uses the records (Spec VDP 3), with a finding where it cannot;
/// `None` also when it has no unit or no record.
fn bind(
    input: &Input<'_>,
    layout: &spork_model::Layout,
    assigned: &[usize],
    issues: &mut Vec<Issue>,
) -> Option<Binding> {
    let at = IssueLoc::Layout { id: layout.id };
    let (items, duplex) = match &layout.generator {
        Generator::CutStack {
            items_per_slot,
            duplex,
            ..
        } => (*items_per_slot, *duplex),
        Generator::NUpSequential { duplex_mode, .. } => (1, *duplex_mode != DuplexMode::Off),
        _ => {
            issues.push(
                Issue::new(IssueCode::InvalidValue, at)
                    .arg("field", "variable_data")
                    .arg("reason", "generator"),
            );
            return None;
        }
    };
    // Work and turn or tumble prints each position twice from one form: both copies would
    // carry the same record.
    if matches!(
        layout.sheet.work_style,
        WorkStyle::WorkAndTurn | WorkStyle::WorkAndTumble
    ) {
        issues.push(
            Issue::new(IssueCode::InvalidValue, at)
                .arg("field", "variable_data")
                .arg("reason", "work_style"),
        );
        return None;
    }
    // A hidden slot would leave out the records of its position on every sheet.
    if layout.overrides.iter().any(|o| o.hidden) {
        issues.push(
            Issue::new(IssueCode::InvalidValue, at)
                .arg("field", "variable_data")
                .arg("reason", "hidden_slots"),
        );
        return None;
    }
    let units = assigned.len().div_ceil(if duplex { 2 } else { 1 });
    if units > 1 {
        issues.push(
            Issue::new(IssueCode::InvalidValue, at)
                .arg("field", "variable_data")
                .arg("reason", "units")
                .arg("n", units),
        );
        return None;
    }
    let Some(data) = &input.job.data else {
        issues.push(Issue::new(IssueCode::InvalidValue, at).arg("field", "data"));
        return None;
    };
    let Some(records) = &input.records else {
        issues.push(Issue::new(IssueCode::SourceMissing, at).arg("path", data.path_abs.as_str()));
        return None;
    };
    let range = data.selection(records.len());
    let count = range.end - range.start;
    (units == 1 && count > 0).then_some(Binding {
        first: range.start,
        count,
        items: items.max(1),
    })
}

/// Pieces of a gang item per printed sheet: the visible slots with its first page `page` on
/// the work half, twice for a doubled form.
fn gang_pieces(form: &Form, sheet: &SheetPlan, page: usize) -> u64 {
    let (work, doubling) = if form.doubled {
        (form.front.len() / 2, 2)
    } else {
        (form.front.len(), 1)
    };
    let n = form
        .front
        .iter()
        .zip(&sheet.front)
        .take(work)
        .filter(|(slot, fill)| !slot.hidden && fill.page == Some(page))
        .count();
    u64::try_from(n).unwrap_or(u64::MAX) * doubling
}

/// Raises the runs of a gang layout until every item reaches its quantity again: the plan
/// counts on every slot of a form, and a hidden slot takes its pieces away (spec
/// `engine-geometrie` 7h). For each short item in turn, the form with the most of its pieces
/// a sheet (the first on a tie) prints the missing sheets. An item whose pieces are all hidden
/// is reported as missing from the gang run.
fn cover_hidden(
    job: &Job,
    layout: &spork_model::Layout,
    gang: &GenGang,
    forms: &[Form],
    sheets: &mut [SheetPlan],
    press: Option<&Press>,
    issues: &mut Vec<Issue>,
) {
    for &(item, quantity, page) in &gang.items {
        let Some(page) = page else {
            continue;
        };
        let per_sheet: Vec<u64> = sheets
            .iter()
            .map(|s| gang_pieces(&forms[s.form], s, page))
            .collect();
        let produced: u64 = sheets
            .iter()
            .zip(&per_sheet)
            .map(|(s, &n)| n * s.copies)
            .sum();
        if produced >= quantity {
            continue;
        }
        let best = per_sheet
            .iter()
            .enumerate()
            .filter(|&(_, &n)| n > 0)
            .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(&a.0)));
        let Some((i, &n)) = best else {
            let product = match &layout.generator {
                Generator::Gang { items, .. } => items
                    .iter()
                    .find(|g| g.id == item)
                    .and_then(|g| job.products.iter().find(|p| p.id == g.product))
                    .map_or_else(String::new, |p| p.name.clone()),
                _ => String::new(),
            };
            issues.push(
                Issue::new(
                    IssueCode::GangItemLeftOut,
                    IssueLoc::Layout { id: layout.id },
                )
                .arg("product", product)
                .arg("cause", "hidden"),
            );
            continue;
        };
        let sheet = &mut sheets[i];
        sheet.copies += (quantity - produced).div_ceil(n);
        sheet.run_length = sheet.copies + waste(press, sheet.copies);
    }
}

/// What a gang layout produced: for each item the visible pieces with its first page on the
/// work half, times the run, twice for a doubled form (spec `engine-geometrie` 7h).
fn gang_plan(layout: LayoutId, gang: &GenGang, forms: &[Form], sheets: &[SheetPlan]) -> GangPlan {
    let items = gang
        .items
        .iter()
        .map(|&(item, quantity, page)| GangOutcome {
            item,
            quantity,
            produced: page.map_or(0, |page| {
                sheets
                    .iter()
                    .map(|s| gang_pieces(&forms[s.form], s, page) * s.copies)
                    .sum()
            }),
        })
        .collect();
    GangPlan {
        layout,
        items,
        lp_sheets: gang.lp_sheets,
    }
}

/// What the guillotine cuts apart on `form`: the pieces the generator gives, else the
/// visible slots of the front. A freely turned slot is cut out as its bounding box; the rest
/// of it is cut by hand.
fn cut_pieces(form: &Form) -> Vec<Rect> {
    if form.pieces.is_empty() {
        form.front
            .iter()
            .filter(|s| !s.hidden)
            .map(Slot::footprint)
            .collect()
    } else {
        form.pieces.clone()
    }
}

/// The trimmed size of the body of `product`: its fixed size, or the most common size of the
/// pages of its body parts.
fn body_size(
    product: &Product,
    pages: &[Resolved],
    index: &BTreeMap<PageId, usize>,
) -> Option<Size> {
    if let SizeSpec::Fixed { size } = product.finished_size {
        return Some(size.to_pt());
    }
    let list: Vec<usize> = product
        .parts
        .iter()
        .filter(|p| !matches!(p.kind, PartKind::Cover | PartKind::Jacket))
        .flat_map(|p| p.pages.iter())
        .filter_map(|id| index.get(id).copied())
        .collect();
    common_size(pages, &list)
}

impl ImposePlan {
    /// Number of sheets.
    #[must_use]
    pub fn len(&self) -> usize {
        self.sheets.len()
    }

    /// Whether the job gives no sheets.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.sheets.is_empty()
    }

    /// Findings of validation and planning; [`Self::sheet`] adds those of each sheet.
    #[must_use]
    pub fn issues(&self) -> &[Issue] {
        &self.issues
    }

    /// Statistics.
    #[must_use]
    pub fn stats(&self) -> JobStats {
        self.stats
    }

    /// Per sheet what the cost model counts.
    pub(crate) fn sheet_counts(&self) -> Vec<SheetCount> {
        self.sheets
            .iter()
            .map(|plan| {
                let form = &self.forms[plan.form];
                let work = if form.doubled {
                    form.front.len() / 2
                } else {
                    form.front.len()
                };
                // Each signature sheet with its margins, as the folding machine takes it: one
                // per piece, so the sheets of a section side by side stay apart. A slot an
                // override moved off every piece counts with its trim, together with the other
                // such slots of its signature.
                let mut signatures: BTreeMap<(u32, Option<usize>), Rect> = BTreeMap::new();
                for (slot, fill) in form.front.iter().zip(&plan.front).take(work) {
                    if let Some(sig) = fill.sig {
                        let center = slot.trim.center();
                        let (key, piece) =
                            match form.pieces.iter().position(|p| p.contains_point(center)) {
                                Some(i) => ((sig.index, Some(i)), form.pieces[i].union(slot.trim)),
                                None => ((sig.index, None), slot.trim),
                            };
                        signatures
                            .entry(key)
                            .and_modify(|r| *r = r.union(piece))
                            .or_insert(piece);
                    }
                }
                SheetCount {
                    copies: plan.copies,
                    run_length: plan.run_length,
                    yield_per_sheet: plan.yield_per_sheet,
                    has_back: form.back.is_some(),
                    doubled: form.doubled,
                    cuts: form_cuts(form, &self.cuts[plan.form]),
                    signatures: signatures
                        .into_iter()
                        .map(|((index, _), piece)| (index, piece))
                        .collect(),
                }
            })
            .collect()
    }

    /// Outcome of each gang layout.
    #[must_use]
    pub fn gang_plans(&self) -> &[GangPlan] {
        &self.gang_plans
    }

    /// Signatures in binding order.
    #[must_use]
    pub fn signature_plan(&self) -> &[SigInfo] {
        &self.signatures
    }

    /// Spines of the bound products that have one.
    #[must_use]
    pub fn spines(&self) -> Vec<SpineInfo> {
        spine::info(&self.spines)
    }

    /// The guillotine cut plan of each form that has sheets and can be cut, with its sheets.
    #[must_use]
    pub fn cut_plans(&self) -> Vec<CutPlan> {
        self.cuts
            .iter()
            .enumerate()
            .filter_map(|(f, plan)| {
                let (cuts, turns) = plan.as_ref()?;
                let sheets: Vec<SheetKey> = self
                    .sheets
                    .iter()
                    .filter(|s| s.form == f)
                    .map(|s| s.key)
                    .collect();
                (!sheets.is_empty()).then(|| CutPlan {
                    sheets,
                    cuts: cuts.clone(),
                    turns: *turns,
                })
            })
            .collect()
    }

    /// The outlines of all sheets, without placing them (spec `vdp` 7).
    #[must_use]
    pub fn outlines(&self) -> Vec<SheetOutline> {
        self.sheets
            .iter()
            .map(|plan| {
                let form = &self.forms[plan.form];
                SheetOutline {
                    id: plan.key,
                    work_style: plan.work_style,
                    paper_rect: form.paper,
                    plate_rect: form.plate,
                    back: form.back.is_some(),
                    yield_per_sheet: plan.yield_per_sheet,
                    variable: self.bindings.contains_key(&plan.key.layout),
                }
            })
            .collect()
    }

    /// What a sheet list shows of sheet `i`, without placing it: its outline, part, index in
    /// the part, copies and sheets to print with spoilage.
    #[must_use]
    pub fn head(&self, i: usize) -> Option<SheetHead> {
        let plan = self.sheets.get(i)?;
        let form = &self.forms[plan.form];
        Some(SheetHead {
            outline: SheetOutline {
                id: plan.key,
                work_style: plan.work_style,
                paper_rect: form.paper,
                plate_rect: form.plate,
                back: form.back.is_some(),
                yield_per_sheet: plan.yield_per_sheet,
                variable: self.bindings.contains_key(&plan.key.layout),
            },
            part: plan.part,
            index_in_part: plan.index_in_part,
            copies: plan.copies,
            run_length: plan.run_length,
        })
    }

    /// What an output file of the sheets `sheets` needs before its first sheet, with the
    /// output media `media` (spec `vdp` 8): the source pages placed, the files of marks that
    /// may be placed, whether marks may occur and whether cut lines do, and the longest media
    /// edge. Indices past the last sheet are left out.
    #[must_use]
    pub fn stream_header(
        &self,
        sheets: impl IntoIterator<Item = usize>,
        media: OutputMedia,
    ) -> StreamHeader {
        let mut header = StreamHeader::default();
        // Each layout with sheets and its first sheet, in sheet order.
        let mut layouts: Vec<(LayoutId, u32)> = Vec::new();
        let mut forms: BTreeSet<usize> = BTreeSet::new();
        let mut tiles = false;
        for plan in sheets.into_iter().filter_map(|i| self.sheets.get(i)) {
            let form = &self.forms[plan.form];
            let sides = std::iter::once((&form.front, &plan.front))
                .chain(form.back.as_ref().map(|back| (back, &plan.back)));
            for (slots, fills) in sides {
                for (_, fill) in slots.iter().zip(fills).filter(|(slot, _)| !slot.hidden) {
                    if let Some(page) = fill.page.and_then(|p| self.pages[p].source()) {
                        header
                            .pages
                            .entry(page.source)
                            .or_default()
                            .insert(page.page_index);
                    }
                }
            }
            if !layouts.iter().any(|&(l, _)| l == plan.key.layout) {
                layouts.push((plan.key.layout, plan.key.index));
            }
            if forms.insert(plan.form) {
                let shown = |slots: &[Slot]| {
                    !lines::cut_lines(
                        slots
                            .iter()
                            .filter(|s| !s.hidden && s.free.is_none())
                            .map(|s| s.trim),
                    )
                    .is_empty()
                };
                header.cut_lines |= shown(&form.front) || form.back.as_deref().is_some_and(shown);
                tiles |= form.front.iter().any(|s| !s.hidden && s.tile.is_some());
            }
            let edge = match (media, form.plate) {
                (OutputMedia::Plate, Some(plate)) => plate,
                _ => form.paper,
            };
            header.max_media_edge = header.max_media_edge.max(edge.width().max(edge.height()));
        }
        let (marks, files) = self.marks.header(&layouts);
        header.marks = marks || tiles;
        header.mark_files = files;
        header
    }

    /// Gives every file of `request` its header from the sheets of its pages and the output
    /// media of its settings, for the streamed output (spec `vdp` 8).
    pub fn set_headers(&self, request: &mut ComposeRequest) {
        let media = request.settings.media;
        for file in &mut request.files {
            let sheets: BTreeSet<usize> = file
                .pages
                .iter()
                .filter_map(|p| usize::try_from(p.sheet).ok())
                .collect();
            file.header = Some(self.stream_header(sheets, media));
        }
    }

    /// Sheet `i` with its placements, and the findings of placing it.
    #[must_use]
    pub fn sheet(&self, i: usize) -> Option<(ImposedSheet, Vec<Issue>)> {
        let plan = self.sheets.get(i)?;
        let form = &self.forms[plan.form];
        let mut issues = Vec::new();
        let (mut front, front_pieces) = self.surface(
            plan,
            &form.front,
            &plan.front,
            &form.front_folds,
            &mut issues,
        );
        let back = form
            .back
            .as_ref()
            .map(|slots| self.surface(plan, slots, &plan.back, &form.back_folds, &mut issues));
        let ctx = SheetCtx {
            key: plan.key,
            part: plan.part,
            index_in_part: plan.index_in_part,
            work_style: plan.work_style,
            paper: form.paper,
            plate: form.plate,
            printable: form.printable,
            doubled: form.doubled,
            tile: form.front.iter().find_map(|s| s.tile),
        };
        let mut sides = vec![SideCtx {
            side: Side::Front,
            pieces: &front_pieces,
            folds: &front.fold_lines,
            cuts: &front.cut_lines,
        }];
        if let Some((surface, pieces)) = &back {
            sides.push(SideCtx {
                side: Side::Back,
                pieces,
                folds: &surface.fold_lines,
                cuts: &surface.cut_lines,
            });
        }
        let records = self.sheet_records(plan, &mut issues);
        let mut placed =
            marks::place(&self.marks, &ctx, &sides, records.as_ref(), &mut issues).into_iter();
        front.marks = placed.next().unwrap_or_default();
        for slot in form.front.iter().filter(|s| !s.hidden) {
            if let Some(tile) = &slot.tile {
                front
                    .marks
                    .extend(generator::tile_marks(plan.key.layout, slot, tile));
            }
        }
        let back = back.map(|(mut surface, _)| {
            surface.marks = placed.next().unwrap_or_default();
            surface
        });
        let sheet = ImposedSheet {
            id: plan.key,
            part: plan.part,
            index_in_part: plan.index_in_part,
            copies: plan.copies,
            work_style: plan.work_style,
            paper_rect: form.paper,
            plate_rect: form.plate,
            printable_rect: form.printable,
            form_rect: Some(form.rect),
            front,
            back,
            yield_per_sheet: plan.yield_per_sheet,
            run_length: plan.run_length,
        };
        Some((sheet, issues))
    }

    /// Every sheet with all findings, each finding once.
    #[must_use]
    pub fn impose(&self) -> ImposedJob {
        let mut issues = self.issues.clone();
        let mut sheets = Vec::with_capacity(self.sheets.len());
        for i in 0..self.sheets.len() {
            if let Some((sheet, found)) = self.sheet(i) {
                sheets.push(sheet);
                issues.extend(found);
            }
        }
        ImposedJob {
            sheets,
            issues: dedup(issues),
            stats: self.stats,
            signature_plan: self.signatures.clone(),
            spines: self.spines(),
            cut_plans: self.cut_plans(),
            gang_plans: self.gang_plans.clone(),
        }
    }

    /// The records of the pieces of a variable-data sheet (Spec VDP 4); a record that cannot be
    /// read is reported and its piece left without.
    fn sheet_records(&self, plan: &SheetPlan, issues: &mut Vec<Issue>) -> Option<SheetData<'_>> {
        let binding = *self.bindings.get(&plan.key.layout)?;
        let source = self.records.as_ref()?;
        let runs: BTreeSet<u64> = plan
            .front
            .iter()
            .chain(&plan.back)
            .filter(|f| f.page.is_some())
            .filter_map(|f| f.seq)
            .collect();
        let mut rows = BTreeMap::new();
        for c in runs.into_iter().flat_map(|seq| binding.pieces(seq)) {
            let Some(index) = binding.record_of(c) else {
                continue;
            };
            match source.records.record(index) {
                Ok(row) => {
                    rows.insert(c, row);
                }
                Err(reason) => issues.push(
                    Issue::new(
                        IssueCode::SourceMissing,
                        IssueLoc::Layout {
                            id: plan.key.layout,
                        },
                    )
                    .arg("path", source.path.as_str())
                    .arg("reason", reason),
                ),
            }
        }
        Some(SheetData {
            fields: source.records.fields(),
            binding,
            rows,
        })
    }

    /// One side of a sheet, and its slots as marks see them.
    fn surface(
        &self,
        plan: &SheetPlan,
        slots: &[Slot],
        fills: &[Fill],
        folds: &[FoldLine],
        issues: &mut Vec<Issue>,
    ) -> (Surface, Vec<Piece>) {
        let layout = plan.key.layout;
        let mut placements: Vec<Placement> = Vec::with_capacity(slots.len());
        let mut shown: Vec<(&Slot, &Fill)> = Vec::with_capacity(slots.len());
        // Trim and bleed per sheet edge, for the neighbour rule; `None` for freely turned slots.
        let mut bleeds: Vec<Option<(Rect, Insets)>> = Vec::with_capacity(slots.len());
        let mut spines: Vec<Option<Edge>> = Vec::with_capacity(slots.len());
        let empty = Fill::default();
        for (slot, fill) in slots
            .iter()
            .zip(fills.iter().chain(std::iter::repeat(&empty)))
        {
            if slot.hidden {
                continue;
            }
            let (placement, bleed) = self.place(slot, fill, plan.creep_scale, issues);
            shown.push((slot, fill));
            bleeds.push(slot.free.is_none().then_some((slot.trim, bleed)));
            spines.push(slot.spine);
            placements.push(placement);
        }

        // Neighbour rule (plan 5.2 item 4).
        let mut fixed: Vec<(Rect, Insets)> = bleeds.iter().filter_map(|b| *b).collect();
        let cut = page::clip_neighbours(&mut fixed);
        let mut k = 0;
        for ((placement, b), spine) in placements.iter_mut().zip(&bleeds).zip(&spines) {
            if b.is_none() {
                continue;
            }
            let (trim, bleed) = fixed[k];
            if placement.source.is_some() {
                placement.clip = Path::rect(page::clip_rect(trim, bleed));
                // Pages joined at the spine have no bleed there by design, those of a folded
                // product at any fold.
                let closed =
                    |e: Edge| plan.closed_folds && folds.iter().any(|f| on_edge(trim, e, f));
                if cut[k].iter().any(|&e| Some(e) != *spine && !closed(e)) {
                    issues.push(Issue::new(
                        IssueCode::BleedClippedByNeighbor,
                        IssueLoc::Layout { id: layout },
                    ));
                }
            }
            k += 1;
        }

        let labels = placements
            .iter()
            .zip(slots.iter().filter(|s| !s.hidden))
            .filter_map(|(p, s)| {
                p.folio.map(|f| Label {
                    text: f.to_string(),
                    at: p.trim_rect.center(),
                    rotation: s.turn,
                    kind: LabelKind::Folio,
                })
            })
            .collect();
        // Fold lines of the form, then those of the montage pages it shows (plan 5.21).
        let mut fold_lines = folds.to_vec();
        if plan.montage {
            for (slot, fill) in &shown {
                let Some(r) = fill.page.map(|p| &self.pages[p]) else {
                    continue;
                };
                if let Some(part) = r.part
                    && let Some(m) = self.montages.get(&part)
                {
                    fold_lines.extend(m.lines(r, slot));
                }
            }
        }
        let cut_lines = lines::cut_lines(
            slots
                .iter()
                .filter(|s| !s.hidden && s.free.is_none())
                .map(|s| s.trim),
        );
        let pieces = placements
            .iter()
            .zip(&shown)
            .map(|(p, (slot, fill))| Piece {
                trim: slot.trim,
                turn: slot.turn,
                free: slot.free_turn(),
                spine: slot.spine,
                // The clip before the free rotation, so that it lines up with the trim.
                content: p.source.and_then(|_| {
                    let unturn = slot.free_turn().and_then(Transform::inverse);
                    unturn
                        .map_or_else(|| p.clip.clone(), |t| p.clip.transformed(t))
                        .bounds()
                }),
                page: p.logical_page,
                folio: p.folio,
                source: p.source,
                sig: fill.sig,
                seq: fill.seq,
                crop: slot.crop,
            })
            .collect();
        let surface = Surface {
            placements,
            marks: Vec::new(),
            cut_lines,
            fold_lines,
            labels,
        };
        (surface, pieces)
    }

    /// Places the content of one slot; returns the placement and its bleed per sheet edge.
    fn place(
        &self,
        slot: &Slot,
        fill: &Fill,
        creep_scale: bool,
        issues: &mut Vec<Issue>,
    ) -> (Placement, Insets) {
        let mut placement = Placement {
            slot: slot.key,
            logical_page: None,
            source: None,
            folio: fill.folio,
            trim_rect: slot.trim,
            clip: Path::rect(slot.trim),
            ctm: Transform::translate(slot.trim.x0, slot.trim.y0),
            generated_bleed: None,
            creep_shift: Point::new(0.0, 0.0),
            is_override: slot.is_override,
            head: slot.turn,
            spine: slot.spine,
        };
        let Some(r) = fill.page.map(|p| &self.pages[p]) else {
            free_turn(&mut placement, slot);
            return (placement, Insets::ZERO);
        };
        placement.logical_page = Some(r.id);
        placement.source = r.source();
        // A tile shows its part of the poster, unscaled but for the page's percent scale
        // (spec 7i).
        if let Some(tile) = slot.tile {
            let frame = r.frame(slot.trim.size());
            let size = slot.turn.inverse().rotate_size(slot.trim.size());
            let to_sheet = Transform::translate(-frame.trim.x0, -frame.trim.y0)
                .then(Transform::scale(tile.scale.0, tile.scale.1))
                .then(Transform::translate(-tile.origin.x, -tile.origin.y))
                .then(Transform::quadrant_in_place(slot.turn, size))
                .then(Transform::translate(slot.trim.x0, slot.trim.y0));
            placement.ctm = frame.to_frame.then(to_sheet);
            let bleed = page::turn_insets(tile.bleed, slot.turn);
            placement.clip = Path::rect(page::clip_rect(slot.trim, bleed));
            free_turn(&mut placement, slot);
            return (placement, bleed);
        }
        // A freely turned page stands upright in the slot and turns with it afterwards.
        let turn = if slot.free.is_some() {
            Quadrant::R0
        } else {
            slot.turn
        };
        let geom = SlotGeom {
            trim: slot.trim,
            turn,
            bleed: slot.bleed,
        };
        let local = turn.inverse().rotate_size(slot.trim.size());
        let frame = r.frame(local);
        let placed = page::place(&frame, &r.adjust, &geom);
        if matches!(r.content, Content::Source { .. } | Content::Placeholder(_)) {
            let generate = matches!(r.adjust.bleed_source, BleedChoice::Generate { .. });
            issues.extend(page::placement_issues(
                r.id, &frame, &placed, &geom, generate,
            ));
        }
        let bleed = placed.sheet_bleed(turn);
        placement.generated_bleed = placed.generated.map(|mode| BleedGen {
            mode,
            insets: bleed,
            frame: None,
        });
        placement.ctm = placed.ctm;
        placement.clip = Path::rect(page::clip_rect(slot.trim, bleed));
        // Creep (plan 5.11): the content moves towards the spine or narrows to it; the trim
        // and the clip stay where the sheet is cut.
        if let Some(spine) = slot.spine.filter(|_| fill.creep != 0.0) {
            let t = slot.trim;
            let creep = if creep_scale {
                let s = |extent: f64| ((extent - fill.creep) / extent).max(0.0);
                let about = |x: f64, y: f64, sx: f64, sy: f64| {
                    Transform::translate(-x, -y)
                        .then(Transform::scale(sx, sy))
                        .then(Transform::translate(x, y))
                };
                match spine {
                    Edge::Left => about(t.x0, 0.0, s(t.width()), 1.0),
                    Edge::Right => about(t.x1, 0.0, s(t.width()), 1.0),
                    Edge::Bottom => about(0.0, t.y0, 1.0, s(t.height())),
                    Edge::Top => about(0.0, t.y1, 1.0, s(t.height())),
                }
            } else {
                let shift = match spine {
                    Edge::Left => Point::new(-fill.creep, 0.0),
                    Edge::Right => Point::new(fill.creep, 0.0),
                    Edge::Bottom => Point::new(0.0, -fill.creep),
                    Edge::Top => Point::new(0.0, fill.creep),
                };
                placement.creep_shift = shift;
                Transform::translate(shift.x, shift.y)
            };
            placement.ctm = placement.ctm.then(creep);
        }
        if let Some(about) = free_turn(&mut placement, slot) {
            // The strips run along the turned trim edges, not along its bounding box.
            if let Some(generated) = &mut placement.generated_bleed {
                generated.frame = Some(BleedFrame {
                    trim: slot.trim,
                    turn: about,
                });
            }
        }
        (placement, bleed)
    }
}

/// Turns a placement made upright in `slot` by the slot's free rotation, if it has one: the
/// content, the clip and the trim (as its bounding box). Returns the turn.
fn free_turn(placement: &mut Placement, slot: &Slot) -> Option<Transform> {
    let about = slot.free_turn()?;
    placement.ctm = placement.ctm.then(about);
    placement.clip = placement.clip.transformed(about);
    placement.trim_rect = about.apply_rect(slot.trim);
    Some(about)
}

/// Copies a sheet needs for the products it carries: the largest quantity among them, so that
/// no product on the sheet falls short; a sheet without pages takes the layout's product.
fn sheet_quantity(
    job: &Job,
    pages: &[Resolved],
    front: &[Fill],
    back: &[Fill],
    fallback: Option<&Product>,
) -> u64 {
    let parts: BTreeSet<PartId> = front
        .iter()
        .chain(back)
        .filter_map(|f| f.page.and_then(|p| pages[p].part))
        .collect();
    let quantities = parts
        .iter()
        .filter_map(|&part| job.part(part))
        .map(|(product, _)| product.quantity.unwrap_or(1));
    quantities
        .max()
        .unwrap_or_else(|| fallback.and_then(|p| p.quantity).unwrap_or(1))
}

/// The product whose pages the layout places.
fn product_of<'a>(
    job: &'a Job,
    layout: &spork_model::Layout,
    pages: &[Resolved],
    assigned: &[usize],
) -> Option<&'a Product> {
    let part = layout
        .parts
        .first()
        .copied()
        .or_else(|| assigned.first().and_then(|&p| pages[p].part))?;
    job.part(part).map(|(product, _)| product)
}

/// Running numbers of the slots (spec `engine-marken` 7.8): the positions of the work side in
/// slot order, where the generator gives none. A position counts when either side shows
/// something there; a slot backing another takes its number.
fn number(front: &mut [Fill], back: &mut [Fill], doubled: bool, next: &mut u64) {
    let (work, backing): (&mut [Fill], &mut [Fill]) = if doubled {
        let half = front.len() / 2;
        front.split_at_mut(half)
    } else {
        (front, back)
    };
    let occupied = |f: &Fill| f.page.is_some() || f.sig.is_some();
    for (i, f) in work.iter_mut().enumerate() {
        let b = backing.get_mut(i).filter(|b| occupied(b));
        if !occupied(f) && b.is_none() {
            continue;
        }
        let n = Some(*next);
        *next += 1;
        let shared = if occupied(f) {
            f.seq = f.seq.or(n);
            f.seq
        } else {
            n
        };
        if let Some(b) = b {
            b.seq = b.seq.or(shared);
        }
    }
}

/// Finished pieces per sheet: the generator's yield, but at most the fewest visible slots
/// that show one of the sheet's pages on either side, since hidden slots print nothing and a
/// page on the back alone is printed only as often as it stands there. At least one.
fn visible_yield(planned: u32, sides: [(&[Slot], &[Fill]); 2]) -> u32 {
    let mut shown: BTreeMap<usize, u32> = BTreeMap::new();
    for (slots, fills) in sides {
        for (slot, fill) in slots.iter().zip(fills) {
            if let Some(page) = fill.page {
                *shown.entry(page).or_default() += u32::from(!slot.hidden);
            }
        }
    }
    shown
        .values()
        .copied()
        .min()
        .map_or(planned, |n| n.min(planned))
        .max(1)
}

/// Whether fold line `f` runs along edge `e` of `trim`.
fn on_edge(trim: Rect, e: Edge, f: &FoldLine) -> bool {
    const TOL: f64 = 0.01;
    let (a, b) = (f.line.from, f.line.to);
    let (at, lo, hi, along_lo, along_hi) = match e {
        Edge::Left | Edge::Right => {
            if (a.x - b.x).abs() > TOL {
                return false;
            }
            let x = if e == Edge::Left { trim.x0 } else { trim.x1 };
            (
                (a.x - x).abs(),
                a.y.min(b.y),
                a.y.max(b.y),
                trim.y0,
                trim.y1,
            )
        }
        Edge::Bottom | Edge::Top => {
            if (a.y - b.y).abs() > TOL {
                return false;
            }
            let y = if e == Edge::Bottom { trim.y0 } else { trim.y1 };
            (
                (a.y - y).abs(),
                a.x.min(b.x),
                a.x.max(b.x),
                trim.x0,
                trim.x1,
            )
        }
    };
    at <= TOL && lo.max(along_lo) < hi.min(along_hi) - TOL
}

/// `fills` cut or padded to `n` entries.
fn padded(mut fills: Vec<Fill>, n: usize) -> Vec<Fill> {
    fills.resize(n, Fill::default());
    fills
}

/// Waste sheets of the press for a run of `copies`.
fn waste(press: Option<&Press>, copies: u64) -> u64 {
    let Some(w) = press.map(|p| p.waste) else {
        return 0;
    };
    let percent = if w.percent.is_finite() && w.percent > 0.0 {
        // Exact enough for any real run length; rounds up to whole sheets.
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss
        )]
        let extra = (copies as f64 * w.percent / 100.0).ceil() as u64;
        extra
    } else {
        0
    };
    u64::from(w.fixed) + percent
}

/// Findings about the slots of a form (plan 5.18): outside the sheet or the printable area,
/// overlapping.
fn check_form(form: &Form, layout: LayoutId, sheet: u32, issues: &mut Vec<Issue>) {
    const TOL: f64 = 1e-6;
    let sides = std::iter::once(&form.front).chain(form.back.as_ref());
    for slots in sides {
        let used: Vec<&Slot> = slots.iter().filter(|s| !s.hidden).collect();
        for s in &used {
            let at = IssueLoc::Slot {
                layout,
                sheet,
                slot: s.key,
            };
            let grown = |r: Rect| Rect::new(r.x0 - TOL, r.y0 - TOL, r.x1 + TOL, r.y1 + TOL);
            // A freely turned slot covers its turned trim.
            let covered = s.footprint();
            if !grown(form.paper).contains_rect(covered) {
                issues.push(Issue::new(IssueCode::SlotOutsideSheet, at));
            } else if !grown(form.printable).contains_rect(covered) {
                issues.push(Issue::new(IssueCode::SlotOutsidePrintable, at));
            }
        }
        for (i, a) in used.iter().enumerate() {
            for b in &used[i + 1..] {
                // Freely turned slots overlap as printed, not as their unturned trims.
                if a.overlaps(b, 0.01) {
                    issues.push(
                        Issue::new(
                            IssueCode::SlotOverlap,
                            IssueLoc::Slot {
                                layout,
                                sheet,
                                slot: a.key,
                            },
                        )
                        .arg("other", b.key.index + 1),
                    );
                }
            }
        }
    }
}

/// Statistics of the planned sheets (plan 5.19).
fn stats(
    forms: &[Form],
    cuts: &[Option<(Vec<Cut>, u32)>],
    sheets: &[SheetPlan],
    pages: &[Resolved],
    job: &Job,
    blanks: u32,
    signatures: &[SigInfo],
) -> JobStats {
    let mut s = JobStats {
        sheets: u32::try_from(sheets.len()).unwrap_or(u32::MAX),
        blank_pages: blanks,
        signatures: u32::try_from(signatures.len()).unwrap_or(u32::MAX),
        ..JobStats::default()
    };
    let mut paper = 0.0;
    let mut covered = 0.0;
    for plan in sheets {
        let form = &forms[plan.form];
        let forms_per_sheet = if form.back.is_some() { 2 } else { 1 };
        let colors = plan
            .part
            .and_then(|p| job.part(p))
            .and_then(|(_, part)| part.colors);
        s.plates += match colors {
            Some(c) if form.back.is_some() => u32::from(c.front) + u32::from(c.back),
            Some(c) if form.doubled => u32::from(c.front.max(c.back)),
            Some(c) => u32::from(c.front),
            None => forms_per_sheet,
        };
        s.sides += if plan.work_style == WorkStyle::Simplex {
            1
        } else {
            2
        };
        let area = form.paper.width() * form.paper.height();
        paper += area;
        let used: f64 = form
            .front
            .iter()
            .zip(&plan.front)
            // Taken: a slot showing a page or a leaf of a signature, blank or not.
            .filter(|(slot, fill)| {
                !slot.hidden
                    && (fill.page.is_some_and(|p| pages.get(p).is_some()) || fill.sig.is_some())
            })
            .map(|(slot, _)| slot.trim.width() * slot.trim.height())
            .sum();
        covered += used.min(area);
        s.cuts += form_cuts(form, &cuts[plan.form]);
    }
    s.utilization = if paper > 0.0 { covered / paper } else { 0.0 };
    s.waste_area = paper - covered;
    s
}

/// Cuts of a form: those of its cut plan, without one the distinct cut positions. As on the
/// sheet, freely turned slots are cut apart by hand, not by the guillotine.
fn form_cuts(form: &Form, plan: &Option<(Vec<Cut>, u32)>) -> u32 {
    match plan {
        Some((list, _)) => u32::try_from(list.len()).unwrap_or(u32::MAX),
        None => lines::cut_positions(&lines::cut_lines(
            form.front
                .iter()
                .filter(|s| !s.hidden && s.free.is_none())
                .map(|s| s.trim),
        )),
    }
}

/// Findings with the same code, place and values once, in first order.
fn dedup(issues: Vec<Issue>) -> Vec<Issue> {
    let mut seen = BTreeSet::new();
    issues
        .into_iter()
        .filter(|i| seen.insert((i.code, i.location.clone(), i.args.clone())))
        .collect()
}

/// The trimmed size most pages of `list` share, the first one on a tie.
pub(crate) fn common_size(pages: &[Resolved], list: &[usize]) -> Option<Size> {
    let sizes: Vec<Size> = list.iter().filter_map(|&p| pages[p].trim_size()).collect();
    let same = |a: Size, b: Size| (a.w - b.w).abs() < 0.01 && (a.h - b.h).abs() < 0.01;
    let mut best: Option<(Size, usize)> = None;
    for &a in &sizes {
        let n = sizes.iter().filter(|&&b| same(a, b)).count();
        if best.is_none_or(|(_, m)| n > m) {
            best = Some((a, n));
        }
    }
    best.map(|(s, _)| s)
}
