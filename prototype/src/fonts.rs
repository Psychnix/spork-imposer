// SPDX-License-Identifier: GPL-3.0-or-later

//! Bundled fonts (spec section 1): Inter for the interface, JetBrains Mono for expressions
//! and file name patterns. No system font is used, so the real window and the test
//! snapshots look the same on every system. Sources and licences: `resources/fonts/README.md`.

use std::sync::Arc;

use egui::{Context, FontData, FontDefinitions, FontFamily};

const INTER: &[u8] = include_bytes!("../../resources/fonts/inter/Inter-Regular.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../resources/fonts/inter/Inter-SemiBold.ttf");
const MONO: &[u8] =
    include_bytes!("../../resources/fonts/jetbrains-mono/JetBrainsMono-Regular.ttf");

/// Makes Inter the proportional and JetBrains Mono the monospace font, each with the other as
/// fallback (JetBrains Mono supplies the arrows `◂ ▸`). Registers the semibold family.
pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::empty();
    for (name, bytes) in [
        ("Inter", INTER),
        ("Inter SemiBold", INTER_SEMIBOLD),
        ("JetBrains Mono", MONO),
    ] {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    }
    let family = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    fonts.families.insert(
        FontFamily::Proportional,
        family(&["Inter", "JetBrains Mono"]),
    );
    fonts
        .families
        .insert(FontFamily::Monospace, family(&["JetBrains Mono", "Inter"]));
    fonts.families.insert(
        crate::tokens::semibold(),
        family(&["Inter SemiBold", "Inter", "JetBrains Mono"]),
    );
    ctx.set_fonts(fonts);
}
