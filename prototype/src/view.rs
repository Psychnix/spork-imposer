// SPDX-License-Identifier: GPL-3.0-or-later

//! View state of the canvas: view modes, overlays and overlay presets (`canvas.md` 2 and 4).

use crate::lang::tr;

/// The view modes (`view.mode.*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewMode {
    /// Active sheet.
    #[default]
    Sheet,
    /// All sheets as a grid.
    Overview,
    /// Reading view.
    Reader,
    /// Imposition scheme (wireframe).
    Scheme,
    /// Output preview.
    OutputPreview,
    /// Separations (placeholder).
    Separations,
    /// 3D fold preview.
    ThreeD,
}

impl ViewMode {
    /// All modes in key order `1`..`7`.
    pub const ALL: [Self; 7] = [
        Self::Sheet,
        Self::Overview,
        Self::Reader,
        Self::Scheme,
        Self::OutputPreview,
        Self::Separations,
        Self::ThreeD,
    ];

    /// Command id suffix after `view.mode.`.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Sheet => "sheet",
            Self::Overview => "overview",
            Self::Reader => "reader",
            Self::Scheme => "scheme",
            Self::OutputPreview => "output_preview",
            Self::Separations => "separations",
            Self::ThreeD => "3d",
        }
    }

    /// Display name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Sheet => tr("Bogen", "Sheet"),
            Self::Overview => tr("Übersicht", "Overview"),
            Self::Reader => tr("Leseansicht", "Reading view"),
            Self::Scheme => tr("Ausschießmuster", "Imposition scheme"),
            Self::OutputPreview => tr("Ausgabevorschau", "Output preview"),
            Self::Separations => tr("Separationen", "Separations"),
            Self::ThreeD => tr("3D", "3D"),
        }
    }
}

/// The overlays (`view.overlay.<name>`), in the order of `canvas.md` 4.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overlay {
    /// Page images (off: wireframe).
    Thumbnails,
    /// Folio and source page.
    Folios,
    /// Bleed outline.
    Bleed,
    /// Dimensions.
    Dimensions,
    /// Cut lines.
    CutLines,
    /// Fold lines.
    FoldLines,
    /// Marks.
    Marks,
    /// Printable area and plate.
    Printable,
    /// Gripper margin and side lay.
    Gripper,
    /// Grain direction.
    Grain,
    /// Creep arrows.
    Creep,
    /// Head triangles.
    Head,
    /// Rulers.
    Rulers,
    /// Guides.
    Guides,
    /// Grid.
    Grid,
    /// Check badges.
    Issues,
    /// Mini navigator.
    Navigator,
}

impl Overlay {
    /// All overlays.
    pub const ALL: [Self; 17] = [
        Self::Thumbnails,
        Self::Folios,
        Self::Bleed,
        Self::Dimensions,
        Self::CutLines,
        Self::FoldLines,
        Self::Marks,
        Self::Printable,
        Self::Gripper,
        Self::Grain,
        Self::Creep,
        Self::Head,
        Self::Rulers,
        Self::Guides,
        Self::Grid,
        Self::Issues,
        Self::Navigator,
    ];

    fn bit(self) -> u32 {
        1 << (self as u32)
    }

    /// The `<name>` of `view.overlay.<name>`.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Thumbnails => "thumbnails",
            Self::Folios => "folios",
            Self::Bleed => "bleed",
            Self::Dimensions => "dimensions",
            Self::CutLines => "cut_lines",
            Self::FoldLines => "fold_lines",
            Self::Marks => "marks",
            Self::Printable => "printable",
            Self::Gripper => "gripper",
            Self::Grain => "grain",
            Self::Creep => "creep",
            Self::Head => "head",
            Self::Rulers => "rulers",
            Self::Guides => "guides",
            Self::Grid => "grid",
            Self::Issues => "issues",
            Self::Navigator => "navigator",
        }
    }

    /// Display name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Thumbnails => tr("Seitenbilder", "Page images"),
            Self::Folios => tr("Folios", "Folios"),
            Self::Bleed => tr("Anschnitt", "Bleed"),
            Self::Dimensions => tr("Maße", "Dimensions"),
            Self::CutLines => tr("Schnittlinien", "Cut lines"),
            Self::FoldLines => tr("Falzlinien", "Fold lines"),
            Self::Marks => tr("Marken", "Marks"),
            Self::Printable => tr("Druckbarer Bereich", "Printable area"),
            Self::Gripper => tr("Greiferrand", "Gripper margin"),
            Self::Grain => tr("Laufrichtung", "Grain direction"),
            Self::Creep => tr("Bundzuwachs", "Creep"),
            Self::Head => tr("Kopfmarkierung", "Head marks"),
            Self::Rulers => tr("Lineale", "Rulers"),
            Self::Guides => tr("Hilfslinien", "Guides"),
            Self::Grid => tr("Raster", "Grid"),
            Self::Issues => tr("Prüfmeldungen", "Check messages"),
            Self::Navigator => tr("Mini-Navigator", "Mini navigator"),
        }
    }
}

/// A set of overlays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Overlays(u32);

/// The overlay presets (`view.overlay_preset.*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    /// Minimal.
    Minimal,
    /// Standard (default).
    Standard,
    /// All overlays.
    All,
}

impl Preset {
    /// All presets.
    pub const ALL: [Self; 3] = [Self::Minimal, Self::Standard, Self::All];

    /// Suffix of `view.overlay_preset.<id>`.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Minimal => "minimal",
            Self::Standard => "standard",
            Self::All => "all",
        }
    }

    /// Display name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Minimal => tr("Minimal", "Minimal"),
            Self::Standard => tr("Standard", "Standard"),
            Self::All => tr("Alle", "All"),
        }
    }
}

impl Overlays {
    /// The empty set.
    pub const NONE: Self = Self(0);

    /// The overlays of a preset.
    #[must_use]
    pub fn preset(preset: Preset) -> Self {
        use Overlay::{
            Bleed, CutLines, Dimensions, FoldLines, Folios, Gripper, Guides, Head, Issues, Marks,
            Navigator, Printable, Rulers, Thumbnails,
        };
        let minimal = [Thumbnails, Marks, Guides, Rulers];
        let standard = [
            Folios, Bleed, CutLines, FoldLines, Printable, Gripper, Head, Issues, Dimensions,
            Navigator,
        ];
        let mut set = Self::NONE;
        match preset {
            Preset::Minimal => minimal.iter().for_each(|o| set.insert(*o)),
            Preset::Standard => minimal
                .iter()
                .chain(standard.iter())
                .for_each(|o| set.insert(*o)),
            Preset::All => Overlay::ALL.iter().for_each(|o| set.insert(*o)),
        }
        set
    }

    /// Whether an overlay is on.
    #[must_use]
    pub fn contains(self, overlay: Overlay) -> bool {
        self.0 & overlay.bit() != 0
    }

    /// Switches an overlay on.
    pub fn insert(&mut self, overlay: Overlay) {
        self.0 |= overlay.bit();
    }

    /// Toggles an overlay.
    pub fn toggle(&mut self, overlay: Overlay) {
        self.0 ^= overlay.bit();
    }

    /// The preset this set equals, if any ("Eigene" otherwise).
    #[must_use]
    pub fn matching_preset(self) -> Option<Preset> {
        Preset::ALL
            .into_iter()
            .find(|p| Self::preset(*p) == self)
    }

    /// Header label: the preset name or "Eigene".
    #[must_use]
    pub fn label(self) -> &'static str {
        self.matching_preset()
            .map_or(tr("Eigene", "Custom"), Preset::name)
    }
}

impl Default for Overlays {
    fn default() -> Self {
        Self::preset(Preset::Standard)
    }
}

/// The side arrangement of the canvas (`view.side.*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Arrange {
    /// Front only.
    #[default]
    Front,
    /// Back only.
    Back,
    /// Front and back next to each other at the same scale.
    SideBySide,
    /// Back shown faintly through the front.
    SeeThrough,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_match_the_spec() {
        assert_eq!(Overlays::preset(Preset::Minimal).0.count_ones(), 4);
        assert_eq!(Overlays::preset(Preset::Standard).0.count_ones(), 14);
        assert_eq!(Overlays::preset(Preset::All).0.count_ones(), 17);
        assert_eq!(Overlays::default().label(), Preset::Standard.name());
        let mut custom = Overlays::default();
        custom.toggle(Overlay::Grid);
        assert_eq!(custom.matching_preset(), None);
    }
}
