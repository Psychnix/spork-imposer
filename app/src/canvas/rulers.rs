// SPDX-License-Identifier: GPL-3.0-or-later

//! The rulers along the top and the left edge of the surface (spec `canvas.md` 10.3): ticks and
//! labels from the core (`spork_canvas::ruler`), in the display unit, with a mark where the
//! pointer is.

use egui::epaint::TextShape;
use egui::{Align2, FontId, Painter, Pos2, Rect, Stroke, pos2, vec2};
use spork_canvas::ruler::{self, Ruler, Tick};
use spork_canvas::{Panel, Viewport};
use spork_geom::{Point, Unit};
use spork_i18n::Lang;

use crate::design::tokens::Tokens;

/// Width of the left and height of the top ruler, in logical pixels.
pub const SIZE: f32 = 20.0;

/// Length of a labelled tick and of the others.
const MAJOR_LEN: f32 = 10.0;
const MINOR_LEN: f32 = 5.0;

/// What the rulers are drawn for.
#[allow(
    missing_debug_implementations,
    reason = "borrows the painter of the frame"
)]
pub struct Rulers<'a> {
    /// Where to paint.
    pub painter: &'a Painter,
    /// The whole area, rulers included.
    pub area: Rect,
    /// The viewport of the surface inside the rulers.
    pub viewport: &'a Viewport,
    /// Zero and direction of the side the rulers belong to.
    pub ruler: Ruler,
    /// That side in the world.
    pub panel: Panel,
    /// The display unit.
    pub unit: Unit,
    /// The pointer, where it is over the surface.
    pub pointer: Option<Pos2>,
    /// Colours.
    pub tokens: &'a Tokens,
    /// Language, for the decimal separator of the labels.
    pub lang: Lang,
    /// A note in the corner of the rulers, such as that the sheet has no plate.
    pub note: Option<&'a str>,
}

/// The part of `area` the surface keeps when the rulers are shown.
#[must_use]
pub fn inner(area: Rect) -> Rect {
    Rect::from_min_max(area.min + vec2(SIZE, SIZE), area.max)
}

/// A tick value as a label: at most three decimals, none for a whole number.
#[must_use]
pub fn label(value: f64, lang: Lang) -> String {
    let text = format!("{value:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    let text = if text == "-0" || text.is_empty() {
        "0"
    } else {
        text
    };
    match lang {
        Lang::De => text.replace('.', ","),
        Lang::En => text.to_owned(),
    }
}

/// The ticks of both rulers for what the viewport shows of the side: `(top, left)`.
#[must_use]
pub fn visible_ticks(
    viewport: &Viewport,
    ruler: &Ruler,
    panel: &Panel,
    unit: Unit,
) -> (Vec<Tick>, Vec<Tick>) {
    let visible = viewport.visible();
    let a = ruler.to_ruler(panel.to_sheet(Point::new(visible.x0, visible.y0)));
    let b = ruler.to_ruler(panel.to_sheet(Point::new(visible.x1, visible.y1)));
    (
        ruler::ticks(a.x, b.x, viewport.zoom, unit),
        ruler::ticks(a.y, b.y, viewport.zoom, unit),
    )
}

/// Draws the corner and both rulers.
pub fn draw(r: &Rulers<'_>) {
    let inner = inner(r.area);
    let top = Rect::from_min_max(
        pos2(inner.min.x, r.area.min.y),
        pos2(r.area.max.x, inner.min.y),
    );
    let left = Rect::from_min_max(
        pos2(r.area.min.x, inner.min.y),
        pos2(inner.min.x, r.area.max.y),
    );
    let corner = Rect::from_min_max(r.area.min, inner.min);
    let t = r.tokens;
    let border = Stroke::new(1.0, t.border);
    for rect in [corner, top, left] {
        r.painter.rect_filled(rect, 0.0, t.surface_2);
    }
    r.painter.hline(top.x_range(), top.max.y, border);
    r.painter.vline(left.max.x, left.y_range(), border);

    let (across, down) = visible_ticks(r.viewport, &r.ruler, &r.panel, r.unit);
    let to_screen = |x: f64, y: f64| {
        let sheet = r.ruler.to_sheet(Point::new(x, y));
        let s = r.viewport.to_screen(r.panel.to_world(sheet));
        pos2(inner.min.x + s.x as f32, inner.min.y + s.y as f32)
    };
    let font = FontId::proportional(9.0);
    let stroke = Stroke::new(1.0, t.text_secondary);

    let painter = r.painter.with_clip_rect(top);
    for tick in &across {
        let x = to_screen(tick.at, 0.0).x;
        let len = if tick.major { MAJOR_LEN } else { MINOR_LEN };
        painter.vline(x, (top.max.y - len)..=top.max.y, stroke);
        if tick.major {
            painter.text(
                pos2(x + 2.0, top.min.y + 1.0),
                Align2::LEFT_TOP,
                label(tick.value, r.lang),
                font.clone(),
                t.text_secondary,
            );
        }
    }
    let painter = r.painter.with_clip_rect(left);
    for tick in &down {
        let y = to_screen(0.0, tick.at).y;
        let len = if tick.major { MAJOR_LEN } else { MINOR_LEN };
        painter.hline((left.max.x - len)..=left.max.x, y, stroke);
        if tick.major {
            // The label reads upwards, next to the tick.
            let galley =
                painter.layout_no_wrap(label(tick.value, r.lang), font.clone(), t.text_secondary);
            painter.add(
                TextShape::new(pos2(left.min.x + 1.0, y - 2.0), galley, t.text_secondary)
                    .with_angle(-std::f32::consts::FRAC_PI_2),
            );
        }
    }

    if let Some(note) = r.note {
        // The corner itself is too small for words: they start in it, on the inside, so that
        // no tick is hidden.
        let painter = r.painter.with_clip_rect(r.area);
        let galley = painter.layout_no_wrap(note.to_owned(), font.clone(), t.text_secondary);
        let at = inner.min + vec2(2.0, 2.0);
        let back = Rect::from_min_size(at, galley.size()).expand(2.0);
        painter.rect_filled(back, 2.0, t.surface_2);
        painter.galley(at, galley, t.text_secondary);
    }

    if let Some(pointer) = r.pointer.filter(|p| inner.contains(*p)) {
        let mark = Stroke::new(1.0, t.accent);
        r.painter
            .with_clip_rect(top)
            .vline(pointer.x, top.y_range(), mark);
        r.painter
            .with_clip_rect(left)
            .hline(left.x_range(), pointer.y, mark);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_have_no_trailing_zeros_and_follow_the_language() {
        assert_eq!(label(10.0, Lang::En), "10");
        assert_eq!(label(2.5, Lang::En), "2.5");
        assert_eq!(label(2.5, Lang::De), "2,5");
        assert_eq!(label(0.125, Lang::En), "0.125");
        assert_eq!(label(-0.0001, Lang::En), "0");
        assert_eq!(label(-5.0, Lang::De), "-5");
    }

    /// The viewport, ruler and panel of the booklet fitted into a window of 800 × 600.
    fn booklet() -> (Viewport, Ruler, Panel) {
        use spork_canvas::{Arrangement, ScreenSize, SideMode};
        use spork_session::RulerOrigin;

        let (store, view) = crate::canvas::testing::store_of("booklet-saddle-16");
        let loaded = crate::canvas::scenes::load(&store, &view).expect("a sheet");
        let size = ScreenSize::new(800.0, 600.0);
        let arrangement = Arrangement::new(
            loaded.sheet.paper_rect,
            loaded.sheet.work_style,
            loaded.sheet.back.is_some(),
            SideMode::Front,
            size,
            24.0,
        );
        let mut viewport = Viewport::new(size);
        viewport.fit(arrangement.bounds, 24.0);
        let ruler = Ruler::new(loaded.sheet, RulerOrigin::default());
        (viewport, ruler, arrangement.panels[0])
    }

    #[test]
    fn the_ticks_cover_what_the_viewport_shows_in_the_unit_of_the_display() {
        let (viewport, ruler, panel) = booklet();
        let (across, down) = visible_ticks(&viewport, &ruler, &panel, Unit::Mm);
        for ticks in [&across, &down] {
            assert!(ticks.iter().any(|t| t.major), "labelled ticks");
            assert!(ticks.windows(2).all(|w| w[0].at < w[1].at), "in order");
            // A tick is a whole step of the unit: value × points per unit is its position.
            let per = ruler::pt_per_unit(Unit::Mm);
            assert!(ticks.iter().all(|t| (t.value * per - t.at).abs() < 1e-6));
        }
        // The ruler starts at the bottom left of the paper: zero is among the ticks across.
        assert!(across.iter().any(|t| t.value == 0.0 && t.major));
    }

    #[test]
    fn the_rulers_are_labelled_in_the_language_of_the_window() {
        use crate::design::tokens::{self, Look};

        let (viewport, ruler, panel) = booklet();
        let tokens = tokens::tokens(Look::Light, tokens::default_accent(Look::Light));
        let ctx = egui::Context::default();
        crate::design::fonts::install(&ctx);
        let mut labels = Vec::new();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
            draw(&Rulers {
                painter: ui.painter(),
                area,
                viewport: &viewport,
                ruler,
                panel,
                unit: Unit::Mm,
                pointer: Some(pos2(300.0, 300.0)),
                tokens: &tokens,
                lang: Lang::En,
                note: Some("Plate not set"),
            });
        });
        output.textures_delta.clear();
        for clipped in std::mem::take(&mut output.shapes) {
            if let egui::Shape::Text(text) = clipped.shape {
                labels.push(text.galley.text().to_owned());
            }
        }
        assert!(labels.iter().any(|l| l == "0"), "{labels:?}");
        // At least the labels of the top ruler and of the left one.
        assert!(labels.len() >= 4, "{labels:?}");
        assert!(labels.iter().any(|l| l == "Plate not set"), "{labels:?}");
    }

    #[test]
    fn a_plate_origin_on_a_sheet_without_a_plate_is_noted() {
        use spork_session::{RulerBox, RulerCorner, RulerOrigin};

        let (store, view) = crate::canvas::testing::store_of("booklet-saddle-16");
        let loaded = crate::canvas::scenes::load(&store, &view).expect("a sheet");
        assert!(
            loaded.sheet.plate_rect.is_none(),
            "the booklet has no plate"
        );
        let of = |area| RulerOrigin {
            area,
            corner: RulerCorner::BottomLeft,
        };
        assert!(ruler::plate_unset(loaded.sheet, of(RulerBox::Plate)));
        assert!(!ruler::plate_unset(loaded.sheet, of(RulerBox::Sheet)));
        assert!(!ruler::plate_unset(loaded.sheet, of(RulerBox::Printable)));
        let mut plated = loaded.sheet.clone();
        plated.plate_rect = Some(plated.paper_rect);
        assert!(!ruler::plate_unset(&plated, of(RulerBox::Plate)));
    }

    #[test]
    fn the_surface_keeps_what_the_rulers_leave() {
        let area = Rect::from_min_size(pos2(10.0, 20.0), vec2(300.0, 200.0));
        let inner = inner(area);
        assert_eq!(inner.min, pos2(10.0 + SIZE, 20.0 + SIZE));
        assert_eq!(inner.max, area.max);
    }
}
