// SPDX-License-Identifier: GPL-3.0-or-later

//! The appearance (look, accent, density, scale) and its application to the egui style.
//!
//! [`sync`] runs once per frame with the settings of the session. It does nothing while
//! nothing changed, so a change of the setting (or of the system theme under the `System`
//! theme) shows in the next frame without a restart.

use egui::{Color32, Context, CornerRadius, FontId, Margin, Shadow, Stroke, TextStyle};
use spork_session::{Accent, Density, Settings};

use super::tokens::{
    Look, Tokens, padding, radius, row_height, semibold_font, size, space, tokens,
};

/// What the design of the window depends on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Appearance {
    /// The resolved look.
    pub look: Look,
    /// The accent of the look.
    pub accent: Accent,
    /// Density of rows and padding.
    pub density: Density,
    /// Scale of the interface (`ui_scale`, multiplies the system factor).
    pub scale: f32,
    /// Movement is reduced: the style animates nothing.
    pub reduce_motion: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self::from_settings(&Settings::default(), None)
    }
}

impl Appearance {
    /// The appearance that `settings` ask for. `system` is the theme the system reports.
    #[must_use]
    pub fn from_settings(settings: &Settings, system: Option<egui::Theme>) -> Self {
        let look = Look::resolve(settings.theme, system);
        Self {
            look,
            accent: look.accent_of(settings.accent),
            density: settings.density,
            #[allow(clippy::cast_possible_truncation)]
            scale: settings.ui_scale as f32,
            reduce_motion: settings.reduce_motion,
        }
    }

    /// The colour tokens of this appearance.
    #[must_use]
    pub fn tokens(&self) -> Tokens {
        tokens(self.look, self.accent)
    }
}

fn key() -> egui::Id {
    egui::Id::unique("spork-appearance")
}

/// The appearance that [`apply`] stored in `ctx` (the default before the first call).
#[must_use]
pub fn current_appearance(ctx: &Context) -> Appearance {
    ctx.data(|d| d.get_temp::<Appearance>(key()))
        .unwrap_or_default()
}

/// Tokens of the appearance that is active in `ctx`.
#[must_use]
pub fn current(ctx: &Context) -> Tokens {
    current_appearance(ctx).tokens()
}

/// Applies the appearance that `settings` ask for. Returns whether anything changed.
pub fn sync(ctx: &Context, settings: &Settings) -> bool {
    apply(ctx, Appearance::from_settings(settings, ctx.system_theme()))
}

/// Writes `appearance` into the egui style, visuals and zoom factor. Returns whether it
/// differs from the one applied before (the first call always applies).
pub fn apply(ctx: &Context, appearance: Appearance) -> bool {
    let before = ctx.data(|d| d.get_temp::<Appearance>(key()));
    if before == Some(appearance) {
        return false;
    }
    ctx.data_mut(|d| d.insert_temp(key(), appearance));
    let Appearance {
        look,
        density,
        scale,
        reduce_motion,
        ..
    } = appearance;
    let t = appearance.tokens();
    ctx.set_theme(if look.is_dark() {
        egui::ThemePreference::Dark
    } else {
        egui::ThemePreference::Light
    });
    ctx.set_zoom_factor(scale);
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(size::XS)),
            (TextStyle::Body, FontId::proportional(size::MD)),
            (TextStyle::Button, FontId::proportional(size::MD)),
            (TextStyle::Heading, semibold_font(size::LG)),
            (TextStyle::Monospace, FontId::monospace(size::MD)),
        ]
        .into();
        style.animation_time = if reduce_motion { 0.0 } else { 0.15 };
        style.spacing.item_spacing = egui::vec2(space::S2, space::S1);
        style.spacing.button_padding = egui::vec2(padding(density), space::S1);
        style.spacing.interact_size =
            egui::vec2(super::tokens::chrome::TARGET, row_height(density));
        style.spacing.window_margin = Margin::same(space::S3 as i8);
        style.spacing.menu_margin = Margin::same(space::S1 as i8);
        style.spacing.indent = space::S4;
        style.spacing.scroll.bar_width = 8.0;
        style.spacing.scroll.floating = false;
        style.interaction.tooltip_delay = 0.4;

        let v = &mut style.visuals;
        v.dark_mode = look.is_dark();
        v.override_text_color = Some(t.text_primary);
        v.panel_fill = t.surface_1;
        v.window_fill = t.surface_1;
        v.extreme_bg_color = t.surface_2;
        v.faint_bg_color = t.surface_2;
        v.window_stroke = Stroke::new(1.0, t.border);
        v.window_corner_radius = CornerRadius::same(radius::OVERLAY);
        v.menu_corner_radius = CornerRadius::same(radius::OVERLAY);
        v.window_shadow = shadow(look);
        v.popup_shadow = shadow(look);
        v.hyperlink_color = t.accent;
        v.warn_fg_color = t.warning;
        v.error_fg_color = t.danger;
        v.selection.bg_fill = t.accent.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(look.focus_width(), t.accent);
        v.text_cursor.stroke = Stroke::new(look.focus_width(), t.accent);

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
        w.active.bg_stroke = Stroke::new(look.focus_width(), t.accent);
        w.active.fg_stroke = Stroke::new(1.0, t.text_primary);
        w.active.corner_radius = r;
        w.active.expansion = 0.0;
        w.open.bg_fill = t.surface_3;
        w.open.weak_bg_fill = t.surface_3;
        w.open.bg_stroke = Stroke::new(1.0, t.border_strong);
        w.open.fg_stroke = Stroke::new(1.0, t.text_primary);
        w.open.corner_radius = r;
    });
    true
}

fn shadow(look: Look) -> Shadow {
    Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(match look {
            Look::Dark => 140,
            Look::Light => 60,
            Look::HighContrast => 255,
        }),
    }
}

#[cfg(test)]
mod tests {
    use spork_session::Theme;

    use super::*;

    fn settings(theme: Theme) -> Settings {
        Settings {
            theme,
            ..Settings::default()
        }
    }

    #[test]
    fn appearance_follows_the_settings() {
        let mut s = settings(Theme::Light);
        s.accent.light = Accent::Emerald;
        s.density = Density::Compact;
        s.ui_scale = 1.25;
        let a = Appearance::from_settings(&s, Some(egui::Theme::Dark));
        assert_eq!(a.look, Look::Light);
        assert_eq!(a.accent, Accent::Emerald);
        assert_eq!(a.density, Density::Compact);
        assert!((a.scale - 1.25).abs() < f32::EPSILON);
        assert_eq!(Appearance::default().look, Look::Dark);
        assert_eq!(Appearance::default().accent, Accent::LightBlue);
    }

    #[test]
    fn apply_changes_the_style_once_and_reports_no_change_the_second_time() {
        let ctx = Context::default();
        let a = Appearance::from_settings(&settings(Theme::Dark), None);
        assert!(apply(&ctx, a));
        assert!(!apply(&ctx, a));
        assert_eq!(current_appearance(&ctx), a);
        assert_eq!(current(&ctx), a.tokens());
        let v = ctx.global_style().visuals.clone();
        assert!(v.dark_mode);
        assert_eq!(v.panel_fill, a.tokens().surface_1);
        assert_eq!(v.widgets.inactive.bg_stroke.color, a.tokens().border_strong);
    }

    #[test]
    fn a_new_theme_density_or_scale_is_applied_live() {
        let ctx = Context::default();
        assert!(sync(&ctx, &settings(Theme::Dark)));
        assert!(!sync(&ctx, &settings(Theme::Dark)));
        assert!(sync(&ctx, &settings(Theme::Light)));
        assert!(!ctx.global_style().visuals.dark_mode);
        let mut s = settings(Theme::HighContrast);
        assert!(sync(&ctx, &s));
        let focus = ctx.global_style().visuals.selection.stroke.width;
        assert!((focus - 3.0).abs() < f32::EPSILON);
        s.density = Density::Compact;
        assert!(sync(&ctx, &s));
        assert!((ctx.global_style().spacing.interact_size.y - 24.0).abs() < f32::EPSILON);
        s.density = Density::Standard;
        s.ui_scale = 1.5;
        assert!(sync(&ctx, &s));
        assert!((ctx.global_style().spacing.interact_size.y - 28.0).abs() < f32::EPSILON);
        // egui makes a new zoom factor active at the end of the pass.
        let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
        output.textures_delta.clear();
        assert!((ctx.zoom_factor() - 1.5).abs() < f32::EPSILON);
    }

    #[test]
    fn the_system_theme_is_followed_when_it_changes() {
        let ctx = Context::default();
        let s = settings(Theme::System);
        let dark = Appearance::from_settings(&s, Some(egui::Theme::Dark));
        let light = Appearance::from_settings(&s, Some(egui::Theme::Light));
        assert!(apply(&ctx, dark));
        assert!(ctx.global_style().visuals.dark_mode);
        assert!(apply(&ctx, light));
        assert!(!ctx.global_style().visuals.dark_mode);
        assert_eq!(light.accent, Accent::DarkBlue);
    }
}
