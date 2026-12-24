// SPDX-License-Identifier: GPL-3.0-or-later

//! Image snapshots of the core panels (`docs/specs/ui/README.md` 3.6, `panels-core.md` 13.1
//! no. 1): each panel of M9 in the group the standard workspace gives it, with
//! `booklet-saddle-16`, in the dark and the light look, in German, at 100 %. The image is the
//! group of the panel cut out of the shell, 1440 × 900 points; the workspaces as a whole are in
//! `shell_snapshots`.
//!
//! The panels of `panels-domain.md` 16.2 follow the same pattern with the recording the table
//! names, in the dark look, German; each of them again at 200 % UI scaling (a window of
//! 1440 × 900 pixels, 720 × 450 points, as `shell_snapshots` does with its smaller window) and
//! `marks_list` and `output` again in high contrast.
//! `variable_data_check` needs PD4 and is left out.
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
use spork_app::workspaces::{defaults, dock};
use spork_i18n::Lang;
use spork_model::{AssetId, AssetKind, AssetRef};
use spork_session::{
    DocId, Event, Exchange, MockSession, Recording, Request, Response, Settings, Slice, TaskId,
    TaskOutcome, TaskSpec, Theme,
};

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

fn shell_of(rec: Recording, theme: Theme) -> Shell {
    let mut connection = Connection::new(Box::new(MockSession::new(rec)), Instant::now());
    connection.bootstrap();
    // The answer to `GetSettings` is still on its way and would replace the look chosen here.
    connection.pump(Instant::now());
    connection.state_mut().settings = Settings {
        theme,
        ..Settings::default()
    };
    Shell::new(connection, Texts::new(Lang::De), None, Os::Linux)
}

fn theme_of(light: bool) -> Theme {
    if light { Theme::Light } else { Theme::Dark }
}

fn harness(light: bool) -> Harness<'static, Shell> {
    harness_of("booklet-saddle-16", light)
}

fn harness_of(name: &str, light: bool) -> Harness<'static, Shell> {
    harness_with(recording(name, &[booklet_document()]), theme_of(light), 1.0)
}

/// A window of 1440 × 900 pixels; `scale` is the factor of the display, so that at 200 % it has
/// 720 × 450 points.
fn harness_with(rec: Recording, theme: Theme, scale: f32) -> Harness<'static, Shell> {
    let mut h = Harness::builder()
        .with_size(Vec2::new(1440.0, 900.0) / scale)
        .with_pixels_per_point(scale)
        .with_theme(if theme == Theme::Light {
            egui::Theme::Light
        } else {
            egui::Theme::Dark
        })
        .with_context_setup(design::fonts::install)
        .build_ui_state(
            |ui, shell: &mut Shell| shell.ui(ui, &mut |_, _| {}),
            shell_of(rec, theme),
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

/// How a snapshot of a panel of `panels-domain.md` is drawn.
#[derive(Clone, Copy)]
struct Look {
    theme: Theme,
    scale: f32,
}

const DARK: Look = Look {
    theme: Theme::Dark,
    scale: 1.0,
};
const DARK_200: Look = Look {
    theme: Theme::Dark,
    scale: 2.0,
};
const CONTRAST: Look = Look {
    theme: Theme::HighContrast,
    scale: 1.0,
};

/// One snapshot of the table of `panels-domain.md` 16.2: the recording, the workspace the panel
/// is shown in, the panel and what has to be done before the picture.
struct Shot {
    name: &'static str,
    recording: &'static str,
    workspace: &'static str,
    panel: PanelId,
    setup: fn(&mut Harness<'static, Shell>),
}

fn nothing(_: &mut Harness<'static, Shell>) {}

/// The inspector on the mark `n` of the active layout.
fn select_mark(h: &mut Harness<'static, Shell>, n: u128) {
    {
        let state = h.state_mut().connection.state_mut();
        let doc = DocId(1);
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
}

fn select_text_mark(h: &mut Harness<'static, Shell>) {
    select_mark(h, 700);
}

fn select_barcode_mark(h: &mut Harness<'static, Shell>) {
    select_mark(h, 702);
}

/// The tickets read, on the tab of the records.
fn show_records(h: &mut Harness<'static, Shell>) {
    run(h, "panel.variable_data.reload", json!({}));
    run(h, "job.data.preview", json!({}));
}

fn show_fields(h: &mut Harness<'static, Shell>) {
    run(h, "panel.variable_data.reload", json!({}));
    run(h, "job.data.fields", json!({}));
}

/// The cross fold of 16 pages, chosen in the catalog.
fn choose_cross16(h: &mut Harness<'static, Shell>) {
    // At 200 % the row is below the fold of the catalog and not drawn, so it is chosen in a
    // larger window. (The panel "Signaturplan" below has a check box of the same name.)
    let size = h.ctx.content_rect().size();
    h.set_size(Vec2::new(1440.0, 900.0));
    h.run_steps(8);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Kreuzfalz 16-seitig")
        .click_accesskit();
    h.run_steps(8);
    h.set_size(size);
    h.run_steps(8);
}

/// The reader copy with the slider of the leaves at 1.5; the fold mode has no slider (PD2).
fn turn_to_one_and_a_half(h: &mut Harness<'static, Shell>) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Leseexemplar")
        .click_accesskit();
    h.run_steps(4);
    h.get_by_role(egui::accesskit::Role::Slider)
        .set_value_accesskit(1.5);
    h.run_steps(8);
}

/// The export is asked for; the findings of the recording open the popover at the button.
fn ask_for_export(h: &mut Harness<'static, Shell>) {
    run(h, "file.export", json!({ "doc": 1 }));
    h.run_steps(12);
    assert!(
        h.query_all_by_label_contains("Export nicht möglich")
            .next()
            .or_else(|| h.query_all_by_label_contains("Prüfungen nennen").next())
            .is_some(),
        "the popover of the checks is open"
    );
}

const MARKS_LIST: Shot = Shot {
    name: "marks_list",
    recording: "marks-custom",
    workspace: "impose",
    panel: PanelId::Marks,
    setup: nothing,
};

const INSPECTOR_MARK_TEXT: Shot = Shot {
    name: "inspector_mark_text",
    recording: "marks-custom",
    workspace: "impose",
    panel: PanelId::Inspector,
    setup: select_text_mark,
};

const INSPECTOR_MARK_BARCODE: Shot = Shot {
    name: "inspector_mark_barcode",
    recording: "vdp-tickets",
    workspace: "impose",
    panel: PanelId::Inspector,
    setup: select_barcode_mark,
};

const VARIABLE_DATA_RECORDS: Shot = Shot {
    name: "variable_data_records",
    recording: "vdp-tickets",
    workspace: "impose",
    panel: PanelId::VariableData,
    setup: show_records,
};

const VARIABLE_DATA_FIELDS: Shot = Shot {
    name: "variable_data_fields",
    recording: "vdp-tickets",
    workspace: "impose",
    panel: PanelId::VariableData,
    setup: show_fields,
};

const FOLD_EDITOR_CROSS16: Shot = Shot {
    name: "fold_editor_cross16",
    recording: "booklet-saddle-16",
    workspace: "folding",
    panel: PanelId::FoldEditor,
    setup: choose_cross16,
};

const FOLD_3D_HALF: Shot = Shot {
    name: "fold_3d_half",
    recording: "booklet-saddle-16",
    workspace: "folding",
    panel: PanelId::Fold3d,
    setup: turn_to_one_and_a_half,
};

const SIGNATURE_PLAN: Shot = Shot {
    name: "signature_plan",
    recording: "sig-auto-plan",
    workspace: "folding",
    panel: PanelId::SignaturePlan,
    setup: nothing,
};

const CREEP: Shot = Shot {
    name: "creep",
    recording: "sig-creep",
    workspace: "folding",
    panel: PanelId::Creep,
    setup: nothing,
};

const GANG: Shot = Shot {
    name: "gang",
    recording: "gang-mixed",
    workspace: "output",
    panel: PanelId::Gang,
    setup: nothing,
};

const TILING: Shot = Shot {
    name: "tiling",
    recording: "tiling-poster",
    workspace: "output",
    panel: PanelId::Tiling,
    setup: nothing,
};

const CUT_PLAN: Shot = Shot {
    name: "cut_plan",
    recording: "cards-step-repeat",
    workspace: "output",
    panel: PanelId::CutPlan,
    setup: nothing,
};

const OUTPUT: Shot = Shot {
    name: "output",
    recording: "export",
    workspace: "output",
    panel: PanelId::Output,
    setup: nothing,
};

const OUTPUT_EXPORT_POPOVER: Shot = Shot {
    name: "output_export_popover",
    recording: "issues",
    workspace: "output",
    panel: PanelId::Output,
    setup: ask_for_export,
};

const OUTPUT_PREVIEW: Shot = Shot {
    name: "output_preview",
    recording: "export",
    workspace: "output",
    panel: PanelId::OutputPreview,
    setup: nothing,
};

const STATS: Shot = Shot {
    name: "stats",
    recording: "booklet-saddle-16",
    workspace: "output",
    panel: PanelId::Stats,
    setup: nothing,
};

const REGISTRATION: Shot = Shot {
    name: "registration",
    recording: "duplex-registration",
    workspace: "output",
    panel: PanelId::Registration,
    setup: nothing,
};

const SEPARATIONS: Shot = Shot {
    name: "separations_placeholder",
    recording: "empty",
    workspace: "impose",
    panel: PanelId::Separations,
    setup: nothing,
};

/// The table of 16.2 without `variable_data_check` (PD4).
const DOMAIN_PANELS: [&Shot; 17] = [
    &MARKS_LIST,
    &INSPECTOR_MARK_TEXT,
    &INSPECTOR_MARK_BARCODE,
    &VARIABLE_DATA_RECORDS,
    &FOLD_EDITOR_CROSS16,
    &FOLD_3D_HALF,
    &SIGNATURE_PLAN,
    &CREEP,
    &GANG,
    &TILING,
    &CUT_PLAN,
    &OUTPUT,
    &OUTPUT_EXPORT_POPOVER,
    &OUTPUT_PREVIEW,
    &STATS,
    &REGISTRATION,
    &SEPARATIONS,
];

/// The one open document without a file: the output panels then list the files without a folder,
/// which is what the recording `export` answers.
fn unsaved_document() -> serde_json::Value {
    let mut doc = booklet_document();
    doc["path"] = serde_json::Value::Null;
    doc
}

/// Adds the exchange of the recording `export` for `request` when `rec` has none.
fn add_from_export(rec: &mut Recording, request: &Request) {
    if rec.exchanges.iter().any(|e| &e.request == request) {
        return;
    }
    let exchange = recording("export", &[])
        .exchanges
        .into_iter()
        .find(|e| &e.request == request)
        .expect("the export recording has the request");
    rec.exchanges.push(exchange);
}

/// What the panels around the one shown ask for and the recording of the shot does not hold, so
/// that no toast about a missing answer covers the picture: the output profiles, the list of the
/// output files, the press of the registration job and the task of the output preview. With
/// `finished` the preview is done at once (no worker renders the file, so the pages show
/// placeholders), else it keeps running.
fn with_answers(mut rec: Recording, finished: bool) -> Recording {
    add_from_export(
        &mut rec,
        &Request::ListAssets {
            kind: AssetKind::OutputProfile,
            query: None,
            layer: None,
        },
    );
    add_from_export(
        &mut rec,
        &Request::GetAsset {
            reference: AssetRef::new(
                AssetKind::OutputProfile,
                AssetId::new("output.pdf-x4").expect("an id"),
            ),
        },
    );
    add_from_export(
        &mut rec,
        &Request::GetSlice {
            doc: DocId(1),
            slice: Slice::OutputFiles { dir: None },
        },
    );
    let press = Request::GetAsset {
        reference: AssetRef::new(
            AssetKind::Press,
            AssetId::new("press.digital-32x45").expect("an id"),
        ),
    };
    let mut session = spork_session::Session::new(
        std::sync::Arc::new(spork_library::Library::builtin()),
        spork_session::Identity::default(),
    );
    rec.exchanges.push(Exchange {
        result: Ok(session.handle(press.clone()).expect("the built-in press")),
        request: press,
        events: Vec::new(),
    });
    let layout = rec
        .exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::View { view }) => view.active_layout,
            _ => None,
        })
        .expect("the view");
    let task = TaskId(90);
    let events = if finished {
        vec![Event::TaskFinished {
            task,
            outcome: TaskOutcome::Done {
                files: vec!["/nowhere/preview.pdf".to_owned()],
                issues: Vec::new(),
                result: None,
            },
        }]
    } else {
        Vec::new()
    };
    rec.exchanges.push(Exchange {
        request: Request::StartTask {
            task: Box::new(TaskSpec::PreviewSheet {
                doc: DocId(1),
                layout,
                sheet: 0,
            }),
        },
        result: Ok(Response::TaskStarted { task }),
        events,
    });
    rec
}

/// Draws the panel of `shot` and compares the group it is in with the baseline. The image of the
/// export popover takes the popover with it.
fn shoot(shot: &Shot, look: Look, image: &str) -> Result<(), String> {
    // The baselines of the panels in "impose" were drawn on the saved document; they keep it.
    let rec = if shot.workspace == "output" {
        with_answers(
            recording(shot.recording, &[unsaved_document()]),
            shot.panel == PanelId::OutputPreview,
        )
    } else {
        recording(shot.recording, &[booklet_document()])
    };
    // At 720 points the left dock of "impose" starts folded; the marks panel has its own
    // workspace with the dock open.
    let workspace = if look.scale > 1.0 && shot.panel == PanelId::Marks {
        "marks"
    } else {
        shot.workspace
    };
    let mut h = harness_with(rec, look.theme, look.scale);
    run(&mut h, "window.workspace", json!({ "id": workspace }));
    if shot.panel == PanelId::Separations {
        // Without the separation worker `window.panel` refuses it; a saved workspace can still
        // hold it, which is what this does.
        let layout = h
            .state_mut()
            .workspaces_mut()
            .get_mut(workspace)
            .expect("a standard workspace");
        dock::open(layout, shot.panel);
        h.run_steps(12);
    } else {
        run(
            &mut h,
            "window.panel",
            json!({ "panel": shot.panel.as_str() }),
        );
    }
    (shot.setup)(&mut h);
    let mut rect = {
        let layout = h
            .state()
            .workspaces()
            .get(workspace)
            .expect("a standard workspace");
        dock::leaves(layout)
            .into_iter()
            .find(|leaf| leaf.panel == shot.panel)
            .unwrap_or_else(|| panic!("{} is not in front in {}", shot.name, workspace))
            .rect
    };
    if shot.name == OUTPUT_EXPORT_POPOVER.name {
        // The popover lies over the panels beside its button.
        rect = egui::Rect::from_min_max(egui::Pos2::ZERO, h.ctx.content_rect().max);
    }
    let toasts: Vec<&str> = h
        .state()
        .toasts()
        .items()
        .iter()
        .map(|t| t.text.as_str())
        .collect();
    assert!(
        toasts.is_empty(),
        "{image}: a toast covers the picture: {toasts:?}"
    );
    common::snapshot_part(&mut h, image, look.theme == Theme::Light, rect)
}

/// Every one of `shots` in one look; `image` gives the name of the baseline.
fn shoot_all(shots: &[&Shot], look: Look, image: fn(&str) -> String) {
    for shot in shots {
        if let Err(reason) = shoot(shot, look, &image(&shot.name.replace('_', "-"))) {
            assert!(!require(), "no renderer for the image snapshot: {reason}");
            println!("SKIPPED: {reason}");
            return;
        }
    }
}

fn dark(name: &str) -> String {
    format!("panel-{name}-dark-de")
}

/// The marks panel (`panels-domain.md` 2.8, snapshot `marks_list`): a layout with a mark set,
/// marks above and below the content, a library mark with a change and a mark that is off.
#[test]
fn marks_list() {
    shoot_all(&[&MARKS_LIST], DARK, dark);
}

/// The inspector on a text mark of the layout (`inspector_mark_text`): the template with its
/// variables, the font and the preview of the first sheet.
#[test]
fn inspector_mark_text() {
    shoot_all(&[&INSPECTOR_MARK_TEXT], DARK, dark);
}

/// The inspector on a barcode of variable data (`inspector_mark_barcode`): the symbology, the
/// content from the record and the slot anchor.
#[test]
fn inspector_mark_barcode() {
    shoot_all(&[&INSPECTOR_MARK_BARCODE], DARK, dark);
}

#[test]
fn variable_data_records() {
    shoot_all(&[&VARIABLE_DATA_RECORDS], DARK, dark);
}

#[test]
fn variable_data_fields() {
    shoot_all(&[&VARIABLE_DATA_FIELDS], DARK, dark);
}

#[test]
fn fold_editor_cross16() {
    shoot_all(&[&FOLD_EDITOR_CROSS16], DARK, dark);
}

#[test]
fn fold_3d_half() {
    shoot_all(&[&FOLD_3D_HALF], DARK, dark);
}

#[test]
fn signature_plan() {
    shoot_all(&[&SIGNATURE_PLAN], DARK, dark);
}

#[test]
fn creep() {
    shoot_all(&[&CREEP], DARK, dark);
}

#[test]
fn gang() {
    shoot_all(&[&GANG], DARK, dark);
}

#[test]
fn tiling() {
    shoot_all(&[&TILING], DARK, dark);
}

#[test]
fn cut_plan() {
    shoot_all(&[&CUT_PLAN], DARK, dark);
}

#[test]
fn output() {
    shoot_all(&[&OUTPUT], DARK, dark);
}

#[test]
fn output_export_popover() {
    shoot_all(&[&OUTPUT_EXPORT_POPOVER], DARK, dark);
}

#[test]
fn output_preview() {
    shoot_all(&[&OUTPUT_PREVIEW], DARK, dark);
}

#[test]
fn stats() {
    shoot_all(&[&STATS], DARK, dark);
}

#[test]
fn registration() {
    shoot_all(&[&REGISTRATION], DARK, dark);
}

#[test]
fn separations_placeholder() {
    shoot_all(&[&SEPARATIONS], DARK, dark);
}

/// Every panel of 16.2 again at 200 % UI scaling.
#[test]
fn the_domain_panels_at_200_percent() {
    shoot_all(&DOMAIN_PANELS, DARK_200, |name| {
        format!("panel-{name}-200-dark-de")
    });
}

/// The marks panel and the output panel in high contrast.
#[test]
fn the_marks_and_output_panels_in_high_contrast() {
    shoot_all(&[&MARKS_LIST, &OUTPUT], CONTRAST, |name| {
        format!("panel-{name}-contrast-de")
    });
}

/// `panels-domain.md` 15.4 no. 1: the workspaces marks, folding and output load, each panel comes
/// at most once, and the main surface is at least 320 points wide in a window of 1440 × 900.
#[test]
fn workspace_defaults() {
    for id in ["marks", "folding", "output"] {
        let standard = defaults::workspace(id).unwrap_or_else(|| panic!("no workspace {id}"));
        let panels = standard.open_panels();
        let unique: std::collections::HashSet<_> = panels.iter().collect();
        assert_eq!(panels.len(), unique.len(), "{id}: a panel twice");

        let mut h = harness(false);
        run(&mut h, "window.workspace", json!({ "id": id }));
        let layout = h
            .state()
            .workspaces()
            .get(id)
            .expect("a standard workspace");
        let main = dock::leaves(layout)
            .into_iter()
            .find(|leaf| leaf.panel == layout.main)
            .unwrap_or_else(|| panic!("{id}: the main panel is not in front"));
        assert!(
            main.rect.width() >= dock::MAIN_MIN_WIDTH,
            "{id}: the main surface is {} points wide",
            main.rect.width()
        );
    }
}
