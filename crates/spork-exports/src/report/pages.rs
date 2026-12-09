// SPDX-License-Identifier: GPL-3.0-or-later

//! The job report as A4 pages: a cursor that moves down the page, headings, key-value lines,
//! tables with wrapped cells, sheet blocks with their schemes, and the foot of every page.

use spork_geom::{Point, Size, Transform};
use spork_i18n::{I18n, Lang};
use spork_model::drawing::{Color, DrawItem, DrawPage, Drawing, Pen, TextAnchor};

use super::{ReportData, ReportSheet};
use crate::proof::draw::{fit_text, group, line, text, wrap_text};

/// A4 portrait in points.
const PAGE: Size = Size {
    w: 595.276,
    h: 841.89,
};
const MARGIN_X: f64 = 50.0;
const MARGIN_TOP: f64 = 56.0;
const MARGIN_BOTTOM: f64 = 60.0;
const CONTENT_W: f64 = PAGE.w - 2.0 * MARGIN_X;
/// Width of the label column of key-value lines.
const KEY_W: f64 = 120.0;
/// Horizontal distance between the schemes of the two sides of a sheet.
const SCHEME_STEP: f64 = 260.0;
const TEXT: f64 = 9.0;
const SMALL: f64 = 8.0;

/// A table column: share of the content width and heading.
struct Col<'a> {
    share: f64,
    title: &'a str,
}

struct Doc {
    pages: Vec<DrawPage>,
    /// Top of the free space on the last page.
    y: f64,
}

impl Doc {
    fn new() -> Self {
        let mut doc = Self {
            pages: Vec::new(),
            y: 0.0,
        };
        doc.new_page();
        doc
    }

    fn new_page(&mut self) {
        self.pages.push(DrawPage {
            size: PAGE,
            items: Vec::new(),
        });
        self.y = PAGE.h - MARGIN_TOP;
    }

    /// Starts a new page unless `height` fits below the cursor. Returns whether it did.
    fn ensure(&mut self, height: f64) -> bool {
        if self.y - height < MARGIN_BOTTOM {
            self.new_page();
            true
        } else {
            false
        }
    }

    fn add(&mut self, item: DrawItem) {
        if let Some(page) = self.pages.last_mut() {
            page.items.push(item);
        }
    }

    /// A line of text whose top lies at the cursor; the cursor does not move.
    fn put(&mut self, s: &str, x: f64, size: f64, bold: bool) {
        let at = Point::new(x, self.y - size);
        self.add(text(s, at, size, TextAnchor::Start, bold));
    }

    fn heading(&mut self, s: &str) {
        self.ensure(46.0);
        self.y -= 16.0;
        self.put(s, MARGIN_X, 12.0, true);
        self.y -= 17.0;
        self.rule();
        self.y -= 6.0;
    }

    fn rule(&mut self) {
        let pen = Pen::solid(Color::Gray { level: 0.5 }, 0.5);
        self.add(line(
            Point::new(MARGIN_X, self.y),
            Point::new(MARGIN_X + CONTENT_W, self.y),
            pen,
        ));
    }

    /// A label and its value; long values wrap.
    fn key_value(&mut self, key: &str, value: &str) {
        let lines = wrap_text(value, TEXT, CONTENT_W - KEY_W);
        let step = TEXT + 3.0;
        self.ensure(step * lines.len().max(1) as f64);
        self.put(&fit_text(key, TEXT, KEY_W - 6.0), MARGIN_X, TEXT, true);
        for l in &lines {
            self.put(l, MARGIN_X + KEY_W, TEXT, false);
            self.y -= step;
        }
        if lines.is_empty() {
            self.y -= step;
        }
    }

    fn paragraph(&mut self, s: &str) {
        let step = TEXT + 3.0;
        for l in wrap_text(s, TEXT, CONTENT_W) {
            self.ensure(step);
            self.put(&l, MARGIN_X, TEXT, false);
            self.y -= step;
        }
    }

    /// A table with a heading row that is repeated after a page break. Cells wrap.
    fn table(&mut self, cols: &[Col], rows: &[Vec<String>], size: f64) {
        let step = size + 2.5;
        let heading_row = |doc: &mut Self| {
            doc.ensure(step + 8.0);
            let mut x = MARGIN_X;
            for col in cols {
                let w = col.share * CONTENT_W;
                doc.put(&fit_text(col.title, size, w - 6.0), x, size, true);
                x += w;
            }
            doc.y -= step + 1.0;
            doc.rule();
            doc.y -= 3.0;
        };
        heading_row(self);
        for row in rows {
            let cells: Vec<Vec<String>> = cols
                .iter()
                .zip(row)
                .map(|(col, cell)| wrap_text(cell, size, col.share * CONTENT_W - 6.0))
                .collect();
            let n = cells.iter().map(Vec::len).max().unwrap_or(1).max(1);
            let height = step * n as f64 + 2.0;
            if self.ensure(height + step + 8.0) {
                heading_row(self);
            }
            let mut x = MARGIN_X;
            for (col, lines) in cols.iter().zip(&cells) {
                let mut y = self.y;
                for l in lines {
                    let at = Point::new(x, y - size);
                    self.add(text(l.as_str(), at, size, TextAnchor::Start, false));
                    y -= step;
                }
                x += col.share * CONTENT_W;
            }
            self.y -= height;
        }
        self.y -= 4.0;
    }

    /// Heading line, details and the schemes of one sheet.
    fn sheet(&mut self, data: &ReportData, sheet: &ReportSheet) {
        let label = |key: &str| data.labels.get(key).map_or("", String::as_str);
        let none = label("none");
        let scheme_h = sheet
            .sides
            .iter()
            .map(|s| s.scheme.size.h)
            .fold(0.0, f64::max);
        self.ensure(14.0 + 12.0 + 12.0 + scheme_h + 14.0);
        self.put(
            &fit_text(
                &format!("{}  {}", sheet.label, sheet.layout),
                10.0,
                CONTENT_W,
            ),
            MARGIN_X,
            10.0,
            true,
        );
        self.y -= 14.0;
        let part = sheet.part.as_deref().unwrap_or(none);
        let details = format!(
            "{}: {part}  ·  {}: {}  ·  {}: {}  ·  {}: {}  ·  {}: {}  ·  {}: {}",
            label("col_part"),
            label("col_work_style"),
            sheet.work_style,
            label("col_copies"),
            sheet.copies,
            label("col_run_length"),
            sheet.run_length,
            label("col_yield"),
            sheet.yield_per_sheet,
            label("col_sides"),
            sheet.side_count,
        );
        self.put(
            &fit_text(&details, SMALL, CONTENT_W),
            MARGIN_X,
            SMALL,
            false,
        );
        self.y -= 13.0;
        for (i, side) in sheet.sides.iter().enumerate() {
            let x = MARGIN_X + i as f64 * SCHEME_STEP;
            self.put(&fit_text(&side.name, SMALL, 230.0), x, SMALL, false);
            let top = self.y - 11.0;
            self.add(group(
                Transform::translate(x, top - side.scheme.size.h),
                side.scheme.items.clone(),
            ));
        }
        self.y -= 11.0 + scheme_h + 14.0;
    }
}

fn strings<const N: usize>(cells: [String; N]) -> Vec<String> {
    cells.into()
}

/// Builds the pages of the report.
pub(super) fn drawing(data: &ReportData, lang: Lang, i18n: &I18n) -> Drawing {
    let label = |key: &str| data.labels.get(key).map_or("", String::as_str);
    let none = label("none").to_owned();
    let mut doc = Doc::new();

    // Title.
    doc.put(label("title"), MARGIN_X, 20.0, true);
    doc.y -= 28.0;
    doc.put(
        &fit_text(&data.job.name, 13.0, CONTENT_W),
        MARGIN_X,
        13.0,
        false,
    );
    doc.y -= 18.0;
    let created = i18n.message(lang, "report-created", &[("time", data.created.as_str())]);
    let producer = i18n.message(
        lang,
        "report-producer",
        &[("producer", data.producer.as_str())],
    );
    doc.put(
        &fit_text(&format!("{created}  ·  {producer}"), SMALL, CONTENT_W),
        MARGIN_X,
        SMALL,
        false,
    );
    doc.y -= 12.0;

    // Job.
    doc.heading(label("section_job"));
    doc.key_value(label("job_name"), &data.job.name);
    doc.key_value(label("job_number"), &data.job.number);
    doc.key_value(label("job_customer"), &data.job.customer);
    doc.key_value(
        label("job_due"),
        data.job.due_date.as_deref().unwrap_or(&none),
    );
    if !data.job.notes.trim().is_empty() {
        doc.key_value(label("job_notes"), &data.job.notes);
    }

    // Parts.
    doc.heading(label("section_parts"));
    let rows: Vec<Vec<String>> = data
        .parts
        .iter()
        .map(|p| strings([p.product.clone(), p.part.clone(), p.pages.to_string()]))
        .collect();
    doc.table(
        &[
            Col {
                share: 0.4,
                title: label("col_product"),
            },
            Col {
                share: 0.4,
                title: label("col_part"),
            },
            Col {
                share: 0.2,
                title: label("col_pages"),
            },
        ],
        &rows,
        TEXT,
    );

    // Presses and paper.
    doc.heading(label("section_layouts"));
    let rows: Vec<Vec<String>> = data
        .layouts
        .iter()
        .map(|l| {
            let opt = |v: &Option<String>| v.clone().unwrap_or_else(|| none.clone());
            strings([
                format!("{} {}", l.signature, l.name),
                opt(&l.press),
                opt(&l.paper),
                opt(&l.size),
                opt(&l.weight),
                opt(&l.thickness),
            ])
        })
        .collect();
    doc.table(
        &[
            Col {
                share: 0.2,
                title: label("col_layout"),
            },
            Col {
                share: 0.2,
                title: label("col_press"),
            },
            Col {
                share: 0.2,
                title: label("col_paper"),
            },
            Col {
                share: 0.16,
                title: label("col_size"),
            },
            Col {
                share: 0.12,
                title: label("col_weight"),
            },
            Col {
                share: 0.12,
                title: label("col_thickness"),
            },
        ],
        &rows,
        SMALL,
    );

    // Sheets.
    doc.heading(label("section_sheets"));
    if data.sheets.is_empty() {
        doc.paragraph(label("no_sheets"));
    }
    for sheet in &data.sheets {
        doc.sheet(data, sheet);
    }

    // Signatures.
    doc.heading(label("section_signatures"));
    if data.signatures.is_empty() {
        doc.paragraph(label("no_signatures"));
    } else {
        let rows: Vec<Vec<String>> = data
            .signatures
            .iter()
            .map(|s| {
                strings([
                    s.number.to_string(),
                    s.part.clone(),
                    s.sheet.clone(),
                    s.fold_scheme.clone().unwrap_or_else(|| none.clone()),
                    s.pages.clone(),
                    s.blanks.to_string(),
                ])
            })
            .collect();
        doc.table(
            &[
                Col {
                    share: 0.1,
                    title: label("col_signature"),
                },
                Col {
                    share: 0.2,
                    title: label("col_part"),
                },
                Col {
                    share: 0.12,
                    title: label("col_sheet"),
                },
                Col {
                    share: 0.2,
                    title: label("col_fold_scheme"),
                },
                Col {
                    share: 0.28,
                    title: label("col_pages"),
                },
                Col {
                    share: 0.1,
                    title: label("col_blanks"),
                },
            ],
            &rows,
            SMALL,
        );
    }

    // Cut plans.
    doc.heading(label("section_cuts"));
    if data.cut_plans.is_empty() {
        doc.paragraph(label("no_cuts"));
    } else {
        let rows: Vec<Vec<String>> = data
            .cut_plans
            .iter()
            .map(|c| strings([c.sheets.clone(), c.cuts.to_string(), c.turns.to_string()]))
            .collect();
        doc.table(
            &[
                Col {
                    share: 0.6,
                    title: label("col_sheets"),
                },
                Col {
                    share: 0.2,
                    title: label("col_cuts"),
                },
                Col {
                    share: 0.2,
                    title: label("col_turns"),
                },
            ],
            &rows,
            TEXT,
        );
    }

    // Findings.
    doc.heading(label("section_issues"));
    if data.issues.is_empty() {
        doc.paragraph(label("no_issues"));
    } else {
        let rows: Vec<Vec<String>> = data
            .issues
            .iter()
            .map(|i| {
                strings([
                    i.severity_text.clone(),
                    i.code.clone(),
                    i.message.clone(),
                    i.location.clone(),
                ])
            })
            .collect();
        doc.table(
            &[
                Col {
                    share: 0.1,
                    title: label("col_severity"),
                },
                Col {
                    share: 0.2,
                    title: label("col_code"),
                },
                Col {
                    share: 0.45,
                    title: label("col_message"),
                },
                Col {
                    share: 0.25,
                    title: label("col_location"),
                },
            ],
            &rows,
            SMALL,
        );
    }

    // Statistics.
    doc.heading(label("section_stats"));
    let stats = &data.stats;
    for (key, value) in [
        ("stat_sheets", stats.sheets.to_string()),
        ("stat_plates", stats.plates.to_string()),
        ("stat_sides", stats.sides.to_string()),
        ("stat_utilization", stats.utilization.clone()),
        ("stat_waste", stats.waste.clone()),
        ("stat_cuts", stats.cuts.to_string()),
        ("stat_blank_pages", stats.blank_pages.to_string()),
        ("stat_signatures", stats.signatures.to_string()),
    ] {
        doc.key_value(label(key), &value);
    }

    // Costs.
    if let Some(costs) = &data.costs {
        doc.heading(label("section_costs"));
        let money = |amount: f64| format!("{} {}", super::money(amount), costs.currency);
        let mut rows: Vec<Vec<String>> = costs
            .per_sheet
            .iter()
            .map(|c| strings([c.sheet.clone(), money(c.amount)]))
            .collect();
        rows.push(strings([
            label("cost_total").to_owned(),
            money(costs.total),
        ]));
        doc.table(
            &[
                Col {
                    share: 0.6,
                    title: label("col_sheet"),
                },
                Col {
                    share: 0.4,
                    title: label("col_amount"),
                },
            ],
            &rows,
            TEXT,
        );
    }

    // Sources.
    doc.heading(label("section_sources"));
    let rows: Vec<Vec<String>> = data
        .sources
        .iter()
        .map(|s| strings([s.name.clone(), s.pages.to_string(), s.sha256.clone()]))
        .collect();
    doc.table(
        &[
            Col {
                share: 0.3,
                title: label("col_file"),
            },
            Col {
                share: 0.08,
                title: label("col_pages"),
            },
            Col {
                share: 0.62,
                title: label("col_sha256"),
            },
        ],
        &rows,
        7.0,
    );

    // Foot of every page.
    let total = doc.pages.len();
    for (i, page) in doc.pages.iter_mut().enumerate() {
        let number = (i + 1).to_string();
        let count = total.to_string();
        let of = i18n.message(
            lang,
            "report-page-of",
            &[("page", number.as_str()), ("pages", count.as_str())],
        );
        let y = MARGIN_BOTTOM - 28.0;
        page.items.push(text(
            fit_text(&data.job.name, SMALL, CONTENT_W - 120.0),
            Point::new(MARGIN_X, y),
            SMALL,
            TextAnchor::Start,
            false,
        ));
        page.items.push(text(
            of,
            Point::new(PAGE.w - MARGIN_X, y),
            SMALL,
            TextAnchor::End,
            false,
        ));
    }

    Drawing {
        title: format!("{} {}", label("title"), data.job.name),
        pages: doc.pages,
    }
}
