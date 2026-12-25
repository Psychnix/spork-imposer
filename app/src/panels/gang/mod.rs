// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Sammelform" (`docs/specs/ui/panels-domain.md` 8): the items of the active gang
//! layout with their outcome, the settings of the gang and the forms of the result.

pub mod model;

use egui::{Id, Key, Modifiers, Role, Ui, UiBuilder};
use serde_json::json;
use spork_geom::{Size, Unit};
use spork_model::imposed::GangPlan;
use spork_model::layout::{GangItem, GangStrategy};
use spork_model::{GangItemId, Generator, Job, Layout};
use spork_session::{DocId, Request, Slice, SliceData, ViewChange};

use self::model::{NewIds, NewProduct, Row, SortBy};
use super::frame;
use crate::design::tokens::space;
use crate::session::SliceStore;
use crate::shell::chrome::{Env, Out, claim_key};

/// The draft of the popover "Produkt anlegen".
#[derive(Clone, Debug, Default)]
struct Draft {
    name: String,
    width: String,
    height: String,
    quantity: String,
    error: bool,
}

/// What the panel keeps per document and layout.
#[derive(Clone, Debug, Default)]
struct Local {
    /// The row with the cursor, in display order.
    current: usize,
    /// The item of that row, so the cursor stays on it when the sort changes.
    item: Option<GangItemId>,
    /// The row that takes the focus in the next frame.
    focus: Option<usize>,
    /// The quantity field that takes the focus in the next frame.
    edit: Option<GangItemId>,
    /// The column the display is sorted by, and whether it is reversed.
    sort: (SortBy, bool),
    /// A quantity or priority changed by a drag that is not over yet.
    quantity: Option<(GangItemId, u64)>,
    priority: Option<(GangItemId, u32)>,
    /// The form limit and form cost while a drag is not over yet.
    max_forms: Option<u32>,
    form_cost: Option<f64>,
    /// The list of products to pick a new item from is open.
    picking: bool,
    /// The popover "Produkt anlegen" is open.
    new_product: Option<Draft>,
}

fn local_id(doc: DocId, layout: spork_model::LayoutId) -> Id {
    Id::unique(("gang", doc.0, layout))
}

fn row_id(doc: DocId, item: GangItemId) -> Id {
    Id::unique(("gang-row", doc.0, item.0))
}

struct Cx<'a> {
    env: &'a Env<'a>,
    doc: DocId,
    job: &'a Job,
    layout: &'a Layout,
    revision: u64,
    unit: Unit,
    style: spork_geom::DecimalStyle,
    writable: bool,
}

impl Cx<'_> {
    fn t(&self, key: &str) -> String {
        self.env.texts.get(key)
    }

    fn length(&self, pt: f64) -> String {
        frame::length_text(pt, self.unit, self.style)
    }

    fn size(&self, size: Option<Size<spork_geom::Length>>) -> String {
        size.map_or_else(
            || self.t("panel-gang-size-from-pages"),
            |s| {
                format!(
                    "{} × {} {}",
                    self.length(s.w.to_pt()),
                    self.length(s.h.to_pt()),
                    frame::unit_name(self.unit)
                )
            },
        )
    }

    fn write_items(&self, items: &[GangItem], out: &mut Vec<Out>) {
        out.push(Out::Chain(model::set_items(
            self.doc,
            self.layout.id,
            items,
            self.revision,
        )));
    }

    fn set(&self, pointer: &str, value: serde_json::Value, out: &mut Vec<Out>) {
        out.push(Out::Request(Box::new(model::set_field(
            self.doc,
            self.layout.id,
            pointer,
            value,
        ))));
    }
}

fn plans_of(store: &SliceStore) -> Option<&[GangPlan]> {
    match store.get(&Slice::GangPlans)?.data.as_ref()? {
        SliceData::GangPlans { plans } => Some(plans),
        _ => None,
    }
}

/// The buttons of the panel as commands (`panel.gang.*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GangOp {
    /// "Position hinzufügen": the list of free products opens.
    AddItem,
    /// "Produkt anlegen": the popover opens.
    AddProduct,
}

fn request_id(doc: DocId) -> Id {
    Id::unique(("gang-request", doc.0))
}

/// Asks the panel to run `op` the next time it is drawn.
pub fn request(ctx: &egui::Context, doc: DocId, op: GangOp) {
    frame::post_request(ctx, request_id(doc), op);
}

/// The panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let Some(doc) = env.active else {
        return;
    };
    let ctx = ui.ctx().clone();
    frame::want(
        &ctx,
        doc,
        [
            Slice::Job,
            Slice::GangPlans,
            Slice::Imposed { layout: None },
            Slice::Issues,
        ],
    );
    let Some((job, revision)) = env.state.store_of(doc).and_then(frame::job_of) else {
        frame::note(ui, env, "panel-gang-loading");
        return;
    };
    let Some(store) = env.state.store_of(doc) else {
        return;
    };
    let view = env.state.view(doc).cloned().unwrap_or_default();
    let Some(layout) = view
        .active_layout
        .and_then(|id| job.layouts.iter().find(|l| l.id == id))
        .filter(|l| matches!(l.generator, Generator::Gang { .. }))
    else {
        // 8.5: a hint with the command that makes a gang layout.
        frame::note(ui, env, "panel-gang-no-gang");
        ui.vertical_centered(|ui| {
            frame::command_button(ui, env, "job.new_layout.gang", "panel-gang-new-layout", out);
        });
        return;
    };
    let id = local_id(doc, layout.id);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    match frame::take_request(&ctx, request_id(doc)) {
        Some(GangOp::AddItem) => local.picking = true,
        Some(GangOp::AddProduct) => {
            local.new_product.get_or_insert_with(Draft::default);
        }
        None => {}
    }
    let cx = Cx {
        env,
        doc,
        job,
        layout,
        revision,
        unit: frame::display_unit(&env.state.settings),
        style: frame::decimal_style(env.texts),
        writable: frame::writable(env),
    };
    let plan = plans_of(store).and_then(|p| model::plan_of(p, layout.id));
    ui.scope_builder(
        UiBuilder::new()
            .accessibility_role(Role::Group)
            .accessibility_label(cx.t("panel-gang-title")),
        |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let rows = model::rows(job, layout, plan);
                    // The panel starts at most one step per frame: changes of the table go into
                    // the step of an add action of the same frame.
                    let mut pending = if rows.is_empty() {
                        frame::note(ui, env, "panel-gang-empty");
                        None
                    } else {
                        table(ui, &cx, &rows, &mut local)
                    };
                    ui.add_enabled_ui(cx.writable, |ui| {
                        add_actions(ui, &cx, &mut local, &mut pending, out);
                    });
                    if let Some(next) = pending {
                        cx.write_items(&next, out);
                    }
                    ui.separator();
                    ui.add_enabled_ui(cx.writable, |ui| settings(ui, &cx, &mut local, out));
                    ui.separator();
                    result(ui, &cx, store, plan, out);
                });
        },
    );
    ctx.data_mut(|d| d.insert_temp(id, local));
}

/// The state of a row as symbol and text, never only as a colour (8.7).
fn state_text(cx: &Cx<'_>, row: &Row) -> String {
    match row.produced {
        None => "–".to_owned(),
        Some(0) => format!("⚠ {}", cx.t("panel-gang-state-left-out")),
        Some(_) => format!("✓ {}", cx.t("panel-gang-state-done")),
    }
}

fn overrun_text(cx: &Cx<'_>, row: &Row) -> String {
    match row.overrun() {
        Some((extra, percent)) => {
            let percent = crate::inspector::units::display_number(percent, 1, cx.style);
            format!("{extra} ({percent} %)")
        }
        None => "–".to_owned(),
    }
}

fn row_name(cx: &Cx<'_>, row: &Row) -> String {
    cx.env.texts.fmt(
        "panel-gang-row",
        &[
            ("product", &row.product),
            ("size", &cx.size(row.size)),
            ("quantity", &row.item.quantity.to_string()),
            (
                "produced",
                &row.produced
                    .map_or_else(|| "–".to_owned(), |p| p.to_string()),
            ),
            ("overrun", &overrun_text(cx, row)),
            ("state", &state_text(cx, row)),
        ],
    )
}

/// The table of items (8.3.1).
/// The changed item list when a row changed in this frame.
fn table(ui: &mut Ui, cx: &Cx<'_>, rows: &[Row], local: &mut Local) -> Option<Vec<GangItem>> {
    let order = model::order(rows, local.sort.0, local.sort.1);
    if let Some(at) = local
        .item
        .and_then(|id| order.iter().position(|&i| rows[i].item.id == id))
    {
        local.current = at;
    }
    local.current = local.current.min(rows.len() - 1);
    let mut go: Option<usize> = None;
    let mut remove: Option<usize> = None;
    let items = model::items(cx.layout);
    let mut next: Option<Vec<GangItem>> = None;
    egui::Grid::new(("gang_items", cx.doc.0))
        .striped(true)
        .num_columns(7)
        .show(ui, |ui| {
            for (key, by) in [
                ("panel-gang-col-product", SortBy::Product),
                ("panel-gang-col-quantity", SortBy::Quantity),
                ("panel-gang-col-rotate", SortBy::Layout),
                ("panel-gang-col-priority", SortBy::Priority),
                ("panel-gang-col-produced", SortBy::Produced),
                ("panel-gang-col-overrun", SortBy::Overrun),
                ("panel-gang-col-state", SortBy::Layout),
            ] {
                if by == SortBy::Layout {
                    ui.small(cx.t(key));
                    continue;
                }
                let on = local.sort.0 == by;
                let arrow = match (on, local.sort.1) {
                    (true, false) => " ↑",
                    (true, true) => " ↓",
                    _ => "",
                };
                if ui
                    .selectable_label(on, format!("{}{arrow}", cx.t(key)))
                    .clicked()
                {
                    // Up, down, then back to the order of the layout.
                    local.sort = match (on, local.sort.1) {
                        (false, _) => (by, false),
                        (true, false) => (by, true),
                        (true, true) => (SortBy::Layout, false),
                    };
                }
            }
            ui.end_row();
            for (at, &index) in order.iter().enumerate() {
                let row = &rows[index];
                let item = &row.item;
                let name = row_name(cx, row);
                let response = ui.push_id(row_id(cx.doc, item.id), |ui| {
                    ui.selectable_label(
                        local.current == at,
                        format!("{} · {}", row.product, cx.size(row.size)),
                    )
                });
                let label = response.inner.on_hover_text(&name);
                label.widget_info(|| {
                    egui::WidgetInfo::selected(
                        Role::ListBoxOption,
                        true,
                        local.current == at,
                        &name,
                    )
                });
                if local.focus == Some(at) {
                    label.request_focus();
                    local.focus = None;
                }
                if label.clicked() {
                    local.current = at;
                }
                if label.has_focus() {
                    local.current = at;
                    ui.ctx().memory_mut(|m| {
                        m.set_focus_lock_filter(
                            label.id,
                            egui::EventFilter {
                                vertical_arrows: true,
                                ..egui::EventFilter::default()
                            },
                        );
                    });
                    for key in [
                        Key::ArrowUp,
                        Key::ArrowDown,
                        Key::Enter,
                        Key::Delete,
                        Key::N,
                    ] {
                        claim_key(ui.ctx(), key);
                    }
                    ui.input_mut(|input| {
                        if input.consume_key(Modifiers::NONE, Key::ArrowDown) {
                            go = Some((at + 1).min(rows.len() - 1));
                        } else if input.consume_key(Modifiers::NONE, Key::ArrowUp) {
                            go = Some(at.saturating_sub(1));
                        } else if input.consume_key(Modifiers::NONE, Key::Enter) && cx.writable {
                            local.edit = Some(item.id);
                        } else if input.consume_key(Modifiers::NONE, Key::Delete) && cx.writable {
                            remove = Some(index);
                        } else if input.consume_key(Modifiers::COMMAND, Key::N) && cx.writable {
                            local.picking = true;
                        }
                    });
                }
                ui.add_enabled_ui(cx.writable, |ui| {
                    // The drafts live across frames, so the value of a drag reaches its end.
                    let mut quantity = match local.quantity {
                        Some((id, q)) if id == item.id => q,
                        _ => item.quantity,
                    };
                    let field = ui.add(
                        egui::DragValue::new(&mut quantity)
                            .update_while_editing(false)
                            .range(1..=u64::from(u32::MAX))
                            // A larger saved print run stays as it is.
                            .clamp_existing_to_range(false)
                            .speed(10.0),
                    );
                    let field_name = cx
                        .env
                        .texts
                        .fmt("panel-gang-quantity-field", &[("product", &row.product)]);
                    field.widget_info(|| {
                        egui::WidgetInfo::labeled(Role::SpinButton, true, &field_name)
                    });
                    if local.edit == Some(item.id) {
                        field.request_focus();
                        local.edit = None;
                    }
                    if quantity != item.quantity {
                        local.quantity = Some((item.id, quantity));
                    } else if matches!(local.quantity, Some((id, _)) if id == item.id) {
                        local.quantity = None;
                    }
                    if (field.drag_stopped() || (field.changed() && !field.dragged()))
                        && let Some((_, q)) = local.quantity.take()
                    {
                        next.get_or_insert_with(|| items.to_vec())[index].quantity = q;
                    }
                    let mut rotate = item.allow_rotation;
                    let check = ui.checkbox(&mut rotate, "");
                    let check_name = cx
                        .env
                        .texts
                        .fmt("panel-gang-rotate-field", &[("product", &row.product)]);
                    check.widget_info(|| {
                        egui::WidgetInfo::selected(Role::CheckBox, true, rotate, &check_name)
                    });
                    if check.changed() {
                        next.get_or_insert_with(|| items.to_vec())[index].allow_rotation = rotate;
                    }
                    let mut priority = match local.priority {
                        Some((id, p)) if id == item.id => p,
                        _ => item.priority,
                    };
                    let field = ui.add(
                        egui::DragValue::new(&mut priority)
                            .range(0..=u32::MAX)
                            .update_while_editing(false),
                    );
                    if priority != item.priority {
                        local.priority = Some((item.id, priority));
                    } else if matches!(local.priority, Some((id, _)) if id == item.id) {
                        local.priority = None;
                    }
                    if (field.drag_stopped() || (field.changed() && !field.dragged()))
                        && let Some((_, p)) = local.priority.take()
                    {
                        next.get_or_insert_with(|| items.to_vec())[index].priority = p;
                    }
                });
                ui.label(
                    row.produced
                        .map_or_else(|| "–".to_owned(), |p| p.to_string()),
                );
                ui.label(overrun_text(cx, row));
                let state = state_text(cx, row);
                if row.left_out() {
                    ui.colored_label(cx.env.t.warning, state);
                } else {
                    ui.label(state);
                }
                ui.end_row();
            }
        });
    if let Some(index) = remove {
        next.get_or_insert_with(|| items.to_vec()).remove(index);
    }
    if let Some(go) = go {
        local.current = go;
        local.focus = Some(go);
        ui.ctx().request_repaint();
    }
    local.item = order
        .get(local.current)
        .map(|&i| rows[i].item.id)
        .filter(|_| remove.is_none());
    // All changes of one frame make one list (a field left by a click on a check box changes
    // two values at once).
    next
}

/// "Position hinzufügen" and "Produkt anlegen" (8.4).
fn add_actions(
    ui: &mut Ui,
    cx: &Cx<'_>,
    local: &mut Local,
    pending: &mut Option<Vec<GangItem>>,
    out: &mut Vec<Out>,
) {
    ui.add_space(space::S2);
    ui.horizontal(|ui| {
        if ui
            .selectable_label(local.picking, cx.t("panel-gang-add-item"))
            .clicked()
        {
            local.picking = !local.picking;
        }
        if ui
            .selectable_label(local.new_product.is_some(), cx.t("panel-gang-add-product"))
            .clicked()
        {
            local.new_product = match local.new_product {
                Some(_) => None,
                None => Some(Draft::default()),
            };
        }
    });
    if local.picking {
        let free = model::products_without_item(cx.job, cx.layout);
        ui.indent("gang_pick", |ui| {
            if free.is_empty() {
                ui.colored_label(cx.env.t.text_secondary, cx.t("panel-gang-no-free-product"));
            }
            for product in free {
                if ui.button(&product.name).clicked() {
                    let base = pending
                        .take()
                        .unwrap_or_else(|| model::items(cx.layout).to_vec());
                    out.push(Out::Chain(model::add_item(
                        cx.doc,
                        cx.layout,
                        &base,
                        product,
                        GangItemId(uuid::Uuid::now_v7()),
                        cx.revision,
                    )));
                    local.picking = false;
                }
            }
        });
    }
    let mut close = false;
    if let Some(draft) = &mut local.new_product {
        ui.group(|ui| {
            let field = |ui: &mut Ui, key: &str, text: &mut String| {
                ui.horizontal(|ui| {
                    let name = cx.t(key);
                    ui.label(&name);
                    let before = text.clone();
                    let r = ui
                        .add(egui::TextEdit::singleline(text).desired_width(120.0))
                        .on_hover_text(&name);
                    let now = text.clone();
                    r.widget_info(|| {
                        egui::WidgetInfo::text_edit(true, before.clone(), now.clone(), &name)
                    });
                });
            };
            field(ui, "panel-gang-new-name", &mut draft.name);
            field(ui, "panel-gang-new-width", &mut draft.width);
            field(ui, "panel-gang-new-height", &mut draft.height);
            field(ui, "panel-gang-new-quantity", &mut draft.quantity);
            if draft.error {
                ui.colored_label(cx.env.t.danger, cx.t("panel-gang-new-error"));
            }
            ui.horizontal(|ui| {
                if ui.button(cx.t("panel-gang-new-create")).clicked() {
                    match read_draft(cx, draft) {
                        Some(new) => {
                            let ids = NewIds {
                                product: spork_model::ProductId::from(uuid::Uuid::now_v7()),
                                part: spork_model::PartId::from(uuid::Uuid::now_v7()),
                                item: GangItemId(uuid::Uuid::now_v7()),
                            };
                            let part_name = cx.t(spork_session::defaults::part_name_key(
                                spork_model::job::PartKind::Flat,
                            ));
                            let base = pending
                                .take()
                                .unwrap_or_else(|| model::items(cx.layout).to_vec());
                            out.push(Out::Chain(model::add_product(
                                cx.doc,
                                cx.layout,
                                &base,
                                &new,
                                ids,
                                &part_name,
                                cx.revision,
                            )));
                            close = true;
                        }
                        None => draft.error = true,
                    }
                }
                if ui.button(cx.t("panel-gang-new-cancel")).clicked() {
                    close = true;
                }
            });
        });
    }
    if close {
        local.new_product = None;
    }
}

/// The product of the popover, when every field can be read.
fn read_draft(cx: &Cx<'_>, draft: &Draft) -> Option<NewProduct> {
    use crate::inspector::fields::number::{self, NumberKind};
    let kind = NumberKind::Length(cx.unit);
    let length = |text: &str| match number::parse(kind, text, cx.style) {
        Ok(number::Value::Length(l)) if l.to_pt() > 0.0 => Some(l),
        _ => None,
    };
    let name = draft.name.trim();
    if name.is_empty() {
        return None;
    }
    let quantity = parse_quantity(&draft.quantity)?;
    Some(NewProduct {
        name: name.to_owned(),
        size: Size::new(length(&draft.width)?, length(&draft.height)?),
        quantity,
    })
}

/// A print run: whole digits, grouped by spaces at most. A point or a comma is refused rather
/// than read, because `1.000` and `1,5` mean different numbers in German and English.
fn parse_quantity(text: &str) -> Option<u64> {
    let digits: String = text
        .trim()
        .chars()
        .filter(|c| !matches!(c, ' ' | '\u{202f}' | '\u{a0}'))
        .collect();
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u64>().ok().filter(|q| *q > 0)
}

/// The settings of the gang (8.3.2).
fn settings(ui: &mut Ui, cx: &Cx<'_>, local: &mut Local, out: &mut Vec<Out>) {
    let Generator::Gang {
        strategy,
        guillotine_only,
        blocks,
        spacing,
        max_forms,
        form_cost,
        ..
    } = &cx.layout.generator
    else {
        return;
    };
    ui.horizontal(|ui| {
        ui.label(cx.t("panel-gang-strategy"));
        for (value, key) in [
            (GangStrategy::MinSheets, "panel-gang-strategy-sheets"),
            (GangStrategy::MinWaste, "panel-gang-strategy-waste"),
        ] {
            if ui.selectable_label(*strategy == value, cx.t(key)).clicked() && *strategy != value {
                cx.set(
                    "/generator/strategy",
                    serde_json::to_value(value).unwrap_or_default(),
                    out,
                );
            }
        }
    });
    let mut guillotine = *guillotine_only;
    if ui
        .checkbox(&mut guillotine, cx.t("panel-gang-guillotine"))
        .changed()
    {
        cx.set("/generator/guillotine_only", json!(guillotine), out);
    }
    let mut in_blocks = *blocks;
    if ui
        .checkbox(&mut in_blocks, cx.t("panel-gang-blocks"))
        .changed()
    {
        cx.set("/generator/blocks", json!(in_blocks), out);
    }
    ui.horizontal(|ui| {
        let name = cx.t("panel-gang-spacing");
        ui.label(&name);
        if let Some(next) = frame::length_edit(
            ui,
            Id::unique(("gang-spacing", cx.doc.0, cx.layout.id)),
            &name,
            *spacing,
            cx.unit,
            cx.style,
        ) {
            cx.set(
                "/generator/spacing",
                serde_json::to_value(next).unwrap_or_default(),
                out,
            );
        }
        ui.label(frame::unit_name(cx.unit));
    });
    ui.horizontal(|ui| {
        ui.label(cx.t("panel-gang-max-forms"));
        let mut unlimited = max_forms.is_none();
        if ui
            .checkbox(&mut unlimited, cx.t("panel-gang-unlimited"))
            .changed()
        {
            cx.set(
                "/generator/max_forms",
                if unlimited { json!(null) } else { json!(1) },
                out,
            );
        }
        if let Some(max) = max_forms {
            // The draft lives across frames, so the value of a drag reaches its end.
            let mut value = local.max_forms.unwrap_or(*max);
            let r = ui.add(
                egui::DragValue::new(&mut value)
                    .range(1..=99)
                    // A saved value outside the range of the drag stays as it is.
                    .clamp_existing_to_range(false)
                    .update_while_editing(false),
            );
            local.max_forms = (value != *max).then_some(value);
            if (r.drag_stopped() || (r.changed() && !r.dragged()))
                && let Some(value) = local.max_forms.take()
            {
                cx.set("/generator/max_forms", json!(value), out);
            }
        }
    });
    ui.horizontal(|ui| {
        let label = ui.label(cx.t("panel-gang-form-cost"));
        let mut value = local.form_cost.unwrap_or(*form_cost);
        let r = ui
            .add(
                egui::DragValue::new(&mut value)
                    .update_while_editing(false)
                    .range(0.0..=100_000.0)
                    .clamp_existing_to_range(false)
                    .speed(1.0)
                    .max_decimals(1),
            )
            .labelled_by(label.id);
        local.form_cost = ((value - *form_cost).abs() > f64::EPSILON).then_some(value);
        if (r.drag_stopped() || (r.changed() && !r.dragged()))
            && let Some(value) = local.form_cost.take()
        {
            cx.set("/generator/form_cost", json!(value), out);
        }
        ui.label(cx.t("panel-gang-form-cost-unit"));
    });
}

/// The forms with their runs, the sum and the lower bound (8.3.3); the errors of the plan (8.5).
fn result(
    ui: &mut Ui,
    cx: &Cx<'_>,
    store: &SliceStore,
    plan: Option<&GangPlan>,
    out: &mut Vec<Out>,
) {
    ui.strong(cx.t("panel-gang-result"));
    for issue in frame::layout_errors(frame::issues_of(store), cx.layout.id) {
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(cx.env.t.danger, cx.env.texts.issue(issue));
            if ui.small_button(cx.t("panel-issues-jump")).clicked() {
                crate::panels::issues::go_to(ui.ctx(), cx.doc, store, issue, out);
            }
        });
    }
    let Some(sheets) = frame::sheets_of(store) else {
        frame::note(ui, cx.env, "panel-gang-loading");
        return;
    };
    let forms = model::forms(sheets, cx.layout.id);
    for (n, form) in forms.iter().enumerate() {
        let text = cx.env.texts.fmt(
            "panel-gang-form",
            &[
                ("n", &(n + 1).to_string()),
                ("copies", &form.copies.to_string()),
                ("run", &form.run_length.to_string()),
            ],
        );
        if ui.link(text).clicked() {
            out.push(Out::Request(Box::new(Request::UpdateView {
                doc: cx.doc,
                change: ViewChange::Show {
                    layout: cx.layout.id,
                    sheet: form.index,
                    side: spork_geom::Side::Front,
                },
            })));
        }
    }
    if !forms.is_empty() {
        let total: u64 = forms.iter().map(|f| f.run_length).sum();
        ui.label(
            cx.env
                .texts
                .fmt("panel-gang-total", &[("sheets", &total.to_string())]),
        );
    }
    if let Some(plan) = plan {
        ui.small(cx.env.texts.fmt(
            "panel-gang-lower-bound",
            &[("sheets", &plan.lp_sheets.to_string())],
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::parse_quantity;

    #[test]
    fn a_quantity_is_whole_digits_and_nothing_is_guessed() {
        assert_eq!(parse_quantity("2500"), Some(2500));
        assert_eq!(parse_quantity(" 2 500 "), Some(2500));
        assert_eq!(parse_quantity("2\u{202f}500"), Some(2500));
        assert_eq!(parse_quantity("1.000"), None);
        assert_eq!(parse_quantity("1,000"), None);
        assert_eq!(parse_quantity("1.5"), None);
        assert_eq!(parse_quantity("0"), None);
        assert_eq!(parse_quantity("-3"), None);
        assert_eq!(parse_quantity(""), None);
    }
}
