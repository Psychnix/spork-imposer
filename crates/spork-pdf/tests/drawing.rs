// SPDX-License-Identifier: GPL-3.0-or-later

//! Drawing to PDF: structure, page boxes, determinism and extractable text.

mod common;

use common::temp_dir;
use spork_geom::{Point, Rect, Size, Transform};
use spork_model::RenderContext;
use spork_model::drawing::{Color, DrawItem, DrawPage, Drawing, Pen, TextAnchor};
use spork_model::imposed::Path;
use spork_pdf::drawing::{DrawingError, write};
use spork_qpdf::{Analyzer, check_file};

fn context() -> RenderContext {
    RenderContext {
        now: 1_796_830_200,
        utc_offset_minutes: 60,
        ..RenderContext::default()
    }
}

fn text(s: &str, x: f64, y: f64, angle: f64, anchor: TextAnchor, bold: bool) -> DrawItem {
    DrawItem::Text {
        text: s.into(),
        at: Point::new(x, y),
        size: 12.0,
        angle,
        anchor,
        bold,
        color: Color::Rgb {
            r: 0.8,
            g: 0.0,
            b: 0.0,
        },
    }
}

fn sample() -> Drawing {
    let rect = |x, y, w, h| Path::rect(Rect::new(x, y, x + w, y + h));
    Drawing {
        title: "Schnittplan Größe".into(),
        pages: vec![
            DrawPage {
                size: Size::new(841.89, 595.276),
                items: vec![
                    DrawItem::Path {
                        path: rect(20.0, 20.0, 200.0, 100.0),
                        stroke: Some(Pen::dashed(Color::BLACK, 0.5, vec![3.0, 2.0])),
                        fill: Some(Color::Gray { level: 0.9 }),
                    },
                    DrawItem::Path {
                        path: rect(240.0, 20.0, 100.0, 100.0),
                        stroke: Some(Pen::solid(
                            Color::Cmyk {
                                c: 1.0,
                                m: 0.0,
                                y: 0.0,
                                k: 0.0,
                            },
                            1.0,
                        )),
                        fill: Some(Color::Rgb {
                            r: 1.0,
                            g: 0.9,
                            b: 0.2,
                        }),
                    },
                    DrawItem::Path {
                        path: Path::line(Point::new(0.0, 0.0), Point::new(50.0, 50.0)),
                        stroke: Some(Pen::solid(Color::BLACK, 0.25)),
                        fill: None,
                    },
                    DrawItem::Group {
                        transform: Transform::translate(400.0, 100.0),
                        items: vec![
                            DrawItem::Path {
                                path: rect(0.0, 0.0, 30.0, 30.0),
                                stroke: None,
                                fill: Some(Color::Cmyk {
                                    c: 0.0,
                                    m: 1.0,
                                    y: 1.0,
                                    k: 0.0,
                                }),
                            },
                            text("Äußerer Übergang", 0.0, 40.0, 0.0, TextAnchor::Start, false),
                        ],
                    },
                    text("Mitte ö", 300.0, 300.0, 0.0, TextAnchor::Middle, true),
                    text("Ende", 300.0, 320.0, 0.0, TextAnchor::End, false),
                    text("Gedreht 90°", 500.0, 300.0, 90.0, TextAnchor::Start, false),
                    text("Gedreht 30°", 600.0, 300.0, 30.0, TextAnchor::Middle, true),
                ],
            },
            DrawPage {
                size: Size::new(300.0, 200.0),
                items: vec![text("Seite 2", 10.0, 10.0, 0.0, TextAnchor::Start, false)],
            },
        ],
    }
}

fn written(
    name: &str,
    drawing: &Drawing,
    context: &RenderContext,
) -> (std::path::PathBuf, Vec<u8>) {
    let dir = temp_dir(name);
    let path = dir.join("drawing.pdf");
    write(drawing, context, &path).expect("write");
    let bytes = std::fs::read(&path).expect("read");
    (path, bytes)
}

#[test]
fn opens_with_the_right_pages_and_boxes() {
    let (path, bytes) = written("drawing-open", &sample(), &context());
    assert!(bytes.starts_with(b"%PDF-1.7\n"));
    assert!(check_file(&path).expect("check").is_clean());
    let mut doc = Analyzer::open(&path, None).expect("open");
    assert_eq!(doc.page_count().expect("pages"), 2);
    let first = doc.page_info(0).expect("page 1");
    assert!((first.media.width() - 841.89).abs() < 1e-3);
    assert!((first.media.height() - 595.276).abs() < 1e-3);
    let second = doc.page_info(1).expect("page 2");
    assert!((second.media.width() - 300.0).abs() < 1e-3);
    assert!((second.media.height() - 200.0).abs() < 1e-3);
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("/Producer (Spork Imposer)"));
    assert!(text.contains("/CreationDate (D:20261209163000+01'00')"));
}

#[test]
fn same_drawing_gives_same_bytes() {
    let drawing = sample();
    let (_, a) = written("drawing-det-a", &drawing, &context());
    let (_, b) = written("drawing-det-b", &drawing, &context());
    assert_eq!(a, b);
    let mut later = context();
    later.now += 1;
    let (_, c) = written("drawing-det-c", &drawing, &later);
    assert_ne!(a, c);
}

#[test]
fn content_uses_the_drawing_operators() {
    let (_, bytes) = written("drawing-ops", &sample(), &context());
    let streams = inflate_streams(&bytes);
    let page = streams
        .iter()
        .find(|s| s.contains("[3 2] 0 d"))
        .expect("content of page 1");
    // Fill first, then stroke, in one operator; the three colour kinds; a group.
    assert!(page.contains("0.9 g"));
    assert!(page.contains("1 0.9 0.2 rg"));
    assert!(page.contains("1 0 0 0 K"));
    assert!(page.contains("0 1 1 0 k"));
    assert!(page.contains("0 0 0 RG") || page.contains("0 G"));
    assert!(page.contains("q 1 0 0 1 400 100 cm"));
    assert!(page.contains("20 20 m 220 20 l 220 120 l 20 120 l h B"));
    // Rotation by 90° counter-clockwise: cos 0, sin 1.
    assert!(page.contains("q 0 1 -1 0 500 300 cm"));
}

#[test]
fn text_is_embedded_with_unicode_map() {
    let (_, bytes) = written("drawing-text", &sample(), &context());
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("/Subtype /Type0"));
    assert!(text.contains("/ToUnicode"));
    // Inter and Inter SemiBold are subsets of their own.
    assert_eq!(text.matches("/Subtype /Type0").count(), 2);
    let cmaps: String = inflate_streams(&bytes)
        .into_iter()
        .filter(|s| s.contains("beginbfchar") || s.contains("beginbfrange"))
        .collect();
    // Ä, ß, ö and the degree sign can be extracted again.
    for c in ["00C4", "00DF", "00F6", "00B0"] {
        assert!(
            cmaps.contains(&format!("<{c}>")),
            "{c} missing in ToUnicode"
        );
    }
}

#[test]
fn empty_drawing_is_an_error() {
    let dir = temp_dir("drawing-empty");
    let drawing = Drawing::default();
    let result = write(&drawing, &context(), &dir.join("x.pdf"));
    assert!(matches!(result, Err(DrawingError::Empty)));
}

/// All Flate streams of a file, inflated, as lossy text.
fn inflate_streams(bytes: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = find(bytes, b">>\nstream\n", at) {
        let start = i + b">>\nstream\n".len();
        let Some(end) = find(bytes, b"\nendstream", start) else {
            break;
        };
        if let Ok(data) = miniz_oxide::inflate::decompress_to_vec_zlib(&bytes[start..end]) {
            out.push(String::from_utf8_lossy(&data).into_owned());
        }
        at = end;
    }
    out
}

fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    haystack[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + from)
}
