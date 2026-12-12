// SPDX-License-Identifier: GPL-3.0-or-later

//! Acceptance tests 1–3 of spec `canvas` 11: viewport, arrangement of the sides, rulers.

mod support;

use spork_canvas::arrange::{Arrangement, Overview, SideMode, gap};
use spork_canvas::ruler::{major_step, measure, round_pt, rounding_step, ticks};
use spork_canvas::viewport::{
    KEEP_VISIBLE, MAX_PERCENT, MIN_PERCENT, ScreenPoint, ScreenSize, Viewport, ZOOM_STEPS,
};
use spork_canvas::{Ruler, ScreenSize as Size2};
use spork_geom::{Point, Rect, Side, Size, Unit};
use spork_model::layout::WorkStyle;
use spork_session::{RulerBox, RulerCorner, RulerOrigin};

const MM: f64 = 72.0 / 25.4;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn close_pt(a: Point, b: Point) -> bool {
    close(a.x, b.x) && close(a.y, b.y)
}

fn view() -> Viewport {
    Viewport::new(ScreenSize::new(1200.0, 800.0))
}

// --- 1. Viewport -----------------------------------------------------------------------------

#[test]
fn screen_and_world_round_trip() {
    let mut v = view();
    v.zoom_at(2.7, ScreenPoint::new(300.0, 200.0));
    v.pan_by(-41.0, 17.5);
    for p in [
        Point::new(0.0, 0.0),
        Point::new(123.4, -56.7),
        Point::new(2000.0, 900.0),
    ] {
        assert!(close_pt(v.to_world(v.to_screen(p)), p));
    }
    // y grows downwards on the screen.
    let a = v.to_screen(Point::new(0.0, 0.0));
    let b = v.to_screen(Point::new(0.0, 10.0));
    assert!(b.y < a.y);
}

#[test]
fn zoom_keeps_the_point_under_the_pointer() {
    let mut v = view();
    let at = ScreenPoint::new(321.0, 456.0);
    let before = v.to_world(at);
    v.wheel(3.0, at);
    assert!(close_pt(v.to_world(at), before));
    v.zoom_by(0.37, at);
    assert!(close_pt(v.to_world(at), before));
    v.step_in(at);
    assert!(close_pt(v.to_world(at), before));
}

#[test]
fn natural_size_is_96_pixels_per_inch() {
    let v = view();
    assert!(close(v.zoom, 96.0 / 72.0));
    assert!(close(v.percent(), 100.0));
    // One inch is 96 pixels.
    let a = v.to_screen(Point::new(0.0, 0.0));
    let b = v.to_screen(Point::new(72.0, 0.0));
    assert!(close(b.x - a.x, 96.0));
}

#[test]
fn zoom_is_limited() {
    let mut v = view();
    v.zoom_by(1e9, ScreenPoint::new(0.0, 0.0));
    assert!(close(v.percent(), MAX_PERCENT));
    v.zoom_by(1e-9, ScreenPoint::new(0.0, 0.0));
    assert!(close(v.percent(), MIN_PERCENT));
}

#[test]
fn zoom_steps_go_to_the_next_step() {
    let mut v = view();
    let c = v.size.center();
    v.step_in(c);
    assert!(close(v.percent(), 150.0));
    v.step_out(c);
    assert!(close(v.percent(), 100.0));
    v.step_out(c);
    assert!(close(v.percent(), 200.0 / 3.0));
    // Between steps: in goes to the next step above.
    v.zoom_at(v.natural_zoom() * 1.1, c);
    v.step_in(c);
    assert!(close(v.percent(), 150.0));
    // The steps are sorted and span the limits.
    assert!(ZOOM_STEPS.windows(2).all(|w| w[0] < w[1]));
    assert!(close(ZOOM_STEPS[0], MIN_PERCENT));
    assert!(close(ZOOM_STEPS[ZOOM_STEPS.len() - 1], MAX_PERCENT));
    // At the limits the steps stay there.
    v.zoom_at(v.natural_zoom() * 64.0, c);
    v.step_in(c);
    assert!(close(v.percent(), MAX_PERCENT));
}

#[test]
fn fit_centres_the_rectangle_with_its_margin() {
    let mut v = view();
    let r = Rect::new(100.0, 50.0, 1100.0, 750.0);
    v.fit(r, 24.0);
    let (a, b) = v.rect_to_screen(r);
    let (left, right) = (a.x.min(b.x), a.x.max(b.x));
    let (top, bottom) = (a.y.min(b.y), a.y.max(b.y));
    // The tighter axis touches the margin, the other is centred.
    assert!(close(left, 1200.0 - right));
    assert!(close(top, 800.0 - bottom));
    assert!(close(left.min(top), 24.0));
    assert!(left >= 24.0 - 1e-6 && top >= 24.0 - 1e-6);
}

#[test]
fn panning_keeps_part_of_the_content_visible() {
    let mut v = view();
    let content = Rect::new(0.0, 0.0, 600.0, 400.0);
    v.fit(content, 24.0);
    v.pan_by(1e6, 1e6);
    v.clamp_pan(content);
    let (a, b) = v.rect_to_screen(content);
    let (left, top) = (a.x.min(b.x), a.y.min(b.y));
    assert!(close(left, 1200.0 - KEEP_VISIBLE));
    assert!(close(top, 800.0 - KEEP_VISIBLE));
    v.pan_by(-1e6, -1e6);
    v.clamp_pan(content);
    let (a, b) = v.rect_to_screen(content);
    let (right, bottom) = (a.x.max(b.x), a.y.max(b.y));
    assert!(close(right, KEEP_VISIBLE));
    assert!(close(bottom, KEEP_VISIBLE));
}

// --- 2. Arrangement --------------------------------------------------------------------------

#[test]
fn side_by_side_goes_beside_on_wide_and_below_on_narrow_areas() {
    let paper = Rect::new(0.0, 0.0, 700.0 * MM, 500.0 * MM);
    let wide = Arrangement::new(
        paper,
        WorkStyle::WorkAndBack,
        true,
        SideMode::SideBySide,
        Size2::new(1600.0, 600.0),
        24.0,
    );
    let back = wide.panel(Side::Back).expect("back");
    let corner = back.to_world(Point::new(paper.x0, paper.y0));
    assert!(close(corner.x, paper.x1 + gap(paper.width())));
    assert!(close(corner.y, paper.y0));

    let narrow = Arrangement::new(
        paper,
        WorkStyle::WorkAndBack,
        true,
        SideMode::SideBySide,
        Size2::new(500.0, 1200.0),
        24.0,
    );
    let back = narrow.panel(Side::Back).expect("back");
    let corner = back.to_world(Point::new(paper.x0, paper.y1));
    assert!(close(corner.x, paper.x0));
    assert!(close(corner.y, paper.y0 - gap(paper.height())));
    // A point of the back is found on its panel.
    let p = back.to_world(Point::new(10.0, 10.0));
    assert_eq!(
        narrow.panel_at(p, paper).map(|panel| panel.side),
        Some(Side::Back)
    );
}

#[test]
fn without_a_back_only_the_front_shows() {
    let paper = Rect::new(0.0, 0.0, 500.0, 300.0);
    for mode in [SideMode::Back, SideMode::SideBySide, SideMode::SeeThrough] {
        let a = Arrangement::new(
            paper,
            WorkStyle::Simplex,
            false,
            mode,
            Size2::new(800.0, 600.0),
            24.0,
        );
        assert_eq!(a.panels.len(), 1);
        assert_eq!(a.panels[0].side, Side::Front);
    }
}

#[test]
fn see_through_lays_the_back_onto_the_front() {
    let paper = Rect::new(0.0, 0.0, 700.0, 500.0);
    let corner = Point::new(10.0, 20.0);
    // Work and turn: the sheet turns about its vertical axis.
    let a = Arrangement::new(
        paper,
        WorkStyle::WorkAndTurn,
        true,
        SideMode::SeeThrough,
        Size2::new(800.0, 600.0),
        24.0,
    );
    assert_eq!(a.panels.len(), 2);
    let back = a
        .panels
        .iter()
        .find(|p| p.side == Side::Back)
        .expect("back");
    assert!(back.faded);
    assert!(close_pt(back.to_world(corner), Point::new(690.0, 20.0)));
    // Only the front is hit.
    assert_eq!(
        a.panel_at(Point::new(5.0, 5.0), paper).map(|p| p.side),
        Some(Side::Front)
    );
    // Work and tumble: about its horizontal axis.
    let a = Arrangement::new(
        paper,
        WorkStyle::WorkAndTumble,
        true,
        SideMode::SeeThrough,
        Size2::new(800.0, 600.0),
        24.0,
    );
    let back = a
        .panels
        .iter()
        .find(|p| p.side == Side::Back)
        .expect("back");
    assert!(close_pt(back.to_world(corner), Point::new(10.0, 480.0)));
}

#[test]
fn overview_shows_only_visible_sheets() {
    let mut v = Viewport::new(ScreenSize::new(1000.0, 600.0));
    v.zoom = 0.2;
    let o = Overview::new(Size::new(1000.0, 700.0), 600, &v);
    assert!(o.columns >= 1);
    // The viewport shows the top of the grid.
    v.pan = ScreenPoint::new(0.0, 0.0);
    let range = o.visible(&v);
    assert_eq!(range.start, 0);
    assert!(range.end < 600, "{range:?}");
    assert!(range.end >= o.columns);
    // Every visible cell touches the view and the next row does not.
    let view_rect = v.visible();
    for i in range.clone() {
        let c = o.cell_rect(i);
        assert!(c.y1 >= view_rect.y0 && c.y0 <= view_rect.y1);
    }
    let next = o.cell_rect(range.end);
    assert!(next.y1 < view_rect.y0);
}

// --- 3. Rulers -------------------------------------------------------------------------------

fn sheet_for_ruler() -> spork_model::ImposedSheet {
    let mut sheet = support::first_sheet(&support::grid_2x2());
    sheet.paper_rect = Rect::new(0.0, 0.0, 700.0, 500.0);
    sheet.plate_rect = Some(Rect::new(-50.0, -20.0, 750.0, 600.0));
    sheet.printable_rect = Rect::new(20.0, 30.0, 690.0, 480.0);
    sheet
}

#[test]
fn ruler_origin_follows_box_and_corner() {
    let sheet = sheet_for_ruler();
    let p = Point::new(100.0, 200.0);
    let cases = [
        (
            RulerBox::Sheet,
            RulerCorner::BottomLeft,
            Point::new(100.0, 200.0),
        ),
        (
            RulerBox::Sheet,
            RulerCorner::TopLeft,
            Point::new(100.0, 300.0),
        ),
        (
            RulerBox::Plate,
            RulerCorner::BottomLeft,
            Point::new(150.0, 220.0),
        ),
        (
            RulerBox::Printable,
            RulerCorner::TopLeft,
            Point::new(80.0, 280.0),
        ),
    ];
    for (area, corner, expected) in cases {
        let r = Ruler::new(&sheet, RulerOrigin { area, corner });
        assert!(close_pt(r.to_ruler(p), expected), "{area:?} {corner:?}");
        assert!(close_pt(r.to_sheet(r.to_ruler(p)), p));
    }
}

#[test]
fn major_ticks_are_the_smallest_step_of_at_least_50_pixels() {
    for unit in [Unit::Mm, Unit::In, Unit::Pt, Unit::Cm] {
        for percent in [2.0, 12.5, 25.0, 100.0, 400.0, 3200.0] {
            let zoom = percent / 100.0 * 96.0 / 72.0;
            let (step, minor) = major_step(zoom, unit);
            let per = unit.to_pt(1.0) * zoom;
            assert!(step * per >= 50.0 - 1e-9, "{unit:?} {percent}");
            // The next smaller step of the series ({1, 2, 5}·10^k, inches also halving below
            // one inch) would be closer than 50 px.
            let mantissa = step / 10f64.powf(step.log10().floor());
            let smaller = if (mantissa - 5.0).abs() < 1e-9 {
                step * 0.4
            } else {
                step * 0.5
            };
            let smallest = if unit == Unit::In { 1.0 / 16.0 } else { 1e-3 };
            if step > smallest + 1e-12 {
                assert!(smaller * per < 50.0 + 1e-9, "{unit:?} {percent} {step}");
            }
            if minor > 0 {
                assert!(step / f64::from(minor) * per >= 5.0 - 1e-9);
            }
        }
    }
}

#[test]
fn millimetre_ticks_at_natural_size() {
    // At 100 % one millimetre is 3.78 px: the labelled step is 2 cm (75.6 px), 10 mm is
    // 37.8 px, too close.
    let zoom = 96.0 / 72.0;
    assert_eq!(major_step(zoom, Unit::Mm), (20.0, 2));
    let t = ticks(0.0, 100.0 * MM, zoom, Unit::Mm);
    let labelled: Vec<f64> = t.iter().filter(|t| t.major).map(|t| t.value).collect();
    assert_eq!(labelled.len(), 6);
    assert!(close(labelled[1], 20.0));
    // Inches at natural size: one inch is 96 px, the step is 1 in with halves... down to 1/16
    // only when they are 5 px apart.
    let (step, minor) = major_step(zoom, Unit::In);
    assert!(close(step, 1.0));
    assert!(minor >= 2);
}

#[test]
fn rounding_and_measuring() {
    let zoom = 96.0 / 72.0;
    // One pixel is 0.26 mm: the step is 0.2 mm.
    assert!(close(rounding_step(zoom, Unit::Mm), 0.2));
    assert!(close(round_pt(10.13 * MM, 0.2, Unit::Mm) / MM, 10.2));
    let m = measure(
        Point::new(0.0, 0.0),
        Point::new(30.0 * MM, 40.0 * MM),
        Unit::Mm,
    );
    assert!(close(m.dx, 30.0) && close(m.dy, 40.0) && close(m.length, 50.0));
    assert!(close(m.angle, 53.130_102_354_155_98));
    // The same distance in other units: the numbers follow the unit, the angle does not.
    let inches = m.in_unit(Unit::In);
    assert_eq!(inches.unit, Unit::In);
    assert!(close(inches.dx, 30.0 / 25.4) && close(inches.dy, 40.0 / 25.4));
    assert!(close(inches.length, 50.0 / 25.4));
    assert!(close(inches.angle, m.angle));
    let back = inches.in_unit(Unit::Mm);
    assert!(close(back.length, 50.0) && close(back.dx, 30.0));
}
