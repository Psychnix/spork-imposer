// SPDX-License-Identifier: GPL-3.0-or-later

//! What the surface draws over the sheet for the tools (spec `canvas.md` 4.3, last layer, and
//! 5.3): the grips of the selected slots and of the block frame, and the preview of the gesture
//! that runs (rubber band, alignment aids with their distances, guide, measuring, the count at a
//! grid grip, the zoom rectangle).

use egui::{Align2, Color32, FontId, Pos2, Shape, Stroke, StrokeKind, Vec2};
use spork_canvas::gesture::Preview;
use spork_canvas::hit::{GridEdge, HANDLE_PX, Handle, ROTATE_LIFT_PX};
use spork_canvas::ruler::{Ruler, unit_of};
use spork_canvas::{Arrangement, Measure, Panel};
use spork_geom::{Point, Rect, Side};
use spork_model::layout::{GuideOrientation, SlotKey};
use spork_session::Units;

use super::paint::Ctx;
use crate::design::tokens::Tokens;

/// Where the grips are drawn for one side.
#[derive(Clone, Copy, Debug)]
pub struct Grips<'a> {
    /// The side.
    pub panel: Panel,
    /// Selected slots of that side that show the grips of free montage.
    pub slots: &'a [SlotKey],
    /// The frame of the block, where it shows the grips that add and remove columns and rows.
    pub grid: Option<Rect>,
}

fn pos(ctx: &Ctx<'_>, panel: Panel, p: Point) -> Pos2 {
    let s = ctx.viewport.to_screen(panel.to_world(p));
    Pos2::new(ctx.origin.x + s.x as f32, ctx.origin.y + s.y as f32)
}

fn rect(ctx: &Ctx<'_>, panel: Panel, r: Rect) -> egui::Rect {
    egui::Rect::from_two_pos(
        pos(ctx, panel, Point::new(r.x0, r.y0)),
        pos(ctx, panel, Point::new(r.x1, r.y1)),
    )
}

/// The ink of a label chip: text on the surface colour, so it reads on any page image.
fn chip(ctx: &Ctx<'_>, at: Pos2, anchor: Align2, text: &str) {
    let tokens: &Tokens = ctx.tokens;
    let galley = ctx.painter.layout_no_wrap(
        text.to_owned(),
        FontId::proportional(11.0),
        tokens.text_primary,
    );
    let area = anchor
        .anchor_size(at, galley.size())
        .expand2(Vec2::new(4.0, 2.0));
    ctx.painter.rect_filled(area, 3.0, tokens.surface_1);
    ctx.painter.rect_stroke(
        area,
        3.0,
        Stroke::new(1.0, tokens.border_strong),
        StrokeKind::Inside,
    );
    ctx.painter
        .galley(area.min + Vec2::new(4.0, 2.0), galley, tokens.text_primary);
}

/// The grips of the selected slots and of the block frame (spec 5.3 no. 3, core 8.2).
pub fn grips(ctx: &Ctx<'_>, grips: &Grips<'_>, slot_rect: &dyn Fn(SlotKey) -> Option<Rect>) {
    let accent = ctx.tokens.canvas_selection;
    let square = |at: Pos2, fill: Color32| {
        let r = egui::Rect::from_center_size(at, Vec2::splat(HANDLE_PX as f32 + 2.0));
        ctx.painter.rect_filled(r, 1.0, fill);
        ctx.painter
            .rect_stroke(r, 1.0, Stroke::new(1.0, accent), StrokeKind::Inside);
    };
    let lift = ctx.viewport.px(ROTATE_LIFT_PX);
    for key in grips.slots {
        let Some(slot) = slot_rect(*key) else {
            continue;
        };
        for handle in Handle::ALL {
            let at = pos(ctx, grips.panel, handle.position(slot, lift));
            if handle == Handle::Rotate {
                let top = pos(ctx, grips.panel, Handle::Top.position(slot, 0.0));
                ctx.painter
                    .line_segment([top, at], Stroke::new(1.0, accent));
                ctx.painter.circle(
                    at,
                    HANDLE_PX as f32 / 2.0 + 1.0,
                    Color32::WHITE,
                    Stroke::new(1.0, accent),
                );
            } else {
                square(at, Color32::WHITE);
            }
        }
    }
    if let Some(form) = grips.grid {
        for edge in GridEdge::ALL {
            let at = pos(ctx, grips.panel, edge.position(form));
            let r = egui::Rect::from_center_size(at, Vec2::splat(HANDLE_PX as f32 + 4.0));
            ctx.painter.rect_filled(r, 2.0, accent);
            ctx.painter
                .rect_stroke(r, 2.0, Stroke::new(1.0, Color32::WHITE), StrokeKind::Inside);
        }
    }
}

/// The measurement as the chip on the sheet says it, in `unit`. The measurement was taken in the
/// unit of the tool at that time; the unit shown now may be another one, and the distance has to
/// stay the same.
fn measure_text(measure: &Measure, unit: Units) -> String {
    let measure = measure.in_unit(unit_of(unit));
    format!(
        "{:.2} {} (\u{394}x {:.2}, \u{394}y {:.2}, {:.1}\u{b0})",
        measure.length,
        super::options::unit_label(unit),
        measure.dx,
        measure.dy,
        measure.angle
    )
}

/// The preview of the gesture that runs. `paper` is the paper of the side the guides run over.
pub fn preview(
    ctx: &Ctx<'_>,
    arrangement: &Arrangement,
    preview: &Preview,
    paper: Rect,
    unit: Units,
    ruler: &Ruler,
) {
    let panel = |side: Side| arrangement.panel(side).copied();
    let accent = ctx.tokens.canvas_selection;
    let aid = ctx.tokens.accent;
    match preview {
        Preview::Clear => {}
        Preview::RubberBand { side, rect: r } => {
            let Some(panel) = panel(*side) else { return };
            let screen = rect(ctx, panel, *r);
            ctx.painter
                .rect_filled(screen, 0.0, accent.gamma_multiply(0.15));
            ctx.painter
                .rect_stroke(screen, 0.0, Stroke::new(1.0, accent), StrokeKind::Inside);
        }
        Preview::Snap { side, lines, gaps } => {
            let Some(panel) = panel(*side) else { return };
            for line in lines {
                let points = [pos(ctx, panel, line.from), pos(ctx, panel, line.to)];
                ctx.painter
                    .extend(Shape::dashed_line(&points, Stroke::new(1.0, aid), 4.0, 3.0));
            }
            for gap in gaps {
                let (a, b) = (pos(ctx, panel, gap.line.from), pos(ctx, panel, gap.line.to));
                ctx.painter.line_segment([a, b], Stroke::new(1.0, aid));
                let text = format!("{:.2}", ctx.unit.from_pt(gap.distance));
                chip(ctx, a.lerp(b, 0.5), Align2::CENTER_CENTER, &text);
            }
        }
        Preview::Guide {
            side,
            orientation,
            at,
        } => {
            let Some(at) = at else { return };
            let Some(panel) = panel(*side) else { return };
            let (from, to) = match orientation {
                GuideOrientation::Vertical => {
                    (Point::new(*at, paper.y0), Point::new(*at, paper.y1))
                }
                GuideOrientation::Horizontal => {
                    (Point::new(paper.x0, *at), Point::new(paper.x1, *at))
                }
            };
            ctx.painter.line_segment(
                [pos(ctx, panel, from), pos(ctx, panel, to)],
                Stroke::new(1.0, ctx.colours.guide),
            );
        }
        Preview::Measure {
            side,
            from,
            to,
            measure,
        } => {
            let Some(panel) = panel(*side) else { return };
            let (a, b) = (pos(ctx, panel, *from), pos(ctx, panel, *to));
            let stroke = Stroke::new(1.5, accent);
            ctx.painter.line_segment([a, b], stroke);
            for end in [a, b] {
                ctx.painter.circle_filled(end, 3.0, accent);
            }
            let text = measure_text(&ruler.orient(*measure), unit);
            chip(ctx, b + Vec2::new(8.0, -8.0), Align2::LEFT_BOTTOM, &text);
        }
        Preview::Count {
            side,
            edge: _,
            at,
            count,
        } => {
            let Some(panel) = panel(*side) else { return };
            chip(
                ctx,
                pos(ctx, panel, *at) + Vec2::new(10.0, -10.0),
                Align2::LEFT_BOTTOM,
                &count.to_string(),
            );
        }
        Preview::DropTargets { side, slots } => {
            let Some(panel) = panel(*side) else { return };
            for (n, slot) in slots.iter().enumerate() {
                let screen = rect(ctx, panel, *slot);
                ctx.painter
                    .rect_filled(screen, 0.0, accent.gamma_multiply(0.18));
                ctx.painter
                    .rect_stroke(screen, 0.0, Stroke::new(2.0, accent), StrokeKind::Inside);
                // With several targets the numbers say which page goes where.
                if slots.len() > 1 {
                    chip(
                        ctx,
                        screen.center(),
                        Align2::CENTER_CENTER,
                        &(n + 1).to_string(),
                    );
                }
            }
        }
        Preview::Zoom { rect: world } => {
            let (a, b) = ctx.viewport.rect_to_screen(*world);
            let r = egui::Rect::from_two_pos(
                Pos2::new(ctx.origin.x + a.x as f32, ctx.origin.y + a.y as f32),
                Pos2::new(ctx.origin.x + b.x as f32, ctx.origin.y + b.y as f32),
            );
            ctx.painter.rect_filled(r, 0.0, accent.gamma_multiply(0.12));
            ctx.painter
                .rect_stroke(r, 0.0, Stroke::new(1.0, accent), StrokeKind::Inside);
        }
    }
}

#[cfg(test)]
mod tests {
    use spork_canvas::ruler::measure;
    use spork_geom::{Point, Unit};

    use super::*;

    #[test]
    fn the_chip_says_the_distance_in_the_unit_that_is_chosen_now() {
        // 25.4 mm across and 12.7 mm up, measured in millimetres.
        let taken = measure(
            Point::new(0.0, 0.0),
            Point::new(Unit::Mm.to_pt(25.4), Unit::Mm.to_pt(12.7)),
            Unit::Mm,
        );
        assert_eq!(
            measure_text(&taken, Units::Mm),
            "28.40 mm (\u{394}x 25.40, \u{394}y 12.70, 26.6\u{b0})"
        );
        // The unit of the tool changed afterwards: the same distance, said in inches.
        assert_eq!(
            measure_text(&taken, Units::In),
            "1.12 in (\u{394}x 1.00, \u{394}y 0.50, 26.6\u{b0})"
        );
        assert_eq!(
            measure_text(&taken, Units::Cm),
            "2.84 cm (\u{394}x 2.54, \u{394}y 1.27, 26.6\u{b0})"
        );
    }
}
