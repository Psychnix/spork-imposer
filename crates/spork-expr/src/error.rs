// SPDX-License-Identifier: GPL-3.0-or-later

//! Errors with their position in the source, and stable codes for translated messages.

use std::fmt;

/// A byte range in the source text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Span {
    /// First byte.
    pub start: usize,
    /// One past the last byte.
    pub end: usize,
}

impl Span {
    /// Creates a span.
    #[must_use]
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    /// The span covering both.
    #[must_use]
    pub fn join(self, other: Self) -> Self {
        Self::new(self.start.min(other.start), self.end.max(other.end))
    }

    /// The span moved by `offset` bytes (for expressions inside templates).
    #[must_use]
    pub fn shift(self, offset: usize) -> Self {
        Self::new(self.start + offset, self.end + offset)
    }
}

/// What went wrong. [`ErrorKind::code`] names the message in the translation files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// A character that starts no token.
    UnexpectedChar(char),
    /// A malformed number.
    BadNumber,
    /// A word after a number that is not a unit.
    UnknownUnit(String),
    /// A string without closing quote.
    UnterminatedString,
    /// An unknown escape in a string.
    BadEscape(char),
    /// A token where it does not belong; carries a description of it.
    UnexpectedToken(String),
    /// Input ended too early.
    UnexpectedEnd,
    /// A template placeholder without `}`.
    UnclosedPlaceholder,
    /// `{else}`, `{elif}` or `{end}` without `{if}`, or `{if}` without `{end}`.
    UnbalancedIf,
    /// An unknown variable path.
    UnknownVariable(String),
    /// An unknown function.
    UnknownFunction(String),
    /// A function called with the wrong number of arguments.
    WrongArgumentCount {
        /// Function name.
        function: String,
        /// What it expects, e.g. `"2"` or `"1–2"`.
        expected: String,
    },
    /// An operation on values that do not fit, e.g. length times length.
    TypeMismatch(String),
    /// Division by zero.
    DivisionByZero,
    /// A format specification that does not fit the value.
    BadFormat(String),
    /// A page number outside the document.
    PageOutOfRange {
        /// The page.
        page: i64,
        /// The number of pages.
        count: u32,
    },
    /// A step of zero or below in a page range.
    BadStep,
}

impl ErrorKind {
    /// Stable identifier for the translated message (Fluent id without the `expr-` prefix).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnexpectedChar(_) => "unexpected-char",
            Self::BadNumber => "bad-number",
            Self::UnknownUnit(_) => "unknown-unit",
            Self::UnterminatedString => "unterminated-string",
            Self::BadEscape(_) => "bad-escape",
            Self::UnexpectedToken(_) => "unexpected-token",
            Self::UnexpectedEnd => "unexpected-end",
            Self::UnclosedPlaceholder => "unclosed-placeholder",
            Self::UnbalancedIf => "unbalanced-if",
            Self::UnknownVariable(_) => "unknown-variable",
            Self::UnknownFunction(_) => "unknown-function",
            Self::WrongArgumentCount { .. } => "wrong-argument-count",
            Self::TypeMismatch(_) => "type-mismatch",
            Self::DivisionByZero => "division-by-zero",
            Self::BadFormat(_) => "bad-format",
            Self::PageOutOfRange { .. } => "page-out-of-range",
            Self::BadStep => "bad-step",
        }
    }
}

impl ErrorKind {
    /// Values for the translated message, by name (Fluent variables).
    #[must_use]
    pub fn args(&self) -> Vec<(&'static str, String)> {
        match self {
            Self::UnexpectedChar(c) | Self::BadEscape(c) => vec![("char", c.to_string())],
            Self::UnknownUnit(u) => vec![("unit", u.clone())],
            Self::UnexpectedToken(t) => vec![("token", t.clone())],
            Self::UnknownVariable(n) | Self::UnknownFunction(n) => vec![("name", n.clone())],
            Self::WrongArgumentCount { function, expected } => {
                vec![
                    ("function", function.clone()),
                    ("expected", expected.clone()),
                ]
            }
            Self::TypeMismatch(what) => vec![("detail", what.clone())],
            Self::BadFormat(spec) => vec![("spec", spec.clone())],
            Self::PageOutOfRange { page, count } => {
                vec![("page", page.to_string()), ("count", count.to_string())]
            }
            Self::BadNumber
            | Self::UnterminatedString
            | Self::UnexpectedEnd
            | Self::UnclosedPlaceholder
            | Self::UnbalancedIf
            | Self::DivisionByZero
            | Self::BadStep => Vec::new(),
        }
    }
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedChar(c) => write!(f, "unexpected character {c:?}"),
            Self::BadNumber => f.write_str("malformed number"),
            Self::UnknownUnit(u) => write!(f, "unknown unit {u:?}"),
            Self::UnterminatedString => f.write_str("string without closing quote"),
            Self::BadEscape(c) => write!(f, "unknown escape \\{c}"),
            Self::UnexpectedToken(t) => write!(f, "unexpected {t}"),
            Self::UnexpectedEnd => f.write_str("unexpected end of input"),
            Self::UnclosedPlaceholder => f.write_str("placeholder without closing brace"),
            Self::UnbalancedIf => f.write_str("{if} and {end} do not match"),
            Self::UnknownVariable(v) => write!(f, "unknown variable {v}"),
            Self::UnknownFunction(n) => write!(f, "unknown function {n}"),
            Self::WrongArgumentCount { function, expected } => {
                write!(f, "{function} expects {expected} arguments")
            }
            Self::TypeMismatch(what) => write!(f, "type mismatch: {what}"),
            Self::DivisionByZero => f.write_str("division by zero"),
            Self::BadFormat(spec) => write!(f, "format {spec:?} does not fit the value"),
            Self::PageOutOfRange { page, count } => {
                write!(f, "page {page} is outside 1–{count}")
            }
            Self::BadStep => f.write_str("step must be at least 1"),
        }
    }
}

/// An error at a place in the source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExprError {
    /// What went wrong.
    pub kind: ErrorKind,
    /// Where.
    pub span: Span,
}

impl ExprError {
    /// Creates an error.
    #[must_use]
    pub fn new(kind: ErrorKind, span: Span) -> Self {
        Self { kind, span }
    }
}

impl fmt::Display for ExprError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at {}..{}", self.kind, self.span.start, self.span.end)
    }
}

impl std::error::Error for ExprError {}
