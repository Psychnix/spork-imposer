// SPDX-License-Identifier: GPL-3.0-or-later

//! What restoring the settings takes over (`docs/specs/ui/files.md` 11, 11.1), and the ids of
//! assets that are saved as copies.

use std::collections::BTreeSet;

use serde_json::Value;
use spork_model::{AssetId, AssetKind};
use spork_session::Settings;

/// The settings of a backup. A field with a value this program does not know keeps its default,
/// without losing the others; `None` when it is not an object.
#[must_use]
pub fn read_settings(text: &str) -> Option<Settings> {
    let Value::Object(saved) = serde_json::from_str::<Value>(text).ok()? else {
        return None;
    };
    let mut merged = serde_json::to_value(Settings::default()).ok()?;
    for (key, value) in saved {
        let mut next = merged.clone();
        next.as_object_mut()?.insert(key, value);
        if serde_json::from_value::<Settings>(next.clone()).is_ok() {
            merged = next;
        }
    }
    serde_json::from_value(merged).ok()
}

/// The settings to set: `saved` on top of `current`. The recent files stay. Without `machine`,
/// the values of this computer stay: the team folders, the sizes of the caches and a default
/// press or paper that `known` does not have here.
#[must_use]
pub fn merge(
    current: &Settings,
    saved: &Settings,
    machine: bool,
    known: impl Fn(AssetKind, &AssetId) -> bool,
) -> Settings {
    let mut out = saved.clone();
    out.recent_files.clone_from(&current.recent_files);
    if !machine {
        out.team_libraries.clone_from(&current.team_libraries);
        out.render_cache_mb = current.render_cache_mb;
        out.disk_cache_mb = current.disk_cache_mb;
        if saved
            .default_press
            .as_ref()
            .is_some_and(|id| !known(AssetKind::Press, id))
        {
            out.default_press.clone_from(&current.default_press);
        }
        if saved
            .default_paper
            .as_ref()
            .is_some_and(|id| !known(AssetKind::Paper, id))
        {
            out.default_paper.clone_from(&current.default_paper);
        }
    }
    out
}

/// The first of `<id>-kopie`, `<id>-kopie-2` … that is not `taken`.
#[must_use]
pub fn copy_id(id: &AssetId, taken: &BTreeSet<AssetId>) -> Option<AssetId> {
    // An id has at most 128 characters; keep room for the suffix.
    let base = &id.as_str()[..id.as_str().len().min(115)];
    (1..10_000)
        .map(|n| match n {
            1 => format!("{base}-kopie"),
            n => format!("{base}-kopie-{n}"),
        })
        .filter_map(|id| AssetId::new(id).ok())
        .find(|candidate| !taken.contains(candidate))
}

#[cfg(test)]
mod tests {
    use super::*;
    use spork_session::TeamLibrary;

    fn id(text: &str) -> AssetId {
        AssetId::new(text).expect("an id")
    }

    fn saved() -> Settings {
        Settings {
            ui_scale: 1.5,
            render_cache_mb: 1234,
            disk_cache_mb: 99,
            recent_files: vec!["theirs".into()],
            team_libraries: vec![TeamLibrary {
                path: "/theirs".into(),
                read_only: false,
            }],
            default_press: Some(id("their-press")),
            default_paper: Some(id("known-paper")),
            ..Settings::default()
        }
    }

    fn current() -> Settings {
        Settings {
            recent_files: vec!["mine".into()],
            default_press: Some(id("my-press")),
            ..Settings::default()
        }
    }

    #[test]
    fn machine_values_stay_without_the_tick() {
        let out = merge(&current(), &saved(), false, |_, i| {
            i.as_str() == "known-paper"
        });
        assert!((out.ui_scale - 1.5).abs() < f64::EPSILON);
        assert_eq!(out.recent_files, ["mine"]);
        assert!(out.team_libraries.is_empty());
        assert_eq!(out.render_cache_mb, current().render_cache_mb);
        assert_eq!(out.disk_cache_mb, current().disk_cache_mb);
        assert_eq!(out.default_press, Some(id("my-press")));
        assert_eq!(out.default_paper, Some(id("known-paper")));
    }

    #[test]
    fn with_the_tick_everything_but_the_recent_files_is_taken() {
        let out = merge(&current(), &saved(), true, |_, _| false);
        let mut wanted = saved();
        wanted.recent_files = vec!["mine".into()];
        assert_eq!(out, wanted);
    }

    #[test]
    fn a_field_with_an_unknown_value_keeps_its_default_alone() {
        let text = r#"{"theme":"sepia","units":"pt","new_thing":1}"#;
        let read = read_settings(text).expect("read");
        assert_eq!(read.theme, Settings::default().theme);
        assert_eq!(read.units, spork_session::Units::Pt);
        assert!(read_settings("[1]").is_none());
    }

    #[test]
    fn copies_take_the_first_free_number() {
        let taken: BTreeSet<AssetId> = [id("a-kopie"), id("a-kopie-2")].into();
        assert_eq!(copy_id(&id("a"), &taken), Some(id("a-kopie-3")));
        assert_eq!(copy_id(&id("b"), &taken), Some(id("b-kopie")));
    }
}
