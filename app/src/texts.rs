// SPDX-License-Identifier: GPL-3.0-or-later

//! Texts of the user interface: Fluent messages from `resources/i18n/<lang>/*.ftl`, read
//! through `spork-i18n`. German is the reference language, English a complete language pack.

use spork_expr::ExprError;
use spork_i18n::{I18n, Lang};
use spork_model::Issue;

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
}
