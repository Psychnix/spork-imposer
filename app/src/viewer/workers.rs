// SPDX-License-Identifier: GPL-3.0-or-later

//! Finding and starting the worker processes (ADR-0014): the PDF worker (`spork __worker pdf`)
//! and the render worker with PDFium. The app never reads a foreign PDF itself.

use std::path::{Path, PathBuf};
use std::process::Command;

use spork_ipc::Worker;
use spork_model::analysis::SourceAnalysis;
use spork_render::RenderWorker;

use crate::viewer::job::Source;

/// Largest edge of a page thumbnail in pixels.
pub const THUMB_EDGE: u32 = 512;

/// Where the helper programs are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    /// The `spork` executable (PDF worker).
    pub pdf_worker: PathBuf,
    /// The `spork-render-worker` executable.
    pub render_worker: PathBuf,
    /// The PDFium library, if one was found.
    pub pdfium: Option<PathBuf>,
}

/// What is missing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Missing {
    /// The PDF worker executable, with the option that overrides it.
    PdfWorker(PathBuf),
    /// The render worker executable.
    RenderWorker(PathBuf),
    /// PDFium.
    Pdfium,
}

impl Paths {
    /// Looks for the programs: explicit option, next to the app executable, then (PDFium only)
    /// the source checkout the app was built from.
    #[must_use]
    pub fn discover(
        pdf_worker: Option<PathBuf>,
        render_worker: Option<PathBuf>,
        pdfium: Option<PathBuf>,
    ) -> Self {
        let here = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        let beside = |name: &str| here.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        let pdfium = pdfium.or_else(|| {
            let next_to_app = here.join(spork_render::pdfium::library_file_name());
            if next_to_app.is_file() {
                return Some(next_to_app);
            }
            spork_render::pdfium::dev_library(&checkout()).filter(|p| p.is_file())
        });
        Self {
            pdf_worker: pdf_worker.unwrap_or_else(|| beside("spork")),
            render_worker: render_worker.unwrap_or_else(|| beside("spork-render-worker")),
            pdfium,
        }
    }

    /// The programs that cannot be found.
    #[must_use]
    pub fn missing(&self) -> Vec<Missing> {
        let mut out = Vec::new();
        if !self.pdf_worker.is_file() {
            out.push(Missing::PdfWorker(self.pdf_worker.clone()));
        }
        if !self.render_worker.is_file() {
            out.push(Missing::RenderWorker(self.render_worker.clone()));
        }
        if self.pdfium.is_none() {
            out.push(Missing::Pdfium);
        }
        out
    }
}

/// The source checkout this crate was compiled in (may not exist on other machines).
fn checkout() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// Starts a PDF worker.
///
/// # Errors
/// With a readable message if the program cannot start.
pub fn spawn_pdf_worker(paths: &Paths) -> Result<Worker, String> {
    let mut command = Command::new(&paths.pdf_worker);
    command.args(["__worker", "pdf"]);
    Worker::spawn(command, spork_ipc::pdf::PROTOCOL)
        .map_err(|e| format!("{}: {e}", paths.pdf_worker.display()))
}

/// Starts a render worker.
///
/// # Errors
/// With a readable message if the program cannot start.
pub fn spawn_render_worker(paths: &Paths) -> Result<RenderWorker, String> {
    RenderWorker::spawn(&paths.render_worker, paths.pdfium.as_deref())
        .map_err(|e| format!("{}: {e}", paths.render_worker.display()))
}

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
