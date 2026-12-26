// SPDX-License-Identifier: GPL-3.0-or-later

//! The example jobs (`docs/specs/ui/files.md` 7.3 and 8.1): they lie in
//! `<resources>/examples/<name>/` and are copied to `<data>/examples/<name>/` to be opened, so the
//! installed folder stays as it is.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use spork_session::JobLock;

/// The examples, by the name of their folder.
pub const NAMES: [&str; 3] = ["brochure-a5", "business-cards", "folded-flyer"];

/// The one the tour opens.
pub const TOUR: &str = "brochure-a5";

/// The file of the job in the folder of an example.
pub const JOB: &str = "job.spork";

/// Whether the folder of `name` in `examples` is complete: the job and its source files.
#[must_use]
pub fn installed(examples: &Path, name: &str) -> bool {
    let dir = examples.join(name);
    dir.join(JOB).is_file() && dir.join("sources").is_dir()
}

/// The folder the copy of `name` goes to.
#[must_use]
pub fn copy_dir(data: &Path, name: &str) -> PathBuf {
    data.join("examples").join(name)
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Copies `name` from `examples` to the data folder. An old copy is replaced; it stays as it was
/// when the new one cannot be written, and when its job has a lock file: another instance of the
/// program may have it open, and removing the folder would take its lock away.
///
/// # Errors
/// [`io::ErrorKind::ResourceBusy`] when the old copy is locked; otherwise when a file cannot be
/// read or written.
pub fn copy(examples: &Path, data: &Path, name: &str) -> io::Result<PathBuf> {
    let target = copy_dir(data, name);
    if JobLock::lock_path(&target.join(JOB)).exists() {
        return Err(io::Error::new(
            io::ErrorKind::ResourceBusy,
            "the copy of the example is open elsewhere",
        ));
    }
    let part = target.with_extension("part");
    if part.exists() {
        fs::remove_dir_all(&part)?;
    }
    copy_tree(&examples.join(name), &part)?;
    if target.exists() {
        fs::remove_dir_all(&target)?;
    }
    fs::rename(&part, &target)?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_replaces_the_one_before() {
        let dir = tempfile::tempdir().expect("a folder");
        let examples = dir.path().join("res");
        fs::create_dir_all(examples.join("brochure-a5/sources")).expect("made");
        assert!(!installed(&examples, "brochure-a5"), "no job yet");
        fs::write(examples.join("brochure-a5/job.spork"), "one").expect("written");
        fs::write(examples.join("brochure-a5/sources/a.pdf"), "pdf").expect("written");
        assert!(installed(&examples, "brochure-a5"));
        let data = dir.path().join("data");
        let copied = copy(&examples, &data, "brochure-a5").expect("copied");
        assert_eq!(copied, data.join("examples/brochure-a5"));
        fs::write(copied.join("job.spork"), "changed").expect("written");
        fs::write(copied.join("extra"), "mine").expect("written");
        copy(&examples, &data, "brochure-a5").expect("copied again");
        assert_eq!(
            fs::read_to_string(copied.join("job.spork")).expect("read"),
            "one"
        );
        assert!(!copied.join("extra").exists());
        assert!(copied.join("sources/a.pdf").is_file());
    }

    #[test]
    fn a_locked_copy_is_left_alone() {
        let dir = tempfile::tempdir().expect("a folder");
        let examples = dir.path().join("res");
        fs::create_dir_all(examples.join("brochure-a5/sources")).expect("made");
        fs::write(examples.join("brochure-a5/job.spork"), "one").expect("written");
        let data = dir.path().join("data");
        let copied = copy(&examples, &data, "brochure-a5").expect("copied");
        fs::write(copied.join("job.spork"), "mine").expect("written");
        let lock = JobLock::lock_path(&copied.join(JOB));
        fs::write(&lock, "{}").expect("written");
        let error = copy(&examples, &data, "brochure-a5").expect_err("locked");
        assert_eq!(error.kind(), io::ErrorKind::ResourceBusy);
        assert_eq!(
            fs::read_to_string(copied.join("job.spork")).expect("read"),
            "mine"
        );
        assert!(lock.is_file(), "the lock of the other instance stays");
    }
}
