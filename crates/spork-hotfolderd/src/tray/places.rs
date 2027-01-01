// SPDX-License-Identifier: GPL-3.0-or-later

//! The places the menu of the notification area opens: the log folder of the service, the app
//! next to this program, and the small settings file of the notification area.

use std::path::{Path, PathBuf};

use spork_automation::config;

/// The log folder of a service: `logs` in the state folder it reports (`reported`, absolute),
/// else, for a service that reports none, in the one its configuration `config_text` names or
/// `default_state`.
#[must_use]
pub fn log_folder(
    reported: Option<&str>,
    config_text: Option<&str>,
    default_state: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(dir) = reported.filter(|d| !d.is_empty()) {
        return Some(Path::new(dir).join("logs"));
    }
    let named = config_text
        .and_then(|text| config::parse(text).ok())
        .map(|c| c.service.state_dir)
        .filter(|dir| !dir.as_os_str().is_empty());
    named
        .or_else(|| default_state.map(Path::to_path_buf))
        .map(|dir| dir.join("logs"))
}

/// The app next to this program (`spork-app`, `.exe` on Windows).
#[must_use]
pub fn app_next_to(exe: &Path) -> PathBuf {
    let name = if cfg!(windows) {
        "spork-app.exe"
    } else {
        "spork-app"
    };
    exe.with_file_name(name)
}

/// The arguments that start the app at the Automation workspace (or hand that wish to the
/// app that runs already).
pub const OPEN_AUTOMATION: [&str; 2] = ["--workspace", "automation"];

/// The program and argument that show a folder in the file manager of the system.
#[must_use]
pub fn folder_opener(folder: &Path) -> (&'static str, PathBuf) {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    (program, folder.to_path_buf())
}

/// Whether system notifications are on: `notifications = false` in the settings file of the
/// notification area turns them off; a missing or unreadable file leaves them on.
#[must_use]
pub fn notifications_on(settings_text: Option<&str>) -> bool {
    settings_text
        .and_then(|text| text.parse::<toml::Table>().ok())
        .and_then(|table| table.get("notifications").and_then(toml::Value::as_bool))
        .unwrap_or(true)
}

/// `settings_text` (the settings file, if there is one) with `notifications` set to `on`; other
/// keys stay. An unreadable file is replaced.
#[must_use]
pub fn with_notifications(settings_text: Option<&str>, on: bool) -> String {
    let mut table = settings_text
        .and_then(|text| text.parse::<toml::Table>().ok())
        .unwrap_or_default();
    table.insert("notifications".to_owned(), toml::Value::Boolean(on));
    toml::to_string(&table).unwrap_or_else(|_| format!("notifications = {on}\n"))
}

/// The settings file of the notification area, next to `hotfolders.toml` of the user.
#[must_use]
pub fn settings_file(user_config: Option<&Path>) -> Option<PathBuf> {
    user_config.map(|dir| dir.join("tray.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notification_setting_is_written_next_to_other_keys() {
        let text = with_notifications(None, false);
        assert!(!notifications_on(Some(&text)));
        let text = with_notifications(Some(&text), true);
        assert!(notifications_on(Some(&text)));
        let text = with_notifications(Some("later = 3\nnotifications = true\n"), false);
        assert!(!notifications_on(Some(&text)));
        assert!(text.contains("later = 3"), "{text}");
        assert!(!notifications_on(Some(&with_notifications(
            Some("not toml ["),
            false
        ))));
    }

    #[test]
    fn the_log_folder_is_the_one_in_the_state_folder_the_service_reports() {
        // The service resolved a relative `state_dir` in its own working folder; the tray
        // takes that, not its own reading of the configuration.
        let text = "schema_version = 1\n[service]\nstate_dir = \"state\"\n";
        assert_eq!(
            log_folder(
                Some("/srv/spork/state"),
                Some(text),
                Some(Path::new("/home/a/state"))
            ),
            Some(PathBuf::from("/srv/spork/state/logs"))
        );
        assert_eq!(
            log_folder(Some("/srv/spork/state"), None, None),
            Some(PathBuf::from("/srv/spork/state/logs"))
        );
    }

    #[test]
    fn the_log_folder_lies_in_the_state_folder_of_the_configuration() {
        let text = "schema_version = 1\n[service]\nstate_dir = \"/srv/spork/state\"\n";
        assert_eq!(
            log_folder(None, Some(text), Some(Path::new("/home/a/state"))),
            Some(PathBuf::from("/srv/spork/state/logs"))
        );
        assert_eq!(
            log_folder(None, Some(""), Some(Path::new("/home/a/state"))),
            Some(PathBuf::from("/home/a/state/logs"))
        );
        assert_eq!(
            log_folder(None, Some("not toml ["), Some(Path::new("/home/a/state"))),
            Some(PathBuf::from("/home/a/state/logs"))
        );
        assert_eq!(log_folder(None, None, None), None);
    }

    #[test]
    fn notifications_stay_on_unless_the_settings_turn_them_off() {
        assert!(notifications_on(None));
        assert!(notifications_on(Some("")));
        assert!(notifications_on(Some("broken = [")));
        assert!(notifications_on(Some("notifications = true\n")));
        assert!(!notifications_on(Some("notifications = false\n")));
    }

    #[test]
    fn the_app_lies_next_to_this_program() {
        let exe = Path::new("/opt/spork/spork-hotfolderd");
        let app = app_next_to(exe);
        assert_eq!(app.parent(), Some(Path::new("/opt/spork")));
        assert!(
            app.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("spork-app"))
        );
    }
}
