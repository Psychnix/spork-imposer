// SPDX-License-Identifier: GPL-3.0-or-later

//! German UI texts produced on the Rust side (the .slint texts are in `ui/strings.slint`).
//! Later replaced by Fluent.

/// Error below the gutter field for a value outside 0–50 mm.
pub const GUTTER_RANGE: &str = "Der Bundsteg muss zwischen 0 und 50 mm liegen.";

/// Inspector path line.
pub fn path_line(selected: Option<usize>) -> String {
    match selected {
        Some(i) => format!("Bogen 1 › Nutzen {}", i + 1),
        None => "Bogen 1".to_owned(),
    }
}

/// Inspector line for the page of the selected placement.
pub fn selected_line(selected: Option<usize>, page: Option<u32>) -> String {
    match (selected, page) {
        (Some(_), Some(page)) => format!("Ausgewählte Seite: {}", page + 1),
        (Some(i), None) => format!("Ausgewählte Seite: {}", i + 1),
        (None, _) => "Keine Seite ausgewählt".to_owned(),
    }
}

/// Label of a placement in the page list.
pub fn page_row(slot: usize, page: u32) -> String {
    format!("Nutzen {} – Seite {}", slot + 1, page + 1)
}

/// Accessible name of a cell on the sheet.
pub fn cell_label(slot: usize) -> String {
    format!("Nutzen {}", slot + 1)
}

/// Placeholder text of a cell without thumbnail.
pub fn placeholder(page: u32) -> String {
    format!("Seite {}", page + 1)
}

/// Status line while the loader runs.
pub fn status_loading(done: usize, total: usize) -> String {
    format!("Vorschau: {done} von {total} geladen")
}

/// Status line when the loader has finished.
pub fn status_ready(total: usize) -> String {
    format!("Vorschau: {total} Seiten geladen")
}

/// Status line when the loader failed.
pub fn status_failed(message: &str) -> String {
    format!("Vorschau nicht verfügbar: {message}")
}

/// Status line before the first loader event.
pub const STATUS_STARTING: &str = "Vorschau: starte …";

/// Status line while a measurement runs.
pub const STATUS_MEASURING: &str = "Messung läuft …";
