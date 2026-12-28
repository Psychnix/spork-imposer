// SPDX-License-Identifier: GPL-3.0-or-later

//! Which files of an input folder are candidates (spec `hotfolder` 4.1).

use std::collections::BTreeSet;
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};

use globset::{Glob, GlobMatcher};
use regex::Regex;

use crate::config::{HotfolderConfig, Mode};
use crate::group::group_key;
use crate::names::{Vars, expand_data_pattern};

/// Endings of files that are still being written, compared without case.
const TEMPORARY: [&str; 6] = [
    ".part",
    ".tmp",
    ".crdownload",
    ".download",
    ".partial",
    ".!ut",
];

/// Why a path is not a candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Skip {
    /// It does not lie directly in the input folder.
    NotDirectChild,
    /// A folder, link, reparse point or another special file, or it is gone.
    NotRegularFile,
    /// The name is not valid Unicode, so the journal could not name it.
    NotUnicode,
    /// The resolved path leaves the input folder.
    OutsideInput,
    /// The name starts with `.` or `~$`.
    Hidden,
    /// The ending of a file that is still being written.
    Temporary,
    /// A `*.spork.json` file.
    Sidecar,
    /// No pattern of `filter.glob` matches.
    NoGlobMatch,
    /// `filter.regex` does not match.
    NoRegexMatch,
}

/// The metadata of a regular file that is no link and, on Windows, no reparse point.
pub(crate) fn plain_file(path: &Path) -> io::Result<Option<Metadata>> {
    let metadata = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Ok(None);
        }
    }
    Ok(metadata.is_file().then_some(metadata))
}

/// The compiled filter of a hotfolder. Patterns that do not compile match nothing; the
/// configuration check reports them.
struct NameFilter {
    globs: Vec<GlobMatcher>,
    regex: Option<Result<Regex, regex::Error>>,
}

impl NameFilter {
    fn new(hotfolder: &HotfolderConfig) -> Self {
        let filter = &hotfolder.filter;
        Self {
            globs: filter
                .glob
                .iter()
                .filter_map(|g| Glob::new(g).ok())
                .map(|g| g.compile_matcher())
                .collect(),
            regex: (!filter.regex.is_empty()).then(|| Regex::new(&filter.regex)),
        }
    }

    fn classify(&self, input_dir: &Path, path: &Path) -> Result<(), Skip> {
        if path.parent() != Some(input_dir) {
            return Err(Skip::NotDirectChild);
        }
        let Some(name) = path.file_name() else {
            return Err(Skip::NotDirectChild);
        };
        if !matches!(plain_file(path), Ok(Some(_))) {
            return Err(Skip::NotRegularFile);
        }
        let Some(name) = name.to_str() else {
            return Err(Skip::NotUnicode);
        };
        match (fs::canonicalize(path), fs::canonicalize(input_dir)) {
            (Ok(file), Ok(dir)) if file.parent() == Some(dir.as_path()) => {}
            _ => return Err(Skip::OutsideInput),
        }
        if name.starts_with('.') || name.starts_with("~$") {
            return Err(Skip::Hidden);
        }
        let lower = name.to_lowercase();
        if TEMPORARY.iter().any(|ending| lower.ends_with(ending)) {
            return Err(Skip::Temporary);
        }
        if lower.ends_with(".spork.json") {
            return Err(Skip::Sidecar);
        }
        if !self.globs.iter().any(|g| g.is_match(name)) {
            return Err(Skip::NoGlobMatch);
        }
        match &self.regex {
            Some(Ok(regex)) if regex.is_match(name) => Ok(()),
            Some(_) => Err(Skip::NoRegexMatch),
            None => Ok(()),
        }
    }
}

/// Whether `path` is a candidate of the hotfolder that watches `input_dir`. Data sources are
/// not recognised here, see [`is_data_source`].
///
/// # Errors
/// The reason why it is none.
pub fn classify(input_dir: &Path, path: &Path, hotfolder: &HotfolderConfig) -> Result<(), Skip> {
    NameFilter::new(hotfolder).classify(input_dir, path)
}

/// The data source name that `data.pattern` gives for the input `name`, if the hotfolder has
/// a data rule and the pattern can be filled.
#[must_use]
pub fn data_source_name(name: &str, hotfolder: &HotfolderConfig) -> Option<String> {
    let rule = hotfolder.data.as_ref()?;
    let path = Path::new(name);
    let part = |s: Option<&std::ffi::OsStr>| {
        s.and_then(std::ffi::OsStr::to_str)
            .unwrap_or_default()
            .to_owned()
    };
    let group = match &hotfolder.mode {
        Mode::Batch { group: Some(_), .. } => group_key(name, &hotfolder.mode).unwrap_or_default(),
        _ => String::new(),
    };
    let vars = Vars {
        name: part(path.file_stem()),
        ext: part(path.extension()),
        hotfolder: hotfolder.name.clone(),
        group,
        ..Vars::default()
    };
    expand_data_pattern(&rule.pattern, &vars).ok()
}

/// Whether `data.pattern` makes `name` the data source of another candidate.
#[must_use]
pub fn is_data_source(name: &str, candidates: &[String], hotfolder: &HotfolderConfig) -> bool {
    candidates
        .iter()
        .filter(|other| other.as_str() != name)
        .any(|other| data_source_name(other, hotfolder).as_deref() == Some(name))
}

/// The candidates in `input_dir` without its subfolders, without data sources, sorted by name.
///
/// # Errors
/// If the folder cannot be read.
pub fn list_candidates(input_dir: &Path, hotfolder: &HotfolderConfig) -> io::Result<Vec<PathBuf>> {
    let filter = NameFilter::new(hotfolder);
    let mut names = Vec::new();
    for entry in fs::read_dir(input_dir)? {
        let name = entry?.file_name();
        if filter.classify(input_dir, &input_dir.join(&name)).is_ok()
            && let Ok(name) = name.into_string()
        {
            names.push(name);
        }
    }
    names.sort();
    // One pass over the candidates instead of `is_data_source` for each of them.
    let mut sources = BTreeSet::new();
    for name in &names {
        if let Some(source) = data_source_name(name, hotfolder)
            && source != *name
        {
            sources.insert(source);
        }
    }
    Ok(names
        .iter()
        .filter(|name| !sources.contains(*name))
        .map(|name| input_dir.join(name))
        .collect())
}

/// Whether a file is larger than `max_file_mb` (1 MB = 1 048 576 bytes). Such a candidate goes
/// to the error path, it is not skipped.
#[must_use]
pub fn too_large(size_bytes: u64, hotfolder: &HotfolderConfig) -> bool {
    size_bytes > hotfolder.max_file_mb.saturating_mul(1024 * 1024)
}
