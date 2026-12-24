// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Statistik & Kosten" (`docs/specs/ui/panels-domain.md` 12): the figures of the job,
//! the run length per layout, the costs and a comparison with the suggestions of the
//! auto-planning. The costs need `costs` (PD8, backlog E5) and show "–" until then. Neither of
//! the actions changes the job.

pub mod model;

use egui::{Context, Event, Id, Key, Role, Sense, Ui, UiBuilder, WidgetInfo};
use serde_json::json;
use spork_model::imposed::JobStats;
use spork_model::suggest::{CostBasis, SuggestStatus, Suggestions};
use spork_model::{Job, LayoutId, PartId};
use spork_session::{DocId, Slice, SliceData};

use super::frame;
use super::suggestions::model::{self as planning, Inputs, Seen, Watch};
use crate::commands::invocation::Invocation;
use crate::design::tokens::space;
use crate::session::SliceStore;
use crate::shell::chrome::{Env, Out, claim_key};

/// The actions of the commands `panel.stats.*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatsOp {
    /// Compare with the suggestions of the auto-planning.
    Compare,
    /// Copy the figures to the clipboard.
    Copy,
}

#[derive(Clone, Copy, Debug, Default)]
struct Requests {
    compare: bool,
    /// When the copy was asked for, in seconds of the frame clock.
    copy: Option<f64>,
}

/// How long a copy waits for the data of the panel: a copy that comes much later would replace
/// what the user put on the clipboard since.
const COPY_WAIT: f64 = 2.0;

/// How long a started comparison may be missing from the task list before "Compare" works again.
const PENDING_WAIT: f64 = 5.0;

fn request_id(doc: DocId) -> Id {
    Id::unique(("stats-request", doc.0))
}

/// The comparison of a document.
fn watch_id(doc: DocId) -> Id {
    Id::unique(("stats", doc.0))
}

/// Asks the panel to do `op` the next time it is drawn with its data.
pub fn request(ctx: &Context, doc: DocId, op: StatsOp) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|data| {
        let requests = data.get_temp_mut_or_default::<Requests>(request_id(doc));
        match op {
            StatsOp::Compare => requests.compare = true,
            StatsOp::Copy => requests.copy = Some(now),
        }
    });
    ctx.request_repaint();
}

fn stats_of(store: &SliceStore) -> Option<JobStats> {
    match store.get(&Slice::Stats)?.data.as_ref()? {
        SliceData::Stats { stats } => Some(*stats),
        _ => None,
    }
}

/// The part that is compared: the first of the active layout, else the first of the job.
fn part_of(job: &Job, active: Option<LayoutId>) -> Option<PartId> {
    active
        .and_then(|id| job.layouts.iter().find(|l| l.id == id))
        .and_then(|l| l.parts.first().copied())
        .or_else(|| {
            job.products
                .iter()
                .next()?
                .parts
                .iter()
                .next()
                .map(|p| p.id)
        })
}

/// The figures as pairs of name and value.
fn figures(env: &Env<'_>, stats: &JobStats) -> Vec<(String, String)> {
    let style = frame::decimal_style(env.texts);
    [
        ("panel-stats-sheets", stats.sheets.to_string()),
        ("panel-stats-plates", stats.plates.to_string()),
        ("panel-stats-sides", stats.sides.to_string()),
        (
            "panel-stats-utilization",
            model::percent(stats.utilization, style),
        ),
        (
            "panel-stats-waste",
            model::square_metres(stats.waste_area, style),
        ),
        ("panel-stats-cuts", stats.cuts.to_string()),
        ("panel-stats-blanks", stats.blank_pages.to_string()),
        ("panel-stats-signatures", stats.signatures.to_string()),
    ]
    .into_iter()
    .map(|(key, value)| (env.texts.get(key), value))
    .collect()
}

/// The header and rows of the run lengths.
fn run_table(env: &Env<'_>, job: &Job, store: &SliceStore) -> (Vec<String>, Vec<Vec<String>>) {
    let header = [
        "panel-stats-col-layout",
        "panel-stats-col-sheets",
        "panel-stats-col-copies",
        "panel-stats-col-run-length",
        "panel-stats-col-total",
    ]
    .map(|key| env.texts.get(key))
    .to_vec();
    let rows = model::run_rows(frame::sheets_of(store).unwrap_or_default())
        .into_iter()
        .map(|row| {
            let name = job.layouts.iter().find(|l| l.id == row.layout).map_or_else(
                || row.layout.to_string().chars().take(8).collect(),
                |l| l.name.clone(),
            );
            vec![
                name,
                row.sheets.to_string(),
                model::range(row.copies),
                model::range(row.run_length),
                row.total.to_string(),
            ]
        })
        .collect();
    (header, rows)
}

/// The panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let Some(doc) = env.active else {
        frame::note(ui, env, "ui-no-document");
        return;
    };
    let ctx = ui.ctx().clone();
    frame::want(
        &ctx,
        doc,
        [Slice::Job, Slice::Stats, Slice::Imposed { layout: None }],
    );
    let Some(store) = env.state.store_of(doc) else {
        frame::note(ui, env, "panel-stats-loading");
        return;
    };
    let (Some((job, _)), Some(stats)) = (frame::job_of(store), stats_of(store)) else {
        frame::note(ui, env, "panel-stats-loading");
        return;
    };
    ui.scope_builder(
        UiBuilder::new()
            .accessibility_role(Role::Group)
            .accessibility_label(env.texts.get("panel-stats-title")),
        |ui| {
            egui::ScrollArea::vertical()
                .id_salt(("stats-scroll", doc.0))
                .auto_shrink([false, false])
                .show(ui, |ui| body(ui, env, doc, job, store, &stats, out));
        },
    );
}

fn body(
    ui: &mut Ui,
    env: &Env<'_>,
    doc: DocId,
    job: &Job,
    store: &SliceStore,
    stats: &JobStats,
    out: &mut Vec<Out>,
) {
    let ctx = ui.ctx().clone();
    // The background takes the keyboard when it is clicked; it is laid before the widgets, so
    // they stay on top of it.
    let area = ui.clip_rect();
    let background = ui.interact(area, Id::unique(("stats-panel", doc.0)), Sense::click());
    if background.clicked() {
        background.request_focus();
    }
    let title = env.texts.get("panel-stats-title");
    background.widget_info(|| WidgetInfo::labeled(Role::Unknown, true, &title));
    // Text that can be selected would keep `Ctrl+C` for itself.
    ui.style_mut().interaction.selectable_labels = false;

    let mut requests: Requests = ctx
        .data_mut(|data| data.remove_temp(request_id(doc)))
        .unwrap_or_default();

    let figures = figures(env, stats);
    let (header, rows) = run_table(env, job, store);
    let loaded = frame::sheets_of(store).is_some();

    heading(ui, env, "panel-stats-figures");
    egui::Grid::new(("stats-figures", doc.0))
        .num_columns(2)
        .show(ui, |ui| {
            for (name, value) in &figures {
                ui.colored_label(env.t.text_secondary, name);
                cell(ui, value, &format!("{name}: {value}"));
                ui.end_row();
            }
        });

    heading(ui, env, "panel-stats-runs");
    egui::Grid::new(("stats-runs", doc.0))
        .num_columns(header.len())
        .striped(true)
        .show(ui, |ui| {
            for name in &header {
                ui.colored_label(env.t.text_secondary, name);
            }
            ui.end_row();
            for row in &rows {
                for (column, value) in header.iter().zip(row) {
                    cell(ui, value, &format!("{}, {column}: {value}", row[0]));
                }
                ui.end_row();
            }
        });

    // The costs come with PD8 (backlog E5).
    heading(ui, env, "panel-stats-costs");
    ui.horizontal(|ui| {
        let name = env.texts.get("panel-stats-cost-total");
        ui.colored_label(env.t.text_secondary, &name);
        cell(ui, "–", &format!("{name}: –")).on_hover_text(env.texts.get("ui-not-available"));
    });

    heading(ui, env, "panel-stats-comparison");
    comparison(ui, env, doc, job, store, &mut requests, out);

    ui.add_space(space::S3);
    let copy = ui.add_enabled(loaded, egui::Button::new(env.texts.get("panel-stats-copy")));
    if copy.clicked() {
        out.push(Out::Run(Invocation::new("panel.stats.copy")));
    }
    let focused = ctx.memory(egui::Memory::focused).is_some_and(|id| {
        id == background.id
            || ctx
                .read_response(id)
                .is_some_and(|r| r.layer_id == ui.layer_id() && area.contains(r.rect.center()))
    });
    let now = ctx.input(|i| i.time);
    if focused {
        // The shortcut `edit.copy` would take the key first.
        claim_key(&ctx, Key::C);
    }
    if focused && take_copy_keys(&ctx) {
        requests.copy = Some(now);
    }
    if requests.copy.is_some_and(|at| now - at > COPY_WAIT) {
        requests.copy = None;
    }
    if requests.copy.is_some() && loaded {
        ctx.copy_text(model::tsv(&figures, &header, &rows));
        requests.copy = None;
    }
    // What could not be done yet waits for its data; a copy only for a moment.
    if requests.copy.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(COPY_WAIT));
    }
    if requests.compare || requests.copy.is_some() {
        ctx.data_mut(|data| data.insert_temp(request_id(doc), requests));
    }
}

/// `Ctrl+C` of this frame: the backend sends it as a copy event, others as a key.
fn take_copy_keys(ctx: &Context) -> bool {
    ctx.input_mut(|input| {
        let key = input.consume_key(egui::Modifiers::COMMAND, Key::C);
        let before = input.events.len();
        input.events.retain(|e| !matches!(e, Event::Copy));
        key || input.events.len() != before
    })
}

fn heading(ui: &mut Ui, env: &Env<'_>, key: &str) {
    ui.add_space(space::S3);
    ui.strong(env.texts.get(key));
}

/// A value that a screen reader reads together with its name.
fn cell(ui: &mut Ui, value: &str, name: &str) -> egui::Response {
    let response = ui.label(value);
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, name));
    response
}

/// The button "Compare" and what its planning answered. The spec wants the current layout as the
/// base of the comparison; the request has no base yet, which waits for E5.
fn comparison(
    ui: &mut Ui,
    env: &Env<'_>,
    doc: DocId,
    job: &Job,
    store: &SliceStore,
    requests: &mut Requests,
    out: &mut Vec<Out>,
) {
    let id = watch_id(doc);
    let mut watch: Watch = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let active = env.state.view(doc).and_then(|view| view.active_layout);
    let listed = env
        .state
        .documents
        .iter()
        .find(|d| d.doc == doc)
        .map_or(0, |d| d.revision);
    let key = part_of(job, active).map(|part| {
        planning::Key::of(
            part,
            planning::known_revision(listed, store),
            env.state.library_generation,
            &env.state.settings,
            &Inputs::default(),
        )
    });
    let state = |watch: &mut Watch| {
        let listed = watch
            .run
            .as_ref()
            .map(|run| planning::seen(&env.state.tasks, doc, run.layout))?;
        Some(watch.resolve(listed))
    };
    let mut seen = state(&mut watch);
    // A comparison that was started but is not in the task list yet counts as running for a
    // moment, so a second click does not start another; a start that never arrives frees the
    // button again.
    let now = ui.input(|i| i.time);
    let since_id = Id::unique(("stats-started", doc.0));
    let started: Option<f64> = ui.data(|d| d.get_temp(since_id));
    let running = match seen {
        Some(Seen::Running(_)) => true,
        Some(Seen::Pending) => started.is_some_and(|at| now - at < PENDING_WAIT),
        _ => false,
    };
    if matches!(seen, Some(Seen::Pending)) && running {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(PENDING_WAIT));
    }

    let button = egui::Button::new(env.texts.get("panel-stats-compare"));
    if ui.add_enabled(key.is_some() && !running, button).clicked() {
        out.push(Out::Run(Invocation::new("panel.stats.compare")));
    }
    if std::mem::take(&mut requests.compare)
        && !running
        && let Some(key) = &key
    {
        let todo = watch.restart(key, LayoutId::from(uuid::Uuid::now_v7()));
        if let Some((key, layout)) = todo.start {
            out.push(Out::Task(Box::new(planning::spec(doc, &key, layout))));
        }
        seen = Some(Seen::Pending);
        ui.data_mut(|d| d.insert_temp(since_id, now));
    }

    match &seen {
        None => {}
        Some(Seen::Pending | Seen::Running(_)) => {
            ui.colored_label(env.t.text_secondary, env.texts.get("task-step-suggest"));
            if let Some(Seen::Running(task)) = &seen
                && ui.button(env.texts.get("panel-stats-cancel")).clicked()
            {
                out.push(Out::Cancel(*task));
            }
        }
        Some(Seen::Cancelled) => {
            ui.colored_label(
                env.t.text_secondary,
                env.texts.get("panel-suggestions-cancelled"),
            );
        }
        Some(Seen::Failed) => {
            ui.colored_label(env.t.danger, env.texts.get("panel-suggestions-failed"));
        }
        Some(Seen::Done(answer)) => {
            if key.as_ref().is_some_and(|key| watch.outdated(key)) {
                ui.colored_label(env.t.info, env.texts.get("panel-stats-outdated"));
            }
            answer_rows(ui, env, doc, answer);
        }
    }
    if ui
        .link(env.texts.get("panel-stats-open-suggestions"))
        .clicked()
    {
        out.push(Out::Run(Invocation::with(
            "window.panel",
            json!({ "panel": "suggestions" }),
        )));
    }
    ui.data_mut(|d| d.insert_temp(id, watch));
}

/// Up to three suggestions of an answer, one row each.
fn answer_rows(ui: &mut Ui, env: &Env<'_>, doc: DocId, answer: &Suggestions) {
    ui.colored_label(env.t.text_secondary, env.texts.suggest_status(answer));
    if answer.status == SuggestStatus::NoneValid {
        ui.colored_label(env.t.warning, env.texts.get("suggestion-none-valid-hint"));
    }
    if answer.list.is_empty() {
        return;
    }
    let style = frame::decimal_style(env.texts);
    let header = [
        "suggestion-figure-index",
        "suggestion-figure-sheets",
        "suggestion-figure-forms",
        "suggestion-figure-utilization",
        "panel-stats-col-reason",
    ]
    .map(|key| env.texts.get(key));
    egui::Grid::new(("stats-comparison", doc.0))
        .num_columns(header.len())
        .striped(true)
        .show(ui, |ui| {
            for name in &header {
                ui.colored_label(env.t.text_secondary, name);
            }
            ui.end_row();
            for (at, suggestion) in answer.list.iter().take(3).enumerate() {
                let figures = &suggestion.figures;
                let values = [
                    suggestion.index.to_string(),
                    figures.sheets.to_string(),
                    figures.forms.to_string(),
                    model::percent(figures.utilization, style),
                    env.texts.suggest_reason(&suggestion.reason),
                ];
                let number = (at + 1).to_string();
                let row = env
                    .texts
                    .fmt("panel-stats-suggestion", &[("number", &number)]);
                for (column, value) in header.iter().zip(&values) {
                    cell(ui, value, &format!("{row}, {column}: {value}"));
                }
                ui.end_row();
            }
        });
    if answer.basis == CostBasis::Points {
        ui.colored_label(
            env.t.text_secondary,
            env.texts.get("suggestion-cost-unknown"),
        );
    }
}
