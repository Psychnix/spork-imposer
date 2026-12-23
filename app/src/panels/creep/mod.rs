// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Bundzuwachs" (`docs/specs/ui/panels-domain.md` 7): method and amount of the creep
//! compensation of the active signature layout, and the shift of each signature. The values per
//! leaf and the calibration need `creep_details` and `creep_calibrate` (PD9); until then the table
//! shows the outer and inner shift of each signature and the calibration is greyed.

pub mod model;

use egui::{Id, Key, Role, Ui, UiBuilder};
use serde_json::json;
use spork_geom::{Length, Unit};
use spork_model::imposed::SigInfo;
use spork_model::layout::{CreepAmount, CreepMethod, CreepModel, Layout, LeafFrom, LeafIndex};
use spork_model::{Job, layout::Generator};
use spork_session::{DocId, Slice, SliceData};

use super::frame;
use crate::commands::invocation::Invocation;
use crate::design::tokens::space;
use crate::inspector::fields::number::{self, NumberKind};
use crate::panels::inspector::model::Tab;
use crate::session::SliceStore;
use crate::shell::chrome::{Env, Out};

/// What the panel keeps per document.
#[derive(Clone, Debug, Default)]
struct Local {
    /// The text of a table value while it is edited, with its depth (from 1).
    editing: Option<(usize, String)>,
    /// The depth whose text could not be read.
    error: Option<usize>,
    /// A factor changed by a drag that is not over yet.
    factor: Option<f64>,
    /// A zero-leaf index changed by a drag that is not over yet.
    zero_index: Option<u32>,
}

/// The state is kept per document and layout: a draft never moves to another layout.
fn local_id(doc: DocId, layout: spork_model::LayoutId) -> Id {
    Id::unique(("creep", doc.0, layout))
}

struct Cx<'a> {
    env: &'a Env<'a>,
    doc: DocId,
    job: &'a Job,
    layout: &'a Layout,
    revision: u64,
    unit: Unit,
    style: spork_geom::DecimalStyle,
}

impl Cx<'_> {
    fn t(&self, key: &str) -> String {
        self.env.texts.get(key)
    }

    fn length(&self, pt: f64) -> String {
        format!(
            "{} {}",
            frame::length_text(pt, self.unit, self.style),
            frame::unit_name(self.unit)
        )
    }
}

fn job_of(store: &SliceStore) -> Option<(&Job, u64)> {
    let entry = store.get(&Slice::Job)?;
    match entry.data.as_ref()? {
        SliceData::Job { job } => Some((job, entry.valid_at)),
        _ => None,
    }
}

fn signatures_of(store: &SliceStore) -> Option<&[SigInfo]> {
    match store.get(&Slice::SignaturePlan)?.data.as_ref()? {
        SliceData::SignaturePlan { signatures, .. } => Some(signatures),
        _ => None,
    }
}

fn note(ui: &mut Ui, env: &Env<'_>, key: &str) {
    ui.add_space(space::S3);
    ui.vertical_centered(|ui| {
        ui.colored_label(env.t.text_secondary, env.texts.get(key));
    });
}

/// The panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let Some(doc) = env.active else {
        return;
    };
    let ctx = ui.ctx().clone();
    frame::want(&ctx, doc, [Slice::Job, Slice::SignaturePlan]);
    let Some(store) = env.state.store_of(doc) else {
        note(ui, env, "panel-creep-loading");
        return;
    };
    let Some((job, revision)) = job_of(store) else {
        note(ui, env, "panel-creep-loading");
        return;
    };
    let view = env.state.view(doc).cloned().unwrap_or_default();
    let Some(layout) = view
        .active_layout
        .and_then(|id| job.layouts.iter().find(|l| l.id == id))
        .filter(|l| matches!(l.generator, Generator::Signature { .. }))
    else {
        // The same state as the signature plan (7.5).
        note(ui, env, "panel-signature-plan-no-signature");
        return;
    };
    let id = local_id(doc, layout.id);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    let cx = Cx {
        env,
        doc,
        job,
        layout,
        revision,
        unit: frame::display_unit(&env.state.settings),
        style: frame::decimal_style(env.texts),
    };
    ui.scope_builder(
        UiBuilder::new()
            .accessibility_role(Role::Group)
            .accessibility_label(cx.t("panel-creep-title")),
        |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add_enabled_ui(frame::writable(env), |ui| {
                        method(ui, &cx, &mut local, out);
                        amount(ui, &cx, &mut local, out);
                    });
                    ui.separator();
                    table(ui, &cx, signatures_of(store));
                    calibration(ui, &cx);
                });
        },
    );
    ctx.data_mut(|d| d.insert_temp(id, local));
}

/// Method and zero leaf (7.3.1).
fn method(ui: &mut Ui, cx: &Cx<'_>, local: &mut Local, out: &mut Vec<Out>) {
    let current = cx.layout.creep.method;
    let write = |method: CreepMethod, out: &mut Vec<Out>| {
        out.push(Out::Chain(model::set_method(
            cx.doc,
            cx.layout,
            &method,
            cx.revision,
        )));
    };
    ui.horizontal(|ui| {
        ui.label(cx.t("panel-creep-method"));
        let zero = match current {
            CreepMethod::Shift { zero_leaf } => zero_leaf,
            _ => LeafIndex::default(),
        };
        for (value, key) in [
            (CreepMethod::Off, "panel-creep-method-off"),
            (
                CreepMethod::Shift { zero_leaf: zero },
                "panel-creep-method-shift",
            ),
            (CreepMethod::Scale, "panel-creep-method-scale"),
        ] {
            let on = std::mem::discriminant(&current) == std::mem::discriminant(&value);
            if ui.selectable_label(on, cx.t(key)).clicked() && !on {
                write(value, out);
            }
        }
    });
    if let CreepMethod::Shift { zero_leaf } = current {
        ui.horizontal(|ui| {
            ui.label(cx.t("panel-creep-zero-leaf"));
            for (from, key) in [
                (LeafFrom::Outside, "panel-creep-from-outside"),
                (LeafFrom::Inside, "panel-creep-from-inside"),
            ] {
                if ui
                    .selectable_label(zero_leaf.from == from, cx.t(key))
                    .clicked()
                    && zero_leaf.from != from
                {
                    write(
                        CreepMethod::Shift {
                            zero_leaf: LeafIndex { from, ..zero_leaf },
                        },
                        out,
                    );
                }
            }
            let label = ui.label(cx.t("panel-creep-zero-index"));
            // The draft lives across frames, so the value of a drag reaches its end.
            let mut index = local.zero_index.unwrap_or(zero_leaf.index);
            let response = ui
                .add(egui::DragValue::new(&mut index).range(0..=999))
                .labelled_by(label.id);
            local.zero_index = (index != zero_leaf.index).then_some(index);
            if (response.drag_stopped() || (response.changed() && !response.dragged()))
                && let Some(index) = local.zero_index.take()
            {
                write(
                    CreepMethod::Shift {
                        zero_leaf: LeafIndex { index, ..zero_leaf },
                    },
                    out,
                );
            }
        });
    }
}

/// The amount: from the paper or a table (7.3.2).
fn amount(ui: &mut Ui, cx: &Cx<'_>, local: &mut Local, out: &mut Vec<Out>) {
    let current = &cx.layout.creep.amount;
    let from_paper = matches!(current, CreepAmount::FromPaper { .. });
    ui.horizontal(|ui| {
        ui.label(cx.t("panel-creep-amount"));
        if ui
            .selectable_label(from_paper, cx.t("panel-creep-amount-paper"))
            .clicked()
            && !from_paper
        {
            out.push(Out::Chain(model::set_amount(
                cx.doc,
                cx.layout,
                &CreepAmount::default(),
                cx.revision,
            )));
        }
        if ui
            .selectable_label(!from_paper, cx.t("panel-creep-amount-table"))
            .clicked()
            && from_paper
        {
            out.push(Out::Chain(model::set_amount(
                cx.doc,
                cx.layout,
                &CreepAmount::Table {
                    per_leaf: Vec::new(),
                },
                cx.revision,
            )));
        }
    });
    match current {
        CreepAmount::FromPaper { factor, model } => {
            paper_line(ui, cx, out);
            ui.horizontal(|ui| {
                let label = ui.label(cx.t("panel-creep-factor"));
                let mut value = local.factor.unwrap_or(*factor);
                let response = ui
                    .add(
                        egui::DragValue::new(&mut value)
                            .range(0.0..=10.0)
                            .speed(0.01)
                            .max_decimals(3),
                    )
                    .labelled_by(label.id);
                if response.changed() {
                    local.factor = Some(value);
                }
                if (response.drag_stopped() || (response.changed() && !response.dragged()))
                    && let Some(next) = local.factor.take()
                    && (next - *factor).abs() > f64::EPSILON
                {
                    out.push(Out::Request(Box::new(model::set_field(
                        cx.doc,
                        cx.layout,
                        "/creep/amount/factor",
                        json!(next),
                    ))));
                }
            });
            ui.horizontal(|ui| {
                ui.label(cx.t("panel-creep-model"));
                for (value, key) in [
                    (CreepModel::Linear, "panel-creep-model-linear"),
                    (CreepModel::HalfPi, "panel-creep-model-half-pi"),
                ] {
                    if ui.selectable_label(*model == value, cx.t(key)).clicked() && *model != value
                    {
                        out.push(Out::Request(Box::new(model::set_field(
                            cx.doc,
                            cx.layout,
                            "/creep/amount/model",
                            serde_json::to_value(value).unwrap_or_default(),
                        ))));
                    }
                }
            });
        }
        CreepAmount::Table { per_leaf } => per_leaf_table(ui, cx, per_leaf, local, out),
    }
}

/// The paper the thickness comes from, or the note that there is none (7.5).
fn paper_line(ui: &mut Ui, cx: &Cx<'_>, out: &mut Vec<Out>) {
    match model::paper_of(cx.job, cx.layout) {
        Some(id) => {
            let paper = cx.job.overrides.papers.get(&id);
            let name = paper.map_or_else(|| id.to_string(), |p| p.name.clone());
            match paper {
                Some(p) => ui.small(cx.env.texts.fmt(
                    "panel-creep-leaf-thickness",
                    &[
                        ("thickness", &cx.length(p.thickness.leaf_pt(p.weight_gsm))),
                        ("paper", &name),
                    ],
                )),
                None => ui.small(cx.env.texts.fmt("panel-creep-paper", &[("paper", &name)])),
            };
        }
        None => {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(cx.env.t.warning, cx.t("panel-creep-no-paper"));
                if ui.link(cx.t("panel-creep-to-paper")).clicked() {
                    crate::panels::inspector::reveal(ui.ctx(), cx.doc, Tab::Sheet, Some("press"));
                    out.push(Out::Run(Invocation::with(
                        "window.panel",
                        json!({ "panel": "inspector" }),
                    )));
                }
            });
        }
    }
}

/// The values of `table`, one per depth from the outside, and an empty row for the next depth.
fn per_leaf_table(
    ui: &mut Ui,
    cx: &Cx<'_>,
    per_leaf: &[Length],
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    let kind = NumberKind::Length(cx.unit);
    egui::Grid::new(("creep_per_leaf", cx.doc.0))
        .striped(true)
        .num_columns(2)
        .show(ui, |ui| {
            ui.small(cx.t("panel-creep-col-depth"));
            ui.small(cx.t("panel-creep-col-amount"));
            ui.end_row();
            for depth in 1..=per_leaf.len() + 1 {
                ui.label(depth.to_string());
                let shown = per_leaf.get(depth - 1).map_or_else(String::new, |v| {
                    number::text_of(kind, number::Value::Length(*v), cx.style)
                });
                let mut text = match &local.editing {
                    Some((at, text)) if *at == depth => text.clone(),
                    _ => shown.clone(),
                };
                let name = cx
                    .env
                    .texts
                    .fmt("panel-creep-depth-field", &[("depth", &depth.to_string())]);
                let response = ui
                    .add(egui::TextEdit::singleline(&mut text).desired_width(90.0))
                    .on_hover_text(&name);
                response.widget_info(|| {
                    egui::WidgetInfo::text_edit(true, shown.clone(), text.clone(), &name)
                });
                if response.changed() {
                    local.editing = Some((depth, text.clone()));
                    local.error = None;
                }
                if response.lost_focus() {
                    // Enter, Tab and a click elsewhere commit the value; Escape drops it.
                    let cancelled = ui.input(|i| i.key_pressed(Key::Escape));
                    if !cancelled && text != shown {
                        match number::parse(kind, &text, cx.style) {
                            Ok(number::Value::Length(value)) => {
                                local.editing = None;
                                local.error = None;
                                let next = model::with_value(per_leaf, depth, value);
                                out.push(Out::Chain(model::set_per_leaf(
                                    cx.doc,
                                    cx.layout,
                                    &next,
                                    cx.revision,
                                )));
                            }
                            _ => local.error = Some(depth),
                        }
                    } else if cancelled {
                        local.editing = None;
                        local.error = None;
                    } else if local.error != Some(depth) {
                        local.editing = None;
                    }
                }
                ui.end_row();
            }
        });
    if local.error.is_some() {
        ui.colored_label(cx.env.t.danger, cx.t("panel-creep-value-error"));
    }
}

/// The interim table: outer and inner shift of each signature (7.3.3 without PD9).
fn table(ui: &mut Ui, cx: &Cx<'_>, signatures: Option<&[SigInfo]>) {
    let Some(signatures) = signatures else {
        note(ui, cx.env, "panel-creep-loading");
        return;
    };
    let rows = model::range_rows(signatures, cx.job, cx.layout);
    if rows.is_empty() {
        note(ui, cx.env, "panel-signature-plan-empty");
        return;
    }
    ui.small(cx.t("panel-creep-range-note"));
    egui::Grid::new(("creep_ranges", cx.doc.0))
        .striped(true)
        .num_columns(4)
        .show(ui, |ui| {
            for key in [
                "panel-creep-col-signature",
                "panel-creep-col-sheet",
                "panel-creep-col-outside",
                "panel-creep-col-inside",
            ] {
                ui.small(cx.t(key));
            }
            ui.end_row();
            for row in rows {
                let name = cx.env.texts.fmt(
                    "panel-creep-range-row",
                    &[
                        ("part", &row.part),
                        ("n", &row.number.to_string()),
                        ("sheet", &row.sheet.to_string()),
                        ("outside", &cx.length(row.outside)),
                        ("inside", &cx.length(row.inside)),
                    ],
                );
                let first = ui.label(format!("{} {}", row.part, row.number));
                first.widget_info(|| egui::WidgetInfo::labeled(Role::Label, true, &name));
                ui.label(row.sheet.to_string());
                ui.label(cx.length(row.outside));
                ui.label(cx.length(row.inside));
                ui.end_row();
            }
        });
}

/// The calibration (7.3.4): greyed until `creep_calibrate` is there.
fn calibration(ui: &mut Ui, cx: &Cx<'_>) {
    if !matches!(cx.layout.creep.amount, CreepAmount::FromPaper { .. }) {
        return;
    }
    ui.add_space(space::S2);
    ui.strong(cx.t("panel-creep-calibrate-title"));
    let why = cx.t("ui-not-available");
    ui.add_enabled_ui(false, |ui| {
        ui.horizontal(|ui| {
            let label = ui.label(cx.t("panel-creep-measured"));
            let mut text = String::new();
            ui.add(egui::TextEdit::singleline(&mut text).desired_width(90.0))
                .labelled_by(label.id)
                .on_disabled_hover_text(&why);
            ui.button(cx.t("panel-creep-calibrate"))
                .on_disabled_hover_text(&why);
        });
    });
}
