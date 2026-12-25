// SPDX-License-Identifier: GPL-3.0-or-later

//! `feature_reachability` (`docs/specs/ui/panels-domain.md` 16.1): the check list as data. For
//! every row the named commands are registered and the named panel shows the named field, under
//! its German text, in the accessibility tree of a [`MockSession`] shell. Rows that cannot be
//! checked here are listed with a reason ([`Check::Skip`]); what is not reachable yet is listed
//! as [`Check::MissingCmd`] or [`Check::Unwired`]. The test prints both lists.

use std::collections::HashMap;

use egui::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use spork_i18n::Lang;
use spork_session::{DocId, Recording, SelectionItem, Settings, ViewState};

use super::settings_tests::{Probe, rig_on};
use super::tests::{recording_with_layout, recording_with_layouts};
use super::*;
use crate::commands::{dispatch, registry};
use crate::texts::Texts;

/// A panel in a state in which its fields are on show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Scene {
    /// A panel of the workspace `impose` on a recording.
    Panel(&'static str, &'static str, &'static str),
    /// A tab of the inspector: recording and tab key.
    Inspector(&'static str, &'static str),
    /// The inspector on the mark `n` of `marks-custom`.
    Mark(u128),
    /// The library editor on a copy of a built-in press.
    PressEditor,
}

/// One thing a row asks for.
#[derive(Clone, Copy, Debug)]
enum Check {
    /// These commands are registered.
    Cmd(&'static [&'static str]),
    /// The scene shows a widget labelled with the German text of each key.
    Field(Scene, &'static [&'static str]),
    /// Not checked here.
    Skip(&'static str),
    /// A command that the row names and that is missing. The test fails when it gets
    /// registered, so that the entry is replaced.
    MissingCmd(&'static str, &'static str),
    /// Commands that are registered and do nothing yet, with what is missing. The test fails
    /// when one of them is wired, so that the entry is replaced.
    Unwired(&'static [&'static str], &'static str),
}

use Check::{Cmd, Field, MissingCmd, Skip, Unwired};

const SOURCES: Scene = Scene::Panel("impose", "sources", "booklet-saddle-16");
const PAGES: Scene = Scene::Panel("impose", "pages", "booklet-saddle-16");
const STRUCTURE: Scene = Scene::Panel("impose", "structure", "booklet-saddle-16");
const LIBRARY: Scene = Scene::Panel("impose", "library", "booklet-saddle-16");
const ISSUES: Scene = Scene::Panel("impose", "issues", "issues");
const VARIABLE: Scene = Scene::Panel("impose", "variable_data", "vdp-tickets");
const STATS: Scene = Scene::Panel("impose", "stats", "booklet-saddle-16");
const REGISTRATION: Scene = Scene::Panel("impose", "registration", "duplex-registration");
const FOLD_EDITOR: Scene = Scene::Panel("folding", "fold_editor", "booklet-saddle-16");
const FOLD_3D: Scene = Scene::Panel("folding", "fold_3d", "booklet-saddle-16");
const SIGNATURE_PLAN: Scene = Scene::Panel("folding", "signature_plan", "sig-auto-plan");
const CREEP: Scene = Scene::Panel("folding", "creep", "sig-creep");
const GANG: Scene = Scene::Panel("output", "gang", "gang-mixed");
const TILING: Scene = Scene::Panel("output", "tiling", "tiling-poster");
const CUT_PLAN: Scene = Scene::Panel("output", "cut_plan", "cards-step-repeat");
const OUTPUT: Scene = Scene::Panel("output", "output", "export");
const OUTPUT_VDP: Scene = Scene::Panel("output", "output", "vdp-tickets");
const PREVIEW: Scene = Scene::Panel("output", "output_preview", "export");

// With one product its fields stand in the job tab of the inspector.
const PRODUCT: Scene = Scene::Inspector("booklet-saddle-16", "panel-inspector-tab-job");
const PRODUCT_FOLDED: Scene = Scene::Inspector("folded-flyer-6", "panel-inspector-tab-job");
const PAGE: Scene = Scene::Inspector("booklet-saddle-16", "panel-inspector-tab-page");
const SHEET: Scene = Scene::Inspector("book-perfect-cover", "panel-inspector-tab-sheet");
// The bleed of a slot is a field of the slots of a free montage.
const SLOT_MANUAL: Scene = Scene::Inspector("manual-free", "panel-inspector-tab-slot");
const SLOT: Scene = Scene::Inspector("book-perfect-cover", "panel-inspector-tab-slot");
const LAYOUT_SIG: Scene = Scene::Inspector("sig-creep", "panel-inspector-tab-layout");
const LAYOUT_GRID: Scene = Scene::Inspector("cards-step-repeat", "panel-inspector-tab-layout");
const LAYOUT_STACK: Scene = Scene::Inspector("cut-stack-cards", "panel-inspector-tab-layout");

const PRESS_EDITOR: Scene = Scene::PressEditor;

// Marks of `marks-custom`: a text mark, registration, centre and crop marks.
const MARK_TEXT: Scene = Scene::Mark(700);
const MARK_CROP: Scene = Scene::Mark(703);

const MARKS_ADD: &[&str] = &[
    "marks.add.crop",
    "marks.add.bleed",
    "marks.add.fold",
    "marks.add.collating",
    "marks.add.registration",
    "marks.add.center",
    "marks.add.side_lay",
    "marks.add.gripper",
    "marks.add.color_bar",
    "marks.add.sheet_info",
    "marks.add.text",
    "marks.add.numbering",
    "marks.add.barcode",
    "marks.add.shape",
    "marks.add.image",
    "marks.add.pdf",
    "marks.add.cutter_registration",
];

const ALIGN: &[&str] = &[
    "sheet.align.left",
    "sheet.align.center_h",
    "sheet.align.right",
    "sheet.align.top",
    "sheet.align.center_v",
    "sheet.align.bottom",
    "sheet.align.distribute_h",
    "sheet.align.distribute_v",
];

const WORK_STYLES: &[&str] = &[
    "sheet.work_style.simplex",
    "sheet.work_style.work_and_back",
    "sheet.work_style.work_and_turn",
    "sheet.work_style.work_and_tumble",
    "sheet.work_style.perfecting",
    "sheet.work_style.work_and_twist",
];

/// The check list of 16.1, one entry per line of the table.
const TABLE: &[(&str, &[Check])] = &[
    (
        "A01",
        &[
            Cmd(&["file.add_sources"]),
            Skip("password prompt: only for an encrypted source (panels-core.md 2)"),
        ],
    ),
    (
        "A02",
        &[
            Cmd(&["file.add_sources"]),
            Skip("file filter of the system dialog"),
        ],
    ),
    (
        "A05",
        &[
            Cmd(&["pages.add"]),
            Skip("drag and drop: canvas.md 11, panels-core.md 2, 3"),
        ],
    ),
    ("A06", &[Cmd(&["file.check_links", "file.replace_source"])]),
    ("A07", &[Skip("files.md: notice of a changed source")]),
    ("A08", &[Field(SOURCES, &["panel-sources-details"])]),
    (
        "A09",
        &[Unwired(
            &["file.pack"],
            "the session has no task `pack` (gap L3, M11)",
        )],
    ),
    (
        "B01",
        &[
            Cmd(&["pages.assign_part"]),
            Field(PAGES, &["panel-pages-group"]),
        ],
    ),
    ("B02", &[Field(PAGES, &["panel-pages-range"])]),
    (
        "B03",
        &[
            Cmd(&[
                "pages.insert_blank",
                "pages.duplicate",
                "pages.delete",
                "pages.reverse",
            ]),
            Skip("dragging in the pages panel"),
        ],
    ),
    (
        "B04",
        &[
            Field(PAGE, &["field-page-adjust-skip_output"]),
            Skip("badge in the pages panel: needs a skipped page"),
        ],
    ),
    ("B05", &[Cmd(&["pages.rotate.auto"])]),
    ("B06", &[Cmd(&["view.mode.reader", "pages.split_spreads"])]),
    ("B08", &[Cmd(&["job.distribute_pages"])]),
    (
        "B09",
        &[Field(
            PAGE,
            &[
                "field-page-adjust-trim_source",
                "field-page-adjust-rotate",
                "field-page-adjust-scale",
                "field-page-adjust-offset",
                "field-page-adjust-anchor",
                "field-page-adjust-bleed_source",
            ],
        )],
    ),
    ("B10", &[Cmd(&["pages.edit_boxes"])]),
    (
        "B11",
        &[Cmd(&[
            "pages.bleed.mirror",
            "pages.bleed.stretch",
            "pages.bleed.scale",
        ])],
    ),
    (
        "C01, C02",
        &[
            Cmd(&["job.new_layout.signature"]),
            Field(
                PRODUCT,
                &[
                    "field-product-kind",
                    "field-product-finished_size",
                    "field-product-binding",
                ],
            ),
            Field(LAYOUT_SIG, &["field-layout-generator-scheme"]),
        ],
    ),
    (
        "C03",
        &[
            Field(LAYOUT_SIG, &["field-layout-generator-sheets_per_section"]),
            Field(SIGNATURE_PLAN, &["panel-signature-plan-sheets-per-section"]),
        ],
    ),
    (
        "C05, C06",
        &[
            Cmd(&["sheet.fold_scheme"]),
            Field(
                FOLD_EDITOR,
                &["panel-fold-editor-apply", "panel-fold-editor-new"],
            ),
            Field(FOLD_3D, &["panel-fold-3d-mode-fold"]),
        ],
    ),
    (
        "C07",
        &[
            Cmd(&["sheet.signature_plan"]),
            Field(SIGNATURE_PLAN, &["panel-signature-plan-plan"]),
        ],
    ),
    (
        "C08, C09",
        &[Cmd(&["sheet.creep"]), Field(CREEP, &["panel-creep-method"])],
    ),
    (
        "C10",
        &[
            Cmd(&["job.add_part.cover"]),
            Field(PRODUCT, &["field-product-spine"]),
            Field(SIGNATURE_PLAN, &["panel-signature-plan-spine"]),
        ],
    ),
    (
        "C12",
        &[
            Field(PRODUCT_FOLDED, &["field-product-kind"]),
            Field(FOLD_EDITOR, &["panel-fold-editor-apply"]),
        ],
    ),
    // Head binding is a choice of the binding field.
    ("C13", &[Field(PRODUCT, &["field-product-binding"])]),
    (
        "C14–C17",
        &[
            Cmd(&["job.new_layout.step_repeat"]),
            Field(
                LAYOUT_GRID,
                &[
                    "field-layout-generator-rows",
                    "field-layout-generator-cols",
                    "field-layout-generator-slot_size",
                    "field-layout-generator-rotation",
                    "field-layout-generator-spacing",
                ],
            ),
        ],
    ),
    ("C18", &[Cmd(&["job.new_layout.nup"])]),
    (
        "C19",
        &[
            Cmd(&["job.new_layout.cut_stack"]),
            Field(LAYOUT_STACK, &["field-layout-generator-stack_order"]),
        ],
    ),
    (
        "C20",
        &[
            Cmd(&["job.new_layout.tiling"]),
            Field(TILING, &["panel-tiling-overlap"]),
        ],
    ),
    (
        "C21",
        &[
            Cmd(&["job.new_layout.manual"]),
            Cmd(ALIGN),
            Skip("canvas.md: moving slots on the canvas"),
        ],
    ),
    (
        "C22",
        &[
            Field(STRUCTURE, &["panel-structure-list"]),
            Field(GANG, &["panel-gang-add-product"]),
            Cmd(&["panel.gang.add_product"]),
        ],
    ),
    (
        "C23, C23a",
        &[
            Cmd(&["job.new_layout.gang"]),
            Field(GANG, &["panel-gang-add-item", "panel-gang-strategy"]),
        ],
    ),
    ("C24", &[Cmd(&["job.distribute_pages"])]),
    (
        "C25",
        &[
            Cmd(&["job.suggest"]),
            Field(STATS, &["panel-stats-compare"]),
        ],
    ),
    (
        "C26",
        &[
            Cmd(&["sheet.reset_overrides"]),
            Field(SLOT, &["field-slot-override-offset"]),
            Skip("canvas.md: overrides on the canvas"),
        ],
    ),
    (
        "D01, D02, D04",
        &[
            Field(
                LIBRARY,
                &["panel-library-tab-presses", "panel-library-tab-papers"],
            ),
            Cmd(&["sheet.press_paper", "sheet.format", "sheet.orientation"]),
        ],
    ),
    (
        "D03",
        &[
            Field(SHEET, &["field-layout-sheet-grain"]),
            Field(ISSUES, &["panel-issues-check"]),
        ],
    ),
    ("D05", &[Cmd(&["sheet.format.from_layout"])]),
    ("D06", &[Cmd(WORK_STYLES)]),
    (
        "D07",
        &[Field(PRESS_EDITOR, &["panel-library-field-duplex-turn"])],
    ),
    (
        "D08",
        &[
            Cmd(&["sheet.plate"]),
            Field(OUTPUT, &["panel-output-media"]),
        ],
    ),
    (
        "D09",
        &[
            Field(STATS, &["panel-stats-runs"]),
            Field(GANG, &["panel-gang-col-quantity"]),
            Field(PRODUCT, &["field-product-quantity"]),
        ],
    ),
    (
        "D10",
        &[
            Cmd(&["sheet.duplex_registration"]),
            Field(REGISTRATION, &["panel-registration-export"]),
        ],
    ),
    (
        "E01, E02",
        &[
            Field(
                LAYOUT_SIG,
                &[
                    "field-layout-gutters-between_columns",
                    "field-layout-gutters-between_rows",
                ],
            ),
            Field(
                LAYOUT_GRID,
                &[
                    "field-layout-generator-spacing-h",
                    "field-layout-generator-spacing-v",
                ],
            ),
            Skip("canvas.md: dragging gutters"),
        ],
    ),
    (
        "E03",
        &[
            Field(LAYOUT_SIG, &["field-layout-generator-cell-bleed-source"]),
            Field(SLOT_MANUAL, &["field-slot-bleed-source"]),
            Field(OUTPUT, &["panel-output-bleed-box"]),
        ],
    ),
    ("E04", &[Cmd(&["view.overlay.bleed"])]),
    (
        "F01–F06, F11, F12, F15–F18",
        &[
            Cmd(MARKS_ADD),
            Field(
                MARK_TEXT,
                &[
                    "field-mark-name",
                    "field-mark-anchor",
                    "field-mark-repeat",
                    "field-mark-kind-template",
                ],
            ),
            Field(MARK_CROP, &["field-mark-kind-length"]),
        ],
    ),
    (
        "F07",
        &[Field(
            MARK_TEXT,
            &[
                "field-mark-color",
                "field-mark-overprint",
                "field-mark-knockout",
            ],
        )],
    ),
    ("F08", &[Cmd(&["marks.add.cutter_registration"])]),
    ("F13", &[Field(MARK_TEXT, &["field-mark-kind-font"])]),
    (
        "F19",
        &[Cmd(&["marks.apply_set", "marks.save_set", "marks.library"])],
    ),
    (
        "F20, F21",
        &[Field(
            MARK_TEXT,
            &[
                "field-mark-visibility-condition",
                "field-mark-shift-x",
                "field-mark-shift-y",
            ],
        )],
    ),
    ("F22", &[Field(ISSUES, &["panel-issues-check"])]),
    (
        "F23",
        &[
            Field(MARK_TEXT, &["field-mark-layer"]),
            Field(OUTPUT, &["panel-output-marks-layer"]),
        ],
    ),
    (
        "G01, G02",
        &[
            Cmd(&["job.data.source"]),
            Field(VARIABLE, &["panel-variable-data-tab-source"]),
        ],
    ),
    (
        "G03",
        &[MissingCmd(
            "panel.variable_data.insert_field",
            "needs the engine gap for inserting a field (engine backlog)",
        )],
    ),
    ("G05", &[Skip("automatic: export of a VDP job")]),
    (
        "G06",
        &[Field(OUTPUT_VDP, &["panel-output-separate-variable-data"])],
    ),
    (
        "G07",
        &[
            Cmd(&["job.data.check"]),
            Skip("the record check itself needs PD4 (engine gap)"),
        ],
    ),
    (
        "H01, H02, H03",
        &[
            Cmd(&["job.check"]),
            Field(ISSUES, &["panel-issues-check"]),
            Skip("severity on the settings page: covered by the settings tests"),
        ],
    ),
    (
        "H04, H05, H09",
        &[Cmd(&[
            "view.side.side_by_side",
            "view.mode.reader",
            "view.overlay.dimensions",
        ])],
    ),
    (
        "H06",
        &[
            Cmd(&["view.mode.3d"]),
            Field(FOLD_3D, &["panel-fold-3d-mode-reader"]),
        ],
    ),
    (
        "H07",
        &[
            Cmd(&["view.mode.output_preview"]),
            Field(PREVIEW, &["panel-output-preview-file"]),
        ],
    ),
    ("H08", &[Skip("M14")]),
    (
        "H10",
        &[Field(CUT_PLAN, &["panel-cut-plan-show-in-canvas"])],
    ),
    (
        "I01",
        &[
            Cmd(&["file.export"]),
            Field(OUTPUT, &["panel-output-export-button"]),
        ],
    ),
    (
        "I02",
        &[Field(
            OUTPUT,
            &["panel-output-standard", "panel-output-output-intent"],
        )],
    ),
    (
        "I03",
        &[
            Field(OUTPUT, &["panel-output-section-profile"]),
            Field(LIBRARY, &["panel-library-tab-output-profiles"]),
        ],
    ),
    ("I04, I07", &[Skip("automatic")]),
    (
        "I05",
        &[Field(
            OUTPUT,
            &["panel-output-split", "panel-output-sheet-order"],
        )],
    ),
    (
        "I06",
        &[
            Field(
                OUTPUT,
                &["panel-output-orientation", "panel-output-back-rotation"],
            ),
            Skip("free angle: engine gap PD13"),
        ],
    ),
    (
        "I08",
        &[Cmd(&[
            "file.export_proof.reader",
            "file.export_proof.scheme",
            "file.export_proof.dummy",
        ])],
    ),
    (
        "I09",
        &[
            Cmd(&["file.export_data.report"]),
            Field(OUTPUT, &["panel-output-export-report"]),
        ],
    ),
    (
        "I11",
        &[
            Cmd(&["file.export_data.jdf", "file.export_data.xjdf"]),
            Field(OUTPUT, &["panel-output-export-jdf"]),
        ],
    ),
    ("I12", &[Cmd(&["file.export_data.ppf"])]),
    (
        "I13",
        &[
            Cmd(&[
                "file.export_data.cut_dxf",
                "file.export_data.cut_svg",
                "file.export_data.cut_csv",
            ]),
            Field(CUT_PLAN, &["panel-cut-plan-export-csv"]),
            Field(OUTPUT, &["panel-output-export-cut-data"]),
        ],
    ),
    (
        "J01, J02",
        &[Cmd(&[
            "automation.copy_cli",
            "automation.export_job_schema",
        ])],
    ),
    ("J03", &[Cmd(&["file.save_as_template"])]),
    ("J04–J10", &[Cmd(&["automation.hotfolders"])]),
    ("J11", &[Skip("files.md")]),
    (
        "K01–K17",
        &[Skip("shell.md, canvas.md, files.md; K03 with M13")],
    ),
];

/// The shell in a scene, in German, in a window large enough for every row of a panel.
fn open(scene: Scene) -> (Harness<'static, Shell>, Probe) {
    let (rec, workspace, panel): (Recording, &str, &str) = match scene {
        Scene::Panel(workspace, panel, name) => (recording_for(panel, name), workspace, panel),
        Scene::Inspector(name, _) => (recording_with_layouts(name), "impose", "inspector"),
        Scene::Mark(_) => (recording_with_layout("marks-custom"), "impose", "inspector"),
        Scene::PressEditor => (recording_with_layout("library"), "impose", "library"),
    };
    let (mut h, probe) = rig_on(rec, Lang::De, Settings::default());
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": workspace })),
    );
    h.run_steps(6);
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": panel })),
    );
    h.run_steps(10);
    h.set_size(egui::vec2(2400.0, 2400.0));
    h.run_steps(16);
    match scene {
        Scene::Panel(..) => {}
        Scene::PressEditor => edit_a_press(&mut h),
        Scene::Inspector(_, tab) => on_tab(&mut h, &probe, tab),
        Scene::Mark(n) => {
            let layout = active_layout(&h);
            select(
                &mut h,
                &probe,
                SelectionItem::Mark {
                    layout,
                    id: spork_model::MarkId(uuid::Uuid::from_u128(n)),
                },
            );
            // The section "Erweitert" of a mark starts closed (2.3.2).
            let advanced = Texts::new(Lang::De).get("panel-inspector-section-mark-advanced");
            h.get_by_label(&advanced).click_accesskit();
            h.run_steps(8);
        }
    }
    (h, probe)
}

/// The copy of a built-in press in the editor of the library.
fn edit_a_press(h: &mut Harness<'static, Shell>) {
    let texts = Texts::new(Lang::De);
    let tab = texts.get("panel-library-tab-presses");
    h.get_by_role_and_label(Role::Tab, &tab).click();
    h.run_steps(8);
    let kind = format!(", {}, ", texts.get("panel-library-kind-press"));
    let press = h
        .get_all_by_role(Role::ListItem)
        .filter_map(|n| n.accesskit_node().label())
        .find(|label| label.contains(&kind))
        .expect("a press");
    h.get_by_role_and_label(Role::ListItem, &press).click();
    h.run_steps(8);
    let duplicate = texts.get("panel-library-duplicate");
    h.get_by_role_and_label(Role::Button, &duplicate).click();
    h.run_steps(8);
}

fn recording_for(panel: &str, name: &str) -> Recording {
    match panel {
        "structure" => recording_with_layouts(name),
        _ => recording_with_layout(name),
    }
}

fn active_layout(h: &Harness<'static, Shell>) -> spork_model::LayoutId {
    h.state()
        .connection
        .state()
        .view(DocId(1))
        .and_then(|v| v.active_layout)
        .expect("an active layout")
}

/// The session says the selection is now `item`.
fn select(h: &mut Harness<'static, Shell>, probe: &Probe, item: SelectionItem) {
    let mut view = h
        .state()
        .connection
        .state()
        .view(DocId(1))
        .cloned()
        .unwrap_or_else(ViewState::default);
    view.selection = vec![item];
    probe.view_changed(DocId(1), view);
    h.run_steps(16);
}

/// Brings the inspector to the tab `key`, selecting what that tab is about first.
fn on_tab(h: &mut Harness<'static, Shell>, probe: &Probe, key: &str) {
    let item = match key {
        "panel-inspector-tab-page" => Some(SelectionItem::Page {
            id: spork_model::PageId(uuid::Uuid::from_u128(1000)),
        }),
        "panel-inspector-tab-slot" => Some(menu_tests::slot_item(h, 0)),
        _ => None,
    };
    if let Some(item) = item {
        select(h, probe, item);
    }
    let name = Texts::new(Lang::De).get(key);
    h.get_by_role_and_label(Role::Tab, &name).click();
    h.run_steps(8);
}

/// The labels in the accessibility tree, for the message of a missing field.
fn labels(h: &Harness<'static, Shell>) -> Vec<String> {
    let mut out: Vec<String> = [
        Role::Label,
        Role::Button,
        Role::CheckBox,
        Role::ComboBox,
        Role::TextInput,
        Role::Tab,
        Role::RadioButton,
    ]
    .into_iter()
    .flat_map(|role| {
        h.query_all_by_role(role)
            .filter_map(|node| node.accesskit_node().label())
            .collect::<Vec<_>>()
    })
    .collect();
    out.sort();
    out.dedup();
    out
}

#[test]
fn feature_reachability() {
    let texts = Texts::new(Lang::De);
    let mut scenes: HashMap<Scene, Harness<'static, Shell>> = HashMap::new();
    let mut failures = Vec::new();
    let mut skipped = Vec::new();
    let mut gaps = Vec::new();
    for (id, checks) in TABLE {
        for check in *checks {
            match check {
                Cmd(commands) => {
                    for command in *commands {
                        match registry::get(command) {
                            None => failures.push(format!("{id}: {command} is not registered")),
                            Some(spec) if !dispatch::IMPLEMENTED.contains(&spec.target()) => {
                                failures.push(format!("{id}: {command} is not wired"));
                            }
                            Some(_) => {}
                        }
                    }
                }
                Field(scene, keys) => {
                    let h = scenes.entry(*scene).or_insert_with(|| open(*scene).0);
                    for key in *keys {
                        assert!(texts.has(key), "{id}: no text {key}");
                        let name = texts.get(key);
                        if h.query_all_by_label(&name).next().is_none() {
                            failures.push(format!(
                                "{id}: {scene:?} shows no {name:?} ({key}); labels: {:?}",
                                labels(h)
                            ));
                        }
                    }
                }
                Unwired(commands, reason) => {
                    for command in *commands {
                        match registry::get(command) {
                            None => failures.push(format!("{id}: {command} is not registered")),
                            Some(spec) if dispatch::IMPLEMENTED.contains(&spec.target()) => {
                                failures.push(format!("{id}: {command} is wired now, not a gap"));
                            }
                            Some(_) => {}
                        }
                        gaps.push(format!("{id}: not wired: {command}: {reason}"));
                    }
                }
                Skip(reason) => skipped.push(format!("{id}: {reason}")),
                MissingCmd(command, reason) => {
                    if registry::get(command).is_some() {
                        failures.push(format!("{id}: {command} is registered now, not a gap"));
                    }
                    gaps.push(format!("{id}: not reachable yet: {command}: {reason}"));
                }
            }
        }
    }
    eprintln!("Skipped:\n  {}", skipped.join("\n  "));
    eprintln!("Gaps:\n  {}", gaps.join("\n  "));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
