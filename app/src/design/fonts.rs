// SPDX-License-Identifier: GPL-3.0-or-later

//! Bundled fonts (`docs/specs/ui/shell.md` 12.1): Inter for the interface, Inter SemiBold as
//! its own family (ADR-0013), JetBrains Mono for expressions, templates and file name patterns.
//!
//! No system font is used, so the real window and the test snapshots look the same on every
//! system. Sources and licences: `resources/fonts/README.md`.

use std::sync::Arc;

use egui::{Context, FontData, FontDefinitions, FontFamily};

use super::tokens::semibold;

const INTER: &[u8] = include_bytes!("../../../resources/fonts/inter/Inter-Regular.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../../resources/fonts/inter/Inter-SemiBold.ttf");
const MONO: &[u8] =
    include_bytes!("../../../resources/fonts/jetbrains-mono/JetBrainsMono-Regular.ttf");

/// The font definitions of the shell.
///
/// Inter is the proportional and JetBrains Mono the monospace font, each with the other as
/// fallback (JetBrains Mono supplies the arrows `◂ ▸`). The semibold family is
/// [`semibold`].
#[must_use]
pub fn definitions() -> FontDefinitions {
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
        semibold(),
        family(&["Inter SemiBold", "Inter", "JetBrains Mono"]),
    );
    fonts
}

/// Installs the fonts of the shell into `ctx`.
pub fn install(ctx: &Context) {
    ctx.set_fonts(definitions());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_three_families_resolve_to_bundled_fonts_only() {
        let fonts = definitions();
        assert_eq!(fonts.font_data.len(), 3);
        for family in [FontFamily::Proportional, FontFamily::Monospace, semibold()] {
            let names = &fonts.families[&family];
            assert!(!names.is_empty());
            for name in names {
                assert!(fonts.font_data.contains_key(name), "{name} is not bundled");
            }
        }
        assert_eq!(fonts.families[&semibold()][0], "Inter SemiBold");
    }
}
