// SPDX-License-Identifier: GPL-3.0-or-later

//! Source analysis as the app runs it: PDF worker (`spork __worker pdf`) for the structure,
//! render worker for the object level, result into the cache (plan 6.2, ADR-0014).

use std::path::{Path, PathBuf};
use std::process::Command;

use spork_ipc::Worker;
use spork_ipc::pdf::PROTOCOL;
use spork_render::RenderWorker;
use spork_session::{AnalysisCache, AnalysisError, analyze_in_workers};

fn pdf_worker() -> Worker {
    let mut command = Command::new(env!("CARGO_BIN_EXE_spork"));
    command.args(["__worker", "pdf"]);
    Worker::spawn(command, PROTOCOL).expect("spawn pdf worker")
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The render worker next to `spork` with the fetched PDFium, or `None` to skip.
fn render_worker() -> Option<RenderWorker> {
    let exe = Path::new(env!("CARGO_BIN_EXE_spork")).with_file_name(format!(
        "spork-render-worker{}",
        std::env::consts::EXE_SUFFIX
    ));
    let library = spork_render::pdfium::dev_library(&workspace_root()).filter(|l| l.is_file());
    match (exe.is_file(), library) {
        (true, Some(library)) => {
            Some(RenderWorker::spawn(&exe, Some(&library)).expect("spawn render worker"))
        }
        _ => {
            assert!(
                std::env::var_os("SPORK_REQUIRE_PDFIUM").is_none(),
                "render worker or PDFium missing (build the workspace, `cargo xtask fetch-pdfium`)"
            );
            eprintln!("SKIPPED: render worker or PDFium missing");
            None
        }
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[test]
fn structure_and_object_level_end_in_the_cache() {
    let Some(mut render) = render_worker() else {
        return;
    };
    let dir = temp_dir("analysis-workers");
    let source = dir.join("source.pdf");
    spork_qpdf::spike::write_bleed_source(&source).expect("source");
    let mut pdf = pdf_worker();

    let mut steps = Vec::new();
    let analysis = analyze_in_workers(
        &mut pdf,
        Some(&mut render),
        &source,
        None,
        None,
        &mut |d, t| {
            steps.push((d, t));
        },
    )
    .expect("analysis");
    assert_eq!(steps.first(), Some(&(0, 4)));
    assert_eq!(steps.last(), Some(&(4, 4)));
    assert_eq!(analysis.meta.pages.len(), 2);
    for page in &analysis.meta.pages {
        let objects = page.objects.as_ref().expect("object level");
        let content = objects.content.expect("pages are not blank");
        assert!(content.width() > 0.0 && content.height() > 0.0);
    }

    let mut cache = AnalysisCache::with_dir(dir.join("cache"));
    let sha = analysis.sha256.clone();
    cache.put(analysis.clone()).1.expect("cache write");
    let (hash, _) =
        spork_model::analysis::sha256_of(std::fs::File::open(&source).unwrap()).unwrap();
    assert_eq!(hash, sha, "the cache key is the hash of the file");
    assert_eq!(
        *AnalysisCache::with_dir(dir.join("cache"))
            .get(&sha)
            .unwrap(),
        analysis
    );
}

#[test]
fn images_bring_their_object_level_from_the_pdf_worker() {
    let dir = temp_dir("analysis-workers-image");
    let source = dir.join("scan.png");
    // 200 × 100 pixels without a resolution chunk: the fallback decides the size.
    let file = std::fs::File::create(&source).expect("png");
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), 200, 100);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("png header");
    writer
        .write_image_data(&[128; 200 * 100 * 3])
        .expect("png data");
    writer.finish().expect("png end");

    let mut render = render_worker();
    let mut pdf = pdf_worker();
    let mut steps = Vec::new();
    let analysis = analyze_in_workers(
        &mut pdf,
        render.as_mut(),
        &source,
        None,
        Some(100),
        &mut |d, t| {
            steps.push((d, t));
        },
    )
    .expect("analysis");
    let total = if render.is_some() { 2 } else { 1 };
    assert_eq!(steps.last(), Some(&(total, total)));

    let image = analysis.meta.image.as_ref().expect("image source");
    assert_eq!((image.width_px, image.height_px), (200, 100));
    assert_eq!(image.dpi, [100.0, 100.0]);
    assert!(!image.dpi_from_file);
    let page = &analysis.meta.pages[0];
    assert_eq!(
        page.boxes.media,
        spork_geom::Rect::new(0.0, 0.0, 144.0, 72.0)
    );
    let objects = page
        .objects
        .as_ref()
        .expect("object level without rendering");
    assert_eq!(objects.content, Some(page.boxes.media));
    assert_eq!(objects.images.len(), 1);
    assert!((objects.images[0].ppi - 100.0).abs() < 1e-9);
    assert!(analysis.fits_fallback_dpi(100.0));
    assert!(!analysis.fits_fallback_dpi(300.0));

    let codes: Vec<_> = analysis
        .issues(
            spork_model::SourceId(uuid::Uuid::from_u128(1)),
            &spork_model::analysis::CheckOptions::default(),
        )
        .into_iter()
        .map(|i| i.code)
        .collect();
    use spork_model::IssueCode;
    assert_eq!(
        codes,
        [
            IssueCode::ImageDpiAssumed,
            IssueCode::LowResImage,
            IssueCode::RgbContent
        ]
    );
}

#[test]
fn without_a_render_worker_only_the_structure_is_there() {
    let dir = temp_dir("analysis-workers-structure");
    let source = dir.join("source.pdf");
    spork_qpdf::spike::write_bleed_source(&source).expect("source");
    let mut pdf = pdf_worker();
    let mut steps = Vec::new();
    let analysis = analyze_in_workers(&mut pdf, None, &source, None, None, &mut |d, t| {
        steps.push((d, t));
    })
    .expect("analysis");
    assert_eq!(steps, [(0, 2), (1, 2), (2, 2)]);
    assert!(analysis.meta.pages.iter().all(|p| p.objects.is_none()));

    let locked = dir.join("locked.pdf");
    spork_qpdf::write_encrypted_copy(&source, &locked, "geheim", "owner").expect("encrypt");
    let result = analyze_in_workers(&mut pdf, None, &locked, None, None, &mut |_, _| {});
    assert!(
        matches!(result, Err(AnalysisError::PasswordRequired(_))),
        "{result:?}"
    );
    let result = analyze_in_workers(
        &mut pdf,
        None,
        &dir.join("gone.pdf"),
        None,
        None,
        &mut |_, _| {},
    );
    assert!(
        matches!(result, Err(AnalysisError::Failed(_))),
        "{result:?}"
    );
}
