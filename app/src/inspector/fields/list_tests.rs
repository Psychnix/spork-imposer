// SPDX-License-Identifier: GPL-3.0-or-later

//! Tags and lists in a window.

use egui::{Key, Role, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spork_i18n::Lang;

use super::list::{ListEvent, ListField, TagsField};
use super::row::{Ctx, Row};
use crate::texts::Texts;

struct State {
    items: Vec<String>,
    read_only: bool,
    log: Vec<ListEvent>,
}

fn words(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn run(items: &[&str], list: bool) -> Harness<'static, State> {
    let mut h = Harness::builder()
        .with_size(vec2(420.0, 360.0))
        .with_context_setup(crate::design::fonts::install)
        .build_ui_state(
            move |ui, s: &mut State| {
                let texts = Texts::new(Lang::De);
                let ctx = Ctx::new(&texts);
                let row = Row {
                    label: "Schlagworte",
                    ..Row::default()
                };
                let event = if list {
                    ListField::new("list", &s.items)
                        .read_only(s.read_only)
                        .show(ui, &ctx, &row)
                } else {
                    TagsField::new("tags", &s.items)
                        .read_only(s.read_only)
                        .show(ui, &ctx, &row)
                };
                if let Some(event) = event {
                    let ListEvent::Commit(items) = &event;
                    s.items.clone_from(items);
                    s.log.push(event);
                }
            },
            State {
                items: words(items),
                read_only: false,
                log: Vec::new(),
            },
        );
    h.run();
    h
}

fn commit(items: &[&str]) -> ListEvent {
    ListEvent::Commit(words(items))
}

#[test]
fn a_tag_is_added_with_enter_and_a_known_one_is_not_added_twice() {
    let mut h = run(&["Flyer"], false);
    h.get_by_role(Role::TextInput).focus();
    h.run();
    h.get_by_role(Role::TextInput).type_text("Plakat");
    h.run();
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().log, [commit(&["Flyer", "Plakat"])]);
    h.get_by_role(Role::TextInput).focus();
    h.run();
    h.get_by_role(Role::TextInput).type_text("Flyer");
    h.run();
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().log.len(), 1, "no second Flyer");
}

#[test]
fn a_tag_is_removed_with_its_button() {
    let mut h = run(&["Flyer", "Plakat"], false);
    h.get_by_role_and_label(Role::Button, "Flyer entfernen")
        .click();
    h.run_steps(2);
    assert_eq!(h.state().log, [commit(&["Plakat"])]);
}

#[test]
fn a_read_only_tag_list_has_no_buttons() {
    let mut h = run(&["Flyer"], false);
    h.state_mut().read_only = true;
    h.run();
    assert!(h.query_by_role(Role::Button).is_none());
}

#[test]
fn a_line_is_added_and_removed() {
    let mut h = run(&["eins", "zwei"], true);
    h.get_by_role_and_label(Role::Button, "Hinzufügen").click();
    h.run_steps(2);
    assert_eq!(h.state().log, [commit(&["eins", "zwei", ""])]);
    h.get_by_role_and_label(Role::Button, "zwei entfernen")
        .click();
    h.run_steps(2);
    assert_eq!(h.state().log[1], commit(&["eins", ""]));
}

#[test]
fn lines_move_up_and_down() {
    let mut h = run(&["a", "b", "c"], true);
    h.get_by_role_and_label(Role::Button, "c nach oben").click();
    h.run_steps(2);
    assert_eq!(h.state().items, words(&["a", "c", "b"]));
    h.get_by_role_and_label(Role::Button, "a nach unten")
        .click();
    h.run_steps(2);
    assert_eq!(h.state().items, words(&["c", "a", "b"]));
    // The first line cannot go up, the last cannot go down.
    h.get_by_role_and_label(Role::Button, "c nach oben").click();
    h.get_by_role_and_label(Role::Button, "b nach unten")
        .click();
    h.run_steps(2);
    assert_eq!(h.state().items, words(&["c", "a", "b"]));
}

#[test]
fn a_line_is_edited_in_place_and_confirmed_by_leaving_it() {
    let mut h = run(&["eins", "zwei"], true);
    let inputs: Vec<_> = h.get_all_by_role(Role::TextInput).collect();
    inputs[1].focus();
    h.run();
    h.get_all_by_role(Role::TextInput)
        .nth(1)
        .expect("second line")
        .type_text("2");
    h.run();
    h.key_press(Key::Tab);
    h.run_steps(2);
    assert_eq!(
        h.state().items,
        words(&["eins", "zwei2"]),
        "typing goes on at the cursor"
    );
}
