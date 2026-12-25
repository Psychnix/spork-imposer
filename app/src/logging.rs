// SPDX-License-Identifier: GPL-3.0-or-later

//! The log files of the app (`files.md` 9.1): one per day in `<data>/logs`, the newest seven
//! are kept. What is logged never holds environment variables, program arguments, passwords or
//! the content of data records.

use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use jiff::Timestamp;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Metadata, Subscriber, span};

/// Log files that are kept, the one of today included.
const KEPT: usize = 7;
const PREFIX: &str = "spork-app.";
const SUFFIX: &str = ".log";

/// The file of the current day.
#[derive(Debug)]
struct Daily {
    dir: PathBuf,
    open: Option<(String, File)>,
}

impl Daily {
    /// Appends a line to the file of `day` (`YYYY-MM-DD`). What cannot be written is lost: a log
    /// never stops the program.
    fn write(&mut self, day: &str, line: &str) {
        if self.open.as_ref().is_none_or(|(open, _)| open != day) {
            let _ = fs::create_dir_all(&self.dir);
            let path = self.dir.join(format!("{PREFIX}{day}{SUFFIX}"));
            let file = OpenOptions::new().create(true).append(true).open(path);
            self.open = file.ok().map(|file| (day.to_owned(), file));
            prune(&self.dir);
        }
        if let Some((_, file)) = &mut self.open {
            let _ = file.write_all(line.as_bytes());
        }
    }
}

/// Removes the oldest log files beyond [`KEPT`].
fn prune(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut logs: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with(PREFIX) && name.ends_with(SUFFIX)
        })
        .map(|e| e.path())
        .collect();
    // The date in the name sorts them by age.
    logs.sort();
    for old in logs.iter().rev().skip(KEPT) {
        let _ = fs::remove_file(old);
    }
}

/// Collects the fields of an event behind its message.
struct Line(String);

impl Visit for Line {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.0, " {value:?}");
        } else {
            let _ = write!(self.0, " {}={value:?}", field.name());
        }
    }
}

/// Writes the events of the program into the log files: of our own crates from "info" on, of
/// libraries from "warning" on.
#[derive(Debug)]
struct Files {
    daily: Mutex<Daily>,
    spans: AtomicU64,
}

impl Subscriber for Files {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        let limit = if metadata.target().starts_with("spork") {
            Level::INFO
        } else {
            Level::WARN
        };
        metadata.is_event() && *metadata.level() <= limit
    }

    fn event(&self, event: &Event<'_>) {
        let now = Timestamp::now();
        let meta = event.metadata();
        let mut line = Line(format!("{now} {} {}:", meta.level(), meta.target()));
        event.record(&mut line);
        line.0.push('\n');
        let day = now.strftime("%Y-%m-%d").to_string();
        self.daily
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .write(&day, &line.0);
    }

    // Spans are not written; every span gets a number of its own, as the trait wants.
    fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(self.spans.fetch_add(1, Ordering::Relaxed) + 1)
    }

    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}

    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}

    fn enter(&self, _: &span::Id) {}

    fn exit(&self, _: &span::Id) {}
}

/// Sends the log of the program to files in `dir`. Does nothing when a log is set up already.
pub fn init(dir: PathBuf) {
    let files = Files {
        daily: Mutex::new(Daily { dir, open: None }),
        spans: AtomicU64::new(0),
    };
    let _ = tracing::subscriber::set_global_default(files);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_day_starts_a_file_and_seven_are_kept() {
        let dir = tempfile::tempdir().expect("a folder");
        fs::write(dir.path().join("other.txt"), "stays").expect("a file");
        let mut daily = Daily {
            dir: dir.path().to_owned(),
            open: None,
        };
        for day in 1..=9 {
            daily.write(&format!("2026-12-{day:02}"), "a\n");
        }
        daily.write("2026-12-09", "b\n");
        let mut names: Vec<String> = fs::read_dir(dir.path())
            .expect("the folder")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names.len(), KEPT + 1, "{names:?}");
        assert_eq!(names[0], "other.txt");
        assert_eq!(names[1], "spork-app.2026-12-03.log");
        let last = fs::read_to_string(dir.path().join("spork-app.2026-12-09.log")).expect("a log");
        assert_eq!(last, "a\nb\n");
    }
}
