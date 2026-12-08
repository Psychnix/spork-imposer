// SPDX-License-Identifier: GPL-3.0-or-later

//! Step and repeat (plan 5.6): auto-fit, Dutch cut, rotation per row, patterns, pitch grids.

mod common;

use common::*;
use spork_geom::{Length, Point, Quadrant, Rotation, Side, Size};
use spork_model::layout::{
    BackPattern, FillLastSheet, Generator, Pattern, SlotKey, SlotOverride, SlotRotation, Spacing,
    WorkStyle,
};
use spork_model::{Count, IssueCode};

fn step(rows: Count, cols: Count, w: f64, h: f64, rotation: SlotRotation) -> Generator {
    Generator::StepRepeat {
        rows,
        cols,
        slot_size: Size::new(Length::mm(w), Length::mm(h)),
        rotation,
        spacing: Spacing::default(),
        row_heights: None,
        col_widths: None,
        front: Pattern::SamePage,
        back: BackPattern::None,
        fill_last_sheet: FillLastSheet::Blank,
    }
}

fn set(t: &mut TestJob, f: impl FnOnce(&mut Pattern, &mut BackPattern, &mut FillLastSheet)) {
    if let Generator::StepRepeat {
        front,
        back,
        fill_last_sheet,
        ..
    } = &mut t.last_layout().generator
    {
        f(front, back, fill_last_sheet);
    }
}

#[test]
fn auto_fit_in_one_rotation() {
    let t = TestJob::new(1, (85.0, 55.0), 0.0).layout(
        step(
            Count::Auto,
            Count::Auto,
            85.0,
            55.0,
            SlotRotation::Fixed {
                rotation: Quadrant::R0,
            },
        ),
        (320.0, 450.0),
        WorkStyle::Simplex,
    );
    let job = t.impose();
    assert_eq!(job.sheets.len(), 1);
    assert_eq!(job.sheets[0].front.placements.len(), 24);
    assert_eq!(job.sheets[0].yield_per_sheet, 24);
    assert!(
        pages_of(&job.sheets[0].front.placements)
            .iter()
            .all(|&p| p == 1)
    );
    assert_trims_on_slots(&job.sheets[0], (85.0, 55.0), 0.0);
}

#[test]
fn auto_best_finds_a_dutch_cut() {
    let t = TestJob::new(1, (85.0, 55.0), 0.0).layout(
        step(Count::Auto, Count::Auto, 85.0, 55.0, SlotRotation::AutoBest),
        (320.0, 450.0),
        WorkStyle::Simplex,
    );
    let job = t.impose();
    let s = &job.sheets[0];
    // All upright: 24, all turned: 25; three upright columns and one turned: 29.
    assert_eq!(s.front.placements.len(), 29);
    assert_trims_on_slots(s, (85.0, 55.0), 0.0);
    assert!(
        job.issues
            .iter()
            .all(|i| i.severity != spork_model::Severity::Error)
    );
    let turned = s
        .front
        .labels
        .iter()
        .filter(|l| l.rotation.is_sideways())
        .count();
    assert_eq!(turned, 5);
}

#[test]
fn rotation_per_row_meets_head_to_head() {
    let t = TestJob::new(1, (100.0, 50.0), 0.0).layout(
        step(
            Count::Fixed(2),
            Count::Fixed(3),
            100.0,
            50.0,
            SlotRotation::PerRow {
                rotations: vec![Quadrant::R180, Quadrant::R0],
            },
        ),
        (320.0, 225.0),
        WorkStyle::Simplex,
    );
    let job = t.impose();
    let p = &job.sheets[0].front.placements;
    assert_eq!(p.len(), 6);
    // Top row upside down, bottom row upright.
    let (a, c) = trim_corners(&p[0], (100.0, 50.0), 0.0);
    assert!(a.y > c.y);
    let (a, c) = trim_corners(&p[3], (100.0, 50.0), 0.0);
    assert!(a.y < c.y);
}

#[test]
fn sequence_with_copies_and_cycle() {
    let mut t = TestJob::new(5, (85.0, 55.0), 0.0).layout(
        step(
            Count::Fixed(2),
            Count::Fixed(2),
            85.0,
            55.0,
            SlotRotation::default(),
        ),
        (320.0, 450.0),
        WorkStyle::Simplex,
    );
    set(&mut t, |front, _, fill| {
        *front = Pattern::Sequence { copies_per_page: 2 };
        *fill = FillLastSheet::Cycle;
    });
    let job = t.impose();
    assert_eq!(job.sheets.len(), 3);
    assert_eq!(pages_of(&job.sheets[0].front.placements), [1, 1, 2, 2]);
    assert_eq!(pages_of(&job.sheets[2].front.placements), [5, 5, 1, 1]);
}

#[test]
fn one_page_per_row_and_a_matrix() {
    let mut t = TestJob::new(4, (85.0, 55.0), 0.0).layout(
        step(
            Count::Fixed(2),
            Count::Fixed(3),
            85.0,
            55.0,
            SlotRotation::default(),
        ),
        (320.0, 450.0),
        WorkStyle::Simplex,
    );
    set(&mut t, |front, _, _| *front = Pattern::PerRow);
    let job = t.impose();
    assert_eq!(
        pages_of(&job.sheets[0].front.placements),
        [1, 1, 1, 2, 2, 2]
    );
    assert_eq!(job.sheets.len(), 2);

    set(&mut t, |front, _, _| {
        *front = Pattern::Matrix {
            cells: vec![
                vec![Some(1), Some(2), None],
                vec![Some(2), Some(1), Some(1)],
            ],
        };
    });
    let job = t.impose();
    assert_eq!(job.sheets.len(), 2);
    assert_eq!(
        pages_of(&job.sheets[1].front.placements),
        [3, 4, 0, 4, 3, 3]
    );
}

#[test]
fn matrices_on_both_sides_share_the_page_group() {
    let mut t = TestJob::new(8, (85.0, 55.0), 0.0).layout(
        step(
            Count::Fixed(1),
            Count::Fixed(2),
            85.0,
            55.0,
            SlotRotation::default(),
        ),
        (320.0, 450.0),
        WorkStyle::WorkAndBack,
    );
    set(&mut t, |front, back, _| {
        *front = Pattern::Matrix {
            cells: vec![vec![Some(1), Some(3)]],
        };
        *back = BackPattern::Matrix {
            cells: vec![vec![Some(2), Some(4)]],
        };
    });
    let job = t.impose();
    // Four pages a sheet: 1 and 3 on the front with 2 and 4 behind them, then 5 to 8.
    assert_eq!(job.sheets.len(), 2);
    let sides = |s: usize| {
        let sheet = &job.sheets[s];
        (
            pages_of(&sheet.front.placements),
            pages_of(&sheet.back.as_ref().expect("back").placements),
        )
    };
    assert_eq!(sides(0), (vec![1, 3], vec![2, 4]));
    assert_eq!(sides(1), (vec![5, 7], vec![6, 8]));
}

#[test]
fn the_same_back_for_every_card() {
    let mut t = TestJob::new(4, (85.0, 55.0), 0.0).layout(
        step(
            Count::Fixed(2),
            Count::Fixed(2),
            85.0,
            55.0,
            SlotRotation::default(),
        ),
        (320.0, 450.0),
        WorkStyle::WorkAndBack,
    );
    set(&mut t, |front, back, _| {
        *front = Pattern::Sequence { copies_per_page: 1 };
        *back = BackPattern::SamePage { page: page_id(3) };
    });
    let job = t.impose();
    assert_eq!(job.sheets.len(), 1);
    let s = &job.sheets[0];
    assert_eq!(pages_of(&s.front.placements), [1, 2, 3, 0]);
    assert_eq!(pages_of(&s.back.as_ref().unwrap().placements), [4, 4, 4, 0]);
}

#[test]
fn duplex_pairs_back_each_card() {
    let mut t = TestJob::new(4, (85.0, 55.0), 0.0).layout(
        step(
            Count::Fixed(1),
            Count::Fixed(2),
            85.0,
            55.0,
            SlotRotation::default(),
        ),
        (320.0, 450.0),
        WorkStyle::WorkAndBack,
    );
    set(&mut t, |front, back, _| {
        *front = Pattern::Sequence { copies_per_page: 1 };
        *back = BackPattern::DuplexPairs;
    });
    let job = t.impose();
    let s = &job.sheets[0];
    assert_eq!(pages_of(&s.front.placements), [1, 3]);
    assert_eq!(pages_of(&s.back.as_ref().unwrap().placements), [2, 4]);
    // Slot 0 is on the left of the front; its back is on the right of the back.
    let (f, b) = (
        &s.front.placements[0],
        &s.back.as_ref().unwrap().placements[0],
    );
    assert!(approx(f.trim_rect.x0, s.paper_rect.x1 - b.trim_rect.x1));
}

#[test]
fn a_label_sheet_by_pitch() {
    let mut t = TestJob::new(1, (70.0, 36.0), 0.0).layout(
        step(
            Count::Auto,
            Count::Auto,
            70.0,
            36.0,
            SlotRotation::default(),
        ),
        (210.0, 297.0),
        WorkStyle::Simplex,
    );
    if let Generator::StepRepeat { spacing, .. } = &mut t.last_layout().generator {
        *spacing = Spacing::Pitch {
            x: Length::mm(70.0),
            y: Length::mm(36.0),
            origin: Point::new(Length::ZERO, Length::mm(4.5)),
        };
    }
    let job = t.impose();
    let p = &job.sheets[0].front.placements;
    assert_eq!(p.len(), 24);
    assert!(approx(p[0].trim_rect.x0, 0.0));
    assert!(approx(p[0].trim_rect.y1, (297.0 - 4.5) * MM));
    assert!(approx(p[23].trim_rect.x1, 210.0 * MM));
}

#[test]
fn row_heights_and_column_widths() {
    let mut t = TestJob::new(1, (85.0, 55.0), 0.0).layout(
        step(
            Count::Fixed(2),
            Count::Fixed(2),
            85.0,
            55.0,
            SlotRotation::default(),
        ),
        (320.0, 450.0),
        WorkStyle::Simplex,
    );
    if let Generator::StepRepeat {
        row_heights,
        col_widths,
        ..
    } = &mut t.last_layout().generator
    {
        *row_heights = Some(vec![Length::mm(60.0)]);
        *col_widths = Some(vec![Length::mm(85.0), Length::mm(90.0)]);
    }
    let job = t.impose();
    let p = &job.sheets[0].front.placements;
    assert!(approx(p[0].trim_rect.height(), 60.0 * MM));
    assert!(approx(p[2].trim_rect.height(), 55.0 * MM));
    assert!(approx(p[1].trim_rect.width(), 90.0 * MM));
}

#[test]
fn work_and_turn_auto_fits_half_the_sheet() {
    let mut t = TestJob::new(2, (85.0, 55.0), 0.0).layout(
        step(
            Count::Auto,
            Count::Auto,
            85.0,
            55.0,
            SlotRotation::default(),
        ),
        (320.0, 450.0),
        WorkStyle::WorkAndTurn,
    );
    set(&mut t, |front, back, _| {
        *front = Pattern::SamePage;
        *back = BackPattern::DuplexPairs;
    });
    let job = t.impose();
    let s = &job.sheets[0];
    // Half the sheet: one column of 85 mm in 160 mm, eight rows; the other half is the back.
    assert_eq!(s.front.placements.len(), 16);
    let pages = pages_of(&s.front.placements);
    assert!(pages[..8].iter().all(|&p| p == 1));
    assert!(pages[8..].iter().all(|&p| p == 2));
    assert_eq!(s.yield_per_sheet, 16);
}

#[test]
fn a_slot_larger_than_the_sheet_is_reported() {
    let t = TestJob::new(1, (100.0, 100.0), 0.0).layout(
        step(
            Count::Auto,
            Count::Auto,
            100.0,
            100.0,
            SlotRotation::AutoBest,
        ),
        (50.0, 50.0),
        WorkStyle::Simplex,
    );
    let job = t.impose();
    assert_eq!(job.sheets.len(), 1);
    assert_eq!(job.sheets[0].front.placements.len(), 1);
    assert!(
        job.issues
            .iter()
            .any(|i| i.code == IssueCode::SheetTooSmall)
    );
}

#[test]
fn a_pitched_grid_on_work_and_turn_keeps_to_the_work_half() {
    let mut t = TestJob::new(2, (50.0, 50.0), 0.0).layout(
        step(
            Count::Auto,
            Count::Auto,
            50.0,
            50.0,
            SlotRotation::Fixed {
                rotation: Quadrant::R0,
            },
        ),
        (200.0, 200.0),
        WorkStyle::WorkAndTurn,
    );
    if let Generator::StepRepeat { spacing, .. } = &mut t.last_layout().generator {
        *spacing = Spacing::Pitch {
            x: Length::mm(50.0),
            y: Length::mm(50.0),
            origin: Point::new(Length::ZERO, Length::ZERO),
        };
    }
    set(&mut t, |front, back, _| {
        *front = Pattern::SamePage;
        *back = BackPattern::DuplexPairs;
    });
    let job = t.impose();
    let p = &job.sheets[0].front.placements;
    // Two columns of four on the left half, their backs turned onto the right half.
    assert_eq!(p.len(), 16);
    assert!(p[..8].iter().all(|p| p.trim_rect.x1 <= 100.0 * MM + 1e-6));
    assert!(p[8..].iter().all(|p| p.trim_rect.x0 >= 100.0 * MM - 1e-6));
    assert!(!job.issues.iter().any(|i| i.code == IssueCode::SlotOverlap));
}

#[test]
fn automatic_counts_follow_row_heights_and_column_widths() {
    let mut t = TestJob::new(1, (50.0, 50.0), 0.0).layout(
        step(
            Count::Auto,
            Count::Auto,
            50.0,
            50.0,
            SlotRotation::Fixed {
                rotation: Quadrant::R0,
            },
        ),
        (200.0, 200.0),
        WorkStyle::Simplex,
    );
    if let Generator::StepRepeat {
        row_heights,
        col_widths,
        ..
    } = &mut t.last_layout().generator
    {
        *row_heights = Some(vec![Length::mm(100.0); 4]);
        *col_widths = Some(vec![Length::mm(50.0), Length::mm(120.0)]);
    }
    let job = t.impose();
    // Two rows of 100 mm; a column of 50 mm and one of 120 mm.
    assert_eq!(job.sheets[0].front.placements.len(), 4);
    assert!(
        !job.issues
            .iter()
            .any(|i| i.code == IssueCode::SheetTooSmall)
    );
}

fn pitch(t: &mut TestJob, x: f64, y: f64) {
    if let Generator::StepRepeat { spacing, .. } = &mut t.last_layout().generator {
        *spacing = Spacing::Pitch {
            x: Length::mm(x),
            y: Length::mm(y),
            origin: Point::new(Length::ZERO, Length::ZERO),
        };
    }
}

#[test]
fn a_pitched_grid_sizes_its_cells_by_rows_and_columns() {
    let mut t = TestJob::new(1, (50.0, 50.0), 0.0).layout(
        step(
            Count::Auto,
            Count::Auto,
            50.0,
            50.0,
            SlotRotation::Fixed {
                rotation: Quadrant::R0,
            },
        ),
        (300.0, 200.0),
        WorkStyle::Simplex,
    );
    pitch(&mut t, 100.0, 60.0);
    if let Generator::StepRepeat {
        row_heights,
        col_widths,
        ..
    } = &mut t.last_layout().generator
    {
        *row_heights = Some(vec![Length::mm(50.0), Length::mm(50.0), Length::mm(90.0)]);
        *col_widths = Some(vec![Length::mm(100.0)]);
    }
    let job = t.impose();
    let p = &job.sheets[0].front.placements;
    // The third row would end 210 mm down: two rows of three columns.
    assert_eq!(p.len(), 6);
    // The first column is 100 mm wide, the others take the slot width; the pitch places them.
    let widths: Vec<f64> = p[..3].iter().map(|p| p.trim_rect.width() / MM).collect();
    assert!(
        approx(widths[0], 100.0) && approx(widths[1], 50.0) && approx(widths[2], 50.0),
        "{widths:?}"
    );
    assert!(approx(p[1].trim_rect.x0 - p[0].trim_rect.x0, 100.0 * MM));
    assert!(!job.issues.iter().any(|i| i.code == IssueCode::SlotOverlap));
}

#[test]
fn a_slot_without_height_is_reported() {
    let t = TestJob::new(1, (50.0, 50.0), 0.0).layout(
        step(
            Count::Auto,
            Count::Auto,
            50.0,
            0.0,
            SlotRotation::PerRow {
                rotations: vec![Quadrant::R0],
            },
        ),
        (200.0, 200.0),
        WorkStyle::Simplex,
    );
    let job = t.impose();
    assert!(job.sheets.is_empty());
    assert!(
        job.issues.iter().any(|i| i.code == IssueCode::InvalidValue
            && i.args.get("field").map(String::as_str) == Some("slot_size")),
        "{:?}",
        job.issues
    );
}

#[test]
fn a_gap_that_takes_back_a_whole_slot_ends_the_count() {
    for rotation in [
        SlotRotation::Fixed {
            rotation: Quadrant::R0,
        },
        SlotRotation::PerRow {
            rotations: vec![Quadrant::R0],
        },
    ] {
        let mut t = TestJob::new(1, (50.0, 50.0), 0.0).layout(
            step(Count::Auto, Count::Auto, 50.0, 50.0, rotation),
            (200.0, 200.0),
            WorkStyle::Simplex,
        );
        if let Generator::StepRepeat { spacing, .. } = &mut t.last_layout().generator {
            *spacing = Spacing::Gutters {
                h: Length::mm(-50.0),
                v: Length::mm(-50.0),
            };
        }
        let job = t.impose();
        assert_eq!(job.sheets[0].front.placements.len(), 1);
    }
}

#[test]
fn pitched_rows_turn_as_asked() {
    let mut t = TestJob::new(1, (40.0, 20.0), 0.0).layout(
        step(
            Count::Auto,
            Count::Auto,
            40.0,
            20.0,
            SlotRotation::PerRow {
                rotations: vec![Quadrant::R0, Quadrant::R90],
            },
        ),
        (200.0, 200.0),
        WorkStyle::Simplex,
    );
    pitch(&mut t, 50.0, 50.0);
    let job = t.impose();
    let p = &job.sheets[0].front.placements;
    // Four rows of four, every other row turned.
    assert_eq!(p.len(), 16);
    for (r, row) in p.chunks(4).enumerate() {
        let (w, h) = if r % 2 == 0 {
            (40.0, 20.0)
        } else {
            (20.0, 40.0)
        };
        for p in row {
            assert!(
                approx(p.trim_rect.width(), w * MM) && approx(p.trim_rect.height(), h * MM),
                "row {r}: {:?}",
                p.trim_rect
            );
        }
    }
    assert!(!job.issues.iter().any(|i| i.code == IssueCode::SlotOverlap));
}

#[test]
fn automatic_rotation_on_a_pitched_grid_turns_a_slot_that_fits_only_turned() {
    let mut t = TestJob::new(1, (80.0, 40.0), 0.0).layout(
        step(Count::Auto, Count::Auto, 80.0, 40.0, SlotRotation::AutoBest),
        (50.0, 100.0),
        WorkStyle::Simplex,
    );
    pitch(&mut t, 85.0, 85.0);
    let job = t.impose();
    let p = &job.sheets[0].front.placements;
    assert_eq!(p.len(), 1);
    assert!(
        approx(p[0].trim_rect.width(), 40.0 * MM) && approx(p[0].trim_rect.height(), 80.0 * MM),
        "{:?}",
        p[0].trim_rect
    );
    assert!(
        !job.issues
            .iter()
            .any(|i| i.code == IssueCode::SlotOutsideSheet),
        "{:?}",
        job.issues
    );
}

#[test]
fn a_free_angle_on_a_turned_slot_restores_the_page_proportions() {
    let mut t = TestJob::new(1, (50.0, 100.0), 0.0).layout(
        step(
            Count::Fixed(1),
            Count::Fixed(1),
            50.0,
            100.0,
            SlotRotation::Fixed {
                rotation: Quadrant::R90,
            },
        ),
        (200.0, 200.0),
        WorkStyle::Simplex,
    );
    let turned = t.impose().sheets[0].front.placements[0].trim_rect;
    assert!(approx(turned.width(), 100.0 * MM));
    t.last_layout().overrides.push(SlotOverride {
        slot: SlotKey {
            side: Side::Front,
            index: 0,
        },
        offset: Point::new(Length::ZERO, Length::ZERO),
        rotation: Some(Rotation::Free(0.0)),
        hidden: false,
    });
    let job = t.impose();
    let p = &job.sheets[0].front.placements[0];
    // Upright at full size, about the centre of the turned slot, and not cut by the clip.
    let r = p.trim_rect;
    assert!(
        approx(r.width(), 50.0 * MM) && approx(r.height(), 100.0 * MM),
        "{r:?}"
    );
    let (c, d) = (r.center(), turned.center());
    assert!(approx(c.x, d.x) && approx(c.y, d.y), "{c:?} {d:?}");
    let clip = p.clip.bounds().expect("clip");
    assert!(
        clip.x0 <= r.x0 + 1e-6
            && clip.y0 <= r.y0 + 1e-6
            && clip.x1 >= r.x1 - 1e-6
            && clip.y1 >= r.y1 - 1e-6,
        "{clip:?} {r:?}"
    );
}
