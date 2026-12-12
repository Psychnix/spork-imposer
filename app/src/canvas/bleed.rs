// SPDX-License-Identifier: GPL-3.0-or-later

//! The layers a page with generated bleed is drawn in.
//!
//! The output draws such a page once, cut at the trim box, and then once more for each of the
//! eight strips around the trim: reflected across the trim edge (mirror) or, for stretch, the
//! outer millimetre of the page spread over the width of the strip. The preview draws the same
//! layers, so that the sheet shows what will be printed. The rules are those of the output
//! (`spork-pdf`, which the app does not link): the strips and their maps are checked here against
//! the meaning they have there, and an entry in `docs/specs/engine-backlog.md` asks for them to
//! come from the engine.

use spork_geom::{Point, Rect, Transform};
use spork_model::imposed::{BleedGen, Placement};
use spork_model::job::BleedMode;

/// The outer strip of the page a stretched bleed spreads over the bleed width: 1 mm.
const STRETCH_STRIP: f64 = 72.0 / 25.4;

/// One drawing of the page: where its source space ends up on the sheet and the part of the sheet
/// it may show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    /// From the source page to the sheet.
    pub transform: Transform,
    /// The corners of the part of the sheet the layer shows, in order round the rectangle. A
    /// freely turned slot turns the rectangle with it.
    pub area: [Point; 4],
}

/// The layers of `placement`: the page cut at the trim and the strips of its bleed.
#[must_use]
pub fn layers(placement: &Placement, bleed: BleedGen) -> Vec<Layer> {
    // A freely turned slot: the strips lie in the frame of the trim before the turn, and the
    // frame is turned into place on the sheet.
    let framed = bleed
        .frame
        .and_then(|f| f.turn.inverse().map(|back| (f, back)));
    let (trim, turn, ctm) = match framed {
        Some((f, back)) => (f.trim, f.turn, placement.ctm.then(back)),
        None => (placement.trim_rect, Transform::IDENTITY, placement.ctm),
    };
    let area = |r: Rect| {
        [
            Point::new(r.x0, r.y0),
            Point::new(r.x1, r.y0),
            Point::new(r.x1, r.y1),
            Point::new(r.x0, r.y1),
        ]
        .map(|p| turn.apply(p))
    };
    let mut out = vec![Layer {
        transform: ctm.then(turn),
        area: area(trim),
    }];
    let ins = bleed.insets;
    let mode = bleed.mode;
    // Each strip: the span along x, along y and, for a span that is a bleed edge, the map of
    // its axis. The page is reflected across the edge, so the middle spans keep the page.
    let left = (
        trim.x0 - ins.left,
        trim.x0,
        edge_map(trim.x0, ins.left, trim.width(), mode),
    );
    let right = (
        trim.x1,
        trim.x1 + ins.right,
        edge_map(trim.x1, ins.right, trim.width(), mode),
    );
    let bottom = (
        trim.y0 - ins.bottom,
        trim.y0,
        edge_map(trim.y0, ins.bottom, trim.height(), mode),
    );
    let top = (
        trim.y1,
        trim.y1 + ins.top,
        edge_map(trim.y1, ins.top, trim.height(), mode),
    );
    let middle_x = (trim.x0, trim.x1, None);
    let middle_y = (trim.y0, trim.y1, None);
    for (x, y) in [
        (left, middle_y),
        (right, middle_y),
        (middle_x, bottom),
        (middle_x, top),
        (left, bottom),
        (right, bottom),
        (left, top),
        (right, top),
    ] {
        let strip = Rect::new(x.0, y.0, x.1, y.1);
        if strip.width() <= 0.0 || strip.height() <= 0.0 {
            continue;
        }
        let (sx, ex) = x.2.unwrap_or((1.0, 0.0));
        let (sy, ey) = y.2.unwrap_or((1.0, 0.0));
        let map = Transform::new(sx, 0.0, 0.0, sy, ex, ey);
        out.push(Layer {
            transform: ctm.then(map).then(turn),
            area: area(strip),
        });
    }
    out
}

/// The map of one axis for a bleed strip at the trim edge `edge`: `x → scale·x + offset`.
/// Mirroring reflects across the edge; stretching reflects the outer millimetre of the page and
/// spreads it over the bleed width, so the strip joins the page without a seam.
fn edge_map(edge: f64, width: f64, page: f64, mode: BleedMode) -> Option<(f64, f64)> {
    if width <= 0.0 {
        return None;
    }
    let factor = match mode {
        BleedMode::Stretch => width / STRETCH_STRIP.min(page),
        BleedMode::Mirror | BleedMode::Scale => 1.0,
    };
    // x' = edge − factor·(x − edge)
    Some((-factor, edge * (1.0 + factor)))
}

#[cfg(test)]
mod tests {
    use spork_geom::Insets;
    use spork_model::imposed::BleedFrame;

    use super::*;

    fn placement() -> Placement {
        let (store, view) = crate::canvas::testing::store_of("booklet-saddle-16");
        let loaded = crate::canvas::scenes::load(&store, &view).unwrap();
        let mut placement = loaded.sheet.front.placements[0].clone();
        // Upright, one point of the page per point of the sheet, the trim at 100..300 by 50..450.
        placement.trim_rect = Rect::new(100.0, 50.0, 300.0, 450.0);
        placement.ctm = Transform::translate(100.0, 50.0);
        placement
    }

    fn bleed(mode: BleedMode, width: f64, frame: Option<BleedFrame>) -> BleedGen {
        BleedGen {
            mode,
            insets: Insets {
                left: width,
                right: width,
                top: width,
                bottom: width,
            },
            frame,
        }
    }

    fn close(a: Point, b: Point) -> bool {
        (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9
    }

    #[test]
    fn the_page_and_eight_strips_make_nine_layers() {
        let layers = layers(&placement(), bleed(BleedMode::Mirror, 9.0, None));
        assert_eq!(layers.len(), 9);
        // The first is the page itself, cut at the trim.
        assert_eq!(layers[0].transform, placement().ctm);
        assert!(close(layers[0].area[0], Point::new(100.0, 50.0)));
        assert!(close(layers[0].area[2], Point::new(300.0, 450.0)));
    }

    #[test]
    fn a_strip_that_has_no_width_is_not_drawn() {
        let mut generated = bleed(BleedMode::Mirror, 9.0, None);
        generated.insets.left = 0.0;
        generated.insets.top = 0.0;
        // Left, top and the three strips that touch them are gone: 9 − 5.
        assert_eq!(layers(&placement(), generated).len(), 4);
    }

    #[test]
    fn mirroring_shows_the_page_across_the_trim_edge() {
        let layers = layers(&placement(), bleed(BleedMode::Mirror, 9.0, None));
        // The left strip: the page point 4 points inside the trim shows 4 points outside it.
        let left = layers[1];
        assert!(close(left.area[0], Point::new(91.0, 50.0)));
        let inside = Point::new(4.0, 200.0);
        assert!(close(
            left.transform.apply(inside),
            Point::new(100.0 - 4.0, 250.0)
        ));
        // The edge itself stays where it is, and the height is not changed.
        assert!(close(
            left.transform.apply(Point::new(0.0, 0.0)),
            Point::new(100.0, 50.0)
        ));
        // The corner strip at the top right reflects both ways.
        let corner = layers[8];
        assert!(close(
            corner.transform.apply(Point::new(200.0, 400.0)),
            Point::new(300.0, 450.0)
        ));
        assert!(close(
            corner.transform.apply(Point::new(196.0, 396.0)),
            Point::new(304.0, 454.0)
        ));
    }

    #[test]
    fn stretching_spreads_the_outer_millimetre_over_the_strip() {
        let width = 3.0 * STRETCH_STRIP;
        let layers = layers(&placement(), bleed(BleedMode::Stretch, width, None));
        let left = layers[1];
        // The edge stays, and the page point 1 mm inside lands on the outer edge of the strip.
        assert!(close(
            left.transform.apply(Point::new(0.0, 0.0)),
            Point::new(100.0, 50.0)
        ));
        assert!(close(
            left.transform.apply(Point::new(STRETCH_STRIP, 0.0)),
            Point::new(100.0 - width, 50.0)
        ));
    }

    #[test]
    fn a_freely_turned_slot_lays_the_strips_out_in_the_frame_before_the_turn() {
        let mut placement = placement();
        // The page turned by 30° about the centre of its trim; the trim box of the placement is
        // the bounding box of the turned trim, and the frame holds the trim itself.
        let trim = Rect::new(100.0, 50.0, 300.0, 450.0);
        let centre = trim.center();
        let turn = Transform::translate(-centre.x, -centre.y)
            .then(Transform::rotate_cw(30.0))
            .then(Transform::translate(centre.x, centre.y));
        placement.ctm = placement.ctm.then(turn);
        placement.trim_rect = turn.apply_rect(trim);
        let frame = BleedFrame { trim, turn };
        let layers = layers(&placement, bleed(BleedMode::Mirror, 9.0, Some(frame)));
        assert_eq!(layers.len(), 9);
        // The page is where the placement puts it, and the strips turn with it.
        assert!(layers[0].transform.approx_eq(placement.ctm));
        assert!(close(
            layers[0].area[0],
            turn.apply(Point::new(100.0, 50.0))
        ));
        assert!(close(
            layers[0].area[2],
            turn.apply(Point::new(300.0, 450.0))
        ));
        assert!(close(layers[1].area[0], turn.apply(Point::new(91.0, 50.0))));
        // A mirrored strip shows the page across the edge of the trim as it was before the turn.
        let inside = Point::new(4.0, 200.0);
        assert!(close(
            layers[1].transform.apply(inside),
            turn.apply(Point::new(96.0, 250.0))
        ));
    }
}
