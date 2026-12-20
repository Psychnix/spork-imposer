// SPDX-License-Identifier: GPL-3.0-or-later

//! The number field (`shell.md` 12.2): a length with a unit, a plain number or a percentage.
//!
//! - **Input:** `,` or `.` as decimal separator, no grouping; units `mm`, `cm`, `in`, `"`, `pt`
//!   and `%`; unit arithmetic (`210mm/2 - 3`, [`crate::inspector::units`]).
//! - **Confirm** with `Enter`, `Tab` or by leaving the field: [`Event::Commit`]. An invalid draft
//!   stays, with its message under the field; the caller keeps showing the last valid value.
//!   `Esc` throws the draft away.
//! - **Arrow keys** step by the unit (0.1 mm, 0.01 cm, 0.01 in, 1 pt), `Shift` × 10, `Alt` × 0.1.
//!   Steps in a row without leaving the field say [`Event::Step::replace_last`].
//! - **Dragging the label** changes the value by one step per 4 px, as a gesture
//!   ([`DragPhase`]): the caller sends `begin_tx`, `dispatch` with absolute values, `commit_tx`
//!   (`Esc` is [`DragPhase::Cancel`] and gives back the start value).
//! - **Mixed:** with no value the field says "mixed"; an input sets the value for all.

use egui::text::{CCursor, CCursorRange};
use egui::{Align2, Id, Key, Modifiers, TextEdit, Ui};
use spork_geom::{DecimalStyle, Length, Unit};

use super::row::{Ctx, Message, Row, row};
use crate::design::{self, size};
use crate::inspector::units::{self, EvalError};

/// Pixels of dragging per step.
pub const DRAG_PIXELS_PER_STEP: f32 = 4.0;

/// What the field edits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NumberKind {
    /// A length; the unit is the one of the field (the unit setting).
    Length(Unit),
    /// A plain number with `decimals` places (`0` for an integer), in `min..=max` when given.
    Number {
        /// Places shown and the step of the arrow keys (`0`: step 1).
        decimals: u8,
        /// The range, if the value has one.
        range: Option<(f64, f64)>,
    },
    /// A percentage, in `min..=max` when given.
    Percent {
        /// The range, if the value has one.
        range: Option<(f64, f64)>,
    },
}

impl NumberKind {
    /// A count: a whole number from `min` up to `max`.
    #[must_use]
    pub fn integer(min: f64, max: f64) -> Self {
        Self::Number {
            decimals: 0,
            range: Some((min, max)),
        }
    }

    fn range(self) -> Option<(f64, f64)> {
        match self {
            Self::Length(_) => None,
            Self::Number { range, .. } | Self::Percent { range } => range,
        }
    }

    /// The text behind the input.
    fn unit_text(self) -> Option<String> {
        match self {
            Self::Length(unit) => Some(unit.to_string()),
            Self::Percent { .. } => Some("%".to_owned()),
            Self::Number { .. } => None,
        }
    }
}

/// A value of the field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    /// A length, in the unit it was entered in.
    Length(Length),
    /// A plain number or a percentage.
    Number(f64),
}

/// The phase of a drag on the label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragPhase {
    /// The drag began; `value` is the value before it.
    Start,
    /// The value changed; `value` is absolute.
    Move,
    /// The mouse was released; `value` is the last one.
    End,
    /// `Esc`; `value` is the value from before the drag.
    Cancel,
}

/// What the user did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// A confirmed input.
    Commit(Value),
    /// An arrow key stepped the value. `replace_last` is set for the second and every further
    /// step in a row: the caller replaces the last history step (`replace_last` of `dispatch`).
    Step {
        /// The new value.
        value: Value,
        /// Replace the last history step.
        replace_last: bool,
    },
    /// A gesture on the label.
    Drag {
        /// The phase.
        phase: DragPhase,
        /// The value (see [`DragPhase`]).
        value: Value,
    },
}

/// Why an input is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputError {
    /// The text could not be evaluated.
    Eval(EvalError),
    /// The number is outside the range of the field.
    OutOfRange,
}

impl InputError {
    /// The Fluent message of the error.
    #[must_use]
    pub fn message_id(self) -> &'static str {
        match self {
            Self::Eval(error) => error.kind.message_id(),
            Self::OutOfRange => "field-error-out-of-range",
        }
    }
}

/// The places a length is shown with, by unit.
fn places(unit: Unit) -> usize {
    match unit {
        Unit::Mm | Unit::Pt | Unit::Px { .. } => 3,
        Unit::Cm | Unit::In => 4,
    }
}

/// The number as the field shows it (without the unit, which stands behind the input).
#[must_use]
pub fn text_of(kind: NumberKind, value: Value, style: DecimalStyle) -> String {
    match (kind, value) {
        (NumberKind::Length(unit), Value::Length(length)) => {
            let shown = length.convert(unit);
            units::display_number(shown.value(), places(unit), style)
        }
        (NumberKind::Number { decimals, .. }, Value::Number(number)) => {
            units::display_number(number, usize::from(decimals), style)
        }
        (NumberKind::Percent { .. }, Value::Number(number)) => {
            units::display_number(number, 2, style)
        }
        // A value of the wrong kind is a mistake of the caller; show something readable.
        (_, Value::Length(length)) => length.display(style),
        (_, Value::Number(number)) => units::display_number(number, 3, style),
    }
}

/// Reads an input of the field.
///
/// # Errors
/// [`InputError`] when the text cannot be evaluated or is out of range.
pub fn parse(kind: NumberKind, text: &str, style: DecimalStyle) -> Result<Value, InputError> {
    let value = match kind {
        NumberKind::Length(unit) => {
            Value::Length(units::parse_length(text, style, unit).map_err(InputError::Eval)?)
        }
        NumberKind::Number { decimals, .. } => {
            let number = units::parse_number(text, style, false).map_err(InputError::Eval)?;
            Value::Number(if decimals == 0 {
                number.round()
            } else {
                number
            })
        }
        NumberKind::Percent { .. } => {
            Value::Number(units::parse_number(text, style, true).map_err(InputError::Eval)?)
        }
    };
    if let (Some((min, max)), Value::Number(number)) = (kind.range(), value)
        && !(min..=max).contains(&number)
    {
        return Err(InputError::OutOfRange);
    }
    Ok(value)
}

/// How many steps one arrow key press or one drag distance makes: `Shift` × 10, `Alt` × 0.1.
#[must_use]
pub fn multiplier(modifiers: Modifiers) -> f64 {
    if modifiers.shift {
        10.0
    } else if modifiers.alt {
        0.1
    } else {
        1.0
    }
}

fn round_to_places(value: f64) -> f64 {
    (value * 1e6).round() / 1e6 + 0.0
}

/// The value `steps` steps away (a step is the size of the kind, times `multiplier`). A length
/// keeps its unit and steps by the unit.
#[must_use]
pub fn step_value(kind: NumberKind, value: Value, steps: f64, multiplier: f64) -> Value {
    let change = steps * multiplier;
    let stepped = match (kind, value) {
        (_, Value::Length(length)) => {
            let unit = length.unit();
            Value::Length(
                Length::new(
                    round_to_places(length.value() + change * units::step_of(unit)),
                    unit,
                )
                .unwrap_or(length),
            )
        }
        (NumberKind::Number { decimals, .. }, Value::Number(number)) => {
            let step = if decimals == 0 { 1.0 } else { 0.1 };
            Value::Number(round_to_places(number + change * step))
        }
        (_, Value::Number(number)) => Value::Number(round_to_places(number + change)),
    };
    clamp(kind, stepped)
}

fn clamp(kind: NumberKind, value: Value) -> Value {
    match (kind.range(), value) {
        (Some((min, max)), Value::Number(number)) => Value::Number(number.clamp(min, max)),
        _ => value,
    }
}

/// The value after dragging the label by `pixels` from `start`.
#[must_use]
pub fn drag_value(kind: NumberKind, start: Value, pixels: f32, multiplier: f64) -> Value {
    let steps = (f64::from(pixels) / f64::from(DRAG_PIXELS_PER_STEP)).trunc();
    step_value(kind, start, steps, multiplier)
}

/// What the field remembers between frames.
#[derive(Clone, Debug, Default)]
struct State {
    /// The text being typed, while there is a draft.
    draft: Option<String>,
    /// What the field showed when the draft began: a draft equal to it is no change.
    base: String,
    /// Why the draft was refused.
    error: Option<InputError>,
    /// The last event was a step: the next one replaces it in the history.
    stepping: bool,
    /// The drag on the label, if one is going on.
    drag: Option<Drag>,
}

#[derive(Clone, Copy, Debug)]
struct Drag {
    start: Value,
    from_x: f32,
    cancelled: bool,
    last: Value,
}

/// A number field. `value` is `None` for a mixed selection.
#[derive(Debug)]
pub struct NumberField {
    id: Id,
    kind: NumberKind,
    value: Option<Value>,
    read_only: bool,
}

impl NumberField {
    /// A field with the identity `id_salt` (unique within its panel).
    #[must_use]
    pub fn new(
        id_salt: impl std::hash::Hash + std::fmt::Debug,
        kind: NumberKind,
        value: Option<Value>,
    ) -> Self {
        Self {
            id: Id::unique(id_salt),
            kind,
            value,
            read_only: false,
        }
    }

    /// Readable and focusable, but not editable.
    #[must_use]
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Draws the field in its row and returns what the user did.
    pub fn show(self, ui: &mut Ui, ctx: &Ctx<'_>, spec: &Row<'_>) -> Option<Event> {
        let id = ui.make_persistent_id(self.id);
        let mut state: State = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        let unit_text = self.kind.unit_text();
        let own = state
            .error
            .map(|e| Message::error(ctx.texts.get(e.message_id())));
        let mut row_spec = spec.clone();
        row_spec.drag_label = !self.read_only && self.value.is_some();
        row_spec.unit = unit_text.as_deref();
        row_spec.message = own.as_ref().or(spec.message);
        let mut event = None;
        let description = super::row::description(ctx, &row_spec);
        row(ui, ctx, &row_spec, |ui, label| {
            event = self.input(ui, ctx, label, id, &mut state, description);
        });
        ui.data_mut(|d| d.insert_temp(id, state));
        event
    }

    fn input(
        &self,
        ui: &mut Ui,
        ctx: &Ctx<'_>,
        label: &egui::Response,
        id: Id,
        state: &mut State,
        description: Option<String>,
    ) -> Option<Event> {
        let style = ctx.style;
        let edit_id = id.with("edit");
        let shown = self
            .value
            .map(|value| text_of(self.kind, value, style))
            .unwrap_or_default();
        // A draft that nobody changed follows the value (undo while the field has the focus).
        if let Some(draft) = &mut state.draft
            && *draft == state.base
        {
            draft.clone_from(&shown);
            state.base.clone_from(&shown);
        }
        let focused = ui.memory(|m| m.has_focus(edit_id));
        if focused && state.draft.is_none() && !self.read_only {
            state.base.clone_from(&shown);
            state.draft = Some(shown.clone());
        }
        let mixed_word = ctx.texts.get("field-mixed");
        let mut buffer = match (&state.draft, self.value) {
            (Some(draft), _) => draft.clone(),
            (None, Some(_)) => shown.clone(),
            (None, None) => mixed_word,
        };
        let t = design::current(ui.ctx());
        let mut edit = TextEdit::singleline(&mut buffer)
            .id(edit_id)
            .align(Align2::RIGHT_CENTER)
            .desired_width(f32::INFINITY)
            .font(egui::FontId::proportional(size::MD));
        if state.draft.is_none() && self.value.is_none() {
            edit = edit.text_color(t.text_secondary);
        } else if state.error.is_some() {
            edit = edit.text_color(t.danger);
        }
        let response = ui.add(edit).labelled_by(label.id);
        if let Some(description) = description {
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_description(description));
        }
        let mut event = None;

        if response.changed() && !self.read_only {
            state.draft = Some(buffer);
            state.error = None;
            state.stepping = false;
        }
        if response.gained_focus() {
            select_all(ui, edit_id, state.draft.as_deref().unwrap_or(&shown));
        }
        let escape = ui.input(|i| i.key_pressed(Key::Escape));
        if response.has_focus() && !self.read_only {
            event = event.or_else(|| self.steps(ui, style, state));
        }
        if response.lost_focus() {
            state.stepping = false;
            if escape {
                state.draft = None;
                state.error = None;
            } else if let Some(draft) = state.draft.take() {
                if draft == state.base || draft == shown {
                    state.error = None;
                } else {
                    match parse(self.kind, &draft, style) {
                        Ok(value) => {
                            state.error = None;
                            event = Some(Event::Commit(value));
                        }
                        Err(error) => {
                            // The draft stays, with its message.
                            state.draft = Some(draft);
                            state.error = Some(error);
                            ui.ctx().request_repaint();
                        }
                    }
                }
            }
        }
        event.or_else(|| self.drag(ui, label, state))
    }

    /// The arrow keys.
    fn steps(&self, ui: &mut Ui, style: DecimalStyle, state: &mut State) -> Option<Event> {
        let mut found = None;
        // The modified keys first: `consume_key` ignores a `Shift` that the pattern leaves out.
        for modifiers in [Modifiers::SHIFT, Modifiers::ALT, Modifiers::NONE] {
            for (key, direction) in [(Key::ArrowUp, 1.0), (Key::ArrowDown, -1.0)] {
                if found.is_none() && ui.input_mut(|i| i.consume_key(modifiers, key)) {
                    found = Some((direction, multiplier(modifiers)));
                }
            }
        }
        let (direction, factor) = found?;
        // The base is what is typed, when that reads; else the value.
        let base = state
            .draft
            .as_deref()
            .and_then(|text| parse(self.kind, text, style).ok())
            .or(self.value)?;
        let value = step_value(self.kind, base, direction, factor);
        let text = text_of(self.kind, value, style);
        state.base.clone_from(&text);
        state.draft = Some(text);
        state.error = None;
        let replace_last = state.stepping;
        state.stepping = true;
        Some(Event::Step {
            value,
            replace_last,
        })
    }

    /// Dragging the label.
    fn drag(&self, ui: &mut Ui, label: &egui::Response, state: &mut State) -> Option<Event> {
        let value = self.value?;
        if self.read_only {
            return None;
        }
        if label.drag_started() {
            let from_x = ui.input(|i| i.pointer.press_origin()).map_or(0.0, |p| p.x);
            state.drag = Some(Drag {
                start: value,
                from_x,
                cancelled: false,
                last: value,
            });
            state.stepping = false;
            return Some(Event::Drag {
                phase: DragPhase::Start,
                value,
            });
        }
        let drag = state.drag.as_mut()?;
        if ui.input(|i| i.key_pressed(Key::Escape)) && !drag.cancelled {
            drag.cancelled = true;
            let start = drag.start;
            return Some(Event::Drag {
                phase: DragPhase::Cancel,
                value: start,
            });
        }
        if label.drag_stopped() {
            let finished = *drag;
            state.drag = None;
            return (!finished.cancelled).then_some(Event::Drag {
                phase: DragPhase::End,
                value: finished.last,
            });
        }
        if label.dragged() && !drag.cancelled {
            let (x, modifiers) = ui.input(|i| {
                (
                    i.pointer.interact_pos().map_or(drag.from_x, |p| p.x),
                    i.modifiers,
                )
            });
            let next = drag_value(
                self.kind,
                drag.start,
                x - drag.from_x,
                multiplier(modifiers),
            );
            if next != drag.last {
                drag.last = next;
                return Some(Event::Drag {
                    phase: DragPhase::Move,
                    value: next,
                });
            }
        }
        None
    }
}

/// Selects the whole text of the edit, as a field of numbers does when it is entered.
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

    const COMMA: DecimalStyle = DecimalStyle::Comma;

    fn mm() -> NumberKind {
        NumberKind::Length(Unit::Mm)
    }

    fn len(value: f64) -> Value {
        Value::Length(Length::mm(value))
    }

    #[test]
    fn a_length_is_shown_in_the_unit_of_the_field() {
        assert_eq!(text_of(mm(), len(12.5), COMMA), "12,5");
        assert_eq!(
            text_of(mm(), Value::Length(Length::inch(1.0)), COMMA),
            "25,4"
        );
        assert_eq!(
            text_of(NumberKind::Length(Unit::Pt), len(25.4), COMMA),
            "72"
        );
    }

    #[test]
    fn an_input_becomes_a_value_with_the_unit_as_entered() {
        assert_eq!(parse(mm(), "12,5", COMMA), Ok(len(12.5)));
        assert_eq!(
            parse(mm(), "3 pt", COMMA),
            Ok(Value::Length(Length::pt(3.0)))
        );
        assert_eq!(parse(mm(), "210mm/2 - 3", COMMA), Ok(len(102.0)));
        assert!(matches!(
            parse(mm(), "2 mm *", COMMA),
            Err(InputError::Eval(_))
        ));
    }

    #[test]
    fn numbers_and_percentages_have_their_range() {
        let count = NumberKind::integer(1.0, 99.0);
        assert_eq!(parse(count, "5", COMMA), Ok(Value::Number(5.0)));
        assert_eq!(parse(count, "5,4", COMMA), Ok(Value::Number(5.0)));
        assert_eq!(parse(count, "0", COMMA), Err(InputError::OutOfRange));
        assert_eq!(parse(count, "100", COMMA), Err(InputError::OutOfRange));
        let scale = NumberKind::Percent {
            range: Some((10.0, 400.0)),
        };
        assert_eq!(parse(scale, "50 %", COMMA), Ok(Value::Number(50.0)));
        assert_eq!(parse(scale, "9", COMMA), Err(InputError::OutOfRange));
        assert!(parse(scale, "2 mm", COMMA).is_err());
    }

    #[test]
    fn the_arrow_keys_step_by_the_unit_and_the_modifiers() {
        let step =
            |kind, value, steps, modifiers| step_value(kind, value, steps, multiplier(modifiers));
        assert_eq!(step(mm(), len(10.0), 1.0, Modifiers::NONE), len(10.1));
        assert_eq!(step(mm(), len(10.0), -1.0, Modifiers::SHIFT), len(9.0));
        assert_eq!(step(mm(), len(10.0), 1.0, Modifiers::ALT), len(10.01));
        // The unit of the value decides: 1 pt for a point, 0.01 in for an inch.
        assert_eq!(
            step(
                NumberKind::Length(Unit::Pt),
                Value::Length(Length::pt(3.0)),
                1.0,
                Modifiers::NONE
            ),
            Value::Length(Length::pt(4.0))
        );
        assert_eq!(
            step(mm(), Value::Length(Length::inch(1.0)), 1.0, Modifiers::NONE),
            Value::Length(Length::inch(1.01))
        );
        // A number stays in its range.
        let count = NumberKind::integer(1.0, 3.0);
        assert_eq!(
            step(count, Value::Number(3.0), 1.0, Modifiers::NONE),
            Value::Number(3.0)
        );
        assert_eq!(
            step(count, Value::Number(1.0), -1.0, Modifiers::SHIFT),
            Value::Number(1.0)
        );
    }

    #[test]
    fn the_drag_makes_one_step_per_four_pixels() {
        let drag = |pixels, modifiers| drag_value(mm(), len(10.0), pixels, multiplier(modifiers));
        assert_eq!(drag(8.0, Modifiers::NONE), len(10.2));
        assert_eq!(drag(3.0, Modifiers::NONE), len(10.0));
        assert_eq!(drag(-12.0, Modifiers::NONE), len(9.7));
        assert_eq!(drag(8.0, Modifiers::SHIFT), len(12.0));
        assert_eq!(drag(8.0, Modifiers::ALT), len(10.02));
    }

    #[test]
    fn the_range_error_has_a_text_in_both_languages() {
        use spork_i18n::{I18n, Lang};
        let i18n = I18n::new();
        for lang in [Lang::De, Lang::En] {
            assert!(i18n.has(lang, InputError::OutOfRange.message_id()));
        }
    }
}
