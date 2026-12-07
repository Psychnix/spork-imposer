// SPDX-License-Identifier: GPL-3.0-or-later

//! Accessibility tree, number field, palette and selection through `egui_kittest`.

mod common;

use egui::{Key, Modifiers};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use spike_core::units::{PT_PER_MM, Unit, format_length};

use common::{dump_tree, main_harness, second_harness, shell};
use egui::accesskit::{Role, Toggled};

#[test]
fn panels_are_named_in_the_accessibility_tree() {
    let (shell, _session) = shell();
    let mut harness = main_harness(shell, 1280.0, 800.0);
    harness.run();
    let dump = dump_tree(harness.root());
    if let Ok(path) = std::env::var("SPORK_A11Y_DUMP") {
        std::fs::write(path, &dump).unwrap();
    }
    println!("{dump}");
    for name in ["Seiten", "Bogen", "Inspector"] {
        let group = harness.get_by_role_and_label(Role::Group, name);
        assert!(group.accesskit_node().label().as_deref() == Some(name));
    }
}

fn gutter_field<'a>(
    harness: &'a egui_kittest::Harness<'static, toolkit_egui::app::Shell>,
) -> egui_kittest::Node<'a> {
    harness.get_by_role_and_label(Role::TextInput, "Bundsteg")
}

#[test]
fn gutter_field_evaluates_expressions_and_reports_errors() {
    let (shell, session) = shell();
    let mut harness = main_harness(shell, 1280.0, 800.0);
    harness.run();
    assert_eq!(gutter_field(&harness).value().as_deref(), Some("5 mm"));

    // Replace the text, commit with Enter.
    gutter_field(&harness).focus();
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.run();
    gutter_field(&harness).type_text("10 mm + 2 cm");
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    let mm = session.snapshot().gutter_pt / PT_PER_MM;
    assert!((mm - 30.0).abs() < 1e-6, "gutter is {mm} mm");
    assert_eq!(gutter_field(&harness).value().as_deref(), Some("30 mm"));

    // Invalid input: error text appears, session keeps 30 mm, typed text stays.
    gutter_field(&harness).focus();
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.run();
    gutter_field(&harness).type_text("2 furlong");
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(
        format_length(session.snapshot().gutter_pt, Unit::Mm),
        "30 mm"
    );
    assert_eq!(gutter_field(&harness).value().as_deref(), Some("2 furlong"));
    let dump = dump_tree(harness.root());
    assert!(dump.contains("⚠"), "error text missing:\n{dump}");
    let field = gutter_field(&harness);
    assert!(
        field.accesskit_node().data().invalid().is_some(),
        "the field is not marked invalid"
    );

    // Esc reverts the text and removes the error.
    harness.key_press(Key::Escape);
    harness.run();
    assert_eq!(gutter_field(&harness).value().as_deref(), Some("30 mm"));
    assert!(!dump_tree(harness.root()).contains("⚠"));
}

#[test]
fn palette_moves_focus_to_the_gutter_field() {
    let (shell, _session) = shell();
    let mut harness = main_harness(shell, 1280.0, 800.0);
    harness.run();
    assert!(!harness.state().palette_open());

    harness.key_press_modifiers(Modifiers::COMMAND, Key::K);
    harness.run();
    assert!(harness.state().palette_open());
    harness.get_by_role_and_label(Role::Dialog, "Befehlspalette");
    harness
        .get_by_role_and_label(Role::TextInput, "Befehl suchen")
        .type_text("bundsteg");
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    assert!(!harness.state().palette_open());
    assert!(gutter_field(&harness).is_focused());
}

#[test]
fn palette_hides_panel_and_focus_gutter_shows_it_again() {
    let (shell, _session) = shell();
    let mut harness = main_harness(shell, 1280.0, 800.0);
    harness.run();
    {
        let query = "inspector";
        harness.key_press_modifiers(Modifiers::COMMAND, Key::K);
        harness.run();
        harness
            .get_by_role_and_label(Role::TextInput, "Befehl suchen")
            .type_text(query);
        harness.run();
        harness.key_press(Key::Enter);
        harness.run();
    }
    assert!(
        !harness
            .state()
            .panel_visible(spike_core::commands::Panel::Inspector)
    );
    assert!(
        harness
            .query_by_role_and_label(Role::TextInput, "Bundsteg")
            .is_none()
    );

    harness.key_press_modifiers(Modifiers::COMMAND, Key::K);
    harness.run();
    harness
        .get_by_role_and_label(Role::TextInput, "Befehl suchen")
        .type_text("bundsteg");
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    assert!(
        harness
            .state()
            .panel_visible(spike_core::commands::Panel::Inspector)
    );
    harness.run();
    assert!(gutter_field(&harness).is_focused());
}

#[test]
fn selecting_in_the_list_updates_session_and_second_window() {
    let (shell, session) = shell();
    let shared = shell.shared().clone();
    let mut main = main_harness(shell, 1280.0, 800.0);
    let mut second = second_harness(shared);
    main.run();
    second.run();

    main.get_by_role_and_label(Role::Button, "Nutzen 5 – Seite 5")
        .click();
    main.run();
    assert_eq!(session.snapshot().selected, Some(4));
    second.run();
    let cell = second.get_by_role_and_label(Role::ListBoxOption, "Nutzen 5 – Seite 5");
    assert_eq!(cell.accesskit_node().toggled(), Some(Toggled::True));

    // And back: a click in the second window's sheet selects in the main window.
    let target = second.get_by_role_and_label(Role::ListBoxOption, "Nutzen 10 – Seite 10");
    target.click();
    second.run();
    assert_eq!(session.snapshot().selected, Some(9));
    main.run();
    let entry = main.get_by_role_and_label(Role::Button, "Nutzen 10 – Seite 10");
    assert_eq!(entry.accesskit_node().toggled(), Some(Toggled::True));
}
