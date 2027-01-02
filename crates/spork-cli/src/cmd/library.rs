// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork library list|import|export` (spec `cli` 3).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use clap::{Args, Subcommand, ValueEnum};
use serde_json::{Value, json};
use spork_library::{Layer, Library, LibraryDirs, TEMPLATE_DIR, TeamDir, instantiate, kind_dir};
use spork_model::{
    Asset, AssetFile, AssetId, AssetKind, AssetRef, JobTemplate, SeededIdGen, load_asset,
    load_template, to_file_string,
};

use crate::common::{Ctx, Failure, FileReport, Outcome, read_text};

/// The kinds `library list --kind` knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum KindArg {
    /// Presses.
    Press,
    /// Papers.
    Paper,
    /// Sheet formats.
    Sheet,
    /// Fold schemes.
    Fold,
    /// Mark definitions.
    Mark,
    /// Mark sets.
    Markset,
    /// Output profiles.
    Profile,
    /// Job templates.
    Template,
}

impl KindArg {
    const ALL: [Self; 8] = [
        Self::Press,
        Self::Paper,
        Self::Sheet,
        Self::Fold,
        Self::Mark,
        Self::Markset,
        Self::Profile,
        Self::Template,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Press => "press",
            Self::Paper => "paper",
            Self::Sheet => "sheet",
            Self::Fold => "fold",
            Self::Mark => "mark",
            Self::Markset => "markset",
            Self::Profile => "profile",
            Self::Template => "template",
        }
    }

    fn asset_kind(self) -> Option<AssetKind> {
        Some(match self {
            Self::Press => AssetKind::Press,
            Self::Paper => AssetKind::Paper,
            Self::Sheet => AssetKind::SheetFormat,
            Self::Fold => AssetKind::FoldScheme,
            Self::Mark => AssetKind::MarkDef,
            Self::Markset => AssetKind::MarkSet,
            Self::Profile => AssetKind::OutputProfile,
            Self::Template => return None,
        })
    }
}

fn kind_name(kind: AssetKind) -> &'static str {
    KindArg::ALL
        .into_iter()
        .find(|k| k.asset_kind() == Some(kind))
        .map_or("asset", KindArg::name)
}

/// The `library` subcommands.
#[derive(Debug, Subcommand)]
pub enum LibraryCommand {
    /// List the assets and templates of the library.
    List {
        /// Only this kind.
        #[arg(long, value_enum, value_name = "KIND")]
        kind: Option<KindArg>,
    },
    /// Add asset and template files to a layer of the library.
    Import(ImportArgs),
    /// Write assets and templates as canonical files.
    Export(ExportArgs),
}

/// Arguments of `spork library import`.
#[derive(Debug, Args)]
pub struct ImportArgs {
    /// Asset or template files.
    #[arg(value_name = "FILE", required = true)]
    pub files: Vec<PathBuf>,
    /// Layer to import into: `user` (default) or `team:<dir>`.
    #[arg(long, value_name = "LAYER", default_value = "user")]
    pub layer: String,
    /// Replace an asset with the same id in that layer.
    #[arg(long)]
    pub replace: bool,
}

/// Arguments of `spork library export`.
#[derive(Debug, Args)]
pub struct ExportArgs {
    /// Ids of assets or templates.
    #[arg(value_name = "ID", required = true)]
    pub ids: Vec<String>,
    /// Folder to write into.
    #[arg(short, long, value_name = "DIR")]
    pub output: PathBuf,
}

/// `spork library …`.
///
/// # Errors
/// See spec `cli` 2.
pub fn run(ctx: &Ctx, command: &LibraryCommand) -> Result<Outcome, Failure> {
    match command {
        LibraryCommand::List { kind } => list(ctx, *kind),
        LibraryCommand::Import(args) => import(ctx, args),
        LibraryCommand::Export(args) => export(ctx, args),
    }
}

fn list(ctx: &Ctx, only: Option<KindArg>) -> Result<Outcome, Failure> {
    let library = ctx.library();
    let mut outcome = Outcome::default();
    let mut entries: Vec<Value> = Vec::new();
    for kind in KindArg::ALL
        .into_iter()
        .filter(|k| only.is_none_or(|o| o == *k))
    {
        let rows: Vec<(String, String, Layer)> = match kind.asset_kind() {
            Some(asset_kind) => library
                .list(asset_kind)
                .into_iter()
                .map(|e| {
                    (
                        e.doc.asset_ref().id.to_string(),
                        e.doc.name().to_owned(),
                        e.layer,
                    )
                })
                .collect(),
            None => library
                .templates()
                .into_iter()
                .map(|e| (e.doc.id.to_string(), e.doc.name.clone(), e.layer))
                .collect(),
        };
        for (id, name, layer) in rows {
            // The line shows the name in the language of the run; the JSON keeps the file's name.
            let shown = ctx.library_name(layer, &id, &name);
            outcome.line(format!("{}  {id}  {shown}  [{layer}]", kind.name()));
            entries.push(json!({
                "kind": kind.name(), "id": id, "name": name, "layer": layer.to_string(),
            }));
        }
    }
    outcome.field("assets", Value::Array(entries));
    for problem in library.problems() {
        eprintln!(
            "spork library: cannot load {} ({}): {}",
            problem.file, problem.layer, problem.message
        );
    }
    Ok(outcome)
}

/// The layer to write into and the folders of a library that has it.
fn target(ctx: &Ctx, layer: &str) -> Result<(Layer, LibraryDirs, LibraryDirs), Failure> {
    let mut dirs = ctx.library_dirs();
    if layer == "user" {
        if dirs.user.is_none() {
            return Err(Failure::input(
                "there is no user library folder (--no-user-library, or the home folder is unknown)",
            ));
        }
        let only = LibraryDirs {
            team: Vec::new(),
            user: dirs.user.clone(),
        };
        return Ok((Layer::User, dirs, only));
    }
    let Some(dir) = layer.strip_prefix("team:") else {
        return Err(Failure::input(format!(
            "unknown layer `{layer}`; use `user` or `team:<dir>`"
        )));
    };
    let dir = PathBuf::from(dir);
    let index = match dirs.team.iter().position(|t| t.path == dir) {
        Some(i) => i,
        None => {
            dirs.team.push(TeamDir {
                path: dir.clone(),
                read_only: false,
            });
            dirs.team.len() - 1
        }
    };
    let only = LibraryDirs {
        team: vec![TeamDir {
            path: dir,
            read_only: false,
        }],
        user: None,
    };
    Ok((Layer::Team(index), dirs, only))
}

/// What a file holds.
enum Imported {
    Asset(Box<Asset>),
    Template(Box<JobTemplate>),
}

fn read_importable(path: &Path) -> Result<Imported, Failure> {
    let text = read_text(path, "file")?;
    let as_template = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("spork-template"));
    let template = || load_template(&text);
    let asset = || load_asset(&text);
    let wrong = |e: &dyn std::fmt::Display| Failure::input(format!("{}: {e}", path.display()));
    if as_template {
        return template()
            .map(|t| Imported::Template(Box::new(t.doc)))
            .map_err(|e| wrong(&e));
    }
    match asset() {
        Ok(a) => Ok(Imported::Asset(Box::new(a.doc.asset))),
        Err(asset_error) => template()
            .map(|t| Imported::Template(Box::new(t.doc)))
            .map_err(|_| wrong(&asset_error)),
    }
}

fn import(ctx: &Ctx, args: &ImportArgs) -> Result<Outcome, Failure> {
    let (layer, dirs, target_only) = target(ctx, &args.layer)?;
    let mut library = Library::load(&dirs);
    let in_target = Library::load(&target_only);
    let mut outcome = Outcome::default();
    // Check all files before the first is written.
    let mut items = Vec::new();
    for path in &args.files {
        let item = read_importable(path)?;
        let (exists, name) = match &item {
            Imported::Asset(asset) => {
                let r = asset.asset_ref();
                (
                    in_target
                        .resolve(&r)
                        .is_some_and(|e| e.layer != Layer::Builtin),
                    format!("{} {}", kind_name(r.kind), r.id),
                )
            }
            Imported::Template(t) => (
                in_target
                    .template(&t.id)
                    .is_some_and(|e| e.layer != Layer::Builtin),
                format!("template {}", t.id),
            ),
        };
        if exists && !args.replace {
            return Err(Failure::input(format!(
                "{name} exists already in the {} layer; use --replace to replace it",
                args.layer
            )));
        }
        if let Imported::Template(t) = &item {
            // A template must make a job with its defaults.
            let mut ids = SeededIdGen::new(t.id.as_str(), b"import");
            instantiate(t, &BTreeMap::new(), &[], &mut ids, &library)
                .map_err(|e| Failure::input(format!("{}: {e}", path.display())))?;
        }
        items.push(item);
    }
    for item in items {
        let (saved, kind) = match item {
            Imported::Asset(asset) => (library.save(*asset, layer), "asset"),
            Imported::Template(t) => (library.save_template(*t, layer), "template"),
        };
        let path = saved.map_err(|e| Failure::io(e.to_string()))?;
        outcome.line(format!("Imported {}", path.display()));
        outcome.files.push(FileReport::of(&path, kind, None)?);
    }
    Ok(outcome)
}

fn export(ctx: &Ctx, args: &ExportArgs) -> Result<Outcome, Failure> {
    let library = ctx.library();
    std::fs::create_dir_all(&args.output)
        .map_err(|e| Failure::io(format!("cannot create {}: {e}", args.output.display())))?;
    let mut outcome = Outcome::default();
    for id in &args.ids {
        let asset_id = AssetId::new(id.as_str())
            .map_err(|_| Failure::input(format!("`{id}` is not a library id")))?;
        let mut found = false;
        for kind in KindArg::ALL {
            let (text, name, folder_kind) = match kind.asset_kind() {
                Some(asset_kind) => {
                    let Some(asset) = library.get(&AssetRef::new(asset_kind, asset_id.clone()))
                    else {
                        continue;
                    };
                    (
                        to_file_string(&AssetFile::new(asset.clone())),
                        format!("{asset_id}.json"),
                        "asset",
                    )
                }
                None => {
                    let Some(t) = library.template(&asset_id) else {
                        continue;
                    };
                    (
                        to_file_string(t.doc),
                        format!("{asset_id}.spork-template"),
                        "template",
                    )
                }
            };
            found = true;
            let path = args.output.join(name);
            std::fs::write(&path, text)
                .map_err(|e| Failure::io(format!("cannot write {}: {e}", path.display())))?;
            outcome.line(format!("Wrote {}", path.display()));
            outcome
                .files
                .push(FileReport::of(&path, folder_kind, None)?);
        }
        if !found {
            return Err(Failure::input(format!("the library has no `{id}`")));
        }
    }
    let _ = (kind_dir, TEMPLATE_DIR);
    Ok(outcome)
}
