// SPDX-License-Identifier: GPL-3.0-or-later

//! Reader copy, imposition scheme and folding dummy (spec `docs/specs/exporte.md` section 7).

mod common;

use std::collections::{BTreeMap, BTreeSet};

use spork_exports::proof::{dummy_drawing, reader_sheets, scheme_drawing};
use spork_geom::{Point, Rect, Side, Size, Transform};
use spork_i18n::{I18n, Lang};
use spork_model::common::PageId;
use spork_model::drawing::{DrawItem, DrawPage, Drawing};
use spork_model::imposed::{Path, Surface};
use spork_model::job::ReadingDirection;
use spork_model::{ImposedSheet, Job};

const A4_PORTRAIT: Size = Size {
    w: 595.276,
    h: 841.89,
};
const A4_LANDSCAPE: Size = Size {
    w: 841.89,
    h: 595.276,
};

fn json(value: &impl serde::Serialize) -> Vec<u8> {
    let mut text = serde_json::to_string_pretty(value).expect("serialize");
    text.push('\n');
    text.into_bytes()
}

/// Folios of a sheet from left to right.
fn folios(sheet: &ImposedSheet) -> Vec<u32> {
    let mut placements: Vec<_> = sheet.front.placements.iter().collect();
    placements.sort_by(|a, b| a.trim_rect.x0.total_cmp(&b.trim_rect.x0));
    placements.iter().map(|p| p.folio.expect("folio")).collect()
}

/// Logical pages of all products that the imposition places at least once.
fn placed_pages(job: &Job, imposed: &spork_model::ImposedJob) -> BTreeSet<PageId> {
    let placed: BTreeSet<PageId> = imposed
        .sheets
        .iter()
        .flat_map(|s| std::iter::once(&s.front).chain(s.back.as_ref()))
        .flat_map(|surface| surface.placements.iter().filter_map(|p| p.logical_page))
        .collect();
    job.products
        .iter()
        .flat_map(|p| p.parts.iter())
        .flat_map(|part| part.pages.iter().copied())
        .filter(|id| placed.contains(id))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Reader copy

#[test]
fn reader_pages_are_upright_trimmed_and_unique() {
    for case in common::cases() {
        let sheets = reader_sheets(&case.job.job, &case.imposed);
        assert!(!sheets.is_empty(), "{}: no reader sheets", case.name);
        let mut seen = BTreeMap::<PageId, usize>::new();
        for sheet in &sheets {
            assert!(sheet.back.is_none(), "{}", case.name);
            assert!(sheet.front.marks.is_empty());
            assert!(sheet.front.cut_lines.is_empty());
            assert!(sheet.front.fold_lines.is_empty());
            assert!(!sheet.front.placements.is_empty());
            for p in &sheet.front.placements {
                let t = p.ctm;
                assert!(
                    t.a > 0.0 && (t.a - t.d).abs() < 1e-9 && t.b.abs() < 1e-9 && t.c.abs() < 1e-9,
                    "{}: page {:?} is not upright: {t:?}",
                    case.name,
                    p.folio
                );
                assert_eq!(p.clip, Path::rect(p.trim_rect), "{}", case.name);
                assert!(p.generated_bleed.is_none());
                assert_eq!(p.creep_shift, Point::default());
                assert!(sheet.paper_rect.contains_rect(p.trim_rect));
                if let Some(id) = p.logical_page {
                    *seen.entry(id).or_default() += 1;
                }
            }
            assert_eq!(sheet.work_style, spork_model::layout::WorkStyle::Simplex);
            assert_eq!(
                (sheet.copies, sheet.run_length, sheet.yield_per_sheet),
                (1, 1, 1)
            );
            assert_eq!(sheet.printable_rect, sheet.paper_rect);
        }
        let expected = placed_pages(&case.job.job, &case.imposed);
        assert!(!expected.is_empty(), "{}", case.name);
        assert_eq!(
            seen.keys().copied().collect::<BTreeSet<_>>(),
            expected,
            "{}",
            case.name
        );
        assert!(
            seen.values().all(|&n| n == 1),
            "{}: a page occurs twice",
            case.name
        );
        // Synthetic keys: nil layout, index = number of the spread.
        for (i, sheet) in sheets.iter().enumerate() {
            assert_eq!(sheet.id.index as usize, i);
            assert_eq!(sheet.id.layout, sheets[0].id.layout);
        }
    }
}

#[test]
fn reader_spreads_follow_the_reading_order() {
    let case = common::case("saddle-16");
    let sheets = reader_sheets(&case.job.job, &case.imposed);
    let order: Vec<Vec<u32>> = sheets.iter().map(folios).collect();
    let mut want = vec![vec![1]];
    want.extend((1..8).map(|i| vec![2 * i, 2 * i + 1]));
    want.push(vec![16]);
    assert_eq!(order, want);
    // A spread is as wide as its pages and as high as the highest.
    for sheet in &sheets {
        let width: f64 = sheet
            .front
            .placements
            .iter()
            .map(|p| p.trim_rect.width())
            .sum();
        assert!((sheet.paper_rect.width() - width).abs() < 1e-6);
        let a5 = 148.0 * common::PT_PER_MM;
        assert!((sheet.front.placements[0].trim_rect.width() - a5).abs() < 0.01);
    }
}

#[test]
fn reader_mirrors_right_to_left_products() {
    let case = common::case("saddle-16");
    let mut job = case.job.job.clone();
    job.products[0].reading_direction = ReadingDirection::Rtl;
    let sheets = reader_sheets(&job, &case.imposed);
    let order: Vec<Vec<u32>> = sheets.iter().map(folios).collect();
    let mut want = vec![vec![1]];
    want.extend((1..8).map(|i| vec![2 * i + 1, 2 * i]));
    want.push(vec![16]);
    assert_eq!(order, want);
}

#[test]
fn reader_pairs_odd_counts_and_keeps_flat_products_single() {
    let case = common::case("perfect-sections");
    let sheets = reader_sheets(&case.job.job, &case.imposed);
    // 28 pages: 1 alone, 13 pairs, the last alone.
    assert_eq!(sheets.len(), 15);
    assert_eq!(folios(&sheets[0]), [1]);
    assert_eq!(folios(&sheets[13]), [26, 27]);
    assert_eq!(folios(&sheets[14]), [28]);

    let case = common::case("cards-cut");
    assert_eq!(reader_sheets(&case.job.job, &case.imposed).len(), 1);

    // Gang: the flat products give one sheet per page, 2 + 1 + 2 + 1.
    let case = common::case("gang");
    let sheets = reader_sheets(&case.job.job, &case.imposed);
    assert_eq!(sheets.len(), 6);
    assert!(sheets.iter().all(|s| s.front.placements.len() == 1));
}

#[test]
fn reader_copy_of_tiles_is_the_whole_poster() {
    let case = common::case("tiles");
    let sheets = reader_sheets(&case.job.job, &case.imposed);
    assert_eq!(sheets.len(), 1);
    let paper = sheets[0].paper_rect;
    let (w, h) = (
        paper.width() / common::PT_PER_MM,
        paper.height() / common::PT_PER_MM,
    );
    // The A1 poster, landscape, as the tiles cover it.
    assert!((w - 841.0).abs() < 1.0, "width {w} mm");
    assert!((h - 594.0).abs() < 1.0, "height {h} mm");
}

#[test]
fn reader_sheets_match_the_golden_file() {
    let case = common::case("saddle-16");
    let sheets = reader_sheets(&case.job.job, &case.imposed);
    common::check_golden("saddle-16-reader.json", &json(&sheets));
}

// ---------------------------------------------------------------------------------------------
// Scheme and dummy

/// The group of a side page: its map and its items.
fn side_group(page: &DrawPage) -> (Transform, &[DrawItem]) {
    let mut groups = page.items.iter().filter_map(|i| match i {
        DrawItem::Group { transform, items } => Some((*transform, items.as_slice())),
        _ => None,
    });
    let group = groups.next().expect("one group per side page");
    assert!(groups.next().is_none());
    group
}

/// Texts of a page that are not bold: page numbers (fold numbers are bold).
fn page_numbers(items: &[DrawItem]) -> Vec<String> {
    let mut out: Vec<String> = items
        .iter()
        .filter_map(|i| match i {
            DrawItem::Text {
                text, bold: false, ..
            } => Some(text.clone()),
            _ => None,
        })
        .collect();
    out.sort();
    out
}

fn expected_numbers(surface: &Surface) -> Vec<String> {
    let mut out: Vec<String> = surface
        .placements
        .iter()
        .map(|p| p.folio.unwrap_or(p.slot.index + 1).to_string())
        .collect();
    out.sort();
    out
}

fn header_texts(page: &DrawPage) -> Vec<&str> {
    page.items
        .iter()
        .filter_map(|i| match i {
            DrawItem::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn sides(sheet: &ImposedSheet) -> Vec<(Side, &Surface)> {
    let mut out = vec![(Side::Front, &sheet.front)];
    out.extend(sheet.back.as_ref().map(|b| (Side::Back, b)));
    out
}

#[test]
fn scheme_has_one_page_per_side_with_every_folio_once() {
    let i18n = I18n::new();
    for case in common::cases() {
        let input = case.input();
        let drawing = scheme_drawing(&input, Lang::De, &i18n);
        let all_sides: Vec<_> = case.imposed.sheets.iter().flat_map(sides).collect();
        assert_eq!(drawing.pages.len(), all_sides.len(), "{}", case.name);
        assert!(!drawing.title.is_empty());
        for (page, (side, surface)) in drawing.pages.iter().zip(&all_sides) {
            assert!(
                page.size.w <= 842.0 + 1e-9 && page.size.h <= 595.0 + 1e-9,
                "{}: page {:?} larger than A4 landscape",
                case.name,
                page.size
            );
            let (_, items) = side_group(page);
            assert_eq!(
                page_numbers(items),
                expected_numbers(surface),
                "{}",
                case.name
            );
            let header = header_texts(page).join(" | ");
            assert!(header.contains("L1-S"), "{}: {header}", case.name);
            assert!(header.contains(&format!("Test {}", case.name)), "{header}");
            let side_word = if *side == Side::Front {
                "Vorderseite"
            } else {
                "Rückseite"
            };
            assert!(header.contains(side_word), "{header}");
            assert!(header.contains("Maßstab 1:"), "{header}");
        }
    }
}

#[test]
fn scheme_is_in_english_on_request() {
    let i18n = I18n::new();
    let case = common::case("saddle-16");
    let drawing = scheme_drawing(&case.input(), Lang::En, &i18n);
    let header = header_texts(&drawing.pages[1]).join(" | ");
    assert!(header.contains("Back"), "{header}");
    assert!(header.contains("Scale 1:"), "{header}");
}

#[test]
fn scheme_text_reads_like_the_page() {
    // In the gang case pages stand on their side: the label turns with the head of the page.
    let i18n = I18n::new();
    let case = common::case("gang");
    let drawing = scheme_drawing(&case.input(), Lang::De, &i18n);
    let (_, items) = side_group(&drawing.pages[0]);
    let angles: BTreeSet<i64> = items
        .iter()
        .filter_map(|i| match i {
            DrawItem::Text {
                angle, bold: false, ..
            } => Some(*angle as i64),
            _ => None,
        })
        .collect();
    // Head to the right (R90) reads 90 degrees clockwise, which is 270 counter-clockwise.
    assert_eq!(angles, BTreeSet::from([270]));
}

#[test]
fn scheme_and_dummy_match_the_golden_files() {
    let i18n = I18n::new();
    let case = common::case("saddle-16");
    let input = case.input();
    let scheme = scheme_drawing(&input, Lang::De, &i18n);
    common::check_golden("saddle-16-scheme-de.json", &json(&scheme));
    let dummy = dummy_drawing(&input, A4_PORTRAIT, Lang::De, &i18n);
    common::check_golden("saddle-16-dummy-de.json", &json(&dummy));
}

fn corner_key(p: Point) -> (i64, i64) {
    ((p.x * 1000.0).round() as i64, (p.y * 1000.0).round() as i64)
}

fn corners(r: Rect) -> [Point; 4] {
    [
        Point::new(r.x0, r.y0),
        Point::new(r.x1, r.y0),
        Point::new(r.x1, r.y1),
        Point::new(r.x0, r.y1),
    ]
}

/// The registration of one dummy: for every sheet with a back, the front image of the trim
/// corners and the image of the back corners mirrored over the long edge coincide.
fn check_registration(case: &common::Case, drawing: &Drawing, printer: Size, equal_sets: bool) {
    let mut page_index = 0;
    for (n, sheet) in case.imposed.sheets.iter().enumerate() {
        let front_page = &drawing.pages[page_index];
        page_index += 1;
        assert_eq!(front_page.size, printer);
        let Some(back) = &sheet.back else { continue };
        let back_page = &drawing.pages[page_index];
        page_index += 1;
        assert_eq!(back_page.size, printer);
        let (front_map, _) = side_group(front_page);
        let (back_map, _) = side_group(back_page);
        // Printing over the long edge.
        let flip = |p: Point| {
            if printer.h >= printer.w {
                Point::new(printer.w - p.x, p.y)
            } else {
                Point::new(p.x, printer.h - p.y)
            }
        };
        let front: BTreeSet<_> = sheet
            .front
            .placements
            .iter()
            .flat_map(|p| corners(p.trim_rect))
            .map(|c| corner_key(front_map.apply(c)))
            .collect();
        let behind: BTreeSet<_> = back
            .placements
            .iter()
            .flat_map(|p| corners(p.trim_rect))
            .map(|c| corner_key(flip(back_map.apply(c))))
            .collect();
        assert!(
            behind.is_subset(&front),
            "{} sheet {n}: back corners do not lie behind front corners",
            case.name
        );
        if equal_sets {
            assert_eq!(behind, front, "{} sheet {n}", case.name);
        }
        // Back corners seen the other way round must not accidentally coincide with the
        // front corners when the sheet is not symmetric: the check above is only meaningful
        // if the front has more than one corner.
        assert!(front.len() > 1);
    }
    assert_eq!(page_index, drawing.pages.len());
}

#[test]
fn dummy_backs_lie_exactly_behind_the_fronts() {
    let i18n = I18n::new();
    for case in common::cases() {
        let input = case.input();
        for printer in [A4_PORTRAIT, A4_LANDSCAPE] {
            let drawing = dummy_drawing(&input, printer, Lang::De, &i18n);
            let sides = case.imposed.sheets.iter().flat_map(sides).count();
            assert_eq!(drawing.pages.len(), sides, "{}", case.name);
            let strict = matches!(case.name, "saddle-16" | "perfect-sections");
            check_registration(&case, &drawing, printer, strict);
        }
    }
}

#[test]
fn dummy_has_page_numbers_fold_numbers_and_scale() {
    let i18n = I18n::new();
    for case in common::cases() {
        let drawing = dummy_drawing(&case.input(), A4_PORTRAIT, Lang::De, &i18n);
        let all_sides: Vec<_> = case.imposed.sheets.iter().flat_map(sides).collect();
        for (page, (_, surface)) in drawing.pages.iter().zip(&all_sides) {
            let (_, items) = side_group(page);
            assert_eq!(
                page_numbers(items),
                expected_numbers(surface),
                "{}",
                case.name
            );
            let bold = items
                .iter()
                .filter(|i| matches!(i, DrawItem::Text { bold: true, .. }))
                .count();
            assert_eq!(bold, surface.fold_lines.len(), "{}", case.name);
            let header = header_texts(page).join(" | ");
            assert!(header.contains("Maßstab 1:"), "{header}");
        }
    }
    // The saddle sheet is 700 x 500 mm; on A4 portrait it is turned and scaled to about 1:2.6.
    let case = common::case("saddle-16");
    let drawing = dummy_drawing(&case.input(), A4_PORTRAIT, Lang::De, &i18n);
    let header = header_texts(&drawing.pages[0]).join(" | ");
    assert!(header.contains("Vorderseite"));
    assert!(header.contains("Maßstab 1:2.6"), "{header}");
    assert!(
        header_texts(&drawing.pages[1])
            .join(" ")
            .contains("Rückseite")
    );
}

#[test]
fn proofs_are_deterministic() {
    let i18n = I18n::new();
    let case = common::case("perfect-sections");
    let input = case.input();
    assert_eq!(
        json(&scheme_drawing(&input, Lang::De, &i18n)),
        json(&scheme_drawing(&input, Lang::De, &i18n))
    );
    assert_eq!(
        json(&dummy_drawing(&input, A4_PORTRAIT, Lang::En, &i18n)),
        json(&dummy_drawing(&input, A4_PORTRAIT, Lang::En, &i18n))
    );
    assert_eq!(
        json(&reader_sheets(&case.job.job, &case.imposed)),
        json(&reader_sheets(&case.job.job, &case.imposed))
    );
}
