// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Layout suggestions" (`docs/specs/ui/panels-core.md` 10): up to three valid layouts
//! of the auto-planning for a part, with the figures that tell them apart and the reason each is
//! shown. The panel starts the task `suggest` when it is opened and again, after a short pause,
//! when what it depends on changes; cards of an outdated answer are shown pale.
//!
//! The inputs (part, presses, paper, sheet formats, work styles and the expert ones) narrow the
//! request; untouched, it carries the default press and paper of the settings. Each card shows
//! the first sheet of its suggestion as the session lays it out (`preview_suggestion`).

pub mod inputs;
pub mod model;

use egui::{
    Color32, CornerRadius, Frame, Id, Key, Margin, Pos2, Rect, RichText, Role, Sense, Stroke, Ui,
    Vec2, WidgetInfo,
};
use spork_model::common::Count;
use spork_model::imposed::ImposedSheet;
use spork_model::layout::{Generator, SheetSizeSpec};
use spork_model::suggest::{CostBasis, SuggestStatus, Suggestion, Suggestions};
use spork_model::{LayoutId, PartId};
use spork_session::defaults::LayoutKind;
use spork_session::{DocId, Slice};

use self::model::{Inputs, Seen, Todo, Watch};
use super::frame;
use crate::design::tokens::{radius, size, space};
use crate::session::SuggestionPreview;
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

pub(crate) fn inputs_id(doc: DocId) -> Id {
    Id::unique(("suggestions-inputs", doc.0))
}

/// Draws the panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    egui::ScrollArea::vertical()
        .id_salt("suggestions-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| show_for(ui, env, out, None, false));
}

/// Draws the panel for `part`; without one, for the part of the selection, else the first part.
///
/// `apply` takes the chosen card over as the button "Apply" does (the quick start's `Ctrl+Enter`).
pub fn show_for(
    ui: &mut Ui,
    env: &Env<'_>,
    out: &mut Vec<Out>,
    part: Option<PartId>,
    apply: bool,
) -> Outcome {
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
    let parts = model::parts(store);
    let mut inputs: Inputs = ui.data(|d| d.get_temp(inputs_id(doc))).unwrap_or_default();
    // A part chosen in the inputs wins while the job still has it.
    let chosen = inputs
        .part
        .filter(|p| parts.iter().any(|(known, _)| known == p));
    let Some(part) = chosen
        .or(part)
        .or_else(|| model::part_of(store, &selection))
    else {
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
    let narrow = inputs.resolve(&env.state.settings);
    inputs::show(
        ui,
        env,
        out,
        inputs_id(doc),
        &mut inputs,
        &parts,
        part,
        &narrow,
    );
    ui.data_mut(|d| d.insert_temp(inputs_id(doc), inputs.clone()));
    ui.add_space(space::S1);
    let key = model::Key::of(
        part,
        revision,
        env.state.library_generation,
        &env.state.settings,
        &inputs,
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
            let enter = answer_view(ui, env, out, doc, answer, &mut watch, outdated);
            if can_apply
                && (take || enter || apply)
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
    out: &mut Vec<Out>,
    doc: DocId,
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
        let preview = match env
            .state
            .suggestion_previews
            .get(&(doc, suggestion.layout.id, index))
        {
            Some(SuggestionPreview::Sheet(sheet)) => Some(sheet.as_ref()),
            Some(_) => None,
            None => {
                if !outdated {
                    out.push(Out::PreviewSuggestion {
                        doc,
                        index,
                        suggestion: Box::new(suggestion.clone()),
                    });
                }
                None
            }
        };
        let response = card(
            ui,
            env,
            index,
            suggestion,
            preview,
            answer.basis,
            selected,
            outdated,
        );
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
#[allow(clippy::too_many_arguments)]
fn card(
    ui: &mut Ui,
    env: &Env<'_>,
    index: usize,
    suggestion: &Suggestion,
    preview: Option<&ImposedSheet>,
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
    let title = title(env, suggestion, preview);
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
            ui.horizontal(|ui| {
                sheet_picture(ui, env, suggestion, preview, Vec2::splat(MINI), outdated);
                ui.vertical(|ui| {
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
                });
            });
            if selected {
                // The chosen card shows its sheet larger (spec 10.4).
                let edge = ui.available_width().min(LARGE);
                ui.add_space(space::S1);
                sheet_picture(ui, env, suggestion, preview, Vec2::splat(edge), outdated);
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

/// The edge of the picture on a card, in points of the screen.
const MINI: f32 = 56.0;
/// The largest edge of the picture of the chosen card.
const LARGE: f32 = 220.0;

/// How many pages (a signature) or ups (anything else) one sheet carries: from the sheet the
/// session laid out, else from the grid of the generator when it is fixed.
#[must_use]
pub fn per_sheet(suggestion: &Suggestion, preview: Option<&ImposedSheet>) -> Option<(bool, u32)> {
    let pages = matches!(suggestion.layout.generator, Generator::Signature { .. });
    if let Some(sheet) = preview {
        let count = if pages {
            sheet.front.placements.len() + sheet.back.as_ref().map_or(0, |b| b.placements.len())
        } else {
            sheet.yield_per_sheet as usize
        };
        return u32::try_from(count)
            .ok()
            .filter(|c| *c > 0)
            .map(|c| (pages, c));
    }
    grid(&suggestion.layout.generator)
        .filter(|_| !pages)
        .map(|(rows, cols)| (false, rows * cols))
}

/// The rows and columns of a generator whose grid is fixed.
fn grid(generator: &Generator) -> Option<(u32, u32)> {
    match generator {
        Generator::StepRepeat {
            rows: Count::Fixed(rows),
            cols: Count::Fixed(cols),
            ..
        } => Some((*rows, *cols)),
        Generator::CutStack { rows, cols, .. } | Generator::NUpSequential { rows, cols, .. } => {
            Some((*rows, *cols))
        }
        _ => None,
    }
}

/// "16 pages, sheetwise, 64 × 90 cm": what tells the cards apart at a glance. Until the sheet
/// is known, the kind of the layout stands where the count goes.
fn title(env: &Env<'_>, suggestion: &Suggestion, preview: Option<&ImposedSheet>) -> String {
    let layout = &suggestion.layout;
    let first = match per_sheet(suggestion, preview) {
        Some((true, count)) => env
            .texts
            .fmt("suggestion-title-pages", &[("count", &count.to_string())]),
        Some((false, count)) => env
            .texts
            .fmt("suggestion-title-ups", &[("count", &count.to_string())]),
        None => env.texts.get(LayoutKind::of(&layout.generator).name_key()),
    };
    let style = env.texts.get(inputs::style_key(layout.sheet.work_style));
    let mut parts = vec![first, style];
    if let SheetSizeSpec::Fixed { size } = layout.sheet.sheet_size {
        parts.push(frame::size_text(env, size.w.to_pt(), size.h.to_pt()));
    }
    parts.join(", ")
}

fn reason_text(env: &Env<'_>, suggestion: &Suggestion) -> String {
    env.texts.suggest_reason(&suggestion.reason)
}

/// The sheet of a suggestion in `bounds`: the paper in its proportion with the slots of the
/// front as the session laid them out; until the session answers, the paper of a fixed sheet
/// size with the grid of the generator.
fn sheet_picture(
    ui: &mut Ui,
    env: &Env<'_>,
    suggestion: &Suggestion,
    preview: Option<&ImposedSheet>,
    bounds: Vec2,
    outdated: bool,
) {
    let (area, _) = ui.allocate_exact_size(bounds, Sense::hover());
    let paper = match preview {
        Some(sheet) => Some((sheet.paper_rect.width(), sheet.paper_rect.height())),
        None => match suggestion.layout.sheet.sheet_size {
            SheetSizeSpec::Fixed { size } => Some((size.w.to_pt(), size.h.to_pt())),
            _ => None,
        },
    };
    let Some((w, h)) = paper.filter(|(w, h)| *w > 0.0 && *h > 0.0) else {
        return;
    };
    let scale = (f64::from(area.width()) / w).min(f64::from(area.height()) / h);
    #[allow(clippy::cast_possible_truncation)]
    let size = Vec2::new((w * scale) as f32, (h * scale) as f32);
    let sheet = Rect::from_center_size(area.center(), size);
    let fade = |c: Color32| if outdated { c.gamma_multiply(0.5) } else { c };
    let painter = ui.painter_at(area);
    painter.rect(
        sheet,
        CornerRadius::ZERO,
        fade(env.t.paper),
        Stroke::new(1.0, fade(env.t.border_strong)),
        egui::StrokeKind::Inside,
    );
    let slot_fill = fade(env.t.accent_fill.gamma_multiply(0.35));
    let slot_stroke = Stroke::new(1.0, fade(env.t.accent));
    if let Some(sheet_data) = preview {
        let origin = sheet_data.paper_rect;
        // Sheet coordinates run upwards; the screen runs down.
        #[allow(clippy::cast_possible_truncation)]
        let to_screen = |x: f64, y: f64| {
            Pos2::new(
                sheet.left() + ((x - origin.x0) * scale) as f32,
                sheet.bottom() - ((y - origin.y0) * scale) as f32,
            )
        };
        for placement in &sheet_data.front.placements {
            let r = placement.trim_rect;
            let rect = Rect::from_two_pos(to_screen(r.x0, r.y0), to_screen(r.x1, r.y1));
            painter.rect(
                rect,
                CornerRadius::ZERO,
                slot_fill,
                slot_stroke,
                egui::StrokeKind::Inside,
            );
        }
    } else if let Some((rows, cols)) = grid(&suggestion.layout.generator) {
        let inner = sheet.shrink(size.min_elem() * 0.08);
        #[allow(clippy::cast_precision_loss)]
        let (cw, ch) = (inner.width() / cols as f32, inner.height() / rows as f32);
        for row in 0..rows {
            for col in 0..cols {
                #[allow(clippy::cast_precision_loss)]
                let min = Pos2::new(
                    inner.left() + cw * col as f32,
                    inner.top() + ch * row as f32,
                );
                let rect = Rect::from_min_size(min, Vec2::new(cw, ch)).shrink(1.0);
                painter.rect(
                    rect,
                    CornerRadius::ZERO,
                    slot_fill,
                    slot_stroke,
                    egui::StrokeKind::Inside,
                );
            }
        }
    }
}
