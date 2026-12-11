// SPDX-License-Identifier: GPL-3.0-or-later

//! The PDFium render worker as a child process: thumbnails, errors, start-up cost.
//!
//! These tests need the PDFium library from `cargo xtask fetch-pdfium`. Without it they are
//! skipped with a message, unless `SPORK_REQUIRE_PDFIUM` is set (the CI sets it).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use spork_render::{Error, Image, MAX_TILE_EDGE, RenderWorker, TILE_SIZE, tile_grid};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn worker_exe() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_spork-render-worker"))
}

/// The fetched PDFium library, or `None` if the test should be skipped.
fn pdfium() -> Option<PathBuf> {
    let library = spork_render::pdfium::dev_library(&workspace_root())?;
    if library.is_file() {
        return Some(library);
    }
    assert!(
        std::env::var_os("SPORK_REQUIRE_PDFIUM").is_none(),
        "PDFium missing at {}; run `cargo xtask fetch-pdfium`",
        library.display()
    );
    eprintln!(
        "SKIPPED: PDFium missing at {}; run `cargo xtask fetch-pdfium`",
        library.display()
    );
    None
}

fn spawn() -> Option<RenderWorker> {
    let library = pdfium()?;
    Some(RenderWorker::spawn(worker_exe(), Some(&library)).expect("spawn render worker"))
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn is_close(pixel: [u8; 4], rgba: [u8; 4]) -> bool {
    pixel.iter().zip(rgba).all(|(a, b)| a.abs_diff(b) <= 8)
}

#[test]
fn thumbnail_shows_bleed_and_keeps_aspect_ratio() {
    let Some(mut worker) = spawn() else { return };
    assert!(worker.program().starts_with("spork-render-worker "));
    worker.ping().expect("ping");

    let dir = temp_dir("render-thumbnail");
    let source = dir.join("source.pdf");
    spork_qpdf::spike::write_bleed_source(&source).expect("source");
    let doc = worker.open(&source, None).expect("open");
    assert_eq!(doc.pages, 2);

    let image = worker.thumbnail(doc.doc, 0, 200, 200).expect("thumbnail");
    // A5 plus 3 mm bleed on each side: 154 × 216 mm, so the height limits.
    assert_eq!(image.height, 200);
    let expected_width = 200.0 * 154.0 / 216.0;
    assert!(
        (f64::from(image.width) - expected_width).abs() <= 1.0,
        "{image:?}"
    );
    assert_eq!(image.rgba.len(), (image.width * image.height * 4) as usize);
    // The bleed (outside the trim box) is magenta, the trim area white.
    let corner = image.pixel(1, 1).expect("corner");
    assert!(is_magenta(corner), "{corner:?}");
    let inside = image
        .pixel(image.width / 4, image.height / 4)
        .expect("inside");
    assert!(is_close(inside, [255, 255, 255, 255]), "{inside:?}");

    worker.close(doc.doc).expect("close");
    assert!(worker.shutdown().expect("shutdown").success());
}

/// PDFium converts CMYK without a colour profile; accept any strong magenta.
fn is_magenta(pixel: [u8; 4]) -> bool {
    pixel[0] > 180 && pixel[1] < 80 && pixel[2] > 100 && pixel[3] == 255
}

#[test]
fn errors_are_reported_and_the_worker_survives() {
    let Some(mut worker) = spawn() else { return };
    let dir = temp_dir("render-errors");
    let broken = dir.join("broken.pdf");
    std::fs::write(&broken, b"%PDF-1.7\nnot really a PDF\n").expect("write");

    assert!(matches!(worker.open(&broken, None), Err(Error::Failed(_))));
    assert!(matches!(
        worker.open(&dir.join("missing.pdf"), None),
        Err(Error::Failed(_))
    ));

    let source = dir.join("source.pdf");
    spork_qpdf::spike::write_bleed_source(&source).expect("source");
    let doc = worker.open(&source, None).expect("open");
    assert!(matches!(
        worker.thumbnail(doc.doc, 2, 100, 100),
        Err(Error::Failed(_))
    ));
    assert!(matches!(
        worker.thumbnail(doc.doc, 0, 0, 100),
        Err(Error::Failed(_))
    ));
    // Larger than one frame can carry: refused, and the document stays open.
    match worker.thumbnail(doc.doc, 0, 8192, 8192) {
        Err(Error::Failed(message)) => assert!(message.contains("MiB"), "{message}"),
        other => panic!("expected a size error, got {other:?}"),
    }
    let image = worker
        .thumbnail(doc.doc, 0, 100, 100)
        .expect("document still open");
    assert!(image.width <= 100 && image.height <= 100);
    worker.close(doc.doc).expect("close");
    assert!(matches!(
        worker.thumbnail(doc.doc, 0, 100, 100),
        Err(Error::Failed(_))
    ));
    worker.ping().expect("still alive");
}

/// The tile `(col, row)` of a whole image of `full`: a copy of that part.
fn crop(full: &Image, col: u32, row: u32) -> Image {
    let (x0, y0) = (col * TILE_SIZE, row * TILE_SIZE);
    let width = (full.width - x0).min(TILE_SIZE);
    let height = (full.height - y0).min(TILE_SIZE);
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        let start = ((y0 + y) as usize * full.width as usize + x0 as usize) * 4;
        rgba.extend_from_slice(&full.rgba[start..start + width as usize * 4]);
    }
    Image {
        width,
        height,
        rgba,
    }
}

/// The largest difference of one channel between two images of the same size.
fn max_difference(a: &Image, b: &Image) -> u8 {
    assert_eq!((a.width, a.height), (b.width, b.height));
    a.rgba
        .iter()
        .zip(&b.rgba)
        .map(|(x, y)| x.abs_diff(*y))
        .max()
        .unwrap_or(0)
}

#[test]
fn tiles_are_pieces_of_the_thumbnail_of_the_same_size() {
    let Some(mut worker) = spawn() else { return };
    let dir = temp_dir("render-tiles");
    let source = dir.join("source.pdf");
    spork_qpdf::spike::write_bleed_source(&source).expect("source");
    let doc = worker.open(&source, None).expect("open");

    // A5 plus bleed is 154 × 216 mm, so 1024 px is 730 × 1024: two columns and two rows, the
    // right column narrower than 512.
    for page in 0..doc.pages {
        let whole = worker
            .thumbnail(doc.doc, page, 1024, 1024)
            .expect("thumbnail");
        assert_eq!(whole.height, 1024);
        let mut size = None;
        for (col, row) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let (tile, full) = worker.tile(doc.doc, page, 1024, col, row).expect("tile");
            assert_eq!(*size.get_or_insert(full), full);
            assert_eq!(full, (whole.width, whole.height), "page {page}");
            let part = crop(&whole, col, row);
            assert_eq!((tile.width, tile.height), (part.width, part.height));
            assert_eq!(
                tile.rgba.len(),
                tile.width as usize * tile.height as usize * 4
            );
            let difference = max_difference(&tile, &part);
            assert!(
                difference <= 1,
                "page {page} tile ({col}, {row}) differs by {difference}"
            );
        }
        assert_eq!(tile_grid(size.expect("size")), (2, 2));
    }
    // The right column is what is left of 730 px.
    let (right, _) = worker.tile(doc.doc, 0, 1024, 1, 0).expect("tile");
    assert_eq!((right.width, right.height), (730 - 512, 512));
}

#[test]
fn a_very_large_page_image_costs_no_more_than_its_tile() {
    let Some(mut worker) = spawn() else { return };
    let dir = temp_dir("render-tiles-large");
    let source = dir.join("source.pdf");
    spork_qpdf::spike::write_bleed_source(&source).expect("source");
    let doc = worker.open(&source, None).expect("open");
    // 32768 px is level 6: 23 000 × 32 768 pixels, far more than a frame could carry whole.
    let (tile, full) = worker
        .tile(doc.doc, 0, MAX_TILE_EDGE, 20, 30)
        .expect("tile");
    assert_eq!(full.1, MAX_TILE_EDGE);
    assert!(tile.width <= TILE_SIZE && tile.height <= TILE_SIZE);
    // The bleed lies outside the trim box and is magenta, the trim area white; the tile in
    // the corner of the page image shows the bleed.
    let (corner, _) = worker.tile(doc.doc, 0, MAX_TILE_EDGE, 0, 0).expect("tile");
    let pixel = corner.pixel(1, 1).expect("pixel");
    assert!(is_magenta(pixel), "{pixel:?}");
}

#[test]
fn tile_requests_that_do_not_fit_are_refused_and_the_worker_survives() {
    let Some(mut worker) = spawn() else { return };
    let dir = temp_dir("render-tiles-errors");
    let source = dir.join("source.pdf");
    spork_qpdf::spike::write_bleed_source(&source).expect("source");
    let doc = worker.open(&source, None).expect("open");
    for (page, edge, col, row) in [
        (0, 1024, 2, 0),
        (0, 1024, 0, 2),
        (0, 0, 0, 0),
        (0, MAX_TILE_EDGE + 1, 0, 0),
        (9, 1024, 0, 0),
    ] {
        assert!(
            matches!(
                worker.tile(doc.doc, page, edge, col, row),
                Err(Error::Failed(_))
            ),
            "{page} {edge} {col} {row}"
        );
    }
    worker.tile(doc.doc, 0, 1024, 1, 1).expect("still alive");
}

#[test]
fn missing_library_is_reported_not_fatal() {
    let dir = temp_dir("render-no-library");
    let mut worker = RenderWorker::spawn(worker_exe(), Some(&dir.join("no-pdfium.so")))
        .expect("worker starts without PDFium");
    match worker.ping() {
        Err(Error::Failed(message)) => assert!(message.contains("PDFium"), "{message}"),
        other => panic!("expected a PDFium error, got {other:?}"),
    }
}

/// Measures time to the first thumbnail and for all thumbnails of `book-1024`
/// (`cargo xtask gen-fixtures --only book-1024`). Run with `--run-ignored only --no-capture`.
#[test]
#[ignore = "measurement; needs fixtures/generated/book-1024.pdf"]
fn measure_thumbnails_book_1024() {
    let book = workspace_root().join("fixtures/generated/book-1024.pdf");
    assert!(
        book.is_file(),
        "run `cargo xtask gen-fixtures --only book-1024` first"
    );
    let library = pdfium().expect("PDFium required for the measurement");
    const EDGE: u32 = 256;

    let start = Instant::now();
    let mut worker = RenderWorker::spawn(worker_exe(), Some(&library)).expect("spawn");
    worker.ping().expect("ping");
    let ready = start.elapsed();
    let doc = worker.open(&book, None).expect("open");
    assert_eq!(doc.pages, 1024);
    let opened = start.elapsed();
    let first = worker.thumbnail(doc.doc, 0, EDGE, EDGE).expect("first");
    let first_at = start.elapsed();

    let mut bytes = image_bytes(&first);
    let mut slowest = Duration::ZERO;
    for page in 1..doc.pages {
        let t = Instant::now();
        let image = worker
            .thumbnail(doc.doc, page, EDGE, EDGE)
            .expect("thumbnail");
        slowest = slowest.max(t.elapsed());
        bytes += image_bytes(&image);
    }
    let all = start.elapsed();
    let per_page = (all - first_at) / (doc.pages - 1);
    eprintln!(
        "render worker, {} ({}), {EDGE} px thumbnails:\n  \
         worker ready      {:>8.2} ms\n  \
         document open     {:>8.2} ms\n  \
         first thumbnail   {:>8.2} ms\n  \
         all 1024          {:>8.2} ms ({:.2} ms per page, slowest {:.2} ms, {} MiB transferred)",
        std::env::consts::OS,
        std::env::consts::ARCH,
        ms(ready),
        ms(opened),
        ms(first_at),
        ms(all),
        ms(per_page),
        ms(slowest),
        bytes / (1024 * 1024)
    );
}

fn image_bytes(image: &Image) -> usize {
    image.rgba.len()
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// Writes a PDF from numbered object bodies (object 1 is the catalog) with a correct xref.
fn build_pdf(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

fn stream(dict: &str, data: &[u8]) -> Vec<u8> {
    let mut v = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
    v.extend_from_slice(data);
    v.extend_from_slice(b"\nendstream");
    v
}

fn objects_pdf() -> Vec<u8> {
    let page = |contents: u32, resources: &str| {
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Contents {contents} 0 R \
             /Resources << {resources} >> >>"
        )
        .into_bytes()
    };
    build_pdf(&[
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 >>".to_vec(),
        page(6, "/XObject << /Im0 8 0 R /Fm0 9 0 R >>"),
        page(7, ""),
        page(10, ""),
        stream(
            "",
            b"q 72 0 0 36 10 20 cm /Im0 Do Q q 0.5 0 0 0.5 100 100 cm /Fm0 Do Q",
        ),
        stream("", b""),
        stream(
            "/Type /XObject /Subtype /Image /Width 100 /Height 50 \
             /ColorSpace /DeviceGray /BitsPerComponent 8",
            &[128u8; 5000],
        ),
        stream(
            "/Type /XObject /Subtype /Form /BBox [0 0 100 100] \
             /Resources << /XObject << /Im0 8 0 R >> >>",
            b"q 72 0 0 36 0 0 cm /Im0 Do Q",
        ),
        stream("", b"0 0 1 rg 30 40 50 60 re f"),
    ])
}

fn assert_bounds(b: &spork_render::Bounds, expected: [f64; 4]) {
    let got = [b.x0, b.y0, b.x1, b.y1];
    assert!(
        got.iter().zip(expected).all(|(a, e)| (a - e).abs() < 0.01),
        "{got:?} != {expected:?}"
    );
}

#[test]
fn objects_report_content_and_image_resolution() {
    let Some(mut worker) = spawn() else { return };
    let dir = temp_dir("render-objects");
    let file = dir.join("objects.pdf");
    std::fs::write(&file, objects_pdf()).expect("write");
    let doc = worker.open(&file, None).expect("open");
    assert_eq!(doc.pages, 3);

    let page0 = worker.objects(doc.doc, 0).expect("objects 0");
    assert_bounds(&page0.content.expect("content"), [10.0, 20.0, 136.0, 118.0]);
    assert_eq!(page0.images.len(), 2, "{page0:?}");
    let (first, second) = (&page0.images[0], &page0.images[1]);
    assert_eq!((first.width_px, first.height_px), (100, 50));
    assert_bounds(&first.bounds, [10.0, 20.0, 82.0, 56.0]);
    assert!((first.ppi - 100.0).abs() < 0.5, "{first:?}");
    assert_bounds(&second.bounds, [100.0, 100.0, 136.0, 118.0]);
    assert!((second.ppi - 200.0).abs() < 0.5, "{second:?}");

    let page1 = worker.objects(doc.doc, 1).expect("objects 1");
    assert_eq!(page1.content, None);
    assert!(page1.images.is_empty());

    let page2 = worker.objects(doc.doc, 2).expect("objects 2");
    assert_bounds(&page2.content.expect("content"), [30.0, 40.0, 80.0, 100.0]);
    assert!(page2.images.is_empty());

    assert!(matches!(worker.objects(doc.doc, 3), Err(Error::Failed(_))));
}

#[test]
fn encrypted_file_needs_its_password() {
    let Some(mut worker) = spawn() else { return };
    let dir = temp_dir("render-password");
    let plain = dir.join("plain.pdf");
    let locked = dir.join("locked.pdf");
    std::fs::write(&plain, objects_pdf()).expect("write");
    spork_qpdf::write_encrypted_copy(&plain, &locked, "user-pw", "owner-pw").expect("encrypt");

    assert!(matches!(worker.open(&locked, None), Err(Error::Failed(_))));
    assert!(matches!(
        worker.open(&locked, Some("wrong")),
        Err(Error::Failed(_))
    ));
    let doc = worker
        .open(&locked, Some("user-pw"))
        .expect("open with password");
    assert_eq!(doc.pages, 3);
}

/// A form with its own `/Matrix` (scale 2) and a page whose MediaBox starts at (100, 100) with
/// `/Rotate 90`: bounds stay in the user space of the content stream, the form matrix counts.
#[test]
fn form_matrix_and_page_origin_count_correctly() {
    let Some(mut worker) = spawn() else { return };
    let dir = temp_dir("render-objects-matrix");
    let file = dir.join("matrix.pdf");
    let pdf = build_pdf(&[
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [100 100 400 300] /Rotate 90 /Contents 4 0 R \
           /Resources << /XObject << /Fm0 6 0 R /Im0 5 0 R >> >> >>"
            .to_vec(),
        stream(
            "",
            b"q 1 0 0 1 110 120 cm /Fm0 Do Q q 36 0 0 18 200 200 cm /Im0 Do Q",
        ),
        stream(
            "/Type /XObject /Subtype /Image /Width 100 /Height 50 \
             /ColorSpace /DeviceGray /BitsPerComponent 8",
            &[128u8; 5000],
        ),
        stream(
            "/Type /XObject /Subtype /Form /BBox [0 0 100 100] /Matrix [2 0 0 2 0 0] \
             /Resources << /XObject << /Im0 5 0 R >> >>",
            b"q 72 0 0 36 0 0 cm /Im0 Do Q",
        ),
    ]);
    std::fs::write(&file, pdf).expect("write");
    let doc = worker.open(&file, None).expect("open");
    let page = worker.objects(doc.doc, 0).expect("objects");
    assert_eq!(page.images.len(), 2, "{page:?}");
    // Image in the form: 72 x 36 pt, scaled 2 by the form matrix, moved by (110, 120).
    assert_bounds(&page.images[0].bounds, [110.0, 120.0, 254.0, 192.0]);
    assert!(
        (page.images[0].ppi - 50.0).abs() < 0.5,
        "{:?}",
        page.images[0]
    );
    // Image on the page: 100 px over 36 pt = 200 ppi.
    assert_bounds(&page.images[1].bounds, [200.0, 200.0, 236.0, 218.0]);
    assert!(
        (page.images[1].ppi - 200.0).abs() < 0.5,
        "{:?}",
        page.images[1]
    );
    assert_bounds(
        &page.content.expect("content"),
        [110.0, 120.0, 254.0, 218.0],
    );
}
