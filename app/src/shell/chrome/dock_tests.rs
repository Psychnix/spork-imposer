// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the docks and workspaces in the frame (`shell.md` 14 no. 3, 5, 6, 16).

use egui::{Key, Modifiers, Role, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use spork_i18n::Lang;

use super::tests::{
    booklet, doc, harness, nothing, recording, shell_in, wide, workspace_list, workspace_toggled,
};
use super::*;
use crate::workspaces::defaults;

fn run(h: &mut Harness<'static, Shell>, id: &str, args: serde_json::Value) {
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, &Invocation::with(id, args));
    h.run_steps(4);
}

fn press(h: &mut Harness<'static, Shell>, key: Key, modifiers: Modifiers) {
    h.key_press_modifiers(modifiers, key);
    h.run_steps(4);
}

fn current(h: &Harness<'static, Shell>) -> Option<Area> {
    h.state().areas().current(&h.ctx)
}

/// Whether a tab of a dock has this name. The workspaces have tabs too, with names that are
/// also the names of panels ("Pages", "Marks", "Output"), so those are left out.
fn tab(h: &Harness<'static, Shell>, label: &str) -> bool {
    let all = h.query_all_by_role_and_label(Role::Tab, label).count();
    let workspaces = workspace_list(h)
        .query_all_by_role_and_label(Role::Tab, label)
        .count();
    all > workspaces
}

#[test]
fn the_impose_workspace_shows_its_panels_as_tabs() {
    let h = harness(booklet(Lang::En), wide());
    for name in [
        "Canvas",
        "Pages",
        "Structure",
        "Inspector",
        "Findings",
        "Sheet strip",
        "Tasks",
    ] {
        assert!(tab(&h, name), "{name}");
    }
    // The findings panel is built: it shows its switch for the check before the export.
    assert!(
        h.query_all_by_label("Check before export").count() > 0,
        "the findings panel draws its body"
    );
}

#[test]
fn a_panel_that_is_closed_opens_in_the_group_of_its_side_without_a_request() {
    let mut h = harness(booklet(Lang::En), wide());
    assert!(!tab(&h, "Library"));
    run(&mut h, "window.panel", json!({ "panel": "library" }));
    assert!(tab(&h, "Library"));
    assert!(h.state().open_panels().contains(&PanelId::Library));
    // Opening a panel changes the layout only: the recording does not hold a request for it, so
    // one would have shown as a toast.
    assert!(h.state().toasts().items().is_empty());
    // A second call does not open a second one: the panel is the active tab of its group.
    run(&mut h, "window.panel", json!({ "panel": "library" }));
    assert_eq!(
        h.state()
            .open_panels()
            .iter()
            .filter(|p| **p == PanelId::Library)
            .count(),
        1
    );
    assert!(h.state().toasts().items().is_empty());
}

#[test]
fn a_panel_that_is_open_gets_the_focus_and_is_not_closed() {
    let mut h = harness(booklet(Lang::En), wide());
    run(&mut h, "window.panel", json!({ "panel": "tasks" }));
    h.run_steps(4);
    assert!(tab(&h, "Tasks"));
    let focused = h
        .get_by_role_and_label(Role::Tab, "Tasks")
        .accesskit_node()
        .is_focused();
    assert!(focused, "the tab of the panel has the keyboard focus");
    assert!(h.state().open_panels().contains(&PanelId::Tasks));
}

#[test]
fn the_focus_mode_hides_the_docks_and_brings_them_back_as_they_were() {
    let mut h = harness(booklet(Lang::En), wide());
    let before = h.state().workspaces().get("impose").unwrap().fingerprint();
    assert!(tab(&h, "Inspector"));
    assert!(h.state().areas().present().contains(&Area::Right));
    run(&mut h, "view.focus_mode", json!({}));
    assert!(h.state().focus_mode());
    assert!(!tab(&h, "Inspector"), "the dock is hidden");
    let present = h.state().areas().present();
    assert!(!present.contains(&Area::Left));
    assert!(!present.contains(&Area::Right));
    assert!(!present.contains(&Area::Bottom));
    assert!(
        !present.contains(&Area::ToolOptions),
        "the tool options go too"
    );
    // The rows, the tool bar and the status bar stay, and the status bar says how to leave.
    for area in [
        Area::Title,
        Area::Documents,
        Area::Workspaces,
        Area::Toolbar,
        Area::Status,
    ] {
        assert!(present.contains(&area), "{area:?}");
    }
    h.get_by_label("Focus mode – Shift+Space ends it");
    // The main panel stays.
    assert!(present.contains(&Area::Main));
    run(&mut h, "view.focus_mode", json!({}));
    assert!(!h.state().focus_mode());
    assert!(tab(&h, "Inspector"));
    assert!(
        h.query_by_label("Focus mode – Shift+Space ends it")
            .is_none()
    );
    assert_eq!(
        h.state().workspaces().get("impose").unwrap().fingerprint(),
        before,
        "the layout is the same afterwards"
    );
}

#[test]
fn shift_space_switches_the_focus_mode() {
    let mut h = harness(booklet(Lang::En), wide());
    press(&mut h, Key::Space, Modifiers::SHIFT);
    assert!(h.state().focus_mode());
    press(&mut h, Key::Space, Modifiers::SHIFT);
    assert!(!h.state().focus_mode());
}

#[test]
fn f6_walks_through_the_areas_in_the_order_of_the_spec_and_round() {
    let mut h = harness(booklet(Lang::En), wide());
    let order = [
        Area::Title,
        Area::Documents,
        Area::Workspaces,
        Area::ToolOptions,
        Area::Toolbar,
        Area::Left,
        Area::Main,
        Area::Right,
        Area::Bottom,
        Area::Status,
    ];
    // Without a toast the cycle ends at the status bar and starts again at the title bar.
    assert_eq!(h.state().areas().present(), order);
    for expected in order.iter().chain([&Area::Title]) {
        press(&mut h, Key::F6, Modifiers::NONE);
        assert_eq!(current(&h), Some(*expected));
    }
    // And back with Shift+F6.
    press(&mut h, Key::F6, Modifiers::SHIFT);
    assert_eq!(current(&h), Some(Area::Status));
    press(&mut h, Key::F6, Modifiers::SHIFT);
    assert_eq!(current(&h), Some(Area::Bottom));
}

#[test]
fn a_toast_is_the_last_stop_of_f6() {
    let mut h = harness(booklet(Lang::En), wide());
    h.state_mut()
        .toast(Kind::Warning, "Something to read", None);
    h.run_steps(3);
    assert_eq!(h.state().areas().present().last(), Some(&Area::Toasts));
    let mut seen = Vec::new();
    for _ in 0..10 {
        press(&mut h, Key::F6, Modifiers::NONE);
        seen.push(current(&h));
    }
    assert_eq!(current(&h), Some(Area::Status), "{seen:?}");
    press(&mut h, Key::F6, Modifiers::NONE);
    assert_eq!(current(&h), Some(Area::Toasts));
    assert_eq!(
        h.state().toasts().items().len(),
        1,
        "the toast did not go away because it has the focus"
    );
    press(&mut h, Key::F6, Modifiers::NONE);
    assert_eq!(current(&h), Some(Area::Title), "no focus trap");
}

#[test]
fn f6_skips_what_is_not_on_the_screen() {
    // No document: the start workspace has a left dock and a right dock, no bottom dock.
    let mut h = harness(nothing(Lang::En), wide());
    let present = h.state().areas().present();
    assert!(present.contains(&Area::Left) && present.contains(&Area::Right));
    assert!(!present.contains(&Area::Bottom));
    for _ in 0..present.len() {
        press(&mut h, Key::F6, Modifiers::NONE);
        assert!(current(&h).is_some_and(|a| present.contains(&a)));
        assert_ne!(current(&h), Some(Area::Bottom));
    }
}

#[test]
fn the_separators_have_a_name_and_a_value() {
    for (lang, word) in [
        (Lang::En, "Separator between"),
        (Lang::De, "Trennbalken zwischen"),
    ] {
        let h = harness(booklet(lang), wide());
        // The crossing handles of the dock library are hidden; the bars are what a person can reach.
        let separators: Vec<_> = h
            .query_all_by_role(Role::Splitter)
            .filter(|node| !node.accesskit_node().is_hidden())
            .collect();
        // Left, right and bottom dock of the impose workspace, and the split of the right dock.
        assert_eq!(separators.len(), 4, "{lang}");
        for node in separators {
            let node = node.accesskit_node();
            let label = node.label().unwrap_or_default();
            assert!(label.starts_with(word), "{lang}: {label}");
            assert!(
                node.value().is_some_and(|v| v.ends_with(" %")),
                "{lang}: {label}: {:?}",
                node.value()
            );
        }
    }
}

#[test]
fn a_separator_moves_with_the_arrow_keys_and_stops_at_the_minimum() {
    let mut h = harness(booklet(Lang::En), wide());
    let fraction = |h: &Harness<'static, Shell>| {
        let workspace = h.state().workspaces().get("impose").unwrap();
        match &workspace.dock.main_surface()[egui_dock::NodeIndex::root()] {
            egui_dock::Node::Horizontal(split) | egui_dock::Node::Vertical(split) => {
                (split.fraction, split.rect)
            }
            other => panic!("{other:?}"),
        }
    };
    // The separator that is the first one in the tree.
    let first = h
        .query_all_by_role(Role::Splitter)
        .next()
        .expect("a separator");
    first.focus();
    h.run_steps(3);
    let (before, rect) = fraction(&h);
    press(&mut h, Key::ArrowRight, Modifiers::NONE);
    let (after, _) = fraction(&h);
    let width = rect.width();
    assert!(
        ((after - before) * width - 8.0).abs() < 0.5,
        "8 points, not {}",
        (after - before) * width
    );
    press(&mut h, Key::ArrowLeft, Modifiers::NONE);
    press(&mut h, Key::ArrowLeft, Modifiers::NONE);
    let (back, _) = fraction(&h);
    assert!(back < before);
    // `Home` goes to the least the neighbours allow.
    press(&mut h, Key::Home, Modifiers::NONE);
    let (least, _) = fraction(&h);
    assert!(least <= back);
    assert!(least * width >= 200.0 - 1.0, "a dock keeps its 200 points");
}

#[test]
fn a_layout_change_comes_back_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let docs = [doc(1, Some("/jobs/booklet.spork"), false, false)];
    let shell = shell_in(
        recording("booklet-saddle-16"),
        &docs,
        Lang::En,
        Some(dir.path()),
    );
    let mut h = harness(shell, wide());
    // Move the Pages panel from the left dock to the bottom dock.
    {
        let workspace = h.state_mut().workspaces_mut().get_mut("impose").unwrap();
        dock::apply(
            workspace,
            DockAction::MoveTo(PanelId::Pages, crate::panels::Zone::Bottom),
        );
    }
    h.run_steps(3);
    let moved = h.state().workspaces().get("impose").unwrap().fingerprint();
    // The program ends: what is waiting is written.
    h.state_mut().save_workspaces();
    assert!(dir.path().join("workspaces/impose.json").exists());
    drop(h);

    let shell = shell_in(
        recording("booklet-saddle-16"),
        &docs,
        Lang::En,
        Some(dir.path()),
    );
    let h = harness(shell, wide());
    assert_eq!(
        h.state().workspaces().get("impose").unwrap().fingerprint(),
        moved
    );
    let workspace = h.state().workspaces().get("impose").unwrap();
    let pages = dock::leaves(workspace)
        .into_iter()
        .find(|leaf| leaf.panel == PanelId::Pages)
        .expect("the panel is still in a group");
    assert_eq!(
        pages.zone,
        crate::panels::Zone::Bottom,
        "it stays where it was moved to"
    );
    assert!(tab(&h, "Pages"));
}

#[test]
fn fitting_the_dock_to_a_small_window_does_not_write_over_an_unreadable_file() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("workspaces");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("impose.json");
    std::fs::write(&file, "{ not a workspace").unwrap();
    let docs = [doc(1, Some("/jobs/booklet.spork"), false, false)];
    let shell = shell_in(
        recording("booklet-saddle-16"),
        &docs,
        Lang::En,
        Some(dir.path()),
    );
    let loaded = shell.workspaces().get("impose").unwrap().fingerprint();
    let mut h = harness(shell, Vec2::new(760.0, 600.0));
    let fitted = h.state().workspaces().get("impose").unwrap().fingerprint();
    assert_ne!(
        loaded, fitted,
        "the dock made the layout fit the small window"
    );
    // A long time later nothing is written: the user changed nothing.
    let later = Instant::now() + std::time::Duration::from_secs(10);
    h.state_mut().workspaces_mut().flush(later);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "{ not a workspace",
        "the file the user may still want to repair is kept"
    );
    // A change of the user is saved, also in this window.
    {
        let workspace = h.state_mut().workspaces_mut().get_mut("impose").unwrap();
        dock::close(workspace, PanelId::Inspector);
    }
    h.run_steps(3);
    h.state_mut().workspaces_mut().flush(later);
    assert_ne!(
        std::fs::read_to_string(&file).unwrap(),
        "{ not a workspace",
        "now the layout is the user's"
    );
}

#[test]
fn reset_puts_the_layout_back_and_deletes_the_file_of_a_standard_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let docs = [doc(1, Some("/jobs/booklet.spork"), false, false)];
    let shell = shell_in(
        recording("booklet-saddle-16"),
        &docs,
        Lang::En,
        Some(dir.path()),
    );
    let mut h = harness(shell, wide());
    let standard = defaults::workspace("impose").unwrap().fingerprint();
    {
        let workspace = h.state_mut().workspaces_mut().get_mut("impose").unwrap();
        dock::close(workspace, PanelId::Inspector);
        dock::apply(workspace, DockAction::Popout(PanelId::History));
    }
    h.run_steps(3);
    h.state_mut().save_workspaces();
    assert!(dir.path().join("workspaces/impose.json").exists());
    assert!(!tab(&h, "Inspector"));

    run(&mut h, "window.workspace.reset", json!({}));
    assert!(tab(&h, "Inspector"));
    assert!(
        tab(&h, "History"),
        "the popout is closed and the panel is back"
    );
    assert_eq!(
        h.state().workspaces().get("impose").unwrap().fingerprint(),
        standard
    );
    assert!(!dir.path().join("workspaces/impose.json").exists());
    h.get_by_label("Workspace \"Impose\" was reset.");
}

#[test]
fn save_as_makes_a_workspace_of_its_own_that_becomes_the_active_one() {
    let dir = tempfile::tempdir().unwrap();
    let docs = [doc(1, Some("/jobs/booklet.spork"), false, false)];
    let shell = shell_in(
        recording("booklet-saddle-16"),
        &docs,
        Lang::En,
        Some(dir.path()),
    );
    let mut h = harness(shell, wide());
    run(&mut h, "window.workspace.save_as", json!({}));
    // The popover offers "<name> 2" in its field.
    let field = h.get_by_label("Name of the workspace");
    assert_eq!(field.accesskit_node().value().as_deref(), Some("Impose 2"));
    press(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(3);
    assert!(
        h.query_by_label("Name of the workspace").is_none(),
        "the popover closes"
    );
    assert_eq!(
        workspace_toggled(&h, "Impose 2"),
        Some(egui::accesskit::Toggled::True)
    );
    let files: Vec<_> = std::fs::read_dir(dir.path().join("workspaces"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("user-"))
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    // The standard workspace is not touched.
    assert!(!dir.path().join("workspaces/impose.json").exists());
}

#[test]
fn escape_closes_the_save_as_popover_without_saving() {
    let mut h = harness(booklet(Lang::En), wide());
    run(&mut h, "window.workspace.save_as", json!({}));
    h.get_by_label("Name of the workspace");
    press(&mut h, Key::Escape, Modifiers::NONE);
    assert!(h.query_by_label("Name of the workspace").is_none());
    assert_eq!(h.state().workspaces().entries(h.state().texts()).len(), 7);
}

#[test]
fn an_unknown_panel_in_a_file_is_removed_and_told() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("workspaces");
    std::fs::create_dir_all(&folder).unwrap();
    let text = defaults::workspace("impose")
        .unwrap()
        .to_json()
        .replace("\"inspector\"", "\"bogus\"");
    std::fs::write(folder.join("impose.json"), text).unwrap();
    let docs = [doc(1, Some("/jobs/booklet.spork"), false, false)];
    let shell = shell_in(
        recording("booklet-saddle-16"),
        &docs,
        Lang::En,
        Some(dir.path()),
    );
    let h = harness(shell, wide());
    h.get_by_label("Panel \"bogus\" is unknown and was removed.");
    assert!(!tab(&h, "Inspector"));
    assert!(!h.state().open_panels().contains(&PanelId::Inspector));
}

#[test]
fn a_file_that_cannot_be_read_is_ignored_and_not_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("workspaces");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("impose.json"), "{ not a workspace").unwrap();
    let docs = [doc(1, Some("/jobs/booklet.spork"), false, false)];
    let shell = shell_in(
        recording("booklet-saddle-16"),
        &docs,
        Lang::En,
        Some(dir.path()),
    );
    let mut h = harness(shell, wide());
    h.get_by_label("The workspace \"impose.json\" could not be read. The standard layout is used.");
    assert!(tab(&h, "Inspector"), "the standard layout holds");
    std::thread::sleep(std::time::Duration::from_millis(1100));
    h.run_steps(3);
    assert_eq!(
        std::fs::read_to_string(folder.join("impose.json")).unwrap(),
        "{ not a workspace",
        "nothing is written before the user changes something"
    );
}

#[test]
fn the_workspace_menu_lists_save_as_and_reset() {
    let mut h = harness(booklet(Lang::En), wide());
    h.get_by_role_and_label(Role::Button, "Workspace").click();
    h.run_steps(3);
    h.get_by_label("Save workspace as…");
    h.get_by_label("Reset workspace");
}

#[test]
fn every_dock_text_is_there_in_german_too() {
    let mut h = harness(booklet(Lang::De), wide());
    for name in [
        "Struktur",
        "Inspector",
        "Prüfungen",
        "Bogenleiste",
        "Aufgaben",
    ] {
        assert!(tab(&h, name), "{name}");
    }
    run(&mut h, "view.focus_mode", json!({}));
    h.get_by_label("Fokusmodus – Umschalt+Leertaste beendet");
}

/// The tabs of the docks are found by their role, and the keyboard reaches them.
#[test]
fn the_tabs_of_a_dock_are_reached_with_the_keyboard() {
    let mut h = harness(booklet(Lang::En), wide());
    let tab = h.get_by_role_and_label(Role::Tab, "Inspector");
    tab.focus();
    h.run_steps(2);
    assert!(
        h.get_by_role_and_label(Role::Tab, "Inspector")
            .accesskit_node()
            .is_focused()
    );
    let size = Vec2::splat(1.0);
    let _ = size;
    press(&mut h, Key::Tab, Modifiers::NONE);
    assert!(
        h.ctx.memory(egui::Memory::focused).is_some(),
        "the focus moves on and is not lost"
    );
}
