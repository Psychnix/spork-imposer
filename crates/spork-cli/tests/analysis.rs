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
    let analysis = analyze_in_workers(&mut pdf, Some(&mut render), &source, None, &mut |d, t| {
        steps.push((d, t));
    })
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
fn without_a_render_worker_only_the_structure_is_there() {
    let dir = temp_dir("analysis-workers-structure");
    let source = dir.join("source.pdf");
    spork_qpdf::spike::write_bleed_source(&source).expect("source");
    let mut pdf = pdf_worker();
    let mut steps = Vec::new();
    let analysis = analyze_in_workers(&mut pdf, None, &source, None, &mut |d, t| {
        steps.push((d, t));
    })
    .expect("analysis");
    assert_eq!(steps, [(0, 2), (1, 2), (2, 2)]);
    assert!(analysis.meta.pages.iter().all(|p| p.objects.is_none()));

    let locked = dir.join("locked.pdf");
    spork_qpdf::write_encrypted_copy(&source, &locked, "geheim", "owner").expect("encrypt");
    let result = analyze_in_workers(&mut pdf, None, &locked, None, &mut |_, _| {});
    assert!(
        matches!(result, Err(AnalysisError::PasswordRequired(_))),
        "{result:?}"
    );
    let result = analyze_in_workers(&mut pdf, None, &dir.join("gone.pdf"), None, &mut |_, _| {});
    assert!(
        matches!(result, Err(AnalysisError::Failed(_))),
        "{result:?}"
    );
}
