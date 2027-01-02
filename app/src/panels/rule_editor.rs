// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel Regel-Editor (`docs/specs/hotfolder.md` 12.2): a form over the fields of the
//! chosen `[[hotfolder]]` in the groups General, Input, Template, File names, Output and
//! Limits, variable data, post actions and error actions, and the page "Dienst" with the values
//! of `[service]`. Every change is checked against the whole draft after 300 ms (`validate_config`);
//! the findings stand under their field and in a list on top. "Datei testen" asks the service
//! how the hot folder would take a file; "Speichern" writes the draft over the file it was read
//! from and offers "Neu laden" or "Entwurf behalten" when that file changed meanwhile.

mod forms;

use std::collections::BTreeMap;
use std::path::PathBuf;

use egui::{Id, RichText, Ui};
use spork_automation::config::{DataRule, Done, HotfolderConfig, Mode};
use spork_automation::names::{self, Vars};
use spork_automation::{Finding, Severity};
use spork_model::library::ParamKind;

use crate::automation::link::Kind;
use crate::automation::rules::{ActionList, Dir, Rules, RulesOp};
use crate::design::tokens::{Tokens, space};
use crate::panels::hotfolders::common;
use crate::shell::chrome::{Env, Out};
use crate::texts::Texts;

/// The file name the live test of the file name variables starts with.
const SAMPLE_NAME: &str = "flyer_A4_100.pdf";

/// What the panel keeps between frames.
#[derive(Clone, Debug)]
struct Local {
    /// The sample name of the live test of the file name variables.
    sample: String,
    /// The text of the file patterns as typed, one per line: it keeps blank lines and spaces
    /// that the list of patterns drops, while it still gives that list.
    globs: Option<String>,
}

impl Default for Local {
    fn default() -> Self {
        Self {
            sample: SAMPLE_NAME.to_owned(),
            globs: None,
        }
    }
}

/// The file patterns of a text with one pattern per line; a comma belongs to its pattern, as
/// in `*.{pdf,PDF}`.
pub(crate) fn glob_list(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|g| !g.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Draws the panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let texts = env.texts;
    let t = env.t;
    let link = env.link;
    ui.add_space(space::S2);
    if link.live().is_none() && link.rules().is_none() {
        common::note(ui, t, &texts.get("ui-hotfolder-offline"));
        return;
    }
    if link.needs(Kind::Config) {
        out.push(Out::Automation(crate::automation::desk::Ask::Config));
    }
    let Some(rules) = link.rules() else {
        match link.failure(Kind::Config) {
            Some(error) => {
                ui.label(
                    RichText::new(texts.fmt("ui-hotfolder-config-unreadable", &[("error", error)]))
                        .color(t.danger),
                );
            }
            None => common::note(ui, t, &texts.get("ui-rules-unreadable")),
        }
        return;
    };
    let id = Id::unique("rule-editor");
    let mut local: Local = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    head(ui, env, rules, out);
    ui.separator();
    egui::ScrollArea::vertical()
        .id_salt("rule-editor-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            findings(ui, texts, t, rules.findings());
            if rules.service_page {
                let mut service = rules.service.clone();
                ui.add_enabled_ui(!rules.saving, |ui| {
                    forms::service(ui, env, &mut service, out);
                });
                if service != rules.service {
                    out.push(Out::Rules(RulesOp::ReplaceService(Box::new(service))));
                }
                return;
            }
            let Some(at) = rules.chosen.filter(|&at| at < rules.entries.len()) else {
                common::note(ui, t, &texts.get("ui-rules-choose"));
                return;
            };
            let mut config = rules.entries[at].config.clone();
            // The answer of a save becomes the draft: no changes while it is on its way.
            ui.add_enabled_ui(!rules.saving, |ui| {
                form(ui, env, rules, &mut config, &mut local, out);
            });
            if config != rules.entries[at].config {
                out.push(Out::Rules(RulesOp::Replace(at, Box::new(config))));
            }
            ui.separator();
            test(ui, texts, t, rules, out);
        });
    ui.data_mut(|d| d.insert_temp(id, local));
}

/// The chooser of the hot folder, the state of the draft and the buttons.
fn head(ui: &mut Ui, env: &Env<'_>, rules: &Rules, out: &mut Vec<Out>) {
    let texts = env.texts;
    let t = env.t;
    ui.horizontal(|ui| {
        let label = |entry: &spork_automation::config::Edited| {
            if entry.origin.is_none() {
                texts.fmt("ui-rules-new-entry", &[("name", &entry.config.name)])
            } else {
                entry.config.name.clone()
            }
        };
        let shown = if rules.service_page {
            texts.get("ui-rules-service-page")
        } else {
            rules
                .chosen
                .and_then(|at| rules.entries.get(at))
                .map_or_else(|| texts.get("ui-rules-none-chosen"), label)
        };
        egui::ComboBox::from_id_salt("rule-editor-chosen")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for (at, entry) in rules.entries.iter().enumerate() {
                    if ui
                        .selectable_label(
                            !rules.service_page && rules.chosen == Some(at),
                            label(entry),
                        )
                        .clicked()
                    {
                        out.push(Out::Rules(RulesOp::Pick(at)));
                    }
                }
                ui.separator();
                if ui
                    .selectable_label(rules.service_page, texts.get("ui-rules-service-page"))
                    .clicked()
                {
                    out.push(Out::Rules(RulesOp::ServicePage));
                }
            });
        if ui
            .add_enabled(
                !rules.saving,
                egui::Button::new(texts.get("ui-hotfolder-new")),
            )
            .clicked()
        {
            out.push(Out::Rules(RulesOp::New));
        }
    });
    let dirty = rules.dirty();
    let live = env.link.live().is_some();
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                dirty && !rules.saving && live,
                egui::Button::new(texts.get("ui-rules-save")),
            )
            .clicked()
        {
            out.push(Out::Rules(RulesOp::Save));
        }
        if ui
            .add_enabled(
                dirty && !rules.saving,
                egui::Button::new(texts.get("ui-rules-discard")),
            )
            .clicked()
        {
            out.push(Out::Rules(RulesOp::Discard));
        }
        let (key, colour) = if rules.saving {
            ("ui-rules-saving", t.text_secondary)
        } else if dirty {
            ("ui-rules-dirty", t.warning)
        } else {
            ("ui-rules-clean", t.text_secondary)
        };
        ui.label(RichText::new(texts.get(key)).color(colour));
    });
    if !live {
        ui.label(RichText::new(texts.get("ui-rules-offline")).color(t.warning));
    }
    if let Some(refused) = &rules.refused {
        ui.label(
            RichText::new(texts.fmt("ui-rules-save-failed", &[("error", refused)])).color(t.danger),
        );
    }
    if rules.conflict {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.label(RichText::new(texts.get("ui-rules-conflict")).color(t.danger));
            ui.horizontal(|ui| {
                if ui.button(texts.get("ui-rules-reload")).clicked() {
                    out.push(Out::Rules(RulesOp::Discard));
                }
                if ui
                    .add_enabled(
                        rules.newer.is_some(),
                        egui::Button::new(texts.get("ui-rules-keep")),
                    )
                    .clicked()
                {
                    out.push(Out::Rules(RulesOp::Keep));
                }
            });
        });
    } else if rules.newer.is_some() {
        ui.label(RichText::new(texts.get("ui-rules-moved")).color(t.warning));
    }
}

/// The findings of the last check, on top.
fn findings(ui: &mut Ui, texts: &Texts, t: &Tokens, findings: &[Finding]) {
    if findings.is_empty() {
        return;
    }
    for finding in findings {
        let mut line = common::finding_line(texts, finding);
        if let Some(name) = &finding.hotfolder {
            line = format!("{name}: {line}");
        }
        ui.label(RichText::new(line).color(colour(t, finding)));
    }
    ui.add_space(space::S2);
}

fn colour(t: &Tokens, finding: &Finding) -> egui::Color32 {
    if finding.severity == Severity::Error {
        t.danger
    } else {
        t.warning
    }
}

/// The findings of a field, under it.
fn field_findings(ui: &mut Ui, texts: &Texts, t: &Tokens, rules: &Rules, field: &str) {
    for finding in rules.field_findings(field) {
        ui.label(
            RichText::new(format!("⚠ {}", common::finding_line(texts, finding)))
                .small()
                .color(colour(t, finding)),
        );
    }
}

/// The groups of the form.
fn form(
    ui: &mut Ui,
    env: &Env<'_>,
    rules: &Rules,
    config: &mut HotfolderConfig,
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    let texts = env.texts;
    let t = env.t;
    let group = |ui: &mut Ui, key: &str, body: &mut dyn FnMut(&mut Ui)| {
        egui::CollapsingHeader::new(texts.get(key))
            .id_salt(key)
            .default_open(true)
            .show(ui, |ui| body(ui));
    };
    let finds = |ui: &mut Ui, field: &str| field_findings(ui, texts, t, rules, field);

    group(ui, "ui-rules-group-general", &mut |ui| {
        text_row(ui, texts, "ui-rules-name", &mut config.name);
        finds(ui, "name");
        ui.checkbox(&mut config.enabled, texts.get("ui-rules-enabled"));
    });

    group(ui, "ui-rules-group-input", &mut |ui| {
        dir_row(
            ui,
            texts,
            "ui-rules-input-dir",
            &mut config.input_dir,
            Dir::Input,
            out,
        );
        finds(ui, "input_dir");
        let mut globs = local
            .globs
            .take()
            .filter(|text| glob_list(text) == config.filter.glob)
            .unwrap_or_else(|| config.filter.glob.join("\n"));
        let changed = ui
            .horizontal(|ui| {
                let label = ui.label(texts.get("ui-rules-filter-glob"));
                ui.add(
                    egui::TextEdit::multiline(&mut globs)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY),
                )
                .labelled_by(label.id)
                .on_hover_text(texts.get("ui-rules-filter-glob-hint"))
                .changed()
            })
            .inner;
        if changed {
            config.filter.glob = glob_list(&globs);
        }
        local.globs = Some(globs);
        text_row(ui, texts, "ui-rules-filter-regex", &mut config.filter.regex);
        finds(ui, "filter");
        mode_row(ui, texts, &mut config.mode);
        finds(ui, "mode");
        ui.horizontal(|ui| {
            ui.label(texts.get("ui-rules-stability"));
            ui.add(
                egui::DragValue::new(&mut config.stability.interval_seconds)
                    .range(0.1..=3600.0)
                    .clamp_existing_to_range(false)
                    .speed(0.1)
                    .suffix(" s"),
            );
            ui.add(
                egui::DragValue::new(&mut config.stability.checks)
                    .range(1..=100)
                    .clamp_existing_to_range(false),
            )
            .on_hover_text(texts.get("ui-rules-stability-checks"));
            ui.add(
                egui::DragValue::new(&mut config.stability.max_wait_minutes)
                    .range(0.1..=10_080.0)
                    .clamp_existing_to_range(false)
                    .suffix(" min"),
            )
            .on_hover_text(texts.get("ui-rules-stability-wait"));
        });
        finds(ui, "stability");
        ui.checkbox(&mut config.polling_only, texts.get("ui-rules-polling-only"));
        number_row(
            ui,
            texts,
            "ui-rules-max-file",
            &mut config.max_file_mb,
            " MB",
        );
        finds(ui, "max_file_mb");
    });

    group(ui, "ui-rules-group-template", &mut |ui| {
        template_rows(
            ui,
            env,
            "rule-editor",
            &mut config.template,
            &mut config.params,
            out,
        );
        finds(ui, "template");
        finds(ui, "params");
        text_row(ui, texts, "ui-rules-profile", &mut config.profile);
        finds(ui, "profile");
    });

    group(ui, "ui-rules-group-names", &mut |ui| {
        text_row(
            ui,
            texts,
            "ui-rules-filename-vars",
            &mut config.filename_vars,
        );
        finds(ui, "filename_vars");
        text_row(ui, texts, "ui-rules-sample", &mut local.sample);
        if !config.filename_vars.is_empty() {
            match names::sample_params(&config.filename_vars, &local.sample) {
                Ok(found) if found.is_empty() => {
                    ui.label(
                        RichText::new(texts.get("ui-rules-sample-none")).color(t.text_secondary),
                    );
                }
                Ok(found) => {
                    let list = pairs(&found);
                    ui.label(
                        RichText::new(texts.fmt("ui-rules-sample-found", &[("params", &list)]))
                            .color(t.text_primary),
                    );
                }
                Err(error) => {
                    ui.label(RichText::new(error).small().color(t.danger));
                }
            }
        }
        ui.checkbox(&mut config.sidecar, texts.get("ui-rules-sidecar"));
    });

    group(ui, "ui-rules-group-output", &mut |ui| {
        dir_row(
            ui,
            texts,
            "ui-rules-output-dir",
            &mut config.output_dir,
            Dir::Output,
            out,
        );
        finds(ui, "output_dir");
        text_row(
            ui,
            texts,
            "ui-rules-output-pattern",
            &mut config.output_pattern,
        );
        if !config.output_pattern.is_empty() {
            let preview = pattern_preview(config, &local.sample);
            let (text, colour) = match preview {
                Ok(name) => (
                    texts.fmt("ui-rules-pattern-preview", &[("name", &name)]),
                    t.text_secondary,
                ),
                Err(finding) => (common::finding_line(texts, &finding), t.danger),
            };
            ui.label(RichText::new(text).small().color(colour));
        }
        finds(ui, "output_pattern");
        done_row(ui, texts, &mut config.done, out);
        finds(ui, "done");
        dir_row(
            ui,
            texts,
            "ui-rules-error-dir",
            &mut config.error_dir,
            Dir::Error,
            out,
        );
        finds(ui, "error_dir");
    });

    group(ui, "ui-rules-group-limits", &mut |ui| {
        ui.horizontal(|ui| {
            ui.label(texts.get("ui-rules-concurrency"));
            ui.add(
                egui::DragValue::new(&mut config.concurrency)
                    .range(1..=64)
                    .clamp_existing_to_range(false),
            );
        });
        finds(ui, "concurrency");
        ui.horizontal(|ui| {
            ui.label(texts.get("ui-rules-timeout"));
            ui.add(
                egui::DragValue::new(&mut config.timeout_minutes)
                    .range(0.1..=10_080.0)
                    .clamp_existing_to_range(false)
                    .suffix(" min"),
            );
        });
        finds(ui, "timeout_minutes");
        number_row(ui, texts, "ui-rules-memory", &mut config.memory_mb, " MB");
        finds(ui, "memory_mb");
    });

    group(ui, "ui-rules-group-data", &mut |ui| {
        data_rows(ui, texts, t, config, &local.sample);
        finds(ui, "data");
    });

    group(ui, "ui-rules-group-actions", &mut |ui| {
        forms::actions(ui, env, rules, ActionList::Post, config, out);
        ui.add_space(space::S2);
        forms::actions(ui, env, rules, ActionList::Error, config, out);
    });
}

/// Variable data: on or off, the file name of the data source and what it is for the sample.
fn data_rows(ui: &mut Ui, texts: &Texts, t: &Tokens, config: &mut HotfolderConfig, sample: &str) {
    let mut on = config.data.is_some();
    if ui
        .checkbox(&mut on, texts.get("ui-rules-data-on"))
        .changed()
    {
        config.data = on.then(|| DataRule {
            pattern: "{name}.csv".to_owned(),
        });
    }
    let Some(data) = config.data.as_mut() else {
        return;
    };
    text_row(ui, texts, "ui-rules-data-pattern", &mut data.pattern);
    let vars = sample_vars(config, sample);
    let Some(data) = config.data.as_ref() else {
        return;
    };
    let (text, colour) = match names::expand_data_pattern(&data.pattern, &vars) {
        Ok(name) => (
            texts.fmt(
                "ui-rules-data-preview",
                &[("sample", sample), ("name", &name)],
            ),
            t.text_secondary,
        ),
        Err(finding) => (common::finding_line(texts, &finding), t.danger),
    };
    ui.label(RichText::new(text).small().color(colour));
}

/// A labelled single-line text field; `true` when it changed.
fn text_row(ui: &mut Ui, texts: &Texts, key: &str, value: &mut String) -> bool {
    ui.horizontal(|ui| {
        let label = ui.label(texts.get(key));
        ui.add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY))
            .labelled_by(label.id)
            .changed()
    })
    .inner
}

/// A labelled whole number.
fn number_row(ui: &mut Ui, texts: &Texts, key: &str, value: &mut u64, suffix: &str) {
    ui.horizontal(|ui| {
        ui.label(texts.get(key));
        ui.add(
            egui::DragValue::new(value)
                .range(1..=1_048_576)
                .clamp_existing_to_range(false)
                .suffix(suffix),
        );
    });
}

/// A folder as text with a button for the system dialog.
fn dir_row(
    ui: &mut Ui,
    texts: &Texts,
    key: &str,
    value: &mut PathBuf,
    dir: Dir,
    out: &mut Vec<Out>,
) {
    ui.horizontal(|ui| {
        let label = ui.label(texts.get(key));
        if ui
            .button("…")
            .on_hover_text(texts.get("ui-rules-dir-pick"))
            .clicked()
        {
            out.push(Out::Rules(RulesOp::PickDir(dir)));
        }
        let mut text = value.display().to_string();
        if ui
            .add(egui::TextEdit::singleline(&mut text).desired_width(f32::INFINITY))
            .labelled_by(label.id)
            .changed()
        {
            *value = PathBuf::from(text);
        }
    });
}

/// One job per file, or per group with its quiet time and group expression.
fn mode_row(ui: &mut Ui, texts: &Texts, mode: &mut Mode) {
    ui.horizontal(|ui| {
        ui.label(texts.get("ui-rules-mode"));
        let batch = matches!(mode, Mode::Batch { .. });
        if ui
            .selectable_label(!batch, texts.get("ui-rules-mode-per-file"))
            .clicked()
        {
            *mode = Mode::PerFile;
        }
        if ui
            .selectable_label(batch, texts.get("ui-rules-mode-batch"))
            .clicked()
            && !batch
        {
            *mode = Mode::Batch {
                quiet_seconds: 30.0,
                group: None,
            };
        }
    });
    if let Mode::Batch {
        quiet_seconds,
        group,
    } = mode
    {
        ui.horizontal(|ui| {
            ui.label(texts.get("ui-rules-quiet"));
            ui.add(
                egui::DragValue::new(quiet_seconds)
                    .range(0.1..=86_400.0)
                    .clamp_existing_to_range(false)
                    .suffix(" s"),
            );
        });
        let mut text = group.clone().unwrap_or_default();
        if text_row(ui, texts, "ui-rules-group", &mut text) {
            *group = (!text.is_empty()).then_some(text);
        }
    }
}

/// "Delete" or a folder for the inputs of a finished job.
fn done_row(ui: &mut Ui, texts: &Texts, done: &mut Done, out: &mut Vec<Out>) {
    ui.horizontal(|ui| {
        ui.label(texts.get("ui-rules-done"));
        let delete = matches!(done, Done::Delete);
        if ui
            .selectable_label(!delete, texts.get("ui-rules-done-move"))
            .clicked()
            && delete
        {
            *done = Done::Dir(PathBuf::new());
        }
        if ui
            .selectable_label(delete, texts.get("ui-rules-done-delete"))
            .clicked()
        {
            *done = Done::Delete;
        }
    });
    if let Done::Dir(dir) = done {
        dir_row(ui, texts, "ui-rules-done-dir", dir, Dir::Done, out);
    }
}

/// The template from the library of the session, its parameters as fields by their kind, and
/// parameters that the template does not know.
pub(crate) fn template_rows(
    ui: &mut Ui,
    env: &Env<'_>,
    salt: &str,
    template: &mut String,
    params: &mut BTreeMap<String, String>,
    out: &mut Vec<Out>,
) {
    let texts = env.texts;
    let t = env.t;
    let templates = env.state.templates.as_deref();
    if templates.is_none() {
        out.push(Out::LoadTemplates);
    }
    let known =
        templates.and_then(|list| list.iter().find(|info| info.id.to_string() == *template));
    ui.horizontal(|ui| {
        let label = ui.label(texts.get("ui-rules-template"));
        let shown = known.map_or_else(
            || {
                if template.is_empty() {
                    texts.get("ui-rules-template-none")
                } else {
                    template.clone()
                }
            },
            |info| texts.library_name(info.layer, info.id.as_str(), &info.name),
        );
        egui::ComboBox::from_id_salt((salt, "template"))
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for info in templates.unwrap_or_default() {
                    let id = info.id.to_string();
                    let name = texts.library_name(info.layer, &id, &info.name);
                    if ui
                        .selectable_label(*template == id, name)
                        .on_hover_text(&id)
                        .clicked()
                    {
                        *template = id;
                    }
                }
            })
            .response
            .labelled_by(label.id);
    });
    text_row(ui, texts, "ui-rules-template-id", template);
    let parameters = known
        .map(|info| info.parameters.as_slice())
        .unwrap_or_default();
    for parameter in parameters {
        let mut value = params.get(&parameter.name).cloned().unwrap_or_default();
        let default = display(&parameter.default);
        let changed = ui
            .horizontal(|ui| {
                let label = ui.label(&parameter.label);
                match parameter.kind {
                    ParamKind::Bool => {
                        let mut on = if value.is_empty() {
                            switched_on(&default)
                        } else {
                            switched_on(&value)
                        };
                        let changed = ui.checkbox(&mut on, "").labelled_by(label.id).changed();
                        if changed {
                            value = on.to_string();
                        }
                        changed
                    }
                    ParamKind::Choice => {
                        let before = value.clone();
                        let shown = if value.is_empty() {
                            texts.fmt("ui-rules-param-default", &[("value", &default)])
                        } else {
                            value.clone()
                        };
                        egui::ComboBox::from_id_salt((salt, "param", &parameter.name))
                            .selected_text(shown)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut value,
                                    String::new(),
                                    texts.fmt("ui-rules-param-default", &[("value", &default)]),
                                );
                                for choice in &parameter.choices {
                                    let choice = display(choice);
                                    ui.selectable_value(&mut value, choice.clone(), choice);
                                }
                            });
                        value != before
                    }
                    ParamKind::Length
                    | ParamKind::Number
                    | ParamKind::Integer
                    | ParamKind::Text
                    | ParamKind::Asset => ui
                        .add(
                            egui::TextEdit::singleline(&mut value)
                                .hint_text(&default)
                                .desired_width(f32::INFINITY),
                        )
                        .labelled_by(label.id)
                        .changed(),
                }
            })
            .inner;
        if changed {
            if value.is_empty() {
                params.remove(&parameter.name);
            } else {
                params.insert(parameter.name.clone(), value);
            }
        }
    }
    let unknown: Vec<String> = params
        .keys()
        .filter(|name| !parameters.iter().any(|p| &p.name == *name))
        .cloned()
        .collect();
    for name in unknown {
        ui.horizontal(|ui| {
            ui.label(RichText::new(&name).color(t.warning))
                .on_hover_text(texts.get("ui-rules-param-unknown"));
            let mut value = params.get(&name).cloned().unwrap_or_default();
            if ui.text_edit_singleline(&mut value).changed() {
                params.insert(name.clone(), value);
            }
            if ui.button(texts.get("ui-rules-param-remove")).clicked() {
                params.remove(&name);
            }
        });
    }
}

/// A JSON value as the text of `--set` and of the configuration.
fn display(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// `name = value` pairs, comma separated.
fn pairs(values: &BTreeMap<String, String>) -> String {
    values
        .iter()
        .map(|(name, value)| format!("{name} = {value}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The output name for the sample name, as far as the hot folder fills it in.
fn pattern_preview(config: &HotfolderConfig, sample: &str) -> Result<String, Finding> {
    names::expand_pattern(&config.output_pattern, &sample_vars(config, sample))
}

/// The variables of spec 6.3 for the sample name, as far as the hot folder fills them in.
fn sample_vars(config: &HotfolderConfig, sample: &str) -> Vars {
    let path = std::path::Path::new(sample);
    let mut params = config.params.clone();
    if !config.filename_vars.is_empty()
        && let Ok(found) = names::sample_params(&config.filename_vars, sample)
    {
        params.extend(found);
    }
    Vars {
        name: path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
        ext: path
            .extension()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
        hotfolder: config.name.clone(),
        job_id: "0123456789abcdef".to_owned(),
        now: jiff::Timestamp::now().as_second(),
        params,
        ..Vars::default()
    }
}

/// "Datei testen": a path, the system dialog or a dropped file, and the answer as a sentence.
fn test(ui: &mut Ui, texts: &Texts, t: &Tokens, rules: &Rules, out: &mut Vec<Out>) {
    ui.label(RichText::new(texts.get("ui-rules-test")).strong());
    let dropped = ui.ctx().input(|i| {
        i.raw
            .dropped_files
            .iter()
            .map(|f| f.path().to_path_buf())
            .next()
    });
    if let Some(path) = dropped.filter(|_| ui.ui_contains_pointer()) {
        out.push(Out::Rules(RulesOp::TestPath(path.display().to_string())));
        out.push(Out::Rules(RulesOp::Test));
    }
    ui.horizontal(|ui| {
        if ui
            .button("…")
            .on_hover_text(texts.get("ui-rules-test-pick"))
            .clicked()
        {
            out.push(Out::Rules(RulesOp::PickTest));
        }
        let mut path = rules.test_path.clone();
        // Only a saved hot folder can be asked: the service knows no other.
        let saved = rules.chosen_saved_name().is_some();
        let edit = ui.add(
            egui::TextEdit::singleline(&mut path)
                .hint_text(texts.get("ui-rules-test-hint"))
                .desired_width(ui.available_width() - 80.0),
        );
        if edit.changed() {
            out.push(Out::Rules(RulesOp::TestPath(path.clone())));
        }
        let runnable = saved && !path.trim().is_empty();
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui
            .add_enabled(runnable, egui::Button::new(texts.get("ui-rules-test-run")))
            .clicked()
            || (enter && runnable)
        {
            out.push(Out::Rules(RulesOp::Test));
        }
    });
    if rules.dirty() {
        ui.label(
            RichText::new(texts.get("ui-rules-test-saved-only"))
                .small()
                .color(t.text_secondary),
        );
    }
    // The answer belongs to the saved hot folder the chosen entry came from.
    let Some((hotfolder, result)) = rules
        .test
        .as_ref()
        .filter(|(h, _)| rules.chosen_saved_name().as_deref() == Some(h.as_str()))
    else {
        return;
    };
    match result {
        Err(error) => {
            ui.label(
                RichText::new(texts.fmt("ui-rules-test-failed", &[("error", error)]))
                    .color(t.danger),
            );
        }
        Ok(answer) if answer.candidate => {
            ui.label(
                RichText::new(texts.fmt(
                    "ui-rules-test-taken",
                    &[("hotfolder", hotfolder), ("template", &answer.template)],
                ))
                .color(t.success),
            );
            for (name, value) in &answer.params {
                let origin = texts.get(&format!(
                    "ui-rules-origin-{}",
                    value.origin.replace('_', "-")
                ));
                ui.label(format!("{name} = {} ({origin})", value.value));
            }
            if let Some(sidecar) = &answer.sidecar {
                ui.label(texts.fmt("ui-rules-test-sidecar", &[("file", sidecar)]));
            }
            match &answer.outputs {
                Some(outputs) => {
                    for output in outputs {
                        ui.label(texts.fmt("ui-rules-test-output", &[("file", output)]));
                    }
                }
                None => {
                    ui.label(
                        RichText::new(texts.get("ui-rules-test-no-outputs"))
                            .color(t.text_secondary),
                    );
                }
            }
            for reason in &answer.reasons {
                ui.label(RichText::new(reason_text(texts, reason)).color(t.warning));
            }
        }
        Ok(answer) => {
            ui.label(RichText::new(texts.get("ui-rules-test-refused")).color(t.warning));
            for reason in &answer.reasons {
                ui.label(
                    RichText::new(format!("• {}", reason_text(texts, reason))).color(t.warning),
                );
            }
        }
    }
}

/// The text of a reason of `test_file`.
fn reason_text(texts: &Texts, reason: &str) -> String {
    let key = format!("ui-rules-reason-{reason}");
    if texts.has(&key) {
        texts.get(&key)
    } else {
        reason.to_owned()
    }
}

/// Reads a yes/no parameter with the spellings the template instantiation accepts.
fn switched_on(text: &str) -> bool {
    matches!(
        text.trim().to_lowercase().as_str(),
        "true" | "ja" | "1" | "yes" | "on"
    )
}

#[cfg(test)]
mod tests {
    use super::{glob_list, switched_on};

    #[test]
    fn yes_no_parameters_read_every_spelling_of_yes() {
        for text in ["true", "TRUE", "yes", "1", "on", " Ja "] {
            assert!(switched_on(text), "{text}");
        }
        for text in ["false", "no", "0", "off", "nein", ""] {
            assert!(!switched_on(text), "{text}");
        }
    }

    #[test]
    fn file_patterns_are_one_per_line_and_keep_their_commas() {
        assert_eq!(
            glob_list("*.{pdf,PDF}\n\n  *.tif  \n"),
            ["*.{pdf,PDF}".to_owned(), "*.tif".to_owned()]
        );
        assert!(glob_list("").is_empty());
    }
}
