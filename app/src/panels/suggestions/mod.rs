// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Layout suggestions" (`docs/specs/ui/panels-core.md` 10): up to three valid layouts
//! of the auto-planning for a part, with the figures that tell them apart and the reason each is
//! shown. The panel starts the task `suggest` when it is opened and again, after a short pause,
//! when what it depends on changes; cards of an outdated answer are shown pale.
//!
//! The fields of the expert inputs (weights, prices, folding machine) are not built yet; the
//! request carries the default press and paper of the settings.

pub mod model;

use egui::{
    Color32, CornerRadius, Frame, Id, Key, Margin, RichText, Role, Sense, Stroke, Ui, WidgetInfo,
};
use spork_model::layout::{SheetSizeSpec, WorkStyle};
use spork_model::suggest::{CostBasis, SuggestStatus, Suggestion, Suggestions};
use spork_model::{LayoutId, PartId};
use spork_session::defaults::LayoutKind;
use spork_session::{DocId, Slice};

use self::model::{Seen, Todo, Watch};
use super::frame;
use crate::design::tokens::{radius, size, space};
use crate::shell::chrome::{Env, Out};

/// What the panel tells the caller.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// A suggestion was taken over in this frame.
    pub applied: bool,
    /// What the planning said, once it has answered and the answer is not outdated.
    pub status: Option<SuggestStatus>,
}

fn watch_id(doc: DocId) -> Id {
    Id::unique(("suggestions-panel", doc.0))
}

/// Draws the panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    egui::ScrollArea::vertical()
        .id_salt("suggestions-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| show_for(ui, env, out, None));
}

/// Draws the panel for `part`; without one, for the part of the selection, else the first part.
pub fn show_for(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>, part: Option<PartId>) -> Outcome {
    let mut outcome = Outcome::default();
    let Some(doc) = env.active else {
        no_text(ui, env, "ui-no-document");
        return outcome;
    };
    frame::want(ui.ctx(), doc, [Slice::Products]);
    let Some(store) = env.state.store_of(doc) else {
        no_text(ui, env, "ui-no-document");
        return outcome;
    };
    let selection = env
        .state
        .view(doc)
        .map(|view| view.selection.clone())
        .unwrap_or_default();
    let Some(part) = part.or_else(|| model::part_of(store, &selection)) else {
        no_text(ui, env, "panel-suggestions-no-part");
        return outcome;
    };
    // The list of documents is asked again after a change of the job: until it answers, the
    // store already knows the new revision.
    let listed = env
        .state
        .documents
        .iter()
        .find(|d| d.doc == doc)
        .map_or(0, |d| d.revision);
    let revision = model::known_revision(listed, store);
    let key = model::Key::of(
        part,
        revision,
        env.state.library_generation,
        &env.state.settings,
    );
    let id = watch_id(doc);
    let mut watch: Watch = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let now = ui.input(|i| i.time);

    // What the task list says about the newest computation; the watch keeps how it ended when
    // the list forgets the finished task.
    let state = |watch: &mut Watch| {
        let listed = watch
            .run
            .as_ref()
            .map(|run| model::seen(&env.state.tasks, doc, run.layout))?;
        Some(watch.resolve(listed))
    };
    let looked = state(&mut watch);
    let todo = watch.drive(
        now,
        &key,
        looked.as_ref(),
        LayoutId::from(uuid::Uuid::now_v7()),
    );
    send(doc, todo, out);
    // The change waits for its pause: look again when it is over.
    if watch.changed.is_some() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(model::DEBOUNCE));
    }
    let seen = state(&mut watch);
    let outdated = watch.outdated(&key);

    // The button that takes a card over is at the top: the list below it can be long.
    let can_apply = !outdated && frame::writable(env);
    let mut take = false;
    ui.horizontal(|ui| {
        if let Some(Seen::Done(answer)) = &seen
            && !answer.list.is_empty()
        {
            let button = egui::Button::new(
                RichText::new(env.texts.get("panel-suggestions-apply")).color(env.t.on_accent),
            )
            .fill(env.t.accent_fill);
            take = ui.add_enabled(can_apply, button).clicked();
        }
        let recompute = ui.button(env.texts.get("panel-suggestions-recompute"));
        if recompute.clicked() {
            let todo = watch.restart(&key, LayoutId::from(uuid::Uuid::now_v7()));
            send(doc, todo, out);
        }
        if let Some(Seen::Running(task)) = &seen
            && ui
                .button(env.texts.get("panel-suggestions-cancel"))
                .clicked()
        {
            out.push(Out::Cancel(*task));
        }
    });
    ui.add_space(space::S2);

    match &seen {
        None | Some(Seen::Pending | Seen::Running(_)) => waiting(ui, env),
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
            if !outdated {
                outcome.status = Some(answer.status);
            }
            let enter = answer_view(ui, env, answer, &mut watch, outdated);
            if can_apply
                && (take || enter)
                && let Some(suggestion) = answer.list.get(watch.selected)
            {
                for request in model::apply(doc, suggestion, key.revision) {
                    out.push(Out::Request(Box::new(request)));
                }
                outcome.applied = true;
            }
        }
    }
    ui.data_mut(|d| d.insert_temp(id, watch));
    outcome
}

fn send(doc: DocId, todo: Todo, out: &mut Vec<Out>) {
    if let Some(task) = todo.cancel {
        out.push(Out::Cancel(task));
    }
    if let Some((key, layout)) = todo.start {
        out.push(Out::Task(Box::new(model::spec(doc, &key, layout))));
    }
}

fn no_text(ui: &mut Ui, env: &Env<'_>, key: &str) {
    ui.centered_and_justified(|ui| {
        ui.colored_label(env.t.text_secondary, env.texts.get(key));
    });
}

/// Three empty cards and the step of the task: the planning runs.
fn waiting(ui: &mut Ui, env: &Env<'_>) {
    ui.colored_label(env.t.text_secondary, env.texts.get("task-step-suggest"));
    for _ in 0..3 {
        let width = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 56.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::same(radius::CARD), env.t.surface_2);
        ui.add_space(space::S1);
    }
}

/// The status line and the cards of an answer. Returns whether a card was asked for with a
/// double click or Enter.
fn answer_view(
    ui: &mut Ui,
    env: &Env<'_>,
    answer: &Suggestions,
    watch: &mut Watch,
    outdated: bool,
) -> bool {
    let status = env.texts.suggest_status(answer);
    ui.colored_label(env.t.text_secondary, status);
    if answer.basis == CostBasis::Points {
        ui.colored_label(
            env.t.text_secondary,
            env.texts.get(answer.basis.message_id()),
        );
    }
    if answer.status == SuggestStatus::NoneValid {
        ui.colored_label(env.t.warning, env.texts.get("suggestion-none-valid-hint"));
    }
    if outdated {
        ui.colored_label(env.t.info, env.texts.get("panel-suggestions-outdated"));
    }
    if answer.list.is_empty() {
        return false;
    }
    watch.selected = watch.selected.min(answer.list.len() - 1);
    ui.add_space(space::S2);
    let mut chosen = watch.selected;
    let mut enter = false;
    let mut ids = Vec::new();
    let mut focus_to = None;
    for (index, suggestion) in answer.list.iter().enumerate() {
        let selected = index == watch.selected;
        let response = card(ui, env, index, suggestion, answer.basis, selected, outdated);
        ids.push(response.id);
        if response.clicked() {
            chosen = index;
        }
        if response.double_clicked() {
            chosen = index;
            enter = true;
        }
        if response.has_focus() {
            // Up and down move between the cards, not between widgets.
            ui.ctx().memory_mut(|m| {
                m.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        vertical_arrows: true,
                        ..egui::EventFilter::default()
                    },
                );
            });
            let (down, up, confirm) = ui.input(|i| {
                (
                    i.key_pressed(Key::ArrowDown),
                    i.key_pressed(Key::ArrowUp),
                    i.key_pressed(Key::Enter),
                )
            });
            if down && index + 1 < answer.list.len() {
                chosen = index + 1;
                focus_to = Some(chosen);
            }
            if up && index > 0 {
                chosen = index - 1;
                focus_to = Some(chosen);
            }
            if confirm {
                // Enter confirms the card that has the focus, not the one chosen before.
                chosen = index;
                enter = true;
            }
        }
        ui.add_space(space::S1);
    }
    watch.selected = chosen;
    if let Some(id) = focus_to.and_then(|i| ids.get(i)) {
        ui.memory_mut(|m| m.request_focus(*id));
    }
    enter
}

/// One card of the list; returns its response (click chooses, double click takes over).
fn card(
    ui: &mut Ui,
    env: &Env<'_>,
    index: usize,
    suggestion: &Suggestion,
    basis: CostBasis,
    selected: bool,
    outdated: bool,
) -> egui::Response {
    let texts = env.texts;
    let figures = &suggestion.figures;
    let percent = format!("{:.0}", figures.utilization * 100.0);
    let forms = figures.forms.to_string();
    let index_text = suggestion.index.to_string();
    let reason = reason_text(env, suggestion);
    let title = title(env, suggestion);
    let number = (index + 1).to_string();
    let name = texts.fmt(
        "suggestion-card-name",
        &[
            ("number", &number),
            ("title", &title),
            ("utilization", &percent),
            ("forms", &forms),
            ("index", &index_text),
            ("reason", &reason),
        ],
    );
    let (fill, stroke) = if selected {
        (env.t.surface_3, Stroke::new(2.0, env.t.accent))
    } else {
        (env.t.surface_2, Stroke::new(1.0, env.t.border_strong))
    };
    let fade = |color: Color32| {
        if outdated {
            color.gamma_multiply(0.5)
        } else {
            color
        }
    };
    let inner = Frame::new()
        .fill(fade(fill))
        .stroke(stroke)
        .corner_radius(CornerRadius::same(radius::CARD))
        .inner_margin(Margin::same(space::S2 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(&title)
                    .size(size::MD)
                    .strong()
                    .color(fade(env.t.text_primary)),
            );
            ui.horizontal_wrapped(|ui| {
                figure(
                    ui,
                    env,
                    "suggestion-figure-utilization",
                    &format!("{percent} %"),
                    outdated,
                );
                figure(ui, env, "suggestion-figure-forms", &forms, outdated);
                figure(ui, env, "suggestion-figure-index", &index_text, outdated);
            });
            if basis == CostBasis::Points {
                ui.colored_label(
                    fade(env.t.text_secondary),
                    texts.get("suggestion-cost-unknown"),
                );
            }
            ui.colored_label(fade(env.t.text_secondary), reason);
            if selected {
                details(ui, env, suggestion, basis);
            }
        });
    // The card gets an id of its own: the frame's response was allocated as hover-only and
    // egui would not offer such an id to the Tab order.
    let id = ui.scope_id().with(("suggestion-card", index));
    let response = ui.interact(inner.response.rect, id, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, &name));
    response
}

fn figure(ui: &mut Ui, env: &Env<'_>, key: &str, value: &str, outdated: bool) {
    let color = if outdated {
        env.t.text_secondary
    } else {
        env.t.text_primary
    };
    ui.label(RichText::new(format!("{} {value}", env.texts.get(key))).color(color));
}

/// The figures that come after the three main ones; shown for the chosen card.
fn details(ui: &mut Ui, env: &Env<'_>, suggestion: &Suggestion, basis: CostBasis) {
    let f = &suggestion.figures;
    let texts = env.texts;
    let plates = if f.plates_estimated {
        texts.fmt(
            "suggestion-plates-estimated",
            &[("count", &f.plates.to_string())],
        )
    } else {
        f.plates.to_string()
    };
    let mut lines: Vec<(&str, String)> = vec![
        ("suggestion-figure-sheets", f.sheets.to_string()),
        ("suggestion-figure-paper", f.paper.to_string()),
        ("suggestion-figure-area", format!("{:.2} m²", f.paper_area)),
        ("suggestion-figure-plates", plates),
        ("suggestion-figure-impressions", f.impressions.to_string()),
        ("suggestion-figure-folded", f.folded_sheets.to_string()),
        ("suggestion-figure-cuts", f.cuts.to_string()),
        ("suggestion-figure-blanks", f.blank_pages.to_string()),
    ];
    if basis == CostBasis::Money
        && let Some(cost) = suggestion.cost
    {
        lines.push(("suggestion-figure-cost", format!("{cost:.2}")));
    }
    ui.add_space(space::S1);
    egui::Grid::new(("suggestion-details", suggestion.layout.id.0))
        .num_columns(2)
        .show(ui, |ui| {
            for (key, value) in lines {
                ui.colored_label(env.t.text_secondary, texts.get(key));
                ui.label(value);
                ui.end_row();
            }
        });
}

/// "Signature, sheetwise, 64 × 90 cm": what tells the cards apart at a glance.
fn title(env: &Env<'_>, suggestion: &Suggestion) -> String {
    let layout = &suggestion.layout;
    let kind = env.texts.get(LayoutKind::of(&layout.generator).name_key());
    let style = env.texts.get(match layout.sheet.work_style {
        WorkStyle::Simplex => "suggestion-style-simplex",
        WorkStyle::WorkAndBack => "suggestion-style-work-and-back",
        WorkStyle::WorkAndTurn => "suggestion-style-work-and-turn",
        WorkStyle::WorkAndTumble => "suggestion-style-work-and-tumble",
        WorkStyle::Perfecting => "suggestion-style-perfecting",
        WorkStyle::WorkAndTwist => "suggestion-style-work-and-twist",
    });
    let mut parts = vec![kind, style];
    if let SheetSizeSpec::Fixed { size } = layout.sheet.sheet_size {
        parts.push(frame::size_text(env, size.w.to_pt(), size.h.to_pt()));
    }
    parts.join(", ")
}

fn reason_text(env: &Env<'_>, suggestion: &Suggestion) -> String {
    env.texts.suggest_reason(&suggestion.reason)
}
