// SPDX-License-Identifier: GPL-3.0-or-later

//! Job report: model, page drawing and HTML (spec `docs/specs/exporte.md` section 8).

mod common;

use spork_exports::report::{self, ReportCosts, ReportData, SheetCost};
use spork_exports::{ExportInput, report::html};
use spork_geom::Side;
use spork_i18n::{I18n, Lang};
use spork_model::common::{EntityPath, MarkId, PropertyPath};
use spork_model::drawing::{DrawItem, Drawing};
use spork_model::layout::SlotKey;
use spork_model::{ImposedJob, Issue, IssueCode, IssueLoc};

fn json(value: &impl serde::Serialize) -> Vec<u8> {
    let mut text = serde_json::to_string_pretty(value).expect("serialize");
    text.push('\n');
    text.into_bytes()
}

fn report_of(case: &common::Case, lang: Lang) -> ReportData {
    report::data(&case.input(), lang, &I18n::new(), None)
}

/// All texts of a drawing page, including those inside groups.
fn texts(items: &[DrawItem], out: &mut Vec<String>) {
    for item in items {
        match item {
            DrawItem::Text { text, .. } => out.push(text.clone()),
            DrawItem::Group { items, .. } => texts(items, out),
            DrawItem::Path { .. } => {}
        }
    }
}

fn page_texts(drawing: &Drawing, page: usize) -> Vec<String> {
    let mut out = Vec::new();
    texts(&drawing.pages[page].items, &mut out);
    out
}

#[test]
fn model_of_every_case() {
    for case in common::cases() {
        let data = report_of(&case, Lang::De);
        assert_eq!(data.language, "de");
        assert_eq!(data.created, spork_exports::num::iso8601(&case.context));
        assert!(data.created.ends_with("+01:00"), "{}", data.created);
        assert_eq!(data.producer, common::PRODUCER);
        assert_eq!(data.job.name, format!("Test {}", case.name));
        assert_eq!(data.job.number, "A-2026-0042");
        assert_eq!(data.job.customer, "Testkunde");
        assert_eq!(
            data.sheets.len(),
            case.imposed.sheets.len(),
            "{}",
            case.name
        );
        assert_eq!(data.layouts.len(), case.job.job.layouts.len());
        assert_eq!(data.sources.len(), 1);
        assert_eq!(data.sources[0].name, "source.pdf");
        assert_eq!(data.sources[0].sha256, "0".repeat(64));
        assert_eq!(data.issues.len(), case.imposed.issues.len());
        assert_eq!(data.stats.sheets, case.imposed.stats.sheets);
        for (row, sheet) in data.sheets.iter().zip(&case.imposed.sheets) {
            assert!(row.label.starts_with("L1-S"), "{}", row.label);
            assert_eq!(row.side_count, if sheet.back.is_some() { 2 } else { 1 });
            assert_eq!(row.sides.len(), row.side_count);
            assert_eq!(row.copies, sheet.copies);
            assert_eq!(row.run_length, sheet.run_length);
            for side in &row.sides {
                assert!(side.svg.starts_with("<svg "), "{}", side.svg);
                assert!(side.svg.ends_with("</svg>"));
                assert!(!side.name.is_empty());
                assert!(!side.scheme.items.is_empty());
            }
        }
        // Every fixed text exists in the language: no message id leaks through.
        assert!(data.labels.len() > 40);
        for (key, text) in &data.labels {
            assert!(
                !text.is_empty() && !text.starts_with("report-"),
                "{key}: {text}"
            );
        }
    }
}

#[test]
fn model_details() {
    let case = common::case("saddle-16");
    let data = report_of(&case, Lang::De);
    assert_eq!(data.parts.len(), 1);
    assert_eq!(data.parts[0].pages, 16);
    let layout = &data.layouts[0];
    assert_eq!(layout.signature, "L1");
    assert_eq!(layout.paper.as_deref(), Some("Bilderdruck 115"));
    assert_eq!(layout.size.as_deref(), Some("700 × 500 mm"));
    assert_eq!(layout.weight.as_deref(), Some("115 g/m²"));
    assert_eq!(layout.thickness.as_deref(), Some("100 µm"));
    assert!(layout.press.is_some());
    assert_eq!(data.signatures.len(), 2);
    assert_eq!(data.signatures[0].pages, "1–4, 13–16");
    assert_eq!(data.signatures[1].pages, "5–12");
    assert_eq!(data.sheets[0].work_style, "Schön- und Widerdruck");
    assert_eq!(data.sheets[0].side_count, 2);

    let data = report_of(&common::case("perfect-sections"), Lang::En);
    assert_eq!(data.signatures.len(), 3);
    assert_eq!(data.sheets[0].work_style, "Work and back");

    let data = report_of(&common::case("cards-cut"), Lang::De);
    assert_eq!(data.cut_plans.len(), 1);
    assert!(data.cut_plans[0].cuts > 0);
    assert_eq!(data.sheets[0].side_count, 1);

    // No paper and no press: the layout shows none.
    let data = report_of(&common::case("tiles"), Lang::De);
    assert!(data.layouts[0].paper.is_none() && data.layouts[0].press.is_none());
    assert!(data.layouts[0].size.is_some());
}

#[test]
fn model_matches_the_golden_files() {
    for name in ["saddle-16", "cards-cut"] {
        let case = common::case(name);
        let data = report_of(&case, Lang::De);
        common::check_golden(&format!("{name}-report-de.json"), &json(&data));
    }
}

#[test]
fn html_matches_the_golden_files() {
    let case = common::case("saddle-16");
    for (lang, file) in [
        (Lang::De, "saddle-16-report-de.html"),
        (Lang::En, "saddle-16-report-en.html"),
    ] {
        let html = html(&report_of(&case, lang), None).expect("html");
        common::check_golden(file, html.as_bytes());
    }
}

#[test]
fn html_escapes_texts_of_the_job() {
    let case = common::case("saddle-16");
    let mut job = case.job.job.clone();
    job.meta.name = "<script>alert(1)</script>".into();
    job.meta.notes = "a & b \"quoted\" <b>bold</b>".into();
    job.meta.customer = "'><img src=x onerror=alert(2)>".into();
    let input = ExportInput {
        job: &job,
        ..case.input()
    };
    let data = report::data(&input, Lang::De, &I18n::new(), None);
    let page = html(&data, None).expect("html");
    assert!(
        page.contains("&lt;script&gt;alert(1)&lt;&#x2f;script&gt;"),
        "{page}"
    );
    assert!(!page.contains("<script>"));
    assert!(!page.contains("<img"));
    assert!(page.contains("a &amp; b &quot;quoted&quot; &lt;b&gt;bold&lt;&#x2f;b&gt;"));
    // The same holds for a template of a team.
    let own = html(&data, Some("<p>{{ job.name }}</p>")).expect("html");
    assert_eq!(own, "<p>&lt;script&gt;alert(1)&lt;&#x2f;script&gt;</p>");
}

#[test]
fn html_is_self_contained() {
    let case = common::case("saddle-16");
    let page = html(&report_of(&case, Lang::De), None).expect("html");
    for forbidden in [
        "<script", "<link", "@import", "url(", "src=", "href=", "https://",
    ] {
        assert!(!page.contains(forbidden), "found {forbidden}");
    }
    // The only URL is the XML namespace of the inline SVG, which is not fetched.
    assert_eq!(
        page.matches("http://").count(),
        page.matches("xmlns=\"http://www.w3.org/2000/svg\"").count()
    );
    assert!(page.contains("<style>"));
    assert!(page.contains("<svg "));
    assert!(page.contains("font-family=\"sans-serif\""));
    assert!(page.contains("lang=\"de\""));
}

#[test]
fn html_reports_template_errors() {
    let case = common::case("saddle-16");
    let data = report_of(&case, Lang::De);
    assert!(html(&data, Some("{{ unknown_variable }}")).is_err());
    assert!(html(&data, Some("{% if %}")).is_err());
    let err = html(&data, Some("{{ x|nofilter }}")).expect_err("unknown filter");
    assert!(err.to_string().contains("report template"));
}

#[test]
fn costs_appear_in_html_and_drawing() {
    let case = common::case("saddle-16");
    let costs = ReportCosts {
        currency: "EUR".into(),
        total: 1234.5,
        per_sheet: vec![
            SheetCost {
                sheet: "L1-S1".into(),
                amount: 600.0,
            },
            SheetCost {
                sheet: "L1-S2".into(),
                amount: 634.5,
            },
        ],
    };
    let i18n = I18n::new();
    let data = report::data(&case.input(), Lang::De, &i18n, Some(costs));
    let page = html(&data, None).expect("html");
    assert!(page.contains("1234.50 EUR"), "{page}");
    assert!(page.contains("600.00 EUR"));
    let drawing = report::drawing(&data, Lang::De, &i18n);
    let all: Vec<String> = (0..drawing.pages.len())
        .flat_map(|i| page_texts(&drawing, i))
        .collect();
    assert!(all.iter().any(|t| t == "1234.50 EUR"), "{all:?}");
    // Without costs there is no section.
    let data = report_of(&case, Lang::De);
    assert!(data.costs.is_none());
    assert!(!html(&data, None).expect("html").contains("Kosten"));
}

#[test]
fn drawing_has_pages_with_page_numbers() {
    let i18n = I18n::new();
    for case in common::cases() {
        for (lang, of) in [(Lang::De, "Seite {} von {}"), (Lang::En, "Page {} of {}")] {
            let data = report::data(&case.input(), lang, &i18n, None);
            let drawing = report::drawing(&data, lang, &i18n);
            let n = drawing.pages.len();
            assert!(n >= 1, "{}", case.name);
            assert!(drawing.title.contains(&data.job.name));
            for (i, page) in drawing.pages.iter().enumerate() {
                assert!(
                    (page.size.w - 595.276).abs() < 1e-9 && (page.size.h - 841.89).abs() < 1e-9
                );
                let want =
                    of.replacen("{}", &(i + 1).to_string(), 1)
                        .replacen("{}", &n.to_string(), 1);
                assert!(
                    page_texts(&drawing, i).contains(&want),
                    "{}: page {i} lacks {want:?}",
                    case.name
                );
            }
            let first = page_texts(&drawing, 0);
            assert!(first.contains(&data.labels["title"]));
            assert!(first.contains(&data.job.name));
        }
    }
}

#[test]
fn drawing_breaks_pages_and_keeps_text_on_the_page() {
    let i18n = I18n::new();
    let case = common::case("saddle-16");
    let mut data = report_of(&case, Lang::De);
    let source = data.sources[0].clone();
    data.sources = (0..300)
        .map(|i| {
            let mut s = source.clone();
            s.name = format!(
                "datei-{i:03}-mit-einem-sehr-langen-namen-der-nicht-in-die-spalte-passt.pdf"
            );
            s
        })
        .collect();
    data.job.notes = "Zeile mit vielen Wörtern ".repeat(60);
    let drawing = report::drawing(&data, Lang::De, &i18n);
    assert!(drawing.pages.len() >= 5, "{} pages", drawing.pages.len());
    let n = drawing.pages.len();
    for (i, page) in drawing.pages.iter().enumerate() {
        assert!(page_texts(&drawing, i).contains(&format!("Seite {} von {n}", i + 1)));
        for item in &page.items {
            if let DrawItem::Text { at, .. } = item {
                assert!(at.y > 0.0 && at.y < page.size.h && at.x >= 0.0 && at.x < page.size.w);
            }
        }
    }
    // The heading row of the sources table is repeated after a page break.
    let all: Vec<Vec<String>> = (0..n).map(|i| page_texts(&drawing, i)).collect();
    let with_header = all
        .iter()
        .filter(|t| t.contains(&data.labels["col_sha256"]))
        .count();
    assert!(with_header >= 2, "{with_header}");
}

/// The case with one finding at every kind of location.
fn issues_everywhere(case: &common::Case) -> ImposedJob {
    let job = &case.job.job;
    let layout = job.layouts[0].id;
    let source = job.sources[0].id;
    let page = job.pages[0].id;
    let product = job.products[0].id;
    let part = job.products[0].parts[0].id;
    let slot = SlotKey {
        side: Side::Front,
        index: 2,
    };
    let locations = [
        IssueLoc::Job,
        IssueLoc::Source { id: source },
        IssueLoc::Page { id: page },
        IssueLoc::Product { id: product },
        IssueLoc::Part { id: part },
        IssueLoc::Layout { id: layout },
        IssueLoc::Sheet { layout, index: 1 },
        IssueLoc::Slot {
            layout,
            sheet: 0,
            slot,
        },
        IssueLoc::Mark {
            layout,
            id: MarkId(uuid::Uuid::from_u128(5)),
        },
        IssueLoc::Field {
            path: PropertyPath {
                target: EntityPath::Job,
                pointer: "/meta/name".into(),
            },
        },
    ];
    let mut imposed = case.imposed.clone();
    imposed.issues = locations
        .into_iter()
        .map(|loc| Issue::new(IssueCode::BleedMissing, loc))
        .collect();
    imposed
}

#[test]
fn issues_have_messages_in_both_languages_and_locations() {
    let case = common::case("saddle-16");
    let imposed = issues_everywhere(&case);
    let input = ExportInput {
        imposed: &imposed,
        ..case.input()
    };
    let i18n = I18n::new();
    let de = report::data(&input, Lang::De, &i18n, None);
    let en = report::data(&input, Lang::En, &i18n, None);
    assert_eq!(de.issues.len(), 10);
    for (a, b) in de.issues.iter().zip(&en.issues) {
        assert!(!a.message.is_empty() && !b.message.is_empty());
        assert!(!a.message.starts_with("issue-"), "{}", a.message);
        assert!(!a.location.is_empty() && !b.location.is_empty());
        assert_eq!(a.code, "W_BLEED_MISSING");
        assert_eq!(a.severity, "warning");
    }
    assert!(
        de.issues
            .iter()
            .zip(&en.issues)
            .any(|(a, b)| a.message != b.message)
    );
    assert_eq!(de.issues[0].severity_text, "Warnung");
    assert_eq!(en.issues[0].severity_text, "Warning");
    let locations: Vec<&str> = de.issues.iter().map(|i| i.location.as_str()).collect();
    assert_eq!(locations[0], "Auftrag");
    assert_eq!(locations[1], "Quelle source.pdf");
    assert_eq!(locations[2], "Seite 1");
    assert_eq!(locations[6], "Bogen L1-S2");
    assert_eq!(locations[7], "Bogen L1-S1, Nutzen 3");
    assert_eq!(locations[9], "Feld /meta/name");
    // The messages come through to both outputs.
    let page = html(&de, None).expect("html");
    assert!(page.contains(&de.issues[0].message));
    let drawing = report::drawing(&de, Lang::De, &i18n);
    let all: Vec<String> = (0..drawing.pages.len())
        .flat_map(|i| page_texts(&drawing, i))
        .collect();
    assert!(
        all.iter()
            .any(|t| t.starts_with(de.issues[0].message.split(' ').next().unwrap_or("")))
    );
}

#[test]
fn issues_of_the_cases_have_messages() {
    let i18n = I18n::new();
    let mut any_differs = false;
    for case in common::cases() {
        let de = report::data(&case.input(), Lang::De, &i18n, None);
        let en = report::data(&case.input(), Lang::En, &i18n, None);
        for (a, b) in de.issues.iter().zip(&en.issues) {
            assert!(!a.message.is_empty() && !b.message.is_empty());
            any_differs |= a.message != b.message;
        }
    }
    assert!(any_differs);
}

#[test]
fn report_is_deterministic() {
    let i18n = I18n::new();
    for case in common::cases() {
        let a = report::data(&case.input(), Lang::De, &i18n, None);
        let b = report::data(&case.input(), Lang::De, &i18n, None);
        assert_eq!(json(&a), json(&b), "{}", case.name);
        assert_eq!(html(&a, None).expect("html"), html(&b, None).expect("html"));
        assert_eq!(
            json(&report::drawing(&a, Lang::De, &i18n)),
            json(&report::drawing(&b, Lang::De, &i18n))
        );
    }
}
