// SPDX-License-Identifier: GPL-3.0-or-later

//! The page of the first start (`docs/specs/ui/files.md` 7.1), shown in place of the start
//! workspace while `first_run_done` is off. It is not modal: menus, palette and `file.open` stay
//! usable. Every choice takes effect at once. The update check is off unless the user switches
//! it on; the choice is only kept, nothing is asked from the network (ADR-0012).

use egui::{
    Align2, Context, FontId, Id, Key, Rect, Response, RichText, ScrollArea, Sense, Stroke, Ui,
    Vec2, WidgetInfo, pos2, vec2,
};
use spork_i18n::Lang;
use spork_model::{AssetId, AssetKind};
use spork_session::{AssetInfo, Keymap, Language, Settings, Theme, Units};

use super::chrome::{Env, Onboarding, Out, claim_key};
use crate::design::tokens::{radius, size, space, tokens};
use crate::design::{Look, semibold_font};
use crate::inspector::fields::{AssetField, AssetItem, Ctx, Row};

/// Width of the column of the page.
const COLUMN: f32 = 560.0;
/// Size of the preview of a theme.
const PREVIEW: Vec2 = Vec2::new(120.0, 76.0);

fn shown_id() -> Id {
    Id::unique("first-run-shown")
}

/// Whether the page was not on the screen in the frame before; the first widget then takes the
/// keyboard focus.
fn appeared(ctx: &Context) -> bool {
    let now = ctx.cumulative_frame_nr();
    let before: Option<u64> = ctx.data(|d| d.get_temp(shown_id()));
    ctx.data_mut(|d| d.insert_temp(shown_id(), now));
    before.is_none_or(|frame| frame + 1 < now)
}

fn section(ui: &mut Ui, env: &Env<'_>, key: &str) {
    ui.add_space(space::S4);
    ui.label(RichText::new(env.texts.get(key)).font(semibold_font(size::MD)));
}

/// A preview of the colours of a theme: window, panel, text and accent.
fn preview(ui: &mut Ui, settings: &Settings, theme: Theme, selected: bool) -> Response {
    let system = ui.ctx().system_theme();
    let look = Look::resolve(theme, system);
    let t = tokens(look, look.accent_of(settings.accent));
    let (rect, response) = ui.allocate_exact_size(PREVIEW, Sense::click());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, radius::CARD, t.surface_0);
    let panel = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(44.0, 60.0));
    painter.rect_filled(panel, radius::FIELD, t.surface_2);
    painter.text(
        pos2(panel.max.x + 10.0, rect.min.y + 22.0),
        Align2::LEFT_CENTER,
        "Aa",
        FontId::proportional(size::XL),
        t.text_primary,
    );
    painter.rect_filled(
        Rect::from_min_size(
            pos2(panel.max.x + 10.0, rect.max.y - 26.0),
            vec2(40.0, 14.0),
        ),
        radius::FIELD,
        t.accent_fill,
    );
    let here = if selected {
        Stroke::new(2.0, ui.visuals().selection.stroke.color)
    } else {
        Stroke::new(1.0, t.border_strong)
    };
    painter.rect_stroke(rect, radius::CARD, here, egui::StrokeKind::Inside);
    response
}

/// The presses or papers of the library, favourites first, with "choose later" on top.
fn asset_choice(
    ui: &mut Ui,
    env: &Env<'_>,
    settings: &mut Settings,
    kind: AssetKind,
    label_key: &str,
    out: &mut Vec<Out>,
) {
    let texts = env.texts;
    let list = env.state.assets_of(kind);
    if list.is_none() {
        out.push(Out::LoadAssets(kind));
    }
    let favourite = |a: &AssetInfo| settings.favorite_assets.contains(&a.reference);
    let mut shown: Vec<&AssetInfo> = list
        .unwrap_or_default()
        .iter()
        .filter(|a| !a.hidden)
        .collect();
    shown.sort_by_key(|a| !favourite(a));
    let mut items = vec![AssetItem {
        id: String::new(),
        name: texts.get("ui-first-run-later"),
        favourite: false,
    }];
    items.extend(shown.iter().map(|a| AssetItem {
        id: a.reference.id.as_str().to_owned(),
        name: crate::panels::library::model::shown_name(texts, a),
        favourite: favourite(a),
    }));
    let current = match kind {
        AssetKind::Press => settings.default_press.as_ref(),
        _ => settings.default_paper.as_ref(),
    }
    .map_or("", AssetId::as_str)
    .to_owned();
    let label = texts.get(label_key);
    let spec = Row {
        label: &label,
        ..Row::default()
    };
    let ctx = Ctx::new(texts);
    if let Some(picked) = AssetField::new(label_key, &items, Some(&current)).show(ui, &ctx, &spec) {
        let id = AssetId::new(picked).ok();
        match kind {
            AssetKind::Press => settings.default_press = id,
            _ => settings.default_paper = id,
        }
    }
}

fn keymap(ui: &mut Ui, env: &Env<'_>, settings: &mut Settings, out: &mut Vec<Out>) {
    let texts = env.texts;
    ui.horizontal_wrapped(|ui| {
        for (value, key) in [
            (Keymap::Standard, "settings-keymap-standard"),
            (Keymap::NoSingleKeys, "settings-keymap-no-single-keys"),
        ] {
            if ui.radio(settings.keymap == value, texts.get(key)).clicked() {
                settings.keymap = value;
            }
        }
        if let Keymap::File(_) = settings.keymap {
            let _ = ui.radio(true, texts.get("ui-first-run-keymap-file"));
        }
        if ui.button(texts.get("ui-first-run-keymap-import")).clicked() {
            out.push(Out::Onboarding(Onboarding::ImportKeymap));
        }
    });
}

/// Draws the page into `ui`.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let texts = env.texts;
    let fresh = appeared(ui.ctx());
    // Mod+Enter is "Los geht's"; the keymap leaves Enter to this page.
    claim_key(ui.ctx(), Key::Enter);
    let go = ui.input(|i| i.key_pressed(Key::Enter) && i.modifiers.command);
    let mut settings = env.state.settings.clone();
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let side = ((ui.available_width() - COLUMN) / 2.0).max(space::S4);
            ui.horizontal(|ui| {
                ui.add_space(side);
                ui.vertical(|ui| {
                    ui.set_width(COLUMN.min(ui.available_width()));
                    ui.add_space(space::S6);
                    ui.label(
                        RichText::new(texts.get("ui-first-run-title"))
                            .font(semibold_font(size::XL)),
                    );
                    ui.colored_label(env.t.text_secondary, texts.get("ui-first-run-intro"));
                    body(ui, env, &mut settings, fresh, out);
                    ui.add_space(space::S6);
                    ui.horizontal(|ui| {
                        if ui.button(texts.get("ui-first-run-example")).clicked() {
                            out.push(Out::Onboarding(Onboarding::Example(super::examples::TOUR)));
                            out.push(Out::Onboarding(Onboarding::Done));
                        }
                        if ui.button(texts.get("ui-first-run-tour")).clicked() {
                            out.push(Out::Onboarding(Onboarding::Tour));
                        }
                        let done = ui
                            .add(
                                egui::Button::new(
                                    RichText::new(texts.get("ui-first-run-go"))
                                        .color(env.t.on_accent),
                                )
                                .fill(env.t.accent_fill),
                            )
                            .clicked();
                        if done || go {
                            out.push(Out::Onboarding(Onboarding::Done));
                        }
                    });
                    ui.add_space(space::S6);
                });
            });
        });
    if settings != env.state.settings {
        out.insert(0, Out::Onboarding(Onboarding::Choose(Box::new(settings))));
    }
}

fn body(ui: &mut Ui, env: &Env<'_>, settings: &mut Settings, fresh: bool, out: &mut Vec<Out>) {
    let texts = env.texts;
    section(ui, env, "settings-language");
    ui.horizontal(|ui| {
        let now = settings.language.unwrap_or(match texts.lang() {
            Lang::De => Language::De,
            Lang::En => Language::En,
        });
        for (value, key) in [
            (Language::De, "settings-language-de"),
            (Language::En, "settings-language-en"),
        ] {
            let radio = ui.radio(now == value, texts.get(key));
            if fresh && now == value {
                radio.request_focus();
            }
            if radio.clicked() {
                settings.language = Some(value);
            }
        }
    });
    section(ui, env, "settings-units");
    ui.horizontal(|ui| {
        for (value, label) in [
            (Units::Mm, "mm"),
            (Units::Cm, "cm"),
            (Units::In, "in"),
            (Units::Pt, "pt"),
        ] {
            if ui.radio(settings.units == value, label).clicked() {
                settings.units = value;
            }
        }
    });
    section(ui, env, "settings-theme");
    ui.horizontal_wrapped(|ui| {
        for (value, key) in [
            (Theme::Dark, "settings-theme-dark"),
            (Theme::Light, "settings-theme-light"),
            (Theme::System, "settings-theme-system"),
            (Theme::HighContrast, "settings-theme-contrast"),
        ] {
            ui.vertical(|ui| {
                ui.set_width(PREVIEW.x);
                let selected = settings.theme == value;
                let picture = preview(ui, settings, value, selected);
                let name = texts.get(key);
                picture.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, &name));
                let radio = ui.radio(selected, texts.get(key));
                if picture.clicked() || radio.clicked() {
                    settings.theme = value;
                }
            });
        }
    });
    section(ui, env, "settings-keymap");
    keymap(ui, env, settings, out);
    section(ui, env, "ui-first-run-defaults");
    asset_choice(
        ui,
        env,
        settings,
        AssetKind::Press,
        "settings-default-press",
        out,
    );
    asset_choice(
        ui,
        env,
        settings,
        AssetKind::Paper,
        "settings-default-paper",
        out,
    );
    section(ui, env, "settings-group-updates");
    ui.checkbox(&mut settings.update_check, texts.get("ui-first-run-update"));
    ui.label(
        RichText::new(texts.get("ui-first-run-update-hint"))
            .size(size::SM)
            .color(env.t.text_secondary),
    );
}
