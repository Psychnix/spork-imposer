// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the windows of their own: popouts and further windows of a document
//! (`shell.md` 3.4, 10 and 14 no. 7, 8).
//!
//! A test harness cannot open a second operating system window, so the window of a viewport is
//! drawn in a harness of its own: [`Shell::window_ui`] is what the callback of the viewport calls.

use egui::{Pos2, Rect, Role, ViewportEvent, ViewportId, ViewportInfo, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use spork_i18n::Lang;

use super::settings_tests::rig_on_docs;
use super::tests::{
    booklet, doc, harness, nothing, recording, recording_with_layout, shell_in, wide,
};
use super::*;
use crate::panels::Zone;
use crate::shell::windows::Key;

fn run(h: &mut Harness<'static, Shell>, id: &str) {
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, &Invocation::with(id, json!({})));
    h.run_steps(4);
}

/// A shell that has drawn its first frame: it shows the workspace of its document.
fn framed(lang: Lang) -> Shell {
    harness(booklet(lang), wide()).into_state()
}

/// The popout of a panel of the impose workspace.
fn popout(shell: &mut Shell, panel: PanelId) -> Key {
    popout_of(shell, "impose", panel)
}

/// The popout of a panel of the workspace `id`.
pub(super) fn popout_of(shell: &mut Shell, id: &str, panel: PanelId) -> Key {
    let workspace = shell.workspaces_mut().get_mut(id).expect("the workspace");
    dock::apply(workspace, DockAction::Popout(panel));
    Key::Popout {
        workspace: id.to_owned(),
        panel,
    }
}

/// The window of `key` in a harness of its own.
fn window(shell: Shell, key: Key) -> Harness<'static, Shell> {
    window_of(shell, key, vec2(520.0, 420.0))
}

/// The window of `key` in a harness of its own, `size` large.
pub(super) fn window_of(shell: Shell, key: Key, size: egui::Vec2) -> Harness<'static, Shell> {
    let mut h = Harness::builder()
        .with_size(size)
        .with_context_setup(design::fonts::install)
        .build_ui_state(
            move |ui, shell: &mut Shell| shell.window_ui(ui, &key),
            shell,
        );
    h.run_steps(6);
    h
}

fn title_of(plan: &Plan) -> Option<String> {
    plan.builder.title.clone()
}

fn plan_of<'a>(plans: &'a [Plan], key: &Key) -> &'a Plan {
    plans.iter().find(|p| p.key == *key).expect("a plan")
}

fn close(h: &mut Harness<'static, Shell>) {
    h.input_mut()
        .viewports
        .entry(ViewportId::ROOT)
        .or_default()
        .events
        .push(ViewportEvent::Close);
    h.run_steps(2);
}

#[test]
fn a_popout_is_a_window_with_the_panel_and_a_title() {
    let mut shell = framed(Lang::En);
    // A panel that is not built yet shows its title and the note about the later milestone.
    let key = popout(&mut shell, PanelId::CliGenerator);
    let plans = shell.plans();
    assert_eq!(plans.len(), 1);
    assert_eq!(
        title_of(plan_of(&plans, &key)).as_deref(),
        Some("CLI command generator – Spork Imposer")
    );
    let h = window(shell, key);
    h.get_by_label("This panel comes with a later milestone.");
}

#[test]
fn the_title_of_a_popout_is_german_in_german() {
    let mut shell = framed(Lang::De);
    let key = popout(&mut shell, PanelId::History);
    let plans = shell.plans();
    assert_eq!(
        title_of(plan_of(&plans, &key)).as_deref(),
        Some("Verlauf – Spork Imposer")
    );
}

#[test]
fn a_popout_is_not_in_the_dock_any_more_but_still_open() {
    let mut h = harness(booklet(Lang::En), wide());
    let key = popout(h.state_mut(), PanelId::Tasks);
    h.run_steps(4);
    // The Tasks panel is a tab of the bottom dock no more, and `window.panel` does not add a copy.
    assert_eq!(h.query_all_by_role_and_label(Role::Tab, "Tasks").count(), 0);
    assert!(h.state().open_panels().contains(&PanelId::Tasks));
    run_with(&mut h, "window.panel", json!({ "panel": "tasks" }));
    assert_eq!(h.query_all_by_role_and_label(Role::Tab, "Tasks").count(), 0);
    assert_eq!(h.state_mut().plans().len(), 1);
    assert_eq!(h.state_mut().plans()[0].key, key);
}

#[test]
fn the_popout_of_another_workspace_is_not_shown() {
    let mut shell = framed(Lang::En);
    let key = popout(&mut shell, PanelId::History);
    assert_eq!(shell.plans().len(), 1);
    let mut h = harness(shell, wide());
    run_with(&mut h, "window.workspace", json!({ "id": "marks" }));
    assert!(
        h.state_mut().plans().is_empty(),
        "{key:?} belongs to impose"
    );
    run_with(&mut h, "window.workspace", json!({ "id": "impose" }));
    assert_eq!(h.state_mut().plans().len(), 1);
}

fn run_with(h: &mut Harness<'static, Shell>, id: &str, args: serde_json::Value) {
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, &Invocation::with(id, args));
    h.run_steps(4);
}

#[test]
fn closing_a_popout_docks_the_panel_back_where_it_was() {
    let mut shell = framed(Lang::En);
    let key = popout(&mut shell, PanelId::Tasks);
    let mut h = window(shell, key.clone());
    close(&mut h);
    let workspace = h.state().workspaces().get("impose").unwrap();
    assert!(workspace.windows.is_empty());
    let (node, _) = workspace
        .dock
        .main_surface()
        .find_tab(&PanelId::Tasks)
        .unwrap();
    let main = dock::main_leaf(workspace).unwrap();
    assert_eq!(
        dock::zone_of(workspace.dock.main_surface(), node, main),
        Zone::Bottom
    );
    assert!(h.state_mut().plans().is_empty());
}

#[test]
fn a_popout_that_is_moved_keeps_its_place_in_the_workspace() {
    let mut shell = framed(Lang::En);
    let key = popout(&mut shell, PanelId::History);
    let opened = plan_of(&shell.plans(), &key).builder.position;
    let mut h = Harness::builder()
        .with_size(vec2(520.0, 420.0))
        .with_context_setup(design::fonts::install)
        .build_ui_state(
            {
                let key = key.clone();
                move |ui, shell: &mut Shell| shell.window_ui(ui, &key)
            },
            shell,
        );
    // The window system reports another place and size.
    {
        let info: &mut ViewportInfo = h.input_mut().viewports.entry(ViewportId::ROOT).or_default();
        info.outer_rect = Some(Rect::from_min_size(
            Pos2::new(300.0, 240.0),
            vec2(640.0, 520.0),
        ));
        info.inner_rect = Some(Rect::from_min_size(
            Pos2::new(301.0, 270.0),
            vec2(638.0, 489.0),
        ));
    }
    h.run_steps(3);
    let workspace = h.state().workspaces().get("impose").unwrap();
    let [x, y, w, height] = workspace.windows[0].rect;
    assert_eq!((x, y), (300.0, 240.0));
    assert_eq!((w, height), (638.0, 489.0));
    // The window system is still handed the place the window opened at: it is not moved again.
    assert_eq!(
        plan_of(&h.state_mut().plans(), &key).builder.position,
        opened
    );
}

#[test]
fn the_place_of_a_popout_is_part_of_the_layout_that_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let docs = [doc(1, Some("/jobs/booklet.spork"), false, false)];
    let mut shell = shell_in(
        recording("booklet-saddle-16"),
        &docs,
        Lang::En,
        Some(dir.path()),
    );
    let key = popout(&mut shell, PanelId::History);
    let mut h = harness(shell, wide());
    h.state_mut()
        .workspaces_mut()
        .get_mut("impose")
        .unwrap()
        .windows[0]
        .rect = [11.0, 22.0, 333.0, 444.0];
    h.run_steps(2);
    h.state_mut().save_workspaces();
    let text = std::fs::read_to_string(dir.path().join("workspaces/impose.json")).unwrap();
    assert!(text.contains("\"history\""), "{text}");
    assert!(text.contains("\"from\": \"right\""), "{text}");
    let _ = key;
    // A new start finds the window again.
    let shell = shell_in(
        recording("booklet-saddle-16"),
        &docs,
        Lang::En,
        Some(dir.path()),
    );
    let read = shell.workspaces().get("impose").unwrap();
    assert_eq!(read.windows.len(), 1);
    assert_eq!(read.windows[0].rect, [11.0, 22.0, 333.0, 444.0]);
}

#[test]
fn a_window_with_several_panels_has_a_tab_for_each() {
    let mut shell = framed(Lang::En);
    popout(&mut shell, PanelId::CliGenerator);
    shell.workspaces_mut().get_mut("impose").unwrap().windows[0]
        .panels
        .push(PanelId::Creep);
    let key = Key::Popout {
        workspace: "impose".to_owned(),
        panel: PanelId::CliGenerator,
    };
    let mut h = window(shell, key);
    // The tab and the body of the first panel (the panels not built yet show their title).
    assert_eq!(h.query_all_by_label("CLI command generator").count(), 2);
    assert_eq!(h.query_all_by_label("Creep").count(), 1);
    h.query_all_by_label("Creep").next().unwrap().click();
    h.run_steps(3);
    assert_eq!(h.query_all_by_label("Creep").count(), 2);
    assert_eq!(h.query_all_by_label("CLI command generator").count(), 1);
}

#[test]
fn a_new_window_is_titled_with_the_document_and_its_number() {
    let mut h = harness(booklet(Lang::En), wide());
    run(&mut h, "window.new");
    let windows = h.state().second_windows();
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].number, 2);
    let key = windows[0].key();
    let plans = h.state_mut().plans();
    assert_eq!(
        title_of(plan_of(&plans, &key)).as_deref(),
        Some("booklet (2) – Spork Imposer")
    );
}

#[test]
fn a_new_window_shows_the_canvas_alone() {
    let mut shell = framed(Lang::En);
    shell.second.push(Second::new(windows_doc(), 2));
    let key = Key::Second {
        doc: windows_doc(),
        number: 2,
    };
    let h = window(shell, key);
    assert!(h.query_all_by_role_and_label(Role::Tab, "Canvas").count() > 0);
    for name in ["Pages", "Structure", "Inspector", "Tasks"] {
        assert_eq!(
            h.query_all_by_role_and_label(Role::Tab, name).count(),
            0,
            "{name}"
        );
    }
}

fn windows_doc() -> DocId {
    DocId(1)
}

/// The window of `key` in a harness that reports the viewport of the window, as the window system
/// does, so what depends on the viewport behaves as it does in the application.
fn own_window(shell: Shell, key: Key) -> Harness<'static, Shell> {
    let viewport = key.viewport();
    let mut h = Harness::builder()
        .with_size(vec2(520.0, 420.0))
        .with_context_setup(design::fonts::install)
        .build_ui_state(
            move |ui, shell: &mut Shell| shell.window_ui(ui, &key),
            shell,
        );
    h.input_mut().viewport_id = viewport;
    h.input_mut().viewports.entry(viewport).or_default();
    h.run_steps(6);
    h
}

/// What a keyboard reports on Linux: Ctrl, which egui also counts as the command key.
fn ctrl() -> egui::Modifiers {
    egui::Modifiers {
        ctrl: true,
        command: true,
        ..egui::Modifiers::NONE
    }
}

fn two_documents() -> Shell {
    let docs = [
        doc(1, Some("/jobs/booklet.spork"), false, false),
        doc(2, Some("/jobs/second.spork"), false, false),
    ];
    harness(
        shell_in(recording("booklet-saddle-16"), &docs, Lang::En, None),
        wide(),
    )
    .into_state()
}

/// The text fields on the screen.
fn fields(h: &Harness<'static, Shell>) -> usize {
    h.query_all_by_role(Role::TextInput).count()
}

#[test]
fn the_shortcuts_work_in_a_popout() {
    let mut shell = framed(Lang::En);
    let key = popout(&mut shell, PanelId::History);
    let mut h = own_window(shell, key);
    assert!(!h.state().focus_mode());
    // `view.focus_mode` is Shift+Space.
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Space);
    h.run_steps(3);
    assert!(h.state().focus_mode());
}

#[test]
fn a_shortcut_in_a_further_window_acts_on_the_document_of_that_window() {
    let mut shell = two_documents();
    assert_eq!(shell.active(), Some(DocId(1)));
    shell.second.push(Second::new(DocId(2), 2));
    let key = Key::Second {
        doc: DocId(2),
        number: 2,
    };
    let mut h = own_window(shell, key);
    // `window.workspace` "marks" is Ctrl+Alt+4.
    let modifiers = egui::Modifiers {
        alt: true,
        ..ctrl()
    };
    h.key_press_modifiers(modifiers, egui::Key::Num4);
    h.run_steps(3);
    let shell = h.state();
    assert_eq!(
        shell.workspace_of.get(&DocId(2)).map(String::as_str),
        Some("marks")
    );
    assert_eq!(
        shell.workspace_of.get(&DocId(1)).map(String::as_str),
        Some(workspaces::DEFAULT),
        "the document of the main window is left alone"
    );
    assert_eq!(shell.active(), Some(DocId(1)), "and so is its tab");
}

#[test]
fn the_focus_mode_of_a_further_window_is_its_own() {
    let mut shell = framed(Lang::En);
    shell.second.push(Second::new(DocId(1), 2));
    dock::open(&mut shell.second[0].layout, PanelId::History);
    let key = Key::Second {
        doc: DocId(1),
        number: 2,
    };
    let mut h = own_window(shell, key);
    let tabs =
        |h: &Harness<'static, Shell>| h.query_all_by_role_and_label(Role::Tab, "History").count();
    assert!(tabs(&h) > 0, "the panel that was added to the window");
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Space);
    h.run_steps(3);
    assert!(h.state().second_windows()[0].focus_mode);
    assert!(
        !h.state().focus_mode(),
        "the main window is not in focus mode"
    );
    assert_eq!(tabs(&h), 0, "the window shows its canvas alone");
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Space);
    h.run_steps(3);
    assert!(!h.state().second_windows()[0].focus_mode);
    assert!(tabs(&h) > 0);
}

#[test]
fn a_panel_that_is_asked_for_in_a_further_window_opens_in_that_window() {
    let mut shell = framed(Lang::En);
    // A panel the workspace of the document does not show.
    let panel = crate::panels::registry::ALL
        .iter()
        .map(|(panel, _)| *panel)
        .find(|panel| *panel != PanelId::Canvas && !shell.open_panels().contains(panel))
        .expect("a panel that is not open");
    shell.second.push(Second::new(DocId(1), 2));
    let key = Key::Second {
        doc: DocId(1),
        number: 2,
    };
    let mut h = own_window(shell, key.clone());
    h.state_mut().second[0].focus_mode = true;
    let ctx = h.ctx.clone();
    let call = Invocation::with("window.panel", json!({ "panel": panel.as_str() }));
    h.state_mut().run_in(&ctx, &key, &call);
    h.run_steps(4);
    assert!(
        h.state().second_windows()[0]
            .layout
            .open_panels()
            .contains(&panel)
    );
    assert!(
        !h.state().second_windows()[0].focus_mode,
        "the docks come back for a panel that is asked for"
    );
    let title = Texts::new(Lang::En).get(&panel.title_key());
    assert!(h.query_all_by_role_and_label(Role::Tab, &title).count() > 0);
    assert!(
        !h.state().open_panels().contains(&panel),
        "the workspace of the document is left alone"
    );
}

#[test]
fn a_panel_in_a_popout_comes_to_the_front_of_its_window() {
    let mut shell = framed(Lang::En);
    popout(&mut shell, PanelId::History);
    shell.workspaces_mut().get_mut("impose").unwrap().windows[0]
        .panels
        .push(PanelId::Issues);
    let key = Key::Popout {
        workspace: "impose".to_owned(),
        panel: PanelId::History,
    };
    let ctx = Context::default();
    // Without a window system egui draws a viewport as a window inside the frame.
    ctx.set_embed_viewports(false);
    let call = Invocation::with("window.panel", json!({ "panel": PanelId::Issues.as_str() }));
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        // The window is shown in this frame, as the application does; else it is dropped.
        ui.ctx().show_viewport_deferred(
            key.viewport(),
            egui::ViewportBuilder::default(),
            |_, _| {},
        );
        shell.run(ui.ctx(), &call);
    });
    output.textures_delta.clear();
    assert_eq!(shell.window_tab.get(&key), Some(&1), "the tab of the panel");
    let commands = &output
        .viewport_output
        .get(&key.viewport())
        .expect("the window")
        .commands;
    assert!(
        commands
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::Minimized(false))),
        "{commands:?}"
    );
    assert!(
        commands
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::Focus)),
        "{commands:?}"
    );
}

#[test]
fn a_further_window_asks_for_the_slices_of_its_own_document() {
    let mut shell = two_documents();
    assert_eq!(shell.active(), Some(DocId(1)));
    let history = |shell: &Shell| {
        shell
            .connection
            .state()
            .store_of(DocId(2))
            .is_some_and(|store| store.get(&Slice::History).is_some())
    };
    assert!(!history(&shell), "the main window shows the first document");
    shell.second.push(Second::new(DocId(2), 2));
    let key = Key::Second {
        doc: DocId(2),
        number: 2,
    };
    let h = own_window(shell, key);
    assert!(
        history(h.state()),
        "so that Undo and Redo of this one are known"
    );
    assert_eq!(h.state().active(), Some(DocId(1)));
}

#[test]
fn the_palette_opens_in_the_window_that_asked_for_it() {
    let mut shell = framed(Lang::En);
    let key = popout(&mut shell, PanelId::History);
    let mut h = own_window(shell, key.clone());
    let without = fields(&h);
    h.key_press_modifiers(ctrl(), egui::Key::K);
    h.run_steps(4);
    assert!(h.state().palette().is_open());
    assert_eq!(h.state().overlay, key.viewport());
    assert_eq!(fields(&h), without + 1, "the search field of the palette");
    // Escape closes it there.
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(!h.state().palette().is_open());
    assert_eq!(fields(&h), without);
}

#[test]
fn a_palette_in_the_main_window_leaves_the_shortcuts_of_another_window_alone() {
    let mut shell = framed(Lang::En);
    let key = popout(&mut shell, PanelId::History);
    shell.palette.open();
    assert_eq!(shell.overlay, ViewportId::ROOT);
    let mut h = own_window(shell, key);
    assert!(!h.state().focus_mode());
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Space);
    h.run_steps(3);
    assert!(
        h.state().focus_mode(),
        "the shortcut works in the window that does not show the palette"
    );
    assert!(
        h.state().palette().is_open(),
        "the palette stays where it is"
    );
}

#[test]
fn a_palette_in_a_window_holds_back_the_shortcuts_of_that_window() {
    let mut shell = framed(Lang::En);
    let key = popout(&mut shell, PanelId::History);
    shell.palette.open();
    shell.overlay = key.viewport();
    let mut h = own_window(shell, key);
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Space);
    h.run_steps(3);
    assert!(
        !h.state().focus_mode(),
        "the keys belong to the search field of the palette"
    );
}

#[test]
fn the_search_field_of_the_palette_is_no_text_focus_only_in_its_own_window() {
    let mut shell = framed(Lang::En);
    let key = popout(&mut shell, PanelId::History);
    // The palette is in the main window; the window of the popout has a text field of its own
    // with the keyboard focus.
    shell.palette.open();
    let ctx = Context::default();
    let text_focus = |shell: &mut Shell| {
        let viewport = key.viewport();
        let mut input = egui::RawInput {
            viewport_id: viewport,
            ..egui::RawInput::default()
        };
        input.viewports.insert(viewport, ViewportInfo::default());
        let mut seen = None;
        let mut output = ctx.run_ui(input, |ui| {
            ui.ctx()
                .memory_mut(|memory| memory.request_focus(egui::Id::unique("a text field")));
            assert!(ui.ctx().egui_wants_keyboard_input());
            seen = Some(shell.facts(ui.ctx()).text_focus);
        });
        output.textures_delta.clear();
        seen.expect("a frame ran")
    };
    assert!(
        text_focus(&mut shell),
        "the text field of this window is text"
    );
    shell.overlay = key.viewport();
    assert!(
        !text_focus(&mut shell),
        "what has the focus in the window of the palette is its search field"
    );
}

#[test]
fn the_main_window_leaves_the_palette_to_the_window_that_has_it() {
    let mut shell = framed(Lang::En);
    let key = popout(&mut shell, PanelId::History);
    let mut h = harness(shell, wide());
    let without = fields(&h);
    h.state_mut().palette.open();
    h.state_mut().overlay = key.viewport();
    h.run_steps(4);
    assert_eq!(fields(&h), without, "the palette is in the other window");
    h.state_mut().overlay = ViewportId::ROOT;
    h.run_steps(4);
    assert_eq!(fields(&h), without + 1);
}

#[test]
fn the_palette_comes_back_to_the_main_window_with_the_window_it_was_in() {
    let mut shell = framed(Lang::En);
    let key = popout(&mut shell, PanelId::History);
    let mut h = own_window(shell, key.clone());
    h.key_press_modifiers(ctrl(), egui::Key::K);
    h.run_steps(3);
    assert_eq!(h.state().overlay, key.viewport());
    h.input_mut()
        .viewports
        .entry(key.viewport())
        .or_default()
        .events
        .push(ViewportEvent::Close);
    h.run_steps(2);
    assert_eq!(h.state().overlay, ViewportId::ROOT);
    assert!(
        h.state().palette().is_open(),
        "it stays open, in the main window"
    );
}

#[test]
fn the_palette_does_not_wait_in_a_window_that_is_not_shown_any_more() {
    let mut shell = framed(Lang::En);
    popout(&mut shell, PanelId::History);
    // The window of a popout of another workspace, which is not shown.
    let gone = Key::Popout {
        workspace: "marks".to_owned(),
        panel: PanelId::History,
    };
    shell.overlay = gone.viewport();
    shell.palette.open();
    shell.plans();
    assert_eq!(shell.overlay, ViewportId::ROOT);
}

#[test]
fn every_frame_of_the_main_window_asks_the_windows_of_their_own_for_one() {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    let mut shell = framed(Lang::En);
    let key = popout(&mut shell, PanelId::History);
    let shell = Arc::new(Mutex::new(shell));
    let ctx = Context::default();
    // Without a window system egui draws a viewport as a window inside the frame.
    ctx.set_embed_viewports(false);
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        crate::shell::show_windows(&shell, ui.ctx());
    });
    output.textures_delta.clear();
    let window = output
        .viewport_output
        .get(&key.viewport())
        .expect("the window is shown");
    assert_eq!(window.repaint_delay, Duration::ZERO);
}

#[test]
fn a_command_in_a_window_of_its_own_wakes_the_main_window() {
    use std::time::Duration;

    let mut shell = framed(Lang::En);
    let key = popout(&mut shell, PanelId::History);
    let ctx = Context::default();
    // A frame of the window of the popout in which Shift+Space is pressed.
    let frame = |shell: &mut Shell, events: Vec<egui::Event>| {
        let viewport = key.viewport();
        let mut input = egui::RawInput {
            viewport_id: viewport,
            events,
            ..egui::RawInput::default()
        };
        input.viewports.insert(viewport, ViewportInfo::default());
        let mut output = ctx.run_ui(input, |ui| shell.window_ui(ui, &key));
        output.textures_delta.clear();
        output.viewport_output[&ViewportId::ROOT].repaint_delay
    };
    assert_ne!(
        frame(&mut shell, Vec::new()),
        Duration::ZERO,
        "nothing was asked"
    );
    let press = egui::Event::Key {
        key: egui::Key::Space,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::SHIFT,
    };
    assert_eq!(frame(&mut shell, vec![press]), Duration::ZERO);
    assert!(shell.focus_mode(), "the command ran");
}

#[test]
fn the_keys_a_panel_claims_belong_to_its_window() {
    let ctx = Context::default();
    let other = ViewportId::from_hash_of("another window");
    let frame = |viewport: ViewportId, run: &mut dyn FnMut(&Context)| {
        let mut input = egui::RawInput {
            viewport_id: viewport,
            ..egui::RawInput::default()
        };
        input.viewports.insert(viewport, ViewportInfo::default());
        // Nothing of the frame is drawn: the textures it made are dropped on purpose.
        ctx.run_ui(input, |ui| run(ui.ctx())).textures_delta.clear();
    };
    frame(ViewportId::ROOT, &mut |ctx| {
        claim_key(ctx, egui::Key::Delete);
    });
    let mut seen = Vec::new();
    frame(other, &mut |ctx| seen = take_claims(ctx));
    assert!(seen.is_empty(), "{seen:?}");
    frame(ViewportId::ROOT, &mut |ctx| seen = take_claims(ctx));
    assert_eq!(seen, [egui::Key::Delete]);
}

#[test]
fn further_windows_are_numbered_and_a_closed_number_is_free_again() {
    let mut h = harness(booklet(Lang::En), wide());
    run(&mut h, "window.new");
    run(&mut h, "window.new");
    let numbers: Vec<u32> = h
        .state()
        .second_windows()
        .iter()
        .map(|s| s.number)
        .collect();
    assert_eq!(numbers, vec![2, 3]);
    let first = h.state().second_windows()[0].key();
    h.state_mut().close_window(&first);
    run(&mut h, "window.new");
    let numbers: Vec<u32> = h
        .state()
        .second_windows()
        .iter()
        .map(|s| s.number)
        .collect();
    assert_eq!(numbers, vec![3, 2]);
}

#[test]
fn a_window_closes_with_its_document() {
    let mut h = harness(booklet(Lang::En), wide());
    // A window of a document that is not open (any more).
    h.state_mut().second.push(Second::new(DocId(99), 2));
    run(&mut h, "window.new");
    h.run_steps(2);
    let docs: Vec<_> = h.state().second_windows().iter().map(|s| s.doc).collect();
    assert_eq!(
        docs,
        vec![windows_doc()],
        "only the window of the open document stays"
    );
}

#[test]
fn a_new_window_needs_a_document() {
    let mut h = harness(nothing(Lang::En), wide());
    run(&mut h, "window.new");
    assert!(h.state().second_windows().is_empty());
}

#[test]
fn closing_a_further_window_forgets_its_layout() {
    let mut shell = framed(Lang::En);
    shell.second.push(Second::new(windows_doc(), 2));
    let key = Key::Second {
        doc: windows_doc(),
        number: 2,
    };
    let mut h = window(shell, key);
    close(&mut h);
    assert!(h.state().second_windows().is_empty());
    assert!(h.state_mut().plans().is_empty());
}

#[test]
fn closing_a_further_window_forgets_its_canvas() {
    let mut shell = framed(Lang::En);
    shell.second.push(Second::new(windows_doc(), 2));
    let key = Key::Second {
        doc: windows_doc(),
        number: 2,
    };
    let mut h = window(shell, key.clone());
    let own = (Some(key.clone()), windows_doc());
    assert!(h.state().canvases.contains_key(&own), "the window made it");
    h.state_mut().close_window(&key);
    // The canvas holds the tile service of the window: its workers and its textures.
    assert!(!h.state().canvases.contains_key(&own));
}

#[test]
fn the_canvases_of_a_closed_document_are_dropped() {
    let mut h = harness(booklet(Lang::En), wide());
    h.run_steps(2);
    // Canvases of a document that is not open (any more), in the main window and in a further
    // one.
    let gone = DocId(99);
    let key = Key::Second {
        doc: gone,
        number: 2,
    };
    h.state_mut().canvases.insert((None, gone), Canvas::new());
    h.state_mut()
        .canvases
        .insert((Some(key), gone), Canvas::new());
    h.run_steps(2);
    let canvases = &h.state().canvases;
    assert!(
        !canvases.keys().any(|(_, doc)| *doc == gone),
        "{canvases:?}"
    );
    assert!(
        canvases.contains_key(&(None, windows_doc())),
        "the open document keeps its canvas"
    );
}

fn marks() -> Invocation {
    Invocation::with("window.workspace", serde_json::json!({ "id": "marks" }))
}

/// A further window of the second document that has the focus, with the menu bar of the system
/// on.
fn focused_second_window() -> (Harness<'static, Shell>, Key) {
    let mut shell = two_documents();
    shell.second.push(Second::new(DocId(2), 2));
    shell.set_native_menu(true);
    let key = Key::Second {
        doc: DocId(2),
        number: 2,
    };
    let mut h = own_window(shell, key.clone());
    h.input_mut().focused = true;
    h.run_steps(3);
    (h, key)
}

#[test]
fn the_window_that_has_the_focus_owns_the_menu_bar_of_the_system() {
    let (mut h, key) = focused_second_window();
    assert_eq!(h.state().native.focus, Some(key), "it took the focus over");
    assert!(
        h.state_mut().take_native_menus().is_some(),
        "and it hands over its menus"
    );
}

#[test]
fn a_window_without_the_focus_leaves_the_menu_bar_of_the_system_alone() {
    let (mut h, _) = focused_second_window();
    h.input_mut().focused = false;
    h.state_mut().native.focus = None;
    h.state_mut().take_native_menus();
    h.run_steps(3);
    assert_eq!(
        h.state().native.focus,
        None,
        "it did not take the focus over"
    );
    assert!(
        h.state_mut().take_native_menus().is_none(),
        "and it hands over no menus"
    );
}

#[test]
fn a_command_of_the_menu_bar_of_the_system_runs_in_the_window_that_has_the_focus() {
    let (mut h, _) = focused_second_window();
    let ctx = h.ctx.clone();
    h.state_mut().run_native(&ctx, [marks()]);
    h.run_steps(3);
    let shell = h.state();
    assert_eq!(
        shell.workspace_of.get(&DocId(2)).map(String::as_str),
        Some("marks"),
        "the document of the window that has the focus"
    );
    assert_eq!(
        shell.workspace_of.get(&DocId(1)).map(String::as_str),
        Some(workspaces::DEFAULT),
        "the document of the main window is left alone"
    );
    assert!(shell.native.calls.is_empty(), "and it ran once");
}

#[test]
fn the_main_window_leaves_the_commands_of_the_menu_bar_to_the_window_that_has_the_focus() {
    let mut shell = two_documents();
    shell.set_native_menu(true);
    shell.second.push(Second::new(DocId(2), 2));
    let mut h = harness(shell, wide());
    // The main window does not have the focus: the other window has it.
    h.input_mut().focused = false;
    h.state_mut().native.focus = Some(Key::Second {
        doc: DocId(2),
        number: 2,
    });
    h.state_mut().take_native_menus();
    let ctx = h.ctx.clone();
    h.state_mut().run_native(&ctx, [marks()]);
    h.run_steps(4);
    let shell = h.state();
    assert_eq!(shell.native.calls.len(), 1, "it waits for the other window");
    assert_eq!(
        shell.workspace_of.get(&DocId(1)).map(String::as_str),
        Some(workspaces::DEFAULT)
    );
    assert!(
        h.state_mut().take_native_menus().is_none(),
        "the menus are the ones of the other window"
    );
}

#[test]
fn the_menu_bar_of_the_system_goes_back_to_the_main_window_with_the_window_that_closes() {
    let (mut h, key) = focused_second_window();
    h.state_mut().close_window(&key);
    assert_eq!(h.state().native.focus, None);
    // The command that was waiting runs in the main window now.
    let ctx = h.ctx.clone();
    h.state_mut().run_native(&ctx, [marks()]);
    assert_eq!(h.state().native.calls.len(), 1);
}

#[test]
fn the_canvas_state_belongs_to_the_window_that_changed_it() {
    use crate::canvas::{Mode, Overlay};
    let mut shell = framed(Lang::En);
    shell.second.push(Second::new(DocId(1), 2));
    let key = Key::Second {
        doc: DocId(1),
        number: 2,
    };
    let mut h = own_window(shell, key.clone());
    // Key 4 is `view.mode.scheme`, pressed in the further window; a command run outside of a
    // window frame belongs to the main window.
    h.key_press(egui::Key::Num4);
    h.run_steps(3);
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::with("view.overlay.grid", json!({})));
    let own = h
        .state()
        .canvases
        .get(&(Some(key), DocId(1)))
        .expect("the canvas of the further window");
    assert_eq!(own.view.mode, Mode::Scheme);
    assert!(!own.view.overlays.contains(Overlay::Grid));
    let main = h
        .state()
        .canvases
        .get(&(None, DocId(1)))
        .expect("the canvas of the main window");
    assert_eq!(
        main.view.mode,
        Mode::Sheet,
        "the main window keeps its mode"
    );
    assert!(main.view.overlays.contains(Overlay::Grid));
}

#[test]
fn the_split_popover_shows_in_the_window_that_asked_and_waits_for_its_document() {
    let docs = [
        doc(1, Some("/jobs/booklet.spork"), false, false),
        doc(2, Some("/jobs/second.spork"), false, false),
    ];
    let (mut h, probe) = rig_on_docs(
        recording_with_layout("booklet-saddle-16"),
        Lang::En,
        Settings::default(),
        &docs,
    );
    h.run_steps(6);
    let mut view = h
        .state()
        .connection
        .state()
        .view(DocId(1))
        .cloned()
        .expect("the view");
    view.selection = vec![spork_session::SelectionItem::Page {
        id: spork_model::PageId(uuid::Uuid::from_u128(1000)),
    }];
    probe.view_changed(DocId(1), view);
    h.run_steps(6);
    // The main window shows the other document; the first one has a window of its own.
    h.state_mut().active = Some(DocId(2));
    h.state_mut().second.push(Second::new(DocId(1), 2));
    let key = Key::Second {
        doc: DocId(1),
        number: 2,
    };
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_in(&ctx, &key, &Invocation::new("pages.split_spreads"));
    h.run_steps(6);
    assert!(h.query_by_label("Split double pages").is_none());
    assert_eq!(h.state().active, Some(DocId(2)));

    let mut window = own_window(h.into_state(), key);
    window.get_by_label("Split double pages");
    window.get_by_role_and_label(Role::Button, "Cancel").click();
    window.run_steps(4);
    assert!(window.query_by_label("Split double pages").is_none());
    assert!(window.state().split.is_none());
}
