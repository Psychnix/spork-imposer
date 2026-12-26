// SPDX-License-Identifier: GPL-3.0-or-later

//! Cache of source analyses (plan 6.2), keyed by the SHA-256 of the file.
//!
//! An analysis depends only on the bytes of a file, so the same file is analysed once, however
//! often and wherever it is used. Results are kept in memory and, if a directory is given, as
//! `<sha256>.json` on disk (plan 3.4: cache directory of the operating system; "Cache leeren"
//! empties it). Results of another [`ANALYSIS_VERSION`] are ignored and redone.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use spork_geom::Rect;
use spork_ipc::pdf::{Request as PdfRequest, Response as PdfResponse};
use spork_ipc::{Password, Worker};
use spork_model::analysis::{
    ANALYSIS_VERSION, ImageUse, PageObjects, SourceAnalysis, is_sha256_hex,
};
use spork_render::RenderWorker;

/// Whether the file is one of this cache.
fn is_cache_file(path: &Path) -> bool {
    path.file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(is_sha256_hex)
        && path.extension().is_some_and(|e| e == "json")
}

/// Analyses by file hash.
#[derive(Debug, Default)]
pub struct AnalysisCache {
    dir: Option<PathBuf>,
    memory: BTreeMap<String, Arc<SourceAnalysis>>,
}

impl AnalysisCache {
    /// A cache in memory only.
    #[must_use]
    pub fn in_memory() -> Self {
        Self::default()
    }

    /// A cache in memory and in `dir` (created when the first result is stored).
    #[must_use]
    pub fn with_dir(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: Some(dir.into()),
            memory: BTreeMap::new(),
        }
    }

    /// The directory on disk, if any.
    #[must_use]
    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    /// The analysis of the file with this hash, from memory or disk. A file on disk that cannot
    /// be read, is of another version or belongs to another hash counts as missing.
    pub fn get(&mut self, sha256: &str) -> Option<Arc<SourceAnalysis>> {
        if let Some(found) = self.memory.get(sha256) {
            return Some(Arc::clone(found));
        }
        let path = self.file(sha256)?;
        let text = fs::read_to_string(&path).ok()?;
        let analysis: SourceAnalysis = serde_json::from_str(&text).ok()?;
        if analysis.version != ANALYSIS_VERSION || analysis.sha256 != sha256 {
            return None;
        }
        // The time of the file says when it was last read (`prune`); a folder that cannot be
        // written only means that the file counts as older.
        let _ = fs::File::options()
            .write(true)
            .open(&path)
            .and_then(|file| file.set_modified(SystemTime::now()));
        let analysis = Arc::new(analysis);
        self.memory.insert(sha256.to_owned(), Arc::clone(&analysis));
        Some(analysis)
    }

    /// Keeps an analysis in memory and writes it to disk. Returns the shared analysis and the
    /// outcome of writing.
    ///
    /// The analysis is in memory even if writing fails; a failed write only means that a later
    /// session analyses the file again. Writing is atomic: a reader never sees half a file,
    /// also not from another process.
    pub fn put(&mut self, analysis: SourceAnalysis) -> (Arc<SourceAnalysis>, io::Result<()>) {
        let analysis = Arc::new(analysis);
        self.memory
            .insert(analysis.sha256.clone(), Arc::clone(&analysis));
        let written = self.write(&analysis);
        (analysis, written)
    }

    /// Removes the files on disk that were not read for more than `max_age` before `now`.
    /// What cannot be read or removed stays.
    pub fn prune(&mut self, max_age: Duration, now: SystemTime) {
        let Some(entries) = self.dir.as_ref().and_then(|dir| fs::read_dir(dir).ok()) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let old = entry
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|read| now.duration_since(read).is_ok_and(|age| age > max_age));
            if old && is_cache_file(&path) {
                let _ = fs::remove_file(&path);
            }
        }
    }

    /// Removes the files of the cache on disk and forgets the analyses in memory whose hash is
    /// not in `keep`. Returns the bytes freed on disk; what cannot be removed stays.
    pub fn clear_except(&mut self, keep: &BTreeSet<String>) -> u64 {
        self.memory.retain(|sha, _| keep.contains(sha));
        let Some(entries) = self.dir.as_ref().and_then(|dir| fs::read_dir(dir).ok()) else {
            return 0;
        };
        let mut freed = 0;
        for entry in entries.flatten() {
            let path = entry.path();
            if !is_cache_file(&path) {
                continue;
            }
            let size = entry.metadata().map_or(0, |m| m.len());
            if fs::remove_file(&path).is_ok() {
                freed += size;
            }
        }
        freed
    }

    /// Forgets everything, in memory and on disk.
    ///
    /// # Errors
    /// If a cache file cannot be removed.
    pub fn clear(&mut self) -> io::Result<()> {
        self.memory.clear();
        let Some(dir) = &self.dir else {
            return Ok(());
        };
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        for entry in entries {
            let path = entry?.path();
            if is_cache_file(&path) {
                fs::remove_file(&path)?;
            }
        }
        Ok(())
    }

    /// Path of the cache file for a hash; `None` without a directory or for anything that is
    /// not a hash (never a path outside the directory).
    fn file(&self, sha256: &str) -> Option<PathBuf> {
        let dir = self.dir.as_ref()?;
        is_sha256_hex(sha256).then(|| dir.join(format!("{sha256}.json")))
    }

    fn write(&self, analysis: &SourceAnalysis) -> io::Result<()> {
        let Some(path) = self.file(&analysis.sha256) else {
            return match self.dir {
                None => Ok(()),
                Some(_) => Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "analysis without a valid SHA-256",
                )),
            };
        };
        let dir = path.parent().unwrap_or(Path::new("."));
        fs::create_dir_all(dir)?;
        let json = serde_json::to_string(analysis).map_err(io::Error::other)?;
        // Unique per process: app and service may share the directory.
        let temp = path.with_extension(format!("json.{}.tmp", std::process::id()));
        fs::write(&temp, json)?;
        fs::rename(&temp, &path).inspect_err(|_| {
            let _ = fs::remove_file(&temp);
        })
    }
}

/// Errors of an analysis in the worker processes.
#[derive(Debug, thiserror::Error)]
pub enum AnalysisError {
    /// The file needs a password that was not given or is wrong.
    #[error("the file needs a password: {0}")]
    PasswordRequired(String),
    /// The PDF worker could not analyse the file (damaged beyond repair, unreadable …).
    #[error("analysis failed: {0}")]
    Failed(String),
    /// Starting or talking to the PDF worker failed, or it exited (crashed).
    #[error(transparent)]
    Worker(#[from] spork_ipc::Error),
    /// The render worker failed.
    #[error(transparent)]
    Render(#[from] spork_render::Error),
    /// The worker answered with something that is not an analysis.
    #[error("unexpected answer from the PDF worker: {0}")]
    Unexpected(String),
}

/// Analyses a source in the worker processes (ADR-0014): the structure in the PDF worker
/// (`spork __worker pdf`), then, if a render worker is given, the object level page by page.
///
/// Images (JPEG, PNG, TIFF) are sized with `fallback_dpi` (`None`: 300 dpi) if they name no
/// resolution; their object level comes from the PDF worker, so the render worker is not used.
///
/// `progress` gets steps done and steps in all (two steps per page with a render worker, one
/// without). To cancel, end the workers; the call then returns [`AnalysisError::Worker`] or
/// [`AnalysisError::Render`].
///
/// # Errors
/// See [`AnalysisError`].
pub fn analyze_in_workers(
    pdf: &mut Worker,
    render: Option<&mut RenderWorker>,
    path: &Path,
    password: Option<&str>,
    fallback_dpi: Option<u32>,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<SourceAnalysis, AnalysisError> {
    let steps_per_page = if render.is_some() { 2 } else { 1 };
    pdf.send(&PdfRequest::Analyze {
        path: path.to_string_lossy().into_owned(),
        password: password.map(|p| Password(p.to_owned())),
        fallback_dpi,
    })?;
    let mut analysis: SourceAnalysis = loop {
        match pdf.receive::<PdfResponse>()? {
            PdfResponse::Progress { done, total } => {
                progress(done, total * steps_per_page);
            }
            PdfResponse::Analysis { json } => {
                break serde_json::from_str(&json)
                    .map_err(|e| AnalysisError::Unexpected(e.to_string()))?;
            }
            PdfResponse::PasswordRequired { message } => {
                return Err(AnalysisError::PasswordRequired(message));
            }
            PdfResponse::Failed { message } => return Err(AnalysisError::Failed(message)),
            other => return Err(AnalysisError::Unexpected(format!("{other:?}"))),
        }
    };
    let Some(render) = render else {
        return Ok(analysis);
    };
    let pages = analysis.meta.pages.len() as u64;
    if analysis.meta.image.is_some() {
        progress(pages * 2, pages * 2);
        return Ok(analysis);
    }

    let doc = render.open(path, password)?;
    let mut objects = Vec::with_capacity(analysis.meta.pages.len());
    for (index, page) in analysis.meta.pages.iter().enumerate() {
        let number = u32::try_from(index).unwrap_or(u32::MAX);
        let found = render.objects(doc.doc, number);
        progress(pages + index as u64 + 1, pages * 2);
        let found = match found {
            Ok(found) => found,
            Err(e) => {
                let _ = render.close(doc.doc);
                return Err(e.into());
            }
        };
        objects.push(page_objects(&found, page.boxes.user_unit));
    }
    render.close(doc.doc)?;
    analysis.set_objects(objects);
    Ok(analysis)
}

fn rect(b: spork_render::Bounds) -> Rect {
    Rect::new(b.x0, b.y0, b.x1, b.y1)
}

/// The render worker's findings in the model's form. The worker measures resolution in user
/// space units; with a `/UserUnit` above 1 a unit is larger and the resolution lower.
fn page_objects(found: &spork_render::PageObjects, user_unit: f64) -> PageObjects {
    let unit = if user_unit.is_finite() && user_unit > 0.0 {
        user_unit
    } else {
        1.0
    };
    PageObjects {
        content: found.content.map(rect),
        images: found
            .images
            .iter()
            .map(|image| ImageUse {
                bounds: rect(image.bounds),
                width_px: image.width_px,
                height_px: image.height_px,
                ppi: image.ppi / unit,
            })
            .collect(),
    }
}
