// SPDX-License-Identifier: GPL-3.0-or-later

//! Small custom widgets that follow the design tokens and carry accessible names.

use egui::{
    Align2, Color32, CornerRadius, FontId, Id, LayerId, Order, Rect, Response, RichText, Role,
    Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, vec2,
};

use crate::icons::{self, Icon};
use crate::model::{Prov, Severity};
use crate::texts;
use crate::tokens::{self, Tokens, radius, size};

/// Semibold text at a size of the type scale.
#[must_use]
pub fn strong(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text.into()).font(tokens::semibold_font(size))
}

/// Secondary text (`text-sm`, `text-secondary`).
#[must_use]
pub fn secondary(ui: &Ui, text: impl Into<String>) -> RichText {
    RichText::new(text.into())
        .size(size::SM)
        .color(tokens::current(ui.ctx()).text_secondary)
}

/// Colour of a severity.
#[must_use]
pub fn severity_color(t: &Tokens, severity: Severity) -> Color32 {
    match severity {
        Severity::Warning => t.warning,
        Severity::Info => t.info,
    }
}

/// Symbol character of a severity (text glyph from Inter; the info mark is drawn instead).
#[must_use]
pub fn severity_name(severity: Severity) -> &'static str {
    match severity {
        Severity::Warning => texts::SEVERITY_WARNING.s(),
        Severity::Info => texts::SEVERITY_INFO.s(),
    }
}

/// Paints a severity symbol into `rect`.
pub fn paint_severity(ui: &Ui, rect: Rect, severity: Severity) {
    let t = tokens::current(ui.ctx());
    match severity {
        Severity::Warning => ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            "⚠",
            FontId::proportional(size::MD),
            t.warning,
        ),
        Severity::Info => {
            icons::paint(ui.painter(), Icon::Info, rect.shrink(1.0), t.info, 1.5);
            Rect::NOTHING
        }
    };
}

/// A 24 px icon button with a 16 px icon, hover background and an accessible name.
pub fn icon_button(ui: &mut Ui, icon: Icon, name: &str, tip: &str) -> Response {
    icon_button_sized(ui, icon, 16.0, name, tip, false)
}

/// Icon button with explicit icon size and optional "pressed" state.
pub fn icon_button_sized(
    ui: &mut Ui,
    icon: Icon,
    px: f32,
    name: &str,
    tip: &str,
    active: bool,
) -> Response {
    let t = tokens::current(ui.ctx());
    let side = px + 8.0;
    let (rect, response) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    let enabled = ui.is_enabled();
    let response = response.on_hover_text(tip);
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::Button, enabled, name);
        info.selected = Some(active);
        info
    });
    if ui.is_rect_visible(rect) {
        let fill = if active || (response.hovered() && enabled) {
            t.surface_3
        } else {
            Color32::TRANSPARENT
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(radius::FIELD), fill);
        let color = if !enabled {
            t.text_secondary.gamma_multiply(0.5)
        } else {
            t.text_primary
        };
        icons::paint(
            ui.painter(),
            icon,
            Rect::from_center_size(rect.center(), Vec2::splat(px)),
            color,
            1.5,
        );
    }
    response
}

/// Primary button (accent fill).
pub fn primary_button(ui: &mut Ui, text: &str) -> Response {
    let t = tokens::current(ui.ctx());
    // Below 3:1 against the surface the button gets a 2 px outline in `accent` (spec section 2).
    let stroke = if lowest_contrast(t.accent_fill, &t) < 3.0 {
        Stroke::new(2.0, t.accent)
    } else {
        Stroke::NONE
    };
    let button = egui::Button::new(RichText::new(text).color(t.on_accent))
        .fill(t.accent_fill)
        .stroke(stroke)
        .min_size(vec2(0.0, 24.0));
    ui.add(button)
}

fn luminance(c: Color32) -> f32 {
    let lin = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

/// Lowest WCAG contrast of `c` against `surface-0` .. `surface-3`.
#[must_use]
pub fn lowest_contrast(c: Color32, t: &Tokens) -> f32 {
    let lc = luminance(c);
    [t.surface_0, t.surface_1, t.surface_2, t.surface_3]
        .into_iter()
        .map(|s| {
            let ls = luminance(s);
            (lc.max(ls) + 0.05) / (lc.min(ls) + 0.05)
        })
        .fold(f32::MAX, f32::min)
}

/// Fill colour for an "on" control: `accent-fill`, with the outline rule applied by the caller.
#[must_use]
pub fn on_fill(t: &Tokens) -> Color32 {
    t.accent_fill
}

/// A switch with a label; returns true when toggled.
pub fn switch(ui: &mut Ui, label: &str, on: &mut bool) -> Response {
    let t = tokens::current(ui.ctx());
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        FontId::proportional(size::MD),
        t.text_primary,
    );
    let track = vec2(32.0, 18.0);
    let size = vec2(
        track.x + 8.0 + galley.size().x,
        track.y.max(galley.size().y),
    );
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let value = *on;
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::Switch, true, label);
        info.selected = Some(value);
        info.current_text_value = Some(if value { "ein" } else { "aus" }.to_owned());
        info
    });
    let progress = ui.ctx().animate_bool_with_time(response.id, *on, 0.15);
    let track_rect =
        Rect::from_min_size(rect.min + vec2(0.0, (rect.height() - track.y) / 2.0), track);
    let fill = if *on { t.accent_fill } else { t.surface_3 };
    ui.painter()
        .rect_filled(track_rect, CornerRadius::same(9), fill);
    ui.painter().rect_stroke(
        track_rect,
        CornerRadius::same(9),
        Stroke::new(1.0, if *on { t.accent } else { t.border_strong }),
        StrokeKind::Inside,
    );
    let knob_x = egui::lerp(track_rect.left() + 9.0..=track_rect.right() - 9.0, progress);
    ui.painter().circle_filled(
        egui::pos2(knob_x, track_rect.center().y),
        6.0,
        if *on { t.on_accent } else { t.text_secondary },
    );
    ui.painter().galley(
        egui::pos2(
            track_rect.right() + 8.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        t.text_primary,
    );
    response
}

/// Segmented control. Returns the newly chosen index.
pub fn segmented(ui: &mut Ui, group: &str, names: &[&str], selected: usize) -> Option<usize> {
    let t = tokens::current(ui.ctx());
    let mut chosen = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.horizontal(|ui| {
            for (i, name) in names.iter().enumerate() {
                let active = i == selected;
                let galley = ui.painter().layout_no_wrap(
                    (*name).to_owned(),
                    FontId::proportional(size::SM),
                    if active { t.on_accent } else { t.text_primary },
                );
                let (rect, response) =
                    ui.allocate_exact_size(vec2(galley.size().x + 20.0, 24.0), Sense::click());
                response.widget_info(|| {
                    WidgetInfo::selected(Role::RadioButton, true, active, format!("{group} {name}"))
                });
                let r = CornerRadius {
                    nw: if i == 0 { radius::FIELD } else { 0 },
                    sw: if i == 0 { radius::FIELD } else { 0 },
                    ne: if i + 1 == names.len() {
                        radius::FIELD
                    } else {
                        0
                    },
                    se: if i + 1 == names.len() {
                        radius::FIELD
                    } else {
                        0
                    },
                };
                let fill = if active {
                    t.accent_fill
                } else if response.hovered() {
                    t.surface_3
                } else {
                    t.surface_2
                };
                ui.painter().rect_filled(rect, r, fill);
                ui.painter().rect_stroke(
                    rect,
                    r,
                    Stroke::new(1.0, t.border_strong),
                    StrokeKind::Inside,
                );
                let color = if active { t.on_accent } else { t.text_primary };
                ui.painter()
                    .galley(rect.center() - galley.size() / 2.0, galley, color);
                if response.clicked() && !active {
                    chosen = Some(i);
                }
            }
        });
    });
    chosen
}

/// Inline badge: a symbol and a text in a status colour.
pub fn badge(ui: &mut Ui, severity: Severity, text: &str) -> Response {
    let t = tokens::current(ui.ctx());
    let color = severity_color(&t, severity);
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_owned(), FontId::proportional(size::XS), color);
    let (rect, response) =
        ui.allocate_exact_size(vec2(galley.size().x + 26.0, 18.0), Sense::hover());
    response.widget_info(|| {
        WidgetInfo::labeled(
            Role::Label,
            true,
            format!("{}: {text}", severity_name(severity)),
        )
    });
    ui.painter()
        .rect_filled(rect, CornerRadius::same(9), t.surface_2);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(9),
        Stroke::new(1.0, color),
        StrokeKind::Inside,
    );
    paint_severity(
        ui,
        Rect::from_center_size(rect.left_center() + vec2(10.0, 0.0), Vec2::splat(12.0)),
        severity,
    );
    ui.painter().galley(
        rect.left_center() + vec2(18.0, -galley.size().y / 2.0),
        galley,
        color,
    );
    response
}

/// Card background used for recent files, products and proposals. Returns the click response.
pub fn card(
    ui: &mut Ui,
    id_salt: impl egui::AsIdSalt,
    width: f32,
    selected: bool,
    name: &str,
    add_contents: impl FnOnce(&mut Ui),
) -> Response {
    let t = tokens::current(ui.ctx());
    let id = ui.make_persistent_id(id_salt);
    let outer = ui.available_rect_before_wrap();
    let rect = Rect::from_min_size(outer.min, vec2(width, 0.0));
    let background = ui.painter().add(egui::Shape::Noop);
    // Lay out the contents first to learn the height, then paint the frame behind them.
    let mut content = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_size(
                rect.min + vec2(12.0, 12.0),
                vec2(width - 24.0, 10_000.0),
            ))
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    add_contents(&mut content);
    let height = content.min_rect().height() + 24.0;
    let frame = Rect::from_min_size(rect.min, vec2(width, height));
    let response = ui.interact(frame, id, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, name));
    let fill = if selected || response.hovered() {
        t.surface_3
    } else {
        t.surface_2
    };
    let stroke = if selected {
        Stroke::new(2.0, t.accent)
    } else {
        Stroke::new(1.0, t.border_strong)
    };
    // Paint the frame under the already drawn contents.
    ui.painter().set(
        background,
        egui::Shape::Vec(vec![
            egui::Shape::rect_filled(frame, CornerRadius::same(radius::CARD), fill),
            egui::Shape::rect_stroke(
                frame,
                CornerRadius::same(radius::CARD),
                stroke,
                StrokeKind::Inside,
            ),
        ]),
    );
    ui.advance_cursor_after_rect(frame);
    response
}

/// Layer painter above everything for focus rings and similar overlays.
#[must_use]
pub fn overlay_painter(ctx: &egui::Context) -> egui::Painter {
    ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("focus-ring")))
}

/// Draws the focus ring (2 px accent, 2 px distance) around the focused widget, if any.
pub fn paint_focus_ring(ctx: &egui::Context) {
    if !ctx.input(|i| i.focused) {
        return;
    }
    let Some(id) = ctx.memory(egui::Memory::focused) else {
        return;
    };
    let Some(previous) = ctx.read_response(id) else {
        return;
    };
    let t = tokens::current(ctx);
    // Large regions (canvas, panels) get the ring inside; small widgets outside.
    let rect = previous.rect;
    let big = rect.width() > 200.0 && rect.height() > 60.0;
    let ring = if big {
        rect.shrink(1.0)
    } else {
        rect.expand(2.0)
    };
    overlay_painter(ctx).rect_stroke(
        ring,
        CornerRadius::same(radius::FIELD),
        Stroke::new(2.0, t.accent),
        StrokeKind::Middle,
    );
}

/// Provenance symbol with its text. Returns the response (click behaviour is up to the caller).
pub fn provenance_symbol(ui: &mut Ui, prov: Prov, tip: &str, field: &str) -> Response {
    let t = tokens::current(ui.ctx());
    let (name, _) = match prov {
        Prov::None => ("", t.text_secondary),
        Prov::Computed => (texts::PROV_COMPUTED.s(), t.text_secondary),
        Prov::Manual => (texts::PROV_MANUAL.s(), t.accent),
        Prov::Preset => (texts::PROV_PRESET.s(), t.info),
        Prov::Inherited => (texts::PROV_INHERITED.s(), t.text_secondary),
        Prov::Warning => (texts::PROV_WARNING.s(), t.warning),
    };
    let sense = if matches!(prov, Prov::None | Prov::Computed) {
        Sense::focusable_noninteractive()
    } else {
        Sense::click()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(24.0, 24.0), sense);
    if prov == Prov::None {
        return response;
    }
    let response = response.on_hover_ui(|ui| {
        ui.set_max_width(280.0);
        ui.label(strong(name, size::SM));
        ui.label(secondary(ui, tip));
    });
    let label = if prov == Prov::Manual {
        format!(
            "{field} {}",
            crate::lang::tr("auf Automatik zurücksetzen", "reset to automatic")
        )
    } else {
        format!("{} {name}", texts::PROV_PREFIX.s())
    };
    let clickable = !matches!(prov, Prov::Computed);
    response.widget_info(|| {
        WidgetInfo::labeled(
            if clickable { Role::Button } else { Role::Label },
            true,
            label.clone(),
        )
    });
    if response.hovered() && clickable {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(radius::FIELD), t.surface_3);
    }
    paint_prov_glyph(ui.painter(), rect.center(), prov, &t);
    response
}

/// Colour of a provenance symbol.
#[must_use]
pub fn prov_color(prov: Prov, t: &Tokens) -> Color32 {
    match prov {
        Prov::None | Prov::Computed | Prov::Inherited => t.text_secondary,
        Prov::Manual => t.accent,
        Prov::Preset => t.info,
        Prov::Warning => t.warning,
    }
}

/// Draws a provenance symbol: `ƒ ↳ ⚠` as text, `✎` and `⬡` as vector drawings.
pub fn paint_prov_glyph(painter: &egui::Painter, c: egui::Pos2, prov: Prov, t: &Tokens) {
    let color = prov_color(prov, t);
    let font = FontId::proportional(size::MD + 1.0);
    let text = |s: &str| {
        painter.text(c, Align2::CENTER_CENTER, s, font.clone(), color);
    };
    match prov {
        Prov::Computed => text("ƒ"),
        Prov::Inherited => text("↳"),
        Prov::Warning => text("⚠"),
        Prov::Manual => icons::paint(
            painter,
            Icon::Pencil,
            Rect::from_center_size(c, Vec2::splat(14.0)),
            color,
            1.5,
        ),
        Prov::Preset => icons::paint(
            painter,
            Icon::Hexagon,
            Rect::from_center_size(c, Vec2::splat(14.0)),
            color,
            1.5,
        ),
        Prov::None => {}
    }
}
