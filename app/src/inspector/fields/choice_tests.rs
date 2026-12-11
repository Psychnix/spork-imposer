// SPDX-License-Identifier: GPL-3.0-or-later

//! The choice fields in a window: clicks and keys become events; the accessible names tell
//! the state in words.

use egui::{Key, Role, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use spork_geom::Anchor9;
use spork_i18n::Lang;

use super::choice::{
    Anchor9Field, AssetField, AssetItem, Choice, Segment, Segmented, Select, Switch,
};
use super::row::{Ctx, Row};
use crate::design::icons::Icon;
use crate::texts::Texts;

fn harness<S: 'static>(
    width: f32,
    state: S,
    mut show: impl FnMut(&mut egui::Ui, &mut S, &Ctx<'_>) + 'static,
    lang: Lang,
) -> Harness<'static, S> {
    let mut h = Harness::builder()
        .with_size(vec2(width, 240.0))
        .with_context_setup(crate::design::fonts::install)
        .build_ui_state(
            move |ui, s: &mut S| {
                let texts = Texts::new(lang);
                let ctx = Ctx::new(&texts);
                show(ui, s, &ctx);
            },
            state,
        );
    h.run();
    h
}

// ---- Switch ----------------------------------------------------------------------------------

struct SwitchState {
    value: Option<bool>,
    read_only: bool,
    log: Vec<bool>,
}

fn switch(value: Option<bool>) -> Harness<'static, SwitchState> {
    harness(
        360.0,
        SwitchState {
            value,
            read_only: false,
            log: Vec::new(),
        },
        |ui, s, ctx| {
            let row = Row {
                label: "Beschnitt",
                ..Row::default()
            };
            if let Some(v) = Switch::new("bleed", s.value)
                .read_only(s.read_only)
                .show(ui, ctx, &row)
            {
                s.value = Some(v);
                s.log.push(v);
            }
        },
        Lang::De,
    )
}

#[test]
fn a_switch_toggles_with_a_click_and_with_space() {
    let mut h = switch(Some(false));
    h.get_by_role_and_label(Role::Switch, "Beschnitt").click();
    h.run();
    assert_eq!(h.state().log, [true]);
    h.get_by_role_and_label(Role::Switch, "Beschnitt").focus();
    h.run();
    h.key_press(Key::Space);
    h.run_steps(2);
    assert_eq!(h.state().log, [true, false]);
}

#[test]
fn a_mixed_switch_names_the_state_and_turns_all_on() {
    let mut h = switch(None);
    h.get_by_role_and_label(Role::Switch, "Beschnitt: gemischt")
        .click();
    h.run();
    assert_eq!(h.state().log, [true]);
}

#[test]
fn a_read_only_switch_does_not_change() {
    let mut h = switch(Some(true));
    h.state_mut().read_only = true;
    h.run();
    h.get_by_role_and_label(Role::Switch, "Beschnitt").click();
    h.run();
    assert!(h.state().log.is_empty());
}

// ---- Select and Asset ------------------------------------------------------------------------

struct PickState {
    selected: Option<usize>,
    read_only: bool,
    log: Vec<usize>,
}

fn select(selected: Option<usize>) -> Harness<'static, PickState> {
    harness(
        360.0,
        PickState {
            selected,
            read_only: false,
            log: Vec::new(),
        },
        |ui, s, ctx| {
            let options = [
                Choice::new("Sattelheftung"),
                Choice::new("Klebebindung"),
                Choice::new("Drahtkammbindung"),
            ];
            let row = Row {
                label: "Bindung",
                ..Row::default()
            };
            if let Some(i) = Select::new("binding", &options, s.selected)
                .read_only(s.read_only)
                .show(ui, ctx, &row)
            {
                s.selected = Some(i);
                s.log.push(i);
            }
        },
        Lang::De,
    )
}

#[test]
fn a_select_shows_the_choice_and_reports_a_pick() {
    let mut h = select(Some(0));
    let combo = h.get_by_role_and_label(Role::ComboBox, "Bindung");
    assert_eq!(combo.value().as_deref(), Some("Sattelheftung"));
    combo.click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "Klebebindung")
        .click_accesskit();
    h.run_steps(2);
    assert_eq!(h.state().log, [1]);
}

#[test]
fn a_mixed_select_shows_the_word() {
    let h = select(None);
    let combo = h.get_by_role_and_label(Role::ComboBox, "Bindung");
    assert_eq!(combo.value().as_deref(), Some("gemischt"));
}

#[test]
fn a_read_only_select_does_not_open() {
    let mut h = select(Some(2));
    h.state_mut().read_only = true;
    h.run();
    assert!(h.query_by_role(Role::ComboBox).is_none());
    assert_eq!(
        h.get_by_role(Role::TextInput).value().as_deref(),
        Some("Drahtkammbindung")
    );
}

struct AssetState {
    selected: Option<String>,
    log: Vec<String>,
}

fn assets() -> Vec<AssetItem> {
    ["Alpha", "Beta", "Gamma"]
        .into_iter()
        .map(|name| AssetItem {
            id: format!("id-{}", name.to_lowercase()),
            name: name.to_owned(),
            favourite: name == "Gamma",
        })
        .collect()
}

fn asset_harness(selected: Option<&str>) -> Harness<'static, AssetState> {
    harness(
        360.0,
        AssetState {
            selected: selected.map(str::to_owned),
            log: Vec::new(),
        },
        |ui, s, ctx| {
            let list = assets();
            let row = Row {
                label: "Preset",
                ..Row::default()
            };
            if let Some(id) =
                AssetField::new("preset", &list, s.selected.as_deref()).show(ui, ctx, &row)
            {
                s.selected = Some(id.clone());
                s.log.push(id);
            }
        },
        Lang::De,
    )
}

#[test]
fn an_asset_field_lists_favourites_first_and_sends_the_id() {
    let mut h = asset_harness(Some("id-beta"));
    h.get_by_role_and_label(Role::ComboBox, "Preset").click();
    h.run_steps(2);
    // The favourite stands above the others: it is the first entry of the open list.
    let entries = h.get_all_by_role(Role::Button);
    let names: Vec<String> = entries
        .filter_map(|n| n.accesskit_node().label())
        .filter(|l| ["Alpha", "Beta", "Gamma"].contains(&l.as_str()))
        .collect();
    assert_eq!(names, ["Gamma", "Alpha", "Beta"]);
    h.get_by_role_and_label(Role::Button, "Gamma")
        .click_accesskit();
    h.run_steps(2);
    assert_eq!(h.state().log, ["id-gamma"]);
}

#[test]
fn an_asset_field_without_a_choice_says_so() {
    let h = asset_harness(None);
    let combo = h.get_by_role_and_label(Role::ComboBox, "Preset");
    assert_eq!(combo.value().as_deref(), Some("(keine Auswahl)"));
}

// ---- Segmented -------------------------------------------------------------------------------

struct SegState {
    selected: Option<usize>,
    log: Vec<usize>,
}

fn segmented(width: f32, selected: Option<usize>) -> Harness<'static, SegState> {
    harness(
        width,
        SegState {
            selected,
            log: Vec::new(),
        },
        |ui, s, ctx| {
            let segments = [
                Segment {
                    label: "Einseitig",
                    icon: Some(Icon::Select),
                },
                Segment {
                    label: "Beidseitig",
                    icon: Some(Icon::Hand),
                },
                Segment {
                    label: "Wenden",
                    icon: Some(Icon::Zoom),
                },
            ];
            let row = Row {
                label: "Druck",
                ..Row::default()
            };
            if let Some(i) = Segmented::new("sides", &segments, s.selected).show(ui, ctx, &row) {
                s.selected = Some(i);
                s.log.push(i);
            }
        },
        Lang::De,
    )
}

#[test]
fn a_segment_is_chosen_with_a_click_and_the_state_is_in_its_name() {
    let mut h = segmented(420.0, Some(0));
    h.get_by_role_and_label(Role::RadioButton, "Beidseitig")
        .click();
    h.run_steps(2);
    assert_eq!(h.state().log, [1]);
}

#[test]
fn the_arrow_keys_move_between_the_segments() {
    let mut h = segmented(420.0, Some(0));
    h.get_by_role_and_label(Role::RadioButton, "Einseitig")
        .focus();
    h.run();
    let focused = |h: &Harness<'static, SegState>| -> Vec<String> {
        h.get_all_by_role(Role::RadioButton)
            .filter(|n| n.accesskit_node().is_focused())
            .filter_map(|n| n.accesskit_node().label())
            .collect()
    };
    h.key_press(Key::ArrowRight);
    h.run_steps(2);
    h.key_press(Key::ArrowRight);
    h.run_steps(2);
    h.key_press(Key::ArrowLeft);
    h.run_steps(2);
    assert_eq!(h.state().log, [1, 2, 1]);
    assert_eq!(focused(&h), ["Beidseitig"], "the focus follows the choice");
}

#[test]
fn a_narrow_group_keeps_the_names_for_the_screen_reader() {
    let h = segmented(150.0, Some(2));
    // Only the pictograms show, but each segment still has its name.
    h.get_by_role_and_label(Role::RadioButton, "Einseitig");
    h.get_by_role_and_label(Role::RadioButton, "Wenden");
}

// ---- Anchor9 ---------------------------------------------------------------------------------

struct AnchorState {
    value: Option<Anchor9>,
    log: Vec<Anchor9>,
}

fn anchor(value: Option<Anchor9>) -> Harness<'static, AnchorState> {
    harness(
        360.0,
        AnchorState {
            value,
            log: Vec::new(),
        },
        |ui, s, ctx| {
            let row = Row {
                label: "Ausrichtung",
                ..Row::default()
            };
            if let Some(a) = Anchor9Field::new("anchor", s.value).show(ui, ctx, &row) {
                s.value = Some(a);
                s.log.push(a);
            }
        },
        Lang::De,
    )
}

#[test]
fn a_point_of_the_grid_is_chosen_with_a_click() {
    let mut h = anchor(Some(Anchor9::Center));
    h.get_by_role_and_label(Role::RadioButton, "Unten rechts")
        .click();
    h.run_steps(2);
    assert_eq!(h.state().log, [Anchor9::BottomRight]);
}

#[test]
fn the_arrow_keys_move_over_the_grid_and_space_chooses() {
    let mut h = anchor(Some(Anchor9::Center));
    h.get_by_role_and_label(Role::RadioButton, "Mitte").focus();
    h.run();
    h.key_press(Key::ArrowUp);
    h.run_steps(2);
    h.key_press(Key::ArrowLeft);
    h.run_steps(2);
    assert!(h.state().log.is_empty(), "moving is not choosing");
    h.key_press(Key::Space);
    h.run_steps(2);
    assert_eq!(h.state().log, [Anchor9::TopLeft]);
    // The edge of the grid stops the move.
    h.key_press(Key::ArrowLeft);
    h.run_steps(2);
    h.key_press(Key::Space);
    h.run_steps(2);
    assert_eq!(h.state().log, [Anchor9::TopLeft, Anchor9::TopLeft]);
}

#[test]
fn every_point_has_a_name_in_both_languages() {
    for lang in [Lang::De, Lang::En] {
        let texts = Texts::new(lang);
        for anchor in Anchor9::ALL {
            let key = super::choice::anchor_name_key(anchor);
            assert!(texts.has(key), "{key} in {lang:?}");
        }
    }
}
