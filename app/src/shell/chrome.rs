// SPDX-License-Identifier: GPL-3.0-or-later

//! The frame of the shell window (`docs/specs/ui/shell.md` 2, 5, 6, 9): title bar, document
//! row, workspace row, tool options, tool bar, status bar, toasts and the task panel around a
//! work area that the caller fills.
//!
//! [`Shell`] owns what the frame needs (the session connection, the keymap, the palette, the
//! toasts, the active document and the workspace of each document) and runs one frame in
//! [`Shell::ui`]: take in what the session said, ask for the slices the frame shows, read the
//! keys, draw, then run the commands that were chosen. The parts that draw ([`super::titlebar`],
//! [`super::rows`], [`super::toolbar`], [`super::statusbar`], [`crate::panels::tasks`]) only read
//! an [`Env`] and return [`Out`]; they change nothing themselves.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use egui::{Color32, Context, Frame, Margin, Ui, ViewportId};
use spork_i18n::Lang;
use spork_model::{AssetKind, Severity};
use spork_session::{
    DocId, Remember, Request, Response, Settings, Slice, SliceData, TaskId, TaskSpec, ViewChange,
};

use super::areas::{self, Area, Areas, Found};
use super::confirmations::{Confirmations, Question};
use super::resources::Resources;
use super::screens;
use super::toasts::{self, Action, Kind, Toasts};
use super::toolbar::OptionsHost;
use super::view_states::{Canvases, ViewStates};
use super::windows::{self, Key, Second};
use super::{hints, open_pages, reveal, rows, save_as, statusbar, titlebar, toolbar};
use crate::canvas::colours::Colours;
use crate::canvas::{self, Canvas, Host, Render, WindowView};
use crate::commands::condition::{Facts, WindowFacts};
use crate::commands::dispatch::{self, Ctx, Effect, Focus};
use crate::commands::invocation::Invocation;
use crate::commands::keymap::{Keymap, Os, Preset};
use crate::commands::lists::ListSource;
use crate::commands::menu_model::Native;
use crate::commands::palette::{HitEnv, command_hits};
use crate::commands::palette_ui::{Event, Palette};
use crate::commands::registry::{self, CommandSpec};
use crate::design::tokens::{chrome, space};
use crate::design::{self, Tokens};
use crate::help;
use crate::panels::frame::{self, Thumbs};
use crate::panels::{PanelId, settings};
use crate::session::{Connection, Notice, State, TaskStatus};
use crate::shell::support::{self, Support};
use crate::texts::Texts;
use crate::workspaces::dock::{self, Action as DockAction};
use crate::workspaces::model::Workspace;
use crate::workspaces::store::{Listed, Removed};
use crate::workspaces::{self, Entry, Note, Workspaces};

/// What a part of the frame asks for. The shell runs it after the frame is drawn.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    /// Run a command.
    Run(Invocation),
    /// Put a text into the clipboard and say so (a command for an administrator).
    CopyText(String),
    /// Ask the hot folder service for what a panel of the automation workspace shows, or carry
    /// out an action there (`hotfolder.md` 12).
    Automation(crate::automation::desk::Ask),
    /// The text the log looks for in the names of the inputs.
    FindInLog(String),
    /// Read what the automation panels show again (`F5`, `hotfolder.md` 12.6).
    ReloadAutomation,
    /// Change the draft of the rule editor, save it, or delete a hot folder (`hotfolder.md`
    /// 12.1, 12.2).
    Rules(crate::automation::rules::RulesOp),
    /// Change a setting of the notification area (`hotfolder.md` 11.2).
    Tray(crate::automation::tray::TrayOp),
    /// Send a request to the session.
    Request(Box<Request>),
    /// Send a request of a gesture: when the session refuses it, the gesture is told.
    Tracked(Box<canvas::gestures::Tracked>),
    /// Send requests that belong together, the first of them a `begin_tx`: the others go out
    /// when the session has accepted it, and are dropped when it refused (a refused begin would
    /// let them change the job outside of the transaction). The refusal is reported.
    Chain(Vec<Request>),
    /// Send the requests of a step of the quick start one after the other, the next once the
    /// session accepted the one before; the revision the last one is answered with goes into the
    /// state under `ticket` (`committed`). A refusal is reported.
    Step {
        /// Document.
        doc: DocId,
        /// The requests: a transaction, or one `replace_last`.
        requests: Vec<Request>,
        /// The number the panel gave the step.
        ticket: u64,
    },
    /// Restore or discard entries of the recovery card.
    Recovery(crate::shell::recovery::Op),
    /// What a hint bar, the sources panel or a finding asks for the linked files of a document.
    Hint(DocId, hints::HintOp),
    /// What the user does on the tab of a job that did not open.
    Page(open_pages::PageOp),
    /// A panel drew an area that `F6` walks through.
    Area(Found),
    /// Ask the system dialog for the file of the registration test sheet of a layout.
    PickRegistrationSheet {
        /// Document.
        doc: DocId,
        /// Layout.
        layout: spork_model::LayoutId,
    },
    /// Compute the correction from the readings (`calibrate_registration`); the answer goes into
    /// the state under `ticket`.
    Calibrate {
        /// Document.
        doc: DocId,
        /// Layout.
        layout: spork_model::LayoutId,
        /// What was read.
        readings: Vec<spork_session::RegistrationReading>,
        /// The number of the calculation.
        ticket: u64,
    },
    /// Save the computed correction in the press (`save_asset` into the user library); a toast
    /// offers to undo it.
    SaveRegistrationPress {
        /// The press with the new correction.
        asset: Box<spork_model::Asset>,
        /// The press as it was.
        previous: Box<spork_model::Asset>,
        /// The layer it came from.
        layer: spork_session::LibraryLayer,
        /// The job holds its own copy of the press, which stays as it is.
        job_copy: bool,
    },
    /// Change what an option of a tool holds in the window of the active document.
    Window(canvas::Edit),
    /// Change the canvas window of the active document as a `view.*` command would (a panel
    /// switches an overlay on).
    Canvas(canvas::window::Change),
    /// Show the sheet a page is placed on: asks the session where it is (`locate_pages`) and
    /// shows the first place.
    Locate(DocId, spork_model::PageId),
    /// Open the popover that splits double pages (the fix of a finding).
    SplitSpreads(DocId, Vec<spork_model::PageId>),
    /// Start a background task (files dropped on the sheet).
    Task(Box<TaskSpec>),
    /// Make a new, empty document for the quick start; the files, if any, are added to it as
    /// soon as the session has made it (`add_sources`).
    NewDocument {
        /// The files to add.
        files: Vec<String>,
    },
    /// Ask the system dialog for a PDF or an image to add to the document, or, with none, to a
    /// new document (the quick start).
    PickSources(Option<DocId>),
    /// Ask the system dialog for the image or PDF file of the marks the inspector shows and
    /// write it to them.
    PickMarkPath(Box<crate::panels::inspector::PathPick>),
    /// Change a field of the data source of a document (`set_property`) and read the data again
    /// once the session accepted it (the panel "Variable Daten").
    SetData {
        /// The document.
        doc: DocId,
        /// The `set_property`.
        request: Box<Request>,
    },
    /// The quick start of a document is done (or given up): the document leaves the start
    /// workspace for the one of the imposition.
    FinishQuickstart(DocId),
    /// An asset of the library was dropped on the sheet.
    Asset(canvas::header::AssetDrop),
    /// Open the command palette with this text in the search field.
    Search(String),
    /// Make this document the active one.
    Activate(DocId),
    /// Cancel a background task.
    Cancel(TaskId),
    /// Start a finished task again with the same specification.
    Retry(TaskId),
    /// Take the finished tasks out of the list.
    ClearTasks,
    /// Open a file with the program of the system.
    Open(String),
    /// Show a file in its folder.
    Reveal(String),
    /// Replace the program settings (`set_settings`); each change on the settings page sends it
    /// at once.
    SetSettings(Box<Settings>),
    /// Ask the session for the assets of a kind (`list_assets`).
    LoadAssets(AssetKind),
    /// Ask the session for a fold scheme (`get_asset`).
    LoadFoldScheme(spork_model::AssetId),
    /// Read, save or delete an asset of the library (the Bibliothek panel).
    Library(LibraryOp),
    /// Ask the session for the templates of the library (`list_templates`).
    LoadTemplates,
    /// Ask the session for the first sheet of the suggestion at `index` of a list of the
    /// panel "Layout suggestions" (`preview_suggestion`), once.
    PreviewSuggestion {
        /// Document.
        doc: DocId,
        /// Its place in the list.
        index: usize,
        /// The suggestion.
        suggestion: Box<spork_model::suggest::Suggestion>,
    },
    /// Make a job from a template, apply one or save one (`panels-core.md` 7.4, 7.5).
    Template(TemplateOp),
    /// Replace the fields of a document shared as template parameters (the inspector shared a
    /// field, the page "Vorlage speichern" changed the table): the state of the app, kept in the
    /// file of the document (`workspace-state`), not a change of the job.
    Parameters(DocId, Vec<spork_model::library::TemplateParameter>),
    /// Set or clear the target folder of the output of a document (`panels-domain.md` 11.2):
    /// the state of the app, kept in the file of the document, not a change of the job.
    OutputDir(DocId, Option<String>),
    /// The system dialog for the target folder of the output of a document.
    PickOutputDir(DocId),
    /// The system dialog for the program that opens the written files (`open_after_export`).
    PickOpenAfterExport,
    /// A panel shows a modal question in this frame (the deletion in the library): no command of
    /// the shell runs, from a shortcut, a menu or the palette, until it is answered.
    Question,
    /// Keep this answer for the question: the box "Don't ask again" was ticked.
    KeepAnswer(Question, &'static str),
    /// Ask every question again (the settings page).
    ForgetAnswers,
    /// Add a layout of a kind to the active document, taking its pages from a part
    /// (the menu of the section Layouts of the inspector).
    NewLayout(
        spork_session::defaults::LayoutKind,
        Option<spork_model::PartId>,
    ),
    /// Change the workspaces from the settings page (`shell.md` 4.3).
    Workspace(WorkspaceOp),
    /// Hide, show, lock or unlock an item of a document (structure panel): the state of the app,
    /// not a change of the job.
    Flag(canvas::flags::Edit),
    /// Open the settings page at a group (`history`, `shortcuts` …).
    Settings(&'static str),
    /// Fetch a slice of a document again although no change made it out of date (the
    /// Prüfungen panel found a place that is gone).
    Refetch(DocId, Slice),
    /// Remember what a command of the registry did to the document (the Verlauf panel changed
    /// its parameters: the new step takes the place of the old one).
    Remember(DocId, Box<dispatch::LastStep>),
    /// Use this keymap from now on. With `file` it is also written to `keymap.json` in the
    /// configuration folder (`shell.md` 8.2); the page puts `{ file }` into the settings.
    SetKeymap {
        /// The keymap.
        keymap: Box<Keymap>,
        /// Whether it is kept in the file.
        file: bool,
    },
    /// The first start, the examples and the keymap import (`files.md` 7).
    Onboarding(Onboarding),
    /// Measure the caches (the section "Speicher" is shown).
    MeasureCaches,
    /// Ask for the folders of the library (`library_status`), `again` also when they are known
    /// (the section "Bibliothek" appeared).
    LibraryFolders {
        /// Ask even though they are known.
        again: bool,
    },
    /// The system dialog for a further team folder of the library.
    PickTeamFolder,
    /// What the pages for diagnostics, bug reports and backups ask for (`files.md` 9, 11).
    Support(support::Op),
}

/// What the Bibliothek panel asks of the library (`panels-core.md` 7.6).
#[derive(Clone, Debug, PartialEq)]
pub enum LibraryOp {
    /// Ask for the asset (`get_asset`); the answer goes into the state.
    Load(spork_model::AssetRef),
    /// Save the asset into a layer (`save_asset`); `done` is the toast of a success.
    Save {
        /// The asset.
        asset: Box<spork_model::Asset>,
        /// The layer.
        layer: spork_session::LibraryLayer,
        /// What the toast says when it went through.
        done: String,
        /// The editor that waits for the answer: how it ended goes into the state under this
        /// number ([`crate::session::State::save_outcome`]).
        ticket: Option<u64>,
    },
    /// Read the library folders again (`reload_library`).
    Reload,
    /// Delete the asset from a layer (`delete_asset`); `done` is the toast of a success.
    Delete {
        /// The asset.
        reference: spork_model::AssetRef,
        /// The layer.
        layer: spork_session::LibraryLayer,
        /// What the toast says when it went through.
        done: String,
    },
}

/// What the template gallery and the page "Vorlage speichern" ask for (`panels-core.md` 7.4,
/// 7.5). How it went goes into the state under `ticket` ([`crate::session::TemplateRun`]).
#[derive(Clone, Debug, PartialEq)]
pub enum TemplateOp {
    /// Make a new job from the template and the files (`start_task new_from_template`).
    New {
        /// The template.
        template: spork_model::AssetId,
        /// The values of its parameters by name.
        params: BTreeMap<String, String>,
        /// The files.
        files: Vec<String>,
        /// The number of the action.
        ticket: u64,
    },
    /// Apply the template to the job of `doc` (`instantiate_template`, then `replace_job` in a
    /// transaction `history-apply-template`).
    Apply {
        /// The document.
        doc: DocId,
        /// The template.
        template: spork_model::AssetId,
        /// The values of its parameters by name.
        params: BTreeMap<String, String>,
        /// The number of the action.
        ticket: u64,
    },
    /// Save the job of `doc` as a template (`save_template`).
    Save {
        /// The document.
        doc: DocId,
        /// The id of the template.
        id: spork_model::AssetId,
        /// Its name.
        name: String,
        /// The values it asks for.
        parameters: Vec<spork_model::library::TemplateParameter>,
        /// The layer it goes into.
        layer: spork_session::LibraryLayer,
        /// What the toast says when it went through; the path of the file follows it.
        done: String,
        /// The number of the action.
        ticket: u64,
    },
}

/// What the management of the workspaces asks for (`shell.md` 4.3).
#[derive(Clone, Debug, PartialEq)]
pub enum WorkspaceOp {
    /// Gives a workspace of the user another name.
    Rename {
        /// The workspace.
        id: String,
        /// The new name.
        name: String,
    },
    /// Saves a copy right behind the workspace.
    Duplicate(String),
    /// Deletes a workspace of the user; a toast offers "Undo" for ten seconds.
    Delete(String),
    /// Brings a deleted workspace back (the button of that toast).
    Undelete(String),
    /// Leaves a standard workspace out of the row, or puts it back.
    Hide {
        /// The workspace.
        id: String,
        /// Whether it is left out.
        hidden: bool,
    },
    /// Moves a workspace in the list, up when `by` is negative.
    Move {
        /// The workspace.
        id: String,
        /// Places.
        by: isize,
    },
    /// Writes the file of a workspace to `path`.
    Export {
        /// The workspace.
        id: String,
        /// The file.
        path: String,
    },
    /// Adds the workspace in the file at `path`.
    Import(String),
}

/// What the parts of the frame may read.
#[derive(Debug)]
pub struct Env<'a> {
    /// The texts of the interface.
    pub texts: &'a Texts,
    /// The colours.
    pub t: &'a Tokens,
    /// What the session told.
    pub state: &'a State,
    /// What commands depend on.
    pub facts: &'a Facts,
    /// The active keymap.
    pub keymap: &'a Keymap,
    /// The active document.
    pub active: Option<DocId>,
    /// The workspace of the active document, or the start workspace.
    pub workspace: &'a str,
    /// The workspaces that can be chosen, in the order of the row.
    pub workspaces: &'a [Entry],
    /// All workspaces in the order of the list on the settings page, hidden ones too.
    pub managed: &'a [Listed],
    /// The answers the user asked to keep.
    pub confirmations: &'a Confirmations,
    /// The panels that are open (in the dock and in windows of their own).
    pub panels: &'a [PanelId],
    /// The focus mode is on: the docks are hidden.
    pub focus_mode: bool,
    /// What the canvas reports for the status bar.
    pub canvas: &'a CanvasStatus,
    /// The system.
    pub os: Os,
    /// The window has its own title bar (Windows, Linux).
    pub custom_title: bool,
    /// The system draws the menu bar (macOS): the title row is left out.
    pub native_menu: bool,
    /// The link to the hot folders (`hotfolder.md` 9.3, 11.1).
    pub link: &'a crate::automation::Link,
    /// Where the page images come from (the thumbnails of the panels need it).
    pub render: &'a Render,
    /// The thumbnails of the panels.
    pub thumbs: &'a Thumbs,
    /// What the user hid or locked in the active document.
    pub flags: &'a canvas::flags::Flags,
    /// The last command of the registry that changed the active document, with what it did
    /// (the Verlauf panel offers its parameters again).
    pub last_step: Option<&'a dispatch::LastStep>,
    /// The fields of the active document shared as template parameters (`panels-core.md` 7.5).
    pub parameters: &'a [spork_model::library::TemplateParameter],
    /// The target folder of the output of the active document, when the user chose one.
    pub output_dir: Option<&'a str>,
    /// The export line of the active document (`panels-domain.md` 11.4).
    pub export_line: Option<&'a crate::panels::output::model::ExportLine>,
    /// The entries of the recovery card, where autosave and recovery are on.
    pub recovery: Option<&'a crate::shell::recovery::Card>,
    /// The hint bars of the active document.
    pub bars: &'a [hints::Bar],
    /// The tabs of the jobs that did not open.
    pub pages: &'a [open_pages::OpenPage],
    /// The page shown in place of a document.
    pub page: Option<u64>,
    /// The page has just appeared and takes the keyboard focus.
    pub page_fresh: bool,
    /// The questions about changed numbers of pages of the active document.
    pub decisions: &'a [hints::PageDecision],
    /// The page of the first start takes the place of the start workspace.
    pub first_run: bool,
    /// Where the manual and the example jobs are.
    pub resources: &'a Resources,
    /// The cache folder, where the thumbnails of the recent files are.
    pub cache_dir: Option<&'a Path>,
    /// The pages for diagnostics, bug reports and backups.
    pub support: &'a Support,
    /// The sizes of the caches, once measured.
    pub cache_sizes: Option<crate::shell::caches::Sizes>,
}

/// What the shell and the menu bar of the system exchange (the bar itself is outside the shell:
/// it belongs to the thread of the window).
///
/// The bar is the application's, but what it shows and runs is the window's that has the focus:
/// that window builds the menus and runs what the user chose (`shell.md` 11).
#[derive(Debug, Default)]
struct NativeBar {
    /// The system draws the menu bar.
    on: bool,
    /// The window of its own that had the focus last; `None` for the main window.
    focus: Option<Key>,
    /// The menus handed over last, so that only a change is handed over again.
    published: Option<Native>,
    /// The menus to hand over.
    model: Option<Native>,
    /// Commands chosen in the menu bar, not run yet.
    calls: Vec<Invocation>,
}

/// Turns what the header line of a canvas asked for into what the shell runs after the frame.
pub(super) fn asked(asks: canvas::Asks, out: &mut Vec<Out>) {
    out.extend(asks.calls.into_iter().map(Out::Run));
    out.extend(
        asks.requests
            .into_iter()
            .map(|request| Out::Request(Box::new(request))),
    );
    out.extend(asks.tracked.into_iter().map(|t| Out::Tracked(Box::new(t))));
    out.extend(
        asks.locate
            .into_iter()
            .map(|(doc, page)| Out::Locate(doc, page)),
    );
    out.extend(asks.tasks.into_iter().map(|spec| Out::Task(Box::new(spec))));
    out.extend(asks.assets.into_iter().map(Out::Asset));
}

/// Whether `item` changes a job, starts or stops work or opens something outside of the window:
/// what waits while a question is open. What only changes the view (the options of a tool,
/// flags, workspaces, settings pages) goes on.
fn waits_for_answer(item: &Out) -> bool {
    matches!(
        item,
        Out::Run(_)
            | Out::Request(_)
            | Out::Tracked(_)
            | Out::Chain(_)
            | Out::PickRegistrationSheet { .. }
            | Out::Calibrate { .. }
            | Out::SaveRegistrationPress { .. }
            | Out::Step { .. }
            | Out::Library(_)
            | Out::Template(_)
            | Out::Task(_)
            | Out::NewDocument { .. }
            | Out::PickSources(_)
            | Out::PickMarkPath(_)
            | Out::PickOutputDir(_)
            | Out::PickOpenAfterExport
            | Out::PickTeamFolder
            | Out::Support(_)
            | Out::SetData { .. }
            | Out::FinishQuickstart(_)
            | Out::Asset(_)
            | Out::Search(_)
            | Out::Activate(_)
            | Out::Cancel(_)
            | Out::Retry(_)
            | Out::Open(_)
            | Out::Reveal(_)
            | Out::SetSettings(_)
            | Out::ForgetAnswers
            | Out::Onboarding(_)
            | Out::SetKeymap { .. }
            | Out::Recovery(_)
            | Out::Hint(..)
            | Out::Page(_)
            | Out::Automation(crate::automation::desk::Ask::Act(_))
    )
}

impl NativeBar {
    /// Hands `menus` over when they differ from the ones handed over last. `true` then.
    fn publish(&mut self, menus: Native) -> bool {
        if self.published.as_ref() == Some(&menus) {
            return false;
        }
        self.published = Some(menus.clone());
        self.model = Some(menus);
        true
    }
}

impl Env<'_> {
    /// What the list commands (workspaces, panels, recent files …) are made from.
    #[must_use]
    pub fn lists(&self) -> ListSource<'_> {
        ListSource {
            workspace: self.workspace,
            workspaces: self.workspaces,
            panels: self.panels,
            state: Some(self.state),
            doc: self.active,
            ..ListSource::new(&self.state.settings, self.texts)
        }
    }

    /// Whether the command can run now; `Err` carries the Fluent key of the reason.
    pub fn status(&self, id: &str) -> Result<(), &'static str> {
        match registry::get(id) {
            Some(spec) => dispatch::status_in(spec, self.state, self.active, self.facts),
            None => Err("cmd-why-not-yet"),
        }
    }

    /// The title of the command in the language of the interface.
    #[must_use]
    pub fn title(&self, id: &str) -> String {
        registry::get(id).map_or_else(|| id.to_owned(), |spec| self.texts.get(&spec.title_key()))
    }

    /// Title and shortcut: "Undo (Ctrl+Z)".
    #[must_use]
    pub fn tip(&self, id: &str) -> String {
        match self.keymap.label(id, self.texts) {
            Some(keys) => format!("{} ({keys})", self.title(id)),
            None => self.title(id),
        }
    }

    /// The data of a slice of the active document, as far as the app holds it. The last data
    /// stays while a newer one is on its way.
    #[must_use]
    pub fn slice(&self, slice: &Slice) -> Option<&SliceData> {
        let doc = self.active?;
        self.state.store_of(doc)?.get(slice)?.data.as_ref()
    }

    /// The findings of the active document by severity; `None` while they are not known.
    #[must_use]
    pub fn issue_counts(&self) -> Option<IssueCounts> {
        let Some(SliceData::Issues { issues, .. }) = self.slice(&Slice::Issues) else {
            return None;
        };
        let mut counts = IssueCounts::default();
        for issue in issues {
            match issue.severity {
                Severity::Error => counts.errors += 1,
                Severity::Warning => counts.warnings += 1,
                Severity::Info => counts.notes += 1,
            }
        }
        Some(counts)
    }

    /// The export that runs for the active document.
    #[must_use]
    pub fn running_export(&self) -> Option<&crate::session::Task> {
        let doc = self.active?;
        self.state
            .tasks
            .ordered()
            .into_iter()
            .find(|t| t.is_running() && t.doc == Some(doc) && t.kind.starts_with("export"))
    }

    /// The name of the active document as the tab shows it.
    #[must_use]
    pub fn name_of(&self, doc: DocId) -> String {
        self.state
            .document(doc)
            .map_or_else(String::new, |info| tab_name(info, self.texts))
    }
}

/// How many findings of each severity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IssueCounts {
    /// Errors.
    pub errors: usize,
    /// Warnings.
    pub warnings: usize,
    /// Notes.
    pub notes: usize,
}

impl IssueCounts {
    /// Errors and warnings: what the badge counts.
    #[must_use]
    pub fn worry(&self) -> usize {
        self.errors + self.warnings
    }
}

/// What the canvas tells the status bar; the canvas (M8) sets it. Until then the fields stay
/// empty and the status bar leaves them out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CanvasStatus {
    /// What the mouse buttons do now.
    pub hint: Option<String>,
    /// The pointer position in the units of the settings.
    pub cursor: Option<(f64, f64)>,
    /// The zoom of the view, 1.0 is 100 %.
    pub zoom: Option<f32>,
    /// The revision of the sheet the canvas has on the screen.
    pub sheet_revision: Option<u64>,
    /// What the window of the active document shows: the menus read their check marks here.
    pub view: WindowView,
    /// The last measurement of the tool Measure in that window.
    pub measure: Option<spork_canvas::Measure>,
    /// Page images cannot be shown: no render worker or no PDFium (`canvas-render-unavailable`).
    pub images_unavailable: bool,
}

/// The name a tab shows: the file name without its extension, else "Untitled".
#[must_use]
pub fn tab_name(info: &spork_session::DocumentInfo, texts: &Texts) -> String {
    info.path
        .as_deref()
        .and_then(|p| Path::new(p).file_stem())
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| texts.get("ui-untitled"))
}

/// The shell window.
#[derive(Debug)]
pub struct Shell {
    /// The session.
    pub connection: Connection,
    /// What the canvas reports for the status bar.
    pub canvas: CanvasStatus,
    texts: Texts,
    other: Texts,
    keymap: Keymap,
    keymap_generation: Option<u64>,
    /// Workspaces that were deleted, for the "Undo" of the toast.
    removed: HashMap<String, Removed>,
    /// The language setting the texts were made for; the texts change when it does.
    language_setting: Option<Option<spork_session::Language>>,
    /// A language given on the command line wins over the setting.
    forced_language: bool,
    config_dir: Option<PathBuf>,
    os: Os,
    palette: Palette,
    toasts: Toasts,
    tool_options: OptionsHost,
    active: Option<DocId>,
    tab_order: Vec<DocId>,
    workspaces: Workspaces,
    workspace_of: BTreeMap<DocId, String>,
    /// The workspace without a job: the start or the hot folders (`shell.md` 2.5).
    bare_workspace: String,
    /// The hot folders: the link and the control of the service.
    automation: automation::State,
    focus_mode: bool,
    /// The popover that asks for the name of a new workspace, while it is open.
    save_as: Option<save_as::State>,
    /// The popover of `pages.split_spreads` while it is open.
    split: Option<split::Ask>,
    /// The window the palette and the popover are shown in: the one a command asked for them in.
    overlay: ViewportId,
    /// The areas of the last frame, for `F6`.
    areas: Areas,
    /// A widget that gets the keyboard focus as soon as it is on the screen, and the window it is
    /// in.
    pending_focus: Option<(ViewportId, egui::Id)>,
    /// The search of "Show in canvas" for a sheet that places the mark, while it runs.
    show_mark: Option<marks::ShowMark>,
    /// An action of the marks panel that waits for the slices it needs.
    pending_marks: Option<marks::PendingMarks>,
    /// The window of its own whose frame is being worked on: what a command changes in "the
    /// window" (its layout, its focus mode) is changed there. `None` for the main window.
    scope: Option<Key>,
    /// The further windows of the documents (`window.new`), with their own layouts.
    second: Vec<Second>,
    /// Where each window of its own opened. The window system is handed this place as long as the
    /// window is open, so what the window reports later does not move it again.
    opened: HashMap<Key, ([f32; 4], bool)>,
    /// The tab of a window of its own that holds several panels.
    window_tab: HashMap<Key, usize>,
    focus: Focus,
    /// The last command of the registry that changed a document, by document.
    last_steps: HashMap<DocId, dispatch::LastStep>,
    /// The canvas of each window and document (spec `canvas.md` 12): the main window has the
    /// key `None`.
    canvases: Canvases,
    /// The gestures of canvases that were dropped (their window closed) while they held a
    /// transaction open or waited for the answer to its begin: they stay until the session has
    /// answered and what they held back (the cancel) is sent.
    retired: Vec<canvas::gestures::Driver>,
    /// What the windows of the documents keep between two runs (`workspace-state`).
    view_states: ViewStates,
    /// The tile service of the application: workers and disk cache.
    render: Render,
    /// The tile service of the panels.
    thumbs: Thumbs,
    /// Colours of the overlays.
    colours: Colours,
    custom_title: bool,
    /// The answers to questions the user asked to keep (`files.md` 14.1).
    confirmations: Confirmations,
    /// The window in which a panel shows a modal question ([`Out::Question`]).
    question: Option<ViewportId>,
    /// The question was drawn again since the window last began a frame.
    question_seen: bool,
    /// The menu bar of the system is in use, and what it exchanges with the shell.
    native: NativeBar,
    /// Finished tasks the user has been told about.
    told: HashSet<TaskId>,
    /// The tool the shell already asked to replace, so the request is sent once.
    settled: Option<(DocId, spork_session::Tool)>,
    title: String,
    quit: bool,
    /// The system dialogs, the questions about unsaved changes and the chains of the file
    /// commands.
    files: files::FileState,
    /// The presets packages brought and their way into the library.
    packs: pack::Packs,
    /// The linked files of the sources and the hint bars.
    links: links::Links,
    /// The tabs of jobs that did not open, the one shown and the document behind it.
    pages: Vec<open_pages::OpenPage>,
    page: Option<u64>,
    page_fresh: bool,
    page_return: Option<DocId>,
    next_page: u64,
    /// The name of this computer: a lock of it whose program has ended can be taken over.
    host: String,
    /// The export flow: the popover of the checks and the export line of each document.
    exports: export::ExportState,
    /// Autosave and the recovery card, where they are turned on.
    recovery: Option<recovery::Recovery>,
    /// The first start, the tour, the examples, the thumbnails and the help.
    onboarding: onboarding::State,
    /// The sizes of the caches and what clears them.
    caches: caches::State,
    /// What the pages of diagnostics, report and backup show.
    support: Support,
    diagnostics: diagnostics::State,
    backups: backup::State,
    /// The data folder of the user.
    data_dir: Option<PathBuf>,
    /// The cache folder, once the tile service is set: the thumbnails live there.
    cache: Option<PathBuf>,
    /// The files to open that the command line and other instances named.
    opening: opening::Opening,
}

impl Shell {
    /// A shell around `connection`. `config_dir` holds `keymap.json` files.
    #[must_use]
    pub fn new(connection: Connection, texts: Texts, config_dir: Option<PathBuf>, os: Os) -> Self {
        let other = Texts::new(match texts.lang() {
            Lang::De => Lang::En,
            Lang::En => Lang::De,
        });
        let workspaces = match &config_dir {
            Some(dir) => Workspaces::load(&dir.join("workspaces")),
            None => Workspaces::standard_only(),
        };
        let confirmations = Confirmations::load(config_dir.as_deref());
        Self {
            connection,
            confirmations,
            canvas: CanvasStatus::default(),
            automation: automation::State::default(),
            bare_workspace: workspaces::START.to_owned(),
            texts,
            other,
            keymap: Keymap::preset(Preset::Standard, os),
            keymap_generation: None,
            removed: HashMap::new(),
            language_setting: None,
            forced_language: false,
            config_dir,
            os,
            palette: Palette::default(),
            toasts: Toasts::default(),
            tool_options: {
                let mut host = OptionsHost::default();
                canvas::options::install(&mut host);
                host
            },
            active: None,
            tab_order: Vec::new(),
            workspaces,
            workspace_of: BTreeMap::new(),
            focus_mode: false,
            save_as: None,
            split: None,
            overlay: ViewportId::ROOT,
            areas: Areas::default(),
            pending_focus: None,
            show_mark: None,
            pending_marks: None,
            scope: None,
            second: Vec::new(),
            opened: HashMap::new(),
            window_tab: HashMap::new(),
            last_steps: HashMap::new(),
            focus: Focus::Canvas,
            canvases: HashMap::new(),
            retired: Vec::new(),
            view_states: ViewStates::default(),
            render: Render {
                backend: None,
                cache_dir: std::env::temp_dir().join("spork-imposer"),
            },
            thumbs: Thumbs::default(),
            colours: Colours::default(),
            opening: opening::Opening::default(),
            custom_title: os != Os::Mac,
            question: None,
            question_seen: false,
            native: NativeBar::default(),
            told: HashSet::new(),
            settled: None,
            title: String::new(),
            quit: false,
            files: files::FileState::new(),
            links: links::Links::new(),
            packs: pack::Packs::new(),
            pages: Vec::new(),
            page: None,
            page_fresh: false,
            page_return: None,
            next_page: 0,
            host: crate::platform::host_name(),
            exports: export::ExportState::default(),
            recovery: None,
            onboarding: onboarding::State::new(os),
            caches: caches::State::default(),
            support: {
                let mut support = Support::default();
                support.report.user = crate::platform::user_name();
                support.report.host = crate::platform::host_name();
                support
            },
            diagnostics: diagnostics::State::default(),
            backups: backup::State::default(),
            data_dir: None,
            cache: None,
        }
    }

    /// The texts of the interface.
    #[must_use]
    pub fn texts(&self) -> &Texts {
        &self.texts
    }

    /// The window has its own title bar (the viewport is made without decorations).
    #[must_use]
    pub fn custom_title(&self) -> bool {
        self.custom_title
    }

    /// Tells the shell where the page images come from and where their cache lives.
    pub fn set_render(&mut self, render: Render) {
        self.cache = Some(render.cache_dir.clone());
        self.render = render;
    }

    /// Tells the shell whether the system draws the menu bar (macOS): then the shell leaves the
    /// title row out and hands the menus over as data ([`Shell::take_native_menus`]).
    pub fn set_native_menu(&mut self, on: bool) {
        self.native.on = on;
        self.native.published = None;
        if !on {
            self.native.model = None;
        }
    }

    /// The menus of the last frame for the menu bar of the system; `None` when the system does
    /// not draw it or nothing was drawn since the last call.
    pub fn take_native_menus(&mut self) -> Option<Native> {
        self.native.model.take()
    }

    /// Commands the user chose in the menu bar of the system. They run in the next frame of the
    /// window that has the focus, which is asked for one; the menus are handed over again after
    /// them, so a check mark that the system flipped is set from the state of the job.
    pub fn run_native(&mut self, ctx: &Context, calls: impl IntoIterator<Item = Invocation>) {
        self.native.calls.extend(calls);
        self.native.published = None;
        let window = self
            .native
            .focus
            .as_ref()
            .map_or(ViewportId::ROOT, Key::viewport);
        ctx.request_repaint_of(window);
    }

    /// The active document.
    #[must_use]
    pub fn active(&self) -> Option<DocId> {
        self.active
    }

    /// The workspace shown: the one of the active document, else the start workspace.
    #[must_use]
    pub fn workspace(&self) -> &str {
        self.active
            .and_then(|doc| self.workspace_of.get(&doc))
            .filter(|id| self.workspaces.contains(id))
            .map_or_else(
                || {
                    if self.active.is_none() && self.workspaces.contains(&self.bare_workspace) {
                        self.bare_workspace.as_str()
                    } else {
                        workspaces::START
                    }
                },
                String::as_str,
            )
    }

    /// The panels that are open in the workspace shown (in the dock and in windows of their own).
    #[must_use]
    pub fn open_panels(&self) -> Vec<PanelId> {
        self.workspaces
            .get(self.workspace())
            .map(Workspace::open_panels)
            .unwrap_or_default()
    }

    /// The workspaces and their files.
    #[must_use]
    pub fn workspaces(&self) -> &Workspaces {
        &self.workspaces
    }

    /// What the app keeps about the session, for tests.
    #[must_use]
    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    /// The way to the session, for tests that act in its place.
    pub fn connection_mut(&mut self) -> &mut Connection {
        &mut self.connection
    }

    /// The workspaces and their files, for changing a layout.
    pub fn workspaces_mut(&mut self) -> &mut Workspaces {
        &mut self.workspaces
    }

    /// The focus mode is on.
    #[must_use]
    pub fn focus_mode(&self) -> bool {
        self.focus_mode
    }

    /// The areas of the last frame, for the tests of `F6`.
    #[must_use]
    pub fn areas(&self) -> &Areas {
        &self.areas
    }

    /// Writes the layouts that are still waiting and the state of the windows of the open
    /// documents (when the program ends).
    pub fn save_workspaces(&mut self) {
        self.workspaces.flush_all();
        self.view_states.save_all(&self.canvases, &self.second);
    }

    /// The folder `workspace-state` is kept in (the data folder of the user): the canvas windows
    /// find their values there when a document opens and leave them there when it closes.
    #[must_use]
    pub fn with_data_dir(mut self, dir: Option<PathBuf>) -> Self {
        self.data_dir.clone_from(&dir);
        self.view_states = ViewStates::new(dir.map(|d| d.join(super::view_states::FOLDER)));
        self
    }

    /// The toasts, for the tests.
    #[must_use]
    pub fn toasts(&self) -> &Toasts {
        &self.toasts
    }

    /// The palette, for the tests.
    #[must_use]
    pub fn palette(&self) -> &Palette {
        &self.palette
    }

    /// The keymap in use.
    #[must_use]
    pub fn keymap(&self) -> &Keymap {
        &self.keymap
    }

    /// The user asked to quit.
    #[must_use]
    pub fn quit_requested(&self) -> bool {
        self.quit
    }

    /// Sets what a tool shows in the row of the tool options.
    pub fn set_tool_options(
        &mut self,
        tool: spork_session::Tool,
        options: Box<dyn toolbar::ToolOptions>,
    ) {
        self.tool_options.set(tool, options);
    }

    /// Shows a toast (panels and workers use this for their hints).
    pub fn toast(&mut self, kind: Kind, text: impl Into<String>, action: Option<Action>) {
        self.toasts.push(kind, text, action);
    }

    /// Runs a command as if the user had chosen it.
    pub fn run(&mut self, ctx: &Context, call: &Invocation) {
        let facts = self.facts(ctx);
        self.run_with(ctx, call, &facts);
    }

    /// One frame. `work` draws the canvas, the panel that the workspace calls the main one.
    pub fn ui(&mut self, ui: &mut Ui, work: &mut dyn FnMut(&mut Ui, &Tokens)) {
        let ctx = ui.ctx().clone();
        let now = Instant::now();
        self.connection.pump(now);
        self.follow_replaced_jobs(&ctx);
        self.follow_opening(&ctx);
        self.start_queued_tasks();
        self.settle_retired();
        design::sync(&ctx, &self.connection.state().settings);
        self.follow_settings();
        self.follow_documents();
        self.follow_recovery(&ctx, now);
        self.follow_links();
        self.follow_packs();
        self.follow_thumbnails();
        self.follow_caches(&ctx);
        self.follow_diagnostics();
        self.follow_backups();
        self.follow_captures();
        self.follow_focus(&ctx, now);
        self.retire_hidden_gestures();
        self.want_slices(&ctx);
        self.follow_tasks(&ctx);
        self.follow_exports(&ctx);
        self.follow_notices();
        self.follow_workspace_notes();
        self.follow_automation(&ctx, now);
        self.toasts.tick(toasts::elapsed(&ctx));
        self.sync_canvas_view();
        let facts = self.facts(&ctx);
        self.settle_tool(&facts);
        let bars = self.page.map_or_else(
            || self.active.map_or_else(Vec::new, |doc| self.bars(doc)),
            |_| Vec::new(),
        );
        let decisions = self
            .active
            .map_or_else(Vec::new, |doc| self.open_decisions(doc));
        let page_fresh = std::mem::take(&mut self.page_fresh);

        let mut out = Vec::new();
        self.settle_question(&ctx);
        self.shortcut(&ctx, &facts, &mut out);
        if ctx.input(|i| i.focused) {
            self.native.focus = None;
        }
        if self.native.focus.is_none() {
            out.extend(self.native.calls.drain(..).map(Out::Run));
        }

        let t = design::current(&ctx);
        let workspace_id = self.workspace().to_owned();
        let entries = self.workspaces.entries(&self.texts);
        let managed = self.workspaces.listed(&self.texts);
        let open = self.open_panels();
        let doc = self.active;
        let first_run = self.shows_first_run();
        let canvas = doc.map(|doc| {
            self.view_states
                .canvas(&mut self.canvases, &self.scope, doc)
        });
        let mut host = Host {
            canvas,
            doc,
            state: self.connection.state(),
            texts: &self.texts,
            render: &self.render,
            colours: &self.colours,
            facts: &facts,
            keymap: &self.keymap,
            flags: self.view_states.flags(doc),
            status: None,
            asks: canvas::Asks::default(),
        };
        let drawn = {
            let env = Env {
                first_run,
                resources: &self.onboarding.resources,
                cache_dir: self.cache.as_deref(),
                cache_sizes: self.caches.sizes,
                support: &self.support,
                texts: &self.texts,
                t: &t,
                state: self.connection.state(),
                facts: &facts,
                keymap: &self.keymap,
                active: self.active,
                workspace: &workspace_id,
                workspaces: &entries,
                managed: &managed,
                confirmations: &self.confirmations,
                panels: &open,
                focus_mode: self.focus_mode,
                canvas: &self.canvas,
                os: self.os,
                custom_title: self.custom_title,
                native_menu: self.native.on,
                link: &self.automation.link,
                render: &self.render,
                thumbs: &self.thumbs,
                flags: self.view_states.flags(doc),
                parameters: self.view_states.parameters(doc),
                output_dir: self.view_states.output_dir(doc),
                export_line: doc.and_then(|d| self.exports.lines.get(&d)),
                recovery: self.recovery.as_ref().map(|r| &r.card),
                bars: &bars,
                pages: &self.pages,
                page: self.page,
                page_fresh,
                decisions: &decisions,
                last_step: doc.and_then(|d| self.last_steps.get(&d)),
            };
            if self.native.on && self.native.focus.is_none() {
                self.native.publish(titlebar::native_menus(&env));
            }
            draw(
                ui,
                &env,
                &mut out,
                &mut self.tool_options,
                match self.page {
                    Some(_) => None,
                    None => self.workspaces.get_mut(&workspace_id),
                },
                &mut |ui, t| host.show(ui, t, work),
            )
        };
        let status = host.status.take();
        asked(std::mem::take(&mut host.asks), &mut out);
        self.canvas.cursor = status.as_ref().and_then(|s| s.cursor);
        self.canvas.zoom = status.as_ref().and_then(|s| s.zoom);
        self.canvas.sheet_revision = status.as_ref().and_then(|s| s.sheet_revision);
        self.canvas.hint = status
            .as_ref()
            .and_then(|s| s.hint)
            .map(|hint| self.texts.get(hint.key()));
        self.canvas.measure = status.as_ref().and_then(|s| s.measure);
        self.canvas.images_unavailable = status.is_some_and(|s| s.images_unavailable);
        self.areas = drawn.areas;
        // Areas a panel drew, before any command of this frame walks through them.
        for item in &out {
            if let Out::Area(found) = item {
                self.areas.push(*found);
            }
        }
        if let Some((from, to)) = drawn.fitted {
            self.workspaces.accept(&workspace_id, from, to);
        }
        self.focus_pending(&ctx);
        for action in drawn.actions {
            self.dock_action(&ctx, action, &workspace_id);
        }
        if let Some(then) = self.toasts.show(&ctx, &self.texts) {
            out.push(then);
        }
        if let Some(found) = self.toasts.found() {
            self.areas.push(found);
        }
        self.overlays_ui(&ctx, &t, &facts, &mut out);
        // F1 asks about what had the focus before the palette took it.
        help::end_frame(&ctx, self.palette.is_open());
        self.tour_ui(&ctx, &t, self.files.modal() || self.palette.is_open());
        self.export_popover(&ctx, &t, &mut out);
        self.split_popover(&ctx, &t);
        let asking = self.files.modal() || self.palette.is_open();
        self.follow_files(&ctx, &t);
        self.search_window(&ctx);
        self.page_escape(&ctx, asking);

        for item in out {
            self.apply(&ctx, item, &facts);
        }
        self.workspaces.track(now);
        if let Some(wait) = self.workspaces.flush(now) {
            ctx.request_repaint_after(wait);
        }
        self.sync_title(&ctx);
        if self.custom_title {
            titlebar::resize_handles(&ctx);
        }
        if self.quit {
            self.save_workspaces();
            self.files.allow_close();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            self.quit = false;
        }
    }

    fn facts(&self, ctx: &Context) -> Facts {
        Facts::from_state(
            self.connection.state(),
            self.active,
            WindowFacts {
                // A gesture of the canvas holds a transaction open; what edits waits for it.
                tx_open: self.active.is_some_and(|doc| {
                    self.canvases
                        .iter()
                        .any(|((_, d), canvas)| *d == doc && canvas.gestures.in_transaction())
                }),
                // The search field of the palette is no text of the job: with it open in this
                // window the commands of the palette stay as available as they are without it.
                // The surface of a canvas takes no text: the keys of the commands go on working
                // after a click on it. A node of its tree keeps its keys, like a field.
                text_focus: !self.palette_here(ctx)
                    && ctx.egui_wants_keyboard_input()
                    && !self
                        .canvases
                        .values()
                        .any(|c| c.access.surface_focused(ctx)),
                clipboard: false,
                service: self.automation.link.live().is_some(),
                sep_worker: false,
            },
        )
    }

    /// The language of the command line stays, whatever the settings say.
    #[must_use]
    pub fn with_forced_language(mut self, forced: bool) -> Self {
        self.forced_language = forced;
        self
    }

    /// The texts follow the language setting when it changes (`shell.md` 11: the language takes
    /// effect in the next frame, in every window).
    fn follow_language(&mut self) {
        let language = self.connection.state().settings.language;
        let before = self.language_setting.replace(language);
        if self.forced_language || before.is_none_or(|b| b == language) {
            return;
        }
        let lang = super::language_of(&self.connection.state().settings, |n| std::env::var(n).ok());
        if lang != self.texts.lang() {
            self.other = Texts::new(match lang {
                Lang::De => Lang::En,
                Lang::En => Lang::De,
            });
            self.texts = Texts::new(lang);
        }
    }

    /// The keymap follows the settings.
    fn follow_settings(&mut self) {
        let generation = self.connection.state().settings_generation;
        if self.keymap_generation == Some(generation) {
            return;
        }
        self.keymap_generation = Some(generation);
        self.follow_language();
        let Some(dir) = self.config_dir.clone() else {
            return;
        };
        let setting = self.connection.state().settings.keymap.clone();
        let (keymap, note) = Keymap::from_settings(&setting, &dir, self.os);
        self.keymap = keymap;
        if let Some(note) = note {
            tracing::warn!("keymap: {note}");
            self.toasts
                .push(Kind::Warning, self.texts.get("ui-keymap-failed"), None);
        }
    }

    /// The active document, and the workspace of each, follow the list of documents.
    fn follow_documents(&mut self) {
        let state = self.connection.state_mut();
        let docs: Vec<DocId> = state.documents.iter().map(|d| d.doc).collect();
        let found: Vec<DocId> = state
            .opened
            .iter()
            .copied()
            .filter(|d| docs.contains(d))
            .collect();
        state.opened.retain(|d| !found.contains(d));
        // A document that just opened has its files checked (`files.md` 6.1).
        for doc in &found {
            self.send_check(*doc, false);
        }
        let state = self.connection.state_mut();
        for doc in found {
            // A document the quick start made stays where the quick start is.
            let workspace = if state.start_docs.contains(&doc) {
                workspaces::START
            } else {
                workspaces::DEFAULT
            };
            self.workspace_of.insert(doc, workspace.to_owned());
            self.active = Some(doc);
            self.page = None;
        }
        // A document the session just opened is not in the list yet.
        let waiting = state.opened.clone();
        state
            .start_docs
            .retain(|d| docs.contains(d) || waiting.contains(d));
        for doc in &docs {
            self.workspace_of
                .entry(*doc)
                .or_insert_with(|| workspaces::DEFAULT.to_owned());
        }
        self.workspace_of.retain(|d, _| docs.contains(d));
        // The windows of a closed document close with it; what they showed is written. Those
        // of a document that just opened come back.
        let restored = self
            .view_states
            .follow(&state.documents, &mut self.canvases, &self.second);
        self.second.retain(|s| docs.contains(&s.doc));
        for mut window in restored {
            // Windows opens a window where it is told to: the saved place is checked against the
            // screens there are now. The window system of the others sees to that itself.
            if self.os == Os::Windows {
                let geometry = window.geometry;
                window.geometry =
                    geometry.moved_to(screens::on_screens(geometry.rect, geometry.ppp));
            }
            if !self.second.iter().any(|s| s.key() == window.key()) {
                self.second.push(window);
            }
        }
        self.prune_canvases();
        if self.page.is_none() && self.active.is_none_or(|a| !docs.contains(&a)) {
            // The neighbour of the closed tab, else the first one.
            let at = self
                .active
                .and_then(|a| self.tab_order.iter().position(|d| *d == a))
                .unwrap_or(0);
            self.active = docs.get(at.min(docs.len().saturating_sub(1))).copied();
        }
        self.tab_order = docs;
    }

    /// The frame shows the history (undo), the active layout, the findings and the figures.
    fn want_slices(&mut self, ctx: &Context) {
        let Some(doc) = self.active else { return };
        for slice in Facts::slices_needed(self.connection.state(), doc) {
            self.connection.want(doc, &slice);
        }
        for slice in [Slice::Issues, Slice::Stats, Slice::Sources] {
            self.connection.want(doc, &slice);
        }
        // The lists of the menus: the parts for `pages.assign_part`, the sheet formats for
        // `sheet.format`.
        let view = self.connection.state().view(doc);
        let picks_pages = view.is_some_and(|v| {
            v.selection
                .iter()
                .any(|item| matches!(item, spork_session::SelectionItem::Page { .. }))
        });
        let has_layout = view.is_some_and(|v| v.active_layout.is_some());
        if picks_pages {
            self.connection.want(doc, &Slice::Products);
        }
        if has_layout {
            // Only a list for a menu: a refusal is no toast, the menu stays empty.
            self.load_assets(AssetKind::SheetFormat, false);
        }
        // What the panels asked for while they were drawn.
        for slice in frame::take_wanted(ctx, doc) {
            self.connection.want(doc, &slice);
        }
        self.advance_show_mark(ctx);
        self.retry_marks_op(ctx);
        self.want_canvas_slices(doc);
        self.drive_preview(doc);
        self.take_in_other_previews(doc);
    }

    /// What the canvas of the window needs for the sheet it shows: the layout, the sheet, the
    /// products and, for the pages on it, the sources and their analyses; in the overview, the
    /// list of sheets and the sheets of the cells that are on the screen.
    fn want_canvas_slices(&mut self, doc: DocId) {
        let canvas = self.canvas_of(doc);
        let mode = canvas.view.mode;
        let shows_a_sheet = mode.shows_a_sheet();
        let own_slices = matches!(mode, canvas::Mode::Overview | canvas::Mode::Reader);
        if !shows_a_sheet && !own_slices {
            return;
        }
        // What the mode asked for in the last frame: the cells of the overview that are on the
        // screen, the sources of the pages of the reader.
        let asked = canvas.wanted_by_the_mode().to_vec();
        let state = self.connection.state();
        let Some(view) = state.view(doc) else {
            return;
        };
        let mut slices = canvas::scenes::slices_for(view, mode);
        if matches!(mode, canvas::Mode::Reader | canvas::Mode::Scheme)
            && let Some(store) = state.store_of(doc)
        {
            // The first part of the pool says how many pages there are; the rest follows.
            slices.extend(canvas::scenes::pool_slices(store));
        }
        if own_slices {
            slices.extend(asked);
        } else if mode == canvas::Mode::OutputPreview {
            // The pages come from the PDF of the preview, not from the sources.
        } else if let Some(store) = state.store_of(doc)
            && let Some(loaded) = canvas::scenes::load(store, view)
        {
            slices.extend(canvas::pages::slices_for(&loaded));
        }
        for slice in slices {
            self.connection.want(doc, &slice);
        }
    }

    /// The output preview of the window: starts the task for the sheet that is shown, cancels
    /// the one that is outdated and takes in the one that has finished (spec `canvas.md` 2).
    fn drive_preview(&mut self, doc: DocId) {
        let state = self.connection.state();
        let wanted = state.view(doc).and_then(|view| {
            let store = state.store_of(doc)?;
            canvas::preview::wanted(store, view)
        });
        let canvas = self
            .view_states
            .canvas(&mut self.canvases, &self.scope, doc);
        let in_mode = canvas.view.mode == canvas::Mode::OutputPreview;
        if !in_mode && !canvas.preview.is_running() {
            return;
        }
        let state = self.connection.state();
        let todo = canvas.preview.drive(wanted.filter(|_| in_mode), |id| {
            state.tasks.get(id).map(|task| task.status.clone())
        });
        for task in todo.cancel {
            self.connection.send(Request::CancelTask { task });
        }
        if let Some((want, slot)) = todo.start {
            self.connection.start_task_then(
                TaskSpec::PreviewSheet {
                    doc,
                    layout: want.layout,
                    sheet: want.sheet,
                },
                move |id| match id {
                    Some(id) => slot.set(id),
                    None => slot.refuse(),
                },
            );
        }
    }

    /// The previews of the other documents of this window that are still running: a window drives
    /// the preview of the document it shows, but the task of another one may finish while that is
    /// not shown, and the list of the tasks can be cleared before the document is shown again,
    /// which would leave its preview waiting for a task that is gone. Starts nothing.
    fn take_in_other_previews(&mut self, shown: DocId) {
        let state = self.connection.state();
        let mut cancel = Vec::new();
        for ((scope, doc), canvas) in &mut self.canvases {
            if *scope != self.scope || *doc == shown || !canvas.preview.is_running() {
                continue;
            }
            let todo = canvas.preview.drive(None, |id| {
                state.tasks.get(id).map(|task| task.status.clone())
            });
            cancel.extend(todo.cancel);
        }
        for task in cancel {
            self.connection.send(Request::CancelTask { task });
        }
    }

    /// A finished export becomes a toast; so does a failed task. A task that started and ended
    /// between two frames is told as well.
    fn follow_tasks(&mut self, ctx: &Context) {
        let mut toasts = Vec::new();
        let mut failures = Vec::new();
        let mut replaced = Vec::new();
        let mut lacking = false;
        let mut analysed = Vec::new();
        let state = self.connection.state();
        for task in state.tasks.ordered() {
            if task.is_running() || !self.told.insert(task.id) {
                continue;
            }
            if let (
                Some(doc),
                TaskStatus::Done {
                    result: Some(result),
                    ..
                },
            ) = (task.doc, &task.status)
                && matches!(task.kind.as_str(), "replace_source" | "relink_sources")
            {
                replaced.push((doc, result.clone()));
            }
            if let (Some(doc), TaskStatus::Done { .. }) = (task.doc, &task.status)
                && task.kind == "analyze_sources"
            {
                analysed.push(doc);
            }
            let kind = self.texts.get(&task_kind_key(&self.texts, &task.kind));
            match &task.status {
                // The export the flow of `file.export` follows has its own end (`export.rs`).
                _ if self.exports.follows(task.doc, &task.kind, task.id) => {}
                TaskStatus::Done { files, .. }
                    if task.kind.starts_with("export") || task.kind == "pack" =>
                {
                    let count = files.len().to_string();
                    let text = self.texts.fmt("ui-task-files", &[("count", &count)]);
                    let action = files.first().map(|file| Action {
                        label: self.texts.get("ui-toast-open-folder"),
                        then: Out::Reveal(file.clone()),
                    });
                    toasts.push((Kind::Success, format!("{kind}: {text}"), action));
                }
                TaskStatus::Failed(error) => {
                    // The task list offers to pack without the missing files.
                    lacking |= error.code == "source-missing" && task.doc == self.active;
                    failures.push((kind, error.clone()));
                }
                _ => {}
            }
        }
        for (kind, text, action) in toasts {
            self.toasts.push(kind, text, action);
        }
        for (kind, error) in failures {
            self.failed_task(Some(&kind), &error);
        }
        for (doc, result) in replaced {
            self.sources_replaced(ctx, doc, &result);
        }
        if lacking {
            self.show_panel(ctx, PanelId::Tasks);
        }
        for doc in analysed {
            self.refetch_analyses(doc);
        }
    }

    /// The analyses of `doc` that were refused before its files were read are asked again.
    fn refetch_analyses(&mut self, doc: DocId) {
        let store = self.connection.state_mut().store(doc);
        let refused: Vec<Slice> = store
            .entries()
            .iter()
            .map(|entry| entry.slice.clone())
            .filter(|slice| matches!(slice, Slice::Analysis { .. }))
            .collect();
        for slice in &refused {
            store.refresh(slice);
        }
    }

    /// The toast of a failed command: it goes after a while (`files.md` 14.1). `path` is the
    /// file the command was about, when the caller knows it.
    pub(super) fn failed_command(&mut self, error: &spork_session::RpcError, path: Option<&str>) {
        let text = error_text(&self.texts, error);
        self.toasts
            .push_error(text, error_details(error, path), true);
    }

    /// The toast of a failed task, which stays until it is closed (`shell.md` 9).
    pub(super) fn failed_task(&mut self, title: Option<&str>, error: &spork_session::RpcError) {
        let mut text = error_text(&self.texts, error);
        if let Some(title) = title {
            text = format!("{title}: {text}");
        }
        self.toasts
            .push_error(text, error_details(error, None), false);
    }

    /// Failed requests become toasts (`commands.md` 1).
    fn follow_notices(&mut self) {
        let notices: Vec<Notice> = self.connection.state_mut().notices.drain(..).collect();
        self.follow_press_saves();
        for notice in notices {
            match notice {
                Notice::Error(error) => self.failed_command(&error, None),
                Notice::Info(text) => {
                    self.toasts.push(Kind::Info, text, None);
                }
            }
        }
    }

    /// The shortcut pressed in this window becomes a command to run. The window that has the
    /// keyboard focus gets the key presses, so every window of the shell looks for them itself.
    fn shortcut(&self, ctx: &Context, facts: &Facts, out: &mut Vec<Out>) {
        let claimed = take_claims(ctx);
        let all = take_claim_all(ctx);
        if !all
            && self.question.is_none()
            && !self.palette_here(ctx)
            && let Some(call) = self.keymap.poll_except(ctx, facts.text_focus, &claimed)
        {
            out.push(Out::Run(call));
        }
    }

    /// A window begins a frame: the modal question of a panel in it is over once the panel did
    /// not draw it in the frame before.
    fn settle_question(&mut self, ctx: &Context) {
        if self.question == Some(ctx.viewport_id()) && !std::mem::take(&mut self.question_seen) {
            self.question = None;
        }
    }

    /// Whether the palette is open in the window of `ctx`. The palette is in one window at a time:
    /// the other windows of the shell keep their shortcuts and their text focus.
    fn palette_here(&self, ctx: &Context) -> bool {
        self.palette.is_open() && self.overlay == ctx.viewport_id()
    }

    /// The palette and the popover of the workspace name, in the window that asked for them.
    fn overlays_ui(&mut self, ctx: &Context, t: &Tokens, facts: &Facts, out: &mut Vec<Out>) {
        if self.overlay == ctx.viewport_id() {
            self.palette_ui(ctx, facts, out);
            self.save_as_ui(ctx, t);
        }
    }

    fn palette_ui(&mut self, ctx: &Context, facts: &Facts, out: &mut Vec<Out>) {
        if !self.palette.is_open() {
            return;
        }
        let entries = self.workspaces.entries(&self.texts);
        let open = self.open_panels();
        let state = self.connection.state();
        let status = |spec: &CommandSpec| dispatch::status_in(spec, state, self.active, facts);
        let lists = ListSource {
            workspace: self.workspace(),
            workspaces: &entries,
            panels: &open,
            state: Some(state),
            doc: self.active,
            ..ListSource::new(&state.settings, &self.texts)
        };
        let hits = command_hits(&HitEnv {
            texts: &self.texts,
            other: &self.other,
            keymap: &self.keymap,
            status: &status,
            lists,
        });
        let pinned = state.settings.pinned_commands.clone();
        let settings = state.settings.clone();
        for event in self.palette.show(ctx, &hits, &pinned, &self.texts) {
            match event {
                Event::Run(call) => out.push(Out::Run(call)),
                Event::Pin(call) => {
                    let request = dispatch::pin_request(&settings, &call, true);
                    self.connection.send(request);
                }
                Event::Unpin(call) => {
                    let request = dispatch::pin_request(&settings, &call, false);
                    self.connection.send(request);
                }
            }
        }
    }

    /// Sends a request of a gesture; the answer goes back to the gesture.
    fn send_tracked(&mut self, tracked: canvas::gestures::Tracked) {
        let canvas::gestures::Tracked { request, refusals } = tracked;
        let sent = request.clone();
        self.connection
            .request(request, move |_, result| match result {
                Ok(_) => refusals.accept(&sent),
                Err(error) => refusals.push(sent, error),
            });
    }

    /// Sends the first of `requests`, a `begin_tx`, and the others once the session has accepted
    /// it. A refusal drops them and is reported like the refusal of any other request.
    fn send_chain(&mut self, requests: Vec<Request>) {
        self.connection.send_chain(requests);
    }

    /// Takes the answers in for the gestures of dropped canvases and sends what they held back;
    /// a gesture that has nothing left to wait for is forgotten.
    fn settle_retired(&mut self) {
        if self.retired.is_empty() {
            return;
        }
        let mut asks = canvas::Asks::default();
        let mut retired = std::mem::take(&mut self.retired);
        retired.retain_mut(|driver| {
            driver.drain(&mut asks);
            !driver.is_settled()
        });
        self.retired = retired;
        self.send_asks(asks);
    }

    /// Sends the requests of a gesture that no frame is running.
    fn send_asks(&mut self, asks: canvas::Asks) {
        for request in asks.requests {
            self.connection.send(request);
        }
        for tracked in asks.tracked {
            self.send_tracked(tracked);
        }
    }

    fn apply(&mut self, ctx: &Context, item: Out, facts: &Facts) {
        // The question is drawn after the rest of the window, and what a click put into the
        // queue of the frame before the veil took the clicks (or what a toast or a pop-up above
        // the veil asks for) is still on its way: nothing that changes a job or starts work runs
        // while a question or a dialog of the system is open.
        if self.files.modal() && waits_for_answer(&item) {
            return;
        }
        match item {
            Out::Question => {
                self.question = Some(ctx.viewport_id());
                self.question_seen = true;
            }
            Out::KeepAnswer(question, answer) => self.confirmations.remember(question, answer),
            Out::ForgetAnswers => self.confirmations.clear(),
            Out::Run(call) => self.run_with(ctx, &call, facts),
            Out::CopyText(text) => {
                ctx.copy_text(text);
                let copied = self.texts.get("ui-hotfolder-copied");
                self.toasts.push(Kind::Success, copied, None);
            }
            Out::Automation(ask) => self.automation.link.ask(ctx, ask),
            Out::FindInLog(text) => self.automation.link.find_in_log(&text),
            Out::ReloadAutomation => self.automation.link.reload(ctx),
            Out::Rules(op) => self.rules_op(ctx, op),
            Out::Tray(op) => self.tray_op(op),
            Out::Recovery(op) => self.recovery_op(op),
            Out::Hint(doc, op) => self.hint(ctx, doc, op),
            Out::Page(op) => self.page_op(&op),
            // Taken already, right after drawing.
            Out::Area(_) => {}
            Out::Request(request) => {
                self.connection.send(*request);
            }
            Out::Tracked(tracked) => self.send_tracked(*tracked),
            Out::Chain(requests) => self.send_chain(requests),
            Out::PickRegistrationSheet { doc, layout } => {
                self.pick_registration_sheet(ctx, doc, layout);
            }
            Out::Calibrate {
                doc,
                layout,
                readings,
                ticket,
            } => self.calibrate(doc, layout, readings, ticket),
            Out::SaveRegistrationPress {
                asset,
                previous,
                layer,
                job_copy,
            } => self.save_registration_press(asset, previous, layer, job_copy),
            Out::Step {
                doc,
                requests,
                ticket,
            } => self
                .connection
                .state_mut()
                .transact(doc, requests, move |state, result| match result {
                    Ok(revision) => {
                        state.committed.insert(ticket, revision);
                    }
                    Err(error) => {
                        state.failed_steps.insert(ticket);
                        state.report(error);
                    }
                }),
            Out::Canvas(change) => self.effect(ctx, Effect::Canvas(change)),
            Out::Window(edit) => {
                if let Some(doc) = self.active {
                    self.canvas_of(doc).edit(edit);
                }
            }
            Out::Search(text) => {
                self.palette.open_with(&text);
                self.show_overlays_in(ctx);
            }
            Out::Activate(doc) => {
                if self.tab_order.contains(&doc) {
                    self.active = Some(doc);
                    self.page = None;
                }
            }
            Out::Cancel(task) => {
                self.connection.send(Request::CancelTask { task });
            }
            Out::Retry(task) => {
                let spec = self
                    .connection
                    .state()
                    .tasks
                    .get(task)
                    .and_then(|t| t.spec.clone());
                if let Some(spec) = spec {
                    self.connection.start_task(spec);
                }
            }
            Out::Locate(doc, page) => self.locate_page(doc, page),
            // A read-only job cannot be split: the fix only shows the page.
            Out::SplitSpreads(doc, pages) if !facts.read_only => {
                self.open_split(ctx, doc, pages);
            }
            Out::SplitSpreads(..) => {}
            Out::Task(spec) => {
                self.connection.start_task(*spec);
            }
            Out::NewDocument { files } => self.new_document(files),
            Out::PickSources(doc) => self.pick_sources(ctx, doc),
            Out::PickMarkPath(pick) => self.pick_mark_path(ctx, pick),
            Out::SetData { doc, request } => self.set_data(doc, *request),
            Out::FinishQuickstart(doc) => self.finish_quickstart(doc),
            Out::Asset(drop) => self.apply_asset(drop),
            Out::ClearTasks => self.connection.state_mut().tasks.clear_finished(),
            Out::Open(path) => self.open_file(&path, false),
            Out::Reveal(path) => self.open_file(&path, true),
            Out::SetSettings(settings) => {
                self.connection.send(Request::SetSettings { settings });
            }
            Out::Workspace(op) => self.workspace_op(op),
            Out::Flag(edit) => self.view_states.edit(&edit),
            Out::Settings(section) => self.effect(ctx, Effect::OpenSettings(Some(section))),
            Out::Refetch(doc, slice) => self.connection.state_mut().store(doc).refresh(&slice),
            Out::Remember(doc, step) => {
                self.last_steps.insert(doc, *step);
            }
            Out::SetKeymap { keymap, file } => self.set_keymap(*keymap, file),
            Out::LoadFoldScheme(id) => {
                if self.connection.state_mut().want_fold_scheme(&id) {
                    let reference = spork_model::AssetRef::new(AssetKind::FoldScheme, id.clone());
                    self.connection.request(
                        Request::GetAsset { reference },
                        move |state, result| match result {
                            Ok(Response::Asset { asset, .. }) => {
                                let scheme = match *asset {
                                    spork_model::Asset::FoldScheme(scheme) => Some(scheme),
                                    _ => None,
                                };
                                state.set_fold_scheme(id, scheme);
                            }
                            Ok(_) => state.set_fold_scheme(id, None),
                            Err(error) => {
                                state.set_fold_scheme(id, None);
                                state.report(error);
                            }
                        },
                    );
                }
            }
            Out::NewLayout(kind, chosen) => self.new_layout(kind, chosen),
            Out::Library(op) => self.library_op(op),
            Out::LoadTemplates => self.load_templates(),
            Out::PreviewSuggestion {
                doc,
                index,
                suggestion,
            } => self.preview_suggestion(doc, index, suggestion),
            Out::Template(op) => self.template_op(op),
            Out::Parameters(doc, parameters) => self.view_states.set_parameters(doc, parameters),
            Out::OutputDir(doc, dir) => self.view_states.set_output_dir(doc, dir),
            Out::PickOutputDir(doc) => self.pick_output_dir(ctx, doc),
            Out::PickOpenAfterExport => self.pick_open_after_export(ctx),
            Out::LoadAssets(kind) => {
                self.load_assets(kind, true);
            }
            Out::Onboarding(op) => self.onboarding_op(ctx, op),
            Out::MeasureCaches => self.measure_caches(ctx),
            Out::LibraryFolders { again } => self.ask_library_folders(again),
            Out::PickTeamFolder => self.pick_team_folder(ctx),
            Out::Support(op) => self.support_op(ctx, op),
        }
    }

    /// What the pages of diagnostics, report and backup ask for.
    fn support_op(&mut self, ctx: &Context, op: support::Op) {
        use support::Op;
        match op {
            Op::DiagnosticsRefresh => self.build_package(ctx),
            Op::DiagnosticsCheck(at, taken) => {
                if let Some(file) = self.support.diagnostics.files.get_mut(at) {
                    file.1 = taken && file.0.text.is_ok();
                }
            }
            Op::DiagnosticsSelect(at) => self.support.diagnostics.selected = Some(at),
            Op::DiagnosticsSave => self.save_diagnostics(ctx),
            Op::ReportShown => self.fill_report(),
            Op::ReportWhat(text) => self.support.report.what = text,
            Op::ReportDetails(text) => self.support.report.details = Some(text),
            Op::ReportOpen => self.open_report(),
            Op::BackupParts(parts) => self.support.backup = parts,
            Op::BackupSave => self.save_backup(ctx),
            Op::RestorePick => self.pick_restore(ctx),
            Op::RestoreParts(parts) => {
                if let Some(restore) = &mut self.support.restore {
                    restore.chosen = parts;
                }
            }
            Op::RestoreMachine(on) => {
                if let Some(restore) = &mut self.support.restore {
                    restore.machine = on;
                }
            }
            Op::RestoreChoice(at, choice) => {
                if let Some(conflict) = self
                    .support
                    .restore
                    .as_mut()
                    .and_then(|r| r.conflicts.get_mut(at))
                {
                    conflict.choice = choice;
                }
            }
            Op::RestoreApply => self.apply_restore(),
            Op::RestoreCancel => self.cancel_restore(),
        }
    }

    /// Asks for the list of a kind of assets, unless it is there or on its way.
    fn load_assets(&mut self, kind: AssetKind, report: bool) {
        if self.connection.state_mut().want_assets(kind) {
            self.connection.request(
                Request::ListAssets {
                    kind,
                    query: None,
                    layer: None,
                },
                move |state, result| match result {
                    Ok(Response::Assets { items }) => state.set_assets(kind, items),
                    Ok(_) => {}
                    Err(error) if report => state.report(error),
                    Err(_) => {}
                },
            );
        }
    }

    /// Makes a new, empty document (`new`) for the quick start; once the session has made it, the
    /// files are added to it (`add_sources`, the pages join the pool only: the quick start puts
    /// them in a part).
    pub(super) fn new_document(&mut self, files: Vec<String>) {
        let base = self.texts.get("ui-untitled");
        let taken: Vec<&str> = self
            .connection
            .state()
            .documents
            .iter()
            .map(|d| d.name.as_str())
            .collect();
        let name = crate::panels::quickstart::model::untitled_name(&base, &taken);
        self.connection
            .request(Request::New { name }, move |state, result| match result {
                Ok(Response::Opened { doc, .. }) => {
                    state.start_docs.push(doc);
                    if !files.is_empty() {
                        state.queued_tasks.push(TaskSpec::AddSources {
                            doc,
                            files,
                            part: None,
                            at: None,
                            after: None,
                            passwords: BTreeMap::new(),
                            remember: Remember::Session,
                        });
                    }
                }
                Ok(_) => {}
                Err(error) => state.report(error),
            });
    }

    /// Starts the tasks that waited for a document the app asked for.
    fn start_queued_tasks(&mut self) {
        let queued = std::mem::take(&mut self.connection.state_mut().queued_tasks);
        for spec in queued {
            self.connection.start_task(spec);
        }
    }

    /// The quick start of `doc` is done: the document goes on in the imposition workspace.
    fn finish_quickstart(&mut self, doc: DocId) {
        self.connection.state_mut().start_docs.retain(|d| *d != doc);
        if self.tab_order.contains(&doc) {
            self.workspace_of
                .insert(doc, workspaces::DEFAULT.to_owned());
        }
    }

    /// Shows the first sheet a page is placed on, with the side it is on. A page no layout places
    /// leaves the view as it is.
    fn locate_page(&mut self, doc: DocId, page: spork_model::PageId) {
        self.connection.request(
            Request::LocatePages {
                doc,
                pages: vec![page],
            },
            move |state, result| match result {
                Ok(Response::PageLocations { pages, .. }) => {
                    let place = pages.iter().flat_map(|p| p.places.first()).next();
                    if let Some(place) = place {
                        state.follow_with(Request::UpdateView {
                            doc,
                            change: ViewChange::Show {
                                layout: place.layout,
                                sheet: place.sheet,
                                side: place.slot.side,
                            },
                        });
                    }
                }
                Ok(_) => {}
                Err(error) => state.report(error),
            },
        );
    }

    /// A change from the management of the workspaces.
    fn workspace_op(&mut self, op: WorkspaceOp) {
        let texts = &self.texts;
        match op {
            WorkspaceOp::Rename { id, name } => {
                self.workspaces.rename(&id, &name);
            }
            WorkspaceOp::Duplicate(id) => {
                self.workspaces.duplicate(&id, texts);
            }
            WorkspaceOp::Delete(id) => {
                let name = self.workspace_title(&id);
                if let Some(removed) = self.workspaces.delete(&id) {
                    self.removed.insert(id.clone(), removed);
                    let action = Action {
                        label: texts.get("settings-workspace-undo"),
                        then: Out::Workspace(WorkspaceOp::Undelete(id)),
                    };
                    let text = texts.fmt("settings-workspace-deleted", &[("name", &name)]);
                    self.toasts
                        .push_for(Kind::Info, text, Some(action), UNDO_SECONDS);
                }
            }
            WorkspaceOp::Undelete(id) => {
                if let Some(removed) = self.removed.remove(&id) {
                    self.workspaces.restore(removed);
                }
            }
            WorkspaceOp::Hide { id, hidden } => {
                self.workspaces.set_hidden(&id, hidden);
            }
            WorkspaceOp::Move { id, by } => self.workspaces.move_by(&id, by),
            WorkspaceOp::Export { id, path } => {
                let written = self
                    .workspaces
                    .export(&id)
                    .ok_or_else(|| "no such workspace".to_owned())
                    .and_then(|text| {
                        write_text(Path::new(&path), &text).map_err(|e| e.to_string())
                    });
                let (kind, text) = match written {
                    Ok(()) => (
                        Kind::Success,
                        texts.fmt("settings-workspace-exported", &[("path", &path)]),
                    ),
                    Err(error) => (
                        Kind::Error,
                        texts.fmt("settings-workspace-export-failed", &[("error", &error)]),
                    ),
                };
                self.toasts.push(kind, text, None);
            }
            WorkspaceOp::Import(path) => {
                let suffix = texts.get("settings-workspace-imported-suffix");
                let read = std::fs::read_to_string(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|text| {
                        self.workspaces
                            .import(&text, &suffix, texts)
                            .map_err(|e| match e {
                                workspaces::model::ReadError::Unreadable(why) => why,
                                workspaces::model::ReadError::Newer(v) => texts.fmt(
                                    "settings-workspace-newer",
                                    &[("version", &v.to_string())],
                                ),
                            })
                    });
                let (kind, text) = match read {
                    Ok(id) => {
                        let name = self.workspace_title(&id);
                        (
                            Kind::Success,
                            texts.fmt("settings-workspace-imported", &[("name", &name)]),
                        )
                    }
                    Err(error) => (
                        Kind::Error,
                        texts.fmt("settings-workspace-import-failed", &[("error", &error)]),
                    ),
                };
                self.toasts.push(kind, text, None);
            }
        }
    }

    /// Uses `keymap` and, when it is an own one, writes it where the settings name it.
    fn set_keymap(&mut self, keymap: Keymap, file: bool) {
        if file {
            let written = self
                .config_dir
                .as_deref()
                .ok_or_else(|| "no folder".to_owned())
                .and_then(|dir| {
                    write_text(&dir.join(KEYMAP_FILE), &keymap.to_file()).map_err(|e| e.to_string())
                });
            if let Err(error) = written {
                tracing::warn!("{KEYMAP_FILE}: {error}");
                self.toasts
                    .push(Kind::Warning, self.texts.get("ui-keymap-not-saved"), None);
            }
        }
        self.keymap = keymap;
    }

    /// Opens `path` with the application the user chose for the files of an export.
    fn open_with(&mut self, program: &str, path: &str) {
        if let Err(error) = reveal::start_with(self.os, program, Path::new(path)) {
            tracing::warn!("{program} {path}: {error}");
            let text = self.texts.fmt("ui-open-failed", &[("path", path)]);
            self.toasts.push(Kind::Error, text, None);
        }
    }

    fn open_file(&mut self, path: &str, reveal: bool) {
        if let Err(error) = reveal::start(self.os, Path::new(path), reveal) {
            tracing::warn!("{path}: {error}");
            let text = self.texts.fmt("ui-open-failed", &[("path", path)]);
            self.toasts.push(Kind::Error, text, None);
        }
    }

    fn run_with(&mut self, ctx: &Context, call: &Invocation, facts: &Facts) {
        // A question about unsaved changes, a lock or a changed file is modal: nothing else
        // runs, with the keyboard or the mouse, until it is answered.
        // The same goes for a dialog of the system: it does not block the window, so the app
        // itself keeps what runs behind it from running.
        // So is the question of a panel (the deletion in the library).
        if self.files.modal() || self.question.is_some() {
            return;
        }
        let entries = self.workspaces.entries(&self.texts);
        let state = self.connection.state();
        let of_slots = dispatch::slot_pages_as_selection(
            self.connection.state(),
            self.active,
            &call.id,
            facts,
        );
        let facts = of_slots.as_ref().map_or(facts, |(_, facts)| facts);
        let view_ctx = Ctx {
            doc: self.active,
            view: of_slots
                .as_ref()
                .map(|(view, _)| view)
                .or_else(|| self.active.and_then(|d| state.view(d))),
            settings: &state.settings,
            focus: if frame::pages_focused(ctx) {
                Focus::Pages
            } else if frame::marks_focused(ctx) {
                Focus::Marks
            } else {
                self.focus
            },
            workspaces: &entries,
        };
        let selection = view_ctx.view.map(|v| v.selection.clone());
        match dispatch::run(call, &view_ctx, facts) {
            Ok(actions) => {
                self.palette.note_run(call.to_text());
                if let (Some(doc), Some(selection)) = (self.active, selection)
                    && let Some(commands) = dispatch::step_commands(call, &selection)
                {
                    self.last_steps.insert(
                        doc,
                        dispatch::LastStep {
                            call: call.clone(),
                            selection,
                            commands,
                        },
                    );
                }
                for action in actions {
                    match action {
                        dispatch::Action::Request(request) => {
                            self.connection.send(*request);
                        }
                        dispatch::Action::Chain(requests) => self.send_chain(requests),
                        dispatch::Action::Effect(effect) => self.effect(ctx, effect),
                    }
                }
            }
            Err(refusal) => {
                let text = self.texts.get(refusal.why_key());
                self.toasts.push(Kind::Info, text, None);
            }
        }
    }

    fn effect(&mut self, ctx: &Context, effect: Effect) {
        match effect {
            Effect::Help => self.help(&help::target(ctx)),
            Effect::Manual => self.help(&help::Target::default()),
            Effect::Tour => self.start_tour(ctx),
            Effect::Examples => self.show_panel(ctx, PanelId::Examples),
            Effect::ClearCaches => {
                self.clear_caches();
                ctx.request_repaint();
            }
            Effect::OpenPalette => {
                self.palette.open();
                self.show_overlays_in(ctx);
            }
            Effect::Workspace(id) => {
                if let Some(doc) = self.active
                    && self.workspaces.contains(&id)
                {
                    self.workspace_of.insert(doc, id);
                } else if self.active.is_none() && workspaces::without_doc(&id) {
                    self.bare_workspace = id;
                }
            }
            Effect::Panel(panel) => self.show_panel(ctx, panel),
            Effect::Automation(panel) => self.show_automation(ctx, panel),
            Effect::ServiceControl(op) => self.control_service(ctx, op),
            Effect::RunInApp => self.run_in_app(ctx),
            Effect::Check(doc) => {
                crate::panels::issues::announce(ctx, doc);
                self.show_panel(ctx, PanelId::Issues);
            }
            Effect::DistributePages => {
                if let Some(doc) = self.active {
                    crate::panels::inspector::reveal_layouts(ctx, doc);
                }
                self.show_panel(ctx, PanelId::Inspector);
            }
            Effect::LastStepValues => {
                self.show_panel(ctx, PanelId::History);
                // The first value takes the keyboard, not the tab of the panel.
                self.pending_focus = None;
                crate::panels::history::focus_values(ctx);
            }
            Effect::Canvas(change) => {
                if let Some(doc) = self.active {
                    self.canvas_of(doc).apply(change);
                }
            }
            Effect::FocusMode => match self.second_in_scope() {
                // Each window has its own focus mode (`shell.md` 10).
                Some(second) => second.focus_mode = !second.focus_mode,
                None => self.focus_mode = !self.focus_mode,
            },
            Effect::SaveWorkspaceAs => {
                let from = self.workspace().to_owned();
                let name = self.workspaces.suggest_name(&from, &self.texts);
                self.save_as = Some(save_as::State::new(from, name));
                self.show_overlays_in(ctx);
            }
            Effect::ResetWorkspace => {
                let id = self.workspace().to_owned();
                let title = self.workspace_title(&id);
                self.workspaces.reset(&id);
                let text = self
                    .texts
                    .fmt("ui-workspace-reset-done", &[("name", &title)]);
                self.toasts.push(Kind::Info, text, None);
            }
            Effect::NewWindow => {
                if let Some(doc) = self.active {
                    let number = windows::next_number(
                        self.second
                            .iter()
                            .filter(|s| s.doc == doc)
                            .map(|s| s.number),
                    );
                    self.second.push(Second::new(doc, number));
                }
            }
            // The areas are those of the main window; a window of its own has none to cycle yet.
            Effect::FocusArea { .. } if ctx.viewport_id() != ViewportId::ROOT => {}
            Effect::FocusArea { forward } => {
                let from = self.areas.current(ctx);
                if let Some(found) = self.areas.step(from, forward) {
                    ctx.memory_mut(|m| m.request_focus(found.focus));
                }
            }
            Effect::NewDocument => self.new_document(Vec::new()),
            Effect::Quit => self.quit_request(ctx),
            Effect::OpenFile(path) => self.open_job(ctx, path),
            Effect::SaveFile(doc) => self.save_file(ctx, doc),
            Effect::SaveFileAs(doc) => self.save_file_as(ctx, doc),
            Effect::CloseFile(doc) => self.close_file(doc),
            Effect::ExportFile(doc) => self.export_file(doc),
            Effect::PackFile(doc) => self.pack_file(ctx, doc),
            Effect::Templates { apply } => {
                crate::panels::library::show_gallery(ctx, apply);
                self.show_panel(ctx, PanelId::Library);
            }
            Effect::SaveTemplate(doc) => {
                crate::panels::library::show_save_page(ctx, doc);
                self.show_panel(ctx, PanelId::Library);
            }
            Effect::Marks(op) => self.marks_op(ctx, &op),
            Effect::Stats(op) => {
                if let Some(doc) = self.active {
                    crate::panels::stats::request(ctx, doc, op);
                    self.show_panel(ctx, PanelId::Stats);
                }
            }
            Effect::Registration(op) => {
                if let Some(doc) = self.active {
                    crate::panels::registration::request(ctx, doc, op);
                    self.show_panel(ctx, PanelId::Registration);
                }
            }
            Effect::Data(op) => self.data_op(ctx, op),
            Effect::Fold(op) => self.fold_op(ctx, op),
            Effect::MarkFile(art) => self.pick_mark_file(ctx, art),
            Effect::Library(kind) => {
                crate::panels::library::show_kind(ctx, kind);
                self.show_panel(ctx, PanelId::Library);
            }
            Effect::NewLayout(kind) => {
                // The part that is selected supplies the pages.
                let chosen = self
                    .active
                    .and_then(|doc| self.connection.state().view(doc))
                    .and_then(|view| {
                        view.selection.iter().find_map(|item| match item {
                            spork_session::SelectionItem::Part { id } => Some(*id),
                            _ => None,
                        })
                    });
                self.new_layout(kind, chosen);
            }
            Effect::Inspector { .. }
            | Effect::AddSources { .. }
            | Effect::ReplaceSource(_)
            | Effect::CheckSources(_)
            | Effect::Pages { .. }
            | Effect::AddPart(_)
            | Effect::Sheet(_)
            | Effect::ExportProof(_)
            | Effect::ExportData(_)
            | Effect::CopyCli(_)
            | Effect::ExportSchema
            | Effect::Gang(_)
            | Effect::CutPlan(_)
            | Effect::Output(_)
            | Effect::RotateAuto { .. }
            | Effect::SplitSpreads { .. }
            | Effect::Align(_) => self.command_op(ctx, effect),
            Effect::OpenSettings(section) => {
                let group = section
                    .and_then(settings::Group::parse)
                    .unwrap_or(settings::Group::General);
                settings::goto(ctx, group, "");
                self.show_panel(ctx, PanelId::Settings);
            }
            // The page of the active keymap comes with the shortcuts section of the settings.
            Effect::ShowShortcuts => {
                let text = self.texts.get("cmd-why-not-yet");
                self.toasts.push(Kind::Info, text, None);
            }
        }
    }

    /// The further window of a document whose frame is being worked on, if it is one.
    /// The canvas of the window in scope for `doc`, made on first use.
    fn canvas_of(&mut self, doc: DocId) -> &mut Canvas {
        self.view_states
            .canvas(&mut self.canvases, &self.scope, doc)
    }

    /// Tells the menus what the window of the active document shows.
    fn sync_canvas_view(&mut self) {
        let view = self
            .active
            .map(|doc| self.canvas_of(doc).view.clone())
            .unwrap_or_default();
        self.canvas.view = view;
    }

    fn second_in_scope(&mut self) -> Option<&mut Second> {
        let key = self.scope.clone()?;
        self.second.iter_mut().find(|s| s.key() == key)
    }

    /// A widget that was asked for gets the keyboard focus, in the window it is in.
    fn focus_pending(&mut self, ctx: &Context) {
        if let Some((window, id)) = self.pending_focus
            && window == ctx.viewport_id()
        {
            self.pending_focus = None;
            ctx.memory_mut(|m| m.request_focus(id));
        }
    }

    /// `window.panel`: shows a panel and gives it the keyboard focus. In a further window of a
    /// document it opens in the layout of that window. A panel that is in a window of its own
    /// comes to the front there; any other opens in the dock of the workspace of the document.
    fn show_panel(&mut self, ctx: &Context, panel: PanelId) {
        if let Some(key) = self.scope.clone()
            && let Key::Second { .. } = key
        {
            if let Some(second) = self.second.iter_mut().find(|s| s.key() == key) {
                dock::open(&mut second.layout, panel);
                second.focus_mode = false;
                // The tab takes the focus once it is drawn, in the next frame.
                self.pending_focus =
                    dock::tab_id(&second.layout, panel).map(|id| (ctx.viewport_id(), id));
                ctx.request_repaint();
            }
            return;
        }
        let id = self.workspace().to_owned();
        let Some(workspace) = self.workspaces.get_mut(&id) else {
            return;
        };
        if let Some(at) = dock::window_of(workspace, panel) {
            let window = &workspace.windows[at];
            let key = Key::Popout {
                workspace: id,
                panel: window.panels[0],
            };
            let tab = window.panels.iter().position(|p| *p == panel).unwrap_or(0);
            self.window_tab.insert(key.clone(), tab);
            let viewport = key.viewport();
            ctx.send_viewport_cmd_to(viewport, egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd_to(viewport, egui::ViewportCommand::Focus);
            return;
        }
        dock::open(workspace, panel);
        // The tab takes the focus once it is drawn, in the next frame. The docks come back for a
        // panel that is asked for.
        self.pending_focus = dock::tab_id(workspace, panel).map(|id| (ViewportId::ROOT, id));
        self.focus_mode = false;
        ctx.request_repaint_of(ViewportId::ROOT);
    }

    /// The palette and the popover are drawn in the window of `ctx` from now on.
    fn show_overlays_in(&mut self, ctx: &Context) {
        self.overlay = ctx.viewport_id();
        ctx.request_repaint();
    }

    /// What a menu or button of a dock asked for.
    fn dock_action(&mut self, ctx: &Context, action: DockAction, workspace: &str) {
        if let DockAction::Help(panel) = action {
            self.help_panel(panel);
            ctx.request_repaint();
            return;
        }
        if let Some(workspace) = self.workspaces.get_mut(workspace) {
            dock::apply(workspace, action);
        }
    }

    /// The title of a workspace as the rows show it.
    fn workspace_title(&self, id: &str) -> String {
        self.workspaces.get(id).map_or_else(
            || id.to_owned(),
            |w| self.workspaces.title_of(w, &self.texts),
        )
    }

    /// What happened to the workspace files becomes toasts (`shell.md` 4.1).
    fn follow_workspace_notes(&mut self) {
        for note in self.workspaces.take_notes() {
            let text = match note {
                Note::UnknownPanel(panel) => self
                    .texts
                    .fmt("ui-workspace-unknown-panel", &[("panel", &panel)]),
                Note::Unreadable(id) => {
                    let name = self.workspace_title(&id);
                    self.texts
                        .fmt("ui-workspace-unreadable", &[("name", &name)])
                }
                Note::SaveFailed(id) => {
                    let name = self.workspace_title(&id);
                    self.texts
                        .fmt("ui-workspace-save-failed", &[("name", &name)])
                }
            };
            self.toasts.push(Kind::Warning, text, None);
        }
    }

    /// The popover that asks for the name of a new workspace.
    fn save_as_ui(&mut self, ctx: &Context, t: &Tokens) {
        let Some(state) = &mut self.save_as else {
            return;
        };
        match save_as::show(ctx, &self.texts, t, state) {
            Some(save_as::Event::Save) => {
                let (from, name) = (state.from.clone(), state.name.clone());
                self.save_as = None;
                if let Some(id) = self.workspaces.save_as(&from, &name) {
                    if let Some(doc) = self.active {
                        self.workspace_of.insert(doc, id);
                    }
                    let text = self
                        .texts
                        .fmt("ui-workspace-saved-as", &[("name", name.trim())]);
                    self.toasts.push(Kind::Success, text, None);
                }
            }
            Some(save_as::Event::Cancel) => self.save_as = None,
            None => {}
        }
    }

    /// The window title follows the active document.
    fn sync_title(&mut self, ctx: &Context) {
        let app = self.texts.get("ui-app-title");
        let title = match self
            .active
            .and_then(|d| self.connection.state().document(d))
        {
            Some(info) => {
                let name = tab_name(info, &self.texts);
                let name = if info.dirty {
                    format!("{name} •")
                } else {
                    name
                };
                self.texts.fmt("ui-window-title", &[("name", &name)])
            }
            None => app,
        };
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    /// Makes the tool of the active document the select tool when it is not available any more
    /// (`shell.md` 5). The facts know the generator of the layout only when its slice has arrived,
    /// so nothing is decided before that (see [`must_replace`]).
    fn settle_tool(&mut self, facts: &Facts) {
        let (Some(doc), Some(view)) = (
            self.active,
            self.active.and_then(|d| self.connection.state().view(d)),
        ) else {
            return;
        };
        let tool = view.tool;
        let layout_pending = view
            .active_layout
            .is_some_and(|id| !self.layout_loaded(doc, id));
        if toolbar::available(tool, facts) {
            self.settled = None;
        } else if must_replace(tool, facts, layout_pending) && self.settled != Some((doc, tool)) {
            self.settled = Some((doc, tool));
            self.connection.send(Request::UpdateView {
                doc,
                change: ViewChange::Tool {
                    tool: spork_session::Tool::Select,
                },
            });
        }
    }

    /// Whether the data of the active layout of `doc` has arrived (tests).
    #[cfg(test)]
    fn layout_data_of(&self, doc: DocId) -> bool {
        self.connection
            .state()
            .view(doc)
            .and_then(|v| v.active_layout)
            .is_some_and(|id| self.layout_loaded(doc, id))
    }

    /// Whether the data of `layout` has arrived.
    fn layout_loaded(&self, doc: DocId, layout: spork_model::LayoutId) -> bool {
        self.connection
            .state()
            .store_of(doc)
            .and_then(|store| store.get(&Slice::Layout { id: layout }))
            .is_some_and(|entry| entry.data.is_some())
    }
}

/// Whether the shell replaces `tool` by Select: the facts say the job cannot use it and they are
/// complete. While the layout data is on its way the generator is unknown and a tool that needs
/// one would look unusable, so the decision waits.
fn must_replace(tool: spork_session::Tool, facts: &Facts, layout_pending: bool) -> bool {
    !layout_pending && !toolbar::available(tool, facts)
}

/// Seconds the "Undo" of a deleted workspace stays (`shell.md` 4.3).
const UNDO_SECONDS: f32 = 10.0;

/// The file of the own keymap in the configuration folder; the settings name it with
/// `{ file }` (`shell.md` 8.2).
pub const KEYMAP_FILE: &str = "keymap.json";

/// Writes `text` through a temporary file, so a crash leaves the old file.
fn write_text(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, path)
}

/// Where the keys that panels handle themselves are kept between two frames.
fn claims_id(ctx: &Context) -> egui::Id {
    // Each window has its own: the keys of one window are not the keys of another.
    egui::Id::unique(("shell-claimed-keys", ctx.viewport_id()))
}

/// A panel calls this while it draws when it handles `key` itself (for example Delete on a
/// selected task). The shortcuts of the next frame leave the key alone, so the panel sees it.
pub fn claim_key(ctx: &Context, key: egui::Key) {
    // The id is made before the lock on the data is taken: the context locks itself for it.
    let id = claims_id(ctx);
    ctx.data_mut(|data| {
        let keys = data.get_temp_mut_or_default::<Vec<egui::Key>>(id);
        if !keys.contains(&key) {
            keys.push(key);
        }
    });
}

/// A panel calls this while it draws when it takes every key press (a field that records a
/// shortcut). The shortcuts of the next frame leave all keys alone.
pub fn claim_all_keys(ctx: &Context) {
    let id = claims_all_id(ctx);
    ctx.data_mut(|data| data.insert_temp(id, true));
}

fn claims_all_id(ctx: &Context) -> egui::Id {
    egui::Id::unique(("shell-claimed-all-keys", ctx.viewport_id()))
}

/// Whether a panel took every key in the frame before.
fn take_claim_all(ctx: &Context) -> bool {
    let id = claims_all_id(ctx);
    ctx.data_mut(|data| data.remove_temp::<bool>(id))
        .unwrap_or(false)
}

/// The keys the panels claimed in the frame before; the claims start over every frame.
fn take_claims(ctx: &Context) -> Vec<egui::Key> {
    let id = claims_id(ctx);
    ctx.data_mut(|data| data.remove_temp::<Vec<egui::Key>>(id))
        .unwrap_or_default()
}

/// The text of a failed request.
#[must_use]
pub fn error_text(texts: &Texts, error: &spork_session::RpcError) -> String {
    let key = format!("session-error-{}", error.code);
    if texts.has(&key) {
        texts.get(&key)
    } else {
        error.message.clone()
    }
}

/// The details of a failed request: the files a package lacks and `path`, if known.
fn error_details(error: &spork_session::RpcError, path: Option<&str>) -> toasts::Details {
    let mut paths: Vec<String> = path.map(str::to_owned).into_iter().collect();
    if let Some(missing) = &error.missing {
        paths.extend(missing.0.iter().cloned());
    }
    toasts::Details {
        code: error.code.clone(),
        message: error.message.clone(),
        paths,
    }
}

/// The Fluent key of a task kind. Both languages have the same keys (the parity test of
/// `spork-i18n` checks it), so the loaded texts decide.
#[must_use]
pub fn task_kind_key(texts: &Texts, kind: &str) -> String {
    let key = format!("task-kind-{}", kind.replace('_', "-"));
    if texts.has(&key) {
        key
    } else {
        "task-kind-other".to_owned()
    }
}

/// The frame of a row: a fill and the horizontal margin.
pub fn bar(fill: Color32) -> Frame {
    Frame::new()
        .fill(fill)
        .inner_margin(Margin::symmetric(space::S2 as i8, 0))
}

/// What drawing the frame found out.
#[derive(Debug, Default)]
struct Drawn {
    /// The areas on the screen, for `F6`.
    areas: Areas,
    /// What the menus of the docks asked for.
    actions: Vec<DockAction>,
    /// The dock changed its layout only to fit the window: no change of the user.
    fitted: Option<(u64, u64)>,
}

impl Shell {
    fn tour_ui(&mut self, ctx: &Context, t: &Tokens, asking: bool) {
        if let Some(mut tour) = self.onboarding.tour.take()
            && tour.show(ctx, &self.texts, t, asking)
        {
            self.onboarding.tour = Some(tour);
        }
    }
}

/// Draws the panels around the work area in the order of `shell.md` 2.1: the rows on top, the
/// status bar, the tool bar, and the dock of the workspace in the rest. In focus mode only the
/// main panel of the workspace is drawn in the rest, and the tool options are left out.
fn draw(
    ui: &mut Ui,
    env: &Env<'_>,
    out: &mut Vec<Out>,
    options: &mut OptionsHost,
    workspace: Option<&mut Workspace>,
    work: &mut dyn FnMut(&mut Ui, &Tokens),
) -> Drawn {
    let t = env.t;
    let mut drawn = Drawn::default();
    let areas = &mut drawn.areas;
    let landmark = |ui: &mut Ui, area: Area| areas::landmark(ui, area, env.texts, t);
    // With the menu bar of the system there is no title row (`shell.md` 2.3).
    if !env.native_menu {
        egui::Panel::top("shell-title")
            .exact_size(chrome::HEADER)
            .resizable(false)
            .frame(bar(t.surface_1))
            .show(ui, |ui| {
                areas.push(landmark(ui, Area::Title));
                titlebar::show(ui, env, out);
            });
    }
    egui::Panel::top("shell-documents")
        .exact_size(chrome::DOC_ROW)
        .resizable(false)
        .frame(bar(t.surface_1))
        .show(ui, |ui| {
            areas.push(landmark(ui, Area::Documents));
            rows::documents(ui, env, out);
        });
    egui::Panel::top("shell-workspaces")
        .exact_size(chrome::WORKSPACE_ROW)
        .resizable(false)
        .frame(bar(t.surface_1))
        .show(ui, |ui| {
            areas.push(landmark(ui, Area::Workspaces));
            rows::workspaces(ui, env, out);
        });
    let tool_options = workspace.as_ref().is_none_or(|w| w.tool_options) && !env.focus_mode;
    if tool_options {
        egui::Panel::top("shell-tool-options")
            .exact_size(chrome::TOOL_OPTIONS)
            .resizable(false)
            .frame(bar(t.surface_2))
            .show(ui, |ui| {
                areas.push(landmark(ui, Area::ToolOptions));
                toolbar::options(ui, env, options, out);
            });
    }
    egui::Panel::bottom("shell-status")
        .exact_size(chrome::STATUS)
        .resizable(false)
        .frame(bar(t.surface_1))
        .show(ui, |ui| {
            areas.push(landmark(ui, Area::Status));
            statusbar::show(ui, env, out);
        });
    egui::Panel::left("shell-toolbar")
        .exact_size(chrome::TOOLBAR)
        .resizable(false)
        .frame(
            Frame::new()
                .fill(t.surface_1)
                .inner_margin(Margin::symmetric(4, space::S2 as i8)),
        )
        .show(ui, |ui| {
            areas.push(landmark(ui, Area::Toolbar));
            toolbar::show(ui, env, out);
        });
    if let Some(doc) = env.active
        && !env.bars.is_empty()
    {
        egui::Panel::top("shell-hints")
            .resizable(false)
            .frame(bar(t.surface_2))
            .show(ui, |ui| hints::show(ui, env, doc, env.bars, out));
    }
    let (actions, fitted) = (&mut drawn.actions, &mut drawn.fitted);
    let page = env
        .page
        .and_then(|id| env.pages.iter().find(|p| p.id == id));
    egui::CentralPanel::default()
        .frame(Frame::new().fill(t.surface_0))
        .show(ui, |ui| match workspace {
            _ if env.first_run && page.is_none() && env.workspace == workspaces::START => {
                areas.push(landmark(ui, Area::Main));
                crate::shell::first_run::show(ui, env, out);
            }
            _ if page.is_some() => {
                areas.push(landmark(ui, Area::Main));
                if let Some(page) = page {
                    open_pages::show(ui, env, page, env.page_fresh, out);
                }
            }
            Some(workspace) if !env.focus_mode => {
                let shown = dock::show(ui, workspace, env, true, work, out);
                areas.extend(shown.leaves.iter().map(|leaf| Found {
                    area: leaf.zone.into(),
                    rect: leaf.rect,
                    focus: leaf.focus,
                }));
                *actions = shown.actions;
                *fitted = shown.fitted;
            }
            Some(workspace) => {
                areas.push(landmark(ui, Area::Main));
                dock::body(ui, env, workspace.main, work, out);
            }
            None => {
                areas.push(landmark(ui, Area::Main));
                work(ui, t);
            }
        });
    drawn
}

mod assets;
mod automation;
mod backup;
mod caches;
mod command_ops;
mod data;
mod diagnostics;
mod export;
mod files;
mod fold;
mod library;
mod links;
mod marks;
mod new_layout;
mod onboarding;
mod open_tabs;
mod opening;
mod other_windows;
mod pack;
mod recovery;
mod registration;
mod split;
mod suggestions;
mod templates;
pub use onboarding::Onboarding;
pub use other_windows::Plan;
#[cfg(test)]
mod access_tests;
#[cfg(test)]
mod automation_live_tests;
#[cfg(test)]
mod automation_tests;
#[cfg(test)]
mod canvas_tests;
#[cfg(test)]
mod card_tests;
#[cfg(test)]
mod command_ops_tests;
#[cfg(test)]
mod confirm_tests;
#[cfg(test)]
mod core_panel_tests;
#[cfg(test)]
mod dimension_tests;
#[cfg(test)]
mod dock_tests;
#[cfg(test)]
mod drop_tests;
#[cfg(test)]
mod feature_reachability_tests;
#[cfg(test)]
mod files_tests;
#[cfg(test)]
mod fold_3d_tests;
#[cfg(test)]
mod fold_editor_tests;
#[cfg(test)]
mod gallery_tests;
#[cfg(test)]
mod gang_tests;
#[cfg(test)]
mod gesture_tests;
#[cfg(test)]
mod history_panel_tests;
#[cfg(test)]
mod inspector_panel_tests;
#[cfg(test)]
mod issues_panel_tests;
#[cfg(test)]
mod library_panel_tests;
#[cfg(test)]
mod mark_inspector_tests;
#[cfg(test)]
mod marks_panel_tests;
#[cfg(test)]
mod menu_tests;
#[cfg(test)]
mod opening_tests;
#[cfg(test)]
mod output_panel_tests;
#[cfg(test)]
mod pages_panel_tests;
#[cfg(test)]
mod panel_cross_tests;
#[cfg(test)]
mod preview_panel_tests;
#[cfg(test)]
mod quickstart_panel_tests;
#[cfg(test)]
mod read_only_tests;
#[cfg(test)]
mod registration_panel_tests;
#[cfg(test)]
mod separations_tests;
#[cfg(test)]
mod settings_tests;
#[cfg(test)]
mod signature_plan_tests;
#[cfg(test)]
mod state_tests;
#[cfg(test)]
mod stats_panel_tests;
#[cfg(test)]
mod strip_panel_tests;
#[cfg(test)]
mod structure_panel_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod variable_data_tests;
#[cfg(test)]
mod window_tests;
#[cfg(test)]
mod workspace_tests;
