// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Tasks" (`docs/specs/ui/shell.md` 9.1): one row per background task with its kind,
//! its document, the step, the progress and "Cancel"; finished tasks show their result (the files
//! with "Open" and "Show in folder", the failure with "Try again", or "Cancelled"). Running tasks
//! come first, then the finished ones, the newest first.

use egui::{Frame, Key, Margin, Role, Sense, Stroke, Ui, WidgetInfo};
use spork_session::{RpcError, TaskId, TaskSpec};

use super::PanelId;
use crate::design::semibold_font;
use crate::design::tokens::{radius, size, space};
use crate::session::{Task, TaskStatus};
use crate::shell::chrome::{Env, Out, claim_key, error_text, task_kind_key};

/// The id of the panel.
pub const ID: &str = "tasks";

/// Files listed under a finished task; the rest is counted.
const FILES_SHOWN: usize = 3;

/// What a task is in one word, to see when something changed.
fn phase(task: &Task) -> u8 {
    match task.status {
        TaskStatus::Running => 0,
        TaskStatus::Done { .. } => 1,
        TaskStatus::Failed(_) => 2,
        TaskStatus::Cancelled => 3,
    }
}

/// The announcement for screen readers: given once for the start, the end and a failure of a
/// task. The panel keeps what it announced last and says the next thing that differs.
fn announcement(ui: &mut Ui, env: &Env<'_>) -> Option<String> {
    let id = egui::Id::unique("tasks-announced");
    let now: Vec<(TaskId, u8)> = env
        .state
        .tasks
        .ordered()
        .iter()
        .map(|t| (t.id, phase(t)))
        .collect();
    let (before, text): (Vec<(TaskId, u8)>, Option<String>) = ui
        .data(|d| d.get_temp(id))
        .unwrap_or_else(|| (now.clone(), None));
    let text = now
        .iter()
        .find(|item| !before.contains(item))
        .and_then(|(task, phase)| {
            let task = env.state.tasks.get(*task)?;
            let kind = env.texts.get(&task_kind_key(env.texts, &task.kind));
            Some(match phase {
                0 => env.texts.fmt("ui-task-started", &[("kind", &kind)]),
                1 => env.texts.fmt("ui-task-finished", &[("kind", &kind)]),
                2 => env.texts.get("ui-task-failed"),
                _ => env.texts.get("ui-task-cancelled"),
            })
        })
        .or(text);
    ui.data_mut(|d| d.insert_temp(id, (now, text.clone())));
    text
}

/// Draws the panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let t = env.t;
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(env.texts.get(&PanelId::Tasks.title_key()))
                .font(semibold_font(size::LG))
                .color(t.text_primary),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let finished = env
                .state
                .tasks
                .ordered()
                .iter()
                .any(|task| !task.is_running());
            if ui
                .add_enabled(finished, egui::Button::new(env.texts.get("ui-tasks-clear")))
                .clicked()
            {
                out.push(Out::ClearTasks);
            }
        });
    });
    if let Some(text) = announcement(ui, env) {
        let label = ui.label(
            egui::RichText::new(text)
                .color(t.text_secondary)
                .size(size::SM),
        );
        ui.ctx().accesskit_node_builder(label.id, |node| {
            node.set_live(egui::accesskit::Live::Polite);
        });
    }
    ui.separator();
    let tasks = env.state.tasks.ordered();
    if tasks.is_empty() {
        ui.colored_label(t.text_secondary, env.texts.get("ui-tasks-empty"));
        return;
    }
    let selected_id = egui::Id::unique("tasks-selected");
    let mut selected: Option<TaskId> = ui.data(|d| d.get_temp(selected_id));
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = space::S2;
            for task in tasks {
                row(ui, env, task, &mut selected, out);
            }
        });
    ui.data_mut(|d| {
        if let Some(id) = selected {
            d.insert_temp(selected_id, id);
        } else {
            d.remove::<TaskId>(selected_id);
        }
    });
}

fn row(ui: &mut Ui, env: &Env<'_>, task: &Task, selected: &mut Option<TaskId>, out: &mut Vec<Out>) {
    let t = env.t;
    let kind = env.texts.get(&task_kind_key(env.texts, &task.kind));
    let doc_name = task
        .doc
        .map(|d| env.name_of(d))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| env.texts.get("ui-task-no-document"));
    let is_selected = *selected == Some(task.id);
    let frame = Frame::new()
        .fill(if is_selected {
            t.surface_3
        } else {
            t.surface_2
        })
        .stroke(Stroke::new(
            1.0,
            if is_selected { t.accent } else { t.border },
        ))
        .corner_radius(radius::CARD)
        .inner_margin(Margin::same(space::S2 as i8));
    // The row senses clicks as a whole, but is registered before its buttons, so these keep
    // their own clicks (`ui.interact` after the content would lie on top of them).
    let scope = ui.scope_builder(
        egui::UiBuilder::new()
            .id_salt(("task", task.id.0))
            .sense(Sense::click()),
        |ui| {
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(&kind)
                            .font(semibold_font(size::MD))
                            .color(t.text_primary),
                    );
                    ui.label(egui::RichText::new(&doc_name).color(t.text_secondary));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if task.is_running() {
                            let cancel = env.texts.get("ui-task-cancel");
                            if ui.button(&cancel).clicked() {
                                out.push(Out::Cancel(task.id));
                            }
                        }
                    });
                });
                match &task.status {
                    TaskStatus::Running => running(ui, env, task),
                    TaskStatus::Done { files, .. } => done(ui, env, task.id, files, out),
                    TaskStatus::Failed(error) => {
                        lacking(ui, env, task, error, out);
                        ui.horizontal(|ui| {
                            ui.colored_label(t.danger, env.texts.get("ui-task-failed"));
                            ui.label(error_text(env.texts, error));
                            if task.spec.is_some()
                                && ui.button(env.texts.get("ui-task-retry")).clicked()
                            {
                                out.push(Out::Retry(task.id));
                            }
                        });
                    }
                    TaskStatus::Cancelled => {
                        ui.colored_label(t.text_secondary, env.texts.get("ui-task-cancelled"));
                    }
                }
            })
        },
    );
    let response = scope.response;
    let name = format!("{kind}, {doc_name}");
    response.widget_info(|| WidgetInfo::selected(Role::ListItem, true, is_selected, &name));
    if response.clicked() {
        *selected = Some(task.id);
    }
    // Del cancels the selected task while it runs. The panel claims the key, so the shortcut of
    // the keymap (`edit.delete`) does not take it away first.
    if is_selected && task.is_running() && (response.has_focus() || response.hovered()) {
        claim_key(ui.ctx(), Key::Delete);
        if ui.input(|i| i.key_pressed(Key::Delete)) {
            out.push(Out::Cancel(task.id));
        }
    }
}

/// The files a package lacks, and packing without them. The button comes first: the list of
/// files may be long.
fn lacking(ui: &mut Ui, env: &Env<'_>, task: &Task, error: &RpcError, out: &mut Vec<Out>) {
    let Some(missing) = &error.missing else {
        return;
    };
    if let Some(TaskSpec::Pack { doc, file, .. }) = &task.spec
        && ui
            .button(env.texts.get("ui-pack-without-missing"))
            .clicked()
    {
        out.push(Out::Task(Box::new(TaskSpec::Pack {
            doc: *doc,
            file: file.clone(),
            allow_missing: true,
        })));
    }
    for file in &missing.0 {
        ui.label(egui::RichText::new(file).color(env.t.text_secondary));
    }
}

fn running(ui: &mut Ui, env: &Env<'_>, task: &Task) {
    let step = if task.step.is_empty() {
        String::new()
    } else {
        env.texts.get(&task.step)
    };
    ui.horizontal(|ui| {
        match task.fraction() {
            Some(f) => {
                ui.add(
                    egui::ProgressBar::new(f)
                        .desired_width(180.0)
                        .show_percentage(),
                );
            }
            None => {
                ui.add(egui::Spinner::new());
            }
        }
        ui.label(egui::RichText::new(step).color(env.t.text_secondary));
    });
}

fn done(ui: &mut Ui, env: &Env<'_>, task: TaskId, files: &[String], out: &mut Vec<Out>) {
    ui.colored_label(env.t.success, env.texts.get("ui-task-done"));
    if files.is_empty() {
        return;
    }
    let count = files.len().to_string();
    ui.label(
        egui::RichText::new(env.texts.fmt("ui-task-files", &[("count", &count)]))
            .color(env.t.text_secondary),
    );
    // A long list starts compact; the button below shows every file.
    let key = egui::Id::unique(("task-files", task.0));
    let all = files.len() <= FILES_SHOWN || ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    let shown = if all { files.len() } else { FILES_SHOWN };
    for file in files.iter().take(shown) {
        ui.horizontal(|ui| {
            let name = std::path::Path::new(file)
                .file_name()
                .map_or_else(|| file.clone(), |n| n.to_string_lossy().into_owned());
            ui.label(name);
            if ui.small_button(env.texts.get("ui-task-open")).clicked() {
                out.push(Out::Open(file.clone()));
            }
            if ui
                .small_button(env.texts.get("ui-task-show-folder"))
                .clicked()
            {
                out.push(Out::Reveal(file.clone()));
            }
        });
    }
    if files.len() > FILES_SHOWN {
        let label = if all {
            env.texts.get("ui-task-files-fewer")
        } else {
            env.texts.fmt("ui-task-files-all", &[("count", &count)])
        };
        if ui.small_button(label).clicked() {
            ui.data_mut(|d| d.insert_temp(key, !all));
        }
    }
}
