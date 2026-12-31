// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel CLI-Befehlsgenerator (`docs/specs/hotfolder.md` 12.5): a template with its
//! parameters (as in the rule editor), input files and an output folder as real paths or
//! placeholders, and switches for `--json`, `--now` and `--profile` give the call of
//! `spork impose` to copy. It needs no hot folder service.

use egui::{RichText, Ui};

use crate::automation::cli::{CliForm, Placeholders};
use crate::automation::rules::RulesOp;
use crate::design::tokens::space;
use crate::panels::rule_editor::template_rows;
use crate::shell::chrome::{Env, Out};
use crate::texts::Texts;

/// The placeholders in the language of the program.
pub(crate) struct Empty {
    template: String,
    input: String,
    output: String,
}

impl Empty {
    /// As the generator takes them.
    pub(crate) fn get(&self) -> Placeholders<'_> {
        Placeholders {
            template: &self.template,
            input: &self.input,
            output: &self.output,
        }
    }
}

/// The placeholders for what the form leaves empty.
pub(crate) fn placeholders(texts: &Texts) -> Empty {
    Empty {
        template: texts.get("ui-cli-gen-template-placeholder"),
        input: texts.get("ui-cli-gen-input-placeholder"),
        output: texts.get("ui-cli-gen-output-placeholder"),
    }
}

/// Draws the panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let texts = env.texts;
    let t = env.t;
    let mut form = env.link.cli.clone();
    ui.add_space(space::S2);
    egui::ScrollArea::vertical()
        .id_salt("cli-generator-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            fields(ui, env, &mut form, out);
            ui.separator();
            let command = form.command(placeholders(texts).get(), cfg!(windows));
            ui.label(RichText::new(texts.get("ui-cli-gen-command")).strong());
            let mut shown = command.clone();
            ui.add(
                egui::TextEdit::multiline(&mut shown)
                    .code_editor()
                    .desired_rows(2)
                    .desired_width(f32::INFINITY),
            )
            .on_hover_text(texts.get("ui-cli-gen-command-hint"));
            ui.horizontal(|ui| {
                if ui.button(texts.get("ui-cli-gen-copy")).clicked() {
                    out.push(Out::Rules(RulesOp::CopyCli));
                }
                ui.label(
                    RichText::new(texts.get("ui-cli-gen-same-as-job"))
                        .small()
                        .color(t.text_secondary),
                );
            });
        });
    // Files dropped on the panel are inputs.
    let dropped: Vec<String> = ui.ctx().input(|i| {
        i.raw
            .dropped_files
            .iter()
            .map(|f| f.path().display().to_string())
            .filter(|p| !p.is_empty())
            .collect()
    });
    if !dropped.is_empty() && ui.ui_contains_pointer() {
        form.inputs.retain(|i| !i.trim().is_empty());
        form.inputs.extend(dropped);
    }
    if form != env.link.cli {
        out.push(Out::Rules(RulesOp::Cli(Box::new(form))));
    }
}

/// The template with its parameters, the files and the switches.
fn fields(ui: &mut Ui, env: &Env<'_>, form: &mut CliForm, out: &mut Vec<Out>) {
    let texts = env.texts;
    template_rows(
        ui,
        env,
        "cli-generator",
        &mut form.template,
        &mut form.params,
        out,
    );
    ui.add_space(space::S2);
    ui.horizontal(|ui| {
        ui.label(texts.get("ui-cli-gen-inputs"));
        if ui
            .button("…")
            .on_hover_text(texts.get("ui-cli-gen-input-pick"))
            .clicked()
        {
            out.push(Out::Rules(RulesOp::PickCliInput));
        }
        if ui.button(texts.get("ui-cli-gen-input-add")).clicked() {
            form.inputs.push(String::new());
        }
    });
    let mut gone = None;
    for (n, input) in form.inputs.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            if ui
                .button("✕")
                .on_hover_text(texts.get("ui-cli-gen-input-remove"))
                .clicked()
            {
                gone = Some(n);
            }
            ui.add(
                egui::TextEdit::singleline(input)
                    .hint_text(texts.get("ui-cli-gen-input-placeholder"))
                    .desired_width(f32::INFINITY),
            );
        });
    }
    if let Some(n) = gone {
        form.inputs.remove(n);
    }
    ui.horizontal(|ui| {
        let label = ui.label(texts.get("ui-cli-gen-output"));
        if ui
            .button("…")
            .on_hover_text(texts.get("ui-rules-dir-pick"))
            .clicked()
        {
            out.push(Out::Rules(RulesOp::PickCliOutput));
        }
        ui.add(
            egui::TextEdit::singleline(&mut form.output)
                .hint_text(texts.get("ui-cli-gen-output-placeholder"))
                .desired_width(f32::INFINITY),
        )
        .labelled_by(label.id);
    });
    ui.checkbox(&mut form.json, texts.get("ui-cli-gen-json"));
    switch_row(ui, texts, "ui-cli-gen-now", &mut form.now, now);
    switch_row(
        ui,
        texts,
        "ui-cli-gen-profile",
        &mut form.profile,
        String::new,
    );
}

/// A switch with the value it passes.
fn switch_row(
    ui: &mut Ui,
    texts: &Texts,
    key: &str,
    value: &mut Option<String>,
    start: fn() -> String,
) {
    ui.horizontal(|ui| {
        let mut on = value.is_some();
        if ui.checkbox(&mut on, texts.get(key)).changed() {
            *value = on.then(start);
        }
        if let Some(text) = value.as_mut() {
            ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
        }
    });
}

/// The time now, to the second, as `--now` takes it.
fn now() -> String {
    jiff::Timestamp::now()
        .round(jiff::Unit::Second)
        .map_or_else(|_| jiff::Timestamp::now().to_string(), |t| t.to_string())
}
