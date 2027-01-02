// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Variable Daten" (`docs/specs/ui/panels-domain.md` 3): the data source of the job
//! with its format, selection and binding to layouts, the fields and where marks use them, and
//! the records as a table that asks for its rows page by page.
//!
//! Four tabs: Datenquelle, Felder, Datensätze, Prüfung. The panel reads the slice of the job and
//! the findings; the records come from the slices `records { start, count }`, which it wants
//! only while the job has a data source and only around the rows in view. Whether the data
//! source is open follows from the first page of records (`no-data` says it was not read yet)
//! and from the task `open_data`.
//!
//! Interim states: the check of the records (PD4) and the jump to the canvas (PD5) do not exist
//! in the session yet; the button is greyed out and the navigator only moves to a row of the
//! table (`panels-domain.md` 1.4).

pub mod model;

use std::collections::BTreeMap;

use egui::{
    Align2, Checkbox, ComboBox, FontId, Id, Key, Modifiers, Rect, Role, ScrollArea, Sense, Stroke,
    TextEdit, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use serde_json::{Value, json};
use spork_model::data::{Delimiter, TextEncoding};
use spork_model::{DataFormat, DataSource, Issue, Job};
use spork_session::{DocId, Slice, SliceData};

use self::model::Phase;
use super::frame;
use crate::commands::invocation::Invocation;
use crate::design::tokens::space;
use crate::panels::marks::model::{self as marks_model, Found, StateAssets};
use crate::session::SliceStore;
use crate::shell::chrome::{Env, LibraryOp, Out, claim_key, error_text};

pub use self::model::Tab;

/// Height of a row of the table.
const ROW_H: f32 = 22.0;
/// Width of the column `record`.
const RECORD_W: f32 = 72.0;
/// Width of the column of a field.
const COLUMN_W: f32 = 150.0;
/// Width of the text fields.
const FIELD_W: f32 = 160.0;

/// What the panel keeps between frames, for each document.
#[derive(Clone, Debug, Default)]
struct Local {
    /// The tab that is shown.
    tab: Tab,
    /// The record the navigator and the table are at, counted from 0.
    current: u64,
    /// The keyboard goes to the row of `current` as soon as it is drawn.
    focus: bool,
    /// The keyboard moved `current`: scroll its row into the view.
    reveal: bool,
    /// Scroll offset and height of the table in the last frame.
    scroll: (f32, f32),
    /// Horizontal scroll offset of the table in the last frame (the header follows it).
    across: f32,
    /// What the user is typing into a text field that is not sent yet, by field.
    edits: BTreeMap<&'static str, String>,
}

fn local_id(doc: DocId) -> Id {
    Id::unique(("variable-data-panel", doc.0))
}

fn row_id(doc: DocId, row: u64) -> Id {
    Id::unique(("variable-data-row", doc.0, row))
}

/// Shows the tab `tab` the next time the panel of `doc` is drawn (`job.data.source`,
/// `job.data.fields`, `job.data.preview`, `job.data.check`).
pub fn show_tab(ctx: &egui::Context, doc: DocId, tab: Tab) {
    let id = local_id(doc);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    local.tab = tab;
    ctx.data_mut(|d| d.insert_temp(id, local));
}

/// A short note in the middle of the panel.
fn note(ui: &mut Ui, env: &Env<'_>, text: &str) {
    ui.add_space(space::S3);
    ui.vertical_centered(|ui| {
        ui.colored_label(env.t.text_secondary, text);
    });
}

fn job_of(store: &SliceStore) -> Option<&Job> {
    match store.get(&Slice::Job)?.data.as_ref()? {
        SliceData::Job { job } => Some(job),
        _ => None,
    }
}

fn issues_of(store: &SliceStore) -> &[Issue] {
    match store
        .get(&Slice::Issues)
        .and_then(|entry| entry.data.as_ref())
    {
        Some(SliceData::Issues { issues, .. }) => issues,
        _ => &[],
    }
}

/// What the tabs are drawn from.
struct Cx<'a> {
    env: &'a Env<'a>,
    doc: DocId,
    job: &'a Job,
    store: &'a SliceStore,
    phase: &'a Phase<'a>,
    issues: &'a [Issue],
    writable: bool,
}

/// The panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let Some(doc) = env.active else {
        return;
    };
    let ctx = ui.ctx().clone();
    let id = local_id(doc);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    frame::want(&ctx, doc, [Slice::Job, Slice::Issues]);
    let Some(store) = env.state.store_of(doc) else {
        note(ui, env, &env.texts.get("panel-variable-data-loading"));
        return;
    };
    let Some(job) = job_of(store) else {
        note(ui, env, &env.texts.get("panel-variable-data-loading"));
        return;
    };
    // The first page tells whether the source was read, and how many records there are.
    if job.data.is_some() {
        frame::want(&ctx, doc, [model::page_slice(0)]);
    }
    let task = model::last_open(
        &env.state.tasks,
        &env.state.data_reads,
        doc,
        job.data.as_ref(),
    );
    let phase = model::phase(job.data.as_ref(), task, store.get(&model::page_slice(0)));
    let cx = Cx {
        env,
        doc,
        job,
        store,
        phase: &phase,
        issues: issues_of(store),
        writable: frame::writable(env),
    };
    if let Phase::Opened(page) = &phase {
        local.current = local.current.min(page.total.saturating_sub(1));
    }
    let inside = focus_inside(ui);
    if inside {
        tab_keys(&ctx, &mut local);
    }
    tabs(ui, &cx, &mut local);
    if local.tab != Tab::Source {
        // The fields of the source tab are not drawn and cannot lose the keyboard any more:
        // what was typed into them is sent as if they had been left.
        for (key, text) in std::mem::take(&mut local.edits) {
            if cx.writable {
                send_text(&cx, key, &text, out);
            }
        }
    }
    ui.separator();
    match local.tab {
        Tab::Source => source_tab(ui, &cx, &mut local, out),
        Tab::Fields => fields_tab(ui, &cx, out),
        Tab::Records => records_tab(ui, &cx, &mut local, inside, out),
        Tab::Check => check_tab(ui, &cx, out),
    }
    ctx.data_mut(|d| d.insert_temp(id, local));
}

/// The keyboard focus is on a widget inside the panel.
fn focus_inside(ui: &Ui) -> bool {
    let ctx = ui.ctx();
    let area = ui.max_rect();
    ctx.memory(egui::Memory::focused)
        .and_then(|id| ctx.read_response(id))
        .is_some_and(|r| area.contains(r.rect.center()))
}

/// `Strg+Tab` and `Strg+Umschalt+Tab` change the tab while the panel has the keyboard.
fn tab_keys(ctx: &egui::Context, local: &mut Local) {
    claim_key(ctx, Key::Tab);
    let ctrl = Modifiers::CTRL;
    if ctx.input_mut(|i| i.consume_key(ctrl | Modifiers::SHIFT, Key::Tab)) {
        local.tab = local.tab.step(false);
    } else if ctx.input_mut(|i| i.consume_key(ctrl, Key::Tab)) {
        local.tab = local.tab.step(true);
    }
}

/// The row of tabs.
fn tabs(ui: &mut Ui, cx: &Cx<'_>, local: &mut Local) {
    let texts = cx.env.texts;
    ui.scope_builder(
        UiBuilder::new()
            .accessibility_role(Role::TabList)
            .accessibility_label(texts.get("panel-variable-data-tabs")),
        |ui| {
            ui.horizontal_wrapped(|ui| {
                for tab in Tab::ALL {
                    let title = texts.get(tab.key());
                    let selected = local.tab == tab;
                    let response = ui.add(egui::Button::selectable(selected, &title));
                    response.widget_info(|| WidgetInfo::labeled(Role::Tab, true, &title));
                    ui.ctx()
                        .accesskit_node_builder(response.id, |node| node.set_selected(selected));
                    if response.clicked() {
                        local.tab = tab;
                    }
                }
            });
        },
    );
}

// --- states ---------------------------------------------------------------------------------

/// The text of a failed read: what the task said, else the text of the code.
fn failure(texts: &crate::texts::Texts, error: &spork_session::RpcError) -> String {
    if error.code == "task-failed" && !error.message.is_empty() {
        error.message.clone()
    } else {
        error_text(texts, error)
    }
}

fn reading_text(texts: &crate::texts::Texts, step: Option<&str>) -> String {
    match step {
        Some(step) if texts.has(step) => texts.get(step),
        _ => texts.get("task-step-read-data"),
    }
}

/// The text and the buttons of a state in which the tab has nothing to show; `Some` with the page
/// of records when the source is open.
fn gate<'a>(ui: &mut Ui, cx: &Cx<'a>, out: &mut Vec<Out>) -> Option<model::Page<'a>> {
    let env = cx.env;
    let texts = env.texts;
    match cx.phase {
        Phase::Opened(page) => return Some(*page),
        Phase::NoSource => {
            note(ui, env, &texts.get("panel-variable-data-no-source"));
            ui.vertical_centered(|ui| {
                frame::command_button(
                    ui,
                    env,
                    "job.data.source",
                    "panel-variable-data-choose-source",
                    out,
                );
            });
        }
        Phase::NotOpened => {
            note(ui, env, &texts.get("panel-variable-data-not-opened"));
            ui.vertical_centered(|ui| {
                frame::command_button(
                    ui,
                    env,
                    "panel.variable_data.reload",
                    "panel-variable-data-open",
                    out,
                );
            });
        }
        Phase::Reading { step, fraction } => {
            note(ui, env, &reading_text(texts, *step));
            if let Some(share) = fraction {
                ui.add(egui::ProgressBar::new(*share).desired_width(ui.available_width()));
            }
        }
        Phase::Failed(error) => {
            note(
                ui,
                env,
                &texts.fmt(
                    "panel-variable-data-error",
                    &[("text", &failure(texts, error))],
                ),
            );
            ui.vertical_centered(|ui| {
                frame::command_button(
                    ui,
                    env,
                    "job.data.source",
                    "panel-variable-data-choose-file",
                    out,
                );
            });
        }
    }
    None
}

// --- tab Datenquelle -------------------------------------------------------------------------

/// A change of the data source: `set_property` first, then `open_data` once it is accepted.
fn edit(cx: &Cx<'_>, pointer: &str, value: Value, out: &mut Vec<Out>) {
    out.push(Out::SetData {
        doc: cx.doc,
        request: Box::new(model::set_job(cx.doc, pointer, value)),
    });
}

/// A text field that sends its text when it loses the keyboard. Returns the text to send.
fn text_field(
    ui: &mut Ui,
    local: &mut Local,
    key: &'static str,
    current: &str,
    hint: &str,
    label: &egui::Response,
) -> Option<String> {
    let mut text = local
        .edits
        .get(key)
        .cloned()
        .unwrap_or_else(|| current.to_owned());
    let response = ui.add(
        TextEdit::singleline(&mut text)
            .hint_text(hint)
            .desired_width(FIELD_W),
    );
    let response = response.labelled_by(label.id);
    if response.changed() {
        local.edits.insert(key, text.clone());
    }
    if !response.lost_focus() {
        // A draft of a field that lost the keyboard while it was not drawn (the panel or the
        // document was changed) is no longer shown as if it applied.
        if !response.has_focus() && local.edits.remove(key).is_some() {
            ui.ctx().request_repaint();
        }
        return None;
    }
    local.edits.remove(key);
    let cancelled = ui.input(|i| i.key_pressed(Key::Escape));
    (!cancelled && text != current).then_some(text)
}

/// Writes the text of the field `key` (`first`, `count`, `sheet`) into the data source, unless
/// it is what the source holds already. A text that names no record leaves the source as it is.
fn send_text(cx: &Cx<'_>, key: &str, text: &str, out: &mut Vec<Out>) {
    let Some(data) = cx.job.data.as_ref() else {
        return;
    };
    let text = text.trim();
    match key {
        "first" => {
            // Counted from 1; anything else is not a record and the field goes back.
            if let Ok(first) = text.parse::<u64>()
                && first >= 1
                && first != data.first
            {
                edit(cx, "/data/first", json!(first), out);
            }
        }
        "count" => {
            if text.is_empty() {
                if data.count.is_some() {
                    edit(cx, "/data/count", Value::Null, out);
                }
            } else if let Ok(count) = text.parse::<u64>()
                && count >= 1
                && Some(count) != data.count
            {
                edit(cx, "/data/count", json!(count), out);
            }
        }
        "sheet" => {
            let DataFormat::Spreadsheet { sheet, .. } = &data.format else {
                return;
            };
            if sheet.as_deref().unwrap_or("") != text {
                let value = if text.is_empty() {
                    Value::Null
                } else {
                    json!(text)
                };
                edit(cx, "/data/format/sheet", value, out);
            }
        }
        _ => {}
    }
}

fn delimiter_key(delimiter: Delimiter) -> &'static str {
    match delimiter {
        Delimiter::Auto => "panel-variable-data-delimiter-auto",
        Delimiter::Comma => "panel-variable-data-delimiter-comma",
        Delimiter::Semicolon => "panel-variable-data-delimiter-semicolon",
        Delimiter::Tab => "panel-variable-data-delimiter-tab",
        Delimiter::Pipe => "panel-variable-data-delimiter-pipe",
    }
}

fn encoding_key(encoding: TextEncoding) -> &'static str {
    match encoding {
        TextEncoding::Auto => "panel-variable-data-encoding-auto",
        TextEncoding::Utf8 => "panel-variable-data-encoding-utf8",
        TextEncoding::Utf16le => "panel-variable-data-encoding-utf16le",
        TextEncoding::Utf16be => "panel-variable-data-encoding-utf16be",
        TextEncoding::Windows1252 => "panel-variable-data-encoding-windows1252",
        TextEncoding::Iso8859_15 => "panel-variable-data-encoding-iso8859_15",
    }
}

const DELIMITERS: [Delimiter; 5] = [
    Delimiter::Auto,
    Delimiter::Comma,
    Delimiter::Semicolon,
    Delimiter::Tab,
    Delimiter::Pipe,
];

const ENCODINGS: [TextEncoding; 6] = [
    TextEncoding::Auto,
    TextEncoding::Utf8,
    TextEncoding::Utf16le,
    TextEncoding::Utf16be,
    TextEncoding::Windows1252,
    TextEncoding::Iso8859_15,
];

/// A combo box with a label; returns the entry picked.
fn choice<T: Copy + PartialEq>(
    ui: &mut Ui,
    cx: &Cx<'_>,
    id: &str,
    label: &egui::Response,
    options: &[T],
    selected: T,
    key: impl Fn(T) -> &'static str,
) -> Option<T> {
    let texts = cx.env.texts;
    let mut picked = None;
    let out = ComboBox::from_id_salt((id, cx.doc.0))
        .selected_text(texts.get(key(selected)))
        .width(FIELD_W)
        .show_ui(ui, |ui| {
            for option in options {
                if ui
                    .selectable_label(*option == selected, texts.get(key(*option)))
                    .clicked()
                {
                    picked = Some(*option);
                }
            }
        });
    out.response.labelled_by(label.id);
    picked
}

fn source_tab(ui: &mut Ui, cx: &Cx<'_>, local: &mut Local, out: &mut Vec<Out>) {
    ScrollArea::vertical()
        .id_salt(("variable-data-source", cx.doc.0))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            file_section(ui, cx, out);
            if let Some(data) = &cx.job.data {
                ui.add_enabled_ui(cx.writable, |ui| {
                    format_section(ui, cx, data, local, out);
                    selection_section(ui, cx, data, local, out);
                });
            }
            binding_section(ui, cx, out);
        });
}

fn heading(ui: &mut Ui, cx: &Cx<'_>, key: &str) {
    ui.add_space(space::S2);
    ui.label(
        egui::RichText::new(cx.env.texts.get(key))
            .strong()
            .color(cx.env.t.text_primary),
    );
}

/// The file, its state and the buttons.
fn file_section(ui: &mut Ui, cx: &Cx<'_>, out: &mut Vec<Out>) {
    let env = cx.env;
    let texts = env.texts;
    let t = env.t;
    let Some(data) = &cx.job.data else {
        ui.colored_label(t.text_secondary, texts.get("panel-variable-data-no-source"));
        frame::command_button(
            ui,
            env,
            "job.data.source",
            "panel-variable-data-choose-source",
            out,
        );
        return;
    };
    heading(ui, cx, "panel-variable-data-section-file");
    let shown = data.path_rel.as_deref().unwrap_or(&data.path_abs);
    let path = ui.add(egui::Label::new(egui::RichText::new(shown).monospace()).truncate());
    path.on_hover_text(texts.fmt(
        "panel-variable-data-path-tooltip",
        &[("path", &data.path_abs)],
    ));
    let (colour, text) = match cx.phase {
        Phase::Opened(page) => (
            t.success,
            texts.fmt(
                "panel-variable-data-status-open",
                &[
                    ("records", &page.total.to_string()),
                    ("fields", &page.fields.len().to_string()),
                ],
            ),
        ),
        Phase::Reading { step, .. } => (t.text_secondary, reading_text(texts, *step)),
        Phase::Failed(error) => (
            t.danger,
            texts.fmt(
                "panel-variable-data-status-error",
                &[("text", &failure(texts, error))],
            ),
        ),
        _ => (
            t.text_secondary,
            texts.get("panel-variable-data-status-closed"),
        ),
    };
    ui.colored_label(colour, text);
    ui.horizontal_wrapped(|ui| {
        frame::command_button(
            ui,
            env,
            "job.data.source",
            "panel-variable-data-choose-file",
            out,
        );
        frame::command_button(
            ui,
            env,
            "panel.variable_data.reload",
            "panel-variable-data-reload",
            out,
        );
        frame::command_button(
            ui,
            env,
            "panel.variable_data.remove",
            "panel-variable-data-remove",
            out,
        );
    });
}

/// Delimiter, encoding and header line of text; sheet and header line of a spreadsheet.
fn format_section(
    ui: &mut Ui,
    cx: &Cx<'_>,
    data: &DataSource,
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    let texts = cx.env.texts;
    heading(ui, cx, "panel-variable-data-section-format");
    egui::Grid::new(("variable-data-format", cx.doc.0))
        .num_columns(2)
        .show(ui, |ui| match &data.format {
            DataFormat::Delimited {
                delimiter,
                encoding,
                header,
            } => {
                let label = ui.label(texts.get("panel-variable-data-delimiter"));
                if let Some(picked) = choice(
                    ui,
                    cx,
                    "vdp-delimiter",
                    &label,
                    &DELIMITERS,
                    *delimiter,
                    delimiter_key,
                ) {
                    edit(cx, "/data/format/delimiter", model::wire(&picked), out);
                }
                ui.end_row();
                let label = ui.label(texts.get("panel-variable-data-encoding"));
                if let Some(picked) = choice(
                    ui,
                    cx,
                    "vdp-encoding",
                    &label,
                    &ENCODINGS,
                    *encoding,
                    encoding_key,
                ) {
                    edit(cx, "/data/format/encoding", model::wire(&picked), out);
                }
                ui.end_row();
                ui.label("");
                header_box(ui, cx, *header, out);
                ui.end_row();
            }
            DataFormat::Spreadsheet { sheet, header } => {
                let label = ui.label(texts.get("panel-variable-data-sheet"));
                let current = sheet.clone().unwrap_or_default();
                let hint = texts.get("panel-variable-data-sheet-hint");
                if let Some(text) = text_field(ui, local, "sheet", &current, &hint, &label) {
                    send_text(cx, "sheet", &text, out);
                }
                ui.end_row();
                ui.label("");
                header_box(ui, cx, *header, out);
                ui.end_row();
            }
        });
}

fn header_box(ui: &mut Ui, cx: &Cx<'_>, header: bool, out: &mut Vec<Out>) {
    let mut on = header;
    let response = ui.add(Checkbox::new(
        &mut on,
        cx.env.texts.get("panel-variable-data-header"),
    ));
    if response.changed() {
        edit(cx, "/data/format/header", json!(on), out);
    }
}

/// First record and number of records.
fn selection_section(
    ui: &mut Ui,
    cx: &Cx<'_>,
    data: &DataSource,
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    let texts = cx.env.texts;
    heading(ui, cx, "panel-variable-data-section-selection");
    egui::Grid::new(("variable-data-selection", cx.doc.0))
        .num_columns(2)
        .show(ui, |ui| {
            let label = ui.label(texts.get("panel-variable-data-first"));
            if let Some(text) = text_field(ui, local, "first", &data.first.to_string(), "1", &label)
            {
                send_text(cx, "first", &text, out);
            }
            ui.end_row();
            let label = ui.label(texts.get("panel-variable-data-count"));
            let current = data.count.map(|n| n.to_string()).unwrap_or_default();
            let hint = texts.get("panel-variable-data-count-hint");
            if let Some(text) = text_field(ui, local, "count", &current, &hint, &label) {
                send_text(cx, "count", &text, out);
            }
            ui.end_row();
        });
}

/// One switch per layout.
fn binding_section(ui: &mut Ui, cx: &Cx<'_>, out: &mut Vec<Out>) {
    let env = cx.env;
    let texts = env.texts;
    heading(ui, cx, "panel-variable-data-section-binding");
    if cx.job.layouts.is_empty() {
        ui.colored_label(
            env.t.text_secondary,
            texts.get("panel-variable-data-no-layouts"),
        );
        return;
    }
    for layout in &cx.job.layouts {
        let allowed = model::can_bind(layout, cx.job.data.is_some());
        let mut on = layout.variable_data;
        // Switching off is always possible.
        let enabled = cx.writable && (on || allowed.is_ok());
        let label = texts.fmt("panel-variable-data-binding", &[("name", &layout.name)]);
        let mut response = ui.add_enabled(enabled, Checkbox::new(&mut on, label));
        if let (Err(reason), false) = (allowed, layout.variable_data) {
            let why = texts.get(reason.key());
            response = response.on_disabled_hover_text(why.clone());
            ui.indent(("variable-data-why", layout.id.to_string()), |ui| {
                ui.colored_label(env.t.text_secondary, why);
            });
        }
        if response.changed() {
            out.push(Out::Request(Box::new(model::set_layout(
                cx.doc,
                layout.id,
                "/variable_data",
                json!(on),
            ))));
        }
        for issue in model::binding_findings(cx.issues, layout.id) {
            ui.indent(("variable-data-finding", layout.id.to_string()), |ui| {
                ui.colored_label(env.t.warning, texts.issue(issue));
            });
        }
    }
}

// --- tab Felder --------------------------------------------------------------------------

/// The names of the marks that use each field, in the order of the fields.
fn usage(cx: &Cx<'_>, fields: &[String], out: &mut Vec<Out>) -> Vec<Vec<String>> {
    let texts = cx.env.texts;
    let assets = StateAssets {
        job: cx.job,
        state: cx.env.state,
    };
    let many = cx.job.layouts.len() > 1;
    let mut used: Vec<Vec<String>> = vec![Vec::new(); fields.len()];
    for layout in &cx.job.layouts {
        for inst in &layout.marks {
            let def = match marks_model::resolve(inst, &assets) {
                Found::Ready(def) => def,
                Found::Loading => {
                    if let Some(id) = marks_model::library_of(inst) {
                        out.push(Out::Library(LibraryOp::Load(StateAssets::mark_ref(id))));
                    }
                    continue;
                }
                Found::Missing => continue,
            };
            let mut name = def.name.clone();
            // A built-in mark of the library is shown under its name in the interface language.
            if let Some(id) = marks_model::library_of(inst)
                && !cx.job.overrides.mark_defs.contains_key(id)
                && !inst.overrides.contains_key("name")
                && let Some(Some((_, layer))) = cx.env.state.asset(&StateAssets::mark_ref(id))
            {
                name = texts.library_name(*layer, id.as_str(), &name);
            }
            name = super::marks::shown_name(texts, &name);
            if many {
                name = format!("{name} ({})", layout.name);
            }
            for (field, marks) in fields.iter().zip(&mut used) {
                if model::uses_field(&def, field) && !marks.contains(&name) {
                    marks.push(name.clone());
                }
            }
        }
    }
    used
}

fn fields_tab(ui: &mut Ui, cx: &Cx<'_>, out: &mut Vec<Out>) {
    let Some(page) = gate(ui, cx, out) else {
        return;
    };
    let env = cx.env;
    let texts = env.texts;
    if page.fields.is_empty() {
        note(ui, env, &texts.get("panel-variable-data-no-fields"));
        return;
    }
    let used = usage(cx, page.fields, out);
    let first = page.records.first();
    ScrollArea::both()
        .id_salt(("variable-data-fields", cx.doc.0))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.scope_builder(
                UiBuilder::new()
                    .accessibility_role(Role::Table)
                    .accessibility_label(texts.get("panel-variable-data-tab-fields")),
                |ui| {
                    egui::Grid::new(("variable-data-fields-grid", cx.doc.0))
                        .num_columns(4)
                        .striped(true)
                        .spacing([space::S4, space::S1])
                        .show(ui, |ui| {
                            for key in [
                                "panel-variable-data-col-field",
                                "panel-variable-data-col-value",
                                "panel-variable-data-col-used",
                            ] {
                                let title = texts.get(key);
                                let label = ui.label(egui::RichText::new(&title).strong());
                                label.widget_info(|| {
                                    WidgetInfo::labeled(Role::ColumnHeader, true, &title)
                                });
                            }
                            ui.label("");
                            ui.end_row();
                            for (at, field) in page.fields.iter().enumerate() {
                                let name = ui.label(egui::RichText::new(field).strong());
                                name.widget_info(|| {
                                    WidgetInfo::labeled(Role::RowHeader, true, field)
                                });
                                let value =
                                    first.and_then(|r| r.get(at)).map_or("", String::as_str);
                                ui.label(value);
                                if used[at].is_empty() {
                                    ui.colored_label(env.t.text_secondary, "–");
                                } else {
                                    ui.label(used[at].join(", "));
                                }
                                add_mark_button(ui, cx, field, out);
                                ui.end_row();
                            }
                        });
                },
            );
        });
}

/// "Textmarke": adds a text mark with the field to the active layout.
fn add_mark_button(ui: &mut Ui, cx: &Cx<'_>, field: &str, out: &mut Vec<Out>) {
    let env = cx.env;
    let call = Invocation::with(
        "panel.variable_data.add_text_mark",
        json!({ "field": field }),
    );
    let status = crate::commands::registry::get(call.id.as_str())
        .map_or(Err("cmd-why-not-yet"), |spec| {
            crate::commands::dispatch::status(spec, env.facts)
        });
    let label = env.texts.get("panel-variable-data-add-mark");
    let mut response = ui.add_enabled(status.is_ok(), egui::Button::new(&label));
    response.widget_info(|| {
        WidgetInfo::labeled(
            Role::Button,
            status.is_ok(),
            env.texts
                .fmt("panel-variable-data-add-mark-named", &[("field", field)]),
        )
    });
    response = match status {
        Ok(()) => response.on_hover_text(env.texts.get("panel-variable-data-add-mark-tooltip")),
        Err(why) => response.on_disabled_hover_text(env.texts.get(why)),
    };
    if response.clicked() {
        out.push(Out::Run(call));
    }
}

// --- tab Datensätze ----------------------------------------------------------------------

fn records_tab(ui: &mut Ui, cx: &Cx<'_>, local: &mut Local, inside: bool, out: &mut Vec<Out>) {
    let env = cx.env;
    let texts = env.texts;
    if let Phase::Reading { .. } = cx.phase {
        note(ui, env, &texts.get("panel-variable-data-table-loading"));
        return;
    }
    let Some(page) = gate(ui, cx, out) else {
        return;
    };
    if page.total == 0 {
        note(ui, env, &texts.get("panel-variable-data-no-records"));
        return;
    }
    navigator(ui, cx, page.total, local, inside);
    table(ui, cx, &page, local, out);
}

/// "Datensatz [n] von N" with the buttons for the record before and after.
fn navigator(ui: &mut Ui, cx: &Cx<'_>, total: u64, local: &mut Local, inside: bool) {
    let texts = cx.env.texts;
    let ctx = ui.ctx().clone();
    let mut go: Option<u64> = None;
    if inside {
        for key in [Key::ArrowLeft, Key::ArrowRight] {
            claim_key(&ctx, key);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::ArrowLeft)) {
            go = Some(local.current.saturating_sub(1));
        } else if ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::ArrowRight)) {
            go = Some((local.current + 1).min(total - 1));
        }
    }
    ui.horizontal(|ui| {
        let label = ui.label(texts.get("panel-variable-data-record"));
        let before = step_button(ui, "◂", &texts.get("panel-variable-data-previous"));
        if before.clicked() {
            go = Some(local.current.saturating_sub(1));
        }
        let mut n = local.current + 1;
        let drag = ui.add(egui::DragValue::new(&mut n).range(1..=total).speed(0.2));
        let drag = drag.labelled_by(label.id);
        if drag.changed() {
            go = Some(n.clamp(1, total) - 1);
        }
        let after = step_button(ui, "▸", &texts.get("panel-variable-data-next"));
        if after.clicked() {
            go = Some((local.current + 1).min(total - 1));
        }
        ui.label(texts.fmt("panel-variable-data-of", &[("total", &total.to_string())]));
    });
    if let Some(to) = go
        && to != local.current
    {
        local.current = to;
        local.reveal = true;
    }
}

fn step_button(ui: &mut Ui, glyph: &str, name: &str) -> egui::Response {
    let response = ui.add(egui::Button::new(glyph).min_size(vec2(24.0, 0.0)));
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    response.on_hover_text(name)
}

/// The table: header row (follows the horizontal scrolling of the body) and the rows in view.
fn table(ui: &mut Ui, cx: &Cx<'_>, page: &model::Page<'_>, local: &mut Local, out: &mut Vec<Out>) {
    let env = cx.env;
    let t = env.t;
    let texts = env.texts;
    let ctx = ui.ctx().clone();
    let columns = 1 + page.fields.len();
    #[allow(clippy::cast_precision_loss, reason = "a handful of columns")]
    let width = RECORD_W + COLUMN_W * page.fields.len() as f32;
    let total = page.total;

    table_keys(&ctx, cx, local, total);

    // The header: drawn at the offset of the body in the frame before.
    let (header, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
    let clipped = ui.painter().with_clip_rect(header);
    clipped.rect_filled(header, 0.0, t.surface_2);
    let mut x = header.left() - local.across;
    for column in 0..columns {
        let w = if column == 0 { RECORD_W } else { COLUMN_W };
        let cell = Rect::from_min_size(pos2(x, header.top()), vec2(w, ROW_H));
        let title = if column == 0 {
            "record"
        } else {
            page.fields[column - 1].as_str()
        };
        clipped.with_clip_rect(cell.intersect(header)).text(
            pos2(cell.left() + 6.0, cell.center().y),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(12.0),
            t.text_primary,
        );
        let visible = cell.intersect(header);
        if visible.is_positive() {
            let id = Id::unique(("variable-data-column", cx.doc.0, column));
            ui.interact(visible, id, Sense::hover())
                .widget_info(|| WidgetInfo::labeled(Role::ColumnHeader, true, title));
        }
        x += w;
    }

    let step = ROW_H + ui.spacing().item_spacing.y;
    let mut area = ScrollArea::both()
        .id_salt(("variable-data-table", cx.doc.0))
        .auto_shrink([false, false]);
    if local.reveal {
        // Rows outside the view are not drawn: scroll the one the keyboard moved to into it.
        let (offset, height) = local.scroll;
        #[allow(clippy::cast_precision_loss, reason = "a row number in the view")]
        let top = local.current as f32 * step;
        if top < offset {
            area = area.vertical_scroll_offset(top);
        } else if top + ROW_H > offset + height {
            area = area.vertical_scroll_offset(top + ROW_H - height);
        }
        local.reveal = false;
    }
    let mut asked: Option<u64> = None;
    let mut drawn = false;
    let output = area.show_rows(
        ui,
        ROW_H,
        usize::try_from(total).unwrap_or(usize::MAX),
        |ui, range| {
            let first = range.start as u64;
            let end = range.end as u64;
            frame::want(
                &ctx,
                cx.doc,
                model::wanted_pages(first, end, Some(total))
                    .into_iter()
                    .map(model::page_slice),
            );
            for row in range {
                let row = row as u64;
                drawn |= row == local.current;
                if let Some(clicked) = record_row(ui, cx, page, row, width, local) {
                    asked = Some(clicked);
                }
            }
        },
    );
    local.scroll = (output.state.clamped_offset().y, output.inner_rect.height());
    local.across = output.state.clamped_offset().x;
    if drawn {
        local.focus = false;
    }
    if let Some(row) = asked {
        local.current = row;
    }
    let _ = (out, texts);
}

/// The keys of the table, while its current row has the keyboard.
fn table_keys(ctx: &egui::Context, cx: &Cx<'_>, local: &mut Local, total: u64) {
    if !ctx.memory(|m| m.has_focus(row_id(cx.doc, local.current))) || total == 0 {
        return;
    }
    for key in [
        Key::ArrowUp,
        Key::ArrowDown,
        Key::PageUp,
        Key::PageDown,
        Key::Home,
        Key::End,
        Key::Enter,
    ] {
        claim_key(ctx, key);
    }
    let pressed = |key: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    let page = {
        let rows = (local.scroll.1 / (ROW_H + 2.0)).floor();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let rows = rows.max(2.0) as u64;
        rows - 1
    };
    let last = total - 1;
    let to = if pressed(Key::ArrowDown) {
        Some((local.current + 1).min(last))
    } else if pressed(Key::ArrowUp) {
        Some(local.current.saturating_sub(1))
    } else if pressed(Key::PageDown) {
        Some((local.current + page).min(last))
    } else if pressed(Key::PageUp) {
        Some(local.current.saturating_sub(page))
    } else if pressed(Key::Home) {
        Some(0)
    } else if pressed(Key::End) {
        Some(last)
    } else if pressed(Key::Enter) {
        // "Show the record": without the jump to the canvas (PD5) the row is all there is.
        Some(local.current)
    } else {
        None
    };
    if let Some(to) = to {
        local.current = to;
        local.focus = true;
        local.reveal = true;
    }
}

/// One row of the table. Returns the row when it was clicked.
fn record_row(
    ui: &mut Ui,
    cx: &Cx<'_>,
    page: &model::Page<'_>,
    row: u64,
    width: f32,
    local: &mut Local,
) -> Option<u64> {
    let env = cx.env;
    let t = env.t;
    let texts = env.texts;
    let (rect, _) =
        ui.allocate_exact_size(vec2(width.max(ui.available_width()), ROW_H), Sense::hover());
    let id = row_id(cx.doc, row);
    let response = ui.interact(rect, id, Sense::click());
    let values = model::row_values(cx.store, row, page.fields.len());
    let name = texts.fmt(
        "panel-variable-data-row-name",
        &[
            ("n", &(row + 1).to_string()),
            ("values", values.as_deref().unwrap_or("")),
        ],
    );
    response.widget_info(|| WidgetInfo::labeled(Role::Row, true, &name));
    let current = row == local.current;
    ui.ctx()
        .accesskit_node_builder(id, |node| node.set_selected(current));
    if local.focus && current {
        response.request_focus();
    }
    if response.gained_focus() && !local.focus {
        local.current = row;
    }
    if response.has_focus() {
        // The arrows move between rows, not between widgets.
        ui.ctx().memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..egui::EventFilter::default()
                },
            );
        });
    }
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    if current {
        painter.rect_filled(rect, 0.0, t.accent.gamma_multiply(0.22));
    } else if response.hovered() {
        painter.rect_filled(rect, 0.0, t.text_secondary.gamma_multiply(0.1));
    }
    if response.has_focus() {
        painter.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.5, t.accent),
            egui::StrokeKind::Inside,
        );
    }
    let font = FontId::proportional(12.0);
    let mut x = rect.left();
    // The number of the record is the row header.
    let number = Rect::from_min_size(pos2(x, rect.top()), vec2(RECORD_W, ROW_H));
    painter.text(
        pos2(number.left() + 6.0, number.center().y),
        Align2::LEFT_CENTER,
        row + 1,
        font.clone(),
        t.text_secondary,
    );
    x += RECORD_W;
    for column in 0..page.fields.len() {
        let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(COLUMN_W, ROW_H));
        let text = model::cell(cx.store, row, column).unwrap_or("…");
        painter.with_clip_rect(cell.intersect(rect)).text(
            pos2(cell.left() + 6.0, cell.center().y),
            Align2::LEFT_CENTER,
            text,
            font.clone(),
            t.text_primary,
        );
        x += COLUMN_W;
    }
    response.clicked().then(|| {
        response.request_focus();
        row
    })
}

// --- tab Prüfung -------------------------------------------------------------------------

/// The check of the records (G07) needs the task `check_records` (PD4), which the session does
/// not have yet: the button stays greyed out.
fn check_tab(ui: &mut Ui, cx: &Cx<'_>, out: &mut Vec<Out>) {
    if gate(ui, cx, out).is_none() {
        return;
    }
    let texts = cx.env.texts;
    ui.add_space(space::S2);
    let label = texts.get("panel-variable-data-check");
    ui.add_enabled(false, egui::Button::new(label))
        .on_disabled_hover_text(texts.get("ui-not-available"));
    ui.add_space(space::S2);
    ui.colored_label(
        cx.env.t.text_secondary,
        texts.get("panel-variable-data-check-later"),
    );
}
