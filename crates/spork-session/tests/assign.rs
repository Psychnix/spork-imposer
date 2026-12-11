// SPDX-License-Identifier: GPL-3.0-or-later

//! Assigning pages to slots and swapping slots (spec `canvas` 9, `ui/commands` 14 L1): the
//! session turns the drop into commands, as one step of the history.

#[path = "../../spork-engine/tests/common/mod.rs"]
mod common;

use std::sync::Arc;

use common::{TestJob, layout_id, page_id};
use spork_geom::{Length, Point, Quadrant, Rotation, Side, Size};
use spork_library::Library;
use spork_model::analysis::{ANALYSIS_VERSION, PreflightReport, SourceAnalysis};
use spork_model::common::{Axis, LengthRect, SlotId};
use spork_model::job::{LogicalPage, PageAdjust, PageKind};
use spork_model::layout::{
    AssignRule, BackPattern, BlankSlots, DuplexMode, FillLastSheet, Generator, NUpOrder, Pattern,
    SlotContent, SlotDef, SlotKey, SlotOverride, SlotRotation, StackOrder, WorkStyle,
};
use spork_model::{Count, ImposedSheet, PageId, RenderContext};
use spork_session::{Command, DocId, Identity, Request, Response, Session, Slice, SliceData};

fn mm(v: f64) -> Length {
    Length::mm(v)
}

fn nup(rows: u32, cols: u32) -> Generator {
    nup_copies(rows, cols, 1)
}

fn nup_copies(rows: u32, cols: u32, copies_per_page: u32) -> Generator {
    Generator::NUpSequential {
        rows,
        cols,
        slot_size: Size::new(mm(90.0), mm(50.0)),
        order: NUpOrder::ZRow,
        copies_per_page,
        fill_last_sheet: FillLastSheet::Blank,
        duplex_mode: DuplexMode::Off,
    }
}

fn front(index: u32) -> SlotKey {
    SlotKey {
        side: Side::Front,
        index,
    }
}

fn open(t: &TestJob) -> (Session, DocId) {
    let mut s = Session::new(Arc::new(Library::builtin()), Identity::default())
        .with_context(RenderContext::default);
    for (id, meta) in &t.sources {
        let sha = t.job.source(*id).unwrap().sha256.clone();
        s.add_analysis(SourceAnalysis {
            version: ANALYSIS_VERSION,
            sha256: sha,
            size: 1,
            meta: meta.clone(),
            report: PreflightReport::default(),
        });
    }
    let Response::Opened { doc, .. } = s
        .handle(Request::New {
            name: String::new(),
        })
        .unwrap()
    else {
        panic!("not opened");
    };
    let mut job = t.job.clone();
    job.id = s.document(doc).unwrap().job().id;
    s.handle(Request::Dispatch {
        doc,
        command: Command::ReplaceJob { job: Box::new(job) },
        if_revision: None,
    })
    .unwrap();
    s.settle();
    s.take_events();
    (s, doc)
}

fn sheet(s: &mut Session, doc: DocId, layout: u32, index: u32) -> ImposedSheet {
    match s
        .handle(Request::GetSlice {
            doc,
            slice: Slice::Sheet {
                layout: layout_id(layout.into()),
                index,
            },
        })
        .unwrap()
    {
        Response::Slice {
            data: SliceData::Sheet { sheet, .. },
            ..
        } => *sheet,
        other => panic!("unexpected {other:?}"),
    }
}

/// The pages of a sheet front by slot index.
fn pages_of(s: &mut Session, doc: DocId, layout: u32, index: u32) -> Vec<Option<PageId>> {
    let sheet = sheet(s, doc, layout, index);
    let mut found: Vec<_> = sheet
        .front
        .placements
        .iter()
        .map(|p| (p.slot.index, p.logical_page))
        .collect();
    found.sort_by_key(|(i, _)| *i);
    found.into_iter().map(|(_, p)| p).collect()
}

fn revision(s: &Session, doc: DocId) -> u64 {
    s.document(doc).unwrap().revision()
}

fn assign(
    s: &mut Session,
    doc: DocId,
    layout: u32,
    pages: Vec<PageId>,
    targets: Vec<SlotKey>,
) -> Result<Response, spork_session::RpcError> {
    s.handle(Request::AssignPages {
        doc,
        layout: layout_id(layout.into()),
        sheet: 0,
        pages,
        targets,
        if_revision: None,
    })
}

fn swap(
    s: &mut Session,
    doc: DocId,
    layout: u32,
    a: SlotKey,
    b: SlotKey,
) -> Result<Response, spork_session::RpcError> {
    s.handle(Request::SwapSlots {
        doc,
        layout: layout_id(layout.into()),
        sheet: 0,
        a,
        b,
        if_revision: None,
    })
}

fn history(s: &mut Session, doc: DocId) -> Vec<String> {
    match s.handle(Request::GetHistory { doc }).unwrap() {
        Response::History { items, .. } => items.into_iter().map(|i| i.label.key).collect(),
        other => panic!("unexpected {other:?}"),
    }
}

fn part_pages(s: &Session, doc: DocId) -> Vec<PageId> {
    let job = s.document(doc).unwrap().job();
    job.products[0].parts[0].pages.iter().copied().collect()
}

/// Eight pages 2 x 2 in sequence: sheet 0 shows pages 0 to 3, sheet 1 pages 4 to 7.
fn sequence() -> TestJob {
    TestJob::new(8, (90.0, 50.0), 3.0).layout(nup(2, 2), (320.0, 450.0), WorkStyle::Simplex)
}

#[test]
fn swapping_slots_swaps_their_pages_in_the_part_as_one_step() {
    let (mut s, doc) = open(&sequence());
    let before = part_pages(&s, doc);
    let shown = pages_of(&mut s, doc, 0, 0);
    assert_eq!(shown.iter().flatten().count(), 4);
    let (a, b) = (shown[0].unwrap(), shown[2].unwrap());
    let r0 = revision(&s, doc);

    let Response::Done { revision: r1 } = swap(&mut s, doc, 0, front(0), front(2)).unwrap() else {
        panic!("not done");
    };
    assert_eq!(r1, r0 + 1, "one step, however many commands");
    let after = part_pages(&s, doc);
    let at = |pages: &[PageId], p: PageId| pages.iter().position(|x| *x == p).unwrap();
    assert_eq!(at(&after, a), at(&before, b));
    assert_eq!(at(&after, b), at(&before, a));
    assert_eq!(after.len(), before.len());
    // The sheet shows it, and the history names the step.
    s.settle();
    let now = pages_of(&mut s, doc, 0, 0);
    assert_eq!((now[0], now[2]), (Some(b), Some(a)));
    assert_eq!(history(&mut s, doc).last().unwrap(), "history-swap-slots");

    // One undo brings the old order back.
    s.handle(Request::Undo { doc }).unwrap();
    assert_eq!(part_pages(&s, doc), before);
}

#[test]
fn swapping_a_slot_with_itself_changes_nothing() {
    let (mut s, doc) = open(&sequence());
    let r0 = revision(&s, doc);
    let Response::Done { revision } = swap(&mut s, doc, 0, front(1), front(1)).unwrap() else {
        panic!("not done");
    };
    assert_eq!(revision, r0);
}

#[test]
fn a_page_of_the_part_swaps_with_the_page_of_the_target() {
    let (mut s, doc) = open(&sequence());
    let shown = pages_of(&mut s, doc, 0, 0);
    // Page 6 is on sheet 1; dropping it on slot 1 of sheet 0 puts them in each other's place.
    let (target, dropped) = (shown[1].unwrap(), page_id(6));
    let before = part_pages(&s, doc);
    assign(&mut s, doc, 0, vec![dropped], vec![front(1)]).unwrap();
    let after = part_pages(&s, doc);
    let at = |pages: &[PageId], p: PageId| pages.iter().position(|x| *x == p).unwrap();
    assert_eq!(at(&after, dropped), at(&before, target));
    assert_eq!(at(&after, target), at(&before, dropped));
    assert_eq!(history(&mut s, doc).last().unwrap(), "history-assign-pages");
}

#[test]
fn a_page_outside_the_part_is_inserted_before_the_page_of_the_target() {
    let (mut s, doc) = open(&sequence());
    let extra = PageId(uuid::Uuid::from_u128(0xE01));
    s.handle(Request::Dispatch {
        doc,
        command: Command::AddPages {
            pages: vec![LogicalPage {
                id: extra,
                kind: PageKind::Blank,
                label: None,
                adjust: PageAdjust::default(),
            }],
            part: None,
            at: None,
        },
        if_revision: None,
    })
    .unwrap();
    s.settle();
    let shown = pages_of(&mut s, doc, 0, 0);
    let target = shown[1].unwrap();
    let before = part_pages(&s, doc);
    assign(&mut s, doc, 0, vec![extra], vec![front(1)]).unwrap();
    let after = part_pages(&s, doc);
    assert_eq!(after.len(), before.len() + 1);
    let at = after.iter().position(|p| *p == extra).unwrap();
    assert_eq!(after[at + 1], target, "inserted right before the target");
    // The other pages keep their order.
    let rest: Vec<_> = after.iter().copied().filter(|p| *p != extra).collect();
    assert_eq!(rest, before);
}

#[test]
fn several_pages_go_to_the_targets_in_order_and_the_rest_is_ignored() {
    let (mut s, doc) = open(&sequence());
    let shown = pages_of(&mut s, doc, 0, 0);
    let (t0, t1) = (shown[0].unwrap(), shown[1].unwrap());
    // Two pages for two targets, a third page without target.
    assign(
        &mut s,
        doc,
        0,
        vec![page_id(5), page_id(4), page_id(7)],
        vec![front(0), front(1)],
    )
    .unwrap();
    s.settle();
    let now = pages_of(&mut s, doc, 0, 0);
    assert_eq!(now[0], Some(page_id(5)));
    assert_eq!(now[1], Some(page_id(4)));
    // The pages they replaced went to the places the new ones left.
    let all = part_pages(&s, doc);
    assert!(all.contains(&t0) && all.contains(&t1));
    assert_eq!(all.len(), 8);
    // Fewer pages than targets: the targets without a page stay as they are.
    let (mut s, doc) = open(&sequence());
    let before = part_pages(&s, doc);
    assign(&mut s, doc, 0, Vec::new(), vec![front(0)]).unwrap();
    assert_eq!(part_pages(&s, doc), before);
}

#[test]
fn pages_that_are_also_targets_land_in_the_slots_they_were_asked_for() {
    let (mut s, doc) = open(&sequence());
    let shown = pages_of(&mut s, doc, 0, 0);
    let (a, b, c) = (shown[0].unwrap(), shown[1].unwrap(), shown[2].unwrap());
    // Pages b and c move one slot up: b into slot 0, c into slot 1. The page b that sits in
    // slot 1 is also the page of an earlier assignment; the second target must still be slot 1.
    assign(&mut s, doc, 0, vec![b, c], vec![front(0), front(1)]).unwrap();
    s.settle();
    let now = pages_of(&mut s, doc, 0, 0);
    assert_eq!(now[0], Some(b));
    assert_eq!(now[1], Some(c));
    // The page they pushed out is still on the sheet, and no page was lost.
    assert_eq!(now[2], Some(a));
    assert_eq!(part_pages(&s, doc).len(), 8);

    // The same with a page from another sheet in the chain: 4 into slot 1, then 1 (the page
    // that was in slot 1 before) into slot 3.
    let (mut s, doc) = open(&sequence());
    let shown = pages_of(&mut s, doc, 0, 0);
    let (b, d) = (shown[1].unwrap(), shown[3].unwrap());
    assign(
        &mut s,
        doc,
        0,
        vec![page_id(4), b],
        vec![front(1), front(3)],
    )
    .unwrap();
    s.settle();
    let now = pages_of(&mut s, doc, 0, 0);
    assert_eq!(now[1], Some(page_id(4)));
    assert_eq!(now[3], Some(b));
    assert!(part_pages(&s, doc).contains(&d), "no page was lost");
    assert_eq!(part_pages(&s, doc).len(), 8);
}

/// Blank pages that are in the job but in no part.
fn add_blank_pages(s: &mut Session, doc: DocId, ids: &[PageId]) {
    s.handle(Request::Dispatch {
        doc,
        command: Command::AddPages {
            pages: ids
                .iter()
                .map(|id| LogicalPage {
                    id: *id,
                    kind: PageKind::Blank,
                    label: None,
                    adjust: PageAdjust::default(),
                })
                .collect(),
            part: None,
            at: None,
        },
        if_revision: None,
    })
    .unwrap();
    s.settle();
}

fn extra(n: u128) -> PageId {
    PageId(uuid::Uuid::from_u128(0xE00 + n))
}

#[test]
fn several_pages_outside_the_part_land_in_the_slots_they_were_asked_for() {
    let (mut s, doc) = open(&sequence());
    let (x, y) = (extra(1), extra(2));
    add_blank_pages(&mut s, doc, &[x, y]);
    let before = pages_of(&mut s, doc, 0, 0);
    // Two new pages for slot 0 and slot 1: both slots show the page that was asked for, the
    // pages they displaced follow.
    assign(&mut s, doc, 0, vec![x, y], vec![front(0), front(1)]).unwrap();
    s.settle();
    let now = pages_of(&mut s, doc, 0, 0);
    assert_eq!(now, vec![Some(x), Some(y), before[0], before[1]]);
    assert_eq!(part_pages(&s, doc).len(), 10);

    // Against the order of the slots, with a gap between them.
    let (mut s, doc) = open(&sequence());
    add_blank_pages(&mut s, doc, &[x, y]);
    let before = pages_of(&mut s, doc, 0, 0);
    assign(&mut s, doc, 0, vec![x, y], vec![front(2), front(0)]).unwrap();
    s.settle();
    let now = pages_of(&mut s, doc, 0, 0);
    assert_eq!(now, vec![Some(y), before[0], Some(x), before[1]]);

    // A new page together with one of the part, whatever the order of the two.
    for (pages, targets) in [
        (vec![x, page_id(5)], vec![front(0), front(1)]),
        (vec![page_id(5), x], vec![front(1), front(0)]),
        (vec![page_id(5), x], vec![front(0), front(3)]),
    ] {
        let (mut s, doc) = open(&sequence());
        add_blank_pages(&mut s, doc, &[x]);
        assign(&mut s, doc, 0, pages.clone(), targets.clone()).unwrap();
        s.settle();
        let now = pages_of(&mut s, doc, 0, 0);
        for (page, target) in pages.iter().zip(&targets) {
            assert_eq!(now[target.index as usize], Some(*page), "{pages:?}");
        }
        assert_eq!(part_pages(&s, doc).len(), 9);
    }
}

#[test]
fn a_drop_that_asks_two_pages_for_one_place_is_refused() {
    let (mut s, doc) = open(&sequence());
    let (x, y) = (extra(1), extra(2));
    add_blank_pages(&mut s, doc, &[x, y]);
    let r0 = revision(&s, doc);
    // Two pages for one slot, one page for two slots.
    for (pages, targets) in [
        (vec![x, y], vec![front(1), front(1)]),
        (vec![x, x], vec![front(0), front(1)]),
        (vec![page_id(5), page_id(5)], vec![front(0), front(1)]),
    ] {
        assert_eq!(
            assign(&mut s, doc, 0, pages, targets).unwrap_err().code,
            "assign-impossible"
        );
    }
    assert_eq!(revision(&s, doc), r0, "nothing changed");
}

#[test]
fn pages_with_different_copy_counts_do_not_follow_the_order_of_the_part() {
    // Three pages 2 x 2, the second one three times: the sheet shows A B B B.
    let mut t =
        TestJob::new(3, (90.0, 50.0), 3.0).layout(nup(2, 2), (320.0, 450.0), WorkStyle::Simplex);
    for page in &mut t.job.pages {
        if page.id == page_id(1) {
            page.adjust.copies = Some(3);
        }
    }
    let (mut s, doc) = open(&t);
    let shown = pages_of(&mut s, doc, 0, 0);
    assert_eq!(shown[1], shown[3]);
    let r0 = revision(&s, doc);
    // The part cannot say that slot 2 shows A and slot 0 shows B.
    assert_eq!(
        swap(&mut s, doc, 0, front(0), front(2)).unwrap_err().code,
        "assign-impossible"
    );
    assert_eq!(
        assign(&mut s, doc, 0, vec![page_id(2)], vec![front(2)])
            .unwrap_err()
            .code,
        "assign-impossible"
    );
    assert_eq!(revision(&s, doc), r0, "nothing changed");

    // The same for a sequence of step and repeat.
    let mut t = step_job(
        3,
        (Count::Fixed(2), Count::Fixed(2)),
        (Pattern::Sequence { copies_per_page: 1 }, BackPattern::None),
        Default::default(),
        FillLastSheet::Blank,
        WorkStyle::Simplex,
    );
    for page in &mut t.job.pages {
        if page.id == page_id(0) {
            page.adjust.copies = Some(2);
        }
    }
    let (mut s, doc) = open(&t);
    assert_eq!(
        swap(&mut s, doc, 0, front(1), front(2)).unwrap_err().code,
        "assign-impossible"
    );

    // Every page the same number of times: the slots are places of the order as before, and
    // the copies of a page go along with it.
    let t = TestJob::new(3, (90.0, 50.0), 3.0).layout(
        nup_copies(2, 2, 2),
        (320.0, 450.0),
        WorkStyle::Simplex,
    );
    let (mut s, doc) = open(&t);
    let shown = pages_of(&mut s, doc, 0, 0);
    swap(&mut s, doc, 0, front(0), front(2)).unwrap();
    s.settle();
    let now = pages_of(&mut s, doc, 0, 0);
    assert_eq!(now, vec![shown[2], shown[2], shown[0], shown[0]]);
}

fn cut_stack(rows: u32, cols: u32) -> Generator {
    Generator::CutStack {
        rows,
        cols,
        slot_size: Size::new(mm(90.0), mm(50.0)),
        stack_order: StackOrder::RowMajor,
        max_stack: None,
        blank_slots: BlankSlots::AtEnd,
        duplex: false,
        copies: 1,
        items_per_slot: 1,
        sequential_lanes: 0,
        lane_axis: Axis::Rows,
    }
}

#[test]
fn a_drop_that_the_sheet_would_not_show_is_refused() {
    // Cut and stack: four pages in two slots make stacks of two. Sheet 0 shows pages 0 and 2.
    // A fifth page in the second slot makes stacks of three, so slot 1 of sheet 0 would show
    // page 3 and the dropped page would be on another sheet.
    let t = TestJob::new(4, (90.0, 50.0), 3.0).layout(
        cut_stack(1, 2),
        (320.0, 450.0),
        WorkStyle::Simplex,
    );
    let (mut s, doc) = open(&t);
    let x = extra(1);
    add_blank_pages(&mut s, doc, &[x]);
    let shown = pages_of(&mut s, doc, 0, 0);
    assert_eq!(shown, vec![Some(page_id(0)), Some(page_id(2))]);
    let r0 = revision(&s, doc);
    assert_eq!(
        assign(&mut s, doc, 0, vec![x], vec![front(1)])
            .unwrap_err()
            .code,
        "assign-impossible"
    );
    assert_eq!(revision(&s, doc), r0, "nothing changed");

    // The length stays the same when a page of the part moves: the slots hold.
    swap(&mut s, doc, 0, front(0), front(1)).unwrap();
    s.settle();
    assert_eq!(
        pages_of(&mut s, doc, 0, 0),
        vec![Some(page_id(2)), Some(page_id(0))]
    );
    assign(&mut s, doc, 0, vec![page_id(3)], vec![front(0)]).unwrap();
    s.settle();
    assert_eq!(pages_of(&mut s, doc, 0, 0)[0], Some(page_id(3)));
}

#[test]
fn a_slot_that_shows_no_page_or_does_not_exist_takes_nothing() {
    // Seven pages 2 x 2: the last slot of sheet 1 is blank.
    let t =
        TestJob::new(7, (90.0, 50.0), 3.0).layout(nup(2, 2), (320.0, 450.0), WorkStyle::Simplex);
    let (mut s, doc) = open(&t);
    let r0 = revision(&s, doc);
    let sheet1 = pages_of(&mut s, doc, 0, 1);
    assert_eq!(sheet1[3], None);
    for result in [
        s.handle(Request::AssignPages {
            doc,
            layout: layout_id(0),
            sheet: 1,
            pages: vec![page_id(0)],
            targets: vec![front(3)],
            if_revision: None,
        }),
        assign(&mut s, doc, 0, vec![page_id(0)], vec![front(99)]),
        swap(&mut s, doc, 0, front(0), front(99)),
    ] {
        assert_eq!(result.unwrap_err().code, "assign-impossible");
    }
    assert_eq!(revision(&s, doc), r0, "nothing changed");
    let error = s
        .handle(Request::SwapSlots {
            doc,
            layout: layout_id(0),
            sheet: 40,
            a: front(0),
            b: front(1),
            if_revision: None,
        })
        .unwrap_err();
    assert_eq!(error.code, "no-such-sheet");
    let error = s
        .handle(Request::SwapSlots {
            doc,
            layout: layout_id(0),
            sheet: 0,
            a: front(0),
            b: front(1),
            if_revision: Some(r0 + 5),
        })
        .unwrap_err();
    assert_eq!(error.code, "stale");
}

fn manual_slot(n: u128, x0: f64, content: SlotContent) -> SlotDef {
    SlotDef {
        id: SlotId(uuid::Uuid::from_u128(0x7700 + n)),
        trim_rect: LengthRect {
            x0: mm(x0),
            y0: mm(10.0),
            x1: mm(x0 + 90.0),
            y1: mm(60.0),
        },
        rotation: Rotation::Quadrant(Quadrant::R0),
        bleed: Default::default(),
        content,
        crop_marks: Default::default(),
        label: None,
    }
}

fn contents(s: &Session, doc: DocId) -> Vec<SlotContent> {
    let job = s.document(doc).unwrap().job();
    match &job.layouts[0].generator {
        Generator::Manual { slots } => slots.iter().map(|d| d.content).collect(),
        other => panic!("not manual: {other:?}"),
    }
}

#[test]
fn free_montage_swaps_and_sets_the_content_of_slots() {
    let t = TestJob::new(6, (90.0, 50.0), 0.0).layout(
        Generator::Manual {
            slots: vec![
                manual_slot(0, 10.0, SlotContent::Page { page: page_id(0) }),
                manual_slot(1, 110.0, SlotContent::Assigned { index: 1 }),
                manual_slot(2, 210.0, SlotContent::Empty),
            ],
        },
        (420.0, 300.0),
        WorkStyle::Simplex,
    );
    let (mut s, doc) = open(&t);
    let steps = history(&mut s, doc).len();
    swap(&mut s, doc, 0, front(0), front(1)).unwrap();
    assert_eq!(
        contents(&s, doc),
        vec![
            SlotContent::Assigned { index: 1 },
            SlotContent::Page { page: page_id(0) },
            SlotContent::Empty,
        ]
    );
    assert_eq!(
        history(&mut s, doc).len(),
        steps + 1,
        "both slots in one step"
    );
    s.handle(Request::Undo { doc }).unwrap();
    assert_eq!(contents(&s, doc)[0], SlotContent::Page { page: page_id(0) });

    // Pages are put into the slots, an empty slot too.
    assign(
        &mut s,
        doc,
        0,
        vec![page_id(4), page_id(5)],
        vec![front(2), front(0)],
    )
    .unwrap();
    assert_eq!(
        contents(&s, doc),
        vec![
            SlotContent::Page { page: page_id(5) },
            SlotContent::Assigned { index: 1 },
            SlotContent::Page { page: page_id(4) },
        ]
    );
    // The back of a free montage has no slots of its own.
    let back = SlotKey {
        side: Side::Back,
        index: 0,
    };
    assert_eq!(
        swap(&mut s, doc, 0, front(0), back).unwrap_err().code,
        "assign-impossible"
    );
}

fn rows() -> TestJob {
    rows_of(4, Count::Fixed(2), Count::Fixed(2), FillLastSheet::Blank)
}

fn rows_of(pages: usize, rows: Count, cols: Count, fill: FillLastSheet) -> TestJob {
    let (front, rotation) = (Pattern::PerRow, Default::default());
    step_job(
        pages,
        (rows, cols),
        (front, BackPattern::None),
        rotation,
        fill,
        WorkStyle::Simplex,
    )
}

fn step_job(
    pages: usize,
    (rows, cols): (Count, Count),
    (front, back): (Pattern, BackPattern),
    rotation: SlotRotation,
    fill: FillLastSheet,
    style: WorkStyle,
) -> TestJob {
    TestJob::new(pages, (90.0, 50.0), 3.0).layout(
        Generator::StepRepeat {
            rows,
            cols,
            slot_size: Size::new(mm(90.0), mm(50.0)),
            rotation,
            spacing: Default::default(),
            row_heights: None,
            col_widths: None,
            front,
            back,
            fill_last_sheet: fill,
        },
        (320.0, 450.0),
        style,
    )
}

fn set_override(s: &mut Session, doc: DocId, index: u32, offset: (f64, f64), hidden: bool) {
    s.handle(Request::Dispatch {
        doc,
        command: Command::SetSlotOverride {
            layout: layout_id(0),
            value: SlotOverride {
                slot: front(index),
                offset: Point::new(mm(offset.0), mm(offset.1)),
                rotation: None,
                hidden,
            },
        },
        if_revision: None,
    })
    .unwrap();
    s.settle();
}

fn front_pattern(s: &Session, doc: DocId) -> Pattern {
    match &s.document(doc).unwrap().job().layouts[0].generator {
        Generator::StepRepeat { front, .. } => front.clone(),
        other => panic!("not step and repeat: {other:?}"),
    }
}

#[test]
fn a_matrix_follows_the_cells_not_the_pages() {
    let (mut s, doc) = open(&rows());
    // One page per row: row 0 shows page 0, row 1 page 1.
    let shown = pages_of(&mut s, doc, 0, 0);
    assert_eq!(
        shown,
        vec![
            Some(page_id(0)),
            Some(page_id(0)),
            Some(page_id(1)),
            Some(page_id(1))
        ]
    );

    // Dropping the page of row 1 on a cell of row 0 sets that cell: the pattern becomes a
    // matrix that holds for every sheet.
    assign(&mut s, doc, 0, vec![page_id(1)], vec![front(0)]).unwrap();
    assert_eq!(
        front_pattern(&s, doc),
        Pattern::Matrix {
            cells: vec![vec![Some(2), Some(1)], vec![Some(2), Some(2)]]
        }
    );
    s.settle();
    let shown = pages_of(&mut s, doc, 0, 0);
    assert_eq!(shown[0], Some(page_id(1)));

    // Swapping two cells exchanges their entries.
    swap(&mut s, doc, 0, front(1), front(2)).unwrap();
    assert_eq!(
        front_pattern(&s, doc),
        Pattern::Matrix {
            cells: vec![vec![Some(2), Some(2)], vec![Some(1), Some(2)]]
        }
    );
    // A page the sheet does not show cannot be put into a cell.
    assert_eq!(
        assign(&mut s, doc, 0, vec![page_id(3)], vec![front(0)])
            .unwrap_err()
            .code,
        "assign-impossible"
    );
}

#[test]
fn a_matrix_drop_on_a_slot_the_sheet_does_not_have_is_refused() {
    let (mut s, doc) = open(&rows());
    let r0 = revision(&s, doc);
    // A 2 x 2 grid has the slots 0 to 3; 99 does not exist, and neither does 4.
    for index in [4, 99] {
        let refused = assign(&mut s, doc, 0, vec![page_id(1)], vec![front(index)]).unwrap_err();
        assert_eq!(refused.code, "assign-impossible");
        let refused = swap(&mut s, doc, 0, front(0), front(index)).unwrap_err();
        assert_eq!(refused.code, "assign-impossible");
    }
    assert_eq!(revision(&s, doc), r0, "nothing changed");
}

#[test]
fn a_moved_or_hidden_slot_does_not_change_the_grid_of_a_matrix() {
    // Slot 0 moved up: the placements no longer form the 2 x 2 grid the generator has.
    let (mut s, doc) = open(&rows());
    set_override(&mut s, doc, 0, (0.0, 5.0), false);
    swap(&mut s, doc, 0, front(0), front(2)).unwrap();
    assert_eq!(
        front_pattern(&s, doc),
        Pattern::Matrix {
            cells: vec![vec![Some(2), Some(1)], vec![Some(1), Some(2)]]
        }
    );

    // Slot 3 hidden: the sheet has three placements, the grid still has four cells.
    let (mut s, doc) = open(&rows());
    set_override(&mut s, doc, 3, (0.0, 0.0), true);
    swap(&mut s, doc, 0, front(0), front(2)).unwrap();
    assert_eq!(
        front_pattern(&s, doc),
        Pattern::Matrix {
            cells: vec![vec![Some(2), Some(1)], vec![Some(1), Some(2)]]
        }
    );
    // Page 1 is where the second row's entry is now (slot 0); dropped on slot 1 it is copied.
    assign(&mut s, doc, 0, vec![page_id(1)], vec![front(1)]).unwrap();
    assert_eq!(
        front_pattern(&s, doc),
        Pattern::Matrix {
            cells: vec![vec![Some(2), Some(2)], vec![Some(1), Some(2)]]
        }
    );
}

#[test]
fn automatic_counts_with_moved_slots_leave_the_grid_unknown() {
    let t = rows_of(4, Count::Auto, Count::Auto, FillLastSheet::Blank);
    let (mut s, doc) = open(&t);
    let r0 = revision(&s, doc);
    // The sheet tells the grid while nothing is moved.
    swap(&mut s, doc, 0, front(0), front(3)).unwrap();
    assert!(revision(&s, doc) > r0, "the swap went through");
    s.handle(Request::Undo { doc }).unwrap();

    // With a moved slot it cannot: refuse instead of guessing.
    set_override(&mut s, doc, 0, (0.0, 5.0), false);
    let r1 = revision(&s, doc);
    assert_eq!(
        swap(&mut s, doc, 0, front(0), front(3)).unwrap_err().code,
        "assign-impossible"
    );
    assert_eq!(
        assign(&mut s, doc, 0, vec![page_id(1)], vec![front(0)])
            .unwrap_err()
            .code,
        "assign-impossible"
    );
    assert_eq!(revision(&s, doc), r1, "nothing changed");
}

#[test]
fn a_cyclic_last_sheet_cannot_be_written_as_a_matrix() {
    // Three pages, one per row: the last sheet repeats page 0 in its second row when the fill
    // is cyclic, which a matrix cannot say.
    let (mut s, doc) = open(&rows_of(
        3,
        Count::Fixed(2),
        Count::Fixed(2),
        FillLastSheet::Cycle,
    ));
    let r0 = revision(&s, doc);
    assert_eq!(
        swap(&mut s, doc, 0, front(0), front(2)).unwrap_err().code,
        "assign-impossible"
    );
    assert_eq!(
        assign(&mut s, doc, 0, vec![page_id(1)], vec![front(0)])
            .unwrap_err()
            .code,
        "assign-impossible"
    );
    assert_eq!(revision(&s, doc), r0, "nothing changed");

    // Left blank, the same layout takes the matrix: nothing printed is lost.
    let (mut s, doc) = open(&rows_of(
        3,
        Count::Fixed(2),
        Count::Fixed(2),
        FillLastSheet::Blank,
    ));
    swap(&mut s, doc, 0, front(0), front(2)).unwrap();
}

#[test]
fn a_drop_that_changes_how_many_pages_a_sheet_takes_is_refused() {
    // [[1, 2]]: a sheet takes two pages; sheet 0 shows pages 0 and 1, sheet 1 pages 2 and 3.
    let cells = vec![vec![Some(1), Some(2)]];
    let t = step_job(
        4,
        (Count::Fixed(1), Count::Fixed(2)),
        (
            Pattern::Matrix {
                cells: cells.clone(),
            },
            BackPattern::None,
        ),
        Default::default(),
        FillLastSheet::Blank,
        WorkStyle::Simplex,
    );
    let (mut s, doc) = open(&t);
    let r0 = revision(&s, doc);
    // Page 2 on the second slot of sheet 1 would make the matrix [[1, 1]]: a sheet then takes
    // one page, and sheet 1 would show page 1 twice instead of pages 2 and 2.
    let refused = s
        .handle(Request::AssignPages {
            doc,
            layout: layout_id(0),
            sheet: 1,
            pages: vec![page_id(2)],
            targets: vec![front(1)],
            if_revision: None,
        })
        .unwrap_err();
    assert_eq!(refused.code, "assign-impossible");
    assert_eq!(front_pattern(&s, doc), Pattern::Matrix { cells });
    assert_eq!(revision(&s, doc), r0, "nothing changed");

    // The largest entry stays: page 1 (entry 2) on the first slot gives [[2, 2]].
    assign(&mut s, doc, 0, vec![page_id(1)], vec![front(0)]).unwrap();
    assert_eq!(
        front_pattern(&s, doc),
        Pattern::Matrix {
            cells: vec![vec![Some(2), Some(2)]]
        }
    );

    // A swap keeps every entry and always goes through.
    let (mut s, doc) = open(&t);
    swap(&mut s, doc, 0, front(0), front(1)).unwrap();
    assert_eq!(
        front_pattern(&s, doc),
        Pattern::Matrix {
            cells: vec![vec![Some(2), Some(1)]]
        }
    );
}

#[test]
fn rows_of_different_lengths_are_not_a_grid() {
    // Automatic columns count per row: the first row (not turned) takes three slots, the
    // second (turned) six. Nine slots are no 3 x 3 grid.
    let t = step_job(
        4,
        (Count::Fixed(2), Count::Auto),
        (Pattern::PerRow, BackPattern::None),
        SlotRotation::PerRow {
            rotations: vec![Quadrant::R0, Quadrant::R90],
        },
        FillLastSheet::Blank,
        WorkStyle::Simplex,
    );
    let (mut s, doc) = open(&t);
    let shown = pages_of(&mut s, doc, 0, 0);
    assert_eq!(
        shown.len(),
        9,
        "three slots in the first row, six in the second"
    );
    let r0 = revision(&s, doc);
    assert_eq!(
        swap(&mut s, doc, 0, front(0), front(3)).unwrap_err().code,
        "assign-impossible"
    );
    assert_eq!(
        assign(&mut s, doc, 0, vec![page_id(1)], vec![front(0)])
            .unwrap_err()
            .code,
        "assign-impossible"
    );
    assert_eq!(revision(&s, doc), r0, "nothing changed");
}

#[test]
fn a_layout_that_names_no_part_takes_the_pages_of_all_parts() {
    // As in the engine: without parts, a layout takes the pages of every part of the job.
    let mut t = sequence();
    t.last_layout().parts.clear();
    let (mut s, doc) = open(&t);
    let shown = pages_of(&mut s, doc, 0, 0);
    assert_eq!(shown.iter().flatten().count(), 4, "the sheet shows pages");
    let before = part_pages(&s, doc);
    let (a, c) = (shown[0].unwrap(), shown[2].unwrap());
    swap(&mut s, doc, 0, front(0), front(2)).unwrap();
    let after = part_pages(&s, doc);
    let at = |pages: &[PageId], p: PageId| pages.iter().position(|x| *x == p).unwrap();
    assert_eq!(at(&after, a), at(&before, c));
    assert_eq!(at(&after, c), at(&before, a));

    assign(&mut s, doc, 0, vec![page_id(6)], vec![front(1)]).unwrap();
    s.settle();
    assert_eq!(pages_of(&mut s, doc, 0, 0)[1], Some(page_id(6)));
}

#[test]
fn a_layout_that_takes_its_pages_by_rule_leaves_the_order_alone() {
    // A size rule filters the pages of the part; an edit of the order could not say which
    // pages the layout then takes.
    let mut t = sequence();
    t.last_layout().assignment.rules.push(AssignRule::PageSize {
        size: Size::new(mm(90.0), mm(50.0)),
        tolerance: mm(1.0),
    });
    let (mut s, doc) = open(&t);
    let r0 = revision(&s, doc);
    assert_eq!(
        swap(&mut s, doc, 0, front(0), front(2)).unwrap_err().code,
        "assign-impossible"
    );
    assert_eq!(
        assign(&mut s, doc, 0, vec![page_id(6)], vec![front(1)])
            .unwrap_err()
            .code,
        "assign-impossible"
    );
    assert_eq!(revision(&s, doc), r0, "nothing changed");
}

#[test]
fn the_fixed_back_page_of_a_sequence_cannot_be_moved_by_order() {
    // Page 1 is the back of every sheet and is not part of the front sequence: the part order
    // cannot move it.
    let t = step_job(
        4,
        (Count::Fixed(1), Count::Fixed(2)),
        (
            Pattern::Sequence { copies_per_page: 1 },
            BackPattern::SamePage { page: page_id(1) },
        ),
        Default::default(),
        FillLastSheet::Blank,
        WorkStyle::WorkAndBack,
    );
    let (mut s, doc) = open(&t);
    let shown = pages_of(&mut s, doc, 0, 0);
    assert_eq!(shown.len(), 2);
    let r0 = revision(&s, doc);
    let back = SlotKey {
        side: Side::Back,
        index: 0,
    };
    assert_eq!(
        swap(&mut s, doc, 0, front(0), back).unwrap_err().code,
        "assign-impossible"
    );
    assert_eq!(
        assign(&mut s, doc, 0, vec![page_id(1)], vec![front(0)])
            .unwrap_err()
            .code,
        "assign-impossible"
    );
    assert_eq!(
        assign(&mut s, doc, 0, vec![page_id(2)], vec![back])
            .unwrap_err()
            .code,
        "assign-impossible"
    );
    assert_eq!(revision(&s, doc), r0, "nothing changed");

    // The other pages of the sequence still move.
    swap(&mut s, doc, 0, front(0), front(1)).unwrap();
}

#[test]
fn automatic_counts_on_a_turned_form_do_not_tell_the_grid() {
    // Work and turn doubles the slots of the front: one row of automatic columns shows its
    // work cells and their backing cells, twice as many as the generator has.
    let t = step_job(
        4,
        (Count::Fixed(1), Count::Auto),
        (Pattern::PerCol, BackPattern::None),
        Default::default(),
        FillLastSheet::Blank,
        WorkStyle::WorkAndTurn,
    );
    let (mut s, doc) = open(&t);
    let r0 = revision(&s, doc);
    assert_eq!(
        swap(&mut s, doc, 0, front(0), front(1)).unwrap_err().code,
        "assign-impossible"
    );
    assert_eq!(revision(&s, doc), r0, "nothing changed");

    // Fixed counts name the work cells; a drop onto a backing cell is refused.
    let t = step_job(
        4,
        (Count::Fixed(1), Count::Fixed(2)),
        (Pattern::PerCol, BackPattern::None),
        Default::default(),
        FillLastSheet::Blank,
        WorkStyle::WorkAndTurn,
    );
    let (mut s, doc) = open(&t);
    swap(&mut s, doc, 0, front(0), front(1)).unwrap();
    assert_eq!(
        assign(&mut s, doc, 0, vec![page_id(0)], vec![front(3)])
            .unwrap_err()
            .code,
        "assign-impossible"
    );
}
