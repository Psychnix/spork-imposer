// SPDX-License-Identifier: GPL-3.0-or-later

//! Bundled fonts (plan 7.9): Inter for the interface, JetBrains Mono for expressions.
//!
//! No system font is used, so text looks the same on every system and the test snapshots
//! match across Linux, Windows and macOS. Sources and licences: `resources/fonts/README.md`.

use std::sync::Arc;

use egui::{Context, FontData, FontDefinitions, FontFamily};

const INTER: &[u8] = include_bytes!("../../../resources/fonts/inter/Inter-Regular.ttf");
const MONO: &[u8] =
    include_bytes!("../../../resources/fonts/jetbrains-mono/JetBrainsMono-Regular.ttf");

/// Makes Inter the proportional and JetBrains Mono the monospace font, each with the
/// other as fallback.
pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::empty();
    fonts
        .font_data
        .insert("Inter".to_owned(), Arc::new(FontData::from_static(INTER)));
    fonts.font_data.insert(
        "JetBrains Mono".to_owned(),
        Arc::new(FontData::from_static(MONO)),
    );
    fonts.families.insert(
        FontFamily::Proportional,
        vec!["Inter".to_owned(), "JetBrains Mono".to_owned()],
    );
    fonts.families.insert(
        FontFamily::Monospace,
        vec!["JetBrains Mono".to_owned(), "Inter".to_owned()],
    );
    ctx.set_fonts(fonts);
}
