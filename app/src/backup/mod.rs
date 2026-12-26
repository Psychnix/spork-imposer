// SPDX-License-Identifier: GPL-3.0-or-later

//! Backing up and restoring the settings (`docs/specs/ui/files.md` 11, 11.1): the file
//! `*.spork-settings`, a ZIP archive with a manifest, the settings, the keymap, the
//! workspaces and the assets of the user library. Built and read by the app alone; an archive
//! is checked like a job package before anything is taken from it, and nothing is written while
//! it is read.

pub mod merge;

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use spork_model::{AssetId, AssetKind};
use spork_session::pack::{self, CheckedArchive};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// The format name in the manifest.
pub const FORMAT: &str = "spork-settings";
/// The version this program writes and the newest it reads.
pub const VERSION: u32 = 1;
/// The extension of the file.
pub const EXTENSION: &str = "spork-settings";
/// Most bytes one entry may hold; they are read into memory.
const MAX_ENTRY: u64 = 64 << 20;

/// The kinds of assets, in the order of the archive.
pub const KINDS: [AssetKind; 7] = [
    AssetKind::Press,
    AssetKind::Paper,
    AssetKind::SheetFormat,
    AssetKind::FoldScheme,
    AssetKind::MarkDef,
    AssetKind::MarkSet,
    AssetKind::OutputProfile,
];

/// The word of a kind, in the folder names of the archive.
#[must_use]
pub fn kind_name(kind: AssetKind) -> String {
    serde_json::to_value(kind)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// The four parts, chosen or contained.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parts {
    /// `settings.json`.
    pub settings: bool,
    /// `keymap.json`.
    pub keymap: bool,
    /// `workspaces/`.
    pub workspaces: bool,
    /// `library/`.
    pub library: bool,
}

impl Default for Parts {
    fn default() -> Self {
        Self {
            settings: true,
            keymap: true,
            workspaces: true,
            library: true,
        }
    }
}

impl Parts {
    /// Whether nothing is chosen.
    #[must_use]
    pub fn none(self) -> bool {
        !(self.settings || self.keymap || self.workspaces || self.library)
    }
}

/// An asset of the user library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryItem {
    /// Its kind.
    pub kind: AssetKind,
    /// Its id.
    pub id: AssetId,
    /// The asset file.
    pub data: Vec<u8>,
}

/// What a backup holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Content {
    /// `settings.json`, without the recent files.
    pub settings: Option<String>,
    /// `keymap.json`.
    pub keymap: Option<String>,
    /// The files of the workspaces folder: name and text.
    pub workspaces: Vec<(String, String)>,
    /// The assets of the user library.
    pub library: Vec<LibraryItem>,
}

impl Content {
    /// The parts that are there.
    #[must_use]
    pub fn parts(&self) -> Parts {
        Parts {
            settings: self.settings.is_some(),
            keymap: self.keymap.is_some(),
            workspaces: !self.workspaces.is_empty(),
            library: !self.library.is_empty(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Manifest {
    format: String,
    version: u32,
    #[serde(default)]
    app: String,
    #[serde(default)]
    parts: Vec<String>,
}

/// Why a file is not restored.
#[derive(Debug, PartialEq, Eq)]
pub enum ReadError {
    /// It is not a settings backup, or it is damaged.
    Invalid(String),
    /// It was written by a newer version of the format.
    Newer(u32),
}

/// The files of `keymap.json` and the workspaces folder in `config`.
///
/// # Errors
/// The text of `keymap.json` and the workspace files with their names.
pub type ConfigFiles = (Option<String>, Vec<(String, String)>);

/// When a file that is there cannot be read.
pub fn read_config(config: &Path) -> io::Result<ConfigFiles> {
    let keymap = match fs::read_to_string(config.join(crate::shell::chrome::KEYMAP_FILE)) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let mut workspaces = Vec::new();
    for path in workspace_files(config)? {
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        workspaces.push((name, fs::read_to_string(&path)?));
    }
    Ok((keymap, workspaces))
}

/// The `*.json` files of `<config>/workspaces`, sorted.
///
/// # Errors
/// When the folder is there and cannot be listed.
pub fn workspace_files(config: &Path) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(config.join("workspaces")) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut files = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "json") && path.is_file() {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

/// Writes the parts of `content` to `path`; a half-written file is not left there.
///
/// # Errors
/// When the file cannot be written.
pub fn write(path: &Path, content: &Content, chosen: Parts) -> io::Result<()> {
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let written = write_zip(&part, content, chosen).and_then(|()| fs::rename(&part, path));
    if written.is_err() {
        let _ = fs::remove_file(&part);
    }
    written
}

fn write_zip(path: &Path, content: &Content, chosen: Parts) -> io::Result<()> {
    let mut entries: Vec<(String, &[u8])> = Vec::new();
    let mut parts = Vec::new();
    if let Some(text) = content.settings.as_deref().filter(|_| chosen.settings) {
        parts.push("settings");
        entries.push(("settings.json".into(), text.as_bytes()));
    }
    if let Some(text) = content.keymap.as_deref().filter(|_| chosen.keymap) {
        parts.push("keymap");
        entries.push(("keymap.json".into(), text.as_bytes()));
    }
    if chosen.workspaces && !content.workspaces.is_empty() {
        parts.push("workspaces");
        for (name, text) in &content.workspaces {
            entries.push((format!("workspaces/{name}"), text.as_bytes()));
        }
    }
    if chosen.library && !content.library.is_empty() {
        parts.push("library");
        for item in &content.library {
            let name = format!("library/{}/{}.json", kind_name(item.kind), item.id);
            entries.push((name, &item.data));
        }
    }
    let manifest = Manifest {
        format: FORMAT.into(),
        version: VERSION,
        app: env!("CARGO_PKG_VERSION").into(),
        parts: parts.into_iter().map(str::to_owned).collect(),
    };
    let manifest = serde_json::to_vec_pretty(&manifest).map_err(io::Error::other)?;
    let mut zip = ZipWriter::new(File::create(path)?);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file("manifest.json", options)?;
    zip.write_all(&manifest)?;
    for (name, data) in entries {
        // An asset id may be a name a system keeps for a device; such a file would not be read.
        pack::check_name(&name).map_err(io::Error::other)?;
        zip.start_file(&name, options)?;
        zip.write_all(data)?;
    }
    zip.finish()?.sync_all()
}

fn text(archive: &mut CheckedArchive, name: &str) -> Result<String, ReadError> {
    String::from_utf8(bytes(archive, name)?)
        .map_err(|_| ReadError::Invalid(format!("{name:?} is not text")))
}

fn bytes(archive: &mut CheckedArchive, name: &str) -> Result<Vec<u8>, ReadError> {
    let mut out = Vec::new();
    archive
        .extract(name, MAX_ENTRY, &mut out, Path::new(name))
        .map_err(|e| ReadError::Invalid(e.to_string()))?;
    Ok(out)
}

/// Reads a backup into memory, after the whole archive was checked. Entries the format does not
/// name are left out; the parts the manifest names are the ones that are taken.
///
/// # Errors
/// [`ReadError::Newer`] for a version this program does not know, else
/// [`ReadError::Invalid`].
pub fn read(path: &Path) -> Result<Content, ReadError> {
    let invalid = |e: String| ReadError::Invalid(e);
    let mut archive = pack::check_archive(path).map_err(|e| invalid(e.to_string()))?;
    let manifest: Manifest = serde_json::from_str(&text(&mut archive, "manifest.json")?)
        .map_err(|e| invalid(format!("manifest.json: {e}")))?;
    if manifest.format != FORMAT || manifest.version == 0 {
        return Err(invalid("not a settings backup".into()));
    }
    if manifest.version > VERSION {
        return Err(ReadError::Newer(manifest.version));
    }
    let has = |part: &str| manifest.parts.iter().any(|p| p == part);
    let names: Vec<String> = archive
        .entries()
        .iter()
        .filter(|(_, e)| !e.is_dir)
        .map(|(name, _)| name.clone())
        .collect();
    let mut content = Content::default();
    for name in names {
        if name == "settings.json" && has("settings") {
            content.settings = Some(text(&mut archive, &name)?);
        } else if name == "keymap.json" && has("keymap") {
            content.keymap = Some(text(&mut archive, &name)?);
        } else if let Some(file) = name.strip_prefix("workspaces/")
            && has("workspaces")
            && !file.contains('/')
            && file.ends_with(".json")
        {
            content
                .workspaces
                .push((file.to_owned(), text(&mut archive, &name)?));
        } else if let Some(rest) = name.strip_prefix("library/")
            && has("library")
            && let Some((kind, file)) = rest.split_once('/')
            && let Some(kind) = KINDS.into_iter().find(|k| kind_name(*k) == kind)
            && let Some(id) = file.strip_suffix(".json")
            && let Ok(id) = AssetId::new(id)
        {
            content.library.push(LibraryItem {
                kind,
                id,
                data: bytes(&mut archive, &name)?,
            });
        }
    }
    Ok(content)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn content() -> Content {
        Content {
            settings: Some("{}\n".into()),
            keymap: Some("{\"spork_keymap\":1}".into()),
            workspaces: vec![("mine.json".into(), "{}".into())],
            library: vec![LibraryItem {
                kind: AssetKind::Paper,
                id: AssetId::new("mine").expect("an id"),
                data: b"{}".to_vec(),
            }],
        }
    }

    #[test]
    fn a_backup_reads_back_the_chosen_parts() {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join("a.spork-settings");
        write(&path, &content(), Parts::default()).expect("written");
        assert_eq!(read(&path), Ok(content()));
        let some = Parts {
            keymap: false,
            library: false,
            ..Parts::default()
        };
        write(&path, &content(), some).expect("written");
        let back = read(&path).expect("read");
        assert_eq!(back.parts(), some);
        assert!(!dir.path().join("a.spork-settings.part").exists());
    }

    fn archive(dir: &Path, manifest: &str) -> PathBuf {
        let path = dir.join("x.spork-settings");
        let mut zip = ZipWriter::new(File::create(&path).expect("made"));
        zip.start_file("manifest.json", SimpleFileOptions::default())
            .expect("entry");
        zip.write_all(manifest.as_bytes()).expect("written");
        zip.finish().expect("done");
        path
    }

    #[test]
    fn newer_versions_and_other_formats_are_refused() {
        let dir = tempfile::tempdir().expect("a folder");
        let newer = archive(dir.path(), r#"{"format":"spork-settings","version":2}"#);
        assert_eq!(read(&newer), Err(ReadError::Newer(2)));
        let other = archive(dir.path(), r#"{"format":"sporkpack","version":1}"#);
        assert!(matches!(read(&other), Err(ReadError::Invalid(_))));
        let plain = dir.path().join("plain");
        fs::write(&plain, "no zip").expect("written");
        assert!(matches!(read(&plain), Err(ReadError::Invalid(_))));
    }
}
