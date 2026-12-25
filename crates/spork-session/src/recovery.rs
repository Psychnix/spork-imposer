// SPDX-License-Identifier: GPL-3.0-or-later

//! Recovery files (`session-rpc.md` 10a, `ui/files.md` 3.4): per job `<entry>.spork`, the job
//! as a save would write it, and `<entry>.json`, what the app shows about it. `<entry>` is the
//! job id.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use spork_model::JobId;
use uuid::Uuid;

use crate::settings::write_atomic;

/// What is known about a recovery file (the content of `<entry>.json`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct RecoveryMeta {
    /// The job.
    pub job_id: JobId,
    /// Name of the job.
    pub name: String,
    /// The file the job was read from or saved to; `None` if it was never saved.
    pub path: Option<String>,
    /// Revision of the document that was written.
    pub revision: u64,
    /// When it was written, Unix seconds.
    pub written: i64,
    /// Process that wrote it.
    pub pid: u32,
    /// Computer it was written on.
    pub host: String,
    /// Version of the program that wrote it.
    pub app_version: String,
    /// BLAKE3 of the file as the document last read or wrote it, hex; `None` without a file.
    /// A restored document compares the file against it, so that saving over a file that was
    /// changed since asks first (`changed-on-disk`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_hash: Option<String>,
}

/// One entry of `list_recovery`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct RecoveryItem {
    /// Name of the entry.
    pub entry: String,
    /// What is known about it.
    #[serde(flatten)]
    pub meta: RecoveryMeta,
}

/// Whether `entry` is a name this module makes (a job id, or a job id with `-<n>` for a second
/// open copy of the same job); anything else could lead out of the folder.
pub(crate) fn is_entry(entry: &str) -> bool {
    let job_id =
        |text: &str| Uuid::parse_str(text).is_ok_and(|id| id.hyphenated().to_string() == text);
    job_id(entry)
        || entry.rsplit_once('-').is_some_and(|(id, n)| {
            (1..=4).contains(&n.len())
                && n.bytes().all(|b| b.is_ascii_digit())
                && !n.starts_with('0')
                && n != "1"
                && job_id(id)
        })
}

/// Whether an entry has files in the folder.
pub(crate) fn exists(dir: &Path, entry: &str) -> bool {
    job_file(dir, entry).exists() || meta_file(dir, entry).exists()
}

/// The job file of an entry.
pub(crate) fn job_file(dir: &Path, entry: &str) -> PathBuf {
    dir.join(format!("{entry}.spork"))
}

fn meta_file(dir: &Path, entry: &str) -> PathBuf {
    dir.join(format!("{entry}.json"))
}

/// Writes both files of an entry atomically, the job first: an entry that is listed is whole.
pub(crate) fn write(dir: &Path, entry: &str, job: &str, meta: &RecoveryMeta) -> io::Result<()> {
    write_atomic(&job_file(dir, entry), job.as_bytes())?;
    let text = serde_json::to_string(meta).map_err(io::Error::other)?;
    write_atomic(&meta_file(dir, entry), text.as_bytes())
}

/// Writes only the metadata of an entry, for example to claim it for the process that
/// restored it.
pub(crate) fn write_meta(dir: &Path, entry: &str, meta: &RecoveryMeta) -> io::Result<()> {
    let text = serde_json::to_string(meta).map_err(io::Error::other)?;
    write_atomic(&meta_file(dir, entry), text.as_bytes())
}

/// What is known about an entry; `None` if it cannot be read.
pub(crate) fn read_meta(dir: &Path, entry: &str) -> Option<RecoveryMeta> {
    serde_json::from_str(&fs::read_to_string(meta_file(dir, entry)).ok()?).ok()
}

/// The entries with readable metadata, the newest first.
pub(crate) fn list(dir: &Path) -> io::Result<Vec<RecoveryItem>> {
    let files = match fs::read_dir(dir) {
        Ok(files) => files,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut items: Vec<RecoveryItem> = files
        .flatten()
        .filter_map(|file| {
            let name = file.file_name().into_string().ok()?;
            let entry = name.strip_suffix(".json").filter(|e| is_entry(e))?;
            Some(RecoveryItem {
                meta: read_meta(dir, entry)?,
                entry: entry.to_owned(),
            })
        })
        .collect();
    items.sort_by(|a, b| {
        b.meta
            .written
            .cmp(&a.meta.written)
            .then_with(|| a.entry.cmp(&b.entry))
    });
    Ok(items)
}

/// Removes both files of an entry; a missing one is fine.
pub(crate) fn remove(dir: &Path, entry: &str) -> io::Result<()> {
    if !is_entry(entry) {
        return Ok(());
    }
    // The metadata first: what is left over is never listed.
    for path in [meta_file(dir, entry), job_file(dir, entry)] {
        match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}
