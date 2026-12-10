// SPDX-License-Identifier: GPL-3.0-or-later

//! Acceptance tests 7–8 of spec `canvas` 11: gestures and their requests, against the plain
//! state machine and against a real session.

mod support;

use std::sync::Arc;

use serde_json::Value;
use spork_canvas::Scene;
use spork_canvas::gesture::{Button, Effect, Gesture, Hint, Key, Modifiers};
use spork_canvas::scene::MarkView;
use spork_canvas::viewport::ScreenPoint;
use spork_geom::{Anchor9, Length, Point, Rect, Side};
use spork_library::Library;
use spork_model::analysis::{ANALYSIS_VERSION, PreflightReport, SourceAnalysis};
use spork_model::common::{EntityPath, MarkId};
use spork_model::imposed::MarkOrigin;
use spork_model::layout::{Guide, GuideOrientation, SlotOverride};
use spork_model::marks::{AnchorAt, MarkAnchor};
use spork_model::{RenderContext, to_file_string};
use spork_session::{
    Command, DocId, Identity, Label, Request, Response, SelectMode, SelectionItem, Session,
    ViewChange,
};
use support::common::{MM, TestJob};
use support::{Fixture, grid_2x2};

const NONE: Modifiers = Modifiers {
    shift: false,
    ctrl: false,
    alt: false,
};

const CTRL: Modifiers = Modifiers {
    shift: false,
    ctrl: true,
    alt: false,
};

fn requests(effects: &[Effect]) -> Vec<Request> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Request(r) => Some(r.clone()),
            _ => None,
        })
        .collect()
}

fn commands(effects: &[Effect]) -> Vec<Command> {
    requests(effects)
        .into_iter()
        .filter_map(|r| match r {
            Request::Dispatch { command, .. } => Some(command),
            _ => None,
        })
        .collect()
}

fn offset(p: ScreenPoint, dx: f64, dy: f64) -> ScreenPoint {
    ScreenPoint::new(p.x + dx, p.y + dy)
}

/// Presses at `from`, drags in `steps` equal steps by `(dx, dy)` pixels, flushing after each,
/// and releases. Returns all effects.
fn drag(
    f: &Fixture,
    g: &mut Gesture,
    from: ScreenPoint,
    (dx, dy): (f64, f64),
    steps: u32,
    mods: Modifiers,
) -> Vec<Effect> {
    let ctx = f.ctx();
    let mut out = g.press(&ctx, from, Button::Primary, mods);
    for i in 1..=steps {
        let k = f64::from(i) / f64::from(steps);
        out.extend(g.drag(&ctx, offset(from, dx * k, dy * k), mods));
        out.extend(g.flush(&ctx));
    }
    out.extend(g.release(&ctx, offset(from, dx, dy), mods));
    out
}

fn slot_centre(f: &Fixture, i: usize) -> ScreenPoint {
    f.screen(f.scene().slots[i].trim.center())
}

fn overrides_of(command: &Command) -> Vec<SlotOverride> {
    let Command::SetProperty { path, value } = command else {
        panic!("{command:?}");
    };
    assert_eq!(path.pointer, "/overrides");
    serde_json::from_value(value.clone()).expect("overrides")
}

// --- 7. Gestures -----------------------------------------------------------------------------

#[test]
fn a_click_selects_and_opens_no_transaction() {
    let f = Fixture::new(grid_2x2());
    let mut g = Gesture::new();
    let at = slot_centre(&f, 0);
    let ctx = f.ctx();
    let mut out = g.press(&ctx, at, Button::Primary, NONE);
    out.extend(g.drag(&ctx, offset(at, 2.0, 1.0), NONE));
    out.extend(g.release(&ctx, offset(at, 2.0, 1.0), NONE));
    let r = requests(&out);
    assert!(
        !r.iter()
            .any(|r| matches!(r, Request::BeginTx { .. } | Request::Dispatch { .. }))
    );
    let key = f.scene().slots[0].key;
    assert!(r.contains(&Request::UpdateView {
        doc: DocId(1),
        change: ViewChange::Select {
            items: vec![SelectionItem::Slot {
                layout: f.job.job.layouts[0].id,
                sheet: 0,
                slot: key,
            }],
            mode: SelectMode::Replace,
        },
    }));
    // A click on the empty paper clears the selection.
    let paper = f.scene().paper;
    let empty = f.screen(Point::new(paper.x0 + 2.0, paper.y0 + 2.0));
    let mut out = g.press(&ctx, empty, Button::Primary, NONE);
    out.extend(g.release(&ctx, empty, NONE));
    assert!(requests(&out).contains(&Request::UpdateView {
        doc: DocId(1),
        change: ViewChange::Select {
            items: Vec::new(),
            mode: SelectMode::Replace,
        },
    }));
}

#[test]
fn a_drag_runs_in_one_transaction_with_absolute_values() {
    let f = Fixture::new(grid_2x2());
    let mut g = Gesture::new();
    let out = drag(&f, &mut g, slot_centre(&f, 0), (80.0, 0.0), 4, CTRL);
    let r = requests(&out);
    let begin = r
        .iter()
        .position(|r| matches!(r, Request::BeginTx { .. }))
        .expect("begin");
    assert_eq!(
        r[begin],
        Request::BeginTx {
            doc: DocId(1),
            label: Some(Label::new("history-move-slots")),
            if_revision: Some(7),
        }
    );
    assert!(matches!(r.last(), Some(Request::CommitTx { .. })));
    assert!(!g.is_active());
    let dispatched = commands(&out);
    assert!(
        dispatched.len() >= 2 && dispatched.len() <= 5,
        "{dispatched:?}"
    );
    let last = overrides_of(dispatched.last().expect("dispatch"));
    assert_eq!(last.len(), 1);
    let dx = last[0].offset.x.to_pt();
    let expected = 80.0 / f.viewport.zoom;
    assert!(
        (dx - expected).abs() <= 1.0 / f.viewport.zoom,
        "{dx} {expected}"
    );
    assert!(last[0].offset.y.to_pt().abs() < 1e-9);
    // The value is in the display unit.
    assert_eq!(last[0].offset.x.unit(), spork_geom::Unit::Mm);
}

#[test]
fn the_result_does_not_depend_on_the_number_of_steps() {
    let f = Fixture::new(grid_2x2());
    let at = slot_centre(&f, 3);
    let one = commands(&drag(&f, &mut Gesture::new(), at, (-37.0, 53.0), 1, NONE));
    let many = commands(&drag(&f, &mut Gesture::new(), at, (-37.0, 53.0), 17, NONE));
    assert_eq!(one.last(), many.last());
    // A repeated position sends nothing new.
    let ctx = f.ctx();
    let mut g = Gesture::new();
    g.press(&ctx, at, Button::Primary, NONE);
    g.drag(&ctx, offset(at, 30.0, 0.0), NONE);
    assert_eq!(commands(&g.flush(&ctx)).len(), 1);
    g.drag(&ctx, offset(at, 30.0, 0.0), NONE);
    assert!(g.flush(&ctx).is_empty());
}

#[test]
fn escape_cancels_the_transaction() {
    let f = Fixture::new(grid_2x2());
    let mut g = Gesture::new();
    let ctx = f.ctx();
    let at = slot_centre(&f, 0);
    g.press(&ctx, at, Button::Primary, NONE);
    let out = g.drag(&ctx, offset(at, 20.0, 0.0), NONE);
    assert!(matches!(requests(&out)[0], Request::BeginTx { .. }));
    assert!(g.in_transaction());
    let out = g.key(&ctx, Key::Escape, NONE);
    assert_eq!(requests(&out), vec![Request::CancelTx { doc: DocId(1) }]);
    assert!(!g.is_active());
    // A refused begin ends the gesture with a hint.
    g.press(&ctx, at, Button::Primary, NONE);
    let out = g.drag(&ctx, offset(at, 20.0, 0.0), NONE);
    let begin = requests(&out).remove(0);
    let out = g.refused(
        &ctx,
        &begin,
        &spork_session::RpcError {
            code: "stale".into(),
            message: String::new(),
            holder: None,
        },
    );
    assert!(out.contains(&Effect::Hint(Hint::Stale)));
    assert!(!g.is_active());
}

#[test]
fn a_gutter_never_gets_negative() {
    let f = Fixture::new(grid_2x2());
    let scene = f.scene();
    let gutter = scene
        .gutters
        .iter()
        .find(|g| g.orientation == GuideOrientation::Vertical)
        .expect("vertical");
    let at = f.screen(Point::new(
        gutter.rect.center().x + 1.0,
        scene.slots[0].trim.center().y,
    ));
    let out = drag(&f, &mut Gesture::new(), at, (-600.0, 0.0), 3, NONE);
    assert!(requests(&out).contains(&Request::BeginTx {
        doc: DocId(1),
        label: Some(Label::new("history-drag-gutter")),
        if_revision: Some(7),
    }));
    let Some(Command::SetProperty { path, value }) = commands(&out).pop() else {
        panic!("no command");
    };
    assert_eq!(path.pointer, "/generator/spacing/h");
    let v: Length = serde_json::from_value(value).expect("length");
    assert!(v.to_pt().abs() < 1e-9);
    // Pulling the right edge to the right widens it.
    let out = drag(&f, &mut Gesture::new(), at, (40.0, 0.0), 1, CTRL);
    let Some(Command::SetProperty { value, .. }) = commands(&out).pop() else {
        panic!("no command");
    };
    let v: Length = serde_json::from_value(value).expect("length");
    assert!(v.to_pt() > 6.0 * MM);
}

fn with_mark(f: &mut Fixture, anchor: Anchor9) -> (MarkId, ScreenPoint) {
    let id = MarkId(uuid::Uuid::from_u128(77));
    let paper = f.scene().paper;
    let bounds = Rect::new(
        paper.x0 + 5.0,
        paper.y0 + 5.0,
        paper.x0 + 25.0,
        paper.y0 + 15.0,
    );
    f.scenes[0].marks.push(MarkView {
        index: 0,
        origin: MarkOrigin::Instance {
            layout: f.job.job.layouts[0].id,
            id,
        },
        bounds,
    });
    f.marks.insert(
        id,
        MarkAnchor::Sheet(AnchorAt {
            anchor,
            offset: Point::new(Length::mm(5.0), Length::mm(5.0)),
        }),
    );
    (id, f.screen(bounds.center()))
}

#[test]
fn a_mark_moves_its_inward_offset() {
    let mut f = Fixture::new(grid_2x2());
    let (id, at) = with_mark(&mut f, Anchor9::TopRight);
    let px = 10.0 * MM * f.viewport.zoom;
    let out = drag(&f, &mut Gesture::new(), at, (px, -px), 2, CTRL);
    let Some(Command::SetProperty { path, value }) = commands(&out).pop() else {
        panic!("no command");
    };
    assert_eq!(
        path.target,
        EntityPath::Mark {
            layout: f.job.job.layouts[0].id,
            id,
        }
    );
    assert_eq!(path.pointer, "/overrides");
    let anchor: MarkAnchor =
        serde_json::from_value(value["anchor"].clone()).expect("anchor override");
    let MarkAnchor::Sheet(at) = anchor else {
        panic!("{anchor:?}");
    };
    assert_eq!(at.anchor, Anchor9::TopRight);
    // Right column and top row: moving right and up goes outward, the offset shrinks.
    assert!((at.offset.x.to_pt() / MM + 5.0).abs() < 0.3, "{at:?}");
    assert!((at.offset.y.to_pt() / MM + 5.0).abs() < 0.3, "{at:?}");

    // At the bottom left the same move grows both.
    let mut f = Fixture::new(grid_2x2());
    let (_, at) = with_mark(&mut f, Anchor9::BottomLeft);
    let out = drag(&f, &mut Gesture::new(), at, (px, -px), 2, CTRL);
    let Some(Command::SetProperty { value, .. }) = commands(&out).pop() else {
        panic!("no command");
    };
    let anchor: MarkAnchor = serde_json::from_value(value["anchor"].clone()).expect("anchor");
    let MarkAnchor::Sheet(at) = anchor else {
        panic!("{anchor:?}");
    };
    assert!((at.offset.x.to_pt() / MM - 15.0).abs() < 0.3, "{at:?}");
}

#[test]
fn a_mark_with_another_anchor_is_left_to_the_inspector() {
    let mut f = Fixture::new(grid_2x2());
    let (id, at) = with_mark(&mut f, Anchor9::Center);
    f.marks.insert(
        id,
        MarkAnchor::CutLine {
            offset: Point::new(Length::ZERO, Length::ZERO),
        },
    );
    let out = drag(&f, &mut Gesture::new(), at, (50.0, 0.0), 2, NONE);
    assert!(commands(&out).is_empty());
    assert!(out.contains(&Effect::Hint(Hint::MarkInspector)));
}

fn guides_of(command: &Command) -> Vec<Guide> {
    let Command::SetProperty { path, value } = command else {
        panic!("{command:?}");
    };
    assert_eq!(path.pointer, "/guides");
    serde_json::from_value(value.clone()).expect("guides")
}

#[test]
fn guides_are_added_moved_and_deleted() {
    let mut f = Fixture::new(grid_2x2());
    let ctx = f.ctx();
    let mut g = Gesture::new();
    // From the top ruler (above the canvas) into the sheet.
    let paper = f.scene().paper;
    let y = paper.y0 + 100.0;
    let target = f.screen(Point::new(paper.center().x, y));
    let from = ScreenPoint::new(target.x, -10.0);
    let mut out = g.press_ruler(&ctx, from, GuideOrientation::Horizontal);
    out.extend(g.drag(&ctx, target, CTRL));
    out.extend(g.flush(&ctx));
    out.extend(g.release(&ctx, target, CTRL));
    let r = requests(&out);
    assert!(r.contains(&Request::BeginTx {
        doc: DocId(1),
        label: Some(Label::new("history-guide")),
        if_revision: Some(7),
    }));
    let added = guides_of(commands(&out).last().expect("guides"));
    assert_eq!(added.len(), 1);
    assert_eq!(added[0].orientation, GuideOrientation::Horizontal);
    assert!((added[0].position.to_pt() - 100.0).abs() < 1.0 / f.viewport.zoom);

    // The guide exists now: drag it to another place.
    f.job.job.layouts[0].guides = added.clone();
    let sheet = support::first_sheet(&f.job);
    f.scenes = vec![Scene::build(&sheet, Side::Front, &added).expect("scene")];
    let on = f.screen(Point::new(
        paper.x0 + 3.0,
        paper.y0 + added[0].position.to_pt(),
    ));
    let out = drag(&f, &mut Gesture::new(), on, (0.0, -40.0), 2, CTRL);
    let moved = guides_of(commands(&out).last().expect("moved"));
    assert_eq!(moved.len(), 1);
    assert!(moved[0].position.to_pt() > added[0].position.to_pt());

    // Dropped outside the canvas it goes away.
    let out = drag(&f, &mut Gesture::new(), on, (0.0, -on.y - 30.0), 2, CTRL);
    let gone = guides_of(commands(&out).last().expect("deleted"));
    assert!(gone.is_empty());
}

#[test]
fn rubber_band_selects_with_the_modifiers() {
    let f = Fixture::new(grid_2x2());
    let paper = f.scene().paper;
    let from = f.screen(Point::new(paper.x0 + 1.0, paper.y1 - 1.0));
    let to = f.screen(f.scene().slots[0].trim.center());
    let shift = Modifiers {
        shift: true,
        ..NONE
    };
    let out = drag(
        &f,
        &mut Gesture::new(),
        from,
        (to.x - from.x, to.y - from.y),
        3,
        shift,
    );
    assert!(out.iter().any(|e| matches!(e, Effect::Preview(_))));
    let r = requests(&out);
    let Some(Request::UpdateView {
        change: ViewChange::Select { items, mode },
        ..
    }) = r.last()
    else {
        panic!("{r:?}");
    };
    assert_eq!(*mode, SelectMode::Add);
    assert!(!items.is_empty());
}

#[test]
fn arrow_keys_move_the_selection_by_a_step() {
    let mut f = Fixture::new(grid_2x2());
    let key = f.scene().slots[1].key;
    f.selection = vec![SelectionItem::Slot {
        layout: f.job.job.layouts[0].id,
        sheet: 0,
        slot: key,
    }];
    let ctx = f.ctx();
    let out = Gesture::new().key(
        &ctx,
        Key::Right,
        Modifiers {
            shift: true,
            ..NONE
        },
    );
    let r = requests(&out);
    let [
        Request::Dispatch {
            command,
            if_revision,
            ..
        },
    ] = r.as_slice()
    else {
        panic!("{r:?}");
    };
    assert_eq!(*if_revision, Some(7));
    let o = overrides_of(command);
    assert!((o[0].offset.x.to_pt() - 1.0 * MM).abs() < 1e-9);
}

#[test]
fn hand_and_zoom_change_the_viewport_only() {
    let mut f = Fixture::new(grid_2x2());
    f.tool = spork_session::Tool::Zoom;
    let at = slot_centre(&f, 0);
    let out = drag(&f, &mut Gesture::new(), at, (0.0, 0.0), 1, NONE);
    let [Effect::Viewport(v)] = out.as_slice() else {
        panic!("{out:?}");
    };
    assert!(v.zoom > f.viewport.zoom);
    f.tool = spork_session::Tool::Hand;
    let out = drag(&f, &mut Gesture::new(), at, (30.0, 10.0), 2, NONE);
    assert!(requests(&out).is_empty());
    assert!(out.iter().any(|e| matches!(e, Effect::Viewport(_))));
}

#[test]
fn assign_tool_swaps_slots() {
    let mut f = Fixture::new(grid_2x2());
    f.tool = spork_session::Tool::Assign;
    let a = slot_centre(&f, 0);
    let b = slot_centre(&f, 3);
    let out = drag(&f, &mut Gesture::new(), a, (b.x - a.x, b.y - a.y), 3, NONE);
    assert!(out.contains(&Effect::Swap {
        layout: f.job.job.layouts[0].id,
        sheet: 0,
        a: f.scene().slots[0].key,
        b: f.scene().slots[3].key,
    }));
    assert!(requests(&out).is_empty());
}

#[test]
fn every_hint_has_a_text() {
    let i18n = spork_i18n::I18n::new();
    for hint in Hint::ALL {
        for lang in [spork_i18n::Lang::De, spork_i18n::Lang::En] {
            assert!(i18n.has(lang, hint.key()), "{lang}: {}", hint.key());
        }
    }
}

// --- 8. With the session ---------------------------------------------------------------------

fn open(t: &TestJob) -> (Session, DocId) {
    let mut s = Session::new(Arc::new(Library::builtin()), Identity::default())
        .with_context(RenderContext::default);
    for (id, meta) in &t.sources {
        let sha = t.job.source(*id).expect("source").sha256.clone();
        s.add_analysis(SourceAnalysis {
            version: ANALYSIS_VERSION,
            sha256: sha,
            size: 1,
            meta: meta.clone(),
            report: PreflightReport::default(),
        });
    }
    let Ok(Response::Opened { doc, .. }) = s.handle(Request::New {
        name: String::new(),
    }) else {
        panic!("not opened");
    };
    let mut job = t.job.clone();
    job.id = s.document(doc).expect("doc").job().id;
    s.handle(Request::Dispatch {
        doc,
        command: Command::ReplaceJob { job: Box::new(job) },
        if_revision: None,
    })
    .expect("replace");
    s.settle();
    s.take_events();
    (s, doc)
}

fn run(s: &mut Session, doc: DocId, effects: &[Effect]) {
    for r in requests(effects) {
        let r = match r {
            Request::BeginTx {
                label, if_revision, ..
            } => Request::BeginTx {
                doc,
                label,
                if_revision,
            },
            Request::Dispatch {
                command,
                if_revision,
                ..
            } => Request::Dispatch {
                doc,
                command,
                if_revision,
            },
            Request::CommitTx { .. } => Request::CommitTx { doc },
            Request::CancelTx { .. } => Request::CancelTx { doc },
            Request::UpdateView { change, .. } => Request::UpdateView { doc, change },
            other => other,
        };
        s.handle(r).unwrap_or_else(|e| panic!("{e:?}"));
    }
}

#[test]
fn a_gesture_is_one_undo_step() {
    let t = grid_2x2();
    let (mut s, doc) = open(&t);
    let before = to_file_string(&**s.document(doc).expect("doc").job());
    let steps = s.document(doc).expect("doc").history().len();
    let mut f = Fixture::new(t);
    f.revision = s.document(doc).expect("doc").revision();
    let at = slot_centre(&f, 2);
    let out = drag(&f, &mut Gesture::new(), at, (60.0, -25.0), 6, NONE);
    run(&mut s, doc, &out);
    s.settle();
    let d = s.document(doc).expect("doc");
    assert_eq!(d.history().len(), steps + 1);
    let after = &d.job().layouts[0].overrides;
    assert_eq!(after.len(), 1);
    assert!(after[0].offset.x.to_pt() > 0.0);
    // Undo restores the job byte for byte.
    s.handle(Request::Undo { doc }).expect("undo");
    let undone = to_file_string(&**s.document(doc).expect("doc").job());
    assert_eq!(undone, before);
    let _ = Value::Null;
}

#[test]
fn a_stale_gesture_changes_nothing() {
    let t = grid_2x2();
    let (mut s, doc) = open(&t);
    let before = to_file_string(&**s.document(doc).expect("doc").job());
    let mut f = Fixture::new(t);
    // The scene is older than the document.
    f.revision = s.document(doc).expect("doc").revision() - 1;
    let at = slot_centre(&f, 0);
    let ctx = f.ctx();
    let mut g = Gesture::new();
    g.press(&ctx, at, Button::Primary, NONE);
    let out = g.drag(&ctx, offset(at, 30.0, 0.0), NONE);
    let begin = requests(&out).remove(0);
    let Request::BeginTx {
        label, if_revision, ..
    } = begin.clone()
    else {
        panic!("{begin:?}");
    };
    let err = s
        .handle(Request::BeginTx {
            doc,
            label,
            if_revision,
        })
        .expect_err("stale");
    let out = g.refused(&ctx, &begin, &err);
    assert!(out.contains(&Effect::Hint(Hint::Stale)));
    assert!(requests(&out).is_empty());
    assert_eq!(
        to_file_string(&**s.document(doc).expect("doc").job()),
        before
    );
}

#[test]
fn grips_resize_against_the_opposite_side() {
    use spork_canvas::gesture::resize;
    use spork_canvas::hit::Handle;
    let r = Rect::new(0.0, 0.0, 100.0, 50.0);
    assert_eq!(
        resize(r, Handle::Right, 20.0, 99.0, false),
        Rect::new(0.0, 0.0, 120.0, 50.0)
    );
    // Shift keeps the proportions at a corner; the opposite corner stays.
    let k = resize(r, Handle::TopRight, 100.0, 0.0, true);
    assert!((k.width() / k.height() - 2.0).abs() < 1e-9);
    assert_eq!((k.x0, k.y0), (0.0, 0.0));
    // Never below one point.
    let tiny = resize(r, Handle::BottomLeft, 500.0, 500.0, false);
    assert!((tiny.width() - 1.0).abs() < 1e-9 && (tiny.height() - 1.0).abs() < 1e-9);
    assert_eq!((tiny.x1, tiny.y1), (100.0, 50.0));
}
