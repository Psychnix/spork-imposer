// SPDX-License-Identifier: GPL-3.0-or-later

//! The document row (`docs/specs/ui/shell.md` 2.4) and the workspace row (2.5): tabs, and on the
//! right of the document row the actions of the job.

use egui::{
    Align, Color32, FontId, Layout, Pos2, Rect, Role, Sense, Stroke, Ui, UiBuilder, Vec2,
    WidgetInfo,
};
use serde_json::json;
use spork_session::{DocId, Slice, SliceData};

use super::chrome::{Env, Out};
use super::open_pages::{OpenPage, PageOp};
use super::tour::{self, Spot};
use super::widgets::{self, Look};
use crate::commands::invocation::Invocation;
use crate::design::icons::{self, Icon};
use crate::design::tokens::{chrome, radius, size, space};
use crate::design::{self, semibold_font};
use crate::panels::PanelId;
use crate::workspaces::{self, Entry};

/// Horizontal padding inside a tab.
const PAD: f32 = 12.0;
/// Gap between tabs.
const GAP: f32 = 2.0;
/// Side of the close button of a tab.
const CLOSE: f32 = 18.0;
/// Width of the search field.
const SEARCH_WIDTH: f32 = 220.0;
/// Height of the controls in a row.
const CONTROL: f32 = 26.0;
/// What the tabs keep at least when the search field takes room: the active tab, "+" and "More".
const TABS_MIN: f32 = 260.0;
/// Narrowest search field with its text.
const SEARCH_MIN: f32 = 140.0;

/// Which of the tabs are drawn when `budget` points are free. The others go to the list under
/// "More"; the active tab always stays. All of them are drawn when they fit.
#[must_use]
pub fn visible(widths: &[f32], active: Option<usize>, budget: f32) -> Vec<bool> {
    let total: f32 = widths.iter().map(|w| w + GAP).sum();
    if total <= budget {
        return vec![true; widths.len()];
    }
    let mut shown = vec![false; widths.len()];
    let mut used = 0.0;
    if let Some(a) = active.filter(|a| *a < widths.len()) {
        shown[a] = true;
        used += widths[a] + GAP;
    }
    for (i, w) in widths.iter().enumerate() {
        if shown[i] {
            continue;
        }
        if used + w + GAP > budget {
            break;
        }
        shown[i] = true;
        used += w + GAP;
    }
    shown
}

/// The document row: tabs on the left, the actions of the job on the right.
pub fn documents(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        actions(ui, env, out);
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            tabs(ui, env, out);
        });
    });
}

/// What the tab of a document says to a screen reader.
fn tab_label(env: &Env<'_>, name: &str, dirty: bool, read_only: bool) -> String {
    let mut parts = vec![name.to_owned()];
    if dirty {
        parts.push(env.texts.get("ui-tab-unsaved"));
    }
    if read_only {
        parts.push(env.texts.get("ui-tab-read-only"));
    }
    parts.join(", ")
}

struct Tab {
    doc: DocId,
    name: String,
    dirty: bool,
    read_only: bool,
    width: f32,
}

fn tabs(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let font = FontId::proportional(size::MD);
    let tabs: Vec<Tab> = env
        .state
        .documents
        .iter()
        .map(|info| {
            let name = super::chrome::tab_name(info, env.texts);
            let text_w = ui
                .painter()
                .layout_no_wrap(name.clone(), font.clone(), Color32::WHITE)
                .size()
                .x;
            let marks =
                if info.dirty { 14.0 } else { 0.0 } + if info.read_only { 18.0 } else { 0.0 };
            Tab {
                doc: info.doc,
                name,
                dirty: info.dirty,
                read_only: info.read_only,
                width: text_w + 2.0 * PAD + marks + CLOSE + 4.0,
            }
        })
        .collect();
    // The tabs of jobs that did not open come after the documents and share their room.
    let widths: Vec<f32> = tabs
        .iter()
        .map(|t| t.width)
        .chain(env.pages.iter().map(|p| page_tab_width(ui, env, p, &font)))
        .collect();
    let active = tabs
        .iter()
        .position(|t| Some(t.doc) == env.active)
        .or_else(|| {
            env.pages
                .iter()
                .position(|p| Some(p.id) == env.page)
                .map(|i| tabs.len() + i)
        });
    let plus = CONTROL + space::S2;
    let more = 64.0;
    let free = (ui.available_width() - plus).max(0.0);
    let all_fit = widths.iter().map(|w| w + GAP).sum::<f32>() <= free;
    let shown = visible(&widths, active, if all_fit { free } else { free - more });
    let (shown_docs, shown_pages) = shown.split_at(tabs.len());

    let label = env.texts.get("ui-documents");
    ui.scope_builder(
        UiBuilder::new()
            .accessibility_role(Role::TabList)
            .accessibility_label(label),
        |ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for (tab, shown) in tabs.iter().zip(shown_docs) {
                if *shown {
                    document_tab(ui, env, tab, out);
                }
            }
            for (page, shown) in env.pages.iter().zip(shown_pages) {
                if *shown {
                    page_tab(ui, env, page, out);
                }
            }
        },
    );
    if shown.iter().any(|s| !s) {
        ui.menu_button(env.texts.get("ui-more"), |ui| {
            for (tab, shown) in tabs.iter().zip(shown_docs) {
                if !shown && ui.button(&tab.name).clicked() {
                    out.push(Out::Activate(tab.doc));
                    ui.close();
                }
            }
            for (page, shown) in env.pages.iter().zip(shown_pages) {
                if !shown && ui.button(page.title(env.texts)).clicked() {
                    out.push(Out::Page(PageOp::Show(page.id)));
                    ui.close();
                }
            }
        });
    }
    widgets::command_icon(ui, env, Vec2::splat(CONTROL), "file.new", Icon::Plus, out);
}

fn page_tab_width(ui: &Ui, env: &Env<'_>, page: &OpenPage, font: &FontId) -> f32 {
    let text = page.title(env.texts);
    let text_w = ui
        .painter()
        .layout_no_wrap(text, font.clone(), Color32::WHITE)
        .size()
        .x;
    text_w + 2.0 * PAD + CLOSE + 4.0
}

/// The tab of a job that did not open (`files.md` 4 and 14).
fn page_tab(ui: &mut Ui, env: &Env<'_>, page: &OpenPage, out: &mut Vec<Out>) {
    let active = env.page == Some(page.id);
    let font = FontId::proportional(size::MD);
    let width = page_tab_width(ui, env, page, &font);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, chrome::DOC_ROW), Sense::hover());
    let id = egui::Id::unique(("page-tab", page.id));
    let body = ui.interact(rect, id, Sense::click());
    let title = page.title(env.texts);
    body.widget_info(|| WidgetInfo::selected(Role::Tab, true, active, &title));
    let close_rect = Rect::from_center_size(
        Pos2::new(rect.max.x - PAD / 2.0 - CLOSE / 2.0, rect.center().y),
        Vec2::splat(CLOSE),
    );
    let close = ui.interact(close_rect, id.with("close"), Sense::click());
    let close_name = format!("{}: {title}", env.texts.get("ui-tab-close"));
    close.widget_info(|| WidgetInfo::labeled(Role::Button, true, &close_name));
    let t = env.t;
    let painter = ui.painter();
    if active {
        painter.rect_filled(rect, 0.0, t.surface_0);
        let underline = Rect::from_min_size(
            Pos2::new(rect.min.x, rect.max.y - 2.0),
            Vec2::new(rect.width(), 2.0),
        );
        painter.rect_filled(underline, 0.0, t.accent);
    } else if body.hovered() || body.has_focus() {
        painter.rect_filled(rect, 0.0, t.surface_2);
    }
    if body.has_focus() {
        painter.rect_stroke(
            rect.shrink(1.0),
            radius::FIELD,
            Stroke::new(
                design::current_appearance(ui.ctx()).look.focus_width(),
                t.accent,
            ),
            egui::StrokeKind::Inside,
        );
    }
    let color = if active {
        t.text_primary
    } else {
        t.text_secondary
    };
    painter.text(
        Pos2::new(rect.min.x + PAD, rect.center().y),
        egui::Align2::LEFT_CENTER,
        &title,
        font,
        color,
    );
    painter.text(
        close_rect.center(),
        egui::Align2::CENTER_CENTER,
        "\u{d7}",
        FontId::proportional(size::MD),
        t.text_secondary,
    );
    if close.clicked() {
        out.push(Out::Page(PageOp::Close(page.id)));
    } else if body.clicked() {
        out.push(Out::Page(PageOp::Show(page.id)));
    }
}

fn document_tab(ui: &mut Ui, env: &Env<'_>, tab: &Tab, out: &mut Vec<Out>) {
    let active = Some(tab.doc) == env.active;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(tab.width, chrome::DOC_ROW), Sense::hover());
    let id = egui::Id::unique(("tab", tab.doc.0));
    let body = ui.interact(rect, id, Sense::click());
    let label = tab_label(env, &tab.name, tab.dirty, tab.read_only);
    body.widget_info(|| WidgetInfo::selected(Role::Tab, true, active, &label));
    let close_rect = Rect::from_center_size(
        Pos2::new(rect.max.x - PAD / 2.0 - CLOSE / 2.0, rect.center().y),
        Vec2::splat(CLOSE),
    );
    let close_call = Invocation::with("file.close", json!({ "doc": tab.doc.0 }));
    let close_ok = env.status("file.close").is_ok();
    let close = ui.interact(
        close_rect,
        id.with("close"),
        if close_ok {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let close_name = format!("{}: {}", env.texts.get("ui-tab-close"), tab.name);
    close.widget_info(|| WidgetInfo::labeled(Role::Button, close_ok, &close_name));

    let t = env.t;
    let painter = ui.painter();
    if active {
        painter.rect_filled(rect, 0.0, t.surface_0);
        let underline = Rect::from_min_size(
            Pos2::new(rect.min.x, rect.max.y - 2.0),
            Vec2::new(rect.width(), 2.0),
        );
        painter.rect_filled(underline, 0.0, t.accent);
    } else if body.hovered() || body.has_focus() {
        painter.rect_filled(rect, 0.0, t.surface_2);
    }
    if body.has_focus() {
        painter.rect_stroke(
            rect.shrink(1.0),
            radius::FIELD,
            Stroke::new(
                design::current_appearance(ui.ctx()).look.focus_width(),
                t.accent,
            ),
            egui::StrokeKind::Inside,
        );
    }
    let mut x = rect.min.x + PAD;
    let middle = rect.center().y;
    if tab.read_only {
        icons::paint(
            painter,
            Rect::from_center_size(Pos2::new(x + 7.0, middle), Vec2::splat(14.0)),
            Icon::Lock,
            t.text_secondary,
        );
        x += 18.0;
    }
    if tab.dirty {
        icons::paint(
            painter,
            Rect::from_center_size(Pos2::new(x + 5.0, middle), Vec2::splat(12.0)),
            Icon::Dot,
            t.warning,
        );
        x += 14.0;
    }
    let (font, colour) = if active {
        (semibold_font(size::MD), t.text_primary)
    } else {
        (FontId::proportional(size::MD), t.text_secondary)
    };
    painter.text(
        Pos2::new(x, middle),
        egui::Align2::LEFT_CENTER,
        &tab.name,
        font,
        colour,
    );
    if close.hovered() && close_ok {
        painter.rect_filled(close_rect, radius::FIELD, t.surface_3);
    }
    let close_colour = if close_ok {
        t.text_secondary
    } else {
        t.text_secondary.gamma_multiply(0.45)
    };
    icons::paint(painter, close_rect.shrink(3.0), Icon::Close, close_colour);

    let close_clicked = close.clicked() && close_ok;
    if !close_ok {
        close.on_hover_text(env.texts.get("cmd-why-not-yet"));
    }
    if body.clicked() {
        out.push(Out::Activate(tab.doc));
    }
    if body.middle_clicked() || close_clicked {
        out.push(Out::Run(close_call));
    }
}

/// The actions of the job, from the right: export, findings badge, redo, undo, search.
fn actions(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    export(ui, env, out);
    badge(ui, env, out);
    let side = Vec2::splat(CONTROL);
    widgets::command_icon(ui, env, side, "edit.redo", Icon::Redo, out);
    let undo = widgets::command_icon(ui, env, side, "edit.undo", Icon::Undo, out);
    if let Some(text) = history_text(env) {
        undo.on_hover_text(format!("{} – {text}", env.tip("edit.undo")));
    }
    search(ui, env, out);
}

/// The text of the step that undo would take back.
fn history_text(env: &Env<'_>) -> Option<String> {
    let Some(SliceData::History { items, cursor, .. }) = env.slice(&Slice::History) else {
        return None;
    };
    let label = &items.get(cursor.checked_sub(1)?)?.label;
    let args: Vec<(&str, &str)> = label
        .args
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    Some(env.texts.fmt(&label.key, &args))
}

/// The search field: clicking it, or typing into it, opens the command palette.
fn search(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    // The field gives way to the tabs; in a narrow window only its symbol stays.
    let room = ui.available_width() - TABS_MIN;
    let compact = room < SEARCH_MIN;
    let width = if compact {
        CONTROL
    } else {
        room.min(SEARCH_WIDTH)
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, CONTROL), Sense::click());
    let name = env.texts.get("ui-search");
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
    let t = env.t;
    let painter = ui.painter();
    painter.rect(
        rect,
        radius::FIELD,
        t.surface_0,
        Stroke::new(
            1.0,
            if response.hovered() || response.has_focus() {
                t.border_strong
            } else {
                t.border
            },
        ),
        egui::StrokeKind::Inside,
    );
    icons::paint(
        painter,
        Rect::from_center_size(
            Pos2::new(rect.min.x + 14.0, rect.center().y),
            Vec2::splat(14.0),
        ),
        Icon::Search,
        t.text_secondary,
    );
    if !compact {
        painter.text(
            Pos2::new(rect.min.x + 28.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            &name,
            FontId::proportional(size::MD),
            t.text_secondary,
        );
    }
    if let Some(keys) = env
        .keymap
        .label("edit.command_palette", env.texts)
        .filter(|_| !compact)
    {
        painter.text(
            Pos2::new(rect.max.x - 8.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            keys,
            FontId::proportional(size::SM),
            t.text_secondary,
        );
    }
    let response = response.on_hover_text(env.texts.get("ui-search-tip"));
    if response.clicked() {
        out.push(Out::Run(Invocation::new("edit.command_palette")));
    } else if response.has_focus() {
        let typed: String = ui.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Text(text) => Some(text.as_str()),
                    _ => None,
                })
                .collect()
        });
        if !typed.is_empty() {
            out.push(Out::Search(typed));
        }
    }
}

/// The badge of the findings: the worst severity's symbol and the number of errors and
/// warnings; a check mark when there are none.
fn badge(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let Some(counts) = env.issue_counts().filter(|_| env.active.is_some()) else {
        return;
    };
    let t = env.t;
    let (icon, colour) = if counts.errors > 0 {
        (Icon::Error, t.danger)
    } else if counts.warnings > 0 {
        (Icon::Warning, t.warning)
    } else {
        (Icon::Check, t.success)
    };
    let name = if counts.worry() == 0 && counts.notes == 0 {
        env.texts.get("ui-issues-none")
    } else {
        env.texts.fmt(
            "ui-issues-count",
            &[
                ("errors", &counts.errors.to_string()),
                ("warnings", &counts.warnings.to_string()),
                ("notes", &counts.notes.to_string()),
            ],
        )
    };
    let number = (counts.worry() > 0).then(|| counts.worry().to_string());
    let width = 28.0 + number.as_ref().map_or(0.0, |n| 8.0 + 8.0 * n.len() as f32);
    let panel_exists = PanelId::Issues.implemented();
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(width, CONTROL),
        if panel_exists {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| WidgetInfo::labeled(Role::Button, panel_exists, &name));
    tour::spot(ui, Spot::Issues, rect);
    let painter = ui.painter();
    if panel_exists && response.hovered() {
        painter.rect_filled(rect, radius::FIELD, t.surface_2);
    }
    icons::paint(
        painter,
        Rect::from_center_size(
            Pos2::new(rect.min.x + 14.0, rect.center().y),
            Vec2::splat(16.0),
        ),
        icon,
        colour,
    );
    if let Some(number) = number {
        painter.text(
            Pos2::new(rect.min.x + 26.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            number,
            semibold_font(size::MD),
            t.text_primary,
        );
    }
    let response = response.on_hover_text(name);
    if response.clicked() {
        out.push(Out::Run(Invocation::with(
            "window.panel",
            json!({ "panel": "issues" }),
        )));
    }
}

/// The export button; while an export runs it shows the progress and "Cancel".
fn export(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    if let Some(task) = env.running_export() {
        let id = task.id;
        let cancel = widgets::icon_button(
            ui,
            Vec2::splat(CONTROL),
            Icon::Close,
            &env.texts.get("ui-export-cancel"),
            Look::default(),
        )
        .on_hover_text(env.texts.get("ui-export-cancel"));
        if cancel.clicked() {
            out.push(Out::Cancel(id));
        }
        match task.fraction() {
            Some(f) => {
                let percent = ((f * 100.0).round() as u32).to_string();
                ui.label(
                    env.texts
                        .fmt("ui-export-progress", &[("percent", &percent)]),
                );
                ui.add(egui::ProgressBar::new(f).desired_width(80.0));
            }
            None => {
                ui.add(egui::Spinner::new());
            }
        }
        return;
    }
    let status = env.status("file.export");
    let button = ui.add_enabled(
        status.is_ok(),
        egui::Button::new(env.texts.get("ui-export")).min_size(Vec2::new(0.0, CONTROL)),
    );
    let button = match status {
        Ok(()) => button.on_hover_text(env.tip("file.export")),
        Err(key) => button.on_disabled_hover_text(env.texts.get(key)),
    };
    crate::panels::output::note_export_button(ui.ctx(), button.rect);
    tour::spot(ui, Spot::Export, button.rect);
    if button.clicked() {
        out.push(Out::Run(Invocation::new("file.export")));
    }
}

/// The workspace row: one tab per workspace and the workspace menu.
pub fn workspaces(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    tour::spot(ui, Spot::Workspaces, ui.max_rect());
    let lists = env.lists();
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.menu_button(env.texts.get("ui-workspace-menu"), |ui| {
            for item in lists.items("window.workspace") {
                let enabled = env.active.is_some()
                    || item.args["id"]
                        .as_str()
                        .is_some_and(workspaces::without_doc);
                let button = egui::Button::new(&item.label).selected(item.checked);
                if ui.add_enabled(enabled, button).clicked() {
                    out.push(Out::Run(Invocation::with(
                        "window.workspace",
                        item.args.clone(),
                    )));
                    ui.close();
                }
            }
            ui.separator();
            for id in [
                "window.workspace.save_as",
                "window.workspace.reset",
                "window.workspace.manage",
            ] {
                let status = env.status(id);
                let button = ui.add_enabled(status.is_ok(), egui::Button::new(env.title(id)));
                let button = match status {
                    Ok(()) => button,
                    Err(key) => button.on_disabled_hover_text(env.texts.get(key)),
                };
                if button.clicked() {
                    out.push(Out::Run(Invocation::new(id)));
                    ui.close();
                }
            }
        });
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            let label = env.texts.get("ui-workspaces");
            ui.scope_builder(
                UiBuilder::new()
                    .accessibility_role(Role::TabList)
                    .accessibility_label(label),
                |ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    let font = FontId::proportional(size::MD);
                    let widths: Vec<f32> = env
                        .workspaces
                        .iter()
                        .map(|w| {
                            ui.painter()
                                .layout_no_wrap(w.title.clone(), font.clone(), Color32::WHITE)
                                .size()
                                .x
                                + 2.0 * PAD
                        })
                        .collect();
                    let active = env.workspaces.iter().position(|w| w.id == env.workspace);
                    // The others stay reachable in the workspace menu.
                    let shown = visible(&widths, active, ui.available_width());
                    for (w, shown) in env.workspaces.iter().zip(shown) {
                        if shown {
                            workspace_tab(ui, env, w, out);
                        }
                    }
                },
            );
        });
    });
}

fn workspace_tab(ui: &mut Ui, env: &Env<'_>, w: &Entry, out: &mut Vec<Out>) {
    let title = w.title.clone();
    let enabled = env.active.is_some() || workspaces::without_doc(&w.id);
    let selected = env.workspace == w.id;
    let font = if selected {
        semibold_font(size::MD)
    } else {
        FontId::proportional(size::MD)
    };
    let text_w = ui
        .painter()
        .layout_no_wrap(title.clone(), font.clone(), Color32::WHITE)
        .size()
        .x;
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(text_w + 2.0 * PAD, chrome::WORKSPACE_ROW),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| WidgetInfo::selected(Role::Tab, enabled, selected, &title));
    let t = env.t;
    let painter = ui.painter();
    if enabled && !selected && (response.hovered() || response.has_focus()) {
        painter.rect_filled(rect, 0.0, t.surface_2);
    }
    if selected {
        let underline = Rect::from_min_size(
            Pos2::new(rect.min.x, rect.max.y - 2.0),
            Vec2::new(rect.width(), 2.0),
        );
        painter.rect_filled(underline, 0.0, t.accent);
    }
    if response.has_focus() {
        painter.rect_stroke(
            rect.shrink(1.0),
            radius::FIELD,
            Stroke::new(
                design::current_appearance(ui.ctx()).look.focus_width(),
                t.accent,
            ),
            egui::StrokeKind::Inside,
        );
    }
    let colour = if !enabled {
        t.text_secondary.gamma_multiply(0.45)
    } else if selected {
        t.text_primary
    } else {
        t.text_secondary
    };
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        &title,
        font,
        colour,
    );
    let call = Invocation::with("window.workspace", json!({ "id": w.id }));
    let response = if enabled {
        let tip = match env.keymap.label(&call.to_text(), env.texts) {
            Some(keys) => format!("{title} ({keys})"),
            None => title.clone(),
        };
        response.on_hover_text(tip)
    } else {
        response.on_hover_text(env.texts.get("ui-workspace-no-job"))
    };
    if enabled && response.clicked() {
        out.push(Out::Run(call));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_tabs_are_drawn_when_they_fit() {
        assert_eq!(visible(&[100.0, 100.0], Some(1), 300.0), [true, true]);
    }

    #[test]
    fn the_active_tab_stays_when_the_others_go_to_the_list() {
        let shown = visible(&[100.0; 5], Some(4), 250.0);
        assert_eq!(shown, [true, false, false, false, true]);
        let shown = visible(&[100.0; 5], Some(0), 250.0);
        assert_eq!(shown, [true, true, false, false, false]);
    }

    #[test]
    fn the_active_tab_stays_even_when_nothing_fits() {
        assert_eq!(visible(&[100.0; 3], Some(1), 50.0), [false, true, false]);
        assert_eq!(visible(&[100.0; 3], None, 50.0), [false, false, false]);
    }
}
