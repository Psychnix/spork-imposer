// SPDX-License-Identifier: GPL-3.0-or-later

//! Length arithmetic for the number field (`shell.md` 12.2): `10 mm + 2 pt`, `1/8 in`,
//! `210mm/2 - 3`, `3 * 2,5`.
//!
//! A fraction without spaces is one number (`1/8 in` is an eighth of an inch); with spaces `/`
//! divides. Numbers take `.` or `,` as decimal separator and never a grouping character. Units
//! are `mm`, `cm`, `pt` and `in` (also `"`); a plain number means the unit of the field, also
//! when it is added to a length (`210mm/2 - 3` in a millimetre field is 102 mm). Where a plain
//! number is a factor or a divisor it stays a plain number, and two lengths cannot be
//! multiplied.
//!
//! The arithmetic started as the stand-in of the toolkit spike; the errors are kinds with a
//! position now, so that the texts come from Fluent (`inspector.ftl`, `field-error-…`).

use spork_geom::{DecimalStyle, Length, Unit};

/// Why an input could not be evaluated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// Nothing, or something that cannot continue the expression.
    Unexpected,
    /// A number was expected.
    NumberExpected,
    /// The number cannot be read (`1,2,3`).
    BadNumber,
    /// A unit that is not `mm`, `cm`, `pt` or `in`.
    UnknownUnit,
    /// The closing bracket is missing.
    MissingBracket,
    /// A second unit behind a length (`2 mm cm`).
    DoubleUnit,
    /// `2 mm + 3`: a length and a plain number.
    MixedLengthAndNumber,
    /// `2 mm * 3 mm`.
    LengthTimesLength,
    /// `3 / 2 mm`.
    NumberByLength,
    /// Division by zero.
    DivisionByZero,
    /// The result is not a finite number.
    NotFinite,
    /// The field takes a plain number, and the input has a unit.
    UnitNotAllowed,
    /// The field takes a length, and the input is a plain number without a unit field to use.
    LengthExpected,
}

impl ErrorKind {
    /// The Fluent message of the error (`inspector.ftl`).
    #[must_use]
    pub fn message_id(self) -> &'static str {
        match self {
            Self::Unexpected => "field-error-unexpected",
            Self::NumberExpected => "field-error-number-expected",
            Self::BadNumber => "field-error-bad-number",
            Self::UnknownUnit => "field-error-unknown-unit",
            Self::MissingBracket => "field-error-missing-bracket",
            Self::DoubleUnit => "field-error-double-unit",
            Self::MixedLengthAndNumber => "field-error-mixed-length-and-number",
            Self::LengthTimesLength => "field-error-length-times-length",
            Self::NumberByLength => "field-error-number-by-length",
            Self::DivisionByZero => "field-error-division-by-zero",
            Self::NotFinite => "field-error-not-finite",
            Self::UnitNotAllowed => "field-error-unit-not-allowed",
            Self::LengthExpected => "field-error-length-expected",
        }
    }
}

/// An error with the byte position in the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EvalError {
    /// What went wrong.
    pub kind: ErrorKind,
    /// Byte position in the input.
    pub at: usize,
}

/// What an input evaluates to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Evaluated {
    /// The number: points for a length, else the plain number.
    pub number: f64,
    /// Whether it is a length.
    pub is_length: bool,
    /// The unit written first in the input, if any: the unit the value is stored in.
    pub unit: Option<Unit>,
}

/// Evaluates `input`. A plain number is a length in `default_unit` when one is given.
///
/// # Errors
/// On syntax errors, unknown units, division by zero, or lengths and numbers mixed wrongly.
pub fn evaluate(
    input: &str,
    style: DecimalStyle,
    default_unit: Option<Unit>,
) -> Result<Evaluated, EvalError> {
    let mut parser = Parser {
        src: input,
        pos: 0,
        style,
        field_unit: default_unit,
        first_unit: None,
    };
    let value = parser.expr()?;
    parser.skip_space();
    if parser.pos < input.len() {
        return Err(parser.error(ErrorKind::Unexpected));
    }
    let (number, is_length) = match (value.length, default_unit) {
        (false, Some(unit)) => (value.number * unit.to_pt(1.0), true),
        (length, _) => (value.number, length),
    };
    if !number.is_finite() {
        return Err(EvalError {
            kind: ErrorKind::NotFinite,
            at: 0,
        });
    }
    Ok(Evaluated {
        number,
        is_length,
        unit: parser.first_unit.or(default_unit),
    })
}

/// Evaluates `input` as a length. The result keeps the unit as entered: a plain `12,5` in a
/// millimetre field is `12.5mm` exactly, `1/8 in` is read in inches, and an expression is stored in
/// the unit it begins with (`2 cm + 5 mm` is `2.5cm`).
///
/// # Errors
/// See [`evaluate`]; a result that is no length is [`ErrorKind::LengthExpected`].
pub fn parse_length(
    input: &str,
    style: DecimalStyle,
    default_unit: Unit,
) -> Result<Length, EvalError> {
    // The plain form first: it keeps the number exactly as it was typed.
    if let Ok(length) = Length::parse_input(input, style, Some(default_unit))
        && plain_unit(input)
    {
        return Ok(length);
    }
    let evaluated = evaluate(input, style, Some(default_unit))?;
    if !evaluated.is_length {
        return Err(EvalError {
            kind: ErrorKind::LengthExpected,
            at: 0,
        });
    }
    Ok(Length::from_pt_in(
        evaluated.number,
        evaluated.unit.unwrap_or(default_unit),
    ))
}

/// Evaluates `input` as a plain number (a percentage, a count, a scale). A trailing `%` is
/// allowed when `percent` is set and is dropped.
///
/// # Errors
/// See [`evaluate`]; a length is [`ErrorKind::UnitNotAllowed`].
pub fn parse_number(input: &str, style: DecimalStyle, percent: bool) -> Result<f64, EvalError> {
    let text = input.trim_end();
    let text = if percent {
        text.strip_suffix('%').unwrap_or(text)
    } else {
        text
    };
    let evaluated = evaluate(text, style, None)?;
    if evaluated.is_length {
        return Err(EvalError {
            kind: ErrorKind::UnitNotAllowed,
            at: 0,
        });
    }
    Ok(evaluated.number)
}

/// Whether `input` is one number with at most one unit: no operators, no brackets. The exact
/// reading of [`Length::parse_input`] applies to it.
fn plain_unit(input: &str) -> bool {
    let body = input.trim().trim_start_matches(['-', '+', '−']);
    !body.contains(['+', '-', '−', '*', '×', '/', '÷', '(', ')'])
}

/// Formats a length for display: the number of the unit as entered, a space, the unit.
#[must_use]
pub fn display_length(length: Length, style: DecimalStyle) -> String {
    length.display(style)
}

/// Formats a plain number for display: at most `decimals` places, no trailing zeros.
#[must_use]
pub fn display_number(value: f64, decimals: usize, style: DecimalStyle) -> String {
    let mut text = format!("{value:.decimals$}");
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text == "-0" {
        text = "0".to_owned();
    }
    match style {
        DecimalStyle::Comma => text.replace('.', ","),
        DecimalStyle::Point => text,
    }
}

/// The step of the arrow keys for a field in `unit` (`shell.md` 12.2): 0.1 mm, 0.01 cm,
/// 0.01 in, 1 pt.
#[must_use]
pub fn step_of(unit: Unit) -> f64 {
    match unit {
        Unit::Mm => 0.1,
        Unit::Cm | Unit::In => 0.01,
        Unit::Pt | Unit::Px { .. } => 1.0,
    }
}

/// A number that is either a length (in points) or dimensionless.
#[derive(Debug, Clone, Copy)]
struct Value {
    number: f64,
    length: bool,
}

struct Parser<'a> {
    src: &'a str,
    pos: usize,
    style: DecimalStyle,
    /// The unit of a plain number that is added to a length.
    field_unit: Option<Unit>,
    first_unit: Option<Unit>,
}

impl Parser<'_> {
    fn error(&self, kind: ErrorKind) -> EvalError {
        EvalError { kind, at: self.pos }
    }

    fn peek(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn skip_space(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.pos += self.peek().map_or(0, char::len_utf8);
        }
    }

    fn eat(&mut self, c: char) -> bool {
        self.skip_space();
        if self.peek() == Some(c) {
            self.pos += c.len_utf8();
            true
        } else {
            false
        }
    }

    fn expr(&mut self) -> Result<Value, EvalError> {
        let mut left = self.term()?;
        loop {
            let sign = if self.eat('+') {
                1.0
            } else if self.eat('-') || self.eat('−') {
                -1.0
            } else {
                return Ok(left);
            };
            let at = self.pos;
            let mut right = self.term()?;
            if left.length != right.length {
                // `210mm/2 - 3`: the plain number is in the unit of the field.
                let Some(unit) = self.field_unit else {
                    return Err(EvalError {
                        kind: ErrorKind::MixedLengthAndNumber,
                        at,
                    });
                };
                let in_unit = |v: &mut Value| {
                    v.number = unit.to_pt(v.number);
                    v.length = true;
                };
                if left.length {
                    in_unit(&mut right);
                } else {
                    in_unit(&mut left);
                }
            }
            left.number += sign * right.number;
        }
    }

    fn term(&mut self) -> Result<Value, EvalError> {
        let mut left = self.factor()?;
        loop {
            let at = self.pos;
            if self.eat('*') || self.eat('×') {
                let right = self.factor()?;
                if left.length && right.length {
                    return Err(EvalError {
                        kind: ErrorKind::LengthTimesLength,
                        at,
                    });
                }
                left = Value {
                    number: left.number * right.number,
                    length: left.length || right.length,
                };
            } else if self.eat('/') || self.eat('÷') {
                let right = self.factor()?;
                if right.number == 0.0 {
                    return Err(EvalError {
                        kind: ErrorKind::DivisionByZero,
                        at,
                    });
                }
                if right.length && !left.length {
                    return Err(EvalError {
                        kind: ErrorKind::NumberByLength,
                        at,
                    });
                }
                left = Value {
                    number: left.number / right.number,
                    length: left.length && !right.length,
                };
            } else {
                return Ok(left);
            }
        }
    }

    fn factor(&mut self) -> Result<Value, EvalError> {
        if self.eat('-') || self.eat('−') {
            let v = self.factor()?;
            return Ok(Value {
                number: -v.number,
                length: v.length,
            });
        }
        if self.eat('+') {
            return self.factor();
        }
        let mut value = if self.eat('(') {
            let inner = self.expr()?;
            if !self.eat(')') {
                return Err(self.error(ErrorKind::MissingBracket));
            }
            inner
        } else {
            Value {
                number: self.number()?,
                length: false,
            }
        };
        if let Some(unit) = self.unit()? {
            if value.length {
                return Err(self.error(ErrorKind::DoubleUnit));
            }
            self.first_unit.get_or_insert(unit);
            value = Value {
                number: unit.to_pt(value.number),
                length: true,
            };
        }
        Ok(value)
    }

    fn number(&mut self) -> Result<f64, EvalError> {
        self.skip_space();
        let start = self.pos;
        let Some((value, used)) = spork_geom::scan_number(&self.src[start..], self.style) else {
            // A separator that the style does not know ends the number: `1,2` in a point
            // style is a number followed by something that cannot go on.
            return Err(
                self.error(if self.peek().is_some_and(|c| c.is_ascii_digit()) {
                    ErrorKind::BadNumber
                } else {
                    ErrorKind::NumberExpected
                }),
            );
        };
        self.pos += used;
        // A second separator inside the number (`1,2,3`) is no number.
        if self
            .peek()
            .is_some_and(|c| self.style.is_decimal_separator(c))
        {
            return Err(self.error(ErrorKind::BadNumber));
        }
        // A fraction written without spaces (`1/8 in`) is one number, so the unit applies to
        // the whole fraction.
        // The denominator is read whole, with its decimals: `1000/2,5` is 400 and `10/0,5` is 20.
        let rest = &self.src[self.pos..];
        if let Some(after) = rest.strip_prefix('/')
            && after.starts_with(|c: char| c.is_ascii_digit())
            && let Some((denominator, used)) = spork_geom::scan_number(after, self.style)
        {
            if denominator == 0.0 {
                return Err(self.error(ErrorKind::DivisionByZero));
            }
            self.pos += 1 + used;
            if self
                .peek()
                .is_some_and(|c| self.style.is_decimal_separator(c))
            {
                return Err(self.error(ErrorKind::BadNumber));
            }
            return Ok(value / denominator);
        }
        Ok(value)
    }

    fn unit(&mut self) -> Result<Option<Unit>, EvalError> {
        self.skip_space();
        if self.peek() == Some('"') {
            self.pos += 1;
            return Ok(Some(Unit::In));
        }
        let start = self.pos;
        while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
            self.pos += 1;
        }
        let word = self.src[start..self.pos].to_ascii_lowercase();
        let unit = match word.as_str() {
            "" => None,
            "mm" => Some(Unit::Mm),
            "cm" => Some(Unit::Cm),
            "pt" => Some(Unit::Pt),
            "in" | "inch" | "zoll" => Some(Unit::In),
            _ => {
                self.pos = start;
                return Err(self.error(ErrorKind::UnknownUnit));
            }
        };
        Ok(unit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const POINT: DecimalStyle = DecimalStyle::Point;
    const COMMA: DecimalStyle = DecimalStyle::Comma;

    fn mm(input: &str) -> f64 {
        let length = parse_length(input, COMMA, Unit::Mm).expect(input);
        Unit::Mm.from_pt(length.to_pt())
    }

    #[test]
    fn evaluates_lengths_with_their_units() {
        assert!((mm("12,5") - 12.5).abs() < 1e-9);
        assert!((mm("10 mm + 2 cm") - 30.0).abs() < 1e-9);
        assert!((mm("1 in") - 25.4).abs() < 1e-9);
        assert!((mm("72pt") - 25.4).abs() < 1e-9);
        assert!((mm("3 * 2,5 mm") - 7.5).abs() < 1e-9);
        assert!((mm("(10 + 2) / 4") - 3.0).abs() < 1e-9);
        assert!((mm("1/8\"") - 3.175).abs() < 1e-9);
        assert!((mm("1/8 in") - 3.175).abs() < 1e-9);
        assert!((mm("10/4") - 2.5).abs() < 1e-9);
        assert!((mm("-(2mm - 5mm)") - 3.0).abs() < 1e-9);
        assert!((mm("20 mm / 2") - 10.0).abs() < 1e-9);
        // The example of the spec.
        assert!((mm("210mm/2 - 3") - 102.0).abs() < 1e-9);
    }

    #[test]
    fn a_fraction_without_spaces_takes_the_whole_decimal_denominator() {
        assert!((mm("1000/2,5") - 400.0).abs() < 1e-9);
        assert!((mm("10/0,5") - 20.0).abs() < 1e-9);
        assert!((mm("1/8,0 in") - 3.175).abs() < 1e-9);
        let point = |input: &str| {
            let length = parse_length(input, POINT, Unit::Mm).expect(input);
            Unit::Mm.from_pt(length.to_pt())
        };
        assert!((point("1000/2.5") - 400.0).abs() < 1e-9);
        assert!((point("10/0.5") - 20.0).abs() < 1e-9);
        // The same as with spaces around the slash, and a real zero is still refused.
        assert!((point("10 / 0.5") - 20.0).abs() < 1e-9);
        assert!(parse_length("10/0", POINT, Unit::Mm).is_err());
        assert!(parse_length("10/0.0", POINT, Unit::Mm).is_err());
        assert!(parse_length("1/2.5.5", POINT, Unit::Mm).is_err());
    }

    #[test]
    fn a_plain_number_keeps_the_figure_and_the_unit_as_entered() {
        assert_eq!(
            parse_length("12,5", COMMA, Unit::Mm).unwrap(),
            Length::mm(12.5)
        );
        assert_eq!(
            parse_length("3 pt", COMMA, Unit::Mm).unwrap(),
            Length::pt(3.0)
        );
        assert_eq!(
            parse_length("0.125in", POINT, Unit::Mm).unwrap(),
            Length::inch(0.125)
        );
        // An expression is stored in the unit it begins with.
        let sum = parse_length("2 cm + 5 mm", POINT, Unit::Mm).unwrap();
        assert_eq!(sum.unit(), Unit::Cm);
        assert!((sum.value() - 2.5).abs() < 1e-9);
        // A plain expression is in the unit of the field.
        let half = parse_length("(10 + 2) / 4", POINT, Unit::Mm).unwrap();
        assert_eq!(half.unit(), Unit::Mm);
        assert!((half.value() - 3.0).abs() < 1e-9);
    }

    #[test]
    fn a_plain_number_added_to_a_length_is_in_the_unit_of_the_field() {
        assert!((mm("2 mm + 3") - 5.0).abs() < 1e-9);
        assert!((mm("3 + 2 mm") - 5.0).abs() < 1e-9);
        assert!((mm("10 - 2 cm") + 10.0).abs() < 1e-9);
        // In a point field the 3 is 3 pt (stored in inches with six decimals).
        let sum = parse_length("1 in + 3", POINT, Unit::Pt).unwrap();
        assert_eq!(sum.unit(), Unit::In);
        assert!((sum.to_pt() - 75.0).abs() < 1e-3);
        // As a factor it stays a plain number.
        assert!((mm("3 * 2 mm") - 6.0).abs() < 1e-9);
    }

    #[test]
    fn the_decimal_comma_is_for_the_german_style_only() {
        assert!(parse_length("1,5", POINT, Unit::Mm).is_err());
        assert!(parse_length("1.5", COMMA, Unit::Mm).is_ok());
        assert_eq!(
            parse_length("1,5", COMMA, Unit::Mm).unwrap(),
            Length::mm(1.5)
        );
    }

    #[test]
    fn rejects_bad_input_with_a_kind_and_a_place() {
        let bad = |input: &str| evaluate(input, COMMA, Some(Unit::Mm)).unwrap_err();
        assert_eq!(bad("").kind, ErrorKind::NumberExpected);
        assert_eq!(bad("mm").kind, ErrorKind::NumberExpected);
        assert_eq!(bad("2 mm * 3 mm").kind, ErrorKind::LengthTimesLength);
        assert_eq!(bad("1 / 0").kind, ErrorKind::DivisionByZero);
        assert_eq!(bad("1/0 in").kind, ErrorKind::DivisionByZero);
        assert_eq!(bad("2 furlong").kind, ErrorKind::UnknownUnit);
        assert_eq!(bad("2 furlong").at, 2);
        assert_eq!(bad("(1").kind, ErrorKind::MissingBracket);
        assert_eq!(bad("1 +").kind, ErrorKind::NumberExpected);
        assert_eq!(
            evaluate("2 mm + 3", COMMA, None).unwrap_err().kind,
            ErrorKind::MixedLengthAndNumber
        );
        assert_eq!(bad("1,2,3").kind, ErrorKind::BadNumber);
        assert_eq!(bad("3 / 2 mm").kind, ErrorKind::NumberByLength);
        assert_eq!(bad("2 mm cm").kind, ErrorKind::Unexpected);
        assert_eq!(bad("(2 mm) cm").kind, ErrorKind::DoubleUnit);
    }

    #[test]
    fn a_number_field_takes_no_unit() {
        assert!((parse_number("50 %", COMMA, true).unwrap() - 50.0).abs() < 1e-9);
        assert!((parse_number("12,5", COMMA, false).unwrap() - 12.5).abs() < 1e-9);
        assert!((parse_number("100 / 4", COMMA, true).unwrap() - 25.0).abs() < 1e-9);
        assert_eq!(
            parse_number("2 mm", COMMA, false).unwrap_err().kind,
            ErrorKind::UnitNotAllowed
        );
        // The percent sign is for percent fields.
        assert!(parse_number("50 %", COMMA, false).is_err());
    }

    #[test]
    fn numbers_are_shown_without_trailing_zeros() {
        assert_eq!(display_number(12.5, 3, COMMA), "12,5");
        assert_eq!(display_number(12.5, 3, POINT), "12.5");
        assert_eq!(display_number(3.0, 3, COMMA), "3");
        assert_eq!(display_number(-0.000_01, 3, COMMA), "0");
        assert_eq!(display_number(100.0, 0, COMMA), "100");
    }

    #[test]
    fn the_arrow_keys_step_by_the_unit() {
        assert!((step_of(Unit::Mm) - 0.1).abs() < 1e-12);
        assert!((step_of(Unit::Cm) - 0.01).abs() < 1e-12);
        assert!((step_of(Unit::In) - 0.01).abs() < 1e-12);
        assert!((step_of(Unit::Pt) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn every_error_has_a_text_in_both_languages() {
        use spork_i18n::{I18n, Lang};
        let i18n = I18n::new();
        for kind in [
            ErrorKind::Unexpected,
            ErrorKind::NumberExpected,
            ErrorKind::BadNumber,
            ErrorKind::UnknownUnit,
            ErrorKind::MissingBracket,
            ErrorKind::DoubleUnit,
            ErrorKind::MixedLengthAndNumber,
            ErrorKind::LengthTimesLength,
            ErrorKind::NumberByLength,
            ErrorKind::DivisionByZero,
            ErrorKind::NotFinite,
            ErrorKind::UnitNotAllowed,
            ErrorKind::LengthExpected,
        ] {
            for lang in [Lang::De, Lang::En] {
                assert!(i18n.has(lang, kind.message_id()), "{kind:?} in {lang:?}");
            }
        }
    }
}
