// SPDX-License-Identifier: GPL-3.0-or-later

//! Evaluation of expressions: unit arithmetic, conditions, functions.

use spork_expr::{DateTime, ErrorKind, EvalOptions, Expression, MapContext, Value, eval_length};
use spork_geom::{DecimalStyle, Length, Unit};

fn ctx() -> MapContext {
    let mut c = MapContext::new();
    c.set("sheet.index", Value::Number(1.0))
        .set("signature.index", Value::Number(3.0))
        .set("work_style", Value::Str("work_and_turn".into()))
        .set("data.Menge", Value::Str("250".into()))
        .set("data.Feld 1", Value::Str("x".into()))
        .set("now", Value::DateTime(DateTime::from_unix(0, 0)));
    c
}

fn eval(text: &str) -> Result<Value, ErrorKind> {
    Expression::parse(text)
        .map_err(|e| e.kind)?
        .eval(&ctx(), &EvalOptions::default())
        .map_err(|e| e.kind)
}

fn field(text: &str) -> String {
    eval_length(text, DecimalStyle::Comma, Unit::Mm, &ctx())
        .unwrap()
        .to_string()
}

#[test]
fn length_fields() {
    assert_eq!(field("210mm + 2*3mm"), "216mm");
    assert_eq!(field("1/2in"), "0.5in");
    assert_eq!(field("=A4.w/2"), "105mm");
    assert_eq!(field("=sra3.h - 2 * 3,5"), "443mm");
    assert_eq!(field("3,5"), "3.5mm");
    assert_eq!(field("1in + 1mm"), "1.03937in");
    assert_eq!(field("max(10; 2cm)"), "2cm");
    assert_eq!(field("(210mm - 3mm) / 2"), "103.5mm");
    let err = eval_length("2 * 'x'", DecimalStyle::Point, Unit::Mm, &ctx()).unwrap_err();
    assert!(matches!(err.kind, ErrorKind::TypeMismatch(_)));
}

#[test]
fn mark_conditions() {
    assert_eq!(
        eval("work_style == 'work_and_turn' && sheet.index == 1"),
        Ok(Value::Bool(true))
    );
    assert_eq!(
        eval("not (sheet.index > 1) or false"),
        Ok(Value::Bool(true))
    );
    assert_eq!(
        eval("3mm * signature.index"),
        Ok(Value::Length(Length::mm(9.0)))
    );
    assert_eq!(eval("data.Menge > 100"), Ok(Value::Bool(true)));
    assert_eq!(eval("data.Menge + 1"), Ok(Value::Number(251.0)));
    assert_eq!(eval("'Nr. ' + sheet.index"), Ok(Value::Str("Nr. 1".into())));
    assert_eq!(eval("data['Feld 1'] == 'x'"), Ok(Value::Bool(true)));
    assert_eq!(eval("1in == 72pt"), Ok(Value::Bool(true)));
    assert_eq!(eval("25.4mm >= 1in"), Ok(Value::Bool(true)));
    assert_eq!(eval("work_style == 3"), Ok(Value::Bool(false)));
}

#[test]
fn functions() {
    assert_eq!(eval("round(2.345, 2)"), Ok(Value::Number(2.35)));
    assert_eq!(eval("round(2.5)"), Ok(Value::Number(3.0)));
    assert_eq!(eval("floor(-1.5) + ceil(1.2)"), Ok(Value::Number(0.0)));
    assert_eq!(eval("abs(-3mm)"), Ok(Value::Length(Length::mm(3.0))));
    assert_eq!(eval("min(3, 1, 2)"), Ok(Value::Number(1.0)));
    assert_eq!(eval("len('Größe')"), Ok(Value::Number(5.0)));
    assert_eq!(eval("right('Bogen 12', 2)"), Ok(Value::Str("12".into())));
    assert_eq!(eval("substr('abcdef', 2, 3)"), Ok(Value::Str("cde".into())));
    assert_eq!(
        eval("replace(lower(' A-B '), '-', '_')"),
        Ok(Value::Str(" a_b ".into()))
    );
    assert_eq!(eval("trim(' x ')"), Ok(Value::Str("x".into())));
    assert_eq!(
        eval("if(sheet.index == 1, 'erster', missing)"),
        Ok(Value::Str("erster".into()))
    );
    assert_eq!(eval("10 % 4"), Ok(Value::Number(2.0)));
}

#[test]
fn errors() {
    assert_eq!(eval("1 / 0"), Err(ErrorKind::DivisionByZero));
    assert_eq!(
        eval("missing.var"),
        Err(ErrorKind::UnknownVariable("missing.var".into()))
    );
    assert_eq!(
        eval("nope(1)"),
        Err(ErrorKind::UnknownFunction("nope".into()))
    );
    assert!(matches!(
        eval("left('x')"),
        Err(ErrorKind::WrongArgumentCount { .. })
    ));
    assert!(matches!(eval("3mm * 3mm"), Err(ErrorKind::TypeMismatch(_))));
    assert!(matches!(eval("3mm + 2"), Err(ErrorKind::TypeMismatch(_))));
    assert!(matches!(eval("1 < 'a'"), Err(ErrorKind::TypeMismatch(_))));
    assert!(matches!(eval("now < 3"), Err(ErrorKind::TypeMismatch(_))));
    assert_eq!(eval("(1 + 2"), Err(ErrorKind::UnexpectedEnd));
    let e = Expression::parse("1 + * 2").unwrap_err();
    assert_eq!(e.span.start, 4);
    let e = Expression::parse_with("= 1 +", DecimalStyle::Point).unwrap_err();
    assert_eq!(e.span.start, 5);
}

#[test]
fn canonical_form() {
    let e = Expression::parse("a and not b or (c+1)*2 == \"x\"").unwrap();
    assert_eq!(e.canonical(), "a && !b || (c + 1) * 2 == 'x'");
    let e = Expression::parse("1 - (2 - 3) - -4").unwrap();
    assert_eq!(e.canonical(), "1 - (2 - 3) - -4");
    let e = Expression::parse("data['Feld 1'].x").unwrap();
    assert_eq!(e.canonical(), "data['Feld 1'].x");
    let names: Vec<String> = e.variables().iter().map(|p| p.join("|")).collect();
    assert_eq!(names, ["data|Feld 1|x"]);
}

#[test]
fn serde_keeps_the_source() {
    let e: Expression = serde_json::from_str(r#""3mm * signature.index""#).unwrap();
    assert_eq!(
        serde_json::to_string(&e).unwrap(),
        r#""3mm * signature.index""#
    );
    assert!(serde_json::from_str::<Expression>(r#""1 +""#).is_err());
}

#[test]
fn decimal_comma_input_is_stored_so_that_it_reloads() {
    for (input, stored) in [
        ("3,5mm + 1mm", "3.5mm + 1mm"),
        ("max(3; 4,5)", "max(3, 4.5)"),
        ("max(,5; 1)", "max(0.5, 1)"),
        ("=a4.w / 2", "=a4.w / 2"),
        ("'a,b' == x", "'a,b' == x"),
    ] {
        let e = Expression::parse_with(input, DecimalStyle::Comma).unwrap();
        assert_eq!(e.source(), stored, "{input}");
        let json = serde_json::to_string(&e).unwrap();
        let back: Expression = serde_json::from_str(&json).unwrap();
        assert_eq!(back, e, "{input}");
        assert_eq!(back.canonical(), e.canonical(), "{input}");
    }
}
