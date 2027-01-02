// SPDX-License-Identifier: GPL-3.0-or-later

//! The group "General": language, unit, check before export, default assets, recent files.

use egui::{Label, RichText, Ui};
use spork_model::{AssetId, AssetKind};
use spork_session::{AssetInfo, Language, Units};

use super::{Cx, Field};
use crate::design::{size, space};
use crate::inspector::fields::{
    AssetField, AssetItem, Choice, Row, Segment, Segmented, Select, Switch,
};
use crate::shell::chrome::Out;

pub(super) fn show(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let texts = cx.env.texts;
    if cx.wants(Field::Language) {
        let labels = [
            texts.get("settings-language-system"),
            texts.get("settings-language-de"),
            texts.get("settings-language-en"),
        ];
        let options: Vec<Choice<'_>> = labels.iter().map(|l| Choice::new(l)).collect();
        let selected = match cx.settings.language {
            None => 0,
            Some(Language::De) => 1,
            Some(Language::En) => 2,
        };
        let label = texts.get("settings-language");
        let spec = Row {
            label: &label,
            ..Row::default()
        };
        if let Some(i) =
            Select::new("settings-language", &options, Some(selected)).show(ui, &cx.ctx, &spec)
        {
            cx.settings.language = [None, Some(Language::De), Some(Language::En)][i];
        }
    }
    if cx.wants(Field::Units) {
        let all = [Units::Mm, Units::Cm, Units::In, Units::Pt];
        let segments = ["mm", "cm", "in", "pt"].map(|label| Segment { label, icon: None });
        let selected = all.iter().position(|u| *u == cx.settings.units);
        let label = texts.get("settings-units");
        let spec = Row {
            label: &label,
            ..Row::default()
        };
        if let Some(i) =
            Segmented::new("settings-units", &segments, selected).show(ui, &cx.ctx, &spec)
        {
            cx.settings.units = all[i];
        }
    }
    if cx.wants(Field::CheckBeforeExport) {
        let label = texts.get("settings-check-before-export");
        let spec = Row {
            label: &label,
            ..Row::default()
        };
        if let Some(on) = Switch::new(
            "settings-check-before-export",
            Some(cx.settings.check_before_export),
        )
        .show(ui, &cx.ctx, &spec)
        {
            cx.settings.check_before_export = on;
        }
    }
    if cx.wants(Field::DefaultPress) {
        let picked = asset(ui, cx, AssetKind::Press, "settings-default-press");
        if let Some(id) = picked {
            cx.settings.default_press = id;
        }
    }
    if cx.wants(Field::DefaultPaper) {
        let picked = asset(ui, cx, AssetKind::Paper, "settings-default-paper");
        if let Some(id) = picked {
            cx.settings.default_paper = id;
        }
    }
    if cx.wants(Field::RecentFiles) {
        recent(ui, cx);
    }
    if cx.wants(Field::Confirmations) {
        ui.add_space(space::S2);
        let button = egui::Button::new(texts.get("ui-settings-confirmations-reset"));
        if ui
            .add_enabled(!cx.env.confirmations.is_empty(), button)
            .clicked()
        {
            cx.out.push(Out::ForgetAnswers);
        }
    }
}

/// The asset field of a kind. Returns what was picked: `Some(None)` for "none".
fn asset(
    ui: &mut Ui,
    cx: &mut Cx<'_, '_>,
    kind: AssetKind,
    label_key: &str,
) -> Option<Option<AssetId>> {
    let texts = cx.env.texts;
    let list = cx.env.state.assets_of(kind);
    if list.is_none() {
        cx.out.push(Out::LoadAssets(kind));
    }
    let mut items = vec![AssetItem {
        id: String::new(),
        name: texts.get("field-asset-none"),
        favourite: false,
    }];
    items.extend(
        list.unwrap_or_default()
            .iter()
            .filter(|a: &&AssetInfo| !a.hidden)
            .map(|a| AssetItem {
                id: a.reference.id.as_str().to_owned(),
                name: crate::panels::library::model::shown_name(texts, a),
                favourite: false,
            }),
    );
    let current = match kind {
        AssetKind::Press => cx.settings.default_press.as_ref(),
        _ => cx.settings.default_paper.as_ref(),
    }
    .map_or("", AssetId::as_str)
    .to_owned();
    let label = texts.get(label_key);
    let spec = Row {
        label: &label,
        ..Row::default()
    };
    let picked = AssetField::new(label_key, &items, Some(&current)).show(ui, &cx.ctx, &spec)?;
    Some(AssetId::new(picked).ok())
}

/// The list of the files opened last, with "Clear list".
fn recent(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let texts = cx.env.texts;
    let t = cx.env.t;
    ui.add_space(space::S1);
    ui.label(
        RichText::new(texts.get("settings-recent-files"))
            .size(size::SM)
            .color(t.text_secondary),
    );
    if cx.settings.recent_files.is_empty() {
        ui.label(RichText::new(texts.get("settings-recent-empty")).color(t.text_secondary));
        return;
    }
    for path in &cx.settings.recent_files {
        ui.add(Label::new(path.as_str()).truncate());
    }
    if ui
        .button(texts.get("settings-recent-clear"))
        .on_hover_text(texts.get("settings-recent-clear-hint"))
        .clicked()
    {
        cx.settings.recent_files.clear();
    }
}
