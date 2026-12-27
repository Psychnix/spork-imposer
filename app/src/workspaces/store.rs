// SPDX-License-Identifier: GPL-3.0-or-later

//! All workspaces of the user (spec `shell.md` 4): the seven standard ones, the ones the user
//! saved, their order, and the files in `<config>/workspaces/`.
//!
//! A change of a layout is written one second after the last change, through a temporary file.
//! A file that cannot be read is ignored and never overwritten before the user changes that
//! workspace.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::dock;
use super::model::{ReadError, Workspace};
use super::{STANDARD, defaults, standard};
use crate::texts::Texts;

/// How long after the last change a layout is written.
pub const SAVE_DELAY: Duration = Duration::from_secs(1);

/// The file with the order and the hidden workspaces.
const ORDER_FILE: &str = "order.json";

/// A workspace as the rows, menus and the palette list it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The id.
    pub id: String,
    /// The title in the language of the interface.
    pub title: String,
}

/// A workspace in the list of the settings page, hidden ones included.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    /// The id.
    pub id: String,
    /// The title in the language of the interface.
    pub title: String,
    /// A standard workspace: it can be hidden but not deleted or renamed.
    pub builtin: bool,
    /// Left out of the row of the workspaces.
    pub hidden: bool,
}

/// A workspace that was deleted, with its place, so "Undo" can bring it back.
#[derive(Clone, Debug)]
pub struct Removed {
    workspace: Workspace,
    at: usize,
    hidden: bool,
}

impl Removed {
    /// The id of the workspace.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.workspace.id
    }
}

/// Something the user should be told about what happened to the files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Note {
    /// Panels that no longer exist were removed from a workspace.
    UnknownPanel(String),
    /// A file could not be read; the standard layout holds.
    Unreadable(String),
    /// A file could not be written.
    SaveFailed(String),
}

#[derive(Default, Serialize, Deserialize)]
struct OrderFile {
    #[serde(default)]
    order: Vec<String>,
    #[serde(default)]
    hidden: Vec<String>,
}

/// Whether `text` can be read as the workspace file `name` of `<config>/workspaces`: a
/// workspace, or the order of the workspaces for `order.json`.
///
/// # Errors
/// What makes the file unreadable.
pub fn check_file(name: &str, text: &str) -> Result<(), String> {
    if name == ORDER_FILE {
        serde_json::from_str::<OrderFile>(text)
            .map(|_| ())
            .map_err(|e| e.to_string())
    } else {
        match Workspace::from_json(text) {
            Ok((workspace, _)) if workspace.id.is_empty() => Err("no id".to_owned()),
            Ok(_) => Ok(()),
            Err(error) => Err(format!("{error:?}")),
        }
    }
}

/// The workspaces and their files.
#[derive(Debug)]
pub struct Workspaces {
    dir: Option<PathBuf>,
    items: Vec<Workspace>,
    order: Vec<String>,
    hidden: Vec<String>,
    /// The fingerprint of every workspace when it was last seen, to find changes.
    seen: BTreeMap<String, u64>,
    /// Workspaces whose layout changed, and when.
    dirty: BTreeMap<String, Instant>,
    notes: Vec<Note>,
}

impl Workspaces {
    /// The standard workspaces only, without a folder: nothing is read or written.
    #[must_use]
    pub fn standard_only() -> Self {
        Self::from_items(None, defaults::all(), OrderFile::default(), Vec::new())
    }

    /// The workspaces in `dir` (`<config>/workspaces`): the standard ones, with the changes of
    /// the user from their files, and the workspaces of the user.
    #[must_use]
    pub fn load(dir: &Path) -> Self {
        let mut notes = Vec::new();
        let mut items = defaults::all();
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .map(|e| e.path())
                    .filter(|p| {
                        p.extension().is_some_and(|e| e == "json")
                            && p.file_name().is_some_and(|n| n != ORDER_FILE)
                    })
                    .collect()
            })
            .unwrap_or_default();
        files.sort();
        for path in files {
            let name = path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let read = std::fs::read_to_string(&path)
                .map_err(|e| ReadError::Unreadable(e.to_string()))
                .and_then(|text| Workspace::from_json(&text));
            match read {
                Ok((mut workspace, findings)) => {
                    for panel in findings.unknown {
                        notes.push(Note::UnknownPanel(panel));
                    }
                    if let Some(slot) = items.iter_mut().find(|w| w.id == workspace.id) {
                        // A standard workspace keeps its compiled main panel and the layout to
                        // go back to; the file holds the user's change.
                        if slot.builtin {
                            workspace.builtin = true;
                            workspace.name = None;
                            workspace.main = slot.main;
                            workspace.default_dock = slot.default_dock.clone();
                            super::model::normalize(&mut workspace.dock, workspace.main);
                        }
                        *slot = workspace;
                    } else if !workspace.id.is_empty() {
                        workspace.builtin = false;
                        items.push(workspace);
                    }
                }
                Err(error) => {
                    tracing::warn!("workspace {name}: {error:?}");
                    notes.push(Note::Unreadable(name));
                }
            }
        }
        let order = std::fs::read_to_string(dir.join(ORDER_FILE))
            .ok()
            .and_then(|text| serde_json::from_str::<OrderFile>(&text).ok())
            .unwrap_or_default();
        Self::from_items(Some(dir.to_owned()), items, order, notes)
    }

    fn from_items(
        dir: Option<PathBuf>,
        items: Vec<Workspace>,
        order: OrderFile,
        notes: Vec<Note>,
    ) -> Self {
        let seen = items
            .iter()
            .map(|w| (w.id.clone(), w.fingerprint()))
            .collect();
        Self {
            dir,
            items,
            order: order.order,
            hidden: order.hidden,
            seen,
            dirty: BTreeMap::new(),
            notes,
        }
    }

    /// The visible workspaces in the order of the user: first the ones in `order.json` that
    /// exist, then the others in the order of loading.
    #[must_use]
    pub fn entries(&self, texts: &Texts) -> Vec<Entry> {
        let mut ids: Vec<&str> = Vec::new();
        for id in &self.order {
            if self.contains(id) && !ids.contains(&id.as_str()) {
                ids.push(id);
            }
        }
        for workspace in &self.items {
            if !ids.contains(&workspace.id.as_str()) {
                ids.push(&workspace.id);
            }
        }
        ids.into_iter()
            .filter(|id| !self.hidden.iter().any(|h| h == id))
            .filter_map(|id| {
                let workspace = self.get(id)?;
                Some(Entry {
                    id: workspace.id.clone(),
                    title: self.title_of(workspace, texts),
                })
            })
            .collect()
    }

    /// The title of a workspace: the name the user gave it, or the text of a standard one.
    #[must_use]
    pub fn title_of(&self, workspace: &Workspace, texts: &Texts) -> String {
        match (&workspace.name, standard(&workspace.id)) {
            (Some(name), _) => name.clone(),
            (None, Some(standard)) => texts.get(standard.title),
            (None, None) => workspace.id.clone(),
        }
    }

    /// The workspace with this id.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Workspace> {
        self.items.iter().find(|w| w.id == id)
    }

    /// The workspace with this id, for changing its layout.
    pub fn get_mut(&mut self, id: &str) -> Option<&mut Workspace> {
        self.items.iter_mut().find(|w| w.id == id)
    }

    /// Whether a workspace has this id.
    #[must_use]
    pub fn contains(&self, id: &str) -> bool {
        self.get(id).is_some()
    }

    /// The things to tell the user, once.
    pub fn take_notes(&mut self) -> Vec<Note> {
        std::mem::take(&mut self.notes)
    }

    /// Looks for layouts that changed since the last look and starts their one second. Call it
    /// once a frame.
    pub fn track(&mut self, now: Instant) {
        for workspace in &self.items {
            let print = workspace.fingerprint();
            let before = self.seen.insert(workspace.id.clone(), print);
            if before != Some(print) {
                self.dirty.insert(workspace.id.clone(), now);
            }
        }
    }

    /// The dock fitted the layout of a workspace to the size of the window (`from` and `to` are
    /// its fingerprints before and after): that is no change of the user, so it is not saved.
    /// When anything else changed the layout since the last look, the fitted layout is saved
    /// with it.
    pub fn accept(&mut self, id: &str, from: u64, to: u64) {
        if let Some(seen) = self.seen.get_mut(id)
            && *seen == from
        {
            *seen = to;
        }
    }

    /// Writes the layouts whose second is over. Returns how long until the next one is due, so
    /// the shell can ask for a frame then.
    pub fn flush(&mut self, now: Instant) -> Option<Duration> {
        let due: Vec<String> = self
            .dirty
            .iter()
            .filter(|(_, at)| now.saturating_duration_since(**at) >= SAVE_DELAY)
            .map(|(id, _)| id.clone())
            .collect();
        for id in due {
            self.dirty.remove(&id);
            self.write(&id);
        }
        self.dirty
            .values()
            .map(|at| SAVE_DELAY.saturating_sub(now.saturating_duration_since(*at)))
            .min()
    }

    /// Writes everything that is still waiting (when the program ends).
    pub fn flush_all(&mut self) {
        let ids: Vec<String> = std::mem::take(&mut self.dirty).into_keys().collect();
        for id in ids {
            self.write(&id);
        }
    }

    fn path(&self, id: &str) -> Option<PathBuf> {
        is_file_id(id)
            .then(|| self.dir.as_ref().map(|d| d.join(format!("{id}.json"))))
            .flatten()
    }

    fn write(&mut self, id: &str) {
        let (Some(path), Some(workspace)) = (self.path(id), self.get(id)) else {
            return;
        };
        let text = workspace.to_json();
        if let Err(error) = write_atomic(&path, &text) {
            tracing::warn!("workspace {id}: {error}");
            self.notes.push(Note::SaveFailed(id.to_owned()));
        }
    }

    /// A name for a copy of the workspace `from`: "<name> 2", then 3 and so on.
    #[must_use]
    pub fn suggest_name(&self, from: &str, texts: &Texts) -> String {
        let base = self
            .get(from)
            .map_or_else(|| from.to_owned(), |w| self.title_of(w, texts));
        let titles: Vec<String> = self.entries(texts).into_iter().map(|e| e.title).collect();
        (2..)
            .map(|n| format!("{base} {n}"))
            .find(|name| !titles.contains(name))
            .unwrap_or(base)
    }

    /// Saves the layout of `from` as a workspace of its own named `name`, with a new id. The
    /// layout becomes its layout to go back to. Returns the new id.
    pub fn save_as(&mut self, from: &str, name: &str) -> Option<String> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let source = self.get(from)?;
        let id = format!("user-{}", uuid::Uuid::now_v7());
        let copy = Workspace {
            id: id.clone(),
            name: Some(name.to_owned()),
            builtin: false,
            main: source.main,
            dock: source.dock.clone(),
            // A panel that is in a window now is part of the layout to go back to, or "Reset"
            // would close it for good.
            default_dock: dock::with_windows_docked(source),
            windows: source.windows.clone(),
            tool_options: source.tool_options,
        };
        self.seen.insert(id.clone(), copy.fingerprint());
        self.items.push(copy);
        // The copy is the last of the workspaces, so it is the last of the list.
        self.order = self.visible_ids();
        self.write(&id);
        self.write_order();
        Some(id)
    }

    /// Puts a workspace back to its layout to go back to. The popouts close; the file of a
    /// standard workspace is deleted.
    pub fn reset(&mut self, id: &str) {
        let Some(workspace) = self.get_mut(id) else {
            return;
        };
        workspace.dock = workspace.default_dock.clone();
        workspace.windows.clear();
        workspace.tool_options = true;
        let (builtin, print) = (workspace.builtin, workspace.fingerprint());
        self.seen.insert(id.to_owned(), print);
        if builtin {
            self.dirty.remove(id);
            if let Some(path) = self.path(id) {
                match std::fs::remove_file(&path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => {
                        tracing::warn!("workspace {id}: {e}");
                        self.notes.push(Note::SaveFailed(id.to_owned()));
                    }
                }
            }
        } else {
            self.write(id);
            self.dirty.remove(id);
        }
    }

    fn visible_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = Vec::new();
        for id in &self.order {
            if self.contains(id) && !ids.contains(id) {
                ids.push(id.clone());
            }
        }
        for workspace in &self.items {
            if !ids.contains(&workspace.id) {
                ids.push(workspace.id.clone());
            }
        }
        ids
    }

    /// Sets the order and the hidden workspaces and writes `order.json`.
    pub fn set_order(&mut self, order: Vec<String>, hidden: Vec<String>) {
        self.order = order;
        self.hidden = hidden;
        self.write_order();
    }

    fn write_order(&mut self) {
        let Some(dir) = self.dir.clone() else {
            return;
        };
        let file = OrderFile {
            order: self.order.clone(),
            hidden: self.hidden.clone(),
        };
        let mut text = serde_json::to_string_pretty(&file).expect("plain data");
        text.push('\n');
        if let Err(error) = write_atomic(&dir.join(ORDER_FILE), &text) {
            tracing::warn!("{ORDER_FILE}: {error}");
            self.notes.push(Note::SaveFailed(ORDER_FILE.to_owned()));
        }
    }

    /// All workspaces in the order of the user, the hidden ones too.
    #[must_use]
    pub fn listed(&self, texts: &Texts) -> Vec<Listed> {
        self.visible_ids()
            .into_iter()
            .filter_map(|id| {
                let workspace = self.get(&id)?;
                Some(Listed {
                    title: self.title_of(workspace, texts),
                    builtin: workspace.builtin,
                    hidden: self.hidden.contains(&id),
                    id,
                })
            })
            .collect()
    }

    /// Gives a workspace of the user another name. A standard workspace keeps the name of its
    /// text. Returns whether the name was changed.
    pub fn rename(&mut self, id: &str, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() {
            return false;
        }
        match self.get_mut(id) {
            Some(workspace) if !workspace.builtin => workspace.name = Some(name.to_owned()),
            _ => return false,
        }
        self.write(id);
        true
    }

    /// Saves a copy of a workspace under its name and a number, right behind it. Returns the id
    /// of the copy.
    pub fn duplicate(&mut self, id: &str, texts: &Texts) -> Option<String> {
        let name = self.suggest_name(id, texts);
        let copy = self.save_as(id, &name)?;
        let mut order = self.visible_ids();
        order.retain(|i| *i != copy);
        let at = order
            .iter()
            .position(|i| i == id)
            .map_or(order.len(), |p| p + 1);
        order.insert(at, copy.clone());
        self.order = order;
        self.write_order();
        Some(copy)
    }

    /// Deletes a workspace of the user and its file. A standard workspace cannot be deleted.
    pub fn delete(&mut self, id: &str) -> Option<Removed> {
        let index = self.items.iter().position(|w| w.id == id)?;
        if self.items[index].builtin {
            return None;
        }
        let mut order = self.visible_ids();
        let at = order.iter().position(|i| i == id).unwrap_or(order.len());
        order.retain(|i| i != id);
        let workspace = self.items.remove(index);
        let hidden = self.hidden.contains(&workspace.id);
        self.order = order;
        self.hidden.retain(|h| h != id);
        self.seen.remove(id);
        self.dirty.remove(id);
        if let Some(path) = self.path(id) {
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    tracing::warn!("workspace {id}: {e}");
                    self.notes.push(Note::SaveFailed(id.to_owned()));
                }
            }
        }
        self.write_order();
        Some(Removed {
            workspace,
            at,
            hidden,
        })
    }

    /// Brings a deleted workspace back to its place.
    pub fn restore(&mut self, removed: Removed) {
        let Removed {
            workspace,
            at,
            hidden,
        } = removed;
        let id = workspace.id.clone();
        if self.contains(&id) {
            return;
        }
        self.seen.insert(id.clone(), workspace.fingerprint());
        self.items.push(workspace);
        let mut order = self.visible_ids();
        order.retain(|i| *i != id);
        order.insert(at.min(order.len()), id.clone());
        self.order = order;
        if hidden {
            self.hidden.push(id.clone());
        }
        self.write(&id);
        self.write_order();
    }

    /// Leaves a standard workspace out of the row of the workspaces, or puts it back. The start
    /// workspace stays: it is what a program without a job shows. Returns whether it changed.
    pub fn set_hidden(&mut self, id: &str, hidden: bool) -> bool {
        let allowed = self.get(id).is_some_and(|w| w.builtin) && id != super::START;
        if !allowed || self.hidden.iter().any(|h| h == id) == hidden {
            return false;
        }
        if hidden {
            self.hidden.push(id.to_owned());
        } else {
            self.hidden.retain(|h| h != id);
        }
        self.order = self.visible_ids();
        self.write_order();
        true
    }

    /// Moves a workspace by `by` places in the list, up when negative.
    pub fn move_by(&mut self, id: &str, by: isize) {
        let mut order = self.visible_ids();
        let Some(from) = order.iter().position(|i| i == id) else {
            return;
        };
        let to = from
            .saturating_add_signed(by)
            .min(order.len().saturating_sub(1));
        if to == from {
            return;
        }
        let moved = order.remove(from);
        order.insert(to, moved);
        self.order = order;
        self.write_order();
    }

    /// The file of a workspace, as it is kept (`shell.md` 4.1).
    #[must_use]
    pub fn export(&self, id: &str) -> Option<String> {
        self.get(id).map(Workspace::to_json)
    }

    /// Adds the workspace in `text` as a workspace of the user. When its id is taken, it gets a
    /// new one and its name gets `suffix` (`shell.md` 4.3). Panels that do not exist are removed.
    /// Returns the id of the new workspace.
    ///
    /// # Errors
    /// If the text is no workspace of this version.
    pub fn import(&mut self, text: &str, suffix: &str, texts: &Texts) -> Result<String, ReadError> {
        let (mut workspace, findings) = Workspace::from_json(text)?;
        for panel in findings.unknown {
            self.notes.push(Note::UnknownPanel(panel));
        }
        // An id that cannot be a file name would be kept now and lost at the next start.
        if !is_file_id(&workspace.id) || self.contains(&workspace.id) {
            let title = self.title_of(&workspace, texts);
            workspace.name = Some(format!("{title} {suffix}"));
            workspace.id = format!("user-{}", uuid::Uuid::now_v7());
        } else if workspace.name.as_deref().is_none_or(str::is_empty) {
            workspace.name = Some(self.title_of(&workspace, texts));
        }
        workspace.builtin = false;
        let id = workspace.id.clone();
        self.seen.insert(id.clone(), workspace.fingerprint());
        self.items.push(workspace);
        let mut order = self.visible_ids();
        order.retain(|i| *i != id);
        order.push(id.clone());
        self.order = order;
        self.write(&id);
        self.write_order();
        Ok(id)
    }

    /// The ids of the standard workspaces, for the tests.
    #[must_use]
    pub fn standard_ids() -> Vec<&'static str> {
        STANDARD.iter().map(|w| w.id).collect()
    }
}

/// Whether the id can be the name of the file of a workspace. It becomes a file name, so only the
/// characters of the ids we make are allowed, and it must not be the file of the order.
fn is_file_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && format!("{id}.json") != ORDER_FILE
}

pub(crate) fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panels::PanelId;
    use spork_i18n::Lang;

    fn texts() -> Texts {
        Texts::new(Lang::En)
    }

    fn start() -> Instant {
        Instant::now()
    }

    #[test]
    fn without_files_the_seven_standard_workspaces_hold() {
        let workspaces = Workspaces::standard_only();
        let entries = workspaces.entries(&texts());
        let ids: Vec<_> = entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, Workspaces::standard_ids());
        assert_eq!(entries[2].title, "Impose");
    }

    #[test]
    fn a_change_is_written_one_second_after_the_last_change() {
        let dir = tempfile::tempdir().unwrap();
        let mut workspaces = Workspaces::load(dir.path());
        let t0 = start();
        workspaces.track(t0);
        assert_eq!(workspaces.flush(t0), None, "nothing changed yet");
        workspaces
            .get_mut("impose")
            .unwrap()
            .dock
            .retain_tabs(|p| *p != PanelId::Tasks);
        workspaces.track(t0);
        let wait = workspaces.flush(t0 + Duration::from_millis(300)).unwrap();
        assert!(
            wait <= Duration::from_millis(700) && wait > Duration::ZERO,
            "{wait:?}"
        );
        assert!(!dir.path().join("impose.json").exists());
        // A second change restarts the second.
        workspaces
            .get_mut("impose")
            .unwrap()
            .dock
            .retain_tabs(|p| *p != PanelId::History);
        workspaces.track(t0 + Duration::from_millis(900));
        assert!(workspaces.flush(t0 + Duration::from_millis(1100)).is_some());
        assert!(!dir.path().join("impose.json").exists());
        assert_eq!(workspaces.flush(t0 + Duration::from_millis(2000)), None);
        assert!(dir.path().join("impose.json").exists());
        assert!(!dir.path().join("impose.json.tmp").exists());
    }

    #[test]
    fn the_layout_comes_back_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut workspaces = Workspaces::load(dir.path());
        workspaces
            .get_mut("impose")
            .unwrap()
            .dock
            .retain_tabs(|p| *p != PanelId::Structure);
        workspaces.track(start());
        workspaces.flush_all();
        let again = Workspaces::load(dir.path());
        let open = again.get("impose").unwrap().open_panels();
        assert!(!open.contains(&PanelId::Structure));
        assert!(open.contains(&PanelId::Pages));
        // The layout to go back to is still the compiled one.
        let mut back = again;
        back.reset("impose");
        assert!(
            back.get("impose")
                .unwrap()
                .open_panels()
                .contains(&PanelId::Structure)
        );
        assert!(
            !dir.path().join("impose.json").exists(),
            "the file of a standard workspace goes"
        );
    }

    #[test]
    fn a_file_that_cannot_be_read_is_ignored_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("marks.json"), "{ not a workspace").unwrap();
        let mut workspaces = Workspaces::load(dir.path());
        assert_eq!(
            workspaces.take_notes(),
            vec![Note::Unreadable("marks.json".to_owned())]
        );
        assert!(
            workspaces
                .get("marks")
                .unwrap()
                .open_panels()
                .contains(&PanelId::Marks)
        );
        workspaces.track(start());
        workspaces.flush_all();
        assert_eq!(
            std::fs::read_to_string(dir.path().join("marks.json")).unwrap(),
            "{ not a workspace",
            "nothing changed, so nothing is written over it"
        );
    }

    #[test]
    fn an_unknown_panel_is_removed_and_reported() {
        let dir = tempfile::tempdir().unwrap();
        let mut original = Workspaces::load(dir.path());
        original
            .get_mut("pages")
            .unwrap()
            .dock
            .retain_tabs(|p| *p != PanelId::Issues);
        original.track(start());
        original.flush_all();
        let path = dir.path().join("pages.json");
        let text = std::fs::read_to_string(&path)
            .unwrap()
            .replace("\"sources\"", "\"old_panel\"");
        std::fs::write(&path, text).unwrap();
        let mut again = Workspaces::load(dir.path());
        assert_eq!(
            again.take_notes(),
            vec![Note::UnknownPanel("old_panel".to_owned())]
        );
        assert!(
            !again
                .get("pages")
                .unwrap()
                .open_panels()
                .contains(&PanelId::Sources)
        );
    }

    #[test]
    fn save_as_makes_a_workspace_of_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let mut workspaces = Workspaces::load(dir.path());
        let texts = texts();
        assert_eq!(workspaces.suggest_name("impose", &texts), "Impose 2");
        let id = workspaces.save_as("impose", "My layout").unwrap();
        assert!(id.starts_with("user-"));
        let entries = workspaces.entries(&texts);
        assert_eq!(entries.last().unwrap().title, "My layout");
        assert_eq!(workspaces.suggest_name("impose", &texts), "Impose 2");
        assert!(dir.path().join(format!("{id}.json")).exists());
        assert!(dir.path().join("order.json").exists());
        // It survives a restart, with its layout to go back to.
        let again = Workspaces::load(dir.path());
        let copy = again.get(&id).unwrap();
        assert!(!copy.builtin);
        assert_eq!(copy.name.as_deref(), Some("My layout"));
        assert_eq!(
            copy.fingerprint(),
            workspaces.get(&id).unwrap().fingerprint()
        );
        assert_eq!(again.entries(&texts).last().unwrap().id, id);
        assert_eq!(workspaces.save_as("impose", "   "), None);
        assert_eq!(workspaces.save_as("nope", "x"), None);
    }

    #[test]
    fn reset_of_a_workspace_of_the_user_goes_back_to_the_saved_layout() {
        let dir = tempfile::tempdir().unwrap();
        let mut workspaces = Workspaces::load(dir.path());
        let id = workspaces.save_as("impose", "Mine").unwrap();
        workspaces
            .get_mut(&id)
            .unwrap()
            .dock
            .retain_tabs(|p| *p != PanelId::Inspector);
        workspaces.reset(&id);
        let open = workspaces.get(&id).unwrap().open_panels();
        assert!(open.contains(&PanelId::Inspector));
        assert!(dir.path().join(format!("{id}.json")).exists());
    }

    #[test]
    fn a_panel_in_a_window_when_the_workspace_is_saved_survives_a_reset() {
        let dir = tempfile::tempdir().unwrap();
        let mut workspaces = Workspaces::load(dir.path());
        dock::apply(
            workspaces.get_mut("impose").unwrap(),
            dock::Action::Popout(PanelId::Tasks),
        );
        let id = workspaces.save_as("impose", "Mine").unwrap();
        let copy = workspaces.get(&id).unwrap();
        // The copy still shows the panel in its window, and goes back to it as a tab.
        assert_eq!(copy.windows.len(), 1);
        assert!(
            copy.default_dock
                .main_surface()
                .find_tab(&PanelId::Tasks)
                .is_some()
        );
        workspaces.reset(&id);
        let copy = workspaces.get(&id).unwrap();
        assert!(copy.windows.is_empty());
        assert!(copy.open_panels().contains(&PanelId::Tasks));
        assert!(copy.dock.main_surface().find_tab(&PanelId::Tasks).is_some());
        // What was written is the whole layout too.
        let again = Workspaces::load(dir.path());
        assert!(
            again
                .get(&id)
                .unwrap()
                .open_panels()
                .contains(&PanelId::Tasks)
        );
    }

    #[test]
    fn order_and_hidden_workspaces_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let mut workspaces = Workspaces::load(dir.path());
        let mut order = Workspaces::standard_ids()
            .iter()
            .map(|s| (*s).to_owned())
            .collect::<Vec<_>>();
        order.reverse();
        workspaces.set_order(order, vec!["start".to_owned()]);
        let again = Workspaces::load(dir.path());
        let ids: Vec<_> = again.entries(&texts()).into_iter().map(|e| e.id).collect();
        assert_eq!(ids.first().map(String::as_str), Some("automation"));
        assert!(!ids.contains(&"start".to_owned()));
        assert_eq!(ids.len(), 6);
    }

    fn titles(workspaces: &Workspaces) -> Vec<String> {
        workspaces
            .listed(&texts())
            .into_iter()
            .map(|l| l.title)
            .collect()
    }

    #[test]
    fn the_list_has_every_workspace_in_order_with_the_hidden_ones() {
        let mut workspaces = Workspaces::standard_only();
        assert!(workspaces.set_hidden("marks", true));
        let list = workspaces.listed(&texts());
        assert_eq!(list.len(), 7);
        let marks = list.iter().find(|l| l.id == "marks").unwrap();
        assert!(marks.hidden && marks.builtin);
        // The row of the workspaces leaves it out.
        assert_eq!(workspaces.entries(&texts()).len(), 6);
    }

    #[test]
    fn only_standard_workspaces_except_the_start_one_can_be_hidden() {
        let mut workspaces = Workspaces::standard_only();
        assert!(!workspaces.set_hidden("start", true));
        assert!(!workspaces.set_hidden("nothing", true));
        assert!(workspaces.set_hidden("marks", true));
        assert!(
            !workspaces.set_hidden("marks", true),
            "nothing changes twice"
        );
        let own = workspaces.save_as("impose", "Mine").unwrap();
        assert!(
            !workspaces.set_hidden(&own, true),
            "own ones are deleted instead"
        );
        assert!(workspaces.set_hidden("marks", false));
        assert!(workspaces.entries(&texts()).iter().any(|e| e.id == "marks"));
    }

    #[test]
    fn a_workspace_of_the_user_is_renamed_and_a_standard_one_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let mut workspaces = Workspaces::load(dir.path());
        let id = workspaces.save_as("impose", "Mine").unwrap();
        assert!(workspaces.rename(&id, "  Yours  "));
        assert_eq!(
            titles(&workspaces).last().map(String::as_str),
            Some("Yours")
        );
        assert!(!workspaces.rename(&id, "   "), "an empty name is refused");
        assert!(!workspaces.rename("impose", "Other"));
        assert_eq!(titles(&workspaces)[2], "Impose");
        // The name is in the file.
        let again = Workspaces::load(dir.path());
        assert_eq!(titles(&again).last().map(String::as_str), Some("Yours"));
    }

    #[test]
    fn a_copy_comes_right_behind_the_workspace_and_has_a_number() {
        let mut workspaces = Workspaces::standard_only();
        let copy = workspaces.duplicate("impose", &texts()).unwrap();
        let ids: Vec<_> = workspaces
            .listed(&texts())
            .into_iter()
            .map(|l| l.id)
            .collect();
        let at = ids.iter().position(|i| i == "impose").unwrap();
        assert_eq!(ids[at + 1], copy);
        assert_eq!(titles(&workspaces)[at + 1], "Impose 2");
        assert!(!workspaces.get(&copy).unwrap().builtin);
        let second = workspaces.duplicate("impose", &texts()).unwrap();
        assert_eq!(titles(&workspaces)[at + 1], "Impose 3");
        assert_ne!(copy, second);
    }

    #[test]
    fn a_deleted_workspace_goes_with_its_file_and_comes_back_in_its_place() {
        let dir = tempfile::tempdir().unwrap();
        let mut workspaces = Workspaces::load(dir.path());
        let first = workspaces.save_as("impose", "First").unwrap();
        let second = workspaces.save_as("impose", "Second").unwrap();
        assert!(dir.path().join(format!("{first}.json")).exists());
        assert!(
            workspaces.delete("impose").is_none(),
            "a standard one stays"
        );
        assert!(workspaces.delete("nothing").is_none());
        let before = titles(&workspaces);
        let removed = workspaces.delete(&first).unwrap();
        assert_eq!(removed.id(), first);
        assert!(!workspaces.contains(&first));
        assert!(!dir.path().join(format!("{first}.json")).exists());
        assert_eq!(
            titles(&workspaces).last().map(String::as_str),
            Some("Second")
        );
        // "Undo": the same place, the file is back, the second one is behind it again.
        workspaces.restore(removed);
        assert_eq!(titles(&workspaces), before);
        assert!(dir.path().join(format!("{first}.json")).exists());
        let again = Workspaces::load(dir.path());
        assert!(again.contains(&first) && again.contains(&second));
    }

    #[test]
    fn a_workspace_moves_up_and_down_and_stops_at_the_ends() {
        let dir = tempfile::tempdir().unwrap();
        let mut workspaces = Workspaces::load(dir.path());
        let ids = |w: &Workspaces| -> Vec<String> {
            w.listed(&texts()).into_iter().map(|l| l.id).collect()
        };
        let before = ids(&workspaces);
        workspaces.move_by("pages", 1);
        let after = ids(&workspaces);
        assert_eq!(after[1], before[2]);
        assert_eq!(after[2], "pages");
        workspaces.move_by("start", -1);
        assert_eq!(ids(&workspaces), after, "the first one stays first");
        workspaces.move_by("automation", 1);
        assert_eq!(ids(&workspaces), after, "the last one stays last");
        // It is kept.
        assert_eq!(ids(&Workspaces::load(dir.path())), after);
    }

    #[test]
    fn an_exported_workspace_is_imported_as_a_new_one_with_the_suffix() {
        let dir = tempfile::tempdir().unwrap();
        let mut workspaces = Workspaces::load(dir.path());
        let id = workspaces.save_as("impose", "Mine").unwrap();
        workspaces
            .get_mut(&id)
            .unwrap()
            .dock
            .retain_tabs(|p| *p != PanelId::Tasks);
        let text = workspaces.export(&id).unwrap();
        assert!(workspaces.export("nothing").is_none());
        // Into the same configuration: the id is taken.
        let copy = workspaces.import(&text, "(imported)", &texts()).unwrap();
        assert_ne!(copy, id);
        assert_eq!(
            titles(&workspaces).last().map(String::as_str),
            Some("Mine (imported)")
        );
        assert_eq!(
            workspaces.get(&copy).unwrap().open_panels(),
            workspaces.get(&id).unwrap().open_panels()
        );
        // Into a fresh one: the id stays and so does the name.
        let mut fresh = Workspaces::standard_only();
        let same = fresh.import(&text, "(imported)", &texts()).unwrap();
        assert_eq!(same, id);
        assert_eq!(titles(&fresh).last().map(String::as_str), Some("Mine"));
        // A standard workspace arrives as one of the user.
        let standard = workspaces.export("marks").unwrap();
        let from_standard = fresh.import(&standard, "(imported)", &texts()).unwrap();
        assert!(!fresh.get(&from_standard).unwrap().builtin);
        assert_eq!(
            titles(&fresh).last().map(String::as_str),
            Some("Marks (imported)")
        );
    }

    #[test]
    fn a_text_that_is_no_workspace_is_refused_and_unknown_panels_are_named() {
        let mut workspaces = Workspaces::standard_only();
        assert!(workspaces.import("{ no", "(imported)", &texts()).is_err());
        assert_eq!(workspaces.listed(&texts()).len(), 7);
        let id = workspaces.save_as("impose", "Mine").unwrap();
        let text = workspaces
            .export(&id)
            .unwrap()
            .replace("\"tasks\"", "\"gone\"");
        workspaces.import(&text, "(imported)", &texts()).unwrap();
        assert_eq!(
            workspaces.take_notes(),
            vec![Note::UnknownPanel("gone".to_owned())]
        );
    }

    #[test]
    fn an_id_never_leaves_the_folder() {
        let workspaces = Workspaces::load(tempfile::tempdir().unwrap().path());
        assert!(workspaces.path("../x").is_none());
        assert!(workspaces.path("a/b").is_none());
        assert!(workspaces.path("").is_none());
        assert!(workspaces.path("user-0192").is_some());
        assert!(workspaces.path("order").is_none(), "that is the order file");
    }

    #[test]
    fn an_imported_id_that_cannot_be_a_file_name_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let mut workspaces = Workspaces::load(dir.path());
        let id = workspaces.save_as("impose", "Mine").unwrap();
        let text = workspaces.export(&id).unwrap();
        let mut kept = Vec::new();
        for bad in ["order", "my workspace", "a/b", "dü"] {
            let text = text.replace(&format!("\"{id}\""), &format!("\"{bad}\""));
            assert!(text.contains(bad), "the id was set to {bad}");
            let copy = workspaces.import(&text, "(imported)", &texts()).unwrap();
            assert!(copy.starts_with("user-"), "{bad} -> {copy}");
            kept.push(copy);
        }
        // All of them are there after a restart, and the order file is still the order.
        let again = Workspaces::load(dir.path());
        for copy in &kept {
            assert!(again.get(copy).is_some(), "{copy} was lost");
        }
        assert_eq!(again.visible_ids(), workspaces.visible_ids());
    }
}
