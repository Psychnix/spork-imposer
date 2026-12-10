// SPDX-License-Identifier: GPL-3.0-or-later

//! `--check <pdf>`: the whole pipeline without a window. One line per step; the exit code is
//! non-zero if a step failed or a template gives an error finding.

use std::path::Path;
use std::process::ExitCode;

use spork_model::Severity;

use crate::viewer::export;
use crate::viewer::job;
use crate::viewer::presets::Preset;
use crate::viewer::workers::{self, Paths};

/// Runs the check on `pdf`.
pub fn run(paths: &Paths, pdf: &Path) -> ExitCode {
    match steps(paths, pdf) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            println!("FAIL {e}");
            ExitCode::FAILURE
        }
    }
}

fn steps(paths: &Paths, pdf: &Path) -> Result<bool, String> {
    let mut ok = true;
    println!(
        "paths: pdf-worker={} render-worker={} pdfium={}",
        paths.pdf_worker.display(),
        paths.render_worker.display(),
        paths
            .pdfium
            .as_ref()
            .map_or_else(|| "missing".to_owned(), |p| p.display().to_string())
    );
    let source = workers::analyze(paths, pdf, &mut |_, _| {})?;
    println!(
        "ok analyse: {} pages, trim {:?} pt, sha256 {}…, {} bytes",
        source.page_count(),
        source.trim_size().unwrap_or_default(),
        &source.analysis.sha256[..12],
        source.analysis.size
    );

    let out_dir = std::env::temp_dir().join(format!("spork-viewer-check-{}", std::process::id()));
    std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    for marks in [true, false] {
        for preset in Preset::ALL {
            let built = job::build(preset, &source, marks)?;
            let imposed = built.impose();
            let placements: usize = imposed
                .sheets
                .iter()
                .map(|s| {
                    s.front.placements.len() + s.back.as_ref().map_or(0, |b| b.placements.len())
                })
                .sum();
            let marks_drawn: usize = imposed
                .sheets
                .iter()
                .map(|s| s.front.marks.len() + s.back.as_ref().map_or(0, |b| b.marks.len()))
                .sum();
            let errors = imposed
                .issues
                .iter()
                .filter(|i| i.severity == Severity::Error)
                .count();
            let status = if errors == 0 { "ok" } else { "FAIL" };
            ok &= errors == 0;
            println!(
                "{status} impose {preset:?} marks={marks}: {} sheets, {placements} placements, {marks_drawn} marks, {} findings ({errors} errors)",
                imposed.sheets.len(),
                imposed.issues.len(),
            );
            for issue in &imposed.issues {
                println!(
                    "     {:?} {:?} {:?}",
                    issue.severity, issue.code, issue.args
                );
            }
            if !marks {
                continue;
            }
            let out = out_dir.join(format!("{preset:?}.pdf"));
            let request = export::request(&imposed, &source, &out);
            let mut last = (0, 0);
            let files = export::write(paths, &request, &mut |d, t| last = (d, t))?;
            let size = std::fs::metadata(&out).map_err(|e| e.to_string())?.len();
            println!(
                "ok export {preset:?}: {} pages ({} steps), {size} bytes, {files:?}",
                request.files[0].pages.len(),
                last.1
            );
        }
    }
    let _ = std::fs::remove_dir_all(&out_dir);

    let mut render = workers::spawn_render_worker(paths)?;
    let doc = render.open(pdf, None).map_err(|e| e.to_string())?;
    let image = render
        .thumbnail(doc.doc, 0, workers::THUMB_EDGE, workers::THUMB_EDGE)
        .map_err(|e| e.to_string())?;
    let opaque = image
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .any(|px| px[..3] != [255, 255, 255]);
    println!(
        "ok thumbnail page 1: {}×{} px, not blank: {opaque}",
        image.width, image.height
    );
    ok &= opaque;
    Ok(ok)
}
