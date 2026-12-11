// SPDX-License-Identifier: GPL-3.0-or-later

//! The colours of the overlays (spec `canvas.md` 4.4). They lie on paper and are the same in
//! every look; the user can change each of them later in the settings (`Settings.canvas_colors`,
//! name to `#rrggbb`).

use egui::Color32;

use super::window::Overlay;

/// The colour of each overlay that has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colours {
    /// `canvas-overlay-bleed`.
    pub bleed: Color32,
    /// `canvas-overlay-cut`.
    pub cut: Color32,
    /// `canvas-overlay-fold`.
    pub fold: Color32,
    /// `canvas-overlay-printable`.
    pub printable: Color32,
    /// `canvas-overlay-gripper`.
    pub gripper: Color32,
    /// `canvas-overlay-guide`.
    pub guide: Color32,
    /// `canvas-overlay-creep`.
    pub creep: Color32,
}

impl Default for Colours {
    fn default() -> Self {
        Self {
            bleed: Color32::from_rgb(0xcc, 0x79, 0xa7),
            cut: Color32::from_rgb(0x00, 0x72, 0xb2),
            fold: Color32::from_rgb(0xd5, 0x5e, 0x00),
            printable: Color32::from_rgb(0x00, 0x9e, 0x73),
            gripper: Color32::from_rgb(0xe6, 0x9f, 0x00),
            guide: Color32::from_rgb(0x56, 0xb4, 0xe9),
            creep: Color32::from_rgb(0xcc, 0x79, 0xa7),
        }
    }
}

impl Colours {
    /// The Fluent id of the colour of `overlay` in the settings, if it has one.
    #[must_use]
    pub fn token(overlay: Overlay) -> Option<&'static str> {
        Some(match overlay {
            Overlay::Bleed => "canvas-overlay-bleed",
            Overlay::CutLines => "canvas-overlay-cut",
            Overlay::FoldLines => "canvas-overlay-fold",
            Overlay::Printable => "canvas-overlay-printable",
            Overlay::Gripper => "canvas-overlay-gripper",
            Overlay::Guides => "canvas-overlay-guide",
            Overlay::Creep => "canvas-overlay-creep",
            _ => return None,
        })
    }

    /// Sets a colour by its token name from `#rrggbb`; unknown names and bad values are
    /// ignored, so a damaged settings file cannot break the canvas.
    pub fn set(&mut self, token: &str, hex: &str) {
        let Some(colour) = parse_hex(hex) else {
            return;
        };
        match token {
            "canvas-overlay-bleed" => self.bleed = colour,
            "canvas-overlay-cut" => self.cut = colour,
            "canvas-overlay-fold" => self.fold = colour,
            "canvas-overlay-printable" => self.printable = colour,
            "canvas-overlay-gripper" => self.gripper = colour,
            "canvas-overlay-guide" => self.guide = colour,
            "canvas-overlay-creep" => self.creep = colour,
            _ => {}
        }
    }
}

/// `#rrggbb` as a colour.
fn parse_hex(hex: &str) -> Option<Color32> {
    let digits = hex.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
    Some(Color32::from_rgb(channel(0)?, channel(2)?, channel(4)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_the_colours_of_the_spec() {
        let c = Colours::default();
        assert_eq!(c.bleed, Color32::from_rgb(0xcc, 0x79, 0xa7));
        assert_eq!(c.cut, Color32::from_rgb(0x00, 0x72, 0xb2));
        assert_eq!(c.guide, Color32::from_rgb(0x56, 0xb4, 0xe9));
    }

    #[test]
    fn a_colour_changes_by_its_token_and_a_bad_value_is_ignored() {
        let mut c = Colours::default();
        c.set("canvas-overlay-cut", "#102030");
        assert_eq!(c.cut, Color32::from_rgb(0x10, 0x20, 0x30));
        c.set("canvas-overlay-cut", "102030");
        c.set("canvas-overlay-cut", "#12");
        c.set("canvas-overlay-cut", "#zzzzzz");
        c.set("canvas-overlay-unknown", "#ffffff");
        assert_eq!(c.cut, Color32::from_rgb(0x10, 0x20, 0x30));
    }

    #[test]
    fn only_the_overlays_with_a_line_have_a_token() {
        assert_eq!(Colours::token(Overlay::Bleed), Some("canvas-overlay-bleed"));
        assert_eq!(Colours::token(Overlay::Folios), None);
        assert_eq!(Colours::token(Overlay::Rulers), None);
    }
}
