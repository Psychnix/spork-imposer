// SPDX-License-Identifier: GPL-3.0-or-later

//! The colour field in a window: the kind, the values of the kind and the swatch.

use egui::{Color32, Key, Role, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spork_i18n::Lang;
use spork_model::marks::MarkColor;

use super::color::{ColorEvent, ColorField, Kind, swatch};
use super::group::How;
use super::row::{Ctx, Row};
use crate::texts::Texts;

struct State {
    color: Option<MarkColor>,
    spots: Vec<String>,
    log: Vec<ColorEvent>,
}

fn run(color: Option<MarkColor>) -> Harness<'static, State> {
    let mut h = Harness::builder()
        .with_size(vec2(420.0, 520.0))
        .with_context_setup(crate::design::fonts::install)
        .build_ui_state(
            |ui, s: &mut State| {
                let texts = Texts::new(Lang::De);
                let ctx = Ctx::new(&texts);
                let row = Row {
                    label: "Farbe",
                    ..Row::default()
                };
                if let Some(event) =
                    ColorField::new("color", s.color.as_ref(), &s.spots).show(ui, &ctx, &row)
                {
                    s.color = Some(event.color.clone());
                    s.log.push(event);
                }
            },
            State {
                color,
                spots: vec!["PANTONE 485 C".to_owned(), "Lack".to_owned()],
                log: Vec::new(),
            },
        );
    h.run();
    h
}

fn type_in(h: &mut Harness<'static, State>, label: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, label).focus();
    h.run();
    h.get_by_role_and_label(Role::TextInput, label)
        .type_text(text);
    h.run();
    h.key_press(Key::Enter);
    h.run_steps(2);
}

fn pick_kind(h: &mut Harness<'static, State>, name: &str) {
    h.get_by_role_and_label(Role::ComboBox, "Farbe").click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, name).click();
    h.run_steps(2);
}

#[test]
fn the_tint_of_the_register_colour_is_a_percentage() {
    let mut h = run(Some(MarkColor::Registration { tint: 1.0 }));
    assert_eq!(
        h.get_by_role_and_label(Role::TextInput, "Tönung")
            .value()
            .as_deref(),
        Some("100")
    );
    type_in(&mut h, "Tönung", "50");
    assert_eq!(
        h.state().log,
        [ColorEvent {
            color: MarkColor::Registration { tint: 0.5 },
            how: How::Commit
        }]
    );
}

#[test]
fn a_process_colour_has_four_percentage_fields() {
    let mut h = run(Some(MarkColor::Process {
        c: 0.0,
        m: 0.0,
        y: 0.0,
        k: 1.0,
    }));
    type_in(&mut h, "M", "40");
    assert_eq!(
        h.state().color,
        Some(MarkColor::Process {
            c: 0.0,
            m: 0.4,
            y: 0.0,
            k: 1.0
        })
    );
}

#[test]
fn switching_the_kind_sends_the_whole_colour_with_its_start_values() {
    let mut h = run(Some(MarkColor::Registration { tint: 0.5 }));
    pick_kind(&mut h, "CMYK");
    assert_eq!(
        h.state().color,
        Some(MarkColor::Process {
            c: 0.0,
            m: 0.0,
            y: 0.0,
            k: 1.0
        })
    );
    pick_kind(&mut h, "Sonderfarbe");
    assert_eq!(
        h.state().color,
        Some(MarkColor::Spot {
            name: "PANTONE 485 C".to_owned(),
            alt_cmyk: [0.0, 0.0, 0.0, 1.0],
            tint: 1.0
        }),
        "the first spot colour of the sources"
    );
    pick_kind(&mut h, "Weiß");
    assert_eq!(h.state().color, Some(MarkColor::White));
}

#[test]
fn a_spot_colour_is_picked_from_the_names_of_the_sources() {
    let mut h = run(Some(MarkColor::Spot {
        name: "PANTONE 485 C".to_owned(),
        alt_cmyk: [0.0, 1.0, 1.0, 0.0],
        tint: 0.8,
    }));
    h.get_by_role_and_label(Role::ComboBox, "Name").click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "Lack").click();
    h.run_steps(2);
    assert_eq!(
        h.state().color,
        Some(MarkColor::Spot {
            name: "Lack".to_owned(),
            alt_cmyk: [0.0, 1.0, 1.0, 0.0],
            tint: 0.8
        })
    );
    type_in(&mut h, "Tönung", "25");
    let Some(MarkColor::Spot { tint, .. }) = h.state().color else {
        panic!("still a spot colour");
    };
    assert!((tint - 0.25).abs() < 1e-9);
    type_in(&mut h, "Ersatz K", "10");
    let Some(MarkColor::Spot { alt_cmyk, .. }) = h.state().color else {
        panic!("still a spot colour");
    };
    assert!((alt_cmyk[3] - 0.1).abs() < 1e-9);
}

#[test]
fn a_spot_colour_that_no_source_has_stays_in_the_list() {
    let h = run(Some(MarkColor::Spot {
        name: "Eigene".to_owned(),
        alt_cmyk: [0.0; 4],
        tint: 1.0,
    }));
    let combo = h.get_by_role_and_label(Role::ComboBox, "Name");
    assert_eq!(combo.value().as_deref(), Some("Eigene"));
}

#[test]
fn a_mixed_selection_shows_the_word_and_no_values() {
    let h = run(None);
    let combo = h.get_by_role_and_label(Role::ComboBox, "Farbe");
    assert_eq!(combo.value().as_deref(), Some("gemischt"));
    assert!(h.query_by_role(Role::TextInput).is_none());
}

#[test]
fn the_swatch_is_a_plain_approximation() {
    assert_eq!(
        swatch(&MarkColor::Process {
            c: 0.0,
            m: 0.0,
            y: 0.0,
            k: 1.0
        }),
        Color32::from_rgb(0, 0, 0)
    );
    assert_eq!(swatch(&MarkColor::White), Color32::WHITE);
    assert_eq!(
        swatch(&MarkColor::Process {
            c: 1.0,
            m: 0.0,
            y: 0.0,
            k: 0.0
        }),
        Color32::from_rgb(0, 255, 255)
    );
    // Half the tint of black is a mid grey.
    assert_eq!(
        swatch(&MarkColor::Registration { tint: 0.5 }),
        Color32::from_rgb(128, 128, 128)
    );
}

#[test]
fn every_kind_has_a_name_in_both_languages() {
    for lang in [Lang::De, Lang::En] {
        let texts = Texts::new(lang);
        for kind in super::color::KINDS {
            assert!(texts.has(kind.name_key()), "{kind:?} in {lang:?}");
        }
    }
    assert_eq!(Kind::of(&MarkColor::White), Kind::White);
}
