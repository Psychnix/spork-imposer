// SPDX-License-Identifier: GPL-3.0-or-later

//! Syntax tree and its canonical text form.

use std::fmt::{self, Write as _};

use spork_geom::Length;

use crate::error::Span;
use crate::lexer::{is_ident_continue, is_ident_start};

/// A node of the syntax tree with its place in the source.
#[derive(Clone, Debug)]
pub struct Node {
    /// What the node is.
    pub expr: Expr,
    /// Where it stands in the source.
    pub span: Span,
}

/// Spans do not take part in comparisons: two trees are equal if they mean the same.
impl PartialEq for Node {
    fn eq(&self, other: &Self) -> bool {
        self.expr == other.expr
    }
}

/// The kinds of expressions.
#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    /// A number without unit (never negative; minus is an operator).
    Number(f64),
    /// A length literal (never negative).
    Length(Length),
    /// A string literal.
    Str(String),
    /// `true` or `false`.
    Bool(bool),
    /// A variable path such as `sheet.index` or `data["Feld 1"]`.
    Var(Vec<String>),
    /// A prefix operator.
    Unary(UnaryOp, Box<Node>),
    /// An infix operator.
    Binary(BinaryOp, Box<Node>, Box<Node>),
    /// A function call.
    Call(String, Vec<Node>),
}

/// Prefix operators.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOp {
    /// `-x`
    Neg,
    /// `!x`, `not x`
    Not,
}

/// Infix operators.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOp {
    /// `||`, `or`
    Or,
    /// `&&`, `and`
    And,
    /// `==`
    Eq,
    /// `!=`
    Ne,
    /// `<`
    Lt,
    /// `<=`
    Le,
    /// `>`
    Gt,
    /// `>=`
    Ge,
    /// `+`
    Add,
    /// `-`
    Sub,
    /// `*`
    Mul,
    /// `/`
    Div,
    /// `%`
    Rem,
}

impl BinaryOp {
    /// Binding power; higher binds tighter. All operators associate to the left.
    pub(crate) fn precedence(self) -> u8 {
        match self {
            Self::Or => 1,
            Self::And => 2,
            Self::Eq | Self::Ne => 3,
            Self::Lt | Self::Le | Self::Gt | Self::Ge => 4,
            Self::Add | Self::Sub => 5,
            Self::Mul | Self::Div | Self::Rem => 6,
        }
    }

    fn symbol(self) -> &'static str {
        match self {
            Self::Or => "||",
            Self::And => "&&",
            Self::Eq => "==",
            Self::Ne => "!=",
            Self::Lt => "<",
            Self::Le => "<=",
            Self::Gt => ">",
            Self::Ge => ">=",
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "*",
            Self::Div => "/",
            Self::Rem => "%",
        }
    }
}

/// Precedence of prefix operators and everything tighter (literals, calls, paths).
pub(crate) const PREFIX_PRECEDENCE: u8 = 7;

impl Node {
    fn precedence(&self) -> u8 {
        match &self.expr {
            Expr::Binary(op, ..) => op.precedence(),
            Expr::Unary(..) => PREFIX_PRECEDENCE,
            _ => PREFIX_PRECEDENCE + 1,
        }
    }

    /// Moves every span by `offset` bytes (for expressions embedded in templates).
    pub(crate) fn shift(&mut self, offset: usize) {
        self.span = self.span.shift(offset);
        match &mut self.expr {
            Expr::Unary(_, a) => a.shift(offset),
            Expr::Binary(_, a, b) => {
                a.shift(offset);
                b.shift(offset);
            }
            Expr::Call(_, args) => {
                for a in args {
                    a.shift(offset);
                }
            }
            Expr::Number(_) | Expr::Length(_) | Expr::Str(_) | Expr::Bool(_) | Expr::Var(_) => {}
        }
    }

    /// Collects the variable paths in source order (with repeats).
    pub fn variables<'a>(&'a self, out: &mut Vec<&'a [String]>) {
        match &self.expr {
            Expr::Var(path) => out.push(path),
            Expr::Unary(_, a) => a.variables(out),
            Expr::Binary(_, a, b) => {
                a.variables(out);
                b.variables(out);
            }
            Expr::Call(_, args) => {
                for a in args {
                    a.variables(out);
                }
            }
            Expr::Number(_) | Expr::Length(_) | Expr::Str(_) | Expr::Bool(_) => {}
        }
    }
}

/// The canonical form: decimal point, `,` between arguments, `&&`/`||`/`!`, single quotes,
/// parentheses only where needed.
impl fmt::Display for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.expr {
            Expr::Number(n) => write!(f, "{n}"),
            Expr::Length(l) => write!(f, "{l}"),
            Expr::Str(s) => write_string(f, s),
            Expr::Bool(b) => write!(f, "{b}"),
            Expr::Var(path) => write_path(f, path),
            Expr::Unary(op, a) => {
                f.write_str(match op {
                    UnaryOp::Neg => "-",
                    UnaryOp::Not => "!",
                })?;
                if a.precedence() < PREFIX_PRECEDENCE {
                    write!(f, "({a})")
                } else {
                    write!(f, "{a}")
                }
            }
            Expr::Binary(op, a, b) => {
                let p = op.precedence();
                if a.precedence() < p {
                    write!(f, "({a})")?;
                } else {
                    write!(f, "{a}")?;
                }
                write!(f, " {} ", op.symbol())?;
                if b.precedence() <= p {
                    write!(f, "({b})")
                } else {
                    write!(f, "{b}")
                }
            }
            Expr::Call(name, args) => {
                write!(f, "{name}(")?;
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{a}")?;
                }
                f.write_char(')')
            }
        }
    }
}

fn write_string(f: &mut fmt::Formatter<'_>, s: &str) -> fmt::Result {
    f.write_char('\'')?;
    for c in s.chars() {
        match c {
            '\'' => f.write_str("\\'")?,
            '\\' => f.write_str("\\\\")?,
            '\n' => f.write_str("\\n")?,
            c => f.write_char(c)?,
        }
    }
    f.write_char('\'')
}

/// Whether `word` can be written as a bare identifier.
pub(crate) fn is_plain_ident(word: &str) -> bool {
    let mut chars = word.chars();
    chars.next().is_some_and(is_ident_start)
        && chars.all(is_ident_continue)
        && !matches!(word, "true" | "false" | "and" | "or" | "not")
}

fn write_path(f: &mut fmt::Formatter<'_>, path: &[String]) -> fmt::Result {
    for (i, segment) in path.iter().enumerate() {
        if is_plain_ident(segment) {
            if i > 0 {
                f.write_char('.')?;
            }
            f.write_str(segment)?;
        } else {
            f.write_char('[')?;
            write_string(f, segment)?;
            f.write_char(']')?;
        }
    }
    Ok(())
}
