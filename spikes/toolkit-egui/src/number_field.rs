// SPDX-License-Identifier: GPL-3.0-or-later

//! The "Bundsteg" number field: text in, unit expression evaluated on Enter or focus loss,
//! error as symbol plus text below the field, Esc reverts.

use egui::{Id, Key, RichText, TextEdit, Ui, accesskit};
use spike_core::session::Session;
use spike_core::units::{PT_PER_MM, Unit, eval_length, format_length};

use crate::texts;

const MAX_MM: f64 = spike_core::sheet::MAX_GUTTER_MM;

/// State of the field.
#[derive(Debug, Clone)]
pub struct NumberField {
    text: String,
    /// The session value the text was last formatted from.
    shown_pt: f64,
    error: Option<String>,
}

impl NumberField {
    /// Widget id of the text field (stable, also used to move the focus there).
    #[must_use]
    pub fn field_id() -> Id {
        Id::unique("gutter-field")
    }

    /// A field showing `value_pt`.
    #[must_use]
    pub fn new(value_pt: f64) -> Self {
        Self {
            text: format_length(value_pt, Unit::Mm),
            shown_pt: value_pt,
            error: None,
        }
    }

    /// The text in the field.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The error message, if the last input was invalid.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    fn revert(&mut self, value_pt: f64) {
        self.text = format_length(value_pt, Unit::Mm);
        self.shown_pt = value_pt;
        self.error = None;
    }

    fn commit(&mut self, session: &Session) {
        match eval_length(&self.text, Unit::Mm) {
            Ok(v) if !(0.0..=MAX_MM * PT_PER_MM + 1e-9).contains(&v) => {
                self.error = Some(texts::GUTTER_RANGE.to_owned());
            }
            Ok(v) => {
                session.update(|s| s.gutter_pt = v);
                self.revert(session.snapshot().gutter_pt);
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    /// Shows label, field and error line. `focus` moves the keyboard focus into the field.
    pub fn show(&mut self, ui: &mut Ui, session: &Session, focus: bool) {
        let current = session.snapshot().gutter_pt;
        // Follow changes made elsewhere (second window, palette) as long as nothing is being
        // edited: the text still equals what we formatted last.
        if self.error.is_none() && self.text == format_length(self.shown_pt, Unit::Mm) {
            self.revert(current);
        }
        let id = Self::field_id();
        if focus {
            ui.memory_mut(|m| m.request_focus(id));
        }
        // Esc already surrenders the focus at the start of the pass, so ask for the last frame.
        let had_focus = ui.memory(|m| m.has_focus(id) || m.had_focus_last_frame(id));
        let escape = had_focus && ui.input(|i| i.key_pressed(Key::Escape));
        if escape {
            self.revert(current);
        }

        let edit = ui
            .horizontal(|ui| {
                let label = ui.label(texts::GUTTER);
                let edit = ui.add(
                    TextEdit::singleline(&mut self.text)
                        .id(id)
                        .desired_width(110.0),
                );
                edit.labelled_by(label.id)
            })
            .inner;

        let entered = ui.input(|i| i.key_pressed(Key::Enter));
        if edit.lost_focus() && !escape {
            self.commit(session);
            if self.error.is_some() && entered {
                // Keep the user in the field to fix the input.
                ui.memory_mut(|m| m.request_focus(id));
            }
        }

        if let Some(message) = &self.error {
            let line = ui.colored_label(
                ui.visuals().warn_fg_color,
                RichText::new(format!("⚠ {message}")),
            );
            let error_id = line.id;
            ui.ctx().accesskit_node_builder(edit.id, |n| {
                n.set_invalid(accesskit::Invalid::True);
                n.set_error_message(error_id.accesskit_id());
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commit_applies_valid_and_keeps_invalid() {
        let session = Session::new();
        let mut field = NumberField::new(session.snapshot().gutter_pt);
        assert_eq!(field.text(), "5 mm");
        field.text = "10 mm + 2 cm".to_owned();
        field.commit(&session);
        assert_eq!(field.text(), "30 mm");
        assert!(field.error().is_none());
        field.text = "2 furlong".to_owned();
        field.commit(&session);
        assert!(field.error().is_some());
        assert_eq!(field.text(), "2 furlong");
        assert_eq!(
            format_length(session.snapshot().gutter_pt, Unit::Mm),
            "30 mm"
        );
        field.text = "80 mm".to_owned();
        field.commit(&session);
        assert_eq!(field.error(), Some(texts::GUTTER_RANGE));
    }
}
