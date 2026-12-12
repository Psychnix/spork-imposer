// SPDX-License-Identifier: GPL-3.0-or-later

//! The mini navigator in the bottom right corner of the surface (spec `canvas.md` 10.1): the
//! papers and slots as outlines and the visible part as a frame. A click centres the view
//! there, dragging moves it, the wheel over the navigator zooms about the middle of the surface.

use egui::{Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use spork_canvas::{ScreenPoint, Viewport};
use spork_geom::{Point, Rect as World};

use crate::design::tokens::Tokens;

/// Size of the navigator in logical pixels.
pub const SIZE: egui::Vec2 = vec2(180.0, 120.0);

/// Distance from the edges of the surface.
const INSET: f32 = 8.0;

/// Space around the content inside the navigator.
const PAD: f32 = 6.0;

/// What the navigator draws a rectangle of the world as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The paper of a side.
    Paper,
    /// A slot.
    Slot,
}

/// One rectangle of the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item {
    /// Where, in the world.
    pub rect: World,
    /// What.
    pub kind: Kind,
}

/// Whether `inner` lies inside `outer`.
fn holds(outer: World, inner: World) -> bool {
    outer.x0 <= inner.x0 && outer.y0 <= inner.y0 && outer.x1 >= inner.x1 && outer.y1 >= inner.y1
}

/// Whether the navigator is shown: not when everything is in view, and not where there is no room
/// for it.
#[must_use]
pub fn wanted(viewport: &Viewport, bounds: World, area: Rect) -> bool {
    !holds(viewport.visible(), bounds)
        && area.width() >= SIZE.x * 2.0 + INSET
        && area.height() >= SIZE.y * 2.0 + INSET
}

/// Where the navigator sits on `area`.
#[must_use]
pub fn place(area: Rect) -> Rect {
    Rect::from_min_size(
        pos2(area.max.x - SIZE.x - INSET, area.max.y - SIZE.y - INSET),
        SIZE,
    )
}

/// How the world maps into the navigator: scale in pixels per point and the screen position of
/// the world point at the left of the content and its top.
struct Map {
    scale: f32,
    left: f32,
    top: f32,
}

impl Map {
    fn new(frame: Rect, content: World) -> Self {
        let (w, h) = (
            (content.x1 - content.x0).max(1.0) as f32,
            (content.y1 - content.y0).max(1.0) as f32,
        );
        let room = frame.shrink(PAD);
        let scale = (room.width() / w).min(room.height() / h);
        Self {
            scale,
            left: room.center().x - w * scale / 2.0 - content.x0 as f32 * scale,
            top: room.center().y + h * scale / 2.0 + content.y0 as f32 * scale,
        }
    }

    fn rect(&self, world: World) -> Rect {
        Rect::from_min_max(
            pos2(
                self.left + world.x0 as f32 * self.scale,
                self.top - world.y1 as f32 * self.scale,
            ),
            pos2(
                self.left + world.x1 as f32 * self.scale,
                self.top - world.y0 as f32 * self.scale,
            ),
        )
    }
}

/// Moves the view so that the world point `at` is in the middle of the surface.
pub fn centre_on(viewport: &mut Viewport, at: Point) {
    let now = viewport.to_screen(at);
    let middle = viewport.size.center();
    viewport.pan_by(middle.x - now.x, middle.y - now.y);
}

/// Handles what is done with the navigator: a click, a drag or the wheel over it moves the
/// viewport. Returns whether the pointer is over it, so that the surface leaves the wheel alone.
/// It is drawn by [`paint`], after the sheet, so that it lies over it.
pub fn input(ui: &Ui, area: Rect, viewport: &mut Viewport, bounds: World) -> bool {
    if !wanted(viewport, bounds, area) {
        return false;
    }
    let frame = place(area);
    let response = ui.interact(
        frame,
        ui.scope_id().with("canvas-navigator"),
        Sense::click_and_drag(),
    );
    let content = bounds.union(viewport.visible());
    let map = Map::new(frame, content);

    if response.dragged() {
        // The frame follows the pointer by the same distance in the world. `pan_by` moves the
        // content, so the pan goes against the frame on both axes (the world has y up, the
        // navigator has y down, and the pan has y down as well).
        let d = response.drag_delta();
        let zoom = viewport.zoom;
        let scale = f64::from(map.scale).max(f64::EPSILON);
        viewport.pan_by(
            -f64::from(d.x) / scale * zoom,
            -f64::from(d.y) / scale * zoom,
        );
    } else if response.clicked()
        && let Some(p) = response.interact_pointer_pos()
    {
        let world = Point::new(
            f64::from((p.x - map.left) / map.scale),
            f64::from((map.top - p.y) / map.scale),
        );
        centre_on(viewport, world);
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            let centre: ScreenPoint = viewport.size.center();
            viewport.scroll_zoom(f64::from(scroll), centre);
        }
    }
    response.hovered()
}

/// Draws the navigator. This comes after the sheet is drawn, so that the navigator lies over it,
/// and with the viewport the sheet was drawn with, so that the frame is where the surface is.
pub fn paint(
    ui: &Ui,
    tokens: &Tokens,
    area: Rect,
    viewport: &Viewport,
    bounds: World,
    items: &[Item],
) {
    if !wanted(viewport, bounds, area) {
        return;
    }
    let frame = place(area);
    let content = bounds.union(viewport.visible());
    let map = Map::new(frame, content);
    let painter = ui.painter_at(frame);
    painter.rect_filled(frame, 4.0, tokens.surface_1.gamma_multiply(0.85));
    painter.rect_stroke(
        frame,
        4.0,
        Stroke::new(1.0, tokens.border),
        StrokeKind::Inside,
    );
    for item in items {
        let rect = map.rect(item.rect);
        match item.kind {
            Kind::Paper => {
                painter.rect_filled(rect, 0.0, tokens.paper.gamma_multiply(0.9));
                painter.rect_stroke(
                    rect,
                    0.0,
                    Stroke::new(1.0, tokens.text_secondary),
                    StrokeKind::Inside,
                );
            }
            Kind::Slot => {
                painter.rect_filled(rect, 0.0, tokens.text_secondary.gamma_multiply(0.35));
            }
        }
    }
    let view = map.rect(viewport.visible());
    painter.rect_filled(view, 0.0, tokens.accent.gamma_multiply(0.12));
    painter.rect_stroke(
        view,
        0.0,
        Stroke::new(1.5, tokens.accent),
        StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use spork_canvas::ScreenSize;

    fn viewport() -> Viewport {
        Viewport::new(ScreenSize::new(800.0, 600.0))
    }

    #[test]
    fn it_hides_when_everything_is_in_view() {
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let v = viewport();
        let small = World::new(0.0, 0.0, 100.0, 100.0);
        let big = World::new(-5000.0, -5000.0, 5000.0, 5000.0);
        assert!(!wanted(&v, small, area));
        assert!(wanted(&v, big, area));
    }

    #[test]
    fn it_hides_when_the_surface_is_too_small() {
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 200.0));
        let big = World::new(-5000.0, -5000.0, 5000.0, 5000.0);
        assert!(!wanted(&viewport(), big, area));
    }

    #[test]
    fn it_sits_in_the_bottom_right_corner() {
        let area = Rect::from_min_size(pos2(10.0, 10.0), vec2(800.0, 600.0));
        let frame = place(area);
        assert_eq!(frame.size(), SIZE);
        assert_eq!(frame.max, pos2(area.max.x - INSET, area.max.y - INSET));
    }

    #[test]
    fn a_world_point_is_centred_on_the_surface() {
        let mut v = viewport();
        let at = Point::new(300.0, 200.0);
        centre_on(&mut v, at);
        let s = v.to_screen(at);
        let m = v.size.center();
        assert!((s.x - m.x).abs() < 1e-9 && (s.y - m.y).abs() < 1e-9);
    }

    #[test]
    fn the_map_keeps_the_content_inside_the_frame() {
        let frame = Rect::from_min_size(pos2(0.0, 0.0), SIZE);
        let content = World::new(-100.0, -50.0, 900.0, 450.0);
        let map = Map::new(frame, content);
        let r = map.rect(content);
        assert!(frame.contains_rect(r), "{r:?} in {frame:?}");
        // Up in the world is up in the navigator.
        let low = map.rect(World::new(0.0, 0.0, 10.0, 10.0));
        let high = map.rect(World::new(0.0, 100.0, 10.0, 110.0));
        assert!(low.min.y > high.min.y);
    }

    /// Runs frames of the navigator over a big job with these events, one list per frame.
    fn operate(viewport: &mut Viewport, frames: Vec<Vec<egui::Event>>) {
        use crate::design::tokens::{self, Look};
        let tokens = tokens::tokens(Look::Light, tokens::default_accent(Look::Light));
        let ctx = egui::Context::default();
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let bounds = World::new(-5000.0, -5000.0, 5000.0, 5000.0);
        for events in frames {
            let raw = egui::RawInput {
                screen_rect: Some(area),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw, |ui| {
                input(ui, area, viewport, bounds);
                paint(ui, &tokens, area, viewport, bounds, &[]);
            });
            // The textures of the fonts are not uploaded in a test.
            output.textures_delta.clear();
        }
    }

    fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn centre_of(viewport: &Viewport) -> Point {
        viewport.to_world(viewport.size.center())
    }

    #[test]
    fn a_click_centres_the_view_where_it_was_made() {
        let mut viewport = viewport();
        let before = centre_of(&viewport);
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let at = place(area).left_top() + vec2(30.0, 20.0);
        // The point of the world under the pointer, by the map the navigator is drawn with.
        let content = World::new(-5000.0, -5000.0, 5000.0, 5000.0).union(viewport.visible());
        let map = Map::new(place(area), content);
        let expected = Point::new(
            f64::from((at.x - map.left) / map.scale),
            f64::from((map.top - at.y) / map.scale),
        );
        operate(
            &mut viewport,
            vec![
                vec![egui::Event::PointerMoved(at)],
                vec![egui::Event::PointerMoved(at)],
                vec![button(at, true)],
                vec![button(at, false)],
            ],
        );
        let after = centre_of(&viewport);
        assert!(
            after.x < before.x && after.y > before.y,
            "{before:?} -> {after:?}"
        );
        assert!(
            (after.x - expected.x).abs() < 2.0,
            "{after:?} is not {expected:?}"
        );
        assert!(
            (after.y - expected.y).abs() < 2.0,
            "{after:?} is not {expected:?}"
        );
    }

    #[test]
    fn dragging_moves_the_view_by_the_distance_in_the_navigator() {
        let mut viewport = viewport();
        let before = centre_of(&viewport);
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let at = place(area).center();
        let to = at + vec2(12.0, 0.0);
        operate(
            &mut viewport,
            vec![
                vec![egui::Event::PointerMoved(at)],
                vec![egui::Event::PointerMoved(at)],
                vec![button(at, true)],
                vec![egui::Event::PointerMoved(to)],
                vec![egui::Event::PointerMoved(to)],
                vec![button(to, false)],
            ],
        );
        let after = centre_of(&viewport);
        assert!(after.x > before.x + 100.0, "{before:?} -> {after:?}");
        assert!((after.y - before.y).abs() < 1.0, "{before:?} -> {after:?}");
    }

    #[test]
    fn dragging_down_moves_the_frame_down_in_the_world_and_up_moves_it_up() {
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let at = place(area).center();
        for (by, lower) in [(12.0, true), (-12.0, false)] {
            let mut viewport = viewport();
            let before = centre_of(&viewport);
            let to = at + vec2(0.0, by);
            operate(
                &mut viewport,
                vec![
                    vec![egui::Event::PointerMoved(at)],
                    vec![egui::Event::PointerMoved(at)],
                    vec![button(at, true)],
                    vec![egui::Event::PointerMoved(to)],
                    vec![egui::Event::PointerMoved(to)],
                    vec![button(to, false)],
                ],
            );
            let after = centre_of(&viewport);
            // The world has y up: the frame under a pointer that goes down is lower in it.
            if lower {
                assert!(after.y < before.y - 100.0, "{before:?} -> {after:?}");
            } else {
                assert!(after.y > before.y + 100.0, "{before:?} -> {after:?}");
            }
            assert!((after.x - before.x).abs() < 1.0, "{before:?} -> {after:?}");
        }
    }
}
