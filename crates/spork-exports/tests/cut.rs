// SPDX-License-Identifier: GPL-3.0-or-later

//! Cut data: golden files, independent readers for CSV, DXF and SVG, the cut-plan drawing
//! and determinism.

mod common;

use std::collections::BTreeSet;

use common::{Case, PT_PER_MM, cases, check_golden};
use spork_exports::ExportInput;
use spork_exports::cut::{self, DxfMode};
use spork_i18n::{I18n, Lang};
use spork_model::drawing::DrawItem;
use spork_model::imposed::Surface;

const HEADER: &str = "sheet;cut;measure_mm;turn;waste";

fn with_cut_plans() -> Vec<Case> {
    cases()
        .into_iter()
        .filter(|c| !c.imposed.cut_plans.is_empty())
        .collect()
}

fn label(case: &Case, key: &spork_model::SheetKey) -> String {
    spork_exports::names::sheet_label(&case.job.job, key)
}

// ---------------------------------------------------------------------------------------------
// CSV

#[test]
fn csv_golden() {
    let cases = with_cut_plans();
    assert!(!cases.is_empty(), "no reference job has a cut plan");
    for case in cases {
        let export = cut::csv(&case.input());
        assert!(
            export.issues.is_empty(),
            "{}: {:?}",
            case.name,
            export.issues
        );
        check_golden(&format!("{}.csv", case.name), &export.bytes);
    }
}

#[test]
fn csv_reads_back_as_the_cut_plans() {
    for case in with_cut_plans() {
        let bytes = cut::csv(&case.input()).bytes;
        let text = String::from_utf8(bytes).expect("UTF-8");
        // CRLF everywhere, also after the last row.
        assert!(text.ends_with("\r\n"));
        assert_eq!(text.matches('\n').count(), text.matches("\r\n").count());
        let rows: Vec<&str> = text.split("\r\n").collect();
        assert_eq!(rows[0], HEADER);
        assert_eq!(rows.last(), Some(&""));
        let rows = &rows[1..rows.len() - 1];
        let expected: Vec<_> = case
            .imposed
            .cut_plans
            .iter()
            .flat_map(|plan| {
                let sheets = plan
                    .sheets
                    .iter()
                    .map(|k| label(&case, k))
                    .collect::<Vec<_>>()
                    .join(" ");
                plan.cuts.iter().map(move |c| (sheets.clone(), *c))
            })
            .collect();
        assert_eq!(rows.len(), expected.len(), "{}", case.name);
        for (row, (sheets, cut)) in rows.iter().zip(expected) {
            let fields: Vec<&str> = row.split(';').collect();
            assert_eq!(fields.len(), 5, "{row}");
            assert_eq!(fields[0], sheets);
            assert_eq!(fields[1].parse::<u32>().expect("cut"), cut.number);
            let mm: f64 = fields[2].parse().expect("measure");
            assert!((mm - cut.measure / PT_PER_MM).abs() <= 0.005, "{row}");
            // Two decimals.
            assert_eq!(fields[2].split('.').nth(1).map(str::len), Some(2), "{row}");
            assert!(!fields[2].starts_with('-'));
            assert_eq!(fields[3], if cut.turned { "1" } else { "0" });
            assert_eq!(fields[4], if cut.waste { "1" } else { "0" });
        }
    }
}

#[test]
fn csv_without_cut_plan_is_the_header_and_a_gap() {
    for case in cases() {
        let mut imposed = case.imposed.clone();
        imposed.cut_plans.clear();
        let input = ExportInput {
            imposed: &imposed,
            ..case.input()
        };
        let export = cut::csv(&input);
        assert_eq!(export.bytes, format!("{HEADER}\r\n").into_bytes());
        assert_eq!(export.issues.len(), 1);
        assert_eq!(export.issues[0].args["what"], "cut_plan");
        assert_eq!(export.issues[0].args["format"], "CSV");
    }
}

// ---------------------------------------------------------------------------------------------
// DXF

#[derive(Debug)]
struct Entity {
    kind: String,
    layer: String,
    points: Vec<(f64, f64)>,
    closed: bool,
}

/// Group code and value pairs of a file.
fn pairs(text: &str) -> Vec<(i32, String)> {
    let lines: Vec<&str> = text.split('\n').collect();
    assert_eq!(lines.last(), Some(&""), "file ends with a line end");
    let lines = &lines[..lines.len() - 1];
    assert_eq!(lines.len() % 2, 0, "pairs of lines");
    lines
        .chunks(2)
        .map(|c| (c[0].trim().parse().expect("group code"), c[1].to_owned()))
        .collect()
}

fn entities(pairs: &[(i32, String)]) -> Vec<Entity> {
    let start = pairs
        .windows(2)
        .position(|w| w[0] == (0, "SECTION".into()) && w[1] == (2, "ENTITIES".into()))
        .expect("ENTITIES section");
    let mut out: Vec<Entity> = Vec::new();
    let mut i = start + 2;
    let mut open_polyline = false;
    while pairs[i] != (0, "ENDSEC".into()) {
        let (code, value) = &pairs[i];
        assert_eq!(*code, 0, "entity start at pair {i}");
        let kind = value.clone();
        let mut j = i + 1;
        while pairs[j].0 != 0 {
            j += 1;
        }
        let body = &pairs[i + 1..j];
        let get = |c: i32| -> Option<f64> {
            body.iter()
                .find(|(k, _)| *k == c)
                .map(|(_, v)| v.trim().parse().expect("number"))
        };
        let layer = body
            .iter()
            .find(|(k, _)| *k == 8)
            .map(|(_, v)| v.clone())
            .expect("layer");
        match kind.as_str() {
            "LINE" => out.push(Entity {
                kind,
                layer,
                points: vec![
                    (get(10).expect("x1"), get(20).expect("y1")),
                    (get(11).expect("x2"), get(21).expect("y2")),
                ],
                closed: false,
            }),
            "POLYLINE" => {
                assert_eq!(get(66), Some(1.0), "vertices follow");
                out.push(Entity {
                    kind,
                    layer,
                    points: Vec::new(),
                    closed: get(70) == Some(1.0),
                });
                open_polyline = true;
            }
            "VERTEX" => {
                assert!(open_polyline);
                let last = out.last_mut().expect("polyline");
                assert_eq!(last.layer, layer);
                last.points.push((get(10).expect("x"), get(20).expect("y")));
            }
            "SEQEND" => {
                assert!(open_polyline);
                open_polyline = false;
            }
            other => panic!("unexpected entity {other}"),
        }
        i = j;
    }
    assert!(!open_polyline);
    out
}

fn bounds(points: &[(f64, f64)]) -> (f64, f64, f64, f64) {
    points.iter().fold(
        (f64::MAX, f64::MAX, f64::MIN, f64::MIN),
        |(x0, y0, x1, y1), &(x, y)| (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
    )
}

fn distinct_trims(surface: &Surface) -> usize {
    let mut seen = BTreeSet::new();
    for p in &surface.placements {
        if p.source.is_some() || p.folio.is_some() {
            let r = p.trim_rect;
            seen.insert([r.x0, r.y0, r.x1, r.y1].map(f64::to_bits));
        }
    }
    seen.len()
}

#[test]
fn dxf_golden() {
    for case in cases() {
        let files = cut::dxf(&case.input(), DxfMode::SideBySide);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].0, "all");
        check_golden(&format!("{}-all.dxf", case.name), &files[0].1.bytes);
    }
}

#[test]
fn dxf_reads_back_per_sheet() {
    for case in cases() {
        let files = cut::dxf(&case.input(), DxfMode::PerSheet);
        assert_eq!(files.len(), case.imposed.sheets.len(), "{}", case.name);
        for ((suffix, export), sheet) in files.iter().zip(&case.imposed.sheets) {
            assert_eq!(*suffix, label(&case, &sheet.id));
            let text = String::from_utf8(export.bytes.clone()).expect("UTF-8");
            assert!(!text.contains('\r'));
            let pairs = pairs(&text);
            assert_eq!(pairs.last(), Some(&(0, "EOF".to_owned())));
            assert!(pairs.contains(&(1, "AC1009".to_owned())));
            let units = pairs
                .iter()
                .position(|p| p.1 == "$INSUNITS")
                .expect("units");
            assert_eq!(pairs[units + 1], (70, "4".to_owned()));
            for layer in ["CUT", "FOLD", "SHEET"] {
                assert!(pairs.contains(&(2, layer.to_owned())), "layer {layer}");
            }
            let items = entities(&pairs);
            let on = |layer: &str, kind: &str| {
                items
                    .iter()
                    .filter(|e| e.layer == layer && e.kind == kind)
                    .count()
            };
            assert_eq!(on("SHEET", "POLYLINE"), 1);
            assert_eq!(on("CUT", "LINE"), sheet.front.cut_lines.len());
            assert_eq!(on("CUT", "POLYLINE"), distinct_trims(&sheet.front));
            assert_eq!(on("FOLD", "LINE"), sheet.front.fold_lines.len());
            assert_eq!(
                items.len(),
                1 + on("CUT", "LINE") + on("CUT", "POLYLINE") + on("FOLD", "LINE")
            );
            let outline = items
                .iter()
                .find(|e| e.layer == "SHEET")
                .expect("paper outline");
            assert!(outline.closed);
            assert_eq!(outline.points.len(), 4);
            let (x0, y0, x1, y1) = bounds(&outline.points);
            let r = sheet.paper_rect;
            for (got, want) in [(x0, r.x0), (y0, r.y0), (x1, r.x1), (y1, r.y1)] {
                assert!(
                    (got - want / PT_PER_MM).abs() < 0.001,
                    "{}: {got} {want}",
                    case.name
                );
            }
            // Every cut line lies on the paper.
            for e in items
                .iter()
                .filter(|e| e.layer == "CUT" && e.kind == "LINE")
            {
                for &(x, y) in &e.points {
                    assert!(
                        x >= x0 - 0.002 && x <= x1 + 0.002 && y >= y0 - 0.002 && y <= y1 + 0.002
                    );
                }
            }
        }
    }
}

#[test]
fn dxf_side_by_side_shifts_each_sheet() {
    let case = common::case("saddle-16");
    assert!(case.imposed.sheets.len() >= 2);
    let files = cut::dxf(&case.input(), DxfMode::SideBySide);
    let text = String::from_utf8(files[0].1.bytes.clone()).expect("UTF-8");
    let items = entities(&pairs(&text));
    let outlines: Vec<_> = items.iter().filter(|e| e.layer == "SHEET").collect();
    assert_eq!(outlines.len(), case.imposed.sheets.len());
    let mut expected_x0 = 0.0;
    for (outline, sheet) in outlines.iter().zip(&case.imposed.sheets) {
        let (x0, y0, x1, y1) = bounds(&outline.points);
        let width = sheet.paper_rect.width() / PT_PER_MM;
        assert!((x0 - expected_x0).abs() < 0.002, "{x0} vs {expected_x0}");
        assert!((x1 - x0 - width).abs() < 0.002);
        assert!(y0.abs() < 0.002);
        assert!((y1 - sheet.paper_rect.height() / PT_PER_MM).abs() < 0.002);
        expected_x0 = x1 + 20.0;
    }
}

// ---------------------------------------------------------------------------------------------
// SVG

/// Tags of an XML text: `(name, closing, self_closing)`; fails on malformed tags.
fn tags(text: &str) -> Vec<(String, bool, bool)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find('<') {
        let end = rest[i..].find('>').expect("tag is closed") + i;
        let tag = &rest[i + 1..end];
        rest = &rest[end + 1..];
        if tag.starts_with('?') {
            continue;
        }
        let closing = tag.starts_with('/');
        let self_closing = tag.ends_with('/');
        let name = tag
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .expect("name")
            .to_owned();
        assert!(!name.is_empty());
        // Attribute quotes are balanced.
        assert_eq!(tag.matches('"').count() % 2, 0, "{tag}");
        out.push((name, closing, self_closing));
    }
    out
}

fn assert_well_formed(text: &str) {
    let mut stack: Vec<String> = Vec::new();
    let mut roots = 0;
    for (name, closing, self_closing) in tags(text) {
        if closing {
            assert_eq!(stack.pop(), Some(name));
        } else if self_closing {
            assert!(!stack.is_empty(), "root must not be self-closing");
        } else {
            if stack.is_empty() {
                roots += 1;
            }
            stack.push(name);
        }
    }
    assert!(stack.is_empty());
    assert_eq!(roots, 1);
}

#[test]
fn svg_golden() {
    for case in cases() {
        let files = cut::svg(&case.input());
        let (_, export) = files
            .iter()
            .find(|(suffix, _)| suffix == "L1-S1-front")
            .unwrap_or_else(|| panic!("{}: no L1-S1-front", case.name));
        check_golden(&format!("{}-L1-S1-front.svg", case.name), &export.bytes);
    }
}

#[test]
fn svg_is_well_formed_and_complete() {
    for case in cases() {
        let files = cut::svg(&case.input());
        let expected: usize = case
            .imposed
            .sheets
            .iter()
            .map(|s| 1 + usize::from(s.back.is_some()))
            .sum();
        assert_eq!(files.len(), expected, "{}", case.name);
        for (suffix, export) in &files {
            assert!(suffix.ends_with("-front") || suffix.ends_with("-back"));
            let text = String::from_utf8(export.bytes.clone()).expect("UTF-8");
            assert_well_formed(&text);
            assert!(!text.contains("<text"));
            for id in ["sheet", "pieces", "cut", "fold"] {
                assert!(text.contains(&format!("<g id=\"{id}\"")), "{suffix}: {id}");
            }
            assert!(text.contains("xmlns=\"http://www.w3.org/2000/svg\""));
        }
    }
    // Cut lines and fold lines of the first sheet are drawn one element each.
    let case = common::case("saddle-16");
    let sheet = &case.imposed.sheets[0];
    let files = cut::svg(&case.input());
    let text = String::from_utf8(files[0].1.bytes.clone()).expect("UTF-8");
    let lines = text.matches("<line ").count();
    assert_eq!(
        lines,
        sheet.front.cut_lines.len() + sheet.front.fold_lines.len()
    );
    assert_eq!(
        text.matches("<rect ").count(),
        1 + distinct_trims(&sheet.front)
    );
}

// ---------------------------------------------------------------------------------------------
// Cut-plan drawing

fn texts(items: &[DrawItem], out: &mut Vec<String>) {
    for item in items {
        match item {
            DrawItem::Text { text, .. } => out.push(text.clone()),
            DrawItem::Group { items, .. } => texts(items, out),
            DrawItem::Path { .. } => {}
        }
    }
}

#[test]
fn cut_plan_drawing_golden() {
    let i18n = I18n::new();
    for case in with_cut_plans() {
        let (drawing, issues) = cut::plan_drawing(&case.input(), Lang::De, &i18n);
        assert!(issues.is_empty());
        let mut json = serde_json::to_string_pretty(&drawing).expect("serialize");
        json.push('\n');
        check_golden(&format!("{}-cutplan-de.json", case.name), json.as_bytes());
    }
}

#[test]
fn cut_plan_drawing_has_a_page_per_plan_with_all_texts() {
    let i18n = I18n::new();
    for case in with_cut_plans() {
        for lang in Lang::ALL {
            let (drawing, _) = cut::plan_drawing(&case.input(), lang, &i18n);
            assert_eq!(drawing.pages.len(), case.imposed.cut_plans.len());
            assert!(drawing.title.contains(&case.job.job.meta.name));
            for (page, plan) in drawing.pages.iter().zip(&case.imposed.cut_plans) {
                assert!(
                    (page.size.w - 841.89).abs() < 1e-9 && (page.size.h - 595.276).abs() < 1e-9
                );
                let mut all = Vec::new();
                texts(&page.items, &mut all);
                assert!(
                    all.iter()
                        .all(|t| !t.starts_with("cutplan-") && !t.is_empty()),
                    "{all:?}"
                );
                // Job name in the title, every cut number and measure in the table.
                assert!(all[0].contains(&case.job.job.meta.name));
                for cut in &plan.cuts {
                    assert!(all.contains(&cut.number.to_string()));
                    let measure = format!("{:.2}", cut.measure / PT_PER_MM);
                    let trimmed = measure.trim_end_matches('0').trim_end_matches('.');
                    assert!(
                        all.iter().any(|t| t == trimmed || *t == measure),
                        "measure {measure} missing"
                    );
                }
                // The language changes the texts.
                let header = &all[1];
                match lang {
                    Lang::De => assert!(header.starts_with("Bogen:")),
                    Lang::En => assert!(header.starts_with("Sheets:")),
                }
            }
        }
    }
}

#[test]
fn cut_plan_drawing_without_plan_has_no_page_and_a_gap() {
    let i18n = I18n::new();
    let case = common::case("saddle-16");
    let mut imposed = case.imposed.clone();
    imposed.cut_plans.clear();
    let input = ExportInput {
        imposed: &imposed,
        ..case.input()
    };
    let (drawing, issues) = cut::plan_drawing(&input, Lang::En, &i18n);
    assert!(drawing.pages.is_empty());
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].args["what"], "cut_plan");
}

#[test]
fn cut_plan_message_ids_exist_in_both_languages() {
    let ids = |text: &str| -> BTreeSet<String> {
        text.lines()
            .filter(|l| l.starts_with("cutplan-"))
            .map(|l| l.split(" =").next().expect("id").to_owned())
            .collect()
    };
    let de = ids(include_str!("../../../resources/i18n/de/cutdata.ftl"));
    let en = ids(include_str!("../../../resources/i18n/en/cutdata.ftl"));
    assert!(!de.is_empty());
    assert_eq!(de, en);
    let i18n = I18n::new();
    for id in &de {
        for lang in Lang::ALL {
            assert!(i18n.has(lang, id), "{lang}: {id}");
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Determinism

#[test]
fn cut_data_is_deterministic() {
    let i18n = I18n::new();
    for case in cases() {
        let input = case.input();
        assert_eq!(cut::csv(&input), cut::csv(&input));
        assert_eq!(
            cut::dxf(&input, DxfMode::PerSheet),
            cut::dxf(&input, DxfMode::PerSheet)
        );
        assert_eq!(
            cut::dxf(&input, DxfMode::SideBySide),
            cut::dxf(&input, DxfMode::SideBySide)
        );
        assert_eq!(cut::svg(&input), cut::svg(&input));
        assert_eq!(
            cut::plan_drawing(&input, Lang::De, &i18n),
            cut::plan_drawing(&input, Lang::De, &i18n)
        );
    }
}
