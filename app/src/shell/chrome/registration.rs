// SPDX-License-Identifier: GPL-3.0-or-later

//! What the actions of the panel "Passerkorrektur" need the state of the app for
//! (`docs/specs/ui/panels-domain.md` 13.4): the system dialog and the export of the test sheet,
//! the calculation and saving the correction in the press.

use std::path::{Path, PathBuf};

use egui::Context;
use spork_model::{Asset, AssetRef, LayoutId};
use spork_session::{DocId, LibraryLayer, RegistrationReading, Request, Response, TaskSpec};

use super::{LibraryOp, Out, Shell};
use crate::panels::registration::{self, model};
use crate::session::PressSaved;
use crate::shell::files::{Ask, Kind, Purpose};
use crate::shell::toasts::{Action, Kind as ToastKind};

/// How long the toast that offers "Undo" stays, in seconds.
const UNDO_SECONDS: f32 = 10.0;

/// `path` with `.pdf` when it names no other extension.
fn with_pdf(path: &Path) -> PathBuf {
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
    {
        return path.to_path_buf();
    }
    let mut name = path.as_os_str().to_owned();
    name.push(".pdf");
    PathBuf::from(name)
}

impl Shell {
    /// "Testbogen exportieren…": asks for the file.
    pub(super) fn pick_registration_sheet(&mut self, ctx: &Context, doc: DocId, layout: LayoutId) {
        if self.busy_with_files() {
            return;
        }
        let ask = Ask {
            purpose: Purpose::RegistrationSheet(doc, layout),
            kind: Kind::SavePdf,
            title: self.texts.get("ui-file-dialog-registration"),
            dir: self.start_dir(Some(doc)),
            name: Some(self.texts.get("panel-registration-file-name")),
        };
        self.ask_dialog(ctx, ask);
    }

    /// Starts the export and tells the panel which correction the sheet is printed with.
    pub(super) fn export_registration_sheet(
        &mut self,
        ctx: &Context,
        doc: DocId,
        layout: LayoutId,
        path: &Path,
    ) {
        let printed = self.printed_with(doc, layout);
        let file = with_pdf(path).to_string_lossy().into_owned();
        let spec = TaskSpec::ExportRegistrationTest { doc, layout, file };
        let ctx = ctx.clone();
        self.connection.start_task_then(spec, move |task| {
            if let (Some(task), Some(printed)) = (task, printed) {
                registration::exported(&ctx, doc, layout, printed, Some(task));
            }
        });
    }

    /// The correction and the sheet setup the test sheet is printed with.
    fn printed_with(&self, doc: DocId, layout: LayoutId) -> Option<model::Printed> {
        let state = self.connection.state();
        let (job, _) = crate::panels::frame::job_of(state.store_of(doc)?)?;
        let found = job.layouts.iter().find(|l| l.id == layout)?;
        let press = match found.sheet.press.as_ref() {
            None => None,
            Some(id) => match job.overrides.presses.get(id) {
                Some(press) => Some(press),
                None => {
                    let reference = AssetRef::new(spork_model::AssetKind::Press, id.clone());
                    // While the press is on its way the correction is not known.
                    match state.asset(&reference)? {
                        Some((Asset::Press(press), _)) => Some(press),
                        _ => None,
                    }
                }
            },
        };
        let press = press.and_then(|p| p.back_registration);
        Some(model::Printed {
            offset: model::effective(found.sheet.back_registration, press).1,
            sheet: found.sheet.clone(),
        })
    }

    /// "Berechnen": the answer goes into the state under `ticket`.
    pub(super) fn calibrate(
        &mut self,
        doc: DocId,
        layout: LayoutId,
        readings: Vec<RegistrationReading>,
        ticket: u64,
    ) {
        self.connection
            .state_mut()
            .calibrations
            .retain(|(of, _), _| *of != doc);
        self.connection.request(
            Request::CalibrateRegistration {
                doc,
                layout,
                readings,
            },
            move |state, result| {
                let answer = match result {
                    Ok(Response::Registration { offset, residual }) => Ok((offset, residual)),
                    Ok(_) => return,
                    Err(error) => Err(error),
                };
                state.calibrations.insert((doc, ticket), answer);
            },
        );
    }

    /// "In der Presse speichern": the changed press goes into the user library.
    pub(super) fn save_registration_press(
        &mut self,
        asset: Box<Asset>,
        previous: Box<Asset>,
        layer: LibraryLayer,
        job_copy: bool,
    ) {
        self.connection.request(
            Request::SaveAsset {
                asset,
                layer: LibraryLayer::User,
            },
            move |state, result| match result {
                Ok(_) => {
                    state.forget_library();
                    state.press_saves.push(PressSaved {
                        previous,
                        layer,
                        job_copy,
                    });
                }
                Err(error) => state.report(error),
            },
        );
    }

    /// A toast with "Undo" for each correction saved in a press. A press that came from the
    /// user library is saved back; a copy made of another layer's press is deleted again.
    pub(super) fn follow_press_saves(&mut self) {
        let saved = std::mem::take(&mut self.connection.state_mut().press_saves);
        for PressSaved {
            previous,
            layer,
            job_copy,
        } in saved
        {
            let name = previous.name().to_owned();
            let mut text = self
                .texts
                .fmt("panel-registration-saved", &[("name", &name)]);
            if layer != LibraryLayer::User {
                text.push(' ');
                text.push_str(&self.texts.get("panel-registration-user-copy"));
            }
            if job_copy {
                text.push(' ');
                text.push_str(&self.texts.get("panel-registration-job-copy"));
            }
            let Asset::Press(press) = previous.as_ref() else {
                continue;
            };
            let reference = AssetRef::new(spork_model::AssetKind::Press, press.id.clone());
            let done = self.texts.get("panel-registration-restored");
            let op = if layer == LibraryLayer::User {
                LibraryOp::Save {
                    asset: previous,
                    layer: LibraryLayer::User,
                    done,
                    ticket: None,
                }
            } else {
                LibraryOp::Delete {
                    reference,
                    layer: LibraryLayer::User,
                    done,
                }
            };
            let action = Action {
                label: self.texts.get("panel-registration-undo"),
                then: Out::Library(op),
            };
            self.toasts
                .push_for(ToastKind::Success, text, Some(action), UNDO_SECONDS);
        }
    }
}
