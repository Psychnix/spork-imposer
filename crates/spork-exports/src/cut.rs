// SPDX-License-Identifier: GPL-3.0-or-later

//! Cut data: guillotine CSV, DXF R12, SVG and the cut-plan drawing (spec section 6).
//!
//! Every function reads an [`ExportInput`] and leaves out what is missing instead of
//! failing; what was left out is reported as `W_EXPORT_INCOMPLETE` findings.

use std::fmt::Write as _;

use spork_geom::{Point, Rect, Side, Size};
use spork_i18n::{I18n, Lang};
use spork_model::drawing::{Color, DrawItem, DrawPage, Drawing, Pen, TextAnchor};
use spork_model::imposed::{Cut, CutPlan, ImposedSheet, Path, PathSeg, Surface};
use spork_model::{Issue, IssueLoc, SheetKey};

use crate::names::sheet_label;
use crate::num::{fixed, pt, to_mm};
use crate::{Export, ExportInput, Gaps};

/// Gap between sheets in a DXF file with all sheets side by side, in millimetres.
const DXF_SHEET_GAP_MM: f64 = 20.0;

// ---------------------------------------------------------------------------------------------
// Shared helpers

/// The sheet with `key`.
fn find_sheet<'a>(input: &ExportInput<'a>, key: &SheetKey) -> Option<&'a ImposedSheet> {
    input.imposed.sheets.iter().find(|s| s.id == *key)
}

/// The finished pieces of a surface: the distinct trim boxes of the placements that carry a
/// source page or a folio, in model order.
fn trims(surface: &Surface) -> Vec<Rect> {
    let mut out: Vec<Rect> = Vec::new();
    for p in surface
        .placements
        .iter()
        .filter(|p| p.source.is_some() || p.folio.is_some())
    {
        if !out.contains(&p.trim_rect) {
            out.push(p.trim_rect);
        }
    }
    out
}

/// The sides of a sheet that exist, with their names.
fn sides(sheet: &ImposedSheet) -> Vec<(Side, &'static str, &Surface)> {
    let mut out = vec![(Side::Front, "front", &sheet.front)];
    if let Some(back) = &sheet.back {
        out.push((Side::Back, "back", back));
    }
    out
}

// ---------------------------------------------------------------------------------------------
// CSV

/// A CSV field, quoted per RFC 4180 when it contains `;`, `"`, CR or LF.
fn csv_field(text: &str) -> String {
    if text.contains([';', '"', '\r', '\n']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

/// A measure in millimetres with two decimals; `-0.00` is written `0.00`.
fn csv_measure(points: f64) -> String {
    let text = format!("{:.2}", to_mm(points));
    if text == "-0.00" {
        "0.00".to_owned()
    } else {
        text
    }
}

/// The guillotine cut plans as CSV: header `sheet;cut;measure_mm;turn;waste`, one block of
/// rows per cut plan, CRLF line ends (also after the last row), `;` as separator.
#[must_use]
pub fn csv(input: &ExportInput<'_>) -> Export {
    let mut out = String::from("sheet;cut;measure_mm;turn;waste\r\n");
    let mut gaps = Gaps::new("CSV");
    if input.imposed.cut_plans.is_empty() {
        gaps.missing("cut_plan", IssueLoc::Job);
    }
    for plan in &input.imposed.cut_plans {
        let sheets = plan
            .sheets
            .iter()
            .map(|k| sheet_label(input.job, k))
            .collect::<Vec<_>>()
            .join(" ");
        let sheets = csv_field(&sheets);
        for cut in &plan.cuts {
            let _ = write!(
                out,
                "{sheets};{};{};{};{}\r\n",
                cut.number,
                csv_measure(cut.measure),
                u8::from(cut.turned),
                u8::from(cut.waste)
            );
        }
    }
    Export {
        bytes: out.into_bytes(),
        issues: gaps.into_issues(),
    }
}

// ---------------------------------------------------------------------------------------------
// DXF

/// How sheets are spread over DXF files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DxfMode {
    /// One file per sheet, suffix `L1-S1`.
    PerSheet,
    /// All sheets in one file, side by side with 20 mm between them, suffix `all`.
    SideBySide,
}

/// A DXF R12 file being written: group code and value on separate lines, LF line ends.
struct Dxf {
    text: String,
}

impl Dxf {
    fn pair(&mut self, code: u16, value: &str) {
        let _ = write!(self.text, "{code:>3}\n{value}\n");
    }

    fn section(&mut self, name: &str) {
        self.pair(0, "SECTION");
        self.pair(2, name);
    }

    fn end_section(&mut self) {
        self.pair(0, "ENDSEC");
    }

    fn point(&mut self, first_code: u16, x: f64, y: f64) {
        self.pair(first_code, &fixed(x, 3));
        self.pair(first_code + 10, &fixed(y, 3));
        self.pair(first_code + 20, "0");
    }

    fn line(&mut self, layer: &str, from: (f64, f64), to: (f64, f64)) {
        self.pair(0, "LINE");
        self.pair(8, layer);
        self.point(10, from.0, from.1);
        self.point(11, to.0, to.1);
    }

    /// A closed rectangle as `POLYLINE`, `VERTEX` ×4 and `SEQEND`.
    fn rect(&mut self, layer: &str, x0: f64, y0: f64, x1: f64, y1: f64) {
        self.pair(0, "POLYLINE");
        self.pair(8, layer);
        self.pair(66, "1");
        self.point(10, 0.0, 0.0);
        self.pair(70, "1");
        for (x, y) in [(x0, y0), (x1, y0), (x1, y1), (x0, y1)] {
            self.pair(0, "VERTEX");
            self.pair(8, layer);
            self.point(10, x, y);
        }
        self.pair(0, "SEQEND");
        self.pair(8, layer);
    }

    fn layer(&mut self, name: &str, color: u8) {
        self.pair(0, "LAYER");
        self.pair(2, name);
        self.pair(70, "0");
        self.pair(62, &color.to_string());
        self.pair(6, "CONTINUOUS");
    }
}

/// A point in millimetres, shifted right by `dx` millimetres.
fn mm_point(p: Point, dx: f64) -> (f64, f64) {
    (to_mm(p.x) + dx, to_mm(p.y))
}

/// One DXF file for `sheets`, which are shifted right by their offsets in millimetres.
fn dxf_file(sheets: &[(&ImposedSheet, f64)]) -> Vec<u8> {
    let mut min = (f64::MAX, f64::MAX);
    let mut max = (f64::MIN, f64::MIN);
    for (sheet, dx) in sheets {
        let r = sheet.paper_rect;
        min = (min.0.min(to_mm(r.x0) + dx), min.1.min(to_mm(r.y0)));
        max = (max.0.max(to_mm(r.x1) + dx), max.1.max(to_mm(r.y1)));
    }
    if sheets.is_empty() {
        min = (0.0, 0.0);
        max = (0.0, 0.0);
    }
    let mut d = Dxf {
        text: String::new(),
    };
    d.section("HEADER");
    d.pair(9, "$ACADVER");
    d.pair(1, "AC1009");
    d.pair(9, "$INSUNITS");
    d.pair(70, "4");
    d.pair(9, "$EXTMIN");
    d.point(10, min.0, min.1);
    d.pair(9, "$EXTMAX");
    d.point(10, max.0, max.1);
    d.end_section();

    d.section("TABLES");
    d.pair(0, "TABLE");
    d.pair(2, "LTYPE");
    d.pair(70, "1");
    d.pair(0, "LTYPE");
    d.pair(2, "CONTINUOUS");
    d.pair(70, "0");
    d.pair(3, "Solid line");
    d.pair(72, "65");
    d.pair(73, "0");
    d.pair(40, "0");
    d.pair(0, "ENDTAB");
    d.pair(0, "TABLE");
    d.pair(2, "LAYER");
    d.pair(70, "3");
    d.layer("CUT", 1);
    d.layer("FOLD", 3);
    d.layer("SHEET", 7);
    d.pair(0, "ENDTAB");
    d.end_section();

    d.section("ENTITIES");
    for (sheet, dx) in sheets {
        let r = sheet.paper_rect;
        let (x0, y0) = mm_point(Point::new(r.x0, r.y0), *dx);
        let (x1, y1) = mm_point(Point::new(r.x1, r.y1), *dx);
        d.rect("SHEET", x0, y0, x1, y1);
        for line in &sheet.front.cut_lines {
            d.line("CUT", mm_point(line.from, *dx), mm_point(line.to, *dx));
        }
        for t in trims(&sheet.front) {
            let (x0, y0) = mm_point(Point::new(t.x0, t.y0), *dx);
            let (x1, y1) = mm_point(Point::new(t.x1, t.y1), *dx);
            d.rect("CUT", x0, y0, x1, y1);
        }
        for fold in &sheet.front.fold_lines {
            d.line(
                "FOLD",
                mm_point(fold.line.from, *dx),
                mm_point(fold.line.to, *dx),
            );
        }
    }
    d.end_section();
    d.pair(0, "EOF");
    d.text.into_bytes()
}

/// DXF R12 files of the front sides: per sheet (suffix `L1-S1`) or all sheets side by side
/// (suffix `all`). Millimetres, origin at the lower left, layers `CUT`, `FOLD` and `SHEET`.
#[must_use]
pub fn dxf(input: &ExportInput<'_>, mode: DxfMode) -> Vec<(String, Export)> {
    let sheets = &input.imposed.sheets;
    match mode {
        DxfMode::PerSheet => sheets
            .iter()
            .map(|s| {
                let export = Export {
                    bytes: dxf_file(&[(s, 0.0)]),
                    issues: Vec::new(),
                };
                (sheet_label(input.job, &s.id), export)
            })
            .collect(),
        DxfMode::SideBySide => {
            let mut offset = 0.0;
            let mut placed = Vec::with_capacity(sheets.len());
            for s in sheets {
                placed.push((s, offset));
                offset += to_mm(s.paper_rect.width()) + DXF_SHEET_GAP_MM;
            }
            let export = Export {
                bytes: dxf_file(&placed),
                issues: Vec::new(),
            };
            vec![("all".to_owned(), export)]
        }
    }
}

// ---------------------------------------------------------------------------------------------
// SVG

const SVG_BLACK: &str = "#000000";
const SVG_CUT: &str = "#ff0000";
const SVG_FOLD: &str = "#00a000";

fn svg_rect(out: &mut String, r: Rect, stroke: &str, width: &str) {
    let _ = writeln!(
        out,
        "      <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"{width}\"/>",
        pt(r.x0),
        pt(r.y0),
        pt(r.width()),
        pt(r.height())
    );
}

fn svg_line(out: &mut String, line: &spork_model::imposed::Line, extra: &str, stroke: &str) {
    let _ = writeln!(
        out,
        "      <line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{stroke}\" stroke-width=\"0.5\"{extra}/>",
        pt(line.from.x),
        pt(line.from.y),
        pt(line.to.x),
        pt(line.to.y)
    );
}

fn svg_side(sheet: &ImposedSheet, surface: &Surface) -> Vec<u8> {
    let r = sheet.paper_rect;
    let (w, h) = (pt(r.x1), pt(r.y1));
    let mut out = String::new();
    let _ = writeln!(out, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    let _ = writeln!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}pt\" height=\"{h}pt\" viewBox=\"0 0 {w} {h}\">"
    );
    let _ = writeln!(out, "  <g transform=\"matrix(1 0 0 -1 0 {h})\">");
    out.push_str("    <g id=\"sheet\">\n");
    svg_rect(&mut out, r, SVG_BLACK, "0.5");
    out.push_str("    </g>\n");

    let pieces = trims(surface);
    if pieces.is_empty() {
        out.push_str("    <g id=\"pieces\"/>\n");
    } else {
        out.push_str("    <g id=\"pieces\">\n");
        for t in pieces {
            svg_rect(&mut out, t, SVG_BLACK, "0.25");
        }
        out.push_str("    </g>\n");
    }
    if surface.cut_lines.is_empty() {
        out.push_str("    <g id=\"cut\"/>\n");
    } else {
        out.push_str("    <g id=\"cut\">\n");
        for line in &surface.cut_lines {
            svg_line(&mut out, line, "", SVG_CUT);
        }
        out.push_str("    </g>\n");
    }
    if surface.fold_lines.is_empty() {
        out.push_str("    <g id=\"fold\"/>\n");
    } else {
        out.push_str("    <g id=\"fold\">\n");
        for fold in &surface.fold_lines {
            svg_line(&mut out, &fold.line, " stroke-dasharray=\"4 2\"", SVG_FOLD);
        }
        out.push_str("    </g>\n");
    }
    out.push_str("  </g>\n</svg>\n");
    out.into_bytes()
}

/// SVG files, one per sheet side that exists, suffix `L1-S1-front` or `L1-S1-back`. Units
/// are points; the y axis is flipped by one group. No text.
#[must_use]
pub fn svg(input: &ExportInput<'_>) -> Vec<(String, Export)> {
    let mut files = Vec::new();
    for sheet in &input.imposed.sheets {
        let label = sheet_label(input.job, &sheet.id);
        for (_, name, surface) in sides(sheet) {
            files.push((
                format!("{label}-{name}"),
                Export {
                    bytes: svg_side(sheet, surface),
                    issues: Vec::new(),
                },
            ));
        }
    }
    files
}

// ---------------------------------------------------------------------------------------------
// Cut-plan drawing

/// A4 landscape in points.
const PAGE: (f64, f64) = (841.89, 595.276);
const MARGIN: f64 = 28.35;
const BADGE_R: f64 = 5.5;
const ROW_H: f64 = 9.5;
const BLOCK_W: f64 = 250.0;
/// Table columns inside a block: right edges of number, measure, turned and waste.
const COLS: [f64; 4] = [28.0, 88.0, 150.0, 210.0];
const MAX_BLOCKS: usize = 3;
const BLOCK_ROWS: usize = 8;

const CUT_RED: Color = Color::Rgb {
    r: 0.85,
    g: 0.0,
    b: 0.0,
};
const TURN_FILL: Color = Color::Rgb {
    r: 1.0,
    g: 0.82,
    b: 0.35,
};
const WASTE_FILL: Color = Color::Gray { level: 0.86 };

fn round3(v: f64) -> f64 {
    let r = (v * 1000.0).round() / 1000.0;
    if r == 0.0 { 0.0 } else { r }
}

fn p(x: f64, y: f64) -> Point {
    Point::new(round3(x), round3(y))
}

fn rect_path(x0: f64, y0: f64, x1: f64, y1: f64) -> Path {
    Path::rect(Rect::new(round3(x0), round3(y0), round3(x1), round3(y1)))
}

fn circle_path(cx: f64, cy: f64, r: f64) -> Path {
    const K: f64 = 0.552_284_749_8;
    let k = K * r;
    Path(vec![
        PathSeg::MoveTo { to: p(cx + r, cy) },
        PathSeg::CurveTo {
            c1: p(cx + r, cy + k),
            c2: p(cx + k, cy + r),
            to: p(cx, cy + r),
        },
        PathSeg::CurveTo {
            c1: p(cx - k, cy + r),
            c2: p(cx - r, cy + k),
            to: p(cx - r, cy),
        },
        PathSeg::CurveTo {
            c1: p(cx - r, cy - k),
            c2: p(cx - k, cy - r),
            to: p(cx, cy - r),
        },
        PathSeg::CurveTo {
            c1: p(cx + k, cy - r),
            c2: p(cx + r, cy - k),
            to: p(cx + r, cy),
        },
        PathSeg::Close,
    ])
}

fn text_item(
    text: String,
    x: f64,
    y: f64,
    size: f64,
    anchor: TextAnchor,
    bold: bool,
    angle: f64,
) -> DrawItem {
    DrawItem::Text {
        text,
        at: p(x, y),
        size,
        angle,
        anchor,
        bold,
        color: Color::BLACK,
    }
}

fn stroke_item(path: Path, color: Color, width: f64, fill: Option<Color>) -> DrawItem {
    DrawItem::Path {
        path,
        stroke: Some(Pen::solid(color, width)),
        fill,
    }
}

/// Maps sheet points to page points.
struct Mapper {
    scale: f64,
    ox: f64,
    oy: f64,
}

impl Mapper {
    fn x(&self, x: f64) -> f64 {
        self.ox + self.scale * x
    }

    fn y(&self, y: f64) -> f64 {
        self.oy + self.scale * y
    }
}

fn plan_page(input: &ExportInput<'_>, plan: &CutPlan, lang: Lang, i18n: &I18n) -> DrawPage {
    let say = |id: &str, args: &[(&str, &str)]| i18n.message(lang, id, args);
    let (width, height) = PAGE;
    let mut items = Vec::new();

    // Header.
    let labels = plan
        .sheets
        .iter()
        .map(|k| sheet_label(input.job, k))
        .collect::<Vec<_>>()
        .join(" ");
    let name = &input.job.meta.name;
    items.push(text_item(
        say("cutplan-title", &[("job", name)]),
        MARGIN,
        height - MARGIN - 12.0,
        14.0,
        TextAnchor::Start,
        true,
        0.0,
    ));
    items.push(text_item(
        say("cutplan-sheets", &[("sheets", &labels)]),
        MARGIN,
        height - MARGIN - 27.0,
        9.0,
        TextAnchor::Start,
        false,
        0.0,
    ));
    items.push(text_item(
        format!(
            "{}    {}",
            say("cutplan-cuts", &[("count", &plan.cuts.len().to_string())]),
            say("cutplan-turns", &[("count", &plan.turns.to_string())])
        ),
        MARGIN,
        height - MARGIN - 40.0,
        9.0,
        TextAnchor::Start,
        false,
        0.0,
    ));

    // Legend at the right of the header.
    let lx = width - MARGIN - 190.0;
    let ly = height - MARGIN - 12.0;
    let legend = [
        ("cutplan-legend-piece", Color::WHITE),
        ("cutplan-legend-waste", WASTE_FILL),
        ("cutplan-legend-turn", TURN_FILL),
    ];
    for (n, (id, fill)) in legend.iter().enumerate() {
        let y = ly - 13.0 * n as f64;
        let swatch = if n == 2 {
            circle_path(lx + 5.0, y + 3.0, 4.5)
        } else {
            rect_path(lx, y - 1.0, lx + 10.0, y + 7.0)
        };
        items.push(stroke_item(swatch, Color::BLACK, 0.4, Some(*fill)));
        items.push(text_item(
            say(id, &[]),
            lx + 16.0,
            y,
            8.0,
            TextAnchor::Start,
            false,
            0.0,
        ));
    }

    // Table geometry, bottom up.
    let n = plan.cuts.len();
    let blocks = n.div_ceil(BLOCK_ROWS).clamp(1, MAX_BLOCKS);
    let rows = n.div_ceil(blocks).max(1);
    let table_h = (rows as f64 + 1.0) * ROW_H + 6.0;
    let table_top = MARGIN + table_h;

    // Sheet drawing area.
    let area_x0 = MARGIN + BADGE_R * 2.0 + 4.0;
    let area_x1 = width - MARGIN;
    let area_y0 = table_top + 8.0;
    let area_y1 = height - MARGIN - 50.0 - BADGE_R * 2.0 - 4.0;

    let sheet = plan.sheets.first().and_then(|k| find_sheet(input, k));
    if let Some(sheet) = sheet {
        let paper = sheet.paper_rect;
        let (aw, ah) = (area_x1 - area_x0, (area_y1 - area_y0).max(20.0));
        let scale = (aw / paper.width()).min(ah / paper.height()).min(2.0);
        let map = Mapper {
            scale,
            ox: area_x0 + (aw - paper.width() * scale) / 2.0 - paper.x0 * scale,
            oy: area_y1 - paper.height() * scale - paper.y0 * scale,
        };
        // Paper as waste, pieces on top.
        items.push(stroke_item(
            rect_path(
                map.x(paper.x0),
                map.y(paper.y0),
                map.x(paper.x1),
                map.y(paper.y1),
            ),
            Color::BLACK,
            0.8,
            Some(WASTE_FILL),
        ));
        for t in trims(&sheet.front) {
            items.push(stroke_item(
                rect_path(map.x(t.x0), map.y(t.y0), map.x(t.x1), map.y(t.y1)),
                Color::Gray { level: 0.35 },
                0.4,
                Some(Color::WHITE),
            ));
        }
        for cut in &plan.cuts {
            cut_items(&mut items, &map, paper, cut);
        }
    }

    // Table.
    let y = MARGIN + table_h - ROW_H - 2.0;
    let headers = [
        "cutplan-col-number",
        "cutplan-col-measure",
        "cutplan-col-turn",
        "cutplan-col-waste",
    ];
    for b in 0..blocks {
        let bx = MARGIN + BLOCK_W * b as f64;
        for (col, id) in headers.iter().enumerate() {
            items.push(text_item(
                say(id, &[]),
                bx + COLS[col],
                y,
                7.0,
                TextAnchor::End,
                true,
                0.0,
            ));
        }
        items.push(stroke_item(
            Path::line(p(bx, y - 2.5), p(bx + COLS[3], y - 2.5)),
            Color::BLACK,
            0.4,
            None,
        ));
    }
    let yes = say("cutplan-yes", &[]);
    let no = say("cutplan-no", &[]);
    for (i, cut) in plan.cuts.iter().enumerate() {
        let (b, r) = (i / rows, i % rows);
        let bx = MARGIN + BLOCK_W * b as f64;
        let ry = y - ROW_H * (r as f64 + 1.0) - 1.0;
        let cells = [
            cut.number.to_string(),
            fixed(to_mm(cut.measure), 2),
            if cut.turned { yes.clone() } else { no.clone() },
            if cut.waste { yes.clone() } else { no.clone() },
        ];
        for (col, cell) in cells.into_iter().enumerate() {
            items.push(text_item(
                cell,
                bx + COLS[col],
                ry,
                7.0,
                TextAnchor::End,
                false,
                0.0,
            ));
        }
    }
    DrawPage {
        size: Size::new(width, height),
        items,
    }
}

/// The line, badge and measure of one cut.
fn cut_items(items: &mut Vec<DrawItem>, map: &Mapper, paper: Rect, cut: &Cut) {
    let (a, b) = (cut.line.from, cut.line.to);
    let (x0, y0, x1, y1) = (map.x(a.x), map.y(a.y), map.x(b.x), map.y(b.y));
    items.push(stroke_item(
        Path::line(p(x0, y0), p(x1, y1)),
        CUT_RED,
        0.6,
        None,
    ));
    let vertical = (b.x - a.x).abs() < (b.y - a.y).abs();
    let (bx, by) = if vertical {
        (x0, map.y(paper.y1) + BADGE_R + 2.0)
    } else {
        (map.x(paper.x0) - BADGE_R - 2.0, y0)
    };
    let fill = if cut.turned { TURN_FILL } else { Color::WHITE };
    items.push(stroke_item(
        circle_path(bx, by, BADGE_R),
        Color::BLACK,
        0.5,
        Some(fill),
    ));
    items.push(text_item(
        cut.number.to_string(),
        bx,
        by - 2.3,
        6.5,
        TextAnchor::Middle,
        true,
        0.0,
    ));
    let measure = fixed(to_mm(cut.measure), 2);
    let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    if vertical {
        items.push(text_item(
            measure,
            mx + 2.2,
            my,
            5.0,
            TextAnchor::Middle,
            false,
            90.0,
        ));
    } else {
        items.push(text_item(
            measure,
            mx,
            my + 1.8,
            5.0,
            TextAnchor::Middle,
            false,
            0.0,
        ));
    }
}

/// The cut plans as a drawing: one A4 landscape page per cut plan with the sheet, its pieces
/// and waste, every cut as a line with a numbered badge and its measure in millimetres,
/// turned cuts marked, a header and a table of all cuts. Without a cut plan the drawing has
/// no page and the findings say so.
#[must_use]
pub fn plan_drawing(input: &ExportInput<'_>, lang: Lang, i18n: &I18n) -> (Drawing, Vec<Issue>) {
    let mut gaps = Gaps::new("cut plan");
    if input.imposed.cut_plans.is_empty() {
        gaps.missing("cut_plan", IssueLoc::Job);
    }
    let pages = input
        .imposed
        .cut_plans
        .iter()
        .map(|plan| plan_page(input, plan, lang, i18n))
        .collect();
    let title = i18n.message(lang, "cutplan-title", &[("job", &input.job.meta.name)]);
    (Drawing { title, pages }, gaps.into_issues())
}
