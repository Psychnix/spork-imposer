// SPDX-License-Identifier: GPL-3.0-or-later

//! The service log: `<state_dir>/logs/service.log`, rolled over by size.
//!
//! The current file is `service.log`. Older files are `service.log.1` (newest) to
//! `service.log.{files-1}` (oldest). The caller keeps secrets and record contents out of the log
//! (spec `hotfolder`, section 10.2).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Size at which the file rolls over.
pub const MAX_BYTES: u64 = 10 * 1024 * 1024;

/// Files kept: `service.log` and `service.log.1` … `service.log.9`.
pub const FILES: u32 = 10;

const NAME: &str = "service.log";

/// The log file of the service, rolled over by size.
#[derive(Debug)]
pub struct ServiceLog {
    dir: PathBuf,
    /// `None` while the file is closed for a roll over, or after a failed one.
    file: Option<File>,
    size: u64,
    max_bytes: u64,
    files: u32,
}

impl ServiceLog {
    /// Opens `<state_dir>/logs/service.log` for appending and creates the folders.
    pub fn open(state_dir: &Path) -> io::Result<Self> {
        Self::with_limits(state_dir, MAX_BYTES, FILES)
    }

    /// Same as [`ServiceLog::open`] with other limits (tests).
    pub fn with_limits(state_dir: &Path, max_bytes: u64, files: u32) -> io::Result<Self> {
        let dir = state_dir.join("logs");
        fs::create_dir_all(&dir)?;
        let (file, size) = open_current(&dir)?;
        Ok(Self {
            dir,
            file: Some(file),
            size,
            max_bytes,
            files,
        })
    }

    fn numbered(&self, n: u32) -> PathBuf {
        self.dir.join(format!("{NAME}.{n}"))
    }

    fn roll_over(&mut self) -> io::Result<()> {
        // Windows cannot rename or delete an open file in every case, so close it first.
        self.file = None;
        let current = self.dir.join(NAME);
        if self.files <= 1 {
            ignore_missing(fs::remove_file(&current))?;
        } else {
            ignore_missing(fs::remove_file(self.numbered(self.files - 1)))?;
            for n in (1..self.files - 1).rev() {
                ignore_missing(fs::rename(self.numbered(n), self.numbered(n + 1)))?;
            }
            ignore_missing(fs::rename(&current, self.numbered(1)))?;
        }
        let (file, size) = open_current(&self.dir)?;
        self.file = Some(file);
        self.size = size;
        Ok(())
    }
}

impl Write for ServiceLog {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let len = buf.len() as u64;
        if self.size > 0 && self.size.saturating_add(len) > self.max_bytes {
            // A failed roll over must not lose the message. Keep writing to the current file
            // and try again on the next write.
            let _ = self.roll_over();
        }
        let file = match &mut self.file {
            Some(file) => file,
            None => {
                let (file, size) = open_current(&self.dir)?;
                self.size = size;
                self.file.insert(file)
            }
        };
        // Write the whole buffer, so that one message is never split across two files.
        file.write_all(buf)?;
        self.size = self.size.saturating_add(len);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        match &mut self.file {
            Some(file) => file.flush(),
            None => Ok(()),
        }
    }
}

fn open_current(dir: &Path) -> io::Result<(File, u64)> {
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(NAME))?;
    let size = file.metadata()?.len();
    Ok((file, size))
}

fn ignore_missing(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(state: &Path, name: &str) -> Option<String> {
        fs::read_to_string(state.join("logs").join(name)).ok()
    }

    fn put(log: &mut ServiceLog, text: &str) -> io::Result<()> {
        log.write_all(text.as_bytes())?;
        log.flush()
    }

    #[test]
    fn creates_the_folders() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let state = tmp.path().join("a").join("state");
        ServiceLog::open(&state)?;
        assert_eq!(read(&state, NAME).as_deref(), Some(""));
        Ok(())
    }

    #[test]
    fn rolls_over_at_the_limit() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut log = ServiceLog::with_limits(tmp.path(), 8, 3)?;
        put(&mut log, "aaaa")?;
        put(&mut log, "bbbb")?;
        assert_eq!(read(tmp.path(), NAME).as_deref(), Some("aaaabbbb"));
        assert_eq!(read(tmp.path(), "service.log.1"), None);
        put(&mut log, "c")?;
        assert_eq!(read(tmp.path(), NAME).as_deref(), Some("c"));
        assert_eq!(
            read(tmp.path(), "service.log.1").as_deref(),
            Some("aaaabbbb")
        );
        Ok(())
    }

    #[test]
    fn keeps_at_most_the_given_number_of_files() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut log = ServiceLog::with_limits(tmp.path(), 4, 3)?;
        for text in ["1111", "2222", "3333", "4444", "5555"] {
            put(&mut log, text)?;
        }
        assert_eq!(read(tmp.path(), NAME).as_deref(), Some("5555"));
        assert_eq!(read(tmp.path(), "service.log.1").as_deref(), Some("4444"));
        assert_eq!(read(tmp.path(), "service.log.2").as_deref(), Some("3333"));
        assert_eq!(fs::read_dir(tmp.path().join("logs"))?.count(), 3);
        Ok(())
    }

    #[test]
    fn an_oversized_write_lands_alone_in_a_fresh_file() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut log = ServiceLog::with_limits(tmp.path(), 4, 4)?;
        // An empty file takes it without a roll over.
        put(&mut log, "0123456789")?;
        assert_eq!(read(tmp.path(), "service.log.1"), None);
        put(&mut log, "ab")?;
        put(&mut log, "ABCDEFGHIJ")?;
        put(&mut log, "z")?;
        assert_eq!(read(tmp.path(), NAME).as_deref(), Some("z"));
        assert_eq!(
            read(tmp.path(), "service.log.1").as_deref(),
            Some("ABCDEFGHIJ")
        );
        assert_eq!(read(tmp.path(), "service.log.2").as_deref(), Some("ab"));
        assert_eq!(
            read(tmp.path(), "service.log.3").as_deref(),
            Some("0123456789")
        );
        Ok(())
    }

    #[test]
    fn reopening_continues_the_size() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        put(&mut ServiceLog::with_limits(tmp.path(), 8, 3)?, "aaaaaa")?;
        let mut log = ServiceLog::with_limits(tmp.path(), 8, 3)?;
        put(&mut log, "bb")?;
        assert_eq!(read(tmp.path(), NAME).as_deref(), Some("aaaaaabb"));
        put(&mut log, "c")?;
        assert_eq!(read(tmp.path(), NAME).as_deref(), Some("c"));
        assert_eq!(
            read(tmp.path(), "service.log.1").as_deref(),
            Some("aaaaaabb")
        );
        Ok(())
    }
}
