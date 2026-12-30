// SPDX-License-Identifier: GPL-3.0-or-later

//! The modal questions of the app and the answers the user asked to keep
//! (`docs/specs/ui/files.md` 14.1). Every question has a kind; a destructive one may have a key
//! under which "Don't ask again" stores the chosen answer in `<config>/confirmations.json`.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::workspaces::store::write_atomic;

/// The file of the stored answers in the configuration folder.
pub const FILE: &str = "confirmations.json";

/// What kind of question a modal one is. The dialogs of the system are not listed: they are
/// not drawn by the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Documents with unsaved changes are about to go.
    Unsaved,
    /// Something is about to be replaced or removed; with a `key` the answer can be kept.
    Destructive {
        /// The key in `confirmations.json`.
        key: Option<&'static str>,
    },
}

macro_rules! questions {
    ($($(#[$doc:meta])* $name:ident => $kind:expr,)*) => {
        /// Every modal question of the app.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Question {
            $($(#[$doc])* $name,)*
        }

        impl Question {
            /// All questions, in the order of the list.
            pub const ALL: &'static [Question] = &[$(Question::$name,)*];

            /// The kind of the question.
            #[must_use]
            pub const fn kind(self) -> Kind {
                match self {
                    $(Question::$name => $kind,)*
                }
            }
        }
    };
}

const fn keyed(key: &'static str) -> Kind {
    Kind::Destructive { key: Some(key) }
}

const ALWAYS_ASKED: Kind = Kind::Destructive { key: None };

questions! {
    /// Unsaved changes.
    Unsaved => Kind::Unsaved,
    /// The file was changed outside.
    Changed => ALWAYS_ASKED,
    /// Overwriting a file that changed.
    Overwrite => ALWAYS_ASKED,
    /// The program ends with unsaved rules of the hot folders.
    UnsavedRules => ALWAYS_ASKED,
    /// Taking a lock over.
    TakeOver => ALWAYS_ASKED,
    /// Files of an export exist.
    Conflict => keyed("export-conflict"),
    /// Recovery files are removed.
    DiscardRecovery => keyed("discard-recovery"),
    /// A backup replaces keymap and workspaces.
    RestoreFiles => keyed("restore-settings-files"),
    /// A backup overwrites library assets.
    ReplaceAssets => keyed("restore-replace-assets"),
    /// The library has a preset of a package already.
    PresetTaken => keyed("package-preset-taken"),
    /// A preset of the library is replaced.
    ReplacePreset => keyed("replace-preset"),
    /// A template file is taken into the library.
    ImportTemplate => keyed("import-template"),
    /// A copy of an example job is there already.
    ResetExample => keyed("reset-example"),
    /// A library asset is deleted.
    LibraryDelete => keyed("library-delete-asset"),
    /// A library editor drops its change and reloads.
    LibraryReload => keyed("library-reload-asset"),
    /// Spreads are split.
    SplitSpreads => keyed("split-spreads"),
}

impl Question {
    /// The key under which the answer is kept, if it can be.
    #[must_use]
    pub const fn key(self) -> Option<&'static str> {
        match self.kind() {
            Kind::Destructive { key } => key,
            Kind::Unsaved => None,
        }
    }
}

/// The answers the user asked to keep.
#[derive(Debug, Default)]
pub struct Confirmations {
    path: Option<PathBuf>,
    /// The whole file: what this version does not know stays.
    file: Map<String, Value>,
}

impl Confirmations {
    /// The answers kept in `config_dir`; without a folder they last until the program ends. A
    /// file that cannot be read counts as empty.
    #[must_use]
    pub fn load(config_dir: Option<&Path>) -> Self {
        let path = config_dir.map(|dir| dir.join(FILE));
        let file = path.as_deref().map(read).unwrap_or_default();
        Self { path, file }
    }

    /// The answer kept for `question`.
    #[must_use]
    pub fn get(&self, question: Question) -> Option<&str> {
        self.file.get("answers")?.get(question.key()?)?.as_str()
    }

    /// Whether no answer is kept.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.file
            .get("answers")
            .and_then(Value::as_object)
            .is_none_or(Map::is_empty)
    }

    /// Keeps `answer` for `question`; nothing happens for one without a key.
    pub fn remember(&mut self, question: Question, answer: &str) {
        let Some(key) = question.key() else {
            return;
        };
        let answers = self
            .file
            .entry("answers")
            .or_insert_with(|| Value::Object(Map::new()));
        if !answers.is_object() {
            *answers = Value::Object(Map::new());
        }
        if let Some(answers) = answers.as_object_mut() {
            answers.insert(key.to_owned(), Value::from(answer));
        }
        self.write();
    }

    /// Forgets every answer: all questions are asked again.
    pub fn clear(&mut self) {
        self.file
            .insert("answers".to_owned(), Value::Object(Map::new()));
        self.write();
    }

    fn write(&mut self) {
        let Some(path) = &self.path else {
            return;
        };
        self.file.entry("version").or_insert_with(|| Value::from(1));
        let text = format!("{:#}\n", Value::Object(self.file.clone()));
        if let Err(error) = write_atomic(path, &text) {
            tracing::warn!("{FILE}: {error}");
        }
    }
}

/// The content of the file; empty when there is none or it cannot be read. The log names the
/// place of the fault, never the content.
fn read(path: &Path) -> Map<String, Value> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => {
            if error.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!("{FILE}: {}", error.kind());
            }
            return Map::new();
        }
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(file)) => file,
        Ok(_) => {
            tracing::warn!("{FILE}: not an object");
            Map::new()
        }
        Err(error) => {
            let (line, column) = (error.line(), error.column());
            tracing::warn!("{FILE}: unreadable at line {line}, column {column}");
            Map::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_questions_with_a_key_are_those_of_the_spec() {
        let spec = include_str!("../../../docs/specs/ui/files.md");
        let line = spec
            .lines()
            .find(|l| l.trim_start().starts_with("- Schlüssel: "))
            .expect("the list of keys in 14.1");
        let mut wanted: Vec<&str> = line.split('`').skip(1).step_by(2).collect();
        wanted.sort_unstable();
        let mut keys: Vec<&str> = Question::ALL.iter().filter_map(|q| q.key()).collect();
        keys.sort_unstable();
        assert_eq!(keys, wanted);
        for question in [
            Question::Unsaved,
            Question::Changed,
            Question::Overwrite,
            Question::TakeOver,
        ] {
            assert_eq!(question.key(), None, "{question:?}");
        }
    }

    #[test]
    fn answers_are_kept_in_a_file_that_keeps_what_it_does_not_know() {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join(FILE);
        std::fs::write(
            &path,
            r#"{"version":1,"answers":{"later-question":"yes"},"later":true}"#,
        )
        .expect("written");
        let mut kept = Confirmations::load(Some(dir.path()));
        assert_eq!(kept.get(Question::DiscardRecovery), None);
        kept.remember(Question::DiscardRecovery, "discard");
        kept.remember(Question::Unsaved, "discard");
        let written: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("read")).expect("json");
        assert_eq!(
            written,
            serde_json::json!({
                "version": 1,
                "answers": {"later-question": "yes", "discard-recovery": "discard"},
                "later": true,
            })
        );
        let again = Confirmations::load(Some(dir.path()));
        assert_eq!(again.get(Question::DiscardRecovery), Some("discard"));
        assert!(!again.is_empty());
        kept.clear();
        assert!(Confirmations::load(Some(dir.path())).is_empty());
    }

    #[test]
    fn a_broken_file_is_read_as_empty() {
        let dir = tempfile::tempdir().expect("a folder");
        std::fs::write(dir.path().join(FILE), "{\"answers\": ").expect("written");
        let mut kept = Confirmations::load(Some(dir.path()));
        assert!(kept.is_empty());
        kept.remember(Question::SplitSpreads, "split");
        let again = Confirmations::load(Some(dir.path()));
        assert_eq!(again.get(Question::SplitSpreads), Some("split"));
    }
}
