// SPDX-License-Identifier: GPL-3.0-or-later

//! Duplex registration: the test sheet and the correction computed from what the operator
//! reads on it (plan 5.15, spec `engine-passer`).

use spork_geom::{Length, Point, Rect, Size, Transform};
use spork_model::compose::ComposePage;
use spork_model::imposed::{MarkGeom, MarkOrigin, Path, PathSeg, PlacedMark, Stroke, TextRun};
use spork_model::layout::{DuplexOffset, WorkStyle};
use spork_model::library::Press;
use spork_model::marks::MarkColor;
use spork_model::{ImposedJob, ImposedSheet, LayoutId, SheetKey, Surface};

use crate::marks::TextMeasure;

/// Points per millimetre.
const MM: f64 = 72.0 / 25.4;
/// Inset of the corner points from the edges of the printable area.
const INSET: f64 = 20.0 * MM;
/// Smallest printable width and height.
const MIN_PRINTABLE: f64 = 80.0 * MM;
/// Half the length of a scale.
const REACH: f64 = 10.0 * MM;
/// Distance of a scale's baseline from its point.
const BASELINE: f64 = 3.0 * MM;
/// Gap between the longest ticks and the numbers.
const NUMBER_GAP: f64 = 1.0 * MM;
/// Ticks every half millimetre: 20 on each side of the point.
const TICKS: i32 = 20;
/// Where a reading is taken along its measuring line, from the point.
const READ_AT: f64 = 5.0 * MM;
/// The measuring lines of the back run from 1 mm to 9 mm off their point.
const LINE_FROM: f64 = 1.0 * MM;
const LINE_TO: f64 = 9.0 * MM;
/// Offset of the point letter's origin from its point.
const LETTER_AT: (f64, f64) = (-10.0 * MM, -8.0 * MM);
/// Inset of the title from the lower left of the printable area.
const TITLE_INSET: f64 = 5.0 * MM;
const LINE_WIDTH: f64 = 0.1 * MM;
const NUMBER_SIZE: f64 = 6.0;
const LETTER_SIZE: f64 = 12.0;
const TITLE_SIZE: f64 = 9.0;
const FONT: &str = "Inter";

/// From this residual in millimetres on, a reading is probably swapped or misread.
pub const RESIDUAL_WARNING: f64 = 0.25;

/// A measuring point of the test sheet, named as seen from the front.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MeasurePoint {
    /// Top left.
    A,
    /// Top right.
    B,
    /// Bottom right.
    C,
    /// Bottom left.
    D,
    /// Centre.
    E,
}

impl MeasurePoint {
    /// All points in order.
    pub const ALL: [Self; 5] = [Self::A, Self::B, Self::C, Self::D, Self::E];

    /// The letter printed at the point.
    #[must_use]
    pub fn letter(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
            Self::C => "C",
            Self::D => "D",
            Self::E => "E",
        }
    }

    /// Where the point lies on the front of a test sheet with the printable area `printable`.
    #[must_use]
    pub fn locate(self, printable: Rect) -> Point {
        let (left, right) = (printable.x0 + INSET, printable.x1 - INSET);
        let (bottom, top) = (printable.y0 + INSET, printable.y1 - INSET);
        match self {
            Self::A => Point::new(left, top),
            Self::B => Point::new(right, top),
            Self::C => Point::new(right, bottom),
            Self::D => Point::new(left, bottom),
            Self::E => printable.center(),
        }
    }
}

/// What the operator read at one measuring point, with the sign of the scale (right and up
/// positive). A value not read is `None`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    /// The point.
    pub point: MeasurePoint,
    /// Where the back's measuring line crosses the X scale.
    pub x: Option<Length>,
    /// Where the back's measuring line crosses the Y scale.
    pub y: Option<Length>,
}

/// The correction computed from the readings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Calibration {
    /// The new correction; it replaces the one printed on the test sheet.
    pub offset: DuplexOffset,
    /// Largest distance in millimetres of a reading from the computed model.
    pub residual: f64,
}

/// Why there is no test sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TestSheetError {
    /// The printable area is narrower or lower than 80 mm.
    #[error("the printable area of the sheet is smaller than 80 mm")]
    TooSmall,
}

/// Why the readings give no correction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CalibrationError {
    /// An axis has fewer than three readings, or all of them on one line.
    #[error("each axis needs three readings at points not on one line")]
    TooFewReadings,
    /// The correction would collapse or mirror the back side.
    #[error("the readings give no usable correction")]
    Degenerate,
}

/// The registration test sheet for `press` on a sheet of `size` as it runs into the press
/// (spec `engine-passer` 4). `titles` are printed on front and back, in the language of the
/// caller; `measure` sets the numbers and letters in place.
///
/// # Errors
/// [`TestSheetError::TooSmall`] if the printable area is narrower or lower than 80 mm.
pub fn test_sheet(
    press: &Press,
    size: Size,
    titles: [&str; 2],
    measure: &dyn TextMeasure,
) -> Result<ImposedJob, TestSheetError> {
    let paper = Rect::new(0.0, 0.0, size.w, size.h);
    let margins = press.non_printable.to_pt();
    let printable = Rect::new(
        margins.left,
        margins.bottom,
        size.w - margins.right,
        size.h - margins.top,
    );
    if !(printable.width() >= MIN_PRINTABLE && printable.height() >= MIN_PRINTABLE) {
        return Err(TestSheetError::TooSmall);
    }
    let mirror = back_mirror(paper);
    let [front_title, back_title] = titles;
    let mut front = Vec::new();
    let mut back = Vec::new();
    for point in MeasurePoint::ALL {
        let p = point.locate(printable);
        front.push(path(scales(p)));
        for v in [-10, -5, 0, 5, 10] {
            let text = number(v);
            let m = measure.line(FONT, NUMBER_SIZE, &text);
            let at = f64::from(v) * MM;
            let top = BASELINE + tick(TICKS) + NUMBER_GAP;
            front.push(text_mark(
                text.clone(),
                NUMBER_SIZE,
                Point::new(p.x + at - m.width / 2.0, p.y + top),
            ));
            front.push(text_mark(
                text,
                NUMBER_SIZE,
                Point::new(p.x + top, p.y + at - (m.ascent + m.descent) / 2.0),
            ));
        }
        let letter = point.letter();
        front.push(text_mark(
            letter.to_owned(),
            LETTER_SIZE,
            Point::new(p.x + LETTER_AT.0, p.y + LETTER_AT.1),
        ));

        // The back, in its own coordinates: seen from the front, the vertical line lies at
        // x = p.x above the point, the horizontal one at y = p.y right of it.
        let q = mirror.apply(p);
        back.push(path(vec![
            PathSeg::MoveTo {
                to: Point::new(q.x, p.y + LINE_FROM),
            },
            PathSeg::LineTo {
                to: Point::new(q.x, p.y + LINE_TO),
            },
            PathSeg::MoveTo {
                to: Point::new(q.x - LINE_FROM, p.y),
            },
            PathSeg::LineTo {
                to: Point::new(q.x - LINE_TO, p.y),
            },
        ]));
        let width = measure.line(FONT, LETTER_SIZE, letter).width;
        let start = mirror.apply(Point::new(p.x + LETTER_AT.0, p.y)).x;
        back.push(text_mark(
            letter.to_owned(),
            LETTER_SIZE,
            Point::new(start - width, p.y + LETTER_AT.1),
        ));
    }
    let back_printable = mirror.apply_rect(printable);
    for (marks, title, area) in [
        (&mut front, front_title, printable),
        (&mut back, back_title, back_printable),
    ] {
        if !title.is_empty() {
            marks.push(text_mark(
                title.to_owned(),
                TITLE_SIZE,
                Point::new(area.x0 + TITLE_INSET, area.y0 + TITLE_INSET),
            ));
        }
    }

    let sheet = ImposedSheet {
        id: SheetKey {
            layout: LayoutId(uuid::Uuid::nil()),
            index: 0,
        },
        part: None,
        index_in_part: 0,
        copies: 1,
        work_style: WorkStyle::WorkAndBack,
        paper_rect: paper,
        plate_rect: None,
        printable_rect: printable,
        form_rect: None,
        front: Surface {
            marks: front,
            ..Surface::default()
        },
        back: Some(Surface {
            marks: back,
            ..Surface::default()
        }),
        yield_per_sheet: 0,
        run_length: 1,
    };
    Ok(ImposedJob {
        sheets: vec![sheet],
        ..ImposedJob::default()
    })
}

/// The new correction from the readings on a printed test sheet (spec `engine-passer` 6).
/// `back` is the planned back output page of the sheet, with its turn and the correction
/// printed with it.
///
/// # Errors
/// [`CalibrationError::TooFewReadings`] if an axis has fewer than three readings or all of
/// them on one line, [`CalibrationError::Degenerate`] if the correction would collapse or
/// mirror the back.
pub fn calibrate(
    sheet: &ImposedSheet,
    back: &ComposePage,
    readings: &[Reading],
) -> Result<Calibration, CalibrationError> {
    // The test sheet has no plate: its output page shows the paper.
    let media = sheet.paper_rect;
    let size = Size::new(media.width(), media.height());
    let page = back.turn.rotate_size(size);
    let placed = Transform::translate(-media.x0, -media.y0)
        .then(Transform::quadrant_in_place(back.turn, size));
    // Front of the sheet to the back output page.
    let k = back_mirror(sheet.paper_rect).then(placed);
    let k_inv = k.inverse().ok_or(CalibrationError::Degenerate)?;

    let mut xs = Vec::new();
    let mut ys = Vec::new();
    for r in readings {
        let p = r.point.locate(sheet.printable_rect);
        if let Some(x) = r.x {
            xs.push((Point::new(p.x, p.y + READ_AT), x.to_pt()));
        }
        if let Some(y) = r.y {
            ys.push((Point::new(p.x + READ_AT, p.y), y.to_pt()));
        }
    }
    let fx = fit(&xs).ok_or(CalibrationError::TooFewReadings)?;
    let fy = fit(&ys).ok_or(CalibrationError::TooFewReadings)?;
    let residual = xs
        .iter()
        .map(|&(at, v)| (fx.at(at) - v).abs())
        .chain(ys.iter().map(|&(at, v)| (fy.at(at) - v).abs()))
        .fold(0.0, f64::max)
        / MM;

    // The back as seen from the front: L → L + d(L).
    let h = Transform::new(1.0 + fx.x, fy.x, fx.y, 1.0 + fy.y, fx.c, fy.c);
    // Where the press prints a point of the back output page, the old correction included.
    let printed = k_inv.then(h).then(k);
    let old = back
        .registration
        .as_deref()
        .map_or(Transform::IDENTITY, |r| r.transform(page));
    let correction = printed
        .inverse()
        .ok_or(CalibrationError::Degenerate)?
        .then(old);
    let offset = decompose(correction, page).ok_or(CalibrationError::Degenerate)?;
    Ok(Calibration { offset, residual })
}

/// Front of a work-and-back sheet to its back (spec `engine-geometrie` 4).
fn back_mirror(paper: Rect) -> Transform {
    Transform::mirror_x(paper.x0 + paper.x1)
}

/// Length of tick `i` (counted in half millimetres from the point).
fn tick(i: i32) -> f64 {
    if i % 10 == 0 {
        4.0 * MM
    } else if i % 2 == 0 {
        2.5 * MM
    } else {
        1.5 * MM
    }
}

/// The X scale above and the Y scale right of `p`, baselines and ticks.
fn scales(p: Point) -> Vec<PathSeg> {
    let line = |from: Point, to: Point| [PathSeg::MoveTo { to: from }, PathSeg::LineTo { to }];
    let mut segs = Vec::new();
    segs.extend(line(
        Point::new(p.x - REACH, p.y + BASELINE),
        Point::new(p.x + REACH, p.y + BASELINE),
    ));
    segs.extend(line(
        Point::new(p.x + BASELINE, p.y - REACH),
        Point::new(p.x + BASELINE, p.y + REACH),
    ));
    for i in -TICKS..=TICKS {
        let at = f64::from(i) * 0.5 * MM;
        let len = tick(i);
        segs.extend(line(
            Point::new(p.x + at, p.y + BASELINE),
            Point::new(p.x + at, p.y + BASELINE + len),
        ));
        segs.extend(line(
            Point::new(p.x + BASELINE, p.y + at),
            Point::new(p.x + BASELINE + len, p.y + at),
        ));
    }
    segs
}

/// A scale number; negative numbers with a minus sign.
fn number(v: i32) -> String {
    if v < 0 {
        format!("\u{2212}{}", v.unsigned_abs())
    } else {
        v.to_string()
    }
}

fn black() -> MarkColor {
    MarkColor::Process {
        c: 0.0,
        m: 0.0,
        y: 0.0,
        k: 1.0,
    }
}

fn mark(geom: MarkGeom) -> PlacedMark {
    PlacedMark {
        origin: MarkOrigin::RegistrationTest,
        layer: None,
        overprint: false,
        above_content: true,
        knockout: None,
        clip: None,
        geom,
        variable: false,
        crop: false,
        bounds: None,
    }
}

fn path(segs: Vec<PathSeg>) -> PlacedMark {
    mark(MarkGeom::Path {
        path: Path(segs),
        stroke: Some(Stroke {
            width: LINE_WIDTH,
            dash: Vec::new(),
        }),
        fill: false,
        color: black(),
    })
}

fn text_mark(text: String, size: f64, origin: Point) -> PlacedMark {
    mark(MarkGeom::Text {
        runs: vec![TextRun {
            text,
            origin: Point::new(0.0, 0.0),
        }],
        font: FONT.to_owned(),
        size,
        color: black(),
        ctm: Transform::translate(origin.x, origin.y),
    })
}

/// Whether `v` is greater than `min`; false for NaN.
fn above(v: f64, min: f64) -> bool {
    v.partial_cmp(&min) == Some(std::cmp::Ordering::Greater)
}

/// One axis of the displacement: `x · L.x + y · L.y + c`.
#[derive(Clone, Copy, Debug)]
struct Plane {
    x: f64,
    y: f64,
    c: f64,
}

impl Plane {
    fn at(self, p: Point) -> f64 {
        self.x * p.x + self.y * p.y + self.c
    }
}

/// Least squares plane through the values at their locations; `None` with fewer than three
/// or with all locations on one line.
fn fit(values: &[(Point, f64)]) -> Option<Plane> {
    if values.len() < 3 {
        return None;
    }
    let n = values.len() as f64;
    let (sx, sy, sv) = values.iter().fold((0.0, 0.0, 0.0), |(x, y, v), (p, w)| {
        (x + p.x, y + p.y, v + w)
    });
    let (mx, my, mv) = (sx / n, sy / n, sv / n);
    let (mut uu, mut uv, mut vv, mut uw, mut vw) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (p, w) in values {
        let (u, v, w) = (p.x - mx, p.y - my, w - mv);
        uu += u * u;
        uv += u * v;
        vv += v * v;
        uw += u * w;
        vw += v * w;
    }
    let det = uu * vv - uv * uv;
    if !above(det, 1e-9 * (uu + vv) * (uu + vv)) {
        return None;
    }
    let x = (uw * vv - vw * uv) / det;
    let y = (vw * uu - uw * uv) / det;
    Some(Plane {
        x,
        y,
        c: mv - x * mx - y * my,
    })
}

/// The values of [`DuplexOffset`] for `t` on an output page of `page`: rotation times an
/// upper triangular matrix with positive diagonal, the shift about the page centre. `None`
/// if `t` collapses or mirrors the plane.
fn decompose(t: Transform, page: Size) -> Option<DuplexOffset> {
    // Linear part as a column matrix [[l00, l01], [l10, l11]].
    let (l00, l01, l10, l11) = (t.a, t.c, t.b, t.d);
    let scale_x = libm::hypot(l00, l10);
    if !above(scale_x, 1e-9) {
        return None;
    }
    let (cos, sin) = (l00 / scale_x, -l10 / scale_x);
    let scale_y = sin * l01 + cos * l11;
    if !above(scale_y, 1e-9) {
        return None;
    }
    let shear = (cos * l01 - sin * l11) / scale_y;
    let (cx, cy) = (page.w / 2.0, page.h / 2.0);
    let dx = t.e + l00 * cx + l01 * cy - cx;
    let dy = t.f + l10 * cx + l11 * cy - cy;
    Some(DuplexOffset {
        dx: Length::mm(dx / MM),
        dy: Length::mm(dy / MM),
        rotation: libm::atan2(sin, cos).to_degrees(),
        scale_x,
        scale_y,
        shear,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offset() -> DuplexOffset {
        DuplexOffset {
            dx: Length::mm(0.7),
            dy: Length::mm(-0.4),
            rotation: 0.15,
            scale_x: 1.0012,
            scale_y: 0.9991,
            shear: 0.0008,
        }
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn decomposition_gives_back_the_values() {
        let page = Size::new(900.0, 1300.0);
        for o in [
            offset(),
            DuplexOffset::default(),
            DuplexOffset {
                rotation: -2.5,
                shear: -0.01,
                ..offset()
            },
        ] {
            let d = decompose(o.transform(page), page).expect("regular");
            assert!(close(d.dx.to_pt(), o.dx.to_pt()), "{d:?} {o:?}");
            assert!(close(d.dy.to_pt(), o.dy.to_pt()), "{d:?} {o:?}");
            assert!(close(d.rotation, o.rotation), "{d:?} {o:?}");
            assert!(close(d.scale_x, o.scale_x), "{d:?} {o:?}");
            assert!(close(d.scale_y, o.scale_y), "{d:?} {o:?}");
            assert!(close(d.shear, o.shear), "{d:?} {o:?}");
        }
    }

    #[test]
    fn mirrors_and_collapses_are_degenerate() {
        let page = Size::new(100.0, 100.0);
        assert_eq!(decompose(Transform::mirror_x(100.0), page), None);
        assert_eq!(decompose(Transform::scale(1.0, 0.0), page), None);
        assert_eq!(decompose(Transform::scale(0.0, 1.0), page), None);
    }

    #[test]
    fn a_plane_needs_three_points_off_one_line() {
        let p = |x: f64, y: f64, v: f64| (Point::new(x, y), v);
        assert!(fit(&[p(0.0, 0.0, 1.0), p(10.0, 0.0, 2.0)]).is_none());
        assert!(fit(&[p(0.0, 0.0, 1.0), p(10.0, 10.0, 2.0), p(20.0, 20.0, 3.0)]).is_none());
        // Off the line by a millionth: still one line.
        assert!(
            fit(&[
                p(0.0, 0.0, 1.0),
                p(10.0, 10.0, 2.0),
                p(20.0, 20.0 + 1e-6, 3.0)
            ])
            .is_none()
        );
        let plane = fit(&[p(0.0, 0.0, 1.0), p(10.0, 0.0, 2.0), p(0.0, 10.0, 4.0)]).expect("plane");
        assert!(close(plane.x, 0.1) && close(plane.y, 0.3) && close(plane.c, 1.0));
    }
}
