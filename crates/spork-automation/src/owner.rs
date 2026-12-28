// SPDX-License-Identifier: GPL-3.0-or-later

//! One owner per state folder (spec `hotfolder` 9.1).
//!
//! The owner holds an exclusive lock on `<state_dir>/owner.lock` and writes who it is into it.
//! A lock on Windows also keeps others from reading the file, so the same text goes into
//! `<state_dir>/owner.json`.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::path::Path;

use serde::Serialize;

use crate::clock::Clock;
use crate::finding::{Finding, codes};
use crate::journal::format_utc;

const LOCK_FILE: &str = "owner.lock";
const INFO_FILE: &str = "owner.json";

#[derive(Serialize)]
struct Owner<'a> {
    program: &'a str,
    pid: u32,
    host: String,
    started: String,
}

/// The held lock; dropping it releases it.
#[derive(Debug)]
pub struct OwnerLock {
    _file: File,
}

fn write_info(state_dir: &Path, file: &mut File, program: &str, started: i64) -> io::Result<()> {
    let text = serde_json::to_vec(&Owner {
        program,
        pid: std::process::id(),
        host: gethostname::gethostname().to_string_lossy().into_owned(),
        started: format_utc(started),
    })?;
    file.set_len(0)?;
    file.write_all(&text)?;
    file.sync_all()?;
    fs::write(state_dir.join(INFO_FILE), &text)
}

fn failed(error: &io::Error) -> Finding {
    Finding::new(codes::IO).arg("detail", error.to_string())
}

impl OwnerLock {
    /// Takes over the state folder.
    ///
    /// # Errors
    /// `E_HF_OWNED` with `owner` (the text of the owner) if another one holds it, `E_HF_IO`
    /// if the files cannot be written.
    pub fn acquire(state_dir: &Path, program: &str, clock: &dyn Clock) -> Result<Self, Finding> {
        fs::create_dir_all(state_dir).map_err(|e| failed(&e))?;
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(state_dir.join(LOCK_FILE))
            .map_err(|e| failed(&e))?;
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err(Finding::new(codes::OWNED)
                    .arg("owner", read_owner(state_dir).unwrap_or_default()));
            }
            Err(TryLockError::Error(e)) => return Err(failed(&e)),
        }
        write_info(state_dir, &mut file, program, clock.now_unix()).map_err(|e| failed(&e))?;
        Ok(Self { _file: file })
    }
}

/// What the current or last owner wrote; this says nothing about whether it still runs.
#[must_use]
pub fn read_owner(state_dir: &Path) -> Option<String> {
    [LOCK_FILE, INFO_FILE]
        .iter()
        .filter_map(|name| fs::read_to_string(state_dir.join(name)).ok())
        .find(|text| !text.is_empty())
}
