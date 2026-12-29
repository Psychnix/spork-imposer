// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel Hotfolder (`docs/specs/hotfolder.md` 12.1). This part draws the head: where the
//! hot folders run, version, owner and configuration, with "Dienst starten", "Dienst stoppen"
//! and "Im Programm ausführen"; without a connection the state "Kein Hotfolder-Dienst
//! verbunden". The list of the hot folders follows in M12e2.

use egui::{RichText, Ui};

use crate::commands::invocation::Invocation;
use crate::design::icons::{self, Icon};
use crate::design::tokens::{size, space};
use crate::shell::chrome::{Env, Out};

/// Draws the panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let texts = env.texts;
    let t = env.t;
    ui.add_space(space::S2);
    match env.link.live() {
        Some(live) => {
            ui.horizontal(|ui| {
                let (_, rect) = ui.allocate_space(egui::vec2(size::MD, size::MD));
                icons::paint(ui.painter(), rect, Icon::Dot, t.success);
                ui.label(RichText::new(texts.get(live.mode.key())).color(t.text_primary));
                ui.label(
                    RichText::new(texts.fmt("ui-hotfolder-version", &[("version", &live.version)]))
                        .color(t.text_secondary),
                );
            });
            if let Some(owner) = &live.status.owner {
                ui.label(
                    RichText::new(texts.fmt("ui-hotfolder-owner", &[("owner", owner)]))
                        .color(t.text_secondary),
                );
            }
            ui.label(
                RichText::new(
                    texts.fmt("ui-hotfolder-config", &[("path", &live.status.config_path)]),
                )
                .color(t.text_secondary),
            );
            let count = live.status.hotfolders.len().to_string();
            ui.label(
                RichText::new(texts.fmt("ui-hotfolder-count", &[("count", &count)]))
                    .color(t.text_secondary),
            );
            ui.add_space(space::S2);
            command(ui, env, out, "automation.service_stop");
        }
        None => {
            ui.vertical_centered(|ui| {
                ui.add_space(space::S4);
                ui.label(RichText::new(texts.get("ui-hotfolder-offline")).color(t.text_primary));
                if env.link.trying() {
                    ui.label(
                        RichText::new(texts.get("ui-hotfolder-connecting")).color(t.text_secondary),
                    );
                } else if let Some(error) = env.link.error() {
                    ui.label(RichText::new(error).small().color(t.text_secondary));
                }
                ui.add_space(space::S2);
                command(ui, env, out, "automation.service_start");
                command(ui, env, out, "automation.run_in_app");
            });
        }
    }
}

/// A button that runs `id`, with the title of the command.
fn command(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>, id: &str) {
    let title = env
        .texts
        .get(&format!("cmd-{}", id.replace(['.', '_'], "-")));
    if ui.button(title).clicked() {
        out.push(Out::Run(Invocation::new(id)));
    }
}
