// SPDX-License-Identifier: GPL-3.0-or-later

//! Size, point and linked insets in a window: one input reports all values of the group.

use egui::{Key, Role, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spork_geom::{Length, Unit};
use spork_i18n::Lang;

use super::group::{GroupEvent, How, LinkedInsets, PointField, SizeField};
use super::row::Ctx;
use crate::texts::Texts;

fn mm(value: f64) -> Option<Length> {
    Some(Length::mm(value))
}

struct State<const N: usize> {
    values: [Option<Length>; N],
    chain: Option<bool>,
    log: Vec<GroupEvent<N>>,
}

fn run<const N: usize>(
    values: [Option<Length>; N],
    chain: Option<bool>,
    mut show: impl FnMut(&mut egui::Ui, &mut State<N>, &Ctx<'_>) -> Option<GroupEvent<N>> + 'static,
) -> Harness<'static, State<N>> {
    let mut h = Harness::builder()
        .with_size(vec2(420.0, 420.0))
        .with_context_setup(crate::design::fonts::install)
        .build_ui_state(
            move |ui, s: &mut State<N>| {
                let texts = Texts::new(Lang::De);
                let ctx = Ctx::new(&texts);
                if let Some(event) = show(ui, s, &ctx) {
                    if let GroupEvent::Changed { values, .. } = event {
                        s.values = values;
                    }
                    if let GroupEvent::Chain(on) = event {
                        s.chain = Some(on);
                    }
                    s.log.push(event);
                }
            },
            State {
                values,
                chain,
                log: Vec::new(),
            },
        );
    h.run();
    h
}

fn size(values: [Option<Length>; 2]) -> Harness<'static, State<2>> {
    run(values, None, |ui, s, ctx| {
        SizeField::new("size", "Format", ["Breite", "Höhe"], s.values, Unit::Mm).show(ui, ctx)
    })
}

fn insets(values: [Option<Length>; 4], chain: Option<bool>) -> Harness<'static, State<4>> {
    run(values, chain, |ui, s, ctx| {
        let mut field = LinkedInsets::new(
            "insets",
            "Ränder",
            ["Kopf", "Fuß", "Front", "Bund"],
            s.values,
            Unit::Mm,
        );
        if let Some(chain) = s.chain {
            field = field.chain(chain);
        }
        field.show(ui, ctx)
    })
}

fn type_in<const N: usize>(h: &mut Harness<'static, State<N>>, label: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, label).focus();
    h.run();
    h.get_by_role_and_label(Role::TextInput, label)
        .type_text(text);
    h.run();
    h.key_press(Key::Enter);
    h.run_steps(2);
}

#[test]
fn a_size_reports_both_values_when_one_changes() {
    let mut h = size([mm(210.0), mm(297.0)]);
    type_in(&mut h, "Breite", "100");
    assert_eq!(
        h.state().log,
        [GroupEvent::Changed {
            index: 0,
            values: [mm(100.0), mm(297.0)],
            how: How::Commit
        }]
    );
}

#[test]
fn the_swap_button_swaps_width_and_height() {
    let mut h = size([mm(210.0), mm(297.0)]);
    h.get_by_role_and_label(Role::Button, "Breite und Höhe tauschen")
        .click();
    h.run_steps(2);
    assert_eq!(
        h.state().log,
        [GroupEvent::Changed {
            index: 0,
            values: [mm(297.0), mm(210.0)],
            how: How::Commit
        }]
    );
}

#[test]
fn a_mixed_value_stays_mixed_when_the_other_one_is_edited() {
    let mut h = size([None, mm(297.0)]);
    assert_eq!(
        h.get_by_role_and_label(Role::TextInput, "Breite")
            .value()
            .as_deref(),
        Some("gemischt")
    );
    type_in(&mut h, "Höhe", "300");
    assert_eq!(h.state().values, [None, mm(300.0)]);
}

#[test]
fn a_point_changes_one_coordinate() {
    let mut h = run([mm(10.0), mm(20.0)], None, |ui, s, ctx| {
        PointField::new("point", ["x", "y"], s.values, Unit::Mm).show(ui, ctx)
    });
    type_in(&mut h, "y", "25,5");
    assert_eq!(h.state().values, [mm(10.0), mm(25.5)]);
}

#[test]
fn the_chain_starts_on_when_all_four_are_equal_and_one_input_sets_all() {
    let mut h = insets([mm(3.0); 4], None);
    h.get_by_role_and_label(Role::Switch, "Werte koppeln");
    type_in(&mut h, "Fuß", "5");
    assert_eq!(h.state().values, [mm(5.0); 4]);
}

#[test]
fn the_chain_starts_off_for_different_values() {
    let mut h = insets([mm(3.0), mm(4.0), mm(5.0), mm(6.0)], None);
    type_in(&mut h, "Front", "9");
    assert_eq!(h.state().values, [mm(3.0), mm(4.0), mm(9.0), mm(6.0)]);
}

#[test]
fn the_chain_switch_is_reported_and_kept_for_the_next_input() {
    let mut h = insets([mm(3.0); 4], None);
    h.get_by_role_and_label(Role::Switch, "Werte koppeln")
        .click();
    h.run_steps(2);
    assert_eq!(h.state().log, [GroupEvent::Chain(false)]);
    type_in(&mut h, "Kopf", "8");
    assert_eq!(h.state().values, [mm(8.0), mm(3.0), mm(3.0), mm(3.0)]);
}

#[test]
fn the_chain_of_the_view_state_wins() {
    let mut h = insets([mm(3.0), mm(4.0), mm(5.0), mm(6.0)], Some(true));
    type_in(&mut h, "Bund", "2");
    assert_eq!(h.state().values, [mm(2.0); 4]);
}

#[test]
fn a_read_only_group_cannot_be_changed() {
    let mut h = run([mm(3.0); 4], None, |ui, s, ctx| {
        LinkedInsets::new(
            "ro",
            "Ränder",
            ["Kopf", "Fuß", "Front", "Bund"],
            s.values,
            Unit::Mm,
        )
        .read_only(true)
        .show(ui, ctx)
    });
    h.get_by_role_and_label(Role::TextInput, "Kopf").focus();
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Kopf")
        .type_text("9");
    h.key_press(Key::Enter);
    h.run_steps(2);
    h.get_by_role_and_label(Role::Switch, "Werte koppeln")
        .click();
    h.run_steps(2);
    assert!(h.state().log.is_empty());
}
