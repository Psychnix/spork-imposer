// SPDX-License-Identifier: GPL-3.0-or-later

//! The export flow of `file.export` once the checks are in (`docs/specs/ui/panels-domain.md`
//! 11.4): the popover of the findings at the export button, the target folder, the question about
//! files that exist, the start with the revision it exports, and the end with its toast, the
//! export line of the panel Ausgabe and one announcement each for the start and the end.

use std::collections::BTreeMap;
use std::path::Path;

use egui::{Align2, Area, Context, Frame, Id, Key, Margin, Order, Stroke, Vec2};
use spork_model::output::FileConflict;
use spork_model::{Issue, Severity};
use spork_session::{DocId, Response, RpcError, SliceData, TaskId};

use super::{Kind, Out, Shell};
use crate::design::Tokens;
use crate::design::tokens::{radius, space};
use crate::panels::output::model::ExportLine;
use crate::session::TaskStatus;
use crate::shell::files::Prompt;
use crate::shell::toasts::Action;

/// How many findings the popover lists.
pub const LISTED: usize = 5;

/// What the export flow keeps between two frames.
#[derive(Debug, Default)]
pub(super) struct ExportState {
    /// The popover of the checks at the export button.
    pub(super) popover: Option<Popover>,
    /// The export line of each document.
    pub(super) lines: BTreeMap<DocId, ExportLine>,
    /// How often the export line of each document announced itself: once when an export
    /// begins, once when it ends (11.4 Nr. 8).
    pub(super) announced: BTreeMap<DocId, u32>,
    /// The documents whose export was sent and not yet accepted: its end is told here, not as
    /// the toast of any other task (the answer and the end can come in the same frame).
    pub(super) starting: std::collections::BTreeSet<DocId>,
}

impl ExportState {
    /// The task is the export of a document that this flow follows.
    pub(super) fn follows(&self, doc: Option<DocId>, kind: &str, task: TaskId) -> bool {
        (kind == "export" && doc.is_some_and(|doc| self.starting.contains(&doc)))
            || self
                .lines
                .values()
                .any(|line| matches!(line, ExportLine::Running { task: t, .. } if *t == task))
    }
}

/// The popover of the checks: errors stop the export, warnings ask.
#[derive(Clone, Debug)]
pub(super) struct Popover {
    /// The document.
    pub(super) doc: DocId,
    /// The findings name errors: there is no "export anyway".
    pub(super) blocked: bool,
    /// How many errors (or warnings) there are.
    pub(super) count: usize,
    /// The first of them.
    pub(super) issues: Vec<Issue>,
    /// The newest revision the app knew when the findings were shown: a job changed since is
    /// checked again before it is exported.
    pub(super) revision: u64,
}

/// What the user chose in the popover.
enum Choice {
    Close,
    Anyway,
    AnywayAndStopChecking,
    Issue(usize),
    AllChecks,
}

impl Shell {
    /// The findings of the export of `doc` are in and belong to its newest revision.
    pub(super) fn export_with_findings(&mut self, ctx: &Context, doc: DocId, issues: &[Issue]) {
        let of = |severity: Severity| -> Vec<Issue> {
            issues
                .iter()
                .filter(|issue| issue.severity == severity)
                .cloned()
                .collect()
        };
        let revision = self.known_revision(doc);
        let errors = of(Severity::Error);
        if !errors.is_empty() {
            self.exports.popover = Some(Popover {
                doc,
                blocked: true,
                count: errors.len(),
                issues: errors.into_iter().take(LISTED).collect(),
                revision,
            });
            return;
        }
        let warnings = of(Severity::Warning);
        if !warnings.is_empty() && self.connection.state().settings.check_before_export {
            self.exports.popover = Some(Popover {
                doc,
                blocked: false,
                count: warnings.len(),
                issues: warnings.into_iter().take(LISTED).collect(),
                revision,
            });
            return;
        }
        self.export_target(ctx, doc);
    }

    /// The folder of the export: the target folder of the document, else the folder of the job
    /// file; a job without a file and without a target folder asks for one.
    pub(super) fn export_target(&mut self, ctx: &Context, doc: DocId) {
        let chosen = self.view_states.output_dir(Some(doc)).map(str::to_owned);
        let beside = self
            .connection
            .state()
            .document(doc)
            .and_then(|info| info.path.as_deref())
            .and_then(|path| Path::new(path).parent())
            .filter(|dir| !dir.as_os_str().is_empty())
            .map(|dir| dir.to_string_lossy().into_owned());
        match chosen.or(beside) {
            Some(dir) => self.export_to(doc, dir),
            None => self.ask_export_folder(ctx, doc),
        }
    }

    /// The export goes to `dir`. The job is read fresh first: the cached slice may be gone or
    /// older, and a job that asks about files that exist must not write without asking.
    pub(super) fn export_to(&mut self, doc: DocId, dir: String) {
        self.ask_export_job(doc, dir);
    }

    /// The job of an export is in: a job that asks about files that exist has the file list of
    /// `dir` looked at first.
    pub(super) fn export_job_known(
        &mut self,
        doc: DocId,
        dir: String,
        result: Result<Response, RpcError>,
    ) {
        let (asks, exports) = match result {
            Ok(Response::Slice {
                data: SliceData::Job { job },
                ..
            }) => {
                let e = &job.exports;
                let exports = e.jdf.is_some()
                    || e.cip3.is_some()
                    || e.cut_data.is_some()
                    || e.report.is_some();
                (job.output.on_conflict == FileConflict::Ask, exports)
            }
            Ok(_) => (true, true),
            Err(error) => {
                self.connection.state_mut().report(error);
                return;
            }
        };
        if self.connection.state().document(doc).is_none() {
            return;
        }
        if asks {
            self.ask_output_files(doc, dir, exports);
        } else {
            self.start_export(doc, dir, None);
        }
    }

    /// The file list of the folder of the export is in: files that exist are asked about.
    /// Without them, `ask` writes as `number` would (11.4 Nr. 4): a file that appears in the
    /// meantime is not lost.
    pub(super) fn export_files_known(
        &mut self,
        doc: DocId,
        dir: String,
        exports: bool,
        result: Result<Response, RpcError>,
    ) {
        let files = match result {
            Ok(Response::Slice {
                data: SliceData::OutputFiles { files },
                ..
            }) => files,
            Ok(_) => Vec::new(),
            Err(error) => {
                self.connection.state_mut().report(error);
                return;
            }
        };
        if self.connection.state().document(doc).is_none() {
            return;
        }
        let existing: Vec<String> = files
            .into_iter()
            .filter(|file| file.exists)
            .map(|file| file.name)
            .collect();
        if existing.is_empty() {
            self.start_export(doc, dir, Some(FileConflict::Number));
        } else {
            self.open_prompt(Prompt::Conflict {
                doc,
                dir: Some(dir),
                files: existing,
                exports,
            });
        }
    }

    /// The session accepted the export of `doc`: it writes `revision`.
    pub(super) fn export_started(&mut self, doc: DocId, task: TaskId, revision: u64) {
        self.exports.starting.remove(&doc);
        self.exports
            .lines
            .insert(doc, ExportLine::Running { task, revision });
        *self.exports.announced.entry(doc).or_default() += 1;
    }

    /// The export of a document ended: the toast, the line and the announcement; with
    /// "Nach Export öffnen mit" the first PDF opens in the chosen application.
    pub(super) fn follow_exports(&mut self, ctx: &Context) {
        let mut ended = Vec::new();
        for (doc, line) in &self.exports.lines {
            let ExportLine::Running { task, revision } = line else {
                continue;
            };
            match self.connection.state().tasks.get(*task) {
                Some(found) if !found.is_running() => {
                    ended.push((*doc, *revision, Some(found.status.clone())));
                }
                Some(_) => {}
                // Cleared from the list before its end was seen: the line does not stay
                // "läuft" for ever.
                None => ended.push((*doc, *revision, None)),
            }
        }
        for (doc, revision, status) in ended {
            *self.exports.announced.entry(doc).or_default() += 1;
            let Some(status) = status else {
                self.exports.lines.remove(&doc);
                continue;
            };
            match status {
                TaskStatus::Done { files, .. } => {
                    let time = jiff::Zoned::now().strftime("%H:%M").to_string();
                    self.exports.lines.insert(
                        doc,
                        ExportLine::Done {
                            revision,
                            time,
                            files: files.len(),
                        },
                    );
                    self.toast_written(&files);
                    self.open_after_export(&files);
                }
                TaskStatus::Failed(error) => {
                    let text = super::error_text(&self.texts, &error);
                    self.toasts.push(Kind::Error, text, None);
                    self.exports.lines.insert(doc, ExportLine::Failed { error });
                }
                TaskStatus::Cancelled => {
                    self.exports.lines.remove(&doc);
                    let text = self.texts.get("ui-export-cancelled");
                    self.toasts.push(Kind::Info, text, None);
                }
                TaskStatus::Running => {}
            }
            ctx.request_repaint();
        }
    }

    /// "12 Dateien geschrieben" with "In Ordner zeigen" and "Öffnen".
    fn toast_written(&mut self, files: &[String]) {
        let count = files.len().to_string();
        let text = self.texts.fmt("ui-export-written", &[("count", &count)]);
        let reveal = files.first().map(|file| Action {
            label: self.texts.get("ui-export-reveal"),
            then: Out::Reveal(file.clone()),
        });
        let id = self.toasts.push(Kind::Success, text, reveal);
        if let Some(pdf) = first_pdf(files) {
            self.toasts.add_second(
                id,
                Action {
                    label: self.texts.get("ui-export-open"),
                    then: Out::Open(pdf.to_owned()),
                },
            );
        }
    }

    fn open_after_export(&mut self, files: &[String]) {
        let program = self
            .connection
            .state()
            .settings
            .open_after_export
            .clone()
            .filter(|p| !p.trim().is_empty());
        if let (Some(program), Some(pdf)) = (program, first_pdf(files)) {
            self.open_with(&program, pdf);
        }
    }

    /// The popover of the checks, next to the export button; not modal. Called once per frame.
    pub(super) fn export_popover(&mut self, ctx: &Context, t: &Tokens, out: &mut Vec<Out>) {
        let Some(popover) = self.exports.popover.clone() else {
            return;
        };
        if self.connection.state().document(popover.doc).is_none() {
            self.exports.popover = None;
            return;
        }
        let anchor = crate::panels::output::export_button(ctx);
        let area = Area::new(Id::unique("export-popover")).order(Order::Foreground);
        let area = match anchor {
            Some(rect) => area.fixed_pos(rect.left_bottom() + Vec2::new(0.0, space::S1)),
            None => area.anchor(Align2::RIGHT_TOP, Vec2::new(-space::S4, 80.0)),
        };
        let mut choice = None;
        area.show(ctx, |ui| {
            Frame::new()
                .fill(t.surface_2)
                .stroke(Stroke::new(1.0, t.border_strong))
                .corner_radius(radius::CARD)
                .inner_margin(Margin::same(space::S3 as i8))
                .show(ui, |ui| {
                    ui.set_max_width(360.0);
                    choice = self.popover_content(ui, &popover);
                });
        });
        if choice.is_none() && ctx.input(|i| i.key_pressed(Key::Escape)) {
            choice = Some(Choice::Close);
        }
        let Some(choice) = choice else {
            return;
        };
        self.exports.popover = None;
        let doc = popover.doc;
        // The job changed while the popover was open: its findings are of an older revision,
        // so the checks run again on what would be exported.
        let changed = self.known_revision(doc) > popover.revision;
        match choice {
            Choice::Close => {}
            Choice::Anyway if changed => self.export_file(doc),
            Choice::Anyway => self.export_target(ctx, doc),
            Choice::AnywayAndStopChecking => {
                let mut settings = self.connection.state().settings.clone();
                settings.check_before_export = false;
                self.connection.send(spork_session::Request::SetSettings {
                    settings: Box::new(settings),
                });
                if changed {
                    self.export_file(doc);
                } else {
                    self.export_target(ctx, doc);
                }
            }
            Choice::Issue(at) => {
                // The place is shown in the active document: the one whose export was refused.
                out.push(Out::Activate(doc));
                if let (Some(issue), Some(store)) = (
                    popover.issues.get(at),
                    self.connection.state().store_of(doc),
                ) {
                    crate::panels::issues::go_to(ctx, doc, store, issue, out);
                }
            }
            Choice::AllChecks => {
                // The issues panel shows the active document: the one whose export was refused.
                out.push(Out::Activate(doc));
                out.push(Out::Run(crate::commands::invocation::Invocation::with(
                    "window.panel",
                    serde_json::json!({ "panel": "issues" }),
                )));
            }
        }
    }

    fn popover_content(&self, ui: &mut egui::Ui, popover: &Popover) -> Option<Choice> {
        let texts = &self.texts;
        let count = popover.count.to_string();
        let title = if popover.blocked {
            texts.fmt("ui-export-blocked", &[("count", &count)])
        } else {
            texts.fmt("ui-export-warnings", &[("count", &count)])
        };
        let mut choice = None;
        ui.label(egui::RichText::new(title).strong());
        ui.add_space(space::S1);
        for (at, issue) in popover.issues.iter().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.label(texts.issue(issue));
                if popover.blocked && ui.link(texts.get("panel-issues-jump")).clicked() {
                    choice = Some(Choice::Issue(at));
                }
            });
        }
        if popover.count > popover.issues.len() {
            let more = (popover.count - popover.issues.len()).to_string();
            ui.label(texts.fmt("ui-file-conflict-more", &[("count", &more)]));
        }
        ui.add_space(space::S2);
        ui.horizontal_wrapped(|ui| {
            if popover.blocked {
                if ui.button(texts.get("ui-export-all-checks")).clicked() {
                    choice = Some(Choice::AllChecks);
                }
                if ui.button(texts.get("ui-export-close")).clicked() {
                    choice = Some(Choice::Close);
                }
            } else {
                if ui.button(texts.get("ui-export-anyway")).clicked() {
                    choice = Some(Choice::Anyway);
                }
                if ui.button(texts.get("ui-file-cancel")).clicked() {
                    choice = Some(Choice::Close);
                }
                if ui.button(texts.get("ui-export-stop-checking")).clicked() {
                    choice = Some(Choice::AnywayAndStopChecking);
                }
            }
        });
        choice
    }
}

/// The first PDF of the files an export wrote.
fn first_pdf(files: &[String]) -> Option<&str> {
    files.iter().map(String::as_str).find(|file| {
        Path::new(file)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_pdf_is_the_one_opened() {
        let files = ["/out/job.jdf".to_owned(), "/out/a.PDF".to_owned()];
        assert_eq!(first_pdf(&files), Some("/out/a.PDF"));
        assert_eq!(first_pdf(&files[..1]), None);
    }
}
