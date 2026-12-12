// SPDX-License-Identifier: GPL-3.0-or-later

//! The dimensions over the sheet in the shell (spec `canvas.md` 15, test 10): a double click on a
//! label opens the field, a typed sum goes out as one step, and what has no command cannot be
//! typed into.

use egui::{Event, Key, Modifiers, PointerButton, Pos2, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spork_canvas::dimension::{Edge, Kind};
use spork_i18n::Lang;
use spork_model::layout::GuideOrientation;
use spork_session::{Command, DocId, Label, Request, Settings, Slice};

use super::gesture_tests::edit_elsewhere;
use super::settings_tests::{Probe, rig_on};
use super::tests::recording_with_layout;
use super::*;

fn shown(name: &str) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on(recording_with_layout(name), Lang::En, Settings::default());
    h.run_steps(8);
    probe.clear();
    (h, probe)
}

fn canvas<'a>(h: &'a Harness<'static, Shell>) -> &'a Canvas {
    h.state().canvases.get(&(None, DocId(1))).expect("a canvas")
}

/// The labels the last frame placed.
pub(super) fn labels(h: &Harness<'static, Shell>) -> Vec<canvas::dimensions::Label> {
    canvas(h).dimensions.labels().to_vec()
}

/// The first label that satisfies `want`.
pub(super) fn find(
    h: &Harness<'static, Shell>,
    want: impl Fn(&canvas::dimensions::Label) -> bool,
) -> canvas::dimensions::Label {
    labels(h)
        .into_iter()
        .find(|l| want(l))
        .unwrap_or_else(|| panic!("no such label in {:?}", labels(h)))
}

/// Both clicks of a double click in one frame, which the toolkit counts as one.
pub(super) fn double_click(h: &mut Harness<'static, Shell>, pos: Pos2) {
    h.event(Event::PointerMoved(pos));
    h.step();
    for pressed in [true, false, true, false] {
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    h.run_steps(3);
}

pub(super) fn gutter_across(l: &canvas::dimensions::Label, h: &Harness<'static, Shell>) -> bool {
    let Kind::Gutter(i) = l.dimension.kind else {
        return false;
    };
    canvas(h)
        .scenes
        .scene(l.side)
        .is_some_and(|s| s.gutters[i].orientation == GuideOrientation::Vertical)
}

fn type_in(h: &mut Harness<'static, Shell>, field: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, field).focus();
    h.run();
    h.get_by_role_and_label(Role::TextInput, field)
        .type_text(text);
    h.run();
}

fn dispatches(probe: &Probe) -> Vec<Command> {
    probe
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::Dispatch { command, .. } => Some(command),
            _ => None,
        })
        .collect()
}

#[test]
fn a_sum_typed_into_a_gutter_goes_out_as_one_step() {
    let (mut h, probe) = shown("cards-step-repeat");
    let gutter = find(&h, |l| {
        matches!(l.dimension.kind, Kind::Gutter(_)) && gutter_across(l, &h)
    });
    assert!(gutter.dimension.editable);
    double_click(&mut h, gutter.rect.center());
    assert!(canvas(&h).dimensions.is_editing(), "{:?}", labels(&h));
    // The double click on a label is no gesture of the sheet.
    assert!(probe.requests().is_empty(), "{:?}", probe.requests());
    type_in(&mut h, "Gutter", "4mm+1");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(!canvas(&h).dimensions.is_editing());

    let requests = probe.requests();
    let kinds: Vec<&str> = requests
        .iter()
        .map(|r| match r {
            Request::BeginTx { .. } => "begin",
            Request::Dispatch { .. } => "dispatch",
            Request::CommitTx { .. } => "commit",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["begin", "dispatch", "commit"], "{requests:?}");
    let revision = match &requests[0] {
        Request::BeginTx {
            label, if_revision, ..
        } => {
            assert_eq!(label, &Some(Label::new("history-drag-gutter")));
            *if_revision
        }
        other => panic!("{other:?}"),
    };
    assert!(revision.is_some());
    // The command that follows holds on to the same sheet.
    let Request::Dispatch { if_revision, .. } = &requests[1] else {
        panic!("{requests:?}");
    };
    assert_eq!(*if_revision, revision);
    let Command::SetProperty { path, value } = &dispatches(&probe)[0] else {
        panic!("{:?}", dispatches(&probe));
    };
    assert_eq!(path.pointer, "/generator/spacing/h");
    let pt = serde_json::from_value::<spork_geom::Length>(value.clone())
        .expect("a length")
        .to_pt();
    assert!(
        (pt - spork_geom::Unit::Mm.to_pt(5.0)).abs() < 1e-6,
        "{value}"
    );
}

#[test]
fn leaving_the_field_confirms_the_value() {
    let (mut h, probe) = shown("cards-step-repeat");
    let gutter = find(&h, |l| {
        matches!(l.dimension.kind, Kind::Gutter(_)) && gutter_across(l, &h)
    });
    double_click(&mut h, gutter.rect.center());
    type_in(&mut h, "Gutter", "3");
    h.key_press(Key::Tab);
    h.run_steps(3);
    assert!(!canvas(&h).dimensions.is_editing());
    let commands = dispatches(&probe);
    assert_eq!(commands.len(), 1, "{commands:?}");
    let Command::SetProperty { path, .. } = &commands[0] else {
        panic!("{commands:?}");
    };
    assert_eq!(path.pointer, "/generator/spacing/h");
}

#[test]
fn a_draft_that_was_not_changed_sends_nothing() {
    let (mut h, probe) = shown("cards-step-repeat");
    let gutter = find(&h, |l| matches!(l.dimension.kind, Kind::Gutter(_)));
    double_click(&mut h, gutter.rect.center());
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(!canvas(&h).dimensions.is_editing());
    assert!(probe.requests().is_empty(), "{:?}", probe.requests());
}

#[test]
fn escape_throws_the_draft_away_and_sends_nothing() {
    let (mut h, probe) = shown("cards-step-repeat");
    let gutter = find(&h, |l| matches!(l.dimension.kind, Kind::Gutter(_)));
    double_click(&mut h, gutter.rect.center());
    assert!(canvas(&h).dimensions.is_editing());
    type_in(&mut h, "Gutter", "9");
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(!canvas(&h).dimensions.is_editing());
    assert!(probe.requests().is_empty(), "{:?}", probe.requests());
}

#[test]
fn a_value_that_cannot_be_used_stays_as_a_draft_with_its_message() {
    let (mut h, probe) = shown("cards-step-repeat");
    let gutter = find(&h, |l| matches!(l.dimension.kind, Kind::Gutter(_)));
    double_click(&mut h, gutter.rect.center());
    type_in(&mut h, "Gutter", "-3");
    h.key_press(Key::Enter);
    h.run_steps(3);
    // Still open, the text unchanged, the reason under it; nothing was sent.
    assert!(canvas(&h).dimensions.is_editing());
    assert_eq!(
        h.get_by_role_and_label(Role::TextInput, "Gutter")
            .value()
            .as_deref(),
        Some("-3")
    );
    assert!(
        h.query_by_label("Value outside the allowed range")
            .is_some(),
        "no message"
    );
    assert!(probe.requests().is_empty(), "{:?}", probe.requests());
    // Unreadable text is refused the same way.
    h.get_by_role_and_label(Role::TextInput, "Gutter").focus();
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Gutter")
        .type_text("abc");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(canvas(&h).dimensions.is_editing());
    assert!(probe.requests().is_empty(), "{:?}", probe.requests());
    // Esc ends it.
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(!canvas(&h).dimensions.is_editing());
}

#[test]
fn a_gutter_without_a_command_has_no_field() {
    // Free montage has no spacing field: its gutters are measured but cannot be typed into.
    let (mut h, probe) = shown("manual-free");
    let fixed = labels(&h)
        .into_iter()
        .find(|l| matches!(l.dimension.kind, Kind::Gutter(_)));
    let Some(fixed) = fixed else {
        panic!("the recording has no gutter: {:?}", labels(&h));
    };
    assert!(!fixed.dimension.editable);
    double_click(&mut h, fixed.rect.center());
    assert!(!canvas(&h).dimensions.is_editing());
    assert!(probe.requests().is_empty(), "{:?}", probe.requests());
}

#[test]
fn a_margin_of_a_block_that_cannot_move_is_not_editable() {
    // A ganged form is built by the engine: the block does not move by a typed margin.
    let (mut h, probe) = shown("gang-mixed");
    let margin = labels(&h)
        .into_iter()
        .find(|l| matches!(l.dimension.kind, Kind::Margin(_)));
    let Some(margin) = margin else {
        panic!("the recording shows no margin: {:?}", labels(&h));
    };
    assert!(!margin.dimension.editable);
    double_click(&mut h, margin.rect.center());
    assert!(!canvas(&h).dimensions.is_editing());
    assert!(probe.requests().is_empty(), "{:?}", probe.requests());
}

#[test]
fn a_margin_of_a_grid_can_be_typed_into() {
    let (mut h, probe) = shown("cards-step-repeat");
    let margin = find(&h, |l| l.dimension.kind == Kind::Margin(Edge::Left));
    assert!(margin.dimension.editable);
    double_click(&mut h, margin.rect.center());
    assert!(canvas(&h).dimensions.is_editing());
    type_in(&mut h, "Left margin", "20");
    h.key_press(Key::Enter);
    h.run_steps(3);
    let commands = dispatches(&probe);
    assert_eq!(commands.len(), 1, "{commands:?}");
    let Command::SetProperty { path, .. } = &commands[0] else {
        panic!("{commands:?}");
    };
    assert_eq!(path.pointer, "/alignment");
}

#[test]
fn the_switch_of_the_overlay_hides_the_labels() {
    let (mut h, _probe) = shown("cards-step-repeat");
    assert!(!labels(&h).is_empty());
    h.state_mut()
        .canvases
        .get_mut(&(None, DocId(1)))
        .expect("a canvas")
        .view
        .overlays
        .set(canvas::Overlay::Dimensions, false);
    h.run_steps(2);
    assert!(labels(&h).is_empty());
}

#[test]
fn a_dimension_asked_for_by_a_menu_opens_even_when_its_label_was_left_out_for_room() {
    let (mut h, _probe) = shown("cards-step-repeat");
    // Zoomed far out the labels crowd each other and only some of them are placed.
    {
        let canvas = h
            .state_mut()
            .canvases
            .get_mut(&(None, DocId(1)))
            .expect("a canvas");
        canvas.viewport.as_mut().expect("a viewport").zoom *= 0.2;
    }
    h.run_steps(3);
    let side = spork_geom::Side::Front;
    let gutters = canvas(&h)
        .scenes
        .scene(side)
        .expect("a scene")
        .gutters
        .len();
    let kept = labels(&h);
    let left_out: Vec<Kind> = (0..gutters)
        .map(Kind::Gutter)
        .filter(|kind| !kept.iter().any(|l| l.dimension.kind == *kind))
        .collect();
    assert!(
        !left_out.is_empty(),
        "the zoom leaves some labels out: {kept:?}"
    );
    for kind in left_out {
        h.state_mut()
            .canvases
            .get_mut(&(None, DocId(1)))
            .expect("a canvas")
            .dimensions
            .open(side, kind);
        h.run_steps(2);
        assert_eq!(
            canvas(&h).dimensions.editing(),
            Some((side, kind)),
            "the field of a dimension that a menu asked for opens"
        );
        // Close it again for the next one.
        h.key_press(Key::Escape);
        h.run_steps(2);
        assert!(!canvas(&h).dimensions.is_editing());
    }
}

#[test]
fn a_slot_size_of_zero_stays_as_a_draft_with_its_message() {
    // A slot cannot have no size: `command` refuses it. The field must not close on it and
    // leave only a failure behind, as it does not for a negative value.
    let (mut h, probe) = shown("cards-step-repeat");
    let item = menu_tests::slot_item(&h, 0);
    menu_tests::select(&mut h, &probe, vec![item]);
    let width = find(&h, |l| matches!(l.dimension.kind, Kind::Width(_)));
    assert!(width.dimension.editable, "{width:?}");
    double_click(&mut h, width.rect.center());
    assert!(canvas(&h).dimensions.is_editing());
    type_in(&mut h, "Width of the slot", "0");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(
        canvas(&h).dimensions.is_editing(),
        "the draft was thrown away"
    );
    assert_eq!(
        h.get_by_role_and_label(Role::TextInput, "Width of the slot")
            .value()
            .as_deref(),
        Some("0")
    );
    assert!(
        h.query_by_label("Value outside the allowed range")
            .is_some(),
        "no message"
    );
    assert!(probe.requests().is_empty(), "{:?}", probe.requests());
    // Esc ends it.
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(!canvas(&h).dimensions.is_editing());
}

fn layout_revision(h: &Harness<'static, Shell>, layout: spork_model::LayoutId) -> u64 {
    h.state()
        .connection
        .state()
        .store_of(DocId(1))
        .and_then(|store| store.get(&Slice::Layout { id: layout }))
        .map(|entry| entry.revision)
        .expect("the layout slice")
}

/// The session answers the slices of `layout` and of its sheet again, one revision later, with
/// the data they had: another window changed the layout and the shell read it again.
fn read_again(h: &mut Harness<'static, Shell>, layout: spork_model::LayoutId) {
    let store = h.state_mut().connection.state_mut().store(DocId(1));
    let again: Vec<_> = store
        .entries()
        .iter()
        .filter(|e| match &e.slice {
            Slice::Layout { id } => *id == layout,
            Slice::Sheet { layout: id, .. } => *id == layout,
            _ => false,
        })
        .filter_map(|e| Some((e.slice.clone(), e.revision + 1, e.data.clone()?)))
        .collect();
    assert_eq!(again.len(), 2, "the layout and its sheet");
    for (slice, revision, data) in again {
        store.apply(&slice, Ok((revision, data)));
    }
    h.run_steps(3);
}

/// A gutter of `cards-step-repeat` with a draft typed into it.
fn drafted() -> (Harness<'static, Shell>, Probe, spork_model::LayoutId) {
    let (mut h, probe) = shown("cards-step-repeat");
    let layout = h
        .state()
        .connection
        .state()
        .view(DocId(1))
        .and_then(|view| view.active_layout)
        .expect("a layout is shown");
    let gutter = find(&h, |l| {
        matches!(l.dimension.kind, Kind::Gutter(_)) && gutter_across(l, &h)
    });
    double_click(&mut h, gutter.rect.center());
    assert!(canvas(&h).dimensions.is_editing(), "{:?}", labels(&h));
    type_in(&mut h, "Gutter", "4mm");
    (h, probe, layout)
}

#[test]
fn a_draft_does_not_outlive_a_change_of_the_layout_it_was_typed_on() {
    let (mut h, probe, layout) = drafted();
    let before = layout_revision(&h, layout);
    // Another window changes the layout while the field is open.
    read_again(&mut h, layout);
    assert_eq!(
        layout_revision(&h, layout),
        before + 1,
        "the change arrived"
    );
    probe.clear();
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(
        dispatches(&probe).is_empty(),
        "the draft was sent against the changed layout: {:?}",
        probe.requests()
    );
    assert!(!canvas(&h).dimensions.is_editing());
}

#[test]
fn a_change_elsewhere_leaves_the_draft_and_its_value_goes_out() {
    let (mut h, probe, layout) = drafted();
    let before = layout_revision(&h, layout);
    // The title changes: the layout and its sheet are as they were.
    edit_elsewhere(&mut h, &probe, before + 1);
    assert_eq!(
        layout_revision(&h, layout),
        before,
        "the layout was not read again"
    );
    assert!(canvas(&h).dimensions.is_editing());
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(!dispatches(&probe).is_empty(), "{:?}", probe.requests());
}
