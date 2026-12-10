// SPDX-License-Identifier: GPL-3.0-or-later

//! The folders of the user: configuration (`settings.json`, `window-state.json`, workspaces)
//! and data (library, view state of documents).
//!
//! Both are `<base>/spork-imposer`. The base is `$XDG_CONFIG_HOME` or `~/.config` and
//! `$XDG_DATA_HOME` or `~/.local/share` (Linux), `~/Library/Application Support` (macOS), or
//! `%APPDATA%` (Windows), like the user library of the command line program.

use std::ffi::OsString;
use std::path::PathBuf;

/// The operating system family that decides the layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    /// Windows.
    Windows,
    /// macOS.
    Mac,
    /// Linux and other Unix systems.
    Unix,
}

impl Family {
    /// The family this program runs on.
    #[must_use]
    pub const fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::Mac
        } else {
            Self::Unix
        }
    }
}

/// Which of the two folders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Settings and window state.
    Config,
    /// Library and document state.
    Data,
}

/// The folder for `kind`, from the environment variable lookup `var`; `None` when the home
/// folder is unknown.
pub fn resolve(
    family: Family,
    kind: Kind,
    var: impl Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    let var = |name: &str| var(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = match family {
        Family::Windows => var("APPDATA")?,
        Family::Mac => var("HOME")?.join("Library").join("Application Support"),
        Family::Unix => match kind {
            Kind::Config => {
                var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| h.join(".config")))?
            }
            Kind::Data => var("XDG_DATA_HOME")
                .or_else(|| var("HOME").map(|h| h.join(".local").join("share")))?,
        },
    };
    Some(base.join("spork-imposer"))
}

/// The configuration folder of this system.
#[must_use]
pub fn config_dir() -> Option<PathBuf> {
    resolve(Family::current(), Kind::Config, |name| {
        std::env::var_os(name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| OsString::from(*v))
        }
    }

    #[test]
    fn linux_follows_the_xdg_variables_and_falls_back_to_home() {
        let both = env(&[("XDG_CONFIG_HOME", "/x/cfg"), ("HOME", "/home/u")]);
        assert_eq!(
            resolve(Family::Unix, Kind::Config, both),
            Some(PathBuf::from("/x/cfg/spork-imposer"))
        );
        let home = env(&[("HOME", "/home/u")]);
        assert_eq!(
            resolve(Family::Unix, Kind::Config, &home),
            Some(PathBuf::from("/home/u/.config/spork-imposer"))
        );
        assert_eq!(
            resolve(Family::Unix, Kind::Data, &home),
            Some(PathBuf::from("/home/u/.local/share/spork-imposer"))
        );
        let empty = env(&[("XDG_CONFIG_HOME", ""), ("HOME", "/home/u")]);
        assert_eq!(
            resolve(Family::Unix, Kind::Config, empty),
            Some(PathBuf::from("/home/u/.config/spork-imposer"))
        );
    }

    #[test]
    fn mac_and_windows_use_their_application_folders() {
        let mac = env(&[("HOME", "/Users/u")]);
        assert_eq!(
            resolve(Family::Mac, Kind::Config, &mac),
            Some(PathBuf::from(
                "/Users/u/Library/Application Support/spork-imposer"
            ))
        );
        let win = env(&[("APPDATA", "C:/Users/u/AppData/Roaming")]);
        assert_eq!(
            resolve(Family::Windows, Kind::Data, win),
            Some(PathBuf::from("C:/Users/u/AppData/Roaming/spork-imposer"))
        );
    }

    #[test]
    fn an_unknown_home_gives_no_folder() {
        assert_eq!(resolve(Family::Unix, Kind::Config, env(&[])), None);
        assert_eq!(resolve(Family::Windows, Kind::Config, env(&[])), None);
    }
}
