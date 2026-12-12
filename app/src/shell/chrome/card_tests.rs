// SPDX-License-Identifier: GPL-3.0-or-later

//! The hover card in the shell (spec `canvas.md` 15, test 13): it comes up after half a second
//! of rest over a slot or a mark, goes when the pointer moves, a key goes down or a gesture
//! starts, and stays with `Alt`. What its lines say is tested with the builders in
//! `canvas::card`.

use egui::{Event, Key, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use spork_canvas::hit::{self, HitOptions, ItemId};
use spork_geom::Side;
use spork_i18n::Lang;
use spork_session::{DocId, Settings, Tool};

use super::gesture_tests::with_guide_through_the_first_slot;
use super::settings_tests::{Probe, rig_on};
use super::tests::recording_with_layout;
use super::*;
use crate::canvas::card::LineKind;

fn shown(name: &str) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on(recording_with_layout(name), Lang::En, Settings::default());
    h.run_steps(8);
    probe.clear();
    (h, probe)
}

fn canvas<'a>(h: &'a Harness<'static, Shell>) -> &'a Canvas {
    h.state().canvases.get(&(None, DocId(1))).expect("a canvas")
}

fn on_screen(h: &Harness<'static, Shell>, p: spork_geom::Point) -> Pos2 {
    let canvas = canvas(h);
    let area = canvas.area.expect("the surface was drawn");
    let s = canvas.viewport.expect("a viewport").to_screen(p);
    Pos2::new(area.min.x + s.x as f32, area.min.y + s.y as f32)
}

fn centre_of_slot(h: &Harness<'static, Shell>, index: usize) -> Pos2 {
    let scene = canvas(h).scenes.scene(Side::Front).expect("the front");
    on_screen(h, scene.slots[index].trim.center())
}

fn card<'a>(h: &'a Harness<'static, Shell>) -> &'a canvas::card::State {
    &canvas(h).card
}

/// One frame with the pointer at `pos`. A frame of the harness lasts a quarter of a second.
fn move_to(h: &mut Harness<'static, Shell>, pos: Pos2) {
    h.event(Event::PointerMoved(pos));
    h.step();
}

/// One frame in which the modifier keys change to `modifiers` and stay so.
fn hold(h: &mut Harness<'static, Shell>, modifiers: Modifiers) {
    h.event(Event::ModifiersChanged(modifiers));
    h.step();
}

fn button(h: &mut Harness<'static, Shell>, pos: Pos2, pressed: bool) {
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

fn use_tool(h: &mut Harness<'static, Shell>, probe: &Probe, tool: Tool) {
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

#[test]
fn the_card_comes_up_after_half_a_second_of_rest_over_a_slot() {
    let (mut h, _probe) = shown("booklet-saddle-16");
    let at = centre_of_slot(&h, 0);
    move_to(&mut h, at);
    assert!(!card(&h).is_shown());
    h.step();
    assert!(!card(&h).is_shown(), "after a quarter of a second");
    h.step();
    assert!(card(&h).is_shown(), "after half a second");
    let lines = card(&h).lines();
    assert_eq!(lines[0].kind, LineKind::Slot, "{lines:?}");
    assert!(lines.iter().any(|l| l.kind == LineKind::Rotation));
}

#[test]
fn it_goes_when_the_pointer_moves_on_and_comes_back_after_a_rest() {
    let (mut h, _probe) = shown("booklet-saddle-16");
    let at = centre_of_slot(&h, 0);
    move_to(&mut h, at);
    h.run_steps(2);
    assert!(card(&h).is_shown());
    // A small move stays a rest.
    move_to(&mut h, at + egui::vec2(2.0, 1.0));
    assert!(card(&h).is_shown());
    move_to(&mut h, at + egui::vec2(30.0, 10.0));
    assert!(!card(&h).is_shown());
    h.step();
    assert!(!card(&h).is_shown());
    h.step();
    assert!(card(&h).is_shown(), "a rest brings it back");
}

#[test]
fn a_key_takes_it_away_until_the_pointer_moves() {
    let (mut h, _probe) = shown("booklet-saddle-16");
    let at = centre_of_slot(&h, 0);
    move_to(&mut h, at);
    h.run_steps(2);
    assert!(card(&h).is_shown());
    h.key_press(Key::F20);
    h.run_steps(6);
    assert!(
        !card(&h).is_shown(),
        "it stays away while the pointer rests"
    );
    move_to(&mut h, at + egui::vec2(20.0, 0.0));
    h.run_steps(2);
    assert!(card(&h).is_shown());
}

#[test]
fn a_gesture_has_no_card() {
    let (mut h, _probe) = shown("booklet-saddle-16");
    let at = centre_of_slot(&h, 0);
    move_to(&mut h, at);
    h.run_steps(2);
    assert!(card(&h).is_shown());
    button(&mut h, at, true);
    assert!(!card(&h).is_shown(), "a press takes it away");
    // Dragging and resting while the button is down shows none.
    let to = at + egui::vec2(40.0, 0.0);
    move_to(&mut h, to);
    h.run_steps(6);
    assert!(!card(&h).is_shown(), "during the gesture");
    button(&mut h, to, false);
    assert!(!card(&h).is_shown());
    h.run_steps(3);
    assert!(card(&h).is_shown(), "after it the pointer rests again");
}

#[test]
fn alt_holds_it_where_it_is() {
    let (mut h, _probe) = shown("booklet-saddle-16");
    let at = centre_of_slot(&h, 0);
    move_to(&mut h, at);
    h.run_steps(2);
    assert!(card(&h).is_shown());
    hold(&mut h, Modifiers::ALT);
    move_to(&mut h, at + egui::vec2(60.0, 0.0));
    h.run_steps(4);
    assert!(card(&h).is_shown(), "it stays while Alt is held");
    hold(&mut h, Modifiers::NONE);
    assert!(!card(&h).is_shown(), "and goes when Alt is let go");
}

#[test]
fn tools_that_do_not_select_show_none() {
    let (mut h, probe) = shown("booklet-saddle-16");
    use_tool(&mut h, &probe, Tool::Hand);
    let at = centre_of_slot(&h, 0);
    move_to(&mut h, at);
    h.run_steps(6);
    assert!(!card(&h).is_shown());
    use_tool(&mut h, &probe, Tool::Assign);
    move_to(&mut h, at + egui::vec2(5.0, 5.0));
    h.run_steps(2);
    assert!(card(&h).is_shown(), "the tool Assign has the card");
}

#[test]
fn a_dimension_label_has_no_card_under_it() {
    let (mut h, _probe) = shown("cards-step-repeat");
    let label = canvas(&h)
        .dimensions
        .labels()
        .first()
        .cloned()
        .expect("a label");
    move_to(&mut h, label.rect.center());
    h.run_steps(6);
    assert!(!card(&h).is_shown());
}

#[test]
fn a_mark_has_a_short_card() {
    let (mut h, _probe) = shown("marks-custom");
    let zoom = canvas(&h).viewport.expect("a viewport").zoom;
    let at = {
        let scene = canvas(&h).scenes.scene(Side::Front).expect("the front");
        scene
            .marks
            .iter()
            .filter_map(|m| {
                let centre = m.bounds.center();
                (hit::hit(scene, centre, &HitOptions::at_zoom(zoom)) == Some(ItemId::Mark(m.index)))
                    .then(|| on_screen(&h, centre))
            })
            .find(|p| !canvas(&h).dimensions.covers(*p))
            .expect("a mark that the pointer can reach")
    };
    move_to(&mut h, at);
    h.run_steps(2);
    assert!(card(&h).is_shown());
    assert_eq!(
        card(&h).lines()[0].kind,
        LineKind::Mark,
        "{:?}",
        card(&h).lines()
    );
}

fn hide(h: &mut Harness<'static, Shell>, overlay: canvas::window::Overlay) {
    h.state_mut()
        .canvases
        .get_mut(&(None, DocId(1)))
        .expect("a canvas")
        .view
        .overlays
        .set(overlay, false);
    h.run_steps(2);
}

#[test]
fn a_mark_that_is_not_drawn_has_no_card() {
    let (mut h, _probe) = shown("marks-custom");
    let zoom = canvas(&h).viewport.expect("a viewport").zoom;
    let (at, index) = {
        let scene = canvas(&h).scenes.scene(Side::Front).expect("the front");
        scene
            .marks
            .iter()
            .filter_map(|m| {
                let centre = m.bounds.center();
                (hit::hit(scene, centre, &HitOptions::at_zoom(zoom)) == Some(ItemId::Mark(m.index)))
                    .then(|| (on_screen(&h, centre), m.index))
            })
            .find(|(p, _)| !canvas(&h).dimensions.covers(*p))
            .expect("a mark that the pointer can reach")
    };
    hide(&mut h, canvas::window::Overlay::Marks);
    move_to(&mut h, at);
    h.run_steps(4);
    assert!(
        !card(&h).lines().iter().any(|l| l.kind == LineKind::Mark),
        "mark {index} is not drawn, so it has no card: {:?}",
        card(&h).lines()
    );
}

#[test]
fn a_guide_that_is_not_drawn_leaves_the_card_to_the_slot_under_it() {
    let (mut h, _probe) = rig_on(
        with_guide_through_the_first_slot(),
        Lang::En,
        Settings::default(),
    );
    h.run_steps(8);
    let at = centre_of_slot(&h, 0);
    move_to(&mut h, at);
    h.run_steps(4);
    assert!(
        !card(&h).is_shown(),
        "a guide that is drawn is what the pointer is on, and a guide has no card"
    );
    hide(&mut h, canvas::window::Overlay::Guides);
    move_to(&mut h, at + egui::vec2(1.0, 1.0));
    h.run_steps(4);
    assert!(card(&h).is_shown());
    assert_eq!(
        card(&h).lines()[0].kind,
        LineKind::Slot,
        "{:?}",
        card(&h).lines()
    );
}
