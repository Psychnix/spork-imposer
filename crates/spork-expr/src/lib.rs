// SPDX-License-Identifier: GPL-3.0-or-later

//! Small expression language for unit arithmetic, mark conditions and templates (plan 4.2,
//! 5.13, 5.17), and page range expressions (B02).
//!
//! - Expressions: numbers, lengths (`3mm`, `1/2in`), text in quotes, `true`/`false`,
//!   variables (`sheet.index`, `data["Feld 1"]`), `+ - * / %`, comparisons, `&&`/`and`,
//!   `||`/`or`, `!`/`not`, functions (`min`, `max`, `abs`, `round`, `floor`, `ceil`, `len`,
//!   `upper`, `lower`, `trim`, `str`, `left`, `right`, `substr`, `replace`, `if`).
//! - Templates: text with `{expr}`, `{expr:format}` and `{if …}…{elif …}…{else}…{end}`.
//! - Page ranges: `1-8, 13`, `gerade`, `(n-1)-n`, `1-n:4`.
//!
//! Stored expressions use the decimal point and `,` between arguments. User input may use the
//! decimal comma; then `;` separates arguments. Evaluation is deterministic: no clock, no
//! randomness, ordered maps only (ADR-0016).

mod ast;
mod error;
mod eval;
mod lexer;
mod parser;
mod range;
mod template;
mod value;

use std::borrow::Cow;
use std::fmt;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use spork_geom::{DecimalStyle, Length, Unit};

pub use ast::{BinaryOp, Expr, Node, UnaryOp};
pub use error::{ErrorKind, ExprError, Span};
pub use eval::{Chain, Context, EvalOptions, FormatContext, MapContext};
pub use range::{PageNum, PageRange, RangeItem};
pub use template::Template;
pub use value::{DateTime, FormatSpec, Value};

/// A parsed expression; it keeps its source text.
#[derive(Clone, Debug)]
pub struct Expression {
    source: String,
    node: Node,
}

/// Two expressions are equal if their source texts are.
impl PartialEq for Expression {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
    }
}

impl Expression {
    /// Parses a stored expression (decimal point, `,` between arguments).
    ///
    /// # Errors
    /// The first syntax error with its position.
    pub fn parse(source: &str) -> Result<Self, ExprError> {
        Self::parse_with(source, DecimalStyle::Point)
    }

    /// Parses user input with the decimal separator of `style`; a leading `=` is allowed
    /// (`=a4.w/2`).
    ///
    /// # Errors
    /// The first syntax error with its position in `source`.
    pub fn parse_with(source: &str, style: DecimalStyle) -> Result<Self, ExprError> {
        let trimmed = source.trim_start();
        let offset = source.len() - trimmed.len();
        let (body, offset) = match trimmed.strip_prefix('=') {
            Some(rest) => (rest, offset + 1),
            None => (trimmed, offset),
        };
        let mut node =
            parser::parse(body, style).map_err(|e| ExprError::new(e.kind, e.span.shift(offset)))?;
        node.shift(offset);
        let expr = Self {
            source: source.to_owned(),
            node,
        };
        if style == DecimalStyle::Point || Self::parse(source).is_ok_and(|p| p.node == expr.node) {
            return Ok(expr);
        }
        // Decimal-comma input that reads differently in stored syntax (`3,5mm`, `max(3; 4)`)
        // keeps the canonical text, so that saving and loading give the same expression.
        Self::parse(&expr.canonical())
    }

    /// The stored text: as written, except for decimal-comma input that reads differently
    /// in stored syntax, which is kept in canonical form.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The syntax tree.
    #[must_use]
    pub fn node(&self) -> &Node {
        &self.node
    }

    /// The canonical text: decimal point, `,` between arguments, minimal parentheses.
    #[must_use]
    pub fn canonical(&self) -> String {
        self.node.to_string()
    }

    /// Evaluates the expression.
    ///
    /// # Errors
    /// The first evaluation error with its position.
    pub fn eval(&self, ctx: &dyn Context, opts: &EvalOptions) -> Result<Value, ExprError> {
        eval::eval(&self.node, ctx, opts)
    }

    /// The variable paths used, in source order (with repeats).
    #[must_use]
    pub fn variables(&self) -> Vec<&[String]> {
        let mut out = Vec::new();
        self.node.variables(&mut out);
        out
    }
}

impl fmt::Display for Expression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.source)
    }
}

impl Serialize for Expression {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.source)
    }
}

impl<'de> Deserialize<'de> for Expression {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = Cow::<'de, str>::deserialize(deserializer)?;
        Self::parse(&text)
            .map_err(|e| serde::de::Error::custom(format!("expression {text:?}: {e}")))
    }
}

impl JsonSchema for Expression {
    fn schema_name() -> Cow<'static, str> {
        "Expression".into()
    }

    fn schema_id() -> Cow<'static, str> {
        "spork_expr::Expression".into()
    }

    fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "description": "Expression, e.g. \"work_style == 'work_and_turn' && sheet.index == 1\" or \"3mm * signature.index\".",
        })
    }
}

/// Evaluates the input of a length field: `210mm + 2*3mm`, `1/2in`, `=a4.w/2`, `3,5`.
///
/// Bare numbers take `default_unit`. Standard formats are available as `a4.w`, `sra3.h` …
/// after the variables of `ctx`. The result is rounded to six decimal places in its unit.
///
/// # Errors
/// Syntax and evaluation errors, or [`ErrorKind::TypeMismatch`] if the result is no length.
pub fn eval_length(
    input: &str,
    style: DecimalStyle,
    default_unit: Unit,
    ctx: &dyn Context,
) -> Result<Length, ExprError> {
    let expr = Expression::parse_with(input, style)?;
    let chain = Chain(ctx, &FormatContext);
    let opts = EvalOptions {
        default_unit: Some(default_unit),
        style,
    };
    let whole = Span::new(0, input.len());
    let length = match expr.eval(&chain, &opts)? {
        Value::Length(l) => l,
        Value::Number(n) => {
            Length::new(n, default_unit).map_err(|_| ExprError::new(ErrorKind::BadNumber, whole))?
        }
        other => {
            return Err(ExprError::new(
                ErrorKind::TypeMismatch(format!("{} is no length", other.type_name())),
                whole,
            ));
        }
    };
    Ok(Length::from_pt_in(length.to_pt(), length.unit()))
}
