// SPDX-License-Identifier: GPL-3.0-or-later

//! Text templates: `Bogen {sheet.index:02} von {sheet.count}`, `{date:%Y-%m-%d}`,
//! `{if data.Zeile2}{data.Zeile2}\n{end}`. `{{` and `}}` stand for literal braces.

use std::borrow::Cow;
use std::fmt;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use spork_geom::DecimalStyle;

use crate::ast::Node;
use crate::error::{ErrorKind, ExprError, Span};
use crate::eval::{Context, EvalOptions, eval};
use crate::parser::parse;
use crate::value::FormatSpec;

#[derive(Clone, Debug, PartialEq)]
enum Piece {
    Text(String),
    Value {
        node: Node,
        spec: Option<(FormatSpec, String)>,
    },
    If {
        branches: Vec<(Node, Vec<Piece>)>,
        otherwise: Vec<Piece>,
    },
}

/// A parsed text template; it keeps its source text.
#[derive(Clone, Debug)]
pub struct Template {
    source: String,
    pieces: Vec<Piece>,
}

impl PartialEq for Template {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
    }
}

impl Template {
    /// Parses a template; expressions inside use the decimal point.
    ///
    /// # Errors
    /// The first syntax error, with its position in the template.
    pub fn parse(source: &str) -> Result<Self, ExprError> {
        let tokens = split(source)?;
        let mut pos = 0;
        let pieces = build(&tokens, &mut pos, false)?;
        if let Some(t) = tokens.get(pos) {
            return Err(ExprError::new(ErrorKind::UnbalancedIf, t.span));
        }
        Ok(Self {
            source: source.to_owned(),
            pieces,
        })
    }

    /// The template as written.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Fills in the placeholders.
    ///
    /// # Errors
    /// The first evaluation error, with its position in the template.
    pub fn render(&self, ctx: &dyn Context, opts: &EvalOptions) -> Result<String, ExprError> {
        let mut out = String::new();
        render_into(&self.pieces, ctx, opts, &mut out)?;
        Ok(out)
    }

    /// The variable paths used, in source order (with repeats).
    #[must_use]
    pub fn variables(&self) -> Vec<&[String]> {
        let mut out = Vec::new();
        collect(&self.pieces, &mut out);
        out
    }
}

fn collect<'a>(pieces: &'a [Piece], out: &mut Vec<&'a [String]>) {
    for p in pieces {
        match p {
            Piece::Text(_) => {}
            Piece::Value { node, .. } => node.variables(out),
            Piece::If {
                branches,
                otherwise,
            } => {
                for (cond, body) in branches {
                    cond.variables(out);
                    collect(body, out);
                }
                collect(otherwise, out);
            }
        }
    }
}

fn render_into(
    pieces: &[Piece],
    ctx: &dyn Context,
    opts: &EvalOptions,
    out: &mut String,
) -> Result<(), ExprError> {
    for p in pieces {
        match p {
            Piece::Text(t) => out.push_str(t),
            Piece::Value { node, spec } => {
                let value = eval(node, ctx, opts)?;
                match spec {
                    None => out.push_str(&value.display(opts.style)),
                    Some((spec, text)) => out.push_str(
                        &spec
                            .apply(&value, opts.style, text)
                            .map_err(|k| ExprError::new(k, node.span))?,
                    ),
                }
            }
            Piece::If {
                branches,
                otherwise,
            } => {
                let mut taken = false;
                for (cond, body) in branches {
                    if eval(cond, ctx, opts)?.is_truthy() {
                        render_into(body, ctx, opts, out)?;
                        taken = true;
                        break;
                    }
                }
                if !taken {
                    render_into(otherwise, ctx, opts, out)?;
                }
            }
        }
    }
    Ok(())
}

/// Lexical pieces of a template.
#[derive(Debug)]
enum Raw {
    Text(String),
    Value(Node, Option<(FormatSpec, String)>),
    If(Node),
    Elif(Node),
    Else,
    End,
}

#[derive(Debug)]
struct RawTok {
    raw: Raw,
    span: Span,
}

fn split(source: &str) -> Result<Vec<RawTok>, ExprError> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut i = 0;
    let bytes = source.as_bytes();
    while i < bytes.len() {
        match bytes[i] {
            b'{' if bytes.get(i + 1) == Some(&b'{') => {
                text.push('{');
                i += 2;
            }
            b'}' if bytes.get(i + 1) == Some(&b'}') => {
                text.push('}');
                i += 2;
            }
            b'}' => {
                return Err(ExprError::new(
                    ErrorKind::UnexpectedChar('}'),
                    Span::new(i, i + 1),
                ));
            }
            b'{' => {
                if !text.is_empty() {
                    out.push(RawTok {
                        raw: Raw::Text(std::mem::take(&mut text)),
                        span: Span::new(i, i),
                    });
                }
                let end = closing_brace(source, i + 1).ok_or_else(|| {
                    ExprError::new(ErrorKind::UnclosedPlaceholder, Span::new(i, source.len()))
                })?;
                let span = Span::new(i, end + 1);
                out.push(RawTok {
                    raw: placeholder(source, i + 1, end)?,
                    span,
                });
                i = end + 1;
            }
            _ => {
                let c = source[i..].chars().next().unwrap_or('\0');
                text.push(c);
                i += c.len_utf8();
            }
        }
    }
    if !text.is_empty() {
        out.push(RawTok {
            raw: Raw::Text(text),
            span: Span::new(source.len(), source.len()),
        });
    }
    Ok(out)
}

/// The index of the `}` that closes the placeholder starting at `start`, skipping quoted text.
fn closing_brace(source: &str, start: usize) -> Option<usize> {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (n, c) in source[start..].char_indices() {
        match quote {
            Some(q) => {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == q {
                    quote = None;
                }
            }
            None => match c {
                '\'' | '"' => quote = Some(c),
                '}' => return Some(start + n),
                '{' => return None,
                _ => {}
            },
        }
    }
    None
}

/// The first `:` outside quotes, parentheses and brackets.
fn spec_colon(text: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut depth = 0usize;
    for (n, c) in text.char_indices() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '\'' | '"' => quote = Some(c),
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            ':' if depth == 0 => return Some(n),
            _ => {}
        }
    }
    None
}

fn expr_at(source: &str, start: usize, end: usize) -> Result<Node, ExprError> {
    let mut node = parse(&source[start..end], DecimalStyle::Point)
        .map_err(|e| ExprError::new(e.kind, e.span.shift(start)))?;
    node.shift(start);
    Ok(node)
}

fn placeholder(source: &str, start: usize, end: usize) -> Result<Raw, ExprError> {
    let inner = &source[start..end];
    let trimmed = inner.trim();
    let lead = inner.len() - inner.trim_start().len();
    let keyword = |kw: &str| {
        trimmed
            .strip_prefix(kw)
            .filter(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
    };
    match trimmed {
        "else" => return Ok(Raw::Else),
        "end" => return Ok(Raw::End),
        _ => {}
    }
    if let Some(rest) = keyword("if") {
        let offset = start + lead + 2 + (rest.len() - rest.trim_start().len());
        return Ok(Raw::If(expr_at(
            source,
            offset,
            start + lead + trimmed.len(),
        )?));
    }
    if let Some(rest) = keyword("elif") {
        let offset = start + lead + 4 + (rest.len() - rest.trim_start().len());
        return Ok(Raw::Elif(expr_at(
            source,
            offset,
            start + lead + trimmed.len(),
        )?));
    }
    match spec_colon(inner) {
        Some(colon) => {
            let spec_text = inner[colon + 1..].trim().to_owned();
            let spec = FormatSpec::parse(&spec_text)
                .map_err(|k| ExprError::new(k, Span::new(start + colon + 1, end)))?;
            Ok(Raw::Value(
                expr_at(source, start, start + colon)?,
                Some((spec, spec_text)),
            ))
        }
        None => Ok(Raw::Value(expr_at(source, start, end)?, None)),
    }
}

/// Builds the piece tree; inside an `{if}` it stops at `{elif}`, `{else}` or `{end}`.
fn build(tokens: &[RawTok], pos: &mut usize, nested: bool) -> Result<Vec<Piece>, ExprError> {
    let mut out = Vec::new();
    while let Some(t) = tokens.get(*pos) {
        match &t.raw {
            Raw::Text(s) => out.push(Piece::Text(s.clone())),
            Raw::Value(node, spec) => out.push(Piece::Value {
                node: node.clone(),
                spec: spec.clone(),
            }),
            Raw::If(cond) => {
                let open = t.span;
                *pos += 1;
                let mut branches = vec![(cond.clone(), build(tokens, pos, true)?)];
                let mut otherwise = Vec::new();
                loop {
                    let Some(t) = tokens.get(*pos) else {
                        return Err(ExprError::new(ErrorKind::UnbalancedIf, open));
                    };
                    match &t.raw {
                        Raw::Elif(cond) => {
                            *pos += 1;
                            branches.push((cond.clone(), build(tokens, pos, true)?));
                        }
                        Raw::Else => {
                            *pos += 1;
                            otherwise = build(tokens, pos, true)?;
                        }
                        Raw::End => break,
                        _ => return Err(ExprError::new(ErrorKind::UnbalancedIf, t.span)),
                    }
                }
                out.push(Piece::If {
                    branches,
                    otherwise,
                });
            }
            Raw::Elif(_) | Raw::Else | Raw::End => {
                if nested {
                    return Ok(out);
                }
                return Err(ExprError::new(ErrorKind::UnbalancedIf, t.span));
            }
        }
        *pos += 1;
    }
    Ok(out)
}

impl fmt::Display for Template {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.source)
    }
}

impl Serialize for Template {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.source)
    }
}

impl<'de> Deserialize<'de> for Template {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = Cow::<'de, str>::deserialize(deserializer)?;
        Self::parse(&text).map_err(|e| serde::de::Error::custom(format!("template {text:?}: {e}")))
    }
}

impl JsonSchema for Template {
    fn schema_name() -> Cow<'static, str> {
        "Template".into()
    }

    fn schema_id() -> Cow<'static, str> {
        "spork_expr::Template".into()
    }

    fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "description": "Text with placeholders: {expr}, {expr:format}, {if cond}…{elif cond}…{else}…{end}; {{ and }} for braces."
        })
    }
}

/// Parses and renders with default options.
#[cfg(test)]
fn render(source: &str, ctx: &dyn Context) -> Result<String, ExprError> {
    Template::parse(source)?.render(ctx, &EvalOptions::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eval::MapContext;
    use crate::value::{DateTime, Value};
    use spork_geom::Length;

    fn ctx() -> MapContext {
        let mut c = MapContext::new();
        c.set("sheet.index", Value::Number(3.0))
            .set("sheet.count", Value::Number(12.0))
            .set("sheet.w", Value::Length(Length::mm(720.0)))
            .set("job.name", Value::Str("Katalog Frühjahr".into()))
            .set("data.Zeile2", Value::Str(String::new()))
            .set("data.Nr", Value::Str("42".into()))
            .set(
                "date",
                Value::DateTime(DateTime::from_unix(1_796_657_405, 60)),
            );
        c
    }

    #[test]
    fn placeholders_and_formats() {
        let c = ctx();
        assert_eq!(
            render("Bogen {sheet.index:02} von {sheet.count}", &c).unwrap(),
            "Bogen 03 von 12"
        );
        assert_eq!(render("{date:%Y-%m-%d}", &c).unwrap(), "2026-12-07");
        assert_eq!(render("{data.Nr:06}", &c).unwrap(), "000042");
        assert_eq!(
            render("{sheet.w:cm} cm, {sheet.w}", &c).unwrap(),
            "72 cm, 720 mm"
        );
        assert_eq!(
            render("{left(job.name, 7)}|{upper(substr(job.name, 8))}", &c).unwrap(),
            "Katalog|FRÜHJAHR"
        );
        assert_eq!(render("{{literal}} {'a:b'}", &c).unwrap(), "{literal} a:b");
    }

    #[test]
    fn conditions() {
        let c = ctx();
        let address = "Name{if data.Zeile2}\n{data.Zeile2}{end}\nOrt";
        assert_eq!(render(address, &c).unwrap(), "Name\nOrt");
        let t = "{if sheet.index == 1}erster{elif sheet.index == sheet.count}letzter{else}Bogen {sheet.index}{end}";
        assert_eq!(render(t, &c).unwrap(), "Bogen 3");
        assert_eq!(
            render("{if true}{if false}x{else}y{end}{end}", &c).unwrap(),
            "y"
        );
    }

    #[test]
    fn oversized_formats_are_errors_not_crashes() {
        for text in ["{1:18446744073709551615}", "{1:1000000000}", "{1:.1000}"] {
            let result = Template::parse(text)
                .and_then(|t| t.render(&MapContext::new(), &EvalOptions::default()));
            assert!(
                matches!(&result, Err(e) if matches!(e.kind, ErrorKind::BadFormat(_))),
                "{text}: {result:?}"
            );
        }
    }

    #[test]
    fn errors_point_into_the_template() {
        let e = Template::parse("Bogen {sheet.index +}").unwrap_err();
        assert_eq!(e.kind, ErrorKind::UnexpectedEnd);
        assert_eq!(e.span.start, 20);
        assert_eq!(
            Template::parse("{if a}x").unwrap_err().kind,
            ErrorKind::UnbalancedIf
        );
        assert_eq!(
            Template::parse("x{end}").unwrap_err().kind,
            ErrorKind::UnbalancedIf
        );
        assert_eq!(
            Template::parse("{a").unwrap_err().kind,
            ErrorKind::UnclosedPlaceholder
        );
        assert!(matches!(
            Template::parse("{a:zz}").unwrap_err().kind,
            ErrorKind::BadFormat(_)
        ));
        let e = render("{nope}", &ctx()).unwrap_err();
        assert_eq!(e.kind, ErrorKind::UnknownVariable("nope".into()));
        assert_eq!(e.span, Span::new(1, 5));
    }

    #[test]
    fn variables_and_serde() {
        let t = Template::parse("{a.b} {if c}{d}{end}").unwrap();
        let names: Vec<String> = t.variables().iter().map(|p| p.join(".")).collect();
        assert_eq!(names, ["a.b", "c", "d"]);
        let json = serde_json::to_string(&t).unwrap();
        assert_eq!(json, r#""{a.b} {if c}{d}{end}""#);
        assert!(serde_json::from_str::<Template>(r#""{if""#).is_err());
    }
}
