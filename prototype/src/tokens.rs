// SPDX-License-Identifier: GPL-3.0-or-later

//! Design tokens (spec section 2): colours of both themes, spacing, radii, type sizes.
//!
//! [`apply`] pushes the tokens into the egui style so that every stock widget follows them.

use egui::{Color32, Context, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle};

/// The two themes. Dark is the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Theme {
    /// Dark theme (default).
    #[default]
    Dark,
    /// Light theme.
    Light,
}

impl Theme {
    /// The other theme.
    #[must_use]
    pub fn toggled(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    /// File name part used by the snapshot tests.
    #[must_use]
    pub fn slug(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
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

/// Heights of the window chrome rows (spec section 3).
pub mod chrome {
    /// Header row with the menu.
    pub const HEADER: f32 = 40.0;
    /// Document row (U1).
    pub const DOC_ROW: f32 = 36.0;
    /// Workspace row (U1).
    pub const WORKSPACE_ROW: f32 = 32.0;
    /// Tool options.
    pub const TOOL_OPTIONS: f32 = 32.0;
    /// Tool bar width.
    pub const TOOLBAR: f32 = 40.0;
    /// Status bar.
    pub const STATUS: f32 = 24.0;
}

/// All colour tokens of one theme, with the accent and the effective status colours resolved.
#[derive(Debug, Clone, Copy)]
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
    /// Field borders and outlines (at least 3:1).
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

/// The ten accent colours (spec section 2). Settings keep one per theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Accent {
    /// Limette.
    Lime,
    /// Orange.
    Orange,
    /// Hellblau (default in the dark theme).
    LightBlue,
    /// Dunkelblau (default in the light theme).
    DarkBlue,
    /// Pink.
    Pink,
    /// Ocker.
    Ochre,
    /// Türkis.
    Turquoise,
    /// Violett.
    Violet,
    /// Smaragdgrün.
    Emerald,
    /// Koralle.
    Coral,
}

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

impl Accent {
    /// All accents in the order of the spec table.
    pub const ALL: [Self; 10] = [
        Self::Lime,
        Self::Orange,
        Self::LightBlue,
        Self::DarkBlue,
        Self::Pink,
        Self::Ochre,
        Self::Turquoise,
        Self::Violet,
        Self::Emerald,
        Self::Coral,
    ];

    /// The default accent of a theme.
    #[must_use]
    pub fn default_for(theme: Theme) -> Self {
        match theme {
            Theme::Dark => Self::LightBlue,
            Theme::Light => Self::DarkBlue,
        }
    }

    /// `(accent-fill, accent dark, accent light)` as in the spec table.
    const fn values(self) -> (u32, u32, u32) {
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

    /// `accent-fill`.
    #[must_use]
    pub fn fill(self) -> Color32 {
        rgb(self.values().0)
    }

    /// `accent` in a theme.
    #[must_use]
    pub fn line(self, theme: Theme) -> Color32 {
        match theme {
            Theme::Dark => rgb(self.values().1),
            Theme::Light => rgb(self.values().2),
        }
    }

    /// `on-accent`: text on the fill.
    #[must_use]
    pub fn on_fill(self) -> Color32 {
        if self == Self::DarkBlue {
            rgb(0xffffff)
        } else {
            rgb(0x101010)
        }
    }

    /// The status colour that this accent replaces (spec section 2, fallback pairs).
    #[must_use]
    pub fn fallback_status(self) -> Option<Status> {
        match self {
            Self::Emerald => Some(Status::Success),
            Self::Coral => Some(Status::Danger),
            Self::LightBlue => Some(Status::Info),
            Self::Ochre => Some(Status::Warning),
            _ => None,
        }
    }

    /// The fallback colour in a theme (`None` when the accent has no fallback pair).
    #[must_use]
    pub fn fallback_colour(self, theme: Theme) -> Option<Color32> {
        let (dark, light) = match self {
            Self::Emerald => (0xb0e04a, 0x4d6a00),
            Self::Coral => (0xff70a6, 0x8f0046),
            Self::LightBlue => (0xb092f7, 0x5b3bb0),
            Self::Ochre => (0xff8c1a, 0xa34a00),
            _ => return None,
        };
        Some(rgb(if theme == Theme::Dark { dark } else { light }))
    }
}

/// The standard (non-fallback) status colour.
#[must_use]
pub fn base_status(theme: Theme, status: Status) -> Color32 {
    let (dark, light) = match status {
        Status::Danger => (0xff7b7b, 0xb42323),
        Status::Warning => (0xf5c04f, 0x8a5a00),
        Status::Info => (0x6cbcff, 0x14679f),
        Status::Success => (0x4fd093, 0x157046),
    };
    rgb(if theme == Theme::Dark { dark } else { light })
}

/// The effective status colour of a theme under an accent.
#[must_use]
pub fn effective_status(theme: Theme, accent: Accent, status: Status) -> Color32 {
    if accent.fallback_status() == Some(status)
        && let Some(c) = accent.fallback_colour(theme)
    {
        return c;
    }
    base_status(theme, status)
}

/// The tokens of a theme under an accent (values from spec section 2).
#[must_use]
pub fn tokens(theme: Theme, accent: Accent) -> Tokens {
    let status = |s| effective_status(theme, accent, s);
    let (surface_0, surface_1, surface_2, surface_3, border, border_strong) = match theme {
        Theme::Dark => (0x171717, 0x202020, 0x292929, 0x343434, 0x4c4c4c, 0x858585),
        Theme::Light => (0xeeeeee, 0xffffff, 0xf5f5f5, 0xe6e6e6, 0xc8c8c8, 0x727272),
    };
    let (text_primary, text_secondary, canvas_bg) = match theme {
        Theme::Dark => (0xececec, 0xb0b0b0, 0x3c3c3c),
        Theme::Light => (0x1c1c1c, 0x5c5c5c, 0x8c8c8c),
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
        accent: accent.line(theme),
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

/// The accent that `apply` stored in `ctx` (the default of the theme before the first call).
#[must_use]
pub fn current_accent(ctx: &Context) -> Accent {
    ctx.data(|d| d.get_temp::<Accent>(egui::Id::unique("spork-accent")))
        .unwrap_or_else(|| {
            Accent::default_for(if ctx.global_style().visuals.dark_mode {
                Theme::Dark
            } else {
                Theme::Light
            })
        })
}

/// Tokens of the theme and accent that are active in `ctx`.
#[must_use]
pub fn current(ctx: &Context) -> Tokens {
    tokens(
        if ctx.global_style().visuals.dark_mode {
            Theme::Dark
        } else {
            Theme::Light
        },
        current_accent(ctx),
    )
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

/// Writes tokens into the egui style and visuals for `theme` and `accent`.
pub fn apply(ctx: &Context, theme: Theme, accent: Accent) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("spork-accent"), accent));
    let t = tokens(theme, accent);
    ctx.set_theme(match theme {
        Theme::Dark => egui::ThemePreference::Dark,
        Theme::Light => egui::ThemePreference::Light,
    });
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(size::XS)),
            (TextStyle::Body, FontId::proportional(size::MD)),
            (TextStyle::Button, FontId::proportional(size::MD)),
            (TextStyle::Heading, semibold_font(size::LG)),
            (TextStyle::Monospace, FontId::monospace(size::MD)),
        ]
        .into();
        style.animation_time = 0.15;
        style.spacing.item_spacing = egui::vec2(space::S2, space::S1);
        style.spacing.button_padding = egui::vec2(space::S2, space::S1);
        style.spacing.interact_size = egui::vec2(24.0, 24.0);
        style.spacing.window_margin = Margin::same(space::S3 as i8);
        style.spacing.menu_margin = Margin::same(space::S1 as i8);
        style.spacing.indent = space::S4;
        style.spacing.scroll.bar_width = 8.0;
        style.spacing.scroll.floating = false;
        style.interaction.tooltip_delay = 0.4;

        let v = &mut style.visuals;
        v.dark_mode = theme == Theme::Dark;
        v.override_text_color = Some(t.text_primary);
        v.panel_fill = t.surface_1;
        v.window_fill = t.surface_1;
        v.extreme_bg_color = t.surface_2;
        v.faint_bg_color = t.surface_2;
        v.window_stroke = Stroke::new(1.0, t.border);
        v.window_corner_radius = CornerRadius::same(radius::OVERLAY);
        v.menu_corner_radius = CornerRadius::same(radius::OVERLAY);
        v.window_shadow = shadow(theme);
        v.popup_shadow = shadow(theme);
        v.hyperlink_color = t.accent;
        v.warn_fg_color = t.warning;
        v.error_fg_color = t.danger;
        v.selection.bg_fill = t.accent.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(2.0, t.accent);
        v.text_cursor.stroke = Stroke::new(2.0, t.accent);

        let r = CornerRadius::same(radius::FIELD);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = t.surface_1;
        w.noninteractive.weak_bg_fill = t.surface_1;
        w.noninteractive.bg_stroke = Stroke::new(1.0, t.border);
        w.noninteractive.fg_stroke = Stroke::new(1.0, t.text_primary);
        w.noninteractive.corner_radius = r;
        w.inactive.bg_fill = t.surface_2;
        w.inactive.weak_bg_fill = t.surface_2;
        w.inactive.bg_stroke = Stroke::new(1.0, t.border_strong);
        w.inactive.fg_stroke = Stroke::new(1.0, t.text_primary);
        w.inactive.corner_radius = r;
        w.hovered.bg_fill = t.surface_3;
        w.hovered.weak_bg_fill = t.surface_3;
        w.hovered.bg_stroke = Stroke::new(1.0, t.border_strong);
        w.hovered.fg_stroke = Stroke::new(1.0, t.text_primary);
        w.hovered.corner_radius = r;
        w.hovered.expansion = 0.0;
        w.active.bg_fill = t.surface_3;
        w.active.weak_bg_fill = t.surface_3;
        w.active.bg_stroke = Stroke::new(1.0, t.accent);
        w.active.fg_stroke = Stroke::new(1.0, t.text_primary);
        w.active.corner_radius = r;
        w.active.expansion = 0.0;
        w.open.bg_fill = t.surface_3;
        w.open.weak_bg_fill = t.surface_3;
        w.open.bg_stroke = Stroke::new(1.0, t.border_strong);
        w.open.fg_stroke = Stroke::new(1.0, t.text_primary);
        w.open.corner_radius = r;
    });
}

fn shadow(theme: Theme) -> Shadow {
    Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(if theme == Theme::Dark { 140 } else { 60 }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lin(c: u8) -> f64 {
        let c = f64::from(c) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn luminance(c: Color32) -> f64 {
        0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
    }

    /// WCAG contrast ratio.
    fn contrast(a: Color32, b: Color32) -> f64 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    fn lab(c: Color32) -> [f64; 3] {
        let (r, g, b) = (lin(c.r()), lin(c.g()), lin(c.b()));
        let x = (0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b) / 0.950_47;
        let y = 0.212_672_9 * r + 0.715_152_2 * g + 0.072_175_0 * b;
        let z = (0.019_333_9 * r + 0.119_192_0 * g + 0.950_304_1 * b) / 1.088_83;
        let f = |t: f64| {
            if t > 216.0 / 24_389.0 {
                t.cbrt()
            } else {
                (24_389.0 / 27.0 * t + 16.0) / 116.0
            }
        };
        let (fx, fy, fz) = (f(x), f(y), f(z));
        [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
    }

    /// CIEDE2000 colour difference (Sharma, Wu, Dalal).
    fn delta_e00(c1: Color32, c2: Color32) -> f64 {
        delta_e00_lab(lab(c1), lab(c2))
    }

    fn delta_e00_lab([l1, a1, b1]: [f64; 3], [l2, a2, b2]: [f64; 3]) -> f64 {
        use std::f64::consts::PI;
        let (c1m, c2m) = (a1.hypot(b1), a2.hypot(b2));
        let cbar7 = ((c1m + c2m) / 2.0).powi(7);
        let g = 0.5 * (1.0 - (cbar7 / (cbar7 + 25f64.powi(7))).sqrt());
        let (a1p, a2p) = ((1.0 + g) * a1, (1.0 + g) * a2);
        let (c1p, c2p) = (a1p.hypot(b1), a2p.hypot(b2));
        let hue = |b: f64, a: f64| {
            if a == 0.0 && b == 0.0 {
                0.0
            } else {
                let h = b.atan2(a).to_degrees();
                if h < 0.0 { h + 360.0 } else { h }
            }
        };
        let (h1p, h2p) = (hue(b1, a1p), hue(b2, a2p));
        let dl = l2 - l1;
        let dc = c2p - c1p;
        let dh = if c1p * c2p == 0.0 {
            0.0
        } else if (h2p - h1p).abs() <= 180.0 {
            h2p - h1p
        } else if h2p - h1p > 180.0 {
            h2p - h1p - 360.0
        } else {
            h2p - h1p + 360.0
        };
        let dhp = 2.0 * (c1p * c2p).sqrt() * (dh.to_radians() / 2.0).sin();
        let lbar = (l1 + l2) / 2.0;
        let cbar = (c1p + c2p) / 2.0;
        let hbar = if c1p * c2p == 0.0 {
            h1p + h2p
        } else if (h1p - h2p).abs() <= 180.0 {
            (h1p + h2p) / 2.0
        } else if h1p + h2p < 360.0 {
            (h1p + h2p + 360.0) / 2.0
        } else {
            (h1p + h2p - 360.0) / 2.0
        };
        let t = 1.0 - 0.17 * (hbar - 30.0).to_radians().cos()
            + 0.24 * (2.0 * hbar).to_radians().cos()
            + 0.32 * (3.0 * hbar + 6.0).to_radians().cos()
            - 0.20 * (4.0 * hbar - 63.0).to_radians().cos();
        let dtheta = 30.0 * (-((hbar - 275.0) / 25.0).powi(2)).exp();
        let rc = 2.0 * (cbar.powi(7) / (cbar.powi(7) + 25f64.powi(7))).sqrt();
        let sl = 1.0 + 0.015 * (lbar - 50.0).powi(2) / (20.0 + (lbar - 50.0).powi(2)).sqrt();
        let sc = 1.0 + 0.045 * cbar;
        let sh = 1.0 + 0.015 * cbar * t;
        let rt = -(2.0 * dtheta * PI / 180.0).sin() * rc;
        ((dl / sl).powi(2) + (dc / sc).powi(2) + (dhp / sh).powi(2) + rt * (dc / sc) * (dhp / sh))
            .sqrt()
    }

    #[test]
    fn delta_e00_matches_published_reference_pairs() {
        // Pairs 1 and 5 of the reference data of Sharma, Wu and Dalal (2005).
        let d1 = delta_e00_lab([50.0, 2.6772, -79.7751], [50.0, 0.0, -82.7485]);
        assert!((d1 - 2.0425).abs() < 1e-3, "{d1}");
        let d2 = delta_e00_lab([50.0, 2.5, 0.0], [50.0, 0.0, -2.5]);
        assert!((d2 - 4.3065).abs() < 1e-3, "{d2}");
        assert!(delta_e00(Color32::WHITE, Color32::WHITE) < 1e-9);
        assert!(delta_e00(Color32::BLACK, Color32::WHITE) > 90.0);
    }

    #[test]
    fn status_colours_hold_distance_and_contrast_for_every_accent_and_theme() {
        let mut failures = Vec::new();
        for theme in [Theme::Dark, Theme::Light] {
            for accent in Accent::ALL {
                let t = tokens(theme, accent);
                let statuses = [
                    ("danger", t.danger),
                    ("warning", t.warning),
                    ("info", t.info),
                    ("success", t.success),
                ];
                for (name, colour) in statuses {
                    for (against, other) in [("accent", t.accent), ("accent-fill", t.accent_fill)] {
                        let d = delta_e00(colour, other);
                        if d < 10.0 {
                            failures.push(format!(
                                "{theme:?} {accent:?}: {name} to {against} dE00 {d:.1} < 10"
                            ));
                        }
                    }
                    for (sname, surface) in [
                        ("surface-0", t.surface_0),
                        ("surface-1", t.surface_1),
                        ("surface-2", t.surface_2),
                        ("surface-3", t.surface_3),
                    ] {
                        let c = contrast(colour, surface);
                        if c < 4.5 {
                            failures.push(format!(
                                "{theme:?} {accent:?}: {name} on {sname} contrast {c:.2} < 4.5"
                            ));
                        }
                    }
                }
                for (i, (na, a)) in statuses.iter().enumerate() {
                    for (nb, b) in &statuses[i + 1..] {
                        let d = delta_e00(*a, *b);
                        if d < 15.0 {
                            failures.push(format!(
                                "{theme:?} {accent:?}: {na} to {nb} dE00 {d:.1} < 15"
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
        for theme in [Theme::Dark, Theme::Light] {
            for accent in Accent::ALL {
                let t = tokens(theme, accent);
                for surface in [t.surface_0, t.surface_1, t.surface_2, t.surface_3] {
                    assert!(contrast(t.text_primary, surface) >= 10.0);
                    assert!(contrast(t.text_secondary, surface) >= 5.35);
                    assert!(contrast(t.border_strong, surface) >= 3.0);
                }
                assert!(contrast(t.on_accent, t.accent_fill) >= 7.35);
            }
        }
    }

    #[test]
    fn fallback_follows_the_accent() {
        let coral = effective_status(Theme::Dark, Accent::Coral, Status::Danger);
        let orange = effective_status(Theme::Dark, Accent::Orange, Status::Danger);
        assert_eq!(coral, rgb(0xff70a6));
        assert_eq!(orange, rgb(0xff7b7b));
        // Warnings stay unchanged under coral.
        assert_eq!(
            effective_status(Theme::Dark, Accent::Coral, Status::Warning),
            base_status(Theme::Dark, Status::Warning)
        );
    }
}
