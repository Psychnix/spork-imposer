// SPDX-License-Identifier: GPL-3.0-or-later

//! The window chrome (`shell.md` 2, 5, 6, 9): menu row, document row (U1), workspace row, tool
//! bar, status bar, toasts and the settings page with the accent colour list (U11).

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Order, Rect, RichText,
    Role, Sense, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};

use crate::canvas;
use crate::icons::{self, Icon};
use crate::lang::{Lang, tr};
use crate::menu;
use crate::model::{Region, Severity, Tool, Workspace};
use crate::panels::PanelId;
use crate::sample::{self, CHECKS};
use crate::state::{Cmd, State, ToastKind};
use crate::texts;
use crate::tokens::{self, Accent, Theme, Tokens, radius, size, space};
use crate::widgets;

/// Registers a keyboard region (F6 target).
pub fn landmark(ui: &mut Ui, st: &mut State, region: Region, rect: Rect) {
    let id = egui::Id::unique(("landmark", region));
    let response = ui.interact(rect, id, Sense::focusable_noninteractive());
    response.widget_info(|| WidgetInfo::labeled(Role::Region, true, texts::region_name(region)));
    st.regions_now.push((region, id));
}

/// Name of a document.
#[must_use]
pub fn doc_name(i: usize) -> &'static str {
    if i == 0 {
        "Broschüre_A5"
    } else {
        tr("Unbenannt 1", "Untitled 1")
    }
}

/// Whether a document has unsaved changes.
#[must_use]
pub fn doc_dirty(st: &State, i: usize) -> bool {
    i == 1 || st.fields.can_undo()
}

/// Accessible name of a document tab.
#[must_use]
pub fn doc_tab_name(st: &State, i: usize) -> String {
    if doc_dirty(st, i) {
        format!("{} ({})", doc_name(i), tr("ungespeichert", "unsaved"))
    } else {
        doc_name(i).to_owned()
    }
}

/// Which tabs of a row stay visible: the active one always, the rest in order while they fit.
#[must_use]
pub fn fit_tabs(widths: &[f32], active: usize, avail: f32, gap: f32) -> Vec<usize> {
    let total: f32 = widths.iter().map(|w| w + gap).sum();
    if total <= avail {
        return (0..widths.len()).collect();
    }
    let mut shown = vec![active];
    let mut used = widths[active] + gap;
    for (i, w) in widths.iter().enumerate() {
        if i != active && used + w + gap <= avail {
            shown.push(i);
            used += w + gap;
        }
    }
    shown.sort_unstable();
    shown
}

fn text_width(ui: &Ui, text: &str, font: FontId) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), font, Color32::WHITE)
        .size()
        .x
}

/// Names a container UI for the accessibility tree.
fn name_group(ui: &Ui, role: Role, label: &str) {
    ui.ctx().accesskit_node_builder(ui.unique_id(), |n| {
        n.set_role(role);
        n.set_label(label);
    });
}

/// Row 1: the menu.
pub fn menu_row(ui: &mut Ui, st: &mut State, t: &Tokens) {
    landmark(ui, st, Region::Header, ui.max_rect());
    ui.horizontal_centered(|ui| {
        menu::show(ui, st);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(tr(
                    "Design-Prototyp · Beispieldaten",
                    "Design prototype · sample data",
                ))
                .size(size::SM)
                .color(t.text_secondary),
            );
        });
    });
}

/// Row 2: document tabs on the left, the job actions on the right (U1).
pub fn document_row(ui: &mut Ui, st: &mut State, t: &Tokens) {
    let row = ui.max_rect();
    let narrow = row.width() < 760.0;
    let search_w = if narrow { 28.0 } else { 240.0 };
    let badge_w = 52.0;
    let export_w = text_width(
        ui,
        tr("Exportieren", "Export"),
        FontId::proportional(size::MD),
    ) + 40.0;
    let actions_w = search_w + 24.0 * 3.0 + badge_w + export_w + 24.0 + 6.0 * space::S2;
    let left_rect = Rect::from_min_max(row.min, pos2(row.max.x - actions_w, row.max.y));
    let right_rect = Rect::from_min_max(pos2(row.max.x - actions_w, row.min.y), row.max);

    let mut left = ui.new_child(
        UiBuilder::new()
            .max_rect(left_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    name_group(&left, Role::TabList, tr("Dokumente", "Documents"));
    doc_tabs(&mut left, st, t, left_rect.width());

    let mut right = ui.new_child(
        UiBuilder::new()
            .max_rect(right_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    name_group(&right, Role::Group, tr("Auftragsaktionen", "Job actions"));
    job_actions(&mut right, st, t, narrow);
}

fn doc_tabs(ui: &mut Ui, st: &mut State, t: &Tokens, avail: f32) {
    ui.spacing_mut().item_spacing.x = space::S1;
    let font = FontId::proportional(size::MD);
    let widths: Vec<f32> = (0..2)
        .map(|i| {
            let marker = if doc_dirty(st, i) { 14.0 } else { 0.0 };
            text_width(ui, doc_name(i), font.clone()) + 20.0 + marker + 20.0
        })
        .collect();
    let more_w = 64.0;
    let visible = fit_tabs(&widths, st.doc, avail - 24.0 - 8.0 - more_w, space::S1);
    for &i in &visible {
        doc_tab(ui, st, t, i, widths[i]);
    }
    if visible.len() < 2 {
        ui.menu_button(tr("Mehr ▾", "More ▾"), |ui| {
            for i in 0..2 {
                if !visible.contains(&i) && ui.button(doc_name(i)).clicked() {
                    st.cmds.push(Cmd::SwitchDoc(i));
                    ui.close();
                }
            }
        });
    }
    if widgets::icon_button(
        ui,
        Icon::Plus,
        tr("Neuer Auftrag", "New job"),
        tr(
            "Neuer Auftrag (Start und Schnellstart)",
            "New job (start and quick start)",
        ),
    )
    .clicked()
    {
        st.cmds.push(Cmd::NewJob);
    }
}

fn doc_tab(ui: &mut Ui, st: &mut State, t: &Tokens, i: usize, width: f32) {
    let active = st.doc == i;
    let dirty = doc_dirty(st, i);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 28.0), Sense::click());
    let name = doc_tab_name(st, i);
    response.widget_info(|| WidgetInfo::selected(Role::Tab, true, active, name.clone()));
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
    let ink = if active {
        t.text_primary
    } else {
        t.text_secondary
    };
    let mut label = doc_name(i).to_owned();
    if dirty {
        label.push_str(" ●");
    }
    ui.painter().text(
        rect.left_center() + vec2(10.0, 0.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(size::MD),
        ink,
    );
    icons::paint(
        ui.painter(),
        Icon::Close,
        Rect::from_center_size(rect.right_center() - vec2(12.0, 0.0), vec2(10.0, 10.0)),
        ink,
        1.5,
    );
    if response.clicked() {
        st.cmds.push(Cmd::SwitchDoc(i));
    }
}

fn job_actions(ui: &mut Ui, st: &mut State, t: &Tokens, narrow: bool) {
    ui.spacing_mut().item_spacing.x = space::S2;
    search_field(ui, st, t, narrow);
    if widgets::icon_button(
        ui,
        Icon::Undo,
        tr("Rückgängig", "Undo"),
        tr("Rückgängig", "Undo"),
    )
    .clicked()
        && st.fields.can_undo()
    {
        st.cmds.push(Cmd::Undo);
    }
    if widgets::icon_button(
        ui,
        Icon::Redo,
        tr("Wiederherstellen", "Redo"),
        tr("Wiederherstellen", "Redo"),
    )
    .clicked()
        && st.fields.can_redo()
    {
        st.cmds.push(Cmd::Redo);
    }
    // Check badge: errors and warnings (`shell.md` 2.4); hints are not counted.
    let count = CHECKS
        .iter()
        .filter(|c| c.severity == Severity::Warning)
        .count();
    let (badge_text, colour) = if count == 0 {
        ("✓".to_owned(), t.success)
    } else {
        (format!("⚠ {count}"), t.warning)
    };
    let badge = ui.add(
        egui::Button::new(RichText::new(badge_text).color(colour))
            .fill(t.surface_2)
            .min_size(vec2(44.0, 24.0)),
    );
    let name = texts::checks_badge_name(count);
    badge.widget_info(|| WidgetInfo::labeled(Role::Button, true, name.clone()));
    if badge
        .on_hover_text(tr("Prüfungen anzeigen", "Show checks"))
        .clicked()
    {
        st.cmds.push(Cmd::ShowPanel(PanelId::Checks));
    }
    if widgets::primary_button(ui, tr("Exportieren", "Export")).clicked() {
        st.cmds.push(Cmd::Export);
    }
    let arrow = ui.menu_button("▾", |ui| {
        for id in [
            "file.export_profile",
            "file.export_proof.reader",
            "file.export_data.jdf",
            "file.export_data.report",
        ] {
            if let Some(item) = menu::find(id)
                && ui.button(item.title()).clicked()
            {
                st.cmds.push(Cmd::Menu(id, 0));
                ui.close();
            }
        }
    });
    arrow.response.widget_info(|| {
        WidgetInfo::labeled(Role::Button, true, tr("Export-Optionen", "Export options"))
    });
}

fn search_field(ui: &mut Ui, st: &mut State, t: &Tokens, narrow: bool) {
    let width = if narrow { 28.0 } else { 240.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 26.0), Sense::click());
    let name = tr("Befehlspalette öffnen", "Open command palette");
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let response = response.on_hover_text(name);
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
        StrokeKind::Inside,
    );
    icons::paint(
        ui.painter(),
        Icon::Search,
        Rect::from_center_size(rect.left_center() + vec2(14.0, 0.0), vec2(14.0, 14.0)),
        t.text_secondary,
        1.5,
    );
    if !narrow {
        ui.painter().text(
            rect.left_center() + vec2(28.0, 0.0),
            Align2::LEFT_CENTER,
            tr("Suchen oder Befehl …", "Search or command…"),
            FontId::proportional(size::SM),
            t.text_secondary,
        );
        ui.painter().text(
            rect.right_center() - vec2(8.0, 0.0),
            Align2::RIGHT_CENTER,
            crate::lang::shortcut("Ctrl+K"),
            FontId::proportional(size::SM),
            t.text_secondary,
        );
    }
    if response.clicked() {
        st.cmds.push(Cmd::OpenPalette);
    }
}

/// Row 3: workspace tabs with a 2 px underline in `accent` (U1).
pub fn workspace_row(ui: &mut Ui, st: &mut State, t: &Tokens) {
    let row = ui.max_rect();
    let menu_w = 150.0;
    let tabs_rect = Rect::from_min_max(row.min, pos2(row.max.x - menu_w, row.max.y));
    let mut tabs = ui.new_child(
        UiBuilder::new()
            .max_rect(tabs_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    name_group(&tabs, Role::TabList, tr("Arbeitsbereiche", "Workspaces"));
    tabs.spacing_mut().item_spacing.x = 2.0;
    let widths: Vec<f32> = Workspace::ALL
        .iter()
        .map(|w| {
            text_width(
                &tabs,
                texts::workspace_name(*w),
                tokens::semibold_font(size::MD),
            ) + 24.0
        })
        .collect();
    let more_w = 70.0;
    let visible = fit_tabs(
        &widths,
        st.workspace.index(),
        tabs_rect.width() - more_w,
        2.0,
    );
    for &i in &visible {
        workspace_tab(&mut tabs, st, t, Workspace::ALL[i], widths[i]);
    }
    if visible.len() < Workspace::ALL.len() {
        tabs.menu_button(tr("Mehr ▾", "More ▾"), |ui| {
            for (i, ws) in Workspace::ALL.into_iter().enumerate() {
                if !visible.contains(&i) && ui.button(texts::workspace_name(ws)).clicked() {
                    st.cmds.push(Cmd::Workspace(ws));
                    ui.close();
                }
            }
        });
    }
    let menu_rect = Rect::from_min_max(pos2(row.max.x - menu_w, row.min.y), row.max);
    let mut right = ui.new_child(
        UiBuilder::new()
            .max_rect(menu_rect)
            .layout(Layout::right_to_left(Align::Center)),
    );
    right.menu_button(tr("Arbeitsbereich ▾", "Workspace ▾"), |ui| {
        for id in [
            "window.workspace.save_as",
            "window.workspace.reset",
            "window.workspace.manage",
        ] {
            if let Some(item) = menu::find(id)
                && ui.button(item.title()).clicked()
            {
                st.cmds.push(Cmd::Menu(id, 0));
                ui.close();
            }
        }
    });
}

fn workspace_tab(ui: &mut Ui, st: &mut State, t: &Tokens, ws: Workspace, width: f32) {
    let active = st.workspace == ws;
    let name = texts::workspace_name(ws);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    response.widget_info(|| {
        WidgetInfo::selected(Role::Tab, true, active, texts::workspace_tab_name(name))
    });
    if response.hovered() && !active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(radius::FIELD), t.surface_2);
    }
    // `accent` is never a text colour: the active tab is marked by weight and underline.
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        name,
        if active {
            tokens::semibold_font(size::MD)
        } else {
            FontId::proportional(size::MD)
        },
        if active {
            t.text_primary
        } else {
            t.text_secondary
        },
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

/// The tool bar: 40 px wide, buttons of 32 px with a 20 px icon (`shell.md` 5).
pub fn toolbar(ui: &mut Ui, st: &mut State, t: &Tokens) {
    landmark(ui, st, Region::Toolbar, ui.max_rect());
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for tool in Tool::ALL {
            let active = st.canvas.tool == tool;
            let name = texts::tool_name(tool);
            let tip = texts::tool_tip(tool);
            let reason = tool_unavailable(tool);
            let (rect, response) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
            let response = match reason {
                Some(why) => response.on_hover_text(format!("{tip}: {why}")),
                None => response.on_hover_text(tip),
            };
            response.widget_info(|| {
                let mut info = WidgetInfo::selected(Role::Button, reason.is_none(), active, name);
                info.selected = Some(active);
                info
            });
            let fill = if active || (response.hovered() && reason.is_none()) {
                t.surface_3
            } else {
                Color32::TRANSPARENT
            };
            ui.painter()
                .rect_filled(rect, CornerRadius::same(radius::FIELD), fill);
            if active {
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(radius::FIELD),
                    Stroke::new(2.0, t.accent),
                    StrokeKind::Inside,
                );
            }
            icons::paint(
                ui.painter(),
                texts::tool_icon(tool),
                Rect::from_center_size(rect.center(), vec2(20.0, 20.0)),
                if reason.is_some() {
                    t.text_secondary.gamma_multiply(0.5)
                } else {
                    t.text_primary
                },
                1.5,
            );
            if response.clicked() && reason.is_none() {
                st.canvas.tool = tool;
            }
        }
    });
}

/// The reason a tool is not available (`shell.md` 5): Transform needs a free layout.
fn tool_unavailable(tool: Tool) -> Option<&'static str> {
    (tool == Tool::Transform).then(|| menu::Cond::GenManual.why())
}

fn status_button(
    ui: &mut Ui,
    t: &Tokens,
    text: &str,
    name: &str,
    tip: &str,
    colour: Color32,
) -> bool {
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_owned(), FontId::proportional(size::SM), colour);
    let (rect, response) =
        ui.allocate_exact_size(vec2(galley.size().x + 8.0, 20.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let response = response.on_hover_text(tip);
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(radius::FIELD), t.surface_3);
    }
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, colour);
    response.clicked()
}

/// The status bar (`shell.md` 6), right to left; labels drop first when the window is narrow.
pub fn status_bar(ui: &mut Ui, st: &mut State, t: &Tokens) {
    landmark(ui, st, Region::Status, ui.max_rect());
    let width = ui.max_rect().width();
    let wide = width >= 1200.0;
    let secondary = t.text_secondary;
    let warnings = CHECKS
        .iter()
        .filter(|c| c.severity == Severity::Warning)
        .count();
    let infos = CHECKS.len() - warnings;
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = space::S2;
        let message = st
            .notice
            .clone()
            .unwrap_or_else(|| texts::STATUS_HINT.s().to_owned());
        let hint_width: f32 = if wide { 360.0 } else { 120.0 };
        let hint = ui.add_sized(
            [hint_width.min(ui.available_width() * 0.4), 20.0],
            egui::Label::new(RichText::new(&message).size(size::SM).color(
                if st.notice.is_some() {
                    t.info
                } else {
                    secondary
                },
            ))
            .truncate(),
        );
        hint.widget_info(|| WidgetInfo::labeled(Role::Label, true, message.clone()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // Right to left: background tasks, sources, check counts, usage, forms, sheets, zoom, x/y.
            let running = st.running_tasks();
            let tasks_text = match running {
                0 => tr("Keine Aufgaben", "No tasks").to_owned(),
                1 => {
                    let task = st.tasks.iter().find(|t| t.running()).expect("one running");
                    let pct = (task.progress(st.now) * 100.0).round() as u32;
                    format!("{} {pct} %", task.title())
                }
                n => format!("{n} {}", tr("Aufgaben", "tasks")),
            };
            if status_button(
                ui,
                t,
                &tasks_text,
                &texts::background_tasks(&tasks_text),
                tr("Aufgaben anzeigen", "Show tasks"),
                secondary,
            ) {
                st.cmds.push(Cmd::ShowPanel(PanelId::Tasks));
            }
            if status_button(
                ui,
                t,
                texts::SOURCES_OK.s(),
                tr("Quellen: alle vorhanden", "Sources: all present"),
                tr("Quellen anzeigen", "Show sources"),
                secondary,
            ) {
                st.cmds.push(Cmd::ShowPanel(PanelId::Sources));
            }
            // Check counts: warnings with their glyph, hints with the drawn info symbol.
            let (rect, response) = ui.allocate_exact_size(vec2(64.0, 20.0), Sense::click());
            let name = texts::status_counts_name(warnings, infos);
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name.clone()));
            let response = response.on_hover_text(tr("Prüfungen anzeigen", "Show checks"));
            if response.hovered() {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(radius::FIELD), t.surface_3);
            }
            let font = FontId::proportional(size::SM);
            ui.painter().text(
                rect.left_center() + vec2(4.0, 0.0),
                Align2::LEFT_CENTER,
                format!("⚠ {warnings}"),
                font.clone(),
                t.warning,
            );
            icons::paint(
                ui.painter(),
                Icon::Info,
                Rect::from_center_size(rect.left_center() + vec2(40.0, 0.0), vec2(14.0, 14.0)),
                t.info,
                1.5,
            );
            ui.painter().text(
                rect.left_center() + vec2(50.0, 0.0),
                Align2::LEFT_CENTER,
                infos.to_string(),
                font,
                t.info,
            );
            if response.clicked() {
                st.cmds.push(Cmd::ShowPanel(PanelId::Checks));
            }
            if wide {
                if status_button(
                    ui,
                    t,
                    &texts::status_usage(sample::UTILISATION),
                    &texts::status_usage(sample::UTILISATION),
                    tr("Statistik & Kosten anzeigen", "Show statistics & cost"),
                    secondary,
                ) {
                    st.cmds.push(Cmd::ShowPanel(PanelId::Stats));
                }
                if status_button(
                    ui,
                    t,
                    &format!("{} 4", tr("Formen", "Forms")),
                    &format!("{} 4", tr("Formen", "Forms")),
                    tr("Statistik & Kosten anzeigen", "Show statistics & cost"),
                    secondary,
                ) {
                    st.cmds.push(Cmd::ShowPanel(PanelId::Stats));
                }
            }
            if status_button(
                ui,
                t,
                &texts::status_sheets(sample::SHEET_COUNT),
                &texts::status_sheets(sample::SHEET_COUNT),
                tr("Bogenleiste anzeigen", "Show sheet strip"),
                secondary,
            ) {
                st.cmds.push(Cmd::ShowPanel(PanelId::SheetBar));
            }
            if status_button(
                ui,
                t,
                &texts::status_zoom(st.canvas.zoom_percent),
                &texts::status_zoom(st.canvas.zoom_percent),
                tr("Zoom einpassen", "Fit zoom"),
                secondary,
            ) {
                st.cmds.push(Cmd::ZoomFit);
            }
            if wide {
                let pointer = canvas::pointer_text(st);
                let (rect, _) = ui.allocate_exact_size(vec2(150.0, 16.0), Sense::hover());
                ui.painter().text(
                    rect.right_center(),
                    Align2::RIGHT_CENTER,
                    pointer,
                    FontId::proportional(size::SM),
                    secondary,
                );
            }
        });
    });
}

/// Toasts above the status bar, bottom right (`shell.md` 9.2).
pub fn toasts(ctx: &egui::Context, st: &mut State) {
    if st.toasts.is_empty() {
        return;
    }
    let t = tokens::current(ctx);
    let mut close = None;
    egui::Area::new(egui::Id::unique("toasts"))
        .order(Order::Foreground)
        .anchor(Align2::RIGHT_BOTTOM, vec2(-12.0, -36.0))
        .show(ctx, |ui| {
            for (i, toast) in st.toasts.iter().enumerate() {
                Frame::popup(ui.style())
                    .corner_radius(CornerRadius::same(radius::OVERLAY))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        let message = match toast.kind {
                            ToastKind::FilesWritten(n) => {
                                format!("{n} {}", tr("Dateien geschrieben", "files written"))
                            }
                        };
                        ui.ctx().accesskit_node_builder(ui.unique_id(), |n| {
                            n.set_role(Role::Status);
                            n.set_label(&message);
                        });
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("✓").color(t.success));
                            ui.label(&message);
                            if ui.button(tr("Ordner öffnen", "Open folder")).clicked() {
                                st.notice = Some(texts::NOT_IN_PROTOTYPE.s().to_owned());
                            }
                            if widgets::icon_button(
                                ui,
                                Icon::Close,
                                tr("Meldung schließen", "Close message"),
                                tr("Schließen", "Close"),
                            )
                            .clicked()
                            {
                                close = Some(i);
                            }
                        });
                    });
            }
        });
    if let Some(i) = close {
        st.toasts.remove(i);
    }
}

/// Name of an accent colour.
#[must_use]
pub fn accent_name(accent: Accent) -> &'static str {
    match accent {
        Accent::Lime => tr("Limette", "Lime"),
        Accent::Orange => tr("Orange", "Orange"),
        Accent::LightBlue => tr("Hellblau", "Light blue"),
        Accent::DarkBlue => tr("Dunkelblau", "Dark blue"),
        Accent::Pink => tr("Pink", "Pink"),
        Accent::Ochre => tr("Ocker", "Ochre"),
        Accent::Turquoise => tr("Türkis", "Turquoise"),
        Accent::Violet => tr("Violett", "Violet"),
        Accent::Emerald => tr("Smaragdgrün", "Emerald"),
        Accent::Coral => tr("Koralle", "Coral"),
    }
}

/// The note under the name of an accent colour with a status fallback (U11).
#[must_use]
pub fn accent_note(accent: Accent) -> Option<&'static str> {
    match accent {
        Accent::Emerald => Some(tr("Erfolg wird gelbgrün", "Success turns yellow-green")),
        Accent::Coral => Some(tr("Fehler werden himbeerrot", "Errors turn raspberry red")),
        Accent::LightBlue => Some(tr("Hinweise werden violett", "Info turns violet")),
        Accent::Ochre => Some(tr("Warnungen werden orange", "Warnings turn orange")),
        _ => None,
    }
}

/// The settings page: appearance (theme, accent colour list, UI scale) and language.
pub fn settings_window(ctx: &egui::Context, st: &mut State) {
    if !st.settings_open {
        return;
    }
    let t = tokens::current(ctx);
    let mut open = true;
    egui::Window::new(tr("Einstellungen", "Settings"))
        .id(egui::Id::unique("settings-window"))
        .open(&mut open)
        .collapsible(false)
        .default_width(380.0)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.label(widgets::strong(tr("Darstellung", "Appearance"), size::LG));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(widgets::secondary(ui, tr("Thema", "Theme")));
                for (theme, name) in [
                    (Theme::Dark, tr("Dunkel", "Dark")),
                    (Theme::Light, tr("Hell", "Light")),
                ] {
                    if ui.selectable_label(st.theme == theme, name).clicked() {
                        st.theme = theme;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(widgets::secondary(ui, tr("Sprache", "Language")));
                for (lang, name) in [(Lang::De, "Deutsch"), (Lang::En, "English")] {
                    if ui.selectable_label(st.lang == lang, name).clicked() {
                        st.lang = lang;
                    }
                }
            });
            ui.add_space(6.0);
            ui.label(widgets::strong(
                tr("Akzentfarbe", "Accent colour"),
                size::MD,
            ));
            let current = st.accent();
            for accent in Accent::ALL {
                let selected = accent == current;
                let label = accent_name(accent);
                let note = accent_note(accent);
                let height = if note.is_some() { 38.0 } else { 26.0 };
                let (rect, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
                let accessible = match note {
                    Some(n) => format!("{label}, {n}"),
                    None => label.to_owned(),
                };
                response.widget_info(|| {
                    WidgetInfo::selected(
                        Role::RadioButton,
                        true,
                        selected,
                        format!("{} {accessible}", tr("Akzentfarbe", "Accent colour")),
                    )
                });
                if response.hovered() {
                    ui.painter()
                        .rect_filled(rect, CornerRadius::same(radius::FIELD), t.surface_3);
                }
                let swatch =
                    Rect::from_center_size(rect.left_center() + vec2(18.0, 0.0), vec2(16.0, 16.0));
                ui.painter()
                    .rect_filled(swatch, CornerRadius::same(3), accent.fill());
                ui.painter().rect_stroke(
                    swatch,
                    CornerRadius::same(3),
                    Stroke::new(1.0, t.border_strong),
                    StrokeKind::Inside,
                );
                ui.painter().text(
                    rect.left_top() + vec2(36.0, 13.0),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(size::MD),
                    t.text_primary,
                );
                if let Some(n) = note {
                    ui.painter().text(
                        rect.left_top() + vec2(36.0, 28.0),
                        Align2::LEFT_CENTER,
                        n,
                        FontId::proportional(size::SM),
                        t.text_secondary,
                    );
                }
                if selected {
                    ui.painter().text(
                        rect.right_center() - vec2(14.0, 0.0),
                        Align2::CENTER_CENTER,
                        "✓",
                        FontId::proportional(size::MD),
                        t.text_primary,
                    );
                }
                if response.clicked() {
                    match st.theme {
                        Theme::Dark => st.accent_dark = accent,
                        Theme::Light => st.accent_light = accent,
                    }
                }
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(widgets::secondary(ui, tr("UI-Skalierung", "UI scale")));
                egui::ComboBox::from_id_salt("settings-scale")
                    .selected_text(format!("{} %", st.ui_scale))
                    .show_ui(ui, |ui| {
                        for p in menu::UI_SCALES {
                            ui.selectable_value(&mut st.ui_scale, p, format!("{p} %"));
                        }
                    });
            });
        });
    if !open {
        st.settings_open = false;
    }
}
