// SPDX-License-Identifier: GPL-3.0-or-later

//! The PDFium render worker as a child process: thumbnails, errors, start-up cost.
//!
//! These tests need the PDFium library from `cargo xtask fetch-pdfium`. Without it they are
//! skipped with a message, unless `SPORK_REQUIRE_PDFIUM` is set (the CI sets it).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use spork_render::{Error, Image, RenderWorker};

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
    let doc = worker.open(&source).expect("open");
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

    assert!(matches!(worker.open(&broken), Err(Error::Failed(_))));
    assert!(matches!(
        worker.open(&dir.join("missing.pdf")),
        Err(Error::Failed(_))
    ));

    let source = dir.join("source.pdf");
    spork_qpdf::spike::write_bleed_source(&source).expect("source");
    let doc = worker.open(&source).expect("open");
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
    let doc = worker.open(&book).expect("open");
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
