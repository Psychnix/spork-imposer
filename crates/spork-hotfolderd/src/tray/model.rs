// SPDX-License-Identifier: GPL-3.0-or-later

//! What the notification area shows, worked out from the status of the service (spec 11.2):
//! the look of the symbol, its tooltip, the menu and the errors that are new since the last
//! status. Nothing here touches the system, so it is tested on its own.

use std::collections::BTreeMap;

use spork_automation::control::{HotfolderInfo, Status};
use spork_automation::runtime::FolderState;
use spork_i18n::{I18n, Lang};

/// The four looks of the symbol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Look {
    /// Connected, nothing to do, no new error.
    Ready,
    /// Jobs wait or run.
    Working,
    /// An input folder cannot be read, or a job failed since the menu was last opened.
    Error,
    /// No service answers.
    Offline,
}

impl Look {
    /// All looks, in the order of [`Look`].
    pub const ALL: [Look; 4] = [Look::Ready, Look::Working, Look::Error, Look::Offline];

    fn text_id(self) -> &'static str {
        match self {
            Look::Ready => "tray-look-ready",
            Look::Working => "tray-look-working",
            Look::Error => "tray-look-error",
            Look::Offline => "tray-look-offline",
        }
    }
}

/// A hotfolder with jobs that failed since the status before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewError {
    /// Name of the hotfolder.
    pub hotfolder: String,
    /// How many more failed.
    pub count: usize,
}

/// Remembers the error counts of the last status, and whether an error is still unseen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Watch {
    errors: Option<BTreeMap<String, usize>>,
    unseen: bool,
}

impl Watch {
    /// Takes a new status (`None`: no service answers) and returns the hotfolders with errors
    /// that are new since the status before. The first status after a connection only sets
    /// the counts: errors from before are not news.
    pub fn update(&mut self, status: Option<&Status>) -> Vec<NewError> {
        let Some(status) = status else {
            self.errors = None;
            return Vec::new();
        };
        let now: BTreeMap<String, usize> = status
            .hotfolders
            .iter()
            .map(|f| (f.name.clone(), f.errors_24h))
            .collect();
        let new: Vec<NewError> = match &self.errors {
            None => Vec::new(),
            Some(before) => now
                .iter()
                .filter_map(|(name, &count)| {
                    // A hotfolder that is new in the configuration starts at its count.
                    let was = before.get(name).copied().unwrap_or(count);
                    (count > was).then(|| NewError {
                        hotfolder: name.clone(),
                        count: count - was,
                    })
                })
                .collect(),
        };
        if !new.is_empty() {
            self.unseen = true;
        }
        self.errors = Some(now);
        new
    }

    /// The person has looked: the symbol no longer shows the errors of the past.
    pub fn seen(&mut self) {
        self.unseen = false;
    }

    /// Whether an error came after the person last looked.
    #[must_use]
    pub fn unseen(&self) -> bool {
        self.unseen
    }
}

/// The look for a status.
#[must_use]
pub fn look(status: Option<&Status>, watch: &Watch) -> Look {
    let Some(status) = status else {
        return Look::Offline;
    };
    let active = || status.hotfolders.iter().filter(|f| f.enabled);
    if watch.unseen() || active().any(|f| f.state == FolderState::Error) {
        Look::Error
    } else if active().any(|f| f.running > 0 || f.waiting > 0) {
        Look::Working
    } else {
        Look::Ready
    }
}

/// What "Alle anhalten" / "Alle fortsetzen" does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggle {
    /// Every enabled hotfolder is paused: resume them.
    ResumeAll,
    /// Pause the enabled hotfolders that are not paused.
    PauseAll,
}

/// The toggle the menu offers; `None` while there is nothing to pause or resume.
#[must_use]
pub fn toggle(status: Option<&Status>) -> Option<Toggle> {
    let active: Vec<&HotfolderInfo> = status?.hotfolders.iter().filter(|f| f.enabled).collect();
    if active.is_empty() {
        None
    } else if active.iter().all(|f| f.state == FolderState::Paused) {
        Some(Toggle::ResumeAll)
    } else {
        Some(Toggle::PauseAll)
    }
}

/// The hotfolders a toggle calls `pause` or `resume` for.
#[must_use]
pub fn targets(status: &Status, toggle: Toggle) -> Vec<String> {
    status
        .hotfolders
        .iter()
        .filter(|f| f.enabled)
        .filter(|f| match toggle {
            Toggle::PauseAll => f.state != FolderState::Paused,
            Toggle::ResumeAll => f.state == FolderState::Paused,
        })
        .map(|f| f.name.clone())
        .collect()
}

/// The texts of the notification area in one language.
#[derive(Debug)]
pub struct Texts {
    i18n: I18n,
    lang: Lang,
}

impl Texts {
    /// The texts in `lang`.
    #[must_use]
    pub fn new(lang: Lang) -> Self {
        Self {
            i18n: I18n::new(),
            lang,
        }
    }

    /// A message without arguments.
    #[must_use]
    pub fn get(&self, id: &str) -> String {
        self.i18n.message(self.lang, id, &[])
    }

    fn with(&self, id: &str, args: &[(&str, &str)]) -> String {
        self.i18n.message(self.lang, id, args)
    }

    /// The tooltip and the first line of the menu.
    #[must_use]
    pub fn look(&self, look: Look) -> String {
        self.get(look.text_id())
    }

    /// The menu line of one hotfolder, e.g. "Flyer: 2 wartend, 1 läuft".
    #[must_use]
    pub fn folder(&self, folder: &HotfolderInfo) -> String {
        let mut parts = Vec::new();
        let count = |id: &str, n: usize| self.with(id, &[("count", &n.to_string())]);
        if !folder.enabled {
            parts.push(self.get("tray-part-disabled"));
        } else {
            match folder.state {
                FolderState::Error => parts.push(self.get("tray-part-unreadable")),
                FolderState::Paused => parts.push(self.get("tray-part-paused")),
                FolderState::Watching | FolderState::Polling => {}
            }
            if folder.running > 0 {
                parts.push(count("tray-part-running", folder.running));
            }
            if folder.waiting > 0 {
                parts.push(count("tray-part-waiting", folder.waiting));
            }
        }
        if folder.errors_24h > 0 {
            parts.push(count("tray-part-errors", folder.errors_24h));
        }
        if parts.is_empty() {
            parts.push(self.get("tray-part-idle"));
        }
        format!("{}: {}", folder.name, parts.join(", "))
    }

    /// Title and text of the system notification for a new error.
    #[must_use]
    pub fn notification(&self, error: &NewError) -> (String, String) {
        (
            self.with("tray-notify-title", &[("name", &error.hotfolder)]),
            self.with("tray-notify-body", &[("count", &error.count.to_string())]),
        )
    }
}

/// The language of the notification area: from the locale variables (`LC_ALL`,
/// `LC_MESSAGES`, `LANG`), else from `system` (the language of the Windows user), else English.
#[must_use]
pub fn language(var: impl Fn(&str) -> Option<String>, system: Option<Lang>) -> Lang {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|name| var(name))
        .find(|v| !v.is_empty() && v != "C" && v != "POSIX")
        .and_then(|v| Lang::from_tag(v.split(['.', '@', '_']).next().unwrap_or_default()))
        .or(system)
        .unwrap_or(Lang::En)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, state: FolderState) -> HotfolderInfo {
        HotfolderInfo {
            name: name.to_owned(),
            enabled: true,
            state,
            waiting: 0,
            running: 0,
            done_24h: 0,
            errors_24h: 0,
            last_error: None,
        }
    }

    fn status(hotfolders: Vec<HotfolderInfo>) -> Status {
        Status {
            owner: None,
            config_path: "/h/hotfolders.toml".to_owned(),
            config_hash: String::new(),
            state_dir: None,
            hotfolders,
        }
    }

    #[test]
    fn the_look_follows_the_service() {
        let watch = Watch::default();
        assert_eq!(look(None, &watch), Look::Offline);
        let mut flyer = folder("flyer", FolderState::Watching);
        assert_eq!(
            look(Some(&status(vec![flyer.clone()])), &watch),
            Look::Ready
        );
        flyer.waiting = 2;
        assert_eq!(
            look(Some(&status(vec![flyer.clone()])), &watch),
            Look::Working
        );
        let broken = folder("books", FolderState::Error);
        assert_eq!(
            look(Some(&status(vec![flyer, broken])), &watch),
            Look::Error
        );
        // A disabled hotfolder does not count.
        let mut off = folder("old", FolderState::Error);
        off.enabled = false;
        assert_eq!(look(Some(&status(vec![off])), &watch), Look::Ready);
    }

    #[test]
    fn a_new_error_is_reported_once_and_shows_until_it_is_seen() {
        let mut watch = Watch::default();
        let mut flyer = folder("flyer", FolderState::Watching);
        flyer.errors_24h = 3;
        // Errors from before the connection are no news.
        assert!(watch.update(Some(&status(vec![flyer.clone()]))).is_empty());
        assert!(!watch.unseen());
        flyer.errors_24h = 5;
        let news = watch.update(Some(&status(vec![flyer.clone()])));
        assert_eq!(
            news,
            vec![NewError {
                hotfolder: "flyer".to_owned(),
                count: 2
            }]
        );
        assert_eq!(
            look(Some(&status(vec![flyer.clone()])), &watch),
            Look::Error
        );
        // The same count again is no news, and the error still shows.
        assert!(watch.update(Some(&status(vec![flyer.clone()]))).is_empty());
        assert_eq!(
            look(Some(&status(vec![flyer.clone()])), &watch),
            Look::Error
        );
        watch.seen();
        assert_eq!(
            look(Some(&status(vec![flyer.clone()])), &watch),
            Look::Ready
        );
        // Errors that leave the 24 hours are no news either.
        flyer.errors_24h = 1;
        assert!(watch.update(Some(&status(vec![flyer.clone()]))).is_empty());
        // After a lost connection the counts start again.
        assert!(watch.update(None).is_empty());
        flyer.errors_24h = 4;
        assert!(watch.update(Some(&status(vec![flyer]))).is_empty());
        // A hotfolder new in the configuration starts at its count.
        let mut books = folder("books", FolderState::Watching);
        books.errors_24h = 7;
        let mut flyer = folder("flyer", FolderState::Watching);
        flyer.errors_24h = 4;
        assert!(watch.update(Some(&status(vec![flyer, books]))).is_empty());
    }

    #[test]
    fn the_toggle_pauses_until_every_active_hotfolder_is_paused() {
        assert_eq!(toggle(None), None);
        assert_eq!(toggle(Some(&status(Vec::new()))), None);
        let watching = folder("flyer", FolderState::Watching);
        let paused = folder("books", FolderState::Paused);
        let mut disabled = folder("old", FolderState::Paused);
        disabled.enabled = false;
        let mixed = status(vec![watching, paused.clone(), disabled.clone()]);
        assert_eq!(toggle(Some(&mixed)), Some(Toggle::PauseAll));
        assert_eq!(targets(&mixed, Toggle::PauseAll), vec!["flyer".to_owned()]);
        let all = status(vec![paused, disabled]);
        assert_eq!(toggle(Some(&all)), Some(Toggle::ResumeAll));
        assert_eq!(targets(&all, Toggle::ResumeAll), vec!["books".to_owned()]);
    }

    #[test]
    fn a_menu_line_says_what_a_hotfolder_does_in_both_languages() {
        let mut flyer = folder("Flyer", FolderState::Watching);
        let de = Texts::new(Lang::De);
        let en = Texts::new(Lang::En);
        assert_eq!(de.folder(&flyer), "Flyer: bereit");
        flyer.running = 1;
        flyer.waiting = 2;
        flyer.errors_24h = 1;
        assert_eq!(
            de.folder(&flyer),
            "Flyer: 1 läuft, 2 wartend, 1 Fehler in 24 h"
        );
        assert_eq!(
            en.folder(&flyer),
            "Flyer: 1 running, 2 waiting, 1 error in 24 h"
        );
        let paused = folder("Bücher", FolderState::Paused);
        assert_eq!(de.folder(&paused), "Bücher: angehalten");
        let (title, body) = de.notification(&NewError {
            hotfolder: "Flyer".to_owned(),
            count: 2,
        });
        assert_eq!(title, "Fehler im Hotfolder „Flyer“");
        assert_eq!(body, "2 Aufträge sind fehlgeschlagen.");
    }

    #[test]
    fn the_language_comes_from_the_locale_then_from_the_system() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |name: &str| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == name)
                    .map(|(_, v)| (*v).to_owned())
            }
        };
        assert_eq!(language(env(&[("LANG", "de_DE.UTF-8")]), None), Lang::De);
        assert_eq!(
            language(env(&[("LC_ALL", "en_GB.UTF-8"), ("LANG", "de_DE")]), None),
            Lang::En
        );
        assert_eq!(language(env(&[("LANG", "C")]), Some(Lang::De)), Lang::De);
        assert_eq!(language(env(&[]), None), Lang::En);
        assert_eq!(
            language(env(&[("LANG", "fr_FR")]), Some(Lang::De)),
            Lang::De
        );
    }
}
