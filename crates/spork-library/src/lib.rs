// SPDX-License-Identifier: GPL-3.0-or-later

//! Library of presets (plan 4.7): load, save and overlay built-in, team and user assets, and
//! keep snapshots of the used presets in the job.
//!
//! Layers from bottom to top: built-in (read-only, part of the program), team folders in the
//! order given, user folder. An asset with the same kind and id in a higher layer hides the
//! lower one.

mod builtin;
mod instantiate;
mod snapshot;
mod store;

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use spork_model::{Asset, AssetId, AssetKind, AssetRef, JobTemplate};

pub use instantiate::{
    InputFile, PointerError, TemplateError, describe_choice, instantiate, parse_size, set_pointer,
};
pub use snapshot::{
    PresetChange, Resolver, adopt_library_versions, changed_presets, embed_snapshots,
};
pub use store::{LoadProblem, SaveError};

/// A layer of the library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Layer {
    /// Shipped with the program, read-only.
    Builtin,
    /// A team folder, by position in [`LibraryDirs::team`].
    Team(usize),
    /// The user's own folder.
    User,
}

impl fmt::Display for Layer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Layer::Builtin => f.write_str("builtin"),
            Layer::Team(i) => write!(f, "team {}", i + 1),
            Layer::User => f.write_str("user"),
        }
    }
}

/// A team folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamDir {
    /// Root of the folder.
    pub path: PathBuf,
    /// Whether the program may write there.
    pub read_only: bool,
}

/// Folders of the library besides the built-in assets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LibraryDirs {
    /// Team folders, lowest first.
    pub team: Vec<TeamDir>,
    /// The user's folder.
    pub user: Option<PathBuf>,
}

/// Stable hash of an asset's content, for change detection (hex of blake3 over the canonical
/// JSON).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContentHash([u8; 32]);

impl ContentHash {
    /// Hash of an asset.
    #[must_use]
    pub fn of_asset(asset: &Asset) -> Self {
        // Assets are plain data; serializing them cannot fail.
        let bytes =
            serde_json::to_vec(asset).unwrap_or_else(|e| unreachable!("asset serializes: {e}"));
        Self(*blake3::hash(&bytes).as_bytes())
    }

    fn of_template(template: &JobTemplate) -> Self {
        // Templates are plain data; serializing them cannot fail.
        let bytes = serde_json::to_vec(template)
            .unwrap_or_else(|e| unreachable!("template serializes: {e}"));
        Self(*blake3::hash(&bytes).as_bytes())
    }

    fn of_bytes(bytes: &[u8]) -> Self {
        Self(*blake3::hash(bytes).as_bytes())
    }
}

impl fmt::Debug for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ContentHash({self})")
    }
}

impl fmt::Display for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for b in &self.0[..8] {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

/// An asset as stored in one layer.
#[derive(Clone, Debug, PartialEq)]
struct Stored<T> {
    doc: T,
    /// File it was read from; `None` for built-in assets.
    path: Option<PathBuf>,
    /// Hash of the file bytes when read or written, to detect changes by others.
    file_hash: Option<ContentHash>,
}

#[derive(Clone, Debug)]
struct LayerData {
    layer: Layer,
    root: Option<PathBuf>,
    read_only: bool,
    assets: BTreeMap<AssetRef, Stored<Asset>>,
    templates: BTreeMap<AssetId, Stored<JobTemplate>>,
}

impl LayerData {
    fn new(layer: Layer, root: Option<PathBuf>, read_only: bool) -> Self {
        Self {
            layer,
            root,
            read_only,
            assets: BTreeMap::new(),
            templates: BTreeMap::new(),
        }
    }
}

/// An asset as seen through all layers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resolved<'a, T> {
    /// The asset of the highest layer.
    pub doc: &'a T,
    /// That layer.
    pub layer: Layer,
    /// Its file, if any.
    pub path: Option<&'a Path>,
    /// Whether a lower layer has an asset with the same id.
    pub overrides_lower: bool,
}

/// An asset of one layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry<'a> {
    /// The asset.
    pub asset: &'a Asset,
    /// Its layer.
    pub layer: Layer,
    /// Its file, if any.
    pub path: Option<&'a Path>,
    /// Whether a higher layer has an asset with the same id.
    pub hidden: bool,
}

/// The loaded library.
#[derive(Clone, Debug)]
pub struct Library {
    layers: Vec<LayerData>,
    problems: Vec<LoadProblem>,
}

impl Library {
    /// Only the built-in assets.
    #[must_use]
    pub fn builtin() -> Self {
        Self::load(&LibraryDirs::default())
    }

    /// Loads the built-in assets and the given folders. Files that cannot be read are skipped
    /// and listed in [`Library::problems`].
    #[must_use]
    pub fn load(dirs: &LibraryDirs) -> Self {
        let mut problems = Vec::new();
        let mut layers = vec![builtin::load(&mut problems)];
        for (i, team) in dirs.team.iter().enumerate() {
            layers.push(store::load_dir(
                Layer::Team(i),
                &team.path,
                team.read_only,
                &mut problems,
            ));
        }
        if let Some(user) = &dirs.user {
            layers.push(store::load_dir(Layer::User, user, false, &mut problems));
        }
        Self { layers, problems }
    }

    /// Every asset and template of every layer with the hash of its content. Two libraries
    /// with the same result hold the same entries, however their files are written.
    #[must_use]
    pub fn content(&self) -> BTreeMap<(Layer, Option<AssetKind>, AssetId), ContentHash> {
        let mut out = BTreeMap::new();
        for data in &self.layers {
            for (r, stored) in &data.assets {
                out.insert(
                    (data.layer, Some(r.kind), r.id.clone()),
                    ContentHash::of_asset(&stored.doc),
                );
            }
            for (id, stored) in &data.templates {
                out.insert(
                    (data.layer, None, id.clone()),
                    ContentHash::of_template(&stored.doc),
                );
            }
        }
        out
    }

    /// The number of assets and templates of a layer, also those a higher layer hides.
    #[must_use]
    pub fn count(&self, layer: Layer) -> usize {
        self.layers
            .iter()
            .filter(|l| l.layer == layer)
            .map(|l| l.assets.len() + l.templates.len())
            .sum()
    }

    /// Files that could not be loaded.
    #[must_use]
    pub fn problems(&self) -> &[LoadProblem] {
        &self.problems
    }

    /// The asset with this reference, from the highest layer that has it.
    #[must_use]
    pub fn get(&self, r: &AssetRef) -> Option<&Asset> {
        self.resolve(r).map(|e| e.doc)
    }

    /// The asset with this reference and where it comes from.
    #[must_use]
    pub fn resolve(&self, r: &AssetRef) -> Option<Resolved<'_, Asset>> {
        resolve(&self.layers, |l| l.assets.get(r))
    }

    /// The template with this id.
    #[must_use]
    pub fn template(&self, id: &AssetId) -> Option<Resolved<'_, JobTemplate>> {
        resolve(&self.layers, |l| l.templates.get(id))
    }

    /// Whether `layer` itself holds a template with this id, even one a higher layer hides.
    #[must_use]
    pub fn has_template(&self, id: &AssetId, layer: Layer) -> bool {
        self.layers
            .iter()
            .any(|l| l.layer == layer && l.templates.contains_key(id))
    }

    /// All assets of a kind, by id.
    #[must_use]
    pub fn list(&self, kind: AssetKind) -> Vec<Resolved<'_, Asset>> {
        let mut refs: Vec<&AssetRef> = self
            .layers
            .iter()
            .flat_map(|l| l.assets.keys())
            .filter(|r| r.kind == kind)
            .collect();
        refs.sort();
        refs.dedup();
        refs.into_iter().filter_map(|r| self.resolve(r)).collect()
    }

    /// Every asset of a kind in every layer, also those a higher layer hides
    /// ([`Resolved::overrides_lower`] is then about the entry itself), highest layer first,
    /// then by name and id.
    #[must_use]
    pub fn entries(&self, kind: AssetKind) -> Vec<Entry<'_>> {
        let mut out = Vec::new();
        for (i, data) in self.layers.iter().enumerate().rev() {
            for (r, stored) in data.assets.iter().filter(|(r, _)| r.kind == kind) {
                let hidden = self.layers[i + 1..]
                    .iter()
                    .any(|higher| higher.assets.contains_key(r));
                out.push(Entry {
                    asset: &stored.doc,
                    layer: data.layer,
                    path: stored.path.as_deref(),
                    hidden,
                });
            }
        }
        out.sort_by(|a, b| {
            b.layer
                .cmp(&a.layer)
                .then_with(|| a.asset.name().cmp(b.asset.name()))
                .then_with(|| a.asset.asset_ref().id.cmp(&b.asset.asset_ref().id))
        });
        out
    }

    /// Removes an asset from a writable layer and deletes its file; a lower layer's asset
    /// with the same id shows again. A file changed on disk since it was loaded is kept
    /// ([`SaveError::ChangedOnDisk`]).
    ///
    /// # Errors
    /// When the layer is not writable, has no such asset, or the file cannot be removed.
    pub fn delete(&mut self, r: &AssetRef, layer: Layer) -> Result<PathBuf, SaveError> {
        let data = self.writable_layer(layer)?;
        let stored = data.assets.get(r).ok_or_else(|| SaveError::NotInLayer {
            layer,
            id: format!("{}/{}", kind_dir(r.kind), r.id),
        })?;
        let path = stored.path.clone().unwrap_or_default();
        store::remove_checked(&path, stored.file_hash)?;
        data.assets.remove(r);
        Ok(path)
    }

    /// All templates, by id.
    #[must_use]
    pub fn templates(&self) -> Vec<Resolved<'_, JobTemplate>> {
        let mut ids: Vec<&AssetId> = self
            .layers
            .iter()
            .flat_map(|l| l.templates.keys())
            .collect();
        ids.sort();
        ids.dedup();
        ids.into_iter().filter_map(|id| self.template(id)).collect()
    }

    /// Writable layers, lowest first.
    #[must_use]
    pub fn writable_layers(&self) -> Vec<Layer> {
        self.layers
            .iter()
            .filter(|l| l.root.is_some() && !l.read_only)
            .map(|l| l.layer)
            .collect()
    }

    /// Saves an asset into a layer as one file, written atomically. An asset loaded from the
    /// layer keeps its file, whatever its name; a new one is written as `<id>.json`. A file
    /// changed on disk since it was loaded is not overwritten ([`SaveError::ChangedOnDisk`]);
    /// offer to save a copy under a new id instead.
    ///
    /// # Errors
    /// When the layer is not writable, the file changed on disk, or writing fails.
    pub fn save(&mut self, asset: Asset, layer: Layer) -> Result<PathBuf, SaveError> {
        let data = self.writable_layer(layer)?;
        let r = asset.asset_ref();
        let (path, file_hash) = store::write_asset(data, &asset)?;
        data.assets.insert(
            r,
            Stored {
                doc: asset,
                path: Some(path.clone()),
                file_hash: Some(file_hash),
            },
        );
        Ok(path)
    }

    /// Saves a template into a layer; same rules as [`Library::save`].
    ///
    /// # Errors
    /// When the layer is not writable, the file changed on disk, or writing fails.
    pub fn save_template(
        &mut self,
        template: JobTemplate,
        layer: Layer,
    ) -> Result<PathBuf, SaveError> {
        let data = self.writable_layer(layer)?;
        let (path, file_hash) = store::write_template(data, &template)?;
        data.templates.insert(
            template.id.clone(),
            Stored {
                doc: template,
                path: Some(path.clone()),
                file_hash: Some(file_hash),
            },
        );
        Ok(path)
    }

    fn writable_layer(&mut self, layer: Layer) -> Result<&mut LayerData, SaveError> {
        let data = self
            .layers
            .iter_mut()
            .find(|l| l.layer == layer)
            .ok_or(SaveError::NoSuchLayer(layer))?;
        if data.root.is_none() || data.read_only {
            return Err(SaveError::ReadOnly(layer));
        }
        Ok(data)
    }
}

fn resolve<'a, T>(
    layers: &'a [LayerData],
    get: impl Fn(&'a LayerData) -> Option<&'a Stored<T>>,
) -> Option<Resolved<'a, T>> {
    let mut found = layers
        .iter()
        .rev()
        .filter_map(|l| get(l).map(|s| (l.layer, s)));
    let (layer, stored) = found.next()?;
    Some(Resolved {
        doc: &stored.doc,
        layer,
        path: stored.path.as_deref(),
        overrides_lower: found.next().is_some(),
    })
}

/// The user folder of the library: `<data folder>/spork-imposer/library`, where the data
/// folder is `$XDG_DATA_HOME` or `~/.local/share` (Linux), `~/Library/Application Support`
/// (macOS) or `%APPDATA%` (Windows). `None` when the home folder is unknown.
#[must_use]
pub fn user_dir() -> Option<PathBuf> {
    let var = |name: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let base = if cfg!(windows) {
        var("APPDATA")?
    } else if cfg!(target_os = "macos") {
        var("HOME")?.join("Library").join("Application Support")
    } else {
        var("XDG_DATA_HOME").or_else(|| var("HOME").map(|h| h.join(".local").join("share")))?
    };
    Some(base.join("spork-imposer").join("library"))
}

/// Folder of an asset kind inside a library root.
#[must_use]
pub fn kind_dir(kind: AssetKind) -> &'static str {
    match kind {
        AssetKind::Press => "presses",
        AssetKind::Paper => "papers",
        AssetKind::SheetFormat => "sheets",
        AssetKind::FoldScheme => "folds",
        AssetKind::MarkDef | AssetKind::MarkSet => "marks",
        AssetKind::OutputProfile => "output",
    }
}

/// Folder of templates inside a library root.
pub const TEMPLATE_DIR: &str = "templates";
