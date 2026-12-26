// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Beispiele" (`docs/specs/ui/files.md` 7.3): the example jobs that are installed, each
//! with a button that opens a copy.

use egui::{RichText, ScrollArea, Ui};

use crate::design::size;
use crate::design::tokens::space;
use crate::shell::chrome::{Env, Onboarding, Out};
use crate::shell::examples;

/// Draws the panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let dir = env.resources.examples();
    let names: Vec<&str> = dir.as_deref().map_or_else(Vec::new, |dir| {
        examples::NAMES
            .into_iter()
            .filter(|name| examples::installed(dir, name))
            .collect()
    });
    if names.is_empty() {
        ui.add_space(space::S4);
        ui.vertical_centered(|ui| {
            ui.colored_label(env.t.text_secondary, env.texts.get("ui-examples-missing"));
        });
        return;
    }
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for name in examples::NAMES {
                if !names.contains(&name) {
                    continue;
                }
                let title = env.texts.get(&format!("ui-example-{name}"));
                ui.label(RichText::new(&title).strong());
                ui.label(
                    RichText::new(env.texts.get(&format!("ui-example-{name}-hint")))
                        .size(size::SM)
                        .color(env.t.text_secondary),
                );
                let open = env.texts.fmt("ui-example-open", &[("name", &title)]);
                if ui.button(open).clicked() {
                    out.push(Out::Onboarding(Onboarding::Example(name)));
                }
                ui.add_space(space::S3);
            }
        });
}
