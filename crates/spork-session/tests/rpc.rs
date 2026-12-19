// SPDX-License-Identifier: GPL-3.0-or-later

//! Acceptance tests of the session contract (spec `session-rpc` 13): revisions, conditional
//! commands, engine slices, bundled computation, changed layouts and the view state.

#[path = "../../spork-engine/tests/common/mod.rs"]
mod common;

use std::sync::Arc;

use common::{TestJob, layout_id, page_id};
use spork_geom::{Length, Side, Size};
use spork_library::Library;
use spork_model::analysis::{ANALYSIS_VERSION, PreflightReport, SourceAnalysis};
use spork_model::common::EntityPath;
use spork_model::layout::{
    DuplexMode, FillLastSheet, Generator, NUpOrder, SheetSizeSpec, WorkStyle,
};
use spork_model::{PageId, PropertyPath, RenderContext, SourceId};
use spork_session::{
    Command, DocId, Event, Identity, Request, Response, SelectMode, SelectScope, SelectionItem,
    Session, Similar, Slice, SliceData, Tool, ViewChange,
};

fn nup(rows: u32, cols: u32) -> Generator {
    Generator::NUpSequential {
        rows,
        cols,
        slot_size: Size::new(Length::mm(90.0), Length::mm(50.0)),
        order: NUpOrder::ZRow,
        copies_per_page: 1,
        fill_last_sheet: FillLastSheet::Blank,
        duplex_mode: DuplexMode::Off,
    }
}

/// Two products of 20 business cards each, 2×2 on layout 0 and 4×2 on layout 1.
fn cards() -> TestJob {
    let mut t = TestJob::new(20, (90.0, 50.0), 3.0);
    let (_, second) = t.add_product(1, (90.0, 50.0), 3.0, 20);
    let mut t = t
        .layout(nup(2, 2), (320.0, 450.0), WorkStyle::Simplex)
        .layout(nup(4, 2), (320.0, 450.0), WorkStyle::Simplex);
    t.last_layout().parts = vec![second];
    t
}

/// A session with the job of `t` open, its analysis known, and the events so far taken.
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
    s.handle(dispatch(doc, Command::ReplaceJob { job: Box::new(job) }))
        .unwrap();
    s.settle();
    s.take_events();
    (s, doc)
}

fn dispatch(doc: DocId, command: Command) -> Request {
    Request::Dispatch {
        doc,
        command,
        if_revision: None,
    }
}

fn set(target: EntityPath, pointer: &str, value: serde_json::Value) -> Command {
    Command::SetProperty {
        path: PropertyPath {
            target,
            pointer: pointer.to_owned(),
        },
        value,
    }
}

fn rename(name: &str) -> Command {
    set(EntityPath::Job, "/meta/name", serde_json::json!(name))
}

fn revision(s: &Session, doc: DocId) -> u64 {
    s.document(doc).unwrap().revision()
}

fn slice(s: &mut Session, doc: DocId, slice: Slice) -> (u64, SliceData) {
    match s.handle(Request::GetSlice { doc, slice }).unwrap() {
        Response::Slice { revision, data } => (revision, data),
        other => panic!("unexpected {other:?}"),
    }
}

fn view(s: &mut Session, doc: DocId, change: ViewChange) -> spork_session::ViewState {
    match s.handle(Request::UpdateView { doc, change }).unwrap() {
        Response::View { view } => view,
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn every_change_of_the_job_raises_the_revision_by_one() {
    let (mut s, doc) = open(&cards());
    let mut expected = revision(&s, doc);
    let mut step = |s: &mut Session, request: Request, changes: bool| {
        let text = format!("{request:?}");
        s.handle(request).unwrap();
        if changes {
            expected += 1;
        }
        assert_eq!(revision(s, doc), expected, "after {text}");
    };
    step(&mut s, dispatch(doc, rename("a")), true);
    step(
        &mut s,
        Request::BeginTx {
            doc,
            label: None,
            if_revision: None,
        },
        false,
    );
    step(&mut s, dispatch(doc, rename("b")), true);
    step(&mut s, dispatch(doc, rename("c")), true);
    step(&mut s, Request::CommitTx { doc }, false);
    step(&mut s, Request::Undo { doc }, true);
    step(&mut s, Request::Redo { doc }, true);
    // Position 1 is after opening (the job was set with one step).
    step(&mut s, Request::GotoHistory { doc, position: 1 }, true);
    step(&mut s, Request::Redo { doc }, true);
    step(&mut s, Request::Redo { doc }, true);
    step(
        &mut s,
        Request::BeginTx {
            doc,
            label: None,
            if_revision: None,
        },
        false,
    );
    step(&mut s, dispatch(doc, rename("d")), true);
    step(&mut s, Request::CancelTx { doc }, true);
    // Nothing to redo: nothing changes.
    step(&mut s, Request::Redo { doc }, false);
    // Slices and the view do not change the job.
    step(
        &mut s,
        Request::GetSlice {
            doc,
            slice: Slice::Stats,
        },
        false,
    );
    step(
        &mut s,
        Request::UpdateView {
            doc,
            change: ViewChange::FlipSide,
        },
        false,
    );
}

#[test]
fn a_command_for_an_older_revision_fails_and_changes_nothing() {
    let (mut s, doc) = open(&cards());
    let (_, before) = slice(&mut s, doc, Slice::Job);
    let current = revision(&s, doc);
    for request in [
        Request::Dispatch {
            doc,
            command: rename("zu spät"),
            if_revision: Some(current - 1),
        },
        Request::BeginTx {
            doc,
            label: None,
            if_revision: Some(current + 1),
        },
        Request::ReplaceLast {
            doc,
            commands: vec![rename("zu spät")],
            label: None,
            if_revision: Some(0),
        },
    ] {
        let error = s.handle(request).unwrap_err();
        assert_eq!(error.code, "stale");
    }
    let (_, after) = slice(&mut s, doc, Slice::Job);
    assert_eq!(before, after);
    assert_eq!(revision(&s, doc), current);
    assert!(!s.document(doc).unwrap().in_tx());

    s.handle(Request::Dispatch {
        doc,
        command: rename("rechtzeitig"),
        if_revision: Some(current),
    })
    .unwrap();
    assert_eq!(revision(&s, doc), current + 1);
}

#[test]
fn engine_slices_are_those_of_the_engine() {
    let t = cards();
    let imposed = t.impose();
    let plan = t.plan();
    let (mut s, doc) = open(&t);

    let (_, SliceData::Imposed { sheets }) = slice(&mut s, doc, Slice::Imposed { layout: None })
    else {
        panic!("no sheet list");
    };
    let ids: Vec<_> = sheets.iter().map(|sheet| sheet.id).collect();
    let expected: Vec<_> = imposed.sheets.iter().map(|sheet| sheet.id).collect();
    assert_eq!(ids, expected);
    for (summary, sheet) in sheets.iter().zip(&imposed.sheets) {
        assert_eq!(summary.paper_rect, sheet.paper_rect);
        assert_eq!(summary.copies, sheet.copies);
        assert_eq!(summary.run_length, sheet.run_length);
        assert_eq!(summary.yield_per_sheet, sheet.yield_per_sheet);
        assert_eq!(summary.index_in_part, sheet.index_in_part);
    }
    // 20 cards: 5 sheets of 4 and 3 sheets of 8.
    assert_eq!(sheets.len(), 8);

    let (_, SliceData::Imposed { sheets: second }) = slice(
        &mut s,
        doc,
        Slice::Imposed {
            layout: Some(layout_id(1)),
        },
    ) else {
        panic!("no sheet list");
    };
    assert_eq!(second.len(), 3);
    assert!(second.iter().all(|sheet| sheet.id.layout == layout_id(1)));
    assert_eq!(second[0].position, 5);

    for (i, expected) in imposed.sheets.iter().enumerate() {
        let (_, SliceData::Sheet { sheet, .. }) = slice(
            &mut s,
            doc,
            Slice::Sheet {
                layout: expected.id.layout,
                index: expected.id.index,
            },
        ) else {
            panic!("no sheet");
        };
        assert_eq!(*sheet, plan.sheet(i).unwrap().0);
        assert_eq!(&*sheet, expected);
    }
    let error = s
        .handle(Request::GetSlice {
            doc,
            slice: Slice::Sheet {
                layout: layout_id(1),
                index: 3,
            },
        })
        .unwrap_err();
    assert_eq!(error.code, "no-such-sheet");

    let (_, SliceData::Stats { stats }) = slice(&mut s, doc, Slice::Stats) else {
        panic!("no stats");
    };
    assert_eq!(stats, imposed.stats);
    let (_, SliceData::CutPlans { plans }) = slice(&mut s, doc, Slice::CutPlans) else {
        panic!("no cut plans");
    };
    assert_eq!(plans, imposed.cut_plans);
}

#[test]
fn a_slice_answers_for_the_current_revision() {
    let (mut s, doc) = open(&cards());
    s.handle(dispatch(
        doc,
        set(
            EntityPath::Layout { id: layout_id(0) },
            "/generator/rows",
            serde_json::json!(1),
        ),
    ))
    .unwrap();
    // No settle: the slice computes first and answers for the new revision.
    let (rev, SliceData::Imposed { sheets }) = slice(
        &mut s,
        doc,
        Slice::Imposed {
            layout: Some(layout_id(0)),
        },
    ) else {
        panic!("no sheet list");
    };
    assert_eq!(rev, revision(&s, doc));
    assert_eq!(sheets.len(), 10);
}

#[test]
fn queued_changes_are_computed_once() {
    let (mut s, doc) = open(&cards());
    for i in 0..100 {
        s.handle(dispatch(doc, rename(&format!("Name {i}"))))
            .unwrap();
    }
    assert!(!s.is_settled());
    s.settle();
    assert!(s.is_settled());
    let events = s.take_events();
    let computed = events
        .iter()
        .filter(|e| matches!(e, Event::ImposedChanged { .. }))
        .count();
    assert_eq!(computed, 1);
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, Event::JobChanged { .. }))
            .count(),
        100
    );
    // The event for the computed revision comes after the job changes.
    let current = revision(&s, doc);
    assert!(
        matches!(events.last(), Some(Event::ImposedChanged { revision, .. }) if *revision == current)
    );
}

#[test]
fn only_changed_layouts_are_reported() {
    let (mut s, doc) = open(&cards());
    let resize = |s: &mut Session, layout: u128| {
        s.handle(dispatch(
            doc,
            set(
                EntityPath::Layout {
                    id: layout_id(layout),
                },
                "/sheet/sheet_size",
                serde_json::to_value(SheetSizeSpec::Fixed {
                    size: Size::new(Length::mm(330.0), Length::mm(480.0)),
                })
                .unwrap(),
            ),
        ))
        .unwrap();
        s.settle();
        s.take_events()
            .into_iter()
            .find_map(|e| match e {
                Event::ImposedChanged {
                    layouts, sheets, ..
                } => Some((layouts, sheets)),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(resize(&mut s, 1), (vec![layout_id(1)], 8));
    assert_eq!(resize(&mut s, 0), (vec![layout_id(0)], 8));

    // Changing the pages of the second product reports only the layout that places them.
    s.handle(dispatch(
        doc,
        Command::RemovePages {
            ids: vec![page_id(39)],
        },
    ))
    .unwrap();
    s.settle();
    let changed = s.take_events().into_iter().find_map(|e| match e {
        Event::ImposedChanged { layouts, .. } => Some(layouts),
        _ => None,
    });
    assert_eq!(changed, Some(vec![layout_id(1)]));

    // A change that does not touch the layouts reports none, but still says the revision is
    // computed.
    s.handle(dispatch(doc, rename("anders"))).unwrap();
    s.settle();
    let changed = s.take_events().into_iter().find_map(|e| match e {
        Event::ImposedChanged { layouts, .. } => Some(layouts),
        _ => None,
    });
    // The job name is a mark text variable: the layouts' keys include the job data.
    assert_eq!(changed, Some(vec![layout_id(0), layout_id(1)]));
}

#[test]
fn selection_changes() {
    let (mut s, doc) = open(&cards());
    let page = |n: usize| SelectionItem::Page { id: page_id(n) };
    let select = |s: &mut Session, items: Vec<SelectionItem>, mode| {
        view(s, doc, ViewChange::Select { items, mode }).selection
    };
    assert_eq!(
        select(&mut s, vec![page(1), page(2), page(1)], SelectMode::Replace),
        vec![page(1), page(2)]
    );
    assert_eq!(
        select(&mut s, vec![page(3), page(1)], SelectMode::Add),
        vec![page(1), page(2), page(3)]
    );
    assert_eq!(
        select(&mut s, vec![page(2)], SelectMode::Remove),
        vec![page(1), page(3)]
    );
    assert_eq!(
        select(&mut s, vec![page(1), page(4)], SelectMode::Toggle),
        vec![page(3), page(4)]
    );
    // Items that do not exist are left out.
    let gone = SelectionItem::Page { id: page_id(99) };
    assert_eq!(select(&mut s, vec![gone], SelectMode::Replace), vec![]);

    let all = view(
        &mut s,
        doc,
        ViewChange::SelectAll {
            scope: SelectScope::Pages,
        },
    )
    .selection;
    assert_eq!(all.len(), 40);
    select(&mut s, vec![page(0)], SelectMode::Replace);
    let inverted = view(
        &mut s,
        doc,
        ViewChange::InvertSelection {
            scope: SelectScope::Pages,
        },
    )
    .selection;
    assert_eq!(inverted.len(), 39);
    assert!(!inverted.contains(&page(0)));

    // No event for a change that changes nothing.
    s.take_events();
    select(&mut s, inverted.clone(), SelectMode::Replace);
    assert!(s.take_events().is_empty());
}

#[test]
fn sheet_navigation_and_slots() {
    let (mut s, doc) = open(&cards());
    let v = view(&mut s, doc, ViewChange::FirstSheet);
    assert_eq!((v.active_layout, v.active_sheet), (Some(layout_id(0)), 0));
    let v = view(&mut s, doc, ViewChange::StepSheet { delta: 6 });
    assert_eq!((v.active_layout, v.active_sheet), (Some(layout_id(1)), 1));
    let v = view(&mut s, doc, ViewChange::StepSheet { delta: 100 });
    assert_eq!((v.active_layout, v.active_sheet), (Some(layout_id(1)), 2));
    let v = view(&mut s, doc, ViewChange::StepSheet { delta: -4 });
    assert_eq!((v.active_layout, v.active_sheet), (Some(layout_id(0)), 3));
    let v = view(&mut s, doc, ViewChange::LastSheet);
    assert_eq!((v.active_layout, v.active_sheet), (Some(layout_id(1)), 2));
    let v = view(&mut s, doc, ViewChange::FlipSide);
    assert_eq!(v.active_side, Side::Back);
    let v = view(
        &mut s,
        doc,
        ViewChange::Show {
            layout: layout_id(0),
            sheet: 99,
            side: Side::Front,
        },
    );
    assert_eq!((v.active_layout, v.active_sheet), (Some(layout_id(0)), 4));
    let v = view(
        &mut s,
        doc,
        ViewChange::Tool {
            tool: Tool::Measure,
        },
    );
    assert_eq!(v.tool, Tool::Measure);

    // Layout 0, sheet 0: four cards 2×2.
    view(
        &mut s,
        doc,
        ViewChange::Show {
            layout: layout_id(0),
            sheet: 0,
            side: Side::Front,
        },
    );
    let slots = view(
        &mut s,
        doc,
        ViewChange::SelectAll {
            scope: SelectScope::SlotsOfSheet,
        },
    )
    .selection;
    assert_eq!(slots.len(), 4);
    let first = slots[0];
    view(
        &mut s,
        doc,
        ViewChange::Select {
            items: vec![first],
            mode: SelectMode::Replace,
        },
    );
    let row = view(
        &mut s,
        doc,
        ViewChange::SelectSimilar {
            to: Similar::SameRow,
        },
    )
    .selection;
    view(
        &mut s,
        doc,
        ViewChange::Select {
            items: vec![first],
            mode: SelectMode::Replace,
        },
    );
    let column = view(
        &mut s,
        doc,
        ViewChange::SelectSimilar {
            to: Similar::SameColumn,
        },
    )
    .selection;
    assert_eq!(row.len(), 2);
    assert_eq!(column.len(), 2);
    assert!(row.contains(&first) && column.contains(&first));
    assert_eq!(
        row.iter()
            .filter(|i| column.contains(i))
            .collect::<Vec<_>>(),
        vec![&first]
    );
}

#[test]
fn the_view_follows_the_job() {
    let (mut s, doc) = open(&cards());
    view(
        &mut s,
        doc,
        ViewChange::Show {
            layout: layout_id(1),
            sheet: 2,
            side: Side::Front,
        },
    );
    // Fewer pages: layout 1 keeps two sheets; the active sheet moves to the last one after
    // the job is computed, with the event after `imposed_changed`.
    let ids: Vec<_> = (32..40).map(page_id).collect();
    s.handle(dispatch(doc, Command::RemovePages { ids }))
        .unwrap();
    s.settle();
    let events = s.take_events();
    let imposed = events
        .iter()
        .position(|e| matches!(e, Event::ImposedChanged { .. }))
        .unwrap();
    let moved = events
        .iter()
        .position(|e| matches!(e, Event::ViewChanged { view, .. } if view.active_sheet == 1))
        .unwrap();
    assert!(imposed < moved);

    // Removing the layout shown moves to the first layout.
    s.handle(dispatch(doc, Command::RemoveLayout { id: layout_id(1) }))
        .unwrap();
    let view = s.document(doc).unwrap().view().clone();
    assert_eq!(
        (view.active_layout, view.active_sheet),
        (Some(layout_id(0)), 0)
    );
}

#[test]
fn the_layouts_slice_names_every_layout_in_job_order_and_follows_what_comes_goes_or_moves() {
    let t = cards();
    let (mut s, doc) = open(&t);
    let ids = |s: &mut Session| {
        let Response::Slice {
            data: SliceData::Layouts { layouts },
            ..
        } = s
            .handle(Request::GetSlice {
                doc,
                slice: Slice::Layouts,
            })
            .unwrap()
        else {
            panic!("no layouts slice");
        };
        layouts
    };
    assert_eq!(ids(&mut s), vec![layout_id(0), layout_id(1)]);

    // It is a slice of the job, not of the engine result: a layout that came out without a
    // sheet is in it as well, and it is not a slice the engine answers.
    assert!(!Slice::Layouts.is_imposed());

    let changes_of = |s: &mut Session| {
        s.take_events()
            .into_iter()
            .find_map(|event| match event {
                Event::JobChanged { changes, .. } => Some(changes),
                _ => None,
            })
            .expect("job_changed")
    };
    s.handle(dispatch(
        doc,
        Command::MoveLayout {
            id: layout_id(1),
            to: 0,
        },
    ))
    .unwrap();
    assert!(changes_of(&mut s).affects(&Slice::Layouts), "a move");
    assert_eq!(ids(&mut s), vec![layout_id(1), layout_id(0)]);

    s.handle(dispatch(doc, Command::RemoveLayout { id: layout_id(0) }))
        .unwrap();
    assert!(changes_of(&mut s).affects(&Slice::Layouts), "a removal");
    assert_eq!(ids(&mut s), vec![layout_id(1)]);

    s.handle(dispatch(doc, rename("Andere"))).unwrap();
    assert!(
        !changes_of(&mut s).affects(&Slice::Layouts),
        "a rename of the job changes no layout"
    );
}

#[test]
fn new_requests_survive_json() {
    let doc = DocId(3);
    for request in [
        Request::Dispatch {
            doc,
            command: rename("x"),
            if_revision: Some(7),
        },
        Request::UpdateView {
            doc,
            change: ViewChange::Select {
                items: vec![SelectionItem::Page { id: page_id(1) }],
                mode: SelectMode::Toggle,
            },
        },
        Request::UpdateView {
            doc,
            change: ViewChange::SelectSimilar {
                to: Similar::WithIssues,
            },
        },
        Request::GetSlice {
            doc,
            slice: Slice::Sheet {
                layout: layout_id(0),
                index: 2,
            },
        },
        Request::GetSlice {
            doc,
            slice: Slice::Imposed { layout: None },
        },
        Request::GetSlice {
            doc,
            slice: Slice::Analysis {
                source: SourceId(uuid::Uuid::from_u128(5)),
            },
        },
        Request::LocatePages {
            doc,
            pages: vec![page_id(1), page_id(2)],
        },
    ] {
        let json = serde_json::to_string(&request).unwrap();
        let back: Request = serde_json::from_str(&json).unwrap();
        assert_eq!(back, request, "{json}");
    }
    let json = serde_json::to_value(Request::GetSlice {
        doc,
        slice: Slice::Issues,
    })
    .unwrap();
    assert_eq!(
        json,
        serde_json::json!({"method": "get_slice", "params": {"doc": 3, "slice": {"kind": "issues"}}})
    );
}

#[test]
fn commands_for_the_user_interface() {
    use spork_model::layout::{SlotKey, SlotOverride};
    use spork_model::marks::MarkInstance;

    let (mut s, doc) = open(&cards());
    let pool = |s: &mut Session| -> Vec<PageId> {
        let (_, SliceData::Pages { pages, .. }) =
            slice(s, doc, Slice::Pages { start: 0, count: 5 })
        else {
            panic!("no pages");
        };
        pages.iter().map(|p| p.id).collect()
    };
    // Pages 3 and 1 before page 0: they keep their order in the pool.
    s.handle(dispatch(
        doc,
        Command::MovePages {
            pages: vec![page_id(3), page_id(1)],
            to: 0,
        },
    ))
    .unwrap();
    assert_eq!(
        pool(&mut s),
        vec![page_id(1), page_id(3), page_id(0), page_id(2), page_id(4)]
    );
    let error = s
        .handle(dispatch(
            doc,
            Command::MovePages {
                pages: vec![page_id(99)],
                to: 0,
            },
        ))
        .unwrap_err();
    assert_eq!(error.code, "command-failed");

    // A layout with a mark and two overrides, duplicated.
    let mark: MarkInstance = serde_json::from_value(serde_json::json!({
        "id": "00000000-0000-0000-0000-00000000aaaa",
        "def": {"kind": "library", "id": "mark.crop"},
    }))
    .unwrap_or_else(|_| panic!("mark json"));
    s.handle(dispatch(
        doc,
        Command::AddMark {
            layout: layout_id(0),
            mark: mark.clone(),
        },
    ))
    .unwrap();
    for index in [0, 1] {
        let slot = SlotKey {
            side: Side::Front,
            index,
        };
        s.handle(dispatch(
            doc,
            Command::SetSlotOverride {
                layout: layout_id(0),
                value: SlotOverride {
                    slot,
                    ..serde_json::from_value(
                        serde_json::json!({"slot": {"side": "front", "index": 0}}),
                    )
                    .unwrap()
                },
            },
        ))
        .unwrap();
    }
    s.handle(dispatch(
        doc,
        Command::DuplicateLayout {
            id: layout_id(0),
            new_id: layout_id(7),
            at: None,
        },
    ))
    .unwrap();
    let job = s.document(doc).unwrap().job().clone();
    let ids: Vec<_> = job.layouts.iter().map(|l| l.id).collect();
    assert_eq!(ids, vec![layout_id(0), layout_id(7), layout_id(1)]);
    let copy = &job.layouts[1];
    assert_eq!(copy.marks.len(), 1);
    assert_ne!(copy.marks[0].id, mark.id);
    assert_eq!(copy.overrides.len(), 2);
    // The same copy on every run: the mark id is derived, not random.
    let mut again = job.as_ref().clone();
    Command::DuplicateLayout {
        id: layout_id(0),
        new_id: layout_id(8),
        at: Some(9),
    }
    .apply(&mut again)
    .unwrap();
    let mut third = job.as_ref().clone();
    Command::DuplicateLayout {
        id: layout_id(0),
        new_id: layout_id(8),
        at: Some(9),
    }
    .apply(&mut third)
    .unwrap();
    assert_eq!(again, third);
    assert_eq!(again.layouts.last().unwrap().id, layout_id(8));
    assert_ne!(again.layouts.last().unwrap().marks[0].id, copy.marks[0].id);

    s.handle(dispatch(
        doc,
        Command::ClearSlotOverrides {
            layout: layout_id(7),
            slots: Some(vec![SlotKey {
                side: Side::Front,
                index: 1,
            }]),
        },
    ))
    .unwrap();
    s.handle(dispatch(
        doc,
        Command::ClearSlotOverrides {
            layout: layout_id(0),
            slots: None,
        },
    ))
    .unwrap();
    let job = s.document(doc).unwrap().job().clone();
    assert!(job.layouts[0].overrides.is_empty());
    assert_eq!(job.layouts[1].overrides.len(), 1);
    assert_eq!(job.layouts[1].overrides[0].slot.index, 0);
}

/// Messages of `handle` until `n` responses arrived and then a message matching `last`.
fn collect(
    handle: &spork_session::SessionHandle,
    n: usize,
    last: fn(&spork_session::Message) -> bool,
) -> Vec<spork_session::Message> {
    use spork_session::Message;
    let mut out = Vec::new();
    let mut responses = 0;
    while let Some(message) = handle.recv_timeout(std::time::Duration::from_secs(10)) {
        if matches!(message, Message::Response { .. }) {
            responses += 1;
        }
        let done = responses >= n && last(&message);
        out.push(message);
        if done {
            break;
        }
    }
    out
}

fn computed(message: &spork_session::Message) -> bool {
    matches!(
        message,
        spork_session::Message::Event {
            event: Event::ImposedChanged { .. }
        }
    )
}

#[test]
fn the_session_thread_answers_first_and_computes_once_for_queued_requests() {
    use spork_session::{Message, SessionClient, SessionHandle};

    let (s, doc) = open(&cards());
    let wakes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = wakes.clone();
    let handle = SessionHandle::spawn(s, move || {
        counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    });
    // Showing sheet 2 of layout 1; shrinking it to one row keeps that sheet (five sheets).
    handle.request(Request::UpdateView {
        doc,
        change: ViewChange::Show {
            layout: layout_id(1),
            sheet: 2,
            side: Side::Front,
        },
    });
    let first = collect(&handle, 1, |m| {
        matches!(
            m,
            Message::Event {
                event: Event::ViewChanged { .. }
            }
        )
    });
    assert!(matches!(first[0], Message::Response { .. }));
    assert_eq!(first.len(), 2);
    let id = handle.request(dispatch(
        doc,
        set(
            EntityPath::Layout { id: layout_id(1) },
            "/generator/rows",
            serde_json::json!(1),
        ),
    ));
    let messages = collect(&handle, 1, computed);
    let kinds: Vec<&str> = messages
        .iter()
        .map(|m| match m {
            Message::Response { .. } => "response",
            Message::Event { event } => match event {
                Event::JobChanged { .. } => "job_changed",
                Event::ImposedChanged { .. } => "imposed_changed",
                Event::ViewChanged { .. } => "view_changed",
                _ => "other",
            },
        })
        .collect();
    assert_eq!(kinds, vec!["response", "job_changed", "imposed_changed"]);
    assert!(matches!(messages[0], Message::Response { id: got, .. } if got == id));
    // The view did not need to move, so no view change follows.
    let mut received = first.len() + messages.len();

    // Twenty requests in a row: how many computations run between them depends on timing
    // (the session level test covers the queue), but one always follows the last answer.
    for i in 0..20 {
        handle.request(dispatch(doc, rename(&format!("n{i}"))));
    }
    let messages = collect(&handle, 20, computed);
    let last_response = messages
        .iter()
        .rposition(|m| matches!(m, Message::Response { .. }))
        .unwrap();
    let last_computed = messages
        .iter()
        .rposition(|m| {
            matches!(
                m,
                Message::Event {
                    event: Event::ImposedChanged { .. }
                }
            )
        })
        .unwrap();
    assert!(last_response < last_computed);
    received += messages.len();
    // Each message woke the user interface once.
    drop(handle);
    assert_eq!(wakes.load(std::sync::atomic::Ordering::SeqCst), received);
}

#[test]
fn a_mock_session_replays_a_recording() {
    use spork_session::{Message, MockSession, Recorder, SessionClient};

    let (s, doc) = open(&cards());
    let mut recorder = Recorder::new(s, "cards", "Visitenkarten auf zwei Layouts");
    let requests = vec![
        Request::GetSlice {
            doc,
            slice: Slice::Imposed { layout: None },
        },
        dispatch(doc, rename("Visitenkarten")),
        Request::GetSlice {
            doc,
            slice: Slice::Meta,
        },
        Request::GetSlice {
            doc,
            slice: Slice::Sheet {
                layout: layout_id(0),
                index: 0,
            },
        },
        Request::Undo { doc },
        Request::GetSlice {
            doc,
            slice: Slice::Meta,
        },
    ];
    let mut expected = Vec::new();
    for request in &requests {
        let result = recorder.send(request.clone());
        expected.push(result);
    }
    let recording = recorder.finish();
    let json = serde_json::to_string_pretty(&recording).unwrap();
    let mock = MockSession::from_json(&json).unwrap();
    for (request, expected) in requests.iter().zip(&expected) {
        mock.request(request.clone());
        let Some(Message::Response { result, .. }) = mock.try_recv() else {
            panic!("no answer");
        };
        assert_eq!(&result, expected);
        while mock.try_recv().is_some() {}
    }
    // The two reads of the job data got their own answers: before and after undo.
    assert_ne!(expected[2], expected[5]);
    // Repeated reads find an answer; unknown requests fail.
    mock.request(requests[0].clone());
    assert!(matches!(
        mock.try_recv(),
        Some(Message::Response { result: Ok(_), .. })
    ));
    mock.request(Request::GetSlice {
        doc,
        slice: Slice::Stats,
    });
    let Some(Message::Response { result: Err(e), .. }) = mock.try_recv() else {
        panic!("answered");
    };
    assert_eq!(e.code, "not-recorded");
}

fn checked(s: &mut Session, doc: DocId) -> (u64, Vec<spork_model::job::SourceStatus>) {
    let Response::SourcesChecked { revision, sources } =
        s.handle(Request::CheckSources { doc }).unwrap()
    else {
        panic!("no check");
    };
    (revision, sources.iter().map(|c| c.status).collect())
}

#[test]
fn checking_sources_records_changed_states_in_one_step() {
    use spork_model::job::SourceStatus;

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("karten.pdf");
    std::fs::write(&file, b"abc").unwrap();
    let mut t = cards();
    let (sha, size) = spork_model::analysis::sha256_of(&b"abc"[..]).unwrap();
    for source in &mut t.job.sources {
        source.path_abs = file.display().to_string();
        source.sha256.clone_from(&sha);
        source.size = size;
    }
    let (mut s, doc) = open(&t);
    let start = s.document(doc).unwrap().revision();

    // Unchanged: nothing recorded.
    assert_eq!(checked(&mut s, doc), (start, vec![SourceStatus::Ok]));
    assert!(s.take_events().is_empty());

    std::fs::remove_file(&file).unwrap();
    assert_eq!(
        checked(&mut s, doc),
        (start + 1, vec![SourceStatus::Missing])
    );
    let events = s.take_events();
    assert!(matches!(
        &events[..],
        [Event::JobChanged { changes, .. }] if changes.sources
    ));
    let history = s.document(doc).unwrap().history();
    assert_eq!(
        history.items().last().unwrap().label.key,
        "history-check-sources"
    );

    std::fs::write(&file, b"abd").unwrap();
    assert_eq!(
        checked(&mut s, doc),
        (start + 2, vec![SourceStatus::Changed])
    );
    std::fs::write(&file, b"abc").unwrap();
    assert_eq!(checked(&mut s, doc), (start + 3, vec![SourceStatus::Ok]));

    // While a gesture is open the states are only reported.
    std::fs::remove_file(&file).unwrap();
    s.handle(Request::BeginTx {
        doc,
        label: None,
        if_revision: None,
    })
    .unwrap();
    assert_eq!(
        checked(&mut s, doc),
        (start + 3, vec![SourceStatus::Missing])
    );
}

#[test]
fn library_requests_change_the_library_and_compute_again() {
    use spork_model::{Asset, AssetId, AssetKind, AssetRef};
    use spork_session::LibraryLayer;

    let user = tempfile::tempdir().unwrap();
    let library = Library::load(&spork_library::LibraryDirs {
        team: Vec::new(),
        user: Some(user.path().to_path_buf()),
    });
    let mut s =
        Session::new(Arc::new(library), Identity::default()).with_context(RenderContext::default);
    let doc = new_doc(&mut s);

    let Response::Assets { items } = s
        .handle(Request::ListAssets {
            kind: AssetKind::Paper,
            query: Some("COATED-100".into()),
            layer: None,
        })
        .unwrap()
    else {
        panic!("no list");
    };
    assert!(!items.is_empty());
    assert!(
        items
            .iter()
            .all(|i| i.layer == LibraryLayer::Builtin && !i.writable && !i.hidden)
    );
    let reference = AssetRef::new(AssetKind::Paper, AssetId::new("paper.coated-100").unwrap());
    assert!(items.iter().any(|i| i.reference == reference));
    let Response::Asset { asset, .. } = s
        .handle(Request::GetAsset {
            reference: reference.clone(),
        })
        .unwrap()
    else {
        panic!("no asset");
    };
    let mut own = serde_json::to_value(&*asset).unwrap();
    own["paper"]["name"] = "Mein Bilderdruck".into();
    let own: Asset = serde_json::from_value(own).unwrap();
    s.handle(Request::SaveAsset {
        asset: Box::new(own),
        layer: LibraryLayer::User,
    })
    .unwrap();
    assert!(matches!(
        &s.take_events()[..],
        [Event::LibraryChanged { kinds, templates: false }] if kinds == &[AssetKind::Paper]
    ));
    // The document is computed again; its layouts did not change.
    s.settle();
    assert!(matches!(
        &s.take_events()[..],
        [Event::ImposedChanged { layouts, .. }] if layouts.is_empty()
    ));
    let Response::Assets { items } = s
        .handle(Request::ListAssets {
            kind: AssetKind::Paper,
            query: Some("coated-100".into()),
            layer: None,
        })
        .unwrap()
    else {
        panic!("no list");
    };
    let seen: Vec<_> = items
        .iter()
        .filter(|i| i.reference == reference)
        .map(|i| (i.layer, i.name.as_str(), i.hidden, i.writable))
        .collect();
    assert_eq!(
        seen[0],
        (LibraryLayer::User, "Mein Bilderdruck", false, true)
    );
    assert_eq!(seen[1].0, LibraryLayer::Builtin);
    assert!(seen[1].2);

    let err = s
        .handle(Request::DeleteAsset {
            reference: reference.clone(),
            layer: LibraryLayer::Builtin,
        })
        .unwrap_err();
    assert_eq!(err.code, "read-only");
    s.handle(Request::DeleteAsset {
        reference: reference.clone(),
        layer: LibraryLayer::User,
    })
    .unwrap();
    let err = s
        .handle(Request::GetAsset {
            reference: AssetRef::new(AssetKind::Paper, AssetId::new("paper.none").unwrap()),
        })
        .unwrap_err();
    assert_eq!(err.code, "no-such-asset");

    // A template keeps the job without sources and pages.
    s.handle(Request::SaveTemplate {
        doc,
        id: AssetId::new("template.leer").unwrap(),
        name: "Leer".into(),
        parameters: Vec::new(),
        layer: LibraryLayer::User,
    })
    .unwrap();
    // A parameter bound to an object the job does not have would fail on every use: it is
    // refused when the template is saved.
    let err = s
        .handle(Request::SaveTemplate {
            doc,
            id: AssetId::new("template.kaputt").unwrap(),
            name: "Kaputt".into(),
            parameters: vec![spork_model::library::TemplateParameter {
                name: "gutter".into(),
                label: "Gutter".into(),
                kind: spork_model::library::ParamKind::Length,
                default: serde_json::json!("5mm"),
                min: None,
                max: None,
                choices: Vec::new(),
                bindings: vec![PropertyPath {
                    target: EntityPath::Layout {
                        id: spork_model::LayoutId(uuid::Uuid::nil()),
                    },
                    pointer: "/generator/gutter".to_owned(),
                }],
            }],
            layer: LibraryLayer::User,
        })
        .unwrap_err();
    assert_eq!(err.code, "template-failed");
    assert!(
        !user
            .path()
            .join("templates/template.kaputt.spork-template")
            .exists()
    );
    let Response::Templates { items } = s.handle(Request::ListTemplates).unwrap() else {
        panic!("no templates");
    };
    let own = items
        .iter()
        .find(|t| t.id.to_string() == "template.leer")
        .unwrap();
    assert_eq!(own.layer, LibraryLayer::User);
    assert!(
        user.path()
            .join("templates/template.leer.spork-template")
            .exists()
    );
}

fn new_doc(s: &mut Session) -> DocId {
    let Response::Opened { doc, .. } = s
        .handle(Request::New {
            name: String::new(),
        })
        .unwrap()
    else {
        panic!("not opened");
    };
    s.settle();
    s.take_events();
    doc
}

#[test]
fn settings_are_kept_in_the_configuration_folder() {
    use spork_session::{Settings, Theme};

    let config = tempfile::tempdir().unwrap();
    let mut s = Session::new(Arc::new(Library::builtin()), Identity::default())
        .with_config_dir(config.path());
    let Response::Settings { settings } = s.handle(Request::GetSettings).unwrap() else {
        panic!("no settings");
    };
    assert_eq!(*settings, Settings::default());
    let mut changed = (*settings).clone();
    changed.theme = Theme::Light;
    changed.ui_scale = 5.0;
    s.handle(Request::SetSettings {
        settings: Box::new(changed),
    })
    .unwrap();
    let events = s.take_events();
    let [Event::SettingsChanged { settings }] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!(settings.theme, Theme::Light);
    assert!((settings.ui_scale - 2.0).abs() < f64::EPSILON);
    let again = Session::new(Arc::new(Library::builtin()), Identity::default())
        .with_config_dir(config.path());
    assert_eq!(again.settings(), &**settings);
}

#[test]
fn the_analysis_slice_gives_what_the_cache_holds_for_the_file() {
    let t = cards();
    let (mut s, doc) = open(&t);
    let (&source, meta) = t.sources.iter().next().unwrap();
    let (_, data) = slice(&mut s, doc, Slice::Analysis { source });
    let SliceData::Analysis {
        source: got,
        meta: got_meta,
        report,
    } = data
    else {
        panic!("no analysis");
    };
    assert_eq!(got, source);
    assert_eq!(*got_meta, *meta);
    assert_eq!(*report, PreflightReport::default());
    // Pages carry their boxes: the frames of the tiles and of the hover card.
    assert!(!got_meta.pages.is_empty());

    // A source whose file was never analysed has no analysis; one the job lacks is unknown.
    let fresh: SourceId = SourceId(uuid::Uuid::from_u128(0xfeed));
    let mut added = t.job.source(source).unwrap().clone();
    added.id = fresh;
    added.sha256 = "ab".repeat(32);
    s.handle(dispatch(doc, Command::AddSource { source: added }))
        .unwrap();
    let error = s
        .handle(Request::GetSlice {
            doc,
            slice: Slice::Analysis { source: fresh },
        })
        .unwrap_err();
    assert_eq!(error.code, "no-analysis");
    let error = s
        .handle(Request::GetSlice {
            doc,
            slice: Slice::Analysis {
                source: SourceId(uuid::Uuid::from_u128(0xbeef)),
            },
        })
        .unwrap_err();
    assert_eq!(error.code, "command-failed");
}

#[test]
fn the_analysis_slice_is_fetched_again_after_a_change_of_the_sources_only() {
    let slice = Slice::Analysis {
        source: SourceId(uuid::Uuid::from_u128(1)),
    };
    let (mut s, doc) = open(&cards());
    s.handle(dispatch(doc, rename("Andere"))).unwrap();
    let events = s.take_events();
    let affected = events.iter().any(|event| match event {
        Event::JobChanged { changes, .. } => changes.affects(&slice),
        _ => false,
    });
    assert!(!affected, "a rename does not change an analysis");
}

#[test]
fn pages_are_located_on_every_sheet_that_places_them() {
    let t = cards();
    let (mut s, doc) = open(&t);
    let known = page_id(3);
    let second = page_id(25);
    let unknown = PageId(uuid::Uuid::from_u128(0xdead));
    let Response::PageLocations { revision, pages } = s
        .handle(Request::LocatePages {
            doc,
            pages: vec![known, unknown, second],
        })
        .unwrap()
    else {
        panic!("no locations");
    };
    assert_eq!(revision, self::revision(&s, doc));
    assert_eq!(
        pages.iter().map(|p| p.page).collect::<Vec<_>>(),
        vec![known, unknown, second],
        "the order asked for is kept"
    );
    assert!(pages[1].places.is_empty(), "no layout places this page");

    // Every place names a placement of the page in the sheet the engine gives.
    for entry in [&pages[0], &pages[2]] {
        assert!(!entry.places.is_empty(), "{:?} is placed", entry.page);
        for place in &entry.places {
            let (_, SliceData::Sheet { sheet, .. }) = slice(
                &mut s,
                doc,
                Slice::Sheet {
                    layout: place.layout,
                    index: place.sheet,
                },
            ) else {
                panic!("no sheet");
            };
            let surface = match place.slot.side {
                Side::Front => &sheet.front,
                Side::Back => sheet.back.as_ref().expect("a back"),
            };
            let at = surface
                .placements
                .iter()
                .find(|p| p.slot == place.slot)
                .expect("the slot exists");
            assert_eq!(at.logical_page, Some(entry.page));
        }
    }
    // The first product sits on layout 0, the second on layout 1.
    assert!(pages[0].places.iter().all(|p| p.layout == layout_id(0)));
    assert!(pages[2].places.iter().all(|p| p.layout == layout_id(1)));

    // The table follows the job: after removing the page it is no longer placed.
    s.handle(dispatch(doc, Command::RemovePages { ids: vec![known] }))
        .unwrap();
    let Response::PageLocations { pages, .. } = s
        .handle(Request::LocatePages {
            doc,
            pages: vec![known],
        })
        .unwrap()
    else {
        panic!("no locations");
    };
    assert!(pages[0].places.is_empty());
}

/// `panels-core.md` 8.2: the session hands out the findings with the severities of the
/// settings and leaves out the codes set to "off".
#[test]
fn the_findings_follow_the_severities_of_the_settings() {
    use spork_model::Severity;
    use spork_session::SeverityOverride;

    let (mut s, doc) = open(&cards());
    let issues = |s: &mut Session| match slice(s, doc, Slice::Issues).1 {
        SliceData::Issues { issues, hidden } => (issues, hidden),
        other => panic!("unexpected {other:?}"),
    };
    let (before, hidden) = issues(&mut s);
    assert_eq!(hidden, 0);
    let code = before[0].code.as_str().to_owned();
    assert_ne!(before[0].severity, Severity::Error);
    let set = |s: &mut Session, value| {
        let Response::Settings { settings } = s.handle(Request::GetSettings).unwrap() else {
            panic!("no settings");
        };
        let mut changed = (*settings).clone();
        changed.severity_overrides.insert(code.clone(), value);
        s.handle(Request::SetSettings {
            settings: Box::new(changed),
        })
        .unwrap();
    };
    set(&mut s, SeverityOverride::Error);
    let (after, hidden) = issues(&mut s);
    assert_eq!((after.len(), hidden), (before.len(), 0));
    assert_eq!(after[0].code.as_str(), code);
    assert_eq!(after[0].severity, Severity::Error);
    set(&mut s, SeverityOverride::Off);
    let (after, hidden) = issues(&mut s);
    let of_code = before.iter().filter(|i| i.code.as_str() == code).count();
    assert_eq!(hidden, of_code);
    assert_eq!(after.len(), before.len() - of_code);
    assert!(after.iter().all(|i| i.code.as_str() != code));
}
