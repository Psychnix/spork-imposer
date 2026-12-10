// SPDX-License-Identifier: GPL-3.0-or-later

//! Small controls of the shell chrome: icon buttons with an accessible name, and the button of
//! a command that is greyed with its reason.

use egui::{Color32, Response, Role, Sense, Ui, Vec2, WidgetInfo};

use super::chrome::{Env, Out};
use crate::commands::invocation::Invocation;
use crate::design;
use crate::design::icons::{self, Icon};
use crate::design::tokens::{radius, size, space};

/// How an icon button looks and what a screen reader hears.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    /// The button can be used.
    pub enabled: bool,
    /// `Some(state)` for a toggle (a tool), `None` for a plain button.
    pub toggled: Option<bool>,
    /// The colour of the icon in the normal state; `None` takes the secondary text colour.
    pub colour: Option<Color32>,
    /// The fill under the pointer; `None` takes the second surface.
    pub hover: Option<Color32>,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            enabled: true,
            toggled: None,
            colour: None,
            hover: None,
        }
    }
}

/// An icon button of `side` points. `name` is the name for screen readers and the tooltip.
pub fn icon_button(ui: &mut Ui, side: Vec2, icon: Icon, name: &str, look: Look) -> Response {
    let sense = if look.enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(side, sense);
    let enabled = look.enabled;
    response.widget_info(|| match look.toggled {
        Some(on) => WidgetInfo::selected(Role::Button, enabled, on, name),
        None => WidgetInfo::labeled(Role::Button, enabled, name),
    });
    let t = design::current(ui.ctx());
    let painter = ui.painter();
    let on = look.toggled == Some(true);
    if on {
        painter.rect_filled(rect, radius::FIELD, t.surface_3);
        // The accent edge on the side of the toolbar.
        let edge = egui::Rect::from_min_size(rect.min, Vec2::new(2.0, rect.height()));
        painter.rect_filled(edge, 0.0, t.accent);
    } else if enabled && (response.hovered() || response.has_focus()) {
        painter.rect_filled(rect, radius::FIELD, look.hover.unwrap_or(t.surface_2));
    }
    if response.has_focus() {
        painter.rect_stroke(
            rect,
            radius::FIELD,
            egui::Stroke::new(
                design::current_appearance(ui.ctx()).look.focus_width(),
                t.accent,
            ),
            egui::StrokeKind::Inside,
        );
    }
    let colour = if !enabled {
        t.text_secondary.gamma_multiply(0.45)
    } else if on {
        t.text_primary
    } else {
        look.colour.unwrap_or(t.text_secondary)
    };
    let inner = rect.shrink(((side.min_elem() - size::XL) / 2.0).max(space::S1));
    icons::paint(painter, inner, icon, colour);
    response
}

/// The icon button of a command. The tooltip says what it does and its shortcut; when the
/// command cannot run now it is greyed and the tooltip gives the reason.
pub fn command_icon(
    ui: &mut Ui,
    env: &Env<'_>,
    side: Vec2,
    id: &str,
    icon: Icon,
    out: &mut Vec<Out>,
) -> Response {
    let status = env.status(id);
    let look = Look {
        enabled: status.is_ok(),
        ..Look::default()
    };
    let response = icon_button(ui, side, icon, &env.title(id), look);
    let response = match status {
        Ok(()) => response.on_hover_text(env.tip(id)),
        Err(key) => response.on_hover_text(format!("{}\n{}", env.title(id), env.texts.get(key))),
    };
    if response.clicked() && status.is_ok() {
        out.push(Out::Run(Invocation::new(id)));
    }
    response
}
