// SPDX-License-Identifier: GPL-3.0-or-later

//! Values, date and time, and formatting.

use std::fmt::Write as _;

use spork_geom::{DecimalStyle, Length, Unit};

use crate::error::ErrorKind;

/// The result of an expression.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// A number without unit.
    Number(f64),
    /// A length.
    Length(Length),
    /// Text.
    Str(String),
    /// A truth value.
    Bool(bool),
    /// A point in time (from the render context, never the system clock).
    DateTime(DateTime),
}

impl Value {
    /// Truthiness for conditions: `false`, zero, the empty string are false.
    #[must_use]
    pub fn is_truthy(&self) -> bool {
        match self {
            Self::Number(n) => *n != 0.0,
            Self::Length(l) => l.value() != 0.0,
            Self::Str(s) => !s.is_empty(),
            Self::Bool(b) => *b,
            Self::DateTime(_) => true,
        }
    }

    /// A short name of the type for error messages.
    #[must_use]
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Number(_) => "number",
            Self::Length(_) => "length",
            Self::Str(_) => "text",
            Self::Bool(_) => "truth value",
            Self::DateTime(_) => "date",
        }
    }

    /// The number in a numeric value or a text that holds one (data fields are text).
    #[must_use]
    pub fn as_number(&self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(*n),
            Self::Str(s) => parse_plain_number(s),
            _ => None,
        }
    }

    /// Formats without a format specification.
    #[must_use]
    pub fn display(&self, style: DecimalStyle) -> String {
        match self {
            Self::Number(n) => format_number(*n, style),
            Self::Length(l) => format!("{} {}", format_number(l.value(), style), l.unit()),
            Self::Str(s) => s.clone(),
            Self::Bool(b) => b.to_string(),
            Self::DateTime(d) => d.format("%Y-%m-%d").unwrap_or_default(),
        }
    }
}

/// Reads `12`, `-3.5`, ` 7 ` (decimal point only); `None` otherwise.
pub(crate) fn parse_plain_number(text: &str) -> Option<f64> {
    let t = text.trim();
    let digits = t.strip_prefix(['-', '+']).unwrap_or(t);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    t.parse::<f64>().ok().filter(|n| n.is_finite())
}

/// Shortest form that reads back exactly; whole numbers without decimals.
pub(crate) fn format_number(n: f64, style: DecimalStyle) -> String {
    let text = (n + 0.0).to_string();
    match style {
        DecimalStyle::Point => text,
        DecimalStyle::Comma => text.replace('.', ","),
    }
}

/// A calendar date and time of day, already in the wanted time zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DateTime {
    /// Year, e.g. 2026.
    pub year: i32,
    /// Month 1–12.
    pub month: u8,
    /// Day 1–31.
    pub day: u8,
    /// Hour 0–23.
    pub hour: u8,
    /// Minute 0–59.
    pub minute: u8,
    /// Second 0–59.
    pub second: u8,
}

impl DateTime {
    /// From seconds since 1970-01-01 UTC and the offset of the time zone in minutes.
    #[must_use]
    pub fn from_unix(seconds: i64, offset_minutes: i32) -> Self {
        let local = seconds.saturating_add(i64::from(offset_minutes) * 60);
        let days = local.div_euclid(86_400);
        let secs = local.rem_euclid(86_400);
        let (year, month, day) = civil_from_days(days);
        // The casts are exact: secs < 86 400.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Self {
            year,
            month,
            day,
            hour: (secs / 3600) as u8,
            minute: (secs / 60 % 60) as u8,
            second: (secs % 60) as u8,
        }
    }

    /// Day of the year, 1–366.
    #[must_use]
    pub fn ordinal(self) -> u16 {
        const BEFORE: [u16; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
        let leap = (self.year % 4 == 0 && self.year % 100 != 0) || self.year % 400 == 0;
        let month = usize::from(self.month.clamp(1, 12)) - 1;
        BEFORE[month] + u16::from(self.day) + u16::from(leap && self.month > 2)
    }

    /// Formats with `%Y` (year), `%y` (two digits), `%m`, `%d`, `%H`, `%M`, `%S`, `%j` (day of
    /// the year) and `%%`.
    ///
    /// # Errors
    /// [`ErrorKind::BadFormat`] for any other `%` sequence.
    pub fn format(self, spec: &str) -> Result<String, ErrorKind> {
        let mut out = String::new();
        let mut chars = spec.chars();
        while let Some(c) = chars.next() {
            if c != '%' {
                out.push(c);
                continue;
            }
            // Writing to a String cannot fail.
            let _ = match chars.next() {
                Some('Y') => write!(out, "{:04}", self.year),
                Some('y') => write!(out, "{:02}", self.year.rem_euclid(100)),
                Some('m') => write!(out, "{:02}", self.month),
                Some('d') => write!(out, "{:02}", self.day),
                Some('H') => write!(out, "{:02}", self.hour),
                Some('M') => write!(out, "{:02}", self.minute),
                Some('S') => write!(out, "{:02}", self.second),
                Some('j') => write!(out, "{:03}", self.ordinal()),
                Some('%') => write!(out, "%"),
                _ => return Err(ErrorKind::BadFormat(spec.to_owned())),
            };
        }
        Ok(out)
    }
}

/// Days since 1970-01-01 to year, month, day (proleptic Gregorian; H. Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i32, u8, u8) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    // Exact for every date the i64 input can reach within i32 years; clamp the rest.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    (
        year.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        month as u8,
        day as u8,
    )
}

/// A parsed format specification after `:` in a template placeholder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormatSpec {
    /// Date and time with `%` codes.
    Date(String),
    /// Number: pad with zeros or spaces to `width`, fixed `precision` decimals.
    Number {
        /// Pad with zeros instead of spaces.
        zero: bool,
        /// Minimum width in characters.
        width: Option<usize>,
        /// Decimal places.
        precision: Option<usize>,
    },
    /// Length as a number in `unit`, without the unit.
    Length {
        /// The unit to show.
        unit: Unit,
        /// Decimal places.
        precision: Option<usize>,
    },
}

impl FormatSpec {
    /// The largest width a number format may ask for.
    pub const MAX_WIDTH: usize = 100;
    /// The most decimal places a number or length format may ask for.
    pub const MAX_PRECISION: usize = 20;

    /// Parses `"%Y-%m"`, `"03"`, `"8.2"`, `".1"`, `"mm"`, `"in.3"`.
    ///
    /// # Errors
    /// [`ErrorKind::BadFormat`] if the text fits none of these, or asks for more than
    /// [`Self::MAX_WIDTH`] characters or [`Self::MAX_PRECISION`] decimal places.
    pub fn parse(spec: &str) -> Result<Self, ErrorKind> {
        let parsed = Self::parse_unchecked(spec)?;
        if parsed.in_bounds() {
            Ok(parsed)
        } else {
            Err(ErrorKind::BadFormat(spec.to_owned()))
        }
    }

    /// Width and precision within the limits; they keep a template from asking for
    /// unbounded memory.
    fn in_bounds(&self) -> bool {
        let (width, precision) = match self {
            Self::Date(_) => (None, None),
            Self::Number {
                width, precision, ..
            } => (*width, *precision),
            Self::Length { precision, .. } => (None, *precision),
        };
        width.is_none_or(|w| w <= Self::MAX_WIDTH)
            && precision.is_none_or(|p| p <= Self::MAX_PRECISION)
    }

    fn parse_unchecked(spec: &str) -> Result<Self, ErrorKind> {
        let bad = || ErrorKind::BadFormat(spec.to_owned());
        if spec.contains('%') {
            return Ok(Self::Date(spec.to_owned()));
        }
        if spec.starts_with(|c: char| c.is_ascii_alphabetic()) {
            let (unit, precision) = match spec.split_once('.') {
                Some((unit, p)) => (unit, Some(p.parse().map_err(|_| bad())?)),
                None => (spec, None),
            };
            let unit = Unit::parse(unit).map_err(|_| bad())?;
            return Ok(Self::Length { unit, precision });
        }
        let (width_part, precision) = match spec.split_once('.') {
            Some((w, p)) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => {
                (w, Some(p.parse().map_err(|_| bad())?))
            }
            Some(_) => return Err(bad()),
            None => (spec, None),
        };
        if !width_part.bytes().all(|b| b.is_ascii_digit()) {
            return Err(bad());
        }
        let zero = width_part.len() > 1 && width_part.starts_with('0');
        let width = if width_part.is_empty() {
            None
        } else {
            Some(width_part.parse().map_err(|_| bad())?)
        };
        Ok(Self::Number {
            zero,
            width,
            precision,
        })
    }

    /// Formats `value`.
    ///
    /// # Errors
    /// [`ErrorKind::BadFormat`] if the specification does not fit the value or exceeds the
    /// limits of [`Self::parse`].
    pub fn apply(
        &self,
        value: &Value,
        style: DecimalStyle,
        spec_text: &str,
    ) -> Result<String, ErrorKind> {
        let bad = || ErrorKind::BadFormat(spec_text.to_owned());
        if !self.in_bounds() {
            return Err(bad());
        }
        match (self, value) {
            (Self::Date(spec), Value::DateTime(d)) => d.format(spec),
            (
                Self::Number {
                    zero,
                    width,
                    precision,
                },
                v,
            ) => {
                let n = match v {
                    Value::Length(l) => l.value(),
                    other => other.as_number().ok_or_else(bad)?,
                };
                Ok(pad_number(n, *zero, *width, *precision, style))
            }
            (Self::Length { unit, precision }, Value::Length(l)) => {
                let n = unit.from_pt(l.to_pt());
                let n = match precision {
                    Some(_) => n,
                    None => Length::from_pt_in(l.to_pt(), *unit).value(),
                };
                Ok(pad_number(n, false, None, *precision, style))
            }
            _ => Err(bad()),
        }
    }
}

fn pad_number(
    n: f64,
    zero: bool,
    width: Option<usize>,
    precision: Option<usize>,
    style: DecimalStyle,
) -> String {
    let body = match precision {
        Some(p) => format!("{:.*}", p, n.abs()),
        None => (n.abs() + 0.0).to_string(),
    };
    let body = match style {
        DecimalStyle::Point => body,
        DecimalStyle::Comma => body.replace('.', ","),
    };
    let negative = n < 0.0 && body.bytes().any(|b| b.is_ascii_digit() && b != b'0');
    let sign = if negative { "-" } else { "" };
    let width = width.unwrap_or(0);
    let len = sign.len() + body.chars().count();
    if len >= width {
        format!("{sign}{body}")
    } else if zero {
        format!("{sign}{}{body}", "0".repeat(width - len))
    } else {
        format!("{}{sign}{body}", " ".repeat(width - len))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_from_unix_time() {
        let d = DateTime::from_unix(0, 0);
        assert_eq!((d.year, d.month, d.day, d.hour), (1970, 1, 1, 0));
        // 2026-12-07 15:30:05 UTC, shown in CET (+60 min).
        let d = DateTime::from_unix(1_796_657_405, 60);
        assert_eq!(
            d.format("%Y-%m-%d %H:%M:%S").unwrap(),
            "2026-12-07 16:30:05"
        );
        assert_eq!(d.format("%y/%j %%").unwrap(), "26/341 %");
        assert!(d.format("%Q").is_err());
        let leap = DateTime::from_unix(951_782_400, 0); // 2000-02-29
        assert_eq!((leap.month, leap.day, leap.ordinal()), (2, 29, 60));
        let before = DateTime::from_unix(-1, 0);
        assert_eq!(
            (before.year, before.month, before.day, before.second),
            (1969, 12, 31, 59)
        );
    }

    #[test]
    fn number_specs() {
        let point = DecimalStyle::Point;
        let fmt = |spec: &str, v: Value| {
            FormatSpec::parse(spec)
                .unwrap()
                .apply(&v, point, spec)
                .unwrap()
        };
        assert_eq!(fmt("03", Value::Number(7.0)), "007");
        assert_eq!(fmt("03", Value::Number(-7.0)), "-07");
        assert_eq!(fmt("5", Value::Number(42.0)), "   42");
        assert_eq!(fmt(".2", Value::Number(2.0 / 3.0)), "0.67");
        assert_eq!(fmt("05", Value::Str("42".into())), "00042");
        assert_eq!(fmt("mm", Value::Length(Length::inch(1.0))), "25.4");
        assert_eq!(fmt("cm.1", Value::Length(Length::mm(297.0))), "29.7");
        assert_eq!(
            FormatSpec::parse(".1")
                .unwrap()
                .apply(&Value::Number(3.25), DecimalStyle::Comma, ".1")
                .unwrap(),
            "3,2"
        );
        assert!(FormatSpec::parse("x.y").is_err());
        assert!(
            FormatSpec::parse("03")
                .unwrap()
                .apply(&Value::Str("abc".into()), point, "03")
                .is_err()
        );
    }

    #[test]
    fn widths_and_precisions_are_bounded() {
        assert_eq!(fmt_ok("0100", 1.0).len(), 100);
        assert_eq!(fmt_ok(".20", 1.0).len(), 22);
        for spec in [
            "101",
            "18446744073709551615",
            "99999999999999999999",
            ".21",
            "mm.21",
        ] {
            assert_eq!(
                FormatSpec::parse(spec),
                Err(ErrorKind::BadFormat(spec.to_owned())),
                "{spec}"
            );
        }
        let built = FormatSpec::Number {
            zero: false,
            width: Some(usize::MAX),
            precision: None,
        };
        assert!(
            built
                .apply(&Value::Number(1.0), DecimalStyle::Point, "x")
                .is_err()
        );
    }

    fn fmt_ok(spec: &str, n: f64) -> String {
        FormatSpec::parse(spec)
            .unwrap()
            .apply(&Value::Number(n), DecimalStyle::Point, spec)
            .unwrap()
    }
}
