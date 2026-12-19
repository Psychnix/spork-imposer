// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Sources" (`docs/specs/ui/panels-core.md` 2): the files of the job in the order of
//! the job, with their state and what the analysis found. Files can be added by dropping them on
//! the panel, replaced and relinked, and a password can be given for a protected file.
//!
//! The system has no file dialog yet: where the spec opens one ("relink", "replace"), the panel
//! shows a field for the path of the file instead, and a file dropped on the panel is added.

pub mod model;

use egui::{
    Align2, Color32, FontId, Id, Key, Modifiers, Pos2, Rect, Role, Sense, Stroke, StrokeKind, Ui,
    Vec2, WidgetInfo,
};
use serde_json::json;
use spork_model::common::SourceId;
use spork_model::job::SourceStatus;
use spork_model::{IssueCode, Severity};
use spork_session::{
    DocId, Remember, Request, SelectMode, SelectionItem, Slice, SliceData, TaskSpec, ViewChange,
};

use self::model::{Brief, Row, Table};
use super::frame;
use crate::commands::invocation::Invocation;
use crate::design::tokens::{radius, size, space};
use crate::shell::chrome::{Env, Out};

/// Height of a row of the table.
const ROW_HEIGHT: f32 = 28.0;

/// Widths of the columns relative to each other: state, file, kind, pages, sizes, colours,
/// PDF/X, fonts, findings.
const WEIGHTS: [f32; 9] = [1.2, 2.6, 1.7, 0.8, 1.9, 1.6, 0.9, 0.9, 1.0];

/// What the panel keeps between frames, per document.
#[derive(Clone, Debug, Default)]
struct Local {
    /// The source whose row was clicked last: where a span with `Shift` starts.
    anchor: Option<SourceId>,
    /// The source a new file is asked for (relink or replace) and the path typed so far.
    relink: Option<(SourceId, String)>,
    /// The source a password is typed for, the password and whether to keep it in the key store.
    password: Option<(SourceId, String, bool)>,
    /// The details of the selected source are open.
    details: bool,
    /// The height of what stands below the table (the fields, the details) when it was last
    /// drawn: the table leaves that much room.
    below: f32,
}

fn local_id(doc: DocId) -> Id {
    Id::unique(("sources-panel", doc.0))
}

/// The panel asks for a new file for `source` (the Prüfungen panel: "Beheben" of a missing
/// source).
pub fn relink(ctx: &egui::Context, doc: DocId, source: SourceId) {
    let id = local_id(doc);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    local.relink = Some((source, String::new()));
    ctx.data_mut(|d| d.insert_temp(id, local));
}

/// Draws the panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let Some(doc) = env.active else {
        no_document(ui, env);
        return;
    };
    let Some(store) = env.state.store_of(doc) else {
        no_document(ui, env);
        return;
    };
    frame::want(ui.ctx(), doc, model::slices(store));
    let table = model::table(store);
    let selection: Vec<SourceId> = env
        .state
        .view(doc)
        .map(|view| {
            view.selection
                .iter()
                .filter_map(|item| match item {
                    SelectionItem::Source { id } => Some(*id),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let id = local_id(doc);
    let mut local: Local = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let area = ui.max_rect();

    header(ui, env, &table, out);
    ui.separator();
    if table.rows.is_empty() {
        if table.known {
            ui.add_space(space::S4);
            ui.colored_label(env.t.text_secondary, env.texts.get("panel-sources-empty"));
            ui.add_space(space::S2);
            frame::command_button(ui, env, "file.add_sources", "panel-sources-add", out);
        }
    } else {
        grid(ui, env, doc, &table, &selection, &mut local, out);
        // What stands below the table takes its height off the table: in a window without a
        // scroll area of its own (a popout) the table would else fill all the room and leave
        // the fields below it outside the window.
        let top = ui.cursor().min.y;
        editors(ui, env, doc, &table, &mut local, out);
        details(ui, env, &table, &selection, &mut local);
        let below = (ui.cursor().min.y - top).max(0.0);
        if (below - local.below).abs() > 0.5 {
            local.below = below;
            ui.ctx().request_repaint();
        }
    }
    drop_files(ui, env, doc, area, out);
    ui.data_mut(|d| d.insert_temp(id, local));
}

fn no_document(ui: &mut Ui, env: &Env<'_>) {
    ui.centered_and_justified(|ui| {
        ui.colored_label(env.t.text_secondary, env.texts.get("ui-no-document"));
    });
}

/// The sum line with the actions of the header.
fn header(ui: &mut Ui, env: &Env<'_>, table: &Table, out: &mut Vec<Out>) {
    ui.horizontal_wrapped(|ui| {
        let mut text = env.texts.fmt(
            "panel-sources-summary",
            &[
                ("sources", &table.rows.len().to_string()),
                ("pages", &table.pages().to_string()),
            ],
        );
        let missing = table.with_status(SourceStatus::Missing);
        if missing > 0 {
            let key = if missing == 1 {
                "panel-sources-summary-missing-one"
            } else {
                "panel-sources-summary-missing-other"
            };
            text.push(' ');
            text.push_str(&env.texts.fmt(key, &[("count", &missing.to_string())]));
        }
        let changed = table.with_status(SourceStatus::Changed);
        if changed > 0 {
            text.push(' ');
            text.push_str(&env.texts.fmt(
                "panel-sources-summary-changed",
                &[("count", &changed.to_string())],
            ));
        }
        ui.label(egui::RichText::new(text).color(env.t.text_secondary));
        // The buttons wrap with the text; a right-aligned group would take the rest of the row
        // and run over the sum line in a narrow panel.
        frame::command_button(ui, env, "file.add_sources", "panel-sources-add", out);
        frame::command_button(ui, env, "file.check_links", "panel-sources-check", out);
    });
}

fn status_key(status: SourceStatus) -> &'static str {
    match status {
        SourceStatus::Ok => "panel-sources-status-ok",
        SourceStatus::Missing => "panel-sources-status-missing",
        SourceStatus::Changed => "panel-sources-status-changed",
    }
}

/// The accessible name of a row (spec 2.7): "<file>, <state>, <n> pages, <findings>".
#[must_use]
pub fn row_name(env: &Env<'_>, row: &Row) -> String {
    let findings = row.findings.total();
    let issues = if findings == 0 {
        env.texts.get("panel-sources-row-issues-none")
    } else {
        env.texts.fmt(
            "panel-sources-row-issues-some",
            &[("count", &findings.to_string())],
        )
    };
    env.texts.fmt(
        "panel-sources-row-name",
        &[
            ("file", &row.name),
            ("state", &env.texts.get(status_key(row.doc.status))),
            ("pages", &row.doc.page_count.to_string()),
            ("issues", &issues),
        ],
    )
}

/// The header of the table and its rows.
fn grid(
    ui: &mut Ui,
    env: &Env<'_>,
    doc: DocId,
    table: &Table,
    selection: &[SourceId],
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    let t = env.t;
    let width = ui.available_width();
    let total: f32 = WEIGHTS.iter().sum();
    let (head, _) = ui.allocate_exact_size(Vec2::new(width, ROW_HEIGHT), Sense::hover());
    let cols = columns(head, total);
    let heads = [
        "panel-sources-col-status",
        "panel-sources-col-file",
        "panel-sources-col-kind",
        "panel-sources-col-pages",
        "panel-sources-col-sizes",
        "panel-sources-col-colours",
        "panel-sources-col-pdfx",
        "panel-sources-col-fonts",
        "panel-sources-col-issues",
    ];
    for (rect, key) in cols.iter().zip(heads) {
        cell(
            ui,
            *rect,
            &env.texts.get(key),
            t.text_secondary,
            size::SM,
            Align2::LEFT_CENTER,
        );
    }
    let table_id = ui.scope_id().with(("sources-table", doc.0));
    ui.ctx().accesskit_node_builder(table_id, |node| {
        node.set_role(Role::Table);
    });
    let mut focused: Option<usize> = None;
    let mut asked: Vec<(usize, Interaction)> = Vec::new();
    // The rows are registered under these ids: the keys ask for the focus of the row they move
    // to by the same id.
    let ids: Vec<Id> = table
        .rows
        .iter()
        .map(|row| row_id(ui, doc, row.doc.id))
        .collect();
    egui::ScrollArea::vertical()
        .auto_shrink([false, true])
        .max_height((ui.available_height() - local.below).max(ROW_HEIGHT * 3.0))
        .show(ui, |ui| {
            for (index, row) in table.rows.iter().enumerate() {
                let selected = selection.contains(&row.doc.id);
                let (rect, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width().max(width), ROW_HEIGHT),
                    Sense::hover(),
                );
                let response = ui.interact(rect, ids[index], Sense::click());
                // A click gives the row the keyboard focus, a mouse does not do that by itself:
                // the arrow keys and Enter go on from the row that was clicked.
                if response.clicked() || response.secondary_clicked() {
                    response.request_focus();
                }
                let cols = columns(rect, total);
                paint_row(ui, env, rect, &cols, row, selected, response.has_focus());
                let name = row_name(env, row);
                response.widget_info(|| WidgetInfo::selected(Role::Row, true, selected, &name));
                if response.has_focus() {
                    focused = Some(index);
                    // The up and down keys walk the rows here: the focus does not take a step
                    // of its own on them besides.
                    ui.memory_mut(|m| {
                        m.set_focus_lock_filter(
                            response.id,
                            egui::EventFilter {
                                vertical_arrows: true,
                                ..egui::EventFilter::default()
                            },
                        );
                    });
                }
                tooltip(&response, env, row);
                if response.clicked() {
                    asked.push((index, Interaction::Click(ui.input(|i| i.modifiers))));
                }
                if response.double_clicked() {
                    asked.push((index, Interaction::Double));
                }
                response.context_menu(|ui| {
                    menu(ui, env, doc, row, local, out);
                });
                if row.loading {
                    let bar = Rect::from_min_size(
                        Pos2::new(rect.min.x, rect.max.y - 2.0),
                        Vec2::new(rect.width(), 2.0),
                    );
                    ui.painter().rect_filled(bar, 0.0, t.accent);
                }
            }
        });
    for (index, what) in asked {
        let row = &table.rows[index];
        match what {
            Interaction::Click(modifiers) => {
                select(env, doc, table, index, modifiers, selection, local, out);
            }
            Interaction::Double => open_row(ui.ctx(), env, doc, row, local, out),
        }
    }
    keys(ui, env, doc, table, focused, selection, local, out);
}

#[derive(Clone, Copy)]
enum Interaction {
    Click(Modifiers),
    Double,
}

fn columns(row: Rect, total: f32) -> [Rect; 9] {
    let mut x = row.min.x;
    let mut rects = [Rect::NOTHING; 9];
    for (rect, weight) in rects.iter_mut().zip(WEIGHTS) {
        let w = row.width() * weight / total;
        *rect = Rect::from_min_max(Pos2::new(x, row.min.y), Pos2::new(x + w, row.max.y));
        x += w;
    }
    rects
}

fn cell(ui: &Ui, rect: Rect, text: &str, color: Color32, font: f32, align: Align2) {
    let painter = ui
        .painter()
        .with_clip_rect(rect.shrink2(Vec2::new(2.0, 0.0)));
    let pos = Pos2::new(rect.min.x + 4.0, rect.center().y);
    painter.text(pos, align, text, FontId::proportional(font), color);
}

fn paint_row(
    ui: &Ui,
    env: &Env<'_>,
    rect: Rect,
    columns: &[Rect; 9],
    row: &Row,
    selected: bool,
    focused: bool,
) {
    let t = env.t;
    if selected {
        ui.painter().rect_filled(rect, radius::FIELD, t.surface_3);
    }
    if focused {
        ui.painter().rect_stroke(
            rect,
            radius::FIELD,
            Stroke::new(2.0, t.accent),
            StrokeKind::Inside,
        );
    }
    let state = match row.doc.status {
        SourceStatus::Ok => t.success,
        SourceStatus::Missing => t.danger,
        SourceStatus::Changed => t.warning,
    };
    cell(
        ui,
        columns[0],
        &env.texts.get(status_key(row.doc.status)),
        state,
        size::MD,
        Align2::LEFT_CENTER,
    );
    cell(
        ui,
        columns[1],
        &row.name,
        t.text_primary,
        size::MD,
        Align2::LEFT_CENTER,
    );
    cell(
        ui,
        columns[2],
        &kind_text(env, row),
        t.text_primary,
        size::SM,
        Align2::LEFT_CENTER,
    );
    cell(
        ui,
        columns[3],
        &row.doc.page_count.to_string(),
        t.text_primary,
        size::MD,
        Align2::LEFT_CENTER,
    );
    // Without the analysis the next columns are grey.
    let dim = t.text_secondary;
    let Some(brief) = &row.brief else {
        let text = if row.loading {
            env.texts.get("panel-sources-no-analysis")
        } else {
            env.texts.get("panel-sources-unavailable")
        };
        cell(ui, columns[4], &text, dim, size::SM, Align2::LEFT_CENTER);
        for rect in &columns[5..8] {
            cell(
                ui,
                *rect,
                &env.texts.get("panel-sources-unavailable"),
                dim,
                size::SM,
                Align2::LEFT_CENTER,
            );
        }
        paint_findings(ui, env, columns[8], row);
        return;
    };
    cell(
        ui,
        columns[4],
        &sizes_text(env, brief),
        t.text_primary,
        size::SM,
        Align2::LEFT_CENTER,
    );
    cell(
        ui,
        columns[5],
        &colours_text(env, brief),
        t.text_primary,
        size::SM,
        Align2::LEFT_CENTER,
    );
    cell(
        ui,
        columns[6],
        brief
            .pdfx
            .as_deref()
            .unwrap_or(&env.texts.get("panel-sources-unavailable")),
        t.text_primary,
        size::SM,
        Align2::LEFT_CENTER,
    );
    let (fonts, color) = if brief.unembedded.is_empty() {
        (env.texts.get("panel-sources-fonts-ok"), t.text_secondary)
    } else {
        (
            env.texts.fmt(
                "panel-sources-fonts-unembedded",
                &[("count", &brief.unembedded.len().to_string())],
            ),
            t.warning,
        )
    };
    cell(ui, columns[7], &fonts, color, size::SM, Align2::LEFT_CENTER);
    paint_findings(ui, env, columns[8], row);
}

fn paint_findings(ui: &Ui, env: &Env<'_>, rect: Rect, row: &Row) {
    let t = env.t;
    let (text, color) = match row.findings.highest() {
        Some((Severity::Error, n)) => (
            env.texts
                .fmt("panel-sources-issues-error", &[("count", &n.to_string())]),
            t.danger,
        ),
        Some((Severity::Warning, n)) => (
            env.texts
                .fmt("panel-sources-issues-warning", &[("count", &n.to_string())]),
            t.warning,
        ),
        Some((Severity::Info, n)) => (
            env.texts
                .fmt("panel-sources-issues-info", &[("count", &n.to_string())]),
            t.info,
        ),
        None => (env.texts.get("panel-sources-issues-none"), t.text_secondary),
    };
    cell(ui, rect, &text, color, size::SM, Align2::LEFT_CENTER);
}

fn kind_text(env: &Env<'_>, row: &Row) -> String {
    match row.brief.as_ref().and_then(|brief| brief.image.as_ref()) {
        Some(image) => {
            let key = if image.from_file {
                "panel-sources-kind-image"
            } else {
                "panel-sources-kind-image-fallback"
            };
            env.texts.fmt(
                key,
                &[
                    ("format", image.format),
                    ("width", &image.width.to_string()),
                    ("height", &image.height.to_string()),
                    ("dpi", &image.dpi.to_string()),
                ],
            )
        }
        None if model::is_image(&row.doc) => env.texts.fmt(
            "panel-sources-kind-image-fallback",
            &[
                ("format", ""),
                ("width", "0"),
                ("height", "0"),
                ("dpi", &row.doc.fallback_dpi.unwrap_or(300).to_string()),
            ],
        ),
        None => env.texts.get("panel-sources-kind-pdf"),
    }
}

/// A trimmed size in the unit of the settings, e.g. "148 × 210 mm".
fn size_text(env: &Env<'_>, size: (f64, f64)) -> String {
    let unit = frame::display_unit(&env.state.settings);
    let style = frame::decimal_style(env.texts);
    format!(
        "{} \u{d7} {} {}",
        frame::length_text(size.0, unit, style),
        frame::length_text(size.1, unit, style),
        frame::unit_name(unit)
    )
}

fn sizes_text(env: &Env<'_>, brief: &Brief) -> String {
    brief
        .sizes
        .iter()
        .map(|(size, count)| {
            env.texts.fmt(
                "panel-sources-size-count",
                &[
                    ("size", &size_text(env, *size)),
                    ("count", &count.to_string()),
                ],
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn colours_text(env: &Env<'_>, brief: &Brief) -> String {
    let c = &brief.colours;
    let mut parts: Vec<String> = Vec::new();
    for (on, key) in [
        (c.cmyk, "panel-sources-colour-cmyk"),
        (c.rgb, "panel-sources-colour-rgb"),
        (c.gray, "panel-sources-colour-gray"),
        (c.lab, "panel-sources-colour-lab"),
        (c.device_n, "panel-sources-colour-devicen"),
        (c.other, "panel-sources-colour-other"),
    ] {
        if on {
            parts.push(env.texts.get(key));
        }
    }
    parts.extend(c.spots.iter().cloned());
    if parts.is_empty() {
        env.texts.get("panel-sources-unavailable")
    } else {
        parts.join(", ")
    }
}

/// The hover text of a row: the path, the relative path and the size of the file.
fn tooltip(response: &egui::Response, env: &Env<'_>, row: &Row) {
    let mut lines = vec![
        env.texts
            .fmt("panel-sources-tooltip-path", &[("path", &row.doc.path_abs)]),
    ];
    if let Some(rel) = &row.doc.path_rel {
        lines.push(
            env.texts
                .fmt("panel-sources-tooltip-relative", &[("path", rel)]),
        );
    }
    lines.push(env.texts.fmt(
        "panel-sources-tooltip-size",
        &[("size", &frame::bytes_text(row.doc.size))],
    ));
    if let Some(brief) = &row.brief {
        if !brief.unembedded.is_empty() {
            lines.push(env.texts.fmt(
                "panel-sources-fonts-tooltip",
                &[("names", &brief.unembedded.join(", "))],
            ));
        }
        if let Some(condition) = &brief.condition {
            lines.push(
                env.texts
                    .fmt("panel-sources-pdfx-tooltip", &[("condition", condition)]),
            );
        }
    }
    response.clone().on_hover_text(lines.join("\n"));
}

/// Selects with a click (`update_view select`): one source, one added or taken out with `Ctrl`,
/// a span from the last one with `Shift`.
#[allow(clippy::too_many_arguments)]
fn select(
    env: &Env<'_>,
    doc: DocId,
    table: &Table,
    index: usize,
    modifiers: Modifiers,
    selection: &[SourceId],
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    let clicked = table.rows[index].doc.id;
    let (items, mode) = if modifiers.shift {
        let from = local
            .anchor
            .and_then(|anchor| table.rows.iter().position(|row| row.doc.id == anchor))
            .unwrap_or(index);
        let (a, b) = (from.min(index), from.max(index));
        (
            table.rows[a..=b]
                .iter()
                .map(|row| SelectionItem::Source { id: row.doc.id })
                .collect(),
            SelectMode::Replace,
        )
    } else if modifiers.command {
        local.anchor = Some(clicked);
        (
            vec![SelectionItem::Source { id: clicked }],
            SelectMode::Toggle,
        )
    } else {
        local.anchor = Some(clicked);
        (
            vec![SelectionItem::Source { id: clicked }],
            SelectMode::Replace,
        )
    };
    let _ = (env, selection);
    out.push(Out::Request(Box::new(Request::UpdateView {
        doc,
        change: ViewChange::Select { items, mode },
    })));
}

/// The double click: relink a missing source, reload a changed one, else show its pages.
fn open_row(
    ctx: &egui::Context,
    env: &Env<'_>,
    doc: DocId,
    row: &Row,
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    match row.doc.status {
        SourceStatus::Missing => {
            if !frame::writable(env) {
                return;
            }
            local.relink = Some((row.doc.id, String::new()));
        }
        SourceStatus::Changed => reload(env, doc, row, out),
        SourceStatus::Ok => show_pages(ctx, doc, row.doc.id, out),
    }
}

/// Reloads a changed file: the same file takes the place of the source.
fn reload(env: &Env<'_>, doc: DocId, row: &Row, out: &mut Vec<Out>) {
    if !frame::writable(env) {
        return;
    }
    out.push(Out::Task(Box::new(TaskSpec::ReplaceSource {
        doc,
        source: row.doc.id,
        file: row.doc.path_abs.clone(),
        password: None,
        remember: Remember::Session,
    })));
}

/// The Pages panel shows only the pages of the source, and it is brought up if it is not in
/// view (closed, or behind another tab).
fn show_pages(ctx: &egui::Context, doc: DocId, source: SourceId, out: &mut Vec<Out>) {
    super::pages::show_source(ctx, doc, source);
    out.push(Out::Run(Invocation::with(
        "window.panel",
        json!({ "panel": "pages" }),
    )));
}

/// The context menu of a row.
fn menu(ui: &mut Ui, env: &Env<'_>, doc: DocId, row: &Row, local: &mut Local, out: &mut Vec<Out>) {
    if ui
        .button(env.texts.get("panel-sources-menu-show-pages"))
        .clicked()
    {
        show_pages(ui.ctx(), doc, row.doc.id, out);
        ui.close();
    }
    let writable = frame::writable(env);
    if ui
        .add_enabled(
            writable,
            egui::Button::new(env.texts.get("panel-sources-menu-relink")),
        )
        .clicked()
    {
        local.relink = Some((row.doc.id, String::new()));
        ui.close();
    }
    if ui
        .add_enabled(
            writable && row.doc.status == SourceStatus::Changed,
            egui::Button::new(env.texts.get("panel-sources-menu-reload")),
        )
        .clicked()
    {
        reload(env, doc, row, out);
        ui.close();
    }
    if ui
        .add_enabled(
            writable,
            egui::Button::new(env.texts.get("panel-sources-menu-replace")),
        )
        .clicked()
    {
        local.relink = Some((row.doc.id, row.doc.path_abs.clone()));
        ui.close();
    }
    ui.separator();
    if ui
        .add_enabled(
            row.doc.status != SourceStatus::Missing,
            egui::Button::new(env.texts.get("panel-sources-menu-reveal")),
        )
        .clicked()
    {
        out.push(Out::Reveal(row.doc.path_abs.clone()));
        ui.close();
    }
    if ui
        .add_enabled(
            row.doc.status != SourceStatus::Missing,
            egui::Button::new(env.texts.get("panel-sources-menu-open")),
        )
        .clicked()
    {
        out.push(Out::Open(row.doc.path_abs.clone()));
        ui.close();
    }
    ui.separator();
    if frame::command_menu_item(ui, env, "edit.delete", "panel-sources-menu-remove", out) {
        ui.close();
    }
}

/// The keys of the table: arrows move, `Enter` shows the pages, `Del` removes (as `edit.delete`).
#[allow(clippy::too_many_arguments)]
fn keys(
    ui: &Ui,
    env: &Env<'_>,
    doc: DocId,
    table: &Table,
    focused: Option<usize>,
    selection: &[SourceId],
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    let Some(index) = focused else { return };
    let (up, down, enter) = ui.input(|i| {
        (
            i.key_pressed(Key::ArrowUp),
            i.key_pressed(Key::ArrowDown),
            i.key_pressed(Key::Enter),
        )
    });
    let target = if up && index > 0 {
        Some(index - 1)
    } else if down && index + 1 < table.rows.len() {
        Some(index + 1)
    } else {
        None
    };
    if let Some(target) = target {
        let shift = ui.input(|i| i.modifiers.shift);
        select(
            env,
            doc,
            table,
            target,
            Modifiers {
                shift,
                ..Modifiers::NONE
            },
            selection,
            local,
            out,
        );
        let id = row_id(ui, doc, table.rows[target].doc.id);
        ui.ctx().memory_mut(|m| m.request_focus(id));
    }
    if enter {
        show_pages(ui.ctx(), doc, table.rows[index].doc.id, out);
    }
}

fn row_id(ui: &Ui, doc: DocId, source: SourceId) -> Id {
    ui.scope_id().with(("source-row", doc.0, source))
}

/// The fields below the table: a new file for a source, a password.
fn editors(
    ui: &mut Ui,
    env: &Env<'_>,
    doc: DocId,
    table: &Table,
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    // A source the analysis found protected asks for its password (spec 2.4). One editor is open
    // at a time: it stays while its source asks, and the next protected source takes its place
    // when this one is handled.
    let protected: Vec<SourceId> = table
        .rows
        .iter()
        .filter(|row| {
            row.brief.is_none()
                && row.findings.errors > 0
                && encrypted_by_issue(env, doc, row.doc.id)
        })
        .map(|row| row.doc.id)
        .collect();
    if local
        .password
        .as_ref()
        .is_some_and(|(id, ..)| !protected.contains(id))
    {
        local.password = None;
    }
    if local.password.is_none()
        && let Some(first) = protected.first()
    {
        local.password = Some((*first, String::new(), false));
    }
    if let Some((source, text)) = local.relink.clone() {
        let Some(row) = table.row(source) else {
            local.relink = None;
            return;
        };
        ui.add_space(space::S2);
        let label = env
            .texts
            .fmt("panel-sources-relink-label", &[("file", &row.name)]);
        ui.label(egui::RichText::new(&label).color(env.t.text_secondary));
        let mut text = text;
        let mut apply = false;
        let mut cancel = false;
        ui.horizontal(|ui| {
            let field = ui.add(
                egui::TextEdit::singleline(&mut text)
                    .hint_text(env.texts.get("panel-sources-relink-hint"))
                    .desired_width(ui.available_width() - 190.0),
            );
            field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, &label));
            if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                apply = true;
            }
            if ui
                .add_enabled(
                    !text.trim().is_empty(),
                    egui::Button::new(env.texts.get("panel-sources-relink-apply")),
                )
                .clicked()
            {
                apply = true;
            }
            if ui
                .button(env.texts.get("panel-sources-relink-cancel"))
                .clicked()
            {
                cancel = true;
            }
        });
        if apply && !text.trim().is_empty() {
            out.push(Out::Task(Box::new(TaskSpec::ReplaceSource {
                doc,
                source,
                file: text.trim().to_owned(),
                password: None,
                remember: Remember::Session,
            })));
            local.relink = None;
        } else if cancel {
            local.relink = None;
        } else {
            local.relink = Some((source, text));
        }
    }
    if let Some((source, text, remember)) = local.password.clone() {
        let Some(row) = table.row(source) else {
            local.password = None;
            return;
        };
        ui.add_space(space::S2);
        let label = env
            .texts
            .fmt("panel-sources-password-label", &[("file", &row.name)]);
        ui.label(egui::RichText::new(&label).color(env.t.text_secondary));
        let (mut text, mut remember) = (text, remember);
        let mut apply = false;
        ui.horizontal(|ui| {
            let field = ui.add(
                egui::TextEdit::singleline(&mut text)
                    .password(true)
                    .desired_width(ui.available_width() - 260.0),
            );
            field.widget_info(|| WidgetInfo::labeled(Role::PasswordInput, true, &label));
            if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                apply = true;
            }
            ui.checkbox(
                &mut remember,
                env.texts.get("panel-sources-password-remember"),
            );
            if ui
                .add_enabled(
                    !text.is_empty() && frame::writable(env),
                    egui::Button::new(env.texts.get("panel-sources-password-apply")),
                )
                .clicked()
            {
                apply = true;
            }
        });
        if apply && !text.is_empty() && frame::writable(env) {
            // The password goes into the task and nowhere else: the session keeps it for the
            // session or in the key store, the job never holds it (plan 4.9).
            out.push(Out::Task(Box::new(TaskSpec::ReplaceSource {
                doc,
                source,
                file: row.doc.path_abs.clone(),
                password: Some(spork_session::Secret::new(std::mem::take(&mut text))),
                remember: if remember {
                    Remember::Keyring
                } else {
                    Remember::Session
                },
            })));
            local.password = None;
        } else {
            local.password = Some((source, text, remember));
        }
    }
}

/// Whether a finding `E_SOURCE_ENCRYPTED` names the source.
fn encrypted_by_issue(env: &Env<'_>, doc: DocId, source: SourceId) -> bool {
    let Some(store) = env.state.store_of(doc) else {
        return false;
    };
    match store
        .get(&Slice::Issues)
        .and_then(|entry| entry.data.as_ref())
    {
        Some(SliceData::Issues { issues, .. }) => issues.iter().any(|issue| {
            issue.code == IssueCode::SourceEncrypted
                && frame::source_of_issue(&issue.location) == Some(source)
        }),
        _ => false,
    }
}

/// The details of the selected source, folded away until asked for.
fn details(ui: &mut Ui, env: &Env<'_>, table: &Table, selection: &[SourceId], local: &mut Local) {
    let Some(row) = selection
        .first()
        .filter(|_| selection.len() == 1)
        .and_then(|id| table.row(*id))
    else {
        return;
    };
    ui.add_space(space::S2);
    let header = egui::CollapsingHeader::new(env.texts.get("panel-sources-details"))
        .default_open(local.details)
        .show(ui, |ui| {
            let none = env.texts.get("panel-sources-unavailable");
            let dpi = row.doc.fallback_dpi.map_or_else(
                || env.texts.get("panel-sources-detail-dpi-hint"),
                |d| d.to_string(),
            );
            line(ui, env, "panel-sources-detail-dpi", &dpi);
            let layers = row
                .brief
                .as_ref()
                .map_or_else(|| none.clone(), |b| b.layers.to_string());
            line(ui, env, "panel-sources-detail-layers", &layers);
            let repairs = row.brief.as_ref().map_or_else(
                || none.clone(),
                |b| {
                    if b.repairs.is_empty() {
                        none.clone()
                    } else {
                        b.repairs.join("; ")
                    }
                },
            );
            line(ui, env, "panel-sources-detail-repairs", &repairs);
            let encryption = match row.brief.as_ref().and_then(|b| b.encryption) {
                Some(true) => env.texts.get("panel-sources-encrypted-user"),
                Some(false) => env.texts.get("panel-sources-encrypted-owner"),
                None => env.texts.get("panel-sources-encrypted-none"),
            };
            line(ui, env, "panel-sources-detail-encryption", &encryption);
        });
    local.details = header.openness > 0.5;
}

fn line(ui: &mut Ui, env: &Env<'_>, key: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(env.texts.get(key)).color(env.t.text_secondary));
        ui.label(value);
    });
}

/// Files dropped on the panel are added to the job (`add_sources`).
fn drop_files(ui: &Ui, env: &Env<'_>, doc: DocId, area: Rect, out: &mut Vec<Out>) {
    let Some((sources, _)) = frame::dropped_sources(ui, area) else {
        return;
    };
    if !frame::writable(env) {
        return;
    }
    out.push(Out::Task(Box::new(TaskSpec::AddSources {
        doc,
        files: sources,
        part: frame::first_part(env, doc),
        at: None,
        passwords: std::collections::BTreeMap::default(),
        remember: Remember::Session,
    })));
}
