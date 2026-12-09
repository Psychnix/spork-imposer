// SPDX-License-Identifier: GPL-3.0-or-later

//! Multi-part products (plan 5.4, spec `engine-geometrie` 7g): the spine width from the body,
//! covers of single pages around it, cover spreads with creases and the spine checks.

mod common;

use std::sync::Arc;

use common::*;
use spork_engine::suggest::{apply, suggest};
use spork_engine::{Input, MonoMeasure};
use spork_geom::{Length, Rect, Size};
use spork_library::Library;
use spork_model::analysis::PageMeta;
use spork_model::common::{Count, Grain, Grid};
use spork_model::job::{
    Binding, CoverSource, CoverSpec, Flaps, LogicalPage, PageAdjust, PageKind, PartKind,
    ProductPart, SpineWidth,
};
use spork_model::layout::{
    AssignRule, BlockContent, Collect, DuplexMode, FillLastSheet, Generator, NUpOrder,
    SignaturePlan, StripCellParams, WorkStyle,
};
use spork_model::library::{Coating, Paper, PaperThickness};
use spork_model::marks::{Fold, FoldAxis, FoldDirection, FoldPart, FoldPosition, FoldScheme};
use spork_model::suggest::{SuggestRequest, SuggestStatus};
use spork_model::{
    AssetId, AssetKind, AssetRef, ImposedJob, IssueCode, PageId, PartId, Severity, SourceId,
};

const A5: (f64, f64) = (148.0, 210.0);
const COVER_PART: u128 = 4;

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

fn f4() -> FoldScheme {
    scheme("fold.f4", 2, 1, vec![half(FoldAxis::V, FoldPart::First)])
}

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

fn signature(scheme: &FoldScheme) -> Generator {
    Generator::Signature {
        scheme: scheme.id.clone(),
        n_up: Grid::default(),
        block_content: BlockContent::Successive,
        collect: Collect::Gathering,
        sheets_per_section: Count::Auto,
        signature_plan: SignaturePlan::default(),
        blanks: Default::default(),
        cell: StripCellParams {
            trim_head: Length::mm(3.0),
            trim_foot: Length::mm(3.0),
            trim_face: Length::mm(3.0),
            ..StripCellParams::default()
        },
    }
}

fn cover_part_id() -> PartId {
    PartId(id(COVER_PART))
}

fn cover_page(i: usize) -> PageId {
    page_id(500 + i)
}

/// A perfect-bound book: `body` A5 pages on paper of 100 µm, a spine allowance of 1 mm, and
/// a cover part whose pages have the trimmed sizes `cover` (mm). The cover layout comes first.
fn book(
    body: usize,
    cover: &[(f64, f64)],
    spec: Option<CoverSpec>,
    cover_layout: Generator,
) -> TestJob {
    let mut t = TestJob::new(body, A5, 3.0)
        .binding(Binding::PerfectBound {
            milling: Length::mm(3.0),
        })
        .layout(cover_layout, (700.0, 500.0), WorkStyle::WorkAndBack)
        .layout(signature(&f16()), (700.0, 500.0), WorkStyle::WorkAndBack);
    t.job.products[0].spine = SpineWidth::Auto {
        allowance: Length::mm(1.0),
    };
    let paper = AssetId::new("paper.test").expect("id");
    t.library.papers.insert(
        paper.clone(),
        Paper {
            id: paper.clone(),
            name: "Test".into(),
            size: None,
            grain: Grain::Long,
            weight_gsm: 100.0,
            thickness: PaperThickness::Micrometers { um: 100.0 },
            coating: Coating::default(),
            price_per_1000: None,
        },
    );
    t.job.products[0].parts[0].paper = Some(paper);
    for s in [f4(), f16()] {
        t.library.fold_schemes.insert(s.id.clone(), s);
    }
    // The cover's pages follow the body's in the source.
    let source = SourceId(id(SOURCE));
    let meta = t.sources.get_mut(&source).unwrap();
    let mut part = ProductPart::new(cover_part_id(), "Umschlag", PartKind::Cover);
    part.cover = spec;
    for (i, &(w, h)) in cover.iter().enumerate() {
        let (w, h, b) = (w * MM, h * MM, 3.0 * MM);
        let mut page = meta.pages[0].clone();
        page.boxes.media = Rect::new(0.0, 0.0, w + 2.0 * b, h + 2.0 * b);
        page.boxes.bleed = Some(page.boxes.media);
        page.boxes.trim = Some(Rect::new(b, b, b + w, b + h));
        meta.pages.push(PageMeta { ..page });
        t.job.pages.push_back(LogicalPage {
            id: cover_page(i),
            kind: PageKind::Content {
                source,
                page_index: u32::try_from(body + i).unwrap(),
            },
            label: None,
            adjust: PageAdjust::default(),
        });
        part.pages.push_back(cover_page(i));
    }
    t.job.sources[0].page_count = u32::try_from(body + cover.len()).unwrap();
    t.job.products[0].parts.push_back(part);
    t.job.layouts[0].parts = vec![cover_part_id()];
    t
}

fn is_cover(p: &spork_model::Placement, i: usize) -> bool {
    p.logical_page == Some(cover_page(i))
}

fn issues(out: &ImposedJob, code: IssueCode) -> Vec<&spork_model::Issue> {
    out.issues.iter().filter(|i| i.code == code).collect()
}

#[test]
fn the_spine_counts_the_leaves_of_the_body_with_its_blanks() {
    // 90 pages on six F16: 96 pages, 48 leaves of 0.1 mm, plus 1 mm.
    let t = book(90, &[A5; 4], None, signature(&f4()));
    let out = t.impose();
    assert_eq!(out.spines.len(), 1);
    let spine = out.spines[0];
    assert_eq!(spine.leaves, 48);
    assert!(approx(spine.computed.unwrap(), 4.8 * MM));
    assert!(approx(spine.width.unwrap(), 5.8 * MM));
    assert!(issues(&out, IssueCode::SpineWidthChanged).is_empty());
}

#[test]
fn body_pages_outside_signatures_count_for_the_spine() {
    // 20 pages: 1–16 on one F16, 17–20 two-up and duplex on a layout of their own.
    let mut t = book(20, &[A5; 4], None, signature(&f4()));
    t.job.layouts[1]
        .assignment
        .rules
        .push(AssignRule::PageRange {
            range: spork_expr::PageRange::parse("1-16").expect("range"),
        });
    let t = t.layout(
        Generator::NUpSequential {
            rows: 1,
            cols: 2,
            slot_size: Size::new(Length::mm(A5.0), Length::mm(A5.1)),
            order: NUpOrder::ZRow,
            copies_per_page: 1,
            fill_last_sheet: FillLastSheet::Blank,
            duplex_mode: DuplexMode::DuplexPairs,
        },
        (450.0, 320.0),
        WorkStyle::WorkAndBack,
    );
    let out = t.impose();
    let signed: usize = out
        .signature_plan
        .iter()
        .filter(|s| s.part == part_id())
        .map(|s| s.pages.len())
        .sum();
    assert_eq!(signed, 16);
    // 16 pages on the signature and 4 beside it: 10 leaves of 0.1 mm, plus 1 mm.
    let spine = out.spines[0];
    assert_eq!(spine.leaves, 10);
    assert!(approx(spine.computed.unwrap(), 1.0 * MM));
    assert!(approx(spine.width.unwrap(), 2.0 * MM));
}

#[test]
fn the_spine_takes_the_paper_of_a_layout_for_every_part() {
    let mut t = book(90, &[A5; 4], None, signature(&f4()));
    // The body has no paper of its own; the signature layout names no part and has one.
    let paper = t.job.products[0].parts[0].paper.take();
    t.job.layouts[1].parts = Vec::new();
    t.job.layouts[1].sheet.paper = paper;
    let out = t.impose();
    let spine = out.spines[0];
    assert_eq!(spine.leaves, 48);
    assert!(approx(spine.computed.unwrap(), 4.8 * MM));
    assert!(approx(spine.width.unwrap(), 5.8 * MM));
}

#[test]
fn a_cover_of_single_pages_wraps_the_spine() {
    let t = book(90, &[A5; 4], None, signature(&f4()));
    let out = t.impose();
    let sheet = out
        .sheets
        .iter()
        .find(|s| s.part == Some(cover_part_id()))
        .expect("cover sheet");
    // Outside: U4 left, U1 right, the spine width apart.
    let front = &sheet.front.placements;
    let u4 = front.iter().find(|p| is_cover(p, 3)).expect("U4");
    let u1 = front.iter().find(|p| is_cover(p, 0)).expect("U1");
    assert!(u4.trim_rect.x1 < u1.trim_rect.x0);
    let gap = u1.trim_rect.x0 - u4.trim_rect.x1;
    assert!(approx(gap, 5.8 * MM), "gap {}", gap / MM);
    // Two creases at the edges of the spine.
    let mut xs: Vec<f64> = sheet
        .front
        .fold_lines
        .iter()
        .map(|f| f.line.from.x)
        .collect();
    xs.sort_by(f64::total_cmp);
    assert_eq!(xs.len(), 2, "{:?}", sheet.front.fold_lines);
    assert!(approx(xs[0], u4.trim_rect.x1));
    assert!(approx(xs[1], u1.trim_rect.x0));
}

/// One spread page per slot, the slot as wide as the expected spread.
fn spread_layout(spine_mm: f64, flaps_mm: f64) -> Generator {
    Generator::NUpSequential {
        rows: 1,
        cols: 1,
        slot_size: Size::new(
            Length::mm(2.0 * A5.0 + spine_mm + 2.0 * flaps_mm),
            Length::mm(A5.1),
        ),
        order: NUpOrder::ZRow,
        copies_per_page: 1,
        fill_last_sheet: FillLastSheet::Blank,
        duplex_mode: DuplexMode::Off,
    }
}

fn spread_spec(flaps_mm: f64) -> Option<CoverSpec> {
    Some(CoverSpec {
        source: CoverSource::Spread {
            outside: cover_page(0),
            inside: Some(cover_page(1)),
        },
        flaps: (flaps_mm > 0.0).then(|| Flaps {
            front: Length::mm(flaps_mm),
            back: Length::mm(flaps_mm),
        }),
    })
}

#[test]
fn a_cover_spread_gets_creases_at_spine_and_flaps() {
    let w = 2.0 * A5.0 + 5.8 + 160.0;
    let mut t = book(
        90,
        &[(w, A5.1), (w, A5.1)],
        spread_spec(80.0),
        spread_layout(5.8, 80.0),
    );
    t.job.layouts[0].sheet.work_style = WorkStyle::Simplex;
    let out = t.impose();
    assert!(
        issues(&out, IssueCode::SpineWidthMismatch).is_empty(),
        "{:?}",
        out.issues
    );
    assert!(
        issues(&out, IssueCode::PageSizeMismatch).is_empty(),
        "{:?}",
        out.issues
    );
    let sheets: Vec<_> = out
        .sheets
        .iter()
        .filter(|s| s.part == Some(cover_part_id()))
        .collect();
    assert_eq!(sheets.len(), 2);
    // Outside: back flap, U4, spine, U1, front flap; creases from the left at 80, 228,
    // 233.8 and 381.8 mm, the spine ones first.
    let p = &sheets[0].front.placements[0];
    let mut lines: Vec<(f64, u32, FoldDirection)> = sheets[0]
        .front
        .fold_lines
        .iter()
        .map(|f| ((f.line.from.x - p.trim_rect.x0) / MM, f.order, f.direction))
        .collect();
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    let expected = [(80.0, 2), (228.0, 1), (233.8, 1), (381.8, 2)];
    assert_eq!(lines.len(), 4);
    for ((x, order, dir), (ex, eo)) in lines.iter().zip(expected) {
        assert!((x - ex).abs() < 1e-6, "{x} vs {ex}");
        assert_eq!(*order, eo);
        assert_eq!(*dir, FoldDirection::Under);
    }
    // Inside: mirrored, valley folds.
    let inside = &sheets[1].front.fold_lines;
    assert_eq!(inside.len(), 4);
    assert!(inside.iter().all(|f| f.direction == FoldDirection::Over));
}

#[test]
fn a_spread_with_another_spine_width_is_reported() {
    // Delivered with a 4 mm spine; the body needs 5.8 mm.
    let w = 2.0 * A5.0 + 4.0;
    let mut t = book(90, &[(w, A5.1)], spread_spec(0.0), spread_layout(5.8, 0.0));
    if let Some(CoverSpec {
        source: CoverSource::Spread { inside, .. },
        ..
    }) = &mut t.job.products[0].parts[1].cover
    {
        *inside = None;
    }
    t.job.layouts[0].sheet.work_style = WorkStyle::Simplex;
    let out = t.impose();
    let found = issues(&out, IssueCode::SpineWidthMismatch);
    assert_eq!(found.len(), 1, "{:?}", out.issues);
    assert_eq!(found[0].args["expected"], "5.80");
    assert_eq!(found[0].args["actual"], "4.00");
    assert_eq!(found[0].args["diff"], "-1.80");
    // The page sits centred in the slot of the expected width: 0.9 mm short on each side.
    let sheet = out
        .sheets
        .iter()
        .find(|s| s.part == Some(cover_part_id()))
        .unwrap();
    let p = &sheet.front.placements[0];
    let (a, c) = trim_corners(p, (w, A5.1), 3.0);
    assert!(approx(a.x - p.trim_rect.x0, 0.9 * MM));
    assert!(approx(p.trim_rect.x1 - c.x, 0.9 * MM));
}

#[test]
fn a_fixed_spine_that_no_longer_fits_is_reported() {
    let mut t = book(90, &[A5; 4], None, signature(&f4()));
    t.job.products[0].spine = SpineWidth::Fixed {
        width: Length::mm(4.0),
    };
    let out = t.impose();
    let found = issues(&out, IssueCode::SpineWidthChanged);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].args["fixed"], "4.00");
    assert_eq!(found[0].args["computed"], "4.80");
    assert_eq!(found[0].args["diff"], "0.80");
    assert!(approx(out.spines[0].width.unwrap(), 4.0 * MM));
}

/// A suggested cover wraps the spine that the body layouts give: each candidate is planned
/// alone, with the paper and the blank pages of the body's signatures (spec `engine-planung`
/// 4).
#[test]
fn a_suggested_cover_wraps_the_spine_of_the_body_layouts() {
    let mut t = book(90, &[A5; 4], None, signature(&f4()));
    // The body has no paper of its own; its layout has paper of 1 mm. Six 16-page signatures
    // give 48 leaves and a spine of 49 mm.
    let paper = t.job.products[0].parts[0].paper.take().expect("paper");
    if let Some(p) = t.library.papers.get_mut(&paper) {
        p.thickness = PaperThickness::Micrometers { um: 1000.0 };
    }
    t.job.layouts[1].sheet.paper = Some(paper);
    // Only 32 × 45: the open cover of 296 mm and the spine fits across it, not along it.
    for (kind, asset) in [
        (AssetKind::Press, "press.offset-52x74"),
        (AssetKind::SheetFormat, "sheet.32x45"),
    ] {
        let at = AssetRef::new(kind, AssetId::new(asset).expect("id"));
        t.library
            .insert(Library::builtin().get(&at).expect("asset").clone());
    }
    let mut r = SuggestRequest::new(cover_part_id(), layout_id(9));
    r.against_grain = true;
    r.top = 10;
    let out = suggest(
        &Input {
            job: &t.job,
            sources: &t.sources,
            library: &t.library,
            context: &t.context,
            measure: Arc::new(MonoMeasure),
            mark_files: &t.mark_files,
            records: None,
        },
        &r,
    );
    assert_eq!(out.status, SuggestStatus::Ok);
    assert!(!out.list.is_empty());

    // Each suggestion, applied beside the body layout, plans without errors around the spine.
    let job = t.job.clone();
    for s in &out.list {
        t.job = job.clone();
        apply(&mut t.job, s);
        let imposed = t.impose();
        let errors: Vec<_> = imposed
            .issues
            .iter()
            .filter(|i| i.severity == Severity::Error)
            .map(|i| (i.code, i.args.clone()))
            .collect();
        assert!(errors.is_empty(), "{:?}: {errors:?}", s.layout.sheet);
        assert!(approx(imposed.spines[0].width.expect("width"), 49.0 * MM));
        let sheet = imposed
            .sheets
            .iter()
            .find(|s| s.part == Some(cover_part_id()))
            .expect("cover sheet");
        let front = &sheet.front.placements;
        let u4 = front.iter().find(|p| is_cover(p, 3)).expect("U4");
        let u1 = front.iter().find(|p| is_cover(p, 0)).expect("U1");
        // The distance between the two pages, however the sheet turns them.
        let (a, b) = (u1.trim_rect, u4.trim_rect);
        let gap = (a.x0 - b.x1)
            .max(b.x0 - a.x1)
            .max(a.y0 - b.y1)
            .max(b.y0 - a.y1);
        assert!(approx(gap, 49.0 * MM), "gap {}", gap / MM);
    }
}
