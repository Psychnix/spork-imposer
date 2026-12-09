// SPDX-License-Identifier: GPL-3.0-or-later

//! Layout suggestions and the cost model (plan 5.14, spec `engine-planung`).
//!
//! The expected figures follow from the job: an A5 booklet of 32 pages in eight-page
//! signatures needs four 32 × 45 sheets; 5,000 copies plus the press's waste (100 + 2 %) give
//! a run of 5,200 per sheet.

mod common;

use std::sync::Arc;

use common::{TestJob, id, layout_id, page_id, part_id};
use spork_engine::suggest::{apply, suggest};
use spork_engine::{Input, MonoMeasure};
use spork_geom::{Insets, Length, Size};
use spork_library::Library;
use spork_model::common::{Axis, Count, Grain, Grid, MarkId, SideLay};
use spork_model::job::{
    Binding, ColorIntent, CoverSource, CoverSpec, PageKind, PartKind, ProductKind,
};
use spork_model::layout::{
    BackPattern, BlankSlots, BlockAlignment, BlockContent, Collect, CreepMethod, CreepSettings,
    DuplexOffset, Generator, GutterSet, Pattern, PlanWeights, PlateSetup, SheetSetup,
    SheetSizeSpec, SignaturePlan, SlotRotation, Spacing, StackOrder, StripCellParams, WorkStyle,
};
use spork_model::library::SheetFormat;
use spork_model::marks::{MarkDefRef, MarkInstance};
use spork_model::suggest::{
    CostBasis, CostWeights, FolderLimits, ReasonKind, SuggestFigures, SuggestRequest,
    SuggestStatus, Suggestion, Suggestions,
};
use spork_model::{Asset, AssetId, AssetKind, AssetRef, IssueCode, PartId, Severity};

fn aid(s: &str) -> AssetId {
    AssetId::new(s).expect("id")
}

fn asset(kind: AssetKind, id: &str) -> Asset {
    Library::builtin()
        .get(&AssetRef::new(kind, aid(id)))
        .unwrap_or_else(|| panic!("{id}"))
        .clone()
}

/// Puts built-in presses, sheet formats and fold schemes into the job's library.
fn library(t: &mut TestJob, presses: &[&str], sheets: &[&str], folds: &[&str]) {
    let kinds = [
        (AssetKind::Press, presses),
        (AssetKind::SheetFormat, sheets),
        (AssetKind::FoldScheme, folds),
    ];
    for (kind, ids) in kinds {
        for id in ids {
            t.library.insert(asset(kind, id));
        }
    }
}

/// Puts the built-in marks into the job's library and the standard set onto the job.
fn standard_marks(t: &mut TestJob) {
    let lib = Library::builtin();
    for kind in [AssetKind::MarkDef, AssetKind::MarkSet] {
        for a in lib.list(kind) {
            t.library.insert(a.doc.clone());
        }
    }
    t.job.mark_sets.push(aid("markset.standard"));
}

fn paper(t: &mut TestJob, id: &str, price: Option<f64>) -> AssetId {
    let Asset::Paper(mut p) = asset(AssetKind::Paper, id) else {
        unreachable!()
    };
    p.price_per_1000 = price;
    let id = p.id.clone();
    t.library.insert(Asset::Paper(p));
    id
}

fn run(t: &TestJob, request: &SuggestRequest) -> Suggestions {
    suggest(
        &Input {
            job: &t.job,
            sources: &t.sources,
            library: &t.library,
            context: &t.context,
            measure: Arc::new(MonoMeasure),
            mark_files: &t.mark_files,
            records: None,
        },
        request,
    )
}

fn request() -> SuggestRequest {
    SuggestRequest::new(part_id(), layout_id(9))
}

/// Press, sheet in mm, orientation, generator and work style of a suggestion.
fn describe(s: &Suggestion) -> String {
    let l = &s.layout;
    let size = match l.sheet.sheet_size {
        SheetSizeSpec::Fixed { size } => format!(
            "{:.0}x{:.0}",
            size.w.to_pt() / Length::mm(1.0).to_pt(),
            size.h.to_pt() / Length::mm(1.0).to_pt()
        ),
        SheetSizeSpec::FromLayout { .. } => "auto".into(),
    };
    let generator = match &l.generator {
        Generator::Signature { scheme, n_up, .. } => {
            let Grid { cols, rows } = n_up;
            format!("{scheme} {cols}x{rows}")
        }
        Generator::StepRepeat { .. } => "step".into(),
        other => format!("{other:?}"),
    };
    format!(
        "{} {size} {:?} {generator} {:?}",
        l.sheet.press.as_ref().map_or("-", AssetId::as_str),
        l.sheet.orientation,
        l.sheet.work_style
    )
}

fn described(s: &Suggestions) -> Vec<String> {
    s.list.iter().map(describe).collect()
}

fn reasons(s: &Suggestions) -> Vec<ReasonKind> {
    s.list.iter().map(|x| x.reason.kind).collect()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * a.abs().max(b.abs()).max(1.0)
}

const FOLDS: [&str; 9] = [
    "fold.cross-16",
    "fold.cross-32",
    "fold.cross-8",
    "fold.gate-8",
    "fold.roll-6",
    "fold.roll-8",
    "fold.single-4",
    "fold.zigzag-6",
    "fold.zigzag-8",
];

/// A saddle-stitched A5 booklet of `pages` pages with 3 mm bleed, 5,000 copies, printed 4/4 on
/// the 52 × 74 offset press, sheets 50 × 70, 52 × 74 and 32 × 45, every built-in fold scheme,
/// long-grain coated paper without a price.
fn booklet(pages: usize) -> (TestJob, SuggestRequest) {
    let mut t = TestJob::new(pages, (148.0, 210.0), 3.0)
        .binding(Binding::SaddleStitch { lip: Length::ZERO })
        .quantity(5000);
    t.job.products[0].parts[0].colors = Some(ColorIntent { front: 4, back: 4 });
    library(
        &mut t,
        &["press.offset-52x74"],
        &["sheet.50x70", "sheet.52x74", "sheet.32x45"],
        &FOLDS,
    );
    let mut r = request();
    r.paper = Some(paper(&mut t, "paper.coated-135", None));
    (t, r)
}

/// Money on the 52 × 74 offset press: 18 a plate, 45 a form, 0.01 an impression.
fn offset_money(f: &SuggestFigures, per_m2: f64, per_folded_sheet: f64, per_cut: f64) -> f64 {
    f.paper_area * per_m2
        + f64::from(f.plates) * 18.0
        + f64::from(f.forms) * 45.0
        + f.impressions as f64 * 0.01
        + f.folded_sheets as f64 * per_folded_sheet
        + f.cuts as f64 * per_cut
}

const CROSS_8: &str = "press.offset-52x74 320x450 Portrait fold.cross-8 1x1 WorkAndBack";
const SINGLE_4_TWICE: &str = "press.offset-52x74 320x450 Portrait fold.single-4 1x2 WorkAndBack";
const SINGLE_4_TUMBLED: &str =
    "press.offset-52x74 320x450 Portrait fold.single-4 1x1 WorkAndTumble";

#[test]
fn a_booklet_gets_eight_page_signatures_on_the_small_sheet_first() {
    let (t, mut r) = booklet(32);
    r.costs.paper_per_m2 = Some(0.12);
    r.costs.per_folded_sheet = Some(0.004);
    r.costs.per_cut = Some(0.5);
    let out = run(&t, &r);
    assert_eq!(out.status, SuggestStatus::Ok);
    assert_eq!(out.basis, CostBasis::Money);
    // 1 press × 3 sheets × 2 orientations × 4 schemes × 4 signatures per sheet × 3 work
    // styles: gate, roll and zigzag folds do not fold in the middle and make no signatures.
    assert_eq!(out.candidates, 288);
    assert_eq!(out.valid, 12);
    assert_eq!(described(&out), [CROSS_8, SINGLE_4_TWICE, SINGLE_4_TUMBLED]);

    // Four eight-page signatures, each on its own sheet printed work and back.
    let f = out.list[0].figures;
    assert_eq!(
        (f.sheets, f.paper, f.forms, f.plates, f.impressions),
        (4, 4 * 5200, 8, 4 * 8, 2 * 4 * 5200)
    );
    assert!(close(f.paper_area, 4.0 * 5200.0 * 0.32 * 0.45));
    assert!(!f.plates_estimated);
    // 5,000 copies of each sheet give one folded sheet each, folded twice.
    assert_eq!((f.folded_sheets, f.fold_steps), (4 * 5000, 4 * 5000 * 2));
    // Four cuts around the signature on every form, 11 lifts of at most 500 sheets.
    assert_eq!(f.cuts, 4 * 4 * 11);
    assert_eq!((f.signatures, f.blank_pages), (4, 0));
    // Two A5 spreads with bleed of 320 × 450.
    assert!(close(f.utilization, 4.0 * 148.0 * 210.0 / (320.0 * 450.0)));

    // Two four-page signatures a sheet: the same paper and forms, twice the folded sheets.
    let g = out.list[1].figures;
    assert_eq!(
        (g.paper, g.forms, g.folded_sheets),
        (f.paper, f.forms, 8 * 5000)
    );
    // Tumbled: eight sheets of 2,500 copies, each with its own waste.
    let h = out.list[2].figures;
    assert_eq!(
        (h.sheets, h.paper, h.forms, h.impressions),
        (8, 8 * 2650, 8, 2 * 8 * 2650)
    );
    // Each tumbled sheet gives its signature twice.
    assert_eq!(h.folded_sheets, 8 * 5000);

    for s in &out.list {
        let money = offset_money(&s.figures, 0.12, 0.004, 0.5);
        assert!(close(s.cost.expect("money"), money), "{}", describe(s));
        assert!(close(s.score, money));
    }
    let indices: Vec<u32> = out.list.iter().map(|s| s.index).collect();
    let first = out.list[0].score;
    let expected: Vec<u32> = out
        .list
        .iter()
        .map(|s| (100.0 * s.score / first).round() as u32)
        .collect();
    assert_eq!(indices, expected);
    assert_eq!(indices[0], 100);
    assert!(indices[1] > 100);

    // Half the folded sheets of the others; they differ from it in the scheme.
    assert_eq!(
        reasons(&out),
        [
            ReasonKind::Folds,
            ReasonKind::OtherScheme,
            ReasonKind::OtherScheme
        ]
    );
    assert_eq!(
        (out.list[0].reason.value, out.list[0].reason.other),
        (20_000.0, 40_000.0)
    );

    // Saddle stitching inserts the signatures; the layout is named after the part.
    let l = &out.list[0].layout;
    assert_eq!(l.id, layout_id(9));
    assert_eq!(l.name, "Inhalt");
    assert_eq!(l.parts, [part_id()]);
    assert_eq!(l.sheet.paper, r.paper);
    assert_eq!(out.list[0].sheet_format, Some(aid("sheet.32x45")));
    let Generator::Signature {
        collect,
        signature_plan,
        ..
    } = &l.generator
    else {
        panic!("{:?}", l.generator)
    };
    assert_eq!(*collect, Collect::Inserting);
    // The smaller allowed scheme may close a gap.
    assert_eq!(signature_plan.schemes(), [aid("fold.single-4")]);
}

#[test]
fn without_prices_the_cost_is_in_points() {
    let (t, r) = booklet(32);
    let out = run(&t, &r);
    assert_eq!(out.basis, CostBasis::Points);
    assert_eq!(described(&out), [CROSS_8, SINGLE_4_TWICE, SINGLE_4_TUMBLED]);
    assert!(out.list.iter().all(|s| s.cost.is_none()));
    // The first has the least of all six parts of the cost: one point each.
    let best = out.list[0].figures;
    assert!(close(out.list[0].score, 6.0));
    let part = |q: f64, b: f64| (q + 1.0) / (b + 1.0);
    for s in &out.list {
        let f = s.figures;
        let points = part(f.paper_area, best.paper_area)
            + part(f64::from(f.plates), f64::from(best.plates))
            + part(f64::from(f.forms), f64::from(best.forms))
            + part(f.impressions as f64, best.impressions as f64)
            + part(f.folded_sheets as f64, best.folded_sheets as f64)
            + part(f.cuts as f64, best.cuts as f64);
        assert!(close(s.score, points), "{}", describe(s));
        assert_eq!(s.index, (100.0 * points / 6.0).round() as u32);
    }

    // A weight of 0 leaves a part out: without folds and cuts the two-up signatures cost as
    // much as the eight-page ones.
    let mut light = r.clone();
    light.costs.weights.folds = 0.0;
    light.costs.weights.cuts = 0.0;
    let out = run(&t, &light);
    assert!(close(out.list[0].score, 4.0));
    assert!(close(out.list[1].score, 4.0));
    assert_eq!(out.list[1].index, 100);
}

#[test]
fn the_cost_basis_needs_prices_for_paper_and_every_press() {
    let (mut t, r) = booklet(32);
    // A paper price per 1,000 sheets counts the sheets.
    paper(&mut t, "paper.coated-135", Some(80.0));
    let out = run(&t, &r);
    assert_eq!(out.basis, CostBasis::Money);
    let f = out.list[0].figures;
    let money = f.paper as f64 * 0.08
        + f64::from(f.plates) * 18.0
        + f64::from(f.forms) * 45.0
        + f.impressions as f64 * 0.01;
    assert!(close(out.list[0].cost.expect("money"), money));
    // A priced part with weight 0 costs nothing.
    let mut cutless = r.clone();
    cutless.costs.per_cut = Some(0.5);
    cutless.costs.weights.cuts = 0.0;
    let out = run(&t, &cutless);
    assert!(close(out.list[0].cost.expect("money"), money));

    // A second press without costs: points for every candidate.
    let Asset::Press(mut free) = asset(AssetKind::Press, "press.offset-50x70") else {
        unreachable!()
    };
    free.costs.setup_per_form = 0.0;
    free.costs.per_plate = 0.0;
    free.costs.per_impression = 0.0;
    t.library.insert(Asset::Press(free));
    let out = run(&t, &r);
    assert_eq!(out.basis, CostBasis::Points);
    // Restricted to the press with costs, money again.
    let mut priced = r.clone();
    priced.presses = vec![aid("press.offset-52x74")];
    assert_eq!(run(&t, &priced).basis, CostBasis::Money);
}

#[test]
fn one_press_sheet_scheme_and_work_style_give_one_suggestion() {
    let (t, mut r) = booklet(32);
    r.sheets = vec![aid("sheet.32x45")];
    r.folds = vec![aid("fold.single-4")];
    r.work_styles = vec![WorkStyle::WorkAndBack];
    let out = run(&t, &r);
    // 2 orientations × 4 signatures per sheet. Upright, one or two folded sheets fit on the
    // sheet; across, the spine would run against the grain.
    assert_eq!((out.candidates, out.valid), (8, 2));
    assert_eq!(described(&out), [SINGLE_4_TWICE]);
    assert_eq!(reasons(&out), [ReasonKind::Only]);
}

#[test]
fn folding_against_the_grain_needs_consent() {
    let (t, mut r) = booklet(32);
    r.sheets = vec![aid("sheet.50x70")];
    r.folds = vec![aid("fold.cross-16")];
    // A 16-page signature of A5 (592 × 420) fits 50 × 70 only across, where the long grain
    // runs across the spine.
    let out = run(&t, &r);
    assert_eq!(out.status, SuggestStatus::NoneValid);
    assert_eq!((out.candidates, out.valid), (24, 0));
    assert!(out.list.is_empty());

    r.against_grain = true;
    let out = run(&t, &r);
    assert_eq!(out.status, SuggestStatus::Ok);
    assert_eq!(
        described(&out),
        ["press.offset-52x74 500x700 Landscape fold.cross-16 1x1 WorkAndBack"]
    );
    let f = out.list[0].figures;
    assert_eq!(
        (f.sheets, f.paper, f.folded_sheets, f.fold_steps),
        (2, 2 * 5200, 2 * 5000, 2 * 5000 * 3)
    );
}

#[test]
fn the_folding_machine_limits_sheets_and_folds() {
    let (t, mut r) = booklet(32);
    // Folded sheets up to 320 × 230: four-page signatures (296 × 210) only.
    r.folder = Some(FolderLimits {
        max_sheet: Size::new(Length::mm(320.0), Length::mm(230.0)),
        max_folds: 4,
    });
    let out = run(&t, &r);
    assert_eq!((out.candidates, out.valid), (288, 9));
    let single = |out: &Suggestions| {
        out.list
            .iter()
            .all(|s| describe(s).contains("fold.single-4"))
    };
    assert!(single(&out), "{:?}", described(&out));
    assert_eq!(described(&out)[0], SINGLE_4_TWICE);
    // The best is better in no single figure.
    assert_eq!(out.list[0].reason.kind, ReasonKind::Overall);

    // One fold: schemes with more are no candidates.
    r.folder = Some(FolderLimits {
        max_sheet: Size::new(Length::mm(1000.0), Length::mm(1000.0)),
        max_folds: 1,
    });
    let one = run(&t, &r);
    assert_eq!((one.candidates, one.valid), (72, 9));
    assert!(single(&one));
    assert_eq!(described(&one), described(&out));
}

/// The folding machine takes the whole signature sheet, with the margins of the base layout's
/// cells: two A5 pages with 3 mm at head, foot and face make 302 × 216 mm.
#[test]
fn the_folding_machine_takes_signatures_with_their_margins() {
    let (t, mut r) = booklet(32);
    let limit = |w: f64, h: f64| FolderLimits {
        max_sheet: Size::new(Length::mm(w), Length::mm(h)),
        max_folds: 4,
    };
    // Without margins 296 × 210 passes 300 × 215.
    r.folder = Some(limit(300.0, 215.0));
    assert!(run(&t, &r).valid > 0);

    let generator = Generator::Signature {
        scheme: aid("fold.single-4"),
        n_up: Grid::default(),
        block_content: BlockContent::Successive,
        collect: Collect::Inserting,
        sheets_per_section: Count::Auto,
        signature_plan: SignaturePlan::default(),
        blanks: Default::default(),
        cell: StripCellParams {
            trim_head: Length::mm(3.0),
            trim_foot: Length::mm(3.0),
            trim_face: Length::mm(3.0),
            ..StripCellParams::default()
        },
    };
    let t = t.layout(generator, (320.0, 450.0), WorkStyle::WorkAndBack);
    let out = run(&t, &r);
    assert_eq!((out.valid, out.status), (0, SuggestStatus::NoneValid));
    // 302 × 216 fits 310 × 220, turned too.
    r.folder = Some(limit(220.0, 310.0));
    let out = run(&t, &r);
    assert!(out.valid > 0);
    assert!(
        out.list
            .iter()
            .all(|s| describe(s).contains("fold.single-4")),
        "{:?}",
        described(&out)
    );
}

/// Sections of two four-page sheets: two of them can stand side by side on one sheet. The
/// folding machine takes each sheet on its own, and each counts as a folded sheet.
#[test]
fn the_sheets_of_a_section_fold_one_by_one() {
    let (t, mut r) = booklet(32);
    r.folds = vec![aid("fold.single-4")];
    let generator = Generator::Signature {
        scheme: aid("fold.single-4"),
        n_up: Grid::default(),
        block_content: BlockContent::Successive,
        collect: Collect::Inserting,
        sheets_per_section: Count::Fixed(2),
        signature_plan: SignaturePlan::default(),
        blanks: Default::default(),
        cell: StripCellParams {
            trim_head: Length::mm(3.0),
            trim_foot: Length::mm(3.0),
            trim_face: Length::mm(3.0),
            ..StripCellParams::default()
        },
    };
    let t = t.layout(generator, (320.0, 450.0), WorkStyle::WorkAndBack);
    let free = run(&t, &r);
    assert!(free.valid > 0);
    assert!(
        free.list
            .iter()
            .any(|s| !describe(s).ends_with("1x1 WorkAndBack")),
        "{:?}",
        described(&free)
    );
    // 32 pages on four-page sheets: eight folded sheets a copy, however they stand.
    for s in &free.list {
        assert_eq!(s.figures.folded_sheets, 8 * 5000, "{}", describe(s));
    }
    // Each sheet with its margins, 302 × 216 mm, fits 220 × 310: no candidate drops.
    r.folder = Some(FolderLimits {
        max_sheet: Size::new(Length::mm(220.0), Length::mm(310.0)),
        max_folds: 4,
    });
    let limited = run(&t, &r);
    assert_eq!(limited.valid, free.valid);
    assert_eq!(described(&limited), described(&free));
}

#[test]
fn marks_that_leave_the_printable_area_drop_a_suggestion() {
    let (t, r) = booklet(32);
    let plain = run(&t, &r);
    let tumbled = plain.list[2].clone();
    assert_eq!(describe(&tumbled), SINGLE_4_TUMBLED);

    let mut marked = booklet(32).0;
    standard_marks(&mut marked);
    let out = run(&marked, &r);
    // Planning passes the same candidates; the tumbled sheet loses marks and gives way to the
    // next sheet format.
    assert_eq!(out.valid, plain.valid);
    assert_eq!(
        described(&out),
        [
            CROSS_8,
            SINGLE_4_TWICE,
            "press.offset-52x74 500x700 Portrait fold.cross-8 1x1 WorkAndBack"
        ]
    );
    // Another eight-page suggestion folds as little: the first wins as a whole.
    assert_eq!(
        reasons(&out),
        [
            ReasonKind::Overall,
            ReasonKind::OtherScheme,
            ReasonKind::OtherSheet
        ]
    );
    apply(&mut marked.job, &tumbled);
    let p = marked.plan();
    let clipped = (0..p.len()).any(|i| {
        p.sheet(i)
            .is_some_and(|(_, issues)| issues.iter().any(|i| i.code == IssueCode::MarkClipped))
    });
    assert!(clipped);
}

/// A flat A6 card of `pages` pages, 10,000 copies, on the SRA3 digital press with paper at
/// 0.12 a square metre.
fn card(pages: usize, back: u8) -> (TestJob, SuggestRequest) {
    let mut t = TestJob::new(pages, (105.0, 148.0), 3.0).quantity(10_000);
    t.job.products[0].kind = ProductKind::Flat;
    t.job.products[0].parts[0].colors = Some(ColorIntent { front: 4, back });
    library(&mut t, &["press.digital-32x45"], &["sheet.32x45"], &[]);
    let mut r = request();
    r.paper = Some(paper(&mut t, "paper.coated-135", None));
    r.costs.paper_per_m2 = Some(0.12);
    (t, r)
}

/// A part with a variable-data layout gets no suggestion: applying one would replace the
/// layout and drop the binding to the records (spec `engine-planung` 2).
#[test]
fn parts_with_variable_data_get_none() {
    let (t, r) = card(1, 0);
    let generator = Generator::CutStack {
        rows: 2,
        cols: 2,
        slot_size: Size::new(Length::mm(105.0), Length::mm(148.0)),
        stack_order: StackOrder::RowMajor,
        max_stack: None,
        blank_slots: BlankSlots::AtEnd,
        duplex: false,
        copies: 1,
        items_per_slot: 1,
        sequential_lanes: 0,
        lane_axis: Axis::Rows,
    };
    let mut t = t.layout(generator, (320.0, 450.0), WorkStyle::Simplex);
    assert_eq!(run(&t, &r).status, SuggestStatus::Ok);
    t.last_layout().variable_data = true;
    let out = run(&t, &r);
    assert_eq!(out.status, SuggestStatus::Unsupported);
    assert_eq!((out.candidates, out.valid, out.list.len()), (0, 0, 0));
}

#[test]
fn flat_products_are_stepped_and_repeated() {
    let (t, r) = card(2, 4);
    let out = run(&t, &r);
    assert_eq!(out.basis, CostBasis::Money);
    // 2 orientations × 3 work styles.
    assert_eq!((out.candidates, out.valid), (6, 6));
    // Eight turned cards a side (2 × 148 + 6 by 4 × 105 + 18 within 312 × 442). Every work
    // style gives eight cards a sheet; turning needs one form.
    assert_eq!(
        described(&out),
        [
            "press.digital-32x45 320x450 Portrait step WorkAndTurn",
            "press.digital-32x45 320x450 Portrait step WorkAndTumble",
            "press.digital-32x45 320x450 Portrait step WorkAndBack",
        ]
    );
    let f = out.list[0].figures;
    // 1,250 sheets plus 5 and 1 % waste; no plates on a digital press.
    assert_eq!(
        (f.paper, f.forms, f.plates, f.impressions),
        (1268, 1, 0, 2536)
    );
    assert!(close(f.utilization, 8.0 * 105.0 * 148.0 / (320.0 * 450.0)));
    assert_eq!((f.folded_sheets, f.fold_steps), (0, 0));
    assert!(close(
        out.list[0].cost.expect("money"),
        1268.0 * 0.32 * 0.45 * 0.12 + 2536.0 * 0.04
    ));
    assert!(out.list.iter().all(|s| s.index == 100));
    assert_eq!(
        reasons(&out),
        [
            ReasonKind::Overall,
            ReasonKind::OtherWorkStyle,
            ReasonKind::OtherWorkStyle
        ]
    );
    let Generator::StepRepeat {
        rows,
        cols,
        slot_size,
        rotation,
        spacing,
        front,
        back,
        ..
    } = &out.list[0].layout.generator
    else {
        panic!()
    };
    assert_eq!((*rows, *cols), (Count::Auto, Count::Auto));
    assert!(close(slot_size.w.to_pt(), Length::mm(105.0).to_pt()));
    assert!(close(slot_size.h.to_pt(), Length::mm(148.0).to_pt()));
    assert_eq!(*rotation, SlotRotation::AutoBest);
    // Twice the bleed between the cards.
    let Spacing::Gutters { h, v } = spacing else {
        panic!("{spacing:?}")
    };
    assert!(close(h.to_pt(), Length::mm(6.0).to_pt()) && close(v.to_pt(), h.to_pt()));
    assert_eq!(
        (front, back),
        (&Pattern::SamePage, &BackPattern::DuplexPairs)
    );

    // Two pages printed on the front only: two one-sided cards.
    let (t, r) = card(2, 0);
    let out = run(&t, &r);
    assert_eq!(out.candidates, 2);
    assert!(
        out.list
            .iter()
            .all(|s| s.layout.sheet.work_style == WorkStyle::Simplex)
    );

    // One page printed on the front only: one-sided, nothing behind.
    let (t, r) = card(1, 0);
    let out = run(&t, &r);
    assert_eq!((out.candidates, out.list.len()), (2, 1));
    assert_eq!(out.list[0].layout.sheet.work_style, WorkStyle::Simplex);
    assert_eq!(out.list[0].figures.impressions, 1268);
    let Generator::StepRepeat { back, .. } = &out.list[0].layout.generator else {
        panic!()
    };
    assert_eq!(back, &BackPattern::None);
}

#[test]
fn folded_products_count_their_folds() {
    // An open roll-fold leaflet of 297 × 210, front and back, 20,000 copies.
    let mut t = TestJob::new(2, (297.0, 210.0), 3.0).quantity(20_000);
    t.job.products[0].kind = ProductKind::Folded {
        fold: aid("fold.roll-6"),
    };
    t.job.products[0].parts[0].colors = Some(ColorIntent { front: 4, back: 1 });
    library(
        &mut t,
        &["press.offset-52x74"],
        &["sheet.50x70", "sheet.52x74"],
        &FOLDS,
    );
    let mut r = request();
    r.paper = Some(paper(&mut t, "paper.coated-135", None));
    let out = run(&t, &r);
    assert_eq!(out.basis, CostBasis::Points);
    // Four leaflets turned on 50 × 70 (2 × 210 + 6 by 2 × 297 + 6), turning: two fronts and
    // two backs on one form, its plates for the more colourful side.
    assert_eq!(
        described(&out)[0],
        "press.offset-52x74 500x700 Portrait step WorkAndTurn"
    );
    let f = out.list[0].figures;
    assert_eq!(
        (f.paper, f.forms, f.plates, f.impressions),
        (5200, 1, 4, 10_400)
    );
    // Every leaflet is folded twice.
    assert_eq!((f.folded_sheets, f.fold_steps), (20_000, 40_000));

    // A folding machine with one fold cannot fold it.
    r.folder = Some(FolderLimits {
        max_sheet: Size::new(Length::mm(500.0), Length::mm(700.0)),
        max_folds: 1,
    });
    let out = run(&t, &r);
    assert_eq!(out.status, SuggestStatus::NoneValid);
    assert_eq!(out.candidates, 0);
    // Nor one whose largest sheet is smaller than the open leaflet.
    r.folder = Some(FolderLimits {
        max_sheet: Size::new(Length::mm(280.0), Length::mm(200.0)),
        max_folds: 2,
    });
    assert_eq!(run(&t, &r).candidates, 0);
    r.folder = Some(FolderLimits {
        max_sheet: Size::new(Length::mm(210.0), Length::mm(297.0)),
        max_folds: 2,
    });
    assert_eq!(run(&t, &r).candidates, 12);
}

#[test]
fn a_cover_of_single_pages_takes_four_page_signatures() {
    let (mut t, r) = booklet(4);
    let part = &mut t.job.products[0].parts[0];
    part.kind = PartKind::Cover;
    part.cover = Some(CoverSpec {
        source: CoverSource::SinglePages,
        flaps: None,
    });
    let out = run(&t, &r);
    assert_eq!(out.status, SuggestStatus::Ok);
    // 3 sheets × 2 orientations × 1 scheme × 4 × 3 work styles.
    assert_eq!(out.candidates, 72);
    assert!(
        out.list
            .iter()
            .all(|s| describe(s).contains("fold.single-4"))
    );
}

#[test]
fn bindings_without_signatures_and_unknown_parts_get_none() {
    let (mut t, r) = booklet(32);
    t.job.products[0].binding = Binding::Spiral {
        hole_margin: Length::mm(8.0),
    };
    let out = run(&t, &r);
    assert_eq!(out.status, SuggestStatus::Unsupported);
    assert_eq!((out.candidates, out.valid, out.list.len()), (0, 0, 0));

    let (t, mut r) = booklet(32);
    r.part = PartId(id(77));
    assert_eq!(run(&t, &r).status, SuggestStatus::UnknownPart);
}

#[test]
fn the_base_layout_lends_its_settings() {
    let (t, mut r) = booklet(32);
    let generator = Generator::Signature {
        scheme: aid("fold.cross-8"),
        n_up: Grid::default(),
        block_content: BlockContent::Successive,
        collect: Collect::Gathering,
        sheets_per_section: Count::Auto,
        signature_plan: SignaturePlan::Auto {
            schemes: Vec::new(),
            small: Default::default(),
            weights: PlanWeights {
                blanks: 3,
                ..PlanWeights::default()
            },
        },
        blanks: Default::default(),
        cell: Default::default(),
    };
    let mut t = t.layout(generator, (320.0, 450.0), WorkStyle::WorkAndBack);
    library(&mut t, &["press.offset-50x70"], &[], &[]);
    t.library.insert(asset(AssetKind::MarkDef, "mark.crop"));
    let base = t.last_layout();
    base.name = "Basis".into();
    base.sheet.press = Some(aid("press.offset-52x74"));
    base.sheet.plate = Some(PlateSetup {
        size: Size::new(Length::mm(530.0), Length::mm(750.0)),
        sheet_offset: Length::mm(5.0),
    });
    base.sheet.gripper = Length::mm(11.0);
    base.sheet.non_printable = Some(Insets::uniform(Length::mm(2.0)));
    base.sheet.back_registration = Some(DuplexOffset {
        dx: Length::mm(0.2),
        dy: Length::mm(-0.1),
        rotation: 0.0,
        scale_x: 1.0,
        scale_y: 1.0,
        shear: 0.0,
    });
    base.marks.push(MarkInstance {
        id: MarkId(id(600)),
        def: MarkDefRef::Library {
            id: aid("mark.crop"),
        },
        enabled: true,
        overrides: serde_json::Map::new(),
        piece: 1,
    });
    base.gutters = GutterSet {
        between_columns: Length::mm(4.0),
        between_rows: Length::mm(2.0),
    };
    base.creep = CreepSettings {
        method: CreepMethod::Scale,
        ..CreepSettings::default()
    };
    base.alignment = BlockAlignment::Gripper;
    base.sheet.side_lay = SideLay::Right;
    let base = base.clone();

    r.top = 12;
    let out = run(&t, &r);
    let presses: Vec<_> = out
        .list
        .iter()
        .filter_map(|s| s.layout.sheet.press.clone())
        .collect();
    assert!(presses.contains(&aid("press.offset-52x74")), "{presses:?}");
    assert!(presses.contains(&aid("press.offset-50x70")), "{presses:?}");
    let plain = SheetSetup::default();
    for s in &out.list {
        let l = &s.layout;
        assert_eq!(l.name, "Basis");
        assert_eq!(
            (&l.marks, l.gutters, &l.creep, l.alignment),
            (&base.marks, base.gutters, &base.creep, base.alignment)
        );
        let Generator::Signature {
            collect,
            signature_plan,
            ..
        } = &l.generator
        else {
            panic!()
        };
        // Gathering from the base, though the product is saddle-stitched.
        assert_eq!(*collect, Collect::Gathering);
        let SignaturePlan::Auto { weights, .. } = signature_plan else {
            panic!()
        };
        assert_eq!(weights.blanks, 3);
        let sheet = &l.sheet;
        assert_eq!(sheet.side_lay, SideLay::Right);
        // Plate, gripper, margins and registration belong to the base's press.
        let own = (
            sheet.plate,
            sheet.gripper,
            sheet.non_printable,
            sheet.back_registration,
        );
        if sheet.press == base.sheet.press {
            assert_eq!(
                own,
                (
                    base.sheet.plate,
                    base.sheet.gripper,
                    base.sheet.non_printable,
                    base.sheet.back_registration
                )
            );
        } else {
            assert_eq!(
                own,
                (
                    plain.plate,
                    plain.gripper,
                    plain.non_printable,
                    plain.back_registration
                )
            );
        }
    }
}

#[test]
fn a_template_layout_leaves_only_sheet_and_scheme_open() {
    let (mut t, r) = booklet(32);
    library(&mut t, &["press.offset-50x70"], &[], &[]);
    let mut template = spork_model::Layout::new(
        layout_id(5),
        "Vorlage",
        Generator::Signature {
            scheme: aid("fold.cross-8"),
            n_up: Grid::default(),
            block_content: BlockContent::Successive,
            collect: Collect::Inserting,
            sheets_per_section: Count::Auto,
            signature_plan: SignaturePlan::default(),
            blanks: Default::default(),
            cell: Default::default(),
        },
    );
    template.sheet.press = Some(aid("press.offset-50x70"));
    template.sheet.paper = r.paper.clone();
    template.sheet.work_style = WorkStyle::WorkAndTumble;
    let mut within = SuggestRequest::new(part_id(), layout_id(9)).within(&template);
    within.top = 12;
    let out = run(&t, &within);
    assert_eq!(out.status, SuggestStatus::Ok);
    for s in &out.list {
        assert_eq!(s.layout.sheet.press, template.sheet.press);
        assert_eq!(s.layout.sheet.paper, template.sheet.paper);
        assert_eq!(s.layout.sheet.work_style, WorkStyle::WorkAndTumble);
    }
    // Several sheets or schemes remain to choose from.
    assert!(out.list.len() > 1, "{:?}", described(&out));
}

#[test]
fn applying_a_suggestion_replaces_the_layouts_of_its_part() {
    let (t, r) = booklet(32);
    let s = run(&t, &r).list[0].clone();
    let other = PartId(id(3_001));
    let empty = Generator::Signature {
        scheme: aid("fold.cross-8"),
        n_up: Grid::default(),
        block_content: BlockContent::Successive,
        collect: Collect::Inserting,
        sheets_per_section: Count::Auto,
        signature_plan: SignaturePlan::default(),
        blanks: Default::default(),
        cell: Default::default(),
    };
    let mut t = t
        .layout(empty.clone(), (320.0, 450.0), WorkStyle::WorkAndBack)
        .layout(empty.clone(), (320.0, 450.0), WorkStyle::WorkAndBack)
        .layout(empty, (320.0, 450.0), WorkStyle::WorkAndBack);
    // Layout 0 has only the other part, layout 1 both, layout 2 only the suggested one.
    t.job.layouts[0].parts = vec![other];
    t.job.layouts[1].parts = vec![part_id(), other];
    let mut job = t.job.clone();
    apply(&mut job, &s);
    let ids: Vec<_> = job.layouts.iter().map(|l| l.id).collect();
    assert_eq!(ids, [layout_id(0), layout_id(9), layout_id(1)]);
    assert_eq!(job.layouts[1], s.layout);
    assert_eq!(job.layouts[2].parts, [other]);

    // A part without a layout gets one at the end.
    let mut job = t.job.clone();
    job.layouts = std::iter::once(t.job.layouts[0].clone()).collect();
    apply(&mut job, &s);
    let ids: Vec<_> = job.layouts.iter().map(|l| l.id).collect();
    assert_eq!(ids, [layout_id(0), layout_id(9)]);
}

#[test]
fn presses_take_only_the_sheets_in_their_range() {
    let (mut t, r) = booklet(32);
    library(&mut t, &["press.offset-64x90"], &["sheet.64x90"], &[]);
    let out = run(&t, &r);
    // 52 × 74 takes 32 × 45, 50 × 70 and 52 × 74; 64 × 90 takes 50 × 70, 52 × 74 and 64 × 90,
    // but not 32 × 45, below its smallest sheet of 34 × 48.
    assert_eq!(out.candidates, 6 * 2 * 16 * 3);

    // A square sheet is tried in one orientation.
    t.library.insert(Asset::SheetFormat(SheetFormat {
        id: aid("sheet.square-50"),
        name: "50 × 50".into(),
        size: Size::new(Length::mm(500.0), Length::mm(500.0)),
    }));
    let mut square = r.clone();
    square.presses = vec![aid("press.offset-52x74")];
    square.sheets = vec![aid("sheet.square-50")];
    square.folds = vec![aid("fold.cross-8")];
    square.work_styles = vec![WorkStyle::WorkAndBack];
    assert_eq!(run(&t, &square).candidates, 4);
}

#[test]
fn short_grain_paper_takes_the_sixteen_page_signature_across() {
    let (mut t, mut r) = booklet(32);
    let Asset::Paper(mut p) = asset(AssetKind::Paper, "paper.coated-135") else {
        unreachable!()
    };
    p.grain = Grain::Short;
    t.library.insert(Asset::Paper(p));
    r.sheets = vec![aid("sheet.50x70")];
    r.folds = vec![aid("fold.cross-16")];
    let out = run(&t, &r);
    assert_eq!(
        described(&out),
        ["press.offset-52x74 500x700 Landscape fold.cross-16 1x1 WorkAndBack"]
    );
    assert_eq!(out.list[0].layout.sheet.grain, Grain::Short);
}

#[test]
fn colours_are_estimated_from_the_spot_colours_of_the_pages() {
    let (mut t, r) = booklet(32);
    t.job.products[0].parts[0].colors = None;
    let meta = t.sources.values_mut().next().expect("source");
    meta.pages[3].spot_colors = vec!["HKS 43".into()];
    meta.pages[7].spot_colors = vec!["Gold".into(), "HKS 43".into()];
    let out = run(&t, &r);
    assert_eq!(described(&out)[0], CROSS_8);
    let f = out.list[0].figures;
    // CMYK and two spot colours on both sides of four sheets.
    assert!(f.plates_estimated);
    assert_eq!(f.plates, 4 * (6 + 6));
}

#[test]
fn spread_covers_and_jackets_are_stepped_and_repeated() {
    // A cover of two A5 pages and a 14 mm spine, outside and inside, 4/4.
    let mut t = TestJob::new(2, (310.0, 210.0), 3.0)
        .binding(Binding::PerfectBound {
            milling: Length::ZERO,
        })
        .quantity(5000);
    library(&mut t, &["press.offset-52x74"], &["sheet.50x70"], &FOLDS);
    let mut r = request();
    r.paper = Some(paper(&mut t, "paper.coated-300", None));
    let part = &mut t.job.products[0].parts[0];
    part.colors = Some(ColorIntent { front: 4, back: 4 });
    part.kind = PartKind::Cover;
    part.cover = Some(CoverSpec {
        source: CoverSource::Spread {
            outside: page_id(0),
            inside: Some(page_id(1)),
        },
        flaps: None,
    });
    let stepped = |out: &Suggestions| {
        out.status == SuggestStatus::Ok && out.list.iter().all(|s| describe(s).contains("step"))
    };
    let out = run(&t, &r);
    assert!(stepped(&out), "{:?} {:?}", out.status, described(&out));
    // 2 orientations × 3 work styles: one generator.
    assert_eq!(out.candidates, 6);

    let part = &mut t.job.products[0].parts[0];
    part.kind = PartKind::Jacket;
    part.cover = None;
    let out = run(&t, &r);
    assert!(stepped(&out), "{:?} {:?}", out.status, described(&out));
}

#[test]
fn errors_of_the_job_itself_count_against_no_candidate() {
    let (mut t, r) = booklet(32);
    // A page of another product points past the end of the source.
    t.add_product(1, (100.0, 100.0), 0.0, 1);
    let last = t.job.pages.len() - 1;
    t.job.pages[last].kind = PageKind::Content {
        source: t.job.sources[0].id,
        page_index: 99,
    };
    let alone = t.plan();
    assert!(
        alone.issues().iter().any(|i| i.severity == Severity::Error),
        "{:?}",
        alone.issues()
    );
    let out = run(&t, &r);
    assert_eq!(described(&out), [CROSS_8, SINGLE_4_TWICE, SINGLE_4_TUMBLED]);
}

#[test]
fn slots_on_the_non_printable_area_drop_a_suggestion() {
    let (t, r) = booklet(32);
    let plain = run(&t, &r);
    assert_eq!(described(&plain)[0], CROSS_8);

    // 20 mm all round leave 280 × 410 mm of the 32 × 45 sheet: an A5 signature still lies on
    // the sheet, but not on the printable area.
    let (mut t, r) = booklet(32);
    let Asset::Press(mut press) = asset(AssetKind::Press, "press.offset-52x74") else {
        unreachable!()
    };
    press.non_printable = Insets::uniform(Length::mm(20.0));
    t.library.insert(Asset::Press(press));
    let out = run(&t, &r);
    assert_eq!((plain.valid, out.valid), (12, 8));
    assert_eq!(
        described(&out),
        [
            "press.offset-52x74 500x700 Portrait fold.cross-8 1x1 WorkAndBack",
            "press.offset-52x74 520x740 Portrait fold.cross-8 1x1 WorkAndBack",
            "press.offset-52x74 500x700 Portrait fold.single-4 1x2 WorkAndBack",
        ]
    );
    // The small sheet plans without errors; only the warning drops it.
    apply(&mut t.job, &plain.list[0]);
    let p = t.plan();
    assert!(p.issues().iter().all(|i| i.severity != Severity::Error));
    assert!(
        p.issues()
            .iter()
            .any(|i| i.code == IssueCode::SlotOutsidePrintable)
    );
}

#[test]
fn a_part_without_pages_gets_none() {
    let (mut t, r) = booklet(32);
    t.job.products[0].parts[0].pages = Default::default();
    let out = run(&t, &r);
    // The candidates plan nothing.
    assert_eq!(out.status, SuggestStatus::NoneValid);
    assert_eq!((out.candidates, out.valid, out.list.len()), (288, 0, 0));
}

#[test]
fn at_equal_cost_less_paper_comes_first() {
    let (t, mut r) = booklet(32);
    r.costs.weights = CostWeights {
        paper: 0.0,
        plates: 0.0,
        forms: 0.0,
        impressions: 0.0,
        folds: 0.0,
        cuts: 0.0,
    };
    let out = run(&t, &r);
    assert_eq!(out.basis, CostBasis::Points);
    assert!(out.list.iter().all(|s| s.score == 0.0 && s.index == 100));
    // Every candidate costs nothing and needs eight forms. Tumbling the single four-page
    // signature comes earlier in the search, but needs 21,200 sheets: a run of 2,500 plus
    // waste on eight sheets instead of 5,000 plus waste on four.
    assert_eq!(
        described(&out),
        [
            CROSS_8,
            SINGLE_4_TWICE,
            "press.offset-52x74 500x700 Portrait fold.cross-8 1x1 WorkAndBack"
        ]
    );
    let paper: Vec<u64> = out.list.iter().map(|s| s.figures.paper).collect();
    assert_eq!(paper, [20_800; 3]);
}

#[test]
fn a_layout_for_every_part_is_a_base_and_keeps_the_other_parts() {
    let generator = Generator::Signature {
        scheme: aid("fold.cross-8"),
        n_up: Grid::default(),
        block_content: BlockContent::Successive,
        collect: Collect::Inserting,
        sheets_per_section: Count::Auto,
        signature_plan: SignaturePlan::default(),
        blanks: Default::default(),
        cell: Default::default(),
    };
    let (t, r) = booklet(32);
    let mut t = t.layout(generator, (320.0, 450.0), WorkStyle::WorkAndBack);
    // A layout that names no part takes every part.
    t.job.layouts[0].parts = Vec::new();
    t.job.layouts[0].sheet.side_lay = SideLay::Right;
    let s = run(&t, &r).list[0].clone();
    assert_eq!(describe(&s), CROSS_8);
    assert_eq!(s.layout.name, "Layout 0");
    assert_eq!(s.layout.sheet.side_lay, SideLay::Right);
    // The only part goes to the suggestion; the layout has nothing left to take.
    let mut job = t.job.clone();
    apply(&mut job, &s);
    let ids: Vec<_> = job.layouts.iter().map(|l| l.id).collect();
    assert_eq!(ids, [layout_id(9)]);

    // With another product, the layout stays behind the suggestion and takes that one.
    let (_, other) = t.add_product(1, (148.0, 210.0), 3.0, 8);
    let s = run(&t, &r).list[0].clone();
    assert_eq!(describe(&s), CROSS_8);
    let old = t.job.layouts[0].clone();
    apply(&mut t.job, &s);
    let ids: Vec<_> = t.job.layouts.iter().map(|l| l.id).collect();
    assert_eq!(ids, [layout_id(9), layout_id(0)]);
    assert_eq!(t.job.layouts[1], old);
    let p = t.plan();
    let parts: Vec<_> = (0..p.len())
        .filter_map(|i| p.sheet(i))
        .map(|(s, _)| (s.id.layout, s.part))
        .collect();
    let mut expected = vec![(layout_id(9), Some(part_id())); 4];
    expected.push((layout_id(0), Some(other)));
    assert_eq!(parts, expected);
}
