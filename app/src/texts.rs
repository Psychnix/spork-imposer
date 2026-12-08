// SPDX-License-Identifier: GPL-3.0-or-later

//! UI texts of the viewer: the `app-` messages of `resources/i18n/<lang>/app.ftl`, read
//! through `spork-i18n`, together with the texts of findings.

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

    /// The text of a finding.
    #[must_use]
    pub fn issue(&self, issue: &Issue) -> String {
        self.i18n.issue(self.lang, issue)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sources of the app, to find the message ids they use.
    const SOURCES: &[&str] = &[
        include_str!("app.rs"),
        include_str!("main.rs"),
        include_str!("presets.rs"),
        include_str!("sheet_view.rs"),
    ];

    #[test]
    fn every_id_in_the_sources_has_a_text_in_both_languages() {
        let i18n = I18n::new();
        let mut ids = std::collections::BTreeSet::new();
        for source in SOURCES {
            for (i, _) in source.match_indices("\"app-") {
                let rest = &source[i + 1..];
                let end = rest.find('"').expect("closing quote");
                ids.insert(&rest[..end]);
            }
        }
        assert!(ids.len() > 20, "{ids:?}");
        for id in ids {
            for lang in Lang::ALL {
                assert!(i18n.has(lang, id), "{lang}: {id}");
            }
        }
    }

    #[test]
    fn variables_are_filled_in() {
        let t = Texts::new(Lang::En);
        assert_eq!(
            t.fmt("app-sheet-item", &[("n", "2"), ("total", "5")]),
            "Sheet 2 of 5"
        );
        assert_eq!(Texts::new(Lang::De).get("app-open"), "PDF öffnen");
    }
}
