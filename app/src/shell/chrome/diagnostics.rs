// SPDX-License-Identifier: GPL-3.0-or-later

//! The diagnostics page and the bug report in the shell (`docs/specs/ui/files.md` 9). The app
//! builds both; the package is written only on "Speichern unter…", the report only opens in the
//! browser on the button.

use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use egui::Context;
use jiff::{Timestamp, Zoned};

use super::files::with_extension;
use super::{Out, Shell};
use crate::diagnostics::package::{self, Entry, Graphics, Input, SystemInfo, WorkerReport};
use crate::diagnostics::{issue, redact::Redactor};
use crate::platform;
use crate::shell::files::{Ask, Kind, Purpose};
use crate::shell::toasts::{Action, Kind as Toast};

/// What the shell keeps for the diagnostics.
#[derive(Debug, Default)]
pub(super) struct State {
    /// The package on its way.
    building: Option<Receiver<Vec<Entry>>>,
    /// The graphics adapter, told by the window.
    graphics: Option<Graphics>,
    /// The start of the render worker, told by the window.
    worker: Option<WorkerReport>,
}

impl Shell {
    /// The graphics adapter the window uses.
    pub fn set_graphics(&mut self, graphics: Graphics) {
        self.diagnostics.graphics = Some(graphics);
    }

    /// How the render worker started.
    pub fn set_worker_report(&mut self, report: WorkerReport) {
        self.diagnostics.worker = Some(report);
    }

    /// The names that are removed from diagnostics and reports (the tests give their own).
    #[must_use]
    pub fn with_identity(mut self, user: &str, host: &str) -> Self {
        user.clone_into(&mut self.support.report.user);
        host.clone_into(&mut self.support.report.host);
        self
    }

    /// The scales of the windows that are open.
    fn scales(ctx: &Context) -> Vec<f32> {
        let zoom = ctx.zoom_factor();
        let here = ctx.viewport_id();
        let mut scales = vec![ctx.pixels_per_point()];
        ctx.input(|i| {
            for (id, info) in &i.raw.viewports {
                if *id != here
                    && let Some(native) = info.native_pixels_per_point
                {
                    scales.push(native * zoom);
                }
            }
        });
        scales
    }

    pub(super) fn build_package(&mut self, ctx: &Context) {
        if self.diagnostics.building.is_some() {
            return;
        }
        let input = Input {
            data_dir: self.data_dir.clone(),
            settings: self.connection.state().settings.clone(),
            system: SystemInfo::here(
                self.texts.lang().tag(),
                self.diagnostics.graphics.as_ref(),
                Self::scales(ctx),
                self.diagnostics.worker.as_ref(),
            ),
            user: self.support.report.user.clone(),
            host: self.support.report.host.clone(),
            now: Timestamp::now(),
        };
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        self.diagnostics.building = Some(rx);
        self.support.diagnostics.building = true;
        thread::spawn(move || {
            let _ = tx.send(package::build(&input));
            ctx.request_repaint();
        });
    }

    /// Once per frame: takes the package that was built.
    pub(super) fn follow_diagnostics(&mut self) {
        let Some(files) = self
            .diagnostics
            .building
            .as_ref()
            .and_then(|r| r.try_recv().ok())
        else {
            return;
        };
        self.diagnostics.building = None;
        let page = &mut self.support.diagnostics;
        page.building = false;
        page.files = files
            .into_iter()
            .map(|entry| {
                let readable = entry.text.is_ok();
                (entry, readable)
            })
            .collect();
        page.selected = page.selected.filter(|i| *i < page.files.len());
    }

    pub(super) fn save_diagnostics(&mut self, ctx: &Context) {
        let day = Zoned::now().date().to_string();
        let ask = Ask {
            purpose: Purpose::SaveDiagnostics,
            kind: Kind::SaveData("zip"),
            title: self.texts.get("ui-diagnostics-dialog"),
            dir: self.start_dir(None),
            name: Some(format!("spork-diagnose-{day}.zip")),
        };
        self.ask_dialog(ctx, ask);
    }

    pub(super) fn picked_diagnostics(&mut self, path: &Path) {
        let path = with_extension(path, "zip");
        let chosen: Vec<&Entry> = self
            .support
            .diagnostics
            .files
            .iter()
            .filter(|(_, taken)| *taken)
            .map(|(entry, _)| entry)
            .collect();
        match package::write(&path, &chosen) {
            Ok(()) => {
                let text = self.texts.get("ui-diagnostics-saved");
                let action = Action {
                    label: self.texts.get("ui-diagnostics-reveal"),
                    then: Out::Reveal(path.to_string_lossy().into_owned()),
                };
                self.toasts.push(Toast::Success, text, Some(action));
            }
            Err(error) => {
                tracing::warn!("diagnostics package: {error}");
                let text = self
                    .texts
                    .fmt("ui-diagnostics-failed", &[("error", &error.to_string())]);
                self.toasts.push(Toast::Error, text, None);
            }
        }
    }

    /// Fills in the details of the report.
    pub(super) fn fill_report(&mut self) {
        let graphics = self.diagnostics.graphics.as_ref().map_or_else(
            || self.texts.get("ui-report-unknown"),
            |g| format!("{} ({})", g.backend, g.adapter),
        );
        let commit = option_env!("SPORK_COMMIT")
            .map_or_else(|| self.texts.get("ui-report-unknown"), str::to_owned);
        let os = platform::os_version();
        let version = env!("CARGO_PKG_VERSION");
        let language = self.texts.lang().tag();
        let filled = self.texts.fmt(
            "ui-report-filled",
            &[
                ("version", version),
                ("commit", &commit),
                ("os", &os),
                ("language", language),
                ("graphics", &graphics),
            ],
        );
        // The names must not reach the page either: the adapter or the system may hold one.
        let report = &mut self.support.report;
        report.filled = Redactor::new(&report.user, &report.host).redact(&filled);
    }

    pub(super) fn open_report(&mut self) {
        let report = &self.support.report;
        let prepared = issue::prepare(
            &report.what,
            report.details(),
            &report.user,
            &report.host,
            issue::base_url(),
            &self.texts.get("ui-report-title-fallback"),
        );
        if let Err(error) = self.onboarding.opener.open(&prepared.url) {
            tracing::warn!("report: {error}");
            let text = self
                .texts
                .fmt("ui-open-failed", &[("path", issue::base_url())]);
            self.toasts.push(Toast::Error, text, None);
        }
    }
}
