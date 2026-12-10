// SPDX-License-Identifier: GPL-3.0-or-later

//! Panel identities, the dock layouts of the workspaces and the tab viewer.

use egui::{Id, Role, Sense, Ui, WidgetInfo};
use egui_dock::{DockState, NodeIndex, TabViewer};

use crate::model::{Region, Workspace};
use crate::state::State;
use crate::texts;
use crate::{canvas, impose, inspector, output, pages, start};

/// Every panel of the prototype.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PanelId {
    /// Recent files (start).
    Recent,
    /// Drop zone (start).
    DropZone,
    /// Quick start (start).
    QuickStart,
    /// Sources (pages).
    Sources,
    /// Page grid (pages).
    PageGrid,
    /// Inspector.
    Inspector,
    /// Checks.
    Checks,
    /// Page preview (pages).
    PagePreview,
    /// Compact page list (imposition).
    PageList,
    /// Structure tree (imposition).
    Structure,
    /// Canvas (imposition).
    Canvas,
    /// Sheet bar (imposition).
    SheetBar,
    /// Tasks.
    Tasks,
    /// Output preview.
    OutputPreview,
    /// Output settings.
    OutputPanel,
}

impl PanelId {
    /// Panels offered in the palette.
    pub const ALL: [Self; 14] = [
        Self::Inspector,
        Self::Checks,
        Self::Structure,
        Self::PageList,
        Self::SheetBar,
        Self::Tasks,
        Self::Canvas,
        Self::Sources,
        Self::PageGrid,
        Self::PagePreview,
        Self::OutputPreview,
        Self::OutputPanel,
        Self::Recent,
        Self::QuickStart,
    ];

    /// Keyboard region the panel belongs to.
    #[must_use]
    pub fn region(self) -> Region {
        match self {
            Self::Recent | Self::Sources | Self::PageList | Self::Structure => Region::LeftDock,
            Self::DropZone
            | Self::QuickStart
            | Self::PageGrid
            | Self::Canvas
            | Self::OutputPreview => Region::Canvas,
            Self::Inspector | Self::Checks | Self::OutputPanel => Region::RightDock,
            Self::PagePreview | Self::SheetBar | Self::Tasks => Region::BottomDock,
        }
    }

    /// The workspace that shows the panel.
    #[must_use]
    pub fn home(self, current: Workspace) -> Workspace {
        match self {
            Self::Recent | Self::DropZone | Self::QuickStart => Workspace::Start,
            Self::Sources | Self::PageGrid | Self::PagePreview => Workspace::Pages,
            Self::PageList | Self::Structure | Self::Canvas | Self::SheetBar => Workspace::Impose,
            Self::OutputPreview | Self::OutputPanel => Workspace::Output,
            Self::Inspector | Self::Checks | Self::Tasks => {
                if matches!(current, Workspace::Pages | Workspace::Impose)
                    || (self == Self::Tasks && current == Workspace::Output)
                {
                    current
                } else {
                    Workspace::Impose
                }
            }
        }
    }
}

/// The dock layout of a workspace (`None` for the empty-state workspaces).
#[must_use]
pub fn layout(ws: Workspace) -> Option<DockState<PanelId>> {
    use PanelId::{
        Canvas, Checks, DropZone, Inspector, OutputPanel, OutputPreview, PageGrid, PageList,
        PagePreview, QuickStart, Recent, SheetBar, Sources, Structure, Tasks,
    };
    // `fraction`: for a split below or to the right the existing node keeps this share; for a
    // split to the left the new (left) node gets it.
    let state = match ws {
        Workspace::Start => {
            let mut dock = DockState::new(vec![DropZone]);
            let tree = dock.main_surface_mut();
            let [old, _] = tree.split_left(NodeIndex::root(), 0.19, vec![Recent]);
            tree.split_below(old, 0.26, vec![QuickStart]);
            dock
        }
        Workspace::Pages => {
            let mut dock = DockState::new(vec![PageGrid]);
            let tree = dock.main_surface_mut();
            let [old, _] = tree.split_below(NodeIndex::root(), 0.76, vec![PagePreview]);
            let [old, _] = tree.split_left(old, 0.19, vec![Sources]);
            let [_, right] = tree.split_right(old, 0.72, vec![Inspector]);
            tree.split_below(right, 0.74, vec![Checks]);
            dock
        }
        Workspace::Impose => {
            let mut dock = DockState::new(vec![Canvas]);
            let tree = dock.main_surface_mut();
            let [old, _] = tree.split_below(NodeIndex::root(), 0.80, vec![SheetBar, Tasks]);
            let [old, _] = tree.split_left(old, 0.18, vec![PageList, Structure]);
            let [_, right] = tree.split_right(old, 0.72, vec![Inspector]);
            tree.split_below(right, 0.76, vec![Checks]);
            dock
        }
        Workspace::Output => {
            let mut dock = DockState::new(vec![OutputPreview]);
            let tree = dock.main_surface_mut();
            let [old, _] = tree.split_below(NodeIndex::root(), 0.86, vec![Tasks]);
            tree.split_right(old, 0.7, vec![OutputPanel]);
            dock
        }
        Workspace::Marks | Workspace::Folds | Workspace::Automation => return None,
    };
    Some(state)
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
        // The panel's title is its accessible name.
        ui.ctx().accesskit_node_builder(ui.unique_id(), |n| {
            n.set_role(Role::Group);
            n.set_label(title);
        });
        let region = tab.region();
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
            PanelId::Sources => pages::sources(ui, st),
            PanelId::PageGrid => pages::grid(ui, st),
            PanelId::Inspector => inspector::show(ui, st),
            PanelId::Checks => impose::checks(ui, st),
            PanelId::PagePreview => pages::preview(ui, st),
            PanelId::PageList => pages::list(ui, st),
            PanelId::Structure => impose::structure(ui, st),
            PanelId::Canvas => canvas::show(ui, st),
            PanelId::SheetBar => impose::sheet_bar(ui, st),
            PanelId::Tasks => impose::tasks(ui, st),
            PanelId::OutputPreview => output::preview(ui, st),
            PanelId::OutputPanel => output::panel(ui, st),
        }
    }
}
