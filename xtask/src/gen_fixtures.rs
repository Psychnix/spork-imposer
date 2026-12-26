// SPDX-License-Identifier: GPL-3.0-or-later

//! `gen-fixtures`: deterministic synthetic test PDFs for imposition tests.
//!
//! Every page shows its trim/bleed frame, a large page number, a head arrow, a QR code with a
//! payload identifying document and page, and a small label. Output is byte-identical on every
//! run and OS: no dates, a fixed document ID, numbers rounded to at most four decimals.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use pdf_writer::{Name, Pdf, Rect, Ref};
use qrcodegen::{QrCode, QrCodeEcc};
use serde_json::{Value, json};

/// Points per millimetre.
const PT_PER_MM: f64 = 72.0 / 25.4;
/// Points per inch.
const PT_PER_INCH: f64 = 72.0;
/// Width of one digit in Helvetica-Bold, in em.
const DIGIT_EM: f64 = 0.556;

/// A box as `[llx, lly, urx, ury]` in PDF units.
type Box4 = [f64; 4];

/// Command line options of `gen-fixtures`.
#[derive(Debug, clap::Args)]
pub struct Args {
    /// Output directory (default: `fixtures/generated/`).
    #[arg(long)]
    out: Option<PathBuf>,
    /// Generate only the fixture with this name.
    #[arg(long)]
    only: Option<String>,
}

/// Rounds to four decimals.
fn round4(v: f64) -> f64 {
    let r = (v * 10_000.0).round() / 10_000.0;
    if r == 0.0 { 0.0 } else { r }
}

/// Formats a number with at most four decimals and no trailing zeros (`-0` becomes `0`).
fn fmt_num(v: f64) -> String {
    let mut s = format!("{:.4}", round4(v));
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" { "0".to_owned() } else { s }
}

fn mm(v: f64) -> f64 {
    v * PT_PER_MM
}

/// Where the boxes of a page go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Layout {
    /// MediaBox only, no bleed.
    Plain,
    /// MediaBox = BleedBox, TrimBox set.
    Bleed,
    /// Slug area around the BleedBox, CropBox = BleedBox.
    Slug,
}

/// One page of a fixture.
#[derive(Debug, Clone)]
pub(crate) struct PageSpec {
    media: Box4,
    crop: Option<Box4>,
    bleed: Option<Box4>,
    trim: Option<Box4>,
    rotate: i32,
    user_unit: Option<f64>,
    /// Human readable format used in the label.
    format: String,
    /// Factor from physical millimetres/points to PDF units (0.5 with `/UserUnit 2`).
    scale: f64,
}

impl PageSpec {
    /// Builds a page from its trim size in points (physical), bleed in points and layout.
    fn new(format: &str, trim_w: f64, trim_h: f64, bleed: f64, layout: Layout) -> Self {
        let mut page = Self::scaled(format, trim_w, trim_h, bleed, layout, 1.0);
        page.user_unit = None;
        page
    }

    fn scaled(
        format: &str,
        trim_w: f64,
        trim_h: f64,
        bleed: f64,
        layout: Layout,
        scale: f64,
    ) -> Self {
        let (w, h, b) = (trim_w * scale, trim_h * scale, bleed * scale);
        let rect =
            |x: f64, y: f64, w: f64, h: f64| [round4(x), round4(y), round4(x + w), round4(y + h)];
        let (media, crop, bleed_box, trim) = match layout {
            Layout::Plain => (rect(0.0, 0.0, w, h), None, None, None),
            Layout::Bleed => (
                rect(0.0, 0.0, w + 2.0 * b, h + 2.0 * b),
                None,
                Some(rect(0.0, 0.0, w + 2.0 * b, h + 2.0 * b)),
                Some(rect(b, b, w, h)),
            ),
            Layout::Slug => {
                let slug = mm(10.0) * scale;
                let bleed_rect = rect(slug, slug, w + 2.0 * b, h + 2.0 * b);
                (
                    rect(0.0, 0.0, w + 2.0 * (b + slug), h + 2.0 * (b + slug)),
                    Some(bleed_rect),
                    Some(bleed_rect),
                    Some(rect(slug + b, slug + b, w, h)),
                )
            }
        };
        Self {
            media,
            crop,
            bleed: bleed_box,
            trim,
            rotate: 0,
            user_unit: Some(1.0 / scale),
            format: format.to_owned(),
            scale,
        }
    }

    fn with_rotate(mut self, degrees: i32) -> Self {
        self.rotate = degrees;
        self
    }

    /// The finished page (TrimBox, or the MediaBox if there is none).
    fn trim_rect(&self) -> Box4 {
        self.trim.unwrap_or(self.media)
    }

    /// The QR code with its quiet zone: 22 mm wide, at most 40 % of the shorter trim edge,
    /// 5 mm from the lower-left trim corner. Row 0 of the code is at the top (+y).
    fn qr_rect(&self) -> Box4 {
        let [tx0, ty0, tx1, ty1] = self.trim_rect();
        let unit = |v: f64| mm(v) * self.scale;
        let width = unit(22.0).min(0.4 * (tx1 - tx0).min(ty1 - ty0));
        let (x, y) = (tx0 + unit(5.0), ty0 + unit(5.0));
        [x, y, x + width, y + width]
    }
}

/// A named fixture: a list of pages.
#[derive(Debug)]
pub(crate) struct Fixture {
    pub(crate) name: &'static str,
    pub(crate) pages: Vec<PageSpec>,
}

pub(crate) fn mm_page(
    format: &str,
    w_mm: f64,
    h_mm: f64,
    bleed_mm: f64,
    layout: Layout,
) -> PageSpec {
    PageSpec::new(format, mm(w_mm), mm(h_mm), mm(bleed_mm), layout)
}

pub(crate) fn repeat(page: &PageSpec, n: usize) -> Vec<PageSpec> {
    vec![page.clone(); n]
}

/// All fixtures in manifest order.
fn fixtures() -> Vec<Fixture> {
    let a5 = mm_page("A5 148x210mm", 148.0, 210.0, 3.0, Layout::Bleed);
    let userunit_page = PageSpec::scaled(
        "A5 148x210mm",
        mm(148.0),
        mm(210.0),
        mm(3.0),
        Layout::Bleed,
        0.5,
    );
    let mixed_cycle = [
        mm_page("A4 210x297mm", 210.0, 297.0, 3.0, Layout::Bleed),
        a5.clone(),
        mm_page("A5 landscape 210x148mm", 210.0, 148.0, 3.0, Layout::Bleed),
        PageSpec::new(
            "US Letter 8.5x11in",
            8.5 * PT_PER_INCH,
            11.0 * PT_PER_INCH,
            mm(3.0),
            Layout::Bleed,
        ),
    ];
    vec![
        Fixture {
            name: "a4-plain",
            pages: repeat(
                &mm_page("A4 210x297mm", 210.0, 297.0, 0.0, Layout::Plain),
                8,
            ),
        },
        Fixture {
            name: "a5-bleed3",
            pages: repeat(&a5, 16),
        },
        Fixture {
            name: "a6-bleed3-cropbox",
            pages: repeat(&mm_page("A6 105x148mm", 105.0, 148.0, 3.0, Layout::Slug), 8),
        },
        Fixture {
            name: "a7-bleed2",
            pages: repeat(&mm_page("A7 74x105mm", 74.0, 105.0, 2.0, Layout::Bleed), 4),
        },
        Fixture {
            name: "a3-bleed5",
            pages: repeat(
                &mm_page("A3 297x420mm", 297.0, 420.0, 5.0, Layout::Bleed),
                4,
            ),
        },
        Fixture {
            name: "us-letter-bleed",
            pages: repeat(
                &PageSpec::new(
                    "US Letter 8.5x11in",
                    8.5 * PT_PER_INCH,
                    11.0 * PT_PER_INCH,
                    0.125 * PT_PER_INCH,
                    Layout::Bleed,
                ),
                8,
            ),
        },
        Fixture {
            name: "business-card",
            pages: repeat(
                &mm_page("Business card 85x55mm", 85.0, 55.0, 2.0, Layout::Bleed),
                2,
            ),
        },
        Fixture {
            name: "rotate-0-90-180-270",
            pages: [0, 90, 180, 270]
                .iter()
                .map(|&r| a5.clone().with_rotate(r))
                .collect(),
        },
        Fixture {
            name: "userunit-2",
            pages: repeat(&userunit_page, 2),
        },
        Fixture {
            name: "mixed-formats",
            pages: (0..8).map(|i| mixed_cycle[i % 4].clone()).collect(),
        },
        Fixture {
            name: "book-1024",
            pages: repeat(&a5, 1024),
        },
    ]
}

/// QR payload of a page (`page` is 1-based).
fn qr_payload(doc: &str, page: usize, count: usize) -> String {
    format!("SPORK1;doc={doc};p={page};n={count}")
}

/// The QR code of a page: error correction M, smallest version that fits.
fn qr_code(doc: &str, page: usize, count: usize) -> QrCode {
    QrCode::encode_text(&qr_payload(doc, page, count), QrCodeEcc::Medium)
        .expect("payload fits a QR code")
}

/// Merges horizontal runs of dark modules into `(start, length)` pairs.
fn merge_runs(row: &[bool]) -> Vec<(usize, usize)> {
    let mut runs = Vec::new();
    let mut start = None;
    for (i, &dark) in row.iter().enumerate() {
        match (dark, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                runs.push((s, i - s));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        runs.push((s, row.len() - s));
    }
    runs
}

/// Escapes a string for a PDF literal string (input is ASCII).
fn pdf_escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if matches!(c, '(' | ')' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn push_rect(out: &mut String, x: f64, y: f64, w: f64, h: f64) {
    let _ = writeln!(
        out,
        "{} {} {} {} re",
        fmt_num(x),
        fmt_num(y),
        fmt_num(w),
        fmt_num(h)
    );
}

/// Builds the content stream of one page.
fn page_content(doc: &str, page_no: usize, count: usize, spec: &PageSpec) -> String {
    let s = spec.scale;
    let unit = |v: f64| mm(v) * s;
    let [tx0, ty0, tx1, ty1] = spec.trim_rect();
    let (tw, th) = (tx1 - tx0, ty1 - ty0);
    let mut c = String::new();

    // 1. Bleed frame or trim stroke.
    if let Some([bx0, by0, bx1, by1]) = spec.bleed {
        c.push_str("0 1 0 0 k\n");
        push_rect(&mut c, bx0, by0, bx1 - bx0, by1 - by0);
        c.push_str("f\n0 0 0 0 k\n");
        push_rect(&mut c, tx0, ty0, tw, th);
        c.push_str("f\n");
    } else {
        let _ = writeln!(c, "{} w\n0 0 0 1 K", fmt_num(0.5 * s));
        push_rect(&mut c, tx0, ty0, tw, th);
        c.push_str("S\n");
    }

    // 2. Page number: large, but inside the trim even with four digits, so that the edges stay
    // white inside and magenta outside.
    let number = page_no.to_string();
    let digits = number.len() as f64;
    let size = (0.35 * th).min(0.9 * tw / (DIGIT_EM * digits));
    let text_w = DIGIT_EM * size * digits;
    let _ = writeln!(
        c,
        "0 0 0 1 k\nBT\n/F1 {} Tf\n{} {} Td\n({number}) Tj\nET",
        fmt_num(size),
        fmt_num(tx0 + (tw - text_w) / 2.0),
        fmt_num(ty0 + th / 2.0 - 0.36 * size),
    );

    // 3. Head arrow.
    let cx = tx0 + tw / 2.0;
    let tip_y = ty1 - unit(6.0);
    let base_y = tip_y - unit(10.0);
    let _ = writeln!(
        c,
        "{} {} m\n{} {} l\n{} {} l\nf",
        fmt_num(cx),
        fmt_num(tip_y),
        fmt_num(cx + unit(6.0)),
        fmt_num(base_y),
        fmt_num(cx - unit(6.0)),
        fmt_num(base_y),
    );

    // 4. QR code.
    let qr = qr_code(doc, page_no, count);
    let modules = usize::try_from(qr.size()).expect("positive size");
    let total = modules + 8;
    let [qx, qy, qx1, _] = spec.qr_rect();
    let qr_w = qx1 - qx;
    let module = qr_w / total as f64;
    c.push_str("0 0 0 0 k\n");
    push_rect(&mut c, qx, qy, qr_w, qr_w);
    c.push_str("f\n0 0 0 1 k\n");
    for row in 0..modules {
        let line: Vec<bool> = (0..modules)
            .map(|col| qr.get_module(col as i32, row as i32))
            .collect();
        let y = qy + (total - 5 - row) as f64 * module;
        for (start, len) in merge_runs(&line) {
            push_rect(
                &mut c,
                qx + (start + 4) as f64 * module,
                y,
                len as f64 * module,
                module,
            );
        }
    }
    c.push_str("f\n");

    // 5. Label.
    let label = format!("{doc} - p {page_no}/{count} - {}", spec.format);
    let _ = writeln!(
        c,
        "0 0 0 1 k\nBT\n/F2 {} Tf\n{} {} Td\n({}) Tj\nET",
        fmt_num(6.0 * s),
        fmt_num(qx + qr_w + unit(2.0)),
        fmt_num(ty0 + unit(5.0)),
        pdf_escape(&label),
    );
    c
}

/// FNV-1a 64 bit hash.
fn fnv1a(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// Document ID derived from the fixture name (both halves identical in length: 16 bytes).
fn file_id(name: &str) -> (Vec<u8>, Vec<u8>) {
    let a = fnv1a(name.as_bytes());
    let b = fnv1a(format!("{name}#spork").as_bytes());
    let mut id = a.to_be_bytes().to_vec();
    id.extend_from_slice(&b.to_be_bytes());
    (id.clone(), id)
}

fn pdf_rect(b: Box4) -> Rect {
    Rect::new(b[0] as f32, b[1] as f32, b[2] as f32, b[3] as f32)
}

/// Serializes one fixture to PDF bytes.
pub(crate) fn build_pdf(fixture: &Fixture) -> Vec<u8> {
    let count = fixture.pages.len();
    let mut pdf = Pdf::new();
    pdf.set_file_id(file_id(fixture.name));
    let (catalog, tree, f1, f2) = (Ref::new(1), Ref::new(2), Ref::new(3), Ref::new(4));
    pdf.catalog(catalog).pages(tree);
    let page_ref = |i: usize| Ref::new(5 + 2 * i as i32);
    let content_ref = |i: usize| Ref::new(6 + 2 * i as i32);
    pdf.pages(tree)
        .kids((0..count).map(page_ref))
        .count(count as i32);
    pdf.type1_font(f1).base_font(Name(b"Helvetica-Bold"));
    pdf.type1_font(f2).base_font(Name(b"Helvetica"));

    for (i, spec) in fixture.pages.iter().enumerate() {
        let mut page = pdf.page(page_ref(i));
        page.parent(tree).media_box(pdf_rect(spec.media));
        if let Some(b) = spec.crop {
            page.crop_box(pdf_rect(b));
        }
        if let Some(b) = spec.bleed {
            page.bleed_box(pdf_rect(b));
        }
        if let Some(b) = spec.trim {
            page.trim_box(pdf_rect(b));
        }
        if spec.rotate != 0 {
            page.rotate(spec.rotate);
        }
        if let Some(u) = spec.user_unit.filter(|u| (*u - 1.0).abs() > f64::EPSILON) {
            page.user_unit(u as f32);
        }
        page.contents(content_ref(i));
        page.resources()
            .fonts()
            .pair(Name(b"F1"), f1)
            .pair(Name(b"F2"), f2);
        drop(page);
        let content = page_content(fixture.name, i + 1, count, spec);
        pdf.stream(content_ref(i), content.as_bytes());
    }
    pdf.finish()
}

fn box_json(b: Option<Box4>) -> Value {
    b.map_or(Value::Null, |b| json!(b.map(round4)))
}

fn manifest_entry(fixture: &Fixture) -> Value {
    let count = fixture.pages.len();
    let pages: Vec<Value> = fixture
        .pages
        .iter()
        .enumerate()
        .map(|(i, p)| {
            json!({
                "media": p.media.map(round4),
                "crop": box_json(p.crop),
                "bleed": box_json(p.bleed),
                "trim": box_json(p.trim),
                "rotate": p.rotate,
                "user_unit": p.user_unit.map_or(1.0, round4),
                "qr": qr_payload(fixture.name, i + 1, count),
                "qr_rect": p.qr_rect().map(round4),
                "qr_modules": qr_code(fixture.name, i + 1, count).size(),
            })
        })
        .collect();
    json!({
        "name": fixture.name,
        "file": format!("{}.pdf", fixture.name),
        "page_count": count,
        "pages": pages,
    })
}

/// One generated file.
#[derive(Debug)]
struct Written {
    name: &'static str,
    path: PathBuf,
    pages: usize,
    size: usize,
}

/// Writes the selected fixtures and `manifest.json` into `out`.
fn generate(out: &Path, only: Option<&str>) -> Result<Vec<Written>, String> {
    let all = fixtures();
    if let Some(name) = only
        && !all.iter().any(|f| f.name == name)
    {
        let names: Vec<&str> = all.iter().map(|f| f.name).collect();
        return Err(format!(
            "unknown fixture '{name}'; available: {}",
            names.join(", ")
        ));
    }
    fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut written = Vec::new();
    let mut manifest = Vec::new();
    for fixture in all.iter().filter(|f| only.is_none_or(|n| n == f.name)) {
        let bytes = build_pdf(fixture);
        let path = out.join(format!("{}.pdf", fixture.name));
        fs::write(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        manifest.push(manifest_entry(fixture));
        written.push(Written {
            name: fixture.name,
            path,
            pages: fixture.pages.len(),
            size: bytes.len(),
        });
    }
    let mut text =
        serde_json::to_string_pretty(&Value::Array(manifest)).map_err(|e| e.to_string())?;
    text.push('\n');
    let path = out.join("manifest.json");
    fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(written)
}

fn run_inner(args: &Args) -> Result<(), String> {
    let out = args
        .out
        .clone()
        .unwrap_or_else(|| crate::workspace_root().join("fixtures").join("generated"));
    let written = generate(&out, args.only.as_deref())?;
    let mut failed = false;
    for w in &written {
        println!("{:<22} {:>5} pages {:>10} bytes", w.name, w.pages, w.size);
        match spork_qpdf::check_file(&w.path) {
            Ok(report) if report.is_clean() => {}
            Ok(report) => {
                eprintln!("{}: qpdf check not clean:\n{}", w.name, report.output);
                failed = true;
            }
            Err(e) => {
                eprintln!("{}: qpdf check failed: {e}", w.name);
                failed = true;
            }
        }
    }
    if failed {
        return Err("self-check failed".to_owned());
    }
    Ok(())
}

pub fn run(args: &Args) -> ExitCode {
    match run_inner(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("gen-fixtures: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_format() {
        assert_eq!(
            qr_payload("a7-bleed2", 3, 4),
            "SPORK1;doc=a7-bleed2;p=3;n=4"
        );
    }

    #[test]
    fn runs_are_merged() {
        assert_eq!(merge_runs(&[true, true, false, true]), vec![(0, 2), (3, 1)]);
        assert_eq!(merge_runs(&[false, false]), vec![]);
        assert_eq!(merge_runs(&[true, true, true]), vec![(0, 3)]);
    }

    #[test]
    fn numbers_are_formatted() {
        assert_eq!(fmt_num(1.0), "1");
        assert_eq!(fmt_num(0.5), "0.5");
        assert_eq!(fmt_num(595.275_590_55), "595.2756");
        assert_eq!(fmt_num(-0.000_01), "0");
        assert_eq!(fmt_num(-2.5), "-2.5");
        assert_eq!(fmt_num(12.340_04), "12.34");
    }

    #[test]
    fn generation_is_deterministic() {
        let base = std::env::temp_dir().join(format!("spork-gen-fixtures-{}", std::process::id()));
        let (a, b) = (base.join("a"), base.join("b"));
        generate(&a, Some("a7-bleed2")).unwrap();
        generate(&b, Some("a7-bleed2")).unwrap();
        for file in ["a7-bleed2.pdf", "manifest.json"] {
            assert_eq!(
                fs::read(a.join(file)).unwrap(),
                fs::read(b.join(file)).unwrap()
            );
        }
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn unknown_fixture_is_rejected() {
        assert!(generate(&std::env::temp_dir(), Some("nope")).is_err());
    }
}
