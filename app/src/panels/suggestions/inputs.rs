// SPDX-License-Identifier: GPL-3.0-or-later

//! The inputs of the panel "Layout suggestions" (`docs/specs/ui/panels-core.md` 10.3): a header
//! that opens to the part, the presses, the paper, the sheet formats and the work styles, and
//! below it the expert inputs (fold schemes, against the grain, the folding machine, weights and
//! prices). What the user sets goes into [`Inputs`]; a field left alone keeps the default it
//! shows.

use egui::{Id, RichText, Ui};
use spork_geom::{Length, Size};
use spork_model::layout::WorkStyle;
use spork_model::suggest::FolderLimits;
use spork_model::{AssetId, AssetKind, PartId};
use spork_session::AssetInfo;

use super::model::{Inputs, Narrow};
use crate::design::tokens::space;
use crate::inspector::units::{parse_length, parse_number};
use crate::panels::frame;
use crate::shell::chrome::{Env, Out};

/// Every work style, in the order the field lists them.
pub const WORK_STYLES: [WorkStyle; 6] = [
    WorkStyle::Simplex,
    WorkStyle::WorkAndBack,
    WorkStyle::WorkAndTurn,
    WorkStyle::WorkAndTumble,
    WorkStyle::Perfecting,
    WorkStyle::WorkAndTwist,
];

/// The text key of a work style.
#[must_use]
pub fn style_key(style: WorkStyle) -> &'static str {
    match style {
        WorkStyle::Simplex => "suggestion-style-simplex",
        WorkStyle::WorkAndBack => "suggestion-style-work-and-back",
        WorkStyle::WorkAndTurn => "suggestion-style-work-and-turn",
        WorkStyle::WorkAndTumble => "suggestion-style-work-and-tumble",
        WorkStyle::Perfecting => "suggestion-style-perfecting",
        WorkStyle::WorkAndTwist => "suggestion-style-work-and-twist",
    }
}

/// The texts of the number fields while they are typed; a text that is no valid value keeps
/// the last valid one and is marked.
#[derive(Clone, Debug, Default)]
pub struct Drafts {
    paper_per_m2: Option<String>,
    per_folded_sheet: Option<String>,
    per_cut: Option<String>,
    folder_w: Option<String>,
    folder_h: Option<String>,
}

/// Draws the inputs. `parts` are the parts of the job with their names, `shown` the part that
/// is planned now and `narrow` what the request is narrowed to now (the defaults included).
#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut Ui,
    env: &Env<'_>,
    out: &mut Vec<Out>,
    id: Id,
    inputs: &mut Inputs,
    parts: &[(PartId, String)],
    shown: PartId,
    narrow: &Narrow,
) {
    let drafts_id = id.with("drafts");
    let mut drafts: Drafts = ui.data(|d| d.get_temp(drafts_id)).unwrap_or_default();
    egui::CollapsingHeader::new(env.texts.get("suggestion-inputs"))
        .id_salt(id.with("inputs"))
        .show(ui, |ui| {
            part_field(ui, env, id, inputs, parts, shown);
            let presses = assets(env, out, AssetKind::Press);
            pick_many(
                ui,
                env,
                id.with("presses"),
                "suggestion-input-presses",
                &presses,
                &narrow.presses,
                |chosen| inputs.presses = Some(chosen),
            );
            paper_field(ui, env, out, id, inputs, narrow);
            let sheets = assets(env, out, AssetKind::SheetFormat);
            pick_many(
                ui,
                env,
                id.with("sheets"),
                "suggestion-input-sheets",
                &sheets,
                &narrow.sheets,
                |chosen| inputs.narrow.sheets = chosen,
            );
            styles_field(ui, env, id, inputs);
            ui.add_space(space::S1);
            egui::CollapsingHeader::new(env.texts.get("suggestion-inputs-expert"))
                .id_salt(id.with("expert"))
                .show(ui, |ui| expert(ui, env, out, id, inputs, &mut drafts));
        });
    ui.data_mut(|d| d.insert_temp(drafts_id, drafts));
}

/// The assets of `kind` with their names; asks for them once.
fn assets(env: &Env<'_>, out: &mut Vec<Out>, kind: AssetKind) -> Vec<(AssetId, String)> {
    match env.state.assets_of(kind) {
        Some(items) => items
            .iter()
            .filter(|item: &&AssetInfo| !item.hidden)
            .map(|item| {
                let name = crate::panels::library::model::shown_name(env.texts, item);
                (item.reference.id.clone(), name)
            })
            .collect(),
        None => {
            out.push(Out::LoadAssets(kind));
            Vec::new()
        }
    }
}

fn part_field(
    ui: &mut Ui,
    env: &Env<'_>,
    id: Id,
    inputs: &mut Inputs,
    parts: &[(PartId, String)],
    shown: PartId,
) {
    let name = |part: PartId| {
        parts
            .iter()
            .find(|(p, _)| *p == part)
            .map_or_else(String::new, |(_, name)| name.clone())
    };
    ui.horizontal(|ui| {
        ui.label(env.texts.get("suggestion-input-part"));
        egui::ComboBox::from_id_salt(id.with("part"))
            .selected_text(name(shown))
            .show_ui(ui, |ui| {
                for (part, label) in parts {
                    if ui.selectable_label(*part == shown, label).clicked() {
                        inputs.part = Some(*part);
                    }
                }
            });
    });
}

/// A list of check boxes, one per asset, under a header that says how many are chosen; none
/// chosen means all.
fn pick_many(
    ui: &mut Ui,
    env: &Env<'_>,
    id: Id,
    key: &str,
    items: &[(AssetId, String)],
    chosen: &[AssetId],
    mut set: impl FnMut(Vec<AssetId>),
) {
    let summary = if chosen.is_empty() {
        env.texts.get("suggestion-input-all")
    } else {
        let names: Vec<String> = chosen
            .iter()
            .map(|c| {
                items
                    .iter()
                    .find(|(id, _)| id == c)
                    .map_or_else(|| c.to_string(), |(_, name)| name.clone())
            })
            .collect();
        names.join(", ")
    };
    egui::CollapsingHeader::new(format!("{}: {summary}", env.texts.get(key)))
        .id_salt(id)
        .show(ui, |ui| {
            for (asset, name) in items {
                let mut on = chosen.contains(asset);
                if ui.checkbox(&mut on, name).changed() {
                    let mut next: Vec<AssetId> = items
                        .iter()
                        .map(|(a, _)| a)
                        .filter(|a| if *a == asset { on } else { chosen.contains(a) })
                        .cloned()
                        .collect();
                    next.dedup();
                    set(next);
                }
            }
            if !chosen.is_empty() && ui.button(env.texts.get("suggestion-input-any")).clicked() {
                set(Vec::new());
            }
        });
}

fn paper_field(
    ui: &mut Ui,
    env: &Env<'_>,
    out: &mut Vec<Out>,
    id: Id,
    inputs: &mut Inputs,
    narrow: &Narrow,
) {
    let papers = assets(env, out, AssetKind::Paper);
    let none = env.texts.get("suggestion-input-no-paper");
    let name = |paper: &Option<AssetId>| match paper {
        None => none.clone(),
        Some(p) => papers
            .iter()
            .find(|(id, _)| id == p)
            .map_or_else(|| p.to_string(), |(_, name)| name.clone()),
    };
    ui.horizontal(|ui| {
        ui.label(env.texts.get("suggestion-input-paper"));
        egui::ComboBox::from_id_salt(id.with("paper"))
            .selected_text(name(&narrow.paper))
            .show_ui(ui, |ui| {
                if ui.selectable_label(narrow.paper.is_none(), &none).clicked() {
                    inputs.paper = Some(None);
                }
                for (paper, label) in &papers {
                    let on = narrow.paper.as_ref() == Some(paper);
                    if ui.selectable_label(on, label).clicked() {
                        inputs.paper = Some(Some(paper.clone()));
                    }
                }
            });
    });
    ui.colored_label(
        env.t.text_secondary,
        env.texts.get("suggestion-input-paper-hint"),
    );
}

fn styles_field(ui: &mut Ui, env: &Env<'_>, id: Id, inputs: &mut Inputs) {
    let chosen = &inputs.narrow.work_styles;
    let summary = if chosen.is_empty() {
        env.texts.get("suggestion-input-all")
    } else {
        chosen
            .iter()
            .map(|s| env.texts.get(style_key(*s)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut next = None;
    egui::CollapsingHeader::new(format!(
        "{}: {summary}",
        env.texts.get("suggestion-input-work-styles")
    ))
    .id_salt(id.with("styles"))
    .show(ui, |ui| {
        for style in WORK_STYLES {
            let mut on = chosen.contains(&style);
            if ui
                .checkbox(&mut on, env.texts.get(style_key(style)))
                .changed()
            {
                next = Some(
                    WORK_STYLES
                        .into_iter()
                        .filter(|s| if *s == style { on } else { chosen.contains(s) })
                        .collect(),
                );
            }
        }
    });
    if let Some(next) = next {
        inputs.narrow.work_styles = next;
    }
}

fn expert(
    ui: &mut Ui,
    env: &Env<'_>,
    out: &mut Vec<Out>,
    id: Id,
    inputs: &mut Inputs,
    drafts: &mut Drafts,
) {
    let folds = assets(env, out, AssetKind::FoldScheme);
    let chosen = inputs.narrow.folds.clone();
    pick_many(
        ui,
        env,
        id.with("folds"),
        "suggestion-input-folds",
        &folds,
        &chosen,
        |next| inputs.narrow.folds = next,
    );
    ui.checkbox(
        &mut inputs.narrow.against_grain,
        env.texts.get("suggestion-input-against-grain"),
    );
    folder(ui, env, inputs, drafts);

    ui.add_space(space::S1);
    ui.label(RichText::new(env.texts.get("suggestion-input-weights")).strong());
    let w = &mut inputs.narrow.costs.weights;
    for (key, value) in [
        ("suggestion-weight-paper", &mut w.paper),
        ("suggestion-weight-plates", &mut w.plates),
        ("suggestion-weight-forms", &mut w.forms),
        ("suggestion-weight-impressions", &mut w.impressions),
        ("suggestion-weight-folds", &mut w.folds),
        ("suggestion-weight-cuts", &mut w.cuts),
    ] {
        ui.add(
            egui::Slider::new(value, 0.0..=5.0)
                .step_by(0.5)
                .text(env.texts.get(key)),
        );
    }

    ui.add_space(space::S1);
    ui.label(RichText::new(env.texts.get("suggestion-input-prices")).strong());
    let style = frame::decimal_style(env.texts);
    let costs = &mut inputs.narrow.costs;
    price(
        ui,
        env,
        "suggestion-price-paper-m2",
        &mut drafts.paper_per_m2,
        &mut costs.paper_per_m2,
        style,
    );
    price(
        ui,
        env,
        "suggestion-price-folded",
        &mut drafts.per_folded_sheet,
        &mut costs.per_folded_sheet,
        style,
    );
    price(
        ui,
        env,
        "suggestion-price-cut",
        &mut drafts.per_cut,
        &mut costs.per_cut,
        style,
    );
    ui.horizontal(|ui| {
        ui.label(env.texts.get("suggestion-price-lift"));
        ui.add(egui::DragValue::new(&mut costs.sheets_per_lift).range(1..=10_000));
    });
}

/// A price: empty is none; a text that is no number keeps the value and is marked.
fn price(
    ui: &mut Ui,
    env: &Env<'_>,
    key: &str,
    draft: &mut Option<String>,
    value: &mut Option<f64>,
    style: spork_geom::DecimalStyle,
) {
    let mut text = draft
        .clone()
        .unwrap_or_else(|| value.map(|v| format_number(v, style)).unwrap_or_default());
    let parsed = if text.trim().is_empty() {
        Some(None)
    } else {
        parse_number(&text, style, false)
            .ok()
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map(Some)
    };
    ui.horizontal(|ui| {
        ui.label(env.texts.get(key));
        let mut edit = egui::TextEdit::singleline(&mut text).desired_width(80.0);
        if parsed.is_none() {
            edit = edit.background_color(env.t.danger.gamma_multiply(0.2));
        }
        if ui.add(edit).changed() {
            *draft = Some(text.clone());
            let now = if text.trim().is_empty() {
                Some(None)
            } else {
                parse_number(&text, style, false)
                    .ok()
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .map(Some)
            };
            if let Some(now) = now {
                *value = now;
            }
        }
    });
}

fn format_number(value: f64, style: spork_geom::DecimalStyle) -> String {
    let text = format!("{value}");
    match style {
        spork_geom::DecimalStyle::Comma => text.replace('.', ","),
        spork_geom::DecimalStyle::Point => text,
    }
}

/// The folding machine: off, or the largest sheet it takes and its most folds.
fn folder(ui: &mut Ui, env: &Env<'_>, inputs: &mut Inputs, drafts: &mut Drafts) {
    let mut on = inputs.narrow.folder.is_some();
    if ui
        .checkbox(&mut on, env.texts.get("suggestion-input-folder"))
        .changed()
    {
        inputs.narrow.folder = on.then(|| FolderLimits {
            max_sheet: Size::new(Length::mm(500.0), Length::mm(700.0)),
            max_folds: 4,
        });
        drafts.folder_w = None;
        drafts.folder_h = None;
    }
    let Some(limits) = inputs.narrow.folder.as_mut() else {
        return;
    };
    let unit = frame::display_unit(&env.state.settings);
    let style = frame::decimal_style(env.texts);
    ui.indent("suggestion-folder", |ui| {
        length(
            ui,
            env,
            "suggestion-folder-width",
            &mut drafts.folder_w,
            &mut limits.max_sheet.w,
            unit,
            style,
        );
        length(
            ui,
            env,
            "suggestion-folder-height",
            &mut drafts.folder_h,
            &mut limits.max_sheet.h,
            unit,
            style,
        );
        ui.horizontal(|ui| {
            ui.label(env.texts.get("suggestion-folder-folds"));
            ui.add(egui::DragValue::new(&mut limits.max_folds).range(1..=12));
        });
    });
}

fn length(
    ui: &mut Ui,
    env: &Env<'_>,
    key: &str,
    draft: &mut Option<String>,
    value: &mut Length,
    unit: spork_geom::Unit,
    style: spork_geom::DecimalStyle,
) {
    let mut text = draft
        .clone()
        .unwrap_or_else(|| frame::length_text(value.to_pt(), unit, style));
    let valid = |text: &str| {
        parse_length(text, style, unit)
            .ok()
            .filter(|l| l.to_pt() > 0.0)
    };
    ui.horizontal(|ui| {
        ui.label(env.texts.get(key));
        let invalid = valid(&text).is_none();
        let mut edit = egui::TextEdit::singleline(&mut text).desired_width(80.0);
        if invalid {
            edit = edit.background_color(env.t.danger.gamma_multiply(0.2));
        }
        let response = ui.add(edit);
        if response.changed() {
            *draft = Some(text.clone());
            if let Some(length) = valid(&text) {
                *value = length;
            }
        }
        if response.lost_focus() && valid(&text).is_some() {
            *draft = None;
        }
    });
}
