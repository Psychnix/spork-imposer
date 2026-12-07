// SPDX-License-Identifier: GPL-3.0-or-later

//! Structural analysis (plan 6.2) on hand-written PDFs.

mod common;

use std::fs;
use std::path::Path;

use common::{PdfBuilder, icc_profile, one_page, temp_dir};
use spork_geom::{Quadrant, Rect};
use spork_model::analysis::{
    AnnotationInfo, CheckOptions, ColorFamily, Encryption, FontInfo, LayerInfo, SourceAnalysis,
    SpotColor,
};
use spork_model::{IssueCode, SourceId};
use spork_pdf::analyze::{AnalyzeError, analyze};

fn run(path: &Path) -> SourceAnalysis {
    analyze(path, None, &mut |_, _| true).expect("analyze")
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let path = dir.join(name);
    fs::write(&path, bytes).expect("write test pdf");
    path
}

/// Three pages that use most of what the analysis looks for.
///
/// - Page 1 inherits MediaBox, Rotate 90 and resources; has bleed, trim and art boxes; uses
///   RGB, the spot colour "Gold", an ICC based RGB image, a Lab shading, a gray inline image, a
///   printable stamp drawn in CMYK and a link. The resources list a multiply blend mode that no
///   operator uses.
/// - Page 2 has its own boxes, UserUnit 2, a transparency group and no content.
/// - Page 3 uses CMYK, the not embedded Helvetica, a form with constant alpha and overprint, a
///   DeviceN space with "Silver" and a tiling pattern that defines "Gold" differently.
fn kitchen_sink() -> Vec<u8> {
    let mut pdf = PdfBuilder::new();
    let catalog = pdf.reserve();
    let pages = pdf.reserve();
    let resources = pdf.reserve();

    let gold =
        pdf.add("<< /FunctionType 2 /Domain [0 1] /C0 [0 0 0 0] /C1 [0 0.2 0.6 0.1] /N 1 >>");
    let silver =
        pdf.add("<< /FunctionType 2 /Domain [0 1] /C0 [0 0 0 0] /C1 [0.2 0.1 0 0.3] /N 1 >>");
    let devicen_tint = pdf.stream(
        "/FunctionType 4 /Domain [0 1 0 1] /Range [0 1 0 1 0 1 0 1]",
        b"{ pop pop 0 0 0 0 }",
    );
    let icc_rgb = pdf.stream("/N 3", b"not a real profile");
    let image = pdf.stream(
        &format!("/Type /XObject /Subtype /Image /Width 1 /Height 1 /ColorSpace [/ICCBased {icc_rgb} 0 R] /BitsPerComponent 8"),
        b"\0\0\0",
    );
    let form = pdf.stream(
        "/Type /XObject /Subtype /Form /BBox [0 0 10 10] /Resources << /ExtGState << /G << /ca 0.5 /OP true >> >> >>",
        b"/G gs 0.5 g 0 0 1 1 re f",
    );
    let helvetica = pdf.add("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>");
    let multiply = pdf.add("<< /Type /ExtGState /BM /Multiply >>");
    let shading = pdf.add(format!(
        "<< /ShadingType 2 /ColorSpace [/Lab << /WhitePoint [0.9505 1 1.089] >>] /Coords [0 0 1 0] /Function {gold} 0 R >>"
    ));
    let pattern = pdf.stream(
        "/PatternType 1 /PaintType 1 /TilingType 1 /BBox [0 0 4 4] /XStep 4 /YStep 4 \
         /Resources << /ColorSpace << /S [/Separation /Gold /DeviceCMYK << /FunctionType 2 /Domain [0 1] /C0 [0 0 0 0] /C1 [0 0.5 0.6 0.1] /N 1 >>] >> >>",
        b"/S cs 1 scn 0 0 2 2 re f",
    );
    pdf.set(
        resources,
        format!(
            "<< /ColorSpace << /CS0 [/Separation /Gold /DeviceCMYK {gold} 0 R] \
             /CS1 [/DeviceN [/Cyan /Silver] /DeviceCMYK {devicen_tint} 0 R << /Colorants << /Silver [/Separation /Silver /DeviceCMYK {silver} 0 R] >> >>] >> \
             /XObject << /Im0 {image} 0 R /Fm0 {form} 0 R >> /Font << /F1 {helvetica} 0 R >> \
             /ExtGState << /GS0 {multiply} 0 R >> /Shading << /Sh0 {shading} 0 R >> /Pattern << /P0 {pattern} 0 R >> >>"
        ),
    );

    let stamp_look = pdf.stream(
        "/Type /XObject /Subtype /Form /BBox [0 0 10 10]",
        b"0 0 0 1 K 0 0 10 10 re S",
    );
    let stamp = pdf.add(format!(
        "<< /Type /Annot /Subtype /Stamp /Rect [0 0 10 10] /F 4 /AP << /N {stamp_look} 0 R >> >>"
    ));
    let link = pdf.add("<< /Type /Annot /Subtype /Link /Rect [0 0 10 10] >>");

    let content1 = pdf.stream(
        "",
        b"1 0 0 rg 0 0 10 10 re f /CS0 cs 1 scn 0 0 5 5 re f /Im0 Do /Sh0 sh BI /W 1 /H 1 /CS /G /BPC 8 ID \x80 EI",
    );
    let content2 = pdf.stream("", b"");
    let content3 = pdf.stream(
        "",
        b"0 0 0 1 k BT /F1 12 Tf (Hi) Tj ET /Fm0 Do /CS1 cs 1 1 scn /Pattern cs /P0 scn 0 0 5 5 re f",
    );
    let page1 = pdf.add(format!(
        "<< /Type /Page /Parent {pages} 0 R /Contents {content1} 0 R /BleedBox [5 5 595 795] \
         /TrimBox [10 10 590 790] /ArtBox [20 20 580 780] /Annots [{stamp} 0 R {link} 0 R] >>"
    ));
    let page2 = pdf.add(format!(
        "<< /Type /Page /Parent {pages} 0 R /MediaBox [0 0 300 400] /CropBox [0 0 300 400] /Rotate 0 \
         /UserUnit 2 /Contents {content2} 0 R /Resources << >> /Group << /S /Transparency /CS /DeviceRGB >> >>"
    ));
    let page3 = pdf.add(format!(
        "<< /Type /Page /Parent {pages} 0 R /Contents {content3} 0 R >>"
    ));
    pdf.set(
        pages,
        format!(
            "<< /Type /Pages /Kids [{page1} 0 R {page2} 0 R {page3} 0 R] /Count 3 \
             /MediaBox [0 0 600 800] /Rotate 90 /Resources {resources} 0 R >>"
        ),
    );

    let profile = pdf.stream("/N 4", &icc_profile(b"CMYK", "Test CMYK"));
    let intent = pdf.add(format!(
        "<< /Type /OutputIntent /S /GTS_PDFX /OutputConditionIdentifier (FOGRA39) \
         /RegistryName (http://www.color.org) /DestOutputProfile {profile} 0 R >>"
    ));
    let text_layer = pdf.add("<< /Type /OCG /Name (Text) >>");
    let mut hidden = b"<< /Type /OCG /Name (Bema".to_vec();
    hidden.push(0xDF); // PDFDocEncoding for the sharp s
    hidden.extend_from_slice(b"ung) >>");
    let hidden_layer = pdf.add(hidden);
    pdf.set(
        catalog,
        format!(
            "<< /Type /Catalog /Pages {pages} 0 R /Version /1.7 /OutputIntents [{intent} 0 R] \
             /OCProperties << /OCGs [{text_layer} 0 R {hidden_layer} 0 R] /D << /OFF [{hidden_layer} 0 R] >> >> >>"
        ),
    );
    let info = pdf.add("<< /GTS_PDFXVersion (PDF/X-4) /Title (Test) >>");
    pdf.finish("1.6", catalog, Some(info))
}

#[test]
fn boxes_follow_inheritance_and_fallbacks() {
    let dir = temp_dir("analyze-boxes");
    let a = run(&write(&dir, "sink.pdf", &kitchen_sink()));
    assert!(a.report.repairs.is_empty(), "{:?}", a.report.repairs);
    assert_eq!(
        a.meta.pdf_version, "1.7",
        "catalog /Version wins over the header"
    );

    let pages = &a.meta.pages;
    assert_eq!(pages.len(), 3);
    let first = &pages[0].boxes;
    assert_eq!(first.media, Rect::new(0.0, 0.0, 600.0, 800.0));
    assert_eq!(first.crop, None);
    assert_eq!(first.bleed, Some(Rect::new(5.0, 5.0, 595.0, 795.0)));
    assert_eq!(first.trim, Some(Rect::new(10.0, 10.0, 590.0, 790.0)));
    assert_eq!(first.art, Some(Rect::new(20.0, 20.0, 580.0, 780.0)));
    assert_eq!(first.rotate, Quadrant::R90);
    assert_eq!(first.user_unit, 1.0);

    let second = &pages[1].boxes;
    assert_eq!(second.media, Rect::new(0.0, 0.0, 300.0, 400.0));
    assert_eq!(second.crop, Some(Rect::new(0.0, 0.0, 300.0, 400.0)));
    assert_eq!(second.trim, None);
    assert_eq!(second.rotate, Quadrant::R0);
    assert_eq!(second.user_unit, 2.0);
    assert_eq!(pages[2].boxes.rotate, Quadrant::R90);
    assert!(pages.iter().all(|p| p.objects.is_none()));
}

#[test]
fn colours_are_what_the_operators_use() {
    let dir = temp_dir("analyze-colours");
    let a = run(&write(&dir, "sink.pdf", &kitchen_sink()));
    let report = &a.report.pages;
    use ColorFamily::*;
    assert_eq!(
        report[0].colors.families,
        [DeviceGray, DeviceRgb, DeviceCmyk, Lab, IccRgb, Separation]
    );
    assert_eq!(
        report[0].colors.spots,
        [SpotColor {
            name: "Gold".into(),
            alternate: DeviceCmyk,
            full_tint: Some(vec![0.0, 0.2, 0.6, 0.1]),
        }]
    );
    assert!(
        !report[0].transparency,
        "a listed but unused blend mode does not count"
    );
    assert!(!report[0].overprint);
    assert_eq!(
        report[0].annotations,
        [
            AnnotationInfo {
                kind: "Stamp".into(),
                printable: true,
            },
            AnnotationInfo {
                kind: "Link".into(),
                printable: false,
            },
        ]
    );

    assert!(report[1].colors.families.is_empty());
    assert!(report[1].group);
    assert!(!report[1].transparency);

    assert_eq!(
        report[2].colors.families,
        [DeviceGray, DeviceCmyk, Separation, DeviceN]
    );
    let names: Vec<(&str, Option<&Vec<f64>>)> = report[2]
        .colors
        .spots
        .iter()
        .map(|s| (s.name.as_str(), s.full_tint.as_ref()))
        .collect();
    assert_eq!(
        names,
        [
            ("Gold", Some(&vec![0.0, 0.5, 0.6, 0.1])),
            ("Silver", Some(&vec![0.2, 0.1, 0.0, 0.3])),
        ]
    );
    assert!(report[2].transparency);
    assert!(report[2].overprint);

    assert_eq!(a.meta.spot_colors, ["Gold", "Silver"]);
    assert_eq!(a.meta.pages[0].spot_colors, ["Gold"]);
    assert!(a.meta.pages[1].spot_colors.is_empty());
}

#[test]
fn document_facts_and_findings() {
    let dir = temp_dir("analyze-document");
    let a = run(&write(&dir, "sink.pdf", &kitchen_sink()));
    let r = &a.report;
    assert_eq!(r.encryption, None);
    assert_eq!(r.pdfx_version.as_deref(), Some("PDF/X-4"));
    assert_eq!(r.output_intents.len(), 1);
    let intent = &r.output_intents[0];
    assert_eq!(intent.subtype, "GTS_PDFX");
    assert_eq!(intent.condition_identifier, "FOGRA39");
    assert_eq!(intent.registry, "http://www.color.org");
    let profile = intent.profile.as_ref().expect("profile");
    assert_eq!(profile.description, "Test CMYK");
    assert_eq!(profile.color_space, "CMYK");
    assert_eq!(profile.components, 4);
    assert_eq!(profile.hash.len(), 64);
    assert_eq!(
        r.layers,
        [
            LayerInfo {
                name: "Text".into(),
                visible: true,
            },
            LayerInfo {
                name: "Bemaßung".into(),
                visible: false,
            },
        ]
    );
    assert_eq!(
        r.fonts,
        [FontInfo {
            name: "Helvetica".into(),
            kind: "Type1".into(),
            embedded: false,
            subset: false,
            pages: vec![2],
        }]
    );

    let issues = a.issues(SourceId(uuid::Uuid::from_u128(7)), &CheckOptions::default());
    let found: Vec<(IssueCode, Vec<(&str, &str)>)> = issues
        .iter()
        .map(|i| {
            (
                i.code,
                i.args
                    .iter()
                    .map(|(k, v)| (k.as_str(), v.as_str()))
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            (IssueCode::RgbContent, vec![("pages", "1")]),
            (
                IssueCode::FontNotEmbedded,
                vec![("font", "Helvetica"), ("pages", "3")]
            ),
            (IssueCode::SpotNameConflict, vec![("color", "Gold")]),
        ]
    );
}

#[test]
fn results_depend_only_on_the_bytes() {
    let dir = temp_dir("analyze-determinism");
    let bytes = kitchen_sink();
    let a = run(&write(&dir, "one.pdf", &bytes));
    fs::create_dir_all(dir.join("elsewhere")).unwrap();
    let b = run(&write(&dir.join("elsewhere"), "other name.pdf", &bytes));
    assert_eq!(a, b);
    assert_eq!(
        serde_json::to_string(&a).unwrap(),
        serde_json::to_string(&b).unwrap()
    );
    assert_eq!(a.size, bytes.len() as u64);
    assert_eq!(a.sha256.len(), 64);
}

#[test]
fn pdfx_version_from_xmp_when_the_info_has_none() {
    let dir = temp_dir("analyze-xmp");
    let xmp = br#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF><rdf:Description pdfxid:GTS_PDFXVersion="PDF/X-1a:2003"/></rdf:RDF></x:xmpmeta>"#;
    let mut pdf = PdfBuilder::new();
    let catalog = pdf.reserve();
    let pages = pdf.reserve();
    let metadata = pdf.stream("/Type /Metadata /Subtype /XML", xmp);
    let page = pdf.add(format!(
        "<< /Type /Page /Parent {pages} 0 R /MediaBox [0 0 100 100] >>"
    ));
    pdf.set(
        pages,
        format!("<< /Type /Pages /Kids [{page} 0 R] /Count 1 >>"),
    );
    pdf.set(
        catalog,
        format!("<< /Type /Catalog /Pages {pages} 0 R /Metadata {metadata} 0 R >>"),
    );
    let a = run(&write(&dir, "xmp.pdf", &pdf.finish("1.3", catalog, None)));
    assert_eq!(a.report.pdfx_version.as_deref(), Some("PDF/X-1a:2003"));
    assert_eq!(a.meta.pdf_version, "1.3");
}

#[test]
fn damaged_files_are_repaired_and_say_so_without_their_path() {
    let dir = temp_dir("analyze-damaged");
    let mut bytes = one_page("1.4", "", b"0 0 1 rg 0 0 10 10 re f");
    let at = bytes
        .windows(9)
        .rposition(|w| w == b"startxref")
        .expect("startxref");
    bytes.truncate(at);
    bytes.extend_from_slice(b"startxref\n999999\n%%EOF\n");
    let path = write(&dir, "damaged.pdf", &bytes);
    let a = run(&path);
    assert!(!a.report.repairs.is_empty());
    let dir_text = dir.display().to_string();
    assert!(
        a.report
            .repairs
            .iter()
            .all(|r| !r.contains(&dir_text) && !r.contains("damaged.pdf")),
        "{:?}",
        a.report.repairs
    );
    assert_eq!(a.meta.pages.len(), 1);
    assert_eq!(a.report.pages[0].colors.families, [ColorFamily::DeviceRgb]);
    let codes: Vec<IssueCode> = a
        .issues(SourceId(uuid::Uuid::from_u128(1)), &CheckOptions::default())
        .iter()
        .map(|i| i.code)
        .collect();
    assert_eq!(codes, [IssueCode::SourceRepaired, IssueCode::RgbContent]);
}

#[test]
fn broken_content_is_noted_and_the_rest_still_counts() {
    let dir = temp_dir("analyze-broken-content");
    let path = write(
        &dir,
        "broken.pdf",
        &one_page("1.4", "", b"0 0 0 1 k ] } 0 0 10 10 re f (unterminated"),
    );
    let a = run(&path);
    assert!(!a.report.repairs.is_empty());
    assert!(
        a.report.pages[0]
            .colors
            .families
            .contains(&ColorFamily::DeviceCmyk)
    );
}

#[test]
fn odd_rotation_is_ignored_with_a_note() {
    let dir = temp_dir("analyze-rotate");
    let a = run(&write(
        &dir,
        "rotate.pdf",
        &one_page("1.4", "/Rotate 45", b""),
    ));
    assert_eq!(a.meta.pages[0].boxes.rotate, Quadrant::R0);
    assert!(
        a.report.repairs.iter().any(|r| r.contains("/Rotate 45")),
        "{:?}",
        a.report.repairs
    );
}

#[test]
fn self_referencing_forms_end() {
    let dir = temp_dir("analyze-cycle");
    let mut pdf = PdfBuilder::new();
    let catalog = pdf.reserve();
    let pages = pdf.reserve();
    let form = pdf.reserve();
    pdf.set(
        form,
        common::stream_body(
            &format!("/Type /XObject /Subtype /Form /BBox [0 0 1 1] /Resources << /XObject << /X {form} 0 R >> >>"),
            b"0 1 0 rg /X Do",
        ),
    );
    let content = pdf.stream("", b"/X Do");
    let page = pdf.add(format!(
        "<< /Type /Page /Parent {pages} 0 R /MediaBox [0 0 10 10] /Contents {content} 0 R \
         /Resources << /XObject << /X {form} 0 R >> >> >>"
    ));
    pdf.set(
        pages,
        format!("<< /Type /Pages /Kids [{page} 0 R] /Count 1 >>"),
    );
    pdf.set(catalog, format!("<< /Type /Catalog /Pages {pages} 0 R >>"));
    let a = run(&write(&dir, "cycle.pdf", &pdf.finish("1.4", catalog, None)));
    assert_eq!(a.report.pages[0].colors.families, [ColorFamily::DeviceRgb]);
}

#[test]
fn uncoloured_patterns_count_fonts_and_transparency_but_not_their_colours() {
    let dir = temp_dir("analyze-uncoloured-pattern");
    let mut pdf = PdfBuilder::new();
    let catalog = pdf.reserve();
    let pages = pdf.reserve();
    let font = pdf.add("<< /Type /Font /Subtype /Type1 /BaseFont /Courier >>");
    // Colours inside an uncoloured pattern are ignored when drawing; the base space decides.
    let pattern = pdf.stream(
        &format!(
            "/PatternType 1 /PaintType 2 /TilingType 1 /BBox [0 0 4 4] /XStep 4 /YStep 4 \
             /Resources << /Font << /F1 {font} 0 R >> /ExtGState << /G << /ca 0.5 >> >> >>"
        ),
        b"/G gs 1 0 0 rg BT /F1 4 Tf (x) Tj ET",
    );
    let content = pdf.stream("", b"/CS0 cs 0.5 /P0 scn 0 0 5 5 re f");
    let page = pdf.add(format!(
        "<< /Type /Page /Parent {pages} 0 R /MediaBox [0 0 10 10] /Contents {content} 0 R \
         /Resources << /ColorSpace << /CS0 [/Pattern /DeviceGray] >> /Pattern << /P0 {pattern} 0 R >> >> >>"
    ));
    pdf.set(
        pages,
        format!("<< /Type /Pages /Kids [{page} 0 R] /Count 1 >>"),
    );
    pdf.set(catalog, format!("<< /Type /Catalog /Pages {pages} 0 R >>"));
    let a = run(&write(
        &dir,
        "pattern.pdf",
        &pdf.finish("1.4", catalog, None),
    ));
    let page = &a.report.pages[0];
    assert_eq!(page.colors.families, [ColorFamily::DeviceGray]);
    assert!(page.transparency, "the pattern's constant alpha counts");
    assert_eq!(a.report.fonts.len(), 1);
    assert_eq!(a.report.fonts[0].name, "Courier");
    assert!(!a.report.fonts[0].embedded);
}

#[test]
fn fonts_chosen_by_a_graphics_state_count() {
    let dir = temp_dir("analyze-gstate-font");
    let mut pdf = PdfBuilder::new();
    let catalog = pdf.reserve();
    let pages = pdf.reserve();
    let font = pdf.add("<< /Type /Font /Subtype /TrueType /BaseFont /ABCDEF+Arial >>");
    let content = pdf.stream("", b"/GS0 gs BT (x) Tj ET");
    let page = pdf.add(format!(
        "<< /Type /Page /Parent {pages} 0 R /MediaBox [0 0 10 10] /Contents {content} 0 R \
         /Resources << /ExtGState << /GS0 << /Font [{font} 0 R 12] >> >> >> >>"
    ));
    pdf.set(
        pages,
        format!("<< /Type /Pages /Kids [{page} 0 R] /Count 1 >>"),
    );
    pdf.set(catalog, format!("<< /Type /Catalog /Pages {pages} 0 R >>"));
    let a = run(&write(
        &dir,
        "gstate.pdf",
        &pdf.finish("1.4", catalog, None),
    ));
    assert_eq!(a.report.fonts.len(), 1, "{:?}", a.report.fonts);
    let f = &a.report.fonts[0];
    assert_eq!((f.name.as_str(), f.kind.as_str()), ("Arial", "TrueType"));
    assert!(f.subset && !f.embedded);
    assert_eq!(f.pages, [0]);
}

#[test]
fn encrypted_files_open_with_the_right_password_only() {
    let dir = temp_dir("analyze-encrypted");
    let plain = write(&dir, "plain.pdf", &one_page("1.4", "", b"0 0 0 1 k"));

    assert!(run(&plain).report.repairs.is_empty());

    let owner_only = dir.join("owner-only.pdf");
    spork_qpdf::write_encrypted_copy(&plain, &owner_only, "", "owner").unwrap();
    let a = run(&owner_only);
    assert!(a.report.repairs.is_empty(), "{:?}", a.report.repairs);
    assert_eq!(
        a.report.encryption,
        Some(Encryption {
            user_password: false,
        })
    );
    let codes: Vec<IssueCode> = a
        .issues(SourceId(uuid::Uuid::from_u128(1)), &CheckOptions::default())
        .iter()
        .map(|i| i.code)
        .collect();
    assert_eq!(codes, [IssueCode::SourceProtected]);

    let locked = dir.join("locked.pdf");
    spork_qpdf::write_encrypted_copy(&plain, &locked, "geheim", "owner").unwrap();
    for password in [None, Some(""), Some("falsch")] {
        let result = analyze(&locked, password, &mut |_, _| true);
        assert!(
            matches!(
                result,
                Err(AnalyzeError::Pdf(spork_qpdf::Error::Password(_)))
            ),
            "{password:?}: {result:?}"
        );
    }
    let a = analyze(&locked, Some("geheim"), &mut |_, _| true).unwrap();
    assert_eq!(
        a.report.encryption,
        Some(Encryption {
            user_password: true,
        })
    );
    assert_eq!(a.report.pages[0].colors.families, [ColorFamily::DeviceCmyk]);
}

#[test]
fn progress_counts_pages_and_can_cancel() {
    let dir = temp_dir("analyze-progress");
    let path = write(&dir, "sink.pdf", &kitchen_sink());
    let mut seen = Vec::new();
    analyze(&path, None, &mut |done, all| {
        seen.push((done, all));
        true
    })
    .unwrap();
    assert_eq!(seen, [(0, 3), (1, 3), (2, 3), (3, 3)]);

    let result = analyze(&path, None, &mut |done, _| done < 1);
    assert!(matches!(result, Err(AnalyzeError::Cancelled)), "{result:?}");
}

#[test]
fn missing_files_are_io_errors() {
    let dir = temp_dir("analyze-missing");
    let result = analyze(&dir.join("nope.pdf"), None, &mut |_, _| true);
    assert!(matches!(result, Err(AnalyzeError::Io { .. })), "{result:?}");
}

/// Measures the structural analysis of `book-1024` (`cargo xtask gen-fixtures --only
/// book-1024`). Run with `--release --run-ignored only --no-capture`; the shim is compiled
/// without optimization in test builds (2026-12-07: 0.2 s release, 2.3 s debug, Linux).
#[test]
#[ignore = "measurement; needs fixtures/generated/book-1024.pdf"]
#[allow(
    clippy::disallowed_methods,
    reason = "times the test run only; the analysis itself reads no clock"
)]
fn measure_analysis_book_1024() {
    let book = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/generated/book-1024.pdf");
    assert!(
        book.is_file(),
        "run `cargo xtask gen-fixtures --only book-1024` first"
    );
    let start = std::time::Instant::now();
    let a = run(&book);
    let elapsed = start.elapsed();
    assert_eq!(a.meta.pages.len(), 1024);
    assert!(a.report.repairs.is_empty(), "{:?}", a.report.repairs);
    println!("analysis of book-1024: {elapsed:?}");
}
