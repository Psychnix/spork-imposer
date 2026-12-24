// SPDX-License-Identifier: GPL-3.0-or-later

//! What the panel "Statistik & Kosten" computes, without drawing
//! (`docs/specs/ui/panels-domain.md` 12): the texts of the figures, the run lengths per layout and
//! the table that goes to the clipboard.

use std::fmt::Write as _;

use spork_geom::DecimalStyle;
use spork_model::LayoutId;
use spork_session::SheetSummary;

/// Metres of one point.
const METRES_PER_PT: f64 = 0.0254 / 72.0;

fn localized(number: String, style: DecimalStyle) -> String {
    match style {
        DecimalStyle::Comma => number.replace('.', ","),
        DecimalStyle::Point => number,
    }
}

/// A share of 0 to 1 in percent with one place: `87,3 %` in German, `87.3%` in English.
#[must_use]
pub fn percent(share: f64, style: DecimalStyle) -> String {
    let number = localized(format!("{:.1}", share * 100.0), style);
    match style {
        DecimalStyle::Comma => format!("{number} %"),
        DecimalStyle::Point => format!("{number}%"),
    }
}

/// An area given in square points, in square metres with two places.
#[must_use]
pub fn square_metres(pt2: f64, style: DecimalStyle) -> String {
    let metres = pt2 * METRES_PER_PT * METRES_PER_PT;
    format!("{} m²", localized(format!("{metres:.2}"), style))
}

/// The run lengths of the sheets of one layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunRow {
    /// The layout.
    pub layout: LayoutId,
    /// Its press sheets.
    pub sheets: usize,
    /// The smallest and largest run per sheet.
    pub copies: (u64, u64),
    /// The smallest and largest number of sheets to print with spoilage per sheet.
    pub run_length: (u64, u64),
    /// Sheets to print with spoilage, over all sheets of the layout.
    pub total: u64,
}

/// The rows of the run lengths, one per layout in the order the layouts first appear.
#[must_use]
pub fn run_rows(sheets: &[SheetSummary]) -> Vec<RunRow> {
    let mut rows: Vec<RunRow> = Vec::new();
    for sheet in sheets {
        let (copies, run) = (sheet.copies, sheet.run_length);
        match rows.iter_mut().find(|row| row.layout == sheet.id.layout) {
            Some(row) => {
                row.sheets += 1;
                row.copies = (row.copies.0.min(copies), row.copies.1.max(copies));
                row.run_length = (row.run_length.0.min(run), row.run_length.1.max(run));
                row.total = row.total.saturating_add(run);
            }
            None => rows.push(RunRow {
                layout: sheet.id.layout,
                sheets: 1,
                copies: (copies, copies),
                run_length: (run, run),
                total: run,
            }),
        }
    }
    rows
}

/// One number when all sheets have the same, else `min–max`.
#[must_use]
pub fn range((min, max): (u64, u64)) -> String {
    if min == max {
        min.to_string()
    } else {
        format!("{min}–{max}")
    }
}

/// The text of the clipboard, tab separated: a line `name value` per figure, then the header of
/// the run lengths and a line per layout.
#[must_use]
pub fn tsv(figures: &[(String, String)], header: &[String], rows: &[Vec<String>]) -> String {
    // A tab or line break in a name would break the table.
    let cell = |text: &str| text.replace(['\t', '\r', '\n'], " ");
    let mut text = String::new();
    for (name, value) in figures {
        let _ = writeln!(text, "{}\t{}", cell(name), cell(value));
    }
    for line in std::iter::once(header).chain(rows.iter().map(Vec::as_slice)) {
        let cells: Vec<String> = line.iter().map(|c| cell(c)).collect();
        let _ = writeln!(text, "{}", cells.join("\t"));
    }
    text
}

#[cfg(test)]
mod tests {
    use spork_model::imposed::SheetKey;
    use spork_model::layout::WorkStyle;

    use super::*;

    #[test]
    fn figures_are_written_per_language() {
        assert_eq!(percent(0.873, DecimalStyle::Comma), "87,3 %");
        assert_eq!(percent(0.873, DecimalStyle::Point), "87.3%");
        assert_eq!(percent(1.0, DecimalStyle::Point), "100.0%");
        // One square metre in square points.
        let pt2 = (72.0 / 0.0254_f64).powi(2);
        assert_eq!(square_metres(pt2, DecimalStyle::Comma), "1,00 m²");
        assert_eq!(square_metres(pt2 * 2.5, DecimalStyle::Point), "2.50 m²");
    }

    fn layout(n: u128) -> LayoutId {
        LayoutId::from(uuid::Uuid::from_u128(n))
    }

    fn sheet(of: u128, index: u32, copies: u64, run_length: u64) -> SheetSummary {
        SheetSummary {
            id: SheetKey {
                layout: layout(of),
                index,
            },
            position: index,
            part: None,
            index_in_part: index,
            copies,
            run_length,
            work_style: WorkStyle::default(),
            paper_rect: spork_geom::Rect::default(),
            plate_rect: None,
            back: false,
            yield_per_sheet: 1,
            variable: false,
            issues: Default::default(),
        }
    }

    #[test]
    fn run_lengths_are_grouped_by_layout_in_order_of_appearance() {
        let rows = run_rows(&[
            sheet(2, 0, 100, 110),
            sheet(1, 0, 5, 6),
            sheet(2, 1, 100, 120),
        ]);
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0],
            RunRow {
                layout: layout(2),
                sheets: 2,
                copies: (100, 100),
                run_length: (110, 120),
                total: 230,
            }
        );
        assert_eq!(rows[1].layout, layout(1));
        assert_eq!(range(rows[0].copies), "100");
        assert_eq!(range(rows[0].run_length), "110–120");
        assert!(run_rows(&[]).is_empty());
    }

    #[test]
    fn the_clipboard_text_is_tab_separated() {
        let text = tsv(
            &[("Sheets".into(), "4".into())],
            &["Layout".into(), "Total".into()],
            &[vec!["A\tB".into(), "9".into()]],
        );
        assert_eq!(text, "Sheets\t4\nLayout\tTotal\nA B\t9\n");
    }
}
