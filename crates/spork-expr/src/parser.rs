// SPDX-License-Identifier: GPL-3.0-or-later

//! Pratt parser.

use spork_geom::DecimalStyle;

use crate::ast::{BinaryOp, Expr, Node, PREFIX_PRECEDENCE, UnaryOp};
use crate::error::{ErrorKind, ExprError, Span};
use crate::lexer::{Tok, Token, lex};

/// Parses a whole expression.
pub(crate) fn parse(source: &str, style: DecimalStyle) -> Result<Node, ExprError> {
    let tokens = lex(source, style)?;
    let mut parser = Parser { tokens, pos: 0 };
    let node = parser.expression(0)?;
    parser.expect_end()?;
    Ok(node)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.pos.min(self.tokens.len() - 1)]
    }

    fn next(&mut self) -> Token {
        let t = self.peek().clone();
        if self.pos < self.tokens.len() - 1 {
            self.pos += 1;
        }
        t
    }

    fn expect_end(&self) -> Result<(), ExprError> {
        let t = self.peek();
        if t.kind == Tok::Eof {
            Ok(())
        } else {
            Err(unexpected(t))
        }
    }

    fn expect(&mut self, kind: &Tok) -> Result<Token, ExprError> {
        let t = self.next();
        if &t.kind == kind {
            Ok(t)
        } else {
            Err(unexpected(&t))
        }
    }

    fn expression(&mut self, min_precedence: u8) -> Result<Node, ExprError> {
        let mut left = self.prefix()?;
        while let Some(op) = binary_op(&self.peek().kind) {
            let p = op.precedence();
            if p <= min_precedence {
                break;
            }
            self.next();
            let right = self.expression(p)?;
            let span = left.span.join(right.span);
            left = Node {
                expr: Expr::Binary(op, Box::new(left), Box::new(right)),
                span,
            };
        }
        Ok(left)
    }

    fn prefix(&mut self) -> Result<Node, ExprError> {
        let t = self.next();
        let node = match t.kind {
            Tok::Number(n) => leaf(Expr::Number(n), t.span),
            Tok::Length(l) => leaf(Expr::Length(l), t.span),
            Tok::Str(s) => leaf(Expr::Str(s), t.span),
            Tok::True => leaf(Expr::Bool(true), t.span),
            Tok::False => leaf(Expr::Bool(false), t.span),
            Tok::Minus | Tok::Bang => {
                let op = if t.kind == Tok::Minus {
                    UnaryOp::Neg
                } else {
                    UnaryOp::Not
                };
                let operand = self.expression(PREFIX_PRECEDENCE - 1)?;
                let span = t.span.join(operand.span);
                Node {
                    expr: Expr::Unary(op, Box::new(operand)),
                    span,
                }
            }
            Tok::LParen => {
                let inner = self.expression(0)?;
                let close = self.expect(&Tok::RParen)?;
                Node {
                    expr: inner.expr,
                    span: t.span.join(close.span),
                }
            }
            Tok::Ident(name) => self.ident(name, t.span)?,
            Tok::Eof => return Err(ExprError::new(ErrorKind::UnexpectedEnd, t.span)),
            _ => return Err(unexpected(&t)),
        };
        Ok(node)
    }

    /// A function call or a variable path.
    fn ident(&mut self, name: String, span: Span) -> Result<Node, ExprError> {
        if self.peek().kind == Tok::LParen {
            self.next();
            let mut args = Vec::new();
            if self.peek().kind != Tok::RParen {
                loop {
                    args.push(self.expression(0)?);
                    if self.peek().kind == Tok::Sep {
                        self.next();
                    } else {
                        break;
                    }
                }
            }
            let close = self.expect(&Tok::RParen)?;
            return Ok(Node {
                expr: Expr::Call(name, args),
                span: span.join(close.span),
            });
        }
        let mut path = vec![name];
        let mut end = span;
        loop {
            match self.peek().kind {
                Tok::Dot => {
                    self.next();
                    let t = self.next();
                    match t.kind {
                        Tok::Ident(segment) => {
                            path.push(segment);
                            end = t.span;
                        }
                        _ => return Err(unexpected(&t)),
                    }
                }
                Tok::LBracket => {
                    self.next();
                    let t = self.next();
                    let Tok::Str(segment) = t.kind else {
                        return Err(unexpected(&t));
                    };
                    path.push(segment);
                    end = self.expect(&Tok::RBracket)?.span;
                }
                _ => break,
            }
        }
        Ok(Node {
            expr: Expr::Var(path),
            span: span.join(end),
        })
    }
}

fn leaf(expr: Expr, span: Span) -> Node {
    Node { expr, span }
}

fn binary_op(kind: &Tok) -> Option<BinaryOp> {
    Some(match kind {
        Tok::OrOr => BinaryOp::Or,
        Tok::AndAnd => BinaryOp::And,
        Tok::EqEq => BinaryOp::Eq,
        Tok::NotEq => BinaryOp::Ne,
        Tok::Lt => BinaryOp::Lt,
        Tok::Le => BinaryOp::Le,
        Tok::Gt => BinaryOp::Gt,
        Tok::Ge => BinaryOp::Ge,
        Tok::Plus => BinaryOp::Add,
        Tok::Minus => BinaryOp::Sub,
        Tok::Star => BinaryOp::Mul,
        Tok::Slash => BinaryOp::Div,
        Tok::Percent => BinaryOp::Rem,
        _ => return None,
    })
}

fn unexpected(t: &Token) -> ExprError {
    if t.kind == Tok::Eof {
        return ExprError::new(ErrorKind::UnexpectedEnd, t.span);
    }
    let what = match &t.kind {
        Tok::Number(n) => format!("number {n}"),
        Tok::Length(l) => format!("length {l}"),
        Tok::Str(s) => format!("string {s:?}"),
        Tok::Ident(i) => format!("name {i}"),
        other => format!("{other:?}").to_lowercase(),
    };
    ExprError::new(ErrorKind::UnexpectedToken(what), t.span)
}
