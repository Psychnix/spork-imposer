// SPDX-License-Identifier: GPL-3.0-or-later

//! The dock of a workspace (spec `shell.md` 3): `egui_dock` with the panels of the registry as
//! tabs, the menus of the tabs, the minimum sizes, and the part of the keyboard use of the
//! separators that `egui_dock` does not bring (names, plain arrow keys, `Home` and `End`).
//!
//! The functions that change a layout ([`open`], [`apply`]) work on the [`Workspace`] and know
//! nothing of the window, so they are tested without one.

use egui::{
    Color32, Context, EventFilter, Id, Key, Margin, Modifiers, Rect, RichText, Role, Stroke, Ui,
    UiBuilder, WidgetText,
};
use egui_dock::{
    AllowedSplits, DockArea, DockState, Node, NodeIndex, NodePath, Style, TabViewer, Translations,
    Tree,
};

use super::model::{Popout, Workspace};
use crate::design::{Tokens, space};
use crate::panels::{self, PanelId, Zone};
use crate::shell::chrome::{Env, Out};
use crate::shell::tour::{self, Spot};
use crate::texts::Texts;

/// The least width of a dock beside the main surface, in points (`shell.md` 3.1).
pub const DOCK_MIN_WIDTH: f32 = 200.0;
/// The least width of the main surface.
pub const MAIN_MIN_WIDTH: f32 = 320.0;
/// The least height of the bottom dock.
pub const BOTTOM_MIN_HEIGHT: f32 = 120.0;
/// The least height of the main surface.
pub const MAIN_MIN_HEIGHT: f32 = 160.0;
/// The width of a group that is folded beside another one: room for its arrow and its "+".
pub const FOLDED_WIDTH: f32 = 48.0;
/// How far a separator moves with one arrow key, and with `Shift`.
pub const STEP: f32 = 8.0;
/// The same with `Shift`.
pub const BIG_STEP: f32 = 40.0;

/// How many automatic ids after the first one are searched for the separators of the dock.
const AUTO_IDS: usize = 256;

/// The id of the dock area of a layout. Each layout has its own, so the docks of several windows
/// do not share what `egui_dock` keeps for an area (a tab that is being dragged).
fn area_id(workspace: &str) -> Id {
    Id::unique(("shell-dock", workspace))
}

/// The id `egui_dock` gives to the widget of a tab: from the id of the area, the group and the
/// place of the tab in it. This is the widget that takes the keyboard focus when `F6` enters a
/// dock or a panel is opened. (It is not the `id` of the `TabViewer`, which names the body.)
fn tab_widget_id(workspace: &str, node: NodeIndex, tab: usize) -> Id {
    area_id(workspace)
        .with((egui_dock::SurfaceIndex::main(), "surface"))
        .with((node, "node"))
        .with((tab, "tab"))
}

/// The tab widget of a panel that is a tab of the main surface.
#[must_use]
pub fn tab_id(workspace: &Workspace, panel: PanelId) -> Option<Id> {
    let (node, tab) = workspace.dock.main_surface().find_tab(&panel)?;
    Some(tab_widget_id(&workspace.id, node, tab.0))
}

/// The id the viewer gives to the body of a panel.
fn viewer_id(workspace: &str, panel: PanelId) -> Id {
    Id::unique(("dock-tab", workspace, panel.as_str()))
}

/// What a menu or button of the dock asks for. It is done after the dock is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Put a panel in a window of its own.
    Popout(PanelId),
    /// Move a panel to the dock at a side of the main surface.
    MoveTo(PanelId, Zone),
    /// Show a panel as a tab of this group.
    AddTo(PanelId, NodePath),
    /// Open the manual at the panel.
    Help(PanelId),
}

/// A group of panels in the main surface of a workspace.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leaf {
    /// On which side of the main surface it lies.
    pub zone: Zone,
    /// Where it was drawn in the last frame.
    pub rect: Rect,
    /// Its active panel.
    pub panel: PanelId,
    /// The widget of its active tab: it takes the focus when `F6` enters the group.
    pub focus: Id,
}

/// What drawing the dock found out.
#[derive(Debug, Default)]
pub struct Shown {
    /// What the user asked for.
    pub actions: Vec<Action>,
    /// The groups of the main surface, in the order of the tree.
    pub leaves: Vec<Leaf>,
    /// The layout changed in this frame while the user did nothing: the dock fitted it to the size
    /// of the window (its own minimum sizes and those of `clamp_splits`). The fingerprints from
    /// and to. That is no change of the user, so it is not saved (`Workspaces::accept`).
    pub fitted: Option<(u64, u64)>,
}

/// Where in the tree a group is, seen from the main surface.
///
/// The tree is a binary tree in an array: the children of node `n` are `2n + 1` and `2n + 2`.
/// The first split above both the group and the main surface says on which side the group lies.
#[must_use]
pub fn zone_of(tree: &Tree<PanelId>, node: NodeIndex, main: NodeIndex) -> Zone {
    if node == main {
        return Zone::Main;
    }
    let up = |mut n: usize| {
        let mut chain = vec![n];
        while n > 0 {
            n = (n - 1) / 2;
            chain.push(n);
        }
        chain
    };
    let (above_node, above_main) = (up(node.0), up(main.0));
    let Some(at) = above_node.iter().position(|n| above_main.contains(n)) else {
        return Zone::Main;
    };
    let split = above_node[at];
    let Some(child) = at.checked_sub(1).map(|i| above_node[i]) else {
        // The group is an ancestor of the main surface: no leaf is.
        return Zone::Main;
    };
    let first = child == split * 2 + 1;
    match &tree[NodeIndex(split)] {
        Node::Horizontal(_) if first => Zone::Left,
        Node::Horizontal(_) => Zone::Right,
        Node::Vertical(_) if first => Zone::Main,
        Node::Vertical(_) => Zone::Bottom,
        _ => Zone::Main,
    }
}

/// The group of the main panel in the main surface.
#[must_use]
pub fn main_leaf(workspace: &Workspace) -> Option<NodeIndex> {
    workspace
        .dock
        .main_surface()
        .find_tab(&workspace.main)
        .map(|(n, _)| n)
}

/// The groups of the main surface in the order of the tree, with their side.
#[must_use]
pub fn leaves(workspace: &Workspace) -> Vec<Leaf> {
    let Some(main) = main_leaf(workspace) else {
        return Vec::new();
    };
    let tree = workspace.dock.main_surface();
    tree.iter()
        .enumerate()
        .filter_map(|(i, node)| {
            let Node::Leaf(leaf) = node else {
                return None;
            };
            let at = if leaf.active.0 < leaf.tabs.len() {
                leaf.active.0
            } else {
                0
            };
            let panel = leaf.tabs.get(at)?;
            Some(Leaf {
                zone: zone_of(tree, NodeIndex(i), main),
                rect: leaf.rect,
                panel: *panel,
                focus: tab_widget_id(&workspace.id, NodeIndex(i), at),
            })
        })
        .collect()
}

/// The panel to give the keyboard focus when `F6` enters the dock at `zone`: the active tab of its
/// first group.
#[must_use]
pub fn first_panel_of(workspace: &Workspace, zone: Zone) -> Option<PanelId> {
    leaves(workspace)
        .into_iter()
        .find(|leaf| leaf.zone == zone)
        .map(|leaf| leaf.panel)
}

/// Shows a panel: when it is a tab, makes it the active one, unfolds its group and gives that
/// group the focus; when it is in a window of its own, does nothing; else adds it as a tab to
/// the first group on its side of the main surface (a new dock if there is none).
pub fn open(workspace: &mut Workspace, panel: PanelId) {
    if let Some(path) = workspace.dock.find_tab(&panel) {
        // A folded group unfolds: the panel is asked for to be seen.
        let node = &mut workspace.dock[path.surface][path.node];
        if node.is_collapsed() {
            node.set_collapsed(false);
        }
        let _ = workspace.dock.set_active_tab(path);
        workspace
            .dock
            .set_focused_node_and_surface(path.node_path());
        return;
    }
    if window_of(workspace, panel).is_some() {
        return;
    }
    place(workspace, panel, panel.home());
}

/// The window of its own (an index of `workspace.windows`) that holds `panel`.
#[must_use]
pub fn window_of(workspace: &Workspace, panel: PanelId) -> Option<usize> {
    workspace
        .windows
        .iter()
        .position(|w| w.panels.contains(&panel))
}

/// Puts a panel that is not open yet at a side of the main surface.
fn place(workspace: &mut Workspace, panel: PanelId, zone: Zone) {
    let main = main_leaf(workspace);
    let tree = workspace.dock.main_surface_mut();
    let target = main.and_then(|main| {
        (0..tree.len())
            .map(NodeIndex)
            .find(|node| tree[*node].is_leaf() && zone_of(tree, *node, main) == zone)
    });
    if let Some(node) = target {
        if let Ok(leaf) = tree.leaf_mut(node) {
            leaf.append_tab(panel);
            leaf.active = egui_dock::TabIndex(leaf.tabs.len() - 1);
        }
        tree.set_focused_node(node);
        return;
    }
    match zone {
        Zone::Left => {
            tree.split_left(NodeIndex::root(), 0.22, vec![panel]);
        }
        Zone::Right => {
            tree.split_right(NodeIndex::root(), 0.76, vec![panel]);
        }
        Zone::Bottom => {
            tree.split_below(NodeIndex::root(), 0.78, vec![panel]);
        }
        Zone::Main => tree.push_to_first_leaf(panel),
    }
}

/// Closes a panel (a tab or a window of its own). The main panel cannot be closed.
pub fn close(workspace: &mut Workspace, panel: PanelId) {
    if panel == workspace.main {
        return;
    }
    workspace.dock.retain_tabs(|p| *p != panel);
    for window in &mut workspace.windows {
        window.panels.retain(|p| *p != panel);
    }
    workspace.windows.retain(|w| !w.panels.is_empty());
}

/// Closes the window `at` and docks its panels back at the side they came from.
pub fn dock_back(workspace: &mut Workspace, at: usize) {
    if at >= workspace.windows.len() {
        return;
    }
    let window = workspace.windows.remove(at);
    for panel in window.panels {
        if workspace.dock.find_tab(&panel).is_none() {
            place(workspace, panel, window.from);
        }
    }
}

/// The layout of `workspace` with the panels of its windows docked back where they came from:
/// what a layout to go back to has to hold, so that "Reset" does not lose them.
#[must_use]
pub fn with_windows_docked(workspace: &Workspace) -> DockState<PanelId> {
    let mut copy = workspace.clone();
    while !copy.windows.is_empty() {
        dock_back(&mut copy, 0);
    }
    copy.dock
}

/// Does what a menu or button of the dock asked for. `Help` is the caller's.
pub fn apply(workspace: &mut Workspace, action: Action) {
    match action {
        Action::Popout(panel) => {
            if panel == workspace.main {
                return;
            }
            let from = workspace
                .dock
                .main_surface()
                .find_tab(&panel)
                .zip(main_leaf(workspace))
                .map_or(panel.home(), |((node, _), main)| {
                    zone_of(workspace.dock.main_surface(), node, main)
                });
            workspace.dock.retain_tabs(|p| *p != panel);
            workspace
                .windows
                .iter_mut()
                .for_each(|w| w.panels.retain(|p| *p != panel));
            workspace.windows.retain(|w| !w.panels.is_empty());
            let n = workspace.windows.len() as f32;
            workspace.windows.push(Popout {
                panels: vec![panel],
                from,
                rect: [160.0 + 32.0 * n, 120.0 + 32.0 * n, 520.0, 420.0],
            });
        }
        Action::MoveTo(panel, zone) => {
            if panel == workspace.main {
                return;
            }
            workspace.dock.retain_tabs(|p| *p != panel);
            workspace
                .windows
                .iter_mut()
                .for_each(|w| w.panels.retain(|p| *p != panel));
            workspace.windows.retain(|w| !w.panels.is_empty());
            place(workspace, panel, zone);
        }
        Action::AddTo(panel, path) => {
            workspace.dock.retain_tabs(|p| *p != panel);
            workspace
                .windows
                .iter_mut()
                .for_each(|w| w.panels.retain(|p| *p != panel));
            workspace.windows.retain(|w| !w.panels.is_empty());
            // The group may have moved when an emptied group left the tree: look it up again.
            match workspace.dock.leaf_mut(path) {
                Ok(leaf) => {
                    leaf.append_tab(panel);
                    leaf.active = egui_dock::TabIndex(leaf.tabs.len() - 1);
                }
                Err(_) => place(workspace, panel, panel.home()),
            }
        }
        Action::Help(_) => {}
    }
}

/// The nodes from `main` up to the root of the main surface (as array indices).
fn path_up(main: Option<NodeIndex>) -> Vec<usize> {
    let mut chain = Vec::new();
    if let Some(main) = main {
        let mut n = main.0;
        chain.push(n);
        while n > 0 {
            n = (n - 1) / 2;
            chain.push(n);
        }
    }
    chain
}

/// The least width (`horizontal`) or height that the part of the layout at `node` needs
/// (`shell.md` 3.1): the main panel its minimum, every other group its own, and a split whose
/// halves lie along the measured direction needs both halves, so a separator further out leaves
/// room for every dock behind it.
fn min_extent(tree: &Tree<PanelId>, node: NodeIndex, horizontal: bool, main_path: &[usize]) -> f32 {
    if node.0 >= tree.len() {
        return 0.0;
    }
    match &tree[node] {
        Node::Empty => 0.0,
        Node::Leaf(_) if tree[node].is_collapsed() => 0.0,
        Node::Leaf(_) => match (horizontal, main_path.contains(&node.0)) {
            (true, true) => MAIN_MIN_WIDTH,
            (true, false) => DOCK_MIN_WIDTH,
            (false, true) => MAIN_MIN_HEIGHT,
            (false, false) => BOTTOM_MIN_HEIGHT,
        },
        Node::Horizontal(_) | Node::Vertical(_) => {
            let along = matches!(&tree[node], Node::Horizontal(_)) == horizontal;
            let first = min_extent(tree, NodeIndex(node.0 * 2 + 1), horizontal, main_path);
            let second = min_extent(tree, NodeIndex(node.0 * 2 + 2), horizontal, main_path);
            if along {
                first + second
            } else {
                first.max(second)
            }
        }
    }
}

/// Narrows a group that is folded beside another one down to its arrow, and gives it back its
/// width when it is unfolded. `egui_dock` folds a group only up to its tab bar, which saves room
/// only in a split of groups one above the other; a folded dock on the left or right would keep
/// its width. The width before the folding is kept for the session; after a restart the width of
/// the standard layout stands in for it.
fn fold_sides(ctx: &Context, layout: &str, workspace: &mut Workspace) {
    let defaults: Vec<Option<f32>> = workspace
        .default_dock
        .main_surface()
        .iter()
        .map(|node| match node {
            Node::Horizontal(split) => Some(split.fraction),
            _ => None,
        })
        .collect();
    let tree = workspace.dock.main_surface_mut();
    for i in 0..tree.len() {
        let (left, right) = (NodeIndex(i * 2 + 1), NodeIndex(i * 2 + 2));
        if right.0 >= tree.len() {
            continue;
        }
        let (left_folded, right_folded) = (tree[left].is_collapsed(), tree[right].is_collapsed());
        let Node::Horizontal(split) = &mut tree[NodeIndex(i)] else {
            continue;
        };
        let width = split.rect.width();
        if !width.is_finite() || width <= 2.0 * FOLDED_WIDTH {
            continue;
        }
        let open = Id::unique(("shell-dock-open-fraction", layout, i));
        let narrow = match (left_folded, right_folded) {
            (true, false) => FOLDED_WIDTH / width,
            (false, true) => 1.0 - FOLDED_WIDTH / width,
            (false, false) => {
                // The kept width is given back only to the dock that was narrowed here: a split
                // that no longer has the folded fraction was replaced (a reset of the workspace)
                // or moved, and keeps what it has.
                let kept = ctx
                    .data_mut(|d| d.remove_temp::<(f32, f32)>(open))
                    .filter(|(_, folded)| (split.fraction - folded).abs() * width <= 1.0)
                    .map(|(fraction, _)| fraction);
                let squeezed = split.fraction * width < DOCK_MIN_WIDTH
                    || (1.0 - split.fraction) * width < DOCK_MIN_WIDTH;
                if let Some(fraction) = kept.or_else(|| {
                    squeezed
                        .then(|| defaults.get(i).copied().flatten())
                        .flatten()
                }) {
                    split.fraction = fraction;
                }
                continue;
            }
            (true, true) => continue,
        };
        if (split.fraction - narrow).abs() * width > 0.5 {
            // The open width is kept when the dock folds, not when a folded dock follows a new
            // window width: its folded fraction then stands for more than the arrow.
            let kept = ctx
                .data(|d| d.get_temp::<(f32, f32)>(open))
                .map(|(open, _)| open);
            let fraction = kept.or_else(|| {
                (split.fraction * width > FOLDED_WIDTH + 0.5
                    && (1.0 - split.fraction) * width > FOLDED_WIDTH + 0.5)
                    .then_some(split.fraction)
            });
            if let Some(fraction) = fraction {
                ctx.data_mut(|d| d.insert_temp(open, (fraction, narrow)));
            }
            split.fraction = narrow;
        }
    }
}

/// Keeps every dock and the main surface at least as big as `shell.md` 3.1 wants, as far as the
/// window is big enough for it.
pub fn clamp_splits(workspace: &mut Workspace) {
    let Some(main) = main_leaf(workspace) else {
        return;
    };
    let path = path_up(Some(main));
    let tree = workspace.dock.main_surface_mut();
    for i in 0..tree.len() {
        let node = NodeIndex(i);
        let (left, right) = (NodeIndex(i * 2 + 1), NodeIndex(i * 2 + 2));
        let horizontal = match &tree[node] {
            Node::Horizontal(_) => true,
            Node::Vertical(_) => false,
            _ => continue,
        };
        if left.0 >= tree.len() || right.0 >= tree.len() {
            continue;
        }
        if tree[left].is_collapsed() || tree[right].is_collapsed() {
            continue;
        }
        let min_a = min_extent(tree, left, horizontal, &path);
        let min_b = min_extent(tree, right, horizontal, &path);
        if let Node::Horizontal(split) | Node::Vertical(split) = &mut tree[node] {
            let total = if horizontal {
                split.rect.width()
            } else {
                split.rect.height()
            };
            if !total.is_finite() || total < min_a + min_b {
                continue;
            }
            // The rounding of the divisions must not turn a window that is exactly big enough
            // into one that is too small (`clamp` would panic).
            let low = min_a / total;
            let high = ((total - min_b) / total).max(low);
            split.fraction = split.fraction.clamp(low, high);
        }
    }
}

/// The texts `egui_dock` shows itself, from the texts of the interface.
#[must_use]
pub fn translations(texts: &Texts) -> Translations {
    let mut t = Translations::english();
    t.tab_context_menu.close_button = texts.get("ui-dock-close-tab");
    t.tab_context_menu.eject_button = texts.get("ui-dock-float");
    t.tab_context_menu.hide_tab_bar_button = texts.get("ui-dock-hide-tabs");
    t.tab_context_menu.show_tab_bar_button = texts.get("ui-dock-show-tabs");
    t.leaf.close_button_disabled_tooltip = texts.get("ui-dock-fixed-group");
    t.leaf.close_all_button = texts.get("ui-dock-close-all");
    t.leaf.close_all_button_menu_hint = texts.get("ui-dock-close-all-hint");
    t.leaf.close_all_button_modifier_hint = texts.get("ui-dock-close-all-hint");
    t.leaf.close_all_button_modifier_menu_hint = texts.get("ui-dock-close-all-hint");
    t.leaf.close_all_button_disabled_tooltip = texts.get("ui-dock-fixed-group");
    t.leaf.minimize_button = texts.get("ui-dock-minimize");
    t.leaf.minimize_button_menu_hint = texts.get("ui-dock-minimize-hint");
    t.leaf.minimize_button_modifier_hint = texts.get("ui-dock-minimize-hint");
    t.leaf.minimize_button_modifier_menu_hint = texts.get("ui-dock-minimize-hint");
    t.accessibility.close_button = texts.get("ui-dock-close-tab");
    t.accessibility.add_button = texts.get("ui-dock-add-tab");
    t.accessibility.close_all_button = texts.get("ui-dock-close-all");
    t.accessibility.collapse_button = texts.get("ui-dock-collapse");
    t.accessibility.expand_button = texts.get("ui-dock-expand");
    t.accessibility.expand_window_button = texts.get("ui-dock-expand-window");
    t
}

/// The look of the dock from the design tokens.
#[must_use]
pub fn style(t: &Tokens, ui: &Ui) -> Style {
    let mut s = Style::from_egui(ui.style().as_ref());
    s.dock_area_padding = None;
    s.main_surface_border_stroke = Stroke::NONE;
    s.separator.width = 1.0;
    s.separator.extra_interact_width = 6.0;
    // The least distance of a separator from the end of its area; `clamp_splits` does the exact
    // sizes of `shell.md` 3.1 on top.
    s.separator.extra = BOTTOM_MIN_HEIGHT;
    s.separator.arrow_key_step_distance = BIG_STEP;
    s.separator.color_idle = t.border;
    s.separator.color_hovered = t.border_strong;
    s.separator.color_dragged = t.accent;
    s.tab_bar.bg_fill = t.surface_1;
    s.tab_bar.hline_color = t.border;
    s.tab_bar.height = 28.0;
    let tab = |fill: Color32, text: Color32, outline: Color32| egui_dock::TabInteractionStyle {
        outline_color: outline,
        corner_radius: egui::CornerRadius::ZERO,
        bg_fill: fill,
        text_color: text,
    };
    s.tab.active = tab(t.surface_2, t.text_primary, t.border);
    s.tab.focused = tab(t.surface_2, t.text_primary, t.accent);
    s.tab.inactive = tab(t.surface_1, t.text_secondary, Color32::TRANSPARENT);
    s.tab.hovered = tab(t.surface_3, t.text_primary, Color32::TRANSPARENT);
    s.tab.active_with_kb_focus = tab(t.surface_2, t.text_primary, t.accent);
    s.tab.focused_with_kb_focus = tab(t.surface_2, t.text_primary, t.accent);
    s.tab.inactive_with_kb_focus = tab(t.surface_1, t.text_primary, t.accent);
    s.tab.tab_body.bg_fill = t.surface_1;
    s.tab.tab_body.stroke = Stroke::NONE;
    s.tab.tab_body.inner_margin = Margin::same(space::S2 as i8);
    let icon = t.text_secondary;
    let active = t.text_primary;
    s.buttons.close_tab_color = icon;
    s.buttons.close_tab_active_color = active;
    s.buttons.add_tab_color = icon;
    s.buttons.add_tab_active_color = active;
    s.buttons.collapse_tabs_color = icon;
    s.buttons.collapse_tabs_active_color = active;
    s.buttons.close_all_tabs_color = icon;
    s.buttons.close_all_tabs_active_color = active;
    s.buttons.minimize_window_color = icon;
    s.buttons.minimize_window_active_color = active;
    // The place a tab would land: the accent at 20 % (`shell.md` 3.3).
    s.overlay.selection_color = t.accent.gamma_multiply(0.2);
    s
}

struct Viewer<'a, 'e> {
    env: &'a Env<'e>,
    /// The id of the layout.
    layout: &'a str,
    /// The tabs may be put into windows of their own.
    popouts: bool,
    main: PanelId,
    work: &'a mut dyn FnMut(&mut Ui, &Tokens),
    out: &'a mut Vec<Out>,
    actions: Vec<Action>,
    open: &'a [PanelId],
}

impl TabViewer for Viewer<'_, '_> {
    type Tab = PanelId;

    fn id(&mut self, tab: &mut PanelId) -> Id {
        viewer_id(self.layout, *tab)
    }

    fn title(&mut self, tab: &mut PanelId) -> WidgetText {
        self.env.texts.get(&tab.title_key()).into()
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut PanelId) {
        body(ui, self.env, *tab, self.work, self.out);
    }

    fn is_closeable(&self, tab: &PanelId) -> bool {
        *tab != self.main
    }

    fn allowed_in_windows(&self, tab: &mut PanelId) -> bool {
        *tab != self.main
    }

    fn tab_style_override(
        &self,
        tab: &PanelId,
        global: &egui_dock::TabStyle,
    ) -> Option<egui_dock::TabStyle> {
        // The canvas draws to its edges on the colour of the work area.
        (*tab == PanelId::Canvas).then(|| {
            let mut style = global.clone();
            style.tab_body.bg_fill = self.env.t.surface_0;
            style.tab_body.inner_margin = Margin::ZERO;
            style
        })
    }

    fn context_menu(&mut self, ui: &mut Ui, tab: &mut PanelId, _path: NodePath) {
        let panel = *tab;
        let texts = self.env.texts;
        if panel != self.main {
            if self.popouts && ui.button(texts.get("ui-dock-popout")).clicked() {
                self.actions.push(Action::Popout(panel));
                ui.close();
            }
            ui.menu_button(texts.get("ui-dock-move-to"), |ui| {
                for (zone, key) in [
                    (Zone::Left, "ui-dock-left"),
                    (Zone::Right, "ui-dock-right"),
                    (Zone::Bottom, "ui-dock-bottom"),
                ] {
                    if ui.button(texts.get(key)).clicked() {
                        self.actions.push(Action::MoveTo(panel, zone));
                        ui.close();
                    }
                }
            });
        }
        if ui.button(texts.get("ui-dock-help")).clicked() {
            self.actions.push(Action::Help(panel));
            ui.close();
        }
    }

    fn add_popup(&mut self, ui: &mut Ui, path: NodePath) {
        ui.set_min_width(200.0);
        let mut any = false;
        for (panel, _) in panels::ALL {
            if self.open.contains(&panel) {
                continue;
            }
            any = true;
            // Without the separations worker the panel has nothing to show (spec 14).
            let enabled = panel != PanelId::Separations || self.env.facts.sep_worker;
            let button = ui
                .add_enabled(
                    enabled,
                    egui::Button::new(self.env.texts.get(&panel.title_key())),
                )
                .on_disabled_hover_text(self.env.texts.get("cmd-why-sep-worker"));
            if button.clicked() {
                self.actions.push(Action::AddTo(panel, path));
                ui.close();
            }
        }
        if !any {
            ui.label(self.env.texts.get("ui-dock-all-open"));
        }
    }
}

/// The body of a panel: what the panel shows, or a note for a panel that is not built yet.
pub fn body(
    ui: &mut Ui,
    env: &Env<'_>,
    panel: PanelId,
    work: &mut dyn FnMut(&mut Ui, &Tokens),
    out: &mut Vec<Out>,
) {
    crate::help::note_panel(ui, panel.as_str());
    let spot = match panel {
        PanelId::Sources => Some(Spot::Sources),
        PanelId::Canvas | PanelId::DropArea => Some(Spot::Canvas),
        PanelId::Inspector => Some(Spot::Inspector),
        _ => None,
    };
    if let Some(spot) = spot {
        tour::spot(ui, spot, ui.max_rect());
    }
    match panel {
        PanelId::Canvas => work(ui, env.t),
        PanelId::Tasks => panels::tasks::show(ui, env, out),
        PanelId::Settings => panels::settings::show(ui, env, out),
        PanelId::Diagnostics => panels::diagnostics::show(ui, env, out),
        PanelId::ReportBug => panels::report_bug::show(ui, env, out),
        PanelId::Sources => panels::sources::show(ui, env, out),
        PanelId::Pages => panels::pages::show(ui, env, out),
        PanelId::PagePreview => panels::page_preview::show(ui, env, out),
        PanelId::SheetStrip => panels::sheet_strip::show(ui, env, out),
        PanelId::Structure => panels::structure::show(ui, env, out),
        PanelId::History => panels::history::show(ui, env, out),
        PanelId::Issues => panels::issues::show(ui, env, out),
        PanelId::Library => panels::library::show(ui, env, out),
        PanelId::Marks => panels::marks::show(ui, env, out),
        PanelId::VariableData => panels::variable_data::show(ui, env, out),
        PanelId::FoldEditor => panels::fold_editor::show(ui, env, out),
        PanelId::Fold3d => panels::fold_3d::show(ui, env, out),
        PanelId::SignaturePlan => panels::signature_plan::show(ui, env, out),
        PanelId::Creep => panels::creep::show(ui, env, out),
        PanelId::Gang => panels::gang::show(ui, env, out),
        PanelId::Tiling => panels::tiling::show(ui, env, out),
        PanelId::CutPlan => panels::cut_plan::show(ui, env, out),
        PanelId::Stats => panels::stats::show(ui, env, out),
        PanelId::Output => panels::output::show(ui, env, out),
        PanelId::OutputPreview => panels::output::preview::show(ui, env, work, out),
        PanelId::Inspector => panels::inspector::show(ui, env, out),
        PanelId::DropArea => {
            panels::recovery::show(ui, env, out);
            panels::quickstart::show_start(ui, env, out);
        }
        PanelId::Quickstart => panels::quickstart::show(ui, env, out),
        PanelId::Suggestions => panels::suggestions::show(ui, env, out),
        PanelId::Separations => panels::separations::show(ui, env, out),
        PanelId::Registration => panels::registration::show(ui, env, out),
        PanelId::Recent => panels::recent::show(ui, env, out),
        PanelId::Examples => panels::examples::show(ui, env, out),
        PanelId::Hotfolders => panels::hotfolders::show(ui, env, out),
        PanelId::Queue => panels::queue::show(ui, env, out),
        PanelId::RuleEditor => panels::rule_editor::show(ui, env, out),
        PanelId::Log => panels::log::show(ui, env, out),
        PanelId::CliGenerator => panels::cli_generator::show(ui, env, out),
        other => placeholder(ui, env, other),
    }
}

/// The body of a panel that is not built yet.
fn placeholder(ui: &mut Ui, env: &Env<'_>, panel: PanelId) {
    ui.vertical_centered(|ui| {
        ui.add_space(space::S4);
        ui.label(RichText::new(env.texts.get(&panel.title_key())).color(env.t.text_primary));
        ui.label(RichText::new(env.texts.get("ui-panel-later")).color(env.t.text_secondary));
    });
}

/// Draws the dock of `workspace` into `ui`. `work` draws the canvas. With `popouts` the tabs can
/// be put into windows of their own: the layouts of the workspaces can, those of a further window
/// of a document cannot.
pub fn show(
    ui: &mut Ui,
    workspace: &mut Workspace,
    env: &Env<'_>,
    popouts: bool,
    work: &mut dyn FnMut(&mut Ui, &Tokens),
    out: &mut Vec<Out>,
) -> Shown {
    let ctx = ui.ctx().clone();
    workspace.dock.translations = translations(env.texts);
    let open = workspace.open_panels();
    let layout = workspace.id.clone();
    let mut viewer = Viewer {
        env,
        layout: &layout,
        popouts,
        main: workspace.main,
        work,
        out,
        actions: Vec::new(),
        open: &open,
    };
    let style = style(env.t, ui);
    // The dock gets a surface of its own, and a second one with the same id that is never drawn:
    // it tells which automatic ids the dock will use (see `splitters`).
    let rect = ui.max_rect();
    let surface_id = Id::unique(("shell-dock-surface", &layout));
    let surface = || UiBuilder::new().scope_id(surface_id).max_rect(rect);
    let mut probe = ui.new_child(surface());
    let candidates: Vec<Id> = (0..AUTO_IDS)
        .map(|_| {
            let id = probe.next_auto_id();
            probe.skip_ahead_auto_ids(1);
            id
        })
        .collect();
    let mut dock_ui = ui.new_child(surface());
    let before = workspace.fingerprint();
    // The first time a workspace is shown, it is fitted to the width of the window; that is no
    // change of the user, so it counts as fitted and is not saved.
    let started = Id::unique(("shell-dock-started", &layout));
    if !ctx.data(|d| d.get_temp::<bool>(started).unwrap_or(false)) {
        ctx.data_mut(|d| d.insert_temp(started, true));
        super::defaults::start_in(workspace, ctx.content_rect().width());
    }
    DockArea::new(&mut workspace.dock)
        .id(area_id(&layout))
        .style(style)
        .show_add_buttons(true)
        .show_add_popup(true)
        .show_close_buttons(true)
        .tab_context_menus(true)
        .draggable_tabs(true)
        .show_leaf_close_all_buttons(false)
        .allowed_splits(AllowedSplits::All)
        .show_inside(&mut dock_ui, &mut viewer);
    let actions = viewer.actions;
    fold_sides(&ctx, &layout, workspace);
    clamp_splits(workspace);
    name_and_move_splitters(&ctx, workspace, env.texts, &candidates);
    // What the dock changes while the mouse, the touch screen and the keyboard are quiet is the
    // dock fitting itself to the window, as in the first frame or when the window is made smaller.
    let after = workspace.fingerprint();
    let fitted = (after != before && !ctx.input(touched)).then_some((before, after));
    let leaves = leaves(workspace);
    Shown {
        actions,
        leaves,
        fitted,
    }
}

/// Whether the user pressed, released or dragged something, or used a key, in this frame.
fn touched(input: &egui::InputState) -> bool {
    input.pointer.any_down()
        || input.pointer.any_pressed()
        || input.pointer.any_released()
        || input.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::Key { .. }
                    | egui::Event::Text(_)
                    | egui::Event::PointerButton { .. }
                    | egui::Event::Touch { .. }
            )
        })
}

/// A separator of the main surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Splitter {
    /// The widget of the separator.
    id: Id,
    /// The split it moves.
    node: NodeIndex,
    /// The panels lie side by side (the separator is vertical), else one above the other.
    horizontal: bool,
}

/// Finds the separators `egui_dock` drew in this frame.
///
/// `egui_dock` draws a separator with `Ui::allocate_rect`, so its widget gets the next automatic
/// id of the surface, and nothing names it. The ids of a surface that was made for the dock
/// ([`show`]) run on from a start we know, so the ids that could belong to separators are known
/// in advance (`candidates`). Of those the ones that exist as splitters in the accessibility tree
/// are the separators; the split of each one is the one whose separator lies under its place.
fn splitters(ctx: &Context, tree: &Tree<PanelId>, candidates: &[Id]) -> Vec<Splitter> {
    candidates
        .iter()
        .filter(|id| ctx.has_accesskit_node(**id))
        .filter(|id| {
            ctx.accesskit_node_builder(**id, |node| node.role() == Role::Splitter)
                .unwrap_or(false)
        })
        .filter_map(|id| {
            let spot = ctx.read_response(*id)?.rect.center();
            (0..tree.len())
                .map(NodeIndex)
                .find_map(|node| match &tree[node] {
                    Node::Horizontal(split) => {
                        let x = split.rect.min.x + split.rect.width() * split.fraction;
                        (split.rect.contains(spot) && (spot.x - x).abs() <= 6.0).then_some(
                            Splitter {
                                id: *id,
                                node,
                                horizontal: true,
                            },
                        )
                    }
                    Node::Vertical(split) => {
                        let y = split.rect.min.y + split.rect.height() * split.fraction;
                        (split.rect.contains(spot) && (spot.y - y).abs() <= 6.0).then_some(
                            Splitter {
                                id: *id,
                                node,
                                horizontal: false,
                            },
                        )
                    }
                    _ => None,
                })
        })
        .collect()
}

/// Gives every separator its name and value for the screen reader (`shell.md` 3.5: "Separator
/// between <A> and <B>", the share in %), and the separator that has the keyboard focus the keys
/// of the spec: the arrow keys move it by 8 points, with `Shift` by 40, `Home` and `End` to the
/// least and the most. (`egui_dock` moves a separator with `Shift` or `Ctrl` and an arrow key by
/// itself, and gives it a number but no name.)
fn name_and_move_splitters(
    ctx: &Context,
    workspace: &mut Workspace,
    texts: &Texts,
    candidates: &[Id],
) {
    let focused = ctx.memory(egui::Memory::focused);
    let found = splitters(ctx, workspace.dock.main_surface(), candidates);
    let main = main_leaf(workspace);
    let tree = workspace.dock.main_surface_mut();
    for splitter in found {
        if focused == Some(splitter.id) {
            move_splitter(ctx, tree, main, splitter);
        }
        let (first, second) = (
            NodeIndex(splitter.node.0 * 2 + 1),
            NodeIndex(splitter.node.0 * 2 + 2),
        );
        let (Node::Horizontal(split) | Node::Vertical(split)) = &tree[splitter.node] else {
            continue;
        };
        let percent = (split.fraction * 100.0).round();
        let label = texts.fmt(
            "ui-dock-separator",
            &[
                ("first", &title_of_first(tree, first, texts)),
                ("second", &title_of_first(tree, second, texts)),
            ],
        );
        ctx.accesskit_node_builder(splitter.id, |node| {
            node.set_label(label);
            node.set_value(format!("{percent} %"));
        });
    }
}

/// The keys of the spec for the separator that has the focus.
fn move_splitter(
    ctx: &Context,
    tree: &mut Tree<PanelId>,
    main: Option<NodeIndex>,
    splitter: Splitter,
) {
    let Splitter {
        id,
        node,
        horizontal,
    } = splitter;
    // Arrow keys stay with the separator while it has the focus.
    ctx.memory_mut(|m| {
        m.set_focus_lock_filter(
            id,
            EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                tab: false,
                escape: false,
            },
        );
    });
    let (plain, with_shift) = ctx.input(|i| {
        let m = i.modifiers;
        (
            !m.shift && !m.command && !m.alt,
            m.shift && !m.command && !m.alt,
        )
    });
    let (back, forward) = if horizontal {
        (Key::ArrowLeft, Key::ArrowRight)
    } else {
        (Key::ArrowUp, Key::ArrowDown)
    };
    let (first, second) = (NodeIndex(node.0 * 2 + 1), NodeIndex(node.0 * 2 + 2));
    let main_path = path_up(main);
    let min_first = min_extent(tree, first, horizontal, &main_path);
    let min_second = min_extent(tree, second, horizontal, &main_path);
    let (Node::Horizontal(split) | Node::Vertical(split)) = &mut tree[node] else {
        return;
    };
    let total = if horizontal {
        split.rect.width()
    } else {
        split.rect.height()
    };
    if !total.is_finite() || total <= 0.0 {
        return;
    }
    let (px, lowest, highest) = ctx.input_mut(|i| {
        let mut px = 0.0;
        let step = if with_shift { BIG_STEP } else { STEP };
        // `egui_dock` already moved the separator for `Shift` and arrow keys; only the plain
        // keys are ours.
        if plain {
            if i.consume_key(Modifiers::NONE, back) {
                px -= step;
            }
            if i.consume_key(Modifiers::NONE, forward) {
                px += step;
            }
        }
        let lowest = i.consume_key(Modifiers::NONE, Key::Home);
        let highest = i.consume_key(Modifiers::NONE, Key::End);
        (px, lowest, highest)
    });
    let (low, high) = (min_first / total, 1.0 - min_second / total);
    if low > high {
        return;
    }
    if lowest {
        split.fraction = low;
    } else if highest {
        split.fraction = high;
    } else if px != 0.0 {
        split.fraction = (split.fraction + px / total).clamp(low, high);
    }
}

/// The title of the first panel in a part of the tree, to name what a separator lies between.
fn title_of_first(tree: &Tree<PanelId>, node: NodeIndex, texts: &Texts) -> String {
    let mut at = node;
    loop {
        match tree.iter().nth(at.0) {
            Some(Node::Leaf(leaf)) => {
                return leaf
                    .tabs
                    .get(leaf.active.0)
                    .or_else(|| leaf.tabs.first())
                    .map_or_else(String::new, |p| texts.get(&p.title_key()));
            }
            Some(Node::Horizontal(_) | Node::Vertical(_)) => at = NodeIndex(at.0 * 2 + 1),
            _ => return String::new(),
        }
    }
}

/// A layout with `panels` as tabs of one group, for windows of their own.
#[must_use]
pub fn group_of(panels: &[PanelId]) -> DockState<PanelId> {
    DockState::new(panels.to_vec())
}

/// The role the shell gives to a dock separator; kept here for the tests.
pub const SEPARATOR_ROLE: Role = Role::Splitter;

#[cfg(test)]
mod tests {
    use egui::{Pos2, pos2, vec2};

    use super::*;
    use crate::workspaces::defaults;

    fn impose() -> Workspace {
        defaults::workspace("impose").unwrap()
    }

    #[test]
    fn opening_a_panel_of_a_folded_group_unfolds_it() {
        let mut w = defaults::workspace("automation").unwrap();
        let folded = |w: &Workspace| {
            let tree = w.dock.main_surface();
            let (node, _) = tree.find_tab(&PanelId::CliGenerator).unwrap();
            tree[node].is_collapsed()
        };
        assert!(folded(&w), "the generator starts folded");
        open(&mut w, PanelId::CliGenerator);
        assert!(!folded(&w));
        let count = w
            .open_panels()
            .iter()
            .filter(|p| **p == PanelId::CliGenerator)
            .count();
        assert_eq!(count, 1, "no second tab");
    }

    fn zone(workspace: &Workspace, panel: PanelId) -> Zone {
        let tree = workspace.dock.main_surface();
        let main = main_leaf(workspace).unwrap();
        let (node, _) = tree.find_tab(&panel).unwrap();
        zone_of(tree, node, main)
    }

    #[test]
    fn the_default_layouts_put_the_panels_on_their_sides() {
        let w = impose();
        assert_eq!(zone(&w, PanelId::Canvas), Zone::Main);
        assert_eq!(zone(&w, PanelId::Pages), Zone::Left);
        assert_eq!(zone(&w, PanelId::Structure), Zone::Left);
        assert_eq!(zone(&w, PanelId::Inspector), Zone::Right);
        assert_eq!(zone(&w, PanelId::History), Zone::Right);
        assert_eq!(zone(&w, PanelId::SheetStrip), Zone::Bottom);
        assert_eq!(zone(&w, PanelId::Tasks), Zone::Bottom);
    }

    #[test]
    fn a_panel_opens_in_the_group_on_its_side() {
        let mut w = impose();
        close(&mut w, PanelId::Library);
        open(&mut w, PanelId::Library);
        assert_eq!(zone(&w, PanelId::Library), Zone::Right);
        assert!(w.dock.main_surface().find_tab(&PanelId::Library).is_some());
        // The same group as the inspector: a tab beside it.
        let tree = w.dock.main_surface();
        assert_eq!(
            tree.find_tab(&PanelId::Library).unwrap().0,
            tree.find_tab(&PanelId::Inspector).unwrap().0
        );
    }

    #[test]
    fn a_panel_with_no_group_on_its_side_gets_a_dock() {
        let mut w = defaults::workspace("folding").unwrap();
        assert!(w.dock.main_surface().find_tab(&PanelId::Pages).is_none());
        open(&mut w, PanelId::Pages);
        assert_eq!(zone(&w, PanelId::Pages), Zone::Left);
        assert_eq!(zone(&w, PanelId::FoldEditor), Zone::Main);
        assert_eq!(zone(&w, PanelId::Fold3d), Zone::Right);
        assert_eq!(zone(&w, PanelId::Creep), Zone::Bottom);
    }

    #[test]
    fn opening_an_open_panel_makes_it_the_active_tab() {
        let mut w = impose();
        open(&mut w, PanelId::Tasks);
        let (node, tab) = w.dock.main_surface().find_tab(&PanelId::Tasks).unwrap();
        assert_eq!(w.dock.main_surface().leaf(node).unwrap().active, tab);
        assert_eq!(
            w.open_panels()
                .iter()
                .filter(|p| **p == PanelId::Tasks)
                .count(),
            1
        );
    }

    #[test]
    fn the_main_panel_cannot_be_closed_or_moved() {
        let mut w = impose();
        close(&mut w, PanelId::Canvas);
        assert!(w.open_panels().contains(&PanelId::Canvas));
        apply(&mut w, Action::Popout(PanelId::Canvas));
        apply(&mut w, Action::MoveTo(PanelId::Canvas, Zone::Left));
        assert_eq!(zone(&w, PanelId::Canvas), Zone::Main);
        assert!(w.windows.is_empty());
    }

    #[test]
    fn move_to_takes_a_panel_to_the_other_side() {
        let mut w = impose();
        apply(&mut w, Action::MoveTo(PanelId::Pages, Zone::Bottom));
        assert_eq!(zone(&w, PanelId::Pages), Zone::Bottom);
        assert_eq!(zone(&w, PanelId::Structure), Zone::Left);
        assert_eq!(
            w.open_panels()
                .iter()
                .filter(|p| **p == PanelId::Pages)
                .count(),
            1
        );
    }

    #[test]
    fn popout_moves_a_panel_into_a_window_and_close_removes_it() {
        let mut w = impose();
        apply(&mut w, Action::Popout(PanelId::History));
        assert!(w.dock.main_surface().find_tab(&PanelId::History).is_none());
        assert_eq!(w.windows.len(), 1);
        assert_eq!(w.windows[0].panels, vec![PanelId::History]);
        assert!(
            w.open_panels().contains(&PanelId::History),
            "still open, in its window"
        );
        // Open does not add a second copy.
        open(&mut w, PanelId::History);
        assert!(w.dock.main_surface().find_tab(&PanelId::History).is_none());
        close(&mut w, PanelId::History);
        assert!(w.windows.is_empty());
        assert!(!w.open_panels().contains(&PanelId::History));
    }

    /// Gives every split the rectangle its place in `area` has, as `egui_dock` does when it
    /// draws, and collects the rectangles of the groups.
    fn lay_out(
        tree: &mut Tree<PanelId>,
        node: NodeIndex,
        area: Rect,
        groups: &mut Vec<(NodeIndex, Rect)>,
    ) {
        if node.0 >= tree.len() {
            return;
        }
        let (first, second) = match &mut tree[node] {
            Node::Horizontal(split) => {
                split.rect = area;
                let x = area.min.x + area.width() * split.fraction;
                (
                    Rect::from_min_max(area.min, pos2(x, area.max.y)),
                    Rect::from_min_max(pos2(x, area.min.y), area.max),
                )
            }
            Node::Vertical(split) => {
                split.rect = area;
                let y = area.min.y + area.height() * split.fraction;
                (
                    Rect::from_min_max(area.min, pos2(area.max.x, y)),
                    Rect::from_min_max(pos2(area.min.x, y), area.max),
                )
            }
            Node::Leaf(_) => {
                groups.push((node, area));
                return;
            }
            Node::Empty => return,
        };
        lay_out(tree, NodeIndex(node.0 * 2 + 1), first, groups);
        lay_out(tree, NodeIndex(node.0 * 2 + 2), second, groups);
    }

    /// The widths of the groups of the left dock, the canvas and the right dock after the layout
    /// was laid out in a window of `width`.
    fn settled_widths(w: &mut Workspace, width: f32) -> (f32, f32, f32) {
        let area = Rect::from_min_size(Pos2::ZERO, vec2(width, 700.0));
        // Every frame draws the rectangles of the frame before; a few frames settle the layout.
        for _ in 0..4 {
            lay_out(
                w.dock.main_surface_mut(),
                NodeIndex::root(),
                area,
                &mut Vec::new(),
            );
            clamp_splits(w);
        }
        let mut groups = Vec::new();
        lay_out(
            w.dock.main_surface_mut(),
            NodeIndex::root(),
            area,
            &mut groups,
        );
        let tree = w.dock.main_surface();
        let size = |panel| {
            let (node, _) = tree.find_tab(&panel).unwrap();
            groups.iter().find(|(n, _)| *n == node).unwrap().1.width()
        };
        (
            size(PanelId::Pages),
            size(PanelId::Canvas),
            size(PanelId::Inspector),
        )
    }

    #[test]
    fn the_outer_separator_leaves_room_for_every_dock_behind_it() {
        let mut w = impose();
        // The left dock is dragged as far to the right as it goes.
        match &mut w.dock.main_surface_mut()[NodeIndex::root()] {
            Node::Horizontal(split) => split.fraction = 0.95,
            other => panic!("{other:?}"),
        }
        let (left, main, right) = settled_widths(&mut w, 1440.0);
        assert!(left >= DOCK_MIN_WIDTH - 0.5, "left dock {left}");
        assert!(main >= MAIN_MIN_WIDTH - 0.5, "canvas {main}");
        assert!(right >= DOCK_MIN_WIDTH - 0.5, "right dock {right}");
    }

    #[test]
    fn the_inner_separator_keeps_the_canvas_wide_enough_too() {
        let mut w = impose();
        // The right dock is dragged as far to the left as it goes, and the left dock to the right.
        let tree = w.dock.main_surface_mut();
        for node in 0..tree.len() {
            if let Node::Horizontal(split) = &mut tree[NodeIndex(node)] {
                split.fraction = if node == 0 { 0.9 } else { 0.01 };
            }
        }
        let (left, main, right) = settled_widths(&mut w, 1440.0);
        assert!(left >= DOCK_MIN_WIDTH - 0.5, "left dock {left}");
        assert!(main >= MAIN_MIN_WIDTH - 0.5, "canvas {main}");
        assert!(right >= DOCK_MIN_WIDTH - 0.5, "right dock {right}");
    }

    /// The widths of the groups of Pages, Canvas and Inspector once `w` is laid out in `width`
    /// with folded groups narrowed.
    fn folded_widths(ctx: &Context, w: &mut Workspace, width: f32) -> (f32, f32, f32) {
        let area = Rect::from_min_size(Pos2::ZERO, vec2(width, 700.0));
        lay_out(
            w.dock.main_surface_mut(),
            NodeIndex::root(),
            area,
            &mut Vec::new(),
        );
        fold_sides(ctx, "impose", w);
        settled_widths(w, width)
    }

    #[test]
    fn a_folded_dock_keeps_its_open_width_when_the_window_grows() {
        let ctx = Context::default();
        let mut w = impose();
        // The left dock is made wider than its standard width first.
        match &mut w.dock.main_surface_mut()[NodeIndex::root()] {
            Node::Horizontal(split) => split.fraction = 0.3,
            other => panic!("{other:?}"),
        }
        let (left, _, _) = settled_widths(&mut w, 1200.0);
        let fold = |w: &mut Workspace, folded: bool| {
            let tree = w.dock.main_surface_mut();
            let (node, _) = tree.find_tab(&PanelId::Structure).unwrap();
            tree[node].set_collapsed(folded);
        };
        fold(&mut w, true);
        folded_widths(&ctx, &mut w, 1200.0);
        // Wider, the folded fraction stands for more than the arrow for a frame.
        let (narrow, _, _) = folded_widths(&ctx, &mut w, 1600.0);
        assert!((narrow - FOLDED_WIDTH).abs() < 1.0, "folded dock {narrow}");
        fold(&mut w, false);
        let (back, _, _) = folded_widths(&ctx, &mut w, 1200.0);
        assert!(
            (back - left).abs() < 1.0,
            "unfolded dock {back}, before {left}"
        );
    }

    #[test]
    fn a_reset_while_a_dock_is_folded_keeps_the_standard_width() {
        let ctx = Context::default();
        let mut w = impose();
        let (standard, _, _) = settled_widths(&mut impose(), 1200.0);
        match &mut w.dock.main_surface_mut()[NodeIndex::root()] {
            Node::Horizontal(split) => split.fraction = 0.3,
            other => panic!("{other:?}"),
        }
        settled_widths(&mut w, 1200.0);
        let tree = w.dock.main_surface_mut();
        let (node, _) = tree.find_tab(&PanelId::Structure).unwrap();
        tree[node].set_collapsed(true);
        folded_widths(&ctx, &mut w, 1200.0);
        // "Reset workspace" puts the standard layout back, open.
        w.dock = w.default_dock.clone();
        let (left, _, _) = folded_widths(&ctx, &mut w, 1200.0);
        assert!(
            (left - standard).abs() < 1.0,
            "dock after the reset {left}, standard {standard}"
        );
    }

    #[test]
    fn a_dock_folded_beside_the_canvas_narrows_to_its_arrow_and_gets_its_width_back() {
        let ctx = Context::default();
        let mut w = impose();
        let (left, main, _) = settled_widths(&mut w, 1200.0);
        let fold = |w: &mut Workspace, folded: bool| {
            let tree = w.dock.main_surface_mut();
            let (node, _) = tree.find_tab(&PanelId::Structure).unwrap();
            tree[node].set_collapsed(folded);
        };
        fold(&mut w, true);
        let (narrow, wide, _) = folded_widths(&ctx, &mut w, 1200.0);
        assert!((narrow - FOLDED_WIDTH).abs() < 1.0, "folded dock {narrow}");
        // The width given up goes to the canvas and the right dock behind the separator.
        assert!(
            wide > main + (left - FOLDED_WIDTH) / 2.0,
            "canvas {wide}, before {main}"
        );
        // A smaller window keeps it narrow, and so does a wider one.
        let (narrow, _, _) = folded_widths(&ctx, &mut w, 1000.0);
        assert!((narrow - FOLDED_WIDTH).abs() < 1.0, "folded dock {narrow}");
        let (narrow, _, _) = folded_widths(&ctx, &mut w, 1440.0);
        assert!((narrow - FOLDED_WIDTH).abs() < 1.0, "folded dock {narrow}");

        fold(&mut w, false);
        let (back, _, _) = folded_widths(&ctx, &mut w, 1200.0);
        assert!(
            (back - left).abs() < 1.0,
            "unfolded dock {back}, before {left}"
        );

        // After a restart the width of the standard layout stands in for the one before.
        fold(&mut w, true);
        folded_widths(&ctx, &mut w, 1200.0);
        fold(&mut w, false);
        let (back, _, _) = folded_widths(&Context::default(), &mut w, 1200.0);
        assert!(
            (back - left).abs() < 1.0,
            "unfolded dock {back}, standard {left}"
        );
    }

    #[test]
    fn a_popout_remembers_its_side_and_docks_back_there() {
        let mut w = impose();
        for (panel, side) in [
            (PanelId::History, Zone::Right),
            (PanelId::Tasks, Zone::Bottom),
            (PanelId::Structure, Zone::Left),
        ] {
            apply(&mut w, Action::Popout(panel));
            assert_eq!(w.windows.last().unwrap().from, side, "{panel:?}");
        }
        // A panel that went to another side is brought back to the side it was popped out from.
        let at = w
            .windows
            .iter()
            .position(|p| p.panels == [PanelId::Structure])
            .unwrap();
        dock_back(&mut w, at);
        assert_eq!(zone(&w, PanelId::Structure), Zone::Left);
        let at = w
            .windows
            .iter()
            .position(|p| p.panels == [PanelId::Tasks])
            .unwrap();
        dock_back(&mut w, at);
        assert_eq!(zone(&w, PanelId::Tasks), Zone::Bottom);
        assert_eq!(w.windows.len(), 1, "the other window stays");
    }

    #[test]
    fn docking_back_works_when_the_side_has_no_dock_any_more() {
        let mut w = impose();
        apply(&mut w, Action::Popout(PanelId::Tasks));
        close(&mut w, PanelId::SheetStrip);
        assert!(
            first_panel_of(&w, Zone::Bottom).is_none(),
            "no bottom dock is left"
        );
        dock_back(&mut w, 0);
        assert_eq!(zone(&w, PanelId::Tasks), Zone::Bottom);
        assert!(w.windows.is_empty());
    }

    #[test]
    fn docking_back_a_window_that_is_not_there_does_nothing() {
        let mut w = impose();
        let before = w.fingerprint();
        dock_back(&mut w, 3);
        assert_eq!(w.fingerprint(), before);
    }

    #[test]
    fn a_panel_is_in_one_window_only() {
        let mut w = impose();
        apply(&mut w, Action::Popout(PanelId::History));
        apply(&mut w, Action::Popout(PanelId::History));
        assert_eq!(w.windows.len(), 1);
    }

    #[test]
    fn add_to_puts_the_panel_in_that_group() {
        let mut w = impose();
        let (node, _) = w.dock.main_surface().find_tab(&PanelId::Tasks).unwrap();
        close(&mut w, PanelId::News);
        let path = NodePath {
            surface: egui_dock::SurfaceIndex::main(),
            node,
        };
        apply(&mut w, Action::AddTo(PanelId::News, path));
        assert_eq!(
            w.dock.main_surface().find_tab(&PanelId::News).unwrap().0,
            node
        );
    }

    #[test]
    fn f6_enters_a_dock_at_its_first_panel() {
        let w = impose();
        assert_eq!(first_panel_of(&w, Zone::Main), Some(PanelId::Canvas));
        assert_eq!(first_panel_of(&w, Zone::Left), Some(PanelId::Pages));
        assert_eq!(first_panel_of(&w, Zone::Right), Some(PanelId::Inspector));
        assert_eq!(first_panel_of(&w, Zone::Bottom), Some(PanelId::SheetStrip));
        let folding = defaults::workspace("folding").unwrap();
        assert_eq!(first_panel_of(&folding, Zone::Left), None);
    }

    #[test]
    fn every_dock_text_has_both_languages() {
        for lang in spork_i18n::Lang::ALL {
            let texts = Texts::new(lang);
            let t = translations(&texts);
            for text in [
                &t.tab_context_menu.close_button,
                &t.tab_context_menu.eject_button,
                &t.leaf.minimize_button,
                &t.accessibility.add_button,
            ] {
                assert!(!text.is_empty());
            }
            for key in [
                "ui-dock-popout",
                "ui-dock-move-to",
                "ui-dock-left",
                "ui-dock-right",
                "ui-dock-bottom",
                "ui-dock-help",
                "ui-dock-all-open",
                "ui-dock-separator",
                "ui-panel-later",
            ] {
                assert!(texts.has(key), "{lang}: {key}");
            }
            assert_ne!(
                t.tab_context_menu.close_button, "Close",
                "{lang}: egui_dock's own English text must be replaced"
            );
        }
    }
}
