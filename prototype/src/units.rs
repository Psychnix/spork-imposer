// SPDX-License-Identifier: GPL-3.0-or-later

//! Length expressions for the number field: `10 mm + 2 pt`, `1/8 in`, `3 * 2,5`.
//!
//! A fraction without spaces is one number (`1/8 in` = ⅛ inch); with spaces `/` divides.
//!
//! A small stand-in for `spork-expr` (M2). Numbers take `.` or `,` as decimal separator.
//! Units: `mm`, `cm`, `pt`, `in` (also `"`). A plain number means the field's default unit.

use std::fmt;

/// Points per millimetre.
pub const PT_PER_MM: f64 = 72.0 / 25.4;

/// A length unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    /// Millimetre.
    Mm,
    /// Centimetre.
    Cm,
    /// PostScript point (1/72 in).
    Pt,
    /// Inch.
    In,
}

impl Unit {
    /// Points per unit.
    #[must_use]
    pub fn points(self) -> f64 {
        match self {
            Self::Mm => PT_PER_MM,
            Self::Cm => 10.0 * PT_PER_MM,
            Self::Pt => 1.0,
            Self::In => 72.0,
        }
    }

    /// Symbol for display.
    #[must_use]
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Mm => "mm",
            Self::Cm => "cm",
            Self::Pt => "pt",
            Self::In => "in",
        }
    }
}

/// Why an expression could not be evaluated. The texts are German UI texts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExprError {
    /// Byte position in the input.
    pub at: usize,
    /// Message for the user.
    pub message: String,
}

impl fmt::Display for ExprError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (Stelle {})", self.message, self.at + 1)
    }
}

impl std::error::Error for ExprError {}

/// Evaluates `input` to a length in points. Plain numbers use `default_unit`.
///
/// # Errors
/// On syntax errors, unknown units, division by zero, or mixing lengths wrongly (`2 mm * 3 mm`).
pub fn eval_length(input: &str, default_unit: Unit) -> Result<f64, ExprError> {
    let mut parser = Parser { src: input, pos: 0 };
    let value = parser.expr()?;
    parser.skip_space();
    if parser.pos < input.len() {
        return Err(parser.error("Unerwartetes Zeichen"));
    }
    let points = if value.length {
        value.number
    } else {
        value.number * default_unit.points()
    };
    if !points.is_finite() {
        return Err(ExprError {
            at: 0,
            message: "Ergebnis ist keine endliche Zahl".to_owned(),
        });
    }
    Ok(points)
}

/// Formats a length given in points in `unit` with German decimal comma, at most three
/// decimals and no trailing zeros: `12,5 mm`.
#[must_use]
pub fn format_length(points: f64, unit: Unit) -> String {
    let value = points / unit.points();
    let mut text = format!("{value:.3}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    if text == "-0" {
        text = "0".to_owned();
    }
    format!("{} {}", text.replace('.', ","), unit.symbol())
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
}

impl Parser<'_> {
    fn error(&self, message: &str) -> ExprError {
        ExprError {
            at: self.pos,
            message: message.to_owned(),
        }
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

    fn expr(&mut self) -> Result<Value, ExprError> {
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
            let right = self.term()?;
            left = add(left, right, sign).ok_or(ExprError {
                at,
                message: "Länge und reine Zahl gemischt".to_owned(),
            })?;
        }
    }

    fn term(&mut self) -> Result<Value, ExprError> {
        let mut left = self.factor()?;
        loop {
            let at = self.pos;
            if self.eat('*') || self.eat('×') {
                let right = self.factor()?;
                if left.length && right.length {
                    return Err(ExprError {
                        at,
                        message: "Länge mal Länge ergibt keine Länge".to_owned(),
                    });
                }
                left = Value {
                    number: left.number * right.number,
                    length: left.length || right.length,
                };
            } else if self.eat('/') || self.eat('÷') {
                let right = self.factor()?;
                if right.number == 0.0 {
                    return Err(ExprError {
                        at,
                        message: "Division durch null".to_owned(),
                    });
                }
                if right.length && !left.length {
                    return Err(ExprError {
                        at,
                        message: "Zahl durch Länge ergibt keine Länge".to_owned(),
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

    fn factor(&mut self) -> Result<Value, ExprError> {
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
                return Err(self.error("Schließende Klammer fehlt"));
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
                return Err(self.error("Doppelte Einheit"));
            }
            value = Value {
                number: value.number * unit.points(),
                length: true,
            };
        }
        Ok(value)
    }

    fn number(&mut self) -> Result<f64, ExprError> {
        self.skip_space();
        let start = self.pos;
        let mut seen_digit = false;
        let mut seen_sep = false;
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() {
                seen_digit = true;
            } else if (c == '.' || c == ',') && !seen_sep {
                seen_sep = true;
            } else {
                break;
            }
            self.pos += 1;
        }
        if !seen_digit {
            self.pos = start;
            return Err(self.error("Zahl erwartet"));
        }
        let value = self.src[start..self.pos]
            .replace(',', ".")
            .parse::<f64>()
            .map_err(|_| ExprError {
                at: start,
                message: "Ungültige Zahl".to_owned(),
            })?;
        // A fraction written without spaces (`1/8 in`) is one number, so the unit applies to
        // the whole fraction.
        let rest = &self.src[self.pos..];
        if rest.starts_with('/') && rest[1..].starts_with(|c: char| c.is_ascii_digit()) {
            let digits = rest[1..].chars().take_while(char::is_ascii_digit).count();
            let denominator: f64 = rest[1..=digits].parse().unwrap_or(0.0);
            if denominator == 0.0 {
                return Err(self.error("Division durch null"));
            }
            self.pos += 1 + digits;
            return Ok(value / denominator);
        }
        Ok(value)
    }

    fn unit(&mut self) -> Result<Option<Unit>, ExprError> {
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
                return Err(self.error("Unbekannte Einheit (mm, cm, pt, in)"));
            }
        };
        Ok(unit)
    }
}

/// `left + sign * right`. A length and a plain number cannot be added (`2 mm + 3` is
/// ambiguous); the default unit applies only to a plain total.
fn add(left: Value, right: Value, sign: f64) -> Option<Value> {
    (left.length == right.length).then_some(Value {
        number: left.number + sign * right.number,
        length: left.length,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mm(input: &str) -> f64 {
        eval_length(input, Unit::Mm).expect(input) / PT_PER_MM
    }

    #[test]
    fn evaluates_lengths() {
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
    }

    #[test]
    fn rejects_bad_input() {
        for bad in [
            "",
            "mm",
            "2 mm * 3 mm",
            "1 / 0",
            "2 furlong",
            "(1",
            "1 +",
            "2 mm + 3",
            "1,2,3",
            "1/0 in",
        ] {
            assert!(eval_length(bad, Unit::Mm).is_err(), "{bad:?}");
        }
        let err = eval_length("2 xy", Unit::Mm).unwrap_err();
        assert_eq!(err.at, 2);
    }

    #[test]
    fn formats_with_decimal_comma() {
        assert_eq!(format_length(12.5 * PT_PER_MM, Unit::Mm), "12,5 mm");
        assert_eq!(format_length(3.0 * PT_PER_MM, Unit::Mm), "3 mm");
        assert_eq!(format_length(72.0, Unit::In), "1 in");
        assert_eq!(format_length(-0.000_01, Unit::Mm), "0 mm");
    }
}
