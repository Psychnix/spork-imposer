// SPDX-License-Identifier: GPL-3.0-or-later

//! The draft of the rule editor (`hotfolder.md` 12.2): the hot folders of the configuration as
//! they are being edited, the findings of their last check, the test of a file and the state of
//! saving.
//!
//! The draft is written back with [`write_hotfolders`], so the parts of the file that the editor
//! did not touch keep their text.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use spork_automation::Finding;
use spork_automation::config::{
    self, Action, Done, Edited, HotfolderConfig, ServiceConfig, write_hotfolders, write_service,
};
use spork_automation::control::{ConfigText, FileTest};

/// How long the editor waits after a change before it checks the draft (12.2: 300 ms).
pub const CHECK_DELAY: Duration = Duration::from_millis(300);

/// The longest name of a hot folder (`[a-z0-9_-]{1,40}`).
const NAME_LENGTH: usize = 40;

/// A folder of a hot folder that the system dialog can choose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    /// `input_dir`.
    Input,
    /// `output_dir`.
    Output,
    /// `error_dir`.
    Error,
    /// The folder of `done = { dir = … }`.
    Done,
    /// The target folder of a `copy` or `move` action.
    ActionTo(ActionList, usize),
    /// `state_dir` of the service.
    State,
}

/// A list of actions of a hot folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionList {
    /// `post_actions`.
    Post,
    /// `on_error`.
    Error,
}

impl ActionList {
    /// The list in a hot folder.
    pub fn of(self, config: &mut HotfolderConfig) -> &mut Vec<Action> {
        match self {
            Self::Post => &mut config.post_actions,
            Self::Error => &mut config.on_error,
        }
    }

    /// The name of the list in the file and in the findings.
    #[must_use]
    pub fn field(self) -> &'static str {
        match self {
            Self::Post => "post_actions",
            Self::Error => "on_error",
        }
    }
}

/// What the rule editor and the hot folder list ask the shell for.
#[derive(Clone, Debug, PartialEq)]
pub enum RulesOp {
    /// Show the saved hot folder of this name in the editor (from the hot folder list).
    Choose(String),
    /// Show the draft entry at this place in the editor (from the editor's own chooser).
    Pick(usize),
    /// Show the page "Dienst" with the `[service]` values.
    ServicePage,
    /// The edited `[service]` values.
    ReplaceService(Box<ServiceConfig>),
    /// A new hot folder with the defaults ("Neu").
    New,
    /// A copy of the saved hot folder of this name ("Duplizieren", from the list).
    Duplicate(String),
    /// Delete this hot folder from the configuration (after the question).
    Delete(String),
    /// The edited fields of the hot folder at this place of the draft.
    Replace(usize, Box<HotfolderConfig>),
    /// Save the draft.
    Save,
    /// Throw the changes away ("Verwerfen", and "Neu laden" after a conflict).
    Discard,
    /// Keep the draft after a conflict ("Entwurf behalten").
    Keep,
    /// The path in the field "Datei testen".
    TestPath(String),
    /// Test the file of that field with the chosen hot folder.
    Test,
    /// Choose the file to test in the system dialog.
    PickTest,
    /// Choose a folder of the chosen hot folder in the system dialog.
    PickDir(Dir),
    /// The edited form of the command line generator.
    Cli(Box<crate::automation::cli::CliForm>),
    /// Add an input file of the command line generator from the system dialog.
    PickCliInput,
    /// Choose the output folder of the command line generator in the system dialog.
    PickCliOutput,
    /// Put the call of the command line generator on the clipboard.
    CopyCli,
}

/// The draft of the rule editor.
#[derive(Clone, Debug)]
pub struct Rules {
    /// The configuration the draft started from; its hash is the `base_hash` of saving.
    pub base: ConfigText,
    /// The hot folders as they are being edited.
    pub entries: Vec<Edited>,
    /// The hot folder shown in the editor.
    pub chosen: Option<usize>,
    /// The `[service]` values as they are being edited.
    pub service: ServiceConfig,
    /// The editor shows the page "Dienst" instead of a hot folder.
    pub service_page: bool,
    /// The findings of the last check, with the text they belong to.
    pub checked: Option<(String, Vec<Finding>)>,
    /// When the draft was changed last and not checked since.
    pub changed_at: Option<Instant>,
    /// A newer configuration that arrived while the draft had changes; "Entwurf behalten"
    /// builds on it.
    pub newer: Option<ConfigText>,
    /// Saving was refused because the file changed in the meantime.
    pub conflict: bool,
    /// The draft is being saved.
    pub saving: bool,
    /// Why the last save failed, other than a conflict.
    pub refused: Option<String>,
    /// The path in the field "Datei testen".
    pub test_path: String,
    /// The answer to the last test of a file, for the hot folder it was asked for.
    pub test: Option<(String, Result<FileTest, String>)>,
}

impl Rules {
    /// The draft of a configuration; `None` if its text cannot be read.
    #[must_use]
    pub fn read(base: ConfigText) -> Option<Self> {
        let parsed = config::parse(&base.toml).ok()?;
        let service = parsed.service;
        let entries = parsed
            .hotfolders
            .into_iter()
            .enumerate()
            .map(|(at, config)| Edited {
                origin: Some(at),
                config,
            })
            .collect();
        Some(Self {
            base,
            entries,
            chosen: None,
            service,
            service_page: false,
            checked: None,
            changed_at: None,
            newer: None,
            conflict: false,
            saving: false,
            refused: None,
            test_path: String::new(),
            test: None,
        })
    }

    /// Takes a configuration that was read again: a draft without changes follows it, one with
    /// changes keeps them and notes that the file moved on. The chosen hot folder stays chosen
    /// by its name.
    pub fn adopt(slot: &mut Option<Self>, base: ConfigText) {
        if let Some(rules) = slot.as_mut()
            && (rules.dirty() || rules.saving)
        {
            rules.newer = (rules.base.hash != base.hash).then_some(base);
            return;
        }
        let chosen = slot
            .as_ref()
            .and_then(|r| r.chosen_name().map(str::to_owned));
        let service_page = slot.as_ref().is_some_and(|r| r.service_page);
        // A file test holds only while the settings it used read the same in the new file.
        let old = slot
            .as_ref()
            .map(|r| r.base.toml.clone())
            .unwrap_or_default();
        let test = slot
            .as_mut()
            .and_then(|r| r.test.take())
            .filter(|(name, _)| same_settings(&old, &base.toml, name));
        let test_path = slot
            .as_mut()
            .map(|r| std::mem::take(&mut r.test_path))
            .unwrap_or_default();
        *slot = Self::read(base);
        if let Some(rules) = slot.as_mut() {
            rules.chosen = chosen.and_then(|name| rules.position(&name));
            rules.service_page = service_page;
            rules.test = test;
            rules.test_path = test_path;
        }
    }

    /// Keeps the draft after a conflict: it is saved over the newer file next time.
    pub fn keep(&mut self, now: Instant) {
        if let Some(newer) = self.newer.take() {
            // Origins are places in the file: find each saved hot folder again by its name in
            // the newer file, which may have moved, added or removed hot folders.
            let old = Self::read(self.base.clone());
            let new = Self::read(newer.clone());
            for entry in &mut self.entries {
                let name = entry
                    .origin
                    .and_then(|o| old.as_ref()?.entries.get(o))
                    .map(|e| e.config.name.clone());
                entry.origin = name.and_then(|n| new.as_ref()?.position(&n));
            }
            let saved = &self.base.toml;
            self.test = self
                .test
                .take()
                .filter(|(name, _)| same_settings(saved, &newer.toml, name));
            self.base = newer;
        }
        self.conflict = false;
        self.changed(now);
    }

    /// Throws the changes away: the draft is the saved configuration again, with the same hot
    /// folder chosen.
    pub fn discard(slot: &mut Option<Self>) {
        let Some(rules) = slot.as_mut() else {
            return;
        };
        let base = rules.newer.take().unwrap_or_else(|| rules.base.clone());
        // Saving and changes no longer hold the draft back.
        rules.saving = false;
        if let Some(saved) = Self::read(rules.base.clone()) {
            rules.entries = saved.entries;
            rules.service = saved.service;
        } else {
            rules.entries.clear();
        }
        rules.changed_at = None;
        Self::adopt(slot, base);
    }

    /// Takes a saved configuration: the draft is the saved text now. With `deleted`, only that
    /// hot folder was saved away and the rest of the draft stays as it was.
    pub fn saved(
        &mut self,
        toml: String,
        hash: String,
        findings: Vec<Finding>,
        deleted: Option<&str>,
    ) {
        let base = ConfigText {
            toml: toml.clone(),
            hash,
            base_dir: self.base.base_dir.clone(),
        };
        self.saving = false;
        self.conflict = false;
        self.refused = None;
        self.newer = None;
        if let Some(name) = deleted {
            // The entry that came from the deleted hot folder, by its place in the file: it may
            // have another name in the draft, and another entry may have taken that name.
            let gone = Self::read(self.base.clone()).and_then(|old| old.position(name));
            if let Some(gone) = gone {
                if let Some(at) = self.entries.iter().position(|e| e.origin == Some(gone)) {
                    self.remove(at);
                }
                for entry in &mut self.entries {
                    entry.origin = match entry.origin {
                        Some(o) if o > gone => Some(o - 1),
                        other => other,
                    };
                }
            }
            self.base = base;
            return;
        }
        let chosen = self.chosen_name().map(str::to_owned);
        let old = self.base.toml.clone();
        if let Some(fresh) = Self::read(base) {
            // A file test answered for the saved hot folder; it holds only while the saved
            // settings it used stay the same.
            let test = self
                .test
                .take()
                .filter(|(name, _)| same_settings(&old, &toml, name));
            let test_path = std::mem::take(&mut self.test_path);
            let service_page = self.service_page;
            *self = fresh;
            self.chosen = chosen.and_then(|name| self.position(&name));
            self.service_page = service_page;
            self.test = test;
            self.test_path = test_path;
            self.checked = Some((toml, findings));
        }
    }

    /// The draft as the text of the file.
    ///
    /// # Errors
    /// The finding of [`write_hotfolders`].
    pub fn text(&self) -> Result<String, Finding> {
        let text = write_hotfolders(&self.base.toml, &self.entries)?;
        write_service(&text, &self.service)
    }

    /// Whether the draft differs from the configuration it started from.
    #[must_use]
    pub fn dirty(&self) -> bool {
        self.entries.len() != self.origins()
            || self
                .entries
                .iter()
                .enumerate()
                .any(|(at, e)| e.origin != Some(at))
            || self.text().map_or(true, |t| t != self.base.toml)
    }

    fn origins(&self) -> usize {
        self.entries.iter().filter(|e| e.origin.is_some()).count()
    }

    /// The name of the chosen hot folder.
    #[must_use]
    pub fn chosen_name(&self) -> Option<&str> {
        self.chosen
            .and_then(|at| self.entries.get(at))
            .map(|e| e.config.name.as_str())
    }

    /// The saved name of the chosen entry: the service knows its hot folders by the
    /// names in the file, also while the draft renames one. `None` for a new entry.
    pub fn chosen_saved_name(&self) -> Option<String> {
        let origin = self.entries.get(self.chosen?)?.origin?;
        let saved = Self::read(self.base.clone())?;
        saved.entries.get(origin).map(|e| e.config.name.clone())
    }

    /// The place of the hot folder with this name.
    #[must_use]
    pub fn position(&self, name: &str) -> Option<usize> {
        self.entries.iter().position(|e| e.config.name == name)
    }

    /// The draft entry that came from the saved hot folder `name`, also when the
    /// draft renamed it or gave its name to another entry.
    pub fn saved_position(&self, name: &str) -> Option<usize> {
        let origin = Self::read(self.base.clone())?.position(name)?;
        self.entries.iter().position(|e| e.origin == Some(origin))
    }

    /// Puts the edited fields of the hot folder at `at` into the draft, if they changed.
    pub fn replace(&mut self, at: usize, config: HotfolderConfig, now: Instant) {
        if self.saving {
            return;
        }
        let Some(entry) = self.entries.get_mut(at) else {
            return;
        };
        if entry.config != config {
            entry.config = config;
            self.changed(now);
        }
    }

    /// Puts the edited `[service]` values into the draft, if they changed.
    pub fn replace_service(&mut self, service: ServiceConfig, now: Instant) {
        if self.saving || self.service == service {
            return;
        }
        self.service = service;
        self.changed(now);
    }

    /// Shows a hot folder of the draft in the editor (`None`: none).
    pub fn choose(&mut self, at: Option<usize>) {
        self.chosen = at.filter(|&at| at < self.entries.len());
        self.service_page = false;
    }

    /// Sets a folder of the chosen hot folder, or of the service.
    pub fn set_dir(&mut self, dir: Dir, path: PathBuf, now: Instant) {
        if dir == Dir::State {
            let mut service = self.service.clone();
            service.state_dir = path;
            self.replace_service(service, now);
            return;
        }
        let Some(config) = self.edit(now) else {
            return;
        };
        match dir {
            Dir::Input => config.input_dir = path,
            Dir::Output => config.output_dir = path,
            Dir::Error => config.error_dir = path,
            Dir::Done => config.done = Done::Dir(path),
            Dir::ActionTo(list, at) => {
                if let Some(Action::Copy { to, .. } | Action::Move { to }) =
                    list.of(config).get_mut(at)
                {
                    *to = path;
                }
            }
            Dir::State => {}
        }
    }

    /// The chosen hot folder, to be edited; a change starts the delay of the check. None while
    /// a save is on its way: its answer becomes the draft, so a change meanwhile would be lost.
    pub fn edit(&mut self, now: Instant) -> Option<&mut HotfolderConfig> {
        if self.saving {
            return None;
        }
        let at = self.chosen?;
        self.changed(now);
        self.entries.get_mut(at).map(|e| &mut e.config)
    }

    /// Notes a change of the draft.
    pub fn changed(&mut self, now: Instant) {
        self.changed_at = Some(now);
        self.conflict = false;
    }

    /// Adds a new hot folder with the defaults of spec 3.2 and chooses it (not while saving).
    pub fn add(&mut self, now: Instant) -> Option<usize> {
        if self.saving {
            return None;
        }
        let name = self.free_name("hotfolder");
        self.entries.push(Edited {
            origin: None,
            config: HotfolderConfig::blank(&name),
        });
        self.changed(now);
        let at = self.entries.len() - 1;
        self.choose(Some(at));
        Some(at)
    }

    /// Adds a copy of the hot folder at `at` under a free name, right below it, and chooses it.
    pub fn duplicate(&mut self, at: usize, now: Instant) -> Option<usize> {
        if self.saving {
            return None;
        }
        let mut config = self.entries.get(at)?.config.clone();
        config.name = self.free_name(&format!("{}-copy", config.name));
        self.entries.insert(
            at + 1,
            Edited {
                origin: None,
                config,
            },
        );
        self.changed(now);
        self.choose(Some(at + 1));
        Some(at + 1)
    }

    /// The text of the configuration without the hot folder at `at`, as it was read: deleting
    /// is saved at once and leaves the rest of the draft alone.
    ///
    /// # Errors
    /// The finding of [`write_hotfolders`].
    pub fn without(&self, name: &str) -> Result<String, Finding> {
        let saved: Vec<Edited> = Self::read(self.base.clone())
            .map(|r| r.entries)
            .unwrap_or_default()
            .into_iter()
            .filter(|e| e.config.name != name)
            .collect();
        write_hotfolders(&self.base.toml, &saved)
    }

    /// Takes a hot folder out of the draft (after it was deleted from the file, or a new one
    /// that was never saved).
    pub fn remove(&mut self, at: usize) {
        if at >= self.entries.len() {
            return;
        }
        self.entries.remove(at);
        self.chosen = match self.chosen {
            Some(c) if c == at => None,
            Some(c) if c > at => Some(c - 1),
            other => other,
        };
    }

    /// The text to check, once the delay after the last change has passed and the text was not
    /// checked yet.
    pub fn due(&mut self, now: Instant) -> Option<String> {
        let changed = self.changed_at?;
        if now.duration_since(changed) < CHECK_DELAY {
            return None;
        }
        self.changed_at = None;
        let text = self.text().ok()?;
        let fresh = self.checked.as_ref().is_some_and(|(t, _)| *t == text);
        (!fresh).then_some(text)
    }

    /// The findings to show: those of the last check if it was of the current draft, else none.
    #[must_use]
    pub fn findings(&self) -> &[Finding] {
        self.checked.as_ref().map_or(&[], |(_, f)| f.as_slice())
    }

    /// The findings of a field of the chosen hot folder: `field` itself and what lies below it
    /// (`params.bleed` below `params`, `post_actions[0]` below `post_actions`).
    pub fn field_findings<'a>(&'a self, field: &'a str) -> impl Iterator<Item = &'a Finding> {
        let name = self.chosen_name();
        self.findings().iter().filter(move |f| {
            name.is_some()
                && f.hotfolder.as_deref() == name
                && f.field.as_deref().is_some_and(|got| {
                    got == field
                        || got
                            .strip_prefix(field)
                            .is_some_and(|rest| rest.starts_with(['.', '[']))
                })
        })
    }

    /// A name that no hot folder of the draft has: `base`, else `base-2`, `base-3` …, at most
    /// [`NAME_LENGTH`] characters long.
    fn free_name(&self, base: &str) -> String {
        let taken = |name: &str| self.entries.iter().any(|e| e.config.name == name);
        let cut = |name: &str, room: usize| name.chars().take(room).collect::<String>();
        let first = cut(base, NAME_LENGTH);
        if !taken(&first) {
            return first;
        }
        (2..)
            .map(|n| {
                let suffix = format!("-{n}");
                format!("{}{suffix}", cut(base, NAME_LENGTH - suffix.len()))
            })
            .find(|name| !taken(name))
            .unwrap_or(first)
    }
}

#[cfg(test)]
#[path = "rules_tests.rs"]
mod tests;

/// Whether the hot folder `name` and the service settings read the same in both files.
fn same_settings(old: &str, new: &str, name: &str) -> bool {
    let (Ok(old), Ok(new)) = (config::parse(old), config::parse(new)) else {
        return false;
    };
    let find = |c: &config::Config| c.hotfolders.iter().find(|h| h.name == name).cloned();
    old.service == new.service && find(&old).is_some() && find(&old) == find(&new)
}
