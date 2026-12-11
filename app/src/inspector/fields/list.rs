// SPDX-License-Identifier: GPL-3.0-or-later

//! The fields that hold a list of texts (`shell.md` 12.2): `Tags` (short words as chips) and
//! `List` (lines that can be edited, moved and removed). Both report the whole list.

use egui::{Align, Id, Key, Layout, RichText, Role, Sense, TextEdit, Ui, WidgetInfo, vec2};

use super::row::{Ctx, Row, focus_ring, row};
use crate::design::icons::{self, Icon};
use crate::design::{self, chrome, radius, size, space};

/// What a list field reports: the whole list after the change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListEvent {
    /// The list after an addition, a removal, an edit or a move.
    Commit(Vec<String>),
}

/// A button with a pictogram, 24 × 24 px, named in words.
fn icon_button(ui: &mut Ui, id: Id, icon: Icon, name: &str) -> egui::Response {
    let t = design::current(ui.ctx());
    let (_, rect) = ui.allocate_space(vec2(chrome::TARGET, chrome::TARGET));
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    if response.hovered() {
        ui.painter().rect_filled(rect, radius::FIELD, t.surface_3);
    }
    let ink = if response.hovered() {
        t.text_primary
    } else {
        t.text_secondary
    };
    icons::paint(ui.painter(), rect.shrink(5.0), icon, ink);
    focus_ring(ui, &response, rect);
    response.on_hover_text(name)
}

// ---------------------------------------------------------------------------------------------
// Tags
// ---------------------------------------------------------------------------------------------

/// Short words as chips with a remove button; a field next to them adds a word with `Enter`.
#[derive(Debug)]
pub struct TagsField<'a> {
    id: Id,
    tags: &'a [String],
    read_only: bool,
}

impl<'a> TagsField<'a> {
    /// A field with the identity `id_salt` (unique within its panel).
    #[must_use]
    pub fn new(id_salt: impl std::hash::Hash + std::fmt::Debug, tags: &'a [String]) -> Self {
        Self {
            id: Id::unique(id_salt),
            tags,
            read_only: false,
        }
    }

    /// Readable and focusable, but not editable.
    #[must_use]
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Draws the row with the input and the chips below it.
    pub fn show(self, ui: &mut Ui, ctx: &Ctx<'_>, spec: &Row<'_>) -> Option<ListEvent> {
        let id = ui.make_persistent_id(self.id);
        let mut draft: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        let mut event = None;
        let hint = ctx.texts.get("field-tag-new");
        row(ui, ctx, spec, |ui, label| {
            let response = ui.add(
                TextEdit::singleline(&mut draft)
                    .id(id.with("edit"))
                    .hint_text(&hint)
                    .desired_width(f32::INFINITY)
                    .interactive(!self.read_only),
            );
            let response = response.labelled_by(label.id);
            if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !self.read_only {
                let word = draft.trim().to_owned();
                if !word.is_empty() && !self.tags.contains(&word) {
                    let mut tags = self.tags.to_vec();
                    tags.push(word);
                    event = Some(ListEvent::Commit(tags));
                }
                draft.clear();
                response.request_focus();
            }
        });
        if !self.tags.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(space::S1);
                for (index, tag) in self.tags.iter().enumerate() {
                    if self.chip(ui, ctx, id.with(index), tag) && !self.read_only {
                        let mut tags = self.tags.to_vec();
                        tags.remove(index);
                        event = Some(ListEvent::Commit(tags));
                    }
                }
            });
        }
        ui.data_mut(|d| d.insert_temp(id, draft));
        event
    }

    /// One chip: the word and a button that removes it. Returns `true` when removed.
    fn chip(&self, ui: &mut Ui, ctx: &Ctx<'_>, id: Id, tag: &str) -> bool {
        let t = design::current(ui.ctx());
        let mut removed = false;
        egui::Frame::new()
            .fill(t.surface_3)
            .corner_radius(radius::FIELD)
            .inner_margin(egui::Margin::symmetric(6, 0))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = space::S1;
                ui.label(RichText::new(tag).size(size::SM).color(t.text_primary));
                if !self.read_only {
                    let name = ctx.texts.fmt("field-remove", &[("item", tag)]);
                    removed = icon_button(ui, id, Icon::Close, &name).clicked();
                }
            });
        removed
    }
}

// ---------------------------------------------------------------------------------------------
// List
// ---------------------------------------------------------------------------------------------

/// Lines of text, each editable in place, with buttons to move and remove it and one to add.
#[derive(Debug)]
pub struct ListField<'a> {
    id: Id,
    items: &'a [String],
    read_only: bool,
}

/// The drafts of the lines being edited, by position.
#[derive(Clone, Debug, Default)]
struct Drafts(Vec<Option<String>>);

impl<'a> ListField<'a> {
    /// A field with the identity `id_salt` (unique within its panel).
    #[must_use]
    pub fn new(id_salt: impl std::hash::Hash + std::fmt::Debug, items: &'a [String]) -> Self {
        Self {
            id: Id::unique(id_salt),
            items,
            read_only: false,
        }
    }

    /// Readable and focusable, but not editable.
    #[must_use]
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Draws the header row with the add button and the lines below it.
    pub fn show(self, ui: &mut Ui, ctx: &Ctx<'_>, spec: &Row<'_>) -> Option<ListEvent> {
        let id = ui.make_persistent_id(self.id);
        let mut drafts: Drafts = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        drafts.0.resize(self.items.len(), None);
        let mut event = None;
        let add = ctx.texts.get("field-add");
        let header = row(ui, ctx, spec, |ui, _| {
            !self.read_only && icon_button(ui, id.with("add"), Icon::Plus, &add).clicked()
        });
        let added = header.inner;
        let label = header.label.id;
        if added {
            let mut items = self.items.to_vec();
            items.push(String::new());
            event = Some(ListEvent::Commit(items));
        }
        for index in 0..self.items.len() {
            if let Some(next) = self.line(ui, ctx, id, label, index, &mut drafts) {
                event = Some(next);
            }
        }
        if event.is_some() {
            // The lines moved or changed: no draft belongs to its old place any more.
            drafts.0.clear();
        }
        ui.data_mut(|d| d.insert_temp(id, drafts));
        event
    }

    fn line(
        &self,
        ui: &mut Ui,
        ctx: &Ctx<'_>,
        id: Id,
        label: Id,
        index: usize,
        drafts: &mut Drafts,
    ) -> Option<ListEvent> {
        let item = &self.items[index];
        let mut text = drafts.0[index].clone().unwrap_or_else(|| item.clone());
        let mut event = None;
        ui.horizontal(|ui| {
            ui.add_space(space::S6);
            if !self.read_only {
                // Three buttons with a small gap, and the gap between the input and them.
                let buttons = 3.0 * chrome::TARGET + 2.0 * space::S1 + ui.spacing().item_spacing.x;
                let width = (ui.available_width() - buttons).max(60.0);
                let response = ui.add_sized(
                    [
                        width,
                        design::row_height(design::current_appearance(ui.ctx()).density),
                    ],
                    TextEdit::singleline(&mut text).id(id.with(("line", index))),
                );
                let response = response.labelled_by(label);
                if response.changed() {
                    drafts.0[index] = Some(text.clone());
                }
                let escape = ui.input(|i| i.key_pressed(Key::Escape));
                if response.lost_focus() {
                    if escape {
                        drafts.0[index] = None;
                    } else if let Some(draft) = drafts.0[index].take()
                        && draft != *item
                    {
                        let mut items = self.items.to_vec();
                        items[index] = draft;
                        event = Some(ListEvent::Commit(items));
                    }
                }
                let item_name = if item.is_empty() {
                    (index + 1).to_string()
                } else {
                    item.clone()
                };
                let up = ctx.texts.fmt("field-item-up", &[("item", &item_name)]);
                let down = ctx.texts.fmt("field-item-down", &[("item", &item_name)]);
                let remove = ctx.texts.fmt("field-remove", &[("item", &item_name)]);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = space::S1;
                    if icon_button(ui, id.with(("up", index)), Icon::ChevronUp, &up).clicked()
                        && index > 0
                    {
                        let mut items = self.items.to_vec();
                        items.swap(index, index - 1);
                        event = Some(ListEvent::Commit(items));
                    }
                    if icon_button(ui, id.with(("down", index)), Icon::ChevronDown, &down).clicked()
                        && index + 1 < self.items.len()
                    {
                        let mut items = self.items.to_vec();
                        items.swap(index, index + 1);
                        event = Some(ListEvent::Commit(items));
                    }
                    if icon_button(ui, id.with(("remove", index)), Icon::Close, &remove).clicked() {
                        let mut items = self.items.to_vec();
                        items.remove(index);
                        event = Some(ListEvent::Commit(items));
                    }
                });
            } else {
                ui.label(RichText::new(item).size(size::MD));
            }
        });
        event
    }
}
