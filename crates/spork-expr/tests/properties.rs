// SPDX-License-Identifier: GPL-3.0-or-later

//! Property tests: the canonical form reads back to the same tree; no input makes a parser
//! panic.

use proptest::prelude::*;
use spork_expr::{
    BinaryOp, EvalOptions, Expr, Expression, MapContext, Node, PageNum, PageRange, RangeItem, Span,
    Template, UnaryOp,
};
use spork_geom::{DecimalStyle, Length, Unit};

const KEYWORDS: [&str; 5] = ["true", "false", "and", "or", "not"];

fn node(expr: Expr) -> Node {
    Node {
        expr,
        span: Span::default(),
    }
}

fn ident() -> impl Strategy<Value = String> {
    "[a-zA-Z_ä][a-zA-Z0-9_ß]{0,6}".prop_filter("keyword", |s| !KEYWORDS.contains(&s.as_str()))
}

fn number() -> impl Strategy<Value = f64> {
    prop_oneof![
        (0u32..10_000).prop_map(f64::from),
        (0.0..1.0e6f64),
        Just(0.000_000_1),
        Just(1.0e21),
    ]
}

fn unit() -> impl Strategy<Value = Unit> {
    prop_oneof![
        Just(Unit::Pt),
        Just(Unit::Mm),
        Just(Unit::Cm),
        Just(Unit::In),
        (1u32..2400).prop_map(|dpi| Unit::Px { dpi }),
    ]
}

fn leaf() -> impl Strategy<Value = Node> {
    prop_oneof![
        number().prop_map(|n| node(Expr::Number(n))),
        (number(), unit()).prop_map(|(n, u)| node(Expr::Length(Length::new(n, u).unwrap()))),
        any::<String>().prop_map(|s| node(Expr::Str(s))),
        any::<bool>().prop_map(|b| node(Expr::Bool(b))),
        (
            ident(),
            prop::collection::vec(prop_oneof![ident(), any::<String>()], 0..3)
        )
            .prop_map(|(first, rest)| {
                let mut path = vec![first];
                path.extend(rest);
                node(Expr::Var(path))
            }),
    ]
}

fn binary_op() -> impl Strategy<Value = BinaryOp> {
    prop_oneof![
        Just(BinaryOp::Or),
        Just(BinaryOp::And),
        Just(BinaryOp::Eq),
        Just(BinaryOp::Ne),
        Just(BinaryOp::Lt),
        Just(BinaryOp::Le),
        Just(BinaryOp::Gt),
        Just(BinaryOp::Ge),
        Just(BinaryOp::Add),
        Just(BinaryOp::Sub),
        Just(BinaryOp::Mul),
        Just(BinaryOp::Div),
        Just(BinaryOp::Rem),
    ]
}

fn tree() -> impl Strategy<Value = Node> {
    leaf().prop_recursive(5, 48, 4, |inner| {
        prop_oneof![
            (
                prop_oneof![Just(UnaryOp::Neg), Just(UnaryOp::Not)],
                inner.clone()
            )
                .prop_map(|(op, a)| node(Expr::Unary(op, Box::new(a)))),
            (binary_op(), inner.clone(), inner.clone()).prop_map(|(op, a, b)| node(Expr::Binary(
                op,
                Box::new(a),
                Box::new(b)
            ))),
            (ident(), prop::collection::vec(inner, 0..4))
                .prop_map(|(name, args)| node(Expr::Call(name, args))),
        ]
    })
}

fn page_num() -> impl Strategy<Value = PageNum> {
    let leaf = prop_oneof![(0u32..500).prop_map(PageNum::Lit), Just(PageNum::Last)];
    leaf.prop_recursive(3, 12, 2, |inner| {
        (0u8..4, inner.clone(), inner).prop_map(|(op, a, b)| {
            let (a, b) = (Box::new(a), Box::new(b));
            match op {
                0 => PageNum::Add(a, b),
                1 => PageNum::Sub(a, b),
                2 => PageNum::Mul(a, b),
                _ => PageNum::Div(a, b),
            }
        })
    })
}

fn range_item() -> impl Strategy<Value = RangeItem> {
    prop_oneof![
        Just(RangeItem::Even),
        Just(RangeItem::Odd),
        (
            page_num(),
            proptest::option::of(page_num()),
            proptest::option::of(page_num())
        )
            .prop_map(|(from, to, step)| RangeItem::Span { from, to, step }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn canonical_expression_reads_back(tree in tree()) {
        let text = tree.to_string();
        let parsed = Expression::parse(&text)
            .unwrap_or_else(|e| panic!("{text:?} does not parse: {e}"));
        prop_assert_eq!(parsed.node(), &tree, "text: {}", text);
        prop_assert_eq!(parsed.canonical(), text);
    }

    #[test]
    fn evaluation_never_panics(tree in tree()) {
        let text = tree.to_string();
        let expr = Expression::parse(&text).unwrap();
        let _ = expr.eval(&MapContext::new(), &EvalOptions::default());
    }

    #[test]
    fn canonical_range_reads_back(items in prop::collection::vec(range_item(), 1..5)) {
        let text = parenthesized(&items);
        let parsed = PageRange::parse(&text)
            .unwrap_or_else(|e| panic!("{text:?} does not parse: {e}"));
        prop_assert_eq!(parsed.items(), items.as_slice(), "text: {}", text);
        let canonical = parsed.canonical();
        let again = PageRange::parse(&canonical)
            .unwrap_or_else(|e| panic!("{canonical:?} does not parse: {e}"));
        prop_assert_eq!(again.items(), items.as_slice(), "canonical: {}", canonical);
        let _ = parsed.resolve(64);
    }

    #[test]
    fn parsers_never_panic(text in any::<String>()) {
        let _ = Expression::parse(&text);
        let _ = Expression::parse_with(&text, DecimalStyle::Comma);
        let _ = Template::parse(&text);
        if let Ok(r) = PageRange::parse(&text) {
            let _ = r.resolve(100);
        }
    }

    #[test]
    fn expression_like_text_never_panics(text in "[-+*/%()<>=!&|.,;'a-c0-9 \\[\\]{}:]{0,40}") {
        let _ = Expression::parse(&text);
        let _ = Expression::parse_with(&text, DecimalStyle::Comma);
        if let Ok(t) = Template::parse(&text) {
            let _ = t.render(&MapContext::new(), &EvalOptions::default());
        }
        if let Ok(r) = PageRange::parse(&text) {
            let _ = r.resolve(100);
        }
    }
}

/// The items fully parenthesized, independent of the canonical printer under test.
fn parenthesized(items: &[RangeItem]) -> String {
    items
        .iter()
        .map(|item| match item {
            RangeItem::Even => "gerade".to_owned(),
            RangeItem::Odd => "ODD".to_owned(),
            RangeItem::Span { from, to, step } => {
                let mut s = num(from);
                if let Some(to) = to {
                    s.push_str(" - ");
                    s.push_str(&num(to));
                }
                if let Some(step) = step {
                    s.push(':');
                    s.push_str(&num(step));
                }
                s
            }
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn num(n: &PageNum) -> String {
    match n {
        PageNum::Lit(v) => v.to_string(),
        PageNum::Last => "n".to_owned(),
        PageNum::Add(a, b) => format!("({}+{})", num(a), num(b)),
        PageNum::Sub(a, b) => format!("({}-{})", num(a), num(b)),
        PageNum::Mul(a, b) => format!("({}*{})", num(a), num(b)),
        PageNum::Div(a, b) => format!("({}/{})", num(a), num(b)),
    }
}
