// SPDX-License-Identifier: GPL-3.0-or-later

//! Worker access of the viewer: the shared helpers of [`crate::workers`] plus the analysis
//! of one source in a PDF worker.

use std::path::Path;

use spork_model::analysis::SourceAnalysis;

use crate::viewer::job::Source;
pub use crate::workers::{Missing, Paths, spawn_pdf_worker, spawn_render_worker};

/// Largest edge of a page thumbnail in pixels.
pub const THUMB_EDGE: u32 = 512;

/// Analyses the structure of `path` in a PDF worker (no render worker: the structure is all
/// the engine needs).
///
/// # Errors
/// With a readable message.
pub fn analyze(
    paths: &Paths,
    path: &Path,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<Source, String> {
    let mut worker = spawn_pdf_worker(paths)?;
    let analysis: SourceAnalysis =
        spork_session::analyze_in_workers(&mut worker, None, path, None, None, progress)
            .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Source {
        path: path.to_path_buf(),
        analysis: std::sync::Arc::new(analysis),
    })
}
