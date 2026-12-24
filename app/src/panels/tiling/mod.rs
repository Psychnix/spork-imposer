// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Kacheln" (`docs/specs/ui/panels-domain.md` 9): the settings of the active tiling
//! layout and an overview of its tiles. Label and size of each tile need the tile of each sheet
//! from the engine (PD14); until then the overview names the tiles by their place in the output
//! and shows their total.

use egui::{Id, Key, Modifiers, Role, Sense, Ui, UiBuilder};
use serde_json::{Value, json};
use spork_geom::Edge;
use spork_model::common::Axis;
use spork_model::layout::TileSize;
use spork_model::{EntityPath, Generator, Layout, PropertyPath};
use spork_session::{Command, DocId, Request, Slice, ViewChange};

use super::frame;
use crate::shell::chrome::{Env, Out, claim_key};

/// What the panel keeps per document and layout.
#[derive(Clone, Debug, Default)]
struct Local {
    /// The tile with the cursor, by its place in the layout.
    current: usize,
    /// The tile that takes the focus in the next frame.
    focus: Option<usize>,
}

fn local_id(doc: DocId, layout: spork_model::LayoutId) -> Id {
    Id::unique(("tiling", doc.0, layout))
}

/// The `set_property` of a field of the generator: one command with the standard text (9.4).
#[must_use]
pub fn set_field(doc: DocId, layout: &Layout, field: &str, value: Value) -> Request {
    Request::Dispatch {
        doc,
        command: Command::SetProperty {
            path: PropertyPath {
                target: EntityPath::Layout { id: layout.id },
                pointer: format!("/generator/{field}"),
            },
            value,
        },
        if_revision: None,
    }
}

/// The panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let Some(doc) = env.active else {
        return;
    };
    let ctx = ui.ctx().clone();
    frame::want(&ctx, doc, [Slice::Job, Slice::Imposed { layout: None }]);
    let Some(store) = env.state.store_of(doc) else {
        frame::note(ui, env, "panel-tiling-loading");
        return;
    };
    let Some((job, _)) = frame::job_of(store) else {
        frame::note(ui, env, "panel-tiling-loading");
        return;
    };
    let view = env.state.view(doc).cloned().unwrap_or_default();
    let Some(layout) = view
        .active_layout
        .and_then(|id| job.layouts.iter().find(|l| l.id == id))
        .filter(|l| matches!(l.generator, Generator::Tiling { .. }))
    else {
        // 9.5: a hint with the command that makes a tiling layout.
        frame::note(ui, env, "panel-tiling-no-tiling");
        ui.vertical_centered(|ui| {
            frame::command_button(
                ui,
                env,
                "job.new_layout.tiling",
                "panel-tiling-new-layout",
                out,
            );
        });
        return;
    };
    let id = local_id(doc, layout.id);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    ui.scope_builder(
        UiBuilder::new()
            .accessibility_role(Role::Group)
            .accessibility_label(env.texts.get("panel-tiling-title")),
        |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add_enabled_ui(frame::writable(env), |ui| {
                        fields(ui, env, doc, layout, out);
                    });
                    ui.separator();
                    match frame::sheets_of(store) {
                        Some(sheets) => {
                            let tiles: Vec<u32> = sheets
                                .iter()
                                .filter(|s| s.id.layout == layout.id)
                                .map(|s| s.id.index)
                                .collect();
                            overview(ui, env, doc, layout, &tiles, &mut local, out);
                        }
                        None => frame::note(ui, env, "panel-tiling-loading"),
                    }
                });
        },
    );
    ctx.data_mut(|d| d.insert_temp(id, local));
}

/// A small sheet with its glue edge drawn thick: the pictogram of a choice (9.3).
fn pictogram(ui: &mut Ui, edge: Option<Edge>) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 12.0), Sense::hover());
    let colour = ui.visuals().text_color();
    let painter = ui.painter();
    painter.rect_stroke(
        rect.shrink(1.0),
        0.0,
        egui::Stroke::new(1.0, colour),
        egui::StrokeKind::Inside,
    );
    let r = rect.shrink(1.5);
    let line = match edge {
        Some(Edge::Top) => Some([r.left_top(), r.right_top()]),
        Some(Edge::Bottom) => Some([r.left_bottom(), r.right_bottom()]),
        Some(Edge::Left) => Some([r.left_top(), r.left_bottom()]),
        Some(Edge::Right) => Some([r.right_top(), r.right_bottom()]),
        None => None,
    };
    if let Some(line) = line {
        painter.line_segment(line, egui::Stroke::new(3.0, colour));
    }
}

fn edge_key(edge: Option<Edge>) -> &'static str {
    match edge {
        None => "panel-tiling-glue-none",
        Some(Edge::Top) => "panel-tiling-glue-top",
        Some(Edge::Bottom) => "panel-tiling-glue-bottom",
        Some(Edge::Left) => "panel-tiling-glue-left",
        Some(Edge::Right) => "panel-tiling-glue-right",
    }
}

/// The fields of the generator (9.3).
fn fields(ui: &mut Ui, env: &Env<'_>, doc: DocId, layout: &Layout, out: &mut Vec<Out>) {
    let Generator::Tiling {
        overlap,
        glue_edge,
        tile_order,
        tile_size,
        labels,
        align_marks,
    } = &layout.generator
    else {
        return;
    };
    let t = |key: &str| env.texts.get(key);
    let mut set = |field: &str, value: Value| {
        out.push(Out::Request(Box::new(set_field(doc, layout, field, value))));
    };
    let unit = frame::display_unit(&env.state.settings);
    ui.horizontal(|ui| {
        let name = t("panel-tiling-overlap");
        ui.label(&name);
        if let Some(next) = frame::length_edit(
            ui,
            Id::unique(("tiling-overlap", doc.0, layout.id)),
            &name,
            *overlap,
            unit,
            frame::decimal_style(env.texts),
        ) {
            set("overlap", serde_json::to_value(next).unwrap_or_default());
        }
        ui.label(frame::unit_name(unit));
    });
    ui.label(t("panel-tiling-glue"));
    ui.horizontal_wrapped(|ui| {
        for edge in [
            None,
            Some(Edge::Top),
            Some(Edge::Bottom),
            Some(Edge::Left),
            Some(Edge::Right),
        ] {
            ui.horizontal(|ui| {
                pictogram(ui, edge);
                if ui
                    .selectable_label(*glue_edge == edge, t(edge_key(edge)))
                    .clicked()
                    && *glue_edge != edge
                {
                    set(
                        "glue_edge",
                        edge.map_or(Value::Null, |e| serde_json::to_value(e).unwrap_or_default()),
                    );
                }
            });
        }
    });
    ui.horizontal(|ui| {
        ui.label(t("panel-tiling-order"));
        for (value, key) in [
            (Axis::Rows, "panel-tiling-order-rows"),
            (Axis::Cols, "panel-tiling-order-cols"),
        ] {
            if ui.selectable_label(*tile_order == value, t(key)).clicked() && *tile_order != value {
                set(
                    "tile_order",
                    serde_json::to_value(value).unwrap_or_default(),
                );
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label(t("panel-tiling-size"));
        for (value, key) in [
            (TileSize::Equal, "panel-tiling-size-equal"),
            (TileSize::SmallerEdges, "panel-tiling-size-smaller-edges"),
        ] {
            if ui.selectable_label(*tile_size == value, t(key)).clicked() && *tile_size != value {
                set("tile_size", serde_json::to_value(value).unwrap_or_default());
            }
        }
    });
    let mut on = *labels;
    if ui.checkbox(&mut on, t("panel-tiling-labels")).changed() {
        set("labels", json!(on));
    }
    let mut on = *align_marks;
    if ui
        .checkbox(&mut on, t("panel-tiling-align-marks"))
        .changed()
    {
        set("align_marks", json!(on));
    }
}

/// The tiles in output order with their total (9.3, interim until PD14).
fn overview(
    ui: &mut Ui,
    env: &Env<'_>,
    doc: DocId,
    layout: &Layout,
    tiles: &[u32],
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    let total = tiles.len();
    ui.label(
        env.texts
            .fmt("panel-tiling-total", &[("count", &total.to_string())]),
    );
    if total == 0 {
        return;
    }
    ui.small(env.texts.get("panel-tiling-interim"));
    local.current = local.current.min(total - 1);
    let edge = match &layout.generator {
        Generator::Tiling { glue_edge, .. } => *glue_edge,
        _ => None,
    };
    let glue = env.texts.get(edge_key(edge));
    let show = |index: u32| {
        Out::Request(Box::new(Request::UpdateView {
            doc,
            change: ViewChange::Show {
                layout: layout.id,
                sheet: index,
                side: spork_geom::Side::Front,
            },
        }))
    };
    let mut go: Option<usize> = None;
    ui.scope_builder(
        UiBuilder::new()
            .accessibility_role(Role::Grid)
            .accessibility_label(env.texts.get("panel-tiling-overview")),
        |ui| {
            ui.horizontal_wrapped(|ui| {
                for (at, &index) in tiles.iter().enumerate() {
                    let n = (at + 1).to_string();
                    let name = env.texts.fmt(
                        "panel-tiling-tile",
                        &[("n", &n), ("count", &total.to_string()), ("glue", &glue)],
                    );
                    let cell = ui.add(
                        egui::Button::selectable(local.current == at, &n)
                            .min_size(egui::vec2(36.0, 28.0)),
                    );
                    cell.widget_info(|| {
                        egui::WidgetInfo::selected(Role::GridCell, true, local.current == at, &name)
                    });
                    let cell = cell.on_hover_text(&name);
                    if local.focus == Some(at) {
                        cell.request_focus();
                        local.focus = None;
                    }
                    if cell.clicked() {
                        local.current = at;
                        out.push(show(index));
                    }
                    if cell.has_focus() {
                        local.current = at;
                        ui.ctx().memory_mut(|m| {
                            m.set_focus_lock_filter(
                                cell.id,
                                egui::EventFilter {
                                    vertical_arrows: true,
                                    horizontal_arrows: true,
                                    ..egui::EventFilter::default()
                                },
                            );
                        });
                        for key in [
                            Key::ArrowUp,
                            Key::ArrowDown,
                            Key::ArrowLeft,
                            Key::ArrowRight,
                        ] {
                            claim_key(ui.ctx(), key);
                        }
                        ui.input_mut(|input| {
                            let next = (at + 1).min(total - 1);
                            let back = at.saturating_sub(1);
                            if input.consume_key(Modifiers::NONE, Key::ArrowRight)
                                || input.consume_key(Modifiers::NONE, Key::ArrowDown)
                            {
                                go = Some(next);
                            } else if input.consume_key(Modifiers::NONE, Key::ArrowLeft)
                                || input.consume_key(Modifiers::NONE, Key::ArrowUp)
                            {
                                go = Some(back);
                            }
                        });
                    }
                }
            });
        },
    );
    if let Some(go) = go {
        local.current = go;
        local.focus = Some(go);
        ui.ctx().request_repaint();
    }
}
