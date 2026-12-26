// SPDX-License-Identifier: GPL-3.0-or-later

//! The group "Backup" (`docs/specs/ui/files.md` 11, 11.1): back up chosen parts into a
//! `*.spork-settings` file and restore from one, both on the page itself. Everything is asked
//! here; the shell does the work.

use egui::{RichText, Ui};

use super::{Cx, Field};
use crate::backup::{self, Parts};
use crate::design::{size, space};
use crate::shell::chrome::Out;
use crate::shell::support::{Choice, Op, Restore, Stage};

/// The message of each part and whether it is in `parts`.
fn parts_of(parts: Parts) -> [(&'static str, bool); 4] {
    [
        ("settings-backup-part-settings", parts.settings),
        ("settings-backup-part-keymap", parts.keymap),
        ("settings-backup-part-workspaces", parts.workspaces),
        ("settings-backup-part-library", parts.library),
    ]
}

fn set(parts: &mut Parts, at: usize, on: bool) {
    let part = match at {
        0 => &mut parts.settings,
        1 => &mut parts.keymap,
        2 => &mut parts.workspaces,
        _ => &mut parts.library,
    };
    *part = on;
}

fn note(ui: &mut Ui, cx: &Cx<'_, '_>, key: &str) {
    ui.label(
        RichText::new(cx.env.texts.get(key))
            .size(size::SM)
            .color(cx.env.t.text_secondary),
    );
}

pub(super) fn show(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    if !cx.wants(Field::Backup) {
        return;
    }
    save(ui, cx);
    ui.add_space(space::S3);
    restore(ui, cx);
}

fn save(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let texts = cx.env.texts;
    let mut parts = cx.env.support.backup;
    note(ui, cx, "settings-backup-save-hint");
    for (at, (key, mut on)) in parts_of(parts).into_iter().enumerate() {
        if ui.checkbox(&mut on, texts.get(key)).changed() {
            set(&mut parts, at, on);
        }
    }
    if parts != cx.env.support.backup {
        cx.out.push(Out::Support(Op::BackupParts(parts)));
    }
    let button = egui::Button::new(texts.get("settings-backup-save"));
    if ui.add_enabled(!parts.none(), button).clicked() {
        cx.out.push(Out::Support(Op::BackupSave));
    }
}

fn restore(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let texts = cx.env.texts;
    note(ui, cx, "settings-backup-restore-hint");
    let working = cx
        .env
        .support
        .restore
        .as_ref()
        .is_some_and(|r| r.stage == Stage::Working);
    let button = egui::Button::new(texts.get("settings-backup-restore"));
    if ui.add_enabled(!working, button).clicked() {
        cx.out.push(Out::Support(Op::RestorePick));
    }
    let Some(found) = &cx.env.support.restore else {
        return;
    };
    ui.add_space(space::S2);
    match found.stage {
        Stage::Choose => choose(ui, cx, found),
        Stage::Conflicts => conflicts(ui, cx, found),
        Stage::Working => {
            ui.label(texts.get("settings-restore-working"));
        }
    }
}

/// The buttons under the page of a restore.
fn buttons(ui: &mut Ui, cx: &mut Cx<'_, '_>, enabled: bool) {
    let texts = cx.env.texts;
    ui.horizontal(|ui| {
        let apply = egui::Button::new(texts.get("settings-restore-apply"));
        if ui.add_enabled(enabled, apply).clicked() {
            cx.out.push(Out::Support(Op::RestoreApply));
        }
        if ui.button(texts.get("ui-file-cancel")).clicked() {
            cx.out.push(Out::Support(Op::RestoreCancel));
        }
    });
}

fn choose(ui: &mut Ui, cx: &mut Cx<'_, '_>, found: &Restore) {
    let texts = cx.env.texts;
    let content = &found.content;
    let has = content.parts();
    let mut chosen = found.chosen;
    ui.label(texts.get("settings-restore-title"));
    let counts = [
        None,
        None,
        Some(content.workspaces.len()),
        Some(content.library.len()),
    ];
    for (at, ((key, there), (_, mut on))) in
        parts_of(has).into_iter().zip(parts_of(chosen)).enumerate()
    {
        if !there {
            continue;
        }
        let label = match counts[at] {
            Some(count) => texts.fmt(
                "settings-restore-counted",
                &[("part", &texts.get(key)), ("count", &count.to_string())],
            ),
            None => texts.get(key),
        };
        if ui.checkbox(&mut on, label).changed() {
            set(&mut chosen, at, on);
        }
    }
    if chosen != found.chosen {
        cx.out.push(Out::Support(Op::RestoreParts(chosen)));
    }
    if has.settings {
        let mut machine = found.machine;
        if ui
            .checkbox(&mut machine, texts.get("settings-restore-machine"))
            .changed()
        {
            cx.out.push(Out::Support(Op::RestoreMachine(machine)));
        }
        note(ui, cx, "settings-restore-machine-hint");
    }
    buttons(ui, cx, !chosen.none());
}

fn conflicts(ui: &mut Ui, cx: &mut Cx<'_, '_>, found: &Restore) {
    let texts = cx.env.texts;
    ui.label(texts.get("settings-restore-conflicts"));
    for (at, conflict) in found.conflicts.iter().enumerate() {
        let Some(item) = found.content.library.get(conflict.item) else {
            continue;
        };
        let kind = backup::kind_name(item.kind).replace('_', "-");
        // The library panel calls a mark definition a mark.
        let kind = if kind == "mark-def" { "mark" } else { &kind };
        let kind = texts.get(&format!("panel-library-kind-{kind}"));
        let name = format!("{kind}: {}", item.id);
        ui.horizontal_wrapped(|ui| {
            ui.label(&name);
            for (choice, key) in [
                (Choice::Skip, "settings-restore-skip"),
                (Choice::Replace, "settings-restore-replace"),
                (Choice::Copy, "settings-restore-copy"),
            ] {
                let text = texts.get(key);
                let full = format!("{name}: {text}");
                let response = ui.radio(conflict.choice == choice, text);
                // A screen reader hears which asset the choice is for.
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::Role::RadioButton,
                        true,
                        conflict.choice == choice,
                        &full,
                    )
                });
                if response.clicked() {
                    cx.out.push(Out::Support(Op::RestoreChoice(at, choice)));
                }
            }
        });
    }
    buttons(ui, cx, true);
}
