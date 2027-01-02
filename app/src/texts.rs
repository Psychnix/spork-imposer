// SPDX-License-Identifier: GPL-3.0-or-later

//! Texts of the user interface: Fluent messages from `resources/i18n/<lang>/*.ftl`, read
//! through `spork-i18n`. German is the reference language, English a complete language pack.

use spork_expr::ExprError;
use spork_i18n::{I18n, Lang};
use spork_model::Issue;
use spork_session::LibraryLayer;

/// Texts of one language.
#[derive(Debug)]
pub struct Texts {
    lang: Lang,
    i18n: I18n,
}

impl Texts {
    /// Texts in `lang`.
    #[must_use]
    pub fn new(lang: Lang) -> Self {
        Self {
            lang,
            i18n: I18n::new(),
        }
    }

    /// The language of these texts.
    #[must_use]
    pub fn lang(&self) -> Lang {
        self.lang
    }

    /// The text of `id`; a missing message falls back to German, then to the id, so a gap
    /// shows.
    #[must_use]
    pub fn get(&self, id: &str) -> String {
        self.i18n.message(self.lang, id, &[])
    }

    /// The text of `id` with its variables.
    #[must_use]
    pub fn fmt(&self, id: &str, args: &[(&str, &str)]) -> String {
        self.i18n.message(self.lang, id, args)
    }

    /// Whether `id` exists in this language.
    #[must_use]
    pub fn has(&self, id: &str) -> bool {
        self.i18n.has(self.lang, id)
    }

    /// The name of a library asset or template as shown: a built-in one in the language of the
    /// interface when that language has a name for it (`library.ftl`), any other with the name
    /// it was given. The file keeps its own name; only the display changes.
    #[must_use]
    pub fn library_name(&self, layer: LibraryLayer, id: &str, name: &str) -> String {
        if layer == LibraryLayer::Builtin
            && let Some(local) = self.i18n.library_name(self.lang, id)
        {
            return local;
        }
        name.to_owned()
    }

    /// The text of an error in an expression, text template or page range.
    #[must_use]
    pub fn expr_error(&self, error: &ExprError) -> String {
        self.i18n.expr_error(self.lang, error)
    }

    /// The text of a finding.
    #[must_use]
    pub fn issue(&self, issue: &Issue) -> String {
        self.i18n.issue(self.lang, issue)
    }

    /// Why a layout suggestion is shown, with its value and the best of the others.
    #[must_use]
    pub fn suggest_reason(&self, reason: &spork_model::suggest::SuggestReason) -> String {
        self.i18n.suggest_reason(self.lang, reason)
    }

    /// The state of a run of the auto-planning, with the number of candidates.
    #[must_use]
    pub fn suggest_status(&self, suggestions: &spork_model::suggest::Suggestions) -> String {
        self.i18n.suggest_status(self.lang, suggestions)
    }
}
