// SPDX-License-Identifier: GPL-3.0-or-later

//! Collecting stable files into the jobs of a batch hotfolder (spec `hotfolder` 4.3).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use regex::Regex;

use crate::config::Mode;

/// The group a file belongs to. In batch mode without `group` all files share the key `""`;
/// with `group` it is the value of the named group `group`.
///
/// `None` if the expression does not match (or cannot be used), and in `per_file` mode. In a
/// batch such a file forms a group of its own, which no other file can join.
#[must_use]
pub fn group_key(name: &str, mode: &Mode) -> Option<String> {
    match mode {
        Mode::PerFile => None,
        Mode::Batch { group: None, .. } => Some(String::new()),
        Mode::Batch {
            group: Some(source),
            ..
        } => {
            let regex = Regex::new(source).ok()?;
            let captures = regex.captures(name)?;
            captures.name("group").map(|m| m.as_str().to_owned())
        }
    }
}

/// Order of the inputs of a job: Unicode code points without case, then as written.
fn name_order(a: &PathBuf, b: &PathBuf) -> std::cmp::Ordering {
    let name = |p: &Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let (x, y) = (name(a), name(b));
    x.to_lowercase()
        .cmp(&y.to_lowercase())
        .then_with(|| x.cmp(&y))
        .then_with(|| a.cmp(b))
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Shared(String),
    Alone(PathBuf),
}

#[derive(Debug, Default)]
struct Group {
    files: Vec<PathBuf>,
    last: Duration,
}

/// Collects stable candidates until a group has been quiet long enough.
#[derive(Debug, Default)]
pub struct Batcher {
    groups: BTreeMap<Key, Group>,
}

impl Batcher {
    /// An empty collector.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a stable file at the monotonic time `at`. A file that is already collected changes
    /// nothing, so the quiet time does not start again.
    pub fn add(&mut self, path: &Path, group_key: Option<String>, at: Duration) {
        let key = group_key.map_or_else(|| Key::Alone(path.to_path_buf()), Key::Shared);
        let group = self.groups.entry(key).or_default();
        if !group.files.iter().any(|f| f == path) {
            group.files.push(path.to_path_buf());
            group.last = at;
        }
    }

    /// Takes a file out again, e.g. because it vanished.
    pub fn remove(&mut self, path: &Path) {
        self.groups.retain(|_, group| {
            group.files.retain(|f| f != path);
            !group.files.is_empty()
        });
    }

    /// Removes and returns the groups without a new file for at least `quiet`, in the order of
    /// their keys (groups of their own last); the files of each sorted by name.
    pub fn due(&mut self, at: Duration, quiet: Duration) -> Vec<Vec<PathBuf>> {
        let mut due = Vec::new();
        self.groups.retain(|_, group| {
            if at.saturating_sub(group.last) < quiet {
                return true;
            }
            let mut files = std::mem::take(&mut group.files);
            files.sort_by(name_order);
            due.push(files);
            false
        });
        due
    }
}
