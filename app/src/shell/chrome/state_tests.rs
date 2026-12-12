// SPDX-License-Identifier: GPL-3.0-or-later

//! Several windows and the state they keep (spec `ui/canvas` 12 and 15, test 15): the selection
//! belongs to the session and shows in every window, zoom, mode and overlays belong to the window,
//! and `workspace-state/<job-id>.json` outlives closing and opening the document.

use std::path::{Path, PathBuf};

use egui::Key;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use spork_session::{DocId, DocumentInfo};

use super::menu_tests::{canvas, select, shown, slot_item};
use super::settings_tests::rig_with_data;
use super::tests::{harness, recording_with_layout, wide};
use super::*;
use crate::canvas::{Change, Overlay, Overlays, Pair, Preset, WindowView, Zoom};
use crate::shell::windows::Key as WindowKey;

/// The job of the document the tests open (`tests::doc`).
const JOB: &str = "00000000-0000-0000-0000-000050000009";

fn file_of(data: &Path) -> PathBuf {
    data.join("workspace-state").join(format!("{JOB}.json"))
}

fn read(data: &Path) -> Value {
    let text = std::fs::read_to_string(file_of(data)).expect("the state file");
    serde_json::from_str(&text).expect("valid JSON")
}

fn write(data: &Path, text: &str) {
    std::fs::create_dir_all(data.join("workspace-state")).expect("the folder");
    std::fs::write(file_of(data), text).expect("the file");
}

fn run(h: &mut Harness<'static, Shell>, id: &str) {
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, &Invocation::with(id, json!({})));
    h.run_steps(4);
}

/// The document is closed: it is not in the list of documents any more.
fn close_document(h: &mut Harness<'static, Shell>) -> Vec<DocumentInfo> {
    let docs = std::mem::take(&mut h.state_mut().connection.state_mut().documents);
    h.run_steps(2);
    docs
}

/// The document is opened again.
fn reopen(h: &mut Harness<'static, Shell>, docs: Vec<DocumentInfo>) {
    h.state_mut().connection.state_mut().documents = docs;
    h.run_steps(4);
}

/// The window of a further window of the document in a harness of its own.
fn window(shell: Shell, key: WindowKey) -> Harness<'static, Shell> {
    let mut h = Harness::builder()
        .with_size(egui::vec2(900.0, 640.0))
        .with_context_setup(design::fonts::install)
        .build_ui_state(
            move |ui, shell: &mut Shell| shell.window_ui(ui, &key),
            shell,
        );
    h.run_steps(8);
    h
}

fn canvas_of<'a>(h: &'a Harness<'static, Shell>, key: &WindowKey) -> &'a Canvas {
    h.state()
        .canvases
        .get(&(Some(key.clone()), DocId(1)))
        .expect("a canvas of the window")
}

/// The zoom and the point in the middle of the surface of a canvas.
fn place(canvas: &Canvas) -> (f64, [f64; 2]) {
    let viewport = canvas.viewport.expect("a viewport");
    let centre = viewport.to_world(viewport.size.center());
    (viewport.percent(), [centre.x, centre.y])
}

fn near(a: (f64, [f64; 2]), b: (f64, [f64; 2])) {
    assert!((a.0 - b.0).abs() < 1e-6, "{a:?} {b:?}");
    assert!((a.1[0] - b.1[0]).abs() < 1e-6, "{a:?} {b:?}");
    assert!((a.1[1] - b.1[1]).abs() < 1e-6, "{a:?} {b:?}");
}

fn overlays_in(value: &Value) -> Vec<&str> {
    value["overlays"]
        .as_array()
        .expect("a list")
        .iter()
        .filter_map(Value::as_str)
        .collect()
}

#[test]
fn two_windows_share_the_selection_and_keep_their_own_view() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    run(&mut h, "window.new");
    let key = h.state().second_windows()[0].key();
    // The selection is the session's: one slot is selected for both windows.
    let item = slot_item(&h, 1);
    select(&mut h, &probe, vec![item]);
    // The main window zooms in and shows less.
    {
        let main = h.state_mut().canvases.get_mut(&(None, DocId(1))).unwrap();
        main.apply(Change::Preset(Preset::Minimal));
        main.apply(Change::Zoom(Zoom::In));
    }
    h.run_steps(4);
    let main = place(canvas(&h));

    let mut w = window(h.into_state(), key.clone());
    let selected: Vec<String> = w
        .query_all_by_role(Role::ListItem)
        .filter(|node| node.accesskit_node().is_selected() == Some(true))
        .filter_map(|node| node.accesskit_node().label())
        .collect();
    assert_eq!(selected.len(), 1, "{selected:?}");
    assert!(selected[0].starts_with("Slot 2,"), "{selected:?}");

    // What is the window's own is still what a new window has: the defaults, and the sheet
    // fitted to its own surface (the main window was zoomed in, so it is not at its fit).
    let other = canvas_of(&w, &key);
    assert_eq!(other.view, WindowView::default());
    let fitted = place(other);
    w.state_mut()
        .canvases
        .get_mut(&(Some(key.clone()), DocId(1)))
        .unwrap()
        .apply(Change::Zoom(Zoom::Fit));
    w.run_steps(3);
    near(place(canvas_of(&w, &key)), fitted);
    // Zooming this window moves this window's viewport only.
    w.state_mut()
        .canvases
        .get_mut(&(Some(key.clone()), DocId(1)))
        .unwrap()
        .apply(Change::Zoom(Zoom::In));
    w.run_steps(3);
    assert!(place(canvas_of(&w, &key)).0 > fitted.0);
    // The key `2` is the overview in the window that got it, and in that one only.
    w.key_press(Key::Num2);
    w.run_steps(4);
    assert_eq!(canvas_of(&w, &key).view.mode, canvas::Mode::Overview);
    let main_canvas = w.state().canvases.get(&(None, DocId(1))).unwrap();
    assert_eq!(main_canvas.view.mode, canvas::Mode::Sheet);
    assert_eq!(
        main_canvas.view.overlays,
        Overlays::preset(Preset::Minimal),
        "the overlays of the main window did not change"
    );
    near(place(main_canvas), main);
}

#[test]
fn the_state_of_a_window_survives_closing_and_opening_the_document() {
    let data = tempfile::tempdir().expect("a folder");
    let (mut h, _probe) = rig_with_data(recording_with_layout("nup-2x2-duplex"), data.path());
    h.run_steps(8);
    {
        let main = h.state_mut().canvases.get_mut(&(None, DocId(1))).unwrap();
        main.apply(Change::Preset(Preset::Minimal));
        main.apply(Change::Overlay(Overlay::Grid));
        main.apply(Change::Pair(Pair::SideBySide));
        main.apply(Change::Zoom(Zoom::In));
    }
    h.run_steps(4);
    h.state_mut()
        .canvases
        .get_mut(&(None, DocId(1)))
        .unwrap()
        .viewport
        .as_mut()
        .unwrap()
        .pan_by(37.0, -21.0);
    h.run_steps(2);
    let before = place(canvas(&h));
    let overlays = canvas(&h).view.overlays;
    assert!(
        !file_of(data.path()).exists(),
        "nothing is written while it is open"
    );

    let docs = close_document(&mut h);
    assert!(
        h.state().canvases.is_empty(),
        "the windows of the document are gone with it"
    );
    let text = std::fs::read_to_string(file_of(data.path())).expect("the file");
    let file = read(data.path());
    assert_eq!(file["version"], 1);
    assert_eq!(file["canvas"]["main"]["mode"], "sheet");
    assert_eq!(file["canvas"]["main"]["pair"], "side_by_side");
    let listed = overlays_in(&file["canvas"]["main"]);
    assert!(
        listed.contains(&"grid") && listed.contains(&"rulers"),
        "{listed:?}"
    );
    assert!(!listed.contains(&"folios"), "{listed:?}");
    // Ids and values, nothing of the job: not its name, not where it lies.
    assert!(
        !text.contains("booklet") && !text.contains("/jobs"),
        "{text}"
    );
    assert!(
        !data
            .path()
            .join("workspace-state")
            .join(format!("{JOB}.json.tmp"))
            .exists()
    );

    reopen(&mut h, docs);
    let after = canvas(&h);
    assert_eq!(after.view.overlays, overlays);
    assert_eq!(after.view.pair, Pair::SideBySide);
    near(place(after), before);
}

#[test]
fn quitting_writes_the_state_of_the_documents_that_are_open() {
    let data = tempfile::tempdir().expect("a folder");
    let (mut h, _probe) = rig_with_data(recording_with_layout("nup-2x2-duplex"), data.path());
    h.run_steps(8);
    h.state_mut()
        .canvases
        .get_mut(&(None, DocId(1)))
        .unwrap()
        .apply(Change::Preset(Preset::All));
    h.run_steps(2);
    h.state_mut().save_workspaces();
    let file = read(data.path());
    assert_eq!(
        overlays_in(&file["canvas"]["main"]).len(),
        Overlay::ALL.len()
    );
}

#[test]
fn a_file_that_cannot_be_read_gives_the_defaults_and_is_replaced() {
    let data = tempfile::tempdir().expect("a folder");
    write(data.path(), "{ this is not json");
    let (mut h, _probe) = rig_with_data(recording_with_layout("nup-2x2-duplex"), data.path());
    h.run_steps(8);
    assert_eq!(canvas(&h).view, WindowView::default());
    assert!(canvas(&h).viewport.is_some(), "the sheet is fitted");
    close_document(&mut h);
    let file = read(data.path());
    assert_eq!(file["canvas"]["main"]["mode"], "sheet");
}

#[test]
fn a_window_that_is_not_valid_gives_the_defaults_and_the_rest_of_the_file_stays() {
    let data = tempfile::tempdir().expect("a folder");
    write(
        data.path(),
        &json!({
            "version": 1,
            "parameters": [{ "name": "copies" }],
            "canvas": {
                "main": { "mode": 5, "overlays": ["rulers"] },
                "window-3": { "mode": "reader" }
            }
        })
        .to_string(),
    );
    let (mut h, _probe) = rig_with_data(recording_with_layout("nup-2x2-duplex"), data.path());
    h.run_steps(8);
    assert_eq!(canvas(&h).view, WindowView::default());
    close_document(&mut h);
    let file = read(data.path());
    assert_eq!(file["parameters"], json!([{ "name": "copies" }]));
    assert_eq!(file["canvas"]["main"]["mode"], "sheet");
    assert_eq!(
        file["canvas"]["window-3"]["mode"], "reader",
        "a window that was not open in this run is kept"
    );
}

#[test]
fn a_place_of_another_layout_is_not_used() {
    let data = tempfile::tempdir().expect("a folder");
    write(
        data.path(),
        &json!({
            "canvas": { "main": {
                "mode": "sheet",
                "place": {
                    "layout": "00000000-0000-0000-0000-0000000000ff",
                    "pair": "single",
                    "zoom_percent": 400.0,
                    "centre": [10.0, 10.0]
                }
            } }
        })
        .to_string(),
    );
    let (mut h, _probe) = rig_with_data(recording_with_layout("nup-2x2-duplex"), data.path());
    h.run_steps(8);
    let fitted = place(canvas(&h));
    let mut fresh = shown("nup-2x2-duplex").0;
    fresh.run_steps(2);
    near(fitted, place(canvas(&fresh)));
}

#[test]
fn a_further_window_keeps_its_own_state_in_the_file() {
    let data = tempfile::tempdir().expect("a folder");
    let (mut h, _probe) = rig_with_data(recording_with_layout("nup-2x2-duplex"), data.path());
    h.run_steps(8);
    run(&mut h, "window.new");
    let key = h.state().second_windows()[0].key();
    let mut w = window(h.into_state(), key.clone());
    w.state_mut()
        .canvases
        .get_mut(&(Some(key.clone()), DocId(1)))
        .unwrap()
        .apply(Change::Preset(Preset::All));
    w.run_steps(2);
    let mut h = harness(w.into_state(), wide());
    h.run_steps(2);
    let docs = close_document(&mut h);
    let file = read(data.path());
    assert_eq!(
        overlays_in(&file["canvas"]["window-2"]).len(),
        Overlay::ALL.len()
    );
    assert!(
        overlays_in(&file["canvas"]["main"]).len() < Overlay::ALL.len(),
        "the main window kept its own"
    );

    reopen(&mut h, docs);
    run(&mut h, "window.new");
    let key = h.state().second_windows()[0].key();
    assert_eq!(
        key,
        WindowKey::Second {
            doc: DocId(1),
            number: 2
        }
    );
    let w = window(h.into_state(), key.clone());
    assert_eq!(
        canvas_of(&w, &key).view.overlays,
        Overlays::preset(Preset::All)
    );
    assert_eq!(
        w.state()
            .canvases
            .get(&(None, DocId(1)))
            .unwrap()
            .view
            .overlays,
        Overlays::preset(Preset::Standard)
    );
}

// Review of the several windows (PR #22), round 1.

#[test]
fn what_a_further_window_showed_is_kept_when_it_is_closed_before_the_document() {
    let data = tempfile::tempdir().expect("a folder");
    let (mut h, _probe) = rig_with_data(recording_with_layout("nup-2x2-duplex"), data.path());
    h.run_steps(8);
    run(&mut h, "window.new");
    let key = h.state().second_windows()[0].key();
    let mut w = window(h.into_state(), key.clone());
    w.state_mut()
        .canvases
        .get_mut(&(Some(key.clone()), DocId(1)))
        .unwrap()
        .apply(Change::Preset(Preset::All));
    w.run_steps(2);
    let mut h = harness(w.into_state(), wide());
    h.run_steps(2);
    // The window goes first, the document after it.
    h.state_mut().close_window(&key);
    h.run_steps(2);
    assert!(
        !h.state()
            .canvases
            .contains_key(&(Some(key.clone()), DocId(1))),
        "the canvas of a closed window is dropped"
    );
    let docs = close_document(&mut h);
    let file = read(data.path());
    assert_eq!(
        overlays_in(&file["canvas"]["window-2"]).len(),
        Overlay::ALL.len(),
        "what the window showed is in the file: {file}"
    );

    // And a window of the same name that opens next time has it.
    reopen(&mut h, docs);
    run(&mut h, "window.new");
    let key = h.state().second_windows()[0].key();
    assert_eq!(
        key,
        WindowKey::Second {
            doc: DocId(1),
            number: 2
        }
    );
    let w = window(h.into_state(), key.clone());
    assert_eq!(
        canvas_of(&w, &key).view.overlays,
        Overlays::preset(Preset::All)
    );
}

#[test]
fn what_a_further_window_showed_is_written_when_the_program_ends_after_it_was_closed() {
    let data = tempfile::tempdir().expect("a folder");
    let (mut h, _probe) = rig_with_data(recording_with_layout("nup-2x2-duplex"), data.path());
    h.run_steps(8);
    run(&mut h, "window.new");
    let key = h.state().second_windows()[0].key();
    let mut w = window(h.into_state(), key.clone());
    w.state_mut()
        .canvases
        .get_mut(&(Some(key.clone()), DocId(1)))
        .unwrap()
        .apply(Change::Preset(Preset::Minimal));
    w.run_steps(2);
    let mut h = harness(w.into_state(), wide());
    h.run_steps(2);
    h.state_mut().close_window(&key);
    h.run_steps(2);
    h.state_mut().save_workspaces();
    let file = read(data.path());
    assert_eq!(
        overlays_in(&file["canvas"]["window-2"]).len(),
        Overlay::ALL
            .iter()
            .filter(|o| Overlays::preset(Preset::Minimal).contains(**o))
            .count(),
        "{file}"
    );
}
