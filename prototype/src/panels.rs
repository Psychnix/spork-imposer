// SPDX-License-Identifier: GPL-3.0-or-later

//! Panel identities, the dock layouts of the seven workspaces and the tab viewer.
//!
//! The stable ids of `shell.md` 3.2 (`PanelId`, snake case) are published in the accessibility
//! tree as `panel-<id>`; the titles come from the panel specs.

use egui::{Id, Role, Sense, Ui, WidgetInfo};
use egui_dock::{DockState, NodeIndex, TabViewer};

use crate::model::{Region, Workspace};
use crate::state::State;
use crate::texts;
use crate::{canvas, domain, impose, inspector, output, pages, start};

/// Every panel of the prototype.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PanelId {
    /// Recent files (`recent`).
    Recent,
    /// Drop area (`drop_area`).
    DropZone,
    /// Quick start (`quickstart`).
    QuickStart,
    /// Library with template gallery, marks and mark sets (`library`).
    Library,
    /// Example jobs (`examples`).
    Examples,
    /// News (`news`).
    News,
    /// Sources (`sources`).
    Sources,
    /// Page grid (`pages`).
    PageGrid,
    /// Page preview (`page_preview`).
    PagePreview,
    /// Compact page list (`pages`).
    PageList,
    /// Inspector (`inspector`).
    Inspector,
    /// Check messages (`issues`).
    Checks,
    /// History (`history`).
    History,
    /// Layout suggestions (`suggestions`).
    Suggestions,
    /// Structure tree (`structure`).
    Structure,
    /// Canvas (`canvas`).
    Canvas,
    /// Sheet strip (`sheet_strip`).
    SheetBar,
    /// Tasks (`tasks`).
    Tasks,
    /// Marks list (`marks`).
    MarkList,
    /// Variable data (`variable_data`).
    VariableData,
    /// Fold scheme editor (`fold_editor`).
    FoldEditor,
    /// Fold scheme catalogue (`fold_editor`, view "catalogue").
    FoldCatalog,
    /// 3D fold preview (`fold_3d`).
    Fold3d,
    /// Signature plan (`signature_plan`).
    SignaturePlan,
    /// Creep table (`creep`).
    Creep,
    /// Output preview (`output_preview`).
    OutputPreview,
    /// Output settings (`output`).
    OutputPanel,
    /// Cut plan (`cut_plan`).
    CutPlan,
    /// Statistics and cost (`stats`).
    Stats,
    /// Hotfolder list (`hotfolders`).
    Hotfolders,
    /// Rule editor (`rule_editor`).
    RuleEditor,
    /// Queue (`queue`).
    Queue,
    /// Log (`log`).
    Log,
    /// CLI command generator (`cli_generator`).
    CliGenerator,
}

impl PanelId {
    /// All panels (the list of `window.panel`).
    pub const ALL: [Self; 33] = [
        Self::Inspector,
        Self::Checks,
        Self::History,
        Self::Suggestions,
        Self::Structure,
        Self::PageList,
        Self::SheetBar,
        Self::Tasks,
        Self::Canvas,
        Self::Sources,
        Self::PageGrid,
        Self::PagePreview,
        Self::Library,
        Self::MarkList,
        Self::VariableData,
        Self::FoldEditor,
        Self::FoldCatalog,
        Self::Fold3d,
        Self::SignaturePlan,
        Self::Creep,
        Self::OutputPreview,
        Self::OutputPanel,
        Self::CutPlan,
        Self::Stats,
        Self::Hotfolders,
        Self::RuleEditor,
        Self::Queue,
        Self::Log,
        Self::CliGenerator,
        Self::Recent,
        Self::QuickStart,
        Self::Examples,
        Self::News,
    ];

    /// The stable id of `shell.md` 3.2 (snake case).
    #[must_use]
    pub fn spec_id(self) -> &'static str {
        match self {
            Self::Recent => "recent",
            Self::DropZone => "drop_area",
            Self::QuickStart => "quickstart",
            Self::Library => "library",
            Self::Examples => "examples",
            Self::News => "news",
            Self::Sources => "sources",
            Self::PageGrid | Self::PageList => "pages",
            Self::PagePreview => "page_preview",
            Self::Inspector => "inspector",
            Self::Checks => "issues",
            Self::History => "history",
            Self::Suggestions => "suggestions",
            Self::Structure => "structure",
            Self::Canvas => "canvas",
            Self::SheetBar => "sheet_strip",
            Self::Tasks => "tasks",
            Self::MarkList => "marks",
            Self::VariableData => "variable_data",
            Self::FoldEditor | Self::FoldCatalog => "fold_editor",
            Self::Fold3d => "fold_3d",
            Self::SignaturePlan => "signature_plan",
            Self::Creep => "creep",
            Self::OutputPreview => "output_preview",
            Self::OutputPanel => "output",
            Self::CutPlan => "cut_plan",
            Self::Stats => "stats",
            Self::Hotfolders => "hotfolders",
            Self::RuleEditor => "rule_editor",
            Self::Queue => "queue",
            Self::Log => "log",
            Self::CliGenerator => "cli_generator",
        }
    }

    /// Value of the accessibility author id: `panel-<id>` (catalogue and list instances add a
    /// suffix so that every node stays unique).
    #[must_use]
    pub fn author_id(self) -> String {
        match self {
            Self::FoldCatalog => "panel-fold_editor-catalog".to_owned(),
            Self::PageList => "panel-pages-compact".to_owned(),
            other => format!("panel-{}", other.spec_id()),
        }
    }

    /// Keyboard region the panel belongs to in a workspace.
    #[must_use]
    pub fn region(self, ws: Workspace) -> Region {
        match self {
            Self::Recent
            | Self::Sources
            | Self::PageList
            | Self::Structure
            | Self::MarkList
            | Self::FoldCatalog
            | Self::Hotfolders => Region::LeftDock,
            Self::Library => {
                if ws == Workspace::Start {
                    Region::RightDock
                } else {
                    Region::LeftDock
                }
            }
            Self::SheetBar => {
                if ws == Workspace::Output {
                    Region::LeftDock
                } else {
                    Region::BottomDock
                }
            }
            Self::DropZone
            | Self::QuickStart
            | Self::PageGrid
            | Self::Canvas
            | Self::OutputPreview
            | Self::FoldEditor
            | Self::SignaturePlan
            | Self::Creep
            | Self::Queue
            | Self::Log => Region::Canvas,
            Self::Inspector
            | Self::Checks
            | Self::History
            | Self::Suggestions
            | Self::OutputPanel
            | Self::Examples
            | Self::News
            | Self::VariableData
            | Self::Fold3d
            | Self::RuleEditor => Region::RightDock,
            Self::PagePreview
            | Self::Tasks
            | Self::CutPlan
            | Self::Stats
            | Self::CliGenerator => Region::BottomDock,
        }
    }

    /// The workspaces whose default layout shows the panel (first entry is the home).
    #[must_use]
    pub fn workspaces(self) -> &'static [Workspace] {
        use Workspace::{Automation, Folds, Impose, Marks, Output, Pages, Start};
        match self {
            Self::Recent | Self::DropZone | Self::QuickStart | Self::Examples | Self::News => {
                &[Start]
            }
            Self::Library => &[Start, Marks],
            Self::Sources | Self::PageGrid | Self::PagePreview => &[Pages],
            Self::Inspector | Self::Checks => &[Impose, Pages, Marks],
            Self::History | Self::Suggestions | Self::Structure | Self::PageList => &[Impose],
            Self::Canvas => &[Impose, Marks],
            Self::SheetBar => &[Impose, Marks, Output],
            Self::Tasks => &[Impose, Output],
            Self::MarkList | Self::VariableData => &[Marks],
            Self::FoldEditor
            | Self::FoldCatalog
            | Self::Fold3d
            | Self::SignaturePlan
            | Self::Creep => &[Folds],
            Self::OutputPreview | Self::OutputPanel | Self::CutPlan | Self::Stats => &[Output],
            Self::Hotfolders
            | Self::RuleEditor
            | Self::Queue
            | Self::Log
            | Self::CliGenerator => &[Automation],
        }
    }

    /// The workspace that shows the panel: the current one when it does, else the first.
    #[must_use]
    pub fn home(self, current: Workspace) -> Workspace {
        let list = self.workspaces();
        if list.contains(&current) {
            current
        } else {
            list[0]
        }
    }
}

/// The main panel of a workspace (what remains in focus mode).
#[must_use]
pub fn main_panel(ws: Workspace) -> PanelId {
    match ws {
        Workspace::Start => PanelId::DropZone,
        Workspace::Pages => PanelId::PageGrid,
        Workspace::Impose | Workspace::Marks => PanelId::Canvas,
        Workspace::Folds => PanelId::FoldEditor,
        Workspace::Output => PanelId::OutputPreview,
        Workspace::Automation => PanelId::Queue,
    }
}

/// The default dock layout of a workspace (`panels-core.md` 12, `panels-domain.md` 15,
/// `hotfolder.md` 12).
///
/// `fraction`: for a split below or to the right the existing node keeps this share; for a
/// split to the left the new (left) node gets it. Sizes are the starting values at 1440 × 900.
#[must_use]
pub fn layout(ws: Workspace) -> DockState<PanelId> {
    use PanelId::{
        Canvas, Checks, CliGenerator, Creep, CutPlan, DropZone, Examples, FoldCatalog, FoldEditor,
        Fold3d, History, Hotfolders, Inspector, Library, Log, MarkList, News, OutputPanel,
        OutputPreview, PageGrid, PageList, PagePreview, QuickStart, Queue, Recent, RuleEditor,
        SheetBar, SignaturePlan, Sources, Stats, Structure, Suggestions, Tasks, VariableData,
    };
    match ws {
        Workspace::Start => {
            let mut dock = DockState::new(vec![DropZone]);
            let tree = dock.main_surface_mut();
            tree.split_below(NodeIndex::root(), 0.26, vec![QuickStart]);
            let [old, _] = tree.split_left(NodeIndex::root(), 0.214, vec![Recent]);
            let [_, right] = tree.split_right(old, 0.673, vec![Library]);
            let [_, lower] = tree.split_below(right, 0.5, vec![Examples]);
            tree.split_below(lower, 0.5, vec![News]);
            dock
        }
        Workspace::Pages => {
            let mut dock = DockState::new(vec![PageGrid]);
            let tree = dock.main_surface_mut();
            let [old, _] = tree.split_below(NodeIndex::root(), 0.70, vec![PagePreview]);
            let [old, _] = tree.split_left(old, 0.214, vec![Sources]);
            let [_, right] = tree.split_right(old, 0.69, vec![Inspector]);
            tree.split_below(right, 0.6, vec![Checks]);
            dock
        }
        Workspace::Impose => {
            let mut dock = DockState::new(vec![Canvas]);
            let tree = dock.main_surface_mut();
            let [old, _] = tree.split_below(NodeIndex::root(), 0.77, vec![SheetBar, Tasks]);
            let [old, _] = tree.split_left(old, 0.20, vec![PageList, Structure]);
            let [_, right] = tree.split_right(old, 0.696, vec![Inspector]);
            tree.split_below(right, 0.6, vec![Checks, History, Suggestions]);
            dock
        }
        Workspace::Marks => {
            let mut dock = DockState::new(vec![Canvas]);
            let tree = dock.main_surface_mut();
            let [old, _] = tree.split_below(NodeIndex::root(), 0.95, vec![SheetBar]);
            let [old, left] = tree.split_left(old, 0.22, vec![MarkList]);
            tree.split_below(left, 0.6, vec![Library]);
            tree.split_right(old, 0.69, vec![Inspector, VariableData]);
            dock
        }
        Workspace::Folds => {
            let mut dock = DockState::new(vec![FoldEditor]);
            let tree = dock.main_surface_mut();
            let [old, _] = tree.split_left(NodeIndex::root(), 0.22, vec![FoldCatalog]);
            let [old, _] = tree.split_right(old, 0.64, vec![Fold3d]);
            tree.split_below(old, 0.55, vec![SignaturePlan, Creep]);
            dock
        }
        Workspace::Output => {
            let mut dock = DockState::new(vec![OutputPreview]);
            let tree = dock.main_surface_mut();
            let [old, _] = tree.split_below(NodeIndex::root(), 0.70, vec![CutPlan, Stats, Tasks]);
            let [old, _] = tree.split_left(old, 0.18, vec![SheetBar]);
            tree.split_right(old, 0.62, vec![OutputPanel]);
            dock
        }
        Workspace::Automation => {
            let mut dock = DockState::new(vec![Queue, Log]);
            let tree = dock.main_surface_mut();
            let [old, _] = tree.split_below(NodeIndex::root(), 0.95, vec![CliGenerator]);
            let [old, _] = tree.split_left(old, 0.22, vec![Hotfolders]);
            tree.split_right(old, 0.62, vec![RuleEditor]);
            dock
        }
    }
}

/// The tab viewer: draws a panel and registers its keyboard region.
#[derive(Debug)]
pub struct Viewer<'a> {
    /// State shared by all panels.
    pub st: &'a mut State,
}

impl TabViewer for Viewer<'_> {
    type Tab = PanelId;

    fn id(&mut self, tab: &mut PanelId) -> Id {
        Id::unique(("panel", *tab))
    }

    fn title(&mut self, tab: &mut PanelId) -> egui::WidgetText {
        texts::panel_title(*tab).into()
    }

    fn is_closeable(&self, _tab: &PanelId) -> bool {
        false
    }

    fn scroll_bars(&self, _tab: &PanelId) -> [bool; 2] {
        [false, false]
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut PanelId) {
        let title = texts::panel_title(*tab);
        // The panel's title is its accessible name, its stable id the author id.
        let author = tab.author_id();
        ui.ctx().accesskit_node_builder(ui.unique_id(), |n| {
            n.set_role(Role::Group);
            n.set_label(title);
            n.set_author_id(author);
        });
        let region = tab.region(self.st.workspace);
        if *tab != PanelId::Canvas && !self.st.regions_now.iter().any(|(r, _)| *r == region) {
            let id = Id::unique(("landmark", region));
            let response = ui.interact(ui.max_rect(), id, Sense::focusable_noninteractive());
            response.widget_info(|| {
                WidgetInfo::labeled(Role::Region, true, texts::region_name(region))
            });
            self.st.regions_now.push((region, id));
        }
        let st = &mut *self.st;
        match tab {
            PanelId::Recent => start::recent(ui, st),
            PanelId::DropZone => start::drop_zone(ui, st),
            PanelId::QuickStart => start::quick_start(ui, st),
            PanelId::Library => domain::library(ui, st),
            PanelId::Examples => domain::examples(ui, st),
            PanelId::News => domain::news(ui, st),
            PanelId::Sources => pages::sources(ui, st),
            PanelId::PageGrid => pages::grid(ui, st),
            PanelId::Inspector => inspector::show(ui, st),
            PanelId::Checks => impose::checks(ui, st),
            PanelId::History => domain::history(ui, st),
            PanelId::Suggestions => domain::suggestions(ui, st),
            PanelId::PagePreview => pages::preview(ui, st),
            PanelId::PageList => pages::list(ui, st),
            PanelId::Structure => impose::structure(ui, st),
            PanelId::Canvas => canvas::show(ui, st),
            PanelId::SheetBar => impose::sheet_bar(ui, st),
            PanelId::Tasks => impose::tasks(ui, st),
            PanelId::MarkList => domain::mark_list(ui, st),
            PanelId::VariableData => domain::variable_data(ui, st),
            PanelId::FoldEditor => domain::fold_editor(ui, st),
            PanelId::FoldCatalog => domain::fold_catalog(ui, st),
            PanelId::Fold3d => domain::fold_3d(ui, st),
            PanelId::SignaturePlan => domain::signature_plan(ui, st),
            PanelId::Creep => domain::creep(ui, st),
            PanelId::OutputPreview => output::preview(ui, st),
            PanelId::OutputPanel => output::panel(ui, st),
            PanelId::CutPlan => domain::cut_plan(ui, st),
            PanelId::Stats => domain::stats(ui, st),
            PanelId::Hotfolders => domain::hotfolders(ui, st),
            PanelId::RuleEditor => domain::rule_editor(ui, st),
            PanelId::Queue => domain::queue(ui, st),
            PanelId::Log => domain::log(ui, st),
            PanelId::CliGenerator => domain::cli_generator(ui, st),
        }
    }
}
