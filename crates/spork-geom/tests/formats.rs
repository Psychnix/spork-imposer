// SPDX-License-Identifier: GPL-3.0-or-later

//! Integrity checks for the built-in standard-format catalog.

use std::collections::BTreeSet;

use spork_geom::formats::{Format, FormatGroup, catalog};
use spork_geom::{Length, Unit};

fn mm(length: Length) -> f64 {
    length.convert(Unit::Mm).value()
}

fn find(id: &str) -> &'static Format {
    catalog()
        .formats
        .iter()
        .find(|f| f.id == id)
        .expect("format exists")
}

fn valid_id(id: &str) -> bool {
    let mut chars = id.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

#[test]
fn ids_are_valid_and_unique() {
    let mut seen = BTreeSet::new();
    for f in &catalog().formats {
        assert!(valid_id(&f.id), "invalid id {:?}", f.id);
        assert!(
            seen.insert(f.id.to_ascii_lowercase()),
            "duplicate id {:?}",
            f.id
        );
    }
    for f in &catalog().formats {
        for alias in &f.aliases {
            assert!(
                seen.insert(alias.to_ascii_lowercase()),
                "alias {alias:?} of {:?} collides with another id or alias",
                f.id
            );
        }
    }
}

#[test]
fn short_side_is_width() {
    for f in &catalog().formats {
        assert!(
            f.width.to_pt() <= f.height.to_pt() + 1e-9,
            "{} is not short side first",
            f.id
        );
    }
}

fn check_halving(prev: &str, next: &str) {
    let (p, n) = (find(prev), find(next));
    let diff_h = (mm(n.height) - mm(p.width)).abs();
    let diff_w = (mm(n.width) - (mm(p.height) / 2.0).floor()).abs();
    assert!(
        diff_h <= 1.0,
        "{next} height vs {prev} width differs by {diff_h} mm"
    );
    assert!(
        diff_w <= 1.0,
        "{next} width vs half of {prev} height differs by {diff_w} mm"
    );
}

#[test]
fn iso_series_halve() {
    check_halving("iso_4a0", "iso_2a0");
    check_halving("iso_2a0", "a0");
    for prefix in ["a", "b", "c"] {
        for n in 0..10 {
            check_halving(&format!("{prefix}{n}"), &format!("{prefix}{}", n + 1));
        }
    }
}

#[test]
fn spot_checks() {
    let a4 = catalog().get("A4").expect("a4");
    assert!((mm(a4.width) - 210.0).abs() < 1e-9);
    assert!((mm(a4.height) - 297.0).abs() < 1e-9);
    assert_eq!(catalog().get("32X45").map(|f| f.id.as_str()), Some("sra3"));
    assert_eq!(
        catalog().get("ledger").map(|f| f.id.as_str()),
        Some("tabloid")
    );
    let sheet = catalog().get("13x19in").expect("13x19in");
    assert_eq!(sheet.width.unit(), Unit::In);
    assert!((sheet.width.value() - 13.0).abs() < 1e-9);
    assert!((sheet.height.value() - 19.0).abs() < 1e-9);
    assert!(catalog().get("unknown").is_none());
    assert_eq!(catalog().group(FormatGroup::IsoA).count(), 13);
}

#[test]
fn json_round_trips() {
    let source: serde_json::Value =
        serde_json::from_str(include_str!("../data/formats.json")).expect("valid json");
    let serialized = serde_json::to_value(catalog()).expect("serializable");
    assert_eq!(serialized, source);
}
