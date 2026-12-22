// SPDX-License-Identifier: GPL-3.0-or-later

//! Image snapshots of the core panels (`docs/specs/ui/README.md` 3.6, `panels-core.md` 13.1
//! no. 1): each panel of M9 in the group the standard workspace gives it, with
//! `booklet-saddle-16`, in the dark and the light look, in German, at 100 %. The image is the
//! group of the panel cut out of the shell, 1440 × 900 points; the workspaces as a whole are in
//! `shell_snapshots`.
//!
//! The shell runs on recordings of the session (`fixtures/mock-session/`); nothing here talks to
//! an engine or a worker.
//!
//! Policy via `SPORK_SNAPSHOTS`: unset or `lenient` writes the new image and a diff next to the
//! baseline, prints `WARNING: snapshot differs` and passes; without a renderer it prints
//! `SKIPPED: <reason>` and passes. `require` fails on a difference or a missing renderer.

mod common;

use std::time::Instant;

use common::{booklet_document, recording, require};
use egui::Vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use spork_app::commands::invocation::Invocation;
use spork_app::commands::keymap::Os;
use spork_app::design;
use spork_app::panels::PanelId;
use spork_app::session::Connection;
use spork_app::shell::chrome::Shell;
use spork_app::texts::Texts;
use spork_app::workspaces::dock;
use spork_i18n::Lang;
use spork_session::{MockSession, Settings, Theme};

/// The panels of M9, each with the workspace it is shown in.
const PANELS: [(&str, &str, PanelId); 11] = [
    ("start", "library", PanelId::Library),
    ("start", "drop_area", PanelId::DropArea),
    ("pages", "sources", PanelId::Sources),
    ("pages", "pages", PanelId::Pages),
    ("pages", "page_preview", PanelId::PagePreview),
    ("pages", "inspector", PanelId::Inspector),
    ("pages", "issues", PanelId::Issues),
    ("impose", "structure", PanelId::Structure),
    ("impose", "history", PanelId::History),
    ("impose", "suggestions", PanelId::Suggestions),
    ("impose", "sheet_strip", PanelId::SheetStrip),
];

fn shell_of(name: &str, light: bool) -> Shell {
    let rec = recording(name, &[booklet_document()]);
    let mut connection = Connection::new(Box::new(MockSession::new(rec)), Instant::now());
    connection.bootstrap();
    // The answer to `GetSettings` is still on its way and would replace the look chosen here.
    connection.pump(Instant::now());
    connection.state_mut().settings = Settings {
        theme: if light { Theme::Light } else { Theme::Dark },
        ..Settings::default()
    };
    Shell::new(connection, Texts::new(Lang::De), None, Os::Linux)
}

fn harness(light: bool) -> Harness<'static, Shell> {
    harness_of("booklet-saddle-16", light)
}

fn harness_of(name: &str, light: bool) -> Harness<'static, Shell> {
    let mut h = Harness::builder()
        .with_size(Vec2::new(1440.0, 900.0))
        .with_pixels_per_point(1.0)
        .with_theme(if light {
            egui::Theme::Light
        } else {
            egui::Theme::Dark
        })
        .with_context_setup(design::fonts::install)
        .build_ui_state(
            |ui, shell: &mut Shell| shell.ui(ui, &mut |_, _| {}),
            shell_of(name, light),
        );
    h.run_steps(12);
    h
}

fn run(h: &mut Harness<'static, Shell>, command: &str, args: serde_json::Value) {
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, &Invocation::with(command, args));
    h.run_steps(12);
}

/// Every panel in one look.
fn all(light: bool) {
    let look = if light { "light" } else { "dark" };
    for (workspace, name, panel) in PANELS {
        let mut h = harness(light);
        run(&mut h, "window.workspace", json!({ "id": workspace }));
        run(&mut h, "window.panel", json!({ "panel": name }));
        let rect = {
            let shell = h.state();
            let layout = shell
                .workspaces()
                .get(workspace)
                .expect("a standard workspace");
            dock::leaves(layout)
                .into_iter()
                .find(|leaf| leaf.panel == panel)
                .unwrap_or_else(|| panic!("{name} is not in front in {workspace}"))
                .rect
        };
        let image = format!("panel-{}-{look}-de", name.replace('_', "-"));
        if let Err(reason) = common::snapshot_part(&mut h, &image, light, rect) {
            assert!(!require(), "no renderer for the image snapshot: {reason}");
            println!("SKIPPED: {reason}");
            return;
        }
    }
}

#[test]
fn the_core_panels_in_the_dark_look() {
    all(false);
}

#[test]
fn the_core_panels_in_the_light_look() {
    all(true);
}

/// The marks panel (`panels-domain.md` 2.8, snapshot `marks_list`): a layout with a mark set,
/// marks above and below the content, a library mark with a change and a mark that is off, in
/// the dark look, in German.
#[test]
fn marks_list() {
    let mut h = harness_of("marks-custom", false);
    run(&mut h, "window.workspace", json!({ "id": "impose" }));
    run(&mut h, "window.panel", json!({ "panel": "marks" }));
    let rect = {
        let layout = h
            .state()
            .workspaces()
            .get("impose")
            .expect("a standard workspace");
        dock::leaves(layout)
            .into_iter()
            .find(|leaf| leaf.panel == PanelId::Marks)
            .expect("the marks panel is in front")
            .rect
    };
    if let Err(reason) = common::snapshot_part(&mut h, "panel-marks-list-dark-de", false, rect) {
        assert!(!require(), "no renderer for the image snapshot: {reason}");
        println!("SKIPPED: {reason}");
    }
}

/// The inspector on the mark `n` of the active layout of `name`, cut out of the impose workspace.
fn inspector_on_mark(name: &str, n: u128, image: &str) {
    let mut h = harness_of(name, false);
    run(&mut h, "window.workspace", json!({ "id": "impose" }));
    run(&mut h, "window.panel", json!({ "panel": "inspector" }));
    {
        let state = h.state_mut().connection.state_mut();
        let doc = spork_session::DocId(1);
        let layout = state
            .views
            .get(&doc)
            .and_then(|view| view.active_layout)
            .expect("an active layout");
        let view = state.views.get_mut(&doc).expect("the view of the document");
        view.selection = vec![spork_session::SelectionItem::Mark {
            layout,
            id: spork_model::MarkId(uuid::Uuid::from_u128(n)),
        }];
    }
    h.run_steps(24);
    // The head and the placement fold away: the image shows the content of the kind.
    for section in ["Marke", "Platzierung"] {
        // "Marke" is also the name of the tab, which comes first.
        h.query_all_by_label(section)
            .last()
            .expect("the heading of the section")
            .click_accesskit();
        h.run_steps(4);
    }
    let rect = {
        let layout = h
            .state()
            .workspaces()
            .get("impose")
            .expect("a standard workspace");
        dock::leaves(layout)
            .into_iter()
            .find(|leaf| leaf.panel == PanelId::Inspector)
            .expect("the inspector is in front")
            .rect
    };
    if let Err(reason) = common::snapshot_part(&mut h, image, false, rect) {
        assert!(!require(), "no renderer for the image snapshot: {reason}");
        println!("SKIPPED: {reason}");
    }
}

/// The inspector on a text mark of the layout (`panels-domain.md` 16.2, `inspector_mark_text`):
/// the template with its variables, the font and the preview of the first sheet.
#[test]
fn inspector_mark_text() {
    inspector_on_mark("marks-custom", 700, "panel-inspector-mark-text-dark-de");
}

/// The inspector on a barcode of variable data (`inspector_mark_barcode`): the symbology, the
/// content from the record and the slot anchor.
#[test]
fn inspector_mark_barcode() {
    inspector_on_mark("vdp-tickets", 702, "panel-inspector-mark-barcode-dark-de");
}

/// The panel "Variable Daten" (`panels-domain.md` 3) on the tab `command` shows, with the tickets read,
/// in the dark look, in German.
fn variable_data(command: &str, image: &str) {
    let mut h = harness_of("vdp-tickets", false);
    run(&mut h, "window.workspace", json!({ "id": "impose" }));
    run(&mut h, "panel.variable_data.reload", json!({}));
    run(&mut h, command, json!({}));
    let rect = {
        let layout = h
            .state()
            .workspaces()
            .get("impose")
            .expect("a standard workspace");
        dock::leaves(layout)
            .into_iter()
            .find(|leaf| leaf.panel == PanelId::VariableData)
            .expect("the panel is in front")
            .rect
    };
    if let Err(reason) = common::snapshot_part(&mut h, image, false, rect) {
        assert!(!require(), "no renderer for the image snapshot: {reason}");
        println!("SKIPPED: {reason}");
    }
}

#[test]
fn variable_data_records() {
    variable_data("job.data.preview", "panel-variable-data-records-dark-de");
}

#[test]
fn variable_data_fields() {
    variable_data("job.data.fields", "panel-variable-data-fields-dark-de");
}
