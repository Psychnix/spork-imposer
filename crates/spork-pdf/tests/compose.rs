// SPDX-License-Identifier: GPL-3.0-or-later

//! Composition of output files (plan 6.4): boxes, forms, PDF/X label, output intent, layers,
//! split files, conflicts, determinism and cancelling.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use common::structure::{assert_output_structure, assert_pdfx4_structure};
use common::{PdfBuilder, icc_profile, temp_dir};
use spork_geom::{Insets, Point, Quadrant, Rect, Side, Transform};
use spork_model::analysis::SourceAnalysis;
use spork_model::compose::{
    ComposeFile, ComposePage, ComposeRequest, ComposeSource, FileContent, IntentProfile,
};
use spork_model::imposed::{
    FormSource, Line, MarkGeom, MarkOrigin, Path as ClipPath, PlacedMark, Placement, SourcePage,
    Stroke, Surface, TextRun,
};
use spork_model::job::{RenderContext, SourceKind};
use spork_model::layout::{SlotKey, WorkStyle};
use spork_model::marks::MarkColor;
use spork_model::output::{FileConflict, OutputSettings, PdfStandard, TrimBoxChoice};
use spork_model::{ImposedSheet, IssueCode, IssueLoc, LayoutId, MarkId, SheetKey, SourceId};
use spork_pdf::analyze::analyze;
use spork_pdf::compose::{ComposeError, compose, compose_stream, file_headers};
use spork_pdf::marks::{CUT_COLOR, CUT_LAYER, MARKS_LAYER};
use spork_qpdf::{Analyzer, Composer, check_file};

const MM: f64 = 72.0 / 25.4;
const BLEED: f64 = 3.0 * MM;

fn id(n: u128) -> SourceId {
    SourceId(uuid::Uuid::from_u128(n))
}

fn analysis(path: &Path) -> SourceAnalysis {
    analyze(path, None, &mut |_, _| true).expect("analysis")
}

fn source(n: u128, path: &Path) -> ComposeSource {
    ComposeSource {
        id: id(n),
        path: path.display().to_string(),
        kind: SourceKind::Pdf,
        fallback_dpi: None,
        analysis: analysis(path),
    }
}

/// The two-page source of the bleed spike: A5 with 3 mm magenta bleed.
fn bleed_source(dir: &Path) -> PathBuf {
    let path = dir.join("source.pdf");
    spork_qpdf::spike::write_bleed_source(&path).expect("source");
    path
}

/// Places page `page` of source 1 with its trim box at `trim` on the sheet and 3 mm bleed.
fn placement(page: u32, trim: Rect) -> Placement {
    let (_, page_trim) = spork_qpdf::spike::source_boxes();
    Placement {
        slot: SlotKey {
            side: Side::Front,
            index: page,
        },
        logical_page: None,
        source: Some(SourcePage {
            source: id(1),
            page_index: page,
        }),
        folio: None,
        trim_rect: trim,
        clip: ClipPath::rect(trim.outset(Insets::uniform(BLEED))),
        ctm: Transform::translate(trim.x0 - page_trim.llx, trim.y0 - page_trim.lly),
        generated_bleed: None,
        creep_shift: Point::default(),
        is_override: false,
        head: Quadrant::R0,
        spine: None,
    }
}

/// Pages 1 and 2 side by side on a 330 × 250 mm sheet, 10 mm apart.
fn two_up_sheet(back: bool) -> ImposedSheet {
    let (_, trim) = spork_qpdf::spike::source_boxes();
    let (w, h) = (trim.width(), trim.height());
    let y = (250.0 * MM - h) / 2.0;
    let left = Rect::new(20.0 * MM, y, 20.0 * MM + w, y + h);
    let right = left.translate(w + 10.0 * MM, 0.0);
    let front = Surface {
        placements: vec![placement(0, left), placement(1, right)],
        ..Surface::default()
    };
    ImposedSheet {
        id: SheetKey {
            layout: LayoutId(uuid::Uuid::from_u128(7)),
            index: 0,
        },
        part: None,
        index_in_part: 0,
        copies: 1,
        work_style: if back {
            WorkStyle::WorkAndBack
        } else {
            WorkStyle::Simplex
        },
        paper_rect: Rect::new(0.0, 0.0, 330.0 * MM, 250.0 * MM),
        plate_rect: None,
        printable_rect: Rect::new(0.0, 0.0, 330.0 * MM, 250.0 * MM),
        form_rect: None,
        back: back.then(|| front.clone()),
        front,
        yield_per_sheet: 2,
        run_length: 1,
    }
}

fn page(sheet: u32, side: Side) -> ComposePage {
    ComposePage {
        sheet,
        side,
        turn: Quadrant::R0,
        registration: None,
        label: None,
    }
}

fn request(sources: Vec<ComposeSource>, out: &Path) -> ComposeRequest {
    ComposeRequest {
        title: "Testauftrag".into(),
        producer: "Spork Imposer test".into(),
        context: RenderContext {
            now: 1_796_000_000,
            utc_offset_minutes: 60,
            ..RenderContext::default()
        },
        settings: OutputSettings::default(),
        sources,
        sheets: vec![two_up_sheet(true)],
        files: vec![ComposeFile {
            path: out.display().to_string(),
            pages: vec![page(0, Side::Front), page(0, Side::Back)],
            content: FileContent::All,
            header: None,
        }],
        output_intent: None,
        cut_layer: false,
    }
}

fn run(request: &ComposeRequest) -> Result<spork_model::compose::ComposeResult, ComposeError> {
    compose(request, &BTreeMap::new(), &mut |_, _| true)
}

fn cmyk_intent(dir: &Path) -> IntentProfile {
    let path = dir.join("profile.icc");
    fs::write(&path, icc_profile(b"CMYK", "Test CMYK")).expect("icc");
    IntentProfile {
        path: path.display().to_string(),
        identifier: "TEST-CMYK".into(),
        condition: "Test CMYK".into(),
        registry: "http://www.color.org".into(),
    }
}

fn rect(r: spork_qpdf::Rect) -> Rect {
    Rect::new(r.llx, r.lly, r.urx, r.ury)
}

/// Equal within the 4 decimals numbers are written with.
fn same(a: Rect, b: Rect) -> bool {
    [a.x0 - b.x0, a.y0 - b.y0, a.x1 - b.x1, a.y1 - b.y1]
        .iter()
        .all(|d| d.abs() < 1e-3)
}

#[test]
fn a_two_up_sheet_gets_its_boxes_and_one_form_per_page() {
    let dir = temp_dir("compose-two-up");
    let src = bleed_source(&dir);
    let out = dir.join("out.pdf");
    let mut req = request(vec![source(1, &src)], &out);
    req.settings.trim_box = TrimBoxChoice::Block;
    let result = run(&req).expect("compose");
    assert_eq!(result.files, [out.display().to_string()]);
    assert_eq!(assert_output_structure(&out).pages().len(), 2);

    let mut doc = Analyzer::open(&out, None).expect("open");
    assert_eq!(doc.page_count().expect("pages"), 2);
    let info = doc.page_info(0).expect("page");
    let sheet = two_up_sheet(false);
    assert!(same(rect(info.media), sheet.paper_rect), "{info:?}");
    let block = sheet.front.placements[0]
        .trim_rect
        .union(sheet.front.placements[1].trim_rect);
    assert!(same(rect(info.trim), block), "{info:?}");
    assert!(
        same(rect(info.bleed), block.outset(Insets::uniform(BLEED))),
        "{info:?}"
    );

    // The form of each source page keeps its bleed: /BBox is the MediaBox.
    let mut composer = Composer::new().expect("composer");
    let handle = composer.open_source(&out).expect("output as source");
    let (media, _) = spork_qpdf::spike::source_boxes();
    for name in ["P0", "P1"] {
        let bbox = composer.xobject_bbox(handle, 0, name).expect("form");
        assert!(same(rect(bbox), rect(media)), "{name}: {bbox:?}");
    }
}

#[test]
fn pdfx_label_needs_an_output_intent() {
    let dir = temp_dir("compose-pdfx");
    let src = bleed_source(&dir);
    let out = dir.join("out.pdf");
    let mut req = request(vec![source(1, &src)], &out);

    // Device CMYK without a printing condition cannot be PDF/X.
    let result = run(&req).expect("compose");
    assert!(!result.pdfx);
    let reasons: Vec<_> = result
        .issues
        .iter()
        .filter(|i| i.code == IssueCode::PdfxNotLabeled)
        .map(|i| i.args["reason"].as_str())
        .collect();
    assert_eq!(reasons, ["output_intent"]);
    let scan = Analyzer::open(&out, None)
        .and_then(|mut d| d.scan_document())
        .expect("scan");
    assert_eq!(scan.pdfx_version, "");
    assert!(scan.intents.is_empty());

    // With the user's CMYK profile it is.
    req.output_intent = Some(cmyk_intent(&dir));
    let result = run(&req).expect("compose");
    assert!(result.pdfx, "{:?}", result.issues);
    assert!(result.issues.is_empty());
    assert!(check_file(&out).expect("check").is_clean());
    let scan = Analyzer::open(&out, None)
        .and_then(|mut d| d.scan_document())
        .expect("scan");
    assert_eq!(scan.pdfx_version, "PDF/X-4");
    assert_eq!(scan.version, "1.6");
    assert_eq!(scan.intents.len(), 1);
    assert_eq!(scan.intents[0].condition_identifier, "TEST-CMYK");
    assert_eq!(scan.intents[0].components, 4);
    assert!(scan.intents[0].has_profile);

    // The source has neither transparency nor RGB and is older than 1.4: PDF/X-1a fits.
    req.settings.standard = PdfStandard::PdfX1a;
    let result = run(&req).expect("compose");
    assert!(result.pdfx, "{:?}", result.issues);
    let scan = Analyzer::open(&out, None)
        .and_then(|mut d| d.scan_document())
        .expect("scan");
    assert_eq!(scan.pdfx_version, "PDF/X-1a:2003");
    assert_eq!(scan.version, "1.4");
    assert!(check_file(&out).expect("check").is_clean());
}

/// A one-page CMYK source with one output intent of kind `subtype`.
fn intent_source(path: &Path, subtype: &str, profile: &[u8]) {
    let mut pdf = PdfBuilder::new();
    let catalog = pdf.reserve();
    let pages = pdf.reserve();
    let icc = pdf.stream("/N 4", profile);
    let intent = pdf.add(format!(
        "<< /Type /OutputIntent /S /{subtype} /OutputConditionIdentifier (SRC-CMYK) \
         /DestOutputProfile {icc} 0 R >>"
    ));
    let content = pdf.stream("", b"0 0 0 1 k 0 0 200 300 re f");
    let page = pdf.add(format!(
        "<< /Type /Page /Parent {pages} 0 R /MediaBox [0 0 200 300] /Contents {content} 0 R \
         /Resources << >> >>"
    ));
    pdf.set(
        catalog,
        format!("<< /Type /Catalog /Pages {pages} 0 R /OutputIntents [{intent} 0 R] >>"),
    );
    pdf.set(
        pages,
        format!("<< /Type /Pages /Kids [{page} 0 R] /Count 1 >>"),
    );
    fs::write(path, pdf.finish("1.6", catalog, None)).expect("write");
}

/// A request placing page 1 of `src` once on one sheet.
fn one_page_request(src: &Path, out: &Path) -> ComposeRequest {
    let mut req = request(vec![source(1, src)], out);
    let mut sheet = two_up_sheet(false);
    sheet.front.placements.truncate(1);
    sheet.front.placements[0].ctm = Transform::translate(20.0, 20.0);
    req.sheets = vec![sheet];
    req.files[0].pages.truncate(1);
    req
}

#[test]
fn the_first_source_intent_is_taken_when_none_is_chosen() {
    let dir = temp_dir("compose-source-intent");
    let profile = icc_profile(b"CMYK", "Source CMYK");
    let src = dir.join("intent.pdf");
    intent_source(&src, "GTS_PDFX", &profile);
    let out = dir.join("out.pdf");
    let result = run(&one_page_request(&src, &out)).expect("compose");
    assert!(result.pdfx, "{:?}", result.issues);
    let scan = Analyzer::open(&out, None)
        .and_then(|mut d| d.scan_document())
        .expect("scan");
    assert_eq!(scan.intents.len(), 1);
    assert_eq!(scan.intents[0].condition_identifier, "SRC-CMYK");
    assert_eq!(scan.intents[0].profile, profile);
}

/// The output intent of a PDF/A source names no PDF/X printing condition: no PDF/X label,
/// but plain PDF keeps it.
#[test]
fn a_pdfa_intent_does_not_make_pdfx() {
    let dir = temp_dir("compose-pdfa-intent");
    let profile = icc_profile(b"CMYK", "Source CMYK");
    let src = dir.join("pdfa.pdf");
    intent_source(&src, "GTS_PDFA1", &profile);
    let out = dir.join("out.pdf");
    let mut req = one_page_request(&src, &out);
    assert_eq!(req.settings.standard, PdfStandard::PdfX4);
    let result = run(&req).expect("compose");
    assert!(!result.pdfx);
    assert!(
        result
            .issues
            .iter()
            .any(|i| i.code == IssueCode::PdfxNotLabeled
                && i.args.get("reason").map(String::as_str) == Some("output_intent")),
        "{:?}",
        result.issues
    );
    let scan = Analyzer::open(&out, None)
        .and_then(|mut d| d.scan_document())
        .expect("scan");
    assert_eq!(scan.pdfx_version, "");
    assert!(scan.intents.is_empty());

    req.settings.standard = PdfStandard::Pdf17;
    run(&req).expect("compose");
    let scan = Analyzer::open(&out, None)
        .and_then(|mut d| d.scan_document())
        .expect("scan");
    assert_eq!(scan.intents.len(), 1);
    assert_eq!(scan.intents[0].subtype, "GTS_PDFA1");
}

/// A one-page source with one layer named `name`.
fn layered_source(path: &Path, name: &str, visible: bool) {
    let mut pdf = PdfBuilder::new();
    let catalog = pdf.reserve();
    let pages = pdf.reserve();
    let ocg = pdf.add(format!("<< /Type /OCG /Name ({name}) >>"));
    let content = pdf.stream("", b"/OC /L0 BDC 0 0 0 1 k 0 0 50 50 re f EMC");
    let page = pdf.add(format!(
        "<< /Type /Page /Parent {pages} 0 R /MediaBox [0 0 200 300] /Contents {content} 0 R \
         /Resources << /Properties << /L0 {ocg} 0 R >> >> >>"
    ));
    let off = if visible {
        String::new()
    } else {
        format!("/OFF [{ocg} 0 R]")
    };
    pdf.set(
        catalog,
        format!(
            "<< /Type /Catalog /Pages {pages} 0 R /OCProperties << /OCGs [{ocg} 0 R] \
             /D << /Order [{ocg} 0 R] {off} >> >> >>"
        ),
    );
    pdf.set(
        pages,
        format!("<< /Type /Pages /Kids [{page} 0 R] /Count 1 >>"),
    );
    fs::write(path, pdf.finish("1.6", catalog, None)).expect("write");
}

#[test]
fn source_layers_are_merged_renamed_and_keep_their_visibility() {
    let dir = temp_dir("compose-layers");
    let a = dir.join("a.pdf");
    let b = dir.join("b.pdf");
    layered_source(&a, "Text", true);
    layered_source(&b, "Text", false);
    let out = dir.join("out.pdf");
    let mut req = request(vec![source(1, &a), source(2, &b)], &out);
    let mut sheet = two_up_sheet(false);
    sheet.front.placements[1].source = Some(SourcePage {
        source: id(2),
        page_index: 0,
    });
    sheet.front.placements[0].source = Some(SourcePage {
        source: id(1),
        page_index: 0,
    });
    req.sheets = vec![sheet];
    req.files[0].pages.truncate(1);
    run(&req).expect("compose");
    let scan = Analyzer::open(&out, None)
        .and_then(|mut d| d.scan_document())
        .expect("scan");
    let layers: Vec<_> = scan
        .layers
        .iter()
        .map(|l| (l.name.as_str(), l.visible))
        .collect();
    assert_eq!(layers, [("Text", true), ("Text (2)", false)]);
    assert!(check_file(&out).expect("check").is_clean());
}

#[test]
fn the_same_request_gives_the_same_bytes() {
    let dir = temp_dir("compose-determinism");
    let src = bleed_source(&dir);
    let out = dir.join("out.pdf");
    let mut req = request(vec![source(1, &src)], &out);
    req.output_intent = Some(cmyk_intent(&dir));
    run(&req).expect("first");
    let first = fs::read(&out).expect("read");
    run(&req).expect("second");
    assert_eq!(fs::read(&out).expect("read"), first);

    req.context.now += 1;
    run(&req).expect("third");
    assert_ne!(fs::read(&out).expect("read"), first);
}

#[test]
fn split_files_and_name_conflicts() {
    let dir = temp_dir("compose-conflicts");
    let src = bleed_source(&dir);
    let front = dir.join("front.pdf");
    let back = dir.join("back.pdf");
    let mut req = request(vec![source(1, &src)], &front);
    req.files = vec![
        ComposeFile {
            path: front.display().to_string(),
            pages: vec![page(0, Side::Front)],
            content: FileContent::All,
            header: None,
        },
        ComposeFile {
            path: back.display().to_string(),
            pages: vec![page(0, Side::Back)],
            content: FileContent::All,
            header: None,
        },
    ];
    run(&req).expect("compose");
    for file in [&front, &back] {
        let mut doc = Analyzer::open(file, None).expect("open");
        assert_eq!(doc.page_count().expect("pages"), 1);
    }

    // Ask: nothing is written while a destination exists.
    fs::write(&back, b"keep").expect("write");
    let before = fs::read(&front).expect("read");
    req.settings.on_conflict = FileConflict::Ask;
    req.context.now += 60;
    match run(&req) {
        Err(ComposeError::FilesExist(paths)) => assert_eq!(paths.len(), 2),
        other => panic!("{other:?}"),
    }
    assert_eq!(fs::read(&front).expect("read"), before);
    assert_eq!(fs::read(&back).expect("read"), b"keep");

    // Number: the new files get the next free names.
    req.settings.on_conflict = FileConflict::Number;
    let result = run(&req).expect("compose");
    assert_eq!(
        result.files,
        [
            dir.join("front-2.pdf").display().to_string(),
            dir.join("back-2.pdf").display().to_string()
        ]
    );
    assert_eq!(fs::read(&back).expect("read"), b"keep");

    // Two files with one name are refused unless numbered.
    req.settings.on_conflict = FileConflict::Overwrite;
    req.files[1].path = req.files[0].path.clone();
    assert!(matches!(run(&req), Err(ComposeError::DuplicateOutput(_))));
    // A source is never overwritten.
    req.files[1].path = src.display().to_string();
    assert!(matches!(run(&req), Err(ComposeError::OutputIsSource(_))));
}

#[test]
fn cancelling_leaves_no_file_behind() {
    let dir = temp_dir("compose-cancel");
    let src = bleed_source(&dir);
    let out = dir.join("out.pdf");
    let req = request(vec![source(1, &src)], &out);
    let before: Vec<_> = fs::read_dir(&dir).expect("dir").collect();
    let mut calls = 0;
    let result = compose(&req, &BTreeMap::new(), &mut |done, total| {
        calls += 1;
        assert!(done <= total);
        done < total
    });
    assert!(matches!(result, Err(ComposeError::Cancelled)), "{result:?}");
    assert_eq!(calls, 3);
    let after: Vec<_> = fs::read_dir(&dir).expect("dir").collect();
    assert_eq!(after.len(), before.len());
}

#[test]
fn turned_and_oversized_pages() {
    let dir = temp_dir("compose-turn");
    let src = bleed_source(&dir);
    let out = dir.join("out.pdf");
    let mut req = request(vec![source(1, &src)], &out);
    req.files[0].pages[0].turn = Quadrant::R90;
    let mut big = two_up_sheet(false);
    big.paper_rect = Rect::new(0.0, 0.0, 20_000.0, 1_000.0);
    req.sheets.push(big);
    req.files[0].pages[1] = page(1, Side::Front);
    run(&req).expect("compose");
    let mut doc = Analyzer::open(&out, None).expect("open");
    let turned = doc.page_info(0).expect("page");
    assert!(same(
        rect(turned.media),
        Rect::new(0.0, 0.0, 250.0 * MM, 330.0 * MM)
    ));
    let large = doc.page_info(1).expect("page");
    assert!((large.user_unit - 2.0).abs() < 1e-9, "{large:?}");
    assert!(same(
        rect(large.media),
        Rect::new(0.0, 0.0, 10_000.0, 500.0)
    ));
    assert_output_structure(&out);
}

#[test]
fn page_labels_name_the_sheet_sides() {
    let dir = temp_dir("compose-labels");
    let src = bleed_source(&dir);
    let out = dir.join("out.pdf");
    let mut req = request(vec![source(1, &src)], &out);
    req.settings.object_streams = false;
    req.files[0].pages[0].label = Some("Bogen 1 Vorderseite".into());
    req.files[0].pages[1].label = Some("Bogen 1 Rückseite".into());
    run(&req).expect("compose");
    let bytes = fs::read(&out).expect("read");
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("/P (Bogen 1 Vorderseite)"), "labels missing");
    assert!(text.contains("/PageLabels"));
}

#[test]
fn images_are_placed_at_their_fallback_resolution() {
    let dir = temp_dir("compose-image");
    // 300 × 150 px grey PNG without pHYs.
    let png = dir.join("grey.png");
    {
        let file = fs::File::create(&png).expect("png");
        let mut encoder = png::Encoder::new(file, 300, 150);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("header");
        writer
            .write_image_data(&vec![128u8; 300 * 150])
            .expect("data");
    }
    let analysis = spork_pdf::analyze::analyze_with(
        &png,
        None,
        &spork_pdf::image::ImageOptions {
            fallback_dpi: 150.0,
        },
        &mut |_, _| true,
    )
    .expect("analysis");
    let out = dir.join("out.pdf");
    let mut req = request(
        vec![ComposeSource {
            id: id(1),
            path: png.display().to_string(),
            kind: SourceKind::Image,
            fallback_dpi: Some(150),
            analysis,
        }],
        &out,
    );
    let mut sheet = two_up_sheet(false);
    sheet.front.placements.truncate(1);
    req.sheets = vec![sheet];
    req.files[0].pages.truncate(1);
    run(&req).expect("compose");
    let mut composer = Composer::new().expect("composer");
    let handle = composer.open_source(&out).expect("open");
    let bbox = composer.xobject_bbox(handle, 0, "P0").expect("form");
    assert!(
        same(rect(bbox), Rect::new(0.0, 0.0, 144.0, 72.0)),
        "{bbox:?}"
    );
}

fn mark(geom: MarkGeom) -> PlacedMark {
    PlacedMark {
        origin: MarkOrigin::Instance {
            layout: LayoutId(uuid::Uuid::from_u128(7)),
            id: MarkId(uuid::Uuid::from_u128(9)),
        },
        layer: None,
        overprint: false,
        above_content: false,
        knockout: None,
        clip: None,
        geom,
        variable: false,
        crop: false,
        bounds: None,
    }
}

/// A sheet with a crop mark, a text, a QR code, a PDF mark and two cut lines.
fn marked_sheet(src: &Path) -> ImposedSheet {
    let mut sheet = two_up_sheet(false);
    let trim = sheet.front.placements[0].trim_rect;
    let crop = mark(MarkGeom::Path {
        path: ClipPath::line(
            Point::new(trim.x0 - 10.0 * MM, trim.y0),
            Point::new(trim.x0 - 3.0 * MM, trim.y0),
        ),
        stroke: Some(Stroke {
            width: 0.25,
            dash: vec![],
        }),
        fill: false,
        color: MarkColor::Registration { tint: 1.0 },
    });
    let mut label = mark(MarkGeom::Text {
        runs: vec![TextRun {
            text: "Bogen 1 – office שלום".into(),
            origin: Point::new(0.0, 0.0),
        }],
        font: "Inter".into(),
        size: 8.0,
        color: MarkColor::Spot {
            name: "PANTONE 485 C".into(),
            alt_cmyk: [0.0, 0.95, 1.0, 0.0],
            tint: 0.5,
        },
        ctm: Transform::translate(trim.x0, trim.y1 + 4.0 * MM),
    });
    label.layer = Some("Beschriftung".into());
    label.above_content = true;
    label.knockout = Some(1.0);
    label.overprint = true;
    let symbol = spork_barcode::encode(
        spork_barcode::Symbology::Qr,
        b"Bogen 1",
        &spork_barcode::Options::default(),
    )
    .expect("qr");
    let mut modules = Vec::new();
    for r in &symbol.rects {
        // Symbol space is y down; flip it so the code reads upright.
        let flipped = Rect::new(
            r.x,
            symbol.height - r.y - r.height,
            r.x + r.width,
            symbol.height - r.y,
        );
        modules.extend(ClipPath::rect(flipped).0);
    }
    let qr = mark(MarkGeom::Barcode {
        modules: ClipPath(modules),
        text: vec![],
        text_size: None,
        color: MarkColor::Process {
            c: 0.0,
            m: 0.0,
            y: 0.0,
            k: 1.0,
        },
        ctm: Transform::scale(0.5 * MM, 0.5 * MM).then(Transform::translate(5.0 * MM, 5.0 * MM)),
    });
    let logo = mark(MarkGeom::Form {
        source: FormSource::Pdf {
            path: src.display().to_string(),
            page: 1,
        },
        ctm: Transform::scale(0.1, 0.1).then(Transform::translate(300.0 * MM, 5.0 * MM)),
        clip: None,
    });
    sheet.front.marks = vec![crop, label, qr, logo];
    sheet.front.cut_lines = vec![
        Line {
            from: Point::new(trim.x0, 0.0),
            to: Point::new(trim.x0, 250.0 * MM),
        },
        Line {
            from: Point::new(trim.x1, 0.0),
            to: Point::new(trim.x1, 250.0 * MM),
        },
    ];
    sheet
}

#[test]
fn marks_get_their_fonts_colours_and_layers() {
    let dir = temp_dir("compose-marks");
    let src = bleed_source(&dir);
    let out = dir.join("out.pdf");
    let mut req = request(vec![source(1, &src)], &out);
    req.sheets = vec![marked_sheet(&src)];
    req.files[0].pages.truncate(1);
    req.cut_layer = true;
    req.output_intent = Some(cmyk_intent(&dir));
    req.settings.object_streams = false;
    let result = run(&req).expect("compose");
    assert!(result.issues.is_empty(), "{:?}", result.issues);
    assert!(result.pdfx);
    assert!(check_file(&out).expect("check").is_clean());

    let analysis = analysis(&out);
    let report = &analysis.report;
    assert_eq!(report.pdfx_version.as_deref(), Some("PDF/X-4"));
    let mut fonts: Vec<_> = report
        .fonts
        .iter()
        .map(|f| {
            assert!(f.embedded && f.subset, "{f:?}");
            f.name.clone()
        })
        .collect();
    fonts.sort();
    assert_eq!(fonts, ["Inter-Regular", "NotoSansHebrew-Regular"]);
    let layers: Vec<_> = report
        .layers
        .iter()
        .map(|l| (l.name.as_str(), l.visible))
        .collect();
    assert_eq!(
        layers,
        [
            (MARKS_LAYER, true),
            ("Beschriftung", true),
            (CUT_LAYER, true)
        ]
    );
    let spots = &analysis.meta.spot_colors;
    assert!(spots.iter().any(|s| s == "PANTONE 485 C"), "{spots:?}");
    assert!(spots.iter().any(|s| s == CUT_COLOR), "{spots:?}");

    let bytes = fs::read(&out).expect("read");
    let text = String::from_utf8_lossy(&bytes);
    for needle in [
        "/Separation /All",
        "/CIDFontType2",
        "/ToUnicode",
        "/Identity-H",
        "/GTS_ProcStepsType /Cutting",
        "/Type /OCMD",
        "/OP true",
    ] {
        assert!(text.contains(needle), "{needle} missing");
    }

    // Fonts and subsets are the same each time.
    run(&req).expect("again");
    assert_eq!(fs::read(&out).expect("read"), bytes);
}

/// A labelled PDF/X-4 file with marks, fonts, layers and object streams meets the
/// structural obligations of the standard.
#[test]
fn pdfx4_output_meets_the_structure_obligations() {
    let dir = temp_dir("compose-pdfx4-structure");
    let src = bleed_source(&dir);
    let out = dir.join("out.pdf");
    let mut req = request(vec![source(1, &src)], &out);
    req.sheets = vec![marked_sheet(&src)];
    req.files[0].pages.truncate(1);
    req.cut_layer = true;
    req.output_intent = Some(cmyk_intent(&dir));
    assert!(req.settings.object_streams);
    let result = run(&req).expect("compose");
    assert!(result.pdfx, "{:?}", result.issues);
    let tree = assert_pdfx4_structure(&out);
    assert_eq!(tree.pages().len(), 1);

    // Without a label the general checks still hold.
    req.output_intent = None;
    let result = run(&req).expect("compose");
    assert!(!result.pdfx);
    assert_output_structure(&out);
    // … and the PDF/X-4 checks reject the file.
    let unlabelled = std::panic::catch_unwind(|| assert_pdfx4_structure(&out));
    assert!(unlabelled.is_err());
}

#[test]
fn mark_findings_and_the_label_with_an_rgb_intent() {
    let dir = temp_dir("compose-marks-findings");
    let src = bleed_source(&dir);
    let out = dir.join("out.pdf");
    let mut req = request(vec![source(1, &src)], &out);
    let mut sheet = marked_sheet(&src);
    if let MarkGeom::Text { font, runs, .. } = &mut sheet.front.marks[1].geom {
        *font = "No Such Family 4711".into();
        runs[0].text.push('\u{10FFFD}');
    }
    req.sheets = vec![sheet];
    req.files[0].pages.truncate(1);
    let path = dir.join("rgb.icc");
    fs::write(&path, icc_profile(b"RGB ", "Test RGB")).expect("icc");
    req.output_intent = Some(IntentProfile {
        path: path.display().to_string(),
        identifier: "TEST-RGB".into(),
        condition: "Test RGB".into(),
        registry: "http://www.color.org".into(),
    });
    let result = run(&req).expect("compose");
    assert!(!result.pdfx);
    let codes: Vec<_> = result
        .issues
        .iter()
        .map(|i| (i.code, i.args.get("reason").cloned()))
        .collect();
    assert!(
        codes.contains(&(IssueCode::PdfxNotLabeled, Some("color".into()))),
        "{codes:?}"
    );
    assert!(
        codes.contains(&(IssueCode::FontSubstituted, None)),
        "{codes:?}"
    );
    assert!(
        codes.contains(&(IssueCode::GlyphMissing, None)),
        "{codes:?}"
    );
    assert!(check_file(&out).expect("check").is_clean());

    // Without layers the marks are plain content.
    req.settings.marks_layer = false;
    req.output_intent = None;
    run(&req).expect("compose");
    assert!(analysis(&out).report.layers.is_empty());
}

#[test]
fn two_spellings_of_one_destination_are_one_file() {
    let dir = temp_dir("compose-spellings");
    let src = bleed_source(&dir);
    fs::create_dir_all(dir.join("sub")).expect("sub");
    let plain = dir.join("out.pdf");
    let detour = dir.join("sub").join("..").join("out.pdf");
    let mut req = request(vec![source(1, &src)], &plain);
    req.files = vec![
        ComposeFile {
            path: plain.display().to_string(),
            pages: vec![page(0, Side::Front)],
            content: FileContent::All,
            header: None,
        },
        ComposeFile {
            path: detour.display().to_string(),
            pages: vec![page(0, Side::Back)],
            content: FileContent::All,
            header: None,
        },
    ];
    let err = run(&req).expect_err("same file twice");
    assert!(matches!(err, ComposeError::DuplicateOutput(_)), "{err:?}");
    req.settings.on_conflict = FileConflict::Number;
    let result = run(&req).expect("numbered");
    assert_eq!(
        result.files[1],
        dir.join("sub")
            .join("..")
            .join("out-2.pdf")
            .display()
            .to_string()
    );
    assert!(dir.join("out-2.pdf").is_file());
}

/// A 2 × 2 px RGB PNG.
fn rgb_png(path: &Path) {
    let file = fs::File::create(path).expect("png");
    let mut encoder = png::Encoder::new(file, 2, 2);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("header");
    writer.write_image_data(&[200u8; 12]).expect("data");
}

fn logo(path: &Path) -> PlacedMark {
    mark(MarkGeom::Form {
        source: FormSource::Image {
            path: path.display().to_string(),
        },
        ctm: Transform::translate(10.0, 10.0),
        clip: None,
    })
}

#[test]
fn mark_files_are_inputs_of_the_output() {
    let dir = temp_dir("compose-mark-files");
    let src = bleed_source(&dir);
    let png = dir.join("logo.png");
    rgb_png(&png);
    let out = dir.join("out.pdf");
    let mut req = request(vec![source(1, &src)], &out);
    let mut sheet = two_up_sheet(false);
    sheet.front.marks = vec![logo(&png)];
    req.sheets = vec![sheet];
    req.files[0].pages.truncate(1);
    req.output_intent = Some(cmyk_intent(&dir));

    // An RGB logo keeps the output from PDF/X-4 with a CMYK intent; the finding points to the
    // mark.
    let result = run(&req).expect("compose");
    assert!(!result.pdfx);
    let color = result
        .issues
        .iter()
        .find(|i| i.args.get("reason").map(String::as_str) == Some("color"))
        .expect("colour finding");
    assert!(matches!(color.location, IssueLoc::Mark { .. }), "{color:?}");
    assert_eq!(color.args.get("file"), Some(&png.display().to_string()));

    // The output must not replace the logo …
    req.files[0].path = png.display().to_string();
    let err = run(&req).expect_err("logo as output");
    assert!(matches!(err, ComposeError::OutputIsSource(_)), "{err:?}");
    // … nor the ICC profile of the output intent, even when told to overwrite.
    let profile = req.output_intent.as_ref().expect("intent").path.clone();
    let before = fs::read(&profile).expect("profile");
    req.files[0].path.clone_from(&profile);
    req.settings.on_conflict = FileConflict::Overwrite;
    let err = run(&req).expect_err("profile as output");
    assert!(matches!(err, ComposeError::OutputIsSource(_)), "{err:?}");
    assert_eq!(fs::read(&profile).expect("profile"), before);
}

#[test]
fn layers_of_pdf_marks_keep_their_visibility() {
    let dir = temp_dir("compose-mark-layers");
    let src = bleed_source(&dir);
    let hidden = dir.join("hidden.pdf");
    layered_source(&hidden, "Hidden", false);
    let out = dir.join("out.pdf");
    let mut req = request(vec![source(1, &src)], &out);
    let pdf_mark = |x: f64| {
        mark(MarkGeom::Form {
            source: FormSource::Pdf {
                path: hidden.display().to_string(),
                page: 0,
            },
            ctm: Transform::translate(x, 10.0),
            clip: None,
        })
    };
    let mut sheet = two_up_sheet(true);
    sheet.front.marks = vec![pdf_mark(10.0), pdf_mark(100.0)];
    sheet.back.as_mut().expect("back").marks = vec![pdf_mark(10.0)];
    req.sheets = vec![sheet];
    req.settings.marks_layer = false;
    run(&req).expect("compose");
    let scan = Analyzer::open(&out, None)
        .and_then(|mut d| d.scan_document())
        .expect("scan");
    let layers: Vec<_> = scan
        .layers
        .iter()
        .map(|l| (l.name.as_str(), l.visible))
        .collect();
    // Once, though the mark is drawn three times, and still hidden.
    assert_eq!(layers, [("Hidden", false)]);
    assert!(check_file(&out).expect("check").is_clean());
}

#[test]
fn pdfx_1a_has_no_layers() {
    let dir = temp_dir("compose-x1a-layers");
    let src = bleed_source(&dir);
    let out = dir.join("out.pdf");
    let mut req = request(vec![source(1, &src)], &out);
    let mut sheet = two_up_sheet(false);
    let trim = sheet.front.placements[0].trim_rect;
    sheet.front.marks = vec![mark(MarkGeom::Path {
        path: ClipPath::line(Point::new(0.0, trim.y0), Point::new(10.0, trim.y0)),
        stroke: Some(Stroke {
            width: 0.25,
            dash: vec![],
        }),
        fill: false,
        color: MarkColor::Registration { tint: 1.0 },
    })];
    sheet.front.cut_lines = vec![Line {
        from: Point::new(trim.x0, 0.0),
        to: Point::new(trim.x0, 100.0),
    }];
    req.sheets = vec![sheet];
    req.files[0].pages.truncate(1);
    req.output_intent = Some(cmyk_intent(&dir));
    req.settings.standard = PdfStandard::PdfX1a;

    // Marks are plain content; the label stays.
    let result = run(&req).expect("compose");
    assert!(result.pdfx, "{:?}", result.issues);
    let plain = analysis(&out);
    assert!(plain.report.layers.is_empty());
    assert_eq!(plain.meta.pdf_version, "1.4");

    // Cut lines need their layer: no label, and the version of optional content.
    req.cut_layer = true;
    let result = run(&req).expect("compose");
    assert!(!result.pdfx);
    assert!(
        result
            .issues
            .iter()
            .any(|i| i.args.get("reason").map(String::as_str) == Some("layers"))
    );
    let layered = analysis(&out);
    assert!(!layered.report.layers.is_empty());
    assert_eq!(layered.meta.pdf_version, "1.5");
}

/// Composes `req` with its sheets handed over one at a time; returns the sheets asked for.
fn run_streamed(req: &ComposeRequest) -> Result<Vec<u32>, ComposeError> {
    let mut streamed = req.clone();
    let sheets = std::mem::take(&mut streamed.sheets);
    let mut asked = Vec::new();
    compose_stream(
        &streamed,
        &BTreeMap::new(),
        &mut |i| {
            asked.push(i);
            sheets
                .get(i as usize)
                .cloned()
                .ok_or_else(|| ComposeError::Missing(format!("sheet {i}")))
        },
        &mut |_, _| true,
    )?;
    Ok(asked)
}

#[test]
fn sheets_one_at_a_time_give_the_same_bytes() {
    let dir = temp_dir("compose-stream");
    let src = bleed_source(&dir);
    let out = dir.join("out.pdf");
    let mut req = request(vec![source(1, &src)], &out);
    let mut second = marked_sheet(&src);
    second.id.index = 1;
    req.sheets = vec![marked_sheet(&src), second];
    req.files[0].pages = vec![
        page(0, Side::Front),
        page(1, Side::Front),
        page(0, Side::Front),
    ];
    req.cut_layer = true;
    req.output_intent = Some(cmyk_intent(&dir));
    for object_streams in [false, true] {
        req.settings.object_streams = object_streams;
        run(&req).expect("whole");
        let whole = fs::read(&out).expect("read");
        assert_output_structure(&out);

        // A sheet asked for again comes again; without headers nothing is written.
        assert!(matches!(
            run_streamed(&req),
            Err(ComposeError::Missing(m)) if m.contains("header")
        ));
        let mut with_headers = req.clone();
        for (file, header) in with_headers
            .files
            .iter_mut()
            .zip(file_headers(&req).expect("headers"))
        {
            file.header = Some(header);
        }
        assert_eq!(run_streamed(&with_headers).expect("streamed"), [0, 1, 0]);
        assert_eq!(fs::read(&out).expect("read"), whole, "streamed");
        run(&with_headers).expect("whole with headers");
        assert_eq!(fs::read(&out).expect("read"), whole, "headers");
    }
}

#[test]
fn background_and_variable_data_go_to_their_own_files() {
    let dir = temp_dir("compose-separate");
    let src = bleed_source(&dir);
    let background = dir.join("hintergrund.pdf");
    let variable = dir.join("variabel.pdf");
    let mut req = request(vec![source(1, &src)], &background);
    // Three sheets: the same background, a number that changes; the third has another one.
    let numbered = |n: u32, shift: f64| {
        let mut sheet = two_up_sheet(false);
        sheet.id.index = n;
        let crop = mark(MarkGeom::Path {
            path: ClipPath::line(Point::new(5.0, 5.0), Point::new(5.0 + shift, 15.0)),
            stroke: Some(Stroke {
                width: 0.25,
                dash: vec![],
            }),
            fill: false,
            color: MarkColor::Registration { tint: 1.0 },
        });
        let mut number = mark(MarkGeom::Text {
            runs: vec![TextRun {
                text: format!("{:04}", n + 1),
                origin: Point::new(0.0, 0.0),
            }],
            font: "Inter".into(),
            size: 8.0,
            color: MarkColor::Process {
                c: 0.0,
                m: 0.0,
                y: 0.0,
                k: 1.0,
            },
            ctm: Transform::translate(10.0 * MM, 10.0 * MM),
        });
        number.variable = true;
        sheet.front.marks = vec![crop, number];
        sheet.front.cut_lines = vec![Line {
            from: Point::new(20.0 * MM, 0.0),
            to: Point::new(20.0 * MM, 250.0 * MM),
        }];
        sheet
    };
    req.sheets = vec![numbered(0, 0.0), numbered(1, 0.0), numbered(2, 10.0)];
    let pages: Vec<ComposePage> = (0..3).map(|i| page(i, Side::Front)).collect();
    req.files = vec![
        ComposeFile {
            path: background.display().to_string(),
            pages: pages.clone(),
            content: FileContent::Background,
            header: None,
        },
        ComposeFile {
            path: variable.display().to_string(),
            pages,
            content: FileContent::Variable,
            header: None,
        },
    ];
    req.cut_layer = true;
    req.settings.object_streams = false;
    run(&req).expect("compose");

    // The second background equals the first and is left out.
    let tree = assert_output_structure(&background);
    assert_eq!(tree.pages().len(), 2);
    let forms = |tree: &common::structure::PdfTree| {
        tree.objects()
            .filter(|o| {
                o.get("/Subtype")
                    .and_then(|v| v.as_str())
                    .is_some_and(|v| v == "/Form")
            })
            .count()
    };
    assert_eq!(forms(&tree), 2, "the placed pages");
    // The variable data: one page per sheet, no placed pages, no cut lines.
    let tree = assert_output_structure(&variable);
    assert_eq!(tree.pages().len(), 3);
    assert_eq!(forms(&tree), 0, "no placed pages");
    let names: Vec<String> = tree
        .objects()
        .filter_map(|o| o.get("/Name").and_then(|v| v.as_str()))
        .map(str::to_owned)
        .collect();
    assert!(
        !names.iter().any(|n| n.contains("Schnitt")),
        "no cut lines: {names:?}"
    );
}
