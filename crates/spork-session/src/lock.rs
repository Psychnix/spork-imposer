// SPDX-License-Identifier: GPL-3.0-or-later

//! Lock files next to job files (plan 4.9): a second program that opens the job learns who
//! has it open and can open it read-only or as a copy.

use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Who holds a lock. Unknown fields in a lock file are ignored, so other versions of the
/// program can read each other's locks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct LockInfo {
    /// User name.
    pub user: String,
    /// Computer name.
    pub host: String,
    /// Process id.
    pub pid: u32,
    /// Since when, Unix seconds.
    pub since: i64,
}

/// Why a lock could not be taken.
#[derive(Debug, thiserror::Error)]
pub enum LockError {
    /// Someone else holds the lock; `None` if the lock file cannot be read.
    #[error("the job is open elsewhere")]
    Locked(Option<LockInfo>),
    /// The lock file could not be written.
    #[error("cannot write lock file {}: {source}", path.display())]
    Io {
        /// Lock file.
        path: PathBuf,
        /// Cause.
        source: io::Error,
    },
}

/// The content of a lock file: who holds it, and a token that tells this lock apart from a
/// lock that replaced it.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
struct LockFile {
    #[serde(flatten)]
    info: LockInfo,
    token: String,
}

/// A held lock; released when dropped, unless someone else took it over meanwhile.
#[derive(Debug)]
pub struct JobLock {
    path: PathBuf,
    token: String,
}

impl JobLock {
    /// The lock file of a job file: `.<name>.lock` in the same folder.
    #[must_use]
    pub fn lock_path(job: &Path) -> PathBuf {
        let name = job
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        job.with_file_name(format!(".{name}.lock"))
    }

    /// Who holds the lock of a job file, if anyone.
    #[must_use]
    pub fn holder(job: &Path) -> Option<Option<LockInfo>> {
        let text = fs::read_to_string(Self::lock_path(job)).ok()?;
        Some(serde_json::from_str(&text).ok())
    }

    /// Takes the lock of a job file.
    ///
    /// # Errors
    /// [`LockError::Locked`] if someone holds it.
    pub fn acquire(job: &Path, info: &LockInfo) -> Result<Self, LockError> {
        let path = Self::lock_path(job);
        let io_err = |source| LockError::Io {
            path: path.clone(),
            source,
        };
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                return Err(LockError::Locked(Self::holder(job).flatten()));
            }
            Err(e) => return Err(io_err(e)),
        };
        let token = Uuid::now_v7().to_string();
        let content = LockFile {
            info: info.clone(),
            token,
        };
        let text = serde_json::to_string(&content).unwrap_or_default();
        file.write_all(text.as_bytes()).map_err(io_err)?;
        Ok(Self {
            path,
            token: content.token,
        })
    }

    /// Removes a stale lock and takes it, after the user confirmed.
    ///
    /// # Errors
    /// When the lock file cannot be removed or written.
    pub fn take_over(job: &Path, info: &LockInfo) -> Result<Self, LockError> {
        let path = Self::lock_path(job);
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(source) => return Err(LockError::Io { path, source }),
        }
        Self::acquire(job, info)
    }

    /// The lock file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for JobLock {
    fn drop(&mut self) {
        // A lock taken over by another program is theirs now; leave it.
        let ours = fs::read_to_string(&self.path)
            .ok()
            .and_then(|text| serde_json::from_str::<LockFile>(&text).ok())
            .is_some_and(|file| file.token == self.token);
        if ours {
            // A lock that cannot be removed is reported as stale on the next open.
            let _ = fs::remove_file(&self.path);
        }
    }
}
