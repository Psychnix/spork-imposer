// SPDX-License-Identifier: GPL-3.0-or-later

//! The two small pages of the panel "Marken" that save into the library (`panels-domain.md`
//! 2.4.3): "Markensatz speichern…" (`marks.save_set`) and "Marke in der Bibliothek speichern…"
//! (`panel.marks.save_to_library`) ask for an id, a name and a layer; "Speichern" sends
//! `save_asset`. After a mark was saved, a note offers to point the mark to the new library mark
//! (`history-link-mark`).
//!
//! The page stands in the panel above the list, not in the dock on the right as the spec
//! words it: the list stays in view while the page is open.

use std::sync::atomic::{AtomicU64, Ordering};

use egui::{Id, RichText, Ui};
use spork_model::library::MarkSet;
use spork_model::{Asset, AssetId, MarkId};
use spork_session::{DocId, LibraryLayer};

use super::model::{self, StateAssets};
use super::{into_outs, local_id};
use crate::design::tokens::size;
use crate::shell::chrome::{Env, LibraryOp, Out};

/// What the page saves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The selected marks, else all marks of the layout, as a mark set.
    Set,
    /// One mark, as a mark of the library.
    Mark(MarkId),
}

/// The tickets of the saves of this panel start high: the library editor counts from 1 in the
/// same map of answers.
static TICKETS: AtomicU64 = AtomicU64::new(1 << 32);

/// What the page keeps between frames.
#[derive(Clone, Debug)]
struct Page {
    kind: Kind,
    id: String,
    name: String,
    layer: LibraryLayer,
    error: Option<String>,
    /// The save on its way, by its ticket.
    waiting: Option<u64>,
}

/// The note after a mark was saved: the mark can point to the library from now on.
#[derive(Clone, Debug)]
struct Offer {
    doc: DocId,
    layout: spork_model::LayoutId,
    mark: MarkId,
    id: AssetId,
    name: String,
}

fn page_id(doc: DocId) -> Id {
    local_id(doc).with("form")
}

fn offer_id(doc: DocId) -> Id {
    local_id(doc).with("offer")
}

/// Opens the page for `doc` the next time the panel is drawn.
pub fn open(ctx: &egui::Context, doc: DocId, kind: Kind) {
    ctx.data_mut(|d| {
        d.insert_temp(
            page_id(doc),
            Some(Page {
                kind,
                id: String::new(),
                name: String::new(),
                layer: LibraryLayer::User,
                error: None,
                waiting: None,
            }),
        );
    });
}

/// What the page needs of the panel.
pub struct Context<'a> {
    /// The document.
    pub doc: DocId,
    /// The layout.
    pub layout: &'a spork_model::layout::Layout,
    /// The selected marks of the layout.
    pub selected: &'a std::collections::BTreeSet<MarkId>,
    /// The assets.
    pub assets: &'a StateAssets<'a>,
    /// The revision a write of the layout names.
    pub revision: u64,
}

/// The page or the note, when there is one.
pub fn show(ui: &mut Ui, env: &Env<'_>, cx: &Context<'_>, out: &mut Vec<Out>) {
    let ctx = ui.ctx().clone();
    if let Some(offer) = ctx
        .data(|d| d.get_temp::<Option<Offer>>(offer_id(cx.doc)))
        .flatten()
    {
        let mut keep = true;
        ui.horizontal_wrapped(|ui| {
            ui.label(env.texts.fmt(
                "panel-marks-offer",
                &[("name", &offer.name), ("id", offer.id.as_str())],
            ));
            if ui.button(env.texts.get("panel-marks-offer-link")).clicked() {
                out.extend(into_outs(model::link(
                    offer.doc,
                    offer.layout,
                    offer.mark,
                    &offer.id,
                    &offer.name,
                    cx.revision,
                )));
                keep = false;
            }
            if ui.button(env.texts.get("panel-marks-offer-keep")).clicked() {
                keep = false;
            }
        });
        if !keep {
            ctx.data_mut(|d| d.insert_temp::<Option<Offer>>(offer_id(cx.doc), None));
        }
    }
    let Some(mut page) = ctx
        .data(|d| d.get_temp::<Option<Page>>(page_id(cx.doc)))
        .flatten()
    else {
        return;
    };
    let keep = body(ui, env, cx, &mut page, out);
    ctx.data_mut(|d| {
        d.insert_temp(page_id(cx.doc), keep.then_some(page));
    });
}

/// The layers a mark or set can be saved into: the user's folder and the team folders the
/// library is known to have.
fn layers(env: &Env<'_>) -> Vec<LibraryLayer> {
    let mut out = vec![LibraryLayer::User];
    for layer in env.state.assets.values().flatten().map(|a| a.layer) {
        if matches!(layer, LibraryLayer::Team(_)) && !out.contains(&layer) {
            out.push(layer);
        }
    }
    out
}

fn body(ui: &mut Ui, env: &Env<'_>, cx: &Context<'_>, page: &mut Page, out: &mut Vec<Out>) -> bool {
    let texts = env.texts;
    // The page belongs to one mark of one document: a mark that is gone ends it.
    if let Kind::Mark(id) = page.kind
        && !cx.layout.marks.iter().any(|m| m.id == id)
    {
        return false;
    }
    if page.id.is_empty() && page.name.is_empty() {
        page.name = match page.kind {
            Kind::Set => cx.layout.name.clone(),
            Kind::Mark(id) => cx
                .layout
                .marks
                .iter()
                .find(|m| m.id == id)
                .and_then(|inst| {
                    model::resolve(inst, cx.assets)
                        .ready()
                        .map(|d| d.name.clone())
                })
                .unwrap_or_default(),
        };
        let prefix = match page.kind {
            Kind::Set => "markset",
            Kind::Mark(_) => "mark",
        };
        page.id = model::suggested_id(prefix, &page.name);
    }
    if let Some(ticket) = page.waiting {
        match env.state.save_outcome(ticket) {
            Some(true) => {
                if let Kind::Mark(mark) = page.kind
                    && let Ok(id) = AssetId::new(page.id.clone())
                {
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(
                            offer_id(cx.doc),
                            Some(Offer {
                                doc: cx.doc,
                                layout: cx.layout.id,
                                mark,
                                id,
                                name: page.name.clone(),
                            }),
                        );
                    });
                }
                return false;
            }
            Some(false) => {
                page.waiting = None;
                page.error = Some(texts.get("panel-marks-form-not-saved"));
            }
            None => {}
        }
    }
    let busy = page.waiting.is_some();
    let title = match page.kind {
        Kind::Set => "panel-marks-form-set",
        Kind::Mark(_) => "panel-marks-form-mark",
    };
    let mut save = false;
    let mut close = false;
    ui.label(RichText::new(texts.get(title)).strong());
    ui.add_enabled_ui(!busy, |ui| {
        egui::Grid::new("marks-form").num_columns(2).show(ui, |ui| {
            let label = ui.label(RichText::new(texts.get("panel-marks-form-id")).size(size::SM));
            ui.add(egui::TextEdit::singleline(&mut page.id).desired_width(200.0))
                .labelled_by(label.id);
            ui.end_row();
            let label = ui.label(RichText::new(texts.get("panel-marks-form-name")).size(size::SM));
            ui.add(egui::TextEdit::singleline(&mut page.name).desired_width(200.0))
                .labelled_by(label.id);
            ui.end_row();
            let label = ui.label(RichText::new(texts.get("panel-library-layer")).size(size::SM));
            let mut layer = page.layer;
            egui::ComboBox::from_id_salt("marks-form-layer")
                .selected_text(layer_text(env, layer))
                .show_ui(ui, |ui| {
                    for choice in layers(env) {
                        ui.selectable_value(&mut layer, choice, layer_text(env, choice));
                    }
                })
                .response
                .labelled_by(label.id);
            page.layer = layer;
            ui.end_row();
        });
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
    if close {
        return false;
    }
    if save {
        submit(env, cx, page, out);
    }
    true
}

fn layer_text(env: &Env<'_>, layer: LibraryLayer) -> String {
    match layer {
        LibraryLayer::Team(n) => env.texts.fmt(
            crate::panels::library::model::layer_key(layer),
            &[("n", &(n + 1).to_string())],
        ),
        other => env
            .texts
            .get(crate::panels::library::model::layer_key(other)),
    }
}

/// Makes the asset and sends it; an id or a name that does not do stays at the page.
fn submit(env: &Env<'_>, cx: &Context<'_>, page: &mut Page, out: &mut Vec<Out>) {
    let texts = env.texts;
    let name = page.name.trim().to_owned();
    let Ok(id) = AssetId::new(page.id.trim()) else {
        page.error = Some(texts.get("panel-marks-form-bad-id"));
        return;
    };
    if name.is_empty() {
        page.error = Some(texts.get("panel-marks-form-no-name"));
        return;
    }
    let asset = match page.kind {
        Kind::Set => {
            let chosen: Vec<MarkId> = cx
                .layout
                .marks
                .iter()
                .map(|m| m.id)
                .filter(|id| cx.selected.contains(id))
                .collect();
            let Some(marks) = model::set_marks(cx.layout, &chosen, cx.assets) else {
                page.error = Some(texts.get("panel-marks-form-loading"));
                return;
            };
            Asset::MarkSet(MarkSet {
                id,
                name: name.clone(),
                marks,
            })
        }
        Kind::Mark(mark) => {
            let Some(def) = cx
                .layout
                .marks
                .iter()
                .find(|m| m.id == mark)
                .and_then(|inst| model::resolve(inst, cx.assets).ready().cloned())
            else {
                page.error = Some(texts.get("panel-marks-form-loading"));
                return;
            };
            let mut def = def;
            def.id = id;
            def.name = name.clone();
            Asset::MarkDef(Box::new(def))
        }
    };
    let ticket = TICKETS.fetch_add(1, Ordering::Relaxed);
    page.waiting = Some(ticket);
    page.error = None;
    out.push(Out::Library(LibraryOp::Save {
        asset: Box::new(asset),
        layer: page.layer,
        done: texts.fmt("panel-library-saved", &[("name", &name)]),
        ticket: Some(ticket),
    }));
}
