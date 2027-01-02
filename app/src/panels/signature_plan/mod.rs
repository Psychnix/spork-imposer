// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Signaturplan" (`docs/specs/ui/panels-domain.md` 6): the signatures of the parts of
//! the active signature layout in binding order, the plan, the blank pages, gathering and the
//! spines of the products.

pub mod model;

use egui::{Id, Key, Modifiers, Role, Ui, UiBuilder};
use serde_json::json;
use spork_model::common::Count;
use spork_model::imposed::{SigInfo, SpineInfo};
use spork_model::layout::{
    BlankPlacement, Collect, Layout, PlanWeights, SignaturePlan, SmallSignatures,
};
use spork_model::{AssetId, AssetKind, Issue, IssueLoc, Job, Severity};
use spork_session::{DocId, Request, Slice, SliceData, ViewChange};

use self::model::{PartRows, Plan, Row};
use super::frame;
use crate::commands::invocation::Invocation;
use crate::design::tokens::space;
use crate::panels::inspector::model::Tab;
use crate::session::SliceStore;
use crate::shell::chrome::{Env, Out, claim_key};

/// What the panel keeps per document.
#[derive(Clone, Debug, Default)]
struct Local {
    /// The row with the keyboard (all parts counted together).
    current: usize,
    /// The text of the field "Positionen" while it is edited.
    positions: Option<String>,
    /// The last text of the field could not be read.
    positions_error: bool,
    /// The entry of the fixed list with the keyboard.
    manual_current: usize,
    /// Weights changed by a drag that is not over yet.
    weights: Option<PlanWeights>,
    /// The table row that takes the keyboard focus in the next frame.
    focus: Option<usize>,
    /// The entry of the fixed list that takes the keyboard focus in the next frame.
    manual_focus: Option<usize>,
    /// Sheets per section changed by a drag that is not over yet.
    sheets: Option<u32>,
}

/// The state is kept per document and layout: a draft never moves to another layout.
fn local_id(doc: DocId, layout: spork_model::LayoutId) -> Id {
    Id::unique(("signature_plan", doc.0, layout))
}

/// What the panel reads, with the revision of the job.
struct Cx<'a> {
    env: &'a Env<'a>,
    doc: DocId,
    job: &'a Job,
    layout: &'a Layout,
    plan: Plan<'a>,
    revision: u64,
    writable: bool,
}

impl Cx<'_> {
    fn t(&self, key: &str) -> String {
        self.env.texts.get(key)
    }

    fn scheme_name(&self, id: &AssetId) -> String {
        scheme_name(self.env, self.job, id)
    }
}

/// The name of a fold scheme: from the list of the library, else from the copy in the job, else
/// its id.
fn scheme_name(env: &Env<'_>, job: &Job, id: &AssetId) -> String {
    env.state
        .assets_of(AssetKind::FoldScheme)
        .and_then(|list| list.iter().find(|a| &a.reference.id == id))
        .map(|a| crate::panels::library::model::shown_name(env.texts, a))
        .or_else(|| job.overrides.fold_schemes.get(id).map(|s| s.name.clone()))
        .unwrap_or_else(|| id.to_string())
}

fn job_of(store: &SliceStore) -> Option<(&Job, u64)> {
    let entry = store.get(&Slice::Job)?;
    match entry.data.as_ref()? {
        SliceData::Job { job } => Some((job, entry.valid_at)),
        _ => None,
    }
}

fn plan_slice(store: &SliceStore) -> Option<(&[SigInfo], &[SpineInfo])> {
    match store.get(&Slice::SignaturePlan)?.data.as_ref()? {
        SliceData::SignaturePlan { signatures, spines } => Some((signatures, spines)),
        _ => None,
    }
}

fn issues_of(store: &SliceStore) -> &[Issue] {
    match store.get(&Slice::Issues).and_then(|e| e.data.as_ref()) {
        Some(SliceData::Issues { issues, .. }) => issues,
        _ => &[],
    }
}

/// The findings of the engine about the plan of `layout`: errors at the layout or one of its
/// sheets, shown above the table (6.5).
fn plan_issues<'a>(issues: &'a [Issue], layout: &Layout) -> Vec<&'a Issue> {
    issues
        .iter()
        .filter(|i| i.severity == Severity::Error)
        .filter(|i| match &i.location {
            IssueLoc::Layout { id } | IssueLoc::Sheet { layout: id, .. } => *id == layout.id,
            IssueLoc::Field { path } => {
                path.target == spork_model::EntityPath::Layout { id: layout.id }
            }
            _ => false,
        })
        .collect()
}

/// The spine findings of a product (`W_SPINE_WIDTH_*`).
fn spine_issue<'a>(
    issues: &'a [Issue],
    job: &Job,
    product: spork_model::ProductId,
) -> Option<&'a Issue> {
    let owns_part = |part: &spork_model::PartId| {
        job.products
            .iter()
            .find(|p| p.id == product)
            .is_some_and(|p| p.parts.iter().any(|q| q.id == *part))
    };
    issues.iter().find(|i| {
        i.code.as_str().starts_with("W_SPINE_WIDTH")
            && match &i.location {
                IssueLoc::Product { id } => *id == product,
                IssueLoc::Part { id } => owns_part(id),
                IssueLoc::Field { path } => match &path.target {
                    spork_model::EntityPath::Product { id } => *id == product,
                    spork_model::EntityPath::Part { id } => owns_part(id),
                    _ => false,
                },
                // A finding of the whole job belongs to the spine when the job has one product.
                IssueLoc::Job => job.products.len() == 1,
                _ => false,
            }
    })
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
    frame::want(&ctx, doc, [Slice::Job, Slice::SignaturePlan, Slice::Issues]);
    out.push(Out::LoadAssets(AssetKind::FoldScheme));
    let Some(store) = env.state.store_of(doc) else {
        note(ui, env, "panel-signature-plan-loading");
        return;
    };
    let Some((job, revision)) = job_of(store) else {
        note(ui, env, "panel-signature-plan-loading");
        return;
    };
    let view = env.state.view(doc).cloned().unwrap_or_default();
    let layout = view
        .active_layout
        .and_then(|id| job.layouts.iter().find(|l| l.id == id));
    let Some((layout, plan)) = layout.and_then(|l| model::plan_of(l).map(|p| (l, p))) else {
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
        plan,
        revision,
        writable: frame::writable(env),
    };
    ui.scope_builder(
        UiBuilder::new()
            .accessibility_role(Role::Group)
            .accessibility_label(cx.t("panel-signature-plan-title")),
        |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    settings(ui, &cx, &mut local, out);
                    ui.separator();
                    let issues = issues_of(store);
                    for issue in plan_issues(issues, layout) {
                        ui.horizontal_wrapped(|ui| {
                            ui.colored_label(env.t.danger, env.texts.issue(issue));
                            if ui.small_button(cx.t("panel-issues-jump")).clicked() {
                                crate::panels::issues::go_to(&ctx, doc, store, issue, out);
                            }
                        });
                    }
                    match plan_slice(store) {
                        Some((signatures, spines)) => {
                            let parts = model::rows(signatures, job, layout.id);
                            table(ui, &cx, &parts, &mut local, out);
                            spine_rows(ui, &cx, spines, issues, out);
                        }
                        None => note(ui, env, "panel-signature-plan-loading"),
                    }
                });
        },
    );
    ctx.data_mut(|d| d.insert_temp(id, local));
}

// --- settings ---------------------------------------------------------------------------------

fn settings(ui: &mut Ui, cx: &Cx<'_>, local: &mut Local, out: &mut Vec<Out>) {
    let layout = cx.layout.id;
    ui.add_enabled_ui(cx.writable, |ui| {
        // Plan: automatic or fixed.
        ui.horizontal(|ui| {
            ui.label(cx.t("panel-signature-plan-plan"));
            let auto = matches!(cx.plan.plan, SignaturePlan::Auto { .. });
            if ui
                .selectable_label(auto, cx.t("panel-signature-plan-auto"))
                .clicked()
                && !auto
            {
                out.push(Out::Chain(model::to_auto(cx.doc, layout, cx.revision)));
            }
            if ui
                .selectable_label(!auto, cx.t("panel-signature-plan-manual"))
                .clicked()
                && auto
                && let Some((signatures, _)) = cx.env.state.store_of(cx.doc).and_then(plan_slice)
            {
                let parts = model::rows(signatures, cx.job, layout);
                let schemes = model::table_schemes(&parts, cx.plan.scheme);
                out.push(Out::Chain(model::to_manual(
                    cx.doc,
                    layout,
                    &schemes,
                    cx.revision,
                )));
            }
        });
        match cx.plan.plan {
            SignaturePlan::Auto {
                schemes,
                small,
                weights,
            } => auto_fields(ui, cx, schemes, *small, *weights, local, out),
            SignaturePlan::Manual { schemes } => manual_list(ui, cx, schemes, local, out),
        }
        blanks(ui, cx, local, out);
        // Gathering.
        ui.horizontal(|ui| {
            ui.label(cx.t("panel-signature-plan-collect"));
            for (value, key) in [
                (Collect::Gathering, "panel-signature-plan-gathering"),
                (Collect::Inserting, "panel-signature-plan-inserting"),
            ] {
                if ui
                    .selectable_label(cx.plan.collect == value, cx.t(key))
                    .clicked()
                    && cx.plan.collect != value
                {
                    out.push(Out::Request(Box::new(model::set_field(
                        cx.doc,
                        layout,
                        "/generator/collect",
                        serde_json::to_value(value).unwrap_or_default(),
                    ))));
                }
            }
        });
        // Sheets per section.
        ui.horizontal(|ui| {
            ui.label(cx.t("panel-signature-plan-sheets-per-section"));
            let auto = cx.plan.sheets_per_section == Count::Auto;
            let mut checked = auto;
            if ui
                .checkbox(&mut checked, cx.t("panel-signature-plan-automatic"))
                .changed()
            {
                let value = if checked { json!("auto") } else { json!(1) };
                out.push(Out::Request(Box::new(model::set_field(
                    cx.doc,
                    layout,
                    "/generator/sheets_per_section",
                    value,
                ))));
            }
            if let Count::Fixed(stored) = cx.plan.sheets_per_section {
                // The draft lives across frames, so the value of a drag reaches its end.
                let mut n = local.sheets.unwrap_or(stored);
                let label = cx.t("panel-signature-plan-sheets-per-section");
                let response = ui.add(egui::DragValue::new(&mut n).range(1..=64));
                let response = response.on_hover_text(&label);
                local.sheets = (n != stored).then_some(n);
                if (response.drag_stopped() || (response.changed() && !response.dragged()))
                    && let Some(n) = local.sheets.take()
                {
                    out.push(Out::Request(Box::new(model::set_field(
                        cx.doc,
                        layout,
                        "/generator/sheets_per_section",
                        json!(n),
                    ))));
                }
            }
        });
    });
}

/// The fields of the automatic plan: further schemes, small signatures, weights.
fn auto_fields(
    ui: &mut Ui,
    cx: &Cx<'_>,
    schemes: &[AssetId],
    small: SmallSignatures,
    weights: PlanWeights,
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    let layout = cx.layout.id;
    let write = |plan: SignaturePlan, out: &mut Vec<Out>| {
        out.push(Out::Chain(model::set_plan(
            cx.doc,
            layout,
            &plan,
            cx.revision,
        )));
    };
    ui.label(cx.t("panel-signature-plan-schemes"));
    ui.small(cx.t("panel-signature-plan-schemes-hint"));
    let offered: Vec<AssetId> = cx
        .env
        .state
        .assets_of(AssetKind::FoldScheme)
        .map(|list| {
            list.iter()
                .filter(|a| !a.hidden)
                .map(|a| a.reference.id.clone())
                .collect()
        })
        .unwrap_or_default();
    let mut all: Vec<AssetId> = schemes.to_vec();
    for id in offered {
        if !all.contains(&id) && &id != cx.plan.scheme {
            all.push(id);
        }
    }
    ui.horizontal_wrapped(|ui| {
        for id in &all {
            let mut on = schemes.contains(id);
            if ui.checkbox(&mut on, cx.scheme_name(id)).changed() {
                let mut next: Vec<AssetId> = all
                    .iter()
                    .filter(|s| if *s == id { on } else { schemes.contains(s) })
                    .cloned()
                    .collect();
                next.dedup();
                write(
                    SignaturePlan::Auto {
                        schemes: next,
                        small,
                        weights,
                    },
                    out,
                );
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label(cx.t("panel-signature-plan-small"));
        for (value, key) in [
            (SmallSignatures::Auto, "panel-signature-plan-small-auto"),
            (SmallSignatures::End, "panel-signature-plan-small-end"),
            (SmallSignatures::Middle, "panel-signature-plan-small-middle"),
            (SmallSignatures::Start, "panel-signature-plan-small-start"),
        ] {
            if ui.selectable_label(small == value, cx.t(key)).clicked() && small != value {
                write(
                    SignaturePlan::Auto {
                        schemes: schemes.to_vec(),
                        small: value,
                        weights,
                    },
                    out,
                );
            }
        }
    });
    egui::CollapsingHeader::new(cx.t("panel-signature-plan-advanced"))
        .id_salt(("signature_plan_advanced", cx.doc.0))
        .show(ui, |ui| {
            let mut draft = local.weights.unwrap_or(weights);
            let mut done = false;
            for (key, value) in [
                ("panel-signature-plan-weight-blanks", &mut draft.blanks),
                ("panel-signature-plan-weight-forms", &mut draft.forms),
                (
                    "panel-signature-plan-weight-signatures",
                    &mut draft.signatures,
                ),
                ("panel-signature-plan-weight-small", &mut draft.small),
            ] {
                ui.horizontal(|ui| {
                    let label = ui.label(cx.t(key));
                    let response = ui
                        .add(egui::DragValue::new(value).range(0..=100))
                        .labelled_by(label.id);
                    if response.drag_stopped() || (response.changed() && !response.dragged()) {
                        done = true;
                    }
                });
            }
            local.weights = (draft != weights).then_some(draft);
            if done && let Some(next) = local.weights.take() {
                write(
                    SignaturePlan::Auto {
                        schemes: schemes.to_vec(),
                        small,
                        weights: next,
                    },
                    out,
                );
            }
        });
}

/// The ordered list of the fixed plan: `Alt+↑/↓` orders, `Entf` removes (6.6).
fn manual_list(
    ui: &mut Ui,
    cx: &Cx<'_>,
    schemes: &[AssetId],
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    let layout = cx.layout.id;
    let write = |next: Vec<AssetId>, out: &mut Vec<Out>| {
        let plan = SignaturePlan::Manual { schemes: next };
        out.push(Out::Chain(model::set_plan(
            cx.doc,
            layout,
            &plan,
            cx.revision,
        )));
    };
    ui.label(cx.t("panel-signature-plan-order"));
    local.manual_current = local.manual_current.min(schemes.len().saturating_sub(1));
    for (i, id) in schemes.iter().enumerate() {
        let name = cx.env.texts.fmt(
            "panel-signature-plan-order-entry",
            &[("n", &(i + 1).to_string()), ("scheme", &cx.scheme_name(id))],
        );
        let response = ui.selectable_label(local.manual_current == i, name);
        if local.manual_focus == Some(i) {
            // The entry moved here: the keyboard follows it.
            response.request_focus();
            local.manual_focus = None;
        }
        if response.clicked() {
            local.manual_current = i;
        }
        if response.has_focus() && cx.writable {
            local.manual_current = i;
            ui.ctx().memory_mut(|m| {
                m.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        vertical_arrows: true,
                        ..egui::EventFilter::default()
                    },
                );
            });
            for key in [Key::ArrowUp, Key::ArrowDown, Key::Delete] {
                claim_key(ui.ctx(), key);
            }
            let (up, down, delete) = ui.input_mut(|input| {
                (
                    input.consume_key(Modifiers::ALT, Key::ArrowUp),
                    input.consume_key(Modifiers::ALT, Key::ArrowDown),
                    input.consume_key(Modifiers::NONE, Key::Delete),
                )
            });
            let mut next = schemes.to_vec();
            if up && i > 0 {
                next.swap(i, i - 1);
                local.manual_current = i - 1;
                local.manual_focus = Some(i - 1);
                write(next, out);
            } else if down && i + 1 < schemes.len() {
                next.swap(i, i + 1);
                local.manual_current = i + 1;
                local.manual_focus = Some(i + 1);
                write(next, out);
            } else if delete && schemes.len() > 1 {
                next.remove(i);
                write(next, out);
            }
        }
    }
}

/// Blank pages: at the end, before the last page, or at positions ("4, 8").
fn blanks(ui: &mut Ui, cx: &Cx<'_>, local: &mut Local, out: &mut Vec<Out>) {
    let layout = cx.layout.id;
    let write = |blanks: BlankPlacement, out: &mut Vec<Out>| {
        out.push(Out::Chain(model::set_blanks(
            cx.doc,
            layout,
            &blanks,
            cx.revision,
        )));
    };
    ui.horizontal(|ui| {
        ui.label(cx.t("panel-signature-plan-blanks"));
        let current = cx.plan.blanks;
        for (value, key) in [
            (BlankPlacement::End, "panel-signature-plan-blanks-end"),
            (
                BlankPlacement::BeforeLast,
                "panel-signature-plan-blanks-before-last",
            ),
        ] {
            if ui.selectable_label(current == &value, cx.t(key)).clicked() && current != &value {
                write(value, out);
            }
        }
        let at = matches!(current, BlankPlacement::At { .. });
        if ui
            .selectable_label(at, cx.t("panel-signature-plan-blanks-at"))
            .clicked()
            && !at
        {
            local.positions = Some(String::new());
            local.positions_error = false;
        }
    });
    let shown = match cx.plan.blanks {
        BlankPlacement::At { positions } => Some(model::positions_text(positions)),
        _ => local.positions.clone(),
    };
    let Some(shown) = shown else {
        return;
    };
    ui.horizontal(|ui| {
        let label = ui.label(cx.t("panel-signature-plan-positions"));
        let mut text = local.positions.clone().unwrap_or(shown);
        let response = ui
            .add(
                egui::TextEdit::singleline(&mut text)
                    .hint_text("4, 8")
                    .desired_width(160.0),
            )
            .labelled_by(label.id);
        if response.changed() {
            local.positions = Some(text.clone());
            local.positions_error = false;
        }
        let entered = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if entered {
            match model::positions(&text) {
                Some(positions) => {
                    local.positions = None;
                    local.positions_error = false;
                    write(BlankPlacement::At { positions }, out);
                }
                None => local.positions_error = true,
            }
        } else if response.lost_focus() && local.positions_error {
            // The wrong text stays with its message until it is corrected.
        } else if !response.has_focus()
            && !local.positions_error
            && matches!(cx.plan.blanks, BlankPlacement::At { .. })
        {
            local.positions = None;
        }
    });
    if local.positions_error {
        ui.colored_label(
            cx.env.t.danger,
            cx.t("panel-signature-plan-positions-error"),
        );
    }
}

// --- table ------------------------------------------------------------------------------------

/// The text of a row as a screen reader reads it, with its marks (6.7).
fn row_name(cx: &Cx<'_>, part: &PartRows, row: &Row, unit: spork_geom::Unit) -> String {
    let texts = cx.env.texts;
    let style = frame::decimal_style(texts);
    let pages = match row.pages {
        Some((first, last)) => format!("{first}–{last}"),
        None => "–".to_owned(),
    };
    let mut marks = Vec::new();
    if row.small {
        marks.push(texts.get("panel-signature-plan-mark-small"));
    }
    if row.blanks > 0 {
        marks.push(texts.fmt(
            "panel-signature-plan-mark-blanks",
            &[("count", &row.blanks.to_string())],
        ));
    }
    texts.fmt(
        "panel-signature-plan-row",
        &[
            ("part", &part.name),
            ("n", &row.number.to_string()),
            ("sheet", &(row.sheet.index + 1).to_string()),
            (
                "scheme",
                &row.scheme
                    .as_ref()
                    .map_or_else(|| "–".to_owned(), |s| cx.scheme_name(s)),
            ),
            ("pages", &pages),
            ("blanks", &row.blanks.to_string()),
            ("outside", &frame::length_text(row.creep[0], unit, style)),
            ("inside", &frame::length_text(row.creep[1], unit, style)),
            ("unit", frame::unit_name(unit)),
            (
                "marks",
                &marks.iter().map(|m| format!(", {m}")).collect::<String>(),
            ),
        ],
    )
}

fn table(ui: &mut Ui, cx: &Cx<'_>, parts: &[PartRows], local: &mut Local, out: &mut Vec<Out>) {
    let texts = cx.env.texts;
    let unit = frame::display_unit(&cx.env.state.settings);
    let style = frame::decimal_style(texts);
    let total: usize = parts.iter().map(|p| p.rows.len()).sum();
    if total == 0 {
        note(ui, cx.env, "panel-signature-plan-empty");
        return;
    }
    local.current = local.current.min(total - 1);
    let mut at = 0;
    let mut go: Option<usize> = None;
    for part in parts {
        ui.add_space(space::S2);
        ui.strong(&part.name);
        egui::Grid::new(("signature_plan_table", cx.doc.0, part.part.0))
            .striped(true)
            .num_columns(6)
            .show(ui, |ui| {
                for key in [
                    "panel-signature-plan-col-number",
                    "panel-signature-plan-col-sheet",
                    "panel-signature-plan-col-scheme",
                    "panel-signature-plan-col-pages",
                    "panel-signature-plan-col-blanks",
                    "panel-signature-plan-col-creep",
                ] {
                    ui.small(texts.get(key));
                }
                ui.end_row();
                for row in &part.rows {
                    let name = row_name(cx, part, row, unit);
                    // The marks as symbol and text, never only as a colour (6.7).
                    let mut mark = String::new();
                    if row.small {
                        mark.push_str(" ◇ ");
                        mark.push_str(&texts.get("panel-signature-plan-mark-small"));
                    }
                    if row.blanks > 0 {
                        mark.push_str(" ○ ");
                        mark.push_str(&row.blanks.to_string());
                    }
                    let number =
                        ui.selectable_label(local.current == at, format!("{}{mark}", row.number));
                    let number = number.on_hover_text(&name);
                    number.widget_info(|| {
                        egui::WidgetInfo::selected(
                            Role::ListBoxOption,
                            true,
                            local.current == at,
                            &name,
                        )
                    });
                    if local.focus == Some(at) {
                        number.request_focus();
                        local.focus = None;
                    }
                    if number.clicked() {
                        local.current = at;
                    }
                    if number.has_focus() {
                        local.current = at;
                        // The arrows move between rows, not between widgets.
                        ui.ctx().memory_mut(|m| {
                            m.set_focus_lock_filter(
                                number.id,
                                egui::EventFilter {
                                    vertical_arrows: true,
                                    ..egui::EventFilter::default()
                                },
                            );
                        });
                        for key in [Key::ArrowUp, Key::ArrowDown, Key::Enter] {
                            claim_key(ui.ctx(), key);
                        }
                        ui.input_mut(|input| {
                            if input.consume_key(Modifiers::NONE, Key::ArrowDown) {
                                go = Some((at + 1).min(total - 1));
                            } else if input.consume_key(Modifiers::NONE, Key::ArrowUp) {
                                go = Some(at.saturating_sub(1));
                            } else if input.consume_key(Modifiers::NONE, Key::Enter) {
                                out.push(show_sheet(cx.doc, row));
                            }
                        });
                    }
                    let sheet = texts.fmt(
                        "panel-signature-plan-sheet",
                        &[("n", &(row.sheet.index + 1).to_string())],
                    );
                    if ui.link(sheet).clicked() {
                        out.push(show_sheet(cx.doc, row));
                    }
                    ui.label(
                        row.scheme
                            .as_ref()
                            .map_or_else(|| "–".to_owned(), |s| cx.scheme_name(s)),
                    );
                    ui.label(match row.pages {
                        Some((first, last)) => format!("{first}–{last}"),
                        None => "–".to_owned(),
                    });
                    ui.label(row.blanks.to_string());
                    ui.label(format!(
                        "{} / {} {}",
                        frame::length_text(row.creep[0], unit, style),
                        frame::length_text(row.creep[1], unit, style),
                        frame::unit_name(unit),
                    ));
                    ui.end_row();
                    at += 1;
                }
            });
    }
    if let Some(go) = go {
        // The row takes the focus in the next frame: a row above is already drawn.
        local.current = go;
        local.focus = Some(go);
        ui.ctx().request_repaint();
    }
}

fn show_sheet(doc: DocId, row: &Row) -> Out {
    Out::Request(Box::new(Request::UpdateView {
        doc,
        change: ViewChange::Show {
            layout: row.sheet.layout,
            sheet: row.sheet.index,
            side: spork_geom::Side::Front,
        },
    }))
}

// --- spines -----------------------------------------------------------------------------------

fn spine_rows(
    ui: &mut Ui,
    cx: &Cx<'_>,
    spines: &[SpineInfo],
    issues: &[Issue],
    out: &mut Vec<Out>,
) {
    let texts = cx.env.texts;
    let unit = frame::display_unit(&cx.env.state.settings);
    let style = frame::decimal_style(texts);
    let shown = model::spines(spines, cx.job, cx.layout);
    if shown.is_empty() {
        return;
    }
    ui.add_space(space::S2);
    ui.strong(texts.get("panel-signature-plan-spine"));
    for spine in shown {
        let product = cx
            .job
            .products
            .iter()
            .find(|p| p.id == spine.product)
            .map(|p| p.name.clone())
            .unwrap_or_default();
        let length = |pt: Option<f64>| {
            pt.map_or_else(
                || texts.get("panel-signature-plan-unknown"),
                |pt| {
                    format!(
                        "{} {}",
                        frame::length_text(pt, unit, style),
                        frame::unit_name(unit)
                    )
                },
            )
        };
        let text = texts.fmt(
            "panel-signature-plan-spine-row",
            &[
                ("product", &product),
                ("leaves", &spine.leaves.to_string()),
                ("width", &length(spine.width)),
                ("computed", &length(spine.computed)),
            ],
        );
        ui.horizontal_wrapped(|ui| {
            if let Some(issue) = spine_issue(issues, cx.job, spine.product) {
                ui.colored_label(cx.env.t.warning, "⚠");
                ui.label(&text);
                let link = ui
                    .link(texts.get("panel-signature-plan-spine-inspector"))
                    .on_hover_text(texts.issue(issue));
                if link.clicked() {
                    let tab = if cx.job.products.len() > 1 {
                        // The inspector shows the selected product: select the spine's.
                        out.push(Out::Request(Box::new(Request::UpdateView {
                            doc: cx.doc,
                            change: ViewChange::Select {
                                items: vec![spork_session::SelectionItem::Product {
                                    id: spine.product,
                                }],
                                mode: spork_session::SelectMode::Replace,
                            },
                        })));
                        Tab::Product
                    } else {
                        Tab::Job
                    };
                    crate::panels::inspector::reveal(ui.ctx(), cx.doc, tab, Some("binding"));
                    out.push(Out::Run(Invocation::with(
                        "window.panel",
                        json!({ "panel": "inspector" }),
                    )));
                }
            } else {
                ui.label(&text);
            }
        });
    }
}
