// SPDX-License-Identifier: GPL-3.0-or-later

//! The panels of the shell (spec `shell.md` 3; one folder per panel). The tasks panel belongs to
//! M7; the others come with M9 and M10. Until the docks exist (M7d) the shell shows the panels
//! that exist in a host of its own.

pub mod tasks;

/// The ids of the panels that exist, as in `window.panel { panel }`.
pub const IDS: &[&str] = &[tasks::ID];

/// Fluent id of the title of a panel.
#[must_use]
pub fn title_key(id: &str) -> String {
    format!("panel-{id}")
}
