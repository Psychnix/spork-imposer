// SPDX-License-Identifier: GPL-3.0-or-later

//! Job packages (`files.md` 5): `file.pack`, the folder a package is unpacked into when the
//! one next to it cannot be written, and the presets a package brought, which go into the user
//! library one after the other on request.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

use egui::Context;
use spork_model::AssetId;
use spork_session::{
    DocId, LibraryLayer, PackOpened, PackPreset, Request, Response, RpcError, TaskSpec,
};

use super::Shell;
use super::files::{file_for, with_extension};
use crate::shell::files::{Ask, Kind, Prompt, Purpose, Reply};
use crate::shell::hints::{Action, Bar, BarKey, HintOp};
use crate::shell::toasts;

/// The extension of a package.
const EXTENSION: &str = "sporkpack";

enum Answer {
    Imported(Result<Response, RpcError>),
    /// The assets of the kind of the preset that becomes a copy.
    Listed(Result<Response, RpcError>),
}

/// The presets on their way into the library.
#[derive(Debug)]
struct Import {
    left: VecDeque<PackPreset>,
    /// The one asked for or asked about.
    current: PackPreset,
    added: usize,
    skipped: usize,
    /// The kept answer about this preset has been used, or its replacing was cancelled: the
    /// question is put to the user.
    asked_about: bool,
}

/// What the shell keeps about packages.
pub(super) struct Packs {
    /// Presets a document's package brought and that were not taken over yet.
    presets: HashMap<DocId, Vec<PackPreset>>,
    import: Option<Import>,
    /// The package a folder is asked for.
    unpack: Option<String>,
    tx: Sender<Answer>,
    rx: Receiver<Answer>,
}

impl Packs {
    /// Whether the kept answer may be applied to the preset asked about; only once for each.
    pub(super) fn use_kept_answer(&mut self) -> bool {
        self.import
            .as_mut()
            .is_none_or(|import| !std::mem::replace(&mut import.asked_about, true))
    }
}

impl std::fmt::Debug for Packs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Packs")
            .field("import", &self.import)
            .field("unpack", &self.unpack)
            .finish_non_exhaustive()
    }
}

impl Packs {
    pub(super) fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            presets: HashMap::new(),
            import: None,
            unpack: None,
            tx,
            rx,
        }
    }
}

fn is_free(dir: &Path) -> bool {
    !dir.exists() || std::fs::read_dir(dir).is_ok_and(|mut d| d.next().is_none())
}

/// The folder a package goes to when the user chose `chosen`: the folder itself if it is
/// empty, else one in it named like the package.
fn folder_in(chosen: &Path, package: &Path) -> PathBuf {
    if is_free(chosen) {
        return chosen.to_path_buf();
    }
    let name = package
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut dir = chosen.join(&name);
    let mut n = 2;
    while !is_free(&dir) {
        dir = chosen.join(format!("{name} ({n})"));
        n += 1;
    }
    dir
}

/// The first of `<id>-2`, `<id>-3` … that is not `taken`.
fn copy_id(id: &AssetId, taken: &[&AssetId]) -> Option<AssetId> {
    // An id has at most 128 characters; keep room for the number.
    let base = &id.as_str()[..id.as_str().len().min(120)];
    (2..10_000)
        .filter_map(|n| AssetId::new(format!("{base}-{n}")).ok())
        .find(|candidate| !taken.contains(&candidate))
}

impl Shell {
    /// `file.pack`: asks where the package goes.
    pub(super) fn pack_file(&mut self, ctx: &Context, doc: DocId) {
        if self.busy_with_files() {
            return;
        }
        let name = self.document_name(doc);
        let ask = Ask {
            purpose: Purpose::Pack(doc),
            kind: Kind::SavePack,
            title: self.texts.get("ui-file-dialog-pack"),
            dir: self.start_dir(Some(doc)),
            name: Some(file_for(&name, EXTENSION)),
        };
        self.ask_dialog(ctx, ask);
    }

    pub(super) fn picked_pack(&mut self, ctx: &Context, doc: DocId, path: &Path) {
        // The document may have been closed while the dialog was open.
        if !self.tab_order.contains(&doc) {
            return;
        }
        let named = with_extension(path, EXTENSION);
        // The dialog asked about overwriting the file it was given; with the extension added
        // another file may be meant. Then it is asked again with that name.
        if named != path && named.exists() {
            let ask = Ask {
                purpose: Purpose::Pack(doc),
                kind: Kind::SavePack,
                title: self.texts.get("ui-file-dialog-pack"),
                dir: named.parent().map(Path::to_path_buf),
                name: named.file_name().map(|n| n.to_string_lossy().into_owned()),
            };
            self.ask_dialog(ctx, ask);
            return;
        }
        self.connection.start_task(TaskSpec::Pack {
            doc,
            file: named.to_string_lossy().into_owned(),
            allow_missing: false,
        });
    }

    /// The package at `path` could not be unpacked next to itself: asks for a folder. `false`
    /// when there is nothing to ask about.
    pub(super) fn ask_unpack_folder(&mut self, ctx: &Context, path: &str) -> bool {
        let package = Path::new(path);
        let is_package = package
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION));
        if !is_package || !package.is_file() || self.packs.unpack.is_some() {
            return false;
        }
        self.packs.unpack = Some(path.to_owned());
        let ask = Ask {
            purpose: Purpose::UnpackTo,
            kind: Kind::Folder,
            title: self.texts.get("ui-file-dialog-unpack"),
            dir: self.start_dir(None),
            name: None,
        };
        self.ask_dialog(ctx, ask);
        true
    }

    pub(super) fn picked_unpack_folder(&mut self, folder: Option<PathBuf>) {
        let (Some(package), Some(folder)) = (self.packs.unpack.take(), folder) else {
            return;
        };
        let target = folder_in(&folder, Path::new(&package));
        let target = target.to_string_lossy().into_owned();
        self.open_into(&package, false, false, false, Some(target));
    }

    /// A package was opened as `doc`.
    pub(super) fn unpacked(&mut self, doc: DocId, pack: PackOpened) {
        if !pack.skipped.is_empty() {
            let count = pack.skipped.len().to_string();
            let text = self.texts.fmt("ui-pack-skipped", &[("count", &count)]);
            self.toasts.push(toasts::Kind::Warning, text, None);
        }
        if !pack.presets.is_empty() {
            self.packs.presets.insert(doc, pack.presets);
        }
    }

    /// The bar about the presets of the package of `doc`.
    pub(super) fn pack_bar(&self, doc: DocId) -> Option<Bar> {
        let count = self.packs.presets.get(&doc)?.len();
        let key = if count == 1 {
            "ui-hint-pack-one"
        } else {
            "ui-hint-pack-other"
        };
        Some(Bar {
            key: BarKey::Pack,
            text: self.texts.fmt(key, &[("count", &count.to_string())]),
            actions: vec![Action {
                label: "ui-hint-pack-import",
                op: HintOp::ImportPresets,
            }],
        })
        .filter(|bar| !self.dismissed(doc, &bar.key))
    }

    pub(super) fn import_presets(&mut self, doc: DocId) {
        // One import at a time; the bar stays for another try.
        if self.packs.import.is_some() {
            return;
        }
        let Some(presets) = self.packs.presets.remove(&doc) else {
            return;
        };
        let mut left = VecDeque::from(presets);
        if let Some(current) = left.pop_front() {
            self.packs.import = Some(Import {
                left,
                current,
                added: 0,
                skipped: 0,
                asked_about: false,
            });
            self.send_import(None, false);
        }
    }

    fn send_import(&mut self, id: Option<AssetId>, replace: bool) {
        let Some(import) = &self.packs.import else {
            return;
        };
        let request = Request::ImportAsset {
            file: import.current.file.clone(),
            layer: LibraryLayer::User,
            id,
            replace,
        };
        let tx = self.packs.tx.clone();
        self.connection.request(request, move |_, result| {
            let _ = tx.send(Answer::Imported(result));
        });
    }

    /// The current preset is done; goes on with the next one, or says how it went.
    fn next_preset(&mut self, added: bool) {
        let Some(import) = &mut self.packs.import else {
            return;
        };
        if added {
            import.added += 1;
        } else {
            import.skipped += 1;
        }
        if let Some(next) = import.left.pop_front() {
            import.current = next;
            import.asked_about = false;
            self.send_import(None, false);
            return;
        }
        let text = self.texts.fmt(
            "ui-pack-imported",
            &[
                ("added", &import.added.to_string()),
                ("skipped", &import.skipped.to_string()),
            ],
        );
        self.packs.import = None;
        self.toasts.push(toasts::Kind::Success, text, None);
    }

    /// The answer to the question about a preset the library has already.
    pub(super) fn preset_taken(&mut self, id: &str, reply: Reply) {
        match reply {
            Reply::Overwrite => self.open_prompt(Prompt::ReplacePreset { id: id.to_owned() }),
            Reply::Number => {
                let Some(import) = &self.packs.import else {
                    return;
                };
                let request = Request::ListAssets {
                    kind: import.current.reference.kind,
                    query: None,
                    layer: None,
                };
                let tx = self.packs.tx.clone();
                self.connection.request(request, move |_, result| {
                    let _ = tx.send(Answer::Listed(result));
                });
            }
            _ => self.next_preset(false),
        }
    }

    pub(super) fn replace_preset(&mut self, id: &str, reply: Reply) {
        if reply == Reply::Overwrite {
            self.send_import(None, true);
        } else {
            // "Cancel" goes back to the question before, which must not answer itself again.
            self.packs.use_kept_answer();
            self.open_prompt(Prompt::PresetTaken { id: id.to_owned() });
        }
    }

    /// One frame: takes the answers of the session and forgets the closed documents.
    pub(super) fn follow_packs(&mut self) {
        while let Ok(answer) = self.packs.rx.try_recv() {
            match answer {
                Answer::Imported(Ok(_)) => self.next_preset(true),
                Answer::Imported(Err(error)) if error.code == "name-taken" => {
                    if let Some(import) = &self.packs.import {
                        let id = import.current.reference.id.to_string();
                        self.open_prompt(Prompt::PresetTaken { id });
                    }
                }
                Answer::Listed(Ok(Response::Assets { items })) => {
                    let Some(import) = &self.packs.import else {
                        continue;
                    };
                    let taken: Vec<&AssetId> = items.iter().map(|a| &a.reference.id).collect();
                    match copy_id(&import.current.reference.id, &taken) {
                        Some(id) => self.send_import(Some(id), false),
                        None => self.next_preset(false),
                    }
                }
                Answer::Imported(Err(error)) | Answer::Listed(Err(error)) => {
                    self.connection.state_mut().report(error);
                    self.next_preset(false);
                }
                Answer::Listed(Ok(_)) => self.next_preset(false),
            }
        }
        // Only a closing told by the session drops the presets: a document can be open before the
        // list of documents has caught up with it.
        for doc in std::mem::take(&mut self.connection.state_mut().closed) {
            self.packs.presets.remove(&doc);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_takes_the_first_free_number() {
        let id = |text: &str| AssetId::new(text).expect("an id");
        let taken = [id("a"), id("a-2"), id("a-4")];
        let taken: Vec<&AssetId> = taken.iter().collect();
        assert_eq!(copy_id(&id("a"), &taken), Some(id("a-3")));
    }

    #[test]
    fn a_folder_with_files_gets_one_of_its_own() {
        let dir = tempfile::tempdir().expect("folder");
        let package = Path::new("/x/job.sporkpack");
        assert_eq!(folder_in(dir.path(), package), dir.path());
        std::fs::write(dir.path().join("other"), "x").expect("written");
        assert_eq!(folder_in(dir.path(), package), dir.path().join("job"));
    }
}
