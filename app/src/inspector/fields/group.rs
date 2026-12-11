// SPDX-License-Identifier: GPL-3.0-or-later

//! The fields that put several lengths together (`shell.md` 12.2): `Size` (width and height
//! with a swap button), `Point` (x and y) and `LinkedInsets` (four distances with a chain).
//! Each value is a [`NumberField`]; a change reports all of them, so the caller sends one
//! `set_property` for the whole object.

use egui::{Id, Role, Sense, Ui, WidgetInfo, vec2};
use spork_geom::{Length, Unit};

use super::number::{DragPhase, Event, NumberField, NumberKind, Value};
use super::row::{Ctx, Row, focus_ring, row};
use crate::design::icons::{self, Icon};
use crate::design::{self, chrome};

/// How a value of a group changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// A confirmed input (or the swap).
    Commit,
    /// An arrow key (see [`Event::Step`]).
    Step {
        /// Replace the last history step.
        replace_last: bool,
    },
    /// A gesture on a label.
    Drag(DragPhase),
}

/// What the user did in a group of `N` lengths.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GroupEvent<const N: usize> {
    /// A value changed. `values` holds all of them, the change included (with the chain on, all
    /// are the new value); a mixed value the user did not touch stays `None`.
    Changed {
        /// The value the user worked on.
        index: usize,
        /// All values after the change.
        values: [Option<Length>; N],
        /// How it changed.
        how: How,
    },
    /// The chain was switched; the caller keeps it as view state.
    Chain(bool),
}

/// The view of one group: the labels and the values, and what the user may do.
#[derive(Debug)]
struct Group<'a, const N: usize> {
    id: Id,
    labels: [&'a str; N],
    values: [Option<Length>; N],
    unit: Unit,
    read_only: bool,
}

impl<const N: usize> Group<'_, N> {
    /// Draws the rows; `linked` makes every change a change of all values.
    fn rows(&self, ui: &mut Ui, ctx: &Ctx<'_>, base: Id, linked: bool) -> Option<GroupEvent<N>> {
        let mut out = None;
        for (index, label) in self.labels.iter().enumerate() {
            let spec = Row {
                label,
                ..Row::default()
            };
            let value = self.values[index].map(Value::Length);
            let field = NumberField::new(base.with(index), NumberKind::Length(self.unit), value)
                .read_only(self.read_only);
            if let Some(event) = field.show(ui, ctx, &spec) {
                let (Event::Commit(value) | Event::Step { value, .. } | Event::Drag { value, .. }) =
                    event;
                let Value::Length(length) = value else {
                    continue;
                };
                let how = match event {
                    Event::Commit(_) => How::Commit,
                    Event::Step { replace_last, .. } => How::Step { replace_last },
                    Event::Drag { phase, .. } => How::Drag(phase),
                };
                let mut values = self.values;
                if linked {
                    values = [Some(length); N];
                } else {
                    values[index] = Some(length);
                }
                out = Some(GroupEvent::Changed { index, values, how });
            }
        }
        let _ = self.id;
        out
    }
}

/// A button with a pictogram, 24 × 24 px, named in words.
fn icon_button(
    ui: &mut Ui,
    id: Id,
    icon: Icon,
    name: &str,
    pressed: Option<bool>,
) -> egui::Response {
    let t = design::current(ui.ctx());
    let (_, rect) = ui.allocate_space(vec2(chrome::TARGET, chrome::TARGET));
    let response = ui.interact(rect, id, Sense::click());
    let role = if pressed.is_some() {
        Role::Switch
    } else {
        Role::Button
    };
    response.widget_info(|| WidgetInfo::selected(role, true, pressed.unwrap_or(false), name));
    if response.hovered() || pressed == Some(true) {
        ui.painter()
            .rect_filled(rect, design::radius::FIELD, t.surface_3);
    }
    let ink = if pressed == Some(true) || response.hovered() {
        t.text_primary
    } else {
        t.text_secondary
    };
    icons::paint(ui.painter(), rect.shrink(4.0), icon, ink);
    focus_ring(ui, &response, rect);
    response.on_hover_text(name)
}

// ---------------------------------------------------------------------------------------------
// Size
// ---------------------------------------------------------------------------------------------

/// Width and height, with a button that swaps them.
#[derive(Debug)]
pub struct SizeField<'a> {
    group: Group<'a, 2>,
    title: &'a str,
}

impl<'a> SizeField<'a> {
    /// A field with the identity `id_salt` (unique within its panel). `labels` are the names of
    /// the two values, `title` the label of the swap button's row.
    #[must_use]
    pub fn new(
        id_salt: impl std::hash::Hash + std::fmt::Debug,
        title: &'a str,
        labels: [&'a str; 2],
        values: [Option<Length>; 2],
        unit: Unit,
    ) -> Self {
        Self {
            group: Group {
                id: Id::unique(id_salt),
                labels,
                values,
                unit,
                read_only: false,
            },
            title,
        }
    }

    /// Readable and focusable, but not editable.
    #[must_use]
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.group.read_only = read_only;
        self
    }

    /// Draws the two rows and the swap button.
    pub fn show(self, ui: &mut Ui, ctx: &Ctx<'_>) -> Option<GroupEvent<2>> {
        let base = ui.make_persistent_id(self.group.id);
        let mut out = self.group.rows(ui, ctx, base, false);
        let spec = Row {
            label: self.title,
            ..Row::default()
        };
        let name = ctx.texts.get("field-swap");
        let swapped = row(ui, ctx, &spec, |ui, _| {
            icon_button(ui, base.with("swap"), Icon::Swap, &name, None).clicked()
        })
        .inner;
        if swapped && !self.group.read_only {
            let [w, h] = self.group.values;
            out = Some(GroupEvent::Changed {
                index: 0,
                values: [h, w],
                how: How::Commit,
            });
        }
        out
    }
}

// ---------------------------------------------------------------------------------------------
// Point
// ---------------------------------------------------------------------------------------------

/// A position: x and y.
#[derive(Debug)]
pub struct PointField<'a> {
    group: Group<'a, 2>,
}

impl<'a> PointField<'a> {
    /// A field with the identity `id_salt` (unique within its panel).
    #[must_use]
    pub fn new(
        id_salt: impl std::hash::Hash + std::fmt::Debug,
        labels: [&'a str; 2],
        values: [Option<Length>; 2],
        unit: Unit,
    ) -> Self {
        Self {
            group: Group {
                id: Id::unique(id_salt),
                labels,
                values,
                unit,
                read_only: false,
            },
        }
    }

    /// Readable and focusable, but not editable.
    #[must_use]
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.group.read_only = read_only;
        self
    }

    /// Draws the two rows.
    pub fn show(self, ui: &mut Ui, ctx: &Ctx<'_>) -> Option<GroupEvent<2>> {
        let base = ui.make_persistent_id(self.group.id);
        self.group.rows(ui, ctx, base, false)
    }
}

// ---------------------------------------------------------------------------------------------
// LinkedInsets
// ---------------------------------------------------------------------------------------------

/// Four distances (head, foot, front, spine and the like) with a chain: with the chain on, an
/// input sets all four.
#[derive(Debug)]
pub struct LinkedInsets<'a> {
    group: Group<'a, 4>,
    title: &'a str,
    chain: Option<bool>,
}

impl<'a> LinkedInsets<'a> {
    /// A field with the identity `id_salt` (unique within its panel). `labels` name the four
    /// distances by context; `title` is the label of the chain's row.
    #[must_use]
    pub fn new(
        id_salt: impl std::hash::Hash + std::fmt::Debug,
        title: &'a str,
        labels: [&'a str; 4],
        values: [Option<Length>; 4],
        unit: Unit,
    ) -> Self {
        Self {
            group: Group {
                id: Id::unique(id_salt),
                labels,
                values,
                unit,
                read_only: false,
            },
            title,
            chain: None,
        }
    }

    /// The chain as the view state keeps it. Without it the field starts with the chain on when
    /// all four values are equal and remembers the switch itself.
    #[must_use]
    pub fn chain(mut self, chain: bool) -> Self {
        self.chain = Some(chain);
        self
    }

    /// Readable and focusable, but not editable.
    #[must_use]
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.group.read_only = read_only;
        self
    }

    /// Draws the chain and the four rows.
    pub fn show(self, ui: &mut Ui, ctx: &Ctx<'_>) -> Option<GroupEvent<4>> {
        let base = ui.make_persistent_id(self.group.id);
        let all_equal = self.group.values.iter().all(|v| *v == self.group.values[0])
            && self.group.values[0].is_some();
        let remembered: Option<bool> = ui.data(|d| d.get_temp(base.with("chain")));
        let chain = self.chain.or(remembered).unwrap_or(all_equal);
        let spec = Row {
            label: self.title,
            ..Row::default()
        };
        let name = ctx.texts.get("field-chain");
        let clicked = row(ui, ctx, &spec, |ui, _| {
            icon_button(
                ui,
                base.with("chain"),
                if chain {
                    Icon::Chain
                } else {
                    Icon::ChainBroken
                },
                &name,
                Some(chain),
            )
            .clicked()
        })
        .inner;
        let mut out = None;
        if clicked && !self.group.read_only {
            ui.data_mut(|d| d.insert_temp(base.with("chain"), !chain));
            out = Some(GroupEvent::Chain(!chain));
        }
        let chain_now = if clicked && !self.group.read_only {
            !chain
        } else {
            chain
        };
        self.group.rows(ui, ctx, base, chain_now).or(out)
    }
}
