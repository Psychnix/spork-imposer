// SPDX-License-Identifier: GPL-3.0-or-later

//! The page "Fehler melden" (`docs/specs/ui/files.md` 9.2, 9.3): what happened, the details the
//! app filled in, the text exactly as it is sent, and "Im Browser öffnen". Nothing leaves the
//! computer without that button.

use egui::{RichText, ScrollArea, TextEdit, Ui};

use crate::design::{size, space};
use crate::diagnostics::issue;
use crate::panels::diagnostics::appeared;
use crate::panels::frame;
use crate::shell::chrome::{Env, Out};
use crate::shell::support::Op;

/// Draws the page.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    if appeared(ui, "report-bug") {
        out.push(Out::Support(Op::ReportShown));
    }
    let texts = env.texts;
    let t = env.t;
    let report = &env.support.report;
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut what = report.what.clone();
            let label = ui.label(texts.get("ui-report-what"));
            let edit = TextEdit::multiline(&mut what)
                .desired_rows(5)
                .desired_width(f32::INFINITY);
            if ui.add(edit).labelled_by(label.id).changed() {
                out.push(Out::Support(Op::ReportWhat(what.clone())));
            }
            ui.add_space(space::S2);
            let mut details = report.details().to_owned();
            let label = ui.label(texts.get("ui-report-details"));
            let edit = TextEdit::multiline(&mut details)
                .desired_rows(5)
                .desired_width(f32::INFINITY);
            if ui.add(edit).labelled_by(label.id).changed() {
                out.push(Out::Support(Op::ReportDetails(details.clone())));
            }
            ui.add_space(space::S2);
            ui.label(
                RichText::new(texts.get("ui-report-attach"))
                    .size(size::SM)
                    .color(t.text_secondary),
            );
            frame::command_button(ui, env, "help.diagnostics", "ui-recovery-diagnostics", out);

            let sent = issue::prepare(
                &what,
                &details,
                &report.user,
                &report.host,
                issue::base_url(),
                &texts.get("ui-report-title-fallback"),
            );
            ui.add_space(space::S3);
            ui.label(RichText::new(texts.get("ui-report-preview")).strong());
            if sent.replaced > 0 {
                let count = sent.replaced.to_string();
                ui.label(texts.fmt("ui-report-replaced", &[("count", &count)]));
            }
            if sent.truncated {
                ui.label(texts.get("ui-report-cut"));
            }
            ScrollArea::vertical()
                .id_salt("report-preview")
                .max_height(200.0)
                .show(ui, |ui| {
                    ui.monospace(&sent.title);
                    ui.add_space(space::S1);
                    ui.monospace(&sent.body);
                });
            ui.add_space(space::S2);
            if ui.button(texts.get("ui-report-open")).clicked() {
                out.push(Out::Support(Op::ReportOpen));
            }
        });
}
