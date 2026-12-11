// SPDX-License-Identifier: GPL-3.0-or-later

//! The number field in a window: what a person types, presses and drags becomes events.

use egui::{Key, Modifiers, Role, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spork_geom::{Length, Unit};
use spork_i18n::Lang;

use super::number::{DragPhase, Event, NumberField, NumberKind, Value};
use super::row::{Ctx, Origin, Row};
use crate::texts::Texts;

struct Probe {
    kind: NumberKind,
    value: Option<Value>,
    lang: Lang,
    read_only: bool,
    origin: Origin,
    log: Vec<Event>,
}

fn mm(value: f64) -> Value {
    Value::Length(Length::mm(value))
}

fn probe(kind: NumberKind, value: Option<Value>, lang: Lang) -> Harness<'static, Probe> {
    let state = Probe {
        kind,
        value,
        lang,
        read_only: false,
        origin: Origin::None,
        log: Vec::new(),
    };
    let mut h = Harness::builder()
        .with_size(vec2(420.0, 120.0))
        .with_context_setup(crate::design::fonts::install)
        .build_ui_state(
            |ui, p: &mut Probe| {
                let texts = Texts::new(p.lang);
                let ctx = Ctx::new(&texts);
                let row = Row {
                    label: if p.lang == Lang::De {
                        "Breite"
                    } else {
                        "Width"
                    },
                    origin: p.origin,
                    ..Row::default()
                };
                let field = NumberField::new("width", p.kind, p.value).read_only(p.read_only);
                if let Some(event) = field.show(ui, &ctx, &row) {
                    match event {
                        Event::Commit(value)
                        | Event::Step { value, .. }
                        | Event::Drag {
                            phase: DragPhase::Move | DragPhase::End | DragPhase::Cancel,
                            value,
                        } => p.value = Some(value),
                        Event::Drag { .. } => {}
                    }
                    p.log.push(event);
                }
            },
            state,
        );
    h.run();
    h
}

fn width() -> NumberKind {
    NumberKind::Length(Unit::Mm)
}

/// Focuses the field and types `text` into it.
fn type_in(h: &mut Harness<'static, Probe>, text: &str) {
    h.get_by_role(Role::TextInput).focus();
    h.run();
    h.get_by_role(Role::TextInput).type_text(text);
    h.run();
}

/// The label of the row (the input is named after it as well, so ask for the label role).
fn label_of<'a>(h: &'a Harness<'static, Probe>) -> egui_kittest::Node<'a> {
    h.get_by_role_and_label(Role::Label, "Breite")
}

fn shown(h: &Harness<'static, Probe>) -> String {
    h.get_by_role(Role::TextInput).value().unwrap_or_default()
}

#[test]
fn an_input_in_german_is_confirmed_with_enter() {
    let mut h = probe(width(), Some(mm(10.0)), Lang::De);
    assert_eq!(shown(&h), "10");
    type_in(&mut h, "12,5");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().log, [Event::Commit(mm(12.5))]);
    assert_eq!(shown(&h), "12,5");
}

#[test]
fn the_english_field_takes_the_point() {
    let mut h = probe(width(), Some(mm(10.0)), Lang::En);
    type_in(&mut h, "12.5 cm");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(
        h.state().log,
        [Event::Commit(Value::Length(Length::cm(12.5)))]
    );
}

#[test]
fn tab_confirms_and_an_unchanged_input_says_nothing() {
    let mut h = probe(width(), Some(mm(10.0)), Lang::De);
    type_in(&mut h, "3");
    h.key_press(Key::Tab);
    h.run();
    assert_eq!(h.state().log, [Event::Commit(mm(3.0))]);
    // Entering the field and leaving it again changes nothing.
    h.get_by_role(Role::TextInput).focus();
    h.run();
    h.key_press(Key::Tab);
    h.run();
    assert_eq!(h.state().log.len(), 1);
}

#[test]
fn unit_arithmetic_is_evaluated() {
    let mut h = probe(width(), Some(mm(10.0)), Lang::De);
    type_in(&mut h, "210mm/2 - 3");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().log, [Event::Commit(mm(102.0))]);
}

#[test]
fn a_bad_input_stays_with_its_message_and_the_value_is_kept() {
    let mut h = probe(width(), Some(mm(10.0)), Lang::De);
    type_in(&mut h, "2 mm *");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(h.state().log.is_empty());
    assert_eq!(h.state().value, Some(mm(10.0)));
    assert_eq!(shown(&h), "2 mm *", "the draft stays");
    h.get_by_label("Zahl erwartet");
}

#[test]
fn a_number_out_of_range_is_refused_with_a_message() {
    let mut h = probe(
        NumberKind::integer(1.0, 9.0),
        Some(Value::Number(3.0)),
        Lang::En,
    );
    type_in(&mut h, "12");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(h.state().log.is_empty());
    h.get_by_label("Value outside the allowed range");
}

#[test]
fn escape_throws_the_draft_away() {
    let mut h = probe(width(), Some(mm(10.0)), Lang::De);
    type_in(&mut h, "7");
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.state().log.is_empty());
    assert_eq!(shown(&h), "10");
}

#[test]
fn escape_also_throws_away_a_refused_draft() {
    let mut h = probe(width(), Some(mm(10.0)), Lang::De);
    type_in(&mut h, "x");
    h.key_press(Key::Enter);
    h.run_steps(3);
    h.get_by_label("Zahl erwartet");
    h.get_by_role(Role::TextInput).focus();
    h.run();
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert_eq!(shown(&h), "10");
    assert!(h.query_by_label("Zahl erwartet").is_none());
}

#[test]
fn the_arrow_keys_step_and_a_row_of_steps_replaces_the_last_one() {
    let mut h = probe(width(), Some(mm(10.0)), Lang::De);
    h.get_by_role(Role::TextInput).focus();
    h.run();
    h.key_press(Key::ArrowUp);
    h.run();
    h.key_press(Key::ArrowUp);
    h.run();
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
    h.run();
    assert_eq!(
        h.state().log,
        [
            Event::Step {
                value: mm(10.1),
                replace_last: false
            },
            Event::Step {
                value: mm(10.2),
                replace_last: true
            },
            Event::Step {
                value: mm(9.2),
                replace_last: true
            },
        ]
    );
    assert_eq!(shown(&h), "9,2");
}

#[test]
fn a_new_step_after_leaving_the_field_is_a_step_of_its_own() {
    let mut h = probe(width(), Some(mm(10.0)), Lang::De);
    h.get_by_role(Role::TextInput).focus();
    h.run();
    h.key_press(Key::ArrowUp);
    h.run();
    h.key_press(Key::Tab);
    h.run();
    h.get_by_role(Role::TextInput).focus();
    h.run();
    h.key_press(Key::ArrowUp);
    h.run();
    let steps: Vec<bool> = h
        .state()
        .log
        .iter()
        .filter_map(|e| match e {
            Event::Step { replace_last, .. } => Some(*replace_last),
            _ => None,
        })
        .collect();
    assert_eq!(steps, [false, false]);
}

#[test]
fn a_mixed_selection_says_mixed_and_an_input_sets_the_value() {
    let mut h = probe(width(), None, Lang::De);
    assert_eq!(shown(&h), "gemischt");
    type_in(&mut h, "5");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().log, [Event::Commit(mm(5.0))]);
    let mut h = probe(width(), None, Lang::En);
    assert_eq!(shown(&h), "mixed");
    h.get_by_role(Role::TextInput).focus();
    h.run();
    h.key_press(Key::Tab);
    h.run();
    assert!(
        h.state().log.is_empty(),
        "leaving a mixed field changes nothing"
    );
}

#[test]
fn a_read_only_field_can_be_read_and_focused_but_not_changed() {
    let mut h = probe(width(), Some(mm(10.0)), Lang::De);
    h.state_mut().read_only = true;
    h.run();
    type_in(&mut h, "7");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(h.state().log.is_empty());
    assert_eq!(shown(&h), "10");
    h.get_by_role(Role::TextInput).focus();
    h.run();
    h.key_press(Key::ArrowUp);
    h.run();
    assert!(h.state().log.is_empty());
}

#[test]
fn dragging_the_label_changes_the_value_as_a_gesture() {
    let mut h = probe(width(), Some(mm(10.0)), Lang::De);
    let from = label_of(&h).rect().center();
    h.drag_at(from);
    h.run();
    h.hover_at(from + vec2(8.0, 0.0));
    h.run();
    h.hover_at(from + vec2(20.0, 0.0));
    h.run();
    h.drop_at(from + vec2(20.0, 0.0));
    h.run();
    let log = &h.state().log;
    assert_eq!(
        log.first(),
        Some(&Event::Drag {
            phase: DragPhase::Start,
            value: mm(10.0)
        })
    );
    assert_eq!(
        log.last(),
        Some(&Event::Drag {
            phase: DragPhase::End,
            value: mm(10.5)
        })
    );
    assert!(
        log.iter().any(|e| matches!(
            e,
            Event::Drag { phase: DragPhase::Move, value } if *value == mm(10.2)
        )),
        "{log:?}"
    );
}

#[test]
fn escape_during_a_drag_gives_the_start_value_back() {
    let mut h = probe(width(), Some(mm(10.0)), Lang::De);
    let from = label_of(&h).rect().center();
    h.drag_at(from);
    h.run();
    h.hover_at(from + vec2(16.0, 0.0));
    h.run();
    assert_eq!(h.state().value, Some(mm(10.4)));
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().value, Some(mm(10.0)));
    assert!(matches!(
        h.state().log.last(),
        Some(Event::Drag {
            phase: DragPhase::Cancel,
            ..
        })
    ));
    h.drop_at(from + vec2(16.0, 0.0));
    h.run();
    assert!(
        !h.state().log.iter().any(|e| matches!(
            e,
            Event::Drag {
                phase: DragPhase::End,
                ..
            }
        )),
        "a cancelled drag does not end"
    );
}

#[test]
fn a_mixed_value_cannot_be_dragged() {
    let mut h = probe(width(), None, Lang::De);
    let from = label_of(&h).rect().center();
    h.drag_at(from);
    h.run();
    h.hover_at(from + vec2(20.0, 0.0));
    h.run();
    h.drop_at(from + vec2(20.0, 0.0));
    h.run();
    assert!(h.state().log.is_empty());
}

#[test]
fn the_unit_stands_behind_the_input_and_the_row_names_its_origin() {
    let mut h = probe(width(), Some(mm(10.0)), Lang::De);
    h.get_by_label("mm");
    h.state_mut().origin = Origin::Manual;
    h.run_steps(2);
    h.get_by_label("Breite auf Automatik zurücksetzen");
    h.state_mut().origin = Origin::Computed;
    h.run_steps(2);
    h.get_by_label("Berechnet");
    let h = probe(
        NumberKind::Percent { range: None },
        Some(Value::Number(50.0)),
        Lang::En,
    );
    h.get_by_label("%");
}
