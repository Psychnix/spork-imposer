// SPDX-License-Identifier: GPL-3.0-or-later

//! Program settings (spec `session-rpc` 10), kept in `settings.json` in the configuration
//! folder. Fields a newer version wrote survive a save by this one.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use spork_model::AssetId;
use spork_model::library::AssetRef;

/// Language of the user interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    /// German.
    De,
    /// English.
    En,
}

/// Colour theme.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    /// Dark (default).
    #[default]
    Dark,
    /// Light.
    Light,
    /// Follows the operating system.
    System,
    /// High contrast.
    HighContrast,
}

/// One of the ten accent colours (`docs/specs/design-prototyp.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Accent {
    /// Lime.
    Lime,
    /// Orange.
    Orange,
    /// Light blue, default of the dark theme.
    LightBlue,
    /// Dark blue, default of the light theme.
    DarkBlue,
    /// Pink.
    Pink,
    /// Ochre.
    Ochre,
    /// Turquoise.
    Turquoise,
    /// Violet.
    Violet,
    /// Emerald.
    Emerald,
    /// Coral.
    Coral,
}

/// The accent colour, remembered per theme (7.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct Accents {
    /// In the dark theme.
    pub dark: Accent,
    /// In the light theme.
    pub light: Accent,
}

impl Default for Accents {
    fn default() -> Self {
        Self {
            dark: Accent::LightBlue,
            light: Accent::DarkBlue,
        }
    }
}

/// Spacing of the user interface.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Density {
    /// Tight.
    Compact,
    /// Normal (default).
    #[default]
    Standard,
}

/// Unit of lengths shown and typed.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Units {
    /// Millimetres (default).
    #[default]
    Mm,
    /// Centimetres.
    Cm,
    /// Inches.
    In,
    /// Points.
    Pt,
}

/// Keyboard shortcuts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Keymap {
    /// The standard keymap (default).
    #[default]
    Standard,
    /// Without single-key shortcuts.
    NoSingleKeys,
    /// A keymap file.
    File(String),
}

/// What the rulers measure from.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RulerBox {
    /// The sheet (default).
    #[default]
    Sheet,
    /// The plate.
    Plate,
    /// The printable area.
    Printable,
}

/// Which corner is zero.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RulerCorner {
    /// Bottom left (default).
    #[default]
    BottomLeft,
    /// Top left.
    TopLeft,
}

/// Origin of the rulers.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(default)]
pub struct RulerOrigin {
    /// Box measured from.
    #[serde(rename = "box")]
    pub area: RulerBox,
    /// Corner.
    pub corner: RulerCorner,
}

/// Severity a user gives an issue code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SeverityOverride {
    /// Error.
    Error,
    /// Warning.
    Warning,
    /// Information.
    Info,
    /// Not shown.
    Off,
}

/// The program settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct Settings {
    /// Language; `None` follows the system, else English.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<Language>,
    /// Theme.
    pub theme: Theme,
    /// Accent colour per theme.
    pub accent: Accents,
    /// Spacing.
    pub density: Density,
    /// Scale of the user interface, 0.8 to 2.0.
    pub ui_scale: f64,
    /// Units.
    pub units: Units,
    /// Keyboard shortcuts.
    pub keymap: Keymap,
    /// Origin of the rulers.
    pub ruler_origin: RulerOrigin,
    /// Movement is reduced: animations jump to their end (the 3D fold preview turns a page at once).
    pub reduce_motion: bool,
    /// Severity per issue code.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub severity_overrides: BTreeMap<String, SeverityOverride>,
    /// Check the job before an export.
    pub check_before_export: bool,
    /// Memory for the history of one document, in MiB.
    pub history_memory_mb: u32,
    /// Most steps of the history; `None` means no limit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history_max_steps: Option<u32>,
    /// Tile cache in memory, MiB.
    pub render_cache_mb: u32,
    /// Tile cache on disk, MiB.
    pub disk_cache_mb: u32,
    /// Look for updates (opt-in, ADR-0012).
    pub update_check: bool,
    /// Files opened last, newest first, at most [`RECENT_FILES`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recent_files: Vec<String>,
    /// Commands pinned in the command palette.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pinned_commands: Vec<String>,
    /// Press preselected for new jobs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_press: Option<AssetId>,
    /// Paper preselected for new jobs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_paper: Option<AssetId>,
    /// Library assets the user marked as favourites, in the order they were marked.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub favorite_assets: Vec<AssetRef>,
    /// Program that opens the files after an export (path of the application); `None` or
    /// empty means the files are not opened (`panels-domain` PD11). The session only keeps
    /// the value; the program that shows the files starts the application.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_after_export: Option<String>,
    /// Seconds between two recovery files of a changed document (`files.md` A3): 0 is off,
    /// else 15 to 3600.
    pub autosave_seconds: u32,
    /// Days a cache entry is kept after it was last read; 0 keeps it for good.
    pub cache_max_age_days: u32,
    /// Team folders of the library, lowest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub team_libraries: Vec<TeamLibrary>,
    /// Changed sources are read again without asking.
    pub reload_changed_sources: bool,
    /// The first start is done.
    pub first_run_done: bool,
}

/// A team folder of the library.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct TeamLibrary {
    /// Root of the folder.
    pub path: String,
    /// Whether the program may not write there.
    #[serde(default)]
    pub read_only: bool,
}

/// Most entries of [`Settings::recent_files`].
pub const RECENT_FILES: usize = 20;

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: None,
            theme: Theme::Dark,
            accent: Accents::default(),
            density: Density::Standard,
            ui_scale: 1.0,
            units: Units::Mm,
            keymap: Keymap::Standard,
            ruler_origin: RulerOrigin::default(),
            reduce_motion: false,
            severity_overrides: BTreeMap::new(),
            check_before_export: true,
            history_memory_mb: 256,
            history_max_steps: None,
            render_cache_mb: 512,
            disk_cache_mb: 2048,
            update_check: false,
            recent_files: Vec::new(),
            pinned_commands: Vec::new(),
            default_press: None,
            default_paper: None,
            favorite_assets: Vec::new(),
            open_after_export: None,
            autosave_seconds: 60,
            cache_max_age_days: 30,
            team_libraries: Vec::new(),
            reload_changed_sources: false,
            first_run_done: false,
        }
    }
}

impl Settings {
    /// The settings with values out of range brought into range.
    #[must_use]
    pub fn normalized(mut self) -> Self {
        self.ui_scale = if self.ui_scale.is_finite() {
            self.ui_scale.clamp(0.8, 2.0)
        } else {
            1.0
        };
        self.recent_files.truncate(RECENT_FILES);
        // An empty path is "off", written as no value.
        self.open_after_export = self
            .open_after_export
            .take()
            .filter(|program| !program.trim().is_empty());
        if self.autosave_seconds > 0 {
            self.autosave_seconds = self.autosave_seconds.clamp(15, 3600);
        }
        self
    }
}

/// Settings and the file they live in.
#[derive(Debug, Default)]
pub(crate) struct SettingsStore {
    path: Option<PathBuf>,
    settings: Settings,
    /// Fields of the file this version does not know.
    unknown: serde_json::Map<String, Value>,
}

/// Name of the settings file in the configuration folder.
pub const SETTINGS_FILE: &str = "settings.json";

impl SettingsStore {
    /// Reads `settings.json` from `dir`; a missing or unreadable file gives the defaults,
    /// and a field that cannot be read keeps its default.
    pub fn load(dir: &Path) -> Self {
        let path = dir.join(SETTINGS_FILE);
        let object = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|value| match value {
                Value::Object(map) => Some(map),
                _ => None,
            })
            .unwrap_or_default();
        let (settings, unknown) = read(object);
        Self {
            path: Some(path),
            settings,
            unknown,
        }
    }

    pub fn get(&self) -> &Settings {
        &self.settings
    }

    /// Replaces the settings and writes the file (atomically), keeping unknown fields.
    pub fn set(&mut self, settings: Settings) -> io::Result<()> {
        let settings = settings.normalized();
        if let Some(path) = &self.path {
            let mut object = match serde_json::to_value(&settings) {
                Ok(Value::Object(map)) => map,
                _ => serde_json::Map::new(),
            };
            for (key, value) in &self.unknown {
                object.entry(key.clone()).or_insert_with(|| value.clone());
            }
            let mut text =
                serde_json::to_string_pretty(&Value::Object(object)).map_err(io::Error::other)?;
            text.push('\n');
            write_atomic(path, text.as_bytes())?;
        }
        self.settings = settings;
        Ok(())
    }
}

/// Splits a settings object into the settings and the fields this version does not know.
/// Each known field is read on its own, so one bad value does not reset the others.
fn read(object: serde_json::Map<String, Value>) -> (Settings, serde_json::Map<String, Value>) {
    let known = match serde_json::to_value(Settings::default()) {
        Ok(Value::Object(map)) => map,
        _ => serde_json::Map::new(),
    };
    let mut settings = serde_json::Map::new();
    let mut unknown = serde_json::Map::new();
    for (key, value) in object {
        if known.contains_key(&key) || OPTIONAL.contains(&key.as_str()) {
            let mut one = serde_json::Map::new();
            one.insert(key.clone(), value.clone());
            if serde_json::from_value::<Settings>(Value::Object(one)).is_ok() {
                settings.insert(key, value);
            }
        } else {
            unknown.insert(key, value);
        }
    }
    let settings = serde_json::from_value::<Settings>(Value::Object(settings))
        .unwrap_or_default()
        .normalized();
    (settings, unknown)
}

/// Fields left out of the JSON when empty, so not in the defaults' object.
const OPTIONAL: [&str; 10] = [
    "language",
    "severity_overrides",
    "history_max_steps",
    "recent_files",
    "pinned_commands",
    "default_press",
    "default_paper",
    "favorite_assets",
    "open_after_export",
    "team_libraries",
];

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let store = SettingsStore::load(dir.path());
        assert_eq!(store.get(), &Settings::default());
    }

    #[test]
    fn unknown_fields_survive_and_bad_fields_fall_back() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join(SETTINGS_FILE),
            r#"{"theme": "light", "units": "furlong", "ui_scale": 9, "future": {"a": 1}}"#,
        )
        .unwrap();
        let mut store = SettingsStore::load(dir.path());
        assert_eq!(store.get().theme, Theme::Light);
        assert_eq!(store.get().units, Units::Mm);
        assert!((store.get().ui_scale - 2.0).abs() < f64::EPSILON);
        let mut settings = store.get().clone();
        settings.units = Units::Pt;
        store.set(settings).unwrap();
        let text = fs::read_to_string(dir.path().join(SETTINGS_FILE)).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["future"]["a"], 1);
        assert_eq!(value["units"], "pt");
        assert_eq!(SettingsStore::load(dir.path()).get(), store.get());
    }

    #[test]
    fn favourite_assets_are_kept_in_order_and_a_bad_entry_drops_only_the_list() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join(SETTINGS_FILE),
            r#"{"theme": "light", "favorite_assets": [
                {"kind": "paper", "id": "paper.coated-135"},
                {"kind": "press", "id": "press.digital-32x45"}]}"#,
        )
        .unwrap();
        let mut store = SettingsStore::load(dir.path());
        let ids: Vec<_> = store
            .get()
            .favorite_assets
            .iter()
            .map(|r| r.id.as_str().to_owned())
            .collect();
        assert_eq!(ids, ["paper.coated-135", "press.digital-32x45"]);
        // Written back as they are, and an empty list leaves the file again.
        let mut settings = store.get().clone();
        store.set(settings.clone()).unwrap();
        let text = fs::read_to_string(dir.path().join(SETTINGS_FILE)).unwrap();
        assert_eq!(SettingsStore::load(dir.path()).get(), store.get());
        assert!(text.contains("favorite_assets"));
        settings.favorite_assets.clear();
        store.set(settings).unwrap();
        let text = fs::read_to_string(dir.path().join(SETTINGS_FILE)).unwrap();
        assert!(!text.contains("favorite_assets"));

        // A list with a broken entry falls back to empty without touching the other fields.
        fs::write(
            dir.path().join(SETTINGS_FILE),
            r#"{"theme": "light", "favorite_assets": [{"kind": "paper"}]}"#,
        )
        .unwrap();
        let store = SettingsStore::load(dir.path());
        assert!(store.get().favorite_assets.is_empty());
        assert_eq!(store.get().theme, Theme::Light);
    }

    #[test]
    fn the_program_to_open_exports_with_is_optional_and_empty_means_off() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            SettingsStore::load(dir.path()).get().open_after_export,
            None
        );
        fs::write(
            dir.path().join(SETTINGS_FILE),
            r#"{"theme": "light", "open_after_export": "/usr/bin/viewer"}"#,
        )
        .unwrap();
        let mut store = SettingsStore::load(dir.path());
        assert_eq!(
            store.get().open_after_export.as_deref(),
            Some("/usr/bin/viewer")
        );
        // Written back as it is.
        let settings = store.get().clone();
        store.set(settings.clone()).unwrap();
        let text = fs::read_to_string(dir.path().join(SETTINGS_FILE)).unwrap();
        assert!(text.contains("\"open_after_export\": \"/usr/bin/viewer\""));
        assert_eq!(SettingsStore::load(dir.path()).get(), store.get());

        // Empty or blank turns it off and leaves the file.
        for off in [Some(String::new()), Some("  ".to_owned()), None] {
            let mut settings = settings.clone();
            settings.open_after_export = off;
            store.set(settings).unwrap();
            assert_eq!(store.get().open_after_export, None);
            let text = fs::read_to_string(dir.path().join(SETTINGS_FILE)).unwrap();
            assert!(!text.contains("open_after_export"));
        }

        // A value of the wrong type falls back to off without touching the other fields.
        fs::write(
            dir.path().join(SETTINGS_FILE),
            r#"{"theme": "light", "open_after_export": 5}"#,
        )
        .unwrap();
        let store = SettingsStore::load(dir.path());
        assert_eq!(store.get().open_after_export, None);
        assert_eq!(store.get().theme, Theme::Light);
    }
}
