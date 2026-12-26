// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the groups and fields of the settings page that need no window. The page itself, with
//! the session behind it, is tested in `shell/chrome/settings_tests.rs`.

use std::collections::BTreeMap;

use spork_i18n::Lang;
use spork_model::library::{AssetKind, AssetRef};
use spork_model::{AssetId, IssueCode};
use spork_session::{
    Accent, Accents, Density, Keymap, Language, RulerBox, RulerCorner, RulerOrigin, Settings,
    SeverityOverride, Theme, Units,
};

use super::checks::without_values;
use super::{Field, Group, whole};
use crate::commands::palette::fold;
use crate::texts::Texts;

/// Settings with every field of every group away from its default.
fn changed() -> Settings {
    let d = Settings::default();
    Settings {
        language: Some(Language::En),
        theme: Theme::Light,
        accent: Accents {
            dark: Accent::Coral,
            light: Accent::Emerald,
        },
        density: Density::Compact,
        ui_scale: 1.5,
        units: Units::Pt,
        keymap: Keymap::NoSingleKeys,
        ruler_origin: RulerOrigin {
            area: RulerBox::Plate,
            corner: RulerCorner::TopLeft,
        },
        reduce_motion: !d.reduce_motion,
        severity_overrides: BTreeMap::from([("I_X".to_owned(), SeverityOverride::Off)]),
        check_before_export: !d.check_before_export,
        history_memory_mb: d.history_memory_mb + 100,
        history_max_steps: Some(77),
        render_cache_mb: d.render_cache_mb + 100,
        disk_cache_mb: d.disk_cache_mb + 100,
        update_check: !d.update_check,
        recent_files: vec!["/jobs/a.spork".to_owned()],
        pinned_commands: vec!["file.save".to_owned()],
        default_press: Some(AssetId::new("press-a").expect("an id")),
        default_paper: Some(AssetId::new("paper-a").expect("an id")),
        favorite_assets: vec![AssetRef::new(
            AssetKind::Paper,
            AssetId::new("paper-a").expect("an id"),
        )],
        open_after_export: Some("/usr/bin/viewer".to_owned()),
        cache_max_age_days: d.cache_max_age_days + 1,
        ..d
    }
}

/// The settings a group stands for, as text to compare.
fn of(settings: &Settings, group: Group) -> String {
    let s = settings;
    match group {
        Group::General => format!(
            "{:?}",
            (
                s.language,
                s.units,
                s.check_before_export,
                &s.default_press,
                &s.default_paper,
                &s.recent_files,
            )
        ),
        Group::Appearance => format!(
            "{:?}",
            (
                s.theme,
                &s.accent,
                s.density,
                s.ui_scale.to_bits(),
                s.ruler_origin,
                s.reduce_motion
            )
        ),
        Group::Shortcuts => format!("{:?}", s.keymap),
        Group::Checks => format!("{:?}", s.severity_overrides),
        Group::History => format!(
            "{:?}",
            (
                s.history_memory_mb,
                s.history_max_steps,
                s.render_cache_mb,
                s.disk_cache_mb,
                s.cache_max_age_days
            )
        ),
        Group::Updates => format!("{:?}", s.update_check),
        Group::Library | Group::Workspaces | Group::Backup => String::new(),
    }
}

#[test]
fn the_names_of_the_groups_are_unique_and_found_again() {
    let mut seen = Vec::new();
    for g in Group::ALL {
        assert_eq!(Group::parse(g.slug()), Some(g));
        assert!(!seen.contains(&g.slug()), "{} twice", g.slug());
        seen.push(g.slug());
    }
    assert_eq!(Group::parse("nothing"), None);
    assert_eq!(Group::default(), Group::General);
}

#[test]
fn every_group_has_fields_and_every_field_a_group_of_the_list() {
    for g in Group::ALL {
        assert!(
            Field::ALL.iter().any(|f| f.group() == g),
            "{} has no field",
            g.slug()
        );
    }
    for f in Field::ALL {
        assert!(Group::ALL.contains(&f.group()));
    }
}

#[test]
fn all_texts_of_the_page_exist_in_both_languages() {
    for lang in [Lang::De, Lang::En] {
        let texts = Texts::new(lang);
        for g in Group::ALL {
            assert!(texts.has(&g.title_key()), "{lang:?}: {}", g.title_key());
        }
        for f in Field::ALL {
            assert!(texts.has(f.label_key()), "{lang:?}: {}", f.label_key());
            for word in f.words() {
                assert!(texts.has(word), "{lang:?}: {word}");
            }
        }
        // The table of the findings shows the text of every one of them.
        for code in IssueCode::ALL {
            assert!(
                texts.has(&code.message_id()),
                "{lang:?}: {}",
                code.message_id()
            );
        }
    }
}

#[test]
fn a_group_reset_leaves_the_other_groups_alone() {
    let default = Settings::default();
    for g in Group::ALL {
        let mut s = changed();
        let has = g.reset(&mut s);
        assert_eq!(
            has,
            !matches!(g, Group::Library | Group::Workspaces | Group::Backup)
        );
        for other in Group::ALL {
            let wanted = if other == g && has {
                // "Recent files" have their own button and stay.
                if g == Group::General {
                    continue;
                }
                of(&default, other)
            } else {
                of(&changed(), other)
            };
            assert_eq!(
                of(&s, other),
                wanted,
                "reset {}: {}",
                g.slug(),
                other.slug()
            );
        }
        // What belongs to no group is never touched.
        assert_eq!(s.pinned_commands, changed().pinned_commands);
    }
}

#[test]
fn resetting_the_general_group_keeps_the_recent_files() {
    let mut s = changed();
    Group::General.reset(&mut s);
    assert_eq!(s.recent_files, changed().recent_files);
    assert_eq!(s.units, Settings::default().units);
    assert_eq!(s.default_press, None);
}

#[test]
fn the_search_finds_by_label_group_and_extra_word_without_case_and_accents() {
    let en = Texts::new(Lang::En);
    let de = Texts::new(Lang::De);
    // By label.
    assert!(Field::DiskCache.matches(&en, &fold("tile cache")));
    // By the title of the group: all fields of it.
    assert!(Field::HistorySteps.matches(&en, &fold("history and memory")));
    assert!(Field::RenderCache.matches(&de, &fold("SPEICHER")));
    // By a word of the section: the ruler corner is part of the field of the ruler.
    assert!(Field::RulerOrigin.matches(&en, &fold("zero point")));
    assert!(Field::RulerOrigin.matches(&de, &fold("Nullpunkt")));
    // Accents do not matter.
    assert!(Field::Severity.matches(&de, &fold("prufung")));
    // And what is not there is not found.
    assert!(!Field::Units.matches(&en, &fold("tile cache")));
}

#[test]
fn the_places_of_values_in_a_finding_become_dots() {
    assert_eq!(
        without_values("Sheet { $sheet } is { $width } wide"),
        "Sheet … is … wide"
    );
    assert_eq!(without_values("{ NUMBER($n) } pages"), "… pages");
    assert_eq!(without_values("Nothing to fill"), "Nothing to fill");
    assert_eq!(without_values("Open { $a } {"), "Open … …");
}

#[test]
fn whole_numbers_from_the_fields_are_clamped() {
    assert_eq!(whole(12.4), 12);
    assert_eq!(whole(12.5), 13);
    assert_eq!(whole(-3.0), 0);
    assert_eq!(whole(f64::NAN), 0);
    assert_eq!(whole(f64::INFINITY), 0);
    assert_eq!(whole(1e12), u32::MAX);
}
