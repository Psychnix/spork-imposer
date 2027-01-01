// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel Hotfolder (`docs/specs/hotfolder.md` 12.1). This part draws the head: where the
//! hot folders run, version, owner and configuration, with "Dienst starten", "Dienst stoppen"
//! and "Im Programm ausführen"; without a connection the state "Kein Hotfolder-Dienst
//! verbunden". Below the head the list of the hot folders: state, name, input folder, waiting
//! and running jobs, errors in 24 hours, with "Anhalten"/"Fortsetzen" and "Eingangsordner
//! öffnen". Errors in the configuration stand on top and make the list read-only. "Neu",
//! "Bearbeiten" and "Duplizieren" open the rule editor; "Löschen" deletes a hot folder from the
//! configuration after a question.

pub mod common;

use egui::{Id, RichText, Ui};

use crate::automation::desk::{Act, Ask};
use crate::automation::link::Kind;
use crate::automation::rules::RulesOp;
use crate::automation::tray::{TrayNote, TrayOp};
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
            ui.separator();
            list(ui, env, out);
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
    tray(ui, env, out);
}

/// The settings of the notification area below the panel (spec 11.2): autostart at login and
/// notifications for new errors.
fn tray(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let tray = env.link.tray();
    if !tray.shown() {
        return;
    }
    let texts = env.texts;
    let t = env.t;
    ui.add_space(space::S2);
    ui.separator();
    ui.label(
        RichText::new(texts.get("ui-hotfolder-tray"))
            .strong()
            .color(t.text_primary),
    );
    let mut starts = tray.autostart();
    let autostart = ui.add_enabled(
        tray.autostart_known(),
        egui::Checkbox::new(&mut starts, texts.get("ui-hotfolder-tray-autostart")),
    );
    if autostart.changed() {
        out.push(Out::Tray(TrayOp::Autostart(starts)));
    }
    let mut notifications = tray.notifications();
    let notify = ui.add_enabled(
        tray.notifications_known(),
        egui::Checkbox::new(
            &mut notifications,
            texts.get("ui-hotfolder-tray-notifications"),
        ),
    );
    if notify.changed() {
        out.push(Out::Tray(TrayOp::Notifications(notifications)));
    }
    let note = match tray.note() {
        Some(TrayNote::NoProgram(path)) => {
            Some(texts.fmt("ui-hotfolder-tray-no-program", &[("path", path)]))
        }
        Some(TrayNote::Failed(error)) => {
            Some(texts.fmt("ui-hotfolder-tray-failed", &[("error", error)]))
        }
        None => None,
    };
    if let Some(note) = note {
        ui.label(RichText::new(note).small().color(t.danger));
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

/// The list of the hot folders below the head.
fn list(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let texts = env.texts;
    let t = env.t;
    let link = env.link;
    let Some(live) = link.live() else {
        return;
    };
    if link.needs(Kind::Config) {
        out.push(Out::Automation(Ask::Config));
    }
    if common::reload_pressed(ui) {
        out.push(Out::ReloadAutomation);
    }
    let folders = link.desk().folders.as_ref();
    if let Some(error) = link.failure(Kind::Config) {
        ui.label(
            RichText::new(texts.fmt("ui-hotfolder-config-unreadable", &[("error", error)]))
                .color(t.danger),
        );
    }
    let broken = folders.is_some_and(crate::automation::desk::Folders::broken);
    if let Some(folders) = folders.filter(|f| !f.findings.is_empty()) {
        for finding in &folders.findings {
            let colour = if finding.severity == spork_automation::Severity::Error {
                t.danger
            } else {
                t.warning
            };
            ui.label(RichText::new(common::finding_line(texts, finding)).color(colour));
        }
        if broken {
            ui.label(RichText::new(texts.get("ui-hotfolder-read-only")).color(t.text_secondary));
        }
        ui.add_space(space::S2);
    }
    let rows = &live.status.hotfolders;
    let editable = link.rules().is_some_and(|r| !r.saving);
    if rows.is_empty() {
        common::note(ui, t, &texts.get("ui-hotfolder-none"));
        ui.vertical_centered(|ui| {
            if ui
                .add_enabled(
                    editable,
                    egui::Button::new(texts.get("ui-hotfolder-create")),
                )
                .clicked()
            {
                out.push(Out::Rules(RulesOp::New));
            }
        });
        return;
    }
    let id = Id::unique("hotfolder-list");
    let chosen_id = id.with("chosen");
    let chosen: Option<String> = ui.data(|d| d.get_temp(chosen_id));
    let current = chosen
        .as_ref()
        .and_then(|name| rows.iter().position(|h| &h.name == name));
    let headers = [
        texts.get("ui-hotfolder-col-name"),
        texts.get("ui-hotfolder-col-state"),
        texts.get("ui-hotfolder-col-input"),
        texts.get("ui-hotfolder-col-jobs"),
        texts.get("ui-hotfolder-col-errors"),
    ];
    let dirs = folders.map(|f| &f.dirs);
    let picked = egui::ScrollArea::both()
        .id_salt("hotfolder-list-scroll")
        .auto_shrink([false, true])
        .max_height(ui.available_height() - 40.0)
        .show(ui, |ui| {
            common::table(
                ui,
                id,
                &texts.get("panel-hotfolders-title"),
                &headers,
                rows.len(),
                current,
                &|at| rows[at].name.clone(),
                &|at| rows[at].name.clone(),
                &mut |ui, at| {
                    let row = &rows[at];
                    let (key, icon, colour) = common::folder_state(row.enabled, row.state, t);
                    common::marked(ui, icon, colour, &texts.get(key), t);
                    match dirs.and_then(|d| d.get(&row.name)) {
                        Some(dir) => {
                            let full = dir.input.display().to_string();
                            ui.label(common::short_path(&full, 28)).on_hover_text(full);
                        }
                        None => {
                            ui.label("–");
                        }
                    }
                    let waiting = row.waiting.to_string();
                    let running = row.running.to_string();
                    ui.label(texts.fmt(
                        "ui-hotfolder-waiting-running",
                        &[("waiting", &waiting), ("running", &running)],
                    ));
                    let errors = row.errors_24h.to_string();
                    if row.errors_24h > 0 {
                        common::marked(ui, Icon::Error, t.danger, &errors, t);
                    } else {
                        ui.label(errors);
                    }
                },
            )
        })
        .inner;
    if let Some(at) = picked.row {
        let name = rows[at].name.clone();
        ui.data_mut(|d| d.insert_temp(chosen_id, name));
    }
    if editable && let Some(at) = picked.open {
        out.push(Out::Rules(RulesOp::Choose(rows[at].name.clone())));
    }
    let row = picked.row.or(current).map(|at| &rows[at]);
    let asking_id = id.with("asking");
    let mut asking: Option<String> = ui.data(|d| d.get_temp(asking_id)).flatten();
    editing_row(ui, texts, out, editable, row, &mut asking);
    if editable && let Some(at) = picked.delete {
        asking = Some(rows[at].name.clone());
    }
    if let Some(name) = asking.clone() {
        let mut close = false;
        egui::Modal::new(id.with("ask")).show(ui.ctx(), |ui| {
            ui.label(
                RichText::new(texts.fmt("ui-hotfolder-delete-ask", &[("name", &name)]))
                    .color(t.text_primary),
            );
            ui.label(RichText::new(texts.get("ui-hotfolder-delete-note")).color(t.text_secondary));
            ui.add_space(space::S2);
            ui.horizontal(|ui| {
                if ui.button(texts.get("ui-hotfolder-delete-yes")).clicked() {
                    out.push(Out::Rules(RulesOp::Delete(name.clone())));
                    close = true;
                }
                if ui.button(texts.get("ui-hotfolder-delete-no")).clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    close = true;
                }
            });
        });
        if close {
            asking = None;
        }
    }
    ui.data_mut(|d| d.insert_temp(asking_id, asking));
    let Some(row) = row else {
        ui.label(RichText::new(texts.get("ui-hotfolder-choose")).color(t.text_secondary));
        return;
    };
    ui.horizontal(|ui| {
        let paused = row.state == spork_automation::runtime::FolderState::Paused;
        let (key, act) = if paused {
            ("ui-hotfolder-resume", Act::Resume(row.name.clone()))
        } else {
            ("ui-hotfolder-pause", Act::Pause(row.name.clone()))
        };
        if ui
            .add_enabled(row.enabled && !broken, egui::Button::new(texts.get(key)))
            .clicked()
        {
            out.push(Out::Automation(Ask::Act(act)));
        }
        let input = dirs.and_then(|d| d.get(&row.name)).map(|d| d.input.clone());
        if ui
            .add_enabled(
                input.is_some(),
                egui::Button::new(texts.get("ui-hotfolder-open-input")),
            )
            .clicked()
            && let Some(input) = input
        {
            out.push(Out::Open(input.display().to_string()));
        }
    });
}

/// The buttons that change the configuration: "Neu", "Bearbeiten", "Duplizieren" and
/// "Löschen" (12.1); "Löschen" puts the name into `asking`, for the question.
fn editing_row(
    ui: &mut Ui,
    texts: &crate::texts::Texts,
    out: &mut Vec<Out>,
    editable: bool,
    row: Option<&spork_automation::control::HotfolderInfo>,
    asking: &mut Option<String>,
) {
    ui.horizontal(|ui| {
        if ui
            .add_enabled(editable, egui::Button::new(texts.get("ui-hotfolder-new")))
            .clicked()
        {
            out.push(Out::Rules(RulesOp::New));
        }
        let chosen = row.filter(|_| editable);
        for (key, op) in [
            (
                "ui-hotfolder-edit",
                RulesOp::Choose as fn(String) -> RulesOp,
            ),
            ("ui-hotfolder-duplicate", RulesOp::Duplicate),
        ] {
            if ui
                .add_enabled(chosen.is_some(), egui::Button::new(texts.get(key)))
                .clicked()
                && let Some(row) = chosen
            {
                out.push(Out::Rules(op(row.name.clone())));
            }
        }
        if ui
            .add_enabled(
                chosen.is_some(),
                egui::Button::new(texts.get("ui-hotfolder-delete")),
            )
            .clicked()
            && let Some(row) = chosen
        {
            *asking = Some(row.name.clone());
        }
    });
}
