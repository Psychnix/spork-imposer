// SPDX-License-Identifier: GPL-3.0-or-later

//! The groups "Updates" and "Backup".

use egui::{RichText, Ui};

use super::{Cx, Field};
use crate::design::size;
use crate::inspector::fields::{Row, Switch};

/// The update check: off unless the user switches it on (ADR-0012).
pub(super) fn show_updates(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    if !cx.wants(Field::UpdateCheck) {
        return;
    }
    let texts = cx.env.texts;
    let t = cx.env.t;
    let label = texts.get("settings-update-check");
    let spec = Row {
        label: &label,
        ..Row::default()
    };
    if let Some(on) = Switch::new("settings-update-check", Some(cx.settings.update_check))
        .show(ui, &cx.ctx, &spec)
    {
        cx.settings.update_check = on;
    }
    ui.label(
        RichText::new(texts.get("settings-update-hint"))
            .size(size::SM)
            .color(t.text_secondary),
    );
}

/// Backing up and restoring the settings: the buttons are there and say why they do nothing yet.
pub(super) fn show_backup(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    if !cx.wants(Field::Backup) {
        return;
    }
    let texts = cx.env.texts;
    let t = cx.env.t;
    let later = texts.get("settings-backup-later");
    ui.horizontal(|ui| {
        for key in ["settings-backup-save", "settings-backup-restore"] {
            ui.add_enabled(false, egui::Button::new(texts.get(key)))
                .on_disabled_hover_text(&later);
        }
    });
    ui.label(RichText::new(later).size(size::SM).color(t.text_secondary));
}
