// SPDX-License-Identifier: GPL-3.0-or-later

//! Invariants of the engine over random jobs (plan 9.2 #1–#3, #5–#7): sequential n-up, step and
//! repeat, signatures (gathered or inserted, sections, two-up), cut and stack and head binding,
//! in every work style that fits the content.
//!
//! 1. Every page appears as often as the generator promises and no page is lost.
//! 2. A backing slot covers its slot after the turn: on the back after turning the sheet, on a
//!    doubled form in the turned half.
//! 3. Every slot lies on the paper; no two slots of a side overlap.
//! 5. Cut and stack: the piles in stack order give the pages 1..N.
//! 6. The placement matrix maps the source trim box onto the slot trim.
//! 7. Imposing twice gives the same bytes; sheets computed one by one match.

mod common;

use common::{TestJob, assert_trims_on_slots, page_no};
use proptest::prelude::*;
use spork_geom::{Length, Rect, Size, Transform};
use spork_model::common::{Axis, Count, Grain, Grid};
use spork_model::job::{Binding, HeadBindBack};
use spork_model::layout::{
    BackPattern, BlankSlots, BlockContent, Collect, DuplexMode, FillLastSheet, Generator, NUpOrder,
    Pattern, SignaturePlan, SlotRotation, Spacing, StackOrder, StripCellParams, WorkStyle,
};
use spork_model::marks::{Fold, FoldAxis, FoldDirection, FoldPart, FoldPosition, FoldScheme};
use spork_model::{AssetId, ImposedJob, ImposedSheet, IssueCode};

/// Large enough for every combination below, turned halves included.
const SHEET: (f64, f64) = (1000.0, 1400.0);

#[derive(Clone, Copy, Debug)]
enum Kind {
    NUp {
        rows: u32,
        cols: u32,
        duplex: bool,
    },
    Step {
        rows: u32,
        cols: u32,
        duplex: bool,
    },
    Sig {
        /// 0: four pages, 1: eight, 2: sixteen.
        scheme: u8,
        n_up: u32,
        repeat: bool,
        inserting: bool,
        sheets: u32,
    },
    Cut {
        rows: u32,
        cols: u32,
        order: StackOrder,
    },
}

#[derive(Clone, Debug)]
struct Case {
    pages: usize,
    size: (f64, f64),
    bleed: f64,
    kind: Kind,
    style: WorkStyle,
    head_bind: Option<HeadBindBack>,
}

fn two_sided() -> impl Strategy<Value = WorkStyle> {
    prop_oneof![
        Just(WorkStyle::WorkAndBack),
        Just(WorkStyle::Perfecting),
        Just(WorkStyle::WorkAndTurn),
        Just(WorkStyle::WorkAndTumble),
    ]
}

fn any_style() -> impl Strategy<Value = WorkStyle> {
    prop_oneof![Just(WorkStyle::Simplex), two_sided()]
}

fn case() -> impl Strategy<Value = Case> {
    let size = prop_oneof![
        Just((148.0, 210.0)),
        Just((105.0, 148.0)),
        Just((85.0, 55.0)),
    ];
    let bleed = prop_oneof![Just(0.0), Just(3.0)];
    let head = prop_oneof![
        3 => Just(None),
        1 => Just(Some(HeadBindBack::Rotated180)),
        1 => Just(Some(HeadBindBack::Reversed)),
    ];
    let nup = (1..=3u32, 1..=3u32, any::<bool>()).prop_flat_map(|(rows, cols, duplex)| {
        let style = if duplex {
            two_sided().boxed()
        } else {
            any_style().boxed()
        };
        (Just(Kind::NUp { rows, cols, duplex }), style)
    });
    let step = (1..=3u32, 1..=3u32, any::<bool>()).prop_flat_map(|(rows, cols, duplex)| {
        let style = if duplex {
            two_sided().boxed()
        } else {
            any_style().boxed()
        };
        (Just(Kind::Step { rows, cols, duplex }), style)
    });
    let sig = (0..=2u8, 1..=2u32, any::<bool>(), any::<bool>(), 1..=2u32).prop_flat_map(
        |(scheme, n_up, repeat, inserting, sheets)| {
            (
                Just(Kind::Sig {
                    scheme,
                    n_up,
                    repeat,
                    inserting,
                    sheets,
                }),
                two_sided(),
            )
        },
    );
    let order = prop_oneof![
        Just(StackOrder::RowMajor),
        Just(StackOrder::ColMajor),
        Just(StackOrder::Snake),
    ];
    let cut = (1..=3u32, 1..=4u32, order).prop_flat_map(|(rows, cols, order)| {
        (
            Just(Kind::Cut { rows, cols, order }),
            prop_oneof![Just(WorkStyle::Simplex), Just(WorkStyle::WorkAndBack)],
        )
    });
    let kind = prop_oneof![nup, step, sig, cut];
    (1..=40usize, size, bleed, kind, head).prop_map(|(pages, size, bleed, (kind, style), head)| {
        // Head binding applies to bound content: n-up pairs and signatures.
        let head_bind = match kind {
            Kind::NUp { duplex: true, .. } | Kind::Sig { .. } => head,
            _ => None,
        };
        Case {
            pages,
            size,
            bleed,
            kind,
            style,
            head_bind,
        }
    })
}

fn half(axis: FoldAxis, which: FoldPart) -> Fold {
    Fold {
        axis,
        at: FoldPosition::Fraction { value: 0.5 },
        direction: FoldDirection::Under,
        which,
    }
}

fn scheme(n: u8) -> FoldScheme {
    use FoldAxis::{H, V};
    use FoldPart::{First, Second};
    let (id, cols, rows, folds) = match n {
        0 => ("fold.f4", 2, 1, vec![half(V, First)]),
        1 => ("fold.f8", 2, 2, vec![half(H, Second), half(V, First)]),
        _ => (
            "fold.f16",
            4,
            2,
            vec![half(V, First), half(H, Second), half(V, First)],
        ),
    };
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

fn job(c: &Case) -> TestJob {
    let slot = Size::new(Length::mm(c.size.0), Length::mm(c.size.1));
    let generator = match c.kind {
        Kind::NUp { rows, cols, duplex } => Generator::NUpSequential {
            rows,
            cols,
            slot_size: slot,
            order: NUpOrder::ZRow,
            copies_per_page: 1,
            fill_last_sheet: FillLastSheet::Blank,
            duplex_mode: if duplex {
                DuplexMode::DuplexPairs
            } else {
                DuplexMode::Off
            },
        },
        Kind::Step { rows, cols, duplex } => Generator::StepRepeat {
            rows: Count::Fixed(rows),
            cols: Count::Fixed(cols),
            slot_size: slot,
            rotation: SlotRotation::default(),
            spacing: Spacing::default(),
            row_heights: None,
            col_widths: None,
            front: Pattern::SamePage,
            back: if duplex {
                BackPattern::DuplexPairs
            } else {
                BackPattern::None
            },
            fill_last_sheet: FillLastSheet::Blank,
        },
        Kind::Sig {
            scheme: s,
            n_up,
            repeat,
            inserting,
            sheets,
        } => Generator::Signature {
            scheme: scheme(s).id,
            n_up: Grid {
                cols: n_up,
                rows: 1,
            },
            block_content: if repeat {
                BlockContent::Repeat
            } else {
                BlockContent::Successive
            },
            collect: if inserting {
                Collect::Inserting
            } else {
                Collect::Gathering
            },
            sheets_per_section: Count::Fixed(sheets),
            signature_plan: SignaturePlan::default(),
            blanks: Default::default(),
            // Cut apart with room for the bleed of both neighbours.
            cell: StripCellParams {
                cut_gutter_h: Length::mm(10.0),
                cut_gutter_v: Length::mm(10.0),
                ..StripCellParams::default()
            },
        },
        Kind::Cut { rows, cols, order } => Generator::CutStack {
            rows,
            cols,
            slot_size: slot,
            stack_order: order,
            max_stack: None,
            blank_slots: BlankSlots::AtEnd,
            duplex: c.style == WorkStyle::WorkAndBack,
            copies: 1,
            items_per_slot: 1,
            sequential_lanes: 0,
            lane_axis: Axis::Rows,
        },
    };
    let mut t = TestJob::new(c.pages, c.size, c.bleed).layout(generator, SHEET, c.style);
    t.last_layout().sheet.grain = Grain::Long;
    if let Some(back) = c.head_bind {
        t = t.binding(Binding::HeadBind {
            back,
            hole_margin: None,
        });
    }
    for s in 0..=2 {
        let s = scheme(s);
        t.library.fold_schemes.insert(s.id.clone(), s);
    }
    t
}

/// Slots of one sheet side in slot order, with the page shown.
fn sides(sheet: &ImposedSheet) -> impl Iterator<Item = &spork_model::Surface> {
    std::iter::once(&sheet.front).chain(sheet.back.as_ref())
}

fn doubled(style: WorkStyle) -> bool {
    matches!(style, WorkStyle::WorkAndTurn | WorkStyle::WorkAndTumble)
}

/// The turn that brings a slot onto its backing slot on `paper`.
fn turn(style: WorkStyle, paper: Rect) -> Transform {
    match style {
        WorkStyle::Perfecting | WorkStyle::WorkAndTumble => {
            Transform::mirror_y(paper.y0 + paper.y1)
        }
        _ => Transform::mirror_x(paper.x0 + paper.x1),
    }
}

/// #1: how often each page appears.
fn check_counts(c: &Case, out: &ImposedJob) -> Result<(), TestCaseError> {
    let mut count = vec![0usize; c.pages + 1];
    for sheet in &out.sheets {
        for side in sides(sheet) {
            for p in &side.placements {
                if let Some(n) = page_no(p) {
                    prop_assert!((1..=c.pages).contains(&n), "page {n} of {}", c.pages);
                    count[n] += 1;
                }
            }
        }
    }
    let count = &count[1..];
    prop_assert!(count.iter().all(|&n| n > 0), "pages missing: {count:?}");
    match c.kind {
        // A whole sheet of each page (pair): every page as often as the others.
        Kind::Step { .. } => prop_assert!(
            count.iter().all(|&n| n == count[0]),
            "uneven counts {count:?}"
        ),
        Kind::Sig {
            repeat: true, n_up, ..
        } => prop_assert!(
            count.iter().all(|&n| n == n_up as usize),
            "two-up counts {count:?}"
        ),
        _ => prop_assert!(count.iter().all(|&n| n == 1), "counts {count:?}"),
    }
    Ok(())
}

/// #2: backing slots after the turn.
fn check_registration(c: &Case, sheet: &ImposedSheet) -> Result<(), TestCaseError> {
    let t = turn(c.style, sheet.paper_rect);
    let front = &sheet.front.placements;
    let pairs: Vec<(Rect, Rect)> = if let Some(back) = &sheet.back {
        prop_assert_eq!(front.len(), back.placements.len());
        front
            .iter()
            .zip(&back.placements)
            .map(|(f, b)| (f.trim_rect, b.trim_rect))
            .collect()
    } else if doubled(c.style) {
        let half = front.len() / 2;
        prop_assert_eq!(2 * half, front.len());
        front[..half]
            .iter()
            .zip(&front[half..])
            .map(|(f, b)| (f.trim_rect, b.trim_rect))
            .collect()
    } else {
        Vec::new()
    };
    for (f, b) in pairs {
        let turned = t.apply_rect(f);
        prop_assert!(
            turned.approx_eq(b),
            "{f:?} turns to {turned:?}, backing {b:?}"
        );
    }
    Ok(())
}

/// #3: on the paper, no overlap.
fn check_room(sheet: &ImposedSheet) -> Result<(), TestCaseError> {
    let paper = sheet.paper_rect;
    for side in sides(sheet) {
        let trims: Vec<Rect> = side.placements.iter().map(|p| p.trim_rect).collect();
        for (i, a) in trims.iter().enumerate() {
            prop_assert!(
                a.x0 >= paper.x0 - 1e-6
                    && a.y0 >= paper.y0 - 1e-6
                    && a.x1 <= paper.x1 + 1e-6
                    && a.y1 <= paper.y1 + 1e-6,
                "{a:?} off the paper {paper:?}"
            );
            for b in &trims[i + 1..] {
                let w = a.x1.min(b.x1) - a.x0.max(b.x0);
                let h = a.y1.min(b.y1) - a.y0.max(b.y0);
                prop_assert!(w <= 1e-6 || h <= 1e-6, "{a:?} overlaps {b:?}");
            }
        }
    }
    Ok(())
}

/// #5: the piles in stack order.
fn check_stacks(c: &Case, out: &ImposedJob) -> Result<(), TestCaseError> {
    let Kind::Cut { rows, cols, order } = c.kind else {
        return Ok(());
    };
    let (rows, cols) = (rows as usize, cols as usize);
    let slots: Vec<usize> = match order {
        StackOrder::RowMajor => (0..rows * cols).collect(),
        StackOrder::ColMajor => (0..cols)
            .flat_map(|col| (0..rows).map(move |r| r * cols + col))
            .collect(),
        StackOrder::Snake => (0..rows)
            .flat_map(|r| {
                let row: Vec<usize> = (0..cols).map(|col| r * cols + col).collect();
                if r % 2 == 0 {
                    row
                } else {
                    row.into_iter().rev().collect()
                }
            })
            .collect(),
    };
    let stacked: Vec<usize> = slots
        .iter()
        .flat_map(|&slot| {
            out.sheets
                .iter()
                .filter_map(move |s| s.front.placements.get(slot).and_then(page_no))
        })
        .collect();
    let expected: Vec<usize> = if c.style == WorkStyle::WorkAndBack {
        // Duplex items: the fronts carry the odd pages.
        (1..=c.pages).step_by(2).collect()
    } else {
        (1..=c.pages).collect()
    };
    prop_assert_eq!(stacked, expected);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 192,
        max_global_rejects: 4096,
        ..ProptestConfig::default()
    })]

    #[test]
    fn imposed_jobs_keep_the_invariants(c in case()) {
        let t = job(&c);
        let plan = t.plan();
        let out = plan.impose();
        // Only jobs whose content fits: the rest is reported and checked elsewhere.
        prop_assume!(!out.issues.iter().any(|i| matches!(
            i.code,
            IssueCode::SheetTooSmall | IssueCode::InvalidValue
        )));
        prop_assert!(!out.sheets.is_empty());

        check_counts(&c, &out)?;
        check_stacks(&c, &out)?;
        for sheet in &out.sheets {
            check_registration(&c, sheet)?;
            check_room(sheet)?;
            // #6.
            assert_trims_on_slots(sheet, c.size, c.bleed);
        }

        // #7.
        let again = t.impose();
        prop_assert_eq!(
            serde_json::to_string(&out).expect("json"),
            serde_json::to_string(&again).expect("json")
        );
        for (i, sheet) in out.sheets.iter().enumerate() {
            let (one, _) = plan.sheet(i).expect("sheet");
            prop_assert_eq!(&one, sheet);
        }
    }
}
