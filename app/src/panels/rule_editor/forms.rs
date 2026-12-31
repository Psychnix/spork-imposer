// SPDX-License-Identifier: GPL-3.0-or-later

//! The forms of the rule editor for post actions, error actions and the page "Dienst"
//! (`docs/specs/hotfolder.md` 12.2): a list of actions with a form for each kind, and the
//! values of `[service]`.

use std::path::PathBuf;

use egui::{RichText, Ui};
use spork_automation::config::{
    Action, HotfolderConfig, Language, RUN_TIMEOUT_SECONDS, ServiceConfig, WEBHOOK_TIMEOUT_SECONDS,
};

use super::{dir_row, field_findings, text_row};
use crate::automation::rules::{ActionList, Dir, Rules};
use crate::shell::chrome::{Env, Out};
use crate::texts::Texts;

/// The kinds of actions of spec 7.1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ActionKind {
    Copy,
    Move,
    Run,
    Webhook,
    Chain,
}

impl ActionKind {
    /// Every kind, in the order of the spec.
    pub(crate) const ALL: [Self; 5] = [
        Self::Copy,
        Self::Move,
        Self::Run,
        Self::Webhook,
        Self::Chain,
    ];

    /// The kind of an action.
    pub(crate) fn of(action: &Action) -> Self {
        match action {
            Action::Copy { .. } => Self::Copy,
            Action::Move { .. } => Self::Move,
            Action::Run { .. } => Self::Run,
            Action::Webhook { .. } => Self::Webhook,
            Action::Chain { .. } => Self::Chain,
        }
    }

    /// The text key of the kind's name.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Copy => "ui-rules-kind-copy",
            Self::Move => "ui-rules-kind-move",
            Self::Run => "ui-rules-kind-run",
            Self::Webhook => "ui-rules-kind-webhook",
            Self::Chain => "ui-rules-kind-chain",
        }
    }

    /// A new action of this kind with the defaults of the file; the target folder goes over
    /// between copying and moving.
    pub(crate) fn fresh(self, old: Option<&Action>) -> Action {
        let to = match old {
            Some(Action::Copy { to, .. } | Action::Move { to }) => to.clone(),
            _ => PathBuf::new(),
        };
        match self {
            Self::Copy => Action::Copy { to, subdir: None },
            Self::Move => Action::Move { to },
            Self::Run => Action::Run {
                program: PathBuf::new(),
                args: Vec::new(),
                timeout_seconds: RUN_TIMEOUT_SECONDS,
            },
            Self::Webhook => Action::Webhook {
                url: String::new(),
                header: None,
                header_env: None,
                timeout_seconds: WEBHOOK_TIMEOUT_SECONDS,
            },
            Self::Chain => Action::Chain {
                hotfolder: String::new(),
            },
        }
    }
}

/// A change of the order or number of the actions of a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ListEdit {
    /// A new action of this kind at the end.
    Add(ActionKind),
    /// The action at this place goes.
    Remove(usize),
    /// The action at this place moves one up.
    Up(usize),
    /// The action at this place moves one down.
    Down(usize),
}

/// Applies a change to a list of actions; a place outside the list changes nothing.
pub(crate) fn apply(list: &mut Vec<Action>, edit: ListEdit) {
    match edit {
        ListEdit::Add(kind) => list.push(kind.fresh(None)),
        ListEdit::Remove(at) if at < list.len() => {
            list.remove(at);
        }
        ListEdit::Up(at) if at > 0 && at < list.len() => list.swap(at - 1, at),
        ListEdit::Down(at) if at + 1 < list.len() => list.swap(at, at + 1),
        ListEdit::Remove(_) | ListEdit::Up(_) | ListEdit::Down(_) => {}
    }
}

/// A text field that may stay empty: empty means the value is not in the file.
pub(crate) fn optional(text: String) -> Option<String> {
    (!text.trim().is_empty()).then_some(text)
}

/// The list of post actions or error actions of the hot folder, each with its form.
pub(super) fn actions(
    ui: &mut Ui,
    env: &Env<'_>,
    rules: &Rules,
    list: ActionList,
    config: &mut HotfolderConfig,
    out: &mut Vec<Out>,
) {
    let texts = env.texts;
    let t = env.t;
    let field = list.field();
    let (title, hint) = match list {
        ActionList::Post => ("ui-rules-post-title", "ui-rules-post-hint"),
        ActionList::Error => ("ui-rules-error-title", "ui-rules-error-hint"),
    };
    ui.label(RichText::new(texts.get(title)).strong())
        .on_hover_text(texts.get(hint));
    // Other hot folders of the draft, as targets of a chain.
    let others: Vec<String> = rules
        .entries
        .iter()
        .map(|e| e.config.name.clone())
        .filter(|name| *name != config.name)
        .collect();
    let count = list.of(config).len();
    let mut edit = None;
    for at in 0..count {
        let action = &mut list.of(config)[at];
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.horizontal(|ui| {
                let kind = ActionKind::of(action);
                let label =
                    ui.label(texts.fmt("ui-rules-action-n", &[("n", &(at + 1).to_string())]));
                egui::ComboBox::from_id_salt(("rule-action-kind", field, at))
                    .selected_text(texts.get(kind.key()))
                    .show_ui(ui, |ui| {
                        for other in ActionKind::ALL {
                            if ui
                                .selectable_label(other == kind, texts.get(other.key()))
                                .clicked()
                                && other != kind
                            {
                                *action = other.fresh(Some(action));
                            }
                        }
                    })
                    .response
                    .labelled_by(label.id);
                if ui
                    .add_enabled(at > 0, egui::Button::new("↑"))
                    .on_hover_text(texts.get("ui-rules-action-up"))
                    .clicked()
                {
                    edit = Some(ListEdit::Up(at));
                }
                if ui
                    .add_enabled(at + 1 < count, egui::Button::new("↓"))
                    .on_hover_text(texts.get("ui-rules-action-down"))
                    .clicked()
                {
                    edit = Some(ListEdit::Down(at));
                }
                if ui.button(texts.get("ui-rules-action-remove")).clicked() {
                    edit = Some(ListEdit::Remove(at));
                }
            });
            action_fields(ui, texts, action, (list, at), &others, out);
            field_findings(ui, texts, t, rules, &format!("{field}[{at}]"));
        });
    }
    ui.menu_button(texts.get("ui-rules-action-add"), |ui| {
        for kind in ActionKind::ALL {
            if ui.button(texts.get(kind.key())).clicked() {
                edit = Some(ListEdit::Add(kind));
                ui.close();
            }
        }
    });
    if let Some(edit) = edit {
        apply(list.of(config), edit);
    }
    // Findings of the list as a whole, such as a missing error action.
    for finding in rules
        .field_findings(field)
        .filter(|f| f.field.as_deref() == Some(field))
    {
        ui.label(
            RichText::new(format!("⚠ {}", super::common::finding_line(texts, finding)))
                .small()
                .color(super::colour(t, finding)),
        );
    }
}

/// The fields of one action by its kind.
fn action_fields(
    ui: &mut Ui,
    texts: &Texts,
    action: &mut Action,
    (list, at): (ActionList, usize),
    others: &[String],
    out: &mut Vec<Out>,
) {
    match action {
        Action::Copy { to, subdir } => {
            dir_row(
                ui,
                texts,
                "ui-rules-action-to",
                to,
                Dir::ActionTo(list, at),
                out,
            );
            let mut text = subdir.clone().unwrap_or_default();
            if text_row(ui, texts, "ui-rules-action-subdir", &mut text) {
                *subdir = optional(text);
            }
        }
        Action::Move { to } => {
            dir_row(
                ui,
                texts,
                "ui-rules-action-to",
                to,
                Dir::ActionTo(list, at),
                out,
            );
        }
        Action::Run {
            program,
            args,
            timeout_seconds,
        } => {
            let mut text = program.display().to_string();
            if text_row(ui, texts, "ui-rules-action-program", &mut text) {
                *program = PathBuf::from(text);
            }
            ui.label(RichText::new(texts.get("ui-rules-action-args")));
            let mut gone = None;
            for (n, arg) in args.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    if ui
                        .button("✕")
                        .on_hover_text(texts.get("ui-rules-action-arg-remove"))
                        .clicked()
                    {
                        gone = Some(n);
                    }
                    ui.add(egui::TextEdit::singleline(arg).desired_width(f32::INFINITY));
                });
            }
            if let Some(n) = gone {
                args.remove(n);
            }
            if ui.button(texts.get("ui-rules-action-arg-add")).clicked() {
                args.push(String::new());
            }
            seconds_row(ui, texts, timeout_seconds);
        }
        Action::Webhook {
            url,
            header,
            header_env,
            timeout_seconds,
        } => {
            text_row(ui, texts, "ui-rules-action-url", url);
            let mut text = header.clone().unwrap_or_default();
            if text_row(ui, texts, "ui-rules-action-header", &mut text) {
                *header = optional(text);
            }
            let mut text = header_env.clone().unwrap_or_default();
            let changed = ui
                .horizontal(|ui| {
                    let label = ui.label(texts.get("ui-rules-action-header-env"));
                    ui.add(egui::TextEdit::singleline(&mut text).desired_width(f32::INFINITY))
                        .labelled_by(label.id)
                        .on_hover_text(texts.get("ui-rules-action-header-env-hint"))
                        .changed()
                })
                .inner;
            if changed {
                *header_env = optional(text);
            }
            seconds_row(ui, texts, timeout_seconds);
        }
        Action::Chain { hotfolder } => {
            ui.horizontal(|ui| {
                let label = ui.label(texts.get("ui-rules-action-chain-to"));
                let shown = if hotfolder.is_empty() {
                    texts.get("ui-rules-action-chain-none")
                } else {
                    hotfolder.clone()
                };
                egui::ComboBox::from_id_salt(("rule-action-chain", list.field(), at))
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        for name in others {
                            ui.selectable_value(hotfolder, name.clone(), name);
                        }
                    })
                    .response
                    .labelled_by(label.id);
            });
        }
    }
}

/// The time limit of an action.
fn seconds_row(ui: &mut Ui, texts: &Texts, value: &mut u64) {
    ui.horizontal(|ui| {
        ui.label(texts.get("ui-rules-action-timeout"));
        ui.add(
            egui::DragValue::new(value)
                .range(1..=86_400)
                .clamp_existing_to_range(false)
                .suffix(" s"),
        );
    });
}

/// The page "Dienst": the values of `[service]`.
pub(super) fn service(ui: &mut Ui, env: &Env<'_>, service: &mut ServiceConfig, out: &mut Vec<Out>) {
    let texts = env.texts;
    let t = env.t;
    ui.label(RichText::new(texts.get("ui-rules-service-title")).strong());
    ui.label(
        RichText::new(texts.get("ui-rules-service-hint"))
            .small()
            .color(t.text_secondary),
    );
    dir_row(
        ui,
        texts,
        "ui-rules-service-state-dir",
        &mut service.state_dir,
        Dir::State,
        out,
    );
    hint(ui, env, "ui-rules-service-state-dir-hint");
    ui.horizontal(|ui| {
        ui.label(texts.get("ui-rules-service-parallel"));
        let mut automatic = service.max_parallel.is_none();
        if ui
            .checkbox(&mut automatic, texts.get("ui-rules-service-parallel-auto"))
            .changed()
        {
            service.max_parallel = if automatic { None } else { Some(1) };
        }
        if let Some(parallel) = service.max_parallel.as_mut() {
            ui.add(
                egui::DragValue::new(parallel)
                    .range(1..=64)
                    .clamp_existing_to_range(false),
            );
        }
    });
    ui.horizontal(|ui| {
        ui.label(texts.get("ui-rules-service-poll"));
        ui.add(
            egui::DragValue::new(&mut service.poll_seconds)
                .range(0.1..=3600.0)
                .clamp_existing_to_range(false)
                .speed(0.1)
                .suffix(" s"),
        );
    });
    ui.horizontal(|ui| {
        ui.label(texts.get("ui-rules-service-retention"));
        ui.add(
            egui::DragValue::new(&mut service.retention_days)
                .range(0..=3650)
                .clamp_existing_to_range(false)
                .suffix(" d"),
        )
        .on_hover_text(texts.get("ui-rules-service-retention-hint"));
    });
    ui.horizontal(|ui| {
        ui.label(texts.get("ui-rules-service-language"));
        ui.selectable_value(&mut service.language, Language::De, "Deutsch");
        ui.selectable_value(&mut service.language, Language::En, "English");
    });
    path_row(ui, texts, "ui-rules-service-cli", &mut service.cli);
    hint(ui, env, "ui-rules-service-cli-hint");
    ui.label(texts.get("ui-rules-service-library"));
    let mut gone = None;
    for (n, dir) in service.library_dirs.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            if ui
                .button("✕")
                .on_hover_text(texts.get("ui-rules-service-library-remove"))
                .clicked()
            {
                gone = Some(n);
            }
            let mut text = dir.display().to_string();
            if ui
                .add(egui::TextEdit::singleline(&mut text).desired_width(f32::INFINITY))
                .changed()
            {
                *dir = PathBuf::from(text);
            }
        });
    }
    if let Some(n) = gone {
        service.library_dirs.remove(n);
    }
    if ui
        .button(texts.get("ui-rules-service-library-add"))
        .clicked()
    {
        service.library_dirs.push(PathBuf::new());
    }
    path_row(
        ui,
        texts,
        "ui-rules-service-passwords",
        &mut service.password_file,
    );
    hint(ui, env, "ui-rules-service-passwords-hint");
}

/// A file path as text.
fn path_row(ui: &mut Ui, texts: &Texts, key: &str, value: &mut PathBuf) {
    let mut text = value.display().to_string();
    if text_row(ui, texts, key, &mut text) {
        *value = PathBuf::from(text);
    }
}

/// A small explaining line under a field.
fn hint(ui: &mut Ui, env: &Env<'_>, key: &str) {
    ui.label(
        RichText::new(env.texts.get(key))
            .small()
            .color(env.t.text_secondary),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy(to: &str) -> Action {
        Action::Copy {
            to: PathBuf::from(to),
            subdir: None,
        }
    }

    #[test]
    fn a_new_kind_keeps_the_target_folder_between_copy_and_move() {
        assert_eq!(
            ActionKind::Move.fresh(Some(&copy("/archive"))),
            Action::Move {
                to: PathBuf::from("/archive")
            }
        );
        assert_eq!(
            ActionKind::Copy.fresh(Some(&ActionKind::Move.fresh(Some(&copy("/a"))))),
            copy("/a")
        );
        assert_eq!(
            ActionKind::Run.fresh(Some(&copy("/a"))),
            Action::Run {
                program: PathBuf::new(),
                args: Vec::new(),
                timeout_seconds: RUN_TIMEOUT_SECONDS
            }
        );
        for kind in ActionKind::ALL {
            assert_eq!(ActionKind::of(&kind.fresh(None)), kind);
        }
    }

    #[test]
    fn list_edits_add_remove_and_move_within_the_list() {
        let mut list = vec![copy("/a"), copy("/b")];
        apply(&mut list, ListEdit::Add(ActionKind::Chain));
        assert_eq!(list.len(), 3);
        assert_eq!(ActionKind::of(&list[2]), ActionKind::Chain);
        apply(&mut list, ListEdit::Up(2));
        apply(&mut list, ListEdit::Up(0));
        assert_eq!(list[0], copy("/a"));
        assert_eq!(ActionKind::of(&list[1]), ActionKind::Chain);
        apply(&mut list, ListEdit::Down(0));
        apply(&mut list, ListEdit::Down(2));
        assert_eq!(ActionKind::of(&list[0]), ActionKind::Chain);
        assert_eq!(list[2], copy("/b"));
        apply(&mut list, ListEdit::Remove(0));
        apply(&mut list, ListEdit::Remove(5));
        assert_eq!(list, vec![copy("/a"), copy("/b")]);
    }

    #[test]
    fn an_empty_optional_field_leaves_the_file() {
        assert_eq!(optional(String::new()), None);
        assert_eq!(optional("  ".to_owned()), None);
        assert_eq!(
            optional("{hotfolder}".to_owned()),
            Some("{hotfolder}".to_owned())
        );
    }
}
