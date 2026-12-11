// SPDX-License-Identifier: GPL-3.0-or-later

//! Design tokens (`docs/specs/design-prototyp.md` section 2, `docs/specs/ui/shell.md` 12.1):
//! colours of the three looks, spacing, radii, type sizes and chrome heights.
//!
//! Panels take colours only from [`Tokens`], never as literals.

use egui::{Color32, FontFamily, FontId};
use spork_session::{Accent, Density, Theme};

/// The look a [`Theme`] resolves to. `System` is resolved before the tokens are chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Look {
    /// Dark (default).
    #[default]
    Dark,
    /// Light.
    Light,
    /// High contrast: black surfaces, white text, wide focus ring.
    HighContrast,
}

impl Look {
    /// Resolves a theme setting. `system` is the theme the operating system reports
    /// (`egui::Context::system_theme`); without a report, dark is used.
    #[must_use]
    pub fn resolve(theme: Theme, system: Option<egui::Theme>) -> Self {
        match theme {
            Theme::Dark => Self::Dark,
            Theme::Light => Self::Light,
            Theme::HighContrast => Self::HighContrast,
            Theme::System => match system {
                Some(egui::Theme::Light) => Self::Light,
                Some(egui::Theme::Dark) | None => Self::Dark,
            },
        }
    }

    /// Whether egui's dark visuals are the base (dark and high contrast).
    #[must_use]
    pub fn is_dark(self) -> bool {
        self != Self::Light
    }

    /// Part of the snapshot file names.
    #[must_use]
    pub fn slug(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::HighContrast => "contrast",
        }
    }

    /// All looks.
    pub const ALL: [Self; 3] = [Self::Dark, Self::Light, Self::HighContrast];

    /// The Fluent message of the name of the look (`ui.ftl`).
    #[must_use]
    pub fn name_key(self) -> &'static str {
        match self {
            Self::Dark => "ui-look-dark",
            Self::Light => "ui-look-light",
            Self::HighContrast => "ui-look-contrast",
        }
    }

    /// The accent that the settings keep for this look (high contrast uses the dark one).
    #[must_use]
    pub fn accent_of(self, accents: spork_session::Accents) -> Accent {
        match self {
            Self::Light => accents.light,
            Self::Dark | Self::HighContrast => accents.dark,
        }
    }

    /// Width of the focus ring in points.
    #[must_use]
    pub fn focus_width(self) -> f32 {
        if self == Self::HighContrast { 3.0 } else { 2.0 }
    }
}

/// Spacing scale, 4 px grid.
pub mod space {
    /// 4 px.
    pub const S1: f32 = 4.0;
    /// 8 px.
    pub const S2: f32 = 8.0;
    /// 12 px.
    pub const S3: f32 = 12.0;
    /// 16 px.
    pub const S4: f32 = 16.0;
    /// 24 px.
    pub const S6: f32 = 24.0;
    /// 32 px.
    pub const S8: f32 = 32.0;
}

/// Corner radii: fields and buttons 4, cards 6, overlays 8.
pub mod radius {
    /// Fields and buttons.
    pub const FIELD: u8 = 4;
    /// Cards.
    pub const CARD: u8 = 6;
    /// Overlays (palette, menus, hover cards).
    pub const OVERLAY: u8 = 8;
}

/// Type sizes (Inter): `text-xs` .. `text-xl`.
pub mod size {
    /// 11 px.
    pub const XS: f32 = 11.0;
    /// 12 px: field labels, tables.
    pub const SM: f32 = 12.0;
    /// 13 px: default.
    pub const MD: f32 = 13.0;
    /// 15 px: panel headings.
    pub const LG: f32 = 15.0;
    /// 18 px: quick start headings.
    pub const XL: f32 = 18.0;
}

/// Heights of the window chrome rows (`shell.md` section 1).
pub mod chrome {
    /// Title bar with the menu.
    pub const HEADER: f32 = 40.0;
    /// Document row.
    pub const DOC_ROW: f32 = 36.0;
    /// Workspace row.
    pub const WORKSPACE_ROW: f32 = 32.0;
    /// Tool options.
    pub const TOOL_OPTIONS: f32 = 32.0;
    /// Tool bar width.
    pub const TOOLBAR: f32 = 40.0;
    /// Status bar.
    pub const STATUS: f32 = 24.0;
    /// Smallest size of a click target.
    pub const TARGET: f32 = 24.0;
}

/// Row height of fields and list rows (`shell.md` 12.1): 28 px, compact 24 px.
#[must_use]
pub fn row_height(density: Density) -> f32 {
    match density {
        Density::Standard => 28.0,
        Density::Compact => chrome::TARGET,
    }
}

/// Inner padding of buttons and fields: `space-2`, compact `space-1`.
#[must_use]
pub fn padding(density: Density) -> f32 {
    match density {
        Density::Standard => space::S2,
        Density::Compact => space::S1,
    }
}

/// All colour tokens of one look, with the accent and the effective status colours resolved.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tokens {
    /// Window background, docks.
    pub surface_0: Color32,
    /// Panels.
    pub surface_1: Color32,
    /// Fields, cards.
    pub surface_2: Color32,
    /// Hover, selected row.
    pub surface_3: Color32,
    /// Decorative separators.
    pub border: Color32,
    /// Field borders and outlines (at least 3:1; 4.5:1 in high contrast).
    pub border_strong: Color32,
    /// Text.
    pub text_primary: Color32,
    /// Labels, hints.
    pub text_secondary: Color32,
    /// Focus ring, underline of active tabs, outline of the primary button (never text).
    pub accent: Color32,
    /// Fill of the primary button.
    pub accent_fill: Color32,
    /// Text on `accent_fill`.
    pub on_accent: Color32,
    /// Errors (effective colour: may be a fallback of the accent).
    pub danger: Color32,
    /// Warnings (effective colour).
    pub warning: Color32,
    /// Hints (effective colour).
    pub info: Color32,
    /// Success (effective colour).
    pub success: Color32,
    /// Canvas background (colour neutral).
    pub canvas_bg: Color32,
    /// Sheet.
    pub paper: Color32,
    /// Selection in the canvas.
    pub canvas_selection: Color32,
    /// Marks in register colour.
    pub register: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// The Fluent message of the name of an accent (`ui.ftl`).
#[must_use]
pub fn accent_name_key(accent: Accent) -> &'static str {
    match accent {
        Accent::Lime => "ui-accent-lime",
        Accent::Orange => "ui-accent-orange",
        Accent::LightBlue => "ui-accent-light-blue",
        Accent::DarkBlue => "ui-accent-dark-blue",
        Accent::Pink => "ui-accent-pink",
        Accent::Ochre => "ui-accent-ochre",
        Accent::Turquoise => "ui-accent-turquoise",
        Accent::Violet => "ui-accent-violet",
        Accent::Emerald => "ui-accent-emerald",
        Accent::Coral => "ui-accent-coral",
    }
}

/// The Fluent message of the name of a density (`ui.ftl`).
#[must_use]
pub fn density_name_key(density: Density) -> &'static str {
    match density {
        Density::Standard => "ui-density-standard",
        Density::Compact => "ui-density-compact",
    }
}

/// The ten accents in the order of the spec table.
pub const ACCENTS: [Accent; 10] = [
    Accent::Lime,
    Accent::Orange,
    Accent::LightBlue,
    Accent::DarkBlue,
    Accent::Pink,
    Accent::Ochre,
    Accent::Turquoise,
    Accent::Violet,
    Accent::Emerald,
    Accent::Coral,
];

/// The four status colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Errors.
    Danger,
    /// Warnings.
    Warning,
    /// Hints.
    Info,
    /// Success.
    Success,
}

impl Status {
    /// All status colours.
    pub const ALL: [Self; 4] = [Self::Danger, Self::Warning, Self::Info, Self::Success];
}

/// Colours of an accent (spec section 2). `Accent` itself lives in the session crate.
pub trait AccentColours {
    /// `(accent-fill, accent dark, accent light)` as in the spec table.
    fn values(self) -> (u32, u32, u32);
    /// `accent-fill`.
    fn fill(self) -> Color32;
    /// `accent` in a look. High contrast uses the dark value.
    fn line(self, look: Look) -> Color32;
    /// `on-accent`: text on the fill.
    fn on_fill(self) -> Color32;
    /// The status colour that this accent replaces (fallback pairs).
    fn fallback_status(self) -> Option<Status>;
    /// The fallback colour in a look (`None` when the accent has no fallback pair).
    fn fallback_colour(self, look: Look) -> Option<Color32>;
}

impl AccentColours for Accent {
    fn values(self) -> (u32, u32, u32) {
        match self {
            Self::Lime => (0xabe33b, 0xabe33b, 0x526d00),
            Self::Orange => (0xff9b42, 0xff9b42, 0xa34a00),
            Self::LightBlue => (0x78c7fa, 0x78c7fa, 0x1479a6),
            Self::DarkBlue => (0x2449a8, 0x839fff, 0x2449a8),
            Self::Pink => (0xf675ba, 0xf675ba, 0xa52772),
            Self::Ochre => (0xd6ac59, 0xd6ac59, 0x795a1c),
            Self::Turquoise => (0x4dd8ce, 0x4dd8ce, 0x006d68),
            Self::Violet => (0xba9af5, 0xba9af5, 0x6837a0),
            Self::Emerald => (0x56d590, 0x56d590, 0x146b42),
            Self::Coral => (0xff8279, 0xff8279, 0xae3b41),
        }
    }

    fn fill(self) -> Color32 {
        rgb(self.values().0)
    }

    fn line(self, look: Look) -> Color32 {
        match look {
            Look::Dark | Look::HighContrast => rgb(self.values().1),
            Look::Light => rgb(self.values().2),
        }
    }

    fn on_fill(self) -> Color32 {
        if self == Self::DarkBlue {
            rgb(0xffffff)
        } else {
            rgb(0x101010)
        }
    }

    fn fallback_status(self) -> Option<Status> {
        match self {
            Self::Emerald => Some(Status::Success),
            Self::Coral => Some(Status::Danger),
            Self::LightBlue => Some(Status::Info),
            Self::Ochre => Some(Status::Warning),
            _ => None,
        }
    }

    fn fallback_colour(self, look: Look) -> Option<Color32> {
        let (dark, light, contrast) = match self {
            Self::Emerald => (0xb0e04a, 0x4d6a00, 0xcdf27a),
            Self::Coral => (0xff70a6, 0x8f0046, 0xff9cc2),
            Self::LightBlue => (0xb092f7, 0x5b3bb0, 0xc9b3ff),
            Self::Ochre => (0xff8c1a, 0xa34a00, 0xffa64d),
            _ => return None,
        };
        Some(rgb(match look {
            Look::Dark => dark,
            Look::Light => light,
            Look::HighContrast => contrast,
        }))
    }
}

/// The accent a theme starts with (`Accents::default`).
#[must_use]
pub fn default_accent(look: Look) -> Accent {
    look.accent_of(spork_session::Accents::default())
}

/// The standard (non-fallback) status colour.
#[must_use]
pub fn base_status(look: Look, status: Status) -> Color32 {
    let (dark, light, contrast) = match status {
        Status::Danger => (0xff7b7b, 0xb42323, 0xff9a9a),
        Status::Warning => (0xf5c04f, 0x8a5a00, 0xffd36e),
        Status::Info => (0x6cbcff, 0x14679f, 0x8fd0ff),
        Status::Success => (0x4fd093, 0x157046, 0x6fe3ac),
    };
    rgb(match look {
        Look::Dark => dark,
        Look::Light => light,
        Look::HighContrast => contrast,
    })
}

/// The effective status colour of a look under an accent.
#[must_use]
pub fn effective_status(look: Look, accent: Accent, status: Status) -> Color32 {
    if accent.fallback_status() == Some(status)
        && let Some(c) = accent.fallback_colour(look)
    {
        return c;
    }
    base_status(look, status)
}

/// The tokens of a look under an accent (values from spec section 2).
#[must_use]
pub fn tokens(look: Look, accent: Accent) -> Tokens {
    let status = |s| effective_status(look, accent, s);
    let (surface_0, surface_1, surface_2, surface_3, border, border_strong) = match look {
        Look::Dark => (0x171717, 0x202020, 0x292929, 0x343434, 0x4c4c4c, 0x858585),
        Look::Light => (0xeeeeee, 0xffffff, 0xf5f5f5, 0xe6e6e6, 0xc8c8c8, 0x727272),
        Look::HighContrast => (0x000000, 0x0a0a0a, 0x141414, 0x1f1f1f, 0x9a9a9a, 0xffffff),
    };
    let (text_primary, text_secondary, canvas_bg) = match look {
        Look::Dark => (0xececec, 0xb0b0b0, 0x3c3c3c),
        Look::Light => (0x1c1c1c, 0x5c5c5c, 0x8c8c8c),
        Look::HighContrast => (0xffffff, 0xe0e0e0, 0x2a2a2a),
    };
    Tokens {
        surface_0: rgb(surface_0),
        surface_1: rgb(surface_1),
        surface_2: rgb(surface_2),
        surface_3: rgb(surface_3),
        border: rgb(border),
        border_strong: rgb(border_strong),
        text_primary: rgb(text_primary),
        text_secondary: rgb(text_secondary),
        accent: accent.line(look),
        accent_fill: accent.fill(),
        on_accent: accent.on_fill(),
        danger: status(Status::Danger),
        warning: status(Status::Warning),
        info: status(Status::Info),
        success: status(Status::Success),
        canvas_bg: rgb(canvas_bg),
        paper: rgb(0xffffff),
        canvas_selection: rgb(0x1f5fd6),
        register: rgb(0x000000),
    }
}

/// Name of the semibold family (weight 600).
#[must_use]
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

/// Font for sizes of the type scale in the semibold weight.
#[must_use]
pub fn semibold_font(size: f32) -> FontId {
    FontId::new(size, semibold())
}

#[cfg(test)]
mod tests {
    use super::super::colour_math::{contrast, delta_e00};
    use super::*;

    #[test]
    fn status_colours_hold_distance_and_contrast_for_every_accent_and_look() {
        let mut failures = Vec::new();
        for look in Look::ALL {
            // High contrast only promises contrast (spec 12.1); the colour distance rules
            // belong to the two ordinary looks.
            let distances = look != Look::HighContrast;
            let min_text = if distances { 4.5 } else { 7.0 };
            for accent in ACCENTS {
                let t = tokens(look, accent);
                let statuses = [
                    ("danger", t.danger),
                    ("warning", t.warning),
                    ("info", t.info),
                    ("success", t.success),
                ];
                for (name, colour) in statuses {
                    if distances {
                        for (against, other) in
                            [("accent", t.accent), ("accent-fill", t.accent_fill)]
                        {
                            let d = delta_e00(colour, other);
                            if d < 10.0 {
                                failures.push(format!(
                                    "{look:?} {accent:?}: {name} to {against} dE00 {d:.1} < 10"
                                ));
                            }
                        }
                    }
                    for (sname, surface) in [
                        ("surface-0", t.surface_0),
                        ("surface-1", t.surface_1),
                        ("surface-2", t.surface_2),
                        ("surface-3", t.surface_3),
                    ] {
                        let c = contrast(colour, surface);
                        if c < min_text {
                            failures.push(format!(
                                "{look:?} {accent:?}: {name} on {sname} contrast {c:.2} < {min_text}"
                            ));
                        }
                    }
                }
                for (i, (na, a)) in statuses.iter().enumerate() {
                    for (nb, b) in &statuses[i + 1..] {
                        let d = delta_e00(*a, *b);
                        if d < 15.0 {
                            failures.push(format!(
                                "{look:?} {accent:?}: {na} to {nb} dE00 {d:.1} < 15"
                            ));
                        }
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn text_and_accent_tokens_keep_their_contrast() {
        for look in Look::ALL {
            let high = look == Look::HighContrast;
            for accent in ACCENTS {
                let t = tokens(look, accent);
                for surface in [t.surface_0, t.surface_1, t.surface_2, t.surface_3] {
                    assert!(
                        contrast(t.text_primary, surface) >= if high { 7.0 } else { 10.0 },
                        "{look:?} text"
                    );
                    assert!(
                        contrast(t.text_secondary, surface) >= if high { 7.0 } else { 5.35 },
                        "{look:?} secondary text"
                    );
                    assert!(
                        contrast(t.border_strong, surface) >= if high { 4.5 } else { 3.0 },
                        "{look:?} border-strong"
                    );
                    if high {
                        assert!(contrast(t.border, surface) >= 4.5, "{look:?} border");
                        assert!(
                            contrast(t.accent, surface) >= 4.5,
                            "{look:?} {accent:?} accent line"
                        );
                    }
                }
                assert!(
                    contrast(t.on_accent, t.accent_fill) >= if high { 7.0 } else { 7.35 },
                    "{look:?} {accent:?} on-accent"
                );
            }
        }
    }

    #[test]
    fn high_contrast_surfaces_are_black_in_four_steps() {
        let t = tokens(Look::HighContrast, Accent::LightBlue);
        assert_eq!(t.surface_0, Color32::BLACK);
        let steps = [t.surface_0, t.surface_1, t.surface_2, t.surface_3];
        for pair in steps.windows(2) {
            assert!(
                pair[0].r() < pair[1].r(),
                "surfaces must rise in four steps"
            );
        }
        assert_eq!(t.text_primary, Color32::WHITE);
        assert_eq!(t.border_strong, Color32::WHITE);
        assert!((Look::HighContrast.focus_width() - 3.0).abs() < f32::EPSILON);
    }

    #[test]
    fn fallback_follows_the_accent() {
        let coral = effective_status(Look::Dark, Accent::Coral, Status::Danger);
        let orange = effective_status(Look::Dark, Accent::Orange, Status::Danger);
        assert_eq!(coral, rgb(0xff70a6));
        assert_eq!(orange, rgb(0xff7b7b));
        // Warnings stay unchanged under coral.
        assert_eq!(
            effective_status(Look::Dark, Accent::Coral, Status::Warning),
            base_status(Look::Dark, Status::Warning)
        );
    }

    #[test]
    fn themes_resolve_to_looks_and_system_follows_the_report() {
        assert_eq!(
            Look::resolve(Theme::Dark, Some(egui::Theme::Light)),
            Look::Dark
        );
        assert_eq!(Look::resolve(Theme::Light, None), Look::Light);
        assert_eq!(
            Look::resolve(Theme::HighContrast, Some(egui::Theme::Light)),
            Look::HighContrast
        );
        assert_eq!(
            Look::resolve(Theme::System, Some(egui::Theme::Light)),
            Look::Light
        );
        assert_eq!(
            Look::resolve(Theme::System, Some(egui::Theme::Dark)),
            Look::Dark
        );
        assert_eq!(Look::resolve(Theme::System, None), Look::Dark);
    }

    #[test]
    fn accents_follow_the_look_and_default_to_the_documented_pair() {
        assert_eq!(default_accent(Look::Dark), Accent::LightBlue);
        assert_eq!(default_accent(Look::Light), Accent::DarkBlue);
        assert_eq!(default_accent(Look::HighContrast), Accent::LightBlue);
        let both = spork_session::Accents {
            dark: Accent::Coral,
            light: Accent::Emerald,
        };
        assert_eq!(Look::Dark.accent_of(both), Accent::Coral);
        assert_eq!(Look::Light.accent_of(both), Accent::Emerald);
        assert_eq!(Look::HighContrast.accent_of(both), Accent::Coral);
    }

    #[test]
    fn density_sets_row_height_and_padding() {
        assert!((row_height(Density::Standard) - 28.0).abs() < f32::EPSILON);
        assert!((row_height(Density::Compact) - 24.0).abs() < f32::EPSILON);
        assert!(row_height(Density::Compact) >= chrome::TARGET);
        assert!(padding(Density::Compact) < padding(Density::Standard));
    }
}
