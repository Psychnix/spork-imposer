// SPDX-License-Identifier: GPL-3.0-or-later

//! All German UI texts of the prototype in one place (later replaced by Fluent).

/// Title of the main window.
pub const WINDOW_TITLE: &str = "Spork Imposer – Toolkit-Spike (egui)";
/// Title of the second window.
pub const SECOND_TITLE: &str = "Spork Imposer – Bogen (Fenster 2)";
/// Button in the top bar that opens the palette.
pub const PALETTE_BUTTON: &str = "Suchen oder Befehl …  Strg+K";
/// Theme toggle button while the dark theme is active.
pub const THEME_TO_LIGHT: &str = "Hell";
/// Theme toggle button while the light theme is active.
pub const THEME_TO_DARK: &str = "Dunkel";
/// Name of the theme toggle for assistive technology.
pub const THEME_TOGGLE_NAME: &str = "Thema umschalten";
/// Accessible name of the sheet drawing area.
pub const SHEET_VIEW: &str = "Bogen-Ansicht";
/// Accessible name of the palette dialog.
pub const PALETTE_NAME: &str = "Befehlspalette";
/// Hint in the empty palette search field.
pub const PALETTE_HINT: &str = "Befehl oder Einstellung suchen …";
/// Accessible name of the palette search field.
pub const PALETTE_SEARCH: &str = "Befehl suchen";
/// Palette without hits.
pub const PALETTE_EMPTY: &str = "Keine Treffer";
/// Label of the gutter number field.
pub const GUTTER: &str = "Bundsteg";
/// Gutter outside the allowed range.
pub const GUTTER_RANGE: &str = "Der Bundsteg muss zwischen 0 und 50 mm liegen.";
/// Heading of the scale choice.
pub const UI_SCALE: &str = "UI-Skalierung";
/// Heading of the measurement area.
pub const MEASUREMENT: &str = "Messung";
/// Button that starts the measurement.
pub const START_MEASUREMENT: &str = "Messung starten (F9)";
/// Status while the measurement runs.
pub const MEASURING: &str = "Messung läuft …";
/// Selection line without selection.
pub const NO_SELECTION: &str = "Keine Auswahl";
/// Status before the loader reports anything.
pub const LOADER_WAITING: &str = "Vorschau: wird gestartet …";

/// Name of one placement in the list and the sheet.
#[must_use]
pub fn placement(index: usize, page: usize) -> String {
    format!("Nutzen {} – Seite {}", index + 1, page)
}

/// Path line of the inspector.
#[must_use]
pub fn path_line(selected: Option<usize>) -> String {
    match selected {
        Some(i) => format!("Bogen 1 › Nutzen {}", i + 1),
        None => "Bogen 1".to_owned(),
    }
}

/// Selected page line of the inspector.
#[must_use]
pub fn page_line(selected: Option<usize>) -> String {
    match selected {
        Some(i) => format!("Seite {}", i + 1),
        None => "Keine Seite gewählt".to_owned(),
    }
}

/// Short loader state for the top bar.
#[must_use]
pub fn loader_progress(loaded: usize, total: usize) -> String {
    format!("Vorschau: {loaded} von {total} Bildern")
}

/// Loader failure for the top bar.
#[must_use]
pub fn loader_failed(message: &str) -> String {
    format!("Vorschau nicht verfügbar: {message}")
}
