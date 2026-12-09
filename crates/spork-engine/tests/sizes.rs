// SPDX-License-Identifier: GPL-3.0-or-later

//! Pages of mixed trimmed sizes (plan 5.16, catalog B08): the engine reports them, groups
//! them by size and splits a layout into one layout per size.

mod common;

use common::*;
use spork_engine::Input;
use spork_engine::MonoMeasure;
use spork_engine::sizes::{size_groups, split_by_size};
use spork_geom::{Length, Quadrant, Rect, Size};
use spork_model::common::Count;
use spork_model::layout::{
    AssignRule, BackPattern, DuplexMode, FillLastSheet, Generator, NUpOrder, Pattern, SlotRotation,
    Spacing, WorkStyle,
};
use spork_model::{IssueCode, SeededIdGen, SourceId};

const A4: (f64, f64) = (210.0, 297.0);
const A5: (f64, f64) = (148.0, 210.0);

fn nup(rows: u32, cols: u32, (w, h): (f64, f64)) -> Generator {
    Generator::NUpSequential {
        rows,
        cols,
        slot_size: Size::new(Length::mm(w), Length::mm(h)),
        order: NUpOrder::ZRow,
        copies_per_page: 1,
        fill_last_sheet: FillLastSheet::Blank,
        duplex_mode: DuplexMode::Off,
    }
}

/// Gives source page `page` (0-based) the trimmed size `size_mm` with 3 mm of bleed.
fn resize(t: &mut TestJob, page: usize, size_mm: (f64, f64)) {
    let (w, h) = (size_mm.0 * MM, size_mm.1 * MM);
    let b = 3.0 * MM;
    let meta = t.sources.get_mut(&SourceId(id(SOURCE))).unwrap();
    let boxes = &mut meta.pages[page].boxes;
    boxes.media = Rect::new(0.0, 0.0, w + 2.0 * b, h + 2.0 * b);
    boxes.bleed = Some(boxes.media);
    boxes.trim = Some(Rect::new(b, b, b + w, b + h));
}

/// Six pages, the third and fifth A5, the rest A4, on a 2-up layout for A4.
fn mixed() -> TestJob {
    let mut t = TestJob::new(6, A4, 3.0).layout(nup(1, 2, A4), (450.0, 320.0), WorkStyle::Simplex);
    resize(&mut t, 2, A5);
    resize(&mut t, 4, A5);
    t
}

fn input(t: &TestJob) -> Input<'_> {
    Input {
        job: &t.job,
        sources: &t.sources,
        library: &t.library,
        context: &t.context,
        measure: std::sync::Arc::new(MonoMeasure),
        mark_files: &t.mark_files,
        records: None,
    }
}

#[test]
fn mixed_sizes_on_one_layout_are_reported_and_grouped() {
    let t = mixed();
    let job = t.impose();
    let issues: Vec<_> = job
        .issues
        .iter()
        .filter(|i| i.code == IssueCode::MixedPageSizes)
        .collect();
    assert_eq!(issues.len(), 1, "{:?}", job.issues);
    assert_eq!(issues[0].args["count"], "2");
    assert_eq!(issues[0].args["sizes"], "210 × 297, 148 × 210");

    let groups = size_groups(&input(&t), layout_id(0));
    assert_eq!(groups.len(), 2);
    assert_eq!(
        groups[0].pages,
        [page_id(0), page_id(1), page_id(3), page_id(5)]
    );
    assert_eq!(groups[1].pages, [page_id(2), page_id(4)]);
    assert!(approx(groups[1].size.w, 148.0 * MM));
    assert!(approx(groups[1].size.h, 210.0 * MM));
}

#[test]
fn a_layout_split_by_size_places_every_page_on_slots_of_its_size() {
    let mut t = mixed();
    let mut ids = SeededIdGen::new("sizes-test", b"");
    let split = split_by_size(&input(&t), layout_id(0), &mut ids).unwrap();
    assert_eq!(split.len(), 2);
    assert_eq!(split[0].id, layout_id(0));
    assert_ne!(split[1].id, layout_id(0));
    assert_eq!(split[1].name, "Layout 0 (148 × 210 mm)");
    assert!(matches!(
        split[1].assignment.rules.as_slice(),
        [AssignRule::PageSize { .. }]
    ));
    t.job.layouts = split.into_iter().collect();

    let job = t.impose();
    assert!(
        !job.issues.iter().any(|i| matches!(
            i.code,
            IssueCode::MixedPageSizes | IssueCode::PageSizeMismatch
        )),
        "{:?}",
        job.issues
    );
    let mut placed = Vec::new();
    for sheet in &job.sheets {
        let (size, pages): ((f64, f64), &[usize]) = if sheet.id.layout == layout_id(0) {
            (A4, &[1, 2, 4, 6])
        } else {
            (A5, &[3, 5])
        };
        for p in sheet.front.placements.iter().filter(|p| p.source.is_some()) {
            let n = page_no(p).unwrap();
            assert!(pages.contains(&n), "page {n} on the wrong layout");
            assert!(approx(p.trim_rect.width(), size.0 * MM));
            assert!(approx(p.trim_rect.height(), size.1 * MM));
            placed.push(n);
        }
        assert_trims_on_slots(sheet, size, 3.0);
    }
    placed.sort_unstable();
    assert_eq!(placed, [1, 2, 3, 4, 5, 6]);
}

#[test]
fn split_step_and_repeat_drops_rows_and_columns_set_for_the_old_slot() {
    let a4 = Size::new(Length::mm(A4.0), Length::mm(A4.1));
    let generator = Generator::StepRepeat {
        rows: Count::Fixed(2),
        cols: Count::Fixed(2),
        slot_size: a4,
        rotation: SlotRotation::Fixed {
            rotation: Quadrant::R0,
        },
        spacing: Spacing::default(),
        row_heights: Some(vec![a4.h; 2]),
        col_widths: Some(vec![a4.w; 2]),
        front: Pattern::SamePage,
        back: BackPattern::None,
        fill_last_sheet: FillLastSheet::Blank,
    };
    let mut t = TestJob::new(6, A4, 3.0).layout(generator, (450.0, 640.0), WorkStyle::Simplex);
    resize(&mut t, 2, A5);
    resize(&mut t, 4, A5);
    let mut ids = SeededIdGen::new("sizes-test", b"");
    let split = split_by_size(&input(&t), layout_id(0), &mut ids).unwrap();
    let dims = |l: &spork_model::Layout| match &l.generator {
        Generator::StepRepeat {
            row_heights,
            col_widths,
            ..
        } => (row_heights.clone(), col_widths.clone()),
        _ => unreachable!(),
    };
    // A4 keeps the rows and columns set for it; A5 gets slots of its own size.
    assert_eq!(dims(&split[0]), (Some(vec![a4.h; 2]), Some(vec![a4.w; 2])));
    assert_eq!(dims(&split[1]), (None, None));
    t.job.layouts = split.into_iter().collect();

    let job = t.impose();
    assert!(
        !job.issues
            .iter()
            .any(|i| i.code == IssueCode::PageSizeMismatch),
        "{:?}",
        job.issues
    );
    for sheet in &job.sheets {
        let size = if sheet.id.layout == layout_id(0) {
            A4
        } else {
            A5
        };
        for p in sheet.front.placements.iter().filter(|p| p.source.is_some()) {
            assert!(approx(p.trim_rect.width(), size.0 * MM));
            assert!(approx(p.trim_rect.height(), size.1 * MM));
        }
        assert_trims_on_slots(sheet, size, 3.0);
    }
}

#[test]
fn pages_of_one_size_need_no_split() {
    let t = TestJob::new(4, A4, 3.0).layout(nup(1, 2, A4), (450.0, 320.0), WorkStyle::Simplex);
    let mut ids = SeededIdGen::new("sizes-test", b"");
    assert!(split_by_size(&input(&t), layout_id(0), &mut ids).is_none());
    assert!(
        !t.impose()
            .issues
            .iter()
            .any(|i| i.code == IssueCode::MixedPageSizes)
    );
}
