// SPDX-License-Identifier: GPL-3.0-or-later

//! The sheet view ("Bogen"): grey background, white sheet, 64 cells with their thumbnail
//! textures, pan, zoom at the cursor, click and keyboard selection. Used by both windows.

use egui::{
    Align2, Color32, CornerRadius, EventFilter, FontId, Key, Modifiers, PointerButton, Pos2, Rect,
    Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
};
use spike_core::commands::Action;
use spike_core::measure::Pose;
use spike_core::session::{PLACEMENTS, Session, Theme};
use spike_core::sheet::{self, GRID};

use crate::camera::Camera;
use crate::texts;
use crate::textures::SharedTextures;

/// What a view needs from its window.
#[derive(Debug)]
pub struct Params<'a> {
    /// Shared session (selection, gutter, theme).
    pub session: &'a Session,
    /// Shared thumbnail textures.
    pub textures: &'a SharedTextures,
    /// Camera pose forced by the benchmark.
    pub pose: Option<Pose>,
    /// Salt that keeps the widget ids of the two windows apart.
    pub salt: &'static str,
}

/// Result of one frame.
#[derive(Debug, Default, Clone, Copy)]
pub struct Outcome {
    /// Cells that drew a texture this frame.
    pub drawn_textures: usize,
}

/// Executes the view related actions on a camera. Returns `true` if it handled the action.
pub fn apply_view_action(action: Action, camera: &mut Camera, session: &Session) -> bool {
    match action {
        Action::ZoomFit => camera.set_fit(),
        Action::Zoom100 => {
            // The size is only needed to resolve fit mode; 100 % keeps the sheet centre then.
            let layout = sheet::layout(session.snapshot().gutter_pt);
            camera.set_100((1.0, 1.0), &layout.sheet);
        }
        _ => return false,
    }
    true
}

/// View shortcuts of one window (Strg+0 and Strg+1). Call before any widget is shown.
pub fn view_shortcuts(ctx: &egui::Context, camera: &mut Camera, session: &Session) {
    let (fit, hundred) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::COMMAND, Key::Num0),
            i.consume_key(Modifiers::COMMAND, Key::Num1),
        )
    });
    if fit {
        apply_view_action(Action::ZoomFit, camera, session);
    }
    if hundred {
        apply_view_action(Action::Zoom100, camera, session);
    }
}

struct Colors {
    background: Color32,
    sheet: Color32,
    placeholder: Color32,
    placeholder_text: Color32,
    outline: Color32,
    accent: Color32,
}

fn colors(ui: &Ui, theme: Theme) -> Colors {
    Colors {
        background: match theme {
            Theme::Dark => Color32::from_gray(58),
            Theme::Light => Color32::from_gray(176),
        },
        sheet: Color32::WHITE,
        placeholder: Color32::from_gray(226),
        placeholder_text: Color32::from_gray(90),
        outline: Color32::from_gray(150),
        accent: ui.visuals().selection.bg_fill,
    }
}

/// Shows the sheet in the remaining space of `ui`.
pub fn show(ui: &mut Ui, params: &Params<'_>, camera: &mut Camera) -> Outcome {
    let state = params.session.snapshot();
    let layout = sheet::layout(state.gutter_pt);
    let colors = colors(ui, state.theme);

    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    let view = (f64::from(rect.width()), f64::from(rect.height()));
    let view_center = rect.center();
    let id = response.id.with(params.salt);

    if let Some(pose) = params.pose {
        camera.set_pose(pose, view, &layout.sheet);
    }

    // Pan, zoom, click.
    if response.dragged_by(PointerButton::Primary) || response.dragged_by(PointerButton::Middle) {
        let d = response.drag_delta();
        camera.pan((f64::from(d.x), f64::from(d.y)), view, &layout.sheet);
    }
    if response.hovered()
        && let Some(pointer) = ui.input(|i| i.pointer.hover_pos())
    {
        let (wheel, pinch) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
        let factor = f64::from(pinch) * (f64::from(wheel) * 0.0015).exp();
        if (factor - 1.0).abs() > 1e-9 {
            let cursor = pointer - view_center;
            camera.zoom_at(
                factor,
                (f64::from(cursor.x), f64::from(cursor.y)),
                view,
                &layout.sheet,
            );
        }
    }
    let r = camera.resolve(view, &layout.sheet);
    let scale = r.scale as f32;
    let to_screen = |x: f64, y: f64| -> Pos2 {
        Pos2::new(
            view_center.x + ((x - r.center.0) * r.scale) as f32,
            view_center.y + ((y - r.center.1) * r.scale) as f32,
        )
    };
    let to_rect = |c: &sheet::Rect| -> Rect {
        Rect::from_min_size(
            to_screen(c.x, c.y),
            Vec2::new(c.w as f32 * scale, c.h as f32 * scale),
        )
    };
    if response.clicked()
        && let Some(pos) = response.interact_pointer_pos()
    {
        let x = r.center.0 + f64::from(pos.x - view_center.x) / r.scale;
        let y = r.center.1 + f64::from(pos.y - view_center.y) / r.scale;
        let hit = layout.hit(x, y);
        params.session.update(|s| s.selected = hit);
    }

    // Keyboard: arrows move the selection while the view has focus.
    if response.has_focus() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..EventFilter::default()
                },
            );
        });
        let step = ui.input_mut(|i| {
            let mut step = 0_isize;
            for (key, delta) in [
                (Key::ArrowLeft, -1),
                (Key::ArrowRight, 1),
                (Key::ArrowUp, -(GRID.cast_signed())),
                (Key::ArrowDown, GRID.cast_signed()),
            ] {
                if i.consume_key(Modifiers::NONE, key) {
                    step += delta;
                }
            }
            step
        });
        if step != 0 {
            params.session.update(|s| {
                let current = s.selected.map_or(0, usize::cast_signed);
                let next = (current + step).clamp(0, PLACEMENTS.cast_signed() - 1);
                s.selected = Some(next.cast_unsigned());
            });
        }
    }
    let selected = params.session.snapshot().selected;

    // Accessibility of the view itself.
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::Canvas, true, texts::SHEET_VIEW);
        info.current_text_value = Some(match selected {
            Some(i) => format!("{} ausgewählt", texts::placement(i, i + 1)),
            None => texts::NO_SELECTION.to_owned(),
        });
        info
    });
    ui.ctx().accesskit_node_builder(response.id, |n| {
        n.set_role(Role::Canvas);
    });

    // Drawing.
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::ZERO, colors.background);
    let sheet_rect = to_rect(&layout.sheet);
    painter.rect_filled(
        sheet_rect.translate(Vec2::splat(3.0)),
        CornerRadius::ZERO,
        Color32::from_black_alpha(60),
    );
    painter.rect_filled(sheet_rect, CornerRadius::ZERO, colors.sheet);

    let textures = params.textures.lock();
    let mut drawn = 0;
    let visible = rect.expand(2.0);
    for (i, cell) in layout.cells.iter().enumerate() {
        let cell_rect = to_rect(cell);
        let on_screen = cell_rect.intersects(visible);
        if on_screen {
            let name = texts::placement(i, i + 1);
            if let Some(tex) = textures.get(i) {
                let fitted = cell.fit(tex.size[0] as f64, tex.size[1] as f64);
                painter.image(
                    tex.id,
                    to_rect(&fitted),
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
                painter.rect_stroke(
                    to_rect(&fitted),
                    CornerRadius::ZERO,
                    Stroke::new(1.0, colors.outline),
                    StrokeKind::Outside,
                );
                drawn += 1;
            } else {
                painter.rect_filled(cell_rect, CornerRadius::ZERO, colors.placeholder);
                painter.rect_stroke(
                    cell_rect,
                    CornerRadius::ZERO,
                    Stroke::new(1.0, colors.outline),
                    StrokeKind::Inside,
                );
                let size = (cell_rect.width() * 0.16).clamp(6.0, 28.0);
                if cell_rect.width() > 18.0 {
                    painter.text(
                        cell_rect.center(),
                        Align2::CENTER_CENTER,
                        format!("Seite {}", i + 1),
                        FontId::proportional(size),
                        colors.placeholder_text,
                    );
                }
            }
            // One accessibility node per visible cell (hover only: clicks go to the view).
            let node = ui.interact(
                cell_rect.intersect(rect),
                id.with(("cell", i)),
                Sense::hover(),
            );
            let is_selected = selected == Some(i);
            node.widget_info(|| {
                WidgetInfo::selected(Role::ListBoxOption, true, is_selected, name.clone())
            });
        }
    }
    if let Some(i) = selected
        && let Some(cell) = layout.cells.get(i)
    {
        let cell_rect = to_rect(cell);
        painter.rect_stroke(
            cell_rect,
            CornerRadius::ZERO,
            Stroke::new(4.0, colors.accent),
            StrokeKind::Outside,
        );
    }
    if response.has_focus() {
        painter.rect_stroke(
            rect,
            CornerRadius::ZERO,
            Stroke::new(2.0, ui.visuals().selection.stroke.color),
            StrokeKind::Inside,
        );
    }
    Outcome {
        drawn_textures: drawn,
    }
}
