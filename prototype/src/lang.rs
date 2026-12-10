// SPDX-License-Identifier: GPL-3.0-or-later

//! UI language (German or English) and small helpers for texts that exist in both languages.
//!
//! The language is kept per thread: the application sets it at the start of each frame from
//! its state, and tests that run in parallel threads never see each other's choice.

use std::cell::Cell;

/// The two UI languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    /// German (default).
    #[default]
    De,
    /// English.
    En,
}

impl Lang {
    /// The other language.
    #[must_use]
    pub fn toggled(self) -> Self {
        match self {
            Self::De => Self::En,
            Self::En => Self::De,
        }
    }

    /// File name part used by the snapshot tests.
    #[must_use]
    pub fn slug(self) -> &'static str {
        match self {
            Self::De => "de",
            Self::En => "en",
        }
    }
}

thread_local! {
    static LANG: Cell<Lang> = const { Cell::new(Lang::De) };
}

/// Sets the language of the current thread.
pub fn set(lang: Lang) {
    LANG.with(|l| l.set(lang));
}

/// The language of the current thread.
#[must_use]
pub fn get() -> Lang {
    LANG.with(Cell::get)
}

/// Picks the text of the current language.
#[must_use]
pub fn tr(de: &'static str, en: &'static str) -> &'static str {
    match get() {
        Lang::De => de,
        Lang::En => en,
    }
}

/// Shortcut text for display: `Ctrl+Shift+N` is shown as `Strg+Umschalt+N` in German.
#[must_use]
pub fn shortcut(canonical: &str) -> String {
    if get() == Lang::En {
        return canonical.to_owned();
    }
    canonical
        .split('+')
        .map(|part| match part {
            "Ctrl" => "Strg",
            "Shift" => "Umschalt",
            "Space" => "Leertaste",
            "Del" => "Entf",
            "Home" => "Pos1",
            "End" => "Ende",
            "PgUp" => "Bild↑",
            "PgDn" => "Bild↓",
            other => other,
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// A text in both languages, usable in `const` items.
#[derive(Debug, Clone, Copy)]
pub struct Tx(pub &'static str, pub &'static str);

impl Tx {
    /// A text with its German and English form.
    #[must_use]
    pub const fn new(de: &'static str, en: &'static str) -> Self {
        Self(de, en)
    }

    /// The text in the current language.
    #[must_use]
    pub fn s(self) -> &'static str {
        tr(self.0, self.1)
    }
}

impl std::fmt::Display for Tx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.s())
    }
}
