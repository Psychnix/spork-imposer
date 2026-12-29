// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel Protokoll (`docs/specs/hotfolder.md` 12.4): the jobs of the hot folders, newest
//! first, filtered by hot folder, state, period and a text in the names of the inputs, in pages
//! of 500. The chosen job shows its details (journal lines, log text, outputs) with "Erneut
//! versuchen", "Nachaktionen wiederholen" and the folders. The tab Statistik counts the jobs
//! of every hot folder over 24 hours, 7 and 30 days.

use egui::{Id, RichText, Ui};
use spork_automation::control::JobDetail;
use spork_automation::journal::{Entry, JobState};

use crate::automation::desk::{Act, Ask, Dirs, Filter, Period};
use crate::automation::link::Kind;
use crate::design::icons::Icon;
use crate::design::tokens::space;
use crate::panels::hotfolders::common;
use crate::shell::chrome::{Env, Out};

/// The tab of the panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Jobs,
    Stats,
}

/// What the panel keeps between frames.
#[derive(Clone, Debug, Default)]
struct Local {
    tab: Tab,
    chosen: Option<(String, String)>,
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
    if common::reload_pressed(ui) {
        out.push(Out::ReloadAutomation);
    }
    let id = Id::unique("hotfolder-log");
    let local_id = id.with("local");
    let mut local: Local = ui.data(|d| d.get_temp(local_id)).unwrap_or_default();
    ui.horizontal(|ui| {
        ui.selectable_value(&mut local.tab, Tab::Jobs, texts.get("ui-log-tab-jobs"));
        ui.selectable_value(&mut local.tab, Tab::Stats, texts.get("ui-log-tab-stats"));
    });
    ui.separator();
    match local.tab {
        Tab::Jobs => jobs(ui, env, &mut local, out),
        Tab::Stats => stats(ui, env, out),
    }
    ui.data_mut(|d| d.insert_temp(local_id, local));
}

/// The filters, the table of the jobs and the details of the chosen one.
fn jobs(ui: &mut Ui, env: &Env<'_>, local: &mut Local, out: &mut Vec<Out>) {
    let texts = env.texts;
    let t = env.t;
    let link = env.link;
    let desk = link.desk();
    if link.needs(Kind::Log) {
        out.push(Out::Automation(Ask::Log(desk.log.wanted())));
    }
    if link.needs(Kind::Config) {
        out.push(Out::Automation(Ask::Config));
    }
    if let Some(filter) = filters(ui, env, &desk.log.wanted(), out) {
        out.push(Out::Automation(Ask::Log(filter)));
    }
    if let Some(error) = link.failure(Kind::Log) {
        ui.label(
            RichText::new(texts.fmt("ui-hotfolder-read-failed", &[("error", error)]))
                .color(t.danger),
        );
    }
    if !desk.log.loaded {
        common::note(ui, t, &texts.get("ui-hotfolder-loading"));
        return;
    }
    let rows: Vec<_> = desk.log.found().collect();
    if rows.is_empty() {
        common::note(ui, t, &texts.get("ui-log-empty"));
    }
    let current = local.chosen.as_ref().and_then(|(h, j)| {
        rows.iter()
            .position(|r| &r.hotfolder == h && &r.entry.job == j)
    });
    let headers = [
        texts.get("ui-hotfolder-col-time"),
        texts.get("ui-hotfolder-col-hotfolder"),
        texts.get("ui-hotfolder-col-inputs"),
        texts.get("ui-hotfolder-col-state"),
        texts.get("ui-hotfolder-col-duration"),
        texts.get("ui-hotfolder-col-issues"),
        texts.get("ui-hotfolder-col-outputs"),
    ];
    let details = desk.detail.is_some() || link.asking(Kind::Job);
    let height = if details {
        (ui.available_height() * 0.5).max(120.0)
    } else {
        ui.available_height() - 40.0
    };
    let picked = egui::ScrollArea::vertical()
        .id_salt("hotfolder-log-scroll")
        .auto_shrink([false, true])
        .max_height(height)
        .show(ui, |ui| {
            let picked = common::table(
                ui,
                Id::unique("hotfolder-log-table"),
                &texts.get("panel-log-title"),
                &headers,
                rows.len(),
                current,
                &|at| common::local_time(&rows[at].entry.at),
                &|at| format!("{}/{}", rows[at].hotfolder, rows[at].entry.job),
                &mut |ui, at| {
                    let row = rows[at];
                    let entry = &row.entry;
                    ui.label(&row.hotfolder);
                    ui.label(common::inputs(texts, entry));
                    let (icon, colour) = common::job_state_mark(entry.state, t);
                    common::marked(
                        ui,
                        icon,
                        colour,
                        &texts.get(common::job_state_key(entry.state)),
                        t,
                    );
                    ui.label(entry.duration_ms.map(common::duration).unwrap_or_default());
                    issues(ui, env, entry);
                    ui.label(entry.outputs.len().to_string());
                },
            );
            if desk.log.more {
                let more =
                    ui.add_enabled(!desk.log_busy, egui::Button::new(texts.get("ui-log-more")));
                if more.clicked() {
                    out.push(Out::Automation(Ask::More));
                }
            }
            picked
        })
        .inner;
    let chosen = picked.row.or(picked.open);
    if let Some(at) = chosen {
        let key = (rows[at].hotfolder.clone(), rows[at].entry.job.clone());
        let missing = !link.asking(Kind::Job)
            && !desk
                .detail
                .as_ref()
                .is_some_and(|d| d.hotfolder == key.0 && d.job == key.1);
        if local.chosen.as_ref() != Some(&key) || picked.open.is_some() || missing {
            out.push(Out::Automation(Ask::Job {
                hotfolder: key.0.clone(),
                job: key.1.clone(),
            }));
        }
        local.chosen = Some(key);
    }
    if desk.log_busy {
        ui.label(RichText::new(texts.get("ui-hotfolder-loading")).color(t.text_secondary));
    }
    ui.separator();
    if let Some(error) = link.failure(Kind::Job) {
        ui.label(
            RichText::new(texts.fmt("ui-hotfolder-read-failed", &[("error", error)]))
                .color(t.danger),
        );
    }
    match desk.detail.as_ref() {
        Some(detail)
            if local
                .chosen
                .as_ref()
                .is_some_and(|(h, j)| *h == detail.hotfolder && *j == detail.job) =>
        {
            let dirs = desk
                .folders
                .as_ref()
                .and_then(|f| f.dirs.get(&detail.hotfolder));
            job_detail(ui, env, detail, dirs, out);
        }
        _ if local.chosen.is_none() => {
            ui.label(RichText::new(texts.get("ui-log-choose")).color(t.text_secondary));
        }
        _ => {}
    }
}

/// The counts of the messages of a job by severity, with their icons.
fn issues(ui: &mut Ui, env: &Env<'_>, entry: &Entry) {
    let t = env.t;
    let Some(issues) = entry.issues.as_ref() else {
        ui.label("");
        return;
    };
    ui.horizontal(|ui| {
        for (count, icon, colour) in [
            (issues.error, Icon::Error, t.danger),
            (issues.warning, Icon::Warning, t.warning),
            (issues.info, Icon::Info, t.info),
        ] {
            if count > 0 {
                common::marked(ui, icon, colour, &count.to_string(), t);
            }
        }
    });
}

/// The filter row. A changed hot folder, state or period reads the first page again (the
/// changed filter is returned); the text only filters what is loaded.
fn filters(ui: &mut Ui, env: &Env<'_>, filter: &Filter, out: &mut Vec<Out>) -> Option<Filter> {
    let texts = env.texts;
    let names: Vec<String> = env
        .link
        .live()
        .map(|l| l.status.hotfolders.iter().map(|h| h.name.clone()).collect())
        .unwrap_or_default();
    let mut next = filter.clone();
    ui.horizontal_wrapped(|ui| {
        let all = texts.get("ui-log-all-hotfolders");
        egui::ComboBox::from_id_salt("hotfolder-log-folder")
            .selected_text(next.hotfolder.clone().unwrap_or_else(|| all.clone()))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut next.hotfolder, None, &all);
                for name in &names {
                    ui.selectable_value(&mut next.hotfolder, Some(name.clone()), name);
                }
            });
        let any = texts.get("ui-log-all-states");
        egui::ComboBox::from_id_salt("hotfolder-log-state")
            .selected_text(
                next.state
                    .map_or_else(|| any.clone(), |s| texts.get(common::job_state_key(s))),
            )
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut next.state, None, &any);
                for state in [
                    JobState::Waiting,
                    JobState::Running,
                    JobState::Done,
                    JobState::Error,
                ] {
                    ui.selectable_value(
                        &mut next.state,
                        Some(state),
                        texts.get(common::job_state_key(state)),
                    );
                }
            });
        egui::ComboBox::from_id_salt("hotfolder-log-period")
            .selected_text(texts.get(next.period.key()))
            .show_ui(ui, |ui| {
                for period in Period::ALL {
                    ui.selectable_value(&mut next.period, period, texts.get(period.key()));
                }
            });
        let mut text = filter.text.clone();
        let field = ui.add(
            egui::TextEdit::singleline(&mut text)
                .hint_text(texts.get("ui-log-find"))
                .desired_width(160.0),
        );
        if field.changed() {
            out.push(Out::FindInLog(text));
        }
    });
    next.text.clone_from(&filter.text);
    (next != *filter).then_some(next)
}

/// The details of a job.
fn job_detail(
    ui: &mut Ui,
    env: &Env<'_>,
    detail: &JobDetail,
    dirs: Option<&Dirs>,
    out: &mut Vec<Out>,
) {
    let texts = env.texts;
    let t = env.t;
    let Some(last) = detail.entries.last() else {
        return;
    };
    egui::ScrollArea::vertical()
        .id_salt("hotfolder-log-detail")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.label(
                RichText::new(texts.fmt(
                    "ui-log-detail-title",
                    &[
                        ("hotfolder", &detail.hotfolder),
                        ("template", &last.template),
                    ],
                ))
                .strong()
                .color(t.text_primary),
            );
            for input in &last.inputs {
                ui.label(RichText::new(&input.name).color(t.text_secondary));
            }
            ui.horizontal_wrapped(|ui| {
                let failed_actions = last.actions.iter().any(|a| !a.ok);
                if last.state == JobState::Error
                    && last.retried.is_none()
                    && ui.button(texts.get("ui-log-retry")).clicked()
                {
                    out.push(Out::Automation(Ask::Act(Act::Retry {
                        hotfolder: detail.hotfolder.clone(),
                        job: detail.job.clone(),
                    })));
                }
                if failed_actions && ui.button(texts.get("ui-log-retry-actions")).clicked() {
                    out.push(Out::Automation(Ask::Act(Act::RetryActions {
                        hotfolder: detail.hotfolder.clone(),
                        job: detail.job.clone(),
                    })));
                }
                if let Some(dirs) = dirs {
                    if ui.button(texts.get("ui-hotfolder-open-input")).clicked() {
                        out.push(Out::Open(dirs.input.display().to_string()));
                    }
                    if last.state == JobState::Error
                        && ui.button(texts.get("ui-log-open-error-dir")).clicked()
                    {
                        out.push(Out::Open(dirs.error.display().to_string()));
                    }
                }
            });
            ui.add_space(space::S2);
            ui.label(RichText::new(texts.get("ui-log-journal")).strong());
            for entry in &detail.entries {
                let state = texts.get(common::job_state_key(entry.state));
                let attempt = entry.attempt.to_string();
                let mut line = texts.fmt(
                    "ui-log-journal-line",
                    &[
                        ("time", &common::local_time(&entry.at)),
                        ("state", &state),
                        ("attempt", &attempt),
                    ],
                );
                if let Some(error) = &entry.error {
                    line.push_str(" – ");
                    line.push_str(&common::finding_text(texts, &error.code, &error.args));
                }
                let (icon, colour) = common::job_state_mark(entry.state, t);
                common::marked(ui, icon, colour, &line, t);
                for action in &entry.actions {
                    let (icon, colour) = if action.ok {
                        (Icon::Check, t.success)
                    } else {
                        (Icon::Error, t.danger)
                    };
                    common::marked(ui, icon, colour, &action.message, t);
                }
            }
            if !last.outputs.is_empty() {
                ui.add_space(space::S2);
                ui.label(RichText::new(texts.get("ui-log-outputs")).strong());
                let paths = dirs.map(|d| crate::automation::desk::output_paths(last, &d.output));
                for (i, output) in last.outputs.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(output);
                        if let Some(path) = paths.as_ref().and_then(|p| p.get(i))
                            && ui.small_button(texts.get("ui-log-reveal")).clicked()
                        {
                            out.push(Out::Reveal(path.display().to_string()));
                        }
                    });
                }
            }
            if !last.error_files.is_empty() {
                ui.add_space(space::S2);
                ui.label(RichText::new(texts.get("ui-log-error-files")).strong());
                for file in &last.error_files {
                    ui.label(format!("{} → {}", file.name, file.to));
                }
            }
            ui.add_space(space::S2);
            ui.label(RichText::new(texts.get("ui-log-text")).strong());
            match &detail.log {
                Some(log) => {
                    let mut text = log.as_str();
                    ui.add(
                        egui::TextEdit::multiline(&mut text)
                            .code_editor()
                            .desired_width(f32::INFINITY),
                    );
                }
                None => {
                    ui.label(RichText::new(texts.get("ui-log-no-text")).color(t.text_secondary));
                }
            }
        });
}

/// The tab Statistik.
fn stats(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let texts = env.texts;
    let t = env.t;
    let link = env.link;
    let desk = link.desk();
    if link.needs(Kind::Stats) {
        out.push(Out::Automation(Ask::Stats));
    }
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                !desk.stats_busy,
                egui::Button::new(texts.get("ui-log-stats-reload")),
            )
            .clicked()
        {
            out.push(Out::Automation(Ask::Stats));
        }
        if let Some((_, at)) = &desk.stats {
            ui.label(
                RichText::new(texts.fmt("ui-log-stats-at", &[("time", &common::local_time(at))]))
                    .color(t.text_secondary),
            );
        }
    });
    if let Some(error) = link.failure(Kind::Stats) {
        ui.label(
            RichText::new(texts.fmt("ui-hotfolder-read-failed", &[("error", error)]))
                .color(t.danger),
        );
    }
    if desk.stats.is_some() && desk.stats_partial {
        let pages = (crate::automation::desk::STATS_PAGES * spork_automation::control::MAX_LIST)
            .to_string();
        ui.label(
            RichText::new(texts.fmt("ui-log-stats-partial", &[("count", &pages)])).color(t.warning),
        );
    }
    let Some((rows, _)) = desk.stats.as_ref() else {
        common::note(ui, t, &texts.get("ui-hotfolder-loading"));
        return;
    };
    let headers = [
        texts.get("ui-hotfolder-col-hotfolder"),
        texts.get("ui-log-stats-day"),
        texts.get("ui-log-stats-week"),
        texts.get("ui-log-stats-month"),
        texts.get("ui-log-stats-mean"),
        texts.get("ui-log-stats-codes"),
    ];
    egui::ScrollArea::vertical()
        .id_salt("hotfolder-log-stats")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            common::table(
                ui,
                Id::unique("hotfolder-log-stats-table"),
                &texts.get("ui-log-tab-stats"),
                &headers,
                rows.len(),
                None,
                &|at| rows[at].name.clone(),
                &|at| rows[at].name.clone(),
                &mut |ui, at| {
                    let row = &rows[at];
                    for span in 0..3 {
                        let done = row.done[span].to_string();
                        let errors = row.errors[span].to_string();
                        ui.label(texts.fmt(
                            "ui-log-stats-counts",
                            &[("done", &done), ("errors", &errors)],
                        ));
                    }
                    ui.label(row.mean_ms.map(common::duration).unwrap_or_default());
                    let codes: Vec<String> = row
                        .codes
                        .iter()
                        .map(|(code, n)| format!("{code} ({n})"))
                        .collect();
                    ui.label(codes.join(", "));
                },
            );
        });
}
