// SPDX-License-Identifier: GPL-3.0-or-later

//! Folded products without binding (plan 5.21): the built-in flyer schemes, fold lines on
//! montage pages, the width check, and single panels in a repeated block.

mod common;

use common::{MM, TestJob, approx, page_no};
use spork_engine::fold::{Panels, SpineSide, simulate_sized};
use spork_geom::{Insets, Length, Size};
use spork_library::Library;
use spork_model::common::{Count, Grid};
use spork_model::imposed::FoldLine;
use spork_model::job::{ProductKind, SizeSpec};
use spork_model::layout::{
    BackPattern, BlockContent, Collect, FillLastSheet, Generator, Pattern, SheetSizeSpec,
    SignaturePlan, SlotRotation, Spacing, StripCellParams, WorkStyle,
};
use spork_model::marks::{FoldAxis, FoldDirection, FoldScheme};
use spork_model::{
    Asset, AssetId, AssetKind, AssetRef, ImposedSheet, IssueCode, IssueLoc, Placement, Severity,
};

/// DIN long, closed.
const DL: (f64, f64) = (99.0, 210.0);

fn builtin(id: &str) -> FoldScheme {
    let lib = Library::builtin();
    let r = AssetRef::new(AssetKind::FoldScheme, AssetId::new(id).expect("id"));
    match lib.get(&r).expect(id) {
        Asset::FoldScheme(s) => s.clone(),
        other => panic!("{id} is {other:?}"),
    }
}

/// A folded product of `pages` pages of `size_mm` with the built-in scheme `fold`; closed size
/// `closed_mm` if given.
fn flyer(pages: usize, size_mm: (f64, f64), fold: &str, closed_mm: Option<(f64, f64)>) -> TestJob {
    let mut t = TestJob::new(pages, size_mm, 3.0);
    let id = AssetId::new(fold).expect("id");
    let product = &mut t.job.products[0];
    product.kind = ProductKind::Folded { fold: id.clone() };
    if let Some((w, h)) = closed_mm {
        product.finished_size = SizeSpec::Fixed {
            size: Size::new(Length::mm(w), Length::mm(h)),
        };
    }
    t.library.fold_schemes.insert(id, builtin(fold));
    t
}

/// Montage pages side by side in `rows` rows: outsides on the front, insides on the back.
fn montage_layout(t: TestJob, slot_mm: (f64, f64), rows: u32) -> TestJob {
    let generator = Generator::StepRepeat {
        rows: Count::Fixed(rows),
        cols: Count::Fixed(1),
        slot_size: Size::new(Length::mm(slot_mm.0), Length::mm(slot_mm.1)),
        rotation: SlotRotation::default(),
        spacing: Spacing::default(),
        row_heights: None,
        col_widths: None,
        front: Pattern::SamePage,
        back: BackPattern::DuplexPairs,
        fill_last_sheet: FillLastSheet::Blank,
    };
    t.layout(generator, (320.0, 450.0), WorkStyle::WorkAndBack)
}

fn back(sheet: &ImposedSheet) -> &[Placement] {
    &sheet.back.as_ref().expect("back").placements
}

fn back_folds(sheet: &ImposedSheet) -> &[FoldLine] {
    &sheet.back.as_ref().expect("back").fold_lines
}

/// The vertical fold lines over the trim of `p`: (distance from its left edge in mm,
/// direction, order), from the left.
fn folds_over(p: &Placement, lines: &[FoldLine]) -> Vec<(f64, FoldDirection, u32)> {
    let t = p.trim_rect;
    let mut out: Vec<(f64, FoldDirection, u32)> = lines
        .iter()
        .filter(|f| {
            approx(f.line.from.x, f.line.to.x)
                && f.line.from.x > t.x0
                && f.line.from.x < t.x1
                && approx(f.line.from.y.min(f.line.to.y), t.y0)
                && approx(f.line.from.y.max(f.line.to.y), t.y1)
        })
        .map(|f| ((f.line.from.x - t.x0) / MM, f.direction, f.order))
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn builtin_flyer_schemes_fold_to_one_stack() {
    use FoldDirection::{Over, Under};
    for (id, lines) in [
        // (line, direction, fold) from the left, as seen on the outside.
        ("fold.roll-6", vec![(1, Under, 0), (2, Under, 1)]),
        ("fold.zigzag-6", vec![(1, Under, 0), (2, Over, 1)]),
        (
            "fold.roll-8",
            vec![(1, Under, 0), (2, Under, 1), (3, Under, 2)],
        ),
        (
            "fold.zigzag-8",
            vec![(1, Under, 0), (2, Over, 1), (3, Under, 2)],
        ),
        (
            "fold.gate-8",
            vec![(1, Under, 1), (2, Under, 2), (3, Under, 0)],
        ),
    ] {
        let scheme = builtin(id);
        let panels = Panels::of(&scheme, Size::new(DL.0 * MM, DL.1 * MM));
        let layout = simulate_sized(&scheme, SpineSide::Left, &panels)
            .unwrap_or_else(|e| panic!("{id}: {e}"));
        let mut found: Vec<(u32, FoldDirection, u32)> = layout
            .creases
            .iter()
            .map(|c| {
                assert_eq!(c.axis, FoldAxis::V, "{id}");
                (c.line, c.direction, c.fold)
            })
            .collect();
        found.sort_by_key(|c| c.0);
        assert_eq!(found, lines, "{id}");
    }

    let cross = builtin("fold.cross-8");
    let layout = simulate_sized(
        &cross,
        SpineSide::Left,
        &Panels::of(&cross, Size::new(DL.0 * MM, DL.1 * MM)),
    )
    .expect("cross fold");
    assert_eq!(layout.pages(), 8);
    assert!(
        layout
            .creases
            .iter()
            .any(|c| c.axis == FoldAxis::H && c.fold == 0)
    );
    assert!(
        layout
            .creases
            .iter()
            .any(|c| c.axis == FoldAxis::V && c.fold == 1)
    );
}

#[test]
fn panels_folded_in_are_shorter() {
    let page = Size::new(DL.0 * MM, DL.1 * MM);
    let widths = |id: &str| -> Vec<f64> {
        Panels::of(&builtin(id), page)
            .cols
            .iter()
            .map(|w| w / MM)
            .collect()
    };
    let expect = |got: Vec<f64>, want: &[f64]| {
        assert_eq!(got.len(), want.len());
        assert!(got.iter().zip(want).all(|(a, b)| close(*a, *b)), "{got:?}");
    };
    expect(widths("fold.roll-6"), &[97.0, 99.0, 99.0]);
    expect(widths("fold.roll-8"), &[95.0, 97.0, 99.0, 99.0]);
    expect(widths("fold.gate-8"), &[97.0, 99.0, 99.0, 97.0]);
    expect(widths("fold.zigzag-6"), &[99.0, 99.0, 99.0]);
}

#[test]
fn montage_pages_get_fold_lines_at_their_panels() {
    use FoldDirection::{Over, Under};
    // Roll fold, DIN long: panels 97 + 99 + 99 = 295 mm.
    let t = montage_layout(
        flyer(2, (295.0, 210.0), "fold.roll-6", Some(DL)),
        (295.0, 210.0),
        2,
    );
    let job = t.impose();
    assert!(
        job.issues
            .iter()
            .all(|i| i.code != IssueCode::PageSizeMismatch && i.code != IssueCode::SpreadsDetected),
        "{:?}",
        job.issues
    );
    let sheet = &job.sheets[0];
    let front = &sheet.front.placements;
    assert_eq!(front.len(), 2);
    for p in front {
        assert_eq!(page_no(p), Some(1));
        let folds = folds_over(p, &sheet.front.fold_lines);
        let (at, dirs): (Vec<f64>, Vec<(FoldDirection, u32)>) =
            folds.iter().map(|(x, d, o)| (*x, (*d, *o))).unzip();
        assert!(close(at[0], 97.0) && close(at[1], 196.0), "{at:?}");
        assert_eq!(dirs, [(Under, 1), (Under, 2)]);
    }
    // The inside: the same lines seen from the other side.
    for p in back(sheet) {
        assert_eq!(page_no(p), Some(2));
        let folds = folds_over(p, back_folds(sheet));
        let (at, dirs): (Vec<f64>, Vec<(FoldDirection, u32)>) =
            folds.iter().map(|(x, d, o)| (*x, (*d, *o))).unzip();
        assert!(close(at[0], 99.0) && close(at[1], 198.0), "{at:?}");
        assert_eq!(dirs, [(Over, 2), (Over, 1)]);
    }
    assert_eq!(sheet.front.fold_lines.len(), 4);
    assert_eq!(back_folds(sheet).len(), 4);
}

#[test]
fn montage_width_is_checked_against_the_panels() {
    // 297 mm delivered, 295 mm needed.
    let t = montage_layout(
        flyer(2, (297.0, 210.0), "fold.roll-6", Some(DL)),
        (297.0, 210.0),
        1,
    );
    let job = t.impose();
    // Both pages once each: 2 mm = 5.67 pt too wide, as high as the panels.
    let found: Vec<(&IssueLoc, &str, &str)> = job
        .issues
        .iter()
        .filter(|i| i.code == IssueCode::PageSizeMismatch)
        .map(|i| (&i.location, i.args["dw"].as_str(), i.args["dh"].as_str()))
        .collect();
    assert_eq!(found.len(), 2, "{:?}", job.issues);
    assert_ne!(found[0].0, found[1].0);
    assert!(
        found.iter().all(|f| f.1 == "5.67" && f.2 == "0.00"),
        "{found:?}"
    );
}

#[test]
fn without_a_size_the_panels_follow_the_page() {
    // 297 mm open: equal panels of 99.67 mm, the one folded in 2 mm shorter.
    let t = montage_layout(
        flyer(2, (297.0, 210.0), "fold.roll-6", None),
        (297.0, 210.0),
        1,
    );
    let job = t.impose();
    assert!(
        job.issues
            .iter()
            .all(|i| i.code != IssueCode::PageSizeMismatch),
        "{:?}",
        job.issues
    );
    let sheet = &job.sheets[0];
    let p = &sheet.front.placements[0];
    let at: Vec<f64> = folds_over(p, &sheet.front.fold_lines)
        .iter()
        .map(|f| f.0)
        .collect();
    let panel = 299.0 / 3.0;
    assert!(
        close(at[0], panel - 2.0) && close(at[1], 2.0 * panel - 2.0),
        "{at:?}"
    );
}

#[test]
fn a_missing_fold_scheme_is_reported_once() {
    let mut t = montage_layout(
        flyer(2, (295.0, 210.0), "fold.roll-6", Some(DL)),
        (295.0, 210.0),
        2,
    );
    t.library.fold_schemes.clear();
    let job = t.impose();
    let missing = job
        .issues
        .iter()
        .filter(|i| i.code == IssueCode::PresetMissing)
        .count();
    assert_eq!(missing, 1, "{:?}", job.issues);
    assert!(job.sheets[0].front.fold_lines.is_empty());
}

#[test]
fn single_panels_on_a_sheet_from_the_layout_make_one_open_flyer() {
    // What a new signature layout of a folded product is (the quick start of a folded flyer):
    // the product's fold, one open flyer as the block, the sheet from the layout.
    let mut t = flyer(6, DL, "fold.zigzag-6", Some(DL));
    let generator = Generator::Signature {
        scheme: AssetId::new("fold.zigzag-6").expect("id"),
        n_up: Grid { cols: 1, rows: 1 },
        block_content: BlockContent::Repeat,
        collect: Collect::Gathering,
        sheets_per_section: Count::Auto,
        signature_plan: SignaturePlan::default(),
        blanks: Default::default(),
        cell: StripCellParams::default(),
    };
    t = t.layout(generator, (320.0, 450.0), WorkStyle::WorkAndBack);
    t.last_layout().sheet.sheet_size = SheetSizeSpec::FromLayout {
        margins: Insets::uniform(Length::mm(0.0)),
    };
    let job = t.impose();
    assert_eq!(job.sheets.len(), 1, "{:?}", job.issues);
    let sheet = &job.sheets[0];
    assert_eq!(sheet.yield_per_sheet, 1);
    assert_eq!(sheet.front.placements.len(), 3, "{:?}", job.issues);
    assert_eq!(back(sheet).len(), 3);
    assert!(
        job.issues.iter().all(|i| i.severity != Severity::Error),
        "{:?}",
        job.issues
    );
}

#[test]
fn single_panels_fold_into_a_repeated_block() {
    // Six DIN long panels, the open flyer twice on the sheet.
    let mut t = flyer(6, DL, "fold.roll-6", Some(DL));
    let generator = Generator::Signature {
        scheme: AssetId::new("fold.roll-6").expect("id"),
        n_up: Grid { cols: 1, rows: 2 },
        block_content: BlockContent::Repeat,
        collect: Collect::Gathering,
        sheets_per_section: Count::Auto,
        signature_plan: SignaturePlan::default(),
        blanks: Default::default(),
        // The copies a cut apart, so that each keeps its bleed.
        cell: StripCellParams {
            cut_gutter_h: Length::mm(6.0),
            cut_gutter_v: Length::mm(6.0),
            ..StripCellParams::default()
        },
    };
    t = t.layout(generator, (320.0, 450.0), WorkStyle::WorkAndBack);
    let job = t.impose();
    assert_eq!(job.sheets.len(), 1, "{:?}", job.issues);
    let sheet = &job.sheets[0];
    // Each open flyer: three panels in a row, the one folded in 2 mm narrower; all six pages
    // on both copies.
    for side in [&sheet.front.placements[..], back(sheet)] {
        assert_eq!(side.len(), 6);
        let mut widths: Vec<f64> = side.iter().map(|p| p.trim_rect.width() / MM).collect();
        widths.sort_by(f64::total_cmp);
        let want = [97.0, 97.0, 99.0, 99.0, 99.0, 99.0];
        assert!(
            widths.iter().zip(want).all(|(a, b)| close(*a, b)),
            "{widths:?}"
        );
    }
    let mut pages: Vec<usize> = sheet
        .front
        .placements
        .iter()
        .chain(back(sheet))
        .filter_map(page_no)
        .collect();
    pages.sort_unstable();
    let twice: Vec<usize> = (1..=6).flat_map(|p| [p, p]).collect();
    assert_eq!(pages, twice);
    // The signature's own fold lines, two per flyer, and no montage lines on top.
    assert_eq!(sheet.front.fold_lines.len(), 4);
    assert_eq!(job.sheets[0].yield_per_sheet, 2);
    // The panels stay joined at their folds: no bleed there by design. All pages came 99 mm
    // wide, so both faces of the panel folded in are 2 mm too wide.
    assert!(
        job.issues
            .iter()
            .all(|i| i.code != IssueCode::BleedClippedByNeighbor),
        "{:?}",
        job.issues
    );
    let too_wide: Vec<&IssueLoc> = job
        .issues
        .iter()
        .filter(|i| i.code == IssueCode::PageSizeMismatch)
        .map(|i| {
            assert_eq!(i.args["dw"], "5.67");
            assert_eq!(i.args["dh"], "0.00");
            &i.location
        })
        .collect();
    assert_eq!(too_wide.len(), 2, "{:?}", job.issues);
    assert_ne!(too_wide[0], too_wide[1]);

    // Copies without a cut gutter between them lose their bleed: that is reported.
    if let Generator::Signature { cell, .. } = &mut t.last_layout().generator {
        cell.cut_gutter_h = Length::ZERO;
        cell.cut_gutter_v = Length::ZERO;
    }
    let job = t.impose();
    assert!(
        job.issues
            .iter()
            .any(|i| i.code == IssueCode::BleedClippedByNeighbor)
    );
}

#[test]
fn montage_pages_twice_as_wide_are_no_spreads() {
    use spork_model::marks::{Fold, FoldPart, FoldPosition};
    // A single fold: the montage page is twice the closed size, like a reader spread.
    let mut t = TestJob::new(2, (198.0, 210.0), 3.0);
    let id = AssetId::new("fold.half-4").expect("id");
    let product = &mut t.job.products[0];
    product.kind = ProductKind::Folded { fold: id.clone() };
    product.finished_size = SizeSpec::Fixed {
        size: Size::new(Length::mm(99.0), Length::mm(210.0)),
    };
    t.library.fold_schemes.insert(
        id.clone(),
        FoldScheme {
            id,
            name: "Einfacher Falz".into(),
            pages: 4,
            grid: Grid { cols: 2, rows: 1 },
            folds: vec![Fold {
                axis: FoldAxis::V,
                at: FoldPosition::Fraction { value: 0.5 },
                direction: FoldDirection::Under,
                which: FoldPart::First,
            }],
            panels: vec![],
            spine_fold_index: None,
            jdf_name: None,
        },
    );
    let job = montage_layout(t, (198.0, 210.0), 2).impose();
    assert!(
        job.issues
            .iter()
            .all(|i| i.code != IssueCode::SpreadsDetected),
        "{:?}",
        job.issues
    );
    let sheet = &job.sheets[0];
    let p = &sheet.front.placements[0];
    let at: Vec<f64> = folds_over(p, &sheet.front.fold_lines)
        .iter()
        .map(|f| f.0)
        .collect();
    assert_eq!(at.len(), 1);
    assert!(close(at[0], 99.0), "{at:?}");
}
