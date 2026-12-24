// SPDX-License-Identifier: GPL-3.0-or-later

//! The title bar (`docs/specs/ui/shell.md` 2.1 to 2.3): application mark, the menu bar built
//! from the menu tree, a drag area and, where the window has no system decoration (Windows,
//! Linux), the window buttons. macOS has no title row when the system draws the menu bar
//! ([`native_menus`], `shell.md` 2.3); where it cannot, the bar stays in this row.

use egui::{
    Align, CursorIcon, Layout, Pos2, Rect, Sense, Ui, Vec2, ViewportCommand,
    viewport::ResizeDirection,
};

use super::chrome::{Env, Out};
use super::widgets::{self, Look};
use crate::commands::dispatch;
use crate::commands::invocation::Invocation;
use crate::commands::menu_bar::{self, MenuView};
use crate::commands::menu_model::{self, Native};
use crate::design::icons::Icon;
use crate::design::tokens::{chrome, radius, space};

/// Width of a window button in points (`shell.md` 2.2).
pub const BUTTON_WIDTH: f32 = 46.0;
/// Room kept free next to the menu bar for the drag area.
const MENU_RESERVE: f32 = 24.0;
/// Width of the area at the window edge that resizes it.
pub const BORDER: f32 = 6.0;

/// Draws the title bar.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if env.custom_title {
            window_buttons(ui, env, out);
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            if env.custom_title {
                mark(ui, env);
            }
            if let Some(call) = menu(ui, env) {
                out.push(Out::Run(call));
            }
            drag_area(ui, env);
        });
    });
}

/// The application mark: an accent square with two pages.
fn mark(ui: &mut Ui, env: &Env<'_>) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, radius::FIELD, env.t.accent);
    let page = |x: f32| {
        Rect::from_min_size(
            Pos2::new(rect.min.x + x, rect.min.y + 5.0),
            Vec2::new(5.0, 12.0),
        )
    };
    painter.rect_filled(page(5.0), 1.0, env.t.on_accent);
    painter.rect_filled(page(12.0), 1.0, env.t.on_accent);
    ui.add_space(space::S2);
}

/// Builds what the menus read from the state of the shell and hands it to `run`.
fn with_view<R>(env: &Env<'_>, run: impl FnOnce(&MenuView<'_>) -> R) -> R {
    let lists = env.lists();
    let status = |spec: &crate::commands::CommandSpec| {
        dispatch::status_in(spec, env.state, env.active, env.facts)
    };
    let shortcut = |spec: &crate::commands::CommandSpec| env.keymap.label(spec.id, env.texts);
    let accelerator = |spec: &crate::commands::CommandSpec| {
        env.keymap
            .chords(spec.id)
            .first()
            .map(|chord| menu_model::accelerator(*chord))
    };
    let checked = |spec: &crate::commands::CommandSpec| {
        dispatch::checked(
            spec,
            env.state,
            env.active,
            env.focus_mode,
            &env.canvas.view,
        )
    };
    let items = |spec: &crate::commands::CommandSpec| lists.items(spec.id);
    run(&MenuView {
        texts: env.texts,
        status: &status,
        shortcut: &shortcut,
        accelerator: &accelerator,
        checked: &checked,
        items: &items,
        skip: &[],
    })
}

/// The menu bar. A command the user chose is returned.
fn menu(ui: &mut Ui, env: &Env<'_>) -> Option<Invocation> {
    with_view(env, |view| {
        // The bar needs room for its titles; without it the whole menu sits under one button.
        if menu_bar::width(ui, view) + MENU_RESERVE > ui.available_width() {
            menu_bar::show_collapsed(ui, view, &env.texts.get("ui-menu"))
        } else {
            menu_bar::show(ui, view)
        }
    })
}

/// The menus for the menu bar of the system (macOS), from the same state and the same tree as
/// the bar of the window.
#[must_use]
pub fn native_menus(env: &Env<'_>) -> Native {
    with_view(env, menu_model::native)
}

/// The free part of the title bar moves the window; a double click maximises it.
fn drag_area(ui: &mut Ui, env: &Env<'_>) {
    if !env.custom_title {
        return;
    }
    let size = Vec2::new(ui.available_width().max(0.0), chrome::HEADER);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let _ = rect;
    if response.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if response.double_clicked() {
        toggle_maximized(ui.ctx());
    }
}

fn is_maximized(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().maximized.unwrap_or(false))
}

fn toggle_maximized(ctx: &egui::Context) {
    let on = is_maximized(ctx);
    ctx.send_viewport_cmd(ViewportCommand::Maximized(!on));
}

/// Minimise, maximise or restore, close; drawn from the right.
fn window_buttons(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let side = Vec2::new(BUTTON_WIDTH, chrome::HEADER);
    ui.spacing_mut().item_spacing.x = 0.0;
    let close = widgets::icon_button(
        ui,
        side,
        Icon::Close,
        &env.texts.get("ui-window-close"),
        Look {
            hover: Some(env.t.danger),
            ..Look::default()
        },
    );
    if close.clicked() {
        out.push(Out::Run(Invocation::new("file.quit")));
    }
    let maximized = is_maximized(ui.ctx());
    let (icon, key) = if maximized {
        (Icon::Restore, "ui-window-restore")
    } else {
        (Icon::Maximize, "ui-window-maximize")
    };
    if widgets::icon_button(ui, side, icon, &env.texts.get(key), Look::default()).clicked() {
        toggle_maximized(ui.ctx());
    }
    let minimize = widgets::icon_button(
        ui,
        side,
        Icon::Minimize,
        &env.texts.get("ui-window-minimize"),
        Look::default(),
    );
    if minimize.clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
    }
}

/// Which edge or corner of `window` the point is on, if any.
#[must_use]
pub fn edge_at(point: Pos2, window: Rect, border: f32) -> Option<ResizeDirection> {
    if !window.contains(point) {
        return None;
    }
    let west = point.x < window.min.x + border;
    let east = point.x > window.max.x - border;
    let north = point.y < window.min.y + border;
    let south = point.y > window.max.y - border;
    Some(match (north, south, west, east) {
        (true, _, true, _) => ResizeDirection::NorthWest,
        (true, _, _, true) => ResizeDirection::NorthEast,
        (_, true, true, _) => ResizeDirection::SouthWest,
        (_, true, _, true) => ResizeDirection::SouthEast,
        (true, ..) => ResizeDirection::North,
        (_, true, ..) => ResizeDirection::South,
        (_, _, true, _) => ResizeDirection::West,
        (_, _, _, true) => ResizeDirection::East,
        _ => return None,
    })
}

fn cursor_of(direction: ResizeDirection) -> CursorIcon {
    match direction {
        ResizeDirection::North | ResizeDirection::South => CursorIcon::ResizeVertical,
        ResizeDirection::East | ResizeDirection::West => CursorIcon::ResizeHorizontal,
        ResizeDirection::NorthEast | ResizeDirection::SouthWest => CursorIcon::ResizeNeSw,
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::ResizeNwSe,
    }
}

/// The window edges that resize a window without system decoration. Not while the window is
/// maximised or in full screen.
pub fn resize_handles(ctx: &egui::Context) {
    let (maximized, fullscreen) = ctx.input(|i| {
        let v = i.viewport();
        (v.maximized.unwrap_or(false), v.fullscreen.unwrap_or(false))
    });
    if maximized || fullscreen {
        return;
    }
    let Some(pointer) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let Some(direction) = edge_at(pointer, ctx.content_rect(), BORDER) else {
        return;
    };
    ctx.set_cursor_icon(cursor_of(direction));
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window() -> Rect {
        Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 600.0))
    }

    #[test]
    fn the_edges_and_corners_are_found() {
        let at = |x, y| edge_at(Pos2::new(x, y), window(), 6.0);
        assert_eq!(at(500.0, 300.0), None);
        assert_eq!(at(500.0, 2.0), Some(ResizeDirection::North));
        assert_eq!(at(500.0, 598.0), Some(ResizeDirection::South));
        assert_eq!(at(2.0, 300.0), Some(ResizeDirection::West));
        assert_eq!(at(998.0, 300.0), Some(ResizeDirection::East));
        assert_eq!(at(2.0, 2.0), Some(ResizeDirection::NorthWest));
        assert_eq!(at(998.0, 2.0), Some(ResizeDirection::NorthEast));
        assert_eq!(at(2.0, 598.0), Some(ResizeDirection::SouthWest));
        assert_eq!(at(998.0, 598.0), Some(ResizeDirection::SouthEast));
        assert_eq!(edge_at(Pos2::new(-1.0, 3.0), window(), 6.0), None);
    }
}
