// SPDX-License-Identifier: GPL-3.0-or-later

//! Signatures (plan 5.3 item 7, 5.4): inserting and gathering, mixed schemes, blanks, sections
//! folded as a stack, several signatures per sheet, two-up production, strip cell margins,
//! fold lines, the grain check and creep.

mod common;

use common::{MM, TestJob, approx, assert_trims_on_slots, page_no, pages_of};
use spork_geom::{Length, Side};
use spork_model::common::{Count, Grain, Grid};
use spork_model::job::Binding;
use spork_model::layout::{
    AssignRule, BlankPlacement, BlockContent, Collect, CreepAmount, CreepMethod, CreepSettings,
    Generator, LeafFrom, LeafIndex, OrientationPolicy, PlanWeights, SignaturePlan, SmallSignatures,
    StripCellParams, WorkStyle,
};
use spork_model::library::{Coating, Paper, PaperThickness};
use spork_model::marks::{Fold, FoldAxis, FoldDirection, FoldPart, FoldPosition, FoldScheme};
use spork_model::{
    Asset, AssetId, AssetKind, AssetRef, ImposedJob, ImposedSheet, IssueCode, Placement, Severity,
};

const A5: (f64, f64) = (148.0, 210.0);

fn half(axis: FoldAxis, which: FoldPart) -> Fold {
    Fold {
        axis,
        at: FoldPosition::Fraction { value: 0.5 },
        direction: FoldDirection::Under,
        which,
    }
}

fn scheme(id: &str, cols: u32, rows: u32, folds: Vec<Fold>) -> FoldScheme {
    FoldScheme {
        id: AssetId::new(id).expect("id"),
        name: id.into(),
        pages: 2 * cols * rows,
        grid: Grid { cols, rows },
        folds,
        panels: vec![],
        spine_fold_index: None,
        jdf_name: None,
    }
}

/// Four pages: one fold, spine in the middle.
fn f4() -> FoldScheme {
    scheme("fold.f4", 2, 1, vec![half(FoldAxis::V, FoldPart::First)])
}

/// Eight pages: a head fold, then the spine.
fn f8() -> FoldScheme {
    use FoldAxis::{H, V};
    use FoldPart::{First, Second};
    scheme("fold.f8", 2, 2, vec![half(H, Second), half(V, First)])
}

/// Sixteen pages: three folds, the last one the spine.
fn f16() -> FoldScheme {
    use FoldAxis::{H, V};
    use FoldPart::{First, Second};
    scheme(
        "fold.f16",
        4,
        2,
        vec![half(V, First), half(H, Second), half(V, First)],
    )
}

struct Sig {
    scheme: FoldScheme,
    n_up: Grid,
    content: BlockContent,
    collect: Collect,
    sheets: Count,
    plan: SignaturePlan,
    blanks: BlankPlacement,
    cell: StripCellParams,
}

impl Sig {
    fn new(scheme: FoldScheme) -> Self {
        Self {
            scheme,
            n_up: Grid::default(),
            content: BlockContent::Successive,
            collect: Collect::Gathering,
            sheets: Count::Auto,
            plan: SignaturePlan::default(),
            blanks: BlankPlacement::End,
            cell: StripCellParams::default(),
        }
    }

    fn generator(&self) -> Generator {
        Generator::Signature {
            scheme: self.scheme.id.clone(),
            n_up: self.n_up,
            block_content: self.content,
            collect: self.collect,
            sheets_per_section: self.sheets,
            signature_plan: self.plan.clone(),
            blanks: self.blanks.clone(),
            cell: self.cell,
        }
    }
}

/// A job of `pages` A5 pages with the given schemes in its library.
fn job(pages: usize, sig: &Sig, schemes: &[FoldScheme], sheet_mm: (f64, f64)) -> TestJob {
    let mut t =
        TestJob::new(pages, A5, 3.0).layout(sig.generator(), sheet_mm, WorkStyle::WorkAndBack);
    // The test schemes have a vertical spine: run the grain the same way.
    t.last_layout().sheet.grain = if sheet_mm.0 > sheet_mm.1 {
        Grain::Short
    } else {
        Grain::Long
    };
    for s in schemes.iter().chain([&sig.scheme]) {
        t.library.fold_schemes.insert(s.id.clone(), s.clone());
    }
    t
}

fn back(sheet: &ImposedSheet) -> &[Placement] {
    &sheet.back.as_ref().expect("back").placements
}

/// Page pairs whose trims touch along a vertical edge on one side: the pages joined at a
/// vertical spine when only the spine has no margin.
fn joined(placements: &[Placement]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for a in placements {
        for b in placements {
            let (ra, rb) = (a.trim_rect, b.trim_rect);
            let overlap = ra.y0.max(rb.y0) < ra.y1.min(rb.y1) - 1.0;
            if overlap
                && approx(ra.x1, rb.x0)
                && let (Some(p), Some(q)) = (page_no(a), page_no(b))
            {
                out.push((p, q));
            }
        }
    }
    out
}

/// Margins that leave only the spine without a gap.
fn open_spine() -> StripCellParams {
    StripCellParams {
        trim_head: Length::mm(3.0),
        trim_foot: Length::mm(4.0),
        trim_face: Length::mm(5.0),
        ..StripCellParams::default()
    }
}

/// Every page once; recto and verso back each other and follow each other.
fn assert_leaves(sheets: &[ImposedSheet], pages: usize) {
    let mut all: Vec<usize> = Vec::new();
    for sheet in sheets {
        for (f, b) in sheet.front.placements.iter().zip(back(sheet)) {
            let (Some(p), Some(q)) = (page_no(f), page_no(b)) else {
                continue;
            };
            let (low, high) = (p.min(q), p.max(q));
            assert_eq!(low % 2, 1, "leaf {p}/{q}");
            assert_eq!(high, low + 1, "leaf {p}/{q}");
            all.extend([p, q]);
        }
        assert_trims_on_slots(sheet, A5, 3.0);
    }
    all.sort_unstable();
    assert_eq!(all, (1..=pages).collect::<Vec<_>>());
}

#[test]
fn saddle_stitching_keeps_conjugate_pages_on_the_spine() {
    for (pages, scheme) in [(8, f8()), (16, f8()), (32, f16()), (64, f16())] {
        let mut sig = Sig::new(scheme.clone());
        sig.collect = Collect::Inserting;
        sig.cell = open_spine();
        let t = job(pages, &sig, &[], (700.0, 500.0));
        let out = t.impose();
        assert!(out.issues.is_empty(), "{pages}: {:?}", out.issues);
        let per = scheme.pages as usize;
        assert_eq!(out.sheets.len(), pages / per);
        assert_eq!(out.signature_plan.len(), pages / per);
        assert_leaves(&out.sheets, pages);
        for sheet in &out.sheets {
            let pairs: Vec<_> = joined(&sheet.front.placements)
                .into_iter()
                .chain(joined(back(sheet)))
                .collect();
            assert_eq!(pairs.len(), per / 2, "{pages}: spine pairs {pairs:?}");
            for (p, q) in pairs {
                assert_eq!(p + q, pages + 1, "{pages}: {p} and {q} on the spine");
            }
        }
        // The outer signature holds the first and the last pages.
        let first = &out.signature_plan[0];
        assert_eq!(first.pages.len(), per);
        let numbers: Vec<usize> = first
            .pages
            .iter()
            .map(|p| (p.expect("page").0.as_u128() - 1_000) as usize + 1)
            .collect();
        let expected: Vec<usize> = (1..=per / 2).chain(pages - per / 2 + 1..=pages).collect();
        assert_eq!(numbers, expected, "{pages}");
    }
}

#[test]
fn perfect_binding_gathers_mixed_signatures() {
    let mut sig = Sig::new(f4());
    sig.cell = open_spine();
    sig.plan = SignaturePlan::Manual {
        schemes: vec![f16().id, f8().id],
    };
    let t = job(28, &sig, &[f16(), f8()], (700.0, 500.0)).binding(Binding::PerfectBound {
        milling: Length::mm(3.0),
    });
    let out = t.impose();
    assert!(out.issues.is_empty(), "{:?}", out.issues);
    let schemes: Vec<&str> = out
        .signature_plan
        .iter()
        .map(|s| s.fold_scheme.as_ref().expect("scheme").as_str())
        .collect();
    assert_eq!(schemes, ["fold.f16", "fold.f8", "fold.f4"]);
    let ranges = [1..=16, 17..=24, 25..=28];
    for ((sheet, info), range) in out.sheets.iter().zip(&out.signature_plan).zip(ranges) {
        let mut on_sheet: Vec<usize> = pages_of(&sheet.front.placements)
            .into_iter()
            .chain(pages_of(back(sheet)))
            .collect();
        on_sheet.sort_unstable();
        assert_eq!(on_sheet, range.clone().collect::<Vec<_>>());
        assert_eq!(info.pages.len(), range.count());
    }
    assert_eq!(out.stats.signatures, 3);
    assert_leaves(&out.sheets, 28);
    // The milling margin opens the spine: 2 × 3 mm between the pages joined there.
    let sheet = &out.sheets[2];
    let one = sheet
        .front
        .placements
        .iter()
        .find(|p| page_no(p) == Some(25))
        .expect("p25");
    let four = sheet
        .front
        .placements
        .iter()
        .find(|p| page_no(p) == Some(28))
        .expect("p28");
    let gap = one.trim_rect.x0.max(four.trim_rect.x0) - one.trim_rect.x1.min(four.trim_rect.x1);
    assert!((gap - 6.0 * MM).abs() < 1e-6, "gap {gap}");
}

/// Thirty-two pages: four folds, the last one the spine.
fn f32() -> FoldScheme {
    use FoldAxis::{H, V};
    use FoldPart::{First, Second};
    scheme(
        "fold.f32",
        4,
        4,
        vec![
            half(H, Second),
            half(V, First),
            half(H, Second),
            half(V, First),
        ],
    )
}

fn schemes_of(out: &ImposedJob) -> Vec<&str> {
    out.signature_plan
        .iter()
        .map(|s| s.fold_scheme.as_ref().expect("scheme").as_str())
        .collect()
}

fn numbers(info: &spork_model::imposed::SigInfo) -> Vec<usize> {
    info.pages
        .iter()
        .map(|p| (p.expect("page").0.as_u128() - 1_000) as usize + 1)
        .collect()
}

#[test]
fn the_auto_plan_mixes_the_schemes_that_fit() {
    let mut sig = Sig::new(f16());
    sig.cell = open_spine();
    sig.plan = SignaturePlan::Auto {
        schemes: vec![f32().id, f8().id, f4().id],
        small: SmallSignatures::Auto,
        weights: PlanWeights::default(),
    };
    let library = [f32(), f8(), f4()];
    // F32 does not fit the sheet: 3 × F16 + F4, no blanks.
    let out = job(52, &sig, &library, (700.0, 500.0)).impose();
    assert!(out.issues.is_empty(), "{:?}", out.issues);
    assert_eq!(
        schemes_of(&out),
        ["fold.f16", "fold.f16", "fold.f16", "fold.f4"]
    );
    assert_eq!(out.stats.signatures, 4);
    assert_eq!(out.stats.blank_pages, 0);
    assert_leaves(&out.sheets, 52);
    assert_eq!(numbers(&out.signature_plan[3]), [49, 50, 51, 52]);
    // On a sheet for F32: F32 + F16 + F4.
    let out = job(52, &sig, &library, (700.0, 1000.0)).impose();
    assert!(out.issues.is_empty(), "{:?}", out.issues);
    assert_eq!(schemes_of(&out), ["fold.f32", "fold.f16", "fold.f4"]);
    assert_leaves(&out.sheets, 52);
}

#[test]
fn saddle_stitching_puts_the_small_signature_inside() {
    let mut sig = Sig::new(f16());
    sig.collect = Collect::Inserting;
    sig.cell = open_spine();
    sig.plan = SignaturePlan::Auto {
        schemes: vec![f8().id, f4().id],
        small: SmallSignatures::Auto,
        weights: PlanWeights::default(),
    };
    let out = job(52, &sig, &[f8(), f4()], (700.0, 500.0)).impose();
    assert!(out.issues.is_empty(), "{:?}", out.issues);
    assert_eq!(
        schemes_of(&out),
        ["fold.f16", "fold.f16", "fold.f16", "fold.f4"]
    );
    assert_eq!(numbers(&out.signature_plan[3]), [25, 26, 27, 28]);
    assert_leaves(&out.sheets, 52);
    // Outside instead: the four pages wrap the book.
    sig.plan = SignaturePlan::Auto {
        schemes: vec![f8().id, f4().id],
        small: SmallSignatures::End,
        weights: PlanWeights::default(),
    };
    let out = job(52, &sig, &[f8(), f4()], (700.0, 500.0)).impose();
    assert_eq!(
        schemes_of(&out),
        ["fold.f4", "fold.f16", "fold.f16", "fold.f16"]
    );
    assert_eq!(numbers(&out.signature_plan[0]), [1, 2, 51, 52]);
    assert_leaves(&out.sheets, 52);
}

#[test]
fn the_auto_plan_leaves_out_a_main_scheme_too_large_for_the_sheet() {
    let mut sig = Sig::new(f32());
    sig.cell = open_spine();
    sig.plan = SignaturePlan::Auto {
        schemes: vec![f16().id],
        small: SmallSignatures::Auto,
        weights: PlanWeights::default(),
    };
    // F32 does not fit the sheet, F16 does: two F16 instead of one oversized F32.
    let out = job(32, &sig, &[f16()], (700.0, 500.0)).impose();
    assert!(out.issues.is_empty(), "{:?}", out.issues);
    assert_eq!(schemes_of(&out), ["fold.f16", "fold.f16"]);
    // Without a scheme that fits, the layout's scheme stays and is reported.
    sig.plan = SignaturePlan::Auto {
        schemes: Vec::new(),
        small: SmallSignatures::Auto,
        weights: PlanWeights::default(),
    };
    let out = job(32, &sig, &[], (700.0, 500.0)).impose();
    assert_eq!(schemes_of(&out), ["fold.f32"]);
    assert!(
        out.issues
            .iter()
            .any(|i| i.code == IssueCode::SlotOutsideSheet),
        "{:?}",
        out.issues
    );
}

#[test]
fn small_signatures_in_the_middle_keep_the_forms_the_plan_counted() {
    // 36 pages, two signatures a sheet, work and back, only forms count: two F16 and one F4
    // need four forms if the F4 does not split the F16 run, as many as three F16.
    let mut sig = Sig::new(f16());
    sig.cell = open_spine();
    sig.n_up = Grid { cols: 2, rows: 1 };
    sig.plan = SignaturePlan::Auto {
        schemes: vec![f4().id],
        small: SmallSignatures::Middle,
        weights: PlanWeights {
            blanks: 0,
            forms: 1,
            signatures: 0,
            small: 0,
        },
    };
    let out = job(36, &sig, &[f4()], (1300.0, 500.0)).impose();
    assert!(out.issues.is_empty(), "{:?}", out.issues);
    // Between the two F16 the F4 would print each F16 on a sheet of its own: six forms. The
    // nearest place that splits no sheet is before them.
    assert_eq!(schemes_of(&out), ["fold.f4", "fold.f16", "fold.f16"]);
    assert_eq!((out.stats.sheets, out.stats.plates), (2, 4));
    // Four F16 split after the first sheet, in the middle.
    let out = job(68, &sig, &[f4()], (1300.0, 500.0)).impose();
    assert_eq!(
        schemes_of(&out),
        ["fold.f16", "fold.f16", "fold.f4", "fold.f16", "fold.f16"]
    );
    assert_eq!((out.stats.sheets, out.stats.plates), (3, 6));
}

#[test]
fn a_missing_allowed_scheme_is_reported_and_left_out() {
    let mut sig = Sig::new(f16());
    sig.plan = SignaturePlan::Auto {
        schemes: vec![f4().id],
        small: SmallSignatures::Auto,
        weights: PlanWeights::default(),
    };
    let out = job(20, &sig, &[], (700.0, 500.0)).impose();
    let codes: Vec<_> = out.issues.iter().map(|i| i.code).collect();
    assert!(codes.contains(&IssueCode::PresetMissing), "{codes:?}");
    assert_eq!(schemes_of(&out), ["fold.f16", "fold.f16"]);
    assert_eq!(out.stats.blank_pages, 12);
}

#[test]
fn blanks_close_the_last_signature() {
    let sig = Sig::new(f8());
    let out = job(10, &sig, &[], (700.0, 500.0)).impose();
    let added: Vec<_> = out
        .issues
        .iter()
        .filter(|i| i.code == IssueCode::BlanksAdded)
        .collect();
    assert_eq!(added.len(), 1);
    assert_eq!(out.stats.blank_pages, 6);
    assert_eq!(out.sheets.len(), 2);
    // Blank leaves take paper like printed ones: both sheets carry a full signature.
    let leaves: f64 = out
        .sheets
        .iter()
        .flat_map(|s| &s.front.placements)
        .map(|p| p.trim_rect.width() * p.trim_rect.height())
        .sum();
    let paper: f64 = out
        .sheets
        .iter()
        .map(|s| s.paper_rect.width() * s.paper_rect.height())
        .sum();
    assert!(approx(out.stats.utilization, leaves / paper));
    let last = &out.signature_plan[1];
    assert_eq!(last.pages.iter().filter(|p| p.is_some()).count(), 2);
    assert!(last.pages[2..].iter().all(Option::is_none));
}

/// Page numbers of the signatures in reading order; `None` for blanks.
fn reading(out: &ImposedJob) -> Vec<Option<usize>> {
    out.signature_plan
        .iter()
        .flat_map(|s| &s.pages)
        .map(|p| p.map(|id| (id.0.as_u128() - 1_000) as usize + 1))
        .collect()
}

/// Every page placed once, wherever the blanks are.
fn assert_placed_once(out: &ImposedJob, pages: usize) {
    let mut all: Vec<usize> = out
        .sheets
        .iter()
        .flat_map(|s| {
            pages_of(&s.front.placements)
                .into_iter()
                .chain(pages_of(back(s)))
        })
        .filter(|&n| n > 0)
        .collect();
    all.sort_unstable();
    assert_eq!(all, (1..=pages).collect::<Vec<_>>());
}

#[test]
fn blanks_before_the_last_page_keep_the_back_cover_outside() {
    let mut sig = Sig::new(f8());
    sig.collect = Collect::Inserting;
    sig.blanks = BlankPlacement::BeforeLast;
    let out = job(10, &sig, &[], (700.0, 500.0)).impose();
    assert_eq!(out.stats.blank_pages, 6);
    // The outer signature holds pages 1–4, three blanks and page 10 as its last page.
    let outer: Vec<Option<usize>> = reading(&out)[..8].to_vec();
    assert_eq!(
        outer,
        [
            Some(1),
            Some(2),
            Some(3),
            Some(4),
            None,
            None,
            None,
            Some(10)
        ]
    );
    let inner: Vec<Option<usize>> = reading(&out)[8..].to_vec();
    assert_eq!(
        inner,
        [
            Some(5),
            Some(6),
            Some(7),
            Some(8),
            Some(9),
            None,
            None,
            None
        ]
    );
    assert_placed_once(&out, 10);
}

#[test]
fn blanks_go_to_the_given_page_numbers() {
    let mut sig = Sig::new(f8());
    // Page 30 is past the end; the four blanks left over close the last signature.
    sig.blanks = BlankPlacement::At {
        positions: vec![3, 2, 30],
    };
    let out = job(10, &sig, &[], (700.0, 500.0)).impose();
    let mut expected = vec![Some(1), None, None];
    expected.extend((2..=10).map(Some));
    expected.extend([None; 4]);
    assert_eq!(reading(&out), expected);
    assert_placed_once(&out, 10);
}

#[test]
fn a_limit_through_a_section_wraps_with_its_printed_sheets() {
    // A section of two sheets folded together, of which the limit prints the outer one.
    let mut outer = Sig::new(f4());
    outer.collect = Collect::Inserting;
    outer.sheets = Count::Fixed(2);
    outer.cell = open_spine();
    let mut inner = Sig::new(f4());
    inner.collect = Collect::Inserting;
    inner.cell = open_spine();
    let mut t = job(16, &outer, &[], (500.0, 350.0)).layout(
        inner.generator(),
        (500.0, 350.0),
        WorkStyle::WorkAndBack,
    );
    for (i, range) in [(0, "1-4,13-16"), (1, "5-12")] {
        let layout = &mut t.job.layouts[i];
        layout.creep = shift(LeafIndex::default());
        layout.sheet.grain = Grain::Short;
        layout.assignment.rules.push(AssignRule::PageRange {
            range: spork_expr::PageRange::parse(range).expect("range"),
        });
    }
    t.job.layouts[0]
        .assignment
        .rules
        .push(AssignRule::SheetCount { first_n_sheets: 1 });
    with_paper(&mut t, 100.0);
    let out = t.impose();
    // Only the outer sheet is printed; pages 3, 4, 13 and 14 of the inner one are not.
    assert!(out.sheets.iter().all(|s| {
        s.front
            .placements
            .iter()
            .chain(s.back.iter().flat_map(|b| &b.placements))
            .all(|p| !matches!(page_no(p), Some(3 | 4 | 13 | 14)))
    }));
    // One spine pair wraps the second layout's outer section, two its inner one.
    for (page, pairs) in [
        (5, 1.0),
        (6, 1.0),
        (11, 1.0),
        (12, 1.0),
        (7, 2.0),
        (10, 2.0),
    ] {
        let p = placement(&out, page);
        let moved = libm::hypot(p.creep_shift.x, p.creep_shift.y);
        assert!(
            (moved - pairs * 0.1 * MM).abs() < 1e-9,
            "page {page}: {} pairs",
            moved / (0.1 * MM)
        );
    }
}

#[test]
fn two_sheets_folded_together_nest() {
    let mut sig = Sig::new(f4());
    sig.sheets = Count::Fixed(2);
    sig.cell = open_spine();
    let out = job(8, &sig, &[], (500.0, 350.0)).impose();
    assert!(out.issues.is_empty(), "{:?}", out.issues);
    assert_eq!(out.sheets.len(), 2);
    assert_eq!(out.signature_plan.len(), 1);
    assert_eq!(out.signature_plan[0].pages.len(), 8);
    // The first sheet wraps the second one. The back lists the page behind each front slot.
    assert_eq!(pages_of(&out.sheets[0].front.placements), [8, 1]);
    assert_eq!(pages_of(back(&out.sheets[0])), [7, 2]);
    assert_eq!(pages_of(&out.sheets[1].front.placements), [6, 3]);
    assert_eq!(pages_of(back(&out.sheets[1])), [5, 4]);
}

#[test]
fn two_signatures_per_sheet_on_work_and_turn() {
    let mut sig = Sig::new(f8());
    sig.n_up = Grid { cols: 2, rows: 1 };
    sig.cell = open_spine();
    let mut t = job(16, &sig, &[], (1300.0, 600.0));
    t.last_layout().sheet.work_style = WorkStyle::WorkAndTurn;
    let out = t.quantity(1000).impose();
    assert!(out.issues.is_empty(), "{:?}", out.issues);
    assert_eq!(out.sheets.len(), 1);
    let sheet = &out.sheets[0];
    assert!(sheet.back.is_none());
    // Both signatures with their backs on one form: every page once.
    let mut all = pages_of(&sheet.front.placements);
    all.sort_unstable();
    assert_eq!(all, (1..=16).collect::<Vec<_>>());
    assert_eq!(sheet.yield_per_sheet, 2);
    assert_eq!(sheet.copies, 500);
}

#[test]
fn two_up_production_doubles_the_yield() {
    let mut sig = Sig::new(f8());
    sig.n_up = Grid { cols: 1, rows: 2 };
    sig.content = BlockContent::Repeat;
    sig.cell = open_spine();
    sig.cell.cut_gutter_h = Length::mm(6.0);
    let out = job(8, &sig, &[], (700.0, 1000.0)).quantity(1000).impose();
    assert!(out.issues.is_empty(), "{:?}", out.issues);
    assert_eq!(out.sheets.len(), 1);
    let sheet = &out.sheets[0];
    assert_eq!(sheet.yield_per_sheet, 2);
    assert_eq!(sheet.copies, 500);
    let mut all: Vec<usize> = pages_of(&sheet.front.placements)
        .into_iter()
        .chain(pages_of(back(sheet)))
        .collect();
    all.sort_unstable();
    let twice: Vec<usize> = (1..=8).flat_map(|p| [p, p]).collect();
    assert_eq!(all, twice);
    assert_eq!(out.signature_plan.len(), 1);
}

#[test]
fn a_sheet_of_two_signatures_is_cut_into_its_folded_sheets() {
    let mut sig = Sig::new(f8());
    sig.n_up = Grid { cols: 1, rows: 2 };
    sig.content = BlockContent::Repeat;
    sig.cell = open_spine();
    sig.cell.cut_gutter_h = Length::mm(6.0);
    let out = job(8, &sig, &[], (700.0, 1000.0)).quantity(1000).impose();
    common::assert_cut_plans(&out);
    assert_eq!(out.cut_plans.len(), 1);
    let cuts = &out.cut_plans[0].cuts;
    // Four trims, then the gutter between the two folded sheets: the pages of a folded sheet
    // stay together until it is bound and trimmed.
    assert_eq!(cuts.len(), 6, "{cuts:?}");
    let kept: Vec<_> = cuts.iter().filter(|c| !c.waste).collect();
    assert_eq!(kept.len(), 1);
    assert!(approx(kept[0].line.from.y, kept[0].line.to.y));
}

/// Head of the page in a placement: where its up vector points on the sheet.
fn head_up(p: &Placement) -> bool {
    p.ctm.d > 0.0
}

#[test]
fn head_to_head_turns_every_second_signature() {
    for (policy, turned) in [
        (OrientationPolicy::HeadToFoot, false),
        (OrientationPolicy::HeadToHead, true),
    ] {
        let mut sig = Sig::new(f4());
        sig.n_up = Grid { cols: 1, rows: 2 };
        sig.cell = open_spine();
        sig.cell.orientation_policy = policy;
        let out = job(8, &sig, &[], (500.0, 700.0)).impose();
        assert!(out.issues.is_empty(), "{:?}", out.issues);
        let front = &out.sheets[0].front.placements;
        let page = |n: usize| front.iter().find(|p| page_no(p) == Some(n)).expect("page");
        // Page 1 opens the first signature (top), page 5 the second one (below).
        assert!(page(1).trim_rect.y0 > page(5).trim_rect.y0);
        assert_eq!(head_up(page(1)) != head_up(page(5)), turned, "{policy:?}");
        if turned {
            // Heads meet: page 1 head down above page 5 head up.
            assert!(!head_up(page(1)) && head_up(page(5)));
        }
    }
}

#[test]
fn the_lip_widens_the_face_of_one_half() {
    let mut sig = Sig::new(f4());
    sig.cell = open_spine();
    sig.cell.lip_side = Side::Back;
    let t = job(4, &sig, &[], (500.0, 350.0)).binding(Binding::SaddleStitch {
        lip: Length::mm(8.0),
    });
    let plan = t.plan();
    let out = plan.impose();
    let sheet = &out.sheets[0];
    let front = &sheet.front.placements;
    // Front: page 4 (back half) left, page 1 (front half) right; the spine between them.
    assert_eq!(pages_of(front), [4, 1]);
    let left = front[0].trim_rect;
    let right = front[1].trim_rect;
    assert!(approx(left.x1, right.x0));
    // The block: 5 + 8 mm face on the left, 5 mm on the right; centred on the sheet.
    let width = right.x1 - left.x0;
    let paper = sheet.paper_rect.width();
    let margin_left = left.x0 - (paper - width - 18.0 * MM) / 2.0;
    assert!(
        (margin_left - 13.0 * MM).abs() < 1e-6,
        "{}",
        margin_left / MM
    );
}

#[test]
fn fold_lines_follow_the_scheme() {
    let mut sig = Sig::new(f8());
    sig.cell = open_spine();
    let out = job(8, &sig, &[], (500.0, 600.0)).impose();
    let folds = &out.sheets[0].front.fold_lines;
    // The head fold across the sheet; the spine fold in two pieces, a valley below and a
    // mountain above: the upper half lies turned over when the spine is folded.
    assert_eq!(folds.len(), 3, "{folds:?}");
    let head = folds.iter().find(|f| f.order == 1).expect("fold 1");
    assert!(approx(head.line.from.y, head.line.to.y));
    let spine: Vec<_> = folds.iter().filter(|f| f.order == 2).collect();
    assert_eq!(spine.len(), 2);
    assert!(spine.iter().all(|f| approx(f.line.from.x, f.line.to.x)));
    assert_ne!(spine[0].direction, spine[1].direction);
    let below = spine
        .iter()
        .find(|f| f.line.to.y <= head.line.from.y + 1e-6)
        .expect("below");
    assert_eq!(below.direction, FoldDirection::Under);
    // The spine fold lies between the pages joined there, the head fold between the rows.
    let front = &out.sheets[0].front.placements;
    for (p, _) in joined(front) {
        let a = front.iter().find(|x| page_no(x) == Some(p)).expect("page");
        assert!(approx(a.trim_rect.x1, below.line.from.x));
    }
    let lowest_top = front
        .iter()
        .map(|p| p.trim_rect.y1)
        .fold(f64::INFINITY, f64::min);
    assert!(approx(head.line.from.y, lowest_top + 3.0 * MM));
}

#[test]
fn the_spine_across_the_grain_warns() {
    // F4: the spine runs vertically. Long grain on a landscape sheet runs horizontally.
    for (grain, warns) in [(Grain::Long, true), (Grain::Short, false)] {
        let sig = Sig::new(f4());
        let mut t = job(4, &sig, &[], (500.0, 350.0));
        t.last_layout().sheet.grain = grain;
        let out = t.impose();
        let found = out
            .issues
            .iter()
            .any(|i| i.code == IssueCode::GrainDirection);
        assert_eq!(found, warns, "{grain:?}");
    }
}

#[test]
fn a_missing_scheme_is_reported() {
    let sig = Sig::new(f4());
    let mut t = job(4, &sig, &[], (500.0, 350.0));
    t.library.fold_schemes.clear();
    let out = t.impose();
    assert!(out.sheets.is_empty());
    assert!(
        out.issues
            .iter()
            .any(|i| i.code == IssueCode::PresetMissing)
    );
}

// Creep (plan 5.11).

fn with_paper(t: &mut TestJob, um: f64) {
    let id = AssetId::new("paper.test").expect("id");
    t.library.papers.insert(
        id.clone(),
        Paper {
            id: id.clone(),
            name: "Test".into(),
            size: None,
            grain: Grain::Long,
            weight_gsm: 100.0,
            thickness: PaperThickness::Micrometers { um },
            coating: Coating::default(),
            price_per_1000: None,
        },
    );
    for layout in &mut t.job.layouts {
        layout.sheet.paper = Some(id.clone());
    }
}

fn shift(zero_leaf: LeafIndex) -> CreepSettings {
    CreepSettings {
        method: CreepMethod::Shift { zero_leaf },
        amount: CreepAmount::default(),
    }
}

fn placement(out: &ImposedJob, page: usize) -> &Placement {
    out.sheets
        .iter()
        .flat_map(|s| {
            s.front
                .placements
                .iter()
                .chain(s.back.iter().flat_map(|b| &b.placements))
        })
        .find(|p| page_no(p) == Some(page))
        .expect("page")
}

/// Depth of page `page` in a saddle-stitched product of `pages` pages: spine pairs around it.
fn depth(page: usize, pages: usize) -> f64 {
    let leaf = (page - 1) / 2;
    leaf.min(pages / 2 - 1 - leaf) as f64
}

/// A 32-page saddle-stitched job on 0.1 mm paper.
fn saddle_32(creep: CreepSettings) -> ImposedJob {
    let mut sig = Sig::new(f8());
    sig.collect = Collect::Inserting;
    sig.cell = open_spine();
    let mut t = job(32, &sig, &[], (700.0, 500.0));
    with_paper(&mut t, 100.0);
    t.last_layout().creep = creep;
    t.impose()
}

#[test]
fn creep_shifts_inner_leaves_towards_the_spine() {
    let out = saddle_32(shift(LeafIndex::default()));
    assert!(
        out.issues.iter().any(|i| i.code == IssueCode::CreepApplied),
        "{:?}",
        out.issues
    );
    for page in 1..=32 {
        let p = placement(&out, page);
        let moved = libm::hypot(p.creep_shift.x, p.creep_shift.y);
        assert!(
            (moved - depth(page, 32) * 0.1 * MM).abs() < 1e-9,
            "page {page}: {}",
            moved / MM
        );
    }
    // The middle pages move towards each other, onto the spine between them.
    let (a, b) = (placement(&out, 16), placement(&out, 17));
    let towards = b.trim_rect.center().x - a.trim_rect.center().x;
    assert!(a.creep_shift.x * towards > 0.0 && b.creep_shift.x * towards < 0.0);
    // The content moves, the trim stays.
    let plain = saddle_32(CreepSettings::default());
    let c = placement(&plain, 16);
    assert!(approx(a.ctm.e - c.ctm.e, a.creep_shift.x));
    assert!(a.trim_rect.approx_eq(c.trim_rect));
    // Signature k reaches from depth 2k to 2k + 1.
    for (k, sig) in out.signature_plan.iter().enumerate() {
        let k = k as f64;
        assert!((sig.creep_range[0] - 2.0 * k * 0.1 * MM).abs() < 1e-9);
        assert!((sig.creep_range[1] - (2.0 * k + 1.0) * 0.1 * MM).abs() < 1e-9);
    }
}

#[test]
fn creep_from_the_inside_moves_outer_leaves_away() {
    let out = saddle_32(shift(LeafIndex {
        from: LeafFrom::Inside,
        index: 0,
    }));
    assert!(placement(&out, 16).creep_shift.x.abs() < 1e-9);
    let (a, b) = (placement(&out, 1), placement(&out, 32));
    assert!((a.creep_shift.x.abs() - 0.7 * MM).abs() < 1e-9);
    let towards = b.trim_rect.center().x - a.trim_rect.center().x;
    assert!(a.creep_shift.x * towards < 0.0, "away from the spine");
}

#[test]
fn creep_scaling_narrows_the_content_to_the_spine() {
    let out = saddle_32(CreepSettings {
        method: CreepMethod::Scale,
        amount: CreepAmount::default(),
    });
    for page in [1, 8, 16] {
        let p = placement(&out, page);
        let (lo, hi) = common::trim_corners(p, A5, 3.0);
        let width = (hi.x - lo.x).abs();
        let expected = A5.0 * MM - depth(page, 32) * 0.1 * MM;
        assert!(
            (width - expected).abs() < 1e-6,
            "page {page}: {}",
            width / MM
        );
        assert!(approx(p.creep_shift.x, 0.0));
    }
    // The spine edge stays: page 16 still meets page 17.
    let (a, b) = (placement(&out, 16), placement(&out, 17));
    let (a0, a1) = common::trim_corners(a, A5, 3.0);
    let (b0, b1) = common::trim_corners(b, A5, 3.0);
    let a_spine = if a.trim_rect.x1 <= b.trim_rect.x0 + 1e-6 {
        a0.x.max(a1.x)
    } else {
        a0.x.min(a1.x)
    };
    let b_spine = if a.trim_rect.x1 <= b.trim_rect.x0 + 1e-6 {
        b0.x.min(b1.x)
    } else {
        b0.x.max(b1.x)
    };
    assert!(approx(a_spine, b_spine));
}

#[test]
fn gathered_signatures_count_creep_each_on_their_own() {
    let mut sig = Sig::new(f8());
    sig.cell = open_spine();
    let mut t = job(16, &sig, &[], (700.0, 500.0));
    with_paper(&mut t, 100.0);
    t.last_layout().creep = shift(LeafIndex::default());
    let out = t.impose();
    for page in 1..=16 {
        let folio = (page - 1) % 8 + 1;
        let p = placement(&out, page);
        let moved = libm::hypot(p.creep_shift.x, p.creep_shift.y);
        assert!(
            (moved - depth(folio, 8) * 0.1 * MM).abs() < 1e-9,
            "page {page}"
        );
    }
}

#[test]
fn a_nest_split_over_two_layouts_keeps_counting() {
    let mut sig = Sig::new(f8());
    sig.collect = Collect::Inserting;
    sig.cell = open_spine();
    let mut t = job(32, &sig, &[], (700.0, 500.0)).layout(
        sig.generator(),
        (700.0, 500.0),
        WorkStyle::WorkAndBack,
    );
    for (i, range) in [(0, "1-8,25-32"), (1, "9-24")] {
        let layout = &mut t.job.layouts[i];
        layout.creep = shift(LeafIndex::default());
        layout.sheet.grain = Grain::Short;
        layout.assignment.rules.push(AssignRule::PageRange {
            range: spork_expr::PageRange::parse(range).expect("range"),
        });
    }
    with_paper(&mut t, 100.0);
    let out = t.impose();
    assert_eq!(out.sheets.len(), 4);
    for page in 1..=32 {
        let p = placement(&out, page);
        let moved = libm::hypot(p.creep_shift.x, p.creep_shift.y);
        assert!(
            (moved - depth(page, 32) * 0.1 * MM).abs() < 1e-9,
            "page {page}"
        );
    }
    // Signature numbers run through the part.
    let numbers: Vec<u32> = out.signature_plan.iter().map(|s| s.index).collect();
    assert_eq!(numbers, [0, 1, 2, 3]);
}

#[test]
fn a_shorter_panel_narrows_its_column() {
    use spork_model::marks::{PanelWidth, PanelWidthRule};
    let mut f4 = f4();
    f4.panels = vec![PanelWidthRule {
        panel: 1,
        width: PanelWidth::Shorter {
            by: Length::mm(2.0),
        },
    }];
    let mut sig = Sig::new(f4);
    sig.cell = open_spine();
    let job = job(4, &sig, &[], (450.0, 320.0)).impose();
    let mut widths: Vec<(f64, f64)> = job.sheets[0]
        .front
        .placements
        .iter()
        .map(|p| (p.trim_rect.x0, p.trim_rect.width() / MM))
        .collect();
    widths.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert!(
        approx(widths[0].1, 148.0) && approx(widths[1].1, 146.0),
        "{widths:?}"
    );
    // The spine fold lies between the two columns.
    assert!(approx(widths[0].0 + 148.0 * MM, widths[1].0));
}

#[test]
fn only_printed_signatures_wrap_later_layouts() {
    let mut sig = Sig::new(f8());
    sig.collect = Collect::Inserting;
    sig.cell = open_spine();
    let mut t = job(32, &sig, &[], (700.0, 500.0)).layout(
        sig.generator(),
        (700.0, 500.0),
        WorkStyle::WorkAndBack,
    );
    for (i, range) in [(0, "1-8,25-32"), (1, "9-24")] {
        let layout = &mut t.job.layouts[i];
        layout.creep = shift(LeafIndex::default());
        layout.sheet.grain = Grain::Short;
        layout.assignment.rules.push(AssignRule::PageRange {
            range: spork_expr::PageRange::parse(range).expect("range"),
        });
    }
    // The first layout prints none of its sheets, so nothing wraps the second one.
    t.job.layouts[0]
        .assignment
        .rules
        .push(AssignRule::SheetCount { first_n_sheets: 0 });
    with_paper(&mut t, 100.0);
    let out = t.impose();
    for page in 9..=24 {
        let p = placement(&out, page);
        let moved = libm::hypot(p.creep_shift.x, p.creep_shift.y);
        assert!(
            (moved - depth(page - 8, 16) * 0.1 * MM).abs() < 1e-9,
            "page {page}: {moved}"
        );
    }
}

/// The built-in signature schemes (spec `engine-planung` 10) fold every page once into leaves
/// with recto and verso back to back.
#[test]
fn built_in_signature_schemes_fold_every_page_once() {
    let lib = spork_library::Library::builtin();
    for (id, pages, sheet) in [
        ("fold.single-4", 4, (450.0, 320.0)),
        ("fold.cross-8", 8, (450.0, 640.0)),
        ("fold.cross-16", 16, (900.0, 640.0)),
        ("fold.cross-32", 32, (900.0, 1280.0)),
    ] {
        let r = AssetRef::new(AssetKind::FoldScheme, AssetId::new(id).expect("id"));
        let Some(Asset::FoldScheme(scheme)) = lib.get(&r) else {
            panic!("{id} missing");
        };
        assert_eq!(scheme.pages as usize, pages, "{id}");
        let out = job(pages, &Sig::new(scheme.clone()), &[], sheet).impose();
        assert!(
            out.issues
                .iter()
                .all(|i| i.severity != Severity::Error && i.code != IssueCode::GrainDirection),
            "{id}: {:?}",
            out.issues
        );
        assert_eq!(out.sheets.len(), 1, "{id}");
        assert_eq!(out.stats.signatures, 1, "{id}");
        assert_leaves(&out.sheets, pages);
    }
}
