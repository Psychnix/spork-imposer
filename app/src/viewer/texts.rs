// SPDX-License-Identifier: GPL-3.0-or-later

//! UI texts of the viewer: the `app-` messages of `resources/i18n/<lang>/app.ftl`; the
//! reader is [`crate::texts::Texts`].

pub use crate::texts::Texts;

#[cfg(test)]
mod tests {
    use spork_i18n::{I18n, Lang};

    use super::*;

    /// The sources of the app, to find the message ids they use.
    const SOURCES: &[&str] = &[
        include_str!("app.rs"),
        include_str!("mod.rs"),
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
