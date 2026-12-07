// SPDX-License-Identifier: GPL-3.0-or-later

//! Evaluation of expressions.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use spork_geom::{DecimalStyle, EPS, Length, Unit, formats};

use crate::ast::{BinaryOp, Expr, Node, UnaryOp};
use crate::error::{ErrorKind, ExprError, Span};
use crate::value::Value;

/// Supplies the values of variables.
pub trait Context {
    /// The value at `path` (e.g. `["sheet", "index"]`), or `None` if there is none.
    fn lookup(&self, path: &[String]) -> Option<Value>;
}

/// Variables from a map of dotted paths (`"sheet.index"`), in sorted order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapContext {
    values: BTreeMap<String, Value>,
}

impl MapContext {
    /// An empty context.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets `path` (dotted, e.g. `"data.Name"`) to `value`.
    pub fn set(&mut self, path: &str, value: Value) -> &mut Self {
        self.values.insert(path.to_owned(), value);
        self
    }
}

impl Context for MapContext {
    fn lookup(&self, path: &[String]) -> Option<Value> {
        self.values.get(&path.join(".")).cloned()
    }
}

/// The standard formats as variables: `a4.w`, `A4.h`, `sra3.w` (format names ignore case).
#[derive(Clone, Copy, Debug, Default)]
pub struct FormatContext;

impl Context for FormatContext {
    fn lookup(&self, path: &[String]) -> Option<Value> {
        let [name, dim] = path else { return None };
        let format = formats::catalog().get(name)?;
        match dim.as_str() {
            "w" | "width" => Some(Value::Length(format.width)),
            "h" | "height" => Some(Value::Length(format.height)),
            _ => None,
        }
    }
}

/// Asks `first`, then `second`.
#[derive(Clone, Copy)]
pub struct Chain<'a>(pub &'a dyn Context, pub &'a dyn Context);

impl std::fmt::Debug for Chain<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Chain(..)")
    }
}

impl Context for Chain<'_> {
    fn lookup(&self, path: &[String]) -> Option<Value> {
        self.0.lookup(path).or_else(|| self.1.lookup(path))
    }
}

/// Settings for one evaluation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EvalOptions {
    /// Unit of bare numbers next to lengths (`210mm + 6` in a millimetre field). Without it,
    /// mixing numbers and lengths in sums and comparisons is an error.
    pub default_unit: Option<Unit>,
    /// Decimal separator when numbers become text (`'Nr. ' + n`, `str(x)`).
    pub style: DecimalStyle,
}

pub(crate) fn eval(node: &Node, ctx: &dyn Context, opts: &EvalOptions) -> Result<Value, ExprError> {
    let err = |kind: ErrorKind| ExprError::new(kind, node.span);
    match &node.expr {
        Expr::Number(n) => Ok(Value::Number(*n)),
        Expr::Length(l) => Ok(Value::Length(*l)),
        Expr::Str(s) => Ok(Value::Str(s.clone())),
        Expr::Bool(b) => Ok(Value::Bool(*b)),
        Expr::Var(path) => ctx
            .lookup(path)
            .ok_or_else(|| err(ErrorKind::UnknownVariable(path.join(".")))),
        Expr::Unary(op, a) => {
            let v = eval(a, ctx, opts)?;
            match (op, v) {
                (UnaryOp::Not, v) => Ok(Value::Bool(!v.is_truthy())),
                (UnaryOp::Neg, Value::Number(n)) => Ok(Value::Number(-n)),
                (UnaryOp::Neg, Value::Length(l)) => Ok(Value::Length(scaled(l, -1.0))),
                (UnaryOp::Neg, v) => match v.as_number() {
                    Some(n) => Ok(Value::Number(-n)),
                    None => Err(err(ErrorKind::TypeMismatch(format!("-{}", v.type_name())))),
                },
            }
        }
        Expr::Binary(BinaryOp::And, a, b) => {
            let left = eval(a, ctx, opts)?.is_truthy();
            Ok(Value::Bool(left && eval(b, ctx, opts)?.is_truthy()))
        }
        Expr::Binary(BinaryOp::Or, a, b) => {
            let left = eval(a, ctx, opts)?.is_truthy();
            Ok(Value::Bool(left || eval(b, ctx, opts)?.is_truthy()))
        }
        Expr::Binary(op, a, b) => {
            let left = eval(a, ctx, opts)?;
            let right = eval(b, ctx, opts)?;
            binary(*op, left, right, opts).map_err(err)
        }
        Expr::Call(name, args) => call(name, args, node.span, ctx, opts),
    }
}

fn scaled(l: Length, factor: f64) -> Length {
    Length::new(l.value() * factor, l.unit()).unwrap_or(Length::ZERO)
}

/// `right` in the unit of `left`, rounded like a conversion when the units differ.
fn same_unit(left: Length, right: Length) -> f64 {
    if left.unit() == right.unit() {
        right.value()
    } else {
        left.unit().from_pt(right.to_pt())
    }
}

fn length_result(value: f64, unit: Unit, mixed: bool) -> Result<Value, ErrorKind> {
    let value = if mixed {
        Length::from_pt_in(unit.to_pt(value), unit).value()
    } else {
        value
    };
    Length::new(value, unit)
        .map(Value::Length)
        .map_err(|_| ErrorKind::TypeMismatch("length is not finite".to_owned()))
}

fn finite(n: f64) -> Result<Value, ErrorKind> {
    if n.is_finite() {
        Ok(Value::Number(n))
    } else {
        Err(ErrorKind::TypeMismatch("number is not finite".to_owned()))
    }
}

/// Turns a bare number into a length of the default unit when the other side is a length.
fn align(left: Value, right: Value, opts: &EvalOptions) -> (Value, Value) {
    let unit_for = |n: f64| opts.default_unit.and_then(|u| Length::new(n, u).ok());
    match (left, right) {
        (Value::Length(l), r) if !matches!(r, Value::Length(_)) => {
            match r.as_number().and_then(unit_for) {
                Some(len) => (Value::Length(l), Value::Length(len)),
                None => (Value::Length(l), r),
            }
        }
        (l, Value::Length(r)) if !matches!(l, Value::Length(_)) => {
            match l.as_number().and_then(unit_for) {
                Some(len) => (Value::Length(len), Value::Length(r)),
                None => (l, Value::Length(r)),
            }
        }
        pair => pair,
    }
}

fn binary(op: BinaryOp, left: Value, right: Value, opts: &EvalOptions) -> Result<Value, ErrorKind> {
    use BinaryOp as B;
    let mismatch = |l: &Value, r: &Value| {
        ErrorKind::TypeMismatch(format!("{} {op:?} {}", l.type_name(), r.type_name()))
    };
    match op {
        B::Add if matches!(left, Value::Str(_)) || matches!(right, Value::Str(_)) => {
            // Text joins, except a number plus a numeric data field, which adds.
            let both_text = matches!((&left, &right), (Value::Str(_), Value::Str(_)));
            if !both_text && let (Some(a), Some(b)) = (left.as_number(), right.as_number()) {
                return finite(a + b);
            }
            Ok(Value::Str(
                left.display(opts.style) + &right.display(opts.style),
            ))
        }
        B::Add | B::Sub | B::Rem => {
            let (left, right) = align(left, right, opts);
            match (&left, &right) {
                (Value::Length(a), Value::Length(b)) => {
                    let mixed = a.unit() != b.unit();
                    let b = same_unit(*a, *b);
                    let v = match op {
                        B::Add => a.value() + b,
                        B::Sub => a.value() - b,
                        _ if b == 0.0 => return Err(ErrorKind::DivisionByZero),
                        _ => a.value() % b,
                    };
                    length_result(v, a.unit(), mixed)
                }
                (Value::Length(a), _) if op == B::Rem => match right.as_number() {
                    Some(0.0) => Err(ErrorKind::DivisionByZero),
                    Some(b) => length_result(a.value() % b, a.unit(), false),
                    None => Err(mismatch(&left, &right)),
                },
                _ => match (left.as_number(), right.as_number()) {
                    (Some(a), Some(b)) => match op {
                        B::Add => finite(a + b),
                        B::Sub => finite(a - b),
                        _ if b == 0.0 => Err(ErrorKind::DivisionByZero),
                        _ => finite(a % b),
                    },
                    _ => Err(mismatch(&left, &right)),
                },
            }
        }
        B::Mul => match (&left, &right) {
            (Value::Length(l), other) | (other, Value::Length(l))
                if !matches!(other, Value::Length(_)) =>
            {
                match other.as_number() {
                    Some(n) => length_result(l.value() * n, l.unit(), false),
                    None => Err(mismatch(&left, &right)),
                }
            }
            _ => match (left.as_number(), right.as_number()) {
                (Some(a), Some(b)) => finite(a * b),
                _ => Err(mismatch(&left, &right)),
            },
        },
        B::Div => match (&left, &right) {
            (Value::Length(a), Value::Length(b)) => {
                let b = b.to_pt();
                if b == 0.0 {
                    return Err(ErrorKind::DivisionByZero);
                }
                finite(a.to_pt() / b)
            }
            (Value::Length(a), other) => match other.as_number() {
                Some(0.0) => Err(ErrorKind::DivisionByZero),
                Some(n) => length_result(a.value() / n, a.unit(), false),
                None => Err(mismatch(&left, &right)),
            },
            _ => match (left.as_number(), right.as_number()) {
                (Some(_), Some(0.0)) => Err(ErrorKind::DivisionByZero),
                (Some(a), Some(b)) => finite(a / b),
                _ => Err(mismatch(&left, &right)),
            },
        },
        B::Eq | B::Ne | B::Lt | B::Le | B::Gt | B::Ge => {
            let (left, right) = align(left, right, opts);
            let ordering = compare(&left, &right);
            let text_involved = matches!(left, Value::Str(_)) || matches!(right, Value::Str(_));
            let result = match (op, ordering) {
                // Text compared with something else is simply unequal.
                (B::Eq, None) if text_involved => false,
                (B::Ne, None) if text_involved => true,
                (_, None) => return Err(mismatch(&left, &right)),
                (B::Eq, Some(o)) => o == Ordering::Equal,
                (B::Ne, Some(o)) => o != Ordering::Equal,
                (B::Lt, Some(o)) => o == Ordering::Less,
                (B::Le, Some(o)) => o != Ordering::Greater,
                (B::Gt, Some(o)) => o == Ordering::Greater,
                (_, Some(o)) => o != Ordering::Less,
            };
            Ok(Value::Bool(result))
        }
        B::And | B::Or => unreachable!("short-circuit operators are handled in eval"),
    }
}

/// Orders two values of comparable kinds; lengths compare in points within [`EPS`].
fn compare(left: &Value, right: &Value) -> Option<Ordering> {
    match (left, right) {
        (Value::Length(a), Value::Length(b)) => {
            let (a, b) = (a.to_pt(), b.to_pt());
            if (a - b).abs() <= EPS {
                Some(Ordering::Equal)
            } else {
                a.partial_cmp(&b)
            }
        }
        (Value::Str(a), Value::Str(b)) => Some(a.cmp(b)),
        (Value::Bool(a), Value::Bool(b)) => Some(a.cmp(b)),
        (Value::DateTime(a), Value::DateTime(b)) => Some(a.cmp(b)),
        (a, b) => a.as_number()?.partial_cmp(&b.as_number()?),
    }
}

fn call(
    name: &str,
    args: &[Node],
    span: Span,
    ctx: &dyn Context,
    opts: &EvalOptions,
) -> Result<Value, ExprError> {
    let err = |kind: ErrorKind| ExprError::new(kind, span);
    let arity = |min: usize, max: usize| {
        if (min..=max).contains(&args.len()) {
            Ok(())
        } else {
            let expected = if min == max {
                min.to_string()
            } else if max == usize::MAX {
                format!("{min}+")
            } else {
                format!("{min}–{max}")
            };
            Err(err(ErrorKind::WrongArgumentCount {
                function: name.to_owned(),
                expected,
            }))
        }
    };
    // `if` evaluates only the branch it takes.
    if name == "if" {
        arity(3, 3)?;
        let branch = if eval(&args[0], ctx, opts)?.is_truthy() {
            &args[1]
        } else {
            &args[2]
        };
        return eval(branch, ctx, opts);
    }
    let values = args
        .iter()
        .map(|a| eval(a, ctx, opts))
        .collect::<Result<Vec<_>, _>>()?;
    let text = |i: usize| -> String {
        match &values[i] {
            Value::Str(s) => s.clone(),
            other => other.display(opts.style),
        }
    };
    let count = |i: usize| -> Result<usize, ExprError> {
        match values[i].as_number() {
            Some(n) if n >= 0.0 && n.fract() == 0.0 => {
                // Whole and not negative; values beyond usize saturate.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                Ok(n as usize)
            }
            _ => Err(ExprError::new(
                ErrorKind::TypeMismatch(format!("{name} needs a whole number")),
                args[i].span,
            )),
        }
    };
    let number_op = |f: fn(f64) -> f64| -> Result<Value, ExprError> {
        match &values[0] {
            Value::Length(l) => length_result(f(l.value()), l.unit(), false).map_err(err),
            v => match v.as_number() {
                Some(n) => finite(f(n)).map_err(err),
                None => Err(err(ErrorKind::TypeMismatch(format!(
                    "{name}({})",
                    v.type_name()
                )))),
            },
        }
    };
    match name {
        "min" | "max" => {
            arity(1, usize::MAX)?;
            let mut best = values[0].clone();
            for v in &values[1..] {
                let (b, v2) = align(best.clone(), v.clone(), opts);
                let o = compare(&v2, &b).ok_or_else(|| {
                    err(ErrorKind::TypeMismatch(format!(
                        "{name}({}, {})",
                        b.type_name(),
                        v2.type_name()
                    )))
                })?;
                if (name == "min" && o == Ordering::Less)
                    || (name == "max" && o == Ordering::Greater)
                {
                    best = v2;
                } else {
                    best = b;
                }
            }
            Ok(best)
        }
        "abs" => {
            arity(1, 1)?;
            number_op(f64::abs)
        }
        "floor" => {
            arity(1, 1)?;
            number_op(f64::floor)
        }
        "ceil" => {
            arity(1, 1)?;
            number_op(f64::ceil)
        }
        "round" => {
            arity(1, 2)?;
            if values.len() == 1 {
                return number_op(f64::round);
            }
            let digits = count(1)?.min(15);
            // At most 15, so the cast is exact.
            #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
            let scale = 10f64.powi(digits as i32);
            match &values[0] {
                Value::Length(l) => {
                    length_result((l.value() * scale).round() / scale, l.unit(), false).map_err(err)
                }
                v => match v.as_number() {
                    Some(n) => finite((n * scale).round() / scale).map_err(err),
                    None => Err(err(ErrorKind::TypeMismatch(format!(
                        "round({})",
                        v.type_name()
                    )))),
                },
            }
        }
        "len" => {
            arity(1, 1)?;
            // Character counts are far below 2^53.
            #[allow(clippy::cast_precision_loss)]
            Ok(Value::Number(text(0).chars().count() as f64))
        }
        "upper" => {
            arity(1, 1)?;
            Ok(Value::Str(text(0).to_uppercase()))
        }
        "lower" => {
            arity(1, 1)?;
            Ok(Value::Str(text(0).to_lowercase()))
        }
        "trim" => {
            arity(1, 1)?;
            Ok(Value::Str(text(0).trim().to_owned()))
        }
        "str" => {
            arity(1, 1)?;
            Ok(Value::Str(text(0)))
        }
        "left" => {
            arity(2, 2)?;
            Ok(Value::Str(text(0).chars().take(count(1)?).collect()))
        }
        "right" => {
            arity(2, 2)?;
            let s = text(0);
            let n = s.chars().count();
            Ok(Value::Str(
                s.chars().skip(n.saturating_sub(count(1)?)).collect(),
            ))
        }
        "substr" => {
            arity(2, 3)?;
            let start = count(1)?;
            let take = if values.len() == 3 {
                count(2)?
            } else {
                usize::MAX
            };
            Ok(Value::Str(text(0).chars().skip(start).take(take).collect()))
        }
        "replace" => {
            arity(3, 3)?;
            let from = text(1);
            if from.is_empty() {
                return Ok(Value::Str(text(0)));
            }
            Ok(Value::Str(text(0).replace(&from, &text(2))))
        }
        _ => Err(err(ErrorKind::UnknownFunction(name.to_owned()))),
    }
}
