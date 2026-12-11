// SPDX-License-Identifier: GPL-3.0-or-later

//! The design system of the shell (`docs/specs/ui/shell.md` section 12): tokens, looks,
//! fonts and the application of all of that to the egui style.
//!
//! Panels read colours, sizes and spacing from here and never use literals.

mod appearance;
#[cfg(test)]
mod colour_math;
pub mod fonts;
pub mod icons;
pub mod tokens;

pub use appearance::{Appearance, apply, current, current_appearance, sync};
pub use tokens::{
    ACCENTS, AccentColours, Look, Status, Tokens, accent_name_key, base_status, chrome,
    density_name_key, effective_status, padding, radius, row_height, semibold, semibold_font, size,
    space,
};
