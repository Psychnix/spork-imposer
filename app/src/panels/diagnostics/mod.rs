// SPDX-License-Identifier: GPL-3.0-or-later

//! The page "Diagnosepaket" (`docs/specs/ui/files.md` 9.1, 9.3): the files of the package with
//! their size after redaction, a text preview of each, and "Speichern unter…". Nothing is sent.

use egui::{Id, RichText, ScrollArea, Ui};

use crate::design::{size, space};
use crate::shell::chrome::{Env, Out};
use crate::shell::support::Op;
use crate::texts::Texts;
use spork_i18n::Lang;

/// Most bytes of a text the preview shows.
const PREVIEW: usize = 64 * 1024;

/// Whether the panel is drawn for the first time since it was away, for the pages that renew
/// their content then.
pub(crate) fn appeared(ui: &Ui, what: &str) -> bool {
    let id = Id::unique(("panel-appeared", what, ui.ctx().viewport_id()));
    let pass = ui.ctx().cumulative_pass_nr();
    let last: Option<u64> = ui.data(|d| d.get_temp(id));
    ui.data_mut(|d| d.insert_temp(id, pass));
    last.is_none_or(|last| pass > last + 1)
}

/// `bytes` for the reader.
fn size_text(texts: &Texts, bytes: usize) -> String {
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    #[allow(clippy::cast_precision_loss)]
    let kb = bytes as f64 / 1000.0;
    let mut out = format!("{kb:.1} KB");
    if texts.lang() == Lang::De {
        out = out.replace('.', ",");
    }
    out
}

/// The beginning of `text` that the preview shows.
fn preview(text: &str) -> (&str, bool) {
    if text.len() <= PREVIEW {
        return (text, false);
    }
    let mut end = PREVIEW;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (&text[..end], true)
}

/// Draws the page.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    if appeared(ui, "diagnostics") {
        out.push(Out::Support(Op::DiagnosticsRefresh));
    }
    let texts = env.texts;
    let t = env.t;
    let page = &env.support.diagnostics;
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.label(
                RichText::new(texts.get("ui-diagnostics-intro"))
                    .size(size::SM)
                    .color(t.text_secondary),
            );
            ui.add_space(space::S2);
            ui.horizontal(|ui| {
                if ui.button(texts.get("ui-diagnostics-refresh")).clicked() {
                    out.push(Out::Support(Op::DiagnosticsRefresh));
                }
                let save = egui::Button::new(texts.get("ui-diagnostics-save"));
                let ready = !page.building && page.files.iter().any(|(_, taken)| *taken);
                if ui.add_enabled(ready, save).clicked() {
                    out.push(Out::Support(Op::DiagnosticsSave));
                }
            });
            ui.add_space(space::S2);
            if page.building {
                ui.label(texts.get("ui-diagnostics-building"));
            }
            for (index, (entry, taken)) in page.files.iter().enumerate() {
                ui.horizontal(|ui| {
                    let mut on = *taken;
                    let readable = entry.text.is_ok();
                    let check = ui.add_enabled(readable, egui::Checkbox::without_text(&mut on));
                    let name = ui.selectable_label(page.selected == Some(index), &entry.name);
                    let changed = check.changed();
                    check.labelled_by(name.id);
                    if changed {
                        out.push(Out::Support(Op::DiagnosticsCheck(index, on)));
                    }
                    if name.clicked() {
                        out.push(Out::Support(Op::DiagnosticsSelect(index)));
                    }
                    match &entry.text {
                        Ok(text) => {
                            ui.label(
                                RichText::new(size_text(texts, text.len())).color(t.text_secondary),
                            );
                        }
                        Err(why) => {
                            let text = texts.fmt("ui-diagnostics-unreadable", &[("reason", why)]);
                            ui.label(RichText::new(text).color(t.text_secondary));
                        }
                    }
                });
            }
            let shown = page
                .selected
                .and_then(|i| page.files.get(i))
                .and_then(|(e, _)| e.text.as_ref().ok().map(|text| (e, text)));
            if let Some((entry, text)) = shown {
                ui.add_space(space::S2);
                ui.label(RichText::new(&entry.name).strong());
                let (text, cut) = preview(text);
                ScrollArea::both()
                    .id_salt("diagnostics-preview")
                    .max_height(260.0)
                    .show(ui, |ui| {
                        ui.monospace(text);
                    });
                if cut {
                    ui.label(
                        RichText::new(texts.get("ui-diagnostics-cut")).color(t.text_secondary),
                    );
                }
            }
        });
}
