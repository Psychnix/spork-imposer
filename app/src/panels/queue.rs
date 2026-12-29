// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel Warteschlange (`docs/specs/hotfolder.md` 12.3): the waiting and running jobs of
//! all hot folders with hot folder, inputs, state, attempt, how long ago and an open progress
//! bar. "Abbrechen" (and `Entf`) cancels the chosen job after a question.

use egui::{Id, RichText, Ui};
use jiff::Timestamp;
use spork_automation::journal::JobState;

use crate::automation::desk::{Act, Ask};
use crate::automation::link::Kind;
use crate::design::tokens::space;
use crate::panels::hotfolders::common;
use crate::shell::chrome::{Env, Out};

/// The job chosen and the job the question to cancel is about.
#[derive(Clone, Debug, Default)]
struct Local {
    chosen: Option<(String, String)>,
    asking: Option<(String, String)>,
}

/// Draws the panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let texts = env.texts;
    let t = env.t;
    let link = env.link;
    ui.add_space(space::S2);
    if link.live().is_none() {
        common::note(ui, t, &texts.get("ui-hotfolder-offline"));
        return;
    }
    if link.needs(Kind::Queue) {
        out.push(Out::Automation(Ask::Queue));
    }
    if common::reload_pressed(ui) {
        out.push(Out::ReloadAutomation);
    }
    if let Some(error) = link.failure(Kind::Queue) {
        ui.label(
            RichText::new(texts.fmt("ui-hotfolder-read-failed", &[("error", error)]))
                .color(t.danger),
        );
    }
    let Some(rows) = link.desk().queue.as_ref() else {
        common::note(ui, t, &texts.get("ui-hotfolder-loading"));
        return;
    };
    if rows.is_empty() {
        common::note(ui, t, &texts.get("ui-queue-empty"));
        return;
    }
    if link.desk().queue_more {
        let shown = rows.len().to_string();
        ui.label(RichText::new(texts.fmt("ui-queue-more", &[("count", &shown)])).color(t.warning));
    }
    let id = Id::unique("hotfolder-queue");
    let local_id = id.with("local");
    let mut local: Local = ui.data(|d| d.get_temp(local_id)).unwrap_or_default();
    let current = local.chosen.as_ref().and_then(|(h, j)| {
        rows.iter()
            .position(|r| &r.hotfolder == h && &r.entry.job == j)
    });
    let now = Timestamp::now();
    let headers = [
        texts.get("ui-hotfolder-col-inputs"),
        texts.get("ui-hotfolder-col-hotfolder"),
        texts.get("ui-hotfolder-col-state"),
        texts.get("ui-hotfolder-col-attempt"),
        texts.get("ui-hotfolder-col-since"),
        texts.get("ui-hotfolder-col-progress"),
    ];
    let picked = egui::ScrollArea::vertical()
        .id_salt("hotfolder-queue-scroll")
        .auto_shrink([false, true])
        .max_height(ui.available_height() - 40.0)
        .show(ui, |ui| {
            common::table(
                ui,
                id,
                &texts.get("panel-queue-title"),
                &headers,
                rows.len(),
                current,
                &|at| common::inputs(texts, &rows[at].entry),
                &|at| format!("{}/{}", rows[at].hotfolder, rows[at].entry.job),
                &mut |ui, at| {
                    let row = &rows[at];
                    ui.label(&row.hotfolder);
                    let (icon, colour) = common::job_state_mark(row.entry.state, t);
                    let state = texts.get(common::job_state_key(row.entry.state));
                    common::marked(ui, icon, colour, &state, t);
                    ui.label(row.entry.attempt.to_string());
                    ui.label(common::ago(&row.entry.at, now))
                        .on_hover_text(common::local_time(&row.entry.at));
                    if row.entry.state == JobState::Running {
                        ui.add(
                            egui::ProgressBar::new(0.0)
                                .animate(true)
                                .desired_width(80.0),
                        );
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_millis(100));
                    } else {
                        ui.label("");
                    }
                },
            )
        })
        .inner;
    let key = |at: usize| (rows[at].hotfolder.clone(), rows[at].entry.job.clone());
    if let Some(at) = picked.row {
        local.chosen = Some(key(at));
    }
    if let Some(at) = picked.delete {
        local.asking = Some(key(at));
    }
    let chosen = picked.row.or(current);
    ui.add_space(space::S2);
    if ui
        .add_enabled(
            chosen.is_some(),
            egui::Button::new(texts.get("ui-queue-cancel")),
        )
        .clicked()
        && let Some(at) = chosen
    {
        local.asking = Some(key(at));
    }
    if let Some((hotfolder, job)) = local.asking.clone() {
        let mut close = false;
        egui::Modal::new(id.with("ask")).show(ui.ctx(), |ui| {
            ui.label(
                RichText::new(texts.fmt("ui-queue-cancel-ask", &[("hotfolder", &hotfolder)]))
                    .color(t.text_primary),
            );
            ui.add_space(space::S2);
            ui.horizontal(|ui| {
                if ui.button(texts.get("ui-queue-cancel-yes")).clicked() {
                    out.push(Out::Automation(Ask::Act(Act::Cancel {
                        hotfolder: hotfolder.clone(),
                        job: job.clone(),
                    })));
                    close = true;
                }
                if ui.button(texts.get("ui-queue-cancel-no")).clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    close = true;
                }
            });
        });
        if close {
            local.asking = None;
        }
    }
    ui.data_mut(|d| d.insert_temp(local_id, local));
}
