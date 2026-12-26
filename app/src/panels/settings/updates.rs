// SPDX-License-Identifier: GPL-3.0-or-later

//! The group "Updates".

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
