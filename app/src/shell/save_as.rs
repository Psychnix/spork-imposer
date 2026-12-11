// SPDX-License-Identifier: GPL-3.0-or-later

//! The popover that asks for the name of a new workspace (`docs/specs/ui/shell.md` 4.3): a name
//! field with the suggestion "<name> 2". `Enter` saves, `Esc` cancels.

use egui::{Align2, Area, Frame, Key, Margin, Order, Stroke, TextEdit, Ui, Vec2};

use crate::design::Tokens;
use crate::design::tokens::{chrome, radius, space};
use crate::texts::Texts;

/// What the popover holds while it is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    /// The workspace whose layout is saved.
    pub from: String,
    /// The name in the field.
    pub name: String,
    focused: bool,
}

impl State {
    /// A popover for a copy of `from` with the suggested `name`.
    #[must_use]
    pub fn new(from: String, name: String) -> Self {
        Self {
            from,
            name,
            focused: false,
        }
    }
}

/// What the user chose in the popover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Save the layout under the name.
    Save,
    /// Close without saving.
    Cancel,
}

/// Shows the popover under the row of the workspaces. Returns what the user chose in this frame.
pub fn show(ctx: &egui::Context, texts: &Texts, t: &Tokens, state: &mut State) -> Option<Event> {
    let mut event = None;
    Area::new(egui::Id::unique("workspace-save-as"))
        .order(Order::Foreground)
        .anchor(
            Align2::RIGHT_TOP,
            Vec2::new(
                -space::S4,
                chrome::HEADER + chrome::DOC_ROW + chrome::WORKSPACE_ROW,
            ),
        )
        .show(ctx, |ui| {
            Frame::new()
                .fill(t.surface_2)
                .stroke(Stroke::new(1.0, t.border_strong))
                .corner_radius(radius::CARD)
                .inner_margin(Margin::same(space::S3 as i8))
                .show(ui, |ui| event = content(ui, texts, state));
        });
    // `Esc` cancels from anywhere in the popover.
    if event.is_none() && ctx.input(|i| i.key_pressed(Key::Escape)) {
        event = Some(Event::Cancel);
    }
    event
}

fn content(ui: &mut Ui, texts: &Texts, state: &mut State) -> Option<Event> {
    let mut event = None;
    ui.set_width(280.0);
    let label = ui.label(texts.get("ui-workspace-name"));
    let field = ui.add(
        TextEdit::singleline(&mut state.name)
            .desired_width(f32::INFINITY)
            .hint_text(texts.get("ui-workspace-name")),
    );
    let field = field.labelled_by(label.id);
    if !state.focused {
        field.request_focus();
        state.focused = true;
    }
    if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
        event = Some(Event::Save);
    }
    ui.add_space(space::S2);
    ui.horizontal(|ui| {
        let can_save = !state.name.trim().is_empty();
        if ui
            .add_enabled(can_save, egui::Button::new(texts.get("ui-workspace-save")))
            .clicked()
        {
            event = Some(Event::Save);
        }
        if ui.button(texts.get("ui-workspace-save-cancel")).clicked() {
            event = Some(Event::Cancel);
        }
    });
    event
}
