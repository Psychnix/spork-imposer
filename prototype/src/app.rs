// SPDX-License-Identifier: GPL-3.0-or-later

//! The application shell: header, tab row, tool options, tool bar, docks, status bar,
//! shortcuts, F6 region cycling and command execution.

use egui::{Color32, Frame, Key, Margin, Modifiers, Role, Stroke, Ui, WidgetInfo};
use egui_dock::{DockArea, DockState, Style, TabViewer};

use crate::icons::Icon;
use crate::lang;
use crate::menu;
use crate::model::{Ctx, Region, Tool, Workspace};
use crate::palette;
use crate::panels::{self, PanelId, Viewer};
use crate::sample::{self, CheckTarget};
use crate::shell;
use crate::state::{Cmd, Fields, State};
use crate::texts;
use crate::tokens::{self, Accent, Theme, Tokens, chrome, space};
use crate::widgets;

/// The whole prototype.
#[derive(Debug)]
pub struct App {
    /// All state.
    pub st: State,
    docks: Vec<DockState<PanelId>>,
    applied_theme: Option<(Theme, Accent)>,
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
        app.st.doc_workspace[0] = workspace;
        if workspace == Workspace::Pages {
            app.st.select_page(app.st.selection.page);
        }
        app
    }

    /// Starts in the given workspace, theme and accent colour.
    #[must_use]
    pub fn with_accent(workspace: Workspace, theme: Theme, accent: Accent) -> Self {
        let mut app = Self::with(workspace, theme);
        match theme {
            Theme::Dark => app.st.accent_dark = accent,
            Theme::Light => app.st.accent_light = accent,
        }
        app
    }

    /// Before each frame: theme, clock, tasks.
    pub fn logic(&mut self, ctx: &egui::Context) {
        let look = (self.st.theme, self.st.accent());
        if self.applied_theme != Some(look) {
            tokens::apply(ctx, look.0, look.1);
            self.applied_theme = Some(look);
        }
        lang::set(self.st.lang);
        let scale = self.st.ui_scale as f32 / 100.0;
        if (ctx.zoom_factor() - scale).abs() > f32::EPSILON {
            ctx.set_zoom_factor(scale);
        }
        self.st.now = ctx.input(|i| i.time);
        let now = self.st.now;
        let mut finished = 0;
        for task in &mut self.st.tasks {
            if !task.done && task.fixed.is_none() && task.progress(now) >= 1.0 {
                task.done = true;
                finished += 1;
            }
        }
        self.st.done_tasks += finished;
        // Running tasks first, the newest first; at most 50 are kept.
        self.st.tasks.sort_by_key(|t| t.done);
        self.st.tasks.truncate(50);
        if self
            .st
            .tasks
            .iter()
            .any(|t| t.running() && t.fixed.is_none())
        {
            ctx.request_repaint();
        }
        if self.st.quit {
            self.st.quit = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.st.reset_layout {
            self.st.reset_layout = false;
            self.docks = Workspace::ALL.iter().map(|w| panels::layout(*w)).collect();
        }
    }

    /// One frame.
    pub fn ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        lang::set(self.st.lang);
        self.st.regions_prev = std::mem::take(&mut self.st.regions_now);
        self.shortcuts(&ctx);
        let t = tokens::current(&ctx);
        let focus = self.st.focus_mode;

        let bar = |fill| {
            Frame::new()
                .fill(fill)
                .inner_margin(Margin::symmetric(8, 0))
        };
        if !focus {
            egui::Panel::top("header")
                .exact_size(chrome::HEADER)
                .frame(bar(t.surface_0))
                .show_separator_line(false)
                .show(ui, |ui| shell::menu_row(ui, &mut self.st, &t));
            egui::Panel::top("document-row")
                .exact_size(chrome::DOC_ROW)
                .frame(bar(t.surface_0))
                .show_separator_line(false)
                .show(ui, |ui| shell::document_row(ui, &mut self.st, &t));
            egui::Panel::top("workspace-row")
                .exact_size(chrome::WORKSPACE_ROW)
                .frame(bar(t.surface_0))
                .show_separator_line(false)
                .show(ui, |ui| shell::workspace_row(ui, &mut self.st, &t));
            egui::Panel::top("tool-options")
                .exact_size(chrome::TOOL_OPTIONS)
                .frame(bar(t.surface_1))
                .show(ui, |ui| tool_options(ui, &mut self.st, &t));
        }
        egui::Panel::bottom("status")
            .exact_size(chrome::STATUS)
            .frame(bar(t.surface_0))
            .show(ui, |ui| shell::status_bar(ui, &mut self.st, &t));
        if !focus {
            egui::Panel::left("toolbar")
                .exact_size(chrome::TOOLBAR)
                .resizable(false)
                .frame(
                    Frame::new()
                        .fill(t.surface_0)
                        .inner_margin(Margin::symmetric(4, 4)),
                )
                .show(ui, |ui| shell::toolbar(ui, &mut self.st, &t));
        }
        egui::CentralPanel::default()
            .frame(Frame::new().fill(t.surface_0).inner_margin(Margin::same(0)))
            .show(ui, |ui| self.workspace_area(ui, &t));

        shell::toasts(&ctx, &mut self.st);
        shell::settings_window(&ctx, &mut self.st);
        crate::pages::move_dialog(&ctx, &mut self.st);
        if let Some(cmd) = palette::show(&ctx, &mut self.st) {
            self.st.cmds.push(cmd);
        }
        widgets::paint_focus_ring(&ctx);
        self.st.was_typing = ctx.text_edit_focused();
        self.run_commands(&ctx);
    }

    fn workspace_area(&mut self, ui: &mut Ui, t: &Tokens) {
        let ws = self.st.workspace;
        if self.st.focus_mode {
            // Focus mode hides the docks and shows only the main panel of the workspace.
            let mut panel = panels::main_panel(ws);
            Frame::new()
                .fill(t.surface_1)
                .show(ui, |ui| Viewer { st: &mut self.st }.ui(ui, &mut panel));
            return;
        }
        let activate = self.st.activate.take();
        let dock = &mut self.docks[ws.index()];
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
        // Workspaces: Ctrl+Alt+1 .. 7 (`shell.md` 4.2).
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
            if ctx.input_mut(|inp| inp.consume_key(Modifiers::COMMAND | Modifiers::ALT, key)) {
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
            // View modes `1` .. `7` and the sheet keys without a text focus.
            for (i, mode) in crate::view::ViewMode::ALL.into_iter().enumerate() {
                let key = [
                    Key::Num1,
                    Key::Num2,
                    Key::Num3,
                    Key::Num4,
                    Key::Num5,
                    Key::Num6,
                    Key::Num7,
                ][i];
                if mode != crate::view::ViewMode::Separations
                    && ctx.input_mut(|inp| inp.consume_key(Modifiers::NONE, key))
                {
                    self.st.cmds.push(Cmd::Menu(leak_mode_id(mode), 0));
                }
            }
            for (key, id) in [
                (Key::PageDown, "sheet.next"),
                (Key::PageUp, "sheet.previous"),
                (Key::Home, "sheet.first"),
                (Key::End, "sheet.last"),
                (Key::F, "sheet.flip"),
            ] {
                if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                    self.st.cmds.push(Cmd::Menu(id, 0));
                }
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Space)) {
                self.st.cmds.push(Cmd::Menu("view.focus_mode", 0));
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
                let doc = st.doc;
                st.doc_workspace[doc] = ws;
                if ws == Workspace::Pages && st.selection.ctx != Ctx::Page {
                    st.select_page(st.selection.page);
                }
                if ws == Workspace::Marks {
                    st.selection.ctx = Ctx::Mark;
                    st.library_tab = 1;
                } else if ws == Workspace::Start {
                    st.library_tab = 0;
                }
                st.canvas.fit = true;
            }
            Cmd::SwitchDoc(i) => {
                st.doc = i;
                st.workspace = st.doc_workspace[i];
            }
            Cmd::Menu(id, arg) => menu::run(st, id, arg),
            Cmd::OpenMoveDialog => {
                st.workspace = Workspace::Pages;
                st.move_dialog = Some(crate::state::MoveDialog {
                    page: st.selection.page,
                    target: (st
                        .page_order
                        .iter()
                        .position(|p| *p == st.selection.page)
                        .unwrap_or(0)
                        + 1)
                    .to_string(),
                    focused: false,
                });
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
                st.doc = 1;
                st.doc_workspace[1] = Workspace::Start;
                st.workspace = Workspace::Start;
                st.quick = crate::state::QuickStart::default();
            }
            Cmd::Adopt => {
                st.fields = Fields::default();
                st.selection = crate::model::Selection::default();
                st.workspace = Workspace::Impose;
                st.canvas.fit = true;
                st.notice = Some(texts::ADOPTED.s().to_owned());
            }
            Cmd::OpenRecent(i) => {
                if i == 0 {
                    st.workspace = Workspace::Impose;
                } else {
                    st.notice = Some(texts::recent_not_loaded(sample::RECENTS[i].name));
                }
            }
            Cmd::Jump(target) => self.jump(target),
            Cmd::Fix(target) => {
                let next = match target {
                    CheckTarget::Page17 => Cmd::FocusField((self.st.selection.ctx, "Anschnitt")),
                    CheckTarget::Sheet2Usage => Cmd::ShowPanel(PanelId::Suggestions),
                    CheckTarget::SpotColor => Cmd::Workspace(Workspace::Output),
                };
                self.st.cmds.push(next);
            }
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
                st.notice = Some(texts::SPOT_NOTICE.s().to_owned());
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
        interaction.text_color = t.text_primary;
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

fn tool_options(ui: &mut Ui, st: &mut State, t: &Tokens) {
    if !matches!(
        st.workspace,
        Workspace::Impose | Workspace::Pages | Workspace::Output
    ) {
        ui.horizontal_centered(|ui| {
            ui.label(widgets::secondary(ui, texts::NO_TOOL_OPTIONS.s()));
        });
        return;
    }
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = space::S2;
        match st.canvas.tool {
            Tool::Select => {
                ui.add_enabled_ui(false, |ui| {
                    for (icon, name) in [
                        (Icon::AlignLeft, texts::ALIGN_LEFT.s()),
                        (Icon::AlignCenter, texts::ALIGN_CENTER.s()),
                        (Icon::Distribute, texts::DISTRIBUTE.s()),
                    ] {
                        widgets::icon_button(ui, icon, name, texts::NEEDS_MULTI.s());
                    }
                });
                ui.label(widgets::secondary(ui, texts::NEEDS_MULTI.s()));
                ui.separator();
                let snap = widgets::icon_button_sized(
                    ui,
                    Icon::Snap,
                    16.0,
                    texts::SNAP.s(),
                    texts::SNAP_TIP.s(),
                    st.canvas.snap,
                );
                if snap.clicked() {
                    st.canvas.snap = !st.canvas.snap;
                }
                ui.label(widgets::secondary(
                    ui,
                    if st.canvas.snap {
                        texts::SNAP_ON.s()
                    } else {
                        texts::SNAP_OFF.s()
                    },
                ));
                ui.separator();
                let l = ui.label(widgets::secondary(ui, texts::UNIT.s()));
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
                    let mut info = WidgetInfo::labeled(Role::ComboBox, true, texts::UNIT.s());
                    info.current_text_value = Some(current.to_owned());
                    info
                });
                let _ = l;
            }
            Tool::Zoom => {
                if ui.button(texts::CMD_ZOOM_FIT.s()).clicked() {
                    st.cmds.push(Cmd::ZoomFit);
                }
                ui.label(widgets::secondary(ui, texts::ZOOM_HINT.s()));
            }
            Tool::Hand => {
                ui.label(widgets::secondary(ui, texts::HAND_HINT.s()));
            }
            other => {
                ui.label(widgets::secondary(ui, texts::tool_no_function(other)));
            }
        }
    });
    let _ = t;
}

fn leak_mode_id(mode: crate::view::ViewMode) -> &'static str {
    match mode {
        crate::view::ViewMode::Sheet => "view.mode.sheet",
        crate::view::ViewMode::Overview => "view.mode.overview",
        crate::view::ViewMode::Reader => "view.mode.reader",
        crate::view::ViewMode::Scheme => "view.mode.scheme",
        crate::view::ViewMode::OutputPreview => "view.mode.output_preview",
        crate::view::ViewMode::Separations => "view.mode.separations",
        crate::view::ViewMode::ThreeD => "view.mode.3d",
    }
}
