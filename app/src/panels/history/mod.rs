// SPDX-License-Identifier: GPL-3.0-or-later

//! The Verlauf panel (`docs/specs/ui/panels-core.md` 9): the steps of the document in order, the
//! opened job first. A click goes to the step (`goto_history`); below the newest step stand the
//! values of that step, which can be changed after the fact (`replace_last`).
//!
//! The values come from the registry command that was run last, when the newest step is its
//! (9.4, rule 1: the parameters of the command), else from the commands of the step (rule 2:
//! one field for every value that has a field; the others show their text).

pub mod model;

use egui::{Align, Align2, FontId, Id, Key, Modifiers, Role, Sense, Ui, WidgetInfo, pos2, vec2};
use serde_json::json;
use spork_session::{DocId, HistoryItem, Label, Request, Slice, SliceData};

use self::model::{Entry, Field, Item, Kind, State, Value};
use super::frame;
use crate::commands::dispatch::{self, LastStep};
use crate::commands::invocation::Invocation;
use crate::commands::registry::{self, ParamKind};
use crate::design::icons;
use crate::design::tokens::space;
use crate::inspector::fields::choice::Switch;
use crate::inspector::fields::number::{self as num, DragPhase, NumberField, NumberKind};
use crate::inspector::fields::row::{Ctx as FieldCtx, Row};
use crate::inspector::fields::text::{TextEvent, TextField, TextKind};
use crate::shell::chrome::{Env, Out, claim_key};
use crate::texts::Texts;

/// Height of a row.
const ROW_H: f32 = 24.0;

/// What the panel keeps between frames, for each document.
#[derive(Clone, Debug, Default)]
struct Local {
    /// The position of the row that has the keyboard.
    current: usize,
    /// The focus goes to `current` as soon as its row is drawn.
    focus: bool,
    /// The row at the cursor and the length the list was scrolled to last: a change scrolls to
    /// the row at the cursor.
    seen: Option<(usize, usize)>,
}

fn local_id(doc: DocId) -> Id {
    Id::unique(("history-local", doc.0))
}

fn row_id(doc: DocId, position: usize) -> Id {
    Id::unique(("history-row", doc.0, position))
}

/// The command `edit.last_step_values` asks the panel to put the keyboard on its first field.
fn focus_flag() -> Id {
    Id::unique("history-focus-values")
}

/// Asks the panel to put the keyboard on the first value of the last step the next time it is
/// drawn (`edit.last_step_values`).
pub fn focus_values(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(focus_flag(), true));
}

/// A short note in the middle of the panel.
fn note(ui: &mut Ui, env: &Env<'_>, key: &str) {
    ui.add_space(space::S3);
    ui.vertical_centered(|ui| {
        ui.colored_label(env.t.text_secondary, env.texts.get(key));
    });
}

/// The words of a step.
fn text_of(texts: &Texts, label: Option<&Label>) -> String {
    let Some(label) = label else {
        return texts.get("history-open");
    };
    let args: Vec<(&str, &str)> = label
        .args
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    texts.fmt(&label.key, &args)
}

/// What a screen reader says of a row: "Step 5 of 9: Changed gutter, current".
fn name_of(texts: &Texts, entry: &Entry<'_>, total: usize) -> String {
    let mut name = texts.fmt(
        "panel-history-name",
        &[
            ("number", &(entry.position + 1).to_string()),
            ("total", &total.to_string()),
            ("text", &text_of(texts, entry.label)),
        ],
    );
    match entry.state {
        State::Current => {
            name.push_str(", ");
            name.push_str(&texts.get("panel-history-state-current"));
        }
        State::Undone => {
            name.push_str(", ");
            name.push_str(&texts.get("panel-history-state-undone"));
        }
        State::Done => {}
    }
    name
}

/// The panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let Some(doc) = env.active else {
        return;
    };
    let ctx = ui.ctx().clone();
    frame::want(&ctx, doc, [Slice::History]);
    let Some(store) = env.state.store_of(doc) else {
        note(ui, env, "panel-history-loading");
        return;
    };
    let Some(entry) = store.get(&Slice::History) else {
        note(ui, env, "panel-history-loading");
        return;
    };
    let Some(SliceData::History {
        items,
        cursor,
        dropped,
    }) = entry.data.as_ref()
    else {
        note(ui, env, "panel-history-loading");
        return;
    };
    // The values are the ones of the newest step only while the list is the current one.
    let fresh = entry.valid_at >= store.highest_revision();
    let revision = store.highest_revision();
    let entries = model::entries(items, *cursor);
    let locked = env.facts.tx_open || !frame::writable(env);
    let id = local_id(doc);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    let focus_values = ctx.data_mut(|d| d.remove_temp::<bool>(focus_flag())) == Some(true);

    let list = ui.interact(ui.max_rect(), id.with("list"), Sense::hover());
    list.widget_info(|| {
        WidgetInfo::labeled(Role::ListBox, true, env.texts.get("panel-history-list"))
    });
    let mut goto: Option<usize> = None;
    keys(ui, doc, &entries, &mut local, &mut goto);
    let scroll_to = local.seen != Some((*cursor, items.len()));
    egui::ScrollArea::vertical()
        .id_salt(("history-scroll", doc.0))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if *dropped > 0 {
                dropped_note(ui, env, *dropped, out);
            }
            for entry in &entries {
                if let Some(position) = row(
                    ui,
                    env,
                    doc,
                    entry,
                    entries.len(),
                    locked,
                    scroll_to,
                    &mut local,
                ) {
                    goto = Some(position);
                }
            }
            if *cursor == items.len()
                && let Some(last) = items.last()
            {
                values(
                    ui,
                    env,
                    doc,
                    last,
                    Mode {
                        read_only: locked || !fresh,
                        fresh,
                    },
                    revision,
                    focus_values,
                    out,
                );
            }
        });
    local.seen = Some((*cursor, items.len()));
    if let Some(position) = goto
        && !locked
    {
        out.push(Out::Request(Box::new(Request::GotoHistory {
            doc,
            position,
        })));
    }
    ctx.data_mut(|d| d.insert_temp(id, local));
}

/// "3 older steps dropped" with the way to the setting.
fn dropped_note(ui: &mut Ui, env: &Env<'_>, count: usize, out: &mut Vec<Out>) {
    ui.add_space(space::S1);
    ui.colored_label(
        env.t.text_secondary,
        env.texts
            .fmt("panel-history-dropped", &[("count", &count.to_string())]),
    );
    if ui
        .link(env.texts.get("panel-history-dropped-link"))
        .clicked()
    {
        out.push(Out::Settings("history"));
    }
    ui.add_space(space::S1);
}

/// The keys of the list: the arrows move between the rows, `Enter` and `Space` go to the row.
fn keys(ui: &Ui, doc: DocId, entries: &[Entry<'_>], local: &mut Local, goto: &mut Option<usize>) {
    let ctx = ui.ctx();
    let Some(at) = entries
        .iter()
        .position(|e| ctx.memory(|m| m.has_focus(row_id(doc, e.position))))
    else {
        return;
    };
    for key in [
        Key::ArrowUp,
        Key::ArrowDown,
        Key::Home,
        Key::End,
        Key::Enter,
        Key::Space,
    ] {
        claim_key(ctx, key);
    }
    let pressed = |key: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    let last = entries.len() - 1;
    let go = if pressed(Key::ArrowDown) {
        Some((at + 1).min(last))
    } else if pressed(Key::ArrowUp) {
        Some(at.saturating_sub(1))
    } else if pressed(Key::Home) {
        Some(0)
    } else if pressed(Key::End) {
        Some(last)
    } else {
        None
    };
    if let Some(go) = go {
        local.current = entries[go].position;
        local.focus = true;
    }
    if pressed(Key::Enter) || pressed(Key::Space) {
        *goto = Some(entries[at].position);
    }
}

/// One row: the symbol of the step and its words. Returns the position when it was clicked.
#[allow(clippy::too_many_arguments)]
fn row(
    ui: &mut Ui,
    env: &Env<'_>,
    doc: DocId,
    entry: &Entry<'_>,
    total: usize,
    locked: bool,
    scroll_to: bool,
    local: &mut Local,
) -> Option<usize> {
    let t = env.t;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
    let id = row_id(doc, entry.position);
    let response = ui.interact(rect, id, Sense::click());
    let name = name_of(env.texts, entry, total);
    response.widget_info(|| WidgetInfo::labeled(Role::ListBoxOption, !locked, &name));
    ui.ctx()
        .accesskit_node_builder(id, |node| node.set_selected(entry.state == State::Current));
    if local.focus && local.current == entry.position {
        response.request_focus();
        local.focus = false;
    }
    if response.has_focus() {
        local.current = entry.position;
        // The arrows move between rows, not between widgets.
        ui.ctx().memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    vertical_arrows: true,
                    ..egui::EventFilter::default()
                },
            );
        });
    }
    if scroll_to && entry.state == State::Current {
        response.scroll_to_me(Some(Align::Center));
    }
    let painter = ui.painter();
    if entry.state == State::Current {
        painter.rect_filled(rect, 2.0, t.accent.gamma_multiply(0.22));
    } else if response.hovered() && !locked {
        painter.rect_filled(rect, 2.0, t.text_secondary.gamma_multiply(0.1));
    }
    if response.has_focus() {
        painter.rect_stroke(
            rect,
            2.0,
            egui::Stroke::new(1.5, t.accent),
            egui::StrokeKind::Inside,
        );
    }
    // A step after the cursor is pale: it was undone and can be redone.
    let tone = match entry.state {
        State::Undone => 0.5,
        State::Done | State::Current => 1.0,
    };
    let icon =
        egui::Rect::from_center_size(pos2(rect.min.x + 14.0, rect.center().y), vec2(14.0, 14.0));
    icons::paint(
        painter,
        icon,
        model::icon(entry.label),
        t.text_secondary.gamma_multiply(tone),
    );
    painter.with_clip_rect(rect).text(
        pos2(rect.min.x + 28.0, rect.center().y),
        Align2::LEFT_CENTER,
        text_of(env.texts, entry.label),
        FontId::proportional(13.0),
        t.text_primary.gamma_multiply(tone),
    );
    let response = if locked {
        response.on_hover_text(env.texts.get("panel-history-locked"))
    } else {
        response
    };
    response.clicked().then_some(entry.position)
}

/// How the values of the newest step are shown.
#[derive(Clone, Copy, Debug)]
struct Mode {
    /// The values cannot be changed (a transaction is open, the job is read-only, the list is
    /// older than the job).
    read_only: bool,
    /// The list is the one of the current revision.
    fresh: bool,
}

/// The values of the newest step.
#[allow(clippy::too_many_arguments)]
fn values(
    ui: &mut Ui,
    env: &Env<'_>,
    doc: DocId,
    last: &HistoryItem,
    mode: Mode,
    revision: u64,
    focus: bool,
    out: &mut Vec<Out>,
) {
    let read_only = mode.read_only;
    ui.add_space(space::S3);
    ui.separator();
    ui.label(egui::RichText::new(env.texts.get("panel-history-values")).strong());
    let fcx = FieldCtx::new(env.texts);
    let mut focus = focus;
    // Rule 1: the command of the registry that made the step shows its parameters. While the
    // list is older than the job (a change of the values is on its way) the command stays.
    if let Some(step) = env
        .last_step
        .filter(|s| s.commands == last.commands || !mode.fresh)
        && let Some(spec) = registry::get(&step.call.id)
        && !spec.params.is_empty()
    {
        for param in spec.params {
            let ParamKind::Number {
                min,
                max,
                default,
                unit,
            } = param.kind;
            let value = step.call.num_arg(param.name).unwrap_or(default);
            let kind = if unit == "%" {
                NumberKind::Percent {
                    range: Some((min, max)),
                }
            } else {
                NumberKind::Number {
                    decimals: 2,
                    range: Some((min, max)),
                }
            };
            let salt = ("history-param", doc.0, step.call.id.clone(), param.name);
            take_focus(ui, &salt, &mut focus);
            let label = env.texts.get(param.label);
            let event = NumberField::new(salt, kind, Some(num::Value::Number(value)))
                .read_only(read_only)
                .show(
                    ui,
                    &fcx,
                    &Row {
                        label: &label,
                        ..Row::default()
                    },
                );
            if let Some(num::Value::Number(new)) = event.and_then(committed) {
                send_param(doc, step, param.name, new, revision, out);
            }
        }
        return;
    }
    // Rule 2: a field for every value of the commands that has one.
    for item in model::items(&last.commands) {
        match item {
            Item::Info(label) => {
                ui.colored_label(env.t.text_secondary, text_of(env.texts, Some(&label)));
            }
            Item::Field(field) => {
                let salt = ("history-field", doc.0, field.key, field.label);
                take_focus(ui, &salt, &mut focus);
                if let Some(new) = draw(ui, env, &fcx, doc, &field, read_only)
                    && let Some(commands) = model::change(&last.commands, &field, &new)
                {
                    out.push(Out::Request(Box::new(Request::ReplaceLast {
                        doc,
                        commands,
                        label: None,
                        if_revision: Some(revision),
                    })));
                }
            }
        }
    }
}

/// The first field takes the keyboard when it was asked for.
fn take_focus(ui: &Ui, salt: &(impl std::hash::Hash + std::fmt::Debug), focus: &mut bool) {
    if std::mem::take(focus) {
        let id = ui.make_persistent_id(Id::unique(salt)).with("edit");
        ui.memory_mut(|m| m.request_focus(id));
    }
}

/// What a confirmed input of a number field is.
fn committed(event: num::Event) -> Option<num::Value> {
    match event {
        num::Event::Commit(value)
        | num::Event::Step { value, .. }
        | num::Event::Drag {
            phase: DragPhase::End,
            value,
        } => Some(value),
        num::Event::Drag { .. } => None,
    }
}

/// The new call of the command with `name` set to `value`: the step is made again from it.
fn send_param(
    doc: DocId,
    step: &LastStep,
    name: &str,
    value: f64,
    revision: u64,
    out: &mut Vec<Out>,
) {
    let mut args = step
        .call
        .args
        .clone()
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| json!({}));
    args[name] = json!(value);
    let call = Invocation::with(&step.call.id, args);
    let Some(commands) = dispatch::step_commands(&call, &step.selection) else {
        return;
    };
    out.push(Out::Request(Box::new(Request::ReplaceLast {
        doc,
        commands: commands.clone(),
        label: None,
        if_revision: Some(revision),
    })));
    out.push(Out::Remember(
        doc,
        Box::new(LastStep {
            call,
            selection: step.selection.clone(),
            commands,
        }),
    ));
}

/// Draws a field; returns the value the user confirmed.
fn draw(
    ui: &mut Ui,
    env: &Env<'_>,
    fcx: &FieldCtx<'_>,
    doc: DocId,
    field: &Field,
    read_only: bool,
) -> Option<Value> {
    let label = env.texts.get(field.label);
    let row = Row {
        label: &label,
        ..Row::default()
    };
    let salt = ("history-field", doc.0, field.key, field.label);
    let mut number = |kind: NumberKind, value: Option<num::Value>| {
        NumberField::new(salt, kind, value)
            .read_only(read_only)
            .show(ui, fcx, &row)
            .and_then(committed)
    };
    match (field.kind, &field.value) {
        (Kind::Length, value) => {
            let unit = frame::display_unit(&env.state.settings);
            let shown = match value {
                Some(Value::Length(l)) => Some(num::Value::Length(*l)),
                _ => None,
            };
            match number(NumberKind::Length(unit), shown)? {
                num::Value::Length(l) => Some(Value::Length(l)),
                num::Value::Number(_) => None,
            }
        }
        (Kind::Percent, value) => {
            let shown = number_of(value.as_ref());
            match number(
                NumberKind::Percent {
                    range: Some((1.0, 1000.0)),
                },
                shown,
            )? {
                num::Value::Number(n) => Some(Value::Number(n)),
                num::Value::Length(_) => None,
            }
        }
        (Kind::Angle, value) => {
            let shown = number_of(value.as_ref());
            match number(
                NumberKind::Number {
                    decimals: 1,
                    range: None,
                },
                shown,
            )? {
                num::Value::Number(n) => Some(Value::Number(n)),
                num::Value::Length(_) => None,
            }
        }
        (Kind::Position, value) => {
            let shown = number_of(value.as_ref());
            match number(NumberKind::integer(1.0, f64::from(u32::MAX)), shown)? {
                num::Value::Number(n) => Some(Value::Number(n)),
                num::Value::Length(_) => None,
            }
        }
        (Kind::Text, value) => {
            let text = match value {
                Some(Value::Text(t)) => Some(t.as_str()),
                _ => None,
            };
            TextField::new(salt, TextKind::Plain, text)
                .read_only(read_only)
                .show(ui, fcx, &row)
                .map(|TextEvent::Commit(t)| Value::Text(t))
        }
        (Kind::Switch, value) => {
            let on = match value {
                Some(Value::Switch(on)) => Some(*on),
                _ => None,
            };
            Switch::new(salt, on)
                .read_only(read_only)
                .show(ui, fcx, &row)
                .map(Value::Switch)
        }
    }
}

fn number_of(value: Option<&Value>) -> Option<num::Value> {
    match value {
        Some(Value::Number(n)) => Some(num::Value::Number(*n)),
        _ => None,
    }
}
