// SPDX-License-Identifier: GPL-3.0-or-later

//! The hot folders in the shell (spec `hotfolder.md` 9.2, 9.3, 11.1): the link follows the
//! frames, the automation workspace can be opened without a job, `automation.service_start`
//! and `_stop` run on a thread of their own, and "Im Programm ausführen" starts the runtime
//! in the app. What happens is said in toasts.

use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Instant;

use egui::Context;

use super::{Out, Shell};
use crate::automation::control::{self, Op, Outcome};
use crate::automation::link::{Event, Link, Mode, Refusal};
use crate::commands::invocation::Invocation;
use crate::panels::PanelId;
use crate::shell::toasts::{Action, Kind};
use crate::workspaces;

/// The panels of the automation workspace: while one of them is shown, the link is wanted.
pub const PANELS: [PanelId; 5] = [
    PanelId::Hotfolders,
    PanelId::RuleEditor,
    PanelId::Queue,
    PanelId::Log,
    PanelId::CliGenerator,
];

/// What the shell keeps about the hot folders.
#[derive(Debug, Default)]
pub(super) struct State {
    /// The link to a service or to the runtime in the app.
    pub link: Link,
    /// The control of the service on its way.
    control: Option<Receiver<Outcome>>,
    /// The service was stopped from the app: the end of the link is no surprise.
    stopped: bool,
}

impl Shell {
    /// The link the app uses (the default one never connects: tests and the gallery).
    #[must_use]
    pub fn with_automation(mut self, link: Link) -> Self {
        self.automation.link = link;
        self
    }

    /// The link to the hot folders.
    #[must_use]
    pub fn automation(&self) -> &Link {
        &self.automation.link
    }

    /// Once per frame: follows the link and the control of the service.
    pub(super) fn follow_automation(&mut self, ctx: &Context, now: Instant) {
        let wanted = self.workspace() == workspaces::AUTOMATION
            || self.open_panels().iter().any(|p| PANELS.contains(p));
        for event in self.automation.link.frame(ctx, now, wanted) {
            match event {
                Event::Connected(mode) => {
                    self.automation.stopped = false;
                    if mode == Mode::InApp {
                        let text = self.texts.get("ui-hotfolder-in-app-started");
                        self.toasts.push(Kind::Success, text, None);
                    }
                }
                Event::Lost(_) => {
                    if !std::mem::take(&mut self.automation.stopped) {
                        let text = self.texts.get("ui-hotfolder-lost");
                        self.toasts.push(Kind::Warning, text, None);
                    }
                }
                Event::InAppFailed(error) => {
                    let text = self
                        .texts
                        .fmt("ui-hotfolder-in-app-failed", &[("error", &error)]);
                    self.toasts.push(Kind::Error, text, None);
                }
            }
        }
        if let Some(outcome) = self
            .automation
            .control
            .as_ref()
            .and_then(|r| r.try_recv().ok())
        {
            self.automation.control = None;
            self.control_outcome(outcome, now);
        }
    }

    /// Switches to the automation workspace, also without a job, and shows `panel`.
    pub(super) fn show_automation(&mut self, ctx: &Context, panel: PanelId) {
        if self.workspaces.contains(workspaces::AUTOMATION) {
            match self.active {
                Some(doc) => {
                    self.workspace_of
                        .insert(doc, workspaces::AUTOMATION.to_owned());
                }
                None => workspaces::AUTOMATION.clone_into(&mut self.bare_workspace),
            }
        }
        self.show_panel(ctx, panel);
    }

    /// `automation.service_start` and `_stop` (spec 9.3).
    pub(super) fn control_service(&mut self, ctx: &Context, op: Op) {
        let mode = self.automation.link.mode();
        match (op, mode) {
            (Op::Stop, Some(Mode::InApp)) => {
                self.automation.link.halt_in_app(Instant::now());
                let text = self.texts.get("ui-hotfolder-stopped");
                self.toasts.push(Kind::Success, text, None);
                return;
            }
            (Op::Start, Some(_)) => {
                let text = self.texts.get("ui-hotfolder-running-already");
                self.toasts.push(Kind::Info, text, None);
                return;
            }
            _ => {}
        }
        if self.automation.control.is_some() {
            let text = self.texts.get("ui-hotfolder-busy");
            self.toasts.push(Kind::Info, text, None);
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let os = self.os;
        let ctx = ctx.clone();
        let spawned = thread::Builder::new()
            .name("spork-service-control".to_owned())
            .spawn(move || {
                let _ = sender.send(control::carry_out(os, op, mode));
                ctx.request_repaint();
            });
        match spawned {
            Ok(_) => self.automation.control = Some(receiver),
            Err(e) => {
                let error = e.to_string();
                let text = self
                    .texts
                    .fmt("ui-hotfolder-control-failed", &[("error", &error)]);
                self.toasts.push(Kind::Error, text, None);
            }
        }
    }

    /// What came of `automation.service_start` or `_stop`.
    fn control_outcome(&mut self, outcome: Outcome, now: Instant) {
        let (kind, text, action) = match outcome {
            Outcome::Done(Op::Start) => {
                self.automation.link.look_soon(now);
                (Kind::Success, self.texts.get("ui-hotfolder-started"), None)
            }
            Outcome::Done(Op::Stop) => {
                self.automation.stopped = true;
                (Kind::Success, self.texts.get("ui-hotfolder-stopped"), None)
            }
            Outcome::Failed(error) => (
                Kind::Error,
                self.texts
                    .fmt("ui-hotfolder-control-failed", &[("error", &error)]),
                None,
            ),
            Outcome::Hint(command) => (
                Kind::Info,
                self.texts
                    .fmt("ui-hotfolder-hint", &[("command", &command)]),
                Some(Action {
                    label: self.texts.get("ui-hotfolder-copy"),
                    then: Out::CopyText(command),
                }),
            ),
            Outcome::Foreground => (Kind::Info, self.texts.get("ui-hotfolder-foreground"), None),
            Outcome::OfferInApp => (
                Kind::Info,
                self.texts.get("ui-hotfolder-not-installed"),
                Some(Action {
                    label: self.texts.get("cmd-automation-run-in-app"),
                    then: Out::Run(Invocation::new("automation.run_in_app")),
                }),
            ),
        };
        self.toasts.push(kind, text, action);
    }

    /// `automation.run_in_app` (spec 9.2).
    pub(super) fn run_in_app(&mut self, ctx: &Context) {
        let refusal = match self.automation.link.run_in_app(ctx) {
            Ok(()) => return,
            Err(Refusal::Running) => (Kind::Info, "ui-hotfolder-running-already"),
            Err(Refusal::Busy) => (Kind::Info, "ui-hotfolder-busy"),
            Err(Refusal::Unavailable) => (Kind::Error, "ui-hotfolder-unavailable"),
        };
        let text = self.texts.get(refusal.1);
        self.toasts.push(refusal.0, text, None);
    }
}
