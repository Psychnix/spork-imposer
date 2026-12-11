// SPDX-License-Identifier: GPL-3.0-or-later

//! The text fields (`shell.md` 12.2): `Text`, `TextArea`, `Date`, `Range` and, with variables
//! and a parser behind them, `TemplateField` and `ExpressionField`.
//!
//! All of them keep a draft: a change is confirmed with `Enter`, `Tab` or by leaving the field,
//! `Esc` throws it away, and a draft the check refuses stays with its message (U3).

use std::sync::Arc;

use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use egui::{
    Area, Color32, EventFilter, FontId, Frame, Galley, Id, Key, Modifiers, Order, Sense, Stroke,
    TextBuffer, TextEdit, Ui,
};
use spork_expr::{Expression, PageRange, Template};

use super::row::{Ctx, Level, Message, Row, row};
use crate::design::{self, size};

/// What a text field holds and checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKind {
    /// One line of text.
    Plain,
    /// Several lines; `Enter` starts a new line, `Ctrl+Enter` confirms.
    Multiline,
    /// A date `YYYY-MM-DD` (`JJJJ-MM-TT`), empty for none.
    Date,
    /// A page range expression (`1-8, 13`, `gerade`).
    Range,
    /// Text with `{variable}` placeholders, shown in the monospace font.
    Template,
    /// An expression of `spork-expr`, shown in the monospace font.
    Expression,
}

impl TextKind {
    fn mono(self) -> bool {
        matches!(self, Self::Template | Self::Expression)
    }
}

/// What a text field reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextEvent {
    /// The draft was confirmed; the field sends this text (an empty text means `null` where the
    /// field spec says so).
    Commit(String),
}

/// `true` for a real date `YYYY-MM-DD`. The month length and the leap year follow the calendar;
/// no clock is read.
#[must_use]
pub fn valid_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| -> Option<u32> {
        let part = &text[range];
        part.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| part.parse().ok())
            .flatten()
    };
    let (Some(year), Some(month), Some(day)) = (digits(0..4), digits(5..7), digits(8..10)) else {
        return false;
    };
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

/// The variable paths of the template `text` that are not in `known`, in source order. A text
/// that is no template has none to name.
#[must_use]
pub fn unknown_variables(text: &str, known: &[&str]) -> Vec<String> {
    let Ok(template) = Template::parse(text) else {
        return Vec::new();
    };
    unknown_of(template.variables().iter().map(|p| p.join(".")), known)
}

/// The same for the expression `text`. It is read as an expression and never as a template: a
/// text without braces is a valid template (all literal text), so it would show no variables.
#[must_use]
pub fn unknown_expression_variables(
    text: &str,
    style: spork_geom::DecimalStyle,
    known: &[&str],
) -> Vec<String> {
    let Ok(expression) = Expression::parse_with(text, style) else {
        return Vec::new();
    };
    unknown_of(expression.variables().iter().map(|p| p.join(".")), known)
}

fn unknown_of(paths: impl Iterator<Item = String>, known: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for path in paths {
        if !known.contains(&path.as_str()) && !out.contains(&path) {
            out.push(path);
        }
    }
    out
}

/// A text field. `value` is `None` for a mixed selection.
#[derive(Debug)]
pub struct TextField<'a> {
    id: Id,
    kind: TextKind,
    value: Option<&'a str>,
    read_only: bool,
    hint: Option<&'a str>,
    /// The variables the field offers and knows (`{` opens the list in a template).
    variables: &'a [&'a str],
}

/// What is typed and not yet confirmed.
#[derive(Clone, Debug, Default)]
struct State {
    draft: Option<String>,
    base: String,
    /// The check refused the draft; it stays with its message.
    refused: bool,
    /// The selected entry of the variable list.
    pick: usize,
}

impl<'a> TextField<'a> {
    /// A field with the identity `id_salt` (unique within its panel).
    #[must_use]
    pub fn new(
        id_salt: impl std::hash::Hash + std::fmt::Debug,
        kind: TextKind,
        value: Option<&'a str>,
    ) -> Self {
        Self {
            id: Id::unique(id_salt),
            kind,
            value,
            read_only: false,
            hint: None,
            variables: &[],
        }
    }

    /// Readable and focusable, but not editable.
    #[must_use]
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// The grey text of an empty field.
    #[must_use]
    pub fn hint(mut self, hint: &'a str) -> Self {
        self.hint = Some(hint);
        self
    }

    /// The variables of a template or an expression, for the list and the check.
    #[must_use]
    pub fn variables(mut self, variables: &'a [&'a str]) -> Self {
        self.variables = variables;
        self
    }

    /// Draws the field in its row and returns what the user did.
    pub fn show(self, ui: &mut Ui, ctx: &Ctx<'_>, spec: &Row<'_>) -> Option<TextEvent> {
        let id = ui.make_persistent_id(self.id);
        let mut state: State = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        let shown = self.value.unwrap_or_default().to_owned();
        let checked = state
            .draft
            .as_deref()
            .filter(|draft| *draft != state.base)
            .map(|draft| self.check(ctx, draft));
        let own = checked.as_ref().and_then(|(error, _)| error.clone());
        let warning = checked.and_then(|(_, warning)| warning);
        let mut row_spec = spec.clone();
        if self.kind == TextKind::Multiline {
            row_spec.lines = 3;
        }
        let message = own.or(warning).or_else(|| spec.message.cloned());
        row_spec.message = message.as_ref();
        let mut event = None;
        row(ui, ctx, &row_spec, |ui, label| {
            event = self.input(ui, ctx, label, id, &mut state, &shown);
        });
        ui.data_mut(|d| d.insert_temp(id, state));
        event
    }

    /// The check of a draft: an error that refuses it, and a warning that lets it through.
    fn check(&self, ctx: &Ctx<'_>, text: &str) -> (Option<Message>, Option<Message>) {
        let text = text.trim_end();
        if text.is_empty() {
            return (None, None);
        }
        let error = |text: String| (Some(Message::error(text)), None);
        match self.kind {
            TextKind::Plain | TextKind::Multiline => (None, None),
            TextKind::Date => {
                if valid_date(text) {
                    (None, None)
                } else {
                    error(ctx.texts.get("field-error-date"))
                }
            }
            TextKind::Range => match PageRange::parse(text) {
                Ok(_) => (None, None),
                Err(e) => error(ctx.texts.expr_error(&e)),
            },
            TextKind::Template => match Template::parse(text) {
                Ok(_) => (None, self.unknown_warning(ctx, text)),
                Err(e) => error(ctx.texts.expr_error(&e)),
            },
            TextKind::Expression => match Expression::parse_with(text, ctx.style) {
                Ok(_) => (None, self.unknown_warning(ctx, text)),
                Err(e) => error(ctx.texts.expr_error(&e)),
            },
        }
    }

    fn unknown_warning(&self, ctx: &Ctx<'_>, text: &str) -> Option<Message> {
        if self.variables.is_empty() {
            return None;
        }
        let unknown = match self.kind {
            TextKind::Expression => unknown_expression_variables(text, ctx.style, self.variables),
            _ => unknown_variables(text, self.variables),
        };
        let first = unknown.first()?;
        Some(Message {
            level: Level::Warning,
            text: ctx
                .texts
                .fmt("field-unknown-variable", &[("name", first.as_str())]),
        })
    }

    fn input(
        &self,
        ui: &mut Ui,
        ctx: &Ctx<'_>,
        label: &egui::Response,
        id: Id,
        state: &mut State,
        shown: &str,
    ) -> Option<TextEvent> {
        let edit_id = id.with("edit");
        // A draft that nobody changed follows the value.
        if let Some(draft) = &mut state.draft
            && *draft == state.base
        {
            shown.clone_into(draft);
            shown.clone_into(&mut state.base);
        }
        let focused = ui.memory(|m| m.has_focus(edit_id));
        if focused && state.draft.is_none() && !self.read_only {
            state.base = shown.to_owned();
            state.draft = Some(shown.to_owned());
        }
        let mut buffer = match (&state.draft, self.value) {
            (Some(draft), _) => draft.clone(),
            (None, Some(_)) => shown.to_owned(),
            (None, None) => ctx.texts.get("field-mixed"),
        };
        let multiline = self.kind == TextKind::Multiline;

        // The list of variables takes its keys before the text edit sees them.
        let mut completed = false;
        let candidates = if focused && !self.read_only {
            self.candidates(ui, edit_id, &buffer)
        } else {
            Vec::new()
        };
        if !candidates.is_empty() {
            completed = self.complete_keys(ui, edit_id, &mut buffer, state, &candidates);
        } else {
            state.pick = 0;
        }

        let t = design::current(ui.ctx());
        let font = if self.kind.mono() {
            FontId::monospace(size::MD)
        } else {
            FontId::proportional(size::MD)
        };
        let mixed = state.draft.is_none() && self.value.is_none();
        let refused = state.refused;
        let known = self.variables;
        let highlight = self.kind == TextKind::Template;
        let mut layouter = |ui: &Ui, text: &dyn TextBuffer, wrap: f32| -> Arc<Galley> {
            let mut job = if highlight {
                template_job(ui, text.as_str(), known, &font)
            } else {
                LayoutJob::simple(
                    text.as_str().to_owned(),
                    font.clone(),
                    Color32::PLACEHOLDER,
                    f32::INFINITY,
                )
            };
            job.wrap.max_width = wrap;
            ui.painter().layout_job(job)
        };
        let mut edit = if multiline {
            TextEdit::multiline(&mut buffer).desired_rows(3)
        } else {
            TextEdit::singleline(&mut buffer)
        }
        .id(edit_id)
        .desired_width(f32::INFINITY)
        .font(font.clone())
        .layouter(&mut layouter);
        if let Some(hint) = self.hint {
            edit = edit.hint_text(hint);
        }
        if mixed {
            edit = edit.text_color(t.text_secondary);
        } else if refused {
            edit = edit.text_color(t.danger);
        }
        let response = ui.add(edit).labelled_by(label.id);
        let mut event = None;
        if response.has_focus()
            && !self
                .candidates(ui, edit_id, &response_text(state, shown))
                .is_empty()
        {
            // `Tab` inserts from the list instead of moving the focus.
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    edit_id,
                    EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                );
            });
        }

        if (response.changed() || completed) && !self.read_only {
            state.draft = Some(buffer);
            state.refused = false;
        }
        if response.gained_focus() {
            select_all(ui, edit_id, state.draft.as_deref().unwrap_or(shown));
        }
        if multiline
            && response.has_focus()
            && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter))
        {
            response.surrender_focus();
        }
        let escape = ui.input(|i| i.key_pressed(Key::Escape));
        if response.lost_focus() {
            if escape {
                state.draft = None;
                state.refused = false;
            } else if let Some(draft) = state.draft.take() {
                if draft == state.base || draft == shown {
                    state.refused = false;
                } else if self.check(ctx, &draft).0.is_some() {
                    // The draft stays, with its message.
                    state.draft = Some(draft);
                    state.refused = true;
                    ui.ctx().request_repaint();
                } else {
                    state.refused = false;
                    event = Some(TextEvent::Commit(draft.trim_end().to_owned()));
                }
            }
        }
        if response.has_focus() && !self.read_only {
            let candidates = self.candidates(ui, edit_id, &response_text(state, shown));
            if !candidates.is_empty() {
                list_popup(ui, &response, &candidates, state.pick);
            }
        }
        event
    }

    /// The variables that fit the word before the cursor.
    fn candidates(&self, ui: &Ui, edit_id: Id, text: &str) -> Vec<String> {
        if self.variables.is_empty()
            || !matches!(self.kind, TextKind::Template | TextKind::Expression)
        {
            return Vec::new();
        }
        let cursor = TextEdit::load_state(ui.ctx(), edit_id)
            .and_then(|s| s.cursor.char_range())
            .map_or_else(|| text.chars().count(), |r| r.primary.index.into());
        let Some((prefix, _)) = word_before(text, cursor, self.kind == TextKind::Template) else {
            return Vec::new();
        };
        self.variables
            .iter()
            .filter(|v| v.starts_with(&prefix) && **v != prefix)
            .map(|v| (*v).to_owned())
            .collect()
    }

    /// `ArrowUp`/`ArrowDown` move in the list, `Enter` and `Tab` insert, `Esc` closes it. Returns
    /// `true` when the text changed.
    fn complete_keys(
        &self,
        ui: &Ui,
        edit_id: Id,
        buffer: &mut String,
        state: &mut State,
        candidates: &[String],
    ) -> bool {
        let down = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown));
        let up = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp));
        let insert = ui.input_mut(|i| {
            i.consume_key(Modifiers::NONE, Key::Enter) || i.consume_key(Modifiers::NONE, Key::Tab)
        });
        state.pick = state.pick.min(candidates.len() - 1);
        if down {
            state.pick = (state.pick + 1) % candidates.len();
        }
        if up {
            state.pick = (state.pick + candidates.len() - 1) % candidates.len();
        }
        if !insert {
            return false;
        }
        let template = self.kind == TextKind::Template;
        let cursor = TextEdit::load_state(ui.ctx(), edit_id)
            .and_then(|s| s.cursor.char_range())
            .map_or_else(|| buffer.chars().count(), |r| r.primary.index.into());
        let Some((prefix, start)) = word_before(buffer, cursor, template) else {
            return false;
        };
        let name = &candidates[state.pick];
        let closing = if template { "}" } else { "" };
        let chars: Vec<char> = buffer.chars().collect();
        let head: String = chars[..start].iter().collect();
        let tail: String = chars[start + prefix.chars().count()..].iter().collect();
        let tail = match tail.strip_prefix('}') {
            Some(rest) if template => rest.to_owned(),
            _ => tail,
        };
        let end = start + name.chars().count() + closing.chars().count();
        *buffer = format!("{head}{name}{closing}{tail}");
        if let Some(mut edit_state) = TextEdit::load_state(ui.ctx(), edit_id) {
            edit_state
                .cursor
                .set_char_range(Some(CCursorRange::one(CCursor::new(end))));
            edit_state.store(ui.ctx(), edit_id);
        }
        state.pick = 0;
        true
    }
}

/// The text of the field now: the draft, or the value.
fn response_text(state: &State, shown: &str) -> String {
    state.draft.clone().unwrap_or_else(|| shown.to_owned())
}

/// The word the cursor stands in: for a template the text after the last `{` that is not closed,
/// for an expression the run of name characters. Returns the word and where it starts.
fn word_before(text: &str, cursor: usize, template: bool) -> Option<(String, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let cursor = cursor.min(chars.len());
    let is_name = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
    let mut start = cursor;
    while start > 0 && is_name(chars[start - 1]) {
        start -= 1;
    }
    if template {
        (start > 0 && chars[start - 1] == '{')
            .then(|| (chars[start..cursor].iter().collect(), start))
    } else {
        (start < cursor && !chars[start].is_ascii_digit())
            .then(|| (chars[start..cursor].iter().collect(), start))
    }
}

/// The list under the field.
fn list_popup(ui: &Ui, field: &egui::Response, candidates: &[String], pick: usize) {
    let t = design::current(ui.ctx());
    Area::new(field.id.with("variables"))
        .order(Order::Foreground)
        .fixed_pos(field.rect.left_bottom())
        .show(ui.ctx(), |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width(field.rect.width().min(260.0));
                for (index, name) in candidates.iter().take(8).enumerate() {
                    let text = egui::RichText::new(name)
                        .font(FontId::monospace(size::SM))
                        .color(if index == pick {
                            t.text_primary
                        } else {
                            t.text_secondary
                        });
                    let (rect, response) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 20.0),
                        Sense::hover(),
                    );
                    if index == pick {
                        ui.painter()
                            .rect_filled(rect, design::radius::FIELD, t.surface_2);
                    }
                    ui.put(rect.shrink2(egui::vec2(4.0, 0.0)), egui::Label::new(text));
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::Role::ListBoxOption,
                            true,
                            index == pick,
                            name,
                        )
                    });
                }
            });
        });
}

/// The template with its `{…}` parts highlighted and unknown variables underlined.
fn template_job(ui: &Ui, text: &str, known: &[&str], font: &FontId) -> LayoutJob {
    let t = design::current(ui.ctx());
    let unknown = if known.is_empty() {
        Vec::new()
    } else {
        unknown_variables(text, known)
    };
    let plain = TextFormat::simple(font.clone(), Color32::PLACEHOLDER);
    let mut job = LayoutJob::default();
    let mut rest = text;
    while !rest.is_empty() {
        let Some(open) = rest.find('{') else {
            job.append(rest, 0.0, plain.clone());
            break;
        };
        job.append(&rest[..open], 0.0, plain.clone());
        let after = &rest[open..];
        let close = after.find('}').map_or(after.len(), |c| c + 1);
        let part = &after[..close];
        let mut format = TextFormat::simple(font.clone(), t.accent);
        if unknown.iter().any(|name| part.contains(name.as_str())) {
            format.underline = Stroke::new(1.5, t.warning);
        }
        job.append(part, 0.0, format);
        rest = &after[close..];
    }
    job
}

fn select_all(ui: &Ui, edit_id: Id, text: &str) {
    if let Some(mut state) = TextEdit::load_state(ui.ctx(), edit_id) {
        let end = text.chars().count();
        state
            .cursor
            .set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(end))));
        state.store(ui.ctx(), edit_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_follow_the_calendar() {
        assert!(valid_date("2024-02-29"));
        assert!(!valid_date("2023-02-29"));
        assert!(!valid_date("1900-02-29"));
        assert!(valid_date("2000-02-29"));
        assert!(valid_date("2025-12-31"));
        assert!(!valid_date("2025-13-01"));
        assert!(!valid_date("2025-04-31"));
        assert!(!valid_date("2025-00-10"));
        assert!(!valid_date("25-04-10"));
        assert!(!valid_date("2025/04/10"));
        assert!(!valid_date("2025-4-10"));
        assert!(!valid_date("2025-04-1a"));
        assert!(!valid_date(""));
    }

    #[test]
    fn unknown_variables_are_listed_once_in_source_order() {
        let known = ["sheet.index", "job.name"];
        assert!(unknown_variables("{sheet.index} of {job.name}", &known).is_empty());
        assert_eq!(
            unknown_variables("{sheet.total} {job.client} {sheet.total}", &known),
            ["sheet.total", "job.client"]
        );
        // A text that does not parse has no variables to name.
        assert!(unknown_variables("{sheet", &known).is_empty());
    }

    #[test]
    fn the_variables_of_an_expression_are_read_as_an_expression() {
        let known = ["sheet.index", "job.name"];
        let style = spork_geom::DecimalStyle::Point;
        // Without braces the text is a valid template too, but its words are variables here.
        assert_eq!(
            unknown_expression_variables("sheet.count + 1", style, &known),
            ["sheet.count"]
        );
        assert!(unknown_expression_variables("sheet.index + 1", style, &known).is_empty());
        assert!(unknown_expression_variables("1 +", style, &known).is_empty());
        assert!(unknown_variables("sheet.count + 1", &known).is_empty());
    }

    #[test]
    fn the_word_before_the_cursor() {
        assert_eq!(word_before("a {sh", 5, true), Some(("sh".into(), 3)));
        assert_eq!(word_before("a {", 3, true), Some((String::new(), 3)));
        assert_eq!(word_before("a sh", 4, true), None);
        assert_eq!(word_before("{a} sh", 6, true), None);
        assert_eq!(word_before("1 + sh", 6, false), Some(("sh".into(), 4)));
        assert_eq!(word_before("1 + 2", 5, false), None);
        assert_eq!(
            word_before("sheet.i", 7, false),
            Some(("sheet.i".into(), 0))
        );
    }
}
