// SPDX-License-Identifier: GPL-3.0-or-later

//! Signatures (plan 5.3 item 7, 5.4): inserting and gathering, mixed schemes, blanks, sections
//! folded as a stack, several signatures per sheet, two-up production, strip cell margins,
//! fold lines and the grain check.

mod common;

use common::{MM, TestJob, approx, assert_trims_on_slots, page_no, pages_of};
use spork_geom::{Length, Side};
use spork_model::common::{Count, Grain, Grid};
use spork_model::job::Binding;
use spork_model::layout::{
    BlockContent, Collect, Generator, OrientationPolicy, SignaturePlan, StripCellParams, WorkStyle,
};
use spork_model::marks::{Fold, FoldAxis, FoldDirection, FoldPart, FoldPosition, FoldScheme};
use spork_model::{AssetId, ImposedSheet, IssueCode, Placement};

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
            plan: SignaturePlan::Auto,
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
    let last = &out.signature_plan[1];
    assert_eq!(last.pages.iter().filter(|p| p.is_some()).count(), 2);
    assert!(last.pages[2..].iter().all(Option::is_none));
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
