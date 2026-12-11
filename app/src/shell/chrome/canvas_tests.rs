// SPDX-License-Identifier: GPL-3.0-or-later

//! The header line of the canvas in the shell: what its controls ask of the session and what
//! they change in the window (spec `canvas.md` 1).

use egui::{Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use spork_i18n::Lang;
use spork_session::{DocId, Request, Settings, ViewChange};

use super::settings_tests::{Probe, click, rig, rig_on};
use super::tests::{doc, harness, recording_with_layout, shell_from, wide};
use super::*;

/// The shell of the booklet with a few frames behind it, so that the slices are there.
fn shown() -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig(Lang::En, Settings::default(), true);
    h.run_steps(6);
    probe.clear();
    (h, probe)
}

fn step(delta: i32) -> Request {
    Request::UpdateView {
        doc: DocId(1),
        change: ViewChange::StepSheet { delta },
    }
}

#[test]
fn the_header_names_the_place_of_the_sheet() {
    let (h, _) = shown();
    // "Sheet [1] / 2": the booklet has two sheets and the first one is shown.
    assert!(
        h.query_by_role_and_label(Role::TextInput, "Sheet")
            .is_some()
    );
    assert!(h.query_by_label("/ 2").is_some());
}

#[test]
fn the_arrows_run_the_commands_of_the_menu() {
    let (mut h, probe) = shown();
    click(&mut h, Role::Button, "›");
    assert!(
        probe.requests().contains(&step(1)),
        "{:?}",
        probe.requests()
    );
    // On the first sheet there is no way back.
    let back = h.get_by_role_and_label(Role::Button, "‹");
    assert!(back.accesskit_node().is_disabled());
}

#[test]
fn a_typed_sheet_number_shows_that_sheet() {
    let (mut h, probe) = shown();
    let field = h.get_by_role_and_label(Role::TextInput, "Sheet");
    field.click();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by_role_and_label(Role::TextInput, "Sheet")
        .type_text("2");
    h.key_press(Key::Enter);
    h.run_steps(4);
    let shown = probe.requests().into_iter().find_map(|r| match r {
        Request::UpdateView {
            change: ViewChange::Show { sheet, .. },
            ..
        } => Some(sheet),
        _ => None,
    });
    assert_eq!(shown, Some(1), "{:?}", probe.requests());
}

#[test]
fn the_view_mode_list_runs_the_mode_command() {
    let (mut h, _) = shown();
    // The window starts in sheet mode; choosing another one changes the window, not the session.
    click(&mut h, Role::ComboBox, "View mode");
    click(&mut h, Role::Button, "Overview");
    let canvas = h.state().canvases.get(&(None, DocId(1))).expect("a canvas");
    assert_eq!(canvas.view.mode, canvas::Mode::Overview);
}

#[test]
fn the_overlay_preset_list_takes_the_overlays_of_the_preset() {
    let (mut h, _) = shown();
    click(&mut h, Role::ComboBox, "Overlays");
    click(&mut h, Role::Button, "Minimal");
    let canvas = h.state().canvases.get(&(None, DocId(1))).expect("a canvas");
    assert_eq!(
        canvas.view.overlays,
        canvas::Overlays::preset(canvas::Preset::Minimal)
    );
}

#[test]
fn the_status_bar_says_when_page_images_cannot_be_shown() {
    // The tests have no render workers.
    let shell = shell_from(
        recording_with_layout("booklet-saddle-16"),
        &[doc(1, Some("/jobs/booklet.spork"), false, false)],
        Lang::En,
    );
    let h = harness(shell, wide());
    assert!(h.state().canvas.images_unavailable);
    assert!(
        h.query_all_by_label_contains("Page images unavailable")
            .next()
            .is_some()
    );
}

#[test]
fn the_imposition_pattern_reads_the_pages_and_asks_for_no_images() {
    let (mut h, probe) = rig_on(
        recording_with_layout("booklet-saddle-16"),
        Lang::En,
        Settings::default(),
    );
    h.run_steps(6);
    probe.clear();
    // In sheet mode the tests have no workers, so the status bar says no images can be shown.
    assert!(h.state().canvas.images_unavailable);
    h.state_mut()
        .canvases
        .get_mut(&(None, DocId(1)))
        .expect("a canvas")
        .view
        .mode = canvas::Mode::Scheme;
    h.run_steps(6);
    // The pattern is drawn from the sheet and the pages alone: nothing of it needs images.
    assert!(!h.state().canvas.images_unavailable);
    let pool = Request::GetSlice {
        doc: DocId(1),
        slice: canvas::scenes::pool(),
    };
    assert!(probe.requests().contains(&pool), "{:?}", probe.requests());
}
