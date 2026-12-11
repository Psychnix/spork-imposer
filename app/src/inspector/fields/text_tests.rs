// SPDX-License-Identifier: GPL-3.0-or-later

//! The text fields in a window: what a person types and presses becomes events, the check
//! shows its message, and the list of variables takes its keys.

use egui::{Key, Modifiers, Role, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spork_i18n::Lang;

use super::row::{Ctx, Row};
use super::text::{TextEvent, TextField, TextKind};
use crate::texts::Texts;

const VARIABLES: [&str; 3] = ["sheet.index", "sheet.total", "job.name"];

struct Probe {
    kind: TextKind,
    value: Option<String>,
    lang: Lang,
    read_only: bool,
    variables: bool,
    log: Vec<TextEvent>,
}

fn probe(kind: TextKind, value: Option<&str>, lang: Lang) -> Harness<'static, Probe> {
    let state = Probe {
        kind,
        value: value.map(str::to_owned),
        lang,
        read_only: false,
        variables: matches!(kind, TextKind::Template | TextKind::Expression),
        log: Vec::new(),
    };
    let mut h = Harness::builder()
        .with_size(vec2(420.0, 240.0))
        .with_context_setup(crate::design::fonts::install)
        .build_ui_state(
            |ui, p: &mut Probe| {
                let texts = Texts::new(p.lang);
                let ctx = Ctx::new(&texts);
                let row = Row {
                    label: "Feld",
                    ..Row::default()
                };
                let vars: &[&str] = if p.variables { &VARIABLES } else { &[] };
                let field = TextField::new("field", p.kind, p.value.as_deref())
                    .read_only(p.read_only)
                    .variables(vars);
                if let Some(event) = field.show(ui, &ctx, &row) {
                    let TextEvent::Commit(text) = &event;
                    p.value = Some(text.clone());
                    p.log.push(event);
                }
            },
            state,
        );
    h.run();
    h
}

fn commit(text: &str) -> TextEvent {
    TextEvent::Commit(text.to_owned())
}

fn role_of(h: &Harness<'static, Probe>) -> Role {
    if h.state().kind == TextKind::Multiline {
        Role::MultilineTextInput
    } else {
        Role::TextInput
    }
}

fn type_in(h: &mut Harness<'static, Probe>, text: &str) {
    let role = role_of(h);
    h.get_by_role(role).focus();
    h.run();
    h.get_by_role(role).type_text(text);
    h.run();
}

fn shown(h: &Harness<'static, Probe>) -> String {
    h.get_by_role(role_of(h)).value().unwrap_or_default()
}

/// An entry of the list of variables (the text is also a label, so ask for the role).
fn entry<'a>(h: &'a Harness<'static, Probe>, name: &'a str) -> egui_kittest::Node<'a> {
    h.get_by_role_and_label(Role::ListBoxOption, name)
}

#[test]
fn a_text_is_confirmed_with_enter_and_with_tab() {
    let mut h = probe(TextKind::Plain, Some("Alt"), Lang::De);
    assert_eq!(shown(&h), "Alt");
    type_in(&mut h, "Neu");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().log, [commit("Neu")]);
    type_in(&mut h, "Noch neuer");
    h.key_press(Key::Tab);
    h.run();
    assert_eq!(h.state().log, [commit("Neu"), commit("Noch neuer")]);
}

#[test]
fn an_unchanged_text_says_nothing_and_escape_throws_the_draft_away() {
    let mut h = probe(TextKind::Plain, Some("Alt"), Lang::De);
    h.get_by_role(Role::TextInput).focus();
    h.run();
    h.key_press(Key::Tab);
    h.run();
    assert!(h.state().log.is_empty());
    type_in(&mut h, "Entwurf");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(h.state().log.is_empty());
    assert_eq!(shown(&h), "Alt");
}

#[test]
fn a_mixed_selection_shows_the_word_and_an_input_replaces_it() {
    let mut h = probe(TextKind::Plain, None, Lang::En);
    assert_eq!(shown(&h), "mixed");
    type_in(&mut h, "All the same");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().log, [commit("All the same")]);
}

#[test]
fn a_read_only_field_can_be_focused_but_not_changed() {
    let mut h = probe(TextKind::Plain, Some("Fest"), Lang::De);
    h.state_mut().read_only = true;
    h.run();
    type_in(&mut h, "Anders");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state().log.is_empty());
    assert_eq!(shown(&h), "Fest");
}

#[test]
fn a_date_is_checked_against_the_calendar() {
    let mut h = probe(TextKind::Date, Some(""), Lang::De);
    type_in(&mut h, "2025-02-30");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(h.state().log.is_empty());
    assert_eq!(shown(&h), "2025-02-30", "the draft stays");
    h.get_by_label("Kein gültiges Datum (JJJJ-MM-TT)");
    type_in(&mut h, "2024-02-29");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().log, [commit("2024-02-29")]);
}

#[test]
fn an_empty_date_is_allowed() {
    let mut h = probe(TextKind::Date, Some("2024-02-29"), Lang::En);
    type_in(&mut h, "");
    h.key_press(Key::Backspace);
    h.run();
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().log, [commit("")]);
}

#[test]
fn a_page_range_shows_the_parser_message() {
    let mut h = probe(TextKind::Range, Some(""), Lang::En);
    type_in(&mut h, "1-8, x");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(h.state().log.is_empty());
    // The text of the message comes from `expr.ftl`.
    assert!(
        h.query_by_label_contains("Unexpected").is_some()
            || h.query_by_label_contains("character").is_some()
    );
    type_in(&mut h, "1-8, 13");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().log, [commit("1-8, 13")]);
}

#[test]
fn enter_in_a_text_area_adds_a_line_and_ctrl_enter_confirms() {
    let mut h = probe(TextKind::Multiline, Some("a"), Lang::De);
    type_in(&mut h, "x");
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().log.is_empty(), "still editing");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().log.len(), 1);
    let TextEvent::Commit(text) = &h.state().log[0];
    assert!(text.starts_with('x'), "{text:?}");
}

#[test]
fn a_template_with_a_syntax_error_is_refused() {
    let mut h = probe(TextKind::Template, Some(""), Lang::De);
    type_in(&mut h, "Bogen {sheet.index");
    h.key_press(Key::Escape);
    h.run();
    type_in(&mut h, "{if sheet.index}x");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(h.state().log.is_empty());
    h.get_by_label("„{if}“ und „{end}“ passen nicht zusammen.");
}

#[test]
fn an_unknown_variable_warns_but_is_confirmed() {
    let mut h = probe(TextKind::Template, Some(""), Lang::En);
    type_in(&mut h, "Sheet {sheet.count}");
    h.run_steps(2);
    h.get_by_label("Unknown variable “sheet.count”");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().log, [commit("Sheet {sheet.count}")]);
}

#[test]
fn an_unknown_variable_of_an_expression_warns_too() {
    let mut h = probe(TextKind::Expression, Some(""), Lang::En);
    // No braces: as a template this is plain text, as an expression it names a variable.
    type_in(&mut h, "sheet.count + 1");
    h.run_steps(2);
    h.get_by_label("Unknown variable “sheet.count”");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().log, [commit("sheet.count + 1")]);
    // A known one does not warn.
    type_in(&mut h, "sheet.index + 1");
    h.run_steps(2);
    assert!(
        h.query_by_label_contains("Unknown variable").is_none(),
        "sheet.index is known"
    );
}

#[test]
fn the_variable_list_opens_after_a_brace_and_inserts_with_the_keys() {
    let mut h = probe(TextKind::Template, Some(""), Lang::En);
    type_in(&mut h, "Sheet {sheet.");
    h.run_steps(2);
    entry(&h, "sheet.index");
    entry(&h, "sheet.total");
    assert!(
        h.query_by_role_and_label(Role::ListBoxOption, "job.name")
            .is_none(),
        "only what fits"
    );
    h.key_press(Key::ArrowDown);
    h.run();
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state().log.is_empty(), "inserting is not confirming");
    assert_eq!(shown(&h), "Sheet {sheet.total}");
    // The list is closed now; Enter confirms.
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().log, [commit("Sheet {sheet.total}")]);
}

#[test]
fn an_expression_accepts_a_leading_equals_and_names_its_error() {
    let mut h = probe(TextKind::Expression, Some(""), Lang::De);
    type_in(&mut h, "=a4.w/2 +");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(h.state().log.is_empty());
    h.get_by_label("Der Ausdruck endet zu früh.");
    type_in(&mut h, "=a4.w/2");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().log, [commit("=a4.w/2")]);
}

#[test]
fn an_expression_offers_variables_by_their_first_letters() {
    let mut h = probe(TextKind::Expression, Some(""), Lang::En);
    type_in(&mut h, "1 + job");
    h.run_steps(2);
    entry(&h, "job.name");
    h.key_press(Key::Tab);
    h.run_steps(2);
    assert_eq!(shown(&h), "1 + job.name");
    assert!(h.state().log.is_empty());
}
