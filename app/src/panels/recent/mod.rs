// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Zuletzt geöffnet" (`docs/specs/ui/files.md` 2.3): a card per file of
//! `recent_files` with its thumbnail, name, folder and time of the last change. A file that is
//! gone is greyed and can be taken out of the list.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use egui::{
    Align2, Color32, ColorImage, Id, Rect, Response, RichText, ScrollArea, Sense, Stroke,
    TextureHandle, TextureOptions, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::json;
use spork_i18n::Lang;

use crate::commands::invocation::Invocation;
use crate::design::tokens::{radius, space};
use crate::design::{size, tokens::chrome};
use crate::shell::chrome::{Env, Out};
use crate::shell::recent;

/// Seconds between two looks at the files.
const LOOK_EVERY: f64 = 2.0;
/// The size of the thumbnail on a card.
const PICTURE: Vec2 = Vec2::new(96.0, 60.0);
/// Height of a card.
const CARD: f32 = 76.0;
/// Characters of the folder on a card before its middle is left out.
const FOLDER_CHARS: usize = 34;

/// What is known about one file.
#[derive(Clone)]
struct Seen {
    looked: f64,
    changed: Option<SystemTime>,
    there: bool,
    /// The time the thumbnail was written and its texture.
    picture: Option<(SystemTime, TextureHandle)>,
}

type Cache = Arc<HashMap<String, Seen>>;

fn cache_id() -> Id {
    Id::unique("panel-recent-seen")
}

/// `text` with its middle replaced by "…" when it is longer than `chars`.
#[must_use]
pub fn shorten_middle(text: &str, chars: usize) -> String {
    let count = text.chars().count();
    if count <= chars || chars < 2 {
        return text.to_owned();
    }
    let keep = chars - 1;
    let head = keep / 2;
    let tail = keep - head;
    let start: String = text.chars().take(head).collect();
    let end: String = text.chars().skip(count - tail).collect();
    format!("{start}…{end}")
}

/// The time of `at` in the local time zone, in the form of the language.
fn local_time(at: SystemTime, lang: Lang) -> Option<String> {
    let format = match lang {
        Lang::De => "%d.%m.%Y %H:%M",
        Lang::En => "%Y-%m-%d %H:%M",
    };
    let at = Timestamp::try_from(at).ok()?;
    Some(at.to_zoned(TimeZone::system()).strftime(format).to_string())
}

fn look(ui: &Ui, cache: Option<&Path>, path: &str, before: Option<&Seen>, now: f64) -> Seen {
    if let Some(seen) = before
        && now - seen.looked < LOOK_EVERY
    {
        return seen.clone();
    }
    let meta = std::fs::metadata(path)
        .ok()
        .filter(std::fs::Metadata::is_file);
    let picture = cache.and_then(|cache| {
        let file = recent::path(cache, path);
        let written = std::fs::metadata(&file).ok()?.modified().ok()?;
        if let Some((old, texture)) = before.and_then(|s| s.picture.as_ref())
            && *old == written
        {
            return Some((written, texture.clone()));
        }
        let image = recent::Thumbnail::read(&file)?;
        let image = ColorImage::from_rgba_unmultiplied(
            [image.width as usize, image.height as usize],
            &image.rgba,
        );
        let texture =
            ui.ctx()
                .load_texture(format!("recent-{path}"), image, TextureOptions::LINEAR);
        Some((written, texture))
    });
    Seen {
        looked: now,
        there: meta.is_some(),
        changed: meta.and_then(|m| m.modified().ok()),
        picture,
    }
}

/// Draws the pictogram of a job (a sheet with two pages) where there is no thumbnail.
fn pictogram(ui: &Ui, rect: Rect, colour: Color32) {
    let sheet = Rect::from_center_size(rect.center(), vec2(44.0, 32.0));
    let painter = ui.painter();
    let stroke = Stroke::new(1.5, colour);
    painter.rect_stroke(sheet, 2.0, stroke, egui::StrokeKind::Inside);
    for x in [sheet.min.x + 5.0, sheet.center().x + 2.0] {
        let page = Rect::from_min_size(pos2(x, sheet.min.y + 5.0), vec2(15.0, 22.0));
        painter.rect_stroke(page, 0.0, stroke, egui::StrokeKind::Inside);
    }
}

/// One card. Returns its response.
fn card(ui: &mut Ui, env: &Env<'_>, path: &str, seen: &Seen) -> Response {
    let t = env.t;
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), CARD),
        if seen.there {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let file = Path::new(path);
    let name = file
        .file_stem()
        .map_or_else(|| path.to_owned(), |n| n.to_string_lossy().into_owned());
    let folder = file
        .parent()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let when = if seen.there {
        seen.changed
            .and_then(|at| local_time(at, env.texts.lang()))
            .unwrap_or_default()
    } else {
        env.texts.get("ui-recent-not-found")
    };
    let label = format!("{name}, {folder}, {when}");
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, seen.there, &label));
    let painter = ui.painter_at(rect);
    let hovered = seen.there && (response.hovered() || response.has_focus());
    painter.rect_filled(
        rect,
        radius::CARD,
        if hovered { t.surface_3 } else { t.surface_2 },
    );
    if response.has_focus() {
        painter.rect_stroke(
            rect,
            radius::CARD,
            Stroke::new(2.0, t.accent),
            egui::StrokeKind::Inside,
        );
    }
    let frame = Rect::from_min_size(rect.min + vec2(8.0, 8.0), PICTURE);
    let ink = if seen.there {
        t.text_primary
    } else {
        t.text_secondary
    };
    match &seen.picture {
        Some((_, texture)) => {
            let [w, h] = texture.resolution();
            let scale = (PICTURE.x / w as f32).min(PICTURE.y / h as f32);
            let shown = Rect::from_center_size(frame.center(), vec2(w as f32, h as f32) * scale);
            let tint = if seen.there {
                Color32::WHITE
            } else {
                Color32::from_white_alpha(90)
            };
            painter.image(
                texture.id(),
                shown,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                tint,
            );
        }
        None => pictogram(ui, frame, t.text_secondary),
    }
    let x = frame.max.x + 8.0;
    let line = |y: f32, text: String, size: f32, colour: Color32| {
        painter.text(
            pos2(x, rect.min.y + y),
            Align2::LEFT_TOP,
            text,
            egui::FontId::proportional(size),
            colour,
        );
    };
    line(10.0, name, size::MD, ink);
    line(
        30.0,
        shorten_middle(&folder, FOLDER_CHARS),
        size::SM,
        t.text_secondary,
    );
    line(50.0, when, size::SM, t.text_secondary);
    response.on_hover_text(path)
}

/// Draws the panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let files = &env.state.settings.recent_files;
    if files.is_empty() {
        ui.add_space(space::S4);
        ui.vertical_centered(|ui| {
            ui.colored_label(env.t.text_secondary, env.texts.get("settings-recent-empty"));
        });
        return;
    }
    let now = ui.input(|i| i.time);
    let before: Cache = ui.data(|d| d.get_temp(cache_id())).unwrap_or_default();
    let mut after = HashMap::with_capacity(files.len());
    let cache: Option<PathBuf> = env.cache_dir.map(Path::to_path_buf);
    let mut remove = None;
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = space::S1;
            for path in files {
                let seen = look(ui, cache.as_deref(), path, before.get(path), now);
                if card(ui, env, path, &seen).clicked() {
                    out.push(Out::Run(Invocation::with(
                        "file.open_recent",
                        json!({ "path": path }),
                    )));
                }
                if !seen.there
                    && ui
                        .add(
                            egui::Button::new(
                                RichText::new(env.texts.get("ui-recent-remove")).size(size::SM),
                            )
                            .min_size(vec2(0.0, chrome::HEADER - 8.0)),
                        )
                        .clicked()
                {
                    remove = Some(path.clone());
                }
                after.insert(path.clone(), seen);
            }
            ui.add_space(space::S2);
            if ui
                .button(env.texts.get("settings-recent-clear"))
                .on_hover_text(env.texts.get("settings-recent-clear-hint"))
                .clicked()
            {
                let mut settings = env.state.settings.clone();
                settings.recent_files.clear();
                out.push(Out::SetSettings(Box::new(settings)));
            }
        });
    if let Some(path) = remove {
        let mut settings = env.state.settings.clone();
        settings.recent_files.retain(|p| *p != path);
        out.push(Out::SetSettings(Box::new(settings)));
    }
    ui.data_mut(|d| d.insert_temp::<Cache>(cache_id(), Arc::new(after)));
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_secs_f64(LOOK_EVERY));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_middle_of_a_long_folder_is_left_out() {
        assert_eq!(shorten_middle("/home/a", 34), "/home/a");
        let long = "/home/someone/projects/2026/customers/brochures";
        let short = shorten_middle(long, 20);
        assert_eq!(short.chars().count(), 20);
        assert!(short.starts_with("/home/som"));
        assert!(short.ends_with("brochures"), "{short}");
    }
}
