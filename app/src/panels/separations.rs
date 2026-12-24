// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Separationen" until M14 (`docs/specs/ui/panels-domain.md` 14). Without the
//! optional separations worker it shows why it is empty and links to the help on installing the
//! worker; with the worker it says that its content comes with a later milestone.

use egui::{RichText, Ui};

use crate::commands::invocation::Invocation;
use crate::design::tokens::space;
use crate::shell::chrome::{Env, Out};

/// The panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    ui.vertical_centered(|ui| {
        ui.add_space(space::S4);
        if env.facts.sep_worker {
            ui.label(RichText::new(env.texts.get("ui-panel-later")).color(env.t.text_secondary));
            return;
        }
        ui.label(
            RichText::new(env.texts.get("panel-separations-unavailable"))
                .color(env.t.text_secondary),
        );
        ui.add_space(space::S2);
        if ui.link(env.texts.get("panel-separations-help")).clicked() {
            out.push(Out::Run(Invocation::new("help.manual")));
        }
    });
}
