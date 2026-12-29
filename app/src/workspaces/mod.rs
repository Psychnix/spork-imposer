// SPDX-License-Identifier: GPL-3.0-or-later

//! The workspaces of the shell (spec `shell.md` 3 and 4): the standard workspaces and their dock
//! layouts ([`defaults`]), the file format ([`model`]), the files of the user ([`store`]) and the
//! dock itself ([`dock`]).

pub mod defaults;
pub mod dock;
pub mod model;
pub mod store;

pub use store::{Entry, Note, Workspaces, check_file};

/// A standard workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Standard {
    /// Stable id, as in `window.workspace { id }` and in the workspace files.
    pub id: &'static str,
    /// Fluent id of the title.
    pub title: &'static str,
}

/// The standard workspaces in the order of their keys `Mod+Alt+1` to `7` (`shell.md` 4.2).
pub const STANDARD: [Standard; 7] = [
    Standard {
        id: "start",
        title: "ws-start",
    },
    Standard {
        id: "pages",
        title: "ws-pages",
    },
    Standard {
        id: "impose",
        title: "ws-impose",
    },
    Standard {
        id: "marks",
        title: "ws-marks",
    },
    Standard {
        id: "folding",
        title: "ws-folding",
    },
    Standard {
        id: "output",
        title: "ws-output",
    },
    Standard {
        id: "automation",
        title: "ws-automation",
    },
];

/// The workspace without a document: the only one that can be chosen then.
pub const START: &str = "start";

/// The workspace of the hot folders (spec `hotfolder.md` 12).
pub const AUTOMATION: &str = "automation";

/// The workspace `id` can be chosen without a job: the start and the hot folders, which need
/// none (`shell.md` 2.5).
#[must_use]
pub fn without_doc(id: &str) -> bool {
    id == START || id == AUTOMATION
}

/// The workspace a document opens in when it has none of its own yet.
pub const DEFAULT: &str = "impose";

/// The standard workspace with this id.
#[must_use]
pub fn standard(id: &str) -> Option<&'static Standard> {
    STANDARD.iter().find(|w| w.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::keymap::{Keymap, Os, Preset};

    #[test]
    fn every_standard_workspace_has_its_key() {
        let keymap = Keymap::preset(Preset::Standard, Os::Linux);
        for (i, workspace) in STANDARD.iter().enumerate() {
            let call = format!(r#"window.workspace?{{"id":"{}"}}"#, workspace.id);
            let chords = keymap.chords(&call);
            assert_eq!(chords.len(), 1, "{}", workspace.id);
            assert_eq!(chords[0].to_text(), format!("Mod+Alt+{}", i + 1));
        }
    }

    #[test]
    fn start_and_default_exist() {
        assert!(standard(START).is_some());
        assert!(standard(DEFAULT).is_some());
        assert!(standard("nope").is_none());
    }
}
