// SPDX-License-Identifier: GPL-3.0-or-later

//! The page "Vorlage speichern" of the Bibliothek panel (`panels-core.md` 7.5,
//! `file.save_as_template`): the id, the name and the layer of the template, and the table of
//! the fields the inspector shared as parameters, which can be edited here. "Speichern" sends
//! `save_template`; a refusal (`name-taken`, `read-only`) stays at the form, a success is told
//! in a toast with the path of the file.

use egui::{Frame, Id, Margin, RichText, Stroke, Ui};
use spork_model::library::{ParamKind, TemplateParameter};
use spork_model::{AssetId, PropertyPath};
use spork_session::{DocId, LibraryLayer};

use super::templates::{self, Row};
use super::{frame, layer_text};
use crate::design::tokens::{radius, size, space};
use crate::session::TemplateRun;
use crate::shell::chrome::{Env, Out, TemplateOp, error_text};

/// The kinds of a parameter, in the order of the list.
const KINDS: [ParamKind; 7] = [
    ParamKind::Length,
    ParamKind::Number,
    ParamKind::Integer,
    ParamKind::Text,
    ParamKind::Bool,
    ParamKind::Choice,
    ParamKind::Asset,
];

/// The Fluent key of the name of a kind.
fn kind_key(kind: ParamKind) -> &'static str {
    match kind {
        ParamKind::Length => "template-kind-length",
        ParamKind::Number => "template-kind-number",
        ParamKind::Integer => "template-kind-integer",
        ParamKind::Text => "template-kind-text",
        ParamKind::Bool => "template-kind-bool",
        ParamKind::Choice => "template-kind-choice",
        ParamKind::Asset => "template-kind-asset",
    }
}

/// What the page keeps between frames.
#[derive(Clone, Debug, Default)]
struct SavePage {
    /// The document the page was filled from.
    doc: Option<DocId>,
    /// The id of the template.
    id: String,
    /// Its name.
    name: String,
    /// The layer it goes into.
    layer: Option<LibraryLayer>,
    /// The table as it is typed.
    rows: Vec<Row>,
    /// The shared parameters the table was made from, or last handed back.
    synced: Vec<TemplateParameter>,
    /// Why the last save was refused.
    error: Option<String>,
    /// The save on its way.
    waiting: Option<u64>,
    /// The number of the last save.
    ticket: u64,
}

fn page_id() -> Id {
    Id::unique("library-save-template")
}

/// Fills the page anew for `doc` the next time it is drawn.
pub(super) fn open(ctx: &egui::Context, doc: DocId) {
    let mut page: SavePage = ctx.data(|d| d.get_temp(page_id())).unwrap_or_default();
    if page.waiting.is_none() {
        page.doc = None;
        page.error = None;
    }
    let _ = doc;
    ctx.data_mut(|d| d.insert_temp(page_id(), page));
}

/// The page for the active document. `false` when it is done (saved or closed): the panel shows
/// the gallery again.
pub(super) fn show(ui: &mut Ui, env: &Env<'_>, doc: DocId, out: &mut Vec<Out>) -> bool {
    let ctx = ui.ctx().clone();
    let mut page: SavePage = ctx.data(|d| d.get_temp(page_id())).unwrap_or_default();
    let open = body(ui, env, doc, &mut page, out);
    if !open {
        page = SavePage {
            ticket: page.ticket,
            ..SavePage::default()
        };
    }
    ctx.data_mut(|d| d.insert_temp(page_id(), page));
    open
}

fn body(ui: &mut Ui, env: &Env<'_>, doc: DocId, page: &mut SavePage, out: &mut Vec<Out>) -> bool {
    let texts = env.texts;
    // The page is for the active document: another one fills it anew.
    let doc = env.active.unwrap_or(doc);
    let Some(info) = env.state.document(doc) else {
        super::note(ui, env, &texts.get("panel-library-no-job"));
        return true;
    };
    if page.doc != Some(doc) {
        *page = SavePage {
            doc: Some(doc),
            id: templates::template_id(&info.name),
            name: info.name.clone(),
            layer: Some(LibraryLayer::User),
            rows: templates::rows(env.parameters),
            synced: env.parameters.to_vec(),
            ticket: page.ticket,
            ..SavePage::default()
        };
    }
    // The inspector shared another field meanwhile: the table follows.
    if env.parameters != page.synced.as_slice() {
        page.rows = templates::rows(env.parameters);
        page.synced = env.parameters.to_vec();
    }
    if let Some(ticket) = page.waiting {
        match env.state.template_runs.get(&ticket) {
            Some(TemplateRun::Done(_)) => return false,
            Some(TemplateRun::Failed(error)) => {
                page.waiting = None;
                page.error = Some(error_text(texts, error));
            }
            _ => {}
        }
    }
    let busy = page.waiting.is_some();
    let mut save = false;
    let mut close = false;
    egui::ScrollArea::vertical()
        .id_salt("library-save-template")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.label(RichText::new(texts.get("panel-save-template-title")).strong());
            ui.add_enabled_ui(!busy, |ui| {
                head(ui, env, page);
                ui.add_space(space::S2);
                ui.label(RichText::new(texts.get("panel-save-template-parameters")).strong());
                if page.rows.is_empty() {
                    ui.colored_label(
                        env.t.text_secondary,
                        texts.get("panel-save-template-no-parameters"),
                    );
                }
                table(ui, env, page);
            });
            if let Some(error) = &page.error {
                ui.colored_label(env.t.danger, error);
            }
            ui.horizontal(|ui| {
                save = ui
                    .add_enabled(!busy, egui::Button::new(texts.get("panel-library-save")))
                    .clicked();
                close = ui.button(texts.get("panel-library-cancel")).clicked();
            });
        });
    // What the table holds goes back to the document as soon as it is valid.
    if let Ok(parameters) = templates::parameters(&page.rows)
        && parameters != page.synced
    {
        page.synced = parameters.clone();
        out.push(Out::Parameters(doc, parameters));
    }
    if close {
        return false;
    }
    if save {
        submit(env, doc, page, out);
    }
    true
}

/// Id, name and layer.
fn head(ui: &mut Ui, env: &Env<'_>, page: &mut SavePage) {
    let texts = env.texts;
    egui::Grid::new("save-template-head")
        .num_columns(2)
        .show(ui, |ui| {
            let label = ui.label(RichText::new(texts.get("panel-save-template-id")).size(size::SM));
            ui.add(egui::TextEdit::singleline(&mut page.id).desired_width(220.0))
                .labelled_by(label.id);
            ui.end_row();
            let label =
                ui.label(RichText::new(texts.get("panel-save-template-name")).size(size::SM));
            ui.add(egui::TextEdit::singleline(&mut page.name).desired_width(220.0))
                .labelled_by(label.id);
            ui.end_row();
            let label = ui.label(RichText::new(texts.get("panel-library-layer")).size(size::SM));
            let chosen = page.layer.unwrap_or(LibraryLayer::User);
            let mut layer = chosen;
            egui::ComboBox::from_id_salt("save-template-layer")
                .selected_text(layer_text(env, chosen))
                .show_ui(ui, |ui| {
                    for choice in layers(env) {
                        ui.selectable_value(&mut layer, choice, layer_text(env, choice));
                    }
                })
                .response
                .labelled_by(label.id);
            page.layer = Some(layer);
            ui.end_row();
        });
}

/// The layers a template can be saved into: the user's folder and the team folders the library
/// is known to have.
fn layers(env: &Env<'_>) -> Vec<LibraryLayer> {
    let mut out = vec![LibraryLayer::User];
    let seen = env
        .state
        .templates
        .iter()
        .flatten()
        .map(|t| t.layer)
        .chain(env.state.assets.values().flatten().map(|a| a.layer));
    for layer in seen {
        if matches!(layer, LibraryLayer::Team(_)) && !out.contains(&layer) {
            out.push(layer);
        }
    }
    out
}

/// How a binding reads: the entity and the pointer.
fn binding_text(path: &PropertyPath) -> String {
    let kind = serde_json::to_value(&path.target)
        .ok()
        .and_then(|v| v.get("kind").and_then(|k| k.as_str()).map(str::to_owned))
        .unwrap_or_default();
    format!("{kind} {}", path.pointer)
}

/// The table of parameters: one block for each.
fn table(ui: &mut Ui, env: &Env<'_>, page: &mut SavePage) {
    let texts = env.texts;
    let mut gone = None;
    for (n, row) in page.rows.iter_mut().enumerate() {
        Frame::new()
            .stroke(Stroke::new(1.0, env.t.border))
            .corner_radius(radius::FIELD)
            .inner_margin(Margin::same(6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::Grid::new(("save-template-row", n))
                    .num_columns(2)
                    .show(ui, |ui| {
                        let text = |ui: &mut Ui, key: &str, value: &mut String| {
                            let label = ui.label(RichText::new(texts.get(key)).size(size::SM));
                            ui.add(egui::TextEdit::singleline(value).desired_width(160.0))
                                .labelled_by(label.id);
                            ui.end_row();
                        };
                        text(ui, "template-column-name", &mut row.name);
                        text(ui, "template-column-label", &mut row.label);
                        let label = ui
                            .label(RichText::new(texts.get("template-column-kind")).size(size::SM));
                        egui::ComboBox::from_id_salt(("save-template-kind", n))
                            .selected_text(texts.get(kind_key(row.kind)))
                            .show_ui(ui, |ui| {
                                for kind in KINDS {
                                    ui.selectable_value(
                                        &mut row.kind,
                                        kind,
                                        texts.get(kind_key(kind)),
                                    );
                                }
                            })
                            .response
                            .labelled_by(label.id);
                        ui.end_row();
                        default(ui, env, n, row);
                        if matches!(
                            row.kind,
                            ParamKind::Length | ParamKind::Number | ParamKind::Integer
                        ) {
                            text(ui, "template-column-min", &mut row.min);
                            text(ui, "template-column-max", &mut row.max);
                        }
                        if row.kind == ParamKind::Choice {
                            ui.label(
                                RichText::new(texts.get("template-column-choices")).size(size::SM),
                            );
                            let choices: Vec<String> =
                                row.choices.iter().map(templates::choice_text).collect();
                            ui.label(RichText::new(choices.join(", ")).size(size::SM));
                            ui.end_row();
                        }
                        ui.label(
                            RichText::new(texts.get("template-column-bindings")).size(size::SM),
                        );
                        let mut unbound = None;
                        ui.vertical(|ui| {
                            for (b, binding) in row.bindings.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    let shown = binding_text(binding);
                                    ui.label(RichText::new(&shown).size(size::XS));
                                    let remove = texts.fmt(
                                        "panel-save-template-remove-binding",
                                        &[("binding", &shown)],
                                    );
                                    if ui.small_button("×").on_hover_text(remove).clicked() {
                                        unbound = Some(b);
                                    }
                                });
                            }
                        });
                        if let Some(b) = unbound {
                            row.bindings.remove(b);
                        }
                        ui.end_row();
                    });
                if ui.button(texts.get("panel-save-template-remove")).clicked() {
                    gone = Some(n);
                }
            });
        ui.add_space(space::S1);
    }
    if let Some(n) = gone {
        page.rows.remove(n);
    }
}

/// The default of a row, by its kind.
fn default(ui: &mut Ui, env: &Env<'_>, n: usize, row: &mut Row) {
    let label = ui.label(RichText::new(env.texts.get("template-column-default")).size(size::SM));
    match row.kind {
        ParamKind::Bool => {
            let mut on = matches!(
                row.default.trim().to_lowercase().as_str(),
                "true" | "ja" | "1" | "yes" | "on"
            );
            ui.checkbox(&mut on, "").labelled_by(label.id);
            row.default = on.to_string();
        }
        ParamKind::Choice if !row.choices.is_empty() => {
            let mut chosen = row
                .choices
                .iter()
                .position(|c| templates::raw(c) == row.default)
                .unwrap_or(0);
            egui::ComboBox::from_id_salt(("save-template-default", n))
                .selected_text(templates::choice_text(&row.choices[chosen]))
                .show_ui(ui, |ui| {
                    for (c, choice) in row.choices.iter().enumerate() {
                        ui.selectable_value(&mut chosen, c, templates::choice_text(choice));
                    }
                })
                .response
                .labelled_by(label.id);
            row.default = templates::raw(&row.choices[chosen]);
        }
        _ => {
            ui.add(egui::TextEdit::singleline(&mut row.default).desired_width(160.0))
                .labelled_by(label.id);
        }
    }
    ui.end_row();
}

/// Checks the form and sends `save_template`.
fn submit(env: &Env<'_>, doc: DocId, page: &mut SavePage, out: &mut Vec<Out>) {
    let texts = env.texts;
    let id = page.id.trim();
    let Some(id) = templates::valid_id(id)
        .then(|| AssetId::new(id).ok())
        .flatten()
    else {
        page.error = Some(texts.get("panel-save-template-bad-id"));
        return;
    };
    let name = page.name.trim().to_owned();
    if name.is_empty() {
        page.error = Some(texts.get("panel-save-template-no-name"));
        return;
    }
    let parameters = match templates::parameters(&page.rows) {
        Ok(parameters) => parameters,
        Err((n, why)) => {
            let field = page.rows.get(n).map(|r| r.name.clone()).unwrap_or_default();
            page.error = Some(texts.fmt(why.key(), &[("field", &field), ("limit", why.limit())]));
            return;
        }
    };
    if !frame::writable(env) && env.state.document(doc).is_none() {
        return;
    }
    page.ticket += 1;
    let done = texts.fmt("panel-save-template-saved", &[("name", &name)]);
    out.push(Out::Template(TemplateOp::Save {
        doc,
        id,
        name,
        parameters,
        layer: page.layer.unwrap_or(LibraryLayer::User),
        done,
        ticket: page.ticket,
    }));
    page.waiting = Some(page.ticket);
    page.error = None;
}
