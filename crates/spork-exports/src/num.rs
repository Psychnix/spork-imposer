// SPDX-License-Identifier: GPL-3.0-or-later

//! Number, length and time formats shared by all exports (spec section 2).

use spork_expr::DateTime;
use spork_model::RenderContext;

/// Points per millimetre.
pub const PT_PER_MM: f64 = 72.0 / 25.4;

/// A number with at most `decimals` decimals, trailing zeros removed and `-0` written as
/// `0`. Non-finite values are written as `0`.
#[must_use]
pub fn fixed(x: f64, decimals: usize) -> String {
    if !x.is_finite() {
        return "0".to_owned();
    }
    let mut text = format!("{x:.decimals$}");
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
    text
}

/// A length in points with at most three decimals (JDF, XJDF, PPF, SVG).
#[must_use]
pub fn pt(x: f64) -> String {
    fixed(x, 3)
}

/// Points to millimetres.
#[must_use]
pub fn to_mm(points: f64) -> f64 {
    points / PT_PER_MM
}

/// A length given in points, written in millimetres with at most three decimals (DXF).
#[must_use]
pub fn mm(points: f64) -> String {
    fixed(to_mm(points), 3)
}

/// Several numbers separated by single spaces, each as [`pt`].
#[must_use]
pub fn pts(values: &[f64]) -> String {
    values.iter().map(|v| pt(*v)).collect::<Vec<_>>().join(" ")
}

/// The time of the context as ISO 8601 with the offset of the time zone, e.g.
/// `2026-12-09T14:30:00+01:00`.
#[must_use]
pub fn iso8601(context: &RenderContext) -> String {
    let t = DateTime::from_unix(context.now, context.utc_offset_minutes);
    let offset = context.utc_offset_minutes;
    let sign = if offset < 0 { '-' } else { '+' };
    let abs = offset.unsigned_abs();
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{sign}{:02}:{:02}",
        t.year,
        t.month,
        t.day,
        t.hour,
        t.minute,
        t.second,
        abs / 60,
        abs % 60
    )
}

/// The time of the context in the date format of PDF with the offset of the time zone, e.g.
/// `D:20261209143000+01'00'`; `+00'00'` in universal time.
#[must_use]
pub fn pdf_date(context: &RenderContext) -> String {
    let t = DateTime::from_unix(context.now, context.utc_offset_minutes);
    let offset = context.utc_offset_minutes;
    let sign = if offset < 0 { '-' } else { '+' };
    let abs = offset.unsigned_abs();
    format!(
        "D:{:04}{:02}{:02}{:02}{:02}{:02}{sign}{:02}'{:02}'",
        t.year,
        t.month,
        t.day,
        t.hour,
        t.minute,
        t.second,
        abs / 60,
        abs % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_zeros_and_negative_zero() {
        assert_eq!(pt(0.0), "0");
        assert_eq!(pt(-0.0), "0");
        assert_eq!(pt(-0.0001), "0");
        assert_eq!(pt(595.2756), "595.276");
        assert_eq!(pt(10.5), "10.5");
        assert_eq!(pt(-12.0), "-12");
        assert_eq!(pt(f64::NAN), "0");
        assert_eq!(fixed(1.005, 2), "1"); // 1.005 is 1.00499… in binary
        assert_eq!(fixed(2.5, 0), "2");
    }

    #[test]
    fn converts_to_millimetres() {
        assert_eq!(mm(595.275_590_551), "210");
        assert_eq!(mm(72.0), "25.4");
    }

    #[test]
    fn writes_iso_time_with_offset() {
        let mut context = RenderContext {
            now: 1_765_290_600, // 2025-12-09T14:30:00Z
            ..RenderContext::default()
        };
        assert_eq!(iso8601(&context), "2025-12-09T14:30:00+00:00");
        context.utc_offset_minutes = 60;
        assert_eq!(iso8601(&context), "2025-12-09T15:30:00+01:00");
        context.utc_offset_minutes = -330;
        assert_eq!(iso8601(&context), "2025-12-09T09:00:00-05:30");
    }

    #[test]
    fn writes_pdf_date_with_offset() {
        let mut context = RenderContext {
            now: 1_765_290_600, // 2025-12-09T14:30:00Z
            ..RenderContext::default()
        };
        assert_eq!(pdf_date(&context), "D:20251209143000+00'00'");
        context.utc_offset_minutes = 60;
        assert_eq!(pdf_date(&context), "D:20251209153000+01'00'");
        context.utc_offset_minutes = -330;
        assert_eq!(pdf_date(&context), "D:20251209090000-05'30'");
    }
}
