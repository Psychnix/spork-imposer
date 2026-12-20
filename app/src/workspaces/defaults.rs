// SPDX-License-Identifier: GPL-3.0-or-later

//! The seven standard workspaces (spec `shell.md` 4.2; contents `panels-core.md` 12,
//! `panels-domain.md` 15, `hotfolder.md` 12). They are compiled in: a file with the id of a
//! standard workspace is a change of the user, without one this layout holds.
//!
//! The sizes are those of the specs at 1440 x 900 pixels (the work area is about 1400 x 740), as
//! shares of the area the dock splits.

use egui_dock::{DockState, NodeIndex};

use super::model::Workspace;
use crate::panels::PanelId::{self, *};

/// The width of the work area at 1440 x 900 pixels, the sizes of the specs are shares of it.
const WIDTH: f32 = 1400.0;
/// Its height.
const HEIGHT: f32 = 740.0;

/// Builds a layout by putting docks around the main surface. Every dock is split off the root, so
/// the one made last spans the whole side; the bottom dock is made first and stays under the
/// main surface.
struct Builder {
    dock: DockState<PanelId>,
    width: f32,
    height: f32,
}

impl Builder {
    fn new(main: Vec<PanelId>) -> Self {
        Self {
            dock: DockState::new(main),
            width: WIDTH,
            height: HEIGHT,
        }
    }

    fn left(&mut self, width: f32, tabs: Vec<PanelId>) -> NodeIndex {
        let share = width / self.width;
        self.width -= width;
        let [_, new] = self
            .dock
            .main_surface_mut()
            .split_left(NodeIndex::root(), share, tabs);
        new
    }

    fn right(&mut self, width: f32, tabs: Vec<PanelId>) -> NodeIndex {
        let share = 1.0 - width / self.width;
        self.width -= width;
        let [_, new] = self
            .dock
            .main_surface_mut()
            .split_right(NodeIndex::root(), share, tabs);
        new
    }

    fn bottom(&mut self, height: f32, tabs: Vec<PanelId>) -> NodeIndex {
        let share = 1.0 - height / self.height;
        self.height -= height;
        let [_, new] = self
            .dock
            .main_surface_mut()
            .split_below(NodeIndex::root(), share, tabs);
        new
    }

    /// Splits `node` into two groups one above the other; the upper one keeps `share` of it.
    fn below(&mut self, node: NodeIndex, share: f32, tabs: Vec<PanelId>) {
        self.dock.main_surface_mut().split_below(node, share, tabs);
    }

    /// Folds the group that holds `panel` up to its tab bar.
    fn collapse(&mut self, panel: PanelId) {
        let tree = self.dock.main_surface_mut();
        if let Some((node, _)) = tree.find_tab(&panel) {
            tree[node].set_collapsed(true);
        }
    }

    fn finish(self, id: &str, main: PanelId) -> Workspace {
        Workspace {
            id: id.to_owned(),
            name: None,
            builtin: true,
            main,
            default_dock: self.dock.clone(),
            dock: self.dock,
            windows: Vec::new(),
            tool_options: true,
        }
    }
}

/// The standard workspace with this id.
#[must_use]
pub fn workspace(id: &str) -> Option<Workspace> {
    Some(match id {
        "start" => {
            let mut b = Builder::new(vec![DropArea]);
            b.right(360.0, vec![Library, Examples, News]);
            b.left(300.0, vec![Recent]);
            b.finish(id, DropArea)
        }
        "pages" => {
            let mut b = Builder::new(vec![Pages]);
            b.bottom(220.0, vec![PagePreview]);
            let right = b.right(340.0, vec![Inspector]);
            b.below(right, 0.6, vec![Issues]);
            b.left(300.0, vec![Sources]);
            b.finish(id, Pages)
        }
        "impose" => {
            let mut b = Builder::new(vec![Canvas]);
            b.bottom(170.0, vec![SheetStrip, Tasks]);
            let right = b.right(340.0, vec![Inspector]);
            b.below(right, 0.6, vec![Issues, History, Suggestions]);
            b.left(280.0, vec![Pages, Structure]);
            b.finish(id, Canvas)
        }
        "marks" => {
            let mut b = Builder::new(vec![Canvas]);
            b.bottom(190.0, vec![SheetStrip, VariableData]);
            b.right(336.0, vec![Inspector, Library]);
            b.left(308.0, vec![Marks]);
            b.collapse(SheetStrip);
            b.finish(id, Canvas)
        }
        "folding" => {
            let mut b = Builder::new(vec![FoldEditor]);
            b.bottom(280.0, vec![SignaturePlan, Creep]);
            b.right(420.0, vec![Fold3d]);
            b.finish(id, FoldEditor)
        }
        "output" => {
            let mut b = Builder::new(vec![OutputPreview]);
            b.bottom(207.0, vec![CutPlan, Stats, Tasks]);
            b.right(420.0, vec![Output]);
            b.left(224.0, vec![SheetStrip]);
            b.finish(id, OutputPreview)
        }
        "automation" => {
            let mut b = Builder::new(vec![Queue, Log]);
            b.bottom(160.0, vec![CliGenerator]);
            b.right(380.0, vec![RuleEditor]);
            b.left(280.0, vec![Hotfolders]);
            b.collapse(CliGenerator);
            b.finish(id, Queue)
        }
        _ => return None,
    })
}

/// Below this width of the window the left dock of "Ausschießen" starts folded, so the sheet
/// keeps its room (`panels-core.md` 12.3).
pub const NARROW: f32 = 1280.0;

/// Fits a standard workspace that is shown for the first time to a window `width` points wide:
/// in "Ausschießen" below [`NARROW`] the group of the left dock is folded up to its tab bar. A
/// layout the user changed stays as it is.
pub fn start_in(workspace: &mut Workspace, width: f32) {
    if workspace.id != "impose" || !workspace.builtin || width >= NARROW || !workspace.untouched() {
        return;
    }
    let tree = workspace.dock.main_surface_mut();
    if let Some((node, _)) = tree.find_tab(&Structure) {
        tree[node].set_collapsed(true);
    }
}

/// The layout of a window of a document that has no other panel yet (`shell.md` 10): the
/// canvas alone. Not one of the workspaces of the row, and never written to a file.
#[must_use]
pub fn canvas_only(id: &str) -> Workspace {
    Builder::new(vec![Canvas]).finish(id, Canvas)
}

/// All standard workspaces in the order of their keys.
#[must_use]
pub fn all() -> Vec<Workspace> {
    super::STANDARD
        .iter()
        .filter_map(|w| workspace(w.id))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    /// Whether the group holding the structure panel is folded.
    fn left_folded(workspace: &mut Workspace) -> bool {
        let tree = workspace.dock.main_surface_mut();
        let (node, _) = tree.find_tab(&Structure).unwrap();
        tree[node].is_collapsed()
    }

    #[test]
    fn the_left_dock_of_impose_starts_folded_below_1280_points() {
        let mut narrow = workspace("impose").unwrap();
        start_in(&mut narrow, NARROW - 1.0);
        assert!(left_folded(&mut narrow));
        for width in [NARROW, 1440.0, 1920.0] {
            let mut wide = workspace("impose").unwrap();
            start_in(&mut wide, width);
            assert!(!left_folded(&mut wide), "{width}");
        }
    }

    #[test]
    fn a_changed_layout_or_another_workspace_is_not_folded() {
        // A layout the user has changed keeps its dock.
        let mut changed = workspace("impose").unwrap();
        changed
            .dock
            .main_surface_mut()
            .retain_tabs(|panel| *panel != Suggestions);
        assert!(!changed.untouched());
        start_in(&mut changed, 1024.0);
        assert!(!left_folded(&mut changed));
        // A copy under another id is not the standard layout of "Ausschießen".
        let mut copy = workspace("impose").unwrap();
        copy.id = "mine".to_owned();
        start_in(&mut copy, 1024.0);
        assert!(!left_folded(&mut copy));
        // The other workspaces start as they are.
        for id in ["start", "pages"] {
            let mut other = workspace(id).unwrap();
            let before = other.fingerprint();
            start_in(&mut other, 1024.0);
            assert_eq!(other.fingerprint(), before, "{id}");
        }
    }

    #[test]
    fn every_standard_workspace_has_a_layout() {
        let all = all();
        assert_eq!(all.len(), super::super::STANDARD.len());
        for (workspace, standard) in all.iter().zip(super::super::STANDARD) {
            assert_eq!(workspace.id, standard.id);
            assert!(workspace.builtin);
            assert!(workspace.name.is_none());
        }
        assert!(workspace("nope").is_none());
    }

    #[test]
    fn a_panel_comes_at_most_once_in_a_layout() {
        for workspace in all() {
            let panels = workspace.open_panels();
            let unique: HashSet<_> = panels.iter().collect();
            assert_eq!(panels.len(), unique.len(), "{}", workspace.id);
        }
    }

    #[test]
    fn the_main_panel_is_in_the_layout() {
        for workspace in all() {
            assert!(
                workspace.open_panels().contains(&workspace.main),
                "{}",
                workspace.id
            );
        }
    }

    #[test]
    fn the_layouts_hold_the_panels_the_specs_name() {
        let panels = |id: &str| workspace(id).unwrap().open_panels();
        for panel in [Recent, DropArea, Library, Examples, News] {
            assert!(panels("start").contains(&panel), "start: {panel:?}");
        }
        for panel in [Sources, Pages, Inspector, Issues, PagePreview] {
            assert!(panels("pages").contains(&panel), "pages: {panel:?}");
        }
        for panel in [
            Pages,
            Structure,
            Canvas,
            Inspector,
            Issues,
            History,
            Suggestions,
            SheetStrip,
            Tasks,
        ] {
            assert!(panels("impose").contains(&panel), "impose: {panel:?}");
        }
        for panel in [Canvas, Marks, Inspector, Library, SheetStrip, VariableData] {
            assert!(panels("marks").contains(&panel), "marks: {panel:?}");
        }
        for panel in [FoldEditor, Fold3d, SignaturePlan, Creep] {
            assert!(panels("folding").contains(&panel), "folding: {panel:?}");
        }
        for panel in [OutputPreview, Output, CutPlan, Stats, Tasks, SheetStrip] {
            assert!(panels("output").contains(&panel), "output: {panel:?}");
        }
        for panel in [Hotfolders, Queue, Log, RuleEditor, CliGenerator] {
            assert!(
                panels("automation").contains(&panel),
                "automation: {panel:?}"
            );
        }
        // `separations` only comes with the separation worker (`panels-domain.md` 15.3).
        assert!(!panels("output").contains(&Separations));
    }

    #[test]
    fn the_layout_to_go_back_to_is_the_layout_at_the_start() {
        for workspace in all() {
            assert_eq!(
                workspace
                    .dock
                    .map_tabs(|p| p.as_str())
                    .iter_all_tabs()
                    .count(),
                workspace
                    .default_dock
                    .map_tabs(|p| p.as_str())
                    .iter_all_tabs()
                    .count()
            );
        }
    }
}
