// SPDX-License-Identifier: GPL-3.0-or-later

//! Lengths with the unit the user entered (plan 4.1 item 4).
//!
//! A [`Length`] keeps the number and the unit exactly as entered, so `"210mm"` is saved as
//! `"210mm"` and never as `"209.99999mm"`. Geometry works in points: [`Length::pt`] converts.

use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Decimal places kept when a length is converted into another unit.
pub const CONVERSION_DECIMALS: i32 = 6;

/// A unit of length. Points are 1/72 inch (PDF user space).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Unit {
    /// Point, 1/72 inch.
    Pt,
    /// Millimetre.
    Mm,
    /// Centimetre.
    Cm,
    /// Inch.
    In,
    /// Device pixel at a resolution in dots per inch (greater than zero).
    Px {
        /// Resolution in dots per inch.
        dpi: u32,
    },
}

impl Unit {
    /// Converts a value in this unit into points.
    #[must_use]
    pub fn to_pt(self, value: f64) -> f64 {
        match self {
            Self::Pt => value,
            Self::Mm => value * 72.0 / 25.4,
            Self::Cm => value * 72.0 / 2.54,
            Self::In => value * 72.0,
            Self::Px { dpi } => value * 72.0 / f64::from(dpi),
        }
    }

    /// Converts points into a value in this unit (not rounded).
    #[must_use]
    pub fn from_pt(self, pt: f64) -> f64 {
        match self {
            Self::Pt => pt,
            Self::Mm => pt * 25.4 / 72.0,
            Self::Cm => pt * 2.54 / 72.0,
            Self::In => pt / 72.0,
            Self::Px { dpi } => pt * f64::from(dpi) / 72.0,
        }
    }

    /// Parses a unit name: `mm`, `cm`, `in`, `pt`, `px@300dpi` or `px@300` (ASCII case ignored).
    ///
    /// # Errors
    /// [`LengthError::UnknownUnit`] or [`LengthError::BadDpi`].
    pub fn parse(text: &str) -> Result<Self, LengthError> {
        let lower = text.trim().to_ascii_lowercase();
        match lower.as_str() {
            "pt" => Ok(Self::Pt),
            "mm" => Ok(Self::Mm),
            "cm" => Ok(Self::Cm),
            "in" => Ok(Self::In),
            other => {
                let Some(rest) = other.strip_prefix("px@") else {
                    return Err(LengthError::UnknownUnit(text.trim().to_owned()));
                };
                let digits = rest.strip_suffix("dpi").unwrap_or(rest);
                match digits.parse::<u32>() {
                    Ok(dpi) if dpi > 0 && digits.bytes().all(|b| b.is_ascii_digit()) => {
                        Ok(Self::Px { dpi })
                    }
                    _ => Err(LengthError::BadDpi(text.trim().to_owned())),
                }
            }
        }
    }
}

impl fmt::Display for Unit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pt => f.write_str("pt"),
            Self::Mm => f.write_str("mm"),
            Self::Cm => f.write_str("cm"),
            Self::In => f.write_str("in"),
            Self::Px { dpi } => write!(f, "px@{dpi}dpi"),
        }
    }
}

impl FromStr for Unit {
    type Err = LengthError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

/// Which character separates the decimal places in user input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DecimalStyle {
    /// `3.5`; the comma is free for argument lists (English and file contents).
    #[default]
    Point,
    /// `3,5` (German). The point is accepted as well, because digit grouping is not allowed in
    /// input fields; argument lists use `;`.
    Comma,
}

impl DecimalStyle {
    /// Whether `c` separates decimal places in this style.
    #[must_use]
    pub fn is_decimal_separator(self, c: char) -> bool {
        c == '.' || (self == Self::Comma && c == ',')
    }

    /// The separator between function arguments in expressions.
    #[must_use]
    pub fn argument_separator(self) -> char {
        match self {
            Self::Point => ',',
            Self::Comma => ';',
        }
    }
}

/// Reads an unsigned decimal number at the start of `text`.
///
/// Accepts `12`, `12.5`, `.5` and `12.` (with `,` as well in [`DecimalStyle::Comma`]); no sign,
/// no exponent, no digit grouping. Returns the value and the number of bytes read, or `None` if
/// `text` does not start with a number.
#[must_use]
pub fn scan_number(text: &str, style: DecimalStyle) -> Option<(f64, usize)> {
    let bytes = text.as_bytes();
    let mut end = 0;
    let mut digits = 0;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
        digits += 1;
    }
    let mut normalized = String::with_capacity(end + 8);
    normalized.push_str(&text[..end]);
    if end < bytes.len() && style.is_decimal_separator(char::from(bytes[end])) {
        let mut frac_end = end + 1;
        while frac_end < bytes.len() && bytes[frac_end].is_ascii_digit() {
            frac_end += 1;
        }
        let frac_digits = frac_end - end - 1;
        if digits + frac_digits > 0 {
            normalized.push('.');
            normalized.push_str(&text[end + 1..frac_end]);
            digits += frac_digits;
            end = frac_end;
        }
    }
    if digits == 0 {
        return None;
    }
    if normalized.starts_with('.') {
        normalized.insert(0, '0');
    }
    if normalized.ends_with('.') {
        normalized.push('0');
    }
    let value: f64 = normalized.parse().ok()?;
    value.is_finite().then_some((value, end))
}

/// A length as entered: a finite number and its unit.
///
/// Equality is structural (`"1in"` is not equal to `"72pt"`); use [`Length::approx_eq`] to
/// compare positions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Length {
    value: f64,
    unit: Unit,
}

impl Length {
    /// Zero points.
    pub const ZERO: Self = Self {
        value: 0.0,
        unit: Unit::Pt,
    };

    /// Creates a length. Negative zero becomes zero.
    ///
    /// # Errors
    /// [`LengthError::NotFinite`] for NaN or infinity, [`LengthError::BadDpi`] for 0 dpi.
    pub fn new(value: f64, unit: Unit) -> Result<Self, LengthError> {
        if !value.is_finite() {
            return Err(LengthError::NotFinite);
        }
        if unit == (Unit::Px { dpi: 0 }) {
            return Err(LengthError::BadDpi("px@0dpi".to_owned()));
        }
        Ok(Self {
            value: value + 0.0,
            unit,
        })
    }

    /// Points. Panics in debug builds on a non-finite value.
    #[must_use]
    pub fn pt(value: f64) -> Self {
        Self::checked(value, Unit::Pt)
    }

    /// Millimetres. Panics in debug builds on a non-finite value.
    #[must_use]
    pub fn mm(value: f64) -> Self {
        Self::checked(value, Unit::Mm)
    }

    /// Centimetres. Panics in debug builds on a non-finite value.
    #[must_use]
    pub fn cm(value: f64) -> Self {
        Self::checked(value, Unit::Cm)
    }

    /// Inches. Panics in debug builds on a non-finite value.
    #[must_use]
    pub fn inch(value: f64) -> Self {
        Self::checked(value, Unit::In)
    }

    fn checked(value: f64, unit: Unit) -> Self {
        debug_assert!(value.is_finite(), "length must be finite");
        let value = if value.is_finite() { value + 0.0 } else { 0.0 };
        Self { value, unit }
    }

    /// The number as entered.
    #[must_use]
    pub fn value(self) -> f64 {
        self.value
    }

    /// The unit as entered.
    #[must_use]
    pub fn unit(self) -> Unit {
        self.unit
    }

    /// The length in points.
    #[must_use]
    pub fn to_pt(self) -> f64 {
        self.unit.to_pt(self.value)
    }

    /// Creates a length in `unit` from points, rounded to [`CONVERSION_DECIMALS`] places.
    #[must_use]
    pub fn from_pt_in(pt: f64, unit: Unit) -> Self {
        Self::checked(round_decimals(unit.from_pt(pt)), unit)
    }

    /// The same length expressed in `unit`, rounded to [`CONVERSION_DECIMALS`] places.
    #[must_use]
    pub fn convert(self, unit: Unit) -> Self {
        if unit == self.unit {
            self
        } else {
            Self::from_pt_in(self.to_pt(), unit)
        }
    }

    /// Whether both lengths are within [`crate::EPS`] points of each other.
    #[must_use]
    pub fn approx_eq(self, other: Self) -> bool {
        crate::approx_eq(self.to_pt(), other.to_pt())
    }

    /// Parses the stored form: a number with `.` as decimal separator, an optional sign and a
    /// unit, e.g. `"3mm"`, `"-0.125 in"`, `"12px@300dpi"`.
    ///
    /// # Errors
    /// See [`LengthError`].
    pub fn parse(text: &str) -> Result<Self, LengthError> {
        Self::parse_input(text, DecimalStyle::Point, None)
    }

    /// Parses user input: like [`Length::parse`], with the decimal separator of `style` and
    /// `default_unit` when the unit is left out (`"3,5"` in a millimetre field).
    ///
    /// # Errors
    /// See [`LengthError`]; a missing unit without default is [`LengthError::MissingUnit`].
    pub fn parse_input(
        text: &str,
        style: DecimalStyle,
        default_unit: Option<Unit>,
    ) -> Result<Self, LengthError> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(LengthError::Empty);
        }
        let (negative, rest) = match trimmed.strip_prefix('-') {
            Some(rest) => (true, rest.trim_start()),
            None => (
                false,
                trimmed.strip_prefix('+').unwrap_or(trimmed).trim_start(),
            ),
        };
        let Some((magnitude, used)) = scan_number(rest, style) else {
            return Err(LengthError::BadNumber(trimmed.to_owned()));
        };
        let unit_text = rest[used..].trim();
        let unit = if unit_text.is_empty() {
            default_unit.ok_or(LengthError::MissingUnit)?
        } else {
            Unit::parse(unit_text)?
        };
        Self::new(if negative { -magnitude } else { magnitude }, unit)
    }

    /// Formats for display with `style`, without trailing zeros and with a space before the
    /// unit (`"3,5 mm"`).
    #[must_use]
    pub fn display(self, style: DecimalStyle) -> String {
        let number = self.value.to_string();
        let number = match style {
            DecimalStyle::Point => number,
            DecimalStyle::Comma => number.replace('.', ","),
        };
        format!("{number} {}", self.unit)
    }
}

/// Rounds to [`CONVERSION_DECIMALS`] places; deterministic on all platforms.
fn round_decimals(value: f64) -> f64 {
    let scale = 10f64.powi(CONVERSION_DECIMALS);
    (value * scale).round() / scale + 0.0
}

impl Default for Length {
    fn default() -> Self {
        Self::ZERO
    }
}

/// The stored form: the shortest decimal that reads back exactly, then the unit (`"3mm"`).
impl fmt::Display for Length {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.value, self.unit)
    }
}

impl FromStr for Length {
    type Err = LengthError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl Serialize for Length {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Length {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = Cow::<'de, str>::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// Pattern of the stored form in the JSON schema.
pub const LENGTH_PATTERN: &str = r"^\s*[-+]?\s*([0-9]+(\.[0-9]*)?|\.[0-9]+)\s*([mM][mM]|[cC][mM]|[iI][nN]|[pP][tT]|[pP][xX]@[0-9]+([dD][pP][iI])?)\s*$";

impl JsonSchema for Length {
    fn schema_name() -> Cow<'static, str> {
        "Length".into()
    }

    fn schema_id() -> Cow<'static, str> {
        "spork_geom::Length".into()
    }

    fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "description": "Length with unit: mm, cm, in, pt or px@<dpi>dpi, decimal point, e.g. \"3mm\", \"0.125in\".",
            "pattern": LENGTH_PATTERN,
            "examples": ["3mm", "0.125in", "9pt", "1.5cm", "12px@300dpi"]
        })
    }
}

/// Why a length could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LengthError {
    /// The text is empty.
    Empty,
    /// No number where one was expected.
    BadNumber(String),
    /// The number is not finite.
    NotFinite,
    /// Neither a unit nor a default unit.
    MissingUnit,
    /// The unit is not known.
    UnknownUnit(String),
    /// A pixel unit without a valid resolution.
    BadDpi(String),
}

impl fmt::Display for LengthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("empty length"),
            Self::BadNumber(text) => write!(f, "no number in length {text:?}"),
            Self::NotFinite => f.write_str("length is not finite"),
            Self::MissingUnit => f.write_str("length without unit"),
            Self::UnknownUnit(unit) => write!(f, "unknown unit {unit:?}"),
            Self::BadDpi(unit) => write!(f, "pixel unit needs a resolution above zero: {unit:?}"),
        }
    }
}

impl std::error::Error for LengthError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_entered_form() {
        for text in [
            "210mm",
            "0.125in",
            "9pt",
            "1.5cm",
            "12px@300dpi",
            "-3mm",
            "0pt",
        ] {
            assert_eq!(Length::parse(text).unwrap().to_string(), text);
        }
        assert_eq!(Length::parse(" 3 MM ").unwrap().to_string(), "3mm");
        assert_eq!(Length::parse("-0mm").unwrap().to_string(), "0mm");
        assert_eq!(Length::parse(".5in").unwrap().to_string(), "0.5in");
        assert_eq!(Length::parse("12px@96").unwrap().to_string(), "12px@96dpi");
    }

    #[test]
    fn converts_to_points() {
        assert!(crate::approx_eq(Length::mm(25.4).to_pt(), 72.0));
        assert!(crate::approx_eq(Length::cm(2.54).to_pt(), 72.0));
        assert!(crate::approx_eq(Length::inch(1.0).to_pt(), 72.0));
        assert!(crate::approx_eq(
            Length::parse("300px@300dpi").unwrap().to_pt(),
            72.0
        ));
        assert!(Length::mm(210.0).approx_eq(Length::pt(595.275_590_551_181_1)));
    }

    #[test]
    fn conversion_rounds_to_six_places() {
        let a4 = Length::mm(210.0).convert(Unit::In);
        assert_eq!(a4.to_string(), "8.267717in");
        assert_eq!(Length::inch(8.5).convert(Unit::Mm).to_string(), "215.9mm");
        assert_eq!(Length::mm(3.0).convert(Unit::Mm), Length::mm(3.0));
    }

    #[test]
    fn input_follows_the_decimal_style() {
        let comma = DecimalStyle::Comma;
        assert_eq!(
            Length::parse_input("3,5 mm", comma, None).unwrap(),
            Length::mm(3.5)
        );
        assert_eq!(
            Length::parse_input("3.5", comma, Some(Unit::Mm)).unwrap(),
            Length::mm(3.5)
        );
        assert_eq!(
            Length::parse_input("3,5mm", DecimalStyle::Point, None),
            Err(LengthError::UnknownUnit(",5mm".to_owned()))
        );
        assert_eq!(
            Length::parse_input("7", DecimalStyle::Point, None),
            Err(LengthError::MissingUnit)
        );
        assert_eq!(Length::mm(3.5).display(comma), "3,5 mm");
    }

    #[test]
    fn rejects_bad_input() {
        assert_eq!(Length::parse(""), Err(LengthError::Empty));
        assert!(matches!(
            Length::parse("mm"),
            Err(LengthError::BadNumber(_))
        ));
        assert!(matches!(
            Length::parse("1e3mm"),
            Err(LengthError::UnknownUnit(_))
        ));
        assert!(matches!(
            Length::parse("3 km"),
            Err(LengthError::UnknownUnit(_))
        ));
        assert!(matches!(
            Length::parse("3px@0dpi"),
            Err(LengthError::BadDpi(_))
        ));
        assert!(matches!(Length::parse("3px@"), Err(LengthError::BadDpi(_))));
        assert!(matches!(Length::parse("."), Err(LengthError::BadNumber(_))));
        assert_eq!(Length::new(f64::NAN, Unit::Mm), Err(LengthError::NotFinite));
    }

    #[test]
    fn serde_uses_the_stored_form() {
        let json = serde_json::to_string(&Length::mm(3.0)).unwrap();
        assert_eq!(json, "\"3mm\"");
        let back: Length = serde_json::from_str("\"0.125in\"").unwrap();
        assert_eq!(back, Length::inch(0.125));
        assert!(serde_json::from_str::<Length>("3").is_err());
    }

    #[test]
    fn scan_number_reads_prefixes() {
        assert_eq!(scan_number("12.5mm", DecimalStyle::Point), Some((12.5, 4)));
        assert_eq!(scan_number("12,5mm", DecimalStyle::Point), Some((12.0, 2)));
        assert_eq!(scan_number("12,5mm", DecimalStyle::Comma), Some((12.5, 4)));
        assert_eq!(scan_number("12.", DecimalStyle::Point), Some((12.0, 3)));
        assert_eq!(scan_number("x", DecimalStyle::Point), None);
    }
}
