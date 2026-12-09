// SPDX-License-Identifier: GPL-3.0-or-later

//! Reading and writing library folders.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use spork_model::{Asset, AssetFile, JobTemplate, load_asset, load_template, to_file_string};

use crate::{ContentHash, Layer, LayerData, Stored, TEMPLATE_DIR, kind_dir};

/// A library file that could not be loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadProblem {
    /// Layer.
    pub layer: Layer,
    /// Path relative to the layer root, with `/`.
    pub file: String,
    /// What went wrong (technical, English).
    pub message: String,
}

/// Why an asset could not be saved.
#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    /// The library has no such layer.
    #[error("the library has no {0} layer")]
    NoSuchLayer(Layer),
    /// The layer is read-only.
    #[error("the {0} layer is read-only")]
    ReadOnly(Layer),
    /// The file was changed by someone else since it was loaded.
    #[error("{} was changed on disk since it was loaded", path.display())]
    ChangedOnDisk {
        /// The file.
        path: PathBuf,
    },
    /// Another entry of the layer was loaded from this file.
    #[error("{} already holds another entry of the library", path.display())]
    NameTaken {
        /// The file.
        path: PathBuf,
    },
    /// The layer has no such entry.
    #[error("the {layer} layer has no {id}")]
    NotInLayer {
        /// The layer.
        layer: Layer,
        /// The entry.
        id: String,
    },
    /// Writing failed.
    #[error("cannot write {}: {source}", path.display())]
    Io {
        /// The file.
        path: PathBuf,
        /// Cause.
        source: io::Error,
    },
}

fn relative_name(rel: &Path) -> String {
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Parses one file into a layer. `rel` is the path relative to the layer root with `/`.
pub(crate) fn parse_file(
    data: &mut LayerData,
    rel: &str,
    text: &str,
    path: Option<PathBuf>,
    problems: &mut Vec<LoadProblem>,
) {
    let problem = |message: String| LoadProblem {
        layer: data.layer,
        file: rel.to_owned(),
        message,
    };
    let Some((dir, name)) = rel.split_once('/') else {
        return;
    };
    let file_hash = Some(ContentHash::of_bytes(text.as_bytes()));
    if dir == TEMPLATE_DIR {
        if !name.ends_with(".spork-template") {
            return;
        }
        match load_template(text) {
            Ok(loaded) => {
                let id = loaded.doc.id.clone();
                if data.templates.contains_key(&id) {
                    problems.push(problem(format!(
                        "template id {id} appears twice in this layer"
                    )));
                    return;
                }
                data.templates.insert(
                    id,
                    Stored {
                        doc: loaded.doc,
                        path,
                        file_hash,
                    },
                );
            }
            Err(e) => problems.push(problem(e.to_string())),
        }
        return;
    }
    if !name.ends_with(".json") || name.contains('/') {
        return;
    }
    match load_asset(text) {
        Ok(loaded) => {
            let asset = loaded.doc.asset;
            let r = asset.asset_ref();
            if kind_dir(r.kind) != dir {
                problems.push(problem(format!(
                    "a {:?} asset belongs in {}/, not {dir}/",
                    r.kind,
                    kind_dir(r.kind)
                )));
                return;
            }
            if data.assets.contains_key(&r) {
                problems.push(problem(format!(
                    "asset id {} appears twice in this layer",
                    r.id
                )));
                return;
            }
            data.assets.insert(
                r,
                Stored {
                    doc: asset,
                    path,
                    file_hash,
                },
            );
        }
        Err(e) => problems.push(problem(e.to_string())),
    }
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)?
        .map(|e| e.map(|e| e.path()))
        .collect::<Result<_, _>>()?;
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

/// Loads a folder as a layer. A missing folder is an empty layer.
pub(crate) fn load_dir(
    layer: Layer,
    root: &Path,
    read_only: bool,
    problems: &mut Vec<LoadProblem>,
) -> LayerData {
    let mut data = LayerData::new(layer, Some(root.to_path_buf()), read_only);
    let mut files = Vec::new();
    if let Err(e) = collect(root, &mut files) {
        if e.kind() != io::ErrorKind::NotFound {
            problems.push(LoadProblem {
                layer,
                file: String::new(),
                message: format!("cannot read {}: {e}", root.display()),
            });
        }
        return data;
    }
    for path in files {
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        let rel = relative_name(rel);
        if rel.split('/').any(|part| part.starts_with('.')) {
            continue;
        }
        match fs::read_to_string(&path) {
            Ok(text) => parse_file(&mut data, &rel, &text, Some(path), problems),
            Err(e) => problems.push(LoadProblem {
                layer,
                file: rel,
                message: e.to_string(),
            }),
        }
    }
    data
}

/// Writes `text` to `path` atomically, unless the file changed since it was read.
fn write_checked(
    path: &Path,
    text: &str,
    known: Option<ContentHash>,
) -> Result<ContentHash, SaveError> {
    let io_err = |source| SaveError::Io {
        path: path.to_path_buf(),
        source,
    };
    match fs::read(path) {
        Ok(bytes) => {
            if known != Some(ContentHash::of_bytes(&bytes)) {
                return Err(SaveError::ChangedOnDisk {
                    path: path.to_path_buf(),
                });
            }
        }
        // Missing, also when deleted by someone else: writing restores the user's version.
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(io_err(e)),
    }
    let dir = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir).map_err(io_err)?;
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = dir.join(format!(".{file_name}.tmp"));
    fs::write(&tmp, text).map_err(io_err)?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        io_err(e)
    })?;
    Ok(ContentHash::of_bytes(text.as_bytes()))
}

/// Removes the file of an entry, unless it changed since it was read. A file that is already
/// gone counts as removed.
pub(crate) fn remove_checked(path: &Path, known: Option<ContentHash>) -> Result<(), SaveError> {
    let io_err = |source| SaveError::Io {
        path: path.to_path_buf(),
        source,
    };
    match fs::read(path) {
        Ok(bytes) => {
            if known != Some(ContentHash::of_bytes(&bytes)) {
                return Err(SaveError::ChangedOnDisk {
                    path: path.to_path_buf(),
                });
            }
            fs::remove_file(path).map_err(io_err)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(io_err(e)),
    }
}

fn file_path(data: &LayerData, dir: &str, file: &str) -> PathBuf {
    // Only called for layers with a root.
    data.root
        .as_deref()
        .unwrap_or(Path::new("."))
        .join(dir)
        .join(file)
}

/// Saves `asset` into `data`. An asset loaded from this layer keeps its file, whatever its
/// name; a new one goes to `<kind dir>/<id>.json`, unless another entry of the layer was
/// loaded from there.
pub(crate) fn write_asset(
    data: &LayerData,
    asset: &Asset,
) -> Result<(PathBuf, ContentHash), SaveError> {
    let r = asset.asset_ref();
    let existing = data.assets.get(&r);
    let path = match existing.and_then(|s| s.path.clone()) {
        Some(path) => path,
        None => {
            let path = file_path(data, kind_dir(r.kind), &format!("{}.json", r.id));
            if data
                .assets
                .iter()
                .any(|(other, s)| *other != r && s.path.as_deref() == Some(path.as_path()))
            {
                return Err(SaveError::NameTaken { path });
            }
            path
        }
    };
    let text = to_file_string(&AssetFile::new(asset.clone()));
    let hash = write_checked(&path, &text, existing.and_then(|s| s.file_hash))?;
    Ok((path, hash))
}

/// Saves `template` into `data`; same file rules as [`write_asset`].
pub(crate) fn write_template(
    data: &LayerData,
    template: &JobTemplate,
) -> Result<(PathBuf, ContentHash), SaveError> {
    let existing = data.templates.get(&template.id);
    let path = match existing.and_then(|s| s.path.clone()) {
        Some(path) => path,
        None => {
            let path = file_path(
                data,
                TEMPLATE_DIR,
                &format!("{}.spork-template", template.id),
            );
            if data.templates.iter().any(|(other, s)| {
                *other != template.id && s.path.as_deref() == Some(path.as_path())
            }) {
                return Err(SaveError::NameTaken { path });
            }
            path
        }
    };
    let text = to_file_string(template);
    let hash = write_checked(&path, &text, existing.and_then(|s| s.file_hash))?;
    Ok((path, hash))
}
