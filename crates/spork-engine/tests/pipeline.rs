// SPDX-License-Identifier: GPL-3.0-or-later

//! The pipeline (plan 5.1) with sequential n-up, free placement, the work styles (5.5) and
//! layout assignment (5.16).

mod common;

use common::*;
use spork_geom::{Length, Point, Quadrant, Rect, Side, Size};
use spork_model::common::LengthRect;
use spork_model::job::{Binding, HeadBindBack};
use spork_model::layout::{
    AssignRule, BlockAlignment, DuplexMode, FillLastSheet, Generator, NUpOrder, SlotContent,
    SlotDef, SlotKey, SlotOverride, WorkStyle,
};
use spork_model::{IssueCode, SlotId};

fn nup(rows: u32, cols: u32, w: f64, h: f64, duplex: DuplexMode) -> Generator {
    Generator::NUpSequential {
        rows,
        cols,
        slot_size: Size::new(Length::mm(w), Length::mm(h)),
        order: NUpOrder::ZRow,
        copies_per_page: 1,
        fill_last_sheet: FillLastSheet::Blank,
        duplex_mode: duplex,
    }
}

#[test]
fn sequential_n_up_fills_sheets_in_order() {
    let t = TestJob::new(10, (148.0, 210.0), 3.0).layout(
        nup(2, 2, 148.0, 210.0, DuplexMode::Off),
        (320.0, 450.0),
        WorkStyle::Simplex,
    );
    let job = t.impose();
    assert_eq!(job.sheets.len(), 3);
    assert_eq!(pages_of(&job.sheets[0].front.placements), [1, 2, 3, 4]);
    assert_eq!(pages_of(&job.sheets[2].front.placements), [9, 10, 0, 0]);
    // Z order: page 1 top left, page 2 top right.
    let p = &job.sheets[0].front.placements;
    assert!(p[0].trim_rect.y0 > p[2].trim_rect.y0);
    assert!(p[0].trim_rect.x0 < p[1].trim_rect.x0);
    for sheet in &job.sheets {
        assert_trims_on_slots(sheet, (148.0, 210.0), 3.0);
        assert!(sheet.back.is_none());
        // The block is centred on the paper.
        let block = sheet
            .front
            .placements
            .iter()
            .fold(sheet.front.placements[0].trim_rect, |r, p| {
                r.union(p.trim_rect)
            });
        assert!(approx(block.x0, sheet.paper_rect.x1 - block.x1));
    }
    // Zero gutter: the bleed is cut back at the shared edges.
    assert!(
        job.issues
            .iter()
            .any(|i| i.code == IssueCode::BleedClippedByNeighbor)
    );
    let clip = job.sheets[0].front.placements[0].clip.bounds().unwrap();
    let trim = job.sheets[0].front.placements[0].trim_rect;
    assert!(approx(clip.x1, trim.x1) && approx(clip.y0, trim.y0));
    assert!(approx(trim.x0 - clip.x0, 3.0 * MM));
    assert_eq!(job.stats.sheets, 3);
    assert_eq!(job.sheets[0].front.labels[0].text, "1");
}

#[test]
fn copies_and_a_cycled_last_sheet() {
    let mut t = TestJob::new(3, (90.0, 50.0), 0.0).layout(
        nup(2, 2, 90.0, 50.0, DuplexMode::Off),
        (320.0, 450.0),
        WorkStyle::Simplex,
    );
    if let Generator::NUpSequential {
        copies_per_page,
        fill_last_sheet,
        ..
    } = &mut t.last_layout().generator
    {
        *copies_per_page = 2;
        *fill_last_sheet = FillLastSheet::Cycle;
    }
    t.job.pages[2].adjust.copies = Some(1);
    let job = t.impose();
    // 1, 1, 2, 2 | 3, then cycled 1, 1, 2.
    assert_eq!(job.sheets.len(), 2);
    assert_eq!(pages_of(&job.sheets[0].front.placements), [1, 1, 2, 2]);
    assert_eq!(pages_of(&job.sheets[1].front.placements), [3, 1, 1, 2]);
    assert_eq!(job.sheets[0].yield_per_sheet, 2);
}

#[test]
fn column_order() {
    let mut t = TestJob::new(4, (90.0, 50.0), 0.0).layout(
        nup(2, 2, 90.0, 50.0, DuplexMode::Off),
        (320.0, 450.0),
        WorkStyle::Simplex,
    );
    if let Generator::NUpSequential { order, .. } = &mut t.last_layout().generator {
        *order = NUpOrder::NCol;
    }
    let job = t.impose();
    // Slots run row by row; N order fills the first column first.
    assert_eq!(pages_of(&job.sheets[0].front.placements), [1, 3, 2, 4]);
}

/// For every slot, the trim of the backing page is the front trim moved by the turn of the
/// sheet (plan 5.5): front and back register.
fn assert_register(sheet: &spork_model::ImposedSheet, mirror_x: bool) {
    let back = sheet.back.as_ref().expect("own back form");
    let paper = sheet.paper_rect;
    for f in &sheet.front.placements {
        let b = back
            .placements
            .iter()
            .find(|b| b.slot.index == f.slot.index)
            .expect("backing slot");
        let r = f.trim_rect;
        let expect = if mirror_x {
            Rect::new(paper.x1 - r.x1, r.y0, paper.x1 - r.x0, r.y1)
        } else {
            Rect::new(r.x0, paper.y1 - r.y1, r.x1, paper.y1 - r.y0)
        };
        assert!(
            b.trim_rect.approx_eq(expect),
            "{:?} vs {expect:?}",
            b.trim_rect
        );
        assert_eq!(b.slot.side, Side::Back);
    }
}

#[test]
fn work_and_back_mirrors_the_back_about_the_vertical_axis() {
    let mut t = TestJob::new(8, (148.0, 210.0), 3.0).layout(
        nup(1, 2, 148.0, 210.0, DuplexMode::DuplexPairs),
        (320.0, 450.0),
        WorkStyle::WorkAndBack,
    );
    t.last_layout().alignment = BlockAlignment::Gripper;
    let job = t.impose();
    assert_eq!(job.sheets.len(), 2);
    let s = &job.sheets[0];
    assert_register(s, true);
    assert_eq!(pages_of(&s.front.placements), [1, 3]);
    assert_eq!(pages_of(&s.back.as_ref().unwrap().placements), [2, 4]);
    assert_trims_on_slots(s, (148.0, 210.0), 3.0);
    // Head up on both sides.
    let back = &s.back.as_ref().unwrap().placements[0];
    let (a, c) = trim_corners(back, (148.0, 210.0), 3.0);
    assert!(a.x < c.x && a.y < c.y);
    assert_eq!(job.stats.plates, 4);
    assert_eq!(job.stats.sides, 4);
}

#[test]
fn perfecting_mirrors_the_back_about_the_horizontal_axis() {
    let mut t = TestJob::new(4, (148.0, 210.0), 0.0).layout(
        nup(1, 2, 148.0, 210.0, DuplexMode::DuplexPairs),
        (320.0, 450.0),
        WorkStyle::Perfecting,
    );
    t.last_layout().alignment = BlockAlignment::Gripper;
    let job = t.impose();
    let s = &job.sheets[0];
    assert_register(s, false);
    // Seen turned over the horizontal axis the backing page stands on its head.
    let back = &s.back.as_ref().unwrap().placements[0];
    let (a, c) = trim_corners(back, (148.0, 210.0), 0.0);
    assert!(a.y > c.y && a.x > c.x);
}

#[test]
fn work_and_turn_puts_both_sides_on_one_form() {
    let t = TestJob::new(4, (148.0, 210.0), 0.0).quantity(1000).layout(
        nup(1, 1, 148.0, 210.0, DuplexMode::DuplexPairs),
        (320.0, 225.0),
        WorkStyle::WorkAndTurn,
    );
    let job = t.impose();
    assert_eq!(job.sheets.len(), 2);
    let s = &job.sheets[0];
    assert!(s.back.is_none());
    assert_eq!(pages_of(&s.front.placements), [1, 2]);
    let (f, b) = (&s.front.placements[0], &s.front.placements[1]);
    // The turned half is the mirror image about the vertical centre of the paper.
    assert!(approx(f.trim_rect.x0, s.paper_rect.x1 - b.trim_rect.x1));
    assert!(approx(f.trim_rect.y0, b.trim_rect.y0));
    assert_eq!(s.yield_per_sheet, 2);
    assert_eq!(s.copies, 500);
    assert_eq!(job.stats.plates, 2);
}

#[test]
fn work_and_tumble_turns_the_backing_half_on_its_head() {
    let t = TestJob::new(2, (148.0, 105.0), 0.0).layout(
        nup(1, 1, 148.0, 105.0, DuplexMode::DuplexPairs),
        (225.0, 320.0),
        WorkStyle::WorkAndTumble,
    );
    let job = t.impose();
    let s = &job.sheets[0];
    let (f, b) = (&s.front.placements[0], &s.front.placements[1]);
    assert!(approx(f.trim_rect.y0, s.paper_rect.y1 - b.trim_rect.y1));
    let (a, c) = trim_corners(b, (148.0, 105.0), 0.0);
    assert!(a.y > c.y, "page 2 head down");
}

#[test]
fn head_binding_turned_over_the_top() {
    let t = TestJob::new(4, (210.0, 148.0), 0.0)
        .binding(Binding::HeadBind {
            back: HeadBindBack::Rotated180,
            hole_margin: None,
        })
        .layout(
            nup(1, 1, 210.0, 148.0, DuplexMode::DuplexPairs),
            (320.0, 225.0),
            WorkStyle::WorkAndBack,
        );
    let job = t.impose();
    let back = &job.sheets[0].back.as_ref().unwrap().placements[0];
    assert_eq!(page_no(back), Some(2));
    // Seen turned over the vertical axis, the page behind stands on its head.
    let (a, c) = trim_corners(back, (210.0, 148.0), 0.0);
    assert!(a.y > c.y);
}

#[test]
fn head_binding_reversed() {
    let t = TestJob::new(6, (210.0, 148.0), 0.0)
        .binding(Binding::HeadBind {
            back: HeadBindBack::Reversed,
            hole_margin: None,
        })
        .layout(
            nup(1, 1, 210.0, 148.0, DuplexMode::DuplexPairs),
            (320.0, 225.0),
            WorkStyle::WorkAndBack,
        );
    let job = t.impose();
    let pairs: Vec<(usize, usize)> = job
        .sheets
        .iter()
        .map(|s| {
            (
                page_no(&s.front.placements[0]).unwrap(),
                page_no(&s.back.as_ref().unwrap().placements[0]).unwrap(),
            )
        })
        .collect();
    assert_eq!(pairs, [(1, 6), (2, 5), (3, 4)]);
    let back = &job.sheets[0].back.as_ref().unwrap().placements[0];
    let (a, c) = trim_corners(back, (210.0, 148.0), 0.0);
    assert!(a.y < c.y, "no extra turn");
}

#[test]
fn manual_slots_take_the_next_pages_per_sheet() {
    let slot = |n: u128, x: f64, content: SlotContent| SlotDef {
        id: SlotId(id(500 + n)),
        trim_rect: LengthRect {
            x0: Length::mm(x),
            y0: Length::mm(10.0),
            x1: Length::mm(x + 90.0),
            y1: Length::mm(60.0),
        },
        rotation: spork_geom::Rotation::Quadrant(Quadrant::R0),
        bleed: Default::default(),
        content,
        crop_marks: Default::default(),
        label: None,
    };
    let t = TestJob::new(5, (90.0, 50.0), 0.0).layout(
        Generator::Manual {
            slots: vec![
                slot(0, 10.0, SlotContent::Assigned { index: 0 }),
                slot(1, 110.0, SlotContent::Assigned { index: 1 }),
                slot(2, 210.0, SlotContent::Page { page: page_id(4) }),
            ],
        },
        (320.0, 225.0),
        WorkStyle::Simplex,
    );
    let job = t.impose();
    assert_eq!(job.sheets.len(), 3);
    assert_eq!(pages_of(&job.sheets[0].front.placements), [1, 2, 5]);
    assert_eq!(pages_of(&job.sheets[2].front.placements), [5, 0, 5]);
    let p = &job.sheets[0].front.placements[1];
    assert!(approx(p.trim_rect.x0, 110.0 * MM) && approx(p.trim_rect.y0, 10.0 * MM));
}

#[test]
fn an_override_moves_the_slot_and_its_back_stays_in_register() {
    let mut t = TestJob::new(2, (148.0, 210.0), 0.0).layout(
        nup(1, 1, 148.0, 210.0, DuplexMode::DuplexPairs),
        (320.0, 450.0),
        WorkStyle::WorkAndBack,
    );
    t.last_layout().overrides.push(SlotOverride {
        slot: SlotKey {
            side: Side::Front,
            index: 0,
        },
        offset: Point::new(Length::mm(5.0), Length::ZERO),
        rotation: None,
        hidden: false,
    });
    let job = t.impose();
    let s = &job.sheets[0];
    assert!(s.front.placements[0].is_override);
    assert!(approx(
        s.front.placements[0].trim_rect.x0,
        (320.0 - 148.0) / 2.0 * MM + 5.0 * MM
    ));
    assert_register(s, true);
}

#[test]
fn a_sheet_count_rule_hands_the_rest_to_the_next_layout() {
    let mut t = TestJob::new(10, (148.0, 210.0), 0.0)
        .layout(
            nup(1, 2, 148.0, 210.0, DuplexMode::Off),
            (320.0, 225.0),
            WorkStyle::Simplex,
        )
        .layout(
            nup(1, 1, 148.0, 210.0, DuplexMode::Off),
            (160.0, 225.0),
            WorkStyle::Simplex,
        );
    t.job.layouts[0]
        .assignment
        .rules
        .push(AssignRule::SheetCount { first_n_sheets: 2 });
    let job = t.impose();
    let first: Vec<_> = job
        .sheets
        .iter()
        .filter(|s| s.id.layout == layout_id(0))
        .collect();
    let second: Vec<_> = job
        .sheets
        .iter()
        .filter(|s| s.id.layout == layout_id(1))
        .collect();
    assert_eq!(first.len(), 2);
    assert_eq!(second.len(), 6);
    assert_eq!(page_no(&second[0].front.placements[0]), Some(5));
    // Sheets count on within the part.
    assert_eq!(second[0].index_in_part, 2);
}

#[test]
fn a_page_range_rule_picks_pages() {
    let mut t = TestJob::new(10, (148.0, 210.0), 0.0).layout(
        nup(1, 2, 148.0, 210.0, DuplexMode::Off),
        (320.0, 225.0),
        WorkStyle::Simplex,
    );
    t.last_layout()
        .assignment
        .rules
        .push(AssignRule::PageRange {
            range: spork_expr::PageRange::parse("3-6").unwrap(),
        });
    let job = t.impose();
    assert_eq!(job.sheets.len(), 2);
    assert_eq!(pages_of(&job.sheets[0].front.placements), [3, 4]);
}

#[test]
fn a_block_larger_than_the_sheet_is_reported() {
    let t = TestJob::new(4, (148.0, 210.0), 0.0).layout(
        nup(2, 2, 148.0, 210.0, DuplexMode::Off),
        (200.0, 300.0),
        WorkStyle::Simplex,
    );
    let job = t.impose();
    assert!(
        job.issues
            .iter()
            .any(|i| i.code == IssueCode::SheetTooSmall)
    );
    assert!(
        job.issues
            .iter()
            .any(|i| i.code == IssueCode::SlotOutsideSheet)
    );
}

#[test]
fn the_gripper_margin_keeps_slots_out_of_the_printable_area() {
    let mut t = TestJob::new(2, (148.0, 210.0), 0.0).layout(
        nup(1, 2, 148.0, 210.0, DuplexMode::Off),
        (300.0, 215.0),
        WorkStyle::Simplex,
    );
    t.last_layout().sheet.gripper = Length::mm(10.0);
    let job = t.impose();
    let s = &job.sheets[0];
    assert!(approx(s.printable_rect.y0, 10.0 * MM));
    assert!(
        job.issues
            .iter()
            .any(|i| i.code == IssueCode::SlotOutsidePrintable)
    );
}

#[test]
fn statistics() {
    let t = TestJob::new(8, (148.0, 210.0), 0.0).layout(
        nup(2, 2, 148.0, 210.0, DuplexMode::Off),
        (296.0, 420.0),
        WorkStyle::Simplex,
    );
    let stats = t.impose().stats;
    assert_eq!(stats.sheets, 2);
    assert_eq!(stats.plates, 2);
    assert_eq!(stats.sides, 2);
    assert!((stats.utilization - 1.0).abs() < 1e-9);
    assert!(stats.waste_area.abs() < 1e-6);
    // The cut plan of each sheet: no trims, one cut between the rows, one through each row.
    assert_eq!(stats.cuts, 6);
}

#[test]
fn the_plan_is_deterministic() {
    let t = TestJob::new(16, (148.0, 210.0), 3.0).layout(
        nup(2, 2, 148.0, 210.0, DuplexMode::DuplexPairs),
        (320.0, 450.0),
        WorkStyle::WorkAndBack,
    );
    let a = serde_json::to_string(&t.impose()).unwrap();
    let b = serde_json::to_string(&t.impose()).unwrap();
    assert_eq!(a, b);
}

#[test]
fn every_page_range_counts_positions_in_the_same_list() {
    let mut t = TestJob::new(10, (148.0, 210.0), 0.0).layout(
        nup(1, 2, 148.0, 210.0, DuplexMode::Off),
        (320.0, 225.0),
        WorkStyle::Simplex,
    );
    for range in ["3-6", "1-4"] {
        t.last_layout()
            .assignment
            .rules
            .push(AssignRule::PageRange {
                range: spork_expr::PageRange::parse(range).unwrap(),
            });
    }
    let job = t.impose();
    assert_eq!(job.sheets.len(), 1);
    assert_eq!(pages_of(&job.sheets[0].front.placements), [3, 4]);
}

#[test]
fn a_doubled_form_sized_by_the_layout_stays_symmetric() {
    let mut t = TestJob::new(2, (100.0, 100.0), 0.0).layout(
        nup(1, 1, 100.0, 100.0, DuplexMode::DuplexPairs),
        (320.0, 225.0),
        WorkStyle::WorkAndTurn,
    );
    t.last_layout().sheet.sheet_size = spork_model::layout::SheetSizeSpec::FromLayout {
        margins: spork_geom::Insets {
            left: Length::mm(30.0),
            right: Length::ZERO,
            top: Length::ZERO,
            bottom: Length::ZERO,
        },
    };
    let job = t.impose();
    let s = &job.sheets[0];
    assert!(approx(s.paper_rect.width(), 260.0 * MM));
    let (f, b) = (&s.front.placements[0], &s.front.placements[1]);
    assert!(approx(f.trim_rect.x0, 30.0 * MM));
    assert!(approx(b.trim_rect.x1, 230.0 * MM));
    assert!(job.issues.iter().all(|i| i.code != IssueCode::SlotOverlap));
}

#[test]
fn backing_content_on_a_single_sided_work_style_is_reported() {
    let t = TestJob::new(4, (148.0, 210.0), 0.0).layout(
        nup(1, 1, 148.0, 210.0, DuplexMode::DuplexPairs),
        (320.0, 450.0),
        WorkStyle::Simplex,
    );
    let job = t.impose();
    assert!(job.sheets.is_empty(), "no sheets that drop the backs");
    assert!(job.issues.iter().any(|i| {
        i.code == IssueCode::InvalidValue
            && i.args.get("field").map(String::as_str) == Some("work_style")
    }));
}

#[test]
fn a_manual_layout_leaves_the_pages_it_does_not_place() {
    let slot = SlotDef {
        id: SlotId(id(500)),
        trim_rect: LengthRect {
            x0: Length::mm(10.0),
            y0: Length::mm(10.0),
            x1: Length::mm(100.0),
            y1: Length::mm(60.0),
        },
        rotation: spork_geom::Rotation::Quadrant(Quadrant::R0),
        bleed: Default::default(),
        content: SlotContent::Page { page: page_id(0) },
        crop_marks: Default::default(),
        label: None,
    };
    let t = TestJob::new(4, (90.0, 50.0), 0.0)
        .layout(
            Generator::Manual { slots: vec![slot] },
            (320.0, 225.0),
            WorkStyle::Simplex,
        )
        .layout(
            nup(1, 2, 90.0, 50.0, DuplexMode::Off),
            (320.0, 225.0),
            WorkStyle::Simplex,
        );
    let job = t.impose();
    let second: Vec<Vec<usize>> = job
        .sheets
        .iter()
        .filter(|s| s.id.layout == layout_id(1))
        .map(|s| pages_of(&s.front.placements))
        .collect();
    assert_eq!(second, [vec![2, 3], vec![4, 0]]);
}

#[test]
fn sheet_copies_follow_the_products_on_the_sheet() {
    use spork_model::job::{PartKind, Product, ProductKind, ProductPart};
    use spork_model::{PartId, ProductId};
    let mut t = TestJob::new(2, (148.0, 210.0), 0.0).quantity(100).layout(
        nup(1, 1, 148.0, 210.0, DuplexMode::Off),
        (320.0, 450.0),
        WorkStyle::Simplex,
    );
    // Page 2 belongs to a second product of 1,000 copies; the layout takes both products.
    t.job.products[0].parts[0].pages.pop_back();
    let mut part = ProductPart::new(PartId(id(77)), "Beilage", PartKind::Body);
    part.pages.push_back(page_id(1));
    let mut product = Product::new(ProductId(id(78)), "Beilage", ProductKind::Bound);
    product.quantity = Some(1_000);
    product.parts.push_back(part);
    t.job.products.push_back(product);
    t.last_layout().parts.clear();
    let job = t.impose();
    let copies: Vec<u64> = job.sheets.iter().map(|s| s.copies).collect();
    assert_eq!(copies, [100, 1_000]);
}

#[test]
fn a_freely_turned_slot_is_checked_against_the_sheet() {
    let slot = SlotDef {
        id: SlotId(id(500)),
        trim_rect: LengthRect {
            x0: Length::ZERO,
            y0: Length::ZERO,
            x1: Length::mm(100.0),
            y1: Length::mm(100.0),
        },
        rotation: spork_geom::Rotation::Free(45.0),
        bleed: Default::default(),
        content: SlotContent::Assigned { index: 0 },
        crop_marks: Default::default(),
        label: None,
    };
    let t = TestJob::new(1, (100.0, 100.0), 0.0).layout(
        Generator::Manual { slots: vec![slot] },
        (100.0, 100.0),
        WorkStyle::Simplex,
    );
    let job = t.impose();
    assert!(
        job.issues
            .iter()
            .any(|i| i.code == IssueCode::SlotOutsideSheet)
    );
}

#[test]
fn a_freely_turned_front_takes_its_back_along() {
    let turned = |style: WorkStyle| {
        let mut t = TestJob::new(2, (148.0, 210.0), 0.0).layout(
            nup(1, 1, 148.0, 210.0, DuplexMode::DuplexPairs),
            (320.0, 450.0),
            style,
        );
        t.last_layout().overrides.push(SlotOverride {
            slot: SlotKey {
                side: Side::Front,
                index: 0,
            },
            offset: Point::new(Length::ZERO, Length::ZERO),
            rotation: Some(spork_geom::Rotation::Free(30.0)),
            hidden: false,
        });
        let job = t.impose();
        let s = &job.sheets[0];
        let (f, b) = (
            s.front.placements[0].ctm,
            s.back.as_ref().unwrap().placements[0].ctm,
        );
        // Where the page's x axis points: clockwise angles from the sheet's x axis.
        let angle = |a: f64, b: f64| libm::atan2(-b, a).to_degrees();
        (angle(f.a, f.b), angle(b.a, b.b))
    };
    let (front, back) = turned(WorkStyle::WorkAndBack);
    assert!(approx(front, 30.0) && approx(back, -30.0), "{front} {back}");
    // Turned over the horizontal axis the back stands on its head as well.
    let (front, back) = turned(WorkStyle::Perfecting);
    assert!(approx(front, 30.0) && approx(back, 150.0), "{front} {back}");
}

fn manual_slot(
    n: u128,
    (x, y): (f64, f64),
    size: f64,
    rotation: f64,
    content: SlotContent,
) -> SlotDef {
    SlotDef {
        id: SlotId(id(n)),
        trim_rect: LengthRect {
            x0: Length::pt(x),
            y0: Length::pt(y),
            x1: Length::pt(x + size),
            y1: Length::pt(y + size),
        },
        rotation: if rotation == 0.0 {
            spork_geom::Rotation::Quadrant(Quadrant::R0)
        } else {
            spork_geom::Rotation::Free(rotation)
        },
        bleed: Default::default(),
        content,
        crop_marks: Default::default(),
        label: None,
    }
}

#[test]
fn a_hidden_slot_lowers_the_yield() {
    let mut t = TestJob::new(1, (90.0, 50.0), 0.0).quantity(100).layout(
        Generator::StepRepeat {
            rows: spork_model::Count::Fixed(2),
            cols: spork_model::Count::Fixed(2),
            slot_size: Size::new(Length::mm(90.0), Length::mm(50.0)),
            rotation: spork_model::layout::SlotRotation::Fixed {
                rotation: Quadrant::R0,
            },
            spacing: spork_model::layout::Spacing::default(),
            row_heights: None,
            col_widths: None,
            front: spork_model::layout::Pattern::SamePage,
            back: spork_model::layout::BackPattern::None,
            fill_last_sheet: FillLastSheet::Blank,
        },
        (320.0, 225.0),
        WorkStyle::Simplex,
    );
    t.last_layout().overrides.push(SlotOverride {
        slot: SlotKey {
            side: Side::Front,
            index: 3,
        },
        offset: Point::new(Length::ZERO, Length::ZERO),
        rotation: None,
        hidden: true,
    });
    let job = t.impose();
    assert_eq!(job.sheets[0].front.placements.len(), 3);
    assert_eq!(job.sheets[0].copies, 34);
}

#[test]
fn manual_slots_keep_the_page_numbers() {
    let t = TestJob::new(2, (90.0, 50.0), 0.0).layout(
        Generator::Manual {
            slots: vec![
                manual_slot(
                    500,
                    (0.0, 0.0),
                    100.0,
                    0.0,
                    SlotContent::Page { page: page_id(1) },
                ),
                manual_slot(
                    501,
                    (200.0, 0.0),
                    100.0,
                    0.0,
                    SlotContent::Assigned { index: 0 },
                ),
            ],
        },
        (320.0, 225.0),
        WorkStyle::Simplex,
    );
    let job = t.impose();
    let folios: Vec<Option<u32>> = job.sheets[0]
        .front
        .placements
        .iter()
        .map(|p| p.folio)
        .collect();
    assert_eq!(folios, [Some(2), Some(1)]);
}

#[test]
fn a_freely_turned_slot_is_cut_out_as_its_bounding_box() {
    let job = |rotation: f64| {
        let t = TestJob::new(2, (90.0, 50.0), 0.0).layout(
            Generator::Manual {
                slots: vec![
                    manual_slot(
                        500,
                        (20.0, 20.0),
                        100.0,
                        0.0,
                        SlotContent::Assigned { index: 0 },
                    ),
                    manual_slot(
                        501,
                        (300.0, 300.0),
                        100.0,
                        rotation,
                        SlotContent::Assigned { index: 1 },
                    ),
                ],
            },
            (320.0, 225.0),
            WorkStyle::Simplex,
        );
        t.impose()
    };
    let (upright, turned) = (job(0.0), job(30.0));
    assert_cut_plans(&upright);
    assert_cut_plans(&turned);
    // Trims, the gap between the slots, then each slot to its edge: the same eight cuts; for
    // the turned slot they run along its bounding box, the rest is cut by hand.
    assert_eq!(upright.stats.cuts, 8);
    assert_eq!(turned.stats.cuts, 8);
    let bounds = turned.sheets[0].front.placements[1].trim_rect;
    let at: Vec<f64> = turned.cut_plans[0]
        .cuts
        .iter()
        .map(|c| {
            if approx(c.line.from.x, c.line.to.x) {
                c.line.from.x
            } else {
                c.line.from.y
            }
        })
        .collect();
    for edge in [bounds.x0, bounds.y0, bounds.x1, bounds.y1] {
        assert!(at.iter().any(|v| approx(*v, edge)), "{edge} not in {at:?}");
    }
}

#[test]
fn freely_turned_slots_overlap_as_printed() {
    let overlaps = |rotation: f64| {
        let t = TestJob::new(2, (90.0, 50.0), 0.0).layout(
            Generator::Manual {
                slots: vec![
                    manual_slot(
                        500,
                        (100.0, 100.0),
                        100.0,
                        rotation,
                        SlotContent::Assigned { index: 0 },
                    ),
                    manual_slot(
                        501,
                        (210.0, 100.0),
                        100.0,
                        rotation,
                        SlotContent::Assigned { index: 1 },
                    ),
                ],
            },
            (320.0, 225.0),
            WorkStyle::Simplex,
        );
        t.impose()
            .issues
            .iter()
            .any(|i| i.code == IssueCode::SlotOverlap)
    };
    // Side by side with 10 pt between them; turned by 45° their corners cross.
    assert!(!overlaps(0.0));
    assert!(overlaps(45.0));
}

/// Three A5 pages with 3 mm bleed; the second one is delivered as a reader spread.
fn with_spread() -> TestJob {
    let mut t = TestJob::new(3, (148.0, 210.0), 3.0).layout(
        nup(1, 1, 148.0, 210.0, DuplexMode::Off),
        (320.0, 450.0),
        WorkStyle::Simplex,
    );
    let (w, h, b) = (148.0 * MM, 210.0 * MM, 3.0 * MM);
    let meta = t.sources.values_mut().next().expect("source");
    let boxes = &mut meta.pages[1].boxes;
    boxes.media = Rect::new(0.0, 0.0, 2.0 * w + 2.0 * b, h + 2.0 * b);
    boxes.bleed = Some(boxes.media);
    boxes.trim = Some(Rect::new(b, b, b + 2.0 * w, b + h));
    t
}

#[test]
fn reader_spreads_are_detected() {
    let job = with_spread().impose();
    let found: Vec<(Option<&str>, Option<&str>)> = job
        .issues
        .iter()
        .filter(|i| i.code == IssueCode::SpreadsDetected)
        .map(|i| {
            (
                i.args.get("count").map(String::as_str),
                i.args.get("first").map(String::as_str),
            )
        })
        .collect();
    assert_eq!(found, [(Some("1"), Some("2"))]);
}

#[test]
fn spread_halves_are_single_pages_without_bleed_at_the_spine() {
    use spork_model::job::SpreadHalf;
    let mut t = with_spread();
    let spread = t.job.pages[1].clone();
    let halves = [(10, SpreadHalf::Left), (11, SpreadHalf::Right)].map(|(n, side)| {
        let mut page = spread.clone();
        page.id = page_id(n);
        page.adjust.spread_half = Some(side);
        page
    });
    t.job.pages.remove(1);
    t.job.pages.insert(1, halves[1].clone());
    t.job.pages.insert(1, halves[0].clone());
    let part = &mut t.job.products[0].parts[0];
    part.pages.remove(1);
    part.pages.insert(1, page_id(11));
    part.pages.insert(1, page_id(10));
    let job = t.impose();
    assert!(
        job.issues.iter().all(|i| !matches!(
            i.code,
            IssueCode::SpreadsDetected | IssueCode::PageSizeMismatch
        )),
        "{:?}",
        job.issues
    );
    let b = 3.0 * MM;
    let spine = Point::new(b + 148.0 * MM, b);
    let placed = |sheet: usize| &job.sheets[sheet].front.placements[0];
    // The left half ends at the spine on the right edge of its slot, the right half starts
    // there; neither has bleed at the spine.
    let (left, right) = (placed(1), placed(2));
    let at = left.ctm.apply(spine);
    assert!(approx(at.x, left.trim_rect.x1) && approx(at.y, left.trim_rect.y0));
    let at = right.ctm.apply(spine);
    assert!(approx(at.x, right.trim_rect.x0) && approx(at.y, right.trim_rect.y0));
    let (lc, rc) = (
        left.clip.bounds().expect("clip"),
        right.clip.bounds().expect("clip"),
    );
    assert!(approx(lc.x1, left.trim_rect.x1) && approx(lc.x0, left.trim_rect.x0 - b));
    assert!(approx(rc.x0, right.trim_rect.x0) && approx(rc.x1, right.trim_rect.x1 + b));
}

#[test]
fn pages_on_the_back_alone_count_for_the_yield() {
    use spork_model::layout::{BackPattern, Pattern};
    let mut t = TestJob::new(4, (90.0, 50.0), 0.0).quantity(100).layout(
        Generator::StepRepeat {
            rows: spork_model::Count::Fixed(2),
            cols: spork_model::Count::Fixed(2),
            slot_size: Size::new(Length::mm(90.0), Length::mm(50.0)),
            rotation: spork_model::layout::SlotRotation::Fixed {
                rotation: Quadrant::R0,
            },
            spacing: spork_model::layout::Spacing::default(),
            row_heights: None,
            col_widths: None,
            front: Pattern::Matrix {
                cells: vec![vec![Some(4), Some(4)], vec![Some(4), Some(4)]],
            },
            back: BackPattern::Matrix {
                cells: vec![vec![Some(1), Some(2)], vec![Some(3), Some(4)]],
            },
            fill_last_sheet: FillLastSheet::Blank,
        },
        (320.0, 225.0),
        WorkStyle::WorkAndBack,
    );
    t.last_layout().parts.clear();
    let job = t.impose();
    assert_eq!(job.sheets.len(), 1);
    // Pages 1 to 3 stand once, on the back.
    assert_eq!(job.sheets[0].copies, 100);
}

#[test]
fn a_doubled_manual_form_sized_by_the_layout_holds_both_halves() {
    let mut t = TestJob::new(2, (90.0, 50.0), 0.0).layout(
        Generator::Manual {
            slots: vec![manual_slot(
                500,
                (0.0, 0.0),
                100.0,
                0.0,
                SlotContent::Assigned { index: 0 },
            )],
        },
        (320.0, 225.0),
        WorkStyle::WorkAndTurn,
    );
    t.last_layout().sheet.sheet_size = spork_model::layout::SheetSizeSpec::FromLayout {
        margins: Default::default(),
    };
    let job = t.impose();
    let sheet = &job.sheets[0];
    assert!(
        approx(sheet.paper_rect.width(), 200.0),
        "{:?}",
        sheet.paper_rect
    );
    assert!(
        job.issues.iter().all(|i| i.code != IssueCode::SlotOverlap),
        "{:?}",
        job.issues
    );
}

#[test]
fn sheets_of_one_form_share_one_cut_plan() {
    let job = TestJob::new(10, (148.0, 210.0), 3.0)
        .layout(
            nup(2, 2, 148.0, 210.0, DuplexMode::Off),
            (320.0, 450.0),
            WorkStyle::Simplex,
        )
        .impose();
    assert_cut_plans(&job);
    assert_eq!(job.cut_plans.len(), 1);
    let plan = &job.cut_plans[0];
    let keys: Vec<_> = job.sheets.iter().map(|s| s.id).collect();
    assert_eq!(plan.sheets, keys);
    // Trims left and right, then bottom and top; the rows; each row into its two pages.
    let measures: Vec<f64> = plan.cuts.iter().map(|c| c.measure / MM).collect();
    let want = [308.0, 12.0, 435.0, 15.0, 210.0, 148.0, 148.0];
    assert!(
        measures.iter().zip(want).all(|(m, w)| (m - w).abs() < 1e-6) && measures.len() == 7,
        "{measures:?}"
    );
    let flags: Vec<(bool, bool)> = plan.cuts.iter().map(|c| (c.turned, c.waste)).collect();
    assert_eq!(
        flags,
        [
            (false, true),
            (false, true),
            (true, true),
            (false, true),
            (false, false),
            (true, false),
            (false, false),
        ]
    );
    assert_eq!(plan.turns, 2);
    assert_eq!(job.stats.cuts, 3 * 7);
}

#[test]
fn a_pinwheel_of_slots_cannot_be_cut_with_the_guillotine() {
    use spork_geom::Rotation;
    let slot = |n: u128, (x, y): (f64, f64), turned: bool| {
        let (w, h) = if turned { (20.0, 40.0) } else { (40.0, 20.0) };
        SlotDef {
            id: SlotId(id(500 + n)),
            trim_rect: LengthRect {
                x0: Length::mm(10.0 + x),
                y0: Length::mm(10.0 + y),
                x1: Length::mm(10.0 + x + w),
                y1: Length::mm(10.0 + y + h),
            },
            rotation: Rotation::Quadrant(if turned { Quadrant::R90 } else { Quadrant::R0 }),
            bleed: Default::default(),
            content: SlotContent::Assigned { index: n as u32 },
            crop_marks: Default::default(),
            label: None,
        }
    };
    // Every straight line through the block runs through one of the four slots.
    let t = TestJob::new(4, (40.0, 20.0), 0.0).layout(
        Generator::Manual {
            slots: vec![
                slot(0, (0.0, 0.0), false),
                slot(1, (40.0, 0.0), true),
                slot(2, (20.0, 40.0), false),
                slot(3, (0.0, 20.0), true),
            ],
        },
        (320.0, 225.0),
        WorkStyle::Simplex,
    );
    let job = t.impose();
    assert_cut_plans(&job);
    assert!(job.cut_plans.is_empty());
    let found: Vec<_> = job
        .issues
        .iter()
        .filter(|i| i.code == IssueCode::NotGuillotineCuttable)
        .collect();
    assert_eq!(found.len(), 1, "{:?}", job.issues);
    // Without a plan the sheet counts its distinct cut positions: 0, 20, 40 and 60 mm
    // from the block corner in each direction.
    assert_eq!(job.stats.cuts, 8);
}
