// SPDX-License-Identifier: GPL-3.0-or-later

//! The gestures of the canvas in the shell (spec `canvas.md` 15, tests 6 and 7): a press, drags
//! over several frames and a release against the session send one transaction with absolute
//! values; `Esc` cancels it and a refused `begin_tx` ends the gesture with the hint `stale`.

use egui::{Event, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spork_canvas::hit::GridEdge;
use spork_geom::{Point, Side};
use spork_i18n::Lang;
use spork_session::{
    Command, DocId, Label, Recording, Request, Response, RulerBox, RulerCorner, RulerOrigin,
    Settings, SliceData, ViewChange,
};

use super::settings_tests::{Probe, rig_on, rig_on_docs};
use super::tests::{doc, recording_with_layout};
use super::*;

/// The shell of a recording with a few frames behind it, and the log cleared.
fn shown(name: &str) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on(recording_with_layout(name), Lang::En, Settings::default());
    h.run_steps(8);
    probe.clear();
    (h, probe)
}

fn canvas<'a>(h: &'a Harness<'static, Shell>) -> &'a Canvas {
    h.state().canvases.get(&(None, DocId(1))).expect("a canvas")
}

/// Where a point of the front of the sheet lies on the screen (one side shown).
fn at(h: &Harness<'static, Shell>, p: Point) -> Pos2 {
    let canvas = canvas(h);
    let area = canvas.area.expect("the surface was drawn");
    let s = canvas.viewport.expect("a viewport").to_screen(p);
    Pos2::new(area.min.x + s.x as f32, area.min.y + s.y as f32)
}

fn centre_of_slot(h: &Harness<'static, Shell>, index: usize) -> Pos2 {
    let scene = canvas(h).scenes.scene(Side::Front).expect("the front");
    at(h, scene.slots[index].trim.center())
}

fn press(h: &mut Harness<'static, Shell>, pos: Pos2, modifiers: Modifiers) {
    h.event_modifiers(Event::PointerMoved(pos), modifiers);
    h.step();
    h.event_modifiers(
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers,
        },
        modifiers,
    );
    h.step();
}

fn drag_to(h: &mut Harness<'static, Shell>, pos: Pos2, modifiers: Modifiers) {
    h.event_modifiers(Event::PointerMoved(pos), modifiers);
    h.step();
}

fn release(h: &mut Harness<'static, Shell>, pos: Pos2, modifiers: Modifiers) {
    h.event_modifiers(
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers,
        },
        modifiers,
    );
    h.step();
    h.run_steps(2);
}

/// Presses at `from` and drags to `to` in `steps` frames.
pub(super) fn drag(h: &mut Harness<'static, Shell>, from: Pos2, to: Pos2, steps: u32) {
    drag_with(h, from, to, steps, Modifiers::NONE);
}

fn drag_with(h: &mut Harness<'static, Shell>, from: Pos2, to: Pos2, steps: u32, m: Modifiers) {
    press(h, from, m);
    for i in 1..=steps {
        let k = i as f32 / steps as f32;
        drag_to(h, from + (to - from) * k, m);
    }
    release(h, to, m);
}

/// The kinds of requests a gesture sent, in order: the selection, the transaction and what it
/// holds. Anything else keeps its name.
fn steps_of(probe: &Probe) -> Vec<&'static str> {
    steps(probe)
}

fn steps(probe: &Probe) -> Vec<&'static str> {
    probe
        .requests()
        .iter()
        .map(|request| match request {
            Request::UpdateView { .. } => "select",
            Request::BeginTx { .. } => "begin",
            Request::Dispatch { .. } => "dispatch",
            Request::CommitTx { .. } => "commit",
            Request::CancelTx { .. } => "cancel",
            _ => "other",
        })
        .collect()
}

/// The commands the dispatches of the log carried.
pub(super) fn commands(probe: &Probe) -> Vec<Command> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::Dispatch { command, .. } => Some(command),
            _ => None,
        })
        .collect()
}

fn label_of_begin(probe: &Probe) -> Option<Label> {
    probe
        .requests()
        .into_iter()
        .find_map(|request| match request {
            Request::BeginTx { label, .. } => label,
            _ => None,
        })
}

/// The `pointer` of the property a command sets.
pub(super) fn pointer_of(command: &Command) -> &str {
    match command {
        Command::SetProperty { path, .. } => &path.pointer,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_drag_of_a_slot_is_one_transaction_with_absolute_values() {
    let (mut h, probe) = shown("manual-free");
    let from = centre_of_slot(&h, 0);
    drag(&mut h, from, from + egui::vec2(60.0, 0.0), 4);
    // The press selects the slot, then exactly one transaction: begin, the newest movement of
    // each frame, commit.
    let steps = steps(&probe);
    assert_eq!(steps.first(), Some(&"select"), "{steps:?}");
    assert_eq!(steps.iter().filter(|s| **s == "begin").count(), 1);
    assert_eq!(steps.last(), Some(&"commit"));
    assert!(
        steps.iter().filter(|s| **s == "dispatch").count() >= 2,
        "{steps:?}"
    );
    assert!(!steps.contains(&"cancel"));
    assert_eq!(
        label_of_begin(&probe),
        Some(Label::new("history-move-slots"))
    );
    // The begin names the revision the scene came from; the dispatches inside need none.
    for request in probe.requests() {
        match request {
            Request::BeginTx { if_revision, .. } => assert!(if_revision.is_some()),
            Request::Dispatch { if_revision, .. } => assert_eq!(if_revision, None),
            _ => {}
        }
    }
    // Every dispatch holds the whole list of slots, with the values for the total movement.
    let commands = commands(&probe);
    assert!(commands.iter().all(|c| pointer_of(c) == "/generator/slots"));
    assert_ne!(commands.first(), commands.last());
}

#[test]
fn a_locked_layout_takes_no_press_and_no_drag_and_a_free_one_does() {
    use crate::canvas::flags::{Edit, Flag, Item};
    let (mut h, probe) = shown("manual-free");
    let layout = h
        .state()
        .connection
        .state()
        .view(DocId(1))
        .and_then(|view| view.active_layout)
        .expect("a layout");
    let lock = |h: &mut Harness<'static, Shell>, on: bool| {
        h.state_mut().view_states.edit(&Edit {
            doc: DocId(1),
            flag: Flag::Locked,
            item: Item::Layout { layout },
            on,
        });
        h.run_steps(3);
    };
    lock(&mut h, true);
    let from = centre_of_slot(&h, 0);
    drag(&mut h, from, from + egui::vec2(60.0, 0.0), 4);
    let steps = steps_of(&probe);
    assert!(
        !steps.contains(&"begin") && !steps.contains(&"dispatch"),
        "a locked slot is not moved: {steps:?}"
    );
    let selected_a_slot = probe.requests().iter().any(|request| {
        matches!(
            request,
            Request::UpdateView {
                change: ViewChange::Select { items, .. },
                ..
            } if items.iter().any(|item| matches!(item, spork_session::SelectionItem::Slot { .. }))
        )
    });
    assert!(!selected_a_slot, "{:?}", probe.requests());
    // Unlocked, the same drag is one transaction.
    lock(&mut h, false);
    probe.clear();
    drag(&mut h, from, from + egui::vec2(60.0, 0.0), 4);
    assert_eq!(
        steps_of(&probe).iter().filter(|s| **s == "begin").count(),
        1
    );
}

#[test]
fn while_a_drag_holds_a_transaction_open_the_facts_say_so() {
    let (mut h, _probe) = shown("manual-free");
    let ctx = h.ctx.clone();
    assert!(!h.state().facts(&ctx).tx_open);
    let from = centre_of_slot(&h, 0);
    press(&mut h, from, Modifiers::NONE);
    drag_to(&mut h, from + egui::vec2(20.0, 0.0), Modifiers::NONE);
    drag_to(&mut h, from + egui::vec2(40.0, 0.0), Modifiers::NONE);
    let facts = h.state().facts(&ctx);
    assert!(facts.tx_open, "the drag has begun a transaction");
    // What edits waits for it: the commands of the history and the panel of the history.
    let undo = registry::get("edit.undo").expect("a command");
    assert!(undo.availability(&facts).is_err());
    release(&mut h, from + egui::vec2(40.0, 0.0), Modifiers::NONE);
    assert!(!h.state().facts(&ctx).tx_open, "the commit ended it");
}

#[test]
fn escape_cancels_the_transaction_and_commits_nothing() {
    let (mut h, probe) = shown("manual-free");
    let from = centre_of_slot(&h, 0);
    press(&mut h, from, Modifiers::NONE);
    drag_to(&mut h, from + egui::vec2(20.0, 0.0), Modifiers::NONE);
    drag_to(&mut h, from + egui::vec2(40.0, 0.0), Modifiers::NONE);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    // The button comes up afterwards: nothing more happens.
    release(&mut h, from + egui::vec2(40.0, 0.0), Modifiers::NONE);
    let steps = steps(&probe);
    assert_eq!(
        steps.iter().filter(|s| **s == "begin").count(),
        1,
        "{steps:?}"
    );
    assert_eq!(
        steps.iter().filter(|s| **s == "cancel").count(),
        1,
        "{steps:?}"
    );
    assert!(!steps.contains(&"commit"), "{steps:?}");
}

#[test]
fn a_drag_with_alt_leaves_the_slot_and_moves_a_copy() {
    let (mut h, probe) = shown("manual-free");
    let from = centre_of_slot(&h, 0);
    drag_with(
        &mut h,
        from,
        from + egui::vec2(80.0, 0.0),
        2,
        Modifiers::ALT,
    );
    assert_eq!(
        label_of_begin(&probe),
        Some(Label::new("history-duplicate-items")),
        "{:?}",
        probe.requests()
    );
    let steps = steps(&probe);
    // The commit ends the transaction; then the copies are selected.
    assert_eq!(steps.iter().rev().nth(1), Some(&"commit"), "{steps:?}");
    assert_eq!(steps.last(), Some(&"select"));
}

#[test]
fn a_refused_begin_ends_the_gesture_and_the_status_bar_says_stale() {
    let (mut h, probe) = shown("manual-free");
    probe.refuse_begin_tx();
    let from = centre_of_slot(&h, 0);
    press(&mut h, from, Modifiers::NONE);
    drag_to(&mut h, from + egui::vec2(20.0, 0.0), Modifiers::NONE);
    drag_to(&mut h, from + egui::vec2(40.0, 0.0), Modifiers::NONE);
    h.run_steps(3);
    release(&mut h, from + egui::vec2(40.0, 0.0), Modifiers::NONE);
    h.run_steps(2);
    let steps = steps(&probe);
    // The session refused the begin: the gesture ends without a cancel and sends nothing more.
    assert!(!steps.contains(&"cancel"), "{steps:?}");
    assert!(!steps.contains(&"commit"), "{steps:?}");
    assert!(
        h.query_all_by_label_contains("The job changed; the gesture was cancelled")
            .next()
            .is_some()
    );
}

fn scene<'a>(h: &'a Harness<'static, Shell>) -> &'a spork_canvas::Scene {
    canvas(h).scenes.scene(Side::Front).expect("the front")
}

#[test]
fn a_gutter_drag_changes_the_spacing_in_one_step() {
    let (mut h, probe) = shown("cards-step-repeat");
    let gutter = scene(&h)
        .gutters
        .iter()
        .find(|g| g.orientation == spork_model::layout::GuideOrientation::Vertical)
        .expect("a gutter between the columns")
        .rect;
    let from = at(&h, gutter.center());
    drag(&mut h, from, from + egui::vec2(24.0, 0.0), 3);
    let steps = steps(&probe);
    assert_eq!(steps.first(), Some(&"begin"), "{steps:?}");
    assert_eq!(steps.last(), Some(&"commit"), "{steps:?}");
    assert_eq!(
        label_of_begin(&probe),
        Some(Label::new("history-drag-gutter"))
    );
    assert!(
        commands(&probe)
            .iter()
            .all(|c| pointer_of(c).starts_with("/generator/spacing")),
        "{:?}",
        commands(&probe)
    );
}

#[test]
fn a_grid_grip_adds_a_column_in_one_step() {
    let (mut h, probe) = shown("cards-step-repeat");
    let form = scene(&h).form.expect("the block frame");
    let grip = at(&h, GridEdge::Columns.position(form));
    // One card (90 mm and a gutter) outward is far more than the pointer moves in a frame.
    drag(&mut h, grip, grip + egui::vec2(200.0, 0.0), 4);
    assert_eq!(
        label_of_begin(&probe),
        Some(Label::new("history-grid-size"))
    );
    let commands = commands(&probe);
    assert!(!commands.is_empty());
    assert!(commands.iter().all(|c| pointer_of(c) == "/generator/cols"));
    assert_eq!(steps(&probe).last(), Some(&"commit"));
}

#[test]
fn a_rubber_band_selects_without_a_transaction() {
    let (mut h, probe) = shown("cards-step-repeat");
    let paper = scene(&h).paper;
    let from = at(&h, Point::new(paper.x0 + 1.0, paper.y1 - 1.0));
    let to = at(&h, Point::new(paper.x1 - 1.0, paper.y0 + 1.0));
    drag(&mut h, from, to, 3);
    let requests = probe.requests();
    assert!(
        requests
            .iter()
            .all(|r| matches!(r, Request::UpdateView { .. })),
        "{requests:?}"
    );
    let Some(Request::UpdateView {
        change: ViewChange::Select { items, .. },
        ..
    }) = requests.last()
    else {
        panic!("{requests:?}");
    };
    assert_eq!(items.len(), scene(&h).slots.len());
}

fn hover(h: &mut Harness<'static, Shell>, pos: Pos2) {
    h.event(Event::PointerMoved(pos));
    h.run_steps(2);
}

#[test]
fn a_mark_with_a_box_anchor_moves_in_one_step() {
    let (mut h, probe) = shown("marks-custom");
    let centres: Vec<Point> = scene(&h).marks.iter().map(|m| m.bounds.center()).collect();
    // Find the mark the pointer says it can move: its hint is "Drag moves the mark".
    let mut found = None;
    for centre in centres {
        let pos = at(&h, centre);
        hover(&mut h, pos);
        if h.state().canvas.hint.as_deref() == Some("Drag moves the mark, its anchor stays") {
            found = Some(pos);
            break;
        }
    }
    let from = found.expect("a mark that can be moved");
    probe.clear();
    drag(&mut h, from, from + egui::vec2(30.0, -20.0), 3);
    let steps = steps(&probe);
    assert!(steps.contains(&"begin"), "{steps:?}");
    assert_eq!(steps.last(), Some(&"commit"), "{steps:?}");
    assert_eq!(
        label_of_begin(&probe),
        Some(Label::new("history-move-mark"))
    );
}

#[test]
fn a_slot_of_a_generated_layout_moves_by_an_override() {
    let (mut h, probe) = shown("step-overrides");
    let from = centre_of_slot(&h, 0);
    drag(&mut h, from, from + egui::vec2(30.0, 10.0), 3);
    assert_eq!(steps(&probe).last(), Some(&"commit"), "{:?}", steps(&probe));
    let commands = commands(&probe);
    assert!(!commands.is_empty());
    assert!(
        commands.iter().all(|c| pointer_of(c) == "/overrides"),
        "{commands:?}"
    );
}

// --- The tools (spec `canvas.md` 5 and 15, tests 8 and 9) --------------------------------------

/// The session announces another tool, as it does when a tool button is pressed.
pub(super) fn use_tool(h: &mut Harness<'static, Shell>, probe: &Probe, tool: spork_session::Tool) {
    let mut view = h
        .state()
        .connection
        .state()
        .view(DocId(1))
        .expect("a view")
        .clone();
    view.tool = tool;
    probe.view_changed(DocId(1), view);
    h.run_steps(4);
    probe.clear();
}

fn paper_of(h: &Harness<'static, Shell>) -> spork_geom::Rect {
    canvas(h)
        .scenes
        .scene(Side::Front)
        .expect("the front")
        .paper
}

fn edit(h: &mut Harness<'static, Shell>, edit: canvas::Edit) {
    h.state_mut().canvas_of(DocId(1)).edit(edit);
    h.run_steps(2);
}

/// The `AddMark` of the log.
fn added_mark(probe: &Probe) -> spork_model::marks::MarkInstance {
    let found: Vec<_> = commands(probe)
        .into_iter()
        .filter_map(|c| match c {
            Command::AddMark { mark, .. } => Some(mark),
            _ => None,
        })
        .collect();
    assert_eq!(found.len(), 1, "{:?}", probe.requests());
    found.into_iter().next().expect("one mark")
}

fn anchor_of(mark: &spork_model::marks::MarkInstance) -> spork_model::marks::MarkAnchor {
    serde_json::from_value(mark.overrides["anchor"].clone()).expect("an anchor in the overrides")
}

#[test]
fn a_click_with_the_mark_tool_in_the_upper_right_ninth_adds_a_mark_anchored_at_the_corner() {
    use spork_geom::Anchor9;
    use spork_model::marks::MarkAnchor;
    let (mut h, probe) = shown("manual-free");
    use_tool(&mut h, &probe, spork_session::Tool::Mark);
    let paper = paper_of(&h);
    // 20 pt inside the right edge and 20 pt below the top edge of the paper.
    let click = at(&h, Point::new(paper.x1 - 20.0, paper.y1 - 20.0));
    press(&mut h, click, Modifiers::NONE);
    release(&mut h, click, Modifiers::NONE);
    // One command in one step of the history, then the new mark is selected.
    assert_eq!(
        steps(&probe),
        ["dispatch", "select"],
        "{:?}",
        probe.requests()
    );
    let Some(Request::Dispatch { if_revision, .. }) = probe.requests().into_iter().next() else {
        panic!("{:?}", probe.requests());
    };
    assert!(if_revision.is_some(), "a stale sheet is refused");
    let mark = added_mark(&probe);
    let MarkAnchor::Sheet(at) = anchor_of(&mark) else {
        panic!("{:?}", mark.overrides);
    };
    assert_eq!(at.anchor, Anchor9::TopRight);
    // The offset points inward.
    assert!(
        at.offset.x.to_pt() > 0.0 && at.offset.y.to_pt() > 0.0,
        "{at:?}"
    );
    assert!((at.offset.x.to_pt() - 20.0).abs() < 3.0, "{at:?}");
    assert!((at.offset.y.to_pt() - 20.0).abs() < 3.0, "{at:?}");
    // The kind of the options (registration marks) is the library mark.
    assert!(matches!(
        mark.def,
        spork_model::marks::MarkDefRef::Library { .. }
    ));
    let Some(Request::UpdateView {
        change: ViewChange::Select { items, .. },
        ..
    }) = probe.requests().into_iter().last()
    else {
        panic!("{:?}", probe.requests());
    };
    assert_eq!(items.len(), 1);
}

#[test]
fn a_press_that_moves_with_the_mark_tool_places_nothing() {
    let (mut h, probe) = shown("manual-free");
    use_tool(&mut h, &probe, spork_session::Tool::Mark);
    let paper = paper_of(&h);
    let from = at(&h, Point::new(paper.x1 - 20.0, paper.y1 - 20.0));
    drag(&mut h, from, from - egui::vec2(60.0, 30.0), 3);
    assert!(probe.requests().is_empty(), "{:?}", probe.requests());
}

#[test]
fn the_text_tool_adds_a_text_mark_with_the_text_and_size_of_its_options() {
    use spork_model::marks::{MarkDefRef, MarkKind};
    let (mut h, probe) = shown("manual-free");
    use_tool(&mut h, &probe, spork_session::Tool::Text);
    edit(&mut h, canvas::Edit::Text("Proof {sheet.index}".into()));
    edit(&mut h, canvas::Edit::TextSize(11.0));
    edit(
        &mut h,
        canvas::Edit::Reference(spork_canvas::place::Reference::PrintableArea),
    );
    let paper = paper_of(&h);
    let click = at(&h, Point::new(paper.x0 + 40.0, paper.y0 + 40.0));
    press(&mut h, click, Modifiers::NONE);
    release(&mut h, click, Modifiers::NONE);
    let mark = added_mark(&probe);
    let MarkDefRef::Inline { def } = &mark.def else {
        panic!("{:?}", mark.def);
    };
    let MarkKind::Text { template, size, .. } = &def.kind else {
        panic!("{:?}", def.kind);
    };
    assert_eq!(template.source(), "Proof {sheet.index}");
    assert!((size.to_pt() - 11.0).abs() < 1e-9);
    assert!(matches!(
        anchor_of(&mark),
        spork_model::marks::MarkAnchor::PrintableArea(_)
    ));
}

#[test]
fn a_text_that_does_not_parse_places_nothing_and_the_status_bar_says_so() {
    let (mut h, probe) = shown("manual-free");
    use_tool(&mut h, &probe, spork_session::Tool::Text);
    edit(&mut h, canvas::Edit::Text("{job.name".into()));
    let paper = paper_of(&h);
    let click = at(&h, Point::new(paper.x0 + 40.0, paper.y0 + 40.0));
    press(&mut h, click, Modifiers::NONE);
    release(&mut h, click, Modifiers::NONE);
    assert!(probe.requests().is_empty(), "{:?}", probe.requests());
    assert_eq!(
        h.state().canvas.hint.as_deref(),
        Some("The last value is invalid and was not applied")
    );
}

/// The guides of the log: the value of the last `/guides` command.
fn guides_sent(probe: &Probe) -> Vec<spork_model::layout::Guide> {
    let command = commands(probe).into_iter().last().expect("a command");
    let Command::SetProperty { path, value } = command else {
        panic!("{command:?}");
    };
    assert_eq!(path.pointer, "/guides");
    serde_json::from_value(value).expect("guides")
}

/// One transaction with the label of the guides: begin, the commands, commit.
fn guide_steps(probe: &Probe) {
    let steps = steps(probe);
    assert_eq!(steps.first(), Some(&"begin"), "{:?}", probe.requests());
    assert_eq!(steps.last(), Some(&"commit"), "{:?}", probe.requests());
    assert_eq!(steps.iter().filter(|s| **s == "begin").count(), 1);
    assert!(steps.iter().filter(|s| **s == "dispatch").count() >= 1);
    assert_eq!(label_of_begin(probe), Some(Label::new("history-guide")));
}

#[test]
fn a_guide_is_added_from_the_ruler() {
    use spork_model::layout::GuideOrientation;
    let (mut h, probe) = shown("manual-free");
    let area = canvas(&h).area.expect("the surface");
    // The left ruler lies left of the surface: dragging out of it makes a vertical guide.
    let from = Pos2::new(area.min.x - 8.0, area.center().y);
    let to = at(
        &h,
        Point::new(paper_of(&h).x0 + 150.0, paper_of(&h).center().y),
    );
    drag(&mut h, from, to, 3);
    guide_steps(&probe);
    let guides = guides_sent(&probe);
    assert_eq!(guides.len(), 3, "the two that exist and the new one");
    assert_eq!(guides[2].orientation, GuideOrientation::Vertical);
    // The value is rounded to the grid of the zoom, a few millimetres at most.
    assert!(
        (guides[2].position.to_pt() - 150.0).abs() < 15.0,
        "{:?}",
        guides[2]
    );
}

#[test]
fn the_guide_tool_drags_a_guide_out_of_the_sheet_and_shift_turns_it() {
    use spork_model::layout::GuideOrientation;
    let (mut h, probe) = shown("manual-free");
    use_tool(&mut h, &probe, spork_session::Tool::Guide);
    let paper = paper_of(&h);
    let from = at(&h, Point::new(paper.x0 + 20.0, paper.y1 - 10.0));
    let to = at(&h, Point::new(paper.x0 + 120.0, paper.y1 - 10.0));
    drag(&mut h, from, to, 3);
    guide_steps(&probe);
    let guides = guides_sent(&probe);
    let new = guides.last().expect("the new guide");
    assert_eq!(new.orientation, GuideOrientation::Vertical);
    assert!((new.position.to_pt() - 120.0).abs() < 15.0, "{new:?}");

    probe.clear();
    let from = at(&h, Point::new(paper.x0 + 20.0, paper.y1 - 10.0));
    let to = at(&h, Point::new(paper.x0 + 20.0, paper.y1 - 110.0));
    drag_with(&mut h, from, to, 3, Modifiers::SHIFT);
    guide_steps(&probe);
    let guides = guides_sent(&probe);
    assert_eq!(
        guides.last().map(|g| g.orientation),
        Some(GuideOrientation::Horizontal)
    );
}

#[test]
fn a_click_with_the_guide_tool_makes_a_guide_at_the_pointer() {
    let (mut h, probe) = shown("manual-free");
    use_tool(&mut h, &probe, spork_session::Tool::Guide);
    let paper = paper_of(&h);
    let click = at(&h, Point::new(paper.x0 + 200.0, paper.y1 - 10.0));
    press(&mut h, click, Modifiers::NONE);
    release(&mut h, click, Modifiers::NONE);
    guide_steps(&probe);
    let guides = guides_sent(&probe);
    assert_eq!(guides.len(), 3);
    assert!(
        (guides[2].position.to_pt() - 200.0).abs() < 3.0,
        "{:?}",
        guides[2]
    );
}

#[test]
fn the_position_field_adds_a_guide_in_ruler_coordinates() {
    let (mut h, probe) = shown("manual-free");
    use_tool(&mut h, &probe, spork_session::Tool::Guide);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Position (mm)")
        .focus();
    h.run_steps(1);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Position (mm)")
        .type_text("50");
    h.run_steps(2);
    h.get_by_label("Add").click();
    h.run_steps(4);
    guide_steps(&probe);
    let guides = guides_sent(&probe);
    assert_eq!(guides.len(), 3);
    // The ruler starts at the bottom left corner of the sheet, so 50 mm is 50 mm from the left.
    assert!(
        (guides[2].position.to_pt() - spork_geom::Length::mm(50.0).to_pt()).abs() < 1e-3,
        "{:?}",
        guides[2]
    );
}

#[test]
fn a_position_that_is_no_length_adds_nothing() {
    let (mut h, probe) = shown("manual-free");
    use_tool(&mut h, &probe, spork_session::Tool::Guide);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Position (mm)")
        .focus();
    h.run_steps(1);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Position (mm)")
        .type_text("abc");
    h.run_steps(2);
    h.get_by_label("Add").click();
    h.run_steps(4);
    assert!(probe.requests().is_empty(), "{:?}", probe.requests());
    assert!(h.query_by_label("Not a length").is_some());
}

#[test]
fn lock_all_and_delete_all_change_the_guides_in_one_step() {
    let (mut h, probe) = shown("manual-free");
    use_tool(&mut h, &probe, spork_session::Tool::Guide);
    h.get_by_label("Lock all").click();
    h.run_steps(4);
    guide_steps(&probe);
    assert!(guides_sent(&probe).iter().all(|g| g.locked));
    probe.clear();
    h.get_by_label("Delete all").click();
    h.run_steps(4);
    guide_steps(&probe);
    assert!(guides_sent(&probe).is_empty());
}

#[test]
fn lock_all_and_delete_all_work_in_every_view_mode() {
    // The guides belong to the layout, not to the sheet: the commands on all of them do not wait
    // for the sheet to be shown.
    for mode in [
        canvas::Mode::Scheme,
        canvas::Mode::Overview,
        canvas::Mode::Reader,
        canvas::Mode::OutputPreview,
        canvas::Mode::Separations,
    ] {
        for op in [canvas::GuideOp::Lock, canvas::GuideOp::Clear] {
            let (mut h, probe) = shown("manual-free");
            h.state_mut()
                .canvas_of(DocId(1))
                .apply(canvas::Change::Mode(mode));
            h.run_steps(4);
            probe.clear();
            h.state_mut()
                .canvas_of(DocId(1))
                .apply(canvas::Change::Guides(op));
            h.run_steps(4);
            // (A view mode may ask the session for other things; they are not what is asked here.)
            let sent: Vec<_> = steps(&probe)
                .into_iter()
                .filter(|s| *s != "other")
                .collect();
            assert_eq!(sent, ["begin", "dispatch", "commit"], "{mode:?} {op:?}");
            assert_eq!(label_of_begin(&probe), Some(Label::new("history-guide")));
            let guides = guides_sent(&probe);
            match op {
                canvas::GuideOp::Lock => {
                    assert!(
                        !guides.is_empty() && guides.iter().all(|g| g.locked),
                        "{mode:?}"
                    );
                }
                canvas::GuideOp::Clear => assert!(guides.is_empty(), "{mode:?}"),
            }
            assert!(
                canvas(&h).pending.is_empty(),
                "{mode:?}: nothing stays queued"
            );
        }
    }
}

#[test]
fn a_guide_asked_for_at_a_ruler_position_off_the_sheet_is_not_made_when_the_sheet_returns() {
    // The position is a coordinate on the sheet's ruler; where no sheet is shown there is none to
    // measure it on, and the request does not wait for the view to come back.
    use spork_model::layout::GuideOrientation;
    for mode in [
        canvas::Mode::Scheme,
        canvas::Mode::Overview,
        canvas::Mode::Reader,
        canvas::Mode::OutputPreview,
        canvas::Mode::Separations,
    ] {
        let (mut h, probe) = shown("manual-free");
        h.state_mut()
            .canvas_of(DocId(1))
            .apply(canvas::Change::Mode(mode));
        h.run_steps(4);
        h.state_mut()
            .canvas_of(DocId(1))
            .pending
            .push(canvas::gestures::Pending::Guide(
                GuideOrientation::Vertical,
                spork_geom::Length::mm(40.0),
            ));
        h.run_steps(4);
        h.state_mut()
            .canvas_of(DocId(1))
            .apply(canvas::Change::Mode(canvas::Mode::Sheet));
        probe.clear();
        h.run_steps(6);
        assert!(
            !steps(&probe).contains(&"begin"),
            "{mode:?}: {:?}",
            probe.requests()
        );
        assert!(canvas(&h).pending.is_empty(), "{mode:?}");
    }
}

/// The recording of `manual-free` with all guides of its layout locked or not.
fn guides_locked(locked: bool) -> Recording {
    let mut rec = recording_with_layout("manual-free");
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Layout { layout },
            ..
        }) = &mut exchange.result
        {
            for guide in &mut layout.guides {
                guide.locked = locked;
            }
        }
    }
    rec
}

#[test]
fn a_locked_guide_cannot_be_dragged() {
    // The same drag on the vertical guide at 115 mm, near the top edge where no slot lies.
    for (locked, begins) in [(false, true), (true, false)] {
        let (mut h, probe) = rig_on(guides_locked(locked), Lang::En, Settings::default());
        h.run_steps(8);
        probe.clear();
        let paper = paper_of(&h);
        let x = spork_geom::Length::mm(115.0).to_pt();
        let from = at(&h, Point::new(paper.x0 + x, paper.y1 - 4.0));
        drag(&mut h, from, from + egui::vec2(-40.0, 0.0), 3);
        assert_eq!(
            steps(&probe).contains(&"begin"),
            begins,
            "locked: {locked}: {:?}",
            probe.requests()
        );
    }
}

#[test]
fn the_hand_pans_and_sends_nothing() {
    let (mut h, probe) = shown("manual-free");
    use_tool(&mut h, &probe, spork_session::Tool::Hand);
    let before = canvas(&h).viewport.expect("a viewport");
    let from = centre_of_slot(&h, 0);
    drag(&mut h, from, from + egui::vec2(50.0, 20.0), 3);
    let after = canvas(&h).viewport.expect("a viewport");
    assert_ne!(before.pan, after.pan);
    assert!(probe.requests().is_empty(), "{:?}", probe.requests());
}

#[test]
fn moves_that_arrive_in_one_frame_pan_as_far_as_the_same_moves_in_separate_frames() {
    // A fast pointer delivers several moves per frame; each one adds its own step to the view.
    let pan_after = |one_frame: bool| {
        let (mut h, probe) = shown("manual-free");
        use_tool(&mut h, &probe, spork_session::Tool::Hand);
        let from = centre_of_slot(&h, 0);
        press(&mut h, from, Modifiers::NONE);
        let (a, b) = (from + egui::vec2(8.0, 3.0), from + egui::vec2(16.0, 6.0));
        if one_frame {
            // `step` runs one frame per queued event; these two belong to the same frame.
            h.input_mut().events.push(Event::PointerMoved(a));
            h.input_mut().events.push(Event::PointerMoved(b));
            h.step();
        } else {
            drag_to(&mut h, a, Modifiers::NONE);
            drag_to(&mut h, b, Modifiers::NONE);
        }
        let pan = canvas(&h).viewport.expect("a viewport").pan;
        release(&mut h, b, Modifiers::NONE);
        pan
    };
    let separate = pan_after(false);
    let together = pan_after(true);
    assert_eq!(together, separate);
}

#[test]
fn the_space_bar_is_the_hand_for_one_gesture_whatever_the_tool() {
    let (mut h, probe) = shown("manual-free");
    let before = canvas(&h).viewport.expect("a viewport");
    let from = centre_of_slot(&h, 0);
    h.event(Event::Key {
        key: egui::Key::Space,
        physical_key: Some(egui::Key::Space),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    drag(&mut h, from, from + egui::vec2(50.0, 20.0), 3);
    let after = canvas(&h).viewport.expect("a viewport");
    assert_ne!(before.pan, after.pan);
    // The slot under the pointer was not selected or moved.
    assert!(probe.requests().is_empty(), "{:?}", probe.requests());
}

#[test]
fn the_zoom_tool_zooms_in_on_a_click_and_out_with_alt() {
    let (mut h, probe) = shown("manual-free");
    use_tool(&mut h, &probe, spork_session::Tool::Zoom);
    let z0 = canvas(&h).viewport.expect("a viewport").zoom;
    let click = centre_of_slot(&h, 0);
    press(&mut h, click, Modifiers::NONE);
    release(&mut h, click, Modifiers::NONE);
    let z1 = canvas(&h).viewport.expect("a viewport").zoom;
    assert!(z1 > z0, "{z0} {z1}");
    press(&mut h, click, Modifiers::ALT);
    release(&mut h, click, Modifiers::ALT);
    let z2 = canvas(&h).viewport.expect("a viewport").zoom;
    assert!(z2 < z1, "{z1} {z2}");
    assert!(probe.requests().is_empty(), "{:?}", probe.requests());
}

#[test]
fn the_measure_tool_shows_the_distance_and_sends_nothing() {
    let (mut h, probe) = shown("manual-free");
    use_tool(&mut h, &probe, spork_session::Tool::Measure);
    let paper = paper_of(&h);
    let from = at(&h, Point::new(paper.x0 + 100.0, paper.y0 + 100.0));
    let to = at(
        &h,
        Point::new(paper.x0 + 100.0 + 2.834_645_67 * 50.0, paper.y0 + 100.0),
    );
    drag(&mut h, from, to, 3);
    let measure = h.state().canvas.measure.expect("a measurement");
    // About 50 mm across (the ends may snap to something near).
    assert!((measure.dx.abs() - 50.0).abs() < 5.0, "{measure:?}");
    assert!(probe.requests().is_empty(), "{:?}", probe.requests());
    // The options show it in the unit of the window.
    assert!(h.query_by_label_contains("length").is_some());
}

// --- Review of the gestures (PR #20) -------------------------------------------------------

#[test]
fn nothing_follows_a_begin_until_the_session_has_accepted_it() {
    let (mut h, probe) = shown("manual-free");
    probe.refuse_begin_tx();
    let from = centre_of_slot(&h, 0);
    press(&mut h, from, Modifiers::NONE);
    drag_to(&mut h, from + egui::vec2(20.0, 0.0), Modifiers::NONE);
    drag_to(&mut h, from + egui::vec2(40.0, 0.0), Modifiers::NONE);
    h.run_steps(3);
    release(&mut h, from + egui::vec2(40.0, 0.0), Modifiers::NONE);
    h.run_steps(2);
    // The session refused the begin: what the drag would have changed never reaches it, or the
    // job would change outside of any transaction (and under somebody else's).
    let steps = steps(&probe);
    assert!(!steps.contains(&"dispatch"), "{steps:?}");
    assert!(!steps.contains(&"commit"), "{steps:?}");
}

#[test]
fn leaving_the_sheet_in_a_drag_cancels_the_transaction() {
    let (mut h, probe) = shown("manual-free");
    let from = centre_of_slot(&h, 0);
    press(&mut h, from, Modifiers::NONE);
    drag_to(&mut h, from + egui::vec2(20.0, 0.0), Modifiers::NONE);
    drag_to(&mut h, from + egui::vec2(40.0, 0.0), Modifiers::NONE);
    h.run_steps(2);
    assert!(steps(&probe).contains(&"begin"), "{:?}", steps(&probe));
    // The key `4` shows the scheme while the button is still down.
    h.state_mut()
        .canvas_of(DocId(1))
        .apply(canvas::Change::Mode(canvas::Mode::Scheme));
    h.run_steps(3);
    assert!(steps(&probe).contains(&"cancel"), "{:?}", steps(&probe));
    assert!(!canvas(&h).gestures.is_active());
    // The button goes up over the scheme and the sheet comes back: the old drag does not go on.
    release(&mut h, from + egui::vec2(40.0, 0.0), Modifiers::NONE);
    h.state_mut()
        .canvas_of(DocId(1))
        .apply(canvas::Change::Mode(canvas::Mode::Sheet));
    h.run_steps(3);
    probe.clear();
    drag_to(&mut h, from + egui::vec2(80.0, 0.0), Modifiers::NONE);
    h.run_steps(2);
    assert!(probe.requests().is_empty(), "{:?}", probe.requests());
}

#[test]
fn a_click_whose_begin_is_not_answered_yet_still_ends_its_transaction_off_the_sheet() {
    // The guide of a click is one begin, one dispatch and one commit in a single frame; the last
    // two wait for the answer to the first. When the view leaves the sheet before the answer is
    // in, the sheet no longer runs the gestures, and the transaction must not stay open.
    for mode in [canvas::Mode::Scheme, canvas::Mode::Overview] {
        let (mut h, probe) = shown("manual-free");
        use_tool(&mut h, &probe, spork_session::Tool::Guide);
        probe.clear();
        let paper = paper_of(&h);
        let click = at(&h, Point::new(paper.x0 + 200.0, paper.y1 - 10.0));
        press(&mut h, click, Modifiers::NONE);
        h.event(Event::PointerButton {
            pos: click,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        });
        h.step();
        assert_eq!(steps(&probe), ["begin"], "{mode:?}: the rest waits");
        h.state_mut()
            .canvas_of(DocId(1))
            .apply(canvas::Change::Mode(mode));
        h.run_steps(3);
        // (The change of the mode itself is a request, too; it is not what is asked here.)
        let sent: Vec<_> = steps(&probe)
            .into_iter()
            .filter(|s| *s != "other")
            .collect();
        assert_eq!(sent, ["begin", "dispatch", "commit"], "{mode:?}");
    }
}

#[test]
fn a_drag_whose_begin_is_not_answered_yet_is_cancelled_when_the_view_leaves_the_sheet() {
    let (mut h, probe) = shown("manual-free");
    let from = centre_of_slot(&h, 0);
    press(&mut h, from, Modifiers::NONE);
    // One event, one frame: the begin goes out in it and its answer is not in yet.
    h.event(Event::PointerMoved(from + egui::vec2(20.0, 0.0)));
    h.step();
    assert!(steps(&probe).contains(&"begin"), "{:?}", steps(&probe));
    // The cancel has to wait for the answer, and still go.
    h.state_mut()
        .canvas_of(DocId(1))
        .apply(canvas::Change::Mode(canvas::Mode::Scheme));
    h.run_steps(3);
    let sent: Vec<_> = steps(&probe)
        .into_iter()
        .filter(|s| *s != "other")
        .collect();
    assert!(sent.contains(&"begin"), "{sent:?}");
    assert_eq!(sent.last(), Some(&"cancel"), "{sent:?}");
    assert!(!sent.contains(&"commit"), "{sent:?}");
    assert!(!canvas(&h).gestures.is_active());
}

#[test]
fn closing_the_window_of_a_drag_cancels_its_transaction() {
    // The canvas of a window that is closed goes with it; what its gesture holds open must not.
    // `unanswered`: the begin of the drag has not been answered when the window closes.
    for unanswered in [false, true] {
        let (mut h, probe) = shown("manual-free");
        let from = centre_of_slot(&h, 0);
        press(&mut h, from, Modifiers::NONE);
        if unanswered {
            h.event(Event::PointerMoved(from + egui::vec2(20.0, 0.0)));
            h.step();
        } else {
            drag_to(&mut h, from + egui::vec2(20.0, 0.0), Modifiers::NONE);
            drag_to(&mut h, from + egui::vec2(40.0, 0.0), Modifiers::NONE);
            h.run_steps(2);
        }
        assert!(steps(&probe).contains(&"begin"), "{:?}", steps(&probe));
        // The canvas of the drag is the one of a window that is not there any more.
        let shell = h.state_mut();
        let canvas = shell.canvases.remove(&(None, DocId(1))).expect("a canvas");
        let gone = Key::Second {
            doc: DocId(1),
            number: 2,
        };
        shell.canvases.insert((Some(gone), DocId(1)), canvas);
        shell.prune_canvases();
        h.run_steps(3);
        let sent = steps(&probe);
        assert_eq!(sent.last(), Some(&"cancel"), "{unanswered}: {sent:?}");
        assert!(!sent.contains(&"commit"), "{unanswered}: {sent:?}");
    }
}

#[test]
fn switching_to_another_document_ends_the_gesture_of_the_one_that_is_left() {
    // The main window draws the canvas of the active document only, so nothing else would take
    // in what the gesture of another one waits for or holds open.
    let docs = [
        doc(1, Some("/jobs/booklet.spork"), false, false),
        doc(2, Some("/jobs/other.spork"), false, false),
    ];
    // `click`: a guide click whose begin is not answered yet; else a drag, with the begin
    // answered or not.
    for (click, unanswered) in [(true, true), (false, false), (false, true)] {
        let (mut h, probe) = rig_on_docs(
            recording_with_layout("manual-free"),
            Lang::En,
            Settings::default(),
            &docs,
        );
        h.run_steps(8);
        let tool = if click {
            spork_session::Tool::Guide
        } else {
            spork_session::Tool::Select
        };
        use_tool(&mut h, &probe, tool);
        probe.clear();
        if click {
            let paper = paper_of(&h);
            let at = at(&h, Point::new(paper.x0 + 200.0, paper.y1 - 10.0));
            press(&mut h, at, Modifiers::NONE);
            h.event(Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            });
            h.step();
        } else {
            let from = centre_of_slot(&h, 0);
            press(&mut h, from, Modifiers::NONE);
            if unanswered {
                h.event(Event::PointerMoved(from + egui::vec2(20.0, 0.0)));
                h.step();
            } else {
                drag_to(&mut h, from + egui::vec2(20.0, 0.0), Modifiers::NONE);
                drag_to(&mut h, from + egui::vec2(40.0, 0.0), Modifiers::NONE);
                h.run_steps(2);
            }
        }
        assert!(steps(&probe).contains(&"begin"), "{:?}", steps(&probe));
        // The second tab is chosen.
        h.state_mut().active = Some(DocId(2));
        h.run_steps(4);
        let sent: Vec<_> = steps(&probe)
            .into_iter()
            .filter(|s| *s != "other")
            .collect();
        let ended = if click { "commit" } else { "cancel" };
        assert_eq!(sent.last(), Some(&ended), "{click} {unanswered}: {sent:?}");
        assert!(
            !canvases_of_the_first_are_busy(&h),
            "{click} {unanswered}: the gesture is let go"
        );
    }
}

#[test]
fn a_workspace_without_the_canvas_ends_the_gesture_that_was_running_on_it() {
    // The workspace Pages has no canvas panel: nothing draws the surface, so nothing else takes
    // in what the gesture waits for or holds open.
    // `click`: a guide click whose begin is not answered yet; else a drag, with the begin
    // answered or not.
    for (click, unanswered) in [(true, true), (false, false), (false, true)] {
        let (mut h, probe) = shown("manual-free");
        let tool = if click {
            spork_session::Tool::Guide
        } else {
            spork_session::Tool::Select
        };
        use_tool(&mut h, &probe, tool);
        if click {
            let paper = paper_of(&h);
            let at = at(&h, Point::new(paper.x0 + 200.0, paper.y1 - 10.0));
            press(&mut h, at, Modifiers::NONE);
            h.event(Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            });
            h.step();
        } else {
            let from = centre_of_slot(&h, 0);
            press(&mut h, from, Modifiers::NONE);
            if unanswered {
                h.event(Event::PointerMoved(from + egui::vec2(20.0, 0.0)));
                h.step();
            } else {
                drag_to(&mut h, from + egui::vec2(20.0, 0.0), Modifiers::NONE);
                drag_to(&mut h, from + egui::vec2(40.0, 0.0), Modifiers::NONE);
                h.run_steps(2);
            }
        }
        assert!(steps(&probe).contains(&"begin"), "{:?}", steps(&probe));
        h.state_mut()
            .workspace_of
            .insert(DocId(1), "pages".to_owned());
        h.run_steps(4);
        let sent: Vec<_> = steps(&probe)
            .into_iter()
            .filter(|s| *s != "other")
            .collect();
        let ended = if click { "commit" } else { "cancel" };
        assert_eq!(sent.last(), Some(&ended), "{click} {unanswered}: {sent:?}");
        assert!(
            !canvases_of_the_first_are_busy(&h),
            "{click} {unanswered}: the gesture is let go"
        );
        // The workspace with the canvas comes back: nothing of the old gesture goes on.
        probe.clear();
        h.state_mut()
            .workspace_of
            .insert(DocId(1), "impose".to_owned());
        h.run_steps(4);
        assert!(probe.requests().is_empty(), "{:?}", probe.requests());
    }
}

#[test]
fn a_window_whose_canvas_was_not_drawn_in_its_last_frame_ends_its_gesture() {
    // The same holds for a window of its own whose canvas panel is hidden (another tab of a
    // popout, a closed panel): the frame of that window is what finds out.
    let (mut h, probe) = shown("manual-free");
    let from = centre_of_slot(&h, 0);
    press(&mut h, from, Modifiers::NONE);
    drag_to(&mut h, from + egui::vec2(20.0, 0.0), Modifiers::NONE);
    drag_to(&mut h, from + egui::vec2(40.0, 0.0), Modifiers::NONE);
    h.run_steps(2);
    assert!(steps(&probe).contains(&"begin"), "{:?}", steps(&probe));
    let key = Key::Second {
        doc: DocId(1),
        number: 2,
    };
    let shell = h.state_mut();
    let mut canvas = shell.canvases.remove(&(None, DocId(1))).expect("a canvas");
    canvas.drawn = false;
    shell.canvases.insert((Some(key.clone()), DocId(1)), canvas);
    // The frame of the main window leaves the canvas of another window alone.
    shell.retire_hidden_gestures();
    assert!(!steps(&probe).contains(&"cancel"), "{:?}", probe.requests());
    // The frame of the window it belongs to does not (no frame is run in between: the shell
    // would drop the canvas of a window that is not there).
    shell.scope = Some(key.clone());
    shell.retire_hidden_gestures();
    shell.scope = None;
    let sent = steps(&probe);
    assert_eq!(sent.last(), Some(&"cancel"), "{sent:?}");
    assert!(!shell.canvases[&(Some(key), DocId(1))].gestures.is_active());
}

#[test]
fn a_popout_that_a_workspace_switch_hides_ends_the_gesture_of_its_canvas() {
    // The popouts of the workspace that is shown are the windows the application runs; one of
    // another workspace runs no frame, so its own frame cannot take in what its gesture waits for.
    let (mut h, probe) = shown("manual-free");
    let from = centre_of_slot(&h, 0);
    press(&mut h, from, Modifiers::NONE);
    drag_to(&mut h, from + egui::vec2(20.0, 0.0), Modifiers::NONE);
    drag_to(&mut h, from + egui::vec2(40.0, 0.0), Modifiers::NONE);
    h.run_steps(2);
    assert!(steps(&probe).contains(&"begin"), "{:?}", steps(&probe));
    // The canvas of the drag is the one of a pop-out of the canvas panel in the workspace Pages
    // (the canvas is the main panel of Impose and cannot be popped out there).
    let shell = h.state_mut();
    let workspace = shell
        .workspaces_mut()
        .get_mut("pages")
        .expect("a workspace");
    dock::apply(workspace, DockAction::Popout(PanelId::Canvas));
    let key = Key::Popout {
        workspace: "pages".to_owned(),
        panel: PanelId::Canvas,
    };
    let canvas = shell.canvases.remove(&(None, DocId(1))).expect("a canvas");
    shell.canvases.insert((Some(key.clone()), DocId(1)), canvas);
    // While its workspace is shown, the window is scheduled and runs its own frames.
    shell.workspace_of.insert(DocId(1), "pages".to_owned());
    assert!(shell.plans().iter().any(|plan| plan.key == key));
    assert!(!steps(&probe).contains(&"cancel"), "{:?}", probe.requests());
    // Another workspace is shown: the window is not scheduled any more.
    shell.workspace_of.insert(DocId(1), "impose".to_owned());
    assert!(shell.plans().iter().all(|plan| plan.key != key));
    let sent = steps(&probe);
    assert_eq!(sent.last(), Some(&"cancel"), "{sent:?}");
    // The canvas stays (its workspace still has the window) and is let go.
    let canvas = &shell.canvases[&(Some(key), DocId(1))];
    assert!(!canvas.gestures.is_active() && !canvas.gestures.in_transaction());
}

/// Whether the canvas of the main window for the first document still has a gesture running.
fn canvases_of_the_first_are_busy(h: &Harness<'static, Shell>) -> bool {
    let gestures = &canvas(h).gestures;
    gestures.is_active() || gestures.in_transaction() || !gestures.is_settled()
}

#[test]
fn choosing_from_a_list_that_lies_over_the_sheet_places_nothing() {
    use egui_kittest::kittest::NodeT;
    let (mut h, probe) = shown("manual-free");
    use_tool(&mut h, &probe, spork_session::Tool::Mark);
    let area = canvas(&h).area.expect("the surface was drawn");
    // The list of the sides drops from the header over the sheet.
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Sides")
        .click();
    h.run_steps(3);
    let entry = h
        .query_all_by_role(egui::accesskit::Role::Button)
        .filter_map(|n| n.accesskit_node().raw_bounds())
        .map(|r| Pos2::new(((r.x0 + r.x1) / 2.0) as f32, ((r.y0 + r.y1) / 2.0) as f32))
        .rfind(|p| area.contains(*p) && p.x < 700.0)
        .expect("an entry of the list lies over the sheet");
    probe.clear();
    press(&mut h, entry, Modifiers::NONE);
    release(&mut h, entry, Modifiers::NONE);
    assert!(
        commands(&probe)
            .iter()
            .all(|c| !matches!(c, Command::AddMark { .. })),
        "{:?}",
        probe.requests()
    );
}

#[test]
fn a_measurement_keeps_its_length_when_the_unit_of_the_tool_changes() {
    let (mut h, probe) = shown("manual-free");
    use_tool(&mut h, &probe, spork_session::Tool::Measure);
    edit(
        &mut h,
        canvas::Edit::MeasureUnit(Some(spork_session::Units::Mm)),
    );
    let paper = paper_of(&h);
    // 72 pt are 25.4 mm.
    let from = at(&h, Point::new(paper.x0 + 100.0, paper.y0 + 100.0));
    let to = at(&h, Point::new(paper.x0 + 172.0, paper.y0 + 100.0));
    drag_with(&mut h, from, to, 3, Modifiers::ALT);
    h.run_steps(2);
    assert!(
        h.query_all_by_label_contains("length 25.4 ·")
            .next()
            .is_some(),
        "the reading is 25.4 mm"
    );
    assert!(h.query_all_by_label_contains("(mm)").next().is_some());
    edit(
        &mut h,
        canvas::Edit::MeasureUnit(Some(spork_session::Units::In)),
    );
    // The distance is the same, now said in inches: one inch, not 25.4 of them.
    assert!(
        h.query_all_by_label_contains("length 1 ·").next().is_some(),
        "the reading says one inch"
    );
    assert!(h.query_all_by_label_contains("(in)").next().is_some());
}

// Review of the gestures (PR #20), round 2.

#[test]
fn the_mark_list_offers_only_the_kinds_that_hang_on_a_box() {
    let (mut h, probe) = shown("manual-free");
    use_tool(&mut h, &probe, spork_session::Tool::Mark);
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Mark kind")
        .click();
    h.run_steps(3);
    let listed = |h: &Harness<'static, Shell>, label: &str| h.query_all_by_label(label).count() > 0;
    for kept in [
        "Gripper marks",
        "Centre marks",
        "Colour bar",
        "Text",
        "Shape",
    ] {
        assert!(listed(&h, kept), "{kept} hangs on a box");
    }
    // Their definitions hang on the corners of a slot, on a fold line, on the spine of a
    // signature or count the slots: a click on the sheet cannot give them that.
    for dropped in [
        "Crop marks",
        "Bleed marks",
        "Fold marks",
        "Collating marks",
        "Numbering",
    ] {
        assert!(!listed(&h, dropped), "{dropped} does not hang on a box");
    }
}

#[test]
fn a_kind_that_needs_another_anchor_does_not_become_the_mark_of_the_tool() {
    use spork_session::defaults::Art;
    let (mut h, probe) = shown("manual-free");
    use_tool(&mut h, &probe, spork_session::Tool::Mark);
    for art in [
        Art::Crop,
        Art::Bleed,
        Art::Fold,
        Art::Collating,
        Art::Numbering,
    ] {
        edit(&mut h, canvas::Edit::Mark(art));
        assert_eq!(canvas(&h).view.tools.mark, Art::Registration, "{art:?}");
    }
    let paper = paper_of(&h);
    let click = at(&h, Point::new(paper.x1 - 20.0, paper.y1 - 20.0));
    press(&mut h, click, Modifiers::NONE);
    release(&mut h, click, Modifiers::NONE);
    let mark = added_mark(&probe);
    assert!(
        matches!(
            &mark.def,
            spork_model::marks::MarkDefRef::Library { id } if id.as_str().starts_with("mark.registration")
        ),
        "{:?}",
        mark.def
    );
}

#[test]
fn losing_the_focus_in_a_drag_cancels_the_transaction() {
    let (mut h, probe) = shown("manual-free");
    let from = centre_of_slot(&h, 0);
    press(&mut h, from, Modifiers::NONE);
    drag_to(&mut h, from + egui::vec2(20.0, 0.0), Modifiers::NONE);
    drag_to(&mut h, from + egui::vec2(40.0, 0.0), Modifiers::NONE);
    h.run_steps(2);
    assert!(steps(&probe).contains(&"begin"), "{:?}", steps(&probe));
    // The window loses the focus while the button is down and goes up outside of it: no
    // release reaches the surface.
    h.event(Event::WindowFocused(false));
    h.run_steps(3);
    assert!(steps(&probe).contains(&"cancel"), "{:?}", steps(&probe));
    assert!(!canvas(&h).gestures.is_active());
    // Back in the window the pointer moves with no button held: nothing is dragged.
    h.event(Event::WindowFocused(true));
    h.run_steps(2);
    probe.clear();
    drag_to(&mut h, from + egui::vec2(80.0, 0.0), Modifiers::NONE);
    h.run_steps(2);
    assert!(probe.requests().is_empty(), "{:?}", probe.requests());
}

// --- The revision a gesture names (review of PR #20, round 4) ----------------------------------

/// The revision the first request of the gesture that asks for one names.
fn named_revision(probe: &Probe) -> Option<u64> {
    probe
        .requests()
        .into_iter()
        .find_map(|request| match request {
            Request::BeginTx { if_revision, .. } | Request::Dispatch { if_revision, .. } => {
                if_revision
            }
            _ => None,
        })
}

/// The job is edited somewhere else, in a way that leaves the layout and its sheet alone (the
/// title), and the engine says nothing came out differently. The session is at `revision` then.
pub(super) fn edit_elsewhere(h: &mut Harness<'static, Shell>, probe: &Probe, revision: u64) {
    probe.job_changed(
        DocId(1),
        revision,
        spork_session::Changes {
            meta: true,
            ..spork_session::Changes::default()
        },
    );
    probe.imposed_changed(DocId(1), revision, Vec::new());
    h.run_steps(4);
    probe.clear();
}

#[test]
fn a_drag_after_an_edit_elsewhere_names_the_revision_the_session_is_at() {
    let (mut h, probe) = shown("manual-free");
    let from = centre_of_slot(&h, 0);
    drag(&mut h, from, from + egui::vec2(40.0, 0.0), 3);
    let before = named_revision(&probe).expect("the begin names the revision it was made from");
    probe.clear();
    edit_elsewhere(&mut h, &probe, before + 1);
    drag(&mut h, from, from + egui::vec2(40.0, 0.0), 3);
    assert_eq!(
        named_revision(&probe),
        Some(before + 1),
        "a revision behind the session is refused as stale: {:?}",
        probe.requests()
    );
}

#[test]
fn a_click_with_the_mark_tool_after_an_edit_elsewhere_names_the_revision_the_session_is_at() {
    let (mut h, probe) = shown("manual-free");
    use_tool(&mut h, &probe, spork_session::Tool::Mark);
    let paper = paper_of(&h);
    let click = at(&h, Point::new(paper.x1 - 20.0, paper.y1 - 20.0));
    press(&mut h, click, Modifiers::NONE);
    release(&mut h, click, Modifiers::NONE);
    let before = named_revision(&probe).expect("the dispatch names the revision");
    probe.clear();
    edit_elsewhere(&mut h, &probe, before + 1);
    press(&mut h, click, Modifiers::NONE);
    release(&mut h, click, Modifiers::NONE);
    assert_eq!(
        named_revision(&probe),
        Some(before + 1),
        "{:?}",
        probe.requests()
    );
}

// --- A gesture belongs to the sheet it started on (review of PR #20, round 5) ------------------

/// The recording of `manual-free` with a second manual layout that looks the same: its slices
/// are those of the first with the other id.
fn with_second_layout() -> (Recording, spork_model::LayoutId) {
    use spork_session::Exchange;
    let second = spork_model::LayoutId(uuid::Uuid::from_u128(0x65));
    let mut rec = recording_with_layout("manual-free");
    let copies: Vec<Exchange> = rec
        .exchanges
        .iter()
        .filter_map(|e| {
            let mut copy = e.clone();
            match (&mut copy.request, &mut copy.result) {
                (
                    Request::GetSlice {
                        slice: Slice::Layout { id },
                        ..
                    },
                    Ok(Response::Slice {
                        data: SliceData::Layout { layout },
                        ..
                    }),
                ) => {
                    *id = second;
                    layout.id = second;
                }
                (
                    Request::GetSlice {
                        slice: Slice::Sheet { layout: id, .. },
                        ..
                    },
                    Ok(Response::Slice {
                        data: SliceData::Sheet { sheet, .. },
                        ..
                    }),
                ) => {
                    *id = second;
                    sheet.id.layout = second;
                }
                _ => return None,
            }
            Some(copy)
        })
        .collect();
    assert_eq!(copies.len(), 2, "the layout and its sheet");
    rec.exchanges.extend(copies);
    (rec, second)
}

/// The session says another layout (or sheet) is shown.
fn show_instead(
    h: &mut Harness<'static, Shell>,
    probe: &Probe,
    layout: Option<spork_model::LayoutId>,
    sheet: u32,
) {
    let mut view = h
        .state()
        .connection
        .state()
        .view(DocId(1))
        .expect("a view")
        .clone();
    if layout.is_some() {
        view.active_layout = layout;
    }
    view.active_sheet = sheet;
    probe.view_changed(DocId(1), view);
    h.run_steps(4);
}

/// A slot of the first layout is held and dragged; returns where it is held.
fn hold_a_slot(h: &mut Harness<'static, Shell>) -> Pos2 {
    let from = centre_of_slot(h, 0);
    press(h, from, Modifiers::NONE);
    drag_to(h, from + egui::vec2(20.0, 0.0), Modifiers::NONE);
    drag_to(h, from + egui::vec2(40.0, 0.0), Modifiers::NONE);
    h.run_steps(2);
    from
}

#[test]
fn a_held_slot_is_let_go_when_the_window_shows_another_layout() {
    let (rec, second) = with_second_layout();
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    h.run_steps(8);
    probe.clear();
    let first = canvas(&h).scenes.all().len();
    assert!(first > 0);
    let from = hold_a_slot(&mut h);
    assert!(steps(&probe).contains(&"begin"), "{:?}", steps(&probe));
    // PageDown across the border of two layouts, with the button still down.
    show_instead(&mut h, &probe, Some(second), 0);
    probe.clear();
    h.run_steps(3);
    assert!(!canvas(&h).gestures.is_active());
    // What was sent from the moment the other layout was shown: the transaction ends, and
    // nothing of the first layout's slots is written into the second.
    let after = steps(&probe);
    assert!(!after.contains(&"dispatch"), "{:?}", probe.requests());
    assert!(!after.contains(&"commit"), "{:?}", probe.requests());
    drag_to(&mut h, from + egui::vec2(60.0, 0.0), Modifiers::NONE);
    release(&mut h, from + egui::vec2(60.0, 0.0), Modifiers::NONE);
    let requests = probe.requests();
    assert!(
        requests.iter().all(|r| match r {
            Request::Dispatch { command, .. } =>
                !format!("{command:?}").contains(&format!("{second:?}")),
            Request::CommitTx { .. } => false,
            _ => true,
        }),
        "{requests:?}"
    );
}

#[test]
fn a_held_slot_is_let_go_when_the_other_sheet_is_not_there_yet() {
    let (mut h, probe) = shown("manual-free");
    hold_a_slot(&mut h);
    assert!(steps(&probe).contains(&"begin"), "{:?}", steps(&probe));
    // The next sheet is asked for but has not come: the surface shows no sheet at all.
    show_instead(&mut h, &probe, None, 1);
    assert!(steps(&probe).contains(&"cancel"), "{:?}", steps(&probe));
    assert!(!canvas(&h).gestures.is_active());
}

// --- What is not drawn is not touched, and only the primary button ends a gesture (round 6) ----

/// `manual-free` with a vertical guide through the middle of the first slot.
pub(super) fn with_guide_through_the_first_slot() -> Recording {
    let mut rec = recording_with_layout("manual-free");
    let layout = rec
        .exchanges
        .iter_mut()
        .find_map(|e| match (&e.request, &mut e.result) {
            (
                Request::GetSlice {
                    slice: Slice::Layout { .. },
                    ..
                },
                Ok(Response::Slice {
                    data: SliceData::Layout { layout },
                    ..
                }),
            ) => Some(layout),
            _ => None,
        })
        .expect("the layout slice");
    let slot = match &layout.generator {
        spork_model::layout::Generator::Manual { slots } => slots[0].trim_rect,
        other => panic!("{other:?}"),
    };
    layout.guides = vec![spork_model::layout::Guide {
        orientation: spork_model::layout::GuideOrientation::Vertical,
        position: spork_geom::Length::pt((slot.x0.to_pt() + slot.x1.to_pt()) / 2.0),
        locked: false,
    }];
    rec
}

#[test]
fn a_guide_that_is_hidden_does_not_take_the_drag_from_the_slot_under_it() {
    let (mut h, probe) = rig_on(
        with_guide_through_the_first_slot(),
        Lang::En,
        Settings::default(),
    );
    h.run_steps(8);
    probe.clear();
    assert!(
        canvas(&h)
            .view
            .overlays
            .contains(canvas::window::Overlay::Guides),
        "the guides are drawn to begin with"
    );
    let from = centre_of_slot(&h, 0);
    drag(&mut h, from, from + egui::vec2(0.0, 30.0), 3);
    assert_eq!(
        label_of_begin(&probe),
        Some(Label::new("history-guide")),
        "a guide that is drawn is what the press takes: {:?}",
        steps(&probe)
    );
    probe.clear();
    h.state_mut()
        .canvases
        .get_mut(&(None, DocId(1)))
        .expect("a canvas")
        .view
        .overlays
        .set(canvas::window::Overlay::Guides, false);
    h.run_steps(2);
    probe.clear();
    drag(&mut h, from, from + egui::vec2(0.0, 30.0), 3);
    assert_eq!(
        label_of_begin(&probe),
        Some(Label::new("history-move-slots")),
        "a guide that is not drawn leaves the slot to the press: {:?}",
        steps(&probe)
    );
}

#[test]
fn the_middle_button_going_up_under_a_drag_does_not_end_it() {
    let (mut h, probe) = shown("manual-free");
    let from = centre_of_slot(&h, 0);
    press(&mut h, from, Modifiers::NONE);
    drag_to(&mut h, from + egui::vec2(20.0, 0.0), Modifiers::NONE);
    drag_to(&mut h, from + egui::vec2(40.0, 0.0), Modifiers::NONE);
    h.run_steps(2);
    assert!(steps(&probe).contains(&"begin"), "{:?}", steps(&probe));
    // The middle button pans; it goes down and up while the primary one is still held.
    let here = from + egui::vec2(40.0, 0.0);
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: here,
            button: PointerButton::Middle,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(2);
    assert!(
        !steps(&probe).contains(&"commit"),
        "the drag goes on: {:?}",
        steps(&probe)
    );
    assert!(canvas(&h).gestures.is_active());
    // The drag still follows the pointer and ends with the primary button.
    drag_to(&mut h, from + egui::vec2(60.0, 0.0), Modifiers::NONE);
    release(&mut h, from + egui::vec2(60.0, 0.0), Modifiers::NONE);
    assert_eq!(steps(&probe).last(), Some(&"commit"), "{:?}", steps(&probe));
    assert_eq!(steps(&probe).iter().filter(|s| **s == "commit").count(), 1);
}

// --- The ruler origin (M11f2b) -------------------------------------------------------------

/// `files.md` 15.1: `dy` of a measurement grows in the direction of the y axis of the origin.
#[test]
fn a_measurement_grows_in_the_direction_of_the_y_axis_of_the_ruler_origin() {
    for (corner, screen_down, positive) in [
        (RulerCorner::TopLeft, true, true),
        (RulerCorner::TopLeft, false, false),
        (RulerCorner::BottomLeft, false, true),
        (RulerCorner::BottomLeft, true, false),
    ] {
        let settings = Settings {
            ruler_origin: RulerOrigin {
                area: RulerBox::Sheet,
                corner,
            },
            ..Settings::default()
        };
        let (mut h, probe) = rig_on(recording_with_layout("manual-free"), Lang::En, settings);
        h.run_steps(8);
        use_tool(&mut h, &probe, spork_session::Tool::Measure);
        let paper = paper_of(&h);
        // Sheet space has y upwards: less y is further down on the screen.
        let step = if screen_down { -1.0 } else { 1.0 } * 2.834_645_67 * 40.0;
        let start = Point::new(paper.x0 + 100.0, paper.y0 + 250.0);
        let from = at(&h, start);
        let to = at(&h, Point::new(start.x, start.y + step));
        drag(&mut h, from, to, 3);
        let measure = h.state().canvas.measure.expect("a measurement");
        assert_eq!(measure.dy > 0.0, positive, "{corner:?} {measure:?}");
        assert!((measure.dy.abs() - 40.0).abs() < 5.0, "{measure:?}");
    }
}
