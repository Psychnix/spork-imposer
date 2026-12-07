// SPDX-License-Identifier: GPL-3.0-or-later

//! Tokens of the expression language.

use spork_geom::{DecimalStyle, Length, Unit, scan_number};

use crate::error::{ErrorKind, ExprError, Span};

/// One token with its byte range in the source.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Token {
    pub kind: Tok,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Tok {
    Number(f64),
    Length(Length),
    Str(String),
    Ident(String),
    True,
    False,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    AndAnd,
    OrOr,
    Bang,
    Dot,
    LParen,
    RParen,
    LBracket,
    RBracket,
    /// Argument separator: `,` with decimal point, `;` with decimal comma.
    Sep,
    Eof,
}

/// Splits `source` into tokens.
pub(crate) fn lex(source: &str, style: DecimalStyle) -> Result<Vec<Token>, ExprError> {
    let mut out = Vec::new();
    let bytes = source.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let c = char_at(source, i);
        if c.is_whitespace() {
            i += c.len_utf8();
            continue;
        }
        let start = i;
        let simple = |kind: Tok, len: usize| (kind, len);
        let (kind, len) = match c {
            '0'..='9' => {
                let (kind, len) = number(source, i, style)?;
                out.push(Token {
                    kind,
                    span: Span::new(start, start + len),
                });
                i += len;
                continue;
            }
            // `.5`, and `,5` with the decimal comma.
            c if style.is_decimal_separator(c)
                && bytes.get(i + 1).is_some_and(u8::is_ascii_digit) =>
            {
                let (kind, len) = number(source, i, style)?;
                out.push(Token {
                    kind,
                    span: Span::new(start, start + len),
                });
                i += len;
                continue;
            }
            '\'' | '"' => {
                let (text, len) = string(source, i)?;
                (Tok::Str(text), len)
            }
            '+' => simple(Tok::Plus, 1),
            '-' => simple(Tok::Minus, 1),
            '*' => simple(Tok::Star, 1),
            '/' => simple(Tok::Slash, 1),
            '%' => simple(Tok::Percent, 1),
            '(' => simple(Tok::LParen, 1),
            ')' => simple(Tok::RParen, 1),
            '[' => simple(Tok::LBracket, 1),
            ']' => simple(Tok::RBracket, 1),
            '.' => simple(Tok::Dot, 1),
            '=' if bytes.get(i + 1) == Some(&b'=') => simple(Tok::EqEq, 2),
            '!' if bytes.get(i + 1) == Some(&b'=') => simple(Tok::NotEq, 2),
            '!' => simple(Tok::Bang, 1),
            '<' if bytes.get(i + 1) == Some(&b'=') => simple(Tok::Le, 2),
            '<' => simple(Tok::Lt, 1),
            '>' if bytes.get(i + 1) == Some(&b'=') => simple(Tok::Ge, 2),
            '>' => simple(Tok::Gt, 1),
            '&' if bytes.get(i + 1) == Some(&b'&') => simple(Tok::AndAnd, 2),
            '|' if bytes.get(i + 1) == Some(&b'|') => simple(Tok::OrOr, 2),
            c if c == style.argument_separator() => simple(Tok::Sep, 1),
            c if is_ident_start(c) => {
                let len = ident_len(source, i);
                let word = &source[i..i + len];
                let kind = match word {
                    "true" => Tok::True,
                    "false" => Tok::False,
                    "and" => Tok::AndAnd,
                    "or" => Tok::OrOr,
                    "not" => Tok::Bang,
                    _ => Tok::Ident(word.to_owned()),
                };
                (kind, len)
            }
            other => {
                return Err(ExprError::new(
                    ErrorKind::UnexpectedChar(other),
                    Span::new(i, i + other.len_utf8()),
                ));
            }
        };
        out.push(Token {
            kind,
            span: Span::new(start, start + len),
        });
        i += len;
    }
    out.push(Token {
        kind: Tok::Eof,
        span: Span::new(source.len(), source.len()),
    });
    Ok(out)
}

fn char_at(source: &str, i: usize) -> char {
    source[i..].chars().next().unwrap_or('\0')
}

pub(crate) fn is_ident_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

pub(crate) fn is_ident_continue(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

fn ident_len(source: &str, start: usize) -> usize {
    source[start..]
        .char_indices()
        .find(|&(_, c)| !is_ident_continue(c))
        .map_or(source.len() - start, |(n, _)| n)
}

/// A number, optionally followed by a unit (`3mm`, `3 mm`), or a simple fraction directly
/// followed by a unit (`1/2in`).
fn number(source: &str, start: usize, style: DecimalStyle) -> Result<(Tok, usize), ExprError> {
    let rest = &source[start..];
    let Some((value, mut used)) = scan_number(rest, style) else {
        return Err(ExprError::new(
            ErrorKind::BadNumber,
            Span::new(start, start + 1),
        ));
    };
    // `1/2in`: integer, slash, integer, unit, without spaces around the slash.
    if rest[..used].bytes().all(|b| b.is_ascii_digit()) && rest[used..].starts_with('/') {
        let after = &rest[used + 1..];
        let den_len = after.bytes().take_while(u8::is_ascii_digit).count();
        if den_len > 0
            && let Some((unit, unit_len)) = unit_after(&after[den_len..])
        {
            let denominator: f64 = after[..den_len].parse().unwrap_or(0.0);
            if denominator > 0.0 {
                let len = used + 1 + den_len + unit_len;
                let length = Length::new(value / denominator, unit).map_err(|_| {
                    ExprError::new(ErrorKind::BadNumber, Span::new(start, start + len))
                })?;
                return Ok((Tok::Length(length), len));
            }
        }
    }
    if let Some((unit, unit_len)) = unit_after(&rest[used..]) {
        used += unit_len;
        let length = Length::new(value, unit)
            .map_err(|_| ExprError::new(ErrorKind::BadNumber, Span::new(start, start + used)))?;
        return Ok((Tok::Length(length), used));
    }
    // A letter glued to a number that is not a unit (`3x`) is an error, not two tokens.
    if rest[used..].chars().next().is_some_and(is_ident_start) {
        let len = ident_len(rest, used);
        return Err(ExprError::new(
            ErrorKind::UnknownUnit(rest[used..used + len].to_owned()),
            Span::new(start + used, start + used + len),
        ));
    }
    Ok((Tok::Number(value), used))
}

/// A unit after optional spaces: `mm`, `cm`, `in`, `pt` or `px@300dpi` as a whole word.
fn unit_after(text: &str) -> Option<(Unit, usize)> {
    let spaces = text.len() - text.trim_start_matches([' ', '\t']).len();
    let word = &text[spaces..];
    let mut len = ident_len(word, 0);
    if len == 0 {
        return None;
    }
    if word[..len].eq_ignore_ascii_case("px") && word[len..].starts_with('@') {
        let digits = word[len + 1..]
            .bytes()
            .take_while(u8::is_ascii_digit)
            .count();
        len += 1 + digits;
        // Compare bytes: the next three bytes need not end on a character boundary.
        if word.as_bytes()[len..]
            .get(..3)
            .is_some_and(|b| b.eq_ignore_ascii_case(b"dpi"))
        {
            len += 3;
        }
        if word[len..].chars().next().is_some_and(is_ident_continue) {
            return None;
        }
    }
    let unit = Unit::parse(&word[..len]).ok()?;
    Some((unit, spaces + len))
}

/// A string in single or double quotes; `\\`, `\'`, `\"` and `\n` are escapes.
fn string(source: &str, start: usize) -> Result<(String, usize), ExprError> {
    let quote = char_at(source, start);
    let mut text = String::new();
    let mut chars = source[start + 1..].char_indices();
    while let Some((n, c)) = chars.next() {
        match c {
            c if c == quote => return Ok((text, n + 2)),
            '\\' => match chars.next() {
                Some((_, 'n')) => text.push('\n'),
                Some((_, e @ ('\\' | '\'' | '"'))) => text.push(e),
                Some((m, other)) => {
                    let at = start + 1 + m;
                    return Err(ExprError::new(
                        ErrorKind::BadEscape(other),
                        Span::new(at - 1, at + other.len_utf8()),
                    ));
                }
                None => break,
            },
            c => text.push(c),
        }
    }
    Err(ExprError::new(
        ErrorKind::UnterminatedString,
        Span::new(start, source.len()),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(source: &str) -> Vec<Tok> {
        lex(source, DecimalStyle::Point)
            .unwrap()
            .into_iter()
            .map(|t| t.kind)
            .collect()
    }

    #[test]
    fn numbers_and_units() {
        assert_eq!(
            kinds("210mm + 2*3 mm"),
            vec![
                Tok::Length(Length::mm(210.0)),
                Tok::Plus,
                Tok::Number(2.0),
                Tok::Star,
                Tok::Length(Length::mm(3.0)),
                Tok::Eof
            ]
        );
        assert_eq!(
            kinds("1/2in"),
            vec![Tok::Length(Length::inch(0.5)), Tok::Eof]
        );
        assert_eq!(
            kinds("1 / 2in"),
            vec![
                Tok::Number(1.0),
                Tok::Slash,
                Tok::Length(Length::inch(2.0)),
                Tok::Eof
            ]
        );
        assert_eq!(
            kinds("12px@300dpi"),
            vec![
                Tok::Length(Length::new(12.0, Unit::Px { dpi: 300 }).unwrap()),
                Tok::Eof
            ]
        );
        assert!(lex("3x", DecimalStyle::Point).is_err());
        // A multi-byte character right after `px@300` is an error, not a panic.
        assert!(lex("1px@300\u{1F4A5}", DecimalStyle::Point).is_err());
        assert!(lex("1px@300d\u{e9}i", DecimalStyle::Point).is_err());
    }

    #[test]
    fn leading_decimal_separator() {
        let lex_kinds = |text: &str, style| -> Vec<Tok> {
            lex(text, style)
                .unwrap()
                .into_iter()
                .map(|t| t.kind)
                .collect()
        };
        let half = vec![Tok::Length(Length::mm(0.5)), Tok::Eof];
        assert_eq!(lex_kinds(",5mm", DecimalStyle::Comma), half);
        assert_eq!(lex_kinds(".5mm", DecimalStyle::Comma), half);
        assert_eq!(lex_kinds(".5mm", DecimalStyle::Point), half);
        // With the decimal point, `,` separates arguments and never starts a number.
        assert_eq!(lex_kinds("f(1,5)", DecimalStyle::Point)[3], Tok::Sep);
    }

    #[test]
    fn decimal_comma_moves_the_separator() {
        let toks: Vec<Tok> = lex("max(3,5; 4)", DecimalStyle::Comma)
            .unwrap()
            .into_iter()
            .map(|t| t.kind)
            .collect();
        assert_eq!(
            toks,
            vec![
                Tok::Ident("max".into()),
                Tok::LParen,
                Tok::Number(3.5),
                Tok::Sep,
                Tok::Number(4.0),
                Tok::RParen,
                Tok::Eof
            ]
        );
    }

    #[test]
    fn strings_and_words() {
        assert_eq!(
            kinds(r#"'a\'b' and "c" == data.Straße"#),
            vec![
                Tok::Str("a'b".into()),
                Tok::AndAnd,
                Tok::Str("c".into()),
                Tok::EqEq,
                Tok::Ident("data".into()),
                Tok::Dot,
                Tok::Ident("Straße".into()),
                Tok::Eof
            ]
        );
        assert!(lex("'open", DecimalStyle::Point).is_err());
        assert!(lex("a # b", DecimalStyle::Point).is_err());
    }
}
