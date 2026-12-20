// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of what the panels show by default in the workspaces "Start", "Seiten" and
//! "Ausschießen" (`docs/specs/ui/panels-core.md` 12): the library with the templates only, the
//! tiles and the list of the pages panel, and the place filter of the findings.

use egui::{Role, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use spork_i18n::Lang;
use spork_session::{DocId, Settings};

use super::settings_tests::{Probe, rig_in_workspace, rig_on};
use super::tests::{recording_with_layout, recording_with_layouts};
use super::*;

fn go(h: &mut Harness<'static, Shell>, command: &str, args: serde_json::Value) {
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, &Invocation::with(command, args));
    h.run_steps(10);
}

/// The shell of the recording `issues` on `workspace` with the findings in front.
fn findings_in(workspace: &str) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on(
        recording_with_layouts("issues"),
        Lang::En,
        Settings::default(),
    );
    h.set_size(vec2(1440.0, 3200.0));
    go(&mut h, "window.workspace", json!({ "id": workspace }));
    go(&mut h, "window.panel", json!({ "panel": "issues" }));
    (h, probe)
}

fn findings(h: &Harness<'static, Shell>) -> Vec<String> {
    h.query_all_by_role(Role::ListItem)
        .filter_map(|node| node.accesskit_node().label())
        .filter(|label| {
            ["Error: ", "Warning: ", "Hint: "]
                .iter()
                .any(|s| label.starts_with(s))
        })
        .collect()
}

fn on_sheet(findings: &[String]) -> bool {
    findings.iter().any(|label| label.contains("Sheet 3"))
}

#[test]
fn the_findings_of_pages_show_sources_and_pages_until_the_filter_is_cleared() {
    let (mut h, _probe) = findings_in("pages");
    let shown = findings(&h);
    assert!(
        shown
            .iter()
            .any(|l| l.contains("The source file is missing.")),
        "{shown:?}"
    );
    assert!(
        shown.iter().any(|l| l.contains("The page has no bleed.")),
        "{shown:?}"
    );
    assert!(!on_sheet(&shown), "{shown:?}");

    h.get_by_role_and_label(Role::CheckBox, "Sources and pages only")
        .click();
    h.run_steps(8);
    assert!(on_sheet(&findings(&h)), "{:?}", findings(&h));
}

#[test]
fn the_findings_of_impose_show_every_place() {
    let (h, _probe) = findings_in("impose");
    assert!(on_sheet(&findings(&h)), "{:?}", findings(&h));
    assert!(
        h.query_by_role_and_label(Role::CheckBox, "Sources and pages only")
            .is_none()
    );
}

#[test]
fn the_pages_panel_keeps_a_look_for_each_workspace() {
    let (mut h, _probe) = rig_on(
        recording_with_layouts("issues"),
        Lang::En,
        Settings::default(),
    );
    go(&mut h, "window.workspace", json!({ "id": "pages" }));
    let look =
        |h: &Harness<'static, Shell>, w: &str| crate::panels::pages::look_of(&h.ctx, DocId(1), w);
    assert_eq!(look(&h, "pages"), Some((false, 160.0)));

    go(&mut h, "window.workspace", json!({ "id": "impose" }));
    go(&mut h, "window.panel", json!({ "panel": "pages" }));
    assert_eq!(look(&h, "impose"), Some((true, 112.0)));
    h.get_by_label("Grid").click();
    h.run_steps(8);
    assert_eq!(look(&h, "impose"), Some((false, 112.0)));

    go(&mut h, "window.workspace", json!({ "id": "pages" }));
    assert_eq!(look(&h, "pages"), Some((false, 160.0)));
    assert_eq!(look(&h, "impose"), Some((false, 112.0)));
}

#[test]
fn the_library_of_start_shows_the_templates_only() {
    let (h, _probe) = rig_in_workspace(recording_with_layout("library"), "start");
    assert!(h.query_by_role_and_label(Role::Tab, "Presses").is_none());
    assert!(h.query_by_role_and_label(Role::Tab, "Papers").is_none());
    // "New" is there twice: on the drop area and as a mode of the gallery.
    assert_eq!(h.query_all_by_label("New").count(), 2);
    h.get_by_label("Apply");
}

#[test]
fn save_as_template_shows_its_page_in_start() {
    let (mut h, _probe) = rig_in_workspace(recording_with_layout("library"), "start");
    go(&mut h, "file.save_as_template", json!({}));
    h.run_steps(6);
    assert!(
        h.query_by_label("Save template").is_some(),
        "the page is not shown"
    );
}
