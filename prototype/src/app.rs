// SPDX-License-Identifier: GPL-3.0-or-later

//! The application shell: header, tab row, tool options, tool bar, docks, status bar,
//! shortcuts, F6 region cycling and command execution.

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Key, Layout, Margin, Modifiers, Rect,
    RichText, Role, Sense, Stroke, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use egui_dock::{DockArea, DockState, Style};

use crate::canvas;
use crate::icons::{self, Icon};
use crate::model::{Ctx, Region, Tool, Workspace};
use crate::palette;
use crate::panels::{self, PanelId, Viewer};
use crate::sample::{self, CHECKS, CheckTarget};
use crate::state::{Cmd, Fields, State};
use crate::texts;
use crate::tokens::{self, Theme, Tokens, chrome, radius, size, space};
use crate::widgets;

/// The whole prototype.
#[derive(Debug)]
pub struct App {
    /// All state.
    pub st: State,
    docks: Vec<Option<DockState<PanelId>>>,
    applied_theme: Option<Theme>,
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

impl App {
    /// A fresh prototype: dark theme, imposition workspace.
    #[must_use]
    pub fn new() -> Self {
        Self {
            st: State::default(),
            docks: Workspace::ALL.iter().map(|w| panels::layout(*w)).collect(),
            applied_theme: None,
        }
    }

    /// Starts in the given workspace and theme.
    #[must_use]
    pub fn with(workspace: Workspace, theme: Theme) -> Self {
        let mut app = Self::new();
        app.st.workspace = workspace;
        app.st.theme = theme;
        if workspace == Workspace::Pages {
            app.st.select_page(app.st.selection.page);
        }
        app
    }

    /// Before each frame: theme, clock, tasks.
    pub fn logic(&mut self, ctx: &egui::Context) {
        if self.applied_theme != Some(self.st.theme) {
            tokens::apply(ctx, self.st.theme);
            self.applied_theme = Some(self.st.theme);
        }
        self.st.now = ctx.input(|i| i.time);
        let now = self.st.now;
        let before = self.st.tasks.len();
        self.st.tasks.retain(|t| t.progress(now) < 1.0);
        self.st.done_tasks += (before - self.st.tasks.len()) as u32;
        if !self.st.tasks.is_empty() {
            ctx.request_repaint();
        }
    }

    /// One frame.
    pub fn ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.st.regions_prev = std::mem::take(&mut self.st.regions_now);
        self.shortcuts(&ctx);
        let t = tokens::current(&ctx);

        egui::Panel::top("header")
            .exact_size(chrome::HEADER)
            .frame(
                Frame::new()
                    .fill(t.surface_0)
                    .inner_margin(Margin::symmetric(8, 0)),
            )
            .show_separator_line(false)
            .show(ui, |ui| header(ui, &mut self.st, &t));
        egui::Panel::top("tab-row")
            .exact_size(chrome::TAB_ROW)
            .frame(
                Frame::new()
                    .fill(t.surface_0)
                    .inner_margin(Margin::symmetric(8, 0)),
            )
            .show_separator_line(false)
            .show(ui, |ui| tab_row(ui, &mut self.st, &t));
        egui::Panel::top("tool-options")
            .exact_size(chrome::TOOL_OPTIONS)
            .frame(
                Frame::new()
                    .fill(t.surface_1)
                    .inner_margin(Margin::symmetric(8, 0)),
            )
            .show(ui, |ui| tool_options(ui, &mut self.st, &t));
        egui::Panel::bottom("status")
            .exact_size(chrome::STATUS)
            .frame(
                Frame::new()
                    .fill(t.surface_0)
                    .inner_margin(Margin::symmetric(8, 0)),
            )
            .show(ui, |ui| status_bar(ui, &mut self.st, &t));
        let show_toolbar = matches!(
            self.st.workspace,
            Workspace::Impose | Workspace::Pages | Workspace::Output
        );
        egui::Panel::left("toolbar")
            .exact_size(chrome::TOOLBAR)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(t.surface_0)
                    .inner_margin(Margin::symmetric(4, 4)),
            )
            .show(ui, |ui| toolbar(ui, &mut self.st, &t, show_toolbar));
        egui::CentralPanel::default()
            .frame(Frame::new().fill(t.surface_0).inner_margin(Margin::same(0)))
            .show(ui, |ui| self.workspace_area(ui, &t));

        if let Some(cmd) = palette::show(&ctx, &mut self.st) {
            self.st.cmds.push(cmd);
        }
        widgets::paint_focus_ring(&ctx);
        self.st.was_typing = ctx.text_edit_focused();
        self.run_commands(&ctx);
    }

    fn workspace_area(&mut self, ui: &mut Ui, t: &Tokens) {
        let ws = self.st.workspace;
        if ws.is_empty_state() {
            empty_state(ui, ws, t);
            return;
        }
        let activate = self.st.activate.take();
        let Some(dock) = self.docks[ws.index()].as_mut() else {
            return;
        };
        if let Some(panel) = activate
            && let Some(path) = dock.find_tab(&panel)
        {
            let _ = dock.set_active_tab(path);
        }
        let mut style = Style::from_egui(ui.style().as_ref());
        dock_style(&mut style, t);
        let mut viewer = Viewer { st: &mut self.st };
        DockArea::new(dock)
            .style(style)
            .show_close_buttons(false)
            .show_leaf_collapse_buttons(false)
            .show_leaf_close_all_buttons(false)
            .show_inside(ui, &mut viewer);
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        // A text field may have surrendered its focus at the start of this frame (Esc), so the
        // state of the last frame counts too.
        let typing = ctx.text_edit_focused() || self.st.was_typing;
        let palette_open = self.st.palette.is_open();
        // While a text field (or the palette search) is being edited, undo and redo belong to
        // the field: leave those keys in the input for the `TextEdit`.
        let document_keys = !typing && !palette_open;
        let (open_palette, undo, redo, export, new, fit, f6, f6_back) = ctx.input_mut(|i| {
            // Patterns with Shift first: egui ignores an extra Shift when matching, so the
            // plain pattern would take Shift+F6 and Ctrl+Shift+Z as well.
            let f6_back = i.consume_key(Modifiers::SHIFT, Key::F6);
            let redo = document_keys
                && (i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
                    || i.consume_key(Modifiers::COMMAND, Key::Y));
            (
                i.consume_key(Modifiers::COMMAND, Key::K),
                document_keys && i.consume_key(Modifiers::COMMAND, Key::Z),
                redo,
                i.consume_key(Modifiers::COMMAND, Key::E),
                i.consume_key(Modifiers::COMMAND, Key::N),
                i.consume_key(Modifiers::COMMAND, Key::Num0),
                i.consume_key(Modifiers::NONE, Key::F6),
                f6_back,
            )
        });
        if open_palette {
            if palette_open {
                self.st.palette.close(ctx);
            } else {
                self.st.palette.open(ctx);
            }
        }
        if palette_open {
            return;
        }
        if undo {
            self.st.cmds.push(Cmd::Undo);
        }
        if redo {
            self.st.cmds.push(Cmd::Redo);
        }
        if export {
            self.st.cmds.push(Cmd::Export);
        }
        if new {
            self.st.cmds.push(Cmd::NewJob);
        }
        if fit {
            self.st.cmds.push(Cmd::ZoomFit);
        }
        if f6 || f6_back {
            self.cycle_region(ctx, f6_back);
        }
        for (i, ws) in Workspace::ALL.into_iter().enumerate() {
            let key = [
                Key::Num1,
                Key::Num2,
                Key::Num3,
                Key::Num4,
                Key::Num5,
                Key::Num6,
                Key::Num7,
            ][i];
            if ctx.input_mut(|inp| inp.consume_key(Modifiers::COMMAND, key)) {
                self.st.cmds.push(Cmd::Workspace(ws));
            }
        }
        if !typing {
            for tool in Tool::ALL {
                let key = texts::tool_key(tool);
                if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                    self.st.canvas.tool = tool;
                }
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                self.st.shown_source = None;
                if self.st.selection.cell.is_some() {
                    let sheet = self.st.selection.sheet;
                    self.st.select_sheet(sheet);
                }
            }
        }
    }

    fn cycle_region(&mut self, ctx: &egui::Context, backwards: bool) {
        let present: Vec<(Region, egui::Id)> = Region::ALL
            .iter()
            .filter_map(|r| self.st.regions_prev.iter().find(|(p, _)| p == r).copied())
            .collect();
        if present.is_empty() {
            return;
        }
        // The region that holds the focus now, falling back to the last F6 target.
        let focused = ctx.memory(egui::Memory::focused);
        let current = present
            .iter()
            .position(|(_, id)| Some(*id) == focused)
            .or_else(|| {
                self.st
                    .f6_region
                    .and_then(|r| present.iter().position(|(p, _)| *p == r))
            });
        let next = match current {
            None => 0,
            Some(i) if backwards => (i + present.len() - 1) % present.len(),
            Some(i) => (i + 1) % present.len(),
        };
        let (region, id) = present[next];
        self.st.f6_region = Some(region);
        ctx.memory_mut(|m| m.request_focus(id));
    }

    /// Executes the commands raised during the frame.
    pub fn run_commands(&mut self, ctx: &egui::Context) {
        let cmds = std::mem::take(&mut self.st.cmds);
        for cmd in cmds {
            self.execute(ctx, cmd);
        }
    }

    /// Executes one command.
    #[allow(clippy::needless_pass_by_value)]
    pub fn execute(&mut self, ctx: &egui::Context, cmd: Cmd) {
        let st = &mut self.st;
        match cmd {
            Cmd::Workspace(ws) => {
                st.workspace = ws;
                if ws == Workspace::Pages && st.selection.ctx != Ctx::Page {
                    st.select_page(st.selection.page);
                }
                st.canvas.fit = true;
            }
            Cmd::ToggleTheme => st.theme = st.theme.toggled(),
            Cmd::Export => {
                st.start_export();
                if matches!(st.workspace, Workspace::Impose | Workspace::Output) {
                    st.activate = Some(PanelId::Tasks);
                }
                ctx.request_repaint();
            }
            Cmd::Undo => {
                st.fields.undo();
            }
            Cmd::Redo => {
                st.fields.redo();
            }
            Cmd::ZoomFit => st.canvas.fit = true,
            Cmd::ShowPanel(panel) => {
                st.workspace = panel.home(st.workspace);
                st.activate = Some(panel);
                if panel == PanelId::Canvas {
                    st.canvas.fit = true;
                }
            }
            Cmd::FocusField(id) => {
                st.workspace = PanelId::Inspector.home(st.workspace);
                st.activate = Some(PanelId::Inspector);
                st.selection.ctx = id.0;
                if id.0 == Ctx::Sheet {
                    st.selection.cell = None;
                }
                st.focus_field = Some(id);
                if let Some(spec) = crate::state::spec(id) {
                    st.open_section = Some((id.0, spec.section));
                }
            }
            Cmd::SelectSheet(sheet) => {
                if !matches!(st.workspace, Workspace::Impose | Workspace::Output) {
                    st.workspace = Workspace::Impose;
                }
                st.select_sheet(sheet);
                st.preview_sheet = sheet;
                st.canvas.fit = true;
            }
            Cmd::StepSheet(step) => {
                let count = sample::SHEET_COUNT as isize;
                let next = (st.selection.sheet as isize + step).rem_euclid(count) as usize;
                st.select_sheet(next);
            }
            Cmd::NewJob => {
                st.workspace = Workspace::Start;
                st.quick = crate::state::QuickStart::default();
            }
            Cmd::Adopt => {
                st.fields = Fields::default();
                st.selection = crate::model::Selection::default();
                st.workspace = Workspace::Impose;
                st.canvas.fit = true;
                st.notice = Some(texts::ADOPTED.to_owned());
            }
            Cmd::OpenRecent(i) => {
                if i == 0 {
                    st.workspace = Workspace::Impose;
                } else {
                    st.notice = Some(texts::recent_not_loaded(sample::RECENTS[i].name));
                }
            }
            Cmd::Jump(target) => self.jump(target),
            Cmd::OpenPalette => st.palette.open(ctx),
            Cmd::Side(side) => {
                st.canvas.side = side;
                st.canvas.fit = true;
            }
        }
    }

    fn jump(&mut self, target: CheckTarget) {
        let st = &mut self.st;
        match target {
            CheckTarget::Page17 => {
                if st.workspace == Workspace::Pages {
                    st.select_page(sample::NO_BLEED_PAGE);
                } else {
                    st.workspace = Workspace::Impose;
                    let sheet = sample::sheet_of_page(sample::NO_BLEED_PAGE);
                    if let Some(cell) = sample::cell_of_page(sheet, sample::NO_BLEED_PAGE) {
                        st.select_cell(sheet, cell);
                    }
                    st.canvas.side = crate::model::SideView::Front;
                    st.activate = Some(PanelId::Inspector);
                }
            }
            CheckTarget::Sheet2Usage => {
                if st.workspace != Workspace::Impose {
                    st.workspace = Workspace::Impose;
                }
                st.select_sheet(1);
                st.activate = Some(PanelId::Inspector);
            }
            CheckTarget::SpotColor => {
                st.set_ctx(Ctx::Job);
                st.notice = Some(texts::SPOT_NOTICE.to_owned());
            }
        }
    }
}

fn dock_style(style: &mut Style, t: &Tokens) {
    style.main_surface_border_stroke = Stroke::NONE;
    style.dock_area_padding = Some(Margin::same(0));
    style.separator.width = 4.0;
    style.separator.color_idle = t.surface_0;
    style.separator.color_hovered = t.accent;
    style.separator.color_dragged = t.accent;
    style.tab_bar.bg_fill = t.surface_0;
    style.tab_bar.hline_color = t.border;
    style.tab_bar.height = 28.0;
    style.tab.tab_body.bg_fill = t.surface_1;
    style.tab.tab_body.stroke = Stroke::NONE;
    style.tab.tab_body.inner_margin = Margin::same(0);
    style.tab.hline_below_active_tab_name = false;
    for interaction in [
        &mut style.tab.active,
        &mut style.tab.active_with_kb_focus,
        &mut style.tab.focused,
        &mut style.tab.focused_with_kb_focus,
    ] {
        interaction.bg_fill = t.surface_1;
        interaction.text_color = t.accent;
        interaction.outline_color = t.border;
    }
    for interaction in [
        &mut style.tab.inactive,
        &mut style.tab.inactive_with_kb_focus,
    ] {
        interaction.bg_fill = t.surface_0;
        interaction.text_color = t.text_secondary;
        interaction.outline_color = Color32::TRANSPARENT;
    }
    style.tab.hovered.bg_fill = t.surface_2;
    style.tab.hovered.text_color = t.text_primary;
    style.tab.hovered.outline_color = t.border;
}

fn landmark(ui: &mut Ui, st: &mut State, region: Region, rect: Rect) {
    let id = egui::Id::unique(("landmark", region));
    let response = ui.interact(rect, id, Sense::focusable_noninteractive());
    response.widget_info(|| WidgetInfo::labeled(Role::Region, true, texts::region_name(region)));
    st.regions_now.push((region, id));
}

fn menu_item(ui: &mut Ui, label: &str, shortcut: &str, enabled: bool) -> bool {
    let mut button = egui::Button::new(label);
    if !shortcut.is_empty() {
        button = button.shortcut_text(shortcut);
    }
    let clicked = ui.add_enabled(enabled, button).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

fn header(ui: &mut Ui, st: &mut State, t: &Tokens) {
    landmark(ui, st, Region::Header, ui.max_rect());
    ui.horizontal_centered(|ui| {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(texts::MENU_FILE, |ui| {
                if menu_item(ui, texts::CMD_NEW, texts::SC_NEW, true) {
                    st.cmds.push(Cmd::NewJob);
                }
                if menu_item(ui, texts::MENU_OPEN_SAMPLE, "", true) {
                    st.cmds.push(Cmd::Adopt);
                }
                menu_item(ui, texts::MENU_OPEN, texts::SC_OPEN, false);
                menu_item(ui, texts::MENU_SAVE, texts::SC_SAVE, false);
                ui.separator();
                if menu_item(ui, texts::CMD_EXPORT, texts::SC_EXPORT, true) {
                    st.cmds.push(Cmd::Export);
                }
                ui.separator();
                if menu_item(ui, texts::MENU_QUIT, "", true) {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button(texts::MENU_EDIT, |ui| {
                if menu_item(ui, texts::CMD_UNDO, texts::SC_UNDO, st.fields.can_undo()) {
                    st.cmds.push(Cmd::Undo);
                }
                if menu_item(ui, texts::CMD_REDO, texts::SC_REDO, st.fields.can_redo()) {
                    st.cmds.push(Cmd::Redo);
                }
                ui.separator();
                for name in [texts::MENU_CUT, texts::MENU_COPY, texts::MENU_PASTE] {
                    menu_item(ui, name, "", false);
                }
            });
            ui.menu_button(texts::MENU_JOB, |ui| {
                for name in [texts::MENU_JOB_PROPERTIES, texts::MENU_ADD_SOURCE] {
                    menu_item(ui, name, "", false);
                }
            });
            ui.menu_button(texts::MENU_PAGES, |ui| {
                for name in [texts::MENU_ASSIGN, texts::MENU_ROTATE] {
                    menu_item(ui, name, "", false);
                }
            });
            ui.menu_button(texts::MENU_SHEET, |ui| {
                if menu_item(ui, texts::CMD_NEXT_SHEET, "", true) {
                    st.cmds.push(Cmd::StepSheet(1));
                }
                if menu_item(ui, texts::CMD_PREVIOUS_SHEET, "", true) {
                    st.cmds.push(Cmd::StepSheet(-1));
                }
                ui.separator();
                for sheet in 0..sample::SHEET_COUNT {
                    if menu_item(ui, &texts::sheet_title(sheet), "", true) {
                        st.cmds.push(Cmd::SelectSheet(sheet));
                    }
                }
                ui.separator();
                menu_item(ui, texts::MENU_ADD_SHEET, "", false);
            });
            ui.menu_button(texts::MENU_MARKS, |ui| {
                for name in [texts::MENU_MARK_SET, texts::MENU_ADD_MARK] {
                    menu_item(ui, name, "", false);
                }
            });
            ui.menu_button(texts::MENU_VIEW, |ui| {
                if menu_item(ui, &texts::theme_title(st.theme), "", true) {
                    st.cmds.push(Cmd::ToggleTheme);
                }
                if menu_item(ui, texts::CMD_ZOOM_FIT, texts::SC_ZOOM_FIT, true) {
                    st.cmds.push(Cmd::ZoomFit);
                }
                ui.separator();
                for (name, side) in [
                    (texts::CMD_SIDE_FRONT, crate::model::SideView::Front),
                    (texts::CMD_SIDE_BACK, crate::model::SideView::Back),
                    (texts::CMD_SIDE_BOTH, crate::model::SideView::Both),
                ] {
                    if menu_item(ui, name, "", true) {
                        st.cmds.push(Cmd::Side(side));
                    }
                }
                ui.separator();
                if menu_item(ui, texts::MENU_PALETTE, texts::SC_PALETTE, true) {
                    st.cmds.push(Cmd::OpenPalette);
                }
            });
            ui.menu_button(texts::MENU_WINDOW, |ui| {
                for (i, ws) in Workspace::ALL.into_iter().enumerate() {
                    if menu_item(ui, texts::workspace_name(ws), texts::SC_WORKSPACES[i], true) {
                        st.cmds.push(Cmd::Workspace(ws));
                    }
                }
                ui.separator();
                for panel in [
                    PanelId::Inspector,
                    PanelId::Checks,
                    PanelId::Structure,
                    PanelId::SheetBar,
                    PanelId::Tasks,
                ] {
                    if menu_item(ui, texts::panel_title(panel), "", true) {
                        st.cmds.push(Cmd::ShowPanel(panel));
                    }
                }
            });
            ui.menu_button(texts::MENU_AUTOMATION, |ui| {
                for name in [texts::MENU_HOTFOLDER, texts::MENU_PROCESSES] {
                    menu_item(ui, name, "", false);
                }
            });
            ui.menu_button(texts::MENU_HELP, |ui| {
                for name in [texts::MENU_MANUAL, texts::MENU_ABOUT] {
                    menu_item(ui, name, "", false);
                }
            });
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(texts::PROTOTYPE_TAG)
                    .size(size::SM)
                    .color(t.text_secondary),
            );
        });
    });
}

fn tab_row(ui: &mut Ui, st: &mut State, t: &Tokens) {
    let width = ui.available_width();
    let compact = width < 1300.0;
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = space::S1;
        // Document tabs.
        for (i, name) in texts::DOC_TABS.iter().enumerate() {
            let changed = i == 0;
            let active = st.doc == i;
            let label = if changed {
                format!("{name} ●")
            } else {
                (*name).to_owned()
            };
            let galley = ui.painter().layout_no_wrap(
                label.clone(),
                FontId::proportional(size::MD),
                if active {
                    t.text_primary
                } else {
                    t.text_secondary
                },
            );
            let (rect, response) =
                ui.allocate_exact_size(vec2(galley.size().x + 24.0, 28.0), Sense::click());
            let accessible = texts::doc_tab_name(name, changed);
            response
                .widget_info(|| WidgetInfo::selected(Role::Tab, true, active, accessible.clone()));
            let fill = if active {
                t.surface_1
            } else if response.hovered() {
                t.surface_2
            } else {
                Color32::TRANSPARENT
            };
            ui.painter().rect_filled(
                rect,
                CornerRadius {
                    nw: 6,
                    ne: 6,
                    sw: 0,
                    se: 0,
                },
                fill,
            );
            ui.painter().galley(
                rect.center() - galley.size() / 2.0,
                galley,
                if active {
                    t.text_primary
                } else {
                    t.text_secondary
                },
            );
            if response.clicked() {
                if i == 0 {
                    st.doc = 0;
                } else {
                    st.notice = Some(texts::recent_not_loaded(name));
                }
            }
        }
        if widgets::icon_button(ui, Icon::Plus, texts::NEW_TAB, texts::NEW_TAB_TIP).clicked() {
            st.cmds.push(Cmd::NewJob);
        }
        ui.add_space(if compact { space::S2 } else { space::S4 });
        // Workspaces.
        for ws in Workspace::ALL {
            let active = st.workspace == ws;
            let name = texts::workspace_name(ws);
            let galley = ui.painter().layout_no_wrap(
                name.to_owned(),
                if active {
                    tokens::semibold_font(size::MD)
                } else {
                    FontId::proportional(size::MD)
                },
                if active { t.accent } else { t.text_primary },
            );
            let pad = if compact { 14.0 } else { 20.0 };
            let (rect, response) =
                ui.allocate_exact_size(vec2(galley.size().x + pad, 30.0), Sense::click());
            response.widget_info(|| {
                WidgetInfo::selected(Role::Tab, true, active, texts::workspace_tab_name(name))
            });
            if response.hovered() && !active {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(radius::FIELD), t.surface_2);
            }
            ui.painter().galley(
                rect.center() - galley.size() / 2.0,
                galley,
                if active { t.accent } else { t.text_primary },
            );
            if active {
                ui.painter().line_segment(
                    [
                        rect.left_bottom() + vec2(4.0, -1.0),
                        rect.right_bottom() + vec2(-4.0, -1.0),
                    ],
                    Stroke::new(2.0, t.accent),
                );
            }
            if response.clicked() {
                st.cmds.push(Cmd::Workspace(ws));
            }
        }
        // Right side.
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::primary_button(ui, texts::EXPORT_BUTTON).clicked() {
                st.cmds.push(Cmd::Export);
            }
            ui.add_space(space::S2);
            let (w, warnings) = (
                CHECKS
                    .iter()
                    .filter(|c| c.severity == crate::model::Severity::Warning)
                    .count(),
                CHECKS.len(),
            );
            let _ = w;
            let badge_text = format!("⚠ {warnings}");
            let badge = ui.add(
                egui::Button::new(RichText::new(&badge_text).color(t.warning))
                    .fill(t.surface_2)
                    .min_size(vec2(0.0, 24.0)),
            );
            badge.widget_info(|| {
                WidgetInfo::labeled(Role::Button, true, texts::checks_badge_name(warnings))
            });
            if badge.on_hover_text(texts::CHECKS_BADGE_TIP).clicked() {
                st.cmds.push(Cmd::ShowPanel(PanelId::Checks));
            }
            ui.add_space(space::S2);
            if widgets::icon_button(ui, Icon::Redo, texts::CMD_REDO, texts::CMD_REDO).clicked()
                && st.fields.can_redo()
            {
                st.cmds.push(Cmd::Redo);
            }
            if widgets::icon_button(ui, Icon::Undo, texts::CMD_UNDO, texts::CMD_UNDO).clicked()
                && st.fields.can_undo()
            {
                st.cmds.push(Cmd::Undo);
            }
            ui.add_space(space::S2);
            search_button(ui, st, t, compact);
        });
    });
}

fn search_button(ui: &mut Ui, st: &mut State, t: &Tokens, compact: bool) {
    let width = if compact { 150.0 } else { 240.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 26.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, texts::PALETTE_OPEN));
    let response = response.on_hover_text(texts::PALETTE_OPEN);
    let fill = if response.hovered() {
        t.surface_3
    } else {
        t.surface_2
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(radius::FIELD), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(radius::FIELD),
        Stroke::new(1.0, t.border_strong),
        egui::StrokeKind::Inside,
    );
    icons::paint(
        ui.painter(),
        Icon::Search,
        Rect::from_center_size(rect.left_center() + vec2(14.0, 0.0), vec2(14.0, 14.0)),
        t.text_secondary,
        1.5,
    );
    ui.painter().text(
        rect.left_center() + vec2(28.0, 0.0),
        Align2::LEFT_CENTER,
        if compact {
            texts::SEARCH_SHORT
        } else {
            texts::SEARCH_PLACEHOLDER
        },
        FontId::proportional(size::SM),
        t.text_secondary,
    );
    if !compact {
        ui.painter().text(
            rect.right_center() - vec2(8.0, 0.0),
            Align2::RIGHT_CENTER,
            texts::SC_PALETTE,
            FontId::proportional(size::SM),
            t.text_secondary,
        );
    }
    if response.clicked() {
        st.cmds.push(Cmd::OpenPalette);
    }
}

fn tool_options(ui: &mut Ui, st: &mut State, t: &Tokens) {
    if !matches!(
        st.workspace,
        Workspace::Impose | Workspace::Pages | Workspace::Output
    ) {
        ui.horizontal_centered(|ui| {
            ui.label(widgets::secondary(ui, texts::NO_TOOL_OPTIONS));
        });
        return;
    }
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = space::S2;
        match st.canvas.tool {
            Tool::Select => {
                ui.add_enabled_ui(false, |ui| {
                    for (icon, name) in [
                        (Icon::AlignLeft, texts::ALIGN_LEFT),
                        (Icon::AlignCenter, texts::ALIGN_CENTER),
                        (Icon::Distribute, texts::DISTRIBUTE),
                    ] {
                        widgets::icon_button(ui, icon, name, texts::NEEDS_MULTI);
                    }
                });
                ui.label(widgets::secondary(ui, texts::NEEDS_MULTI));
                ui.separator();
                let snap = widgets::icon_button_sized(
                    ui,
                    Icon::Snap,
                    16.0,
                    texts::SNAP,
                    texts::SNAP_TIP,
                    st.canvas.snap,
                );
                if snap.clicked() {
                    st.canvas.snap = !st.canvas.snap;
                }
                ui.label(widgets::secondary(
                    ui,
                    if st.canvas.snap {
                        texts::SNAP_ON
                    } else {
                        texts::SNAP_OFF
                    },
                ));
                ui.separator();
                let l = ui.label(widgets::secondary(ui, texts::UNIT));
                let current = texts::UNITS[st.canvas.unit];
                let combo = egui::ComboBox::from_id_salt("unit")
                    .selected_text(current)
                    .width(56.0)
                    .show_ui(ui, |ui| {
                        for (i, u) in texts::UNITS.iter().enumerate() {
                            ui.selectable_value(&mut st.canvas.unit, i, *u);
                        }
                    });
                combo.response.widget_info(|| {
                    let mut info = WidgetInfo::labeled(Role::ComboBox, true, texts::UNIT);
                    info.current_text_value = Some(current.to_owned());
                    info
                });
                let _ = l;
            }
            Tool::Zoom => {
                if ui.button(texts::CMD_ZOOM_FIT).clicked() {
                    st.cmds.push(Cmd::ZoomFit);
                }
                ui.label(widgets::secondary(ui, texts::ZOOM_HINT));
            }
            Tool::Hand => {
                ui.label(widgets::secondary(ui, texts::HAND_HINT));
            }
            other => {
                ui.label(widgets::secondary(ui, texts::tool_no_function(other)));
            }
        }
    });
    let _ = t;
}

fn toolbar(ui: &mut Ui, st: &mut State, t: &Tokens, visible: bool) {
    landmark(ui, st, Region::Toolbar, ui.max_rect());
    if !visible {
        return;
    }
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for tool in Tool::ALL {
            let active = st.canvas.tool == tool;
            let name = texts::tool_name(tool);
            let tip = texts::tool_tip(tool);
            let (rect, response) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
            let response = response.on_hover_text(tip);
            response.widget_info(|| {
                let mut info = WidgetInfo::selected(Role::Button, true, active, name);
                info.selected = Some(active);
                info
            });
            let fill = if active {
                t.accent
            } else if response.hovered() {
                t.surface_3
            } else {
                Color32::TRANSPARENT
            };
            ui.painter()
                .rect_filled(rect, CornerRadius::same(radius::FIELD), fill);
            icons::paint(
                ui.painter(),
                texts::tool_icon(tool),
                Rect::from_center_size(rect.center(), vec2(20.0, 20.0)),
                if active { t.on_accent } else { t.text_primary },
                1.5,
            );
            if response.clicked() {
                st.canvas.tool = tool;
            }
        }
    });
}

fn status_bar(ui: &mut Ui, st: &mut State, t: &Tokens) {
    landmark(ui, st, Region::Status, ui.max_rect());
    let text = |ui: &mut Ui, s: String| {
        ui.label(RichText::new(s).size(size::SM).color(t.text_secondary));
    };
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = space::S4;
        let message = st
            .notice
            .clone()
            .unwrap_or_else(|| texts::STATUS_HINT.to_owned());
        let hint = ui.add(
            egui::Label::new(RichText::new(&message).size(size::SM).color(
                if st.notice.is_some() {
                    t.info
                } else {
                    t.text_secondary
                },
            ))
            .truncate(),
        );
        hint.widget_info(|| WidgetInfo::labeled(Role::Label, true, message.clone()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let tasks = if st.tasks.is_empty() {
                texts::TASKS_NONE.to_owned()
            } else {
                texts::tasks_running(st.tasks.len())
            };
            text(ui, texts::background_tasks(&tasks));
            text(ui, texts::SOURCES_OK.to_owned());
            status_counts(ui, t);
            text(ui, texts::status_usage(sample::UTILISATION));
            text(ui, texts::status_sheets(sample::SHEET_COUNT));
            text(ui, texts::status_zoom(st.canvas.zoom_percent));
            let pointer = canvas::pointer_text(st);
            let (rect, _) = ui.allocate_exact_size(vec2(150.0, 16.0), Sense::hover());
            ui.painter().text(
                rect.right_center(),
                Align2::RIGHT_CENTER,
                pointer,
                FontId::proportional(size::SM),
                t.text_secondary,
            );
        });
    });
}

fn status_counts(ui: &mut Ui, t: &Tokens) {
    let warnings = CHECKS
        .iter()
        .filter(|c| c.severity == crate::model::Severity::Warning)
        .count();
    let infos = CHECKS.len() - warnings;
    let (rect, response) = ui.allocate_exact_size(vec2(64.0, 16.0), Sense::hover());
    response.widget_info(|| {
        WidgetInfo::labeled(
            Role::Label,
            true,
            texts::status_counts_name(warnings, infos),
        )
    });
    let font = FontId::proportional(size::SM);
    let p = ui.painter();
    p.text(
        rect.left_center(),
        Align2::LEFT_CENTER,
        format!("⚠ {warnings}"),
        font.clone(),
        t.warning,
    );
    icons::paint(
        p,
        Icon::Info,
        Rect::from_center_size(rect.left_center() + vec2(40.0, 0.0), vec2(14.0, 14.0)),
        t.info,
        1.5,
    );
    p.text(
        rect.left_center() + vec2(50.0, 0.0),
        Align2::LEFT_CENTER,
        infos.to_string(),
        font,
        t.info,
    );
}

fn empty_state(ui: &mut Ui, ws: Workspace, t: &Tokens) {
    let rect = ui.max_rect();
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, t.surface_1);
    ui.ctx().accesskit_node_builder(ui.unique_id(), |n| {
        n.set_role(Role::Group);
        n.set_label(texts::workspace_name(ws));
    });
    let icon = match ws {
        Workspace::Marks => Icon::Marks,
        Workspace::Folds => Icon::Folds,
        _ => Icon::Automation,
    };
    let mut inner = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_center_size(rect.center(), vec2(480.0, 220.0)))
            .layout(Layout::top_down(Align::Center)),
    );
    let (icon_rect, _) = inner.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
    icons::paint(inner.painter(), icon, icon_rect, t.text_secondary, 2.0);
    inner.add_space(12.0);
    inner.label(widgets::strong(texts::NOT_IN_PROTOTYPE_TITLE, size::XL));
    inner.add_space(4.0);
    inner.label(widgets::strong(texts::workspace_name(ws), size::LG));
    inner.add_space(4.0);
    inner.add(
        egui::Label::new(RichText::new(texts::empty_purpose(ws)).color(t.text_secondary)).wrap(),
    );
    let _ = pos2(0.0, 0.0);
}
