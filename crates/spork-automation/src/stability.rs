// SPDX-License-Identifier: GPL-3.0-or-later

//! When a file counts as completely written (spec `hotfolder` 4.2).

use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use crate::config::Stability;
use crate::scan::plain_file;

/// What one look at a file saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Probe {
    /// Size in bytes.
    pub size: u64,
    /// Modification time in nanoseconds since 1970 (UTC).
    pub mtime_ns: i128,
    /// Whether the file can be opened for reading.
    pub openable: bool,
}

/// Result of an observation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Not stable yet.
    Pending,
    /// Completely written.
    Stable,
    /// Not stable within `max_wait_minutes` since it was first seen.
    Unstable,
    /// The file vanished; it is forgotten.
    Gone,
}

#[derive(Debug)]
struct Seen {
    first: Duration,
    last: Duration,
    probe: Probe,
    equal: u32,
    verdict: Verdict,
}

/// Follows the files of one hotfolder. It has no clock: the caller passes monotonic times.
///
/// A file is stable when `checks` probes in a row are equal in size and time to the probe before
/// them, and the last one is openable. That takes `checks + 1` probes spanning at least
/// `checks * interval_seconds` (`checks` 0 counts as 1). A probe closer than
/// `interval_seconds` to the last counted one is ignored. A file stays known until [`forget`] or
/// until it vanishes; a change after `Stable` starts the waiting anew. `Unstable` stays.
///
/// [`forget`]: StabilityTracker::forget
#[derive(Debug)]
pub struct StabilityTracker {
    interval: Duration,
    checks: u32,
    max_wait: Duration,
    files: BTreeMap<PathBuf, Seen>,
}

fn duration(seconds: f64) -> Duration {
    Duration::try_from_secs_f64(seconds).unwrap_or(Duration::MAX)
}

impl StabilityTracker {
    /// A tracker with the settings of a hotfolder.
    #[must_use]
    pub fn new(stability: &Stability) -> Self {
        Self {
            interval: duration(stability.interval_seconds),
            checks: stability.checks.max(1),
            max_wait: duration(stability.max_wait_minutes * 60.0),
            files: BTreeMap::new(),
        }
    }

    /// Takes one look at a file; `None` means it vanished.
    pub fn observe(&mut self, path: &Path, probe: Option<Probe>, at: Duration) -> Verdict {
        let Some(probe) = probe else {
            self.files.remove(path);
            return Verdict::Gone;
        };
        let Some(seen) = self.files.get_mut(path) else {
            self.files.insert(
                path.to_path_buf(),
                Seen {
                    first: at,
                    last: at,
                    probe,
                    equal: 0,
                    verdict: Verdict::Pending,
                },
            );
            return Verdict::Pending;
        };
        if seen.verdict == Verdict::Unstable {
            return Verdict::Unstable;
        }
        let same = seen.probe.size == probe.size && seen.probe.mtime_ns == probe.mtime_ns;
        if !same || !probe.openable {
            // A change counts at once, however soon it comes; only equal looks wait for the
            // interval.
            seen.equal = 0;
            if seen.verdict == Verdict::Stable {
                seen.first = at;
            }
            seen.last = at;
            seen.probe = probe;
            seen.verdict = Verdict::Pending;
        } else if at.saturating_sub(seen.last) >= self.interval {
            seen.equal = seen.equal.saturating_add(1);
            seen.last = at;
            seen.probe = probe;
            seen.verdict = if seen.equal >= self.checks {
                Verdict::Stable
            } else {
                Verdict::Pending
            };
        }
        if seen.verdict == Verdict::Pending && at.saturating_sub(seen.first) >= self.max_wait {
            seen.verdict = Verdict::Unstable;
        }
        seen.verdict
    }

    /// Drops what is known about a file.
    pub fn forget(&mut self, path: &Path) {
        self.files.remove(path);
    }
}

/// Opens for reading; on Windows without sharing for writers, so a file that a program is
/// still writing does not open.
fn open_read(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        const FILE_SHARE_READ: u32 = 1;
        options.share_mode(FILE_SHARE_READ);
    }
    options.open(path)
}

/// Looks at a file on disk. `None` if it is gone or no plain file any more.
#[must_use]
pub fn probe(path: &Path) -> Option<Probe> {
    let metadata = plain_file(path).ok()??;
    let nanos = |d: Duration| i128::try_from(d.as_nanos()).unwrap_or(i128::MAX);
    let mtime_ns = metadata.modified().map_or(0, |time| {
        time.duration_since(UNIX_EPOCH)
            .map_or_else(|e| -nanos(e.duration()), nanos)
    });
    Some(Probe {
        size: metadata.len(),
        mtime_ns,
        openable: open_read(path).is_ok(),
    })
}
