// SPDX-License-Identifier: GPL-3.0-or-later

//! The settings of the notification area in the Automation workspace (spec `hotfolder.md`
//! 11.2): whether it starts when the user logs in, and whether it shows a system notification
//! for a new error. The first is the autostart entry of the user, the second `notifications`
//! in `tray.toml` of the configuration folder of the user, which the notification area reads
//! before each notification.

use std::fs;
use std::path::PathBuf;

use spork_hotfolderd::tray::autostart::Autostart;
use spork_hotfolderd::tray::places;

/// A change of the settings of the notification area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayOp {
    /// Start the notification area when the user logs in, or not.
    Autostart(bool),
    /// Show a system notification for a new error, or not.
    Notifications(bool),
}

/// Why a setting could not be read or written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayNote {
    /// `spork-tray` is not next to the app: autostart would start nothing.
    NoProgram(String),
    /// Reading or writing failed.
    Failed(String),
}

/// The settings of the notification area and where they live.
#[derive(Debug, Default)]
pub struct Tray {
    autostart: Option<Autostart>,
    settings: Option<PathBuf>,
    /// Whether the autostart entry is there.
    starts: bool,
    notifications: bool,
    note: Option<TrayNote>,
}

impl Tray {
    /// The settings at `autostart` (the entry) and `settings` (`tray.toml`), as they are now.
    #[must_use]
    pub fn new(autostart: Option<Autostart>, settings: Option<PathBuf>) -> Self {
        let mut tray = Self {
            autostart,
            settings,
            starts: false,
            notifications: true,
            note: None,
        };
        tray.read();
        tray
    }

    /// The settings of the user, for the `spork-tray` next to this app.
    #[must_use]
    pub fn for_user() -> Self {
        let autostart = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().and_then(Autostart::for_user));
        let settings = places::settings_file(spork_hotfolderd::user_config_dir().as_deref());
        Self::new(autostart, settings)
    }

    fn read(&mut self) {
        self.note = None;
        if let Some(entry) = &self.autostart {
            match entry.is_on() {
                Ok(on) => self.starts = on,
                Err(e) => self.note = Some(TrayNote::Failed(e.to_string())),
            }
        }
        let text = self
            .settings
            .as_ref()
            .and_then(|path| fs::read_to_string(path).ok());
        self.notifications = places::notifications_on(text.as_deref());
    }

    /// Whether the settings are shown at all (the app knows where they live).
    #[must_use]
    pub fn shown(&self) -> bool {
        self.autostart.is_some() || self.settings.is_some()
    }

    /// Whether autostart can be changed: the entry has a place.
    #[must_use]
    pub fn autostart_known(&self) -> bool {
        self.autostart.is_some()
    }

    /// Whether the notification area starts when the user logs in.
    #[must_use]
    pub fn autostart(&self) -> bool {
        self.starts
    }

    /// Whether notifications can be changed: the settings file has a place.
    #[must_use]
    pub fn notifications_known(&self) -> bool {
        self.settings.is_some()
    }

    /// Whether a new error shows a system notification.
    #[must_use]
    pub fn notifications(&self) -> bool {
        self.notifications
    }

    /// Why the last change or reading failed.
    #[must_use]
    pub fn note(&self) -> Option<&TrayNote> {
        self.note.as_ref()
    }

    /// Carries out `op`; a failure stays as the note and leaves the setting as it is.
    pub fn apply(&mut self, op: TrayOp) {
        self.note = None;
        match op {
            TrayOp::Autostart(on) => {
                let Some(entry) = &self.autostart else {
                    return;
                };
                if on && !entry.program().is_file() {
                    self.note = Some(TrayNote::NoProgram(entry.program().display().to_string()));
                    return;
                }
                match entry.set(on) {
                    Ok(()) => self.starts = on,
                    Err(e) => self.note = Some(TrayNote::Failed(e.to_string())),
                }
            }
            TrayOp::Notifications(on) => {
                let Some(path) = &self.settings else {
                    return;
                };
                let text = places::with_notifications(fs::read_to_string(path).ok().as_deref(), on);
                let written = path
                    .parent()
                    .map_or(Ok(()), fs::create_dir_all)
                    .and_then(|()| fs::write(path, text));
                match written {
                    Ok(()) => self.notifications = on,
                    Err(e) => self.note = Some(TrayNote::Failed(e.to_string())),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site() -> (tempfile::TempDir, PathBuf, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().expect("temporary folder");
        let program = dir.path().join("spork-tray");
        let entry = dir
            .path()
            .join("autostart")
            .join("spork-imposer-tray.desktop");
        let settings = dir.path().join("config").join("tray.toml");
        (dir, program, entry, settings)
    }

    #[test]
    fn autostart_writes_and_removes_the_entry() {
        let (_dir, program, entry, settings) = site();
        fs::write(&program, "").expect("program");
        let mut tray = Tray::new(
            Some(Autostart::in_file(entry.clone(), program)),
            Some(settings),
        );
        assert!(tray.shown());
        assert!(!tray.autostart());
        tray.apply(TrayOp::Autostart(true));
        assert!(tray.autostart());
        assert!(entry.is_file());
        assert_eq!(tray.note(), None);
        tray.apply(TrayOp::Autostart(false));
        assert!(!tray.autostart());
        assert!(!entry.exists());
    }

    #[test]
    fn autostart_needs_the_tray_program_next_to_the_app() {
        let (_dir, program, entry, settings) = site();
        let mut tray = Tray::new(
            Some(Autostart::in_file(entry.clone(), program.clone())),
            Some(settings),
        );
        tray.apply(TrayOp::Autostart(true));
        assert!(!tray.autostart());
        assert!(!entry.exists());
        assert_eq!(
            tray.note(),
            Some(&TrayNote::NoProgram(program.display().to_string()))
        );
    }

    #[test]
    fn notifications_are_written_to_the_settings_file_and_read_again() {
        let (_dir, program, entry, settings) = site();
        let mut tray = Tray::new(
            Some(Autostart::in_file(entry.clone(), program.clone())),
            Some(settings.clone()),
        );
        assert!(tray.notifications());
        tray.apply(TrayOp::Notifications(false));
        assert!(!tray.notifications());
        let text = fs::read_to_string(&settings).expect("settings");
        assert!(!places::notifications_on(Some(&text)));
        // A new reading (the next start of the app) finds both settings.
        fs::write(&program, "").expect("program");
        tray.apply(TrayOp::Autostart(true));
        let again = Tray::new(Some(Autostart::in_file(entry, program)), Some(settings));
        assert!(!again.notifications());
        assert!(again.autostart());
    }

    #[test]
    fn without_places_the_settings_are_not_shown() {
        let mut tray = Tray::default();
        assert!(!tray.shown());
        tray.apply(TrayOp::Autostart(true));
        tray.apply(TrayOp::Notifications(false));
        assert!(!tray.autostart());
        assert_eq!(tray.note(), None);
    }

    #[test]
    fn a_failed_write_is_noted_and_keeps_the_setting() {
        let (dir, program, entry, _) = site();
        // The settings file would lie below a file: the folder cannot be made.
        let blocker = dir.path().join("blocker");
        fs::write(&blocker, "").expect("blocker");
        let mut tray = Tray::new(
            Some(Autostart::in_file(entry, program)),
            Some(blocker.join("tray.toml")),
        );
        tray.apply(TrayOp::Notifications(false));
        assert!(tray.notifications());
        assert!(matches!(tray.note(), Some(TrayNote::Failed(_))));
    }
}
