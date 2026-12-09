// SPDX-License-Identifier: GPL-3.0-or-later

//! Internal consistency of the transcribed JDF pagination catalog
//! (`fixtures/folds/jdf-catalog.json`), the oracle for the fold simulation.
//! Only the data is checked here, not the fold simulation.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde_json::Value;

fn load() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/folds/jdf-catalog.json");
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).expect("catalog is valid JSON")
}

/// Reads a grid of `rows` x `cols` cells and returns the folios in it.
fn folios(id: &str, side: &str, grid: &Value, rows: u64, cols: u64) -> Vec<u64> {
    let grid = grid
        .as_array()
        .unwrap_or_else(|| panic!("{id}.{side} is no array"));
    assert_eq!(grid.len() as u64, rows, "{id}.{side}: row count");
    let mut out = Vec::new();
    for row in grid {
        let row = row
            .as_array()
            .unwrap_or_else(|| panic!("{id}.{side}: row is no array"));
        assert_eq!(row.len() as u64, cols, "{id}.{side}: column count");
        for cell in row {
            let head = cell["head"].as_str().unwrap_or_default();
            assert!(
                ["up", "down", "left", "right"].contains(&head),
                "{id}.{side}: bad head {head:?}"
            );
            out.push(
                cell["folio"]
                    .as_u64()
                    .unwrap_or_else(|| panic!("{id}.{side}: bad folio")),
            );
        }
    }
    out
}

#[test]
fn catalog_has_header_and_schemes() {
    let doc = load();
    assert!(doc["source"].as_str().is_some_and(|s| !s.is_empty()));
    assert!(doc["conventions"].as_str().is_some_and(|s| !s.is_empty()));
    let schemes = doc["schemes"].as_array().expect("schemes array");
    assert!(schemes.len() >= 80, "only {} schemes", schemes.len());
    for id in ["F2-1", "F8-7", "F16-7", "F32-9", "F64-2"] {
        assert!(schemes.iter().any(|s| s["id"] == id), "{id} is missing");
    }
}

#[test]
fn schemes_are_consistent() {
    let doc = load();
    let mut ids = BTreeSet::new();
    for s in doc["schemes"].as_array().expect("schemes array") {
        let id = s["id"].as_str().expect("id").to_owned();
        assert!(ids.insert(id.clone()), "duplicate id {id}");
        assert!(
            id.starts_with(&format!("F{}-", s["pages"])),
            "{id}: id does not match pages"
        );
        let (pages, rows, cols) = (
            s["pages"].as_u64().expect("pages"),
            s["rows"].as_u64().expect("rows"),
            s["cols"].as_u64().expect("cols"),
        );
        assert_eq!(rows * cols * 2, pages, "{id}: rows * cols * 2 != pages");
        let mut all = folios(&id, "front", &s["front"], rows, cols);
        all.extend(folios(&id, "back", &s["back"], rows, cols));
        let unique: BTreeSet<u64> = all.iter().copied().collect();
        assert_eq!(unique.len(), all.len(), "{id}: a folio appears twice");
        assert_eq!(
            unique,
            (1..=pages).collect::<BTreeSet<u64>>(),
            "{id}: folios are not 1..=pages"
        );
    }
}

#[test]
fn schemes_are_sorted_by_pages_then_number() {
    let doc = load();
    let key = |s: &Value| {
        let id = s["id"].as_str().expect("id");
        let (pages, rest) = id[1..].split_once('-').expect("F<n>-<k>");
        let k: String = rest.chars().take_while(char::is_ascii_digit).collect();
        (
            pages.parse::<u64>().expect("pages"),
            k.parse::<u64>().expect("k"),
            rest.to_owned(),
        )
    };
    let keys: Vec<_> = doc["schemes"]
        .as_array()
        .expect("schemes")
        .iter()
        .map(key)
        .collect();
    let mut sorted = keys.clone();
    sorted.sort();
    assert_eq!(keys, sorted);
}
