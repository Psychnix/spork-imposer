// SPDX-License-Identifier: GPL-3.0-or-later

//! The fields that point at something else (`shell.md` 12.2): `PageRefField` (a page of a source
//! or of the job) and `PresetHeader` (the head of a section with a preset).

use egui::{Button, Frame, Id, Label, RichText, Role, Sense, Stroke, Ui, Vec2, WidgetInfo, vec2};

use super::choice::{AssetItem, Choice, Select};
use super::group::How;
use super::number::{Event as NumberEvent, NumberField, NumberKind, Value};
use super::row::{Ctx, Row};
use crate::design::icons::{self, Icon};
use crate::design::{self, radius, size, space};

/// A page dragged from the pages panel; the field takes it on drop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageDrag {
    /// The index of the source the page belongs to.
    pub source: usize,
    /// The page, counted from 1.
    pub page: u32,
}

/// What the user did in a page reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageRefEvent {
    /// Another source was picked (the page stays).
    Source(usize),
    /// The page number changed: confirmed, stepped with an arrow key or dragged on the label
    /// (`how` tells which, as for the other fields; a drag also reports its start, end and
    /// cancel with the value of that moment).
    Page {
        /// The page, counted from 1.
        page: u32,
        /// How it changed.
        how: How,
    },
    /// A page was dropped on the field; it sets source and page.
    Dropped(PageDrag),
}

/// A page of a source (source and number) or, without sources, a page of the job.
#[derive(Debug)]
pub struct PageRefField<'a> {
    id: Id,
    sources: &'a [&'a str],
    source: Option<usize>,
    page: Option<u32>,
    page_count: Option<u32>,
    name: Option<&'a str>,
    read_only: bool,
}

impl<'a> PageRefField<'a> {
    /// A field with the identity `id_salt` (unique within its panel). `sources` are the names of
    /// the sources to pick from (empty: a page of the job); `page_count` limits the number.
    #[must_use]
    pub fn new(
        id_salt: impl std::hash::Hash + std::fmt::Debug,
        sources: &'a [&'a str],
        source: Option<usize>,
        page: Option<u32>,
        page_count: Option<u32>,
    ) -> Self {
        Self {
            id: Id::unique(id_salt),
            sources,
            source,
            page,
            page_count,
            name: None,
            read_only: false,
        }
    }

    /// The name of the page of the job, shown beside the thumbnail.
    #[must_use]
    pub fn name(mut self, name: &'a str) -> Self {
        self.name = Some(name);
        self
    }

    /// Readable and focusable, but not editable.
    #[must_use]
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Draws the field; it is a drop zone for [`PageDrag`].
    pub fn show(self, ui: &mut Ui, ctx: &Ctx<'_>, spec: &Row<'_>) -> Option<PageRefEvent> {
        let id = ui.make_persistent_id(self.id);
        let t = design::current(ui.ctx());
        let mut event = None;
        let frame = Frame::new()
            .inner_margin(space::S1)
            .corner_radius(radius::FIELD)
            .stroke(Stroke::NONE);
        let (_, dropped) = ui.dnd_drop_zone::<PageDrag, _>(frame, |ui| {
            if !self.sources.is_empty() {
                let options: Vec<Choice<'_>> =
                    self.sources.iter().map(|s| Choice::new(s)).collect();
                let label = ctx.texts.get("field-page-source");
                let row_spec = Row {
                    label: &label,
                    ..spec.clone()
                };
                if let Some(i) = Select::new(id.with("source"), &options, self.source)
                    .read_only(self.read_only)
                    .show(ui, ctx, &row_spec)
                {
                    event = Some(PageRefEvent::Source(i));
                }
            }
            let label = if self.sources.is_empty() {
                spec.label.to_owned()
            } else {
                ctx.texts.get("field-page-number")
            };
            let row_spec = Row {
                label: &label,
                origin: if self.sources.is_empty() {
                    spec.origin
                } else {
                    Row::default().origin
                },
                message: spec.message,
                ..Row::default()
            };
            let max = f64::from(self.page_count.unwrap_or(9999).max(1));
            let value = self.page.map(|p| Value::Number(f64::from(p)));
            let number = NumberField::new(id.with("page"), NumberKind::integer(1.0, max), value)
                .read_only(self.read_only)
                .show(ui, ctx, &row_spec);
            if let Some(
                NumberEvent::Commit(Value::Number(n))
                | NumberEvent::Step {
                    value: Value::Number(n),
                    ..
                }
                | NumberEvent::Drag {
                    value: Value::Number(n),
                    ..
                },
            ) = number
            {
                let how = match number {
                    Some(NumberEvent::Step { replace_last, .. }) => How::Step { replace_last },
                    Some(NumberEvent::Drag { phase, .. }) => How::Drag(phase),
                    _ => How::Commit,
                };
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let page = n.round() as u32;
                event = Some(PageRefEvent::Page { page, how });
            }
            ui.horizontal(|ui| {
                ui.add_space(space::S6 + space::S2);
                thumbnail(ui, ctx, self.page, &t);
                if let Some(name) = self.name {
                    ui.add(Label::new(
                        RichText::new(name).size(size::SM).color(t.text_secondary),
                    ));
                }
            });
        });
        if let Some(payload) = dropped
            && !self.read_only
        {
            event = Some(PageRefEvent::Dropped(*payload));
        }
        event
    }
}

/// The thumbnail: a small page with its number. The picture of the page comes from the tile
/// service of the pages panel; here the field draws the frame it will sit in.
fn thumbnail(ui: &mut Ui, ctx: &Ctx<'_>, page: Option<u32>, t: &design::Tokens) {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(24.0, 32.0), Sense::hover());
    let name = match page {
        Some(p) => ctx
            .texts
            .fmt("field-page-thumbnail", &[("page", &p.to_string())]),
        None => ctx.texts.get("field-mixed"),
    };
    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, &name));
    let painter = ui.painter();
    painter.rect_filled(rect, 1.0, t.paper);
    painter.rect_stroke(
        rect,
        1.0,
        Stroke::new(1.0, t.border_strong),
        egui::StrokeKind::Inside,
    );
}

// ---------------------------------------------------------------------------------------------
// PresetHeader
// ---------------------------------------------------------------------------------------------

/// What the user chose in a preset header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PresetEvent {
    /// Another preset was picked (its asset id).
    Choose(String),
    /// "Save as preset …".
    SaveAs,
    /// "Reset to preset": the values of the section go back to the preset's.
    Reset,
    /// "Update preset": the preset takes the values of the section (a writable layer only).
    Update,
}

/// The head of a section with a preset: `⬡ <name>`, marked "(changed)" when the values of the
/// section differ from the preset, and a menu to pick, save, reset and update.
#[derive(Debug)]
pub struct PresetHeader<'a> {
    id: Id,
    name: Option<&'a str>,
    changed: bool,
    presets: &'a [AssetItem],
    writable: bool,
    read_only: bool,
}

impl<'a> PresetHeader<'a> {
    /// A header with the identity `id_salt` (unique within its panel). `name` is the preset in
    /// use, if any; `presets` the ones to pick from.
    #[must_use]
    pub fn new(
        id_salt: impl std::hash::Hash + std::fmt::Debug,
        name: Option<&'a str>,
        changed: bool,
        presets: &'a [AssetItem],
    ) -> Self {
        Self {
            id: Id::unique(id_salt),
            name,
            changed,
            presets,
            writable: false,
            read_only: false,
        }
    }

    /// The preset lies on a layer that can be written ("Update preset" is possible).
    #[must_use]
    pub fn writable(mut self, writable: bool) -> Self {
        self.writable = writable;
        self
    }

    /// The document is read only: the menu only shows.
    #[must_use]
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Draws the header and its menu.
    pub fn show(self, ui: &mut Ui, ctx: &Ctx<'_>) -> Option<PresetEvent> {
        let _ = self.id;
        let t = design::current(ui.ctx());
        let mut event = None;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
            icons::paint(ui.painter(), rect, Icon::Hexagon, t.text_secondary);
            let shown = self
                .name
                .map_or_else(|| ctx.texts.get("field-preset-none"), str::to_owned);
            ui.label(
                RichText::new(shown)
                    .font(design::semibold_font(size::MD))
                    .color(t.text_primary),
            );
            if self.changed && self.name.is_some() {
                ui.label(
                    RichText::new(ctx.texts.get("field-preset-changed"))
                        .size(size::SM)
                        .color(t.text_secondary),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let menu = ctx.texts.get("field-preset-menu");
                ui.menu_button(menu, |ui| {
                    event = self.menu(ui, ctx);
                });
            });
        });
        event
    }

    fn menu(&self, ui: &mut Ui, ctx: &Ctx<'_>) -> Option<PresetEvent> {
        let mut event = None;
        let editable = !self.read_only;
        // Favourites first, each group in the order given.
        let ordered = self
            .presets
            .iter()
            .filter(|p| p.favourite)
            .chain(self.presets.iter().filter(|p| !p.favourite));
        for preset in ordered {
            let current = self.name == Some(preset.name.as_str());
            if ui
                .add_enabled(editable, Button::selectable(current, &preset.name))
                .clicked()
            {
                event = Some(PresetEvent::Choose(preset.id.clone()));
                ui.close();
            }
        }
        if !self.presets.is_empty() {
            ui.separator();
        }
        let has_preset = self.name.is_some();
        let actions = [
            ("field-preset-save", editable, PresetEvent::SaveAs),
            (
                "field-preset-reset",
                editable && has_preset && self.changed,
                PresetEvent::Reset,
            ),
            (
                "field-preset-update",
                editable && has_preset && self.changed && self.writable,
                PresetEvent::Update,
            ),
        ];
        for (key, enabled, action) in actions {
            if ui
                .add_enabled(enabled, Button::new(ctx.texts.get(key)))
                .clicked()
            {
                event = Some(action);
                ui.close();
            }
        }
        event
    }
}
