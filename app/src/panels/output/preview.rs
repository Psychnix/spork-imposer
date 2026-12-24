// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Ausgabevorschau" (`docs/specs/ui/panels-domain.md` 11.3): the canvas of the window
//! in the fixed mode output preview, with a header line that picks a file of the file list and
//! shows its first sheet.

use egui::{Role, Ui, UiBuilder};
use spork_session::Slice;

use super::{files_of, show_file, target_dir};
use crate::canvas::host::force_output_preview;
use crate::design::{Tokens, space};
use crate::panels::frame;
use crate::shell::chrome::{Env, Out};

/// The panel: the file choice, then the canvas drawn by `work`.
pub fn show(
    ui: &mut Ui,
    env: &Env<'_>,
    work: &mut dyn FnMut(&mut Ui, &Tokens),
    out: &mut Vec<Out>,
) {
    if let Some(doc) = env.active {
        let dir = target_dir(env, doc);
        frame::want(ui.ctx(), doc, [Slice::OutputFiles { dir: dir.clone() }]);
        let files = env
            .state
            .store_of(doc)
            .and_then(|store| files_of(store, dir.as_deref()));
        ui.scope_builder(
            UiBuilder::new()
                .accessibility_role(Role::Toolbar)
                .accessibility_label(env.texts.get("panel-output-preview-title")),
            |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(space::S1);
                    let label = env.texts.get("panel-output-preview-file");
                    ui.label(&label);
                    let files = files.unwrap_or_default();
                    // The file that holds the sheet shown: the last one starting on the layout
                    // at or before it (a click in the panel Ausgabe or a step of the sheet
                    // changes it as well).
                    let mut chosen = env
                        .state
                        .view(doc)
                        .and_then(|view| {
                            let layout = view.active_layout?;
                            files.iter().rposition(|f| {
                                f.first_sheet.as_ref().is_some_and(|k| {
                                    k.layout == layout && k.index <= view.active_sheet
                                })
                            })
                        })
                        .unwrap_or(0);
                    let shown = files.get(chosen).map_or_else(
                        || env.texts.get("panel-output-preview-no-file"),
                        |f| f.name.clone(),
                    );
                    egui::ComboBox::from_id_salt(("output-preview-files", doc.0))
                        .selected_text(shown)
                        .width(280.0)
                        .show_ui(ui, |ui| {
                            for (i, file) in files.iter().enumerate() {
                                if ui.selectable_label(i == chosen, &file.name).clicked() {
                                    chosen = i;
                                    out.extend(show_file(doc, file));
                                }
                            }
                        })
                        .response
                        .on_hover_text(&label);
                });
            },
        );
        ui.separator();
    }
    force_output_preview(ui.ctx());
    work(ui, env.t);
}
