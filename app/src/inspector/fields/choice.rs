// SPDX-License-Identifier: GPL-3.0-or-later

//! The fields that pick one of a few things (`shell.md` 12.2): `Switch`, `Select`, `Asset`,
//! `Segmented` and `Anchor9`. Each one reports the choice as an event; the caller sends it.

use egui::{
    Align2, ComboBox, Key, Modifiers, Rect, Response, Role, Sense, Stroke, TextEdit, Ui, Vec2,
    WidgetInfo, pos2, vec2,
};
use spork_geom::Anchor9;

use super::row::{Ctx, Row, focus_ring, row};
use crate::design::icons::{self, Icon};
use crate::design::{self, chrome, radius, size, space};

/// The tooltip-less name of a state that has no single value.
fn mixed_label(ctx: &Ctx<'_>, label: &str) -> String {
    format!("{label}: {}", ctx.texts.get("field-mixed"))
}

// ---------------------------------------------------------------------------------------------
// Switch
// ---------------------------------------------------------------------------------------------

/// A switch. `value` is `None` for a mixed selection (the knob stands in the middle; a click
/// turns all on).
#[derive(Debug)]
pub struct Switch {
    id: egui::Id,
    value: Option<bool>,
    read_only: bool,
}

impl Switch {
    /// A switch with the identity `id_salt` (unique within its panel).
    #[must_use]
    pub fn new(id_salt: impl std::hash::Hash + std::fmt::Debug, value: Option<bool>) -> Self {
        Self {
            id: egui::Id::unique(id_salt),
            value,
            read_only: false,
        }
    }

    /// Readable and focusable, but not changeable.
    #[must_use]
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Draws the switch in its row; returns the new value when it was clicked or toggled with
    /// `Space`.
    pub fn show(self, ui: &mut Ui, ctx: &Ctx<'_>, spec: &Row<'_>) -> Option<bool> {
        let id = ui.make_persistent_id(self.id);
        let mut toggled = None;
        row(ui, ctx, spec, |ui, _label| {
            let t = design::current(ui.ctx());
            let (rect, response) = ui.allocate_exact_size(vec2(34.0, 20.0), Sense::click());
            let on = self.value == Some(true);
            let name = match self.value {
                Some(_) => spec.label.to_owned(),
                None => mixed_label(ctx, spec.label),
            };
            response.widget_info(|| WidgetInfo::selected(Role::Switch, true, on, &name));
            let track = if on { t.accent_fill } else { t.surface_3 };
            let painter = ui.painter();
            painter.rect_filled(rect, rect.height() * 0.5, track);
            painter.rect_stroke(
                rect,
                rect.height() * 0.5,
                Stroke::new(1.0, t.border_strong),
                egui::StrokeKind::Inside,
            );
            let travel = rect.width() - rect.height();
            let x = match self.value {
                Some(true) => rect.left() + rect.height() * 0.5 + travel,
                Some(false) => rect.left() + rect.height() * 0.5,
                None => rect.center().x,
            };
            let knob = if on { t.on_accent } else { t.text_secondary };
            painter.circle_filled(pos2(x, rect.center().y), rect.height() * 0.5 - 3.0, knob);
            focus_ring(ui, &response, rect.expand(1.0));
            if response.clicked() && !self.read_only {
                toggled = Some(self.value != Some(true));
            }
            let _ = id;
        });
        toggled
    }
}

// ---------------------------------------------------------------------------------------------
// Select and Asset
// ---------------------------------------------------------------------------------------------

/// One entry of a [`Select`].
#[derive(Clone, Copy, Debug)]
pub struct Choice<'a> {
    /// The text of the entry.
    pub label: &'a str,
    /// A separator line is drawn above the entry.
    pub separator: bool,
}

impl<'a> Choice<'a> {
    /// An entry without separator.
    #[must_use]
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            separator: false,
        }
    }
}

/// Draws a combo box with `entries`; returns the index picked this frame. A read-only box shows
/// the text and does not open.
pub(super) fn combo(
    ui: &mut Ui,
    id: egui::Id,
    label: &Response,
    shown: &str,
    selected: Option<usize>,
    entries: &[Choice<'_>],
    read_only: bool,
) -> Option<usize> {
    if read_only {
        let mut text = shown.to_owned();
        let response = ui.add(
            TextEdit::singleline(&mut text)
                .desired_width(f32::INFINITY)
                .font(egui::FontId::proportional(size::MD)),
        );
        response.labelled_by(label.id);
        return None;
    }
    let mut picked = None;
    let out = ComboBox::from_id_salt(id)
        .selected_text(shown)
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            for (index, entry) in entries.iter().enumerate() {
                if entry.separator {
                    ui.separator();
                }
                if ui
                    .selectable_label(selected == Some(index), entry.label)
                    .clicked()
                {
                    picked = Some(index);
                }
            }
        });
    out.response.labelled_by(label.id);
    picked
}

/// A list to pick from. `selected` is `None` for a mixed selection.
#[derive(Debug)]
pub struct Select<'a> {
    id: egui::Id,
    options: &'a [Choice<'a>],
    selected: Option<usize>,
    read_only: bool,
}

impl<'a> Select<'a> {
    /// A list with the identity `id_salt` (unique within its panel).
    #[must_use]
    pub fn new(
        id_salt: impl std::hash::Hash + std::fmt::Debug,
        options: &'a [Choice<'a>],
        selected: Option<usize>,
    ) -> Self {
        Self {
            id: egui::Id::unique(id_salt),
            options,
            selected,
            read_only: false,
        }
    }

    /// Readable and focusable, but not changeable.
    #[must_use]
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Draws the list in its row; returns the index of the entry that was picked.
    pub fn show(self, ui: &mut Ui, ctx: &Ctx<'_>, spec: &Row<'_>) -> Option<usize> {
        let id = ui.make_persistent_id(self.id);
        let shown = match self.selected.and_then(|i| self.options.get(i)) {
            Some(option) => option.label.to_owned(),
            None => ctx.texts.get("field-mixed"),
        };
        let mut picked = None;
        row(ui, ctx, spec, |ui, label| {
            picked = combo(
                ui,
                id,
                label,
                &shown,
                self.selected,
                self.options,
                self.read_only,
            );
        });
        picked
    }
}

/// An asset of the library that a field can point to (`list_assets`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetItem {
    /// The asset's id, which the field sends.
    pub id: String,
    /// The name shown.
    pub name: String,
    /// Favourites come first.
    pub favourite: bool,
}

/// A pick from `list_assets`, favourites on top.
#[derive(Debug)]
pub struct AssetField<'a> {
    id: egui::Id,
    assets: &'a [AssetItem],
    selected: Option<&'a str>,
    mixed: bool,
    read_only: bool,
}

impl<'a> AssetField<'a> {
    /// A field with the identity `id_salt`; `selected` is the id of the asset in use (`None`:
    /// nothing).
    #[must_use]
    pub fn new(
        id_salt: impl std::hash::Hash + std::fmt::Debug,
        assets: &'a [AssetItem],
        selected: Option<&'a str>,
    ) -> Self {
        Self {
            id: egui::Id::unique(id_salt),
            assets,
            selected,
            mixed: false,
            read_only: false,
        }
    }

    /// The selection has several values.
    #[must_use]
    pub fn mixed(mut self, mixed: bool) -> Self {
        self.mixed = mixed;
        self
    }

    /// Readable and focusable, but not changeable.
    #[must_use]
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Draws the field in its row; returns the id of the asset that was picked.
    pub fn show(self, ui: &mut Ui, ctx: &Ctx<'_>, spec: &Row<'_>) -> Option<String> {
        let id = ui.make_persistent_id(self.id);
        // Favourites first, each group in the order given.
        let mut order: Vec<&AssetItem> = self.assets.iter().filter(|a| a.favourite).collect();
        let favourites = order.len();
        order.extend(self.assets.iter().filter(|a| !a.favourite));
        let entries: Vec<Choice<'_>> = order
            .iter()
            .enumerate()
            .map(|(i, a)| Choice {
                label: &a.name,
                separator: i == favourites && favourites > 0,
            })
            .collect();
        let selected = self
            .selected
            .and_then(|s| order.iter().position(|a| a.id == s));
        let shown = if self.mixed {
            ctx.texts.get("field-mixed")
        } else if let Some(i) = selected {
            order[i].name.clone()
        } else {
            ctx.texts.get("field-asset-none")
        };
        let mut picked = None;
        row(ui, ctx, spec, |ui, label| {
            picked = combo(ui, id, label, &shown, selected, &entries, self.read_only);
        });
        picked.map(|i| order[i].id.clone())
    }
}

// ---------------------------------------------------------------------------------------------
// Segmented
// ---------------------------------------------------------------------------------------------

/// One segment of a [`Segmented`].
#[derive(Clone, Copy, Debug)]
pub struct Segment<'a> {
    /// The text; it is the name of the segment and the tooltip when only the pictogram shows.
    pub label: &'a str,
    /// The pictogram.
    pub icon: Option<Icon>,
}

/// Options side by side. With too little room only the pictograms show, with the text as
/// tooltip.
#[derive(Debug)]
pub struct Segmented<'a> {
    id: egui::Id,
    segments: &'a [Segment<'a>],
    selected: Option<usize>,
    read_only: bool,
}

impl<'a> Segmented<'a> {
    /// A group with the identity `id_salt` (unique within its panel).
    #[must_use]
    pub fn new(
        id_salt: impl std::hash::Hash + std::fmt::Debug,
        segments: &'a [Segment<'a>],
        selected: Option<usize>,
    ) -> Self {
        Self {
            id: egui::Id::unique(id_salt),
            segments,
            selected,
            read_only: false,
        }
    }

    /// Readable and focusable, but not changeable.
    #[must_use]
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Draws the group in its row; returns the index of the segment that was chosen.
    pub fn show(self, ui: &mut Ui, ctx: &Ctx<'_>, spec: &Row<'_>) -> Option<usize> {
        let id = ui.make_persistent_id(self.id);
        let mut chosen = None;
        row(ui, ctx, spec, |ui, _label| {
            chosen = self.segments_ui(ui, id);
        });
        chosen
    }

    fn segments_ui(&self, ui: &mut Ui, id: egui::Id) -> Option<usize> {
        let t = design::current(ui.ctx());
        let height = design::row_height(design::current_appearance(ui.ctx()).density);
        let icon_side = 16.0;
        let pad = space::S2;
        let font = egui::FontId::proportional(size::MD);
        let widths: Vec<f32> = self
            .segments
            .iter()
            .map(|s| {
                let text = ui
                    .painter()
                    .layout_no_wrap(s.label.to_owned(), font.clone(), t.text_primary)
                    .size()
                    .x;
                let icon = if s.icon.is_some() {
                    icon_side + space::S1
                } else {
                    0.0
                };
                text + icon + 2.0 * pad
            })
            .collect();
        let full: f32 = widths.iter().sum();
        // With too little room only the pictograms show (a segment without one keeps its text).
        let compact = full > ui.available_width() && self.segments.iter().any(|s| s.icon.is_some());
        let mut chosen = None;
        let mut move_focus = None;
        ui.spacing_mut().item_spacing.x = 0.0;
        for (index, segment) in self.segments.iter().enumerate() {
            let icon_only = compact && segment.icon.is_some();
            let width = if icon_only {
                chrome::TARGET.max(icon_side + 2.0 * pad)
            } else {
                widths[index]
            };
            let (_, rect) = ui.allocate_space(vec2(width, height));
            let response = ui.interact(rect, id.with(index), Sense::click());
            let selected = self.selected == Some(index);
            response.widget_info(|| {
                WidgetInfo::selected(Role::RadioButton, true, selected, segment.label)
            });
            let fill = if selected {
                t.accent_fill
            } else if response.hovered() {
                t.surface_3
            } else {
                t.surface_2
            };
            let ink = if selected {
                t.on_accent
            } else {
                t.text_primary
            };
            let round = radius::FIELD;
            let corners = egui::CornerRadius {
                nw: if index == 0 { round } else { 0 },
                sw: if index == 0 { round } else { 0 },
                ne: if index + 1 == self.segments.len() {
                    round
                } else {
                    0
                },
                se: if index + 1 == self.segments.len() {
                    round
                } else {
                    0
                },
            };
            let painter = ui.painter();
            painter.rect_filled(rect, corners, fill);
            painter.rect_stroke(
                rect,
                corners,
                Stroke::new(1.0, t.border_strong),
                egui::StrokeKind::Inside,
            );
            let mut cursor = rect.left() + pad;
            if icon_only {
                cursor = rect.center().x - icon_side * 0.5;
            }
            if let Some(icon) = segment.icon {
                let icon_rect = Rect::from_min_size(
                    pos2(cursor, rect.center().y - icon_side * 0.5),
                    Vec2::splat(icon_side),
                );
                icons::paint(painter, icon_rect, icon, ink);
                cursor += icon_side + space::S1;
            }
            if !icon_only {
                painter.text(
                    pos2(cursor, rect.center().y),
                    Align2::LEFT_CENTER,
                    segment.label,
                    font.clone(),
                    ink,
                );
            }
            focus_ring(ui, &response, rect);
            let response = if icon_only {
                response.on_hover_text(segment.label)
            } else {
                response
            };
            if response.clicked() && !self.read_only {
                chosen = Some(index);
            }
            if response.has_focus() && !self.read_only {
                // The group moves the focus itself; egui's own step to the next widget would
                // fight with it.
                ui.memory_mut(|m| {
                    m.set_focus_lock_filter(
                        response.id,
                        egui::EventFilter {
                            horizontal_arrows: true,
                            ..egui::EventFilter::default()
                        },
                    );
                });
                let left = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowLeft));
                let right = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowRight));
                if left && index > 0 {
                    move_focus = Some(index - 1);
                }
                if right && index + 1 < self.segments.len() {
                    move_focus = Some(index + 1);
                }
            }
        }
        if let Some(next) = move_focus {
            chosen = Some(next);
            ui.memory_mut(|m| m.request_focus(id.with(next)));
        }
        chosen
    }
}

// ---------------------------------------------------------------------------------------------
// Anchor9
// ---------------------------------------------------------------------------------------------

/// The Fluent message of the name of an anchor.
#[must_use]
pub fn anchor_name_key(anchor: Anchor9) -> &'static str {
    match anchor {
        Anchor9::TopLeft => "field-anchor-top-left",
        Anchor9::Top => "field-anchor-top",
        Anchor9::TopRight => "field-anchor-top-right",
        Anchor9::Left => "field-anchor-left",
        Anchor9::Center => "field-anchor-center",
        Anchor9::Right => "field-anchor-right",
        Anchor9::BottomLeft => "field-anchor-bottom-left",
        Anchor9::Bottom => "field-anchor-bottom",
        Anchor9::BottomRight => "field-anchor-bottom-right",
    }
}

/// The nine points of a box: a 3 × 3 grid, the chosen one filled. The arrow keys move between
/// the points, `Space` and `Enter` choose.
#[derive(Debug)]
pub struct Anchor9Field {
    id: egui::Id,
    value: Option<Anchor9>,
    read_only: bool,
}

impl Anchor9Field {
    /// A field with the identity `id_salt` (unique within its panel). `value` is `None` for a
    /// mixed selection.
    #[must_use]
    pub fn new(id_salt: impl std::hash::Hash + std::fmt::Debug, value: Option<Anchor9>) -> Self {
        Self {
            id: egui::Id::unique(id_salt),
            value,
            read_only: false,
        }
    }

    /// Readable and focusable, but not changeable.
    #[must_use]
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Draws the field in its row; returns the anchor that was chosen.
    pub fn show(self, ui: &mut Ui, ctx: &Ctx<'_>, spec: &Row<'_>) -> Option<Anchor9> {
        let id = ui.make_persistent_id(self.id);
        let mut row_spec = spec.clone();
        row_spec.lines = 3;
        let mut chosen = None;
        row(ui, ctx, &row_spec, |ui, _label| {
            chosen = self.grid(ui, ctx, id);
        });
        chosen
    }

    fn grid(&self, ui: &mut Ui, ctx: &Ctx<'_>, id: egui::Id) -> Option<Anchor9> {
        let t = design::current(ui.ctx());
        let side = chrome::TARGET;
        let (area, _) = ui.allocate_exact_size(Vec2::splat(side * 3.0), Sense::hover());
        let mut chosen = None;
        let mut focus_next = None;
        for (index, anchor) in Anchor9::ALL.into_iter().enumerate() {
            let (col, line) = (index % 3, index / 3);
            let rect = Rect::from_min_size(
                area.min + vec2(col as f32 * side, line as f32 * side),
                Vec2::splat(side),
            );
            let cell_id = id.with(index);
            let response = ui.interact(rect, cell_id, Sense::click());
            let selected = self.value == Some(anchor);
            let name = ctx.texts.get(anchor_name_key(anchor));
            response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, &name));
            let painter = ui.painter();
            if response.hovered() {
                painter.rect_filled(rect.shrink(2.0), radius::FIELD, t.surface_3);
            }
            if selected {
                painter.circle_filled(rect.center(), 5.5, t.accent_fill);
            } else {
                painter.circle_filled(rect.center(), 2.5, t.text_secondary);
            }
            focus_ring(ui, &response, rect.shrink(1.0));
            response.clone().on_hover_text(&name);
            if response.clicked() && !self.read_only {
                chosen = Some(anchor);
            }
            if response.has_focus() {
                let step =
                    |ui: &Ui, key: Key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
                if step(ui, Key::ArrowLeft) && col > 0 {
                    focus_next = Some(index - 1);
                }
                if step(ui, Key::ArrowRight) && col < 2 {
                    focus_next = Some(index + 1);
                }
                if step(ui, Key::ArrowUp) && line > 0 {
                    focus_next = Some(index - 3);
                }
                if step(ui, Key::ArrowDown) && line < 2 {
                    focus_next = Some(index + 3);
                }
            }
        }
        if let Some(next) = focus_next {
            ui.memory_mut(|m| m.request_focus(id.with(next)));
        }
        chosen
    }
}
