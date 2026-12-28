// SPDX-License-Identifier: GPL-3.0-or-later

//! Deletes old files that a hotfolder left behind (spec `hotfolder`, section 8).
//!
//! The done and error folders may also hold files of other programs or of the user. There only
//! files whose names the hotfolder knows from its journal are deleted. The log folder belongs to
//! the hotfolder alone, so every old file in it goes.
//!
//! Symbolic links inside a swept folder are never followed and never deleted. The age of a file
//! is its modification time. The caller passes the current time.
//!
//! A file that cannot be deleted is logged and left for the next sweep. Only a folder that
//! cannot be read makes a sweep fail.

use std::collections::BTreeSet;
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const SECONDS_PER_DAY: i64 = 86_400;
const ERROR_SUFFIXES: [&str; 2] = [".error.txt", ".error.json"];

/// The names a hotfolder put into its done and error folders, from its journal.
#[derive(Debug, Clone, Default)]
pub struct Owned {
    names: BTreeSet<String>,
}

impl Owned {
    /// From plain file names (inputs, sidecars, data sources as the journal names them).
    pub fn new(names: impl IntoIterator<Item = String>) -> Self {
        Self {
            names: names.into_iter().collect(),
        }
    }

    /// Whether `file_name` is one of the names, a numbered variant of one (`stem-N.ext`,
    /// N >= 2), or an error file `<name>.error.txt` / `<name>.error.json` of one (also
    /// numbered).
    pub fn contains(&self, file_name: &str) -> bool {
        if self.is_moved_name(file_name) {
            return true;
        }
        // `a.pdf.error-2.txt` is a numbered `a.pdf.error.txt`.
        let plain = unnumbered(file_name);
        let error_file = plain.as_deref().unwrap_or(file_name);
        ERROR_SUFFIXES
            .iter()
            .filter_map(|suffix| error_file.strip_suffix(suffix))
            .any(|name| self.is_moved_name(name))
    }

    /// A known name, as it is or with a number.
    fn is_moved_name(&self, name: &str) -> bool {
        self.names.contains(name)
            || unnumbered(name).is_some_and(|plain| self.names.contains(&plain))
    }
}

/// `a-2.pdf` gives `a.pdf`. None if `name` carries no number of 2 or more. The number stands
/// before the extension, as the runtime writes it when a name is taken.
pub(crate) fn unnumbered(name: &str) -> Option<String> {
    let dot = name.rfind('.').filter(|&dot| dot > 0).unwrap_or(name.len());
    let (stem, extension) = name.split_at(dot);
    let (stem, number) = stem.rsplit_once('-')?;
    let is_number = !number.is_empty()
        && !number.starts_with('0')
        && number != "1"
        && number.bytes().all(|b| b.is_ascii_digit());
    (is_number && !stem.is_empty()).then(|| format!("{stem}{extension}"))
}

/// Deletes the files directly in `dir` (not in subfolders) that `owned` contains and whose
/// modification time is before `limit_unix` (seconds since 1970), except the paths in `keep`.
/// Returns the deleted paths in name order. A missing folder is no error (empty result).
pub fn sweep_folder(
    dir: &Path,
    owned: &Owned,
    keep: &BTreeSet<PathBuf>,
    limit_unix: i64,
) -> io::Result<Vec<PathBuf>> {
    let mut deleted = Vec::new();
    for path in expired(dir, owned, keep, limit_unix)? {
        if delete(&path) {
            deleted.push(path);
        }
    }
    Ok(deleted)
}

/// The files directly in `dir` that `owned` contains, that are not in `keep` and that are
/// older than `limit_unix`: after [`sweep_folder`], those it could not delete.
pub fn expired(
    dir: &Path,
    owned: &Owned,
    keep: &BTreeSet<PathBuf>,
    limit_unix: i64,
) -> io::Result<Vec<PathBuf>> {
    let mut old = Vec::new();
    for path in entries(dir)? {
        // A name that is not UTF-8 cannot be in the journal.
        let is_owned = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| owned.contains(name));
        if is_owned
            && !keep.contains(&path)
            && fs::symlink_metadata(&path).is_ok_and(|metadata| is_old_file(&metadata, limit_unix))
        {
            old.push(path);
        }
    }
    Ok(old)
}

/// Deletes every file below `logs_dir` (recursively) older than `limit_unix`, then removes
/// folders that became empty (not `logs_dir` itself). Returns the deleted files in path order.
pub fn sweep_logs(logs_dir: &Path, limit_unix: i64) -> io::Result<Vec<PathBuf>> {
    let mut deleted = Vec::new();
    sweep_tree(logs_dir, limit_unix, &mut deleted)?;
    deleted.sort();
    Ok(deleted)
}

/// Sweeps one folder and its subfolders.
fn sweep_tree(dir: &Path, limit_unix: i64, deleted: &mut Vec<PathBuf>) -> io::Result<()> {
    for path in entries(dir)? {
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        if metadata.is_dir() {
            let before = deleted.len();
            sweep_tree(&path, limit_unix, deleted)?;
            // Only a folder that lost files is removed. An empty folder may belong to a job
            // that is about to write its log. `remove_dir` fails if something is left.
            if deleted.len() > before {
                let _ = fs::remove_dir(&path);
            }
        } else if is_old_file(&metadata, limit_unix) && delete(&path) {
            deleted.push(path);
        }
    }
    Ok(())
}

/// The paths in `dir` in name order. Empty if the folder does not exist.
fn entries(dir: &Path) -> io::Result<BTreeSet<PathBuf>> {
    match fs::read_dir(dir) {
        Ok(entries) => entries.map(|entry| entry.map(|e| e.path())).collect(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(BTreeSet::new()),
        Err(error) => Err(error),
    }
}

/// Whether this is a regular file (no link) modified before `limit_unix`. A file without a
/// readable modification time is kept.
fn is_old_file(metadata: &Metadata, limit_unix: i64) -> bool {
    if !metadata.is_file() {
        return false;
    }
    let Ok(modified) = metadata.modified() else {
        return false;
    };
    match modified.duration_since(UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_secs()).is_ok_and(|seconds| seconds < limit_unix),
        // Before 1970.
        Err(_) => limit_unix >= 0,
    }
}

/// Removes the file. Returns whether this call removed it.
fn delete(path: &Path) -> bool {
    match fs::remove_file(path) {
        Ok(()) => true,
        Err(error) => {
            if error.kind() != io::ErrorKind::NotFound {
                tracing::warn!(path = %path.display(), %error, "cannot delete an old file");
            }
            false
        }
    }
}

/// The limit for `retention_days` at `now_unix`; None for 0 (keep everything).
pub fn limit(retention_days: u32, now_unix: i64) -> Option<i64> {
    (retention_days > 0)
        .then(|| now_unix.saturating_sub(i64::from(retention_days) * SECONDS_PER_DAY))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::time::Duration;

    const OLD: u64 = 1_000_000;
    const NEW: u64 = 2_000_000;
    const LIMIT: i64 = 1_500_000;

    fn file(path: &Path, seconds: u64) {
        let file = File::create(path).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
    }

    fn owned(names: &[&str]) -> Owned {
        Owned::new(names.iter().map(ToString::to_string))
    }

    #[test]
    fn recognises_numbered_names_and_error_files() {
        let owned = owned(&["a.pdf", "plain", ".hidden", "job-7.pdf"]);
        for name in [
            "a.pdf",
            "a-2.pdf",
            "a-13.pdf",
            "plain-2",
            ".hidden-2",
            "job-7.pdf",
            "job-7-2.pdf",
            "a.pdf.error.txt",
            "a.pdf.error.json",
            "a.pdf.error-2.txt",
            "a-2.pdf.error.json",
            "a-2.pdf.error-3.json",
            "plain.error.txt",
        ] {
            assert!(owned.contains(name), "{name}");
        }
        for name in [
            "b.pdf",
            "a-1.pdf",
            "a-0.pdf",
            "a-02.pdf",
            "a-x.pdf",
            "a-.pdf",
            "a.pdf-2",
            "a2.pdf",
            "job.pdf",
            "a.pdf.error.log",
            "a.pdf.error-1.txt",
            "b.pdf.error.txt",
        ] {
            assert!(!owned.contains(name), "{name}");
        }
    }

    #[test]
    fn deletes_only_old_owned_files_of_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        file(&root.join("a.pdf"), OLD);
        file(&root.join("a-2.pdf"), OLD);
        file(&root.join("a.pdf.error.txt"), OLD);
        file(&root.join("b.pdf"), NEW);
        file(&root.join("foreign.pdf"), OLD);
        fs::create_dir(root.join("sub")).unwrap();
        file(&root.join("sub").join("a.pdf"), OLD);
        fs::create_dir(root.join("c.pdf")).unwrap();

        let deleted = sweep_folder(
            root,
            &owned(&["a.pdf", "b.pdf", "c.pdf"]),
            &BTreeSet::new(),
            LIMIT,
        )
        .unwrap();

        let expected: Vec<PathBuf> = ["a-2.pdf", "a.pdf", "a.pdf.error.txt"]
            .iter()
            .map(|name| root.join(name))
            .collect();
        assert_eq!(deleted, expected);
        assert!(expected.iter().all(|path| !path.exists()));
        assert!(root.join("b.pdf").exists());
        assert!(root.join("foreign.pdf").exists());
        assert!(root.join("sub").join("a.pdf").exists());
        assert!(root.join("c.pdf").is_dir());
    }

    #[test]
    fn names_the_old_owned_files_that_are_left() {
        let dir = tempfile::tempdir().unwrap();
        file(&dir.path().join("a.pdf"), OLD);
        file(&dir.path().join("b.pdf"), OLD);
        file(&dir.path().join("new.pdf"), NEW);
        file(&dir.path().join("foreign.pdf"), OLD);
        let owned = owned(&["a.pdf", "b.pdf", "new.pdf"]);
        let limit = LIMIT;
        assert_eq!(
            expired(dir.path(), &owned, &BTreeSet::new(), limit).unwrap(),
            [dir.path().join("a.pdf"), dir.path().join("b.pdf")]
        );
        sweep_folder(dir.path(), &owned, &BTreeSet::new(), limit).unwrap();
        assert!(
            expired(dir.path(), &owned, &BTreeSet::new(), limit)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn keeps_what_unfinished_actions_need() {
        let dir = tempfile::tempdir().unwrap();
        file(&dir.path().join("a.pdf"), OLD);
        file(&dir.path().join("b.pdf"), OLD);
        let keep = BTreeSet::from([dir.path().join("a.pdf")]);
        let deleted = sweep_folder(dir.path(), &owned(&["a.pdf", "b.pdf"]), &keep, LIMIT).unwrap();
        assert_eq!(deleted, [dir.path().join("b.pdf")]);
        assert!(dir.path().join("a.pdf").exists());
    }

    #[test]
    fn sweeps_logs_and_removes_emptied_folders() {
        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path();
        let old_day = logs.join("hf").join("2026-01-01");
        let new_day = logs.join("hf").join("2026-02-01");
        let empty_day = logs.join("hf").join("2026-03-01");
        let other_day = logs.join("other").join("2026-01-01");
        for day in [&old_day, &new_day, &empty_day, &other_day] {
            fs::create_dir_all(day).unwrap();
        }
        file(&old_day.join("j1.log"), OLD);
        file(&new_day.join("j2.log"), NEW);
        file(&new_day.join("j3.log"), OLD);
        file(&other_day.join("j4.log"), OLD);

        let deleted = sweep_logs(logs, LIMIT).unwrap();

        assert_eq!(
            deleted,
            vec![
                old_day.join("j1.log"),
                new_day.join("j3.log"),
                other_day.join("j4.log"),
            ]
        );
        assert!(!old_day.exists());
        assert!(new_day.join("j2.log").exists());
        assert!(empty_day.exists());
        assert!(!logs.join("other").exists());
        assert!(logs.exists());
    }

    #[cfg(unix)]
    #[test]
    fn leaves_links_alone() {
        use std::os::unix::fs::symlink;

        let outside = tempfile::tempdir().unwrap();
        file(&outside.path().join("a.pdf"), OLD);
        let dir = tempfile::tempdir().unwrap();
        let file_link = dir.path().join("a.pdf");
        let dir_link = dir.path().join("linked");
        symlink(outside.path().join("a.pdf"), &file_link).unwrap();
        symlink(outside.path(), &dir_link).unwrap();

        assert!(
            sweep_folder(dir.path(), &owned(&["a.pdf"]), &BTreeSet::new(), LIMIT)
                .unwrap()
                .is_empty()
        );
        assert!(sweep_logs(dir.path(), LIMIT).unwrap().is_empty());
        assert!(fs::symlink_metadata(&file_link).is_ok());
        assert!(fs::symlink_metadata(&dir_link).is_ok());
        assert!(outside.path().join("a.pdf").exists());
    }

    #[test]
    fn a_missing_folder_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("none");
        assert!(
            sweep_folder(&missing, &owned(&["a.pdf"]), &BTreeSet::new(), LIMIT)
                .unwrap()
                .is_empty()
        );
        assert!(sweep_logs(&missing, LIMIT).unwrap().is_empty());
    }

    #[test]
    fn computes_the_limit() {
        let now = 1_800_000_000;
        assert_eq!(limit(0, now), None);
        assert_eq!(limit(30, now), Some(now - 30 * 86_400));
    }
}
