// SPDX-License-Identifier: GPL-3.0-or-later

//! The group "Checks": the severity of every finding the checks can make (`severity_overrides`).

use egui::scroll_area::ScrollBarVisibility;
use egui::{Label, RichText, ScrollArea, TextEdit, Ui};
use spork_model::{IssueCode, Severity};
use spork_session::SeverityOverride;

use super::{Cx, Field, cell, table_width};
use crate::commands::palette::fold;
use crate::design::{self, size, space};
use crate::inspector::fields::{Choice, combo};

/// The width of the column with the code.
const CODE: f32 = 190.0;
/// The width of the column with the severity of the user.
const OWN: f32 = 190.0;
/// The most height the table takes before it scrolls.
const HEIGHT: f32 = 360.0;

const OVERRIDES: [SeverityOverride; 4] = [
    SeverityOverride::Error,
    SeverityOverride::Warning,
    SeverityOverride::Info,
    SeverityOverride::Off,
];

fn severity_key(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "settings-severity-error",
        Severity::Warning => "settings-severity-warning",
        Severity::Info => "settings-severity-info",
    }
}

fn override_key(own: SeverityOverride) -> &'static str {
    match own {
        SeverityOverride::Error => "settings-severity-error",
        SeverityOverride::Warning => "settings-severity-warning",
        SeverityOverride::Info => "settings-severity-info",
        SeverityOverride::Off => "settings-severity-off",
    }
}

/// The text of a finding without the places of its values: "{ $sheet }" becomes "…".
pub(super) fn without_values(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut depth = 0_u32;
    for c in text.chars() {
        match c {
            '{' => {
                if depth == 0 {
                    out.push('…');
                }
                depth += 1;
            }
            '}' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// The codes that fit `query` (folded): by code or by text.
fn codes(cx: &Cx<'_, '_>, query: &str) -> Vec<IssueCode> {
    let texts = cx.env.texts;
    IssueCode::ALL
        .iter()
        .copied()
        .filter(|code| {
            query.is_empty()
                || fold(code.as_str()).contains(query)
                || fold(&without_values(&texts.get(&code.message_id()))).contains(query)
        })
        .collect()
}

pub(super) fn show(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    if !cx.wants(Field::Severity) {
        return;
    }
    let texts = cx.env.texts;
    let t = cx.env.t;
    ui.horizontal(|ui| {
        let label = ui.label(RichText::new(texts.get("settings-severity-search")).size(size::SM));
        let response = ui.add(
            TextEdit::singleline(&mut cx.sections.severity_search)
                .desired_width(240.0)
                .hint_text(texts.get("settings-search-hint")),
        );
        response.labelled_by(label.id);
    });
    ui.add_space(space::S2);
    let query = fold(cx.sections.severity_search.trim());
    let list = codes(cx, &query);
    if list.is_empty() {
        ui.label(RichText::new(texts.get("settings-severity-none")).color(t.text_secondary));
        return;
    }
    let gap = ui.spacing().item_spacing.x;
    let middle = (table_width(ui) - CODE - OWN - 2.0 * gap).max(40.0);
    let head = |text: String| RichText::new(text).size(size::SM).color(t.text_secondary);
    ui.horizontal(|ui| {
        cell(ui, CODE, 0.0, |ui| {
            ui.label(head(texts.get("settings-severity-code")));
        });
        cell(ui, middle, 0.0, |ui| {
            ui.label(head(texts.get("settings-severity-text")));
        });
        cell(ui, OWN, 0.0, |ui| {
            ui.label(head(texts.get("settings-severity-own")));
        });
    });
    let line = design::row_height(design::current_appearance(ui.ctx()).density);
    ScrollArea::vertical()
        .id_salt("settings-severity-rows")
        .max_height(HEIGHT)
        .auto_shrink([false, true])
        .scroll_bar_visibility(ScrollBarVisibility::AlwaysVisible)
        .show_rows(ui, line, list.len(), |ui, range| {
            for code in &list[range] {
                one(ui, cx, *code, line);
            }
        });
}

/// A row: the code, its text and the severity of the user.
fn one(ui: &mut Ui, cx: &mut Cx<'_, '_>, code: IssueCode, line: f32) {
    let texts = cx.env.texts;
    let t = cx.env.t;
    let default = texts.fmt(
        "settings-severity-use-default",
        &[(
            "severity",
            &texts.get(severity_key(code.default_severity())),
        )],
    );
    let key = code.as_str();
    let own = cx.settings.severity_overrides.get(key).copied();
    let selected = own.map_or(0, |o| {
        1 + OVERRIDES.iter().position(|x| *x == o).unwrap_or(0)
    });
    let own_labels: Vec<String> = OVERRIDES
        .iter()
        .map(|o| texts.get(override_key(*o)))
        .collect();
    let mut entries = vec![Choice::new(&default)];
    entries.extend(own_labels.iter().map(|l| Choice::new(l)));
    let mut picked = None;
    let gap = ui.spacing().item_spacing.x;
    let middle = (ui.available_width() - CODE - OWN - 2.0 * gap).max(40.0);
    ui.horizontal(|ui| {
        let mut code_label = None;
        cell(ui, CODE, line, |ui| {
            code_label =
                Some(ui.add(Label::new(RichText::new(key).monospace().size(size::SM)).truncate()));
        });
        cell(ui, middle, line, |ui| {
            let text = without_values(&texts.get(&code.message_id()));
            ui.add(Label::new(RichText::new(text).color(t.text_secondary)).truncate());
        });
        cell(ui, OWN, line, |ui| {
            let shown = if selected == 0 {
                default.clone()
            } else {
                own_labels[selected - 1].clone()
            };
            if let Some(code_label) = &code_label {
                picked = combo(
                    ui,
                    ui.make_persistent_id(("settings-severity", key)),
                    code_label,
                    &shown,
                    Some(selected),
                    &entries,
                    false,
                );
            }
        });
    });
    if let Some(i) = picked {
        if i == 0 {
            cx.settings.severity_overrides.remove(key);
        } else {
            cx.settings
                .severity_overrides
                .insert(key.to_owned(), OVERRIDES[i - 1]);
        }
    }
}
