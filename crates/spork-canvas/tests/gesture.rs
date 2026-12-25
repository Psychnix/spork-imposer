// SPDX-License-Identifier: GPL-3.0-or-later

//! Acceptance tests 7–8 of spec `canvas` 11: gestures and their requests, against the plain
//! state machine and against a real session.

mod support;

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;
use spork_canvas::Scene;
use spork_canvas::gesture::{Button, Effect, Gesture, Hint, Key, Modifiers, Preview};
use spork_canvas::hit::{GridEdge, HitOptions, ItemId, hit};
use spork_canvas::push::{Role, push_neighbours};
use spork_canvas::scene::MarkView;
use spork_canvas::viewport::ScreenPoint;
use spork_geom::{Anchor9, Length, Point, Quadrant, Rect, Rotation, Side};
use spork_library::Library;
use spork_model::analysis::{ANALYSIS_VERSION, PreflightReport, SourceAnalysis};
use spork_model::common::{Count, EntityPath, MarkId, SlotId};
use spork_model::imposed::MarkOrigin;
use spork_model::layout::{
    Generator, Guide, GuideOrientation, SlotDef, SlotKey, SlotOverride, SlotRotation, Spacing,
    WorkStyle,
};
use spork_model::marks::{AnchorAt, MarkAnchor};
use spork_model::{RenderContext, to_file_string};
use spork_session::{
    Command, DocId, Identity, Label, Request, Response, SelectMode, SelectionItem, Session,
    ViewChange,
};
use support::common::{MM, TestJob};
use support::{Fixture, grid_2x2, manual_row};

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
fn a_locked_slot_takes_no_press_and_no_drag() {
    let mut f = Fixture::new(grid_2x2());
    let key = f.scene().slots[0].key;
    f.locked.insert((Side::Front, ItemId::Slot(key)));
    let mut g = Gesture::new();
    let out = drag(&f, &mut g, slot_centre(&f, 0), (80.0, 0.0), 4, CTRL);
    let r = requests(&out);
    assert!(
        !r.iter()
            .any(|r| matches!(r, Request::BeginTx { .. } | Request::Dispatch { .. })),
        "{r:?}"
    );
    // The press does not select the slot either: it found the paper under it.
    assert!(
        !r.iter().any(|r| matches!(
            r,
            Request::UpdateView {
                change: ViewChange::Select { items, .. },
                ..
            } if items.iter().any(|i| matches!(i, SelectionItem::Slot { slot, .. } if *slot == key))
        )),
        "{r:?}"
    );
    // The same press on the slot next to it still moves that one.
    let other = f.scene().slots[1].key;
    let out = drag(&f, &mut g, slot_centre(&f, 1), (80.0, 0.0), 4, CTRL);
    let moved = commands(&out);
    assert!(!moved.is_empty());
    assert_ne!(other, key);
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
            missing: None,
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
        parts: Vec::new(),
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

// --- 5.3 Extensions of the core (spec `ui/canvas`) ---------------------------------------------

const ALT: Modifiers = Modifiers {
    shift: false,
    ctrl: false,
    alt: true,
};

/// Alt and Control: drag copies and without snapping.
const ALT_CTRL: Modifiers = Modifiers {
    shift: false,
    ctrl: true,
    alt: true,
};

fn key(index: u32) -> SlotKey {
    SlotKey {
        side: Side::Front,
        index,
    }
}

fn mm(v: f64) -> f64 {
    v * MM
}

/// Free montage with the first `selected` slots selected and ids for four copies.
fn manual(selected: &[u32]) -> Fixture {
    let mut f = Fixture::new(manual_row());
    let layout = f.job.job.layouts[0].id;
    f.selection = selected
        .iter()
        .map(|&i| SelectionItem::Slot {
            layout,
            sheet: 0,
            slot: key(i),
        })
        .collect();
    f.new_ids = (0..4)
        .map(|i| SlotId(uuid::Uuid::from_u128(0x7000 + i)))
        .collect();
    f
}

fn centre_of(f: &Fixture, index: u32) -> ScreenPoint {
    f.screen(f.scene().slot(key(index)).expect("slot").trim.center())
}

/// The screen point `(dx, dy)` points (sheet space, y up) away from `at`.
fn shifted(f: &Fixture, at: ScreenPoint, dx: f64, dy: f64) -> ScreenPoint {
    let p = f.viewport.to_world(at);
    f.viewport.to_screen(Point::new(p.x + dx, p.y + dy))
}

fn slots_of(command: &Command) -> Vec<SlotDef> {
    let Command::SetProperty { path, value } = command else {
        panic!("{command:?}");
    };
    assert_eq!(path.pointer, "/generator/slots");
    serde_json::from_value(value.clone()).expect("slots")
}

fn begin_label(effects: &[Effect]) -> Option<String> {
    requests(effects).into_iter().find_map(|r| match r {
        Request::BeginTx { label, .. } => label.map(|l| l.key),
        _ => None,
    })
}

fn left(def: &SlotDef) -> f64 {
    def.trim_rect.x0.to_pt()
}

#[test]
fn a_locked_slot_of_the_selection_stays_where_it_is_when_the_others_are_dragged() {
    // The lock keeps the slot out of the hit test, but the selection (made in the Structure panel
    // or with the keyboard) may still name it: dragging another selected slot moves only the
    // slots that are not locked.
    let mut f = manual(&[0, 2]);
    f.locked.insert((Side::Front, ItemId::Slot(key(2))));
    let Generator::Manual { slots: before } = f.job.job.layouts[0].generator.clone() else {
        panic!("manual");
    };
    let at = centre_of(&f, 0);
    let to = shifted(&f, at, mm(30.0), 0.0);
    let mut g = Gesture::new();
    let out = drag(&f, &mut g, at, (to.x - at.x, to.y - at.y), 5, CTRL);
    let sent = commands(&out);
    let list = slots_of(sent.last().expect("a command"));
    assert_eq!(list.len(), 4);
    assert!((left(&list[0]) - left(&before[0]) - mm(30.0)).abs() < 0.5);
    assert_eq!(list[2], before[2], "the locked slot did not move");
    assert_eq!(list[1], before[1]);
}

#[test]
fn alt_drags_a_copy_of_the_selected_slots_and_selects_the_copies() {
    let f = manual(&[0, 2]);
    let before = f.job.job.layouts[0].generator.clone();
    let Generator::Manual { slots: before } = before else {
        panic!("manual");
    };
    let at = centre_of(&f, 0);
    let to = shifted(&f, at, mm(30.0), mm(20.0));
    let mut g = Gesture::new();
    let out = drag(&f, &mut g, at, (to.x - at.x, to.y - at.y), 5, ALT_CTRL);
    assert_eq!(
        begin_label(&out).as_deref(),
        Some("history-duplicate-items")
    );
    let sent = commands(&out);
    let list = slots_of(sent.last().expect("a command"));
    // The originals stay, the copies follow with the ids the app gave, moved by the drag.
    assert_eq!(list.len(), 6);
    assert_eq!(list[..4], before[..]);
    assert_eq!(list[4].id, f.new_ids[0]);
    assert_eq!(list[5].id, f.new_ids[1]);
    assert_eq!(list[4].content, before[0].content);
    assert!((left(&list[4]) - left(&before[0]) - mm(30.0)).abs() < 0.5);
    assert!((left(&list[5]) - left(&before[2]) - mm(30.0)).abs() < 0.5);
    assert!((list[4].trim_rect.y0.to_pt() - before[0].trim_rect.y0.to_pt() - mm(20.0)).abs() < 0.5);
    // One transaction; afterwards the copies are selected.
    let r = requests(&out);
    assert_eq!(
        r.iter()
            .filter(|r| matches!(r, Request::CommitTx { .. }))
            .count(),
        1
    );
    let layout = f.job.job.layouts[0].id;
    let last = r.last().expect("a request");
    assert_eq!(
        last,
        &Request::UpdateView {
            doc: DocId(1),
            change: ViewChange::Select {
                items: vec![
                    SelectionItem::Slot {
                        layout,
                        sheet: 0,
                        slot: key(4),
                    },
                    SelectionItem::Slot {
                        layout,
                        sheet: 0,
                        slot: key(5),
                    },
                ],
                mode: SelectMode::Replace,
            },
        }
    );
}

#[test]
fn without_ids_for_every_copy_alt_moves_like_a_plain_drag() {
    let mut f = manual(&[0, 2]);
    f.new_ids.truncate(1);
    let at = centre_of(&f, 0);
    let out = drag(&f, &mut Gesture::new(), at, (40.0, 0.0), 4, ALT_CTRL);
    assert_eq!(begin_label(&out).as_deref(), Some("history-move-slots"));
    let list = slots_of(commands(&out).last().expect("a command"));
    assert_eq!(list.len(), 4);
    // No selection follows.
    assert!(
        !requests(&out)
            .iter()
            .any(|r| matches!(r, Request::UpdateView { .. }))
    );
}

#[test]
fn alt_does_not_copy_generated_slots() {
    let mut f = Fixture::new(grid_2x2());
    f.new_ids = vec![SlotId(uuid::Uuid::from_u128(0x7000))];
    let at = slot_centre(&f, 0);
    let out = drag(&f, &mut Gesture::new(), at, (40.0, 0.0), 4, ALT);
    assert_eq!(begin_label(&out).as_deref(), Some("history-move-slots"));
    assert_eq!(
        overrides_of(commands(&out).last().expect("a command")).len(),
        1
    );
}

#[test]
fn the_copies_come_from_a_real_session_in_one_undo_step() {
    let t = manual_row();
    let (mut s, doc) = open(&t);
    let before = to_file_string(&**s.document(doc).expect("doc").job());
    let steps = s.document(doc).expect("doc").history().len();
    let mut f = manual(&[1]);
    f.revision = s.document(doc).expect("doc").revision();
    let at = centre_of(&f, 1);
    let to = shifted(&f, at, mm(0.0), mm(60.0));
    let out = drag(
        &f,
        &mut Gesture::new(),
        at,
        (to.x - at.x, to.y - at.y),
        6,
        ALT_CTRL,
    );
    run(&mut s, doc, &out);
    s.settle();
    let d = s.document(doc).expect("doc");
    assert_eq!(d.history().len(), steps + 1);
    let Generator::Manual { slots } = &d.job().layouts[0].generator else {
        panic!("manual");
    };
    assert_eq!(slots.len(), 5);
    let layout = d.job().layouts[0].id;
    // The copy is selected.
    let Ok(Response::View { view }) = s.handle(Request::GetView { doc }) else {
        panic!("view");
    };
    assert!(view.selection.contains(&SelectionItem::Slot {
        layout,
        sheet: 0,
        slot: key(4),
    }));
    s.handle(Request::Undo { doc }).expect("undo");
    assert_eq!(
        to_file_string(&**s.document(doc).expect("doc").job()),
        before
    );
}

// --- Push neighbours

fn row() -> Vec<Rect> {
    vec![
        Rect::new(0.0, 0.0, 90.0, 50.0),
        Rect::new(100.0, 0.0, 190.0, 50.0),
        Rect::new(200.0, 0.0, 290.0, 50.0),
        Rect::new(100.0, 90.0, 190.0, 140.0),
    ]
}

#[test]
fn a_pushed_slot_pushes_the_next_one_and_keeps_the_gutter() {
    use Role::{Free, Moving};
    let shifts = push_neighbours(&row(), &[Moving, Free, Free, Free], 50.0, 0.0, (6.0, 8.0));
    // The mover ends at x = 140; the second slot starts 6 pt after it and ends at 236; the third
    // starts 6 pt after that. The slot above is further than the row gutter: it stays.
    assert_eq!(shifts[0], (50.0, 0.0));
    assert!((shifts[1].0 - 46.0).abs() < 1e-9 && shifts[1].1 == 0.0);
    assert!((shifts[2].0 - 42.0).abs() < 1e-9);
    assert_eq!(shifts[3], (0.0, 0.0));
}

#[test]
fn slots_behind_the_mover_and_fixed_slots_stay() {
    use Role::{Fixed, Free, Moving};
    // Moving the middle one right pushes the right one only.
    let s = push_neighbours(&row(), &[Free, Moving, Free, Free], 60.0, 0.0, (6.0, 8.0));
    assert_eq!(s[0], (0.0, 0.0));
    // The middle slot ends at 250; the right one starts 6 pt after it.
    assert!((s[2].0 - 56.0).abs() < 1e-9, "{s:?}");
    // A fixed slot is never pushed, and the chain stops at it.
    let s = push_neighbours(&row(), &[Moving, Free, Fixed, Free], 50.0, 0.0, (6.0, 8.0));
    assert!((s[1].0 - 46.0).abs() < 1e-9);
    assert_eq!(s[2], (0.0, 0.0));
    // Staying out of the gutter pushes nothing; entering it pushes by the overlap only.
    let s = push_neighbours(&row(), &[Moving, Free, Free, Free], 3.0, 0.0, (6.0, 8.0));
    assert_eq!(s[1], (0.0, 0.0));
    let s = push_neighbours(&row(), &[Moving, Free, Free, Free], 5.0, 0.0, (6.0, 8.0));
    assert!((s[1].0 - 1.0).abs() < 1e-9, "{s:?}");
    let s = push_neighbours(&row(), &[Moving, Free, Free, Free], 0.0, 0.0, (6.0, 8.0));
    assert!(s.iter().all(|v| *v == (0.0, 0.0)));
}

#[test]
fn a_mover_that_reaches_or_passes_a_slot_still_pushes_it_on() {
    use Role::{Free, Moving};
    // 100 pt puts the mover exactly over the second slot, their centres coincide.
    let s = push_neighbours(&row(), &[Moving, Free, Free, Free], 100.0, 0.0, (6.0, 8.0));
    assert!((s[1].0 - 96.0).abs() < 1e-9, "{s:?}");
    assert!((s[2].0 - 92.0).abs() < 1e-9, "{s:?}");
    // Further than that the whole row goes along, with the gutter kept.
    let s = push_neighbours(&row(), &[Moving, Free, Free, Free], 180.0, 0.0, (6.0, 8.0));
    assert!((s[1].0 - 176.0).abs() < 1e-9, "{s:?}");
    assert!((s[2].0 - 172.0).abs() < 1e-9, "{s:?}");
    // The slot above the row is not in the way at any distance.
    assert_eq!(s[3], (0.0, 0.0));
    // What was behind at the start stays behind, however far the mover goes back.
    let s = push_neighbours(&row(), &[Free, Free, Moving, Free], 400.0, 0.0, (6.0, 8.0));
    assert_eq!((s[0], s[1]), ((0.0, 0.0), (0.0, 0.0)));
}

#[test]
fn the_larger_movement_decides_the_axis_and_the_direction() {
    use Role::{Free, Moving};
    // Moving the lower middle slot up (the larger part of the movement) pushes the one above.
    let s = push_neighbours(&row(), &[Free, Moving, Free, Free], 3.0, 45.0, (6.0, 8.0));
    assert_eq!(s[3].0, 0.0);
    assert!((s[3].1 - 13.0).abs() < 1e-9, "{s:?}");
    // Moving left pushes to the left.
    let s = push_neighbours(&row(), &[Free, Free, Moving, Free], -60.0, 0.0, (6.0, 8.0));
    // The right slot now starts at 140; the middle one ends 6 pt before it (at 134), and the
    // left one ends 6 pt before the middle one starts (at 38).
    assert!((s[1].0 + 56.0).abs() < 1e-9, "{s:?}");
    assert!((s[0].0 + 52.0).abs() < 1e-9, "{s:?}");
}

#[test]
fn the_option_pushes_the_slots_in_the_way_in_the_same_command() {
    let mut f = manual(&[0]);
    f.push = true;
    let layout = f.job.job.layouts[0].clone();
    let Generator::Manual { slots: before } = &layout.generator else {
        panic!("manual");
    };
    let at = centre_of(&f, 0);
    let to = shifted(&f, at, mm(50.0), 0.0);
    let out = drag(
        &f,
        &mut Gesture::new(),
        at,
        (to.x - at.x, to.y - at.y),
        5,
        CTRL,
    );
    assert_eq!(begin_label(&out).as_deref(), Some("history-move-slots"));
    let sent = commands(&out);
    let list = slots_of(sent.last().expect("a command"));
    // 6 mm between the columns stay free; the slot above and the others stay.
    let gap = mm(6.0);
    let moved = |i: usize| left(&list[i]) - left(&before[i]);
    assert!((moved(0) - mm(50.0)).abs() < 0.5, "{}", moved(0));
    let a_right = list[0].trim_rect.x1.to_pt();
    assert!((left(&list[1]) - (a_right + gap)).abs() < 0.5);
    let b_right = list[1].trim_rect.x1.to_pt();
    assert!((left(&list[2]) - (b_right + gap)).abs() < 0.5);
    assert_eq!(list[3], before[3]);
    // One command carries everything.
    assert_eq!(
        sent.iter()
            .filter(|c| matches!(c, Command::SetProperty { .. }))
            .count(),
        sent.len()
    );
    // Without the option only the dragged slot moves.
    f.push = false;
    let out = drag(
        &f,
        &mut Gesture::new(),
        at,
        (to.x - at.x, to.y - at.y),
        5,
        CTRL,
    );
    let list = slots_of(commands(&out).last().expect("a command"));
    assert_eq!(list[1], before[1]);
    assert_eq!(list[2], before[2]);
}

#[test]
fn a_locked_slot_in_the_way_is_not_pushed_and_does_not_push() {
    // The lock keeps the slot where it is also when another one is dragged toward it with the
    // option "push neighbours": the slot behind it is not reached through it either.
    let mut f = manual(&[0]);
    f.push = true;
    f.locked.insert((Side::Front, ItemId::Slot(key(1))));
    let Generator::Manual { slots: before } = f.job.job.layouts[0].generator.clone() else {
        panic!("manual");
    };
    let at = centre_of(&f, 0);
    let to = shifted(&f, at, mm(60.0), 0.0);
    let out = drag(
        &f,
        &mut Gesture::new(),
        at,
        (to.x - at.x, to.y - at.y),
        5,
        CTRL,
    );
    let list = slots_of(commands(&out).last().expect("a command"));
    assert!((left(&list[0]) - left(&before[0]) - mm(60.0)).abs() < 0.5);
    assert_eq!(list[1], before[1], "the locked slot stays");
    // Only the chain through the locked slot would reach the one behind it.
    assert_eq!(list[2], before[2], "nothing reaches the slot behind it");
    // Unlocked, the same drag pushes both.
    f.locked.clear();
    let out = drag(
        &f,
        &mut Gesture::new(),
        at,
        (to.x - at.x, to.y - at.y),
        5,
        CTRL,
    );
    let list = slots_of(commands(&out).last().expect("a command"));
    assert_ne!(list[1], before[1]);
    assert_ne!(list[2], before[2]);
}

#[test]
fn copies_dragged_off_push_the_slots_in_their_way_and_the_originals_stay() {
    let mut f = manual(&[0]);
    f.push = true;
    let Generator::Manual { slots: before } = f.job.job.layouts[0].generator.clone() else {
        panic!("manual");
    };
    let at = centre_of(&f, 0);
    let to = shifted(&f, at, mm(50.0), 0.0);
    let go = |f: &Fixture| {
        let out = drag(
            f,
            &mut Gesture::new(),
            at,
            (to.x - at.x, to.y - at.y),
            5,
            ALT_CTRL,
        );
        assert_eq!(
            begin_label(&out).as_deref(),
            Some("history-duplicate-items")
        );
        slots_of(commands(&out).last().expect("a command"))
    };
    let list = go(&f);
    assert_eq!(list.len(), 5);
    // The original stays; the copy is 50 mm further, and the slots in its way give way with
    // 6 mm between the columns kept: the next one after the copy, the third after that one.
    assert_eq!(list[0], before[0]);
    let copy = &list[4];
    assert!((left(copy) - left(&before[0]) - mm(50.0)).abs() < 0.5);
    let gap = mm(6.0);
    assert!((left(&list[1]) - (copy.trim_rect.x1.to_pt() + gap)).abs() < 0.5);
    let b_right = list[1].trim_rect.x1.to_pt();
    assert!((left(&list[2]) - (b_right + gap)).abs() < 0.5);
    // The slot above the row is not in the way.
    assert_eq!(list[3], before[3]);

    // Without the option the copy lands on them, as before.
    f.push = false;
    let list = go(&f);
    assert_eq!(list[1], before[1]);
    assert_eq!(list[2], before[2]);
}

// --- Grid grips

fn grip_of(f: &Fixture, edge: GridEdge) -> ScreenPoint {
    f.screen(edge.position(f.scene().form.expect("a block frame")))
}

#[test]
fn grid_generators_show_a_grip_on_the_right_and_top_edge_of_the_block() {
    let f = Fixture::new(grid_2x2());
    let form = f.scene().form.expect("form");
    let opts = HitOptions {
        grid_handles: true,
        ..HitOptions::at_zoom(f.viewport.zoom)
    };
    for edge in GridEdge::ALL {
        assert_eq!(
            hit(f.scene(), edge.position(form), &opts),
            Some(ItemId::GridHandle(edge))
        );
        // Without the option the edge is not a grip.
        assert_ne!(
            hit(
                f.scene(),
                edge.position(form),
                &HitOptions::at_zoom(f.viewport.zoom)
            ),
            Some(ItemId::GridHandle(edge))
        );
    }
    // The hint says so; a layout without a grid has no grips.
    let ctx = f.ctx();
    assert_eq!(
        Gesture::hover(&ctx, grip_of(&f, GridEdge::Columns)),
        Hint::Grid
    );
    let m = manual(&[]);
    assert!(
        m.scene().form.is_none()
            || !matches!(m.ctx().layout.generator, Generator::StepRepeat { .. })
    );
}

fn counts(effects: &[Effect]) -> Vec<(GridEdge, u32)> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Preview(Preview::Count { edge, count, .. }) => Some((*edge, *count)),
            _ => None,
        })
        .collect()
}

fn grid_value(command: &Command, pointer: &str) -> u32 {
    let Command::SetProperty { path, value } = command else {
        panic!("{command:?}");
    };
    assert_eq!(path.pointer, pointer);
    u32::try_from(value.as_u64().expect("a number")).expect("u32")
}

#[test]
fn dragging_a_grip_by_one_slot_and_gutter_adds_a_column_or_a_row() {
    for count in [Count::Fixed(2), Count::Auto] {
        let mut t = grid_2x2();
        if let Generator::StepRepeat { cols, rows, .. } = &mut t.last_layout().generator {
            (*cols, *rows) = (count, count);
        }
        let f = Fixture::new(t);
        // One column is a slot of 105 mm and 6 mm between the columns.
        let from = grip_of(&f, GridEdge::Columns);
        let to = shifted(&f, from, mm(111.0), 0.0);
        let out = drag(
            &f,
            &mut Gesture::new(),
            from,
            (to.x - from.x, to.y - from.y),
            4,
            NONE,
        );
        assert_eq!(begin_label(&out).as_deref(), Some("history-grid-size"));
        let sent = commands(&out);
        assert_eq!(
            grid_value(sent.last().expect("a command"), "/generator/cols"),
            3
        );
        assert_eq!(counts(&out).last(), Some(&(GridEdge::Columns, 3)));
        let r = requests(&out);
        assert_eq!(
            r.iter()
                .filter(|r| matches!(r, Request::CommitTx { .. }))
                .count(),
            1
        );
        // A row is a slot of 148 mm and 8 mm between the rows; the top edge grows upwards.
        let from = grip_of(&f, GridEdge::Rows);
        let to = shifted(&f, from, 0.0, mm(156.0));
        let out = drag(
            &f,
            &mut Gesture::new(),
            from,
            (to.x - from.x, to.y - from.y),
            4,
            NONE,
        );
        let sent = commands(&out);
        assert_eq!(
            grid_value(sent.last().expect("a command"), "/generator/rows"),
            3
        );
        assert_eq!(counts(&out).last(), Some(&(GridEdge::Rows, 3)));
    }
}

#[test]
fn a_shifted_slot_does_not_change_the_pitch_or_the_automatic_count_of_a_grip_drag() {
    for count in [Count::Fixed(2), Count::Auto] {
        let mut t = grid_2x2();
        let layout = t.last_layout();
        if let Generator::StepRepeat { cols, rows, .. } = &mut layout.generator {
            (*cols, *rows) = (count, count);
        }
        // A slot of the left column is shifted by one point, a slot of the top row by one
        // point up.
        layout.overrides = vec![
            SlotOverride {
                slot: key(2),
                offset: Point::new(Length::pt(1.0), Length::pt(0.0)),
                rotation: None,
                hidden: false,
            },
            SlotOverride {
                slot: key(1),
                offset: Point::new(Length::pt(0.0), Length::pt(1.0)),
                rotation: None,
                hidden: false,
            },
        ];
        let f = Fixture::new(t);
        assert!(f.scene().slots.iter().any(|s| s.is_override));
        for (edge, along, pointer, shift) in [
            (GridEdge::Columns, (mm(111.0), 0.0), "/generator/cols", 3),
            (GridEdge::Rows, (0.0, mm(156.0)), "/generator/rows", 3),
        ] {
            let from = grip_of(&f, edge);
            let to = shifted(&f, from, along.0, along.1);
            let out = drag(
                &f,
                &mut Gesture::new(),
                from,
                (to.x - from.x, to.y - from.y),
                4,
                NONE,
            );
            let sent = commands(&out);
            assert_eq!(
                grid_value(sent.last().expect("a command"), pointer),
                shift,
                "{count:?} {edge:?}"
            );
        }
    }
}

#[test]
fn a_grip_drag_follows_the_widths_and_heights_of_the_columns_and_rows() {
    // The first two columns are 16 mm apart, the others 111 mm (a slot and a gutter): the
    // distance of the first two says nothing about the ones that are added or removed.
    {
        let count = Count::Fixed(2);
        let mut t = grid_2x2();
        if let Generator::StepRepeat {
            cols,
            rows,
            col_widths,
            row_heights,
            ..
        } = &mut t.last_layout().generator
        {
            (*cols, *rows) = (count, count);
            *col_widths = Some(vec![Length::mm(10.0), Length::mm(105.0)]);
            *row_heights = Some(vec![Length::mm(20.0), Length::mm(148.0)]);
        }
        let f = Fixture::new(t);
        for (edge, along, pointer) in [
            (GridEdge::Columns, (mm(111.0), 0.0), "/generator/cols"),
            (GridEdge::Rows, (0.0, mm(156.0)), "/generator/rows"),
        ] {
            let from = grip_of(&f, edge);
            let to = shifted(&f, from, along.0, along.1);
            let out = drag(
                &f,
                &mut Gesture::new(),
                from,
                (to.x - from.x, to.y - from.y),
                4,
                NONE,
            );
            let sent = commands(&out);
            assert_eq!(
                grid_value(sent.last().expect("a command"), pointer),
                3,
                "{count:?} {edge:?}: one more, not seven"
            );
        }
    }

    // Removing: the third column (row) is the one that goes first.
    let mut t = grid_2x2();
    if let Generator::StepRepeat {
        cols,
        rows,
        col_widths,
        row_heights,
        ..
    } = &mut t.last_layout().generator
    {
        (*cols, *rows) = (Count::Fixed(3), Count::Fixed(3));
        *col_widths = Some(vec![Length::mm(10.0), Length::mm(105.0)]);
        *row_heights = Some(vec![Length::mm(20.0), Length::mm(148.0)]);
    }
    let f = Fixture::new(t);
    for (edge, along, pointer) in [
        (GridEdge::Columns, (-mm(111.0), 0.0), "/generator/cols"),
        (GridEdge::Rows, (0.0, -mm(156.0)), "/generator/rows"),
    ] {
        let from = grip_of(&f, edge);
        let to = shifted(&f, from, along.0, along.1);
        let out = drag(
            &f,
            &mut Gesture::new(),
            from,
            (to.x - from.x, to.y - from.y),
            4,
            NONE,
        );
        let sent = commands(&out);
        assert_eq!(
            grid_value(sent.last().expect("a command"), pointer),
            2,
            "{edge:?}"
        );
    }
}

/// A grid of A6 slots whose rows are turned upright and across in turn: 148 and 105 mm high,
/// so the rows are 156 and 113 mm apart (8 mm between them).
fn rows_turned_in_turn(rows: Count) -> TestJob {
    let mut t = grid_2x2();
    if let Generator::StepRepeat {
        rows: r, rotation, ..
    } = &mut t.last_layout().generator
    {
        *r = rows;
        *rotation = SlotRotation::PerRow {
            rotations: vec![Quadrant::R0, Quadrant::R90],
        };
    }
    t
}

fn rows_after(f: &Fixture, along: f64) -> u32 {
    let from = grip_of(f, GridEdge::Rows);
    let to = shifted(f, from, 0.0, mm(along));
    let out = drag(
        f,
        &mut Gesture::new(),
        from,
        (to.x - from.x, to.y - from.y),
        4,
        NONE,
    );
    counts(&out).last().map_or(0, |(_, n)| *n)
}

#[test]
fn a_grip_drag_takes_the_height_of_each_row_from_its_rotation() {
    // Two rows, an upright one and a turned one. The next rows need 156 mm (upright) and then
    // 113 mm (turned), not 113 mm each: 180 mm outwards is one more row, not two.
    let f = Fixture::new(rows_turned_in_turn(Count::Fixed(2)));
    assert_eq!(rows_after(&f, 70.0), 2, "less than half of the next row");
    assert_eq!(rows_after(&f, 90.0), 3, "past half of the 156 mm row");
    assert_eq!(
        rows_after(&f, 180.0),
        3,
        "the turned row after it needs 156 + 57 mm"
    );
    assert_eq!(rows_after(&f, 215.0), 4);

    // Removing: the third row, an upright one, goes at 78 mm, not at 57 mm.
    let f = Fixture::new(rows_turned_in_turn(Count::Fixed(3)));
    assert_eq!(rows_after(&f, -70.0), 3);
    assert_eq!(rows_after(&f, -90.0), 2);

    // The same for an automatic count, which the sheet gives: one more row is the pitch of the
    // row that would come next.
    let f = Fixture::new(rows_turned_in_turn(Count::Auto));
    let mut ys: Vec<f64> = f.scene().slots.iter().map(|s| s.trim.y0).collect();
    ys.sort_by(f64::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    let n = u32::try_from(ys.len()).expect("a few rows");
    let next = if n % 2 == 0 { 156.0 } else { 113.0 };
    assert_eq!(rows_after(&f, next), n + 1);
    assert_eq!(rows_after(&f, next * 0.4), n);
}

/// A grid of A6 slots whose rows are turned upright and across in turn: 105 and 148 mm wide, so
/// the columns of the rows are 111 and 154 mm apart (6 mm between them).
fn columns_of_rows_turned_in_turn(rows: Count, cols: Count) -> TestJob {
    let mut t = rows_turned_in_turn(rows);
    if let Generator::StepRepeat { cols: c, .. } = &mut t.last_layout().generator {
        *c = cols;
    }
    t
}

fn columns_after(f: &Fixture, along: f64) -> u32 {
    let from = grip_of(f, GridEdge::Columns);
    let to = shifted(f, from, mm(along), 0.0);
    let out = drag(
        f,
        &mut Gesture::new(),
        from,
        (to.x - from.x, to.y - from.y),
        4,
        NONE,
    );
    counts(&out).last().map_or(0, |(_, n)| *n)
}

#[test]
fn a_column_grip_takes_the_width_of_the_widest_row_from_the_rotations() {
    // Two rows, an upright one (111 mm per column) and a turned one (154 mm). The sheet grows by
    // the widest row, so the next column needs 154 mm, and 180 mm outwards is one more column,
    // not two.
    let f = Fixture::new(columns_of_rows_turned_in_turn(
        Count::Fixed(2),
        Count::Fixed(2),
    ));
    assert_eq!(columns_after(&f, 70.0), 2, "less than half of 154 mm");
    assert_eq!(columns_after(&f, 90.0), 3, "past half of the widest column");
    assert_eq!(columns_after(&f, 180.0), 3);
    assert_eq!(columns_after(&f, 240.0), 4);

    // Removing: the last column of the widest row goes at 77 mm.
    let f = Fixture::new(columns_of_rows_turned_in_turn(
        Count::Fixed(2),
        Count::Fixed(3),
    ));
    assert_eq!(columns_after(&f, -70.0), 3);
    assert_eq!(columns_after(&f, -90.0), 2);

    // With one row only the upright row is there: 111 mm per column.
    let f = Fixture::new(columns_of_rows_turned_in_turn(
        Count::Fixed(1),
        Count::Fixed(2),
    ));
    assert_eq!(columns_after(&f, 40.0), 2);
    assert_eq!(columns_after(&f, 70.0), 3);
}

#[test]
fn the_automatic_count_of_a_column_grip_is_that_of_the_fullest_row() {
    // Slots of 40 × 200 mm, the rows upright and across in turn: the columns of the first row are
    // 46 mm apart, those of the second 206 mm. The widest pitch must not hold the columns of
    // the narrow row together: the grid has as many columns as its fullest row.
    let mut t = columns_of_rows_turned_in_turn(Count::Fixed(2), Count::Auto);
    let layout = t.last_layout();
    if let Generator::StepRepeat { slot_size, .. } = &mut layout.generator {
        *slot_size = spork_geom::Size::new(Length::mm(40.0), Length::mm(200.0));
    }
    layout.sheet.sheet_size = spork_model::layout::SheetSizeSpec::Fixed {
        size: spork_geom::Size::new(Length::mm(700.0), Length::mm(450.0)),
    };
    let f = Fixture::new(t);
    let mut per_row: BTreeMap<i64, u32> = BTreeMap::new();
    for slot in &f.scene().slots {
        *per_row
            .entry((slot.trim.y0 * 100.0).round() as i64)
            .or_default() += 1;
    }
    let counts_of_rows: Vec<u32> = per_row.values().copied().collect();
    let fullest = counts_of_rows.iter().copied().max().expect("slots");
    assert_eq!(counts_of_rows.len(), 2, "{per_row:?}");
    assert!(
        fullest >= 5 && counts_of_rows.iter().any(|n| *n < fullest),
        "{per_row:?}"
    );
    assert_eq!(columns_after(&f, 20.0), fullest, "less than half a column");
}

/// A6 slots on a pitch of 111 × 156 mm, the first 10 mm from the top left corner of 320 × 450 mm,
/// with the heights of the rows and the widths of the columns given (`None` is the slot size).
fn pitched(rows: Count, cols: Count, heights: Option<&[f64]>, widths: Option<&[f64]>) -> TestJob {
    let list = |v: Option<&[f64]>| v.map(|v| v.iter().map(|h| Length::mm(*h)).collect());
    let mut t = grid_2x2();
    if let Generator::StepRepeat {
        rows: r,
        cols: c,
        spacing,
        row_heights,
        col_widths,
        ..
    } = &mut t.last_layout().generator
    {
        (*r, *c) = (rows, cols);
        *spacing = Spacing::Pitch {
            x: Length::mm(111.0),
            y: Length::mm(156.0),
            origin: Point::new(Length::mm(10.0), Length::mm(10.0)),
        };
        *row_heights = list(heights);
        *col_widths = list(widths);
    }
    t
}

#[test]
fn a_pitched_grid_keeps_its_pitch_when_the_rows_differ_in_height() {
    // Rows of 148 and 105 mm on a pitch of 156 mm: their bottoms are 113 mm apart, but the next
    // row starts 156 mm below the last one whatever its height. 180 mm outwards is one more row.
    let f = Fixture::new(pitched(
        Count::Fixed(2),
        Count::Fixed(2),
        Some(&[148.0, 105.0]),
        None,
    ));
    assert_eq!(rows_after(&f, 70.0), 2, "less than half a pitch");
    assert_eq!(rows_after(&f, 90.0), 3, "past half of 156 mm");
    assert_eq!(rows_after(&f, 180.0), 3, "a pitch and a bit, not two rows");
    assert_eq!(rows_after(&f, 240.0), 4);

    // Removing: the third row goes at 78 mm.
    let f = Fixture::new(pitched(
        Count::Fixed(3),
        Count::Fixed(2),
        Some(&[148.0, 105.0]),
        None,
    ));
    assert_eq!(rows_after(&f, -70.0), 3);
    assert_eq!(rows_after(&f, -90.0), 2);
}

#[test]
fn a_pitched_grid_keeps_its_pitch_when_the_columns_differ_in_width() {
    // Columns of 105 and 30 mm on a pitch of 111 mm.
    let f = Fixture::new(pitched(
        Count::Fixed(2),
        Count::Fixed(2),
        None,
        Some(&[105.0, 30.0]),
    ));
    assert_eq!(columns_after(&f, 40.0), 2, "less than half a pitch");
    assert_eq!(columns_after(&f, 70.0), 3, "past half of 111 mm");
    assert_eq!(columns_after(&f, 130.0), 3);
    assert_eq!(columns_after(&f, 170.0), 4);
}

#[test]
fn the_automatic_row_count_of_a_pitched_grid_counts_the_rows_by_their_tops() {
    // Rows of 148 and 30 mm: the bottom of the second is 38 mm from the bottom of the first, but
    // its top is a whole pitch below the first top. Two rows on the sheet, 156 mm apart.
    let f = Fixture::new(pitched(
        Count::Auto,
        Count::Fixed(2),
        Some(&[148.0, 30.0]),
        None,
    ));
    let mut tops: Vec<f64> = f.scene().slots.iter().map(|s| s.trim.y1).collect();
    tops.sort_by(f64::total_cmp);
    tops.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    assert_eq!(tops.len(), 2, "{tops:?}");
    assert_eq!(rows_after(&f, 70.0), 2, "less than half a pitch");
    assert_eq!(rows_after(&f, 90.0), 3, "past half of 156 mm");
}

#[test]
fn the_automatic_count_of_a_grip_drag_counts_the_work_half_of_a_doubled_form_only() {
    // The turned half is part of the scene too, but the generator's count is the work half's.
    for (style, edge, along, pointer) in [
        (
            WorkStyle::WorkAndTurn,
            GridEdge::Columns,
            (mm(111.0), 0.0),
            "/generator/cols",
        ),
        (
            WorkStyle::WorkAndTumble,
            GridEdge::Rows,
            (0.0, mm(156.0)),
            "/generator/rows",
        ),
    ] {
        let mut t = grid_2x2();
        let layout = t.last_layout();
        layout.sheet.work_style = style;
        if let Generator::StepRepeat { cols, rows, .. } = &mut layout.generator {
            (*cols, *rows) = (Count::Auto, Count::Auto);
        }
        let f = Fixture::new(t);
        // One work column (row) and its turned copy: twice the slots across the axis.
        let along_axis = |s: &spork_canvas::scene::SlotView| match edge {
            GridEdge::Columns => s.trim.x0,
            GridEdge::Rows => s.trim.y0,
        };
        let mut positions: Vec<f64> = f.scene().slots.iter().map(along_axis).collect();
        positions.sort_by(f64::total_cmp);
        positions.dedup_by(|a, b| (*a - *b).abs() < 0.01);
        assert_eq!(positions.len(), 2, "{style:?}: work half and turned half");
        let from = grip_of(&f, edge);
        let to = shifted(&f, from, along.0, along.1);
        let out = drag(
            &f,
            &mut Gesture::new(),
            from,
            (to.x - from.x, to.y - from.y),
            4,
            NONE,
        );
        let sent = commands(&out);
        assert_eq!(
            grid_value(sent.last().expect("a command"), pointer),
            2,
            "{style:?}"
        );
    }
}

#[test]
fn a_copy_of_a_shifted_or_turned_manual_slot_looks_like_the_slot_does() {
    let mut t = manual_row();
    t.last_layout().overrides = vec![
        SlotOverride {
            slot: key(1),
            offset: Point::new(Length::mm(5.0), Length::mm(2.0)),
            rotation: None,
            hidden: false,
        },
        SlotOverride {
            slot: key(2),
            offset: Point::new(Length::mm(0.0), Length::mm(0.0)),
            rotation: Some(Rotation::Quadrant(Quadrant::R90)),
            hidden: false,
        },
    ];
    let mut f = Fixture::new(t);
    let layout = f.job.job.layouts[0].id;
    f.selection = [1, 2]
        .iter()
        .map(|&i| SelectionItem::Slot {
            layout,
            sheet: 0,
            slot: key(i),
        })
        .collect();
    f.new_ids = (0..4)
        .map(|i| SlotId(uuid::Uuid::from_u128(0x7000 + i)))
        .collect();
    // What the sheet shows, in points.
    let shown: Vec<Rect> = [1, 2]
        .iter()
        .map(|&i| f.scene().slot(key(i)).expect("slot").trim)
        .collect();
    let at = centre_of(&f, 1);
    let out = drag(&f, &mut Gesture::new(), at, (40.0, 0.0), 4, ALT_CTRL);
    let list = slots_of(commands(&out).last().expect("a command"));
    assert_eq!(list.len(), 6);
    // The originals stay as they were, with their overrides left in the layout.
    let Generator::Manual { slots: before } = f.job.job.layouts[0].generator.clone() else {
        panic!("manual");
    };
    assert_eq!(list[..4], before[..]);
    // Each copy is the shown slot moved by the same distance, with the shown rotation.
    let moved = (list[4].trim_rect.x0.to_pt() - shown[0].x0).abs();
    assert!(moved > 0.0);
    let dx = list[4].trim_rect.x0.to_pt() - shown[0].x0;
    for (copy, shown) in list[4..].iter().zip(&shown) {
        let r = copy.trim_rect.to_pt();
        assert!(
            (r.x0 - shown.x0 - dx).abs() < 0.01
                && (r.y0 - shown.y0).abs() < 0.01
                && (r.width() - shown.width()).abs() < 0.01
                && (r.height() - shown.height()).abs() < 0.01,
            "{r:?} against {shown:?} moved by {dx}"
        );
    }
    assert_eq!(list[4].rotation, Rotation::Quadrant(Quadrant::R0));
    assert_eq!(list[5].rotation, Rotation::Quadrant(Quadrant::R90));
}

#[test]
fn dragging_a_grip_inwards_removes_one_but_never_the_last() {
    let f = Fixture::new(grid_2x2());
    let from = grip_of(&f, GridEdge::Columns);
    let one = shifted(&f, from, -mm(111.0), 0.0);
    let out = drag(
        &f,
        &mut Gesture::new(),
        from,
        (one.x - from.x, one.y - from.y),
        4,
        NONE,
    );
    assert_eq!(
        grid_value(commands(&out).last().expect("a command"), "/generator/cols"),
        1
    );
    let far = shifted(&f, from, -mm(500.0), 0.0);
    let out = drag(
        &f,
        &mut Gesture::new(),
        from,
        (far.x - from.x, far.y - from.y),
        4,
        NONE,
    );
    assert_eq!(
        grid_value(commands(&out).last().expect("a command"), "/generator/cols"),
        1
    );
    // Less than half a step changes nothing in the count.
    let near = shifted(&f, from, mm(40.0), 0.0);
    let out = drag(
        &f,
        &mut Gesture::new(),
        from,
        (near.x - from.x, near.y - from.y),
        4,
        NONE,
    );
    assert_eq!(
        grid_value(commands(&out).last().expect("a command"), "/generator/cols"),
        2
    );
}

#[test]
fn a_grid_drag_is_one_undo_step_with_a_real_session() {
    let t = grid_2x2();
    let (mut s, doc) = open(&t);
    let before = to_file_string(&**s.document(doc).expect("doc").job());
    let steps = s.document(doc).expect("doc").history().len();
    let mut f = Fixture::new(t);
    f.revision = s.document(doc).expect("doc").revision();
    let from = grip_of(&f, GridEdge::Rows);
    let to = shifted(&f, from, 0.0, mm(156.0));
    let out = drag(
        &f,
        &mut Gesture::new(),
        from,
        (to.x - from.x, to.y - from.y),
        6,
        NONE,
    );
    run(&mut s, doc, &out);
    s.settle();
    let d = s.document(doc).expect("doc");
    assert_eq!(d.history().len(), steps + 1);
    let Generator::StepRepeat { rows, .. } = &d.job().layouts[0].generator else {
        panic!("step and repeat");
    };
    assert_eq!(*rows, Count::Fixed(3));
    s.handle(Request::Undo { doc }).expect("undo");
    assert_eq!(
        to_file_string(&**s.document(doc).expect("doc").job()),
        before
    );
}

#[test]
fn the_turned_half_of_a_manual_form_has_no_slots_to_move_or_to_copy() {
    // Work and turn: the slots after the four of the layout are the turned copies. They are
    // generated, so a drag that starts on one opens no transaction and writes no slot list; in a
    // mixed selection only the defined slots go along.
    let mut t = manual_row();
    t.last_layout().sheet.work_style = WorkStyle::WorkAndTurn;
    let mut f = Fixture::new(t);
    let layout = f.job.job.layouts[0].id;
    let defined = 4;
    let turned: Vec<u32> = f
        .scene()
        .slots
        .iter()
        .map(|s| s.key.index)
        .filter(|&i| i >= defined)
        .collect();
    assert!(!turned.is_empty(), "the scene holds the turned half");
    f.new_ids = (0..8)
        .map(|i| SlotId(uuid::Uuid::from_u128(0x7000 + i)))
        .collect();
    let select = |f: &mut Fixture, list: &[u32]| {
        f.selection = list
            .iter()
            .map(|&i| SelectionItem::Slot {
                layout,
                sheet: 0,
                slot: key(i),
            })
            .collect();
    };

    for mods in [ALT_CTRL, NONE] {
        select(&mut f, &[turned[0]]);
        let at = centre_of(&f, turned[0]);
        let out = drag(&f, &mut Gesture::new(), at, (40.0, 0.0), 4, mods);
        assert!(
            requests(&out)
                .iter()
                .all(|r| !matches!(r, Request::BeginTx { .. } | Request::Dispatch { .. })),
            "{mods:?}: {:?}",
            requests(&out)
        );
    }

    // A defined slot and a turned one: one copy, and the selection afterwards names it only.
    select(&mut f, &[1, turned[0]]);
    let at = centre_of(&f, 1);
    let out = drag(&f, &mut Gesture::new(), at, (40.0, 0.0), 4, ALT_CTRL);
    let list = slots_of(commands(&out).last().expect("a command"));
    assert_eq!(list.len(), 5);
    let selected: Vec<SelectionItem> = requests(&out)
        .into_iter()
        .filter_map(|r| match r {
            Request::UpdateView {
                change: ViewChange::Select { items, .. },
                ..
            } => Some(items),
            _ => None,
        })
        .last()
        .expect("the copies are selected");
    assert_eq!(
        selected,
        [SelectionItem::Slot {
            layout,
            sheet: 0,
            slot: key(4)
        }]
    );
}

#[test]
fn a_copy_leaves_the_overrides_of_the_turned_half_with_their_slots() {
    // Work and turn: the turned half is numbered after the defined slots, so a copy that comes
    // after them takes the place of the first slot of that half. Its overrides go up by the
    // number of copies, and the copy gets none.
    let mut t = manual_row();
    let layout = t.last_layout();
    layout.sheet.work_style = WorkStyle::WorkAndTurn;
    let over = |slot: SlotKey, mm: f64, hidden: bool| SlotOverride {
        slot,
        offset: Point::new(Length::mm(mm), Length::mm(0.0)),
        rotation: None,
        hidden,
    };
    let back = SlotKey {
        side: Side::Back,
        index: 4,
    };
    layout.overrides = vec![
        over(key(1), 5.0, false),
        over(key(4), 0.0, true),
        over(key(5), 3.0, false),
        over(back, 0.0, true),
    ];
    let (mut s, doc) = open(&t);
    let mut f = Fixture::new(t);
    f.revision = s.document(doc).expect("doc").revision();
    let id = f.job.job.layouts[0].id;
    f.selection = vec![SelectionItem::Slot {
        layout: id,
        sheet: 0,
        slot: key(1),
    }];
    f.new_ids = (0..4)
        .map(|i| SlotId(uuid::Uuid::from_u128(0x7000 + i)))
        .collect();
    let at = centre_of(&f, 1);
    let out = drag(&f, &mut Gesture::new(), at, (40.0, 0.0), 4, ALT_CTRL);

    // Every movement sends the slots and then the overrides that follow them.
    let sent = commands(&out);
    let [.., slots, overrides] = sent.as_slice() else {
        panic!("{sent:?}");
    };
    assert_eq!(slots_of(slots).len(), 5);
    let moved = overrides_of(overrides);
    let at_of =
        |list: &[SlotOverride], slot: SlotKey| list.iter().find(|o| o.slot == slot).cloned();
    assert_eq!(moved.len(), 4);
    assert!(at_of(&moved, key(4)).is_none(), "the copy has no override");
    assert!(at_of(&moved, key(5)).is_some_and(|o| o.hidden), "was 4");
    assert!(
        at_of(&moved, key(6)).is_some_and(|o| o.offset.x.to_pt() > 0.0 && !o.hidden),
        "was 5"
    );
    assert!(at_of(&moved, key(1)).is_some(), "the work half stays");
    assert!(at_of(&moved, back).is_some(), "the back stays");

    // The same in a real session, one undo step.
    let steps = s.document(doc).expect("doc").history().len();
    run(&mut s, doc, &out);
    s.settle();
    let d = s.document(doc).expect("doc");
    assert_eq!(d.history().len(), steps + 1);
    let stored: Vec<SlotOverride> = d.job().layouts[0].overrides.clone();
    assert_eq!(stored, moved);
}

#[test]
fn a_grip_leaves_the_automatic_count_alone_when_cells_are_hidden() {
    // A column that is hidden entirely is not on the sheet, so the count the generator made
    // cannot be read from it: the drag would write a count that is too small.
    for hidden in [false, true] {
        let mut t = grid_2x2();
        let layout = t.last_layout();
        if let Generator::StepRepeat { cols, rows, .. } = &mut layout.generator {
            (*cols, *rows) = (Count::Auto, Count::Auto);
        }
        if hidden {
            layout.overrides = [1, 3]
                .map(|i| SlotOverride {
                    slot: key(i),
                    offset: Point::new(Length::pt(0.0), Length::pt(0.0)),
                    rotation: None,
                    hidden: true,
                })
                .to_vec();
        }
        let f = Fixture::new(t);
        let from = grip_of(&f, GridEdge::Columns);
        let to = shifted(&f, from, mm(111.0), 0.0);
        let out = drag(
            &f,
            &mut Gesture::new(),
            from,
            (to.x - from.x, to.y - from.y),
            4,
            NONE,
        );
        let sent = commands(&out);
        if hidden {
            assert!(sent.is_empty(), "{sent:?}");
        } else {
            assert_eq!(
                grid_value(sent.last().expect("a command"), "/generator/cols"),
                3
            );
        }
    }
}

// --- Placing with a click (spec `ui/canvas` 5.2) ---------------------------------------------

fn text_mark() -> spork_model::marks::MarkDefRef {
    spork_session::defaults::mark(spork_session::defaults::Art::Text)
}

#[test]
fn a_click_in_the_upper_right_ninth_anchors_the_mark_at_the_top_right_corner() {
    use spork_canvas::place::{Reference, anchor_at};
    let mut f = Fixture::new(grid_2x2());
    f.tool = spork_session::Tool::Mark;
    let printable = f.scene().printable;
    // 12 pt left of the right edge and 20 pt below the top edge of the printable area.
    let click = Point::new(printable.x1 - 12.0, printable.y1 - 20.0);
    let ctx = f.ctx();
    let id = MarkId::from(uuid::Uuid::from_u128(77));
    let out = spork_canvas::place::click_mark(
        &ctx,
        f.screen(click),
        Reference::PrintableArea,
        text_mark(),
        id,
        serde_json::Map::new(),
    );
    let r = requests(&out);
    let [
        Request::Dispatch {
            command: Command::AddMark { layout, mark },
            if_revision,
            ..
        },
        Request::UpdateView {
            change: ViewChange::Select { items, .. },
            ..
        },
    ] = r.as_slice()
    else {
        panic!("{r:?}");
    };
    assert_eq!(*if_revision, Some(7), "a stale sheet is refused");
    assert_eq!(*layout, f.job.job.layouts[0].id);
    assert_eq!(mark.id, id);
    assert!(mark.enabled);
    assert_eq!(
        items,
        &[SelectionItem::Mark {
            layout: *layout,
            id
        }]
    );
    let anchor: MarkAnchor =
        serde_json::from_value(mark.overrides["anchor"].clone()).expect("an anchor");
    let MarkAnchor::PrintableArea(at) = anchor else {
        panic!("{anchor:?}");
    };
    assert_eq!(at.anchor, Anchor9::TopRight);
    // The offset points inward: positive towards the middle of the box, both ways.
    let (x, y) = (at.offset.x.to_pt(), at.offset.y.to_pt());
    let step = 1.0 / f.viewport.zoom;
    assert!(x > 0.0 && y > 0.0, "{x} {y}");
    assert!((x - 12.0).abs() <= 2.0 * step.max(1.0), "{x}");
    assert!((y - 20.0).abs() <= 2.0 * step.max(1.0), "{y}");
    // The same function that the click uses gives the same anchor.
    assert_eq!(
        anchor_at(&ctx, f.scene(), Reference::PrintableArea, click),
        Some(anchor)
    );
}

#[test]
fn the_reference_decides_the_box_and_a_missing_one_places_nothing() {
    use spork_canvas::place::{Reference, anchor_at};
    let f = Fixture::new(grid_2x2());
    let ctx = f.ctx();
    let scene = f.scene();
    let p = scene.paper.center();
    assert!(matches!(
        anchor_at(&ctx, scene, Reference::Sheet, p),
        Some(MarkAnchor::Sheet(AnchorAt {
            anchor: Anchor9::Center,
            ..
        }))
    ));
    if scene.form.is_some() {
        assert!(matches!(
            anchor_at(&ctx, scene, Reference::Block, p),
            Some(MarkAnchor::LayoutBlock(_))
        ));
    }
    if scene.plate.is_none() {
        assert_eq!(anchor_at(&ctx, scene, Reference::Plate, p), None);
        let out = spork_canvas::place::click_mark(
            &ctx,
            f.screen(p),
            Reference::Plate,
            text_mark(),
            MarkId::from(uuid::Uuid::from_u128(1)),
            serde_json::Map::new(),
        );
        assert!(out.is_empty());
    }
}

#[test]
fn a_click_beside_the_sheet_places_nothing() {
    use spork_canvas::place::Reference;
    let f = Fixture::new(grid_2x2());
    let ctx = f.ctx();
    let out = spork_canvas::place::click_mark(
        &ctx,
        ScreenPoint::new(-30.0, -30.0),
        Reference::Sheet,
        text_mark(),
        MarkId::from(uuid::Uuid::from_u128(1)),
        serde_json::Map::new(),
    );
    assert!(out.is_empty());
}

#[test]
fn the_guide_tool_makes_a_guide_at_a_click_in_one_step() {
    let mut f = Fixture::new(grid_2x2());
    f.tool = spork_session::Tool::Guide;
    let paper = f.scene().paper;
    let at = f.screen(Point::new(paper.x0 + 150.0, paper.center().y));
    let ctx = f.ctx();
    let mut g = Gesture::new();
    let mut out = g.press_ruler(&ctx, at, GuideOrientation::Vertical);
    out.extend(g.release(&ctx, at, NONE));
    let r = requests(&out);
    assert_eq!(
        r.first(),
        Some(&Request::BeginTx {
            doc: DocId(1),
            label: Some(Label::new("history-guide")),
            if_revision: Some(7),
        })
    );
    assert_eq!(r.last(), Some(&Request::CommitTx { doc: DocId(1) }));
    let guides = guides_of(commands(&out).last().expect("guides"));
    assert_eq!(guides.len(), 1);
    assert_eq!(guides[0].orientation, GuideOrientation::Vertical);
    assert!((guides[0].position.to_pt() - 150.0).abs() <= 2.0 / f.viewport.zoom.min(1.0));
    // No selection change came with it.
    assert!(!r.iter().any(|r| matches!(r, Request::UpdateView { .. })));
}

#[test]
fn a_ruler_click_without_the_guide_tool_makes_no_guide() {
    let f = Fixture::new(grid_2x2());
    let ctx = f.ctx();
    let at = f.screen(f.scene().paper.center());
    let mut g = Gesture::new();
    let mut out = g.press_ruler(&ctx, at, GuideOrientation::Vertical);
    out.extend(g.release(&ctx, at, NONE));
    assert!(commands(&out).is_empty());
}

// Review of the tool Guide (PR #20), round 3.

/// The front and the back of a sheet side by side (or one below the other, as the canvas
/// decides), with the scenes of both.
fn both_sides() -> Fixture {
    let mut f = Fixture::new(support::sig_16());
    let sheet = support::first_sheet(&f.job);
    let guides = f.job.job.layouts[0].guides.clone();
    f.scenes = vec![
        Scene::build(&sheet, Side::Front, &guides).expect("front"),
        Scene::build(&sheet, Side::Back, &guides).expect("back"),
    ];
    let size = spork_canvas::viewport::ScreenSize::new(1200.0, 900.0);
    f.arrangement = spork_canvas::arrange::Arrangement::new(
        f.scenes[0].paper,
        WorkStyle::WorkAndBack,
        true,
        spork_canvas::arrange::SideMode::SideBySide,
        size,
        24.0,
    );
    f.viewport.fit(f.arrangement.bounds, 24.0);
    f.tool = spork_session::Tool::Guide;
    f
}

#[test]
fn the_guide_tool_places_a_guide_at_the_click_on_the_side_that_was_clicked() {
    let f = both_sides();
    assert_eq!(f.arrangement.panels.len(), 2, "both sides are shown");
    let back = f.arrangement.panels[1];
    // The guide runs across the direction the back is moved in.
    let orientation = if back.transform.apply(Point::new(0.0, 0.0)).x.abs() > 1e-6 {
        GuideOrientation::Vertical
    } else {
        GuideOrientation::Horizontal
    };
    let paper = f.scenes[0].paper;
    let inside = Point::new(paper.x0 + 40.0, paper.y0 + 40.0);
    for panel in f.arrangement.panels.clone() {
        let at = f.viewport.to_screen(panel.to_world(inside));
        let ctx = f.ctx();
        let mut g = Gesture::new();
        let mut out = g.press_ruler(&ctx, at, orientation);
        out.extend(g.release(&ctx, at, NONE));
        let guides = guides_of(commands(&out).last().expect("a guide"));
        assert_eq!(guides.len(), 1, "{:?}", panel.side);
        // 40 pt from the edge of the paper, on whichever side was clicked.
        assert!(
            (guides[0].position.to_pt() - 40.0).abs() <= 2.0 / f.viewport.zoom.min(1.0),
            "{:?}: {:?}",
            panel.side,
            guides[0]
        );
    }
}

#[test]
fn a_guide_dragged_out_of_the_ruler_belongs_to_the_side_nearest_to_it() {
    let f = both_sides();
    let paper = f.scenes[0].paper;
    // Dragged out of the left ruler (left of the front) into the front.
    let target = f.screen(Point::new(paper.x0 + 40.0, paper.center().y));
    let from = ScreenPoint::new(-10.0, target.y);
    let ctx = f.ctx();
    let mut g = Gesture::new();
    let mut out = g.press_ruler(&ctx, from, GuideOrientation::Vertical);
    out.extend(g.drag(&ctx, target, CTRL));
    out.extend(g.flush(&ctx));
    out.extend(g.release(&ctx, target, CTRL));
    let guides = guides_of(commands(&out).last().expect("a guide"));
    assert_eq!(guides.len(), 1);
    assert!(
        (guides[0].position.to_pt() - 40.0).abs() <= 2.0 / f.viewport.zoom.min(1.0),
        "{:?}",
        guides[0]
    );
}

// Review of the tool Guide (PR #20), round 4.

/// The sides that the previews of a gesture are drawn on.
fn guide_preview_sides(effects: &[Effect]) -> Vec<Side> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Preview(Preview::Guide { side, .. }) => Some(*side),
            _ => None,
        })
        .collect()
}

#[test]
fn the_preview_of_a_guide_is_drawn_on_the_side_where_the_gesture_started() {
    let f = both_sides();
    let paper = f.scenes[0].paper;
    let inside = Point::new(paper.x0 + 40.0, paper.y0 + 40.0);
    for panel in f.arrangement.panels.clone() {
        let at = f.viewport.to_screen(panel.to_world(inside));
        let to = f
            .viewport
            .to_screen(panel.to_world(Point::new(paper.x0 + 60.0, paper.y0 + 60.0)));
        let ctx = f.ctx();
        let mut g = Gesture::new();
        let mut out = g.press_ruler(&ctx, at, GuideOrientation::Vertical);
        out.extend(g.drag(&ctx, to, CTRL));
        out.extend(g.flush(&ctx));
        let sides = guide_preview_sides(&out);
        assert!(!sides.is_empty(), "{:?}: no preview", panel.side);
        assert!(
            sides.iter().all(|s| *s == panel.side),
            "{:?}: {sides:?}",
            panel.side
        );
    }
}

// Review of the gestures (PR #20), round 6.

#[test]
fn a_guide_that_is_not_drawn_does_not_take_the_press_from_the_slot_under_it() {
    let mut f = Fixture::new(manual_row());
    let c = f.scene().slots[0].trim.center();
    f.job.job.layouts[0].guides = vec![Guide {
        orientation: GuideOrientation::Vertical,
        position: Length::pt(c.x - f.scene().paper.x0),
        locked: false,
    }];
    let sheet = support::first_sheet(&f.job);
    f.scenes =
        vec![Scene::build(&sheet, Side::Front, &f.job.job.layouts[0].guides).expect("front")];
    let at = slot_centre(&f, 0);
    // Drawn, the guide is what a press there takes (and what the status bar announces).
    assert_eq!(Gesture::hover(&f.ctx(), at), Hint::Guide);
    let out = drag(&f, &mut Gesture::new(), at, (30.0, 0.0), 2, NONE);
    let moved = guides_of(commands(&out).last().expect("the guide moves"));
    assert_eq!(moved.len(), 1);
    // Not drawn, the slot is: the press selects it and the drag moves it, not the guide.
    f.guides_shown = false;
    assert_ne!(Gesture::hover(&f.ctx(), at), Hint::Guide);
    let out = drag(&f, &mut Gesture::new(), at, (30.0, 0.0), 2, NONE);
    let sent = commands(&out);
    assert!(!sent.is_empty());
    assert!(
        sent.iter().all(|command| matches!(
            command,
            Command::SetProperty { path, .. } if path.pointer == "/generator/slots"
        )),
        "{sent:?}"
    );
}

// Review of the keyboard route (PR #22), round 1.

/// The slot `index` of the scene of `side` as the selection holds it.
fn selected(f: &Fixture, side: Side, index: usize) -> SelectionItem {
    let scene = f
        .scenes
        .iter()
        .find(|s| s.side == side)
        .expect("the scene of the side");
    SelectionItem::Slot {
        layout: f.job.job.layouts[0].id,
        sheet: 0,
        slot: scene.slots[index].key,
    }
}

fn arrow(f: &Fixture, key: Key) -> Vec<SlotOverride> {
    let out = Gesture::new().key(&f.ctx(), key, NONE);
    let sent = commands(&out);
    let [command] = sent.as_slice() else {
        panic!("{out:?}");
    };
    overrides_of(command)
}

#[test]
fn arrow_keys_move_a_front_selection_with_the_sides_side_by_side() {
    let mut f = both_sides();
    assert_eq!(f.arrangement.panels.len(), 2, "both sides are shown");
    f.selection = vec![selected(&f, Side::Front, 0)];
    let moved = arrow(&f, Key::Right);
    assert_eq!(moved.len(), 1);
    assert_eq!(moved[0].slot.side, Side::Front);
    assert!((moved[0].offset.x.to_pt() - 0.1 * MM).abs() < 1e-9);
}

#[test]
fn arrow_keys_move_a_back_selection_with_the_sides_side_by_side() {
    let mut f = both_sides();
    f.selection = vec![selected(&f, Side::Back, 0)];
    let moved = arrow(&f, Key::Right);
    assert_eq!(moved.len(), 1);
    assert_eq!(moved[0].slot.side, Side::Back);
}

#[test]
fn arrow_keys_move_the_selection_of_both_sides_that_are_shown() {
    let mut f = both_sides();
    f.selection = vec![selected(&f, Side::Front, 1), selected(&f, Side::Back, 2)];
    let moved = arrow(&f, Key::Up);
    let mut sides: Vec<Side> = moved.iter().map(|o| o.slot.side).collect();
    sides.sort_by_key(|s| matches!(s, Side::Back));
    assert_eq!(sides, [Side::Front, Side::Back], "{moved:?}");
}

#[test]
fn arrow_keys_leave_a_selection_on_a_side_that_is_not_shown() {
    // The back is faded away (see-through shows the front on top): its selection is not what the
    // keys move.
    let mut f = both_sides();
    f.arrangement.panels.retain(|p| p.side == Side::Front);
    f.selection = vec![selected(&f, Side::Back, 0)];
    assert!(Gesture::new().key(&f.ctx(), Key::Right, NONE).is_empty());
}
