// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Ausgabevorschau" (`docs/specs/ui/panels-domain.md` 11.3): the canvas of the window
//! in the fixed mode output preview, with a header line that picks a file of the file list and
//! shows its first sheet.

use egui::{Role, Ui, UiBuilder};
use spork_geom::Side;
use spork_model::LayoutId;
use spork_model::output::SheetOrder;
use spork_session::Slice;

use super::{files_of, model, show_file, target_dir};
use crate::canvas::host::force_output_preview;
use crate::design::{Tokens, space};
use crate::panels::frame;
use crate::shell::chrome::{Env, Out};

/// The sheet a window shows: layout, sheet and side.
type Shown = (LayoutId, u32, Side);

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
                    // The file that holds the sheet shown, unless the user chose one while the
                    // same sheet is shown (a click in the panel Ausgabe or a step of the sheet
                    // changes it as well).
                    let id = ui.make_persistent_id(("output-preview-file", doc.0));
                    let here = env
                        .state
                        .view(doc)
                        .and_then(|v| v.active_layout.map(|l| (l, v.active_sheet, v.active_side)));
                    let descending = env
                        .state
                        .store_of(doc)
                        .and_then(frame::job_of)
                        .is_some_and(|(job, _)| job.output.sheet_order == SheetOrder::Descending);
                    let kept: Option<(usize, Option<Shown>)> = ui.data(|d| d.get_temp(id));
                    let chosen = match kept {
                        Some((i, at)) if at == here && i < files.len() => i,
                        _ => here
                            .and_then(|(layout, sheet, side)| {
                                model::file_of_sheet(files, layout, sheet, side, descending)
                            })
                            .unwrap_or(0),
                    };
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
                                    ui.data_mut(|d| d.insert_temp(id, (i, here)));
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
