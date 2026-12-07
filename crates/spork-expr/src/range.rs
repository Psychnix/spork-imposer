// SPDX-License-Identifier: GPL-3.0-or-later

//! Page range expressions (B02, plan 4.7): `1-8, 13`, `gerade`, `ungerade`, `1-n/2`, `1, n`,
//! `(n-1)-n`, `1-n:4` (every fourth page from 1).
//!
//! `n` is the last page. Inside a bound, `-` means a range, so subtraction needs parentheses.
//! Division rounds down. `gerade`/`even` and `ungerade`/`odd` select all even or odd pages.
//! Ranges may run backwards (`8-1`); the result keeps the written order.

use std::borrow::Cow;
use std::fmt;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::{ErrorKind, ExprError, Span};

/// A number in a range: a literal, the page count `n`, or arithmetic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageNum {
    /// A literal page number.
    Lit(u32),
    /// The last page.
    Last,
    /// Sum.
    Add(Box<PageNum>, Box<PageNum>),
    /// Difference (only inside parentheses).
    Sub(Box<PageNum>, Box<PageNum>),
    /// Product.
    Mul(Box<PageNum>, Box<PageNum>),
    /// Quotient, rounded down.
    Div(Box<PageNum>, Box<PageNum>),
}

impl PageNum {
    fn eval(&self, count: u32) -> Option<i64> {
        Some(match self {
            Self::Lit(v) => i64::from(*v),
            Self::Last => i64::from(count),
            Self::Add(a, b) => a.eval(count)?.checked_add(b.eval(count)?)?,
            Self::Sub(a, b) => a.eval(count)?.checked_sub(b.eval(count)?)?,
            Self::Mul(a, b) => a.eval(count)?.checked_mul(b.eval(count)?)?,
            Self::Div(a, b) => a.eval(count)?.checked_div_euclid(b.eval(count)?)?,
        })
    }

    fn precedence(&self) -> u8 {
        match self {
            Self::Add(..) | Self::Sub(..) => 1,
            Self::Mul(..) | Self::Div(..) => 2,
            Self::Lit(_) | Self::Last => 3,
        }
    }

    /// Writes the number; at top level a difference needs parentheses.
    fn write(&self, f: &mut fmt::Formatter<'_>, top: bool) -> fmt::Result {
        let (a, b, op) = match self {
            Self::Lit(v) => return write!(f, "{v}"),
            Self::Last => return f.write_str("n"),
            Self::Add(a, b) => (a, b, "+"),
            Self::Sub(a, b) => (a, b, "-"),
            Self::Mul(a, b) => (a, b, "*"),
            Self::Div(a, b) => (a, b, "/"),
        };
        let p = self.precedence();
        let wrap_self = top && matches!(self, Self::Sub(..));
        if wrap_self {
            f.write_str("(")?;
        }
        let inner_top = top && !wrap_self;
        if a.precedence() < p {
            f.write_str("(")?;
            a.write(f, false)?;
            f.write_str(")")?;
        } else {
            a.write(f, inner_top)?;
        }
        f.write_str(op)?;
        if b.precedence() <= p {
            f.write_str("(")?;
            b.write(f, false)?;
            f.write_str(")")?;
        } else {
            b.write(f, inner_top)?;
        }
        if wrap_self {
            f.write_str(")")?;
        }
        Ok(())
    }
}

/// One entry of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RangeItem {
    /// All even pages.
    Even,
    /// All odd pages.
    Odd,
    /// One page, or `from-to`, optionally every `step`-th.
    Span {
        /// First page.
        from: PageNum,
        /// Last page, if a range.
        to: Option<PageNum>,
        /// Step, if not 1.
        step: Option<PageNum>,
    },
}

/// A parsed page range; it keeps its source text.
#[derive(Clone, Debug)]
pub struct PageRange {
    source: String,
    items: Vec<RangeItem>,
}

impl PartialEq for PageRange {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
    }
}

impl PageRange {
    /// Parses a page range.
    ///
    /// # Errors
    /// The first syntax error with its position.
    pub fn parse(source: &str) -> Result<Self, ExprError> {
        let mut p = RangeParser {
            src: source,
            pos: 0,
        };
        let mut items = vec![p.item()?];
        loop {
            p.skip_ws();
            match p.peek() {
                Some(',' | ';') => {
                    p.pos += 1;
                    items.push(p.item()?);
                }
                None => break,
                Some(c) => return Err(p.error_at_char(c)),
            }
        }
        Ok(Self {
            source: source.to_owned(),
            items,
        })
    }

    /// The source text.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The parsed entries.
    #[must_use]
    pub fn items(&self) -> &[RangeItem] {
        &self.items
    }

    /// The canonical form (`, ` between entries, `even`/`odd`).
    #[must_use]
    pub fn canonical(&self) -> String {
        Canonical(&self.items).to_string()
    }

    /// The pages (1-based) for a document with `count` pages, in written order with repeats.
    ///
    /// # Errors
    /// [`ErrorKind::PageOutOfRange`] or [`ErrorKind::BadStep`]; the span covers the whole text.
    pub fn resolve(&self, count: u32) -> Result<Vec<u32>, ExprError> {
        let whole = Span::new(0, self.source.len());
        let err = |kind: ErrorKind| ExprError::new(kind, whole);
        let page = |num: &PageNum| -> Result<u32, ExprError> {
            let v = num
                .eval(count)
                .ok_or_else(|| err(ErrorKind::DivisionByZero))?;
            if v < 1 || v > i64::from(count) {
                return Err(err(ErrorKind::PageOutOfRange { page: v, count }));
            }
            u32::try_from(v).map_err(|_| err(ErrorKind::PageOutOfRange { page: v, count }))
        };
        let mut out = Vec::new();
        for item in &self.items {
            match item {
                RangeItem::Even => out.extend((2..=count).step_by(2)),
                RangeItem::Odd => out.extend((1..=count).step_by(2)),
                RangeItem::Span { from, to, step } => {
                    let a = page(from)?;
                    let b = match to {
                        Some(to) => page(to)?,
                        None => a,
                    };
                    let step = match step {
                        Some(s) => {
                            let v = s
                                .eval(count)
                                .ok_or_else(|| err(ErrorKind::DivisionByZero))?;
                            usize::try_from(v)
                                .ok()
                                .filter(|v| *v >= 1)
                                .ok_or_else(|| err(ErrorKind::BadStep))?
                        }
                        None => 1,
                    };
                    if a <= b {
                        out.extend((a..=b).step_by(step));
                    } else {
                        out.extend((b..=a).rev().step_by(step));
                    }
                }
            }
        }
        Ok(out)
    }
}

struct Canonical<'a>(&'a [RangeItem]);

impl fmt::Display for Canonical<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, item) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            match item {
                RangeItem::Even => f.write_str("even")?,
                RangeItem::Odd => f.write_str("odd")?,
                RangeItem::Span { from, to, step } => {
                    from.write(f, true)?;
                    if let Some(to) = to {
                        f.write_str("-")?;
                        to.write(f, true)?;
                    }
                    if let Some(step) = step {
                        f.write_str(":")?;
                        step.write(f, true)?;
                    }
                }
            }
        }
        Ok(())
    }
}

struct RangeParser<'a> {
    src: &'a str,
    pos: usize,
}

impl RangeParser<'_> {
    fn peek(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn skip_ws(&mut self) {
        while let Some(c) = self.peek().filter(|c| c.is_whitespace()) {
            self.pos += c.len_utf8();
        }
    }

    fn error_at_char(&self, c: char) -> ExprError {
        ExprError::new(
            ErrorKind::UnexpectedToken(format!("{c:?}")),
            Span::new(self.pos, self.pos + c.len_utf8()),
        )
    }

    fn error_here(&self) -> ExprError {
        match self.peek() {
            Some(c) => self.error_at_char(c),
            None => ExprError::new(ErrorKind::UnexpectedEnd, Span::new(self.pos, self.pos)),
        }
    }

    fn eat(&mut self, c: char) -> bool {
        self.skip_ws();
        if self.peek() == Some(c) {
            self.pos += c.len_utf8();
            true
        } else {
            false
        }
    }

    fn item(&mut self) -> Result<RangeItem, ExprError> {
        self.skip_ws();
        let word_len = self.src[self.pos..]
            .char_indices()
            .find(|&(_, c)| !c.is_alphabetic())
            .map_or(self.src.len() - self.pos, |(n, _)| n);
        let word = self.src[self.pos..self.pos + word_len].to_lowercase();
        let parity = match word.as_str() {
            "gerade" | "even" => Some(RangeItem::Even),
            "ungerade" | "odd" => Some(RangeItem::Odd),
            _ => None,
        };
        if let Some(item) = parity {
            self.pos += word_len;
            return Ok(item);
        }
        let from = self.sum(false)?;
        let to = if self.eat('-') {
            Some(self.sum(false)?)
        } else {
            None
        };
        let step = if self.eat(':') {
            Some(self.sum(false)?)
        } else {
            None
        };
        Ok(RangeItem::Span { from, to, step })
    }

    /// Sum of products; with `minus`, also differences (inside parentheses).
    fn sum(&mut self, minus: bool) -> Result<PageNum, ExprError> {
        let mut left = self.product()?;
        loop {
            if self.eat('+') {
                left = PageNum::Add(Box::new(left), Box::new(self.product()?));
            } else if minus && self.eat('-') {
                left = PageNum::Sub(Box::new(left), Box::new(self.product()?));
            } else {
                return Ok(left);
            }
        }
    }

    fn product(&mut self) -> Result<PageNum, ExprError> {
        let mut left = self.atom()?;
        loop {
            if self.eat('*') {
                left = PageNum::Mul(Box::new(left), Box::new(self.atom()?));
            } else if self.eat('/') {
                left = PageNum::Div(Box::new(left), Box::new(self.atom()?));
            } else {
                return Ok(left);
            }
        }
    }

    fn atom(&mut self) -> Result<PageNum, ExprError> {
        self.skip_ws();
        match self.peek() {
            Some('n' | 'N') => {
                let next = self.src[self.pos + 1..].chars().next();
                if next.is_some_and(char::is_alphanumeric) {
                    return Err(self.error_here());
                }
                self.pos += 1;
                Ok(PageNum::Last)
            }
            Some('(') => {
                self.pos += 1;
                let inner = self.sum(true)?;
                if !self.eat(')') {
                    self.skip_ws();
                    return Err(self.error_here());
                }
                Ok(inner)
            }
            Some(c) if c.is_ascii_digit() => {
                let len = self.src[self.pos..]
                    .bytes()
                    .take_while(u8::is_ascii_digit)
                    .count();
                let span = Span::new(self.pos, self.pos + len);
                let value = self.src[self.pos..self.pos + len]
                    .parse()
                    .map_err(|_| ExprError::new(ErrorKind::BadNumber, span))?;
                self.pos += len;
                Ok(PageNum::Lit(value))
            }
            _ => Err(self.error_here()),
        }
    }
}

impl fmt::Display for PageRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.source)
    }
}

impl Serialize for PageRange {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.source)
    }
}

impl<'de> Deserialize<'de> for PageRange {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = Cow::<'de, str>::deserialize(deserializer)?;
        Self::parse(&text)
            .map_err(|e| serde::de::Error::custom(format!("page range {text:?}: {e}")))
    }
}

impl JsonSchema for PageRange {
    fn schema_name() -> Cow<'static, str> {
        "PageRange".into()
    }

    fn schema_id() -> Cow<'static, str> {
        "spork_expr::PageRange".into()
    }

    fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "description": "Page range: \"1-8, 13\", \"even\", \"odd\", \"1-n/2\", \"(n-1)-n\", \"1-n:4\"; n is the last page.",
            "examples": ["1-8, 13", "gerade", "1-2, (n-1)-n", "1-n:4"]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pages(text: &str, n: u32) -> Vec<u32> {
        PageRange::parse(text).unwrap().resolve(n).unwrap()
    }

    #[test]
    fn examples_from_the_catalog() {
        assert_eq!(pages("1-8, 13", 16), [1, 2, 3, 4, 5, 6, 7, 8, 13]);
        assert_eq!(pages("gerade", 7), [2, 4, 6]);
        assert_eq!(pages("ungerade", 7), [1, 3, 5, 7]);
        assert_eq!(pages("1-n/2", 9), [1, 2, 3, 4]);
        assert_eq!(pages("1, n", 9), [1, 9]);
        assert_eq!(pages("1-2, (n-1)-n", 32), [1, 2, 31, 32]);
        assert_eq!(pages("1-n:4", 10), [1, 5, 9]);
        assert_eq!(pages("4-1", 4), [4, 3, 2, 1]);
        assert_eq!(pages("Even; odd", 3), [2, 1, 3]);
    }

    #[test]
    fn errors() {
        let e = PageRange::parse("1-8,").unwrap_err();
        assert_eq!(e.kind, ErrorKind::UnexpectedEnd);
        assert!(PageRange::parse("1-n-1").is_err());
        assert!(PageRange::parse("x").is_err());
        assert!(PageRange::parse("nn").is_err());
        let r = PageRange::parse("1-20").unwrap();
        assert_eq!(
            r.resolve(10).unwrap_err().kind,
            ErrorKind::PageOutOfRange {
                page: 20,
                count: 10
            }
        );
        assert_eq!(
            PageRange::parse("1-n:0")
                .unwrap()
                .resolve(4)
                .unwrap_err()
                .kind,
            ErrorKind::BadStep
        );
        assert_eq!(
            PageRange::parse("n/0")
                .unwrap()
                .resolve(4)
                .unwrap_err()
                .kind,
            ErrorKind::DivisionByZero
        );
    }

    #[test]
    fn canonical_form_reads_back() {
        for text in ["1-8, 13", "(n-1)-n", "1-n/2+1:2", "(n-(2-1))", "gerade, 3"] {
            let r = PageRange::parse(text).unwrap();
            let again = PageRange::parse(&r.canonical()).unwrap();
            assert_eq!(again.items(), r.items(), "{text} -> {}", r.canonical());
        }
    }
}
