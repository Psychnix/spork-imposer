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
    /// Document tabs and workspaces.
    pub const TAB_ROW: f32 = 36.0;
    /// Tool options.
    pub const TOOL_OPTIONS: f32 = 32.0;
    /// Tool bar width.
    pub const TOOLBAR: f32 = 40.0;
    /// Status bar.
    pub const STATUS: f32 = 24.0;
}

/// All colour tokens of one theme.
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
    /// Focus, active tabs, primary button.
    pub accent: Color32,
    /// Text on accent.
    pub on_accent: Color32,
    /// Errors.
    pub danger: Color32,
    /// Warnings.
    pub warning: Color32,
    /// Hints.
    pub info: Color32,
    /// Success.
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

/// The tokens of a theme (values from spec section 2).
#[must_use]
pub fn tokens(theme: Theme) -> Tokens {
    match theme {
        Theme::Dark => Tokens {
            surface_0: rgb(0x15_171b),
            surface_1: rgb(0x1c_1f25),
            surface_2: rgb(0x25_2932),
            surface_3: rgb(0x2f_3440),
            border: rgb(0x45_4c5a),
            border_strong: rgb(0x73_7b8c),
            text_primary: rgb(0xe9_ecf1),
            text_secondary: rgb(0xa9_b0bd),
            accent: rgb(0x5b_9bff),
            on_accent: rgb(0x0b_1220),
            danger: rgb(0xff_7b7b),
            warning: rgb(0xf5_c04f),
            info: rgb(0x6c_bcff),
            success: rgb(0x4f_d093),
            canvas_bg: rgb(0x3c_3c3c),
            paper: rgb(0xff_ffff),
            canvas_selection: rgb(0x1f_5fd6),
            register: rgb(0x00_0000),
        },
        Theme::Light => Tokens {
            surface_0: rgb(0xee_f0f3),
            surface_1: rgb(0xff_ffff),
            surface_2: rgb(0xf6_f7f9),
            surface_3: rgb(0xe6_e9ee),
            border: rgb(0xc3_c9d2),
            border_strong: rgb(0x84_8b97),
            text_primary: rgb(0x19_1c23),
            text_secondary: rgb(0x55_5d6b),
            accent: rgb(0x1f_5fd6),
            on_accent: rgb(0xff_ffff),
            danger: rgb(0xb4_2323),
            warning: rgb(0x8a_5a00),
            info: rgb(0x14_679f),
            success: rgb(0x17_774a),
            canvas_bg: rgb(0x8c_8c8c),
            paper: rgb(0xff_ffff),
            canvas_selection: rgb(0x1f_5fd6),
            register: rgb(0x00_0000),
        },
    }
}

/// Tokens of the theme that is active in `ctx`.
#[must_use]
pub fn current(ctx: &Context) -> Tokens {
    tokens(if ctx.global_style().visuals.dark_mode {
        Theme::Dark
    } else {
        Theme::Light
    })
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

/// Writes tokens into the egui style and visuals for `theme`.
pub fn apply(ctx: &Context, theme: Theme) {
    let t = tokens(theme);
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
