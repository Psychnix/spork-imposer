// SPDX-License-Identifier: GPL-3.0-or-later

//! Backing up and restoring the settings in the shell (`docs/specs/ui/files.md` 11, 11.1). The
//! library goes through `list_assets`, `export_asset` and `import_asset`; a restore takes the
//! settings first, then keymap and workspaces after a question, then the assets one by one.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

use egui::Context;
use jiff::Zoned;
use spork_model::{AssetId, AssetKind};
use spork_session::{AssetInfo, LibraryLayer, Request, Response, RpcError, Settings};
use tempfile::TempDir;

use super::files::with_extension;
use super::{KEYMAP_FILE, Out, Shell};
use crate::backup::{self, Content, KINDS, LibraryItem, Parts, ReadError, merge};
use crate::commands::keymap::Keymap;
use crate::shell::files::{Ask, Kind, Prompt, Purpose, Reply};
use crate::shell::support::{Choice, Conflict, Restore, Stage};
use crate::shell::toasts::{Action, Kind as Toast};
use crate::workspaces::Workspaces;
use crate::workspaces::store::write_atomic;

enum Answer {
    /// The user assets of a kind, for a backup.
    Listed(AssetKind, Result<Response, RpcError>),
    /// An asset was written.
    Exported(Result<Response, RpcError>),
    /// The assets of a kind, for a restore.
    Known(AssetKind, Result<Response, RpcError>),
    /// The settings were set.
    Set(Result<Response, RpcError>),
    /// An asset was imported.
    Imported(Result<Response, RpcError>),
    /// The restored keymap file was chosen in the settings.
    KeymapChosen(Result<Response, RpcError>),
}

/// A backup on its way.
#[derive(Debug)]
struct Saving {
    path: PathBuf,
    parts: Parts,
    content: Content,
    folder: TempDir,
    /// Requests that are not answered yet.
    open: usize,
    /// The assets and the files they are written to.
    exports: Vec<(AssetKind, AssetId, PathBuf)>,
    /// Something went wrong: the file is not written.
    failed: bool,
}

/// An asset on its way into the library.
#[derive(Debug)]
struct Import {
    file: PathBuf,
    id: Option<AssetId>,
    replace: bool,
}

/// A restore that is being done.
#[derive(Debug, Default)]
struct Applying {
    /// The assets of each kind, as the library has them now.
    known: BTreeMap<String, Vec<AssetInfo>>,
    waiting: usize,
    /// What was taken over, for the toast.
    done: Vec<&'static str>,
    folder: Option<TempDir>,
    queue: VecDeque<Import>,
    added: usize,
    skipped: usize,
    /// The library part was reached.
    library: bool,
    /// The settings the restore set, if it did: the base for choosing the restored keymap.
    settings: Option<Settings>,
}

/// What the shell keeps about backups.
pub(super) struct State {
    saving: Option<Saving>,
    applying: Applying,
    tx: Sender<Answer>,
    rx: Receiver<Answer>,
}

impl Default for State {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            saving: None,
            applying: Applying::default(),
            tx,
            rx,
        }
    }
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("backup::State")
            .field("saving", &self.saving.is_some())
            .finish_non_exhaustive()
    }
}

fn items(result: Result<Response, RpcError>) -> Result<Vec<AssetInfo>, RpcError> {
    match result? {
        Response::Assets { items } => Ok(items),
        _ => Ok(Vec::new()),
    }
}

impl Shell {
    fn send_backup(
        &mut self,
        request: Request,
        answer: impl FnOnce(Result<Response, RpcError>) -> Answer + Send + 'static,
    ) {
        let tx = self.backups.tx.clone();
        self.connection.request(request, move |_, result| {
            let _ = tx.send(answer(result));
        });
    }

    fn backup_failed(&mut self, error: &str) {
        let text = self.texts.fmt("ui-backup-failed", &[("error", error)]);
        self.toasts.push(Toast::Error, text, None);
    }

    /// "Sichern…": asks for the file.
    pub(super) fn save_backup(&mut self, ctx: &Context) {
        if self.support.backup.none() || self.backups.saving.is_some() {
            return;
        }
        let day = Zoned::now().date().to_string();
        let ask = Ask {
            purpose: Purpose::SaveBackup,
            kind: Kind::SaveData(backup::EXTENSION),
            title: self.texts.get("ui-backup-dialog-save"),
            dir: self.start_dir(None),
            name: Some(format!("spork-{day}.{}", backup::EXTENSION)),
        };
        self.ask_dialog(ctx, ask);
    }

    /// Collects the parts and writes them once the library is read.
    pub(super) fn picked_save_backup(&mut self, path: &Path) {
        let path = with_extension(path, backup::EXTENSION);
        let parts = self.support.backup;
        let folder = match tempfile::tempdir() {
            Ok(folder) => folder,
            Err(error) => return self.backup_failed(&error.to_string()),
        };
        let mut content = Content::default();
        if parts.settings {
            let mut value = match serde_json::to_value(&self.connection.state().settings) {
                Ok(value) => value,
                Err(error) => return self.backup_failed(&error.to_string()),
            };
            if let Some(object) = value.as_object_mut() {
                object.remove("recent_files");
            }
            content.settings = serde_json::to_string_pretty(&value)
                .ok()
                .map(|text| text + "\n");
        }
        if (parts.keymap || parts.workspaces)
            && let Some(config) = self.config_dir.clone()
        {
            // What the windows still hold back goes into the files first.
            self.workspaces.flush_all();
            match backup::read_config(&config) {
                Ok((keymap, workspaces)) => {
                    content.keymap = keymap;
                    content.workspaces = workspaces;
                }
                Err(error) => return self.backup_failed(&error.to_string()),
            }
        }
        let saving = Saving {
            path,
            parts,
            content,
            folder,
            open: 0,
            exports: Vec::new(),
            failed: false,
        };
        self.backups.saving = Some(saving);
        if parts.library {
            for kind in KINDS {
                if let Some(saving) = &mut self.backups.saving {
                    saving.open += 1;
                }
                let request = Request::ListAssets {
                    kind,
                    query: None,
                    layer: Some(LibraryLayer::User),
                };
                self.send_backup(request, move |result| Answer::Listed(kind, result));
            }
        }
        self.finish_saving();
    }

    fn listed(&mut self, kind: AssetKind, result: Result<Response, RpcError>) {
        let Some(saving) = &mut self.backups.saving else {
            return;
        };
        saving.open -= 1;
        let mut requests = Vec::new();
        match items(result) {
            Ok(items) => {
                for item in items {
                    let file = saving
                        .folder
                        .path()
                        .join(format!("{}.json", saving.exports.len()));
                    saving
                        .exports
                        .push((kind, item.reference.id.clone(), file.clone()));
                    saving.open += 1;
                    requests.push(Request::ExportAsset {
                        reference: item.reference,
                        file: file.to_string_lossy().into_owned(),
                    });
                }
            }
            Err(error) => {
                saving.failed = true;
                self.connection.state_mut().report(error);
            }
        }
        for request in requests {
            self.send_backup(request, Answer::Exported);
        }
        self.finish_saving();
    }

    fn exported(&mut self, result: Result<Response, RpcError>) {
        let Some(saving) = &mut self.backups.saving else {
            return;
        };
        saving.open -= 1;
        if let Err(error) = result {
            saving.failed = true;
            self.connection.state_mut().report(error);
        }
        self.finish_saving();
    }

    /// Writes the file once every request is answered.
    fn finish_saving(&mut self) {
        if self.backups.saving.as_ref().is_none_or(|s| s.open > 0) {
            return;
        }
        let Some(mut saving) = self.backups.saving.take() else {
            return;
        };
        if saving.failed {
            return;
        }
        for (kind, id, file) in std::mem::take(&mut saving.exports) {
            match fs::read(&file) {
                Ok(data) => saving.content.library.push(LibraryItem { kind, id, data }),
                Err(error) => return self.backup_failed(&error.to_string()),
            }
        }
        match backup::write(&saving.path, &saving.content, saving.parts) {
            Ok(()) => {
                let text = self.texts.get("ui-backup-saved");
                let action = Action {
                    label: self.texts.get("ui-toast-open-folder"),
                    then: Out::Reveal(saving.path.to_string_lossy().into_owned()),
                };
                self.toasts.push(Toast::Success, text, Some(action));
            }
            Err(error) => {
                tracing::warn!("backup: {error}");
                self.backup_failed(&error.to_string());
            }
        }
    }

    /// "Wiederherstellen…": asks for the file.
    pub(super) fn pick_restore(&mut self, ctx: &Context) {
        if self
            .support
            .restore
            .as_ref()
            .is_some_and(|r| r.stage == Stage::Working)
        {
            return;
        }
        let ask = Ask {
            purpose: Purpose::OpenBackup,
            kind: Kind::Backup,
            title: self.texts.get("ui-backup-dialog-open"),
            dir: self.start_dir(None),
            name: None,
        };
        self.ask_dialog(ctx, ask);
    }

    /// Reads the file that was chosen; nothing is written.
    pub(super) fn picked_restore(&mut self, path: &Path) {
        match backup::read(path) {
            Ok(content) => {
                self.support.restore = Some(Restore {
                    chosen: content.parts(),
                    content,
                    machine: false,
                    conflicts: Vec::new(),
                    stage: Stage::Choose,
                });
            }
            Err(ReadError::Newer(version)) => {
                let text = self
                    .texts
                    .fmt("ui-restore-newer", &[("version", &version.to_string())]);
                self.toasts.push(Toast::Warning, text, None);
            }
            Err(ReadError::Invalid(why)) => {
                tracing::warn!("restore: {why}");
                let text = self.texts.get("ui-restore-invalid");
                self.toasts.push(Toast::Error, text, None);
            }
        }
    }

    /// "Übernehmen".
    pub(super) fn apply_restore(&mut self) {
        let Some(restore) = &mut self.support.restore else {
            return;
        };
        match restore.stage {
            Stage::Working => {}
            Stage::Conflicts => {
                let replaced = restore
                    .conflicts
                    .iter()
                    .filter(|c| c.choice == Choice::Replace)
                    .count();
                if replaced > 0 {
                    self.open_prompt(Prompt::ReplaceAssets { count: replaced });
                } else {
                    restore.stage = Stage::Working;
                    self.import_assets();
                }
            }
            Stage::Choose => {
                if restore.chosen.none() {
                    return;
                }
                restore.stage = Stage::Working;
                let lists = restore.chosen.settings || restore.chosen.library;
                self.backups.applying = Applying::default();
                if lists {
                    for kind in KINDS {
                        self.backups.applying.waiting += 1;
                        let request = Request::ListAssets {
                            kind,
                            query: None,
                            layer: None,
                        };
                        self.send_backup(request, move |result| Answer::Known(kind, result));
                    }
                } else {
                    self.restore_settings();
                }
            }
        }
    }

    pub(super) fn cancel_restore(&mut self) {
        if self
            .support
            .restore
            .as_ref()
            .is_some_and(|r| r.stage != Stage::Working)
        {
            self.support.restore = None;
        }
    }

    fn known(&mut self, kind: AssetKind, result: Result<Response, RpcError>) {
        match items(result) {
            Ok(items) => {
                self.backups
                    .applying
                    .known
                    .insert(backup::kind_name(kind), items);
            }
            Err(error) => {
                self.connection.state_mut().report(error);
                // What is not known here cannot be compared: nothing is taken over.
                self.support.restore = None;
                return;
            }
        }
        self.backups.applying.waiting = self.backups.applying.waiting.saturating_sub(1);
        if self.backups.applying.waiting == 0 && self.support.restore.is_some() {
            self.restore_settings();
        }
    }

    /// Step one: the settings.
    fn restore_settings(&mut self) {
        let Some(restore) = &self.support.restore else {
            return;
        };
        let text = restore.content.settings.as_deref();
        if restore.chosen.settings
            && let Some(text) = text
        {
            let Some(saved) = merge::read_settings(text) else {
                let message = self.texts.get("ui-restore-bad-settings");
                self.toasts.push(Toast::Error, message, None);
                return self.restore_files();
            };
            let merged: Settings = merge::merge(
                &self.connection.state().settings,
                &saved,
                restore.machine,
                |kind, id| {
                    // An asset that comes with the same restore counts.
                    let here = self
                        .backups
                        .applying
                        .known
                        .get(&backup::kind_name(kind))
                        .is_some_and(|items| items.iter().any(|a| &a.reference.id == id));
                    here || (restore.chosen.library
                        && restore
                            .content
                            .library
                            .iter()
                            .any(|i| i.kind == kind && &i.id == id))
                },
            );
            self.backups.applying.settings = Some(merged.clone());
            let request = Request::SetSettings {
                settings: Box::new(merged),
            };
            self.send_backup(request, Answer::Set);
        } else {
            self.restore_files();
        }
    }

    /// Uses the restored keymap now and names its file in the settings, so that it is the one
    /// in use after a start too.
    fn choose_restored_keymap(&mut self, keymap: Keymap) {
        self.keymap = keymap;
        let wanted = spork_session::Keymap::File(KEYMAP_FILE.to_owned());
        let mut settings = self
            .backups
            .applying
            .settings
            .take()
            .unwrap_or_else(|| self.connection.state().settings.clone());
        if settings.keymap != wanted {
            settings.keymap = wanted;
            self.backups.applying.settings = Some(settings.clone());
            let request = Request::SetSettings {
                settings: Box::new(settings),
            };
            self.send_backup(request, Answer::KeymapChosen);
        }
    }

    fn settings_set(&mut self, result: Result<Response, RpcError>) {
        match result {
            Ok(_) => self.backups.applying.done.push("ui-restore-done-settings"),
            Err(error) => self.connection.state_mut().report(error),
        }
        self.restore_files();
    }

    /// Step two: keymap and workspaces, after a question.
    fn restore_files(&mut self) {
        let Some(restore) = &self.support.restore else {
            return;
        };
        let keymap = restore.chosen.keymap && restore.content.keymap.is_some();
        let workspaces = restore.chosen.workspaces && !restore.content.workspaces.is_empty();
        if !keymap && !workspaces {
            return self.restore_library();
        }
        match &self.config_dir {
            Some(config) => {
                let prompt = Prompt::RestoreFiles {
                    config: config.display().to_string(),
                    keymap,
                    workspaces,
                };
                self.open_prompt(prompt);
            }
            None => {
                let text = self.texts.get("ui-restore-no-config");
                self.toasts.push(Toast::Warning, text, None);
                self.restore_library();
            }
        }
    }

    /// The answer to the question about keymap and workspaces.
    pub(super) fn answered_restore_files(&mut self, ctx: &Context, reply: Reply) {
        if reply == Reply::Overwrite {
            self.write_restored_files(ctx);
        }
        self.restore_library();
    }

    fn write_restored_files(&mut self, ctx: &Context) {
        let (Some(restore), Some(config)) = (&self.support.restore, self.config_dir.clone()) else {
            return;
        };
        let mut done = Vec::new();
        let mut errors = Vec::new();
        let mut chosen = None;
        if restore.chosen.keymap
            && let Some(text) = &restore.content.keymap
        {
            match Keymap::from_file(text, self.os).and_then(|(keymap, _)| {
                write_atomic(&config.join(KEYMAP_FILE), text)
                    .map(|()| keymap)
                    .map_err(|e| e.to_string())
            }) {
                Ok(keymap) => {
                    done.push("ui-restore-done-keymap");
                    chosen = Some(keymap);
                }
                Err(error) => errors.push(error),
            }
        }
        if let Some(keymap) = chosen {
            self.choose_restored_keymap(keymap);
        }
        let Some(restore) = &self.support.restore else {
            return;
        };
        if restore.chosen.workspaces && !restore.content.workspaces.is_empty() {
            match write_workspaces(&config, &restore.content.workspaces) {
                Ok(()) => done.push("ui-restore-done-workspaces"),
                Err(error) => errors.push(error.to_string()),
            }
            // In effect at once; what the windows still hold back is dropped.
            self.workspaces = Workspaces::load(&config.join("workspaces"));
            self.removed.clear();
        }
        self.backups.applying.done.extend(done);
        for error in errors {
            let text = self
                .texts
                .fmt("ui-restore-file-failed", &[("error", &error)]);
            self.toasts.push(Toast::Error, text, None);
        }
        // The keymap is read again.
        self.keymap_generation = None;
        ctx.request_repaint();
    }

    /// Step three: the assets; those the user library has wait for a choice.
    fn restore_library(&mut self) {
        let Some(restore) = &mut self.support.restore else {
            return;
        };
        if !restore.chosen.library || restore.content.library.is_empty() {
            return self.finish_restore();
        }
        self.backups.applying.library = true;
        restore.conflicts = restore
            .content
            .library
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                self.backups
                    .applying
                    .known
                    .get(&backup::kind_name(item.kind))
                    .is_some_and(|items| {
                        items
                            .iter()
                            .any(|a| a.layer == LibraryLayer::User && a.reference.id == item.id)
                    })
            })
            .map(|(item, _)| Conflict {
                item,
                choice: Choice::Skip,
            })
            .collect();
        if restore.conflicts.is_empty() {
            self.import_assets();
        } else {
            restore.stage = Stage::Conflicts;
        }
    }

    pub(super) fn answered_replace_assets(&mut self, reply: Reply) {
        let Some(restore) = &mut self.support.restore else {
            return;
        };
        if reply == Reply::Overwrite && restore.stage == Stage::Conflicts {
            restore.stage = Stage::Working;
            self.import_assets();
        }
    }

    /// Writes the assets to a folder of its own and imports them one after the other.
    fn import_assets(&mut self) {
        let Some(restore) = &self.support.restore else {
            return;
        };
        let folder = match tempfile::tempdir() {
            Ok(folder) => folder,
            Err(error) => {
                self.backup_failed(&error.to_string());
                return self.finish_restore();
            }
        };
        let choices: BTreeMap<usize, Choice> = restore
            .conflicts
            .iter()
            .map(|c| (c.item, c.choice))
            .collect();
        let mut taken: BTreeSet<(String, AssetId)> = BTreeSet::new();
        for items in self.backups.applying.known.values() {
            for a in items {
                taken.insert((backup::kind_name(a.reference.kind), a.reference.id.clone()));
            }
        }
        for item in &restore.content.library {
            taken.insert((backup::kind_name(item.kind), item.id.clone()));
        }
        let mut queue = VecDeque::new();
        let mut skipped = 0;
        let mut errors = Vec::new();
        for (index, item) in restore.content.library.iter().enumerate() {
            let choice = choices.get(&index).copied();
            if choice == Some(Choice::Skip) {
                skipped += 1;
                continue;
            }
            let kind = backup::kind_name(item.kind);
            let mut id = None;
            if choice == Some(Choice::Copy) {
                let ids: BTreeSet<AssetId> = taken
                    .iter()
                    .filter(|(k, _)| *k == kind)
                    .map(|(_, id)| id.clone())
                    .collect();
                let Some(copy) = merge::copy_id(&item.id, &ids) else {
                    skipped += 1;
                    continue;
                };
                taken.insert((kind, copy.clone()));
                id = Some(copy);
            }
            let file = folder.path().join(format!("{index}.json"));
            match fs::write(&file, &item.data) {
                Ok(()) => queue.push_back(Import {
                    file,
                    id,
                    replace: choice == Some(Choice::Replace),
                }),
                Err(error) => errors.push(error.to_string()),
            }
        }
        self.backups.applying.folder = Some(folder);
        self.backups.applying.queue = queue;
        self.backups.applying.skipped = skipped;
        for error in errors {
            self.backup_failed(&error);
        }
        self.import_next();
    }

    fn import_next(&mut self) {
        let Some(next) = self.backups.applying.queue.pop_front() else {
            return self.finish_restore();
        };
        let request = Request::ImportAsset {
            file: next.file.to_string_lossy().into_owned(),
            layer: LibraryLayer::User,
            id: next.id,
            replace: next.replace,
        };
        self.send_backup(request, Answer::Imported);
    }

    fn imported(&mut self, result: Result<Response, RpcError>) {
        match result {
            Ok(_) => self.backups.applying.added += 1,
            Err(error) => {
                self.backups.applying.skipped += 1;
                self.connection.state_mut().report(error);
            }
        }
        self.import_next();
    }

    /// Tells what was taken over.
    fn finish_restore(&mut self) {
        let applying = std::mem::take(&mut self.backups.applying);
        self.support.restore = None;
        let mut parts: Vec<String> = applying.done.iter().map(|k| self.texts.get(k)).collect();
        if applying.library {
            parts.push(self.texts.fmt(
                "ui-restore-done-library",
                &[
                    ("added", &applying.added.to_string()),
                    ("skipped", &applying.skipped.to_string()),
                ],
            ));
        }
        let text = if parts.is_empty() {
            self.texts.get("ui-restore-nothing")
        } else {
            self.texts
                .fmt("ui-restore-done", &[("parts", &parts.join(", "))])
        };
        self.toasts.push(Toast::Success, text, None);
    }

    /// Once per frame: the answers of the session to backup and restore.
    pub(super) fn follow_backups(&mut self) {
        while let Ok(answer) = self.backups.rx.try_recv() {
            match answer {
                Answer::Listed(kind, result) => self.listed(kind, result),
                Answer::Exported(result) => self.exported(result),
                Answer::Known(kind, result) => self.known(kind, result),
                Answer::Set(result) => self.settings_set(result),
                Answer::Imported(result) => self.imported(result),
                Answer::KeymapChosen(result) => {
                    if let Err(error) = result {
                        self.connection.state_mut().report(error);
                    }
                }
            }
        }
    }
}

/// Puts the files of the backup into `<config>/workspaces`; files it does not have go.
fn write_workspaces(config: &Path, files: &[(String, String)]) -> std::io::Result<()> {
    let folder = config.join("workspaces");
    // Nothing goes before every new file is known to load.
    for (name, text) in files {
        crate::workspaces::check_file(name, text).map_err(|error| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, format!("{name}: {error}"))
        })?;
    }
    for old in backup::workspace_files(config)? {
        let name = old.file_name().map(|n| n.to_string_lossy().into_owned());
        if !files
            .iter()
            .any(|(wanted, _)| Some(wanted) == name.as_ref())
        {
            fs::remove_file(old)?;
        }
    }
    for (name, text) in files {
        write_atomic(&folder.join(name), text)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspaces_that_cannot_be_read_leave_the_old_ones() {
        let dir = tempfile::tempdir().expect("a folder");
        let folder = dir.path().join("workspaces");
        fs::create_dir_all(&folder).expect("the folder");
        fs::write(folder.join("mine.json"), "old").expect("a file");
        let files = vec![("other.json".to_owned(), "{ not json".to_owned())];
        assert!(write_workspaces(dir.path(), &files).is_err());
        assert_eq!(
            fs::read_to_string(folder.join("mine.json")).expect("kept"),
            "old"
        );
        assert!(!folder.join("other.json").exists());
        let order = vec![("order.json".to_owned(), "[1]".to_owned())];
        assert!(write_workspaces(dir.path(), &order).is_err());
        assert!(folder.join("mine.json").exists());
    }
}
