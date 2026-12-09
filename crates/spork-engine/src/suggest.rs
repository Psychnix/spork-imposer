// SPDX-License-Identifier: GPL-3.0-or-later

//! Layout suggestions and the cost model (plan 5.14, spec `engine-planung`).
//!
//! [`suggest`] builds candidate layouts for one part (presses × sheets × orientations ×
//! generators × work styles), plans each with the normal pipeline, drops those that break a
//! hard rule, scores the rest and returns the best, at most one per press, sheet format, main
//! scheme and work style. [`apply`] puts a suggestion into the job.

use std::collections::{BTreeMap, BTreeSet};

use spork_geom::{Length, Size};
use spork_model::common::{AssetId, Count, Grain, Grid, Orientation};
use spork_model::job::{Binding, CoverSource, PartKind, Product, ProductKind, ProductPart};
use spork_model::layout::{
    BackPattern, BlockContent, Collect, FillLastSheet, Generator, Pattern, SheetSetup,
    SheetSizeSpec, SignaturePlan, SlotRotation, Spacing, WorkStyle,
};
use spork_model::library::{Paper, Press, PressKind};
use spork_model::marks::{FoldPosition, FoldScheme};
use spork_model::suggest::{
    CostBasis, ReasonKind, SuggestFigures, SuggestReason, SuggestRequest, SuggestStatus,
    Suggestion, Suggestions,
};
use spork_model::{Issue, IssueCode, Job, Layout, List, Severity};

use crate::pipeline::{ImposePlan, Input, SheetCount, plan, plan_with_spines};
use crate::resolve;

/// Signatures per sheet the search tries (columns × rows).
const N_UP: [(u32, u32); 4] = [(1, 1), (2, 1), (1, 2), (2, 2)];

/// Lengths closer than this are equal (points).
const EPS: f64 = 1e-6;

/// Points per metre.
const PT_PER_M: f64 = 72.0 / 0.0254;

/// Suggests layouts for `request.part` (spec `engine-planung`).
#[must_use]
pub fn suggest(input: &Input<'_>, request: &SuggestRequest) -> Suggestions {
    let empty = |status| Suggestions {
        status,
        list: Vec::new(),
        basis: CostBasis::Points,
        candidates: 0,
        valid: 0,
    };
    let job = input.job;
    let Some((product, part)) = job.part(request.part) else {
        return empty(SuggestStatus::UnknownPart);
    };
    let Some(intent) = Intent::of(input, request, product, part) else {
        return empty(SuggestStatus::Unsupported);
    };
    let candidates = candidates(input, request, part, &intent);
    let basis = basis(request, &candidates);

    // Plan each candidate alone: the job without layouts plus the candidate, with the spines
    // of the whole job, so that a cover keeps the paper and blank pages of the body layouts.
    let spines = plan(input).spine_inputs().clone();
    let planned = |job: &Job| {
        plan_with_spines(
            &Input {
                job,
                ..input.clone()
            },
            spines.clone(),
        )
    };
    let mut alone = job.clone();
    alone.layouts = List::new();
    let known = error_keys(&planned(&alone));
    let mut valid = Vec::new();
    for (order, c) in candidates.iter().enumerate() {
        alone.layouts = List::unit(c.layout.clone());
        let p = planned(&alone);
        if let Some(figures) = evaluate(&p, &known, request, &intent, c) {
            valid.push(Valued {
                order,
                figures,
                cost: 0.0,
            });
        }
    }

    // Score: money, or points against the best figure of every part of the cost.
    let best = Best::of(&valid);
    for v in &mut valid {
        let c = &candidates[v.order];
        v.cost = match basis {
            CostBasis::Money => money(&v.figures, c, request),
            CostBasis::Points => points(&v.figures, &best, request),
        };
    }
    valid.sort_by(|a, b| {
        a.cost
            .total_cmp(&b.cost)
            .then(a.figures.paper.cmp(&b.figures.paper))
            .then(a.figures.forms.cmp(&b.figures.forms))
            .then(a.order.cmp(&b.order))
    });

    // Pick the best of each kind whose sheets keep the marks on the printable area.
    let mut shown: Vec<&Valued> = Vec::new();
    let mut kinds = BTreeSet::new();
    for v in &valid {
        if shown.len() >= request.top as usize {
            break;
        }
        let c = &candidates[v.order];
        if kinds.contains(&c.kind) {
            continue;
        }
        alone.layouts = List::unit(c.layout.clone());
        if marks_fit(&planned(&alone), &known) {
            kinds.insert(c.kind.clone());
            shown.push(v);
        }
    }

    let top = shown.first().map_or(1.0, |v| v.cost);
    let first = shown.first().map(|v| &candidates[v.order].kind);
    let list = shown
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let c = &candidates[v.order];
            let others: Vec<&SuggestFigures> = shown
                .iter()
                .enumerate()
                .filter(|&(j, _)| j != i)
                .map(|(_, o)| &o.figures)
                .collect();
            Suggestion {
                layout: c.layout.clone(),
                sheet_format: c.format.clone(),
                figures: v.figures,
                cost: (basis == CostBasis::Money).then_some(v.cost),
                score: v.cost,
                index: index(v.cost, top),
                reason: reason(&v.figures, &others).unwrap_or_else(|| SuggestReason {
                    kind: match first {
                        Some(f) if i > 0 => setup_difference(f, &c.kind),
                        _ => ReasonKind::Overall,
                    },
                    value: 0.0,
                    other: 0.0,
                }),
            }
        })
        .collect::<Vec<_>>();
    Suggestions {
        status: if list.is_empty() {
            SuggestStatus::NoneValid
        } else {
            SuggestStatus::Ok
        },
        list,
        basis,
        candidates: u32::try_from(candidates.len()).unwrap_or(u32::MAX),
        valid: u32::try_from(valid.len()).unwrap_or(u32::MAX),
    }
}

/// Puts `suggestion` into `job`: its part leaves every layout that names it, layouts left
/// without parts go, and the suggested layout takes the place of the first layout that had the
/// part. A layout that names no part takes every part: it stays behind the suggestion for the
/// other parts, and goes when the suggestion covers them all.
pub fn apply(job: &mut Job, suggestion: &Suggestion) {
    let parts = &suggestion.layout.parts;
    let covers_all = job
        .products
        .iter()
        .flat_map(|p| &p.parts)
        .all(|p| parts.contains(&p.id));
    let mut at = None;
    let mut kept = Vec::with_capacity(job.layouts.len() + 1);
    for layout in &job.layouts {
        if layout.parts.is_empty() {
            at.get_or_insert(kept.len());
            if !covers_all {
                kept.push(layout.clone());
            }
        } else if layout.parts.iter().any(|p| parts.contains(p)) {
            at.get_or_insert(kept.len());
            let mut rest = layout.clone();
            rest.parts.retain(|p| !parts.contains(p));
            if !rest.parts.is_empty() {
                kept.push(rest);
            }
        } else {
            kept.push(layout.clone());
        }
    }
    kept.insert(at.unwrap_or(kept.len()), suggestion.layout.clone());
    job.layouts = kept.into_iter().collect();
}

/// How a part is planned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    /// Folded signatures; `four` allows only 4-page schemes (a cover of single pages).
    Signature { four: bool },
    /// Step and repeat of the part's pages.
    StepRepeat,
}

/// What the part asks for (spec `engine-planung` 2).
struct Intent<'a> {
    family: Family,
    two_sided: bool,
    /// Colours of front and back.
    colors: (u32, u32),
    estimated: bool,
    /// Largest trimmed page of the part (points).
    slot: Option<Size>,
    /// Largest bleed of the part's pages (points).
    bleed: f64,
    /// The first layout that names the part or no part.
    base: Option<&'a Layout>,
    /// Gathering or inserting.
    collect: Collect,
    /// Folds of the product's fold scheme (folded products).
    product_folds: Option<u32>,
}

impl<'a> Intent<'a> {
    fn of(
        input: &Input<'a>,
        request: &SuggestRequest,
        product: &Product,
        part: &ProductPart,
    ) -> Option<Self> {
        let job: &'a Job = input.job;
        let signature_binding = matches!(
            product.binding,
            Binding::SaddleStitch { .. }
                | Binding::PerfectBound { .. }
                | Binding::SectionSewn
                | Binding::LayFlat
        );
        let family = match (&product.kind, part.kind) {
            (_, PartKind::Jacket | PartKind::Flat)
            | (ProductKind::Flat | ProductKind::Folded { .. }, _) => Family::StepRepeat,
            (ProductKind::Bound, PartKind::Cover) => match part.cover.as_ref().map(|c| &c.source) {
                Some(CoverSource::Spread { .. }) => Family::StepRepeat,
                _ if signature_binding => Family::Signature { four: true },
                _ => return None,
            },
            (ProductKind::Bound, _) if signature_binding => Family::Signature { four: false },
            _ => return None,
        };

        // Variable data binds the records to the positions of its own layout; applying a
        // suggestion would replace that layout and drop the binding.
        if job
            .layouts
            .iter()
            .any(|l| l.variable_data && (l.parts.is_empty() || l.parts.contains(&part.id)))
        {
            return None;
        }

        let mut issues = Vec::new();
        let (pages, index) = resolve::resolve_pages(job, input.sources, &mut issues);
        let mine: Vec<_> = part
            .pages
            .iter()
            .filter_map(|id| index.get(id).map(|&i| &pages[i]))
            .collect();
        let slot = mine
            .iter()
            .filter_map(|p| p.trim_size())
            .reduce(|a, b| Size::new(a.w.max(b.w), a.h.max(b.h)));
        let bleed = mine
            .iter()
            .filter_map(|p| match p.content {
                resolve::Content::Source { frame, .. } => Some(frame.bleed),
                _ => None,
            })
            .map(|b| b.left.max(b.right).max(b.top).max(b.bottom))
            .fold(0.0, f64::max);
        let several = mine.len() > 1;
        let (colors, estimated) = match part.colors {
            Some(c) => ((u32::from(c.front), u32::from(c.back)), false),
            None => {
                let spots: BTreeSet<&String> = mine
                    .iter()
                    .filter_map(|p| p.source())
                    .filter_map(|s| {
                        input
                            .sources
                            .get(&s.source)
                            .and_then(|m| m.pages.get(s.page_index as usize))
                    })
                    .flat_map(|m| &m.spot_colors)
                    .collect();
                let front = 4 + u32::try_from(spots.len()).unwrap_or(u32::MAX - 4);
                let back = if several { front } else { 0 };
                ((front, back), true)
            }
        };
        let two_sided = match family {
            Family::Signature { .. } => true,
            Family::StepRepeat => several && colors.1 > 0,
        };
        let product_folds = match &product.kind {
            ProductKind::Folded { fold } => input
                .library
                .fold_schemes
                .get(fold)
                .map(|s| u32::try_from(s.folds.len()).unwrap_or(u32::MAX)),
            _ => None,
        };
        // A folded product the folding machine cannot take gets no suggestion at all.
        if let (Some(limits), Family::StepRepeat) = (&request.folder, family) {
            if product_folds.is_some_and(|f| f > limits.max_folds) {
                return Some(Self::none(family));
            }
            if product_folds.is_some() && slot.is_some_and(|s| !within(s, limits.max_sheet.to_pt()))
            {
                return Some(Self::none(family));
            }
        }
        let base = job
            .layouts
            .iter()
            .find(|l| l.parts.is_empty() || l.parts.contains(&part.id));
        let collect = match base.map(|l| &l.generator) {
            Some(Generator::Signature { collect, .. }) => *collect,
            _ if matches!(product.binding, Binding::SaddleStitch { .. }) => Collect::Inserting,
            _ => Collect::Gathering,
        };
        Some(Self {
            family,
            two_sided,
            colors,
            estimated,
            slot,
            bleed,
            base,
            collect,
            product_folds,
        })
    }

    /// An intent without a size: no candidate is built.
    fn none(family: Family) -> Self {
        Self {
            family,
            two_sided: false,
            colors: (0, 0),
            estimated: false,
            slot: None,
            bleed: 0.0,
            base: None,
            collect: Collect::Gathering,
            product_folds: None,
        }
    }
}

/// A candidate layout.
struct Candidate {
    layout: Layout,
    format: Option<AssetId>,
    /// Press, sheet, main scheme and work style: one suggestion each.
    kind: Kind,
    press: Press,
    paper: Option<Paper>,
    /// Folds of each scheme by id.
    folds: BTreeMap<AssetId, u32>,
}

/// Press, sheet, main scheme and work style of a candidate.
type Kind = (AssetId, String, Option<AssetId>, u8);

/// What a suggestion that wins in no figure changes against the best one. Shown suggestions
/// differ in kind, so at least the work style differs.
fn setup_difference(best: &Kind, own: &Kind) -> ReasonKind {
    if own.0 != best.0 {
        ReasonKind::OtherPress
    } else if own.1 != best.1 {
        ReasonKind::OtherSheet
    } else if own.2 != best.2 {
        ReasonKind::OtherScheme
    } else {
        ReasonKind::OtherWorkStyle
    }
}

/// A candidate that kept the hard rules of planning, with its figures and cost.
struct Valued {
    order: usize,
    figures: SuggestFigures,
    cost: f64,
}

/// The candidates in the order of the search space (spec `engine-planung` 3).
fn candidates(
    input: &Input<'_>,
    request: &SuggestRequest,
    part: &ProductPart,
    intent: &Intent<'_>,
) -> Vec<Candidate> {
    let lib = input.library;
    let presses: Vec<(&AssetId, &Press)> = if request.presses.is_empty() {
        lib.presses.iter().collect()
    } else {
        let wanted: BTreeSet<&AssetId> = request.presses.iter().collect();
        lib.presses
            .iter()
            .filter(|(id, _)| wanted.contains(id))
            .collect()
    };
    let paper_id = part.paper.clone().or_else(|| request.paper.clone());
    let paper = paper_id.as_ref().and_then(|id| lib.papers.get(id));
    let formats: Vec<(Option<AssetId>, Size<Length>)> = match paper.and_then(|p| p.size) {
        Some(size) => vec![(None, size)],
        None => {
            let wanted: BTreeSet<&AssetId> = request.sheets.iter().collect();
            lib.sheet_formats
                .iter()
                .filter(|(id, _)| wanted.is_empty() || wanted.contains(id))
                .map(|(id, f)| (Some(id.clone()), f.size))
                .collect()
        }
    };
    let generators = generators(input, request, intent);
    let folds: BTreeMap<AssetId, u32> = lib
        .fold_schemes
        .iter()
        .map(|(id, s)| (id.clone(), u32::try_from(s.folds.len()).unwrap_or(u32::MAX)))
        .collect();
    let mut out = Vec::new();
    for (press_id, press) in presses {
        let styles = work_styles(request, intent, press);
        for (format, size) in &formats {
            if !fits_press(press, *size) {
                continue;
            }
            let square = (size.w.to_pt() - size.h.to_pt()).abs() < EPS;
            let orientations: &[Orientation] = if square {
                &[Orientation::Portrait]
            } else {
                &[Orientation::Portrait, Orientation::Landscape]
            };
            let sheet_key = format.as_ref().map_or_else(
                || format!("{} × {}", size.w.to_pt(), size.h.to_pt()),
                |f| f.as_str().to_owned(),
            );
            for &orientation in orientations {
                for (generator, scheme) in &generators {
                    for &style in &styles {
                        let sheet = sheet_setup(
                            intent.base,
                            press_id,
                            paper_id.as_ref(),
                            paper,
                            *size,
                            orientation,
                            style,
                        );
                        out.push(Candidate {
                            layout: layout(request, part, intent.base, sheet, generator.clone()),
                            format: format.clone(),
                            kind: (
                                press_id.clone(),
                                sheet_key.clone(),
                                scheme.clone(),
                                style as u8,
                            ),
                            press: press.clone(),
                            paper: paper.cloned(),
                            folds: folds.clone(),
                        });
                    }
                }
            }
        }
    }
    out
}

/// The generators of the part's family, each with its main scheme.
fn generators(
    input: &Input<'_>,
    request: &SuggestRequest,
    intent: &Intent<'_>,
) -> Vec<(Generator, Option<AssetId>)> {
    let base = intent.base.map(|l| &l.generator);
    match intent.family {
        Family::Signature { four } => {
            let wanted: BTreeSet<&AssetId> = request.folds.iter().collect();
            let schemes: Vec<(&AssetId, &FoldScheme)> = input
                .library
                .fold_schemes
                .iter()
                .filter(|(id, _)| wanted.is_empty() || wanted.contains(id))
                .filter(|(_, s)| signature_scheme(s, four, request))
                .collect();
            let mut out = Vec::new();
            for &(main, scheme) in &schemes {
                let smaller: Vec<AssetId> = schemes
                    .iter()
                    .filter(|(_, s)| s.pages < scheme.pages)
                    .map(|(id, _)| (*id).clone())
                    .collect();
                for (cols, rows) in N_UP {
                    out.push((
                        signature(base, main, smaller.clone(), Grid { cols, rows }, intent),
                        Some(main.clone()),
                    ));
                }
            }
            out
        }
        Family::StepRepeat => {
            let Some(slot) = intent.slot else {
                return Vec::new();
            };
            let (spacing, front, back, fill) = match base {
                Some(Generator::StepRepeat {
                    spacing,
                    front,
                    back,
                    fill_last_sheet,
                    ..
                }) => (*spacing, front.clone(), back.clone(), *fill_last_sheet),
                _ => {
                    let gap = Length::pt(2.0 * intent.bleed);
                    (
                        Spacing::Gutters { h: gap, v: gap },
                        Pattern::SamePage,
                        if intent.two_sided {
                            BackPattern::DuplexPairs
                        } else {
                            BackPattern::None
                        },
                        FillLastSheet::Blank,
                    )
                }
            };
            vec![(
                Generator::StepRepeat {
                    rows: Count::Auto,
                    cols: Count::Auto,
                    slot_size: Size::new(Length::pt(slot.w), Length::pt(slot.h)),
                    rotation: SlotRotation::AutoBest,
                    spacing,
                    row_heights: None,
                    col_widths: None,
                    front,
                    back,
                    fill_last_sheet: fill,
                },
                None,
            )]
        }
    }
}

/// Whether a scheme can make signatures for binding: pages a multiple of 4, folds only in the
/// middle, not more than the folding machine can.
fn signature_scheme(s: &FoldScheme, four: bool, request: &SuggestRequest) -> bool {
    let halves = s.folds.iter().all(|f| match f.at {
        FoldPosition::Fraction { value } => (value - 0.5).abs() < 1e-9,
        FoldPosition::Absolute { .. } => false,
    });
    let folds_ok = request
        .folder
        .is_none_or(|l| s.folds.len() as u64 <= u64::from(l.max_folds));
    s.pages >= 4 && s.pages.is_multiple_of(4) && halves && folds_ok && (!four || s.pages == 4)
}

/// A signature generator with `main` as scheme, the base layout's settings where it has them.
fn signature(
    base: Option<&Generator>,
    main: &AssetId,
    smaller: Vec<AssetId>,
    n_up: Grid,
    intent: &Intent<'_>,
) -> Generator {
    let (small, weights, sheets_per_section, blanks, cell) = match base {
        Some(Generator::Signature {
            signature_plan,
            sheets_per_section,
            blanks,
            cell,
            ..
        }) => {
            let (small, weights) = match signature_plan {
                SignaturePlan::Auto { small, weights, .. } => (*small, *weights),
                SignaturePlan::Manual { .. } => Default::default(),
            };
            (small, weights, *sheets_per_section, blanks.clone(), *cell)
        }
        _ => Default::default(),
    };
    Generator::Signature {
        scheme: main.clone(),
        n_up,
        block_content: BlockContent::Successive,
        collect: intent.collect,
        sheets_per_section,
        signature_plan: SignaturePlan::Auto {
            schemes: smaller,
            small,
            weights,
        },
        blanks,
        cell,
    }
}

/// The work styles to try on `press`.
fn work_styles(request: &SuggestRequest, intent: &Intent<'_>, press: &Press) -> Vec<WorkStyle> {
    let mut all = if intent.two_sided {
        vec![
            WorkStyle::WorkAndBack,
            WorkStyle::WorkAndTurn,
            WorkStyle::WorkAndTumble,
        ]
    } else {
        vec![WorkStyle::Simplex]
    };
    if intent.two_sided && press.perfector {
        all.push(WorkStyle::Perfecting);
    }
    if !request.work_styles.is_empty() {
        all.retain(|s| request.work_styles.contains(s));
    }
    all
}

/// Whether the press takes a sheet of `size`, short side with short side.
fn fits_press(press: &Press, size: Size<Length>) -> bool {
    let (s, l) = short_long(size.to_pt());
    let (min_s, min_l) = short_long(press.min_sheet.to_pt());
    let (max_s, max_l) = short_long(press.max_sheet.to_pt());
    s + EPS >= min_s && s <= max_s + EPS && l + EPS >= min_l && l <= max_l + EPS
}

/// Whether `size` fits into `limit`, short side with short side.
fn within(size: Size, limit: Size) -> bool {
    let (s, l) = short_long(size);
    let (ls, ll) = short_long(limit);
    s <= ls + EPS && l <= ll + EPS
}

fn short_long(s: Size) -> (f64, f64) {
    (s.w.min(s.h), s.w.max(s.h))
}

/// The sheet of a candidate: press, paper and size; the base layout's settings for the press
/// when it names none or the same.
fn sheet_setup(
    base: Option<&Layout>,
    press: &AssetId,
    paper_id: Option<&AssetId>,
    paper: Option<&Paper>,
    size: Size<Length>,
    orientation: Orientation,
    work_style: WorkStyle,
) -> SheetSetup {
    let base_sheet = base.map(|l| &l.sheet);
    let same = base_sheet.is_some_and(|s| s.press.as_ref().is_none_or(|p| p == press));
    let from_base = |s: &SheetSetup| SheetSetup {
        plate: s.plate,
        gripper: s.gripper,
        non_printable: s.non_printable,
        back_registration: s.back_registration,
        ..SheetSetup::default()
    };
    let kept = match base_sheet {
        Some(s) if same => from_base(s),
        _ => SheetSetup::default(),
    };
    SheetSetup {
        press: Some(press.clone()),
        paper: paper_id.cloned(),
        orientation,
        sheet_size: SheetSizeSpec::Fixed { size },
        work_style,
        grain: paper.map_or_else(|| base_sheet.map_or(Grain::Long, |s| s.grain), |p| p.grain),
        side_lay: base_sheet.map(|s| s.side_lay).unwrap_or_default(),
        ..kept
    }
}

/// A candidate layout: the base layout's marks and settings, the candidate's sheet and
/// generator, all pages of the part.
fn layout(
    request: &SuggestRequest,
    part: &ProductPart,
    base: Option<&Layout>,
    sheet: SheetSetup,
    generator: Generator,
) -> Layout {
    let mut l = Layout::new(
        request.layout,
        base.map_or_else(|| part.name.clone(), |b| b.name.clone()),
        generator,
    );
    l.parts = vec![part.id];
    l.sheet = sheet;
    if let Some(b) = base {
        l.marks = b.marks.clone();
        l.gutters = b.gutters;
        l.creep = b.creep.clone();
        l.alignment = b.alignment;
    }
    l
}

/// Money if the paper has a price and every press has costs, otherwise points.
fn basis(request: &SuggestRequest, candidates: &[Candidate]) -> CostBasis {
    let priced_paper = request.costs.paper_per_m2.is_some()
        || candidates
            .iter()
            .all(|c| c.paper.as_ref().is_some_and(|p| p.price_per_1000.is_some()));
    let priced_presses = candidates.iter().all(|c| {
        let k = c.press.costs;
        k.setup_per_form > 0.0 || k.per_plate > 0.0 || k.per_impression > 0.0
    });
    if !candidates.is_empty() && priced_paper && priced_presses {
        CostBasis::Money
    } else {
        CostBasis::Points
    }
}

/// Errors of the job without layouts: they are not the candidates' fault.
fn error_keys(p: &ImposePlan) -> BTreeSet<String> {
    p.issues()
        .iter()
        .filter(|i| i.severity == Severity::Error)
        .map(issue_key)
        .collect()
}

fn issue_key(i: &Issue) -> String {
    format!("{:?}{:?}{:?}", i.code, i.location, i.args)
}

/// Hard rules that planning shows (spec `engine-planung` 4: 1, 2 for slots, 3 to 6) and the
/// figures of a candidate that keeps them.
fn evaluate(
    p: &ImposePlan,
    known: &BTreeSet<String>,
    request: &SuggestRequest,
    intent: &Intent<'_>,
    c: &Candidate,
) -> Option<SuggestFigures> {
    let broken = p.issues().iter().any(|i| {
        (i.severity == Severity::Error && !known.contains(&issue_key(i)))
            || i.code == IssueCode::SlotOutsidePrintable
            || (i.code == IssueCode::GrainDirection && !request.against_grain)
    });
    if broken || p.is_empty() {
        return None;
    }
    // Without its main scheme the plan repeats the candidate whose main scheme is its largest.
    if let Some(main) = &c.kind.2
        && !p
            .signature_plan()
            .iter()
            .any(|s| s.fold_scheme.as_ref() == Some(main))
    {
        return None;
    }
    let counts = p.sheet_counts();
    if let Some(limits) = &request.folder {
        let max = limits.max_sheet.to_pt();
        if counts
            .iter()
            .flat_map(|s| &s.signatures)
            .any(|(_, r)| !within(r.size(), max))
        {
            return None;
        }
    }
    Some(figures(
        p,
        &counts,
        intent,
        c,
        request.costs.sheets_per_lift,
    ))
}

/// The key figures (spec `engine-planung` 5).
fn figures(
    p: &ImposePlan,
    counts: &[SheetCount],
    intent: &Intent<'_>,
    c: &Candidate,
    lift: u32,
) -> SuggestFigures {
    let stats = p.stats();
    let scheme_of: BTreeMap<u32, &AssetId> = p
        .signature_plan()
        .iter()
        .filter_map(|s| s.fold_scheme.as_ref().map(|f| (s.index, f)))
        .collect();
    let offset = c.press.kind == PressKind::Offset;
    let (front, back) = intent.colors;
    let lift = u64::from(lift.max(1));
    let mut f = SuggestFigures {
        sheets: stats.sheets,
        plates_estimated: intent.estimated,
        utilization: stats.utilization,
        blank_pages: stats.blank_pages,
        signatures: stats.signatures,
        ..SuggestFigures::default()
    };
    let area = match c.layout.sheet.sheet_size {
        SheetSizeSpec::Fixed { size } => size.to_pt().area() / (PT_PER_M * PT_PER_M),
        SheetSizeSpec::FromLayout { .. } => 0.0,
    };
    for s in counts {
        f.paper += s.run_length;
        f.paper_area += s.run_length as f64 * area;
        f.forms += if s.has_back { 2 } else { 1 };
        if offset {
            f.plates += if s.has_back {
                front + back
            } else if s.doubled {
                front.max(back)
            } else {
                front
            };
        }
        let sides = if s.has_back || s.doubled { 2 } else { 1 };
        f.impressions += s.run_length * sides;
        let doubling = if s.doubled { 2 } else { 1 };
        match intent.family {
            Family::Signature { .. } => {
                let n = u64::try_from(s.signatures.len()).unwrap_or(u64::MAX);
                let folds: u64 = s
                    .signatures
                    .iter()
                    .map(|(i, _)| {
                        scheme_of
                            .get(i)
                            .and_then(|id| c.folds.get(*id))
                            .map_or(0, |&k| u64::from(k))
                    })
                    .sum();
                f.folded_sheets += s.copies * n * doubling;
                f.fold_steps += s.copies * folds * doubling;
            }
            Family::StepRepeat => {
                if let Some(k) = intent.product_folds {
                    let pieces = s.copies * u64::from(s.yield_per_sheet);
                    f.folded_sheets += pieces;
                    f.fold_steps += pieces * u64::from(k);
                }
            }
        }
        f.cuts += u64::from(s.cuts) * s.run_length.div_ceil(lift);
    }
    f
}

/// Money: weight × quantity × price over the priced parts (spec `engine-planung` 6).
fn money(f: &SuggestFigures, c: &Candidate, request: &SuggestRequest) -> f64 {
    let w = request.costs.weights;
    let k = c.press.costs;
    let paper = c
        .paper
        .as_ref()
        .and_then(|p| p.price_per_1000)
        .unwrap_or(0.0)
        / 1000.0;
    let paper = match request.costs.paper_per_m2 {
        Some(m2) => f.paper_area * m2,
        None => f.paper as f64 * paper,
    };
    let mut cost = w.paper * paper
        + w.plates * f64::from(f.plates) * k.per_plate
        + w.forms * f64::from(f.forms) * k.setup_per_form
        + w.impressions * f.impressions as f64 * k.per_impression;
    if let Some(p) = request.costs.per_folded_sheet {
        cost += w.folds * f.folded_sheets as f64 * p;
    }
    if let Some(p) = request.costs.per_cut {
        cost += w.cuts * f.cuts as f64 * p;
    }
    cost
}

/// The smallest quantity of each part of the cost among the valid candidates.
struct Best {
    paper: f64,
    plates: f64,
    forms: f64,
    impressions: f64,
    folds: f64,
    cuts: f64,
}

impl Best {
    fn of(valid: &[Valued]) -> Self {
        let min = |g: fn(&SuggestFigures) -> f64| {
            valid
                .iter()
                .map(|v| g(&v.figures))
                .fold(f64::INFINITY, f64::min)
        };
        Self {
            paper: min(|f| f.paper_area),
            plates: min(|f| f64::from(f.plates)),
            forms: min(|f| f64::from(f.forms)),
            impressions: min(|f| f.impressions as f64),
            folds: min(|f| f.folded_sheets as f64),
            cuts: min(|f| f.cuts as f64),
        }
    }
}

/// Points: weight × (quantity + 1) ÷ (best quantity + 1) over every part of the cost.
fn points(f: &SuggestFigures, best: &Best, request: &SuggestRequest) -> f64 {
    let w = request.costs.weights;
    let term = |weight: f64, q: f64, b: f64| weight * (q + 1.0) / (b + 1.0);
    term(w.paper, f.paper_area, best.paper)
        + term(w.plates, f64::from(f.plates), best.plates)
        + term(w.forms, f64::from(f.forms), best.forms)
        + term(w.impressions, f.impressions as f64, best.impressions)
        + term(w.folds, f.folded_sheets as f64, best.folds)
        + term(w.cuts, f.cuts as f64, best.cuts)
}

/// Whether the marks of every sheet stay on the printable area (hard rule 2).
fn marks_fit(p: &ImposePlan, known: &BTreeSet<String>) -> bool {
    (0..p.len()).all(|i| {
        p.sheet(i).is_some_and(|(_, issues)| {
            issues.iter().all(|i| {
                i.code != IssueCode::MarkClipped
                    && (i.severity != Severity::Error || known.contains(&issue_key(i)))
            })
        })
    })
}

/// The cost index: 100 for the best.
fn index(cost: f64, best: f64) -> u32 {
    if best <= 0.0 {
        return if cost <= 0.0 { 100 } else { u32::MAX };
    }
    let i = (100.0 * cost / best).round();
    if i >= f64::from(u32::MAX) {
        u32::MAX
    } else {
        i as u32
    }
}

/// Reads one figure.
type Figure = fn(&SuggestFigures) -> f64;

/// The figure a suggestion beats the others in most clearly (spec `engine-planung` 8); `None`
/// when it beats them in none.
fn reason(own: &SuggestFigures, others: &[&SuggestFigures]) -> Option<SuggestReason> {
    if others.is_empty() {
        return Some(SuggestReason {
            kind: ReasonKind::Only,
            value: 0.0,
            other: 0.0,
        });
    }
    // (kind, own value, values of the others, lower is better)
    let figures: [(ReasonKind, Figure, bool); 7] = [
        (ReasonKind::Paper, |f| f.paper as f64, true),
        (ReasonKind::Forms, |f| f64::from(f.forms), true),
        (ReasonKind::Plates, |f| f64::from(f.plates), true),
        (ReasonKind::Utilization, |f| f.utilization, false),
        (ReasonKind::Blanks, |f| f64::from(f.blank_pages), true),
        (ReasonKind::Folds, |f| f.folded_sheets as f64, true),
        (ReasonKind::Cuts, |f| f.cuts as f64, true),
    ];
    let mut best: Option<(f64, SuggestReason)> = None;
    for (kind, get, lower) in figures {
        let value = get(own);
        let other = others.iter().map(|o| get(o)).fold(
            if lower {
                f64::INFINITY
            } else {
                f64::NEG_INFINITY
            },
            |a, b| {
                if lower { a.min(b) } else { a.max(b) }
            },
        );
        let lead = if lower { other - value } else { value - other };
        if lead <= EPS {
            continue;
        }
        let relative = lead / value.abs().max(other.abs()).max(EPS);
        if best.as_ref().is_none_or(|(r, _)| relative > *r + EPS) {
            best = Some((relative, SuggestReason { kind, value, other }));
        }
    }
    best.map(|(_, r)| r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn figures(paper: u64, forms: u32, utilization: f64) -> SuggestFigures {
        SuggestFigures {
            paper,
            forms,
            utilization,
            ..SuggestFigures::default()
        }
    }

    #[test]
    fn the_reason_is_the_clearest_lead() {
        let a = figures(1000, 8, 0.8);
        let b = figures(1100, 4, 0.7);
        // a: 9 % less paper, 14 % better use; b: half the forms.
        let r = reason(&a, &[&b]).unwrap();
        assert_eq!(r.kind, ReasonKind::Utilization);
        assert!((r.value - 0.8).abs() < 1e-9 && (r.other - 0.7).abs() < 1e-9);
        assert_eq!(reason(&b, &[&a]).unwrap().kind, ReasonKind::Forms);
        // Better in nothing: no figure; alone: the only one.
        assert_eq!(reason(&b, &[&b]), None);
        assert_eq!(reason(&a, &[]).unwrap().kind, ReasonKind::Only);
        // An equal lead goes to the earlier figure.
        // 10 % less paper and 10 % fewer forms.
        let c = figures(900, 9, 0.8);
        let d = figures(1000, 10, 0.8);
        assert_eq!(reason(&c, &[&d]).unwrap().kind, ReasonKind::Paper);
    }

    fn scheme(pages: u32, folds: &[FoldPosition]) -> FoldScheme {
        use spork_model::marks::{Fold, FoldAxis, FoldDirection, FoldPart};
        FoldScheme {
            id: AssetId::new("fold.test").expect("id"),
            name: String::new(),
            pages,
            grid: Grid::default(),
            folds: folds
                .iter()
                .map(|&at| Fold {
                    axis: FoldAxis::V,
                    at,
                    direction: FoldDirection::Over,
                    which: FoldPart::Second,
                })
                .collect(),
            panels: Vec::new(),
            spine_fold_index: None,
            jdf_name: None,
        }
    }

    #[test]
    fn signatures_take_schemes_of_four_page_multiples_folded_in_the_middle() {
        use spork_model::common::{LayoutId, PartId};
        use spork_model::suggest::FolderLimits;
        let mut request = SuggestRequest::new(
            PartId(uuid::Uuid::from_u128(1)),
            LayoutId(uuid::Uuid::from_u128(2)),
        );
        let half = FoldPosition::Fraction { value: 0.5 };
        let third = FoldPosition::Fraction { value: 1.0 / 3.0 };
        let at = FoldPosition::Absolute {
            offset: Length::mm(100.0),
        };
        let ok = |s: &FoldScheme, four, r: &SuggestRequest| signature_scheme(s, four, r);
        assert!(ok(&scheme(8, &[half, half]), false, &request));
        // Six pages fold into no booklet, even folded in the middle.
        assert!(!ok(&scheme(6, &[half, half]), false, &request));
        assert!(!ok(&scheme(2, &[]), false, &request));
        // Folds off the middle or at a fixed distance make panels, not signatures.
        assert!(!ok(&scheme(8, &[half, third]), false, &request));
        assert!(!ok(&scheme(8, &[half, at]), false, &request));
        // A cover of single pages takes 4-page schemes only.
        assert!(ok(&scheme(4, &[half]), true, &request));
        assert!(!ok(&scheme(8, &[half, half]), true, &request));
        // The folding machine limits the folds.
        request.folder = Some(FolderLimits {
            max_sheet: Size::new(Length::mm(1000.0), Length::mm(1000.0)),
            max_folds: 1,
        });
        assert!(ok(&scheme(4, &[half]), false, &request));
        assert!(!ok(&scheme(8, &[half, half]), false, &request));
    }

    #[test]
    fn the_index_counts_from_the_best() {
        assert_eq!(index(2.0, 2.0), 100);
        assert_eq!(index(2.5, 2.0), 125);
        assert_eq!(index(2.001, 2.0), 100);
        assert_eq!(index(0.0, 0.0), 100);
    }
}
