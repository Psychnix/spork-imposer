// SPDX-License-Identifier: GPL-3.0-or-later

//! Rendered output of the composition (plan 6.4 items 2, 4 and 5): the bleed of a placed page
//! stays visible, generated bleed fills the bleed strips, marks are drawn with their knockout.
//!
//! Needs PDFium like `render.rs`; skipped without it unless `SPORK_REQUIRE_PDFIUM` is set.
//! Each render is also compared with its baseline in `tests/snapshots/` (render diff).

mod diff;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use spork_geom::{Insets, Point, Quadrant, Rect, Side, Transform};
use spork_model::compose::{ComposeFile, ComposePage, ComposeRequest, ComposeSource, FileContent};
use spork_model::imposed::{
    BleedFrame, BleedGen, MarkGeom, MarkOrigin, Path as ClipPath, PlacedMark, Placement,
    SourcePage, Surface, TextRun,
};
use spork_model::job::{BleedMode, RenderContext, SourceKind};
use spork_model::layout::{SlotKey, WorkStyle};
use spork_model::marks::MarkColor;
use spork_model::output::{OutputSettings, VariableMarks};
use spork_model::{ImposedSheet, LayoutId, MarkId, SheetKey, SourceId};
use spork_render::{Image, RenderWorker};

const MM: f64 = 72.0 / 25.4;

fn pdfium() -> Option<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let library = spork_render::pdfium::dev_library(&root)?;
    if library.is_file() {
        return Some(library);
    }
    assert!(
        std::env::var_os("SPORK_REQUIRE_PDFIUM").is_none(),
        "PDFium missing at {}; run `cargo xtask fetch-pdfium`",
        library.display()
    );
    eprintln!("SKIPPED: PDFium missing at {}", library.display());
    None
}

fn spawn() -> Option<RenderWorker> {
    let library = pdfium()?;
    let exe = Path::new(env!("CARGO_BIN_EXE_spork-render-worker"));
    Some(RenderWorker::spawn(exe, Some(&library)).expect("spawn render worker"))
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn id() -> SourceId {
    SourceId(uuid::Uuid::from_u128(1))
}

fn placement(trim: Rect, page_trim_origin: (f64, f64), bleed: f64) -> Placement {
    Placement {
        slot: SlotKey {
            side: Side::Front,
            index: 0,
        },
        logical_page: None,
        source: Some(SourcePage {
            source: id(),
            page_index: 0,
        }),
        folio: None,
        trim_rect: trim,
        clip: ClipPath::rect(trim.outset(Insets::uniform(bleed))),
        ctm: Transform::translate(trim.x0 - page_trim_origin.0, trim.y0 - page_trim_origin.1),
        generated_bleed: None,
        creep_shift: Point::default(),
        is_override: false,
        head: Quadrant::R0,
        spine: None,
    }
}

fn sheet(paper: Rect, placements: Vec<Placement>) -> ImposedSheet {
    ImposedSheet {
        id: SheetKey {
            layout: LayoutId(uuid::Uuid::from_u128(2)),
            index: 0,
        },
        part: None,
        index_in_part: 0,
        copies: 1,
        work_style: WorkStyle::Simplex,
        paper_rect: paper,
        plate_rect: None,
        printable_rect: paper,
        form_rect: None,
        front: Surface {
            placements,
            ..Surface::default()
        },
        back: None,
        yield_per_sheet: 1,
        run_length: 1,
    }
}

/// Writes the output of one sheet and renders it at `scale` pixels per point.
fn compose_and_render(
    worker: &mut RenderWorker,
    dir: &Path,
    source: &Path,
    sheet: ImposedSheet,
    scale: f64,
) -> Image {
    compose_and_render_as(worker, dir, source, sheet, scale, |_| {})
}

/// Like [`compose_and_render`], with the request changed by `adjust` first.
fn compose_and_render_as(
    worker: &mut RenderWorker,
    dir: &Path,
    source: &Path,
    sheet: ImposedSheet,
    scale: f64,
    adjust: impl FnOnce(&mut ComposeRequest),
) -> Image {
    let analysis = spork_pdf::analyze::analyze(source, None, &mut |_, _| true).expect("analysis");
    let size = sheet.paper_rect;
    let out = dir.join("sheet.pdf");
    let mut request = ComposeRequest {
        title: "Render".into(),
        producer: "test".into(),
        context: RenderContext::default(),
        settings: OutputSettings::default(),
        sources: vec![ComposeSource {
            id: id(),
            path: source.display().to_string(),
            kind: SourceKind::Pdf,
            fallback_dpi: None,
            analysis,
        }],
        sheets: vec![sheet],
        files: vec![ComposeFile {
            path: out.display().to_string(),
            pages: vec![ComposePage {
                sheet: 0,
                side: Side::Front,
                turn: Quadrant::R0,
                registration: None,
                label: None,
            }],
            content: FileContent::All,
            header: None,
        }],
        output_intent: None,
        cut_layer: false,
    };
    adjust(&mut request);
    spork_pdf::compose::compose(&request, &BTreeMap::new(), &mut |_, _| true).expect("compose");
    let doc = worker.open(&out, None).expect("open");
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (w, h) = (
        (size.width() * scale).round() as u32,
        (size.height() * scale).round() as u32,
    );
    let image = worker.thumbnail(doc.doc, 0, w, h).expect("render");
    worker.close(doc.doc).expect("close");
    image
}

/// The pixel at sheet point (`x`, `y`), y upwards.
fn at(image: &Image, scale: f64, x: f64, y: f64) -> [u8; 4] {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (px, py) = (
        (x * scale) as u32,
        (f64::from(image.height) - y * scale) as u32,
    );
    image.pixel(px, py).expect("pixel inside")
}

fn is_magenta(p: [u8; 4]) -> bool {
    p[0] > 180 && p[1] < 80 && p[2] > 100
}

fn is_white(p: [u8; 4]) -> bool {
    p.iter().all(|&c| c > 240)
}

fn is_black(p: [u8; 4]) -> bool {
    p[..3].iter().all(|&c| c < 60)
}

#[test]
fn the_bleed_of_a_placed_page_stays_visible() {
    let Some(mut worker) = spawn() else { return };
    let dir = temp_dir("compose-render-bleed");
    let source = dir.join("source.pdf");
    spork_qpdf::spike::write_bleed_source(&source).expect("source");
    let (_, trim) = spork_qpdf::spike::source_boxes();
    let paper = Rect::new(
        0.0,
        0.0,
        trim.width() + 40.0 * MM,
        trim.height() + 40.0 * MM,
    );
    let on_sheet = Rect::new(
        20.0 * MM,
        20.0 * MM,
        20.0 * MM + trim.width(),
        20.0 * MM + trim.height(),
    );
    let sheet = sheet(
        paper,
        vec![placement(on_sheet, (trim.llx, trim.lly), 3.0 * MM)],
    );
    let scale = 1.0;
    let image = compose_and_render(&mut worker, &dir, &source, sheet, scale);
    diff::compare("compose-bleed", &image);
    let mid_y = on_sheet.center().y;
    // 1.5 mm outside the trim edge: the magenta bleed of the page.
    let bleed = at(&image, scale, on_sheet.x0 - 1.5 * MM, mid_y);
    assert!(is_magenta(bleed), "bleed {bleed:?}");
    // Inside the trim: white page; 6 mm outside: clipped, white paper.
    let inside = at(&image, scale, on_sheet.x0 + 20.0 * MM, mid_y);
    assert!(is_white(inside), "inside {inside:?}");
    let paper_px = at(&image, scale, on_sheet.x0 - 6.0 * MM, mid_y);
    assert!(is_white(paper_px), "paper {paper_px:?}");
    assert!(worker.shutdown().expect("shutdown").success());
}

/// A 100 pt page without bleed: a 10 pt black band along its left edge, white elsewhere.
fn banded_source(path: &Path) {
    use spork_qpdf::{Composer, PageSpec, Rect as QRect};
    let mut composer = Composer::new().expect("composer");
    let media = QRect::new(0.0, 0.0, 100.0, 100.0);
    composer
        .add_page(
            &PageSpec::new(media),
            b"1 1 1 rg 0 0 100 100 re f 0 0 0 rg 0 0 10 100 re f",
            &[],
        )
        .expect("page");
    composer
        .write(path, &spork_qpdf::WriteOptions::default())
        .expect("write");
}

#[test]
fn generated_bleed_fills_the_strips() {
    let Some(mut worker) = spawn() else { return };
    let dir = temp_dir("compose-render-generated");
    let source = dir.join("band.pdf");
    banded_source(&source);
    let paper = Rect::new(0.0, 0.0, 200.0, 200.0);
    let trim = Rect::new(50.0, 50.0, 150.0, 150.0);
    let scale = 4.0;
    for (mode, outer) in [
        // Mirrored: the band reappears in the inner half of the left strip only.
        (None, false),
        (Some(BleedMode::Mirror), false),
        // Stretched: the outer millimetre (black) fills the whole strip.
        (Some(BleedMode::Stretch), true),
    ] {
        let mut p = placement(trim, (0.0, 0.0), 20.0);
        p.generated_bleed = mode.map(|mode| BleedGen {
            mode,
            insets: Insets::uniform(20.0),
            frame: None,
        });
        let image = compose_and_render(&mut worker, &dir, &source, sheet(paper, vec![p]), scale);
        let name = mode.map_or("none", |m| match m {
            BleedMode::Mirror => "mirror",
            BleedMode::Stretch => "stretch",
            BleedMode::Scale => "scale",
        });
        diff::compare(&format!("compose-generated-bleed-{name}"), &image);
        let near = at(&image, scale, 45.0, 100.0);
        let far = at(&image, scale, 35.0, 100.0);
        let right = at(&image, scale, 160.0, 100.0);
        let corner = at(&image, scale, 45.0, 45.0);
        assert!(is_black(at(&image, scale, 55.0, 100.0)), "{mode:?}: page");
        match mode {
            None => {
                assert!(is_white(near) && is_white(far), "{mode:?}: no copies");
            }
            Some(_) => {
                assert!(is_black(near), "{mode:?}: near {near:?}");
                assert_eq!(is_black(far), outer, "{mode:?}: far {far:?}");
                assert!(is_white(right), "{mode:?}: right {right:?}");
                assert!(is_black(corner), "{mode:?}: corner {corner:?}");
            }
        }
    }
    assert!(worker.shutdown().expect("shutdown").success());
}

#[test]
fn generated_bleed_turns_with_a_freely_rotated_page() {
    let Some(mut worker) = spawn() else { return };
    let dir = temp_dir("compose-render-generated-turned");
    let source = dir.join("band.pdf");
    banded_source(&source);
    let paper = Rect::new(0.0, 0.0, 200.0, 200.0);
    let trim = Rect::new(50.0, 50.0, 150.0, 150.0);
    let scale = 4.0;
    // Turned 45° clockwise about the trim centre, as the engine turns a free slot.
    let about = Transform::translate(-100.0, -100.0)
        .then(Transform::rotate_cw(45.0))
        .then(Transform::translate(100.0, 100.0));
    let mut p = placement(trim, (0.0, 0.0), 20.0);
    p.ctm = p.ctm.then(about);
    p.clip = p.clip.transformed(about);
    p.trim_rect = about.apply_rect(trim);
    p.generated_bleed = Some(BleedGen {
        mode: BleedMode::Mirror,
        insets: Insets::uniform(20.0),
        frame: Some(BleedFrame { trim, turn: about }),
    });
    let image = compose_and_render(&mut worker, &dir, &source, sheet(paper, vec![p]), scale);
    // Points given before the turn: the band, its mirror image in the left strip and the
    // corners, and white where the mirror shows the white part of the page.
    let pixel = |x: f64, y: f64| {
        let q = about.apply(Point::new(x, y));
        at(&image, scale, q.x, q.y)
    };
    for (x, y, black) in [
        (55.0, 100.0, true),
        (45.0, 100.0, true),
        (35.0, 100.0, false),
        (45.0, 140.0, true),
        (45.0, 45.0, true),
        (45.0, 155.0, true),
        (100.0, 45.0, false),
        (160.0, 100.0, false),
    ] {
        let p = pixel(x, y);
        if black {
            assert!(is_black(p), "({x}, {y}): {p:?}");
        } else {
            assert!(is_white(p), "({x}, {y}): {p:?}");
        }
    }
    assert!(worker.shutdown().expect("shutdown").success());
}

fn fill(r: Rect, color: MarkColor) -> MarkGeom {
    MarkGeom::Path {
        path: ClipPath::rect(r),
        stroke: None,
        fill: true,
        color,
    }
}

fn mark(geom: MarkGeom, above_content: bool, knockout: Option<f64>) -> PlacedMark {
    PlacedMark {
        origin: MarkOrigin::Instance {
            layout: LayoutId(uuid::Uuid::from_u128(2)),
            id: MarkId(uuid::Uuid::from_u128(3)),
        },
        layer: None,
        overprint: false,
        above_content,
        knockout,
        clip: None,
        geom,
        variable: false,
        crop: false,
        bounds: None,
    }
}

const MAGENTA: MarkColor = MarkColor::Process {
    c: 0.0,
    m: 1.0,
    y: 0.0,
    k: 0.0,
};

#[test]
fn marks_are_drawn_with_their_knockout() {
    let Some(mut worker) = spawn() else { return };
    let dir = temp_dir("compose-render-marks");
    let source = dir.join("band.pdf");
    banded_source(&source);
    let paper = Rect::new(0.0, 0.0, 200.0, 200.0);
    let trim = Rect::new(50.0, 50.0, 150.0, 150.0);
    let scale = 4.0;
    let mut s = sheet(paper, vec![placement(trim, (0.0, 0.0), 0.0)]);
    s.front.marks = vec![
        mark(
            fill(
                Rect::new(10.0, 10.0, 30.0, 30.0),
                MarkColor::Registration { tint: 1.0 },
            ),
            false,
            None,
        ),
        // On the black band of the page, cleared 2 pt around.
        mark(
            fill(Rect::new(53.0, 95.0, 57.0, 105.0), MAGENTA),
            true,
            Some(2.0),
        ),
        mark(
            MarkGeom::Text {
                runs: vec![TextRun {
                    text: "HHHH".into(),
                    origin: Point::new(0.0, 0.0),
                }],
                font: "Inter".into(),
                size: 20.0,
                color: MarkColor::Process {
                    c: 0.0,
                    m: 0.0,
                    y: 0.0,
                    k: 1.0,
                },
                ctm: Transform::translate(60.0, 165.0),
            },
            true,
            None,
        ),
    ];
    let image = compose_and_render(&mut worker, &dir, &source, s, scale);
    diff::compare("compose-marks", &image);
    let registration = at(&image, scale, 20.0, 20.0);
    assert!(is_black(registration), "registration {registration:?}");
    let mark = at(&image, scale, 55.0, 100.0);
    assert!(is_magenta(mark), "mark {mark:?}");
    let cleared = at(&image, scale, 51.5, 100.0);
    assert!(is_white(cleared), "knockout {cleared:?}");
    let band = at(&image, scale, 52.0, 120.0);
    assert!(is_black(band), "band {band:?}");
    // The letters: dark pixels inside the text box, none above it.
    let dark = |y0: f64, y1: f64| {
        let mut n = 0;
        let mut y = y0;
        while y < y1 {
            let mut x = 60.0;
            while x < 120.0 {
                if is_black(at(&image, scale, x, y)) {
                    n += 1;
                }
                x += 0.5;
            }
            y += 0.5;
        }
        n
    };
    assert!(dark(166.0, 178.0) > 100, "no text drawn");
    assert_eq!(dark(185.0, 195.0), 0);
    assert!(worker.shutdown().expect("shutdown").success());
}

#[test]
fn the_variable_data_draw_the_fixed_marks_asked_for() {
    let Some(mut worker) = spawn() else { return };
    let dir = temp_dir("compose-render-variable");
    let source = dir.join("band.pdf");
    banded_source(&source);
    let paper = Rect::new(0.0, 0.0, 200.0, 200.0);
    let trim = Rect::new(50.0, 50.0, 150.0, 150.0);
    let scale = 4.0;
    let black = MarkColor::Registration { tint: 1.0 };
    let mut s = sheet(paper, vec![placement(trim, (0.0, 0.0), 0.0)]);
    let mut crop = mark(
        fill(Rect::new(10.0, 10.0, 30.0, 30.0), black.clone()),
        false,
        None,
    );
    crop.crop = true;
    let other = mark(
        fill(Rect::new(170.0, 10.0, 190.0, 30.0), black),
        false,
        None,
    );
    let mut number = mark(
        fill(Rect::new(10.0, 170.0, 30.0, 190.0), MAGENTA),
        true,
        None,
    );
    number.variable = true;
    s.front.marks = vec![crop, other, number];
    for (extra, crop_shown, other_shown) in [
        (VariableMarks::None, false, false),
        (VariableMarks::Crop, true, false),
        (VariableMarks::All, true, true),
    ] {
        let image = compose_and_render_as(&mut worker, &dir, &source, s.clone(), scale, |r| {
            r.settings.variable_marks = extra;
            r.files[0].content = FileContent::Variable;
        });
        let shown = |p: [u8; 4]| !is_white(p);
        assert!(
            is_magenta(at(&image, scale, 20.0, 180.0)),
            "{extra:?}: variable"
        );
        assert_eq!(
            shown(at(&image, scale, 20.0, 20.0)),
            crop_shown,
            "{extra:?}: crop"
        );
        assert_eq!(
            shown(at(&image, scale, 180.0, 20.0)),
            other_shown,
            "{extra:?}: other"
        );
        // The placed page stays in the background.
        assert!(is_white(at(&image, scale, 52.0, 120.0)), "{extra:?}: page");
    }
}

#[test]
fn a_mark_clip_cuts_the_drawing() {
    let Some(mut worker) = spawn() else { return };
    let dir = temp_dir("compose-render-mark-clip");
    let source = dir.join("band.pdf");
    banded_source(&source);
    let paper = Rect::new(0.0, 0.0, 200.0, 200.0);
    let trim = Rect::new(50.0, 50.0, 150.0, 150.0);
    let scale = 4.0;
    let mut s = sheet(paper, vec![placement(trim, (0.0, 0.0), 0.0)]);
    let mut clipped = mark(
        fill(
            Rect::new(10.0, 10.0, 30.0, 30.0),
            MarkColor::Registration { tint: 1.0 },
        ),
        true,
        None,
    );
    clipped.clip = Some(Rect::new(0.0, 0.0, 20.0, 200.0));
    s.front.marks = vec![clipped];
    let image = compose_and_render(&mut worker, &dir, &source, s, scale);
    let inside = at(&image, scale, 15.0, 20.0);
    assert!(is_black(inside), "inside {inside:?}");
    let outside = at(&image, scale, 25.0, 20.0);
    assert!(is_white(outside), "outside {outside:?}");
}
