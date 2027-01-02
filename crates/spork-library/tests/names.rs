// SPDX-License-Identifier: GPL-3.0-or-later

//! Every built-in asset and template has its name in both languages (`docs/specs/release.md` 9):
//! the German message equals the name in the file, and no message names an asset that is gone.

use std::collections::BTreeSet;

use spork_i18n::{FILES, I18n, Lang, library_name_id};
use spork_library::Library;
use spork_model::AssetKind;

const KINDS: [AssetKind; 7] = [
    AssetKind::Press,
    AssetKind::Paper,
    AssetKind::SheetFormat,
    AssetKind::FoldScheme,
    AssetKind::MarkDef,
    AssetKind::MarkSet,
    AssetKind::OutputProfile,
];

#[test]
fn every_builtin_asset_has_its_name_in_both_languages() {
    let library = Library::builtin();
    let i18n = I18n::new();
    let mut named: Vec<(String, String)> = Vec::new();
    for kind in KINDS {
        for entry in library.list(kind) {
            named.push((
                entry.doc.asset_ref().id.to_string(),
                entry.doc.name().to_owned(),
            ));
        }
    }
    for entry in library.templates() {
        named.push((entry.doc.id.to_string(), entry.doc.name.clone()));
    }
    assert!(named.len() > 80, "{} built-in assets", named.len());
    let mut ids = BTreeSet::new();
    for (id, name) in &named {
        assert!(ids.insert(library_name_id(id)), "{id}: id taken twice");
        assert_eq!(
            i18n.library_name(Lang::De, id).as_deref(),
            Some(name.as_str()),
            "{id}: the German message differs from the file"
        );
        let english = i18n.library_name(Lang::En, id);
        assert!(english.is_some(), "{id}: no English name");
    }
    // No message for an asset that does not exist.
    for &(_, file, text) in FILES {
        if file != "library.ftl" {
            continue;
        }
        for line in text.lines() {
            if let Some((id, _)) = line.split_once(" =") {
                assert!(ids.contains(id), "{file}: {id} names no built-in asset");
            }
        }
    }
}
