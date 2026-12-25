// SPDX-License-Identifier: GPL-3.0-or-later

//! Finding the files of sources that are missing or changed (`ui/files.md` A6): a bounded
//! walk of a folder the user chose, with a deterministic order.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use spork_model::analysis::sha256_of;
use spork_model::common::SourceId;

/// Folder levels searched: files of the chosen folder are level 1.
pub const MAX_DEPTH: usize = 3;
/// Most files looked at.
pub const MAX_FILES: usize = 10_000;

/// Why a file is offered for a source.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum MatchKind {
    /// Same size and SHA-256.
    SameHash,
    /// Same file name, other content.
    SameName,
}

/// A file offered for a source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SourceCandidate {
    /// Source.
    pub source: SourceId,
    /// The file.
    pub path: String,
    /// Why it is offered.
    #[serde(rename = "match")]
    pub matched: MatchKind,
}

/// A source that is looked for.
pub(crate) struct Sought {
    pub id: SourceId,
    pub name: Option<String>,
    pub size: u64,
    pub sha256: String,
    /// The file the source has now; it is no candidate.
    pub current: PathBuf,
}

/// Candidates for `sought` under `dir`, per source in the order given: equal content before
/// equal names, each by path.
pub(crate) fn find(dir: &Path, sought: &[Sought]) -> std::io::Result<Vec<SourceCandidate>> {
    if sought.is_empty() {
        return Ok(Vec::new());
    }
    let sizes: BTreeSet<u64> = sought.iter().map(|s| s.size).collect();
    let current: Vec<Option<PathBuf>> = sought
        .iter()
        .map(|s| fs::canonicalize(&s.current).ok())
        .collect();
    // Only files of a size that is looked for are read, each once.
    let mut hashes: BTreeMap<PathBuf, Option<String>> = BTreeMap::new();
    let mut found: Vec<Vec<(MatchKind, String)>> = vec![Vec::new(); sought.len()];
    for (file, size) in walk(dir)? {
        // A name that is no text cannot be stored in a job.
        let Some(path) = file.to_str() else {
            continue;
        };
        let name = file.file_name().and_then(|n| n.to_str());
        for (index, source) in sought.iter().enumerate() {
            if current[index].is_some() && fs::canonicalize(&file).ok() == current[index] {
                continue;
            }
            let same_content = size == source.size
                && sizes.contains(&size)
                && hashes
                    .entry(file.clone())
                    .or_insert_with(|| {
                        fs::File::open(&file)
                            .and_then(sha256_of)
                            .ok()
                            .map(|(sha, _)| sha)
                    })
                    .as_deref()
                    == Some(source.sha256.as_str());
            if same_content {
                found[index].push((MatchKind::SameHash, path.to_owned()));
            } else if name.is_some() && name == source.name.as_deref() {
                found[index].push((MatchKind::SameName, path.to_owned()));
            }
        }
    }
    Ok(sought
        .iter()
        .zip(found)
        .flat_map(|(source, mut list)| {
            list.sort();
            list.into_iter().map(|(matched, path)| SourceCandidate {
                source: source.id,
                path,
                matched,
            })
        })
        .collect())
}

/// The files under `dir` with their sizes, at most [`MAX_FILES`], down to [`MAX_DEPTH`]
/// levels, in the order of their paths. Links to folders are not followed; folders that
/// cannot be read are passed over, except `dir` itself.
fn walk(dir: &Path) -> std::io::Result<Vec<(PathBuf, u64)>> {
    let mut files = Vec::new();
    let mut pending = vec![(entries(dir)?, 1)];
    while let Some((list, depth)) = pending.pop() {
        let mut folders = Vec::new();
        for path in list {
            if files.len() >= MAX_FILES {
                return Ok(files);
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                if depth < MAX_DEPTH {
                    folders.push(path);
                }
            } else if let Ok(meta) = fs::metadata(&path)
                && meta.is_file()
            {
                files.push((path, meta.len()));
            }
        }
        // Popped from the end: the first folder in order comes next.
        for folder in folders.into_iter().rev() {
            if let Ok(list) = entries(&folder) {
                pending.push((list, depth + 1));
            }
        }
    }
    Ok(files)
}

/// The entries of a folder, sorted by path.
fn entries(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut list: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .collect();
    list.sort();
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sought(name: &str, content: &[u8], n: u128) -> Sought {
        let (sha256, size) = sha256_of(content).expect("hashed");
        Sought {
            id: SourceId(uuid::Uuid::from_u128(n)),
            name: Some(name.to_owned()),
            size,
            sha256,
            current: PathBuf::from("/nowhere").join(name),
        }
    }

    fn put(dir: &Path, file: &str, content: &[u8]) {
        let path = dir.join(file);
        fs::create_dir_all(path.parent().expect("a folder")).expect("folder");
        fs::write(path, content).expect("written");
    }

    fn found(dir: &Path, sought: &[Sought]) -> Vec<(String, MatchKind)> {
        find(dir, sought)
            .expect("searched")
            .into_iter()
            .map(|c| {
                let rel = Path::new(&c.path).strip_prefix(dir).expect("inside");
                (rel.to_string_lossy().replace('\\', "/"), c.matched)
            })
            .collect()
    }

    #[test]
    fn equal_content_comes_before_equal_names_and_each_group_is_sorted() {
        let dir = tempfile::tempdir().expect("folder");
        put(dir.path(), "z/a.pdf", b"other");
        put(dir.path(), "b/renamed.pdf", b"abc");
        put(dir.path(), "a.pdf", b"changed");
        put(dir.path(), "a/copy.pdf", b"abc");
        put(dir.path(), "same-size.pdf", b"xyz");
        let list = found(dir.path(), &[sought("a.pdf", b"abc", 1)]);
        assert_eq!(
            list,
            [
                ("a/copy.pdf".to_owned(), MatchKind::SameHash),
                ("b/renamed.pdf".to_owned(), MatchKind::SameHash),
                ("a.pdf".to_owned(), MatchKind::SameName),
                ("z/a.pdf".to_owned(), MatchKind::SameName),
            ]
        );
    }

    #[test]
    fn three_levels_are_searched_and_no_more() {
        let dir = tempfile::tempdir().expect("folder");
        put(dir.path(), "1/2/a.pdf", b"abc");
        put(dir.path(), "1/2/3/a.pdf", b"abc");
        let list = found(dir.path(), &[sought("a.pdf", b"abc", 1)]);
        assert_eq!(list, [("1/2/a.pdf".to_owned(), MatchKind::SameHash)]);
    }

    #[test]
    fn at_most_ten_thousand_files_are_looked_at() {
        let dir = tempfile::tempdir().expect("folder");
        for n in 0..MAX_FILES {
            put(dir.path(), &format!("a/{n:05}"), b"");
        }
        put(dir.path(), "b/target.pdf", b"abc");
        assert!(found(dir.path(), &[sought("target.pdf", b"abc", 1)]).is_empty());
        fs::remove_file(dir.path().join("a/00000")).expect("removed");
        assert_eq!(
            found(dir.path(), &[sought("target.pdf", b"abc", 1)]).len(),
            1
        );
    }

    #[test]
    fn a_folder_that_is_not_there_is_an_error() {
        assert!(find(Path::new("/nowhere/at/all"), &[sought("a", b"a", 1)]).is_err());
    }
}
