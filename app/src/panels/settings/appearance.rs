// SPDX-License-Identifier: GPL-3.0-or-later

//! The group "Appearance": theme, accent colour, density, scale, rulers.

use egui::{Rect, RichText, Role, Sense, Ui, WidgetInfo, vec2};
use spork_session::{Accent, Density, RulerBox, RulerCorner, Theme};

use super::{Cx, Field};
use crate::design::icons::{self, Icon};
use crate::design::{
    self, ACCENTS, AccentColours, Look, Status, accent_name_key, chrome, density_name_key, radius,
    size, space,
};
use crate::inspector::fields::row::focus_ring;
use crate::inspector::fields::{Choice, Row, Segment, Segmented, Select, Switch};

/// The scales on offer (`shell.md` 11), as factors.
pub(super) const SCALES: [f64; 8] = [0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];

pub(super) fn show(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let texts = cx.env.texts;
    if cx.wants(Field::Theme) {
        let all = [
            Theme::Dark,
            Theme::Light,
            Theme::System,
            Theme::HighContrast,
        ];
        let labels = [
            texts.get("settings-theme-dark"),
            texts.get("settings-theme-light"),
            texts.get("settings-theme-system"),
            texts.get("settings-theme-contrast"),
        ];
        let segments: Vec<Segment<'_>> = labels
            .iter()
            .map(|label| Segment { label, icon: None })
            .collect();
        let selected = all.iter().position(|t| *t == cx.settings.theme);
        let label = texts.get("settings-theme");
        let spec = Row {
            label: &label,
            ..Row::default()
        };
        if let Some(i) =
            Segmented::new("settings-theme", &segments, selected).show(ui, &cx.ctx, &spec)
        {
            cx.settings.theme = all[i];
        }
        if cx.settings.theme == Theme::System {
            hint(ui, cx, &texts.get("settings-theme-system-hint"));
        }
    }
    if cx.wants(Field::Accent) {
        accent_list(ui, cx);
    }
    if cx.wants(Field::Density) {
        let all = [Density::Standard, Density::Compact];
        let labels = all.map(|d| texts.get(density_name_key(d)));
        let segments: Vec<Segment<'_>> = labels
            .iter()
            .map(|label| Segment { label, icon: None })
            .collect();
        let selected = all.iter().position(|d| *d == cx.settings.density);
        let label = texts.get("settings-density");
        let spec = Row {
            label: &label,
            ..Row::default()
        };
        if let Some(i) =
            Segmented::new("settings-density", &segments, selected).show(ui, &cx.ctx, &spec)
        {
            cx.settings.density = all[i];
        }
    }
    if cx.wants(Field::UiScale) {
        scale(ui, cx);
    }
    if cx.wants(Field::RulerOrigin) {
        rulers(ui, cx);
    }
    if cx.wants(Field::ReduceMotion) {
        let label = texts.get("settings-reduce-motion");
        let spec = Row {
            label: &label,
            ..Row::default()
        };
        if let Some(on) = Switch::new("settings-reduce-motion", Some(cx.settings.reduce_motion))
            .show(ui, &cx.ctx, &spec)
        {
            cx.settings.reduce_motion = on;
        }
        hint(ui, cx, &texts.get("settings-reduce-motion-hint"));
    }
}

fn hint(ui: &mut Ui, cx: &Cx<'_, '_>, text: &str) {
    ui.label(
        RichText::new(text)
            .size(size::SM)
            .color(cx.env.t.text_secondary),
    );
}

/// The ten accents of the look in use: a swatch, the name, a check mark and, for an accent that
/// makes a status colour step aside, what changes.
fn accent_list(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let texts = cx.env.texts;
    let t = cx.env.t;
    let look = design::current_appearance(ui.ctx()).look;
    let current = look.accent_of(cx.settings.accent);
    ui.add_space(space::S1);
    ui.label(
        RichText::new(texts.get("settings-accent"))
            .size(size::SM)
            .color(t.text_secondary),
    );
    let look_name = texts.get(look.name_key());
    hint(
        ui,
        cx,
        &texts.fmt("settings-accent-hint", &[("look", &look_name)]),
    );
    let mut chosen = None;
    for accent in ACCENTS {
        let selected = accent == current;
        let name = texts.get(accent_name_key(accent));
        let note = accent.fallback_status().map(|status| {
            texts.get(match status {
                Status::Danger => "settings-accent-fallback-danger",
                Status::Warning => "settings-accent-fallback-warning",
                Status::Info => "settings-accent-fallback-info",
                Status::Success => "settings-accent-fallback-success",
            })
        });
        let width = ui.available_width().min(380.0);
        let (rect, response) = ui.allocate_exact_size(vec2(width, chrome::TARGET), Sense::click());
        let label = match &note {
            Some(note) => format!("{name}, {note}"),
            None => name.clone(),
        };
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, &label));
        paint_accent(
            ui,
            cx,
            rect,
            &response,
            accent,
            look,
            selected,
            &name,
            note.as_deref(),
        );
        if response.clicked() {
            chosen = Some(accent);
        }
    }
    if let Some(accent) = chosen {
        set_accent(cx, look, accent);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_accent(
    ui: &Ui,
    cx: &Cx<'_, '_>,
    rect: Rect,
    response: &egui::Response,
    accent: Accent,
    look: Look,
    selected: bool,
    name: &str,
    note: Option<&str>,
) {
    let t = cx.env.t;
    let painter = ui.painter();
    if selected || response.hovered() || response.has_focus() {
        painter.rect_filled(
            rect,
            radius::FIELD,
            if selected { t.surface_3 } else { t.surface_2 },
        );
    }
    if response.has_focus() {
        focus_ring(ui, response, rect);
    }
    let swatch = Rect::from_center_size(
        egui::pos2(rect.left() + space::S3 + 8.0, rect.center().y),
        vec2(16.0, 16.0),
    );
    painter.circle_filled(swatch.center(), 8.0, accent.line(look));
    painter.circle_stroke(
        swatch.center(),
        8.0,
        egui::Stroke::new(1.0, t.border_strong),
    );
    let x = swatch.right() + space::S2;
    let galley = painter.layout_no_wrap(
        name.to_owned(),
        design::semibold_font(size::MD),
        t.text_primary,
    );
    let name_right = x + galley.size().x;
    painter.galley(
        egui::pos2(x, rect.center().y - galley.size().y / 2.0),
        galley,
        t.text_primary,
    );
    if let Some(note) = note {
        painter.text(
            egui::pos2(name_right + space::S2, rect.center().y),
            egui::Align2::LEFT_CENTER,
            note,
            egui::FontId::proportional(size::SM),
            t.text_secondary,
        );
    }
    if selected {
        let mark = Rect::from_center_size(
            egui::pos2(rect.right() - space::S3 - 8.0, rect.center().y),
            vec2(16.0, 16.0),
        );
        icons::paint(painter, mark, Icon::Check, t.accent);
    }
}

/// The accent belongs to the look in use; high contrast uses the one of the dark look.
fn set_accent(cx: &mut Cx<'_, '_>, look: Look, accent: Accent) {
    match look {
        Look::Light => cx.settings.accent.light = accent,
        Look::Dark | Look::HighContrast => cx.settings.accent.dark = accent,
    }
}

/// The scale: the eight steps, and a value from the file that is none of them as a ninth.
fn scale(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let texts = cx.env.texts;
    let percent = |f: f64| format!("{} %", (f * 100.0).round());
    let mut values = SCALES.to_vec();
    let current = cx.settings.ui_scale;
    let found = values.iter().position(|s| (s - current).abs() < 0.005);
    let selected = found.unwrap_or_else(|| {
        values.push(current);
        values.len() - 1
    });
    let labels: Vec<String> = values.iter().map(|v| percent(*v)).collect();
    let options: Vec<Choice<'_>> = labels.iter().map(|l| Choice::new(l)).collect();
    let label = texts.get("settings-ui-scale");
    let spec = Row {
        label: &label,
        ..Row::default()
    };
    if let Some(i) =
        Select::new("settings-ui-scale", &options, Some(selected)).show(ui, &cx.ctx, &spec)
    {
        cx.settings.ui_scale = values[i];
    }
}

/// The ruler origin: what it measures from, and the corner that is zero.
fn rulers(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let texts = cx.env.texts;
    let boxes = [RulerBox::Sheet, RulerBox::Plate, RulerBox::Printable];
    let labels = [
        texts.get("settings-ruler-box-sheet"),
        texts.get("settings-ruler-box-plate"),
        texts.get("settings-ruler-box-printable"),
    ];
    let options: Vec<Choice<'_>> = labels.iter().map(|l| Choice::new(l)).collect();
    let selected = boxes
        .iter()
        .position(|b| *b == cx.settings.ruler_origin.area);
    let label = texts.get("settings-ruler-box");
    let spec = Row {
        label: &label,
        ..Row::default()
    };
    if let Some(i) = Select::new("settings-ruler-box", &options, selected).show(ui, &cx.ctx, &spec)
    {
        cx.settings.ruler_origin.area = boxes[i];
    }
    let corners = [RulerCorner::BottomLeft, RulerCorner::TopLeft];
    let labels = [
        texts.get("settings-ruler-corner-bottom-left"),
        texts.get("settings-ruler-corner-top-left"),
    ];
    let options: Vec<Choice<'_>> = labels.iter().map(|l| Choice::new(l)).collect();
    let selected = corners
        .iter()
        .position(|c| *c == cx.settings.ruler_origin.corner);
    let label = texts.get("settings-ruler-corner");
    let spec = Row {
        label: &label,
        ..Row::default()
    };
    if let Some(i) =
        Select::new("settings-ruler-corner", &options, selected).show(ui, &cx.ctx, &spec)
    {
        cx.settings.ruler_origin.corner = corners[i];
    }
}
