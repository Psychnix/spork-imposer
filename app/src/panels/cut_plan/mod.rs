// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Schnittplan" (`docs/specs/ui/panels-domain.md` 10): the order of the guillotine
//! cuts of the form of the active sheet, as a picture and a table, with the exports of the cut
//! data.

pub mod model;

use egui::{Id, Key, Modifiers, Pos2, Role, Sense, Stroke, Ui, UiBuilder};
use spork_geom::Unit;
use spork_model::SheetKey;
use spork_model::imposed::{Cut, CutPlan};
use spork_session::{DocId, Request, SheetSummary, Slice, SliceData, ViewChange};

use super::frame;
use crate::canvas::Overlay;
use crate::canvas::window::{Change, Mode};
use crate::commands::invocation::Invocation;
use crate::design::tokens::space;
use crate::session::SliceStore;
use crate::shell::chrome::{Env, Out, claim_key};

/// Above this many forms, or this many sheets in the job, the choice is a search field with a
/// list that draws only what is seen.
const LARGE: usize = 20;
const LARGE_SHEETS: usize = 100;
/// Height of an entry of the list of forms.
const ENTRY_HEIGHT: f32 = 20.0;

/// What the panel keeps per document.
#[derive(Clone, Debug, Default)]
struct Local {
    /// The row with the cursor.
    current: usize,
    /// The form of that row; another form starts at its first cut.
    form: Option<usize>,
    /// A row of the table had the keyboard focus in the last frame.
    table_focused: bool,
    /// The row that takes the focus in the next frame.
    focus: Option<usize>,
    /// The text of the search field of a large job.
    search: String,
}

fn local_id(doc: DocId) -> Id {
    Id::unique(("cut_plan", doc.0))
}

fn plans_of(store: &SliceStore) -> Option<&[CutPlan]> {
    match store.get(&Slice::CutPlans)?.data.as_ref()? {
        SliceData::CutPlans { plans } => Some(plans),
        _ => None,
    }
}

struct Cx<'a> {
    env: &'a Env<'a>,
    doc: DocId,
    unit: Unit,
    style: spork_geom::DecimalStyle,
}

impl Cx<'_> {
    fn t(&self, key: &str) -> String {
        self.env.texts.get(key)
    }

    /// A measure with a fixed number of decimals, one more than lengths elsewhere (10.3.3): two
    /// in mm and pt, three in cm and in.
    fn measure(&self, pt: f64) -> String {
        let places = match self.unit {
            Unit::Cm | Unit::In => 3,
            _ => 2,
        };
        let value = spork_geom::Length::from_pt_in(pt, self.unit).value();
        let mut text = format!("{value:.places$}");
        if self.style == spork_geom::DecimalStyle::Comma {
            text = text.replace('.', ",");
        }
        format!("{text} {}", frame::unit_name(self.unit))
    }

    fn form_name(&self, n: usize, plan: &CutPlan) -> String {
        match model::sheet_range(plan) {
            Some((first, last)) if first != last => self.env.texts.fmt(
                "panel-cut-plan-form-range",
                &[
                    ("n", &(n + 1).to_string()),
                    ("first", &first.to_string()),
                    ("last", &last.to_string()),
                ],
            ),
            Some((first, _)) => self.env.texts.fmt(
                "panel-cut-plan-form",
                &[("n", &(n + 1).to_string()), ("sheet", &first.to_string())],
            ),
            None => (n + 1).to_string(),
        }
    }

    fn show(&self, plan: &CutPlan) -> Option<Out> {
        let sheet = model::first_sheet(plan)?;
        Some(Out::Request(Box::new(Request::UpdateView {
            doc: self.doc,
            change: ViewChange::Show {
                layout: sheet.layout,
                sheet: sheet.index,
                side: spork_geom::Side::Front,
            },
        })))
    }
}

/// The buttons of the panel as commands (`panel.cut_plan.*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CutPlanOp {
    /// "Im Canvas zeigen": the form of the active sheet.
    ShowInCanvas,
}

fn request_id(doc: DocId) -> Id {
    Id::unique(("cut-plan-request", doc.0))
}

/// Asks the panel to run `op` the next time it is drawn.
pub fn request(ctx: &egui::Context, doc: DocId, op: CutPlanOp) {
    frame::post_request(ctx, request_id(doc), op);
}

/// The panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let Some(doc) = env.active else {
        return;
    };
    let ctx = ui.ctx().clone();
    // No sheet is asked for: the plans and the list of sheets are enough (10.8 test 4).
    frame::want(
        &ctx,
        doc,
        [Slice::CutPlans, Slice::Imposed { layout: None }],
    );
    let Some(store) = env.state.store_of(doc) else {
        frame::note(ui, env, "panel-cut-plan-loading");
        return;
    };
    let Some(plans) = plans_of(store) else {
        frame::note(ui, env, "panel-cut-plan-loading");
        return;
    };
    let view = env.state.view(doc).cloned().unwrap_or_default();
    let active = view.active_layout.map(|layout| SheetKey {
        layout,
        index: view.active_sheet,
    });
    let id = local_id(doc);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    let cx = Cx {
        env,
        doc,
        unit: frame::display_unit(&env.state.settings),
        style: frame::decimal_style(env.texts),
    };
    let form = active.and_then(|sheet| model::form_of(plans, sheet));
    ui.scope_builder(
        UiBuilder::new()
            .accessibility_role(Role::Group)
            .accessibility_label(cx.t("panel-cut-plan-title")),
        |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let large = plans.len() > LARGE
                        || frame::sheets_of(store).is_some_and(|s| s.len() > LARGE_SHEETS);
                    chooser(ui, &cx, plans, form.map(|f| f.0), large, &mut local, out);
                    match form {
                        Some((at, plan)) if !plan.cuts.is_empty() => {
                            let paper = frame::sheets_of(store)
                                .and_then(|s| paper_of(s, plan))
                                .unwrap_or_else(|| bounds(&plan.cuts));
                            if local.form != Some(at) {
                                local.form = Some(at);
                                local.current = 0;
                                if local.table_focused {
                                    local.focus = Some(0);
                                }
                            }
                            local.current = local.current.min(plan.cuts.len() - 1);
                            picture(ui, &cx, plan, paper, &mut local);
                            table(ui, &cx, plans, at, plan, &mut local, out);
                            if frame::take_request(ui.ctx(), request_id(doc))
                                == Some(CutPlanOp::ShowInCanvas)
                            {
                                show_in_canvas(&cx, plan, out);
                            }
                            actions(ui, &cx, plan, out);
                        }
                        _ => frame::note(ui, env, "panel-cut-plan-none"),
                    }
                });
        },
    );
    ctx.data_mut(|d| d.insert_temp(id, local));
}

/// The paper of the first sheet of the form.
fn paper_of(sheets: &[SheetSummary], plan: &CutPlan) -> Option<spork_geom::Rect> {
    let first = model::first_sheet(plan)?;
    sheets.iter().find(|s| s.id == first).map(|s| s.paper_rect)
}

/// The box around the cuts, when the paper is not known yet.
fn bounds(cuts: &[Cut]) -> spork_geom::Rect {
    let mut rect = spork_geom::Rect::new(f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for cut in cuts {
        for p in [cut.line.from, cut.line.to] {
            rect = spork_geom::Rect::new(
                rect.x0.min(p.x),
                rect.y0.min(p.y),
                rect.x1.max(p.x),
                rect.y1.max(p.y),
            );
        }
    }
    rect
}

/// The choice of the form (10.3.1): a combo box, or a search field with a virtual list in a
/// large job. Choosing shows the first sheet of the form; the panel follows the active sheet.
fn chooser(
    ui: &mut Ui,
    cx: &Cx<'_>,
    plans: &[CutPlan],
    current: Option<usize>,
    large: bool,
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    if plans.is_empty() {
        return;
    }
    let shown = current.map_or_else(
        || cx.t("panel-cut-plan-no-form"),
        |at| cx.form_name(at, &plans[at]),
    );
    if !large {
        egui::ComboBox::from_id_salt(("cut_plan_form", cx.doc.0))
            .selected_text(&shown)
            .show_ui(ui, |ui| {
                for (n, plan) in plans.iter().enumerate() {
                    if ui
                        .selectable_label(current == Some(n), cx.form_name(n, plan))
                        .clicked()
                        && let Some(show) = cx.show(plan)
                    {
                        out.push(show);
                    }
                }
            });
        return;
    }
    ui.label(&shown);
    ui.horizontal(|ui| {
        let label = ui.label(cx.t("panel-cut-plan-search"));
        ui.add(egui::TextEdit::singleline(&mut local.search).desired_width(160.0))
            .labelled_by(label.id);
    });
    // Only the names are built for all forms; the list draws the rows in view.
    let names: Vec<String> = plans
        .iter()
        .enumerate()
        .map(|(n, p)| cx.form_name(n, p))
        .collect();
    let matching = model::matching(&names, &local.search);
    egui::ScrollArea::vertical()
        .id_salt(("cut_plan_forms", cx.doc.0))
        .max_height(ENTRY_HEIGHT * 6.0)
        .auto_shrink([false, true])
        .show_rows(ui, ENTRY_HEIGHT, matching.len(), |ui, range| {
            for &n in &matching[range] {
                if ui.selectable_label(current == Some(n), &names[n]).clicked()
                    && let Some(show) = cx.show(&plans[n])
                {
                    out.push(show);
                }
            }
        });
}

/// The sheet of the form with its cuts, numbered; the line of the row with the cursor stands
/// out, turned cuts carry a turn symbol (10.3.2). A click on a line takes its row.
fn picture(ui: &mut Ui, cx: &Cx<'_>, plan: &CutPlan, paper: spork_geom::Rect, local: &mut Local) {
    let (w, h) = (paper.width().max(1.0), paper.height().max(1.0));
    let width = ui.available_width().clamp(120.0, 420.0);
    let scale = f64::from(width) / w;
    let size = egui::vec2(width, (h * scale) as f32);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let name = cx.env.texts.fmt(
        "panel-cut-plan-picture",
        &[
            ("count", &plan.cuts.len().to_string()),
            (
                "current",
                &plan
                    .cuts
                    .get(local.current)
                    .map_or(0, |c| c.number)
                    .to_string(),
            ),
        ],
    );
    response.widget_info(|| egui::WidgetInfo::labeled(Role::Image, true, &name));
    let to_screen = |x: f64, y: f64| -> Pos2 {
        Pos2::new(
            rect.left() + ((x - paper.x0) * scale) as f32,
            rect.bottom() - ((y - paper.y0) * scale) as f32,
        )
    };
    let visuals = ui.visuals().clone();
    let painter = ui.painter_at(rect.expand(2.0));
    painter.rect_filled(rect, 0.0, visuals.extreme_bg_color);
    painter.rect_stroke(
        rect,
        0.0,
        Stroke::new(1.0, visuals.text_color()),
        egui::StrokeKind::Inside,
    );
    let mut clicked: Option<(f32, usize)> = None;
    let click = response
        .clicked()
        .then(|| response.interact_pointer_pos())
        .flatten();
    for (row, cut) in plan.cuts.iter().enumerate() {
        let a = to_screen(cut.line.from.x, cut.line.from.y);
        let b = to_screen(cut.line.to.x, cut.line.to.y);
        let on = row == local.current;
        let stroke = if on {
            Stroke::new(2.5, cx.env.t.accent)
        } else if cut.waste {
            Stroke::new(1.0, visuals.weak_text_color())
        } else {
            Stroke::new(1.0, visuals.text_color())
        };
        painter.line_segment([a, b], stroke);
        let mid = a + (b - a) * 0.5;
        let label = if cut.turned {
            format!("{} ↻", cut.number)
        } else {
            cut.number.to_string()
        };
        painter.text(
            mid,
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(10.0),
            if on {
                cx.env.t.accent
            } else {
                visuals.text_color()
            },
        );
        if let Some(p) = click {
            let d = distance(p, a, b);
            if d < 6.0 && clicked.is_none_or(|(best, _)| d < best) {
                clicked = Some((d, row));
            }
        }
    }
    if let Some((_, row)) = clicked {
        local.current = row;
    }
    ui.add_space(space::S2);
}

/// Distance from `p` to the segment `a`–`b`.
fn distance(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(f32::EPSILON)).clamp(0.0, 1.0);
    (a + ab * t).distance(p)
}

fn row_name(cx: &Cx<'_>, cut: &Cut) -> String {
    cx.env.texts.fmt(
        "panel-cut-plan-row",
        &[
            ("n", &cut.number.to_string()),
            ("direction", &direction(cx, cut)),
            ("measure", &cx.measure(cut.measure)),
            (
                "turn",
                &if cut.turned {
                    format!(", ↻ {}", cx.t("panel-cut-plan-turn"))
                } else {
                    String::new()
                },
            ),
            (
                "waste",
                &if cut.waste {
                    format!(", {}", cx.t("panel-cut-plan-waste"))
                } else {
                    String::new()
                },
            ),
        ],
    )
}

fn direction(cx: &Cx<'_>, cut: &Cut) -> String {
    cx.t(if model::vertical(cut) {
        "panel-cut-plan-vertical"
    } else {
        "panel-cut-plan-horizontal"
    })
}

/// The table of cuts (10.3.3) with the count of cuts and turns below.
fn table(
    ui: &mut Ui,
    cx: &Cx<'_>,
    plans: &[CutPlan],
    at: usize,
    plan: &CutPlan,
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    let total = plan.cuts.len();
    let mut go: Option<usize> = None;
    let mut form: Option<usize> = None;
    local.table_focused = false;
    egui::Grid::new(("cut_plan_table", cx.doc.0))
        .striped(true)
        .num_columns(5)
        .show(ui, |ui| {
            for key in [
                "panel-cut-plan-col-number",
                "panel-cut-plan-col-direction",
                "panel-cut-plan-col-measure",
                "panel-cut-plan-col-turn",
                "panel-cut-plan-col-waste",
            ] {
                ui.small(cx.t(key));
            }
            ui.end_row();
            for (row, cut) in plan.cuts.iter().enumerate() {
                let name = row_name(cx, cut);
                let number = ui.selectable_label(local.current == row, cut.number.to_string());
                number.widget_info(|| {
                    egui::WidgetInfo::selected(
                        Role::ListBoxOption,
                        true,
                        local.current == row,
                        &name,
                    )
                });
                if local.focus == Some(row) {
                    number.request_focus();
                    local.focus = None;
                }
                if number.clicked() {
                    local.current = row;
                }
                if number.has_focus() {
                    local.current = row;
                    local.table_focused = true;
                    ui.ctx().memory_mut(|m| {
                        m.set_focus_lock_filter(
                            number.id,
                            egui::EventFilter {
                                vertical_arrows: true,
                                ..egui::EventFilter::default()
                            },
                        );
                    });
                    for key in [Key::ArrowUp, Key::ArrowDown, Key::PageUp, Key::PageDown] {
                        claim_key(ui.ctx(), key);
                    }
                    ui.input_mut(|input| {
                        if input.consume_key(Modifiers::NONE, Key::ArrowDown) {
                            go = Some((row + 1).min(total - 1));
                        } else if input.consume_key(Modifiers::NONE, Key::ArrowUp) {
                            go = Some(row.saturating_sub(1));
                        } else if input.consume_key(Modifiers::NONE, Key::PageDown) {
                            form = Some((at + 1).min(plans.len() - 1));
                        } else if input.consume_key(Modifiers::NONE, Key::PageUp) {
                            form = Some(at.saturating_sub(1));
                        }
                    });
                }
                ui.label(direction(cx, cut));
                ui.label(cx.measure(cut.measure));
                ui.label(if cut.turned {
                    format!("↻ {}", cx.t("panel-cut-plan-turn"))
                } else {
                    String::new()
                });
                ui.label(if cut.waste {
                    cx.t("panel-cut-plan-waste")
                } else {
                    String::new()
                });
                ui.end_row();
            }
        });
    ui.small(cx.env.texts.fmt(
        "panel-cut-plan-footer",
        &[
            ("cuts", &total.to_string()),
            ("turns", &plan.turns.to_string()),
        ],
    ));
    if let Some(go) = go {
        local.current = go;
        local.focus = Some(go);
        ui.ctx().request_repaint();
    }
    if let Some(next) = form
        && next != at
        && let Some(show) = cx.show(&plans[next])
    {
        // The new form keeps the focus on its first row.
        out.push(show);
        local.current = 0;
        local.focus = Some(0);
        ui.ctx().request_repaint();
    }
}

/// "Im Canvas zeigen": the first sheet of the form with its cut lines.
fn show_in_canvas(cx: &Cx<'_>, plan: &CutPlan, out: &mut Vec<Out>) {
    if let Some(show) = cx.show(plan) {
        out.push(show);
        // The workspace may have no canvas (Ausgabe has the output preview): open it.
        out.push(Out::Run(Invocation::with(
            "window.panel",
            serde_json::json!({ "panel": "canvas" }),
        )));
        out.push(Out::Canvas(Change::Mode(Mode::Sheet)));
        out.push(Out::Canvas(Change::Reveal(Overlay::CutLines)));
    }
}

/// "Im Canvas zeigen" and the exports (10.3.4, 10.4).
fn actions(ui: &mut Ui, cx: &Cx<'_>, plan: &CutPlan, out: &mut Vec<Out>) {
    ui.add_space(space::S2);
    if ui.button(cx.t("panel-cut-plan-show-in-canvas")).clicked() {
        show_in_canvas(cx, plan, out);
    }
    ui.horizontal_wrapped(|ui| {
        for (command, key) in [
            ("file.export_data.cut_csv", "panel-cut-plan-export-csv"),
            ("file.export_data.cut_dxf", "panel-cut-plan-export-dxf"),
            ("file.export_data.cut_svg", "panel-cut-plan-export-svg"),
            ("file.export_data.cut_plan", "panel-cut-plan-export-pdf"),
        ] {
            frame::command_button(ui, cx.env, command, key, out);
        }
    });
}
