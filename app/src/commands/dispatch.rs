// SPDX-License-Identifier: GPL-3.0-or-later

//! From a call to what happens (spec `commands.md`): the session requests and the effects on the
//! shell that a command causes. Only commands that need nothing but the view state and the
//! settings are done here; the others say "not yet available" until the milestone that builds the
//! panel, dialog or task they belong to (spec `commands.md` 3 to 12, column "Ausführung").
//!
//! The function is pure: it returns the actions and the caller sends them. A call of a command
//! that is not available runs nothing.

use spork_geom::{Length, Side};
use spork_model::job::{BleedChoice, BleedMode, PartKind, ScaleMode};
use spork_model::layout::WorkStyle;
use spork_model::{AssetId, AssetKind, EntityPath, PageId, PartId, PropertyPath, SourceId};
use spork_session::defaults::{self, Art, FileArt, LayoutKind};
use spork_session::{
    Command, DataExport, DocId, Proof, Request, RulerBox, RulerCorner, RulerOrigin, SelectMode,
    SelectScope, SelectionItem, Settings, Similar, Slice, SliceData, Theme, Tool, Units,
    ViewChange, ViewState,
};

use super::condition::{Condition, Facts, Kind, Selection};
use super::invocation::Invocation;
use super::lists::UI_SCALES;
use super::registry::{self, Check, CommandSpec};
use crate::canvas::window::{Change, ItemOp, WindowView, change_of, item_change};
use crate::panels::PanelId;
use crate::panels::cut_plan::CutPlanOp;
use crate::panels::gang::GangOp;
use crate::panels::inspector::{self, layouts};
use crate::panels::marks::model::{self as marks_model, Group};
use crate::panels::output::OutputOp;
use crate::panels::registration::RegistrationOp;
use crate::panels::stats::StatsOp;
use crate::session::State;
use crate::workspaces::{self, Entry};

/// What the user has in focus; `Select all` and `Invert selection` depend on it
/// (`commands.md` 4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Focus {
    /// The canvas: the slots of the sheet.
    #[default]
    Canvas,
    /// The list of marks.
    Marks,
    /// The pages panel.
    Pages,
}

/// What a call needs to know.
#[derive(Clone, Copy, Debug)]
pub struct Ctx<'a> {
    /// The active document.
    pub doc: Option<DocId>,
    /// Its view state.
    pub view: Option<&'a ViewState>,
    /// The program settings.
    pub settings: &'a Settings,
    /// What has the focus.
    pub focus: Focus,
    /// The workspaces that can be chosen: the standard ones and those of the user.
    pub workspaces: &'a [Entry],
}

/// What the shell does, besides requests to the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// The page of the manual for what has the focus (`F1`).
    Help,
    /// The start page of the manual.
    Manual,
    /// Start the tour.
    Tour,
    /// Show the panel of the example jobs.
    Examples,
    /// Clear the tiles, thumbnails and analyses (`help.clear_cache`).
    ClearCaches,
    /// Open the command palette.
    OpenPalette,
    /// Open the settings page, at a section.
    OpenSettings(Option<&'static str>),
    /// Show the active keymap as a page.
    ShowShortcuts,
    /// Switch to a workspace (by id).
    Workspace(String),
    /// Show a panel: open it, or when it is open already, give it the focus.
    Panel(PanelId),
    /// Switch to the automation workspace, also without a job, and show a panel of it.
    Automation(PanelId),
    /// Start or stop the installed hot folder service (`hotfolder.md` 9.3).
    ServiceControl(crate::automation::control::Op),
    /// Run the hot folders in the app (`hotfolder.md` 9.2).
    RunInApp,
    /// Show the Verlauf panel and put the keyboard on the first value of the last step.
    LastStepValues,
    /// Hide or show the docks (`shell.md` 4.4).
    FocusMode,
    /// Ask for the name of a new workspace made from the layout on the screen.
    SaveWorkspaceAs,
    /// Put the layout of the active workspace back to its default.
    ResetWorkspace,
    /// Open the canvas of the active document in a window of its own.
    NewWindow,
    /// Change what the canvas window shows (view mode, overlays, snap, zoom; `canvas.md` 12).
    Canvas(Change),
    /// Move the keyboard focus to the next or the previous area of the window.
    FocusArea {
        /// Towards the status bar (`F6`), else towards the title bar (`Shift+F6`).
        forward: bool,
    },
    /// Make a new, empty document (`file.new`); the quick start takes it from there.
    NewDocument,
    /// Open a job file (`file.open`, `file.open_recent`): the path, or the system dialog when
    /// there is none.
    OpenFile(Option<String>),
    /// Save a document (`file.save`).
    SaveFile(DocId),
    /// Save a document to another file (`file.save_as`): asks with the system dialog.
    SaveFileAs(DocId),
    /// Close a document (`file.close`); with unsaved changes the app asks first.
    CloseFile(DocId),
    /// Write a package of a document, to a file chosen with the system dialog (`file.pack`).
    PackFile(DocId),
    /// Write the output files of a document (`file.export`).
    ExportFile(DocId),
    /// Show the template gallery (the Bibliothek panel on its tab Vorlagen, `panels-core.md`
    /// 7.4): for a new job (`file.new_from_template`), or to apply a template to the active one
    /// (`job.apply_template`).
    Templates {
        /// The gallery applies the template to the active job.
        apply: bool,
    },
    /// Show the page "Vorlage speichern" for a document (`file.save_as_template`, 7.5).
    SaveTemplate(DocId),
    /// Add a layout of a kind to the active document (`job.new_layout.<kind>`): the defaults need
    /// the job, which only the shell has.
    NewLayout(LayoutKind),
    /// Show the page assignment of the layouts (`job.distribute_pages`): the inspector on its job
    /// tab with the section Layouts open, whatever tab it was on.
    DistributePages,
    /// Show the Prüfungen panel of a document that was just checked (`job.check`): it announces
    /// the summary once.
    Check(DocId),
    /// Choose the file of an image or PDF mark (`marks.add.image`, `marks.add.pdf`): the system
    /// dialog first, the mark when a file was chosen, nothing otherwise.
    MarkFile(FileArt),
    /// Something the panel "Marken" does that needs the marks of the layout, the sets of the job
    /// or the assets: the shell works it out from the state of the app.
    Marks(MarksOp),
    /// Do something in the panel "Statistik & Kosten", which is brought forward.
    Stats(StatsOp),
    /// An action of the panel "Passerkorrektur".
    Registration(RegistrationOp),
    /// Something the panel "Variable Daten" does that needs the state of the app.
    Data(DataOp),
    /// Something the panel "Falzschema-Editor" does (`panels-domain.md` 4.6).
    Fold(FoldOp),
    /// Show the Bibliothek panel on the list of one kind of assets (`marks.library`).
    Library(AssetKind),
    /// Close the window; at the end of the program the app ends. (Asking about unsaved changes
    /// comes with saving, M8.)
    Quit,
    /// Open the inspector on a tab with a section open (`sheet.press_paper`, `sheet.plate`,
    /// `pages.edit_boxes`).
    Inspector {
        /// The tab.
        tab: inspector::model::Tab,
        /// The section.
        section: &'static str,
    },
    /// Choose files with the system dialog and add them (`file.add_sources`, `pages.add`).
    AddSources {
        /// The selected pages: they name the part of the new pages.
        pages: Vec<PageId>,
        /// The new pages go behind the last selected one (`pages.add`).
        behind: bool,
    },
    /// Choose the file that replaces a source (`file.replace_source`).
    ReplaceSource(SourceId),
    /// `check_sources`, the panel Quellen and a toast with the result (`file.check_links`).
    CheckSources(DocId),
    /// Something done with pages that needs the job.
    Pages {
        /// What.
        op: PagesOp,
        /// The selected pages.
        pages: Vec<PageId>,
    },
    /// Add a part to the product of the selection, else to the only one (`job.add_part.*`).
    AddPart(PartKind),
    /// Something done with the sheet setup of the active layout that needs the job or an asset.
    Sheet(SheetOp),
    /// Write a proof to a file chosen with the system dialog (`file.export_proof.*`).
    ExportProof(Proof),
    /// Write a data export to a file chosen with the system dialog (`file.export_data.*`).
    ExportData(DataExport),
    /// Put the command line for this job on the clipboard (`automation.copy_cli`).
    CopyCli(DocId),
    /// Write the JSON schema of a job to a file chosen with the system dialog.
    ExportSchema,
    /// A button of the panel "Sammelform".
    Gang(GangOp),
    /// A button of the panel "Schnittplan".
    CutPlan(CutPlanOp),
    /// A control of the panel "Ausgabe".
    Output(OutputOp),
    /// Turn each page that does not have the orientation of its slot (`pages.rotate.auto`).
    RotateAuto {
        /// The selected pages.
        pages: Vec<PageId>,
    },
    /// Show the popover that splits double pages (`pages.split_spreads`).
    SplitSpreads {
        /// The selected pages.
        pages: Vec<PageId>,
    },
    /// Align or distribute the selected slots (`sheet.align.*`).
    Align(spork_canvas::align::Op),
}

/// What `pages.*` does with the job (`commands.md` 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PagesOp {
    /// A blank page behind the last selected one, else at the end of the active part.
    InsertBlank,
    /// Copies right behind the originals.
    Duplicate,
    /// The selected pages (else all of the active part) in reverse order.
    Reverse,
    /// The pages move to this part.
    Assign(PartId),
    /// The pages become a new part (`pages.assign_part.new`).
    AssignNew,
    /// The pages are turned by this many quarter turns clockwise, added to what they have.
    Rotate(u8),
}

/// What `sheet.*` does with the sheet setup (`commands.md` 7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SheetOp {
    /// Portrait and landscape swap.
    Orientation,
    /// The sheet size of a sheet format of the library.
    Format(AssetId),
    /// The sheet size follows the layout.
    FromLayout,
}

/// An action of the panel "Falzschema-Editor" (`panels-domain.md` 4.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoldOp {
    /// Show the panel.
    Show,
    /// Show the panel and let it run the action on its shown scheme.
    Panel(crate::panels::fold_editor::Op),
    /// Show the 3D fold preview.
    Show3d,
}

/// An action of the panel "Variable Daten" (`panels-domain.md` 3.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataOp {
    /// The system dialog for the table; the panel shows its tab Datenquelle.
    Pick,
    /// The panel with this tab.
    Show(crate::panels::variable_data::Tab),
    /// `open_data` again.
    Reload,
    /// A text mark with the field (the first one when none is named) in the active layout.
    AddTextMark(Option<String>),
}

/// An action of the panel "Marken" (`panels-domain.md` 2.4.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MarksOp {
    /// The selected marks one place up inside their group.
    MoveUp,
    /// The selected marks one place down inside their group.
    MoveDown,
    /// The selected marks above or below the page content.
    Stacking(Group),
    /// The selected mark gets the effective definition of its own.
    Detach,
    /// The page "Marke in der Bibliothek speichern".
    SaveToLibrary,
    /// The sheet and the place of the selected mark.
    ShowInCanvas,
    /// A copy of each selected mark.
    Duplicate,
    /// The selected marks are removed.
    Delete,
    /// The set is appended to the sets of the job.
    ApplySet(AssetId),
    /// The page "Markensatz speichern".
    SaveSet,
    /// The marks of the set go to every layout, the set leaves the job.
    UnpackSet(AssetId),
    /// The set leaves the job.
    RemoveSet(AssetId),
}

/// One step of a command.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// A request to the session.
    Request(Box<Request>),
    /// Requests that belong together, the first of them a `begin_tx`: the others go out when the
    /// session has accepted it (a refused begin must not let them change the job outside of the
    /// transaction).
    Chain(Vec<Request>),
    /// Something the shell does.
    Effect(Effect),
}

impl Action {
    fn request(request: Request) -> Self {
        Action::Request(Box::new(request))
    }

    /// The action that does `commands` as one step of the history: one command goes out alone,
    /// several as a transaction.
    fn commands(doc: DocId, mut commands: Vec<Command>) -> Self {
        if commands.len() == 1 {
            return Action::request(Request::Dispatch {
                doc,
                command: commands.remove(0),
                if_revision: None,
            });
        }
        let mut chain = vec![Request::BeginTx {
            doc,
            label: None,
            if_revision: None,
        }];
        chain.extend(commands.into_iter().map(|command| Request::Dispatch {
            doc,
            command,
            if_revision: None,
        }));
        chain.push(Request::CommitTx { doc });
        Action::Chain(chain)
    }
}

/// A command of the registry that was run and what it did to the job: the Verlauf panel offers
/// its parameters again as long as it is the last step (`panels-core.md` 9.4).
#[derive(Clone, Debug, PartialEq)]
pub struct LastStep {
    /// The call, with its arguments.
    pub call: Invocation,
    /// What it was done to.
    pub selection: Vec<SelectionItem>,
    /// The commands it made.
    pub commands: Vec<Command>,
}

/// The commands a call of a registry command makes in the job, for the commands whose
/// parameters can be changed after the fact. `None` when the command is not one of them, has
/// nothing to do on `selection` or lacks a valid argument.
#[must_use]
pub fn step_commands(call: &Invocation, selection: &[SelectionItem]) -> Option<Vec<Command>> {
    let (pointer, value) = if let Some(bleed) = bleed_of(call.id.as_str()) {
        ("/adjust/bleed_source", serde_json::to_value(bleed).ok()?)
    } else {
        ("/adjust/scale", serde_json::to_value(scale_of(call)?).ok()?)
    };
    let commands: Vec<Command> = selection
        .iter()
        .filter_map(|item| match item {
            SelectionItem::Page { id } => Some(Command::SetProperty {
                path: PropertyPath {
                    target: EntityPath::Page { id: *id },
                    pointer: pointer.to_owned(),
                },
                value: value.clone(),
            }),
            _ => None,
        })
        .collect();
    (!commands.is_empty()).then_some(commands)
}

/// The width of a bleed the commands `pages.bleed.*` generate.
const GENERATED_BLEED_MM: f64 = 3.0;

/// Where the bleed of the pages comes from after a command `pages.bleed.*`.
fn bleed_of(id: &str) -> Option<BleedChoice> {
    let generate = |mode| BleedChoice::Generate {
        mode,
        width: Length::mm(GENERATED_BLEED_MM),
    };
    Some(match id {
        "pages.bleed.mirror" => generate(BleedMode::Mirror),
        "pages.bleed.stretch" => generate(BleedMode::Stretch),
        "pages.bleed.scale" => generate(BleedMode::Scale),
        "pages.bleed.remove" => BleedChoice::None,
        _ => return None,
    })
}

/// How the pages are scaled after a command `pages.scale.*`.
fn scale_of(call: &Invocation) -> Option<ScaleMode> {
    Some(match call.id.as_str() {
        "pages.scale.none" => ScaleMode::None,
        "pages.scale.fit" => ScaleMode::Fit,
        "pages.scale.fill" => ScaleMode::Fill,
        "pages.scale.stretch" => ScaleMode::Stretch,
        "pages.scale.percent" => {
            let percent = call.num_arg("percent")?;
            if !(1.0..=1000.0).contains(&percent) {
                return None;
            }
            ScaleMode::Percent {
                x: percent,
                y: percent,
            }
        }
        _ => return None,
    })
}

/// Why a call did nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// No command has this id.
    Unknown,
    /// The command is registered, but its action comes with a later milestone.
    NotYet,
    /// A condition does not hold: the Fluent key of the reason.
    Unavailable(&'static str),
    /// The arguments are missing or wrong.
    Arguments(&'static str),
}

impl Refusal {
    /// The Fluent key of the text for the status line or a tooltip.
    #[must_use]
    pub fn why_key(&self) -> &'static str {
        match self {
            Refusal::Unknown | Refusal::NotYet => "cmd-why-not-yet",
            Refusal::Unavailable(key) | Refusal::Arguments(key) => key,
        }
    }
}

/// The commands this module does. The test `only_the_listed_commands_run` keeps the list and the
/// code in step.
pub const IMPLEMENTED: &[&str] = &[
    "file.new",
    "file.open",
    "file.open_recent",
    "file.save",
    "file.save_as",
    "file.close",
    "file.export",
    "file.pack",
    "file.new_from_template",
    "file.save_as_template",
    "job.apply_template",
    "edit.undo",
    "edit.redo",
    "edit.select_all",
    "edit.select_none",
    "edit.invert_selection",
    "edit.select_similar.same_page",
    "edit.select_similar.same_row",
    "edit.select_similar.same_column",
    "edit.select_similar.with_issues",
    "edit.select_similar.overrides",
    "edit.command_palette",
    "edit.shortcuts",
    "file.settings",
    "file.quit",
    "help.shortcuts",
    "help.context",
    "help.manual",
    "help.tour",
    "help.examples",
    "help.clear_cache",
    "help.diagnostics",
    "help.report_bug",
    "sheet.next",
    "sheet.previous",
    "sheet.first",
    "sheet.last",
    "sheet.flip",
    "view.side.front",
    "view.side.back",
    "tool.select",
    "tool.hand",
    "tool.zoom",
    "tool.assign",
    "tool.transform",
    "tool.mark",
    "tool.guide",
    "tool.measure",
    "tool.text",
    "view.theme.dark",
    "view.theme.light",
    "view.theme.system",
    "view.theme.high_contrast",
    "view.units.mm",
    "view.units.cm",
    "view.units.in",
    "view.units.pt",
    "view.ruler_origin.sheet_bottom_left",
    "view.ruler_origin.sheet_top_left",
    "view.ruler_origin.plate_bottom_left",
    "view.ruler_origin.plate_top_left",
    "view.ruler_origin.printable_bottom_left",
    "view.ruler_origin.printable_top_left",
    "view.ui_scale",
    "view.ui_scale.up",
    "view.ui_scale.down",
    "window.workspace",
    "window.workspace.save_as",
    "window.workspace.reset",
    "window.workspace.manage",
    "window.reset_layout",
    "window.panel",
    "window.new",
    "view.focus_mode",
    "panel.focus_next",
    "panel.focus_previous",
    "view.mode.sheet",
    "view.mode.overview",
    "view.mode.reader",
    "view.mode.scheme",
    "view.mode.output_preview",
    "view.mode.separations",
    "view.mode.3d",
    "sheet.duplex_registration",
    "view.overlay.thumbnails",
    "view.overlay.folios",
    "view.overlay.bleed",
    "view.overlay.dimensions",
    "view.overlay.cut_lines",
    "view.overlay.fold_lines",
    "view.overlay.marks",
    "view.overlay.printable",
    "view.overlay.gripper",
    "view.overlay.grain",
    "view.overlay.creep",
    "view.overlay.head",
    "view.overlay.rulers",
    "view.overlay.guides",
    "view.overlay.grid",
    "view.overlay.issues",
    "view.overlay.navigator",
    "view.overlay_preset.minimal",
    "view.overlay_preset.standard",
    "view.overlay_preset.all",
    "view.snap.guides",
    "view.snap.slots",
    "view.snap.paper",
    "view.snap.centres",
    "view.snap.printable",
    "view.side.side_by_side",
    "view.side.see_through",
    "view.zoom_in",
    "view.zoom_out",
    "view.zoom_fit",
    "view.zoom_100",
    "view.guides.lock",
    "view.guides.clear",
    "view.zoom_selection",
    "canvas.guide.lock",
    "canvas.guide.delete",
    "canvas.block.align.center",
    "canvas.block.align.gripper",
    "canvas.block.align.side_lay",
    "canvas.edit_value",
    "sheet.slots.swap",
    "edit.last_step_values",
    "pages.scale.none",
    "pages.scale.fit",
    "pages.scale.fill",
    "pages.scale.stretch",
    "pages.scale.percent",
    "pages.bleed.mirror",
    "pages.bleed.stretch",
    "pages.bleed.scale",
    "pages.bleed.remove",
    "job.check",
    "job.new_layout.signature",
    "job.new_layout.step_repeat",
    "job.new_layout.cut_stack",
    "job.new_layout.nup",
    "job.new_layout.gang",
    "job.new_layout.tiling",
    "job.new_layout.manual",
    "job.duplicate_layout",
    "job.delete_layout",
    "job.distribute_pages",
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
    "marks.apply_set",
    "marks.save_set",
    "marks.stacking.above",
    "marks.stacking.below",
    "marks.library",
    "panel.marks.move_up",
    "panel.marks.move_down",
    "panel.marks.detach",
    "panel.marks.save_to_library",
    "panel.marks.show_in_canvas",
    "panel.marks.duplicate",
    "panel.stats.compare",
    "panel.stats.copy",
    "panel.registration.export_test",
    "panel.registration.calibrate",
    "panel.registration.apply_layout",
    "panel.registration.save_press",
    "panel.marks.delete",
    "panel.marks.unpack_set",
    "panel.marks.remove_set",
    "job.data.source",
    "job.data.fields",
    "job.data.preview",
    "job.data.check",
    "panel.variable_data.reload",
    "panel.variable_data.remove",
    "panel.variable_data.add_text_mark",
    "sheet.fold_scheme",
    "panel.fold_editor.apply",
    "panel.fold_editor.new",
    "panel.fold_editor.save_to_library",
    "panel.fold_editor.show_3d",
    "file.add_sources",
    "pages.add",
    "file.check_links",
    "file.replace_source",
    "pages.assign_part",
    "pages.assign_part.new",
    "pages.rotate.cw",
    "pages.rotate.ccw",
    "pages.rotate.r180",
    "pages.rotate.auto",
    "pages.split_spreads",
    "sheet.align.left",
    "sheet.align.center_h",
    "sheet.align.right",
    "sheet.align.top",
    "sheet.align.center_v",
    "sheet.align.bottom",
    "sheet.align.distribute_h",
    "sheet.align.distribute_v",
    "pages.insert_blank",
    "pages.duplicate",
    "pages.delete",
    "pages.reverse",
    "pages.edit_boxes",
    "sheet.signature_plan",
    "sheet.creep",
    "job.add_part.cover",
    "job.add_part.body",
    "job.add_part.insert",
    "job.add_part.jacket",
    "job.add_part.flat",
    "job.suggest",
    "sheet.reset_overrides",
    "sheet.press_paper",
    "sheet.format",
    "sheet.orientation",
    "sheet.format.from_layout",
    "sheet.work_style.simplex",
    "sheet.work_style.work_and_back",
    "sheet.work_style.work_and_turn",
    "sheet.work_style.work_and_tumble",
    "sheet.work_style.perfecting",
    "sheet.work_style.work_and_twist",
    "sheet.plate",
    "file.export_proof.reader",
    "file.export_proof.scheme",
    "file.export_proof.dummy",
    "file.export_data.report",
    "file.export_data.jdf",
    "file.export_data.xjdf",
    "file.export_data.xjdf_zip",
    "file.export_data.cut_plan",
    "file.export_data.report_html",
    "file.export_data.ppf",
    "file.export_data.cut_dxf",
    "file.export_data.cut_svg",
    "file.export_data.cut_csv",
    "automation.copy_cli",
    "automation.export_job_schema",
    "automation.hotfolders",
    "automation.queue",
    "automation.service_start",
    "automation.service_stop",
    "automation.run_in_app",
    "panel.gang.add_item",
    "panel.gang.add_product",
    "panel.cut_plan.show_in_canvas",
    "panel.output.apply_profile",
    "panel.output.save_profile",
    "panel.output.update_profile",
    "panel.output.choose_dir",
    "panel.output.reveal",
];

/// Whether this module does the command.
#[must_use]
pub fn implemented(id: &str) -> bool {
    IMPLEMENTED.contains(&id)
}

/// Whether the command can run now: `Err` carries the Fluent key of the reason.
///
/// # Errors
/// The reason, as a Fluent key.
pub fn status(spec: &CommandSpec, facts: &Facts) -> Result<(), &'static str> {
    if !implemented(spec.target()) {
        return Err("cmd-why-not-yet");
    }
    spec.availability(facts).map_err(|c| c.why())
}

/// `pages`, or without selected pages those of the selected slots (`commands.md` 6). Empty
/// without slots. `None` when slots are selected and their pages are not known: they show none,
/// or their sheet has not arrived.
#[must_use]
pub fn pages_or_those_of_slots(
    state: &State,
    doc: DocId,
    pages: Vec<PageId>,
) -> Option<Vec<PageId>> {
    if !pages.is_empty() {
        return Some(pages);
    }
    let selection = state.view(doc).map_or(&[][..], |v| &v.selection);
    let store = state.store_of(doc);
    let mut found = Vec::new();
    let mut slots = false;
    for item in selection {
        let SelectionItem::Slot {
            layout,
            sheet,
            slot,
        } = *item
        else {
            continue;
        };
        slots = true;
        let entry = store?.get(&Slice::Sheet {
            layout,
            index: sheet,
        })?;
        let Some(SliceData::Sheet { sheet, .. }) = &entry.data else {
            return None;
        };
        let page = sheet
            .front
            .placements
            .iter()
            .chain(sheet.back.iter().flat_map(|back| back.placements.iter()))
            .find(|p| p.slot == slot)
            .and_then(|p| p.logical_page);
        if let Some(page) = page
            && !found.contains(&page)
        {
            found.push(page);
        }
    }
    (!slots || !found.is_empty()).then_some(found)
}

/// Whether a condition asks for selected pages, alone or as one of its alternatives.
fn asks_for_pages(condition: &Condition) -> bool {
    match condition {
        Condition::Sel(Kind::Page) | Condition::Sel1(Kind::Page) => true,
        Condition::Any { of, .. } => of.iter().any(|all| all.iter().any(asks_for_pages)),
        _ => false,
    }
}

/// For every command that asks for selected pages, with slots selected and no page: the view and the facts
/// with the pages of those slots selected instead (`commands.md` 6). `None` for everything else,
/// and when no page is known, so that the command stays refused. Every place that runs a command
/// or says whether it can run goes through this.
#[must_use]
pub fn slot_pages_as_selection(
    state: &State,
    doc: Option<DocId>,
    id: &str,
    facts: &Facts,
) -> Option<(ViewState, Facts)> {
    // The rule, not a list: these are the commands of the pages (`pages.*`); nothing else asks
    // for selected pages. The others that work on pages (`pages.reverse`, `.add`,
    // `.insert_blank`) resolve the slots when they run.
    if !registry::get(id).is_some_and(|spec| spec.when.iter().any(asks_for_pages)) {
        return None;
    }
    let doc = doc?;
    let view = state.view(doc)?;
    if view
        .selection
        .iter()
        .any(|item| matches!(item, SelectionItem::Page { .. }))
    {
        return None;
    }
    let pages = pages_or_those_of_slots(state, doc, Vec::new())?;
    if pages.is_empty() {
        return None;
    }
    let view = ViewState {
        selection: pages
            .into_iter()
            .map(|id| SelectionItem::Page { id })
            .collect(),
        ..view.clone()
    };
    let facts = Facts {
        selection: Selection::of(&view),
        ..facts.clone()
    };
    Some((view, facts))
}

/// [`status`] for the menus and the palette of the shell, with the pages of selected slots.
pub fn status_in(
    spec: &CommandSpec,
    state: &State,
    doc: Option<DocId>,
    facts: &Facts,
) -> Result<(), &'static str> {
    match slot_pages_as_selection(state, doc, spec.target(), facts) {
        Some((_, facts)) => status(spec, &facts),
        None => status(spec, facts),
    }
}

/// Runs a call: checks that it is available and returns what to do.
///
/// # Errors
/// Why nothing happens.
pub fn run(call: &Invocation, ctx: &Ctx<'_>, facts: &Facts) -> Result<Vec<Action>, Refusal> {
    let spec = registry::get(&call.id).ok_or(Refusal::Unknown)?;
    let id = spec.target();
    if !implemented(id) {
        return Err(Refusal::NotYet);
    }
    spec.availability(facts)
        .map_err(|c| Refusal::Unavailable(c.why()))?;
    // The panel "Separationen" has nothing to show without its worker (`panels-domain.md` 14).
    if id == "window.panel" && call.str_arg("panel") == Some("separations") && !facts.sep_worker {
        return Err(Refusal::Unavailable("cmd-why-sep-worker"));
    }
    build(id, call, ctx)
}

fn build(id: &str, call: &Invocation, ctx: &Ctx<'_>) -> Result<Vec<Action>, Refusal> {
    let doc = || ctx.doc.ok_or(Refusal::Unavailable("cmd-why-doc"));
    let view = |change: ViewChange| -> Result<Vec<Action>, Refusal> {
        Ok(vec![Action::request(Request::UpdateView {
            doc: doc()?,
            change,
        })])
    };
    let scope = match ctx.focus {
        Focus::Canvas => SelectScope::SlotsOfSheet,
        Focus::Marks => SelectScope::MarksOfLayout,
        Focus::Pages => SelectScope::Pages,
    };
    let settings = |change: &dyn Fn(&mut Settings)| {
        let mut next = ctx.settings.clone();
        change(&mut next);
        vec![Action::request(Request::SetSettings {
            settings: Box::new(next),
        })]
    };
    let effect = |e: Effect| Ok(vec![Action::Effect(e)]);
    match id {
        "edit.undo" => Ok(vec![Action::request(Request::Undo { doc: doc()? })]),
        "edit.redo" => Ok(vec![Action::request(Request::Redo { doc: doc()? })]),
        "edit.last_step_values" => effect(Effect::LastStepValues),
        "edit.select_all" => view(ViewChange::SelectAll { scope }),
        "edit.select_none" => view(ViewChange::Select {
            items: Vec::new(),
            mode: SelectMode::Replace,
        }),
        "edit.invert_selection" => view(ViewChange::InvertSelection { scope }),
        "edit.select_similar.same_page" => view(ViewChange::SelectSimilar {
            to: Similar::SamePage,
        }),
        "edit.select_similar.same_row" => view(ViewChange::SelectSimilar {
            to: Similar::SameRow,
        }),
        "edit.select_similar.same_column" => view(ViewChange::SelectSimilar {
            to: Similar::SameColumn,
        }),
        "edit.select_similar.with_issues" => view(ViewChange::SelectSimilar {
            to: Similar::WithIssues,
        }),
        "edit.select_similar.overrides" => view(ViewChange::SelectSimilar {
            to: Similar::Overrides,
        }),
        "edit.command_palette" => effect(Effect::OpenPalette),
        "file.settings" => effect(Effect::OpenSettings(None)),
        "file.quit" => effect(Effect::Quit),
        "file.new" => effect(Effect::NewDocument),
        "file.open" | "file.open_recent" => {
            effect(Effect::OpenFile(call.str_arg("path").map(str::to_owned)))
        }
        // The tab of a document closes it with the document named in the call.
        "file.close" => {
            let doc = call
                .num_arg("doc")
                .map(|n| DocId(n as u64))
                .map_or_else(doc, Ok)?;
            effect(Effect::CloseFile(doc))
        }
        "file.save" => effect(Effect::SaveFile(doc()?)),
        "file.save_as" => effect(Effect::SaveFileAs(doc()?)),
        "file.export" => effect(Effect::ExportFile(doc()?)),
        "file.pack" => effect(Effect::PackFile(doc()?)),
        "file.new_from_template" => effect(Effect::Templates { apply: false }),
        "job.apply_template" => {
            doc()?;
            effect(Effect::Templates { apply: true })
        }
        "file.save_as_template" => effect(Effect::SaveTemplate(doc()?)),
        "edit.shortcuts" => effect(Effect::OpenSettings(Some("shortcuts"))),
        "window.workspace.manage" => effect(Effect::OpenSettings(Some("workspaces"))),
        "help.shortcuts" => effect(Effect::ShowShortcuts),
        "help.context" => effect(Effect::Help),
        "help.manual" => effect(Effect::Manual),
        "help.tour" => effect(Effect::Tour),
        "help.examples" => effect(Effect::Examples),
        "help.clear_cache" => effect(Effect::ClearCaches),
        "help.diagnostics" => effect(Effect::Panel(PanelId::Diagnostics)),
        "help.report_bug" => effect(Effect::Panel(PanelId::ReportBug)),
        "window.workspace" => {
            let id = call
                .str_arg("id")
                .ok_or(Refusal::Arguments("cmd-why-arguments"))?;
            let workspace = ctx
                .workspaces
                .iter()
                .find(|w| w.id == id)
                .ok_or(Refusal::Arguments("cmd-why-arguments"))?;
            // Without a job only the start and the hot folders can be chosen (`shell.md` 2.5).
            if ctx.doc.is_none() && !workspaces::without_doc(&workspace.id) {
                return Err(Refusal::Unavailable("cmd-why-doc"));
            }
            effect(Effect::Workspace(workspace.id.clone()))
        }
        "window.workspace.save_as" => effect(Effect::SaveWorkspaceAs),
        "window.workspace.reset" | "window.reset_layout" => effect(Effect::ResetWorkspace),
        "window.panel" => {
            let id = call
                .str_arg("panel")
                .ok_or(Refusal::Arguments("cmd-why-arguments"))?;
            let panel = PanelId::parse(id).ok_or(Refusal::Arguments("cmd-why-arguments"))?;
            effect(Effect::Panel(panel))
        }
        "window.new" => {
            doc()?;
            effect(Effect::NewWindow)
        }
        "view.focus_mode" => effect(Effect::FocusMode),
        "panel.focus_next" => effect(Effect::FocusArea { forward: true }),
        "panel.focus_previous" => effect(Effect::FocusArea { forward: false }),
        "sheet.next" => view(ViewChange::StepSheet { delta: 1 }),
        "sheet.previous" => view(ViewChange::StepSheet { delta: -1 }),
        "sheet.first" => view(ViewChange::FirstSheet),
        "sheet.last" => view(ViewChange::LastSheet),
        "sheet.flip" => view(ViewChange::FlipSide),
        "view.side.front" | "view.side.back" => {
            let shown = ctx.view.ok_or(Refusal::Unavailable("cmd-why-layout"))?;
            let layout = shown
                .active_layout
                .ok_or(Refusal::Unavailable("cmd-why-layout"))?;
            let side = if id == "view.side.front" {
                Side::Front
            } else {
                Side::Back
            };
            Ok(vec![
                Action::request(Request::UpdateView {
                    doc: doc()?,
                    change: ViewChange::Show {
                        layout,
                        sheet: shown.active_sheet,
                        side,
                    },
                }),
                Action::Effect(Effect::Canvas(Change::Single)),
            ])
        }
        "view.mode.3d" => effect(Effect::Panel(PanelId::Fold3d)),
        "sheet.duplex_registration" => effect(Effect::Panel(PanelId::Registration)),
        _ if id.starts_with("marks.add.") => {
            let kind = &id["marks.add.".len()..];
            let layout = ctx
                .view
                .and_then(|v| v.active_layout)
                .ok_or(Refusal::Unavailable("cmd-why-layout"))?;
            let doc = doc()?;
            if let Some(art) = FileArt::from_id(kind) {
                return effect(Effect::MarkFile(art));
            }
            let defs = match kind {
                "cutter_registration" => vec![defaults::cutter_registration()],
                _ => defaults::marks(
                    Art::from_id(kind).ok_or(Refusal::Arguments("cmd-why-arguments"))?,
                ),
            };
            Ok(actions_of(marks_model::add(doc, layout, defs)))
        }
        "marks.apply_set" => {
            let set = call
                .str_arg("set")
                .and_then(|id| AssetId::new(id).ok())
                .ok_or(Refusal::Arguments("cmd-why-arguments"))?;
            effect(Effect::Marks(MarksOp::ApplySet(set)))
        }
        "marks.save_set" => effect(Effect::Marks(MarksOp::SaveSet)),
        "marks.stacking.above" => effect(Effect::Marks(MarksOp::Stacking(Group::Above))),
        "marks.stacking.below" => effect(Effect::Marks(MarksOp::Stacking(Group::Below))),
        "marks.library" => effect(Effect::Library(AssetKind::MarkDef)),
        "panel.marks.move_up" => effect(Effect::Marks(MarksOp::MoveUp)),
        "panel.marks.move_down" => effect(Effect::Marks(MarksOp::MoveDown)),
        "panel.marks.detach" => effect(Effect::Marks(MarksOp::Detach)),
        "panel.marks.save_to_library" => effect(Effect::Marks(MarksOp::SaveToLibrary)),
        "panel.marks.show_in_canvas" => effect(Effect::Marks(MarksOp::ShowInCanvas)),
        "panel.marks.duplicate" => effect(Effect::Marks(MarksOp::Duplicate)),
        "panel.stats.compare" => {
            doc()?;
            effect(Effect::Stats(StatsOp::Compare))
        }
        "panel.stats.copy" => {
            doc()?;
            effect(Effect::Stats(StatsOp::Copy))
        }
        "panel.registration.export_test" => {
            effect(Effect::Registration(RegistrationOp::ExportTest))
        }
        "panel.registration.calibrate" => effect(Effect::Registration(RegistrationOp::Calibrate)),
        "panel.registration.apply_layout" => {
            effect(Effect::Registration(RegistrationOp::ApplyLayout))
        }
        "panel.registration.save_press" => effect(Effect::Registration(RegistrationOp::SavePress)),
        "panel.marks.delete" => effect(Effect::Marks(MarksOp::Delete)),
        "panel.marks.unpack_set" | "panel.marks.remove_set" => {
            let set = call
                .str_arg("set")
                .and_then(|id| AssetId::new(id).ok())
                .ok_or(Refusal::Arguments("cmd-why-arguments"))?;
            effect(Effect::Marks(if id == "panel.marks.unpack_set" {
                MarksOp::UnpackSet(set)
            } else {
                MarksOp::RemoveSet(set)
            }))
        }
        "job.data.source" => {
            doc()?;
            effect(Effect::Data(DataOp::Pick))
        }
        "job.data.fields" | "job.data.preview" | "job.data.check" => {
            use crate::panels::variable_data::Tab;
            doc()?;
            effect(Effect::Data(DataOp::Show(match id {
                "job.data.fields" => Tab::Fields,
                "job.data.preview" => Tab::Records,
                _ => Tab::Check,
            })))
        }
        "panel.variable_data.reload" => {
            doc()?;
            effect(Effect::Data(DataOp::Reload))
        }
        "panel.variable_data.remove" => Ok(vec![Action::request(
            crate::panels::variable_data::model::set_job(doc()?, "/data", serde_json::Value::Null),
        )]),
        "panel.variable_data.add_text_mark" => {
            doc()?;
            effect(Effect::Data(DataOp::AddTextMark(
                call.str_arg("field").map(str::to_owned),
            )))
        }
        "sheet.fold_scheme" => {
            doc()?;
            effect(Effect::Fold(FoldOp::Show))
        }
        "panel.fold_editor.apply"
        | "panel.fold_editor.new"
        | "panel.fold_editor.save_to_library" => {
            use crate::panels::fold_editor::Op;
            doc()?;
            effect(Effect::Fold(FoldOp::Panel(match id {
                "panel.fold_editor.apply" => Op::Apply,
                "panel.fold_editor.new" => Op::New,
                _ => Op::SaveToLibrary,
            })))
        }
        "panel.fold_editor.show_3d" => effect(Effect::Fold(FoldOp::Show3d)),
        "file.add_sources" | "pages.add" => {
            doc()?;
            effect(Effect::AddSources {
                pages: selected_pages(ctx),
                behind: id == "pages.add",
            })
        }
        "file.replace_source" => {
            doc()?;
            let source = ctx
                .view
                .and_then(|v| {
                    v.selection.iter().find_map(|item| match item {
                        SelectionItem::Source { id } => Some(*id),
                        _ => None,
                    })
                })
                .ok_or(Refusal::Arguments("cmd-why-sel1-source"))?;
            effect(Effect::ReplaceSource(source))
        }
        "file.check_links" => effect(Effect::CheckSources(doc()?)),
        "pages.delete" => Ok(vec![Action::commands(
            doc()?,
            vec![Command::RemovePages {
                ids: selected_pages(ctx),
            }],
        )]),
        "pages.insert_blank"
        | "pages.duplicate"
        | "pages.reverse"
        | "pages.assign_part"
        | "pages.assign_part.new"
        | "pages.rotate.cw"
        | "pages.rotate.ccw"
        | "pages.rotate.r180" => {
            doc()?;
            let op = match id {
                "pages.insert_blank" => PagesOp::InsertBlank,
                "pages.duplicate" => PagesOp::Duplicate,
                "pages.reverse" => PagesOp::Reverse,
                "pages.assign_part.new" => PagesOp::AssignNew,
                "pages.rotate.cw" => PagesOp::Rotate(1),
                "pages.rotate.r180" => PagesOp::Rotate(2),
                "pages.rotate.ccw" => PagesOp::Rotate(3),
                _ => PagesOp::Assign(
                    call.str_arg("part")
                        .and_then(|part| uuid::Uuid::parse_str(part).ok())
                        .map(PartId::from)
                        .ok_or(Refusal::Arguments("cmd-why-arguments"))?,
                ),
            };
            effect(Effect::Pages {
                op,
                pages: selected_pages(ctx),
            })
        }
        "pages.rotate.auto" => {
            doc()?;
            effect(Effect::RotateAuto {
                pages: selected_pages(ctx),
            })
        }
        "pages.split_spreads" => {
            doc()?;
            effect(Effect::SplitSpreads {
                pages: selected_pages(ctx),
            })
        }
        id if id.starts_with("sheet.align.") => {
            doc()?;
            let op = id
                .strip_prefix("sheet.align.")
                .and_then(spork_canvas::align::Op::from_name)
                .ok_or(Refusal::Arguments("cmd-why-arguments"))?;
            effect(Effect::Align(op))
        }
        "pages.edit_boxes" => effect(Effect::Inspector {
            tab: inspector::model::Tab::Page,
            section: "boxes",
        }),
        // The plate is a part of the section "Presse & Papier" of the tab Bogen.
        "sheet.press_paper" | "sheet.plate" => effect(Effect::Inspector {
            tab: inspector::model::Tab::Sheet,
            section: "press",
        }),
        "sheet.signature_plan" => effect(Effect::Panel(PanelId::SignaturePlan)),
        "sheet.creep" => effect(Effect::Panel(PanelId::Creep)),
        "automation.hotfolders" => effect(Effect::Automation(PanelId::Hotfolders)),
        "automation.queue" => effect(Effect::Automation(PanelId::Queue)),
        "automation.service_start" => effect(Effect::ServiceControl(
            crate::automation::control::Op::Start,
        )),
        "automation.service_stop" => {
            effect(Effect::ServiceControl(crate::automation::control::Op::Stop))
        }
        "automation.run_in_app" => effect(Effect::RunInApp),
        // The panel "Layout-Vorschläge" starts the task `suggest` when it is opened.
        "job.suggest" => {
            doc()?;
            effect(Effect::Panel(PanelId::Suggestions))
        }
        "job.add_part.cover"
        | "job.add_part.body"
        | "job.add_part.insert"
        | "job.add_part.jacket"
        | "job.add_part.flat" => {
            doc()?;
            effect(Effect::AddPart(match id {
                "job.add_part.cover" => PartKind::Cover,
                "job.add_part.body" => PartKind::Body,
                "job.add_part.insert" => PartKind::Insert,
                "job.add_part.jacket" => PartKind::Jacket,
                _ => PartKind::Flat,
            }))
        }
        "sheet.reset_overrides" => {
            let shown = active_layout(ctx)?;
            // The layout of the selected slots, so that slots of another one do not clear all
            // overrides of the shown one.
            let layout = ctx
                .view
                .and_then(|v| {
                    v.selection.iter().find_map(|item| match item {
                        SelectionItem::Slot { layout, .. } => Some(*layout),
                        _ => None,
                    })
                })
                .unwrap_or(shown);
            // The selected slots of the layout, else all.
            let slots: Vec<_> = ctx.view.map_or_else(Vec::new, |v| {
                v.selection
                    .iter()
                    .filter_map(|item| match item {
                        SelectionItem::Slot {
                            layout: of, slot, ..
                        } if *of == layout => Some(*slot),
                        _ => None,
                    })
                    .collect()
            });
            Ok(vec![Action::commands(
                doc()?,
                vec![Command::ClearSlotOverrides {
                    layout,
                    slots: (!slots.is_empty()).then_some(slots),
                }],
            )])
        }
        _ if id.starts_with("sheet.work_style.") => {
            let style = work_style(&id["sheet.work_style.".len()..])
                .ok_or(Refusal::Arguments("cmd-why-arguments"))?;
            Ok(vec![Action::commands(
                doc()?,
                vec![Command::SetProperty {
                    path: PropertyPath {
                        target: EntityPath::Layout {
                            id: active_layout(ctx)?,
                        },
                        pointer: "/sheet/work_style".to_owned(),
                    },
                    value: serde_json::to_value(style)
                        .map_err(|_| Refusal::Arguments("cmd-why-arguments"))?,
                }],
            )])
        }
        "sheet.orientation" => {
            doc()?;
            effect(Effect::Sheet(SheetOp::Orientation))
        }
        "sheet.format" => {
            doc()?;
            let format = call
                .str_arg("format")
                .and_then(|id| AssetId::new(id).ok())
                .ok_or(Refusal::Arguments("cmd-why-arguments"))?;
            effect(Effect::Sheet(SheetOp::Format(format)))
        }
        "sheet.format.from_layout" => {
            doc()?;
            effect(Effect::Sheet(SheetOp::FromLayout))
        }
        "file.export_proof.reader" => {
            doc()?;
            effect(Effect::ExportProof(Proof::Reader))
        }
        "file.export_proof.scheme" => {
            doc()?;
            effect(Effect::ExportProof(Proof::Scheme))
        }
        "file.export_proof.dummy" => {
            doc()?;
            effect(Effect::ExportProof(Proof::Dummy))
        }
        _ if id.starts_with("file.export_data.") => {
            doc()?;
            let format = data_export(&id["file.export_data.".len()..])
                .ok_or(Refusal::Arguments("cmd-why-arguments"))?;
            effect(Effect::ExportData(format))
        }
        "automation.copy_cli" => effect(Effect::CopyCli(doc()?)),
        "automation.export_job_schema" => effect(Effect::ExportSchema),
        "panel.gang.add_item" | "panel.gang.add_product" => {
            doc()?;
            effect(Effect::Gang(if id == "panel.gang.add_item" {
                GangOp::AddItem
            } else {
                GangOp::AddProduct
            }))
        }
        "panel.cut_plan.show_in_canvas" => {
            doc()?;
            effect(Effect::CutPlan(CutPlanOp::ShowInCanvas))
        }
        _ if id.starts_with("panel.output.") => {
            doc()?;
            effect(Effect::Output(match id {
                "panel.output.apply_profile" => OutputOp::ApplyProfile,
                "panel.output.save_profile" => OutputOp::SaveProfile,
                "panel.output.update_profile" => OutputOp::UpdateProfile,
                "panel.output.choose_dir" => OutputOp::ChooseDir,
                "panel.output.reveal" => OutputOp::Reveal,
                _ => return Err(Refusal::NotYet),
            }))
        }
        _ if id.starts_with("job.new_layout.") => {
            let kind = layout_kind(&id["job.new_layout.".len()..])
                .ok_or(Refusal::Arguments("cmd-why-arguments"))?;
            doc()?;
            effect(Effect::NewLayout(kind))
        }
        "job.duplicate_layout" | "job.delete_layout" => {
            let layout = ctx
                .view
                .and_then(|v| v.active_layout)
                .ok_or(Refusal::Unavailable("cmd-why-layout"))?;
            let request = if id == "job.duplicate_layout" {
                layouts::duplicate_layout(doc()?, layout)
            } else {
                layouts::delete_layout(doc()?, layout)
            };
            Ok(vec![Action::request(request)])
        }
        // The page assignment of every layout is a section of the job tab of the inspector.
        "job.distribute_pages" => {
            doc()?;
            effect(Effect::DistributePages)
        }
        // The session checks the job again; the Prüfungen panel shows and announces the result.
        "job.check" => {
            let doc = doc()?;
            Ok(vec![
                Action::request(Request::Validate { doc }),
                Action::Effect(Effect::Check(doc)),
            ])
        }
        _ if change_of(id).is_some() => {
            effect(Effect::Canvas(change_of(id).ok_or(Refusal::Unknown)?))
        }
        // The two selected slots swap their pages: the canvas judges the selection itself.
        "sheet.slots.swap" => effect(Effect::Canvas(Change::Item(ItemOp::SwapSlots))),
        // The commands of the context menus name the item they were opened on.
        _ if id.starts_with("canvas.") => effect(Effect::Canvas(
            item_change(id, call.args.as_ref()).ok_or(Refusal::Arguments("cmd-why-arguments"))?,
        )),
        "view.theme.dark" => Ok(settings(&|s| s.theme = Theme::Dark)),
        "view.theme.light" => Ok(settings(&|s| s.theme = Theme::Light)),
        "view.theme.system" => Ok(settings(&|s| s.theme = Theme::System)),
        "view.theme.high_contrast" => Ok(settings(&|s| s.theme = Theme::HighContrast)),
        "view.units.mm" => Ok(settings(&|s| s.units = Units::Mm)),
        "view.units.cm" => Ok(settings(&|s| s.units = Units::Cm)),
        "view.units.in" => Ok(settings(&|s| s.units = Units::In)),
        "view.units.pt" => Ok(settings(&|s| s.units = Units::Pt)),
        "view.ui_scale" => {
            let scale = call
                .num_arg("scale")
                .ok_or(Refusal::Arguments("cmd-why-arguments"))?;
            Ok(settings(&|s| s.ui_scale = scale))
        }
        "view.ui_scale.up" => Ok(settings(&|s| s.ui_scale = step_scale(s.ui_scale, 1))),
        "view.ui_scale.down" => Ok(settings(&|s| s.ui_scale = step_scale(s.ui_scale, -1))),
        _ if id.starts_with("view.ruler_origin.") => {
            let origin = ruler_origin(&id["view.ruler_origin.".len()..])
                .ok_or(Refusal::Arguments("cmd-why-arguments"))?;
            Ok(settings(&|s| s.ruler_origin = origin))
        }
        _ if id.starts_with("pages.scale.") || id.starts_with("pages.bleed.") => {
            let selection = ctx.view.map_or(&[][..], |v| v.selection.as_slice());
            let commands =
                step_commands(call, selection).ok_or(Refusal::Arguments("cmd-why-arguments"))?;
            Ok(vec![Action::commands(doc()?, commands)])
        }
        _ if id.starts_with("tool.") => {
            let tool = tool(&id["tool.".len()..]).ok_or(Refusal::Arguments("cmd-why-arguments"))?;
            view(ViewChange::Tool { tool })
        }
        _ => Err(Refusal::NotYet),
    }
}

/// The requests of a step of the history as actions: a transaction goes out as a chain.
fn actions_of(requests: Vec<Request>) -> Vec<Action> {
    match requests.first() {
        Some(Request::BeginTx { .. }) => vec![Action::Chain(requests)],
        _ => requests.into_iter().map(Action::request).collect(),
    }
}

/// The selected pages, in the order of the selection.
fn selected_pages(ctx: &Ctx<'_>) -> Vec<PageId> {
    ctx.view.map_or_else(Vec::new, |v| {
        v.selection
            .iter()
            .filter_map(|item| match item {
                SelectionItem::Page { id } => Some(*id),
                _ => None,
            })
            .collect()
    })
}

fn active_layout(ctx: &Ctx<'_>) -> Result<spork_model::LayoutId, Refusal> {
    ctx.view
        .and_then(|v| v.active_layout)
        .ok_or(Refusal::Unavailable("cmd-why-layout"))
}

fn work_style(name: &str) -> Option<WorkStyle> {
    Some(match name {
        "simplex" => WorkStyle::Simplex,
        "work_and_back" => WorkStyle::WorkAndBack,
        "work_and_turn" => WorkStyle::WorkAndTurn,
        "work_and_tumble" => WorkStyle::WorkAndTumble,
        "perfecting" => WorkStyle::Perfecting,
        "work_and_twist" => WorkStyle::WorkAndTwist,
        _ => return None,
    })
}

fn data_export(name: &str) -> Option<DataExport> {
    Some(match name {
        "jdf" => DataExport::Jdf,
        "xjdf" => DataExport::Xjdf,
        "xjdf_zip" => DataExport::XjdfZip,
        "cut_plan" => DataExport::CutPlan,
        "report_html" => DataExport::ReportHtml,
        "ppf" => DataExport::Ppf,
        "cut_dxf" => DataExport::CutDxf,
        "cut_svg" => DataExport::CutSvg,
        "cut_csv" => DataExport::CutCsv,
        "report" => DataExport::Report,
        _ => return None,
    })
}

/// The kind of layout a command of `job.new_layout` names.
fn layout_kind(name: &str) -> Option<LayoutKind> {
    Some(match name {
        "signature" => LayoutKind::Signature,
        "step_repeat" => LayoutKind::StepRepeat,
        "cut_stack" => LayoutKind::CutStack,
        "nup" => LayoutKind::NUpSequential,
        "gang" => LayoutKind::Gang,
        "tiling" => LayoutKind::Tiling,
        "manual" => LayoutKind::Manual,
        _ => return None,
    })
}

fn tool(name: &str) -> Option<Tool> {
    Some(match name {
        "select" => Tool::Select,
        "hand" => Tool::Hand,
        "zoom" => Tool::Zoom,
        "assign" => Tool::Assign,
        "transform" => Tool::Transform,
        "mark" => Tool::Mark,
        "guide" => Tool::Guide,
        "measure" => Tool::Measure,
        "text" => Tool::Text,
        _ => return None,
    })
}

/// `sheet_bottom_left` and the like.
fn ruler_origin(name: &str) -> Option<RulerOrigin> {
    let (area, corner) = name.split_once('_')?;
    Some(RulerOrigin {
        area: match area {
            "sheet" => RulerBox::Sheet,
            "plate" => RulerBox::Plate,
            "printable" => RulerBox::Printable,
            _ => return None,
        },
        corner: match corner {
            "bottom_left" => RulerCorner::BottomLeft,
            "top_left" => RulerCorner::TopLeft,
            _ => return None,
        },
    })
}

fn theme(name: &str) -> Option<Theme> {
    Some(match name {
        "dark" => Theme::Dark,
        "light" => Theme::Light,
        "system" => Theme::System,
        "high_contrast" => Theme::HighContrast,
        _ => return None,
    })
}

fn units(name: &str) -> Option<Units> {
    Some(match name {
        "mm" => Units::Mm,
        "cm" => Units::Cm,
        "in" => Units::In,
        "pt" => Units::Pt,
        _ => return None,
    })
}

/// The state of the check mark of a command in the menu: `None` for a command without one (and
/// for list commands, whose items carry their own). A command whose state the app does not
/// know yet is unchecked.
#[must_use]
pub fn checked(
    spec: &CommandSpec,
    state: &State,
    doc: Option<DocId>,
    focus_mode: bool,
    window: &WindowView,
) -> Option<bool> {
    if spec.check == Check::None || spec.list {
        return None;
    }
    // An alias shows the state of the command it runs (`marks.toggle_all`, `view.guides.show`).
    let id = spec.target();
    let view = doc.and_then(|d| state.view(d));
    let on = if id == "view.focus_mode" {
        focus_mode
    } else if let Some(name) = id.strip_prefix("tool.") {
        tool(name).zip(view).is_some_and(|(t, v)| v.tool == t)
    } else if let Some(active) = view.map(|v| v.active_side)
        && let Some(on) = window.checked(id, active)
    {
        // What the window owns: view mode, side pair, overlays and snap switches.
        on
    } else if let Some(name) = id.strip_prefix("view.theme.") {
        theme(name).is_some_and(|t| state.settings.theme == t)
    } else if let Some(name) = id.strip_prefix("view.units.") {
        units(name).is_some_and(|u| state.settings.units == u)
    } else if let Some(name) = id.strip_prefix("view.ruler_origin.") {
        ruler_origin(name).is_some_and(|o| state.settings.ruler_origin == o)
    } else {
        false
    };
    Some(on)
}

/// The next scale of the list above or below the current one; the ends stay.
fn step_scale(current: f64, direction: i32) -> f64 {
    let at = |i: usize| UI_SCALES[i];
    if direction > 0 {
        UI_SCALES
            .iter()
            .copied()
            .find(|s| *s > current + 0.005)
            .unwrap_or(at(UI_SCALES.len() - 1))
    } else {
        UI_SCALES
            .iter()
            .rev()
            .copied()
            .find(|s| *s < current - 0.005)
            .unwrap_or(at(0))
    }
}

/// The request that pins or unpins a call: `settings.pinned_commands` with the call added at the
/// end or taken out.
#[must_use]
pub fn pin_request(settings: &Settings, call: &str, pinned: bool) -> Request {
    let mut next = settings.clone();
    next.pinned_commands.retain(|c| c != call);
    if pinned {
        next.pinned_commands.push(call.to_owned());
    }
    Request::SetSettings {
        settings: Box::new(next),
    }
}

#[cfg(test)]
mod tests {
    use spork_i18n::Lang;
    use spork_model::LayoutId;
    use spork_model::layout::SlotKey;

    use super::*;
    use crate::commands::condition::{GenKind, Kind, Selection};
    use crate::texts::Texts;

    const LAYOUT: LayoutId = LayoutId(uuid::Uuid::from_u128(3));

    /// The standard workspaces, as the shell lists them.
    static ENTRIES: std::sync::LazyLock<Vec<Entry>> = std::sync::LazyLock::new(|| {
        workspaces::STANDARD
            .iter()
            .map(|w| Entry {
                id: w.id.to_owned(),
                title: w.title.to_owned(),
            })
            .collect()
    });

    fn everything() -> Facts {
        Facts {
            doc: true,
            saved: true,
            can_undo: true,
            can_redo: true,
            layout: true,
            generator: Some(GenKind::Manual),
            selection: Selection::with(&[(Kind::Slot, 1)]),
            sep_worker: true,
            data: true,
            service: true,
            ..Facts::default()
        }
    }

    fn view() -> ViewState {
        ViewState {
            active_layout: Some(LAYOUT),
            active_sheet: 2,
            ..ViewState::default()
        }
    }

    fn requests(call: &Invocation, ctx: &Ctx<'_>, facts: &Facts) -> Vec<Request> {
        run(call, ctx, facts)
            .expect("the command runs")
            .into_iter()
            .map(|a| match a {
                Action::Request(r) => *r,
                Action::Effect(e) => panic!("effect {e:?}"),
                Action::Chain(c) => panic!("chain {c:?}"),
            })
            .collect()
    }

    fn with<'a>(settings: &'a Settings, view: Option<&'a ViewState>) -> Ctx<'a> {
        Ctx {
            doc: Some(DocId(7)),
            view,
            settings,
            focus: Focus::Canvas,
            workspaces: &ENTRIES,
        }
    }

    #[test]
    fn the_commands_of_the_variable_data_show_the_panel_or_change_the_source() {
        use crate::panels::variable_data::Tab;
        let (settings, view) = (Settings::default(), view());
        let ctx = with(&settings, Some(&view));
        let facts = everything();
        let effect = |id: &str, args: Option<serde_json::Value>| {
            let call = match args {
                Some(args) => Invocation::with(id, args),
                None => Invocation::new(id),
            };
            run(&call, &ctx, &facts)
        };
        for (id, tab) in [
            ("job.data.fields", Tab::Fields),
            ("job.data.preview", Tab::Records),
            ("job.data.check", Tab::Check),
        ] {
            assert_eq!(
                effect(id, None),
                Ok(vec![Action::Effect(Effect::Data(DataOp::Show(tab)))])
            );
        }
        assert_eq!(
            effect("job.data.source", None),
            Ok(vec![Action::Effect(Effect::Data(DataOp::Pick))])
        );
        assert_eq!(
            effect("panel.variable_data.reload", None),
            Ok(vec![Action::Effect(Effect::Data(DataOp::Reload))])
        );
        assert_eq!(
            effect(
                "panel.variable_data.add_text_mark",
                Some(serde_json::json!({ "field": "Name" }))
            ),
            Ok(vec![Action::Effect(Effect::Data(DataOp::AddTextMark(
                Some("Name".into())
            )))])
        );
        // Removing the source writes `null` to `/data` of the job.
        let sent = requests(&Invocation::new("panel.variable_data.remove"), &ctx, &facts);
        let [
            Request::Dispatch {
                command: Command::SetProperty { path, value },
                ..
            },
        ] = &sent[..]
        else {
            panic!("one change: {sent:?}");
        };
        assert_eq!(path.pointer, "/data");
        assert!(value.is_null());
    }

    #[test]
    fn the_commands_of_the_variable_data_need_a_source_and_a_job_that_can_be_changed() {
        let (settings, view) = (Settings::default(), view());
        let ctx = with(&settings, Some(&view));
        let none = Facts {
            data: false,
            ..everything()
        };
        for id in [
            "job.data.fields",
            "panel.variable_data.reload",
            "panel.variable_data.remove",
            "panel.variable_data.add_text_mark",
        ] {
            assert_eq!(
                run(&Invocation::new(id), &ctx, &none),
                Err(Refusal::Unavailable("cmd-why-data")),
                "{id}"
            );
        }
        let read_only = Facts {
            read_only: true,
            ..everything()
        };
        assert!(run(&Invocation::new("job.data.source"), &ctx, &read_only).is_err());
        assert!(
            run(
                &Invocation::new("panel.variable_data.remove"),
                &ctx,
                &read_only
            )
            .is_err()
        );
    }

    #[test]
    fn a_workspace_is_chosen_by_its_id() {
        let (settings, view) = (Settings::default(), view());
        let ctx = with(&settings, Some(&view));
        let call = Invocation::with("window.workspace", serde_json::json!({ "id": "marks" }));
        assert_eq!(
            run(&call, &ctx, &everything()),
            Ok(vec![Action::Effect(Effect::Workspace("marks".into()))])
        );
        let unknown = Invocation::with("window.workspace", serde_json::json!({ "id": "mine" }));
        assert_eq!(
            run(&unknown, &ctx, &everything()),
            Err(Refusal::Arguments("cmd-why-arguments"))
        );
        assert_eq!(
            run(&Invocation::new("window.workspace"), &ctx, &everything()),
            Err(Refusal::Arguments("cmd-why-arguments"))
        );
    }

    #[test]
    fn without_a_job_only_the_start_workspace_can_be_chosen() {
        let settings = Settings::default();
        let ctx = Ctx {
            doc: None,
            view: None,
            settings: &settings,
            focus: Focus::Canvas,
            workspaces: &ENTRIES,
        };
        let facts = Facts::default();
        let start = Invocation::with("window.workspace", serde_json::json!({ "id": "start" }));
        assert_eq!(
            run(&start, &ctx, &facts),
            Ok(vec![Action::Effect(Effect::Workspace("start".into()))])
        );
        let impose = Invocation::with("window.workspace", serde_json::json!({ "id": "impose" }));
        assert_eq!(
            run(&impose, &ctx, &facts),
            Err(Refusal::Unavailable("cmd-why-doc"))
        );
    }

    #[test]
    fn a_panel_is_shown_by_its_id_and_an_unknown_one_is_refused() {
        let settings = Settings::default();
        let ctx = with(&settings, None);
        let facts = Facts::default();
        for (id, panel) in [
            ("tasks", PanelId::Tasks),
            ("issues", PanelId::Issues),
            ("page_preview", PanelId::PagePreview),
        ] {
            let call = Invocation::with("window.panel", serde_json::json!({ "panel": id }));
            assert_eq!(
                run(&call, &ctx, &facts),
                Ok(vec![Action::Effect(Effect::Panel(panel))]),
                "{id}"
            );
        }
        let unknown = Invocation::with("window.panel", serde_json::json!({ "panel": "mine" }));
        assert_eq!(
            run(&unknown, &ctx, &facts),
            Err(Refusal::Arguments("cmd-why-arguments"))
        );
    }

    #[test]
    fn the_window_commands_become_effects() {
        let (settings, shown) = (Settings::default(), view());
        let ctx = with(&settings, Some(&shown));
        let effect = |id: &str| run(&Invocation::new(id), &ctx, &everything());
        let only = |e: Effect| Ok(vec![Action::Effect(e)]);
        assert_eq!(effect("view.focus_mode"), only(Effect::FocusMode));
        assert_eq!(
            effect("window.workspace.save_as"),
            only(Effect::SaveWorkspaceAs)
        );
        assert_eq!(
            effect("window.workspace.reset"),
            only(Effect::ResetWorkspace)
        );
        assert_eq!(effect("window.reset_layout"), only(Effect::ResetWorkspace));
        assert_eq!(effect("window.new"), only(Effect::NewWindow));
        assert_eq!(
            effect("panel.focus_next"),
            only(Effect::FocusArea { forward: true })
        );
        assert_eq!(
            effect("panel.focus_previous"),
            only(Effect::FocusArea { forward: false })
        );
        // A second window shows a document: without one the command is refused.
        let none = with(&settings, None);
        let none = Ctx { doc: None, ..none };
        assert_eq!(
            run(&Invocation::new("window.new"), &none, &everything()),
            Err(Refusal::Unavailable("cmd-why-doc"))
        );
    }

    #[test]
    fn a_workspace_of_the_user_can_be_chosen() {
        let settings = Settings::default();
        let mine = [Entry {
            id: "user-1".into(),
            title: "Mine".into(),
        }];
        let ctx = Ctx {
            workspaces: &mine,
            ..with(&settings, None)
        };
        let call = Invocation::with("window.workspace", serde_json::json!({ "id": "user-1" }));
        assert_eq!(
            run(&call, &ctx, &everything()),
            Ok(vec![Action::Effect(Effect::Workspace("user-1".into()))])
        );
        let other = Invocation::with("window.workspace", serde_json::json!({ "id": "impose" }));
        assert_eq!(
            run(&other, &ctx, &everything()),
            Err(Refusal::Arguments("cmd-why-arguments")),
            "only the listed workspaces can be chosen"
        );
    }

    #[test]
    fn undo_and_redo_go_to_the_document() {
        let (settings, view) = (Settings::default(), view());
        let ctx = with(&settings, Some(&view));
        assert_eq!(
            requests(&Invocation::new("edit.undo"), &ctx, &everything()),
            [Request::Undo { doc: DocId(7) }]
        );
        assert_eq!(
            requests(&Invocation::new("edit.redo"), &ctx, &everything()),
            [Request::Redo { doc: DocId(7) }]
        );
    }

    fn page(n: u128) -> PageId {
        PageId(uuid::Uuid::from_u128(n))
    }

    fn pages(ids: &[u128]) -> ViewState {
        ViewState {
            selection: ids
                .iter()
                .map(|&id| SelectionItem::Page { id: page(id) })
                .collect(),
            ..view()
        }
    }

    fn scale_of(command: &Command) -> (&EntityPath, &serde_json::Value) {
        let Command::SetProperty { path, value } = command else {
            panic!("{command:?}");
        };
        assert_eq!(path.pointer, "/adjust/scale");
        (&path.target, value)
    }

    #[test]
    fn scaling_one_page_sets_its_scale_and_several_pages_form_one_step() {
        let settings = Settings::default();
        let facts = Facts {
            selection: Selection::with(&[(Kind::Page, 2)]),
            ..everything()
        };
        let one = pages(&[4]);
        let ctx = with(&settings, Some(&one));
        let call = Invocation::with("pages.scale.percent", serde_json::json!({"percent": 80}));
        let sent = requests(&call, &ctx, &facts);
        let [
            Request::Dispatch {
                doc,
                command,
                if_revision: None,
            },
        ] = sent.as_slice()
        else {
            panic!("{sent:?}");
        };
        assert_eq!(*doc, DocId(7));
        let (target, value) = scale_of(command);
        assert_eq!(*target, EntityPath::Page { id: page(4) });
        assert_eq!(
            *value,
            serde_json::json!({"kind": "percent", "x": 80.0, "y": 80.0})
        );

        let three = pages(&[4, 5, 6]);
        let ctx = with(&settings, Some(&three));
        let Ok(actions) = run(&Invocation::new("pages.scale.fit"), &ctx, &facts) else {
            panic!("the command runs");
        };
        let [Action::Chain(chain)] = actions.as_slice() else {
            panic!("{actions:?}");
        };
        assert!(matches!(
            chain.first(),
            Some(Request::BeginTx { label: None, .. })
        ));
        assert!(matches!(chain.last(), Some(Request::CommitTx { .. })));
        let scaled: Vec<_> = chain
            .iter()
            .filter_map(|r| match r {
                Request::Dispatch { command, .. } => Some(scale_of(command)),
                _ => None,
            })
            .collect();
        assert_eq!(scaled.len(), 3);
        assert!(
            scaled
                .iter()
                .all(|(_, v)| **v == serde_json::json!({"kind": "fit"}))
        );
    }

    #[test]
    fn the_scale_modes_and_the_percent_range_are_checked() {
        let selection = pages(&[1]).selection;
        let kind = |id: &str| {
            let commands = step_commands(&Invocation::new(id), &selection)
                .unwrap_or_else(|| panic!("{id} makes commands"));
            scale_of(&commands[0]).1.clone()
        };
        assert_eq!(
            kind("pages.scale.none"),
            serde_json::json!({"kind": "none"})
        );
        assert_eq!(
            kind("pages.scale.fill"),
            serde_json::json!({"kind": "fill"})
        );
        assert_eq!(
            kind("pages.scale.stretch"),
            serde_json::json!({"kind": "stretch"})
        );
        let percent = |p: serde_json::Value| {
            step_commands(
                &Invocation::with("pages.scale.percent", serde_json::json!({"percent": p})),
                &selection,
            )
        };
        assert!(percent(serde_json::json!(1)).is_some());
        assert!(percent(serde_json::json!(1000)).is_some());
        assert!(percent(serde_json::json!(0.5)).is_none(), "below 1 %");
        assert!(percent(serde_json::json!(1001)).is_none(), "above 1000 %");
        assert!(step_commands(&Invocation::new("pages.scale.percent"), &selection).is_none());
        assert!(step_commands(&Invocation::new("edit.undo"), &selection).is_none());
        // Slots and other items are not pages: nothing to scale.
        let slots = vec![SelectionItem::Layout { id: LAYOUT }];
        assert!(step_commands(&Invocation::new("pages.scale.fit"), &slots).is_none());
    }

    /// `panels-core.md` 8.8 test 3: "Anschnitt erzeugen (spiegeln)" sets the bleed source of the
    /// selected pages to a generated bleed.
    #[test]
    fn the_bleed_commands_set_the_bleed_source_of_the_selected_pages() {
        let selection = pages(&[1, 2]).selection;
        let source = |id: &str| {
            let commands = step_commands(&Invocation::new(id), &selection)
                .unwrap_or_else(|| panic!("{id} makes commands"));
            assert_eq!(commands.len(), 2, "{id}: one per page");
            let Command::SetProperty { path, value } = &commands[0] else {
                panic!("{id}: not a property");
            };
            assert_eq!(path.pointer, "/adjust/bleed_source");
            value.clone()
        };
        assert_eq!(
            source("pages.bleed.mirror"),
            serde_json::json!({"kind": "generate", "mode": "mirror", "width": "3mm"})
        );
        assert_eq!(
            source("pages.bleed.stretch"),
            serde_json::json!({"kind": "generate", "mode": "stretch", "width": "3mm"})
        );
        assert_eq!(
            source("pages.bleed.remove"),
            serde_json::json!({"kind": "none"})
        );
        let slots = vec![SelectionItem::Layout { id: LAYOUT }];
        assert!(step_commands(&Invocation::new("pages.bleed.mirror"), &slots).is_none());
    }

    #[test]
    fn selection_commands_follow_the_focus() {
        let (settings, view) = (Settings::default(), view());
        let mut ctx = with(&settings, Some(&view));
        let select_all =
            |ctx: &Ctx<'_>| requests(&Invocation::new("edit.select_all"), ctx, &everything());
        let scope = |scope| {
            [Request::UpdateView {
                doc: DocId(7),
                change: ViewChange::SelectAll { scope },
            }]
        };
        assert_eq!(select_all(&ctx), scope(SelectScope::SlotsOfSheet));
        ctx.focus = Focus::Marks;
        assert_eq!(select_all(&ctx), scope(SelectScope::MarksOfLayout));
        ctx.focus = Focus::Pages;
        assert_eq!(select_all(&ctx), scope(SelectScope::Pages));
        assert_eq!(
            requests(&Invocation::new("edit.select_none"), &ctx, &everything()),
            [Request::UpdateView {
                doc: DocId(7),
                change: ViewChange::Select {
                    items: vec![],
                    mode: SelectMode::Replace
                },
            }]
        );
        assert_eq!(
            requests(
                &Invocation::new("edit.select_similar.same_row"),
                &ctx,
                &everything()
            ),
            [Request::UpdateView {
                doc: DocId(7),
                change: ViewChange::SelectSimilar {
                    to: Similar::SameRow
                },
            }]
        );
    }

    #[test]
    fn sheets_sides_and_tools_change_the_view_state() {
        let (settings, shown) = (Settings::default(), view());
        let ctx = with(&settings, Some(&shown));
        let change = |id: &str| match requests(&Invocation::new(id), &ctx, &everything()).remove(0)
        {
            Request::UpdateView { doc, change } => {
                assert_eq!(doc, DocId(7));
                change
            }
            other => panic!("{other:?}"),
        };
        assert_eq!(change("sheet.next"), ViewChange::StepSheet { delta: 1 });
        assert_eq!(
            change("sheet.previous"),
            ViewChange::StepSheet { delta: -1 }
        );
        assert_eq!(change("sheet.first"), ViewChange::FirstSheet);
        assert_eq!(change("sheet.last"), ViewChange::LastSheet);
        assert_eq!(change("sheet.flip"), ViewChange::FlipSide);
        // Choosing a side shows it in the session and ends a pair of sides in the window.
        let back = run(&Invocation::new("view.side.back"), &ctx, &everything()).unwrap();
        assert_eq!(
            back,
            vec![
                Action::request(Request::UpdateView {
                    doc: DocId(7),
                    change: ViewChange::Show {
                        layout: LAYOUT,
                        sheet: 2,
                        side: Side::Back
                    },
                }),
                Action::Effect(Effect::Canvas(Change::Single)),
            ]
        );
        for (id, tool) in [
            ("tool.select", Tool::Select),
            ("tool.hand", Tool::Hand),
            ("tool.zoom", Tool::Zoom),
            ("tool.assign", Tool::Assign),
            ("tool.transform", Tool::Transform),
            ("tool.mark", Tool::Mark),
            ("tool.guide", Tool::Guide),
            ("tool.measure", Tool::Measure),
            ("tool.text", Tool::Text),
        ] {
            assert_eq!(change(id), ViewChange::Tool { tool }, "{id}");
        }
    }

    #[test]
    fn the_commands_of_the_window_become_effects_for_the_canvas() {
        use crate::canvas::{Mode, Overlay, Pair, Preset, Snap, Zoom};
        let (settings, shown) = (Settings::default(), view());
        let ctx = with(&settings, Some(&shown));
        let effect = |id: &str| {
            let mut actions = run(&Invocation::new(id), &ctx, &everything()).expect(id);
            assert_eq!(actions.len(), 1, "{id}");
            match actions.remove(0) {
                Action::Effect(e) => e,
                other => panic!("{id}: {other:?}"),
            }
        };
        for (id, change) in [
            ("view.mode.overview", Change::Mode(Mode::Overview)),
            (
                "view.mode.output_preview",
                Change::Mode(Mode::OutputPreview),
            ),
            ("view.overlay.grain", Change::Overlay(Overlay::Grain)),
            // The aliases run the switch they point to.
            ("marks.toggle_all", Change::Overlay(Overlay::Marks)),
            ("view.guides.show", Change::Overlay(Overlay::Guides)),
            (
                "view.overlay_preset.minimal",
                Change::Preset(Preset::Minimal),
            ),
            ("view.snap.printable", Change::Snap(Snap::Printable)),
            ("view.side.side_by_side", Change::Pair(Pair::SideBySide)),
            ("view.zoom_fit", Change::Zoom(Zoom::Fit)),
        ] {
            assert_eq!(effect(id), Effect::Canvas(change), "{id}");
        }
        // Key 7 opens the panel of the 3D fold preview instead of changing the canvas.
        assert_eq!(effect("view.mode.3d"), Effect::Panel(PanelId::Fold3d));
        assert_eq!(
            effect("sheet.duplex_registration"),
            Effect::Panel(PanelId::Registration)
        );
    }

    #[test]
    fn the_commands_of_a_context_menu_need_the_item_they_work_on() {
        use crate::canvas::{Align, ItemOp};
        let (settings, shown) = (Settings::default(), view());
        let ctx = with(&settings, Some(&shown));
        let facts = everything();
        let change = |call: &Invocation| match run(call, &ctx, &facts).as_deref() {
            Ok([Action::Effect(Effect::Canvas(change))]) => Ok(*change),
            Ok(other) => panic!("{other:?}"),
            Err(refusal) => Err(refusal.clone()),
        };
        assert_eq!(
            change(&Invocation::with(
                "canvas.guide.delete",
                serde_json::json!({ "guide": 1 })
            )),
            Ok(Change::Item(ItemOp::DeleteGuide(1)))
        );
        assert_eq!(
            change(&Invocation::new("canvas.block.align.gripper")),
            Ok(Change::Item(ItemOp::AlignBlock(Align::Gripper)))
        );
        // A palette call without the guide has nothing to lock.
        assert_eq!(
            change(&Invocation::new("canvas.guide.lock")),
            Err(Refusal::Arguments("cmd-why-arguments"))
        );
        assert_eq!(
            change(&Invocation::new("canvas.edit_value")),
            Err(Refusal::Arguments("cmd-why-arguments"))
        );
    }

    #[test]
    fn a_settings_command_changes_only_its_field() {
        let settings = Settings::default();
        let ctx = with(&settings, None);
        let next = |call: Invocation| match requests(&call, &ctx, &everything()).remove(0) {
            Request::SetSettings { settings } => *settings,
            other => panic!("{other:?}"),
        };
        let mut expected = settings.clone();
        expected.theme = Theme::HighContrast;
        assert_eq!(next(Invocation::new("view.theme.high_contrast")), expected);

        let mut expected = settings.clone();
        expected.units = Units::Pt;
        assert_eq!(next(Invocation::new("view.units.pt")), expected);

        let mut expected = settings.clone();
        expected.ruler_origin = RulerOrigin {
            area: RulerBox::Plate,
            corner: RulerCorner::TopLeft,
        };
        assert_eq!(
            next(Invocation::new("view.ruler_origin.plate_top_left")),
            expected
        );

        let mut expected = settings.clone();
        expected.ui_scale = 1.5;
        assert_eq!(
            next(Invocation::with(
                "view.ui_scale",
                serde_json::json!({"scale": 1.5})
            )),
            expected
        );
    }

    #[test]
    fn the_ui_scale_steps_along_the_list_and_stops_at_the_ends() {
        assert!((step_scale(1.0, 1) - 1.1).abs() < 1e-9);
        assert!((step_scale(1.0, -1) - 0.9).abs() < 1e-9);
        assert!((step_scale(2.0, 1) - 2.0).abs() < 1e-9);
        assert!((step_scale(0.8, -1) - 0.8).abs() < 1e-9);
        assert!(
            (step_scale(1.17, 1) - 1.25).abs() < 1e-9,
            "from between two steps"
        );
        let settings = Settings {
            ui_scale: 1.25,
            ..Settings::default()
        };
        let ctx = with(&settings, None);
        let Request::SetSettings { settings: next } =
            requests(&Invocation::new("view.ui_scale.up"), &ctx, &everything()).remove(0)
        else {
            panic!()
        };
        assert!((next.ui_scale - 1.5).abs() < 1e-9);
    }

    #[test]
    fn a_list_call_without_its_arguments_is_refused() {
        let settings = Settings::default();
        let ctx = with(&settings, None);
        assert_eq!(
            run(&Invocation::new("view.ui_scale"), &ctx, &everything()),
            Err(Refusal::Arguments("cmd-why-arguments"))
        );
    }

    #[test]
    fn some_commands_open_something_in_the_shell() {
        let settings = Settings::default();
        let ctx = with(&settings, None);
        let facts = Facts::default();
        let effect = |id: &str| run(&Invocation::new(id), &ctx, &facts).unwrap();
        assert_eq!(
            effect("edit.command_palette"),
            [Action::Effect(Effect::OpenPalette)]
        );
        assert_eq!(
            effect("file.settings"),
            [Action::Effect(Effect::OpenSettings(None))]
        );
        assert_eq!(effect("file.quit"), [Action::Effect(Effect::Quit)]);
        assert_eq!(
            effect("edit.shortcuts"),
            [Action::Effect(Effect::OpenSettings(Some("shortcuts")))]
        );
        assert_eq!(
            effect("window.workspace.manage"),
            [Action::Effect(Effect::OpenSettings(Some("workspaces")))]
        );
        assert_eq!(
            effect("help.shortcuts"),
            [Action::Effect(Effect::ShowShortcuts)]
        );
    }

    #[test]
    fn a_command_without_its_conditions_does_nothing_and_says_why() {
        let (settings, shown) = (Settings::default(), view());
        let mut ctx = with(&settings, Some(&shown));
        ctx.doc = None;
        assert_eq!(
            run(&Invocation::new("edit.select_all"), &ctx, &Facts::default()),
            Err(Refusal::Unavailable("cmd-why-doc"))
        );
        let ctx = with(&settings, Some(&shown));
        let typing = Facts {
            text_focus: true,
            ..everything()
        };
        assert_eq!(
            run(&Invocation::new("sheet.flip"), &ctx, &typing),
            Err(Refusal::Unavailable("cmd-why-no-text-focus"))
        );
        assert_eq!(
            run(
                &Invocation::new("edit.undo"),
                &ctx,
                &Facts {
                    can_undo: false,
                    ..everything()
                }
            ),
            Err(Refusal::Unavailable("cmd-why-can-undo"))
        );
    }

    #[test]
    fn a_new_layout_is_left_to_the_shell_which_knows_the_job() {
        let (settings, shown) = (Settings::default(), view());
        let ctx = with(&settings, Some(&shown));
        let kinds = [
            ("signature", LayoutKind::Signature),
            ("step_repeat", LayoutKind::StepRepeat),
            ("cut_stack", LayoutKind::CutStack),
            ("nup", LayoutKind::NUpSequential),
            ("gang", LayoutKind::Gang),
            ("tiling", LayoutKind::Tiling),
            ("manual", LayoutKind::Manual),
        ];
        for (name, kind) in kinds {
            let call = Invocation::new(&format!("job.new_layout.{name}"));
            assert_eq!(
                run(&call, &ctx, &everything()),
                Ok(vec![Action::Effect(Effect::NewLayout(kind))]),
                "{name}"
            );
        }
        // Without a document nothing is added.
        let none = Ctx {
            doc: None,
            ..with(&settings, Some(&shown))
        };
        let call = Invocation::new("job.new_layout.signature");
        assert!(run(&call, &none, &everything()).is_err());
    }

    #[test]
    fn a_layout_is_copied_and_removed_by_its_id() {
        let (settings, shown) = (Settings::default(), view());
        let ctx = with(&settings, Some(&shown));
        let copied = run(
            &Invocation::new("job.duplicate_layout"),
            &ctx,
            &everything(),
        )
        .unwrap();
        assert!(matches!(
            copied.as_slice(),
            [Action::Request(r)] if matches!(
                **r,
                Request::Dispatch {
                    command: Command::DuplicateLayout { id, at: None, .. },
                    ..
                } if id == LAYOUT
            )
        ));
        let removed = run(&Invocation::new("job.delete_layout"), &ctx, &everything()).unwrap();
        assert!(matches!(
            removed.as_slice(),
            [Action::Request(r)] if matches!(
                **r,
                Request::Dispatch { command: Command::RemoveLayout { id }, .. } if id == LAYOUT
            )
        ));
    }

    #[test]
    fn distributing_pages_opens_the_inspector_on_the_job() {
        let (settings, shown) = (Settings::default(), view());
        let ctx = with(&settings, Some(&shown));
        let actions = run(
            &Invocation::new("job.distribute_pages"),
            &ctx,
            &everything(),
        )
        .unwrap();
        assert!(matches!(
            actions.as_slice(),
            [Action::Effect(Effect::DistributePages)]
        ));
    }

    #[test]
    fn only_the_listed_commands_run() {
        let (settings, shown) = (Settings::default(), view());
        let ctx = with(&settings, Some(&shown));
        let facts = everything();
        // The one command that asks for exactly two slots is judged with two selected.
        let two = Facts {
            selection: Selection::with(&[(Kind::Slot, 2)]),
            ..everything()
        };
        let pages = Facts {
            selection: Selection::with(&[(Kind::Page, 1)]),
            ..everything()
        };
        let three = Facts {
            selection: Selection::with(&[(Kind::Slot, 3)]),
            ..everything()
        };
        let marks = Facts {
            selection: Selection::with(&[(Kind::Mark, 1)]),
            ..everything()
        };
        let signature = Facts {
            generator: Some(GenKind::Signature),
            ..everything()
        };
        let source = Facts {
            selection: Selection::with(&[(Kind::Source, 1)]),
            ..everything()
        };
        let gang = Facts {
            generator: Some(GenKind::Gang),
            ..everything()
        };
        for spec in registry::all() {
            let facts = if spec.id == "file.replace_source" {
                &source
            } else if spec.id.starts_with("panel.gang.add_") {
                &gang
            } else if spec.id.starts_with("pages.")
                && IMPLEMENTED.contains(&spec.target())
                && spec.id != "pages.add"
            {
                &pages
            } else if spec.id.starts_with("sheet.align.") {
                &three
            } else if spec.id == "sheet.slots.swap" {
                &two
            } else if spec.id.starts_with("marks.stacking.") || spec.id.starts_with("panel.marks.")
            {
                &marks
            } else if spec.id.starts_with("pages.scale.") || spec.id.starts_with("pages.bleed.") {
                &pages
            } else if matches!(
                spec.id,
                "sheet.fold_scheme" | "sheet.signature_plan" | "sheet.creep"
            ) {
                &signature
            } else {
                &facts
            };
            let result = run(&Invocation::new(spec.id), &ctx, facts);
            // An alias does what its target does.
            if IMPLEMENTED.contains(&spec.target()) {
                assert!(
                    matches!(result, Ok(_) | Err(Refusal::Arguments(_))),
                    "{} is listed but gives {result:?}",
                    spec.id
                );
            } else {
                assert_eq!(result, Err(Refusal::NotYet), "{} is not listed", spec.id);
            }
        }
        for id in IMPLEMENTED {
            assert!(registry::get(id).is_some(), "{id} is no command");
        }
        // The menu says the same: greyed with the reason "not yet".
        let info = registry::get("job.info").unwrap();
        assert_eq!(status(info, &facts), Err("cmd-why-not-yet"));
        let undo = registry::get("edit.undo").unwrap();
        assert_eq!(status(undo, &facts), Ok(()));
        assert_eq!(
            status(
                undo,
                &Facts {
                    can_undo: false,
                    ..facts
                }
            ),
            Err("cmd-why-can-undo")
        );
    }

    /// Spec `commands.md` 15 no. 6: every condition has a command that is greyed with a reason.
    #[test]
    fn disabled_with_reason() {
        let facts = Facts::default;
        let doc = || Facts {
            doc: true,
            ..Facts::default()
        };
        let slots = |n| Facts {
            layout: true,
            generator: Some(GenKind::Manual),
            selection: Selection::with(&[(Kind::Slot, n)]),
            ..doc()
        };
        let cases: Vec<(&str, Facts, &str)> = vec![
            ("file.save_as", facts(), "cmd-why-doc"),
            (
                "file.add_sources",
                Facts {
                    read_only: true,
                    ..doc()
                },
                "cmd-why-writable",
            ),
            ("automation.copy_cli", doc(), "cmd-why-saved"),
            ("edit.undo", doc(), "cmd-why-can-undo"),
            ("edit.redo", doc(), "cmd-why-can-redo"),
            (
                "file.save",
                Facts {
                    tx_open: true,
                    ..doc()
                },
                "cmd-why-no-tx",
            ),
            (
                "file.export",
                Facts {
                    exporting: true,
                    ..doc()
                },
                "cmd-why-no-export",
            ),
            ("edit.delete", doc(), "cmd-why-selection"),
            ("pages.rotate.cw", doc(), "cmd-why-sel-page"),
            ("file.replace_source", doc(), "cmd-why-sel1-source"),
            ("job.duplicate_layout", doc(), "cmd-why-layout"),
            (
                "sheet.slots.insert_row",
                Facts {
                    layout: true,
                    generator: Some(GenKind::Signature),
                    ..doc()
                },
                "cmd-why-grid",
            ),
            ("job.data.fields", doc(), "cmd-why-data"),
            (
                "edit.paste",
                Facts {
                    layout: true,
                    ..doc()
                },
                "cmd-why-clipboard",
            ),
            ("automation.service_stop", facts(), "cmd-why-service"),
            ("view.mode.separations", doc(), "cmd-why-sep-worker"),
            (
                "sheet.flip",
                Facts {
                    text_focus: true,
                    layout: true,
                    ..doc()
                },
                "cmd-why-no-text-focus",
            ),
            ("sheet.align.left", slots(1), "cmd-why-slots-2"),
            ("sheet.align.distribute_h", slots(2), "cmd-why-slots-3"),
            ("sheet.slots.swap", slots(3), "cmd-why-slots-eq-2"),
        ];
        for lang in Lang::ALL {
            let texts = Texts::new(lang);
            for (id, facts, why) in &cases {
                let spec = registry::get(id).unwrap();
                let failing = spec.availability(facts).expect_err(id);
                assert_eq!(failing.why(), *why, "{id}");
                assert!(texts.has(why), "{lang}: {why} has no text");
                assert!(!texts.get(why).trim().is_empty());
            }
        }
    }

    #[test]
    fn pinning_adds_at_the_end_and_unpinning_takes_out() {
        let settings = Settings {
            pinned_commands: vec!["a".into(), "b".into()],
            ..Settings::default()
        };
        let pinned = |r: Request| match r {
            Request::SetSettings { settings } => settings.pinned_commands,
            other => panic!("{other:?}"),
        };
        assert_eq!(pinned(pin_request(&settings, "c", true)), ["a", "b", "c"]);
        assert_eq!(
            pinned(pin_request(&settings, "a", true)),
            ["b", "a"],
            "pinned again moves to the end"
        );
        assert_eq!(pinned(pin_request(&settings, "a", false)), ["b"]);
    }

    #[test]
    fn the_check_marks_follow_the_view_and_the_settings() {
        let mut state = State::default();
        state.settings.theme = Theme::Light;
        state.settings.units = Units::Cm;
        let doc = DocId(1);
        state.views.insert(
            doc,
            ViewState {
                tool: Tool::Hand,
                active_side: Side::Back,
                ..ViewState::default()
            },
        );
        let mark = |id: &str, doc: Option<DocId>| {
            checked(
                registry::get(id).unwrap(),
                &state,
                doc,
                false,
                &WindowView::default(),
            )
        };
        assert_eq!(mark("tool.hand", Some(doc)), Some(true));
        assert_eq!(mark("tool.select", Some(doc)), Some(false));
        assert_eq!(mark("tool.hand", None), Some(false));
        assert_eq!(mark("view.side.back", Some(doc)), Some(true));
        assert_eq!(mark("view.side.front", Some(doc)), Some(false));
        assert_eq!(mark("view.theme.light", None), Some(true));
        assert_eq!(mark("view.theme.dark", None), Some(false));
        assert_eq!(mark("view.units.cm", None), Some(true));
        assert_eq!(
            mark("view.ruler_origin.sheet_bottom_left", None),
            Some(true)
        );
        assert_eq!(mark("view.ruler_origin.plate_top_left", None), Some(false));
        // No mark at all, and the lists give their items the marks.
        assert_eq!(mark("edit.undo", None), None);
        assert_eq!(mark("window.panel", None), None);
        // What the window owns: the standard preset shows folios, not the grid; an alias shows
        // the state of the command it runs.
        assert_eq!(mark("view.overlay.folios", Some(doc)), Some(true));
        assert_eq!(mark("view.overlay.grid", Some(doc)), Some(false));
        assert_eq!(mark("marks.toggle_all", Some(doc)), Some(true));
        assert_eq!(mark("view.guides.show", Some(doc)), Some(true));
        assert_eq!(mark("view.mode.sheet", Some(doc)), Some(true));
        assert_eq!(mark("view.snap.slots", Some(doc)), Some(true));
        // The focus mode is a switch of the window.
        let spec = registry::get("view.focus_mode").unwrap();
        assert_eq!(
            checked(spec, &state, None, true, &WindowView::default()),
            Some(true)
        );
        assert_eq!(
            checked(spec, &state, None, false, &WindowView::default()),
            Some(false)
        );
    }

    fn single(id: &str, args: Option<serde_json::Value>, view: &ViewState) -> Action {
        let settings = Settings::default();
        let ctx = with(&settings, Some(view));
        let call = match args {
            Some(args) => Invocation::with(id, args),
            None => Invocation::new(id),
        };
        let generator = if id.starts_with("panel.gang.") {
            GenKind::Gang
        } else {
            GenKind::Signature
        };
        let facts = Facts {
            selection: Selection::of(view),
            generator: Some(generator),
            saved: true,
            ..everything()
        };
        let mut actions = run(&call, &ctx, &facts).unwrap_or_else(|e| panic!("{id}: {e:?}"));
        assert_eq!(actions.len(), 1, "{id}: {actions:?}");
        actions.remove(0)
    }

    const PAGE: PageId = PageId(uuid::Uuid::from_u128(11));
    const SOURCE: SourceId = SourceId(uuid::Uuid::from_u128(12));

    fn selecting(item: SelectionItem) -> ViewState {
        ViewState {
            selection: vec![item],
            ..view()
        }
    }

    #[test]
    fn the_commands_that_need_the_shell_give_their_effect() {
        use crate::panels::inspector::model::Tab;
        let pages = selecting(SelectionItem::Page { id: PAGE });
        let part = PartId::from(uuid::Uuid::from_u128(13));
        let format = AssetId::new("builtin.sheet.sra3").expect("an id");
        let sheet = view();
        let table = [
            (
                "file.add_sources",
                None,
                Effect::AddSources {
                    pages: vec![PAGE],
                    behind: false,
                },
            ),
            (
                "pages.add",
                None,
                Effect::AddSources {
                    pages: vec![PAGE],
                    behind: true,
                },
            ),
            ("file.check_links", None, Effect::CheckSources(DocId(7))),
            (
                "pages.insert_blank",
                None,
                Effect::Pages {
                    op: PagesOp::InsertBlank,
                    pages: vec![PAGE],
                },
            ),
            (
                "pages.duplicate",
                None,
                Effect::Pages {
                    op: PagesOp::Duplicate,
                    pages: vec![PAGE],
                },
            ),
            (
                "pages.reverse",
                None,
                Effect::Pages {
                    op: PagesOp::Reverse,
                    pages: vec![PAGE],
                },
            ),
            (
                "pages.assign_part",
                Some(serde_json::json!({ "part": part })),
                Effect::Pages {
                    op: PagesOp::Assign(part),
                    pages: vec![PAGE],
                },
            ),
            (
                "pages.edit_boxes",
                None,
                Effect::Inspector {
                    tab: Tab::Page,
                    section: "boxes",
                },
            ),
            (
                "sheet.press_paper",
                None,
                Effect::Inspector {
                    tab: Tab::Sheet,
                    section: "press",
                },
            ),
            (
                "sheet.plate",
                None,
                Effect::Inspector {
                    tab: Tab::Sheet,
                    section: "press",
                },
            ),
            (
                "sheet.signature_plan",
                None,
                Effect::Panel(PanelId::SignaturePlan),
            ),
            ("sheet.creep", None, Effect::Panel(PanelId::Creep)),
            (
                "automation.hotfolders",
                None,
                Effect::Automation(PanelId::Hotfolders),
            ),
            ("automation.queue", None, Effect::Automation(PanelId::Queue)),
            (
                "automation.service_start",
                None,
                Effect::ServiceControl(crate::automation::control::Op::Start),
            ),
            ("automation.run_in_app", None, Effect::RunInApp),
            ("job.suggest", None, Effect::Panel(PanelId::Suggestions)),
            ("job.add_part.cover", None, Effect::AddPart(PartKind::Cover)),
            ("job.add_part.body", None, Effect::AddPart(PartKind::Body)),
            (
                "job.add_part.insert",
                None,
                Effect::AddPart(PartKind::Insert),
            ),
            (
                "job.add_part.jacket",
                None,
                Effect::AddPart(PartKind::Jacket),
            ),
            ("job.add_part.flat", None, Effect::AddPart(PartKind::Flat)),
            (
                "file.export_data.xjdf_zip",
                None,
                Effect::ExportData(DataExport::XjdfZip),
            ),
            (
                "file.export_data.cut_plan",
                None,
                Effect::ExportData(DataExport::CutPlan),
            ),
            (
                "file.export_data.report_html",
                None,
                Effect::ExportData(DataExport::ReportHtml),
            ),
            (
                "pages.assign_part.new",
                None,
                Effect::Pages {
                    op: PagesOp::AssignNew,
                    pages: vec![PAGE],
                },
            ),
            (
                "pages.rotate.cw",
                None,
                Effect::Pages {
                    op: PagesOp::Rotate(1),
                    pages: vec![PAGE],
                },
            ),
            (
                "pages.rotate.r180",
                None,
                Effect::Pages {
                    op: PagesOp::Rotate(2),
                    pages: vec![PAGE],
                },
            ),
            (
                "pages.rotate.ccw",
                None,
                Effect::Pages {
                    op: PagesOp::Rotate(3),
                    pages: vec![PAGE],
                },
            ),
            (
                "sheet.orientation",
                None,
                Effect::Sheet(SheetOp::Orientation),
            ),
            (
                "sheet.format",
                Some(serde_json::json!({ "format": "builtin.sheet.sra3" })),
                Effect::Sheet(SheetOp::Format(format)),
            ),
            (
                "sheet.format.from_layout",
                None,
                Effect::Sheet(SheetOp::FromLayout),
            ),
            (
                "file.export_proof.reader",
                None,
                Effect::ExportProof(Proof::Reader),
            ),
            (
                "file.export_proof.scheme",
                None,
                Effect::ExportProof(Proof::Scheme),
            ),
            (
                "file.export_proof.dummy",
                None,
                Effect::ExportProof(Proof::Dummy),
            ),
            (
                "file.export_data.report",
                None,
                Effect::ExportData(DataExport::Report),
            ),
            (
                "file.export_data.jdf",
                None,
                Effect::ExportData(DataExport::Jdf),
            ),
            (
                "file.export_data.xjdf",
                None,
                Effect::ExportData(DataExport::Xjdf),
            ),
            (
                "file.export_data.ppf",
                None,
                Effect::ExportData(DataExport::Ppf),
            ),
            (
                "file.export_data.cut_dxf",
                None,
                Effect::ExportData(DataExport::CutDxf),
            ),
            (
                "file.export_data.cut_svg",
                None,
                Effect::ExportData(DataExport::CutSvg),
            ),
            (
                "file.export_data.cut_csv",
                None,
                Effect::ExportData(DataExport::CutCsv),
            ),
            ("automation.copy_cli", None, Effect::CopyCli(DocId(7))),
            ("automation.export_job_schema", None, Effect::ExportSchema),
            ("panel.gang.add_item", None, Effect::Gang(GangOp::AddItem)),
            (
                "panel.gang.add_product",
                None,
                Effect::Gang(GangOp::AddProduct),
            ),
            (
                "panel.cut_plan.show_in_canvas",
                None,
                Effect::CutPlan(CutPlanOp::ShowInCanvas),
            ),
            (
                "panel.output.apply_profile",
                None,
                Effect::Output(OutputOp::ApplyProfile),
            ),
            (
                "panel.output.save_profile",
                None,
                Effect::Output(OutputOp::SaveProfile),
            ),
            (
                "panel.output.update_profile",
                None,
                Effect::Output(OutputOp::UpdateProfile),
            ),
            (
                "panel.output.choose_dir",
                None,
                Effect::Output(OutputOp::ChooseDir),
            ),
            (
                "panel.output.reveal",
                None,
                Effect::Output(OutputOp::Reveal),
            ),
        ];
        for (id, args, effect) in table {
            // Commands that work on pages are judged with a page selected.
            let shown = if id.starts_with("pages.") || id.starts_with("file.add") {
                &pages
            } else {
                &sheet
            };
            assert_eq!(single(id, args, shown), Action::Effect(effect), "{id}");
        }
        let source = selecting(SelectionItem::Source { id: SOURCE });
        assert_eq!(
            single("file.replace_source", None, &source),
            Action::Effect(Effect::ReplaceSource(SOURCE))
        );
    }

    #[test]
    fn the_commands_that_need_nothing_but_the_view_send_their_request() {
        let request = |id: &str, view: &ViewState| match single(id, None, view) {
            Action::Request(request) => *request,
            other => panic!("{id}: {other:?}"),
        };
        let dispatched = |command| Request::Dispatch {
            doc: DocId(7),
            command,
            if_revision: None,
        };
        let pages = selecting(SelectionItem::Page { id: PAGE });
        assert_eq!(
            request("pages.delete", &pages),
            dispatched(Command::RemovePages { ids: vec![PAGE] })
        );
        for (id, style) in [
            ("sheet.work_style.simplex", "simplex"),
            ("sheet.work_style.work_and_back", "work_and_back"),
            ("sheet.work_style.work_and_turn", "work_and_turn"),
            ("sheet.work_style.work_and_tumble", "work_and_tumble"),
            ("sheet.work_style.perfecting", "perfecting"),
            ("sheet.work_style.work_and_twist", "work_and_twist"),
        ] {
            assert_eq!(
                request(id, &view()),
                dispatched(Command::SetProperty {
                    path: PropertyPath {
                        target: EntityPath::Layout { id: LAYOUT },
                        pointer: "/sheet/work_style".to_owned(),
                    },
                    value: style.into(),
                }),
                "{id}"
            );
        }
        assert_eq!(
            request("sheet.reset_overrides", &view()),
            dispatched(Command::ClearSlotOverrides {
                layout: LAYOUT,
                slots: None,
            })
        );
        let key = SlotKey {
            side: Side::Front,
            index: 3,
        };
        let slot = selecting(SelectionItem::Slot {
            layout: LAYOUT,
            sheet: 0,
            slot: key,
        });
        assert_eq!(
            request("sheet.reset_overrides", &slot),
            dispatched(Command::ClearSlotOverrides {
                layout: LAYOUT,
                slots: Some(vec![key]),
            })
        );
    }
}
