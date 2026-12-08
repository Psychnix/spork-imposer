// SPDX-License-Identifier: GPL-3.0-or-later

//! Duplex registration (plan 5.15, spec `engine-passer`): the test sheet, the correction
//! computed from its readings and the correction in force for a sheet.

mod common;

use common::*;
use serde_json::json;
use spork_engine::output::{PressOutput, plan_output, press_output};
use spork_engine::registration::{
    CalibrationError, MeasurePoint, RESIDUAL_WARNING, Reading, TestSheetError, calibrate,
    test_sheet,
};
use spork_engine::{MonoMeasure, TextMeasure};
use spork_geom::{Length, Point, Quadrant, Rect, Side, Size, Transform};
use spork_model::compose::ComposePage;
use spork_model::imposed::{MarkGeom, MarkOrigin, PathSeg, PlacedMark};
use spork_model::layout::{DuplexOffset, Generator};
use spork_model::library::{DuplexTurn, Press};
use spork_model::output::{OutputOrientation, OutputSettings};
use spork_model::{AssetId, ImposedJob, ImposedSheet, LibrarySnapshots};

fn press(kind: &str, turn: &str, margins_mm: [f64; 4], correction: Option<DuplexOffset>) -> Press {
    let [left, right, top, bottom] = margins_mm.map(|m| format!("{m}mm"));
    let mut value = json!({
        "id": "press.test",
        "name": "Test",
        "kind": kind,
        "min_sheet": { "w": "100mm", "h": "100mm" },
        "max_sheet": { "w": "1000mm", "h": "1000mm" },
        "non_printable": { "left": left, "right": right, "top": top, "bottom": bottom },
        "duplex_turn": turn,
    });
    if let Some(c) = correction {
        value["back_registration"] = serde_json::to_value(c).expect("json");
    }
    serde_json::from_value(value).expect("press")
}

fn digital(turn: &str) -> Press {
    press("digital", turn, [5.0, 5.0, 5.0, 5.0], None)
}

fn sheet_of(job: &ImposedJob) -> &ImposedSheet {
    assert_eq!(job.sheets.len(), 1);
    &job.sheets[0]
}

fn make(press: &Press, size_mm: (f64, f64)) -> ImposedJob {
    test_sheet(
        press,
        Size::new(size_mm.0 * MM, size_mm.1 * MM),
        ["Vorderseite", "Rückseite"],
        &MonoMeasure,
    )
    .expect("test sheet")
}

/// The back output page of the test sheet printed on `press`.
fn back_page(job: &ImposedJob, press: &Press, orientation: OutputOrientation) -> ComposePage {
    let settings = OutputSettings {
        orientation,
        ..OutputSettings::default()
    };
    let files = plan_output(job, &settings, &|_| PressOutput::of(press, None));
    let pages: Vec<ComposePage> = files.into_iter().flat_map(|f| f.pages).collect();
    assert_eq!(pages.len(), 2);
    pages
        .into_iter()
        .find(|p| p.side == Side::Back)
        .expect("back")
}

/// Bounding box of a mark, text set with [`MonoMeasure`].
fn bounds(mark: &PlacedMark) -> Rect {
    match &mark.geom {
        MarkGeom::Path { path, .. } => {
            let mut points = path.0.iter().map(|s| match s {
                PathSeg::MoveTo { to } | PathSeg::LineTo { to } => *to,
                other => panic!("{other:?}"),
            });
            let first = points.next().expect("point");
            points.fold(Rect::new(first.x, first.y, first.x, first.y), |r, p| {
                r.union(Rect::new(p.x, p.y, p.x, p.y))
            })
        }
        MarkGeom::Text {
            runs,
            font,
            size,
            ctm,
            ..
        } => {
            assert_eq!(runs.len(), 1);
            let m = MonoMeasure.line(font, *size, &runs[0].text);
            ctm.apply_rect(Rect::new(0.0, m.descent, m.width, m.ascent))
        }
        other => panic!("{other:?}"),
    }
}

fn inside(outer: Rect, inner: Rect) -> bool {
    inner.x0 >= outer.x0 - 1e-9
        && inner.y0 >= outer.y0 - 1e-9
        && inner.x1 <= outer.x1 + 1e-9
        && inner.y1 <= outer.y1 + 1e-9
}

#[test]
fn test_sheet_marks_lie_in_the_printable_area() {
    // Uneven margins, so that the back's mirrored area differs from the front's.
    let p = press("digital", "long_edge", [5.0, 12.0, 7.0, 3.0], None);
    let job = make(&p, (320.0, 450.0));
    let sheet = sheet_of(&job);
    let paper = Rect::new(0.0, 0.0, 320.0 * MM, 450.0 * MM);
    assert_eq!(sheet.paper_rect, paper);
    assert_eq!(sheet.plate_rect, None);
    assert!(
        sheet
            .printable_rect
            .approx_eq(Rect::new(5.0 * MM, 3.0 * MM, 308.0 * MM, 443.0 * MM))
    );
    assert_eq!(sheet.copies, 1);
    assert_eq!(
        sheet.work_style,
        spork_model::layout::WorkStyle::WorkAndBack
    );

    let back = sheet.back.as_ref().expect("back");
    let mirrored = Transform::mirror_x(paper.x1).apply_rect(sheet.printable_rect);
    for (marks, area) in [
        (&sheet.front.marks, sheet.printable_rect),
        (&back.marks, mirrored),
    ] {
        assert!(!marks.is_empty());
        for m in marks {
            assert_eq!(m.origin, MarkOrigin::RegistrationTest);
            assert!(inside(area, bounds(m)), "{:?} outside {area:?}", bounds(m));
            match &m.geom {
                MarkGeom::Path { stroke, color, .. } => {
                    assert!(approx(stroke.as_ref().expect("stroke").width, 0.1 * MM));
                    assert_eq!(
                        *color,
                        spork_model::marks::MarkColor::Process {
                            c: 0.0,
                            m: 0.0,
                            y: 0.0,
                            k: 1.0
                        }
                    );
                }
                MarkGeom::Text { font, .. } => assert_eq!(font, "Inter"),
                other => panic!("{other:?}"),
            }
        }
    }
    let texts = |marks: &[PlacedMark]| -> Vec<String> {
        marks
            .iter()
            .filter_map(|m| match &m.geom {
                MarkGeom::Text { runs, .. } => Some(runs[0].text.clone()),
                _ => None,
            })
            .collect()
    };
    let front = texts(&sheet.front.marks);
    let back_texts = texts(&back.marks);
    for letter in ["A", "B", "C", "D", "E"] {
        assert_eq!(front.iter().filter(|t| *t == letter).count(), 1);
        assert_eq!(back_texts.iter().filter(|t| *t == letter).count(), 1);
    }
    assert!(front.contains(&"Vorderseite".to_owned()));
    assert!(front.contains(&"\u{2212}10".to_owned()));
    assert!(back_texts.contains(&"Rückseite".to_owned()));
}

#[test]
fn measuring_lines_cross_their_scales() {
    let job = make(&digital("long_edge"), (330.0, 488.0));
    let sheet = sheet_of(&job);
    let width = sheet.paper_rect.x1;
    let segments = |marks: &[PlacedMark]| -> Vec<(Point, Point)> {
        let mut out = Vec::new();
        for m in marks {
            if let MarkGeom::Path { path, .. } = &m.geom {
                let mut from = None;
                for s in &path.0 {
                    match s {
                        PathSeg::MoveTo { to } => from = Some(*to),
                        PathSeg::LineTo { to } => out.push((from.expect("start"), *to)),
                        other => panic!("{other:?}"),
                    }
                }
            }
        }
        out
    };
    // The back's lines, as seen from the front.
    let lines: Vec<(Point, Point)> = segments(&sheet.back.as_ref().expect("back").marks)
        .into_iter()
        .map(|(a, b)| (Point::new(width - a.x, a.y), Point::new(width - b.x, b.y)))
        .collect();
    let ticks = segments(&sheet.front.marks);
    assert_eq!(lines.len(), 10);
    // Per scale 41 ticks every 0.5 mm: 5 of 4 mm at multiples of 5 mm, 16 of 2.5 mm at the
    // other whole millimetres, 20 of 1.5 mm; and a 20 mm baseline.
    let count = |mm: f64| {
        ticks
            .iter()
            .filter(|(a, b)| {
                approx(
                    a.x.max(b.x) - a.x.min(b.x) + b.y.max(a.y) - a.y.min(b.y),
                    mm * MM,
                )
            })
            .count()
    };
    assert_eq!(count(4.0), 5 * 2 * 5);
    assert_eq!(count(2.5), 5 * 2 * 16);
    assert_eq!(count(1.5), 5 * 2 * 20);
    assert_eq!(count(20.0), 5 * 2);
    assert_eq!(ticks.len(), 5 * 2 * 42);
    for point in MeasurePoint::ALL {
        let p = point.locate(sheet.printable_rect);
        // The zero ticks of both scales, 4 mm long from the baselines 3 mm off the point.
        let zero_x = (
            Point::new(p.x, p.y + 3.0 * MM),
            Point::new(p.x, p.y + 7.0 * MM),
        );
        let zero_y = (
            Point::new(p.x + 3.0 * MM, p.y),
            Point::new(p.x + 7.0 * MM, p.y),
        );
        for zero in [zero_x, zero_y] {
            assert!(
                ticks
                    .iter()
                    .any(|t| t.0.approx_eq(zero.0) && t.1.approx_eq(zero.1)),
                "{point:?}"
            );
        }
        // The vertical line at x = p.x crosses the whole X scale, the horizontal one at
        // y = p.y the whole Y scale.
        let vertical = lines
            .iter()
            .find(|(a, b)| approx(a.x, p.x) && approx(b.x, p.x) && (a.y - p.y).abs() < 10.0 * MM)
            .unwrap_or_else(|| panic!("{point:?}"));
        let (lo, hi) = (
            vertical.0.y.min(vertical.1.y),
            vertical.0.y.max(vertical.1.y),
        );
        assert!(
            approx(lo, p.y + MM) && approx(hi, p.y + 9.0 * MM),
            "{point:?}"
        );
        let horizontal = lines
            .iter()
            .find(|(a, b)| approx(a.y, p.y) && approx(b.y, p.y) && (a.x - p.x).abs() < 10.0 * MM)
            .unwrap_or_else(|| panic!("{point:?}"));
        let (lo, hi) = (
            horizontal.0.x.min(horizontal.1.x),
            horizontal.0.x.max(horizontal.1.x),
        );
        assert!(
            approx(lo, p.x + MM) && approx(hi, p.x + 9.0 * MM),
            "{point:?}"
        );
    }
}

#[test]
fn a_small_printable_area_gives_no_test_sheet() {
    let p = digital("long_edge");
    let size = |w: f64, h: f64| Size::new(w * MM, h * MM);
    // 5 mm margins: 90 mm leave exactly 80 mm.
    assert!(test_sheet(&p, size(90.0, 300.0), ["", ""], &MonoMeasure).is_ok());
    for (w, h) in [(89.0, 300.0), (300.0, 89.0), (0.0, 0.0)] {
        assert_eq!(
            test_sheet(&p, size(w, h), ["", ""], &MonoMeasure),
            Err(TestSheetError::TooSmall)
        );
    }
    // Empty titles give no title marks: five letters and ten numbers per point in front,
    // five letters behind.
    let job = test_sheet(&p, size(90.0, 300.0), ["", ""], &MonoMeasure).expect("sheet");
    let texts = |marks: &[PlacedMark]| {
        marks
            .iter()
            .filter(|m| matches!(m.geom, MarkGeom::Text { .. }))
            .count()
    };
    let sheet = sheet_of(&job);
    assert_eq!(texts(&sheet.front.marks), 55);
    assert_eq!(texts(&sheet.back.as_ref().expect("back").marks), 5);
    let job = test_sheet(&p, size(90.0, 300.0), ["F", "B"], &MonoMeasure).expect("sheet");
    let sheet = sheet_of(&job);
    assert_eq!(texts(&sheet.front.marks), 56);
    assert_eq!(texts(&sheet.back.as_ref().expect("back").marks), 6);
}

/// Readings the operator takes when the press prints a point `q` of the back output page at
/// `printed(q)`: the shift of the back, seen from the front, at each reading location.
fn simulate(sheet: &ImposedSheet, back: &ComposePage, printed: Transform) -> Vec<Reading> {
    let paper = sheet.paper_rect;
    let size = Size::new(paper.width(), paper.height());
    let placed = Transform::quadrant_in_place(back.turn, size);
    let unplaced = placed.inverse().expect("turn");
    let to_back = Transform::mirror_x(paper.x1);
    // Front point to where it shows of the printed back, seen from the front.
    let seen = |l: Point| {
        let q = placed.apply(to_back.apply(l));
        to_back.apply(unplaced.apply(printed.apply(q)))
    };
    MeasurePoint::ALL
        .iter()
        .map(|&point| {
            let p = point.locate(sheet.printable_rect);
            let at_x = Point::new(p.x, p.y + 5.0 * MM);
            let at_y = Point::new(p.x + 5.0 * MM, p.y);
            Reading {
                point,
                x: Some(Length::mm((seen(at_x).x - at_x.x) / MM)),
                y: Some(Length::mm((seen(at_y).y - at_y.y) / MM)),
            }
        })
        .collect()
}

/// A press error with all six values.
fn error() -> DuplexOffset {
    DuplexOffset {
        dx: Length::mm(0.8),
        dy: Length::mm(-0.55),
        rotation: 0.12,
        scale_x: 1.0015,
        scale_y: 0.9988,
        shear: -0.0007,
    }
}

/// Largest distance in mm by which `t` moves a corner or the centre of `page`.
fn worst(t: Transform, page: Size) -> f64 {
    [
        Point::new(0.0, 0.0),
        Point::new(page.w, 0.0),
        Point::new(0.0, page.h),
        Point::new(page.w, page.h),
        Point::new(page.w / 2.0, page.h / 2.0),
    ]
    .iter()
    .map(|&p| {
        let q = t.apply(p);
        libm::hypot(q.x - p.x, q.y - p.y) / MM
    })
    .fold(0.0, f64::max)
}

fn page_of(sheet: &ImposedSheet, back: &ComposePage) -> Size {
    back.turn.rotate_size(Size::new(
        sheet.paper_rect.width(),
        sheet.paper_rect.height(),
    ))
}

#[test]
fn a_pure_shift_computed_by_hand() {
    let p = digital("long_edge");
    let job = make(&p, (320.0, 450.0));
    let sheet = sheet_of(&job);
    let back = back_page(&job, &p, OutputOrientation::AsSheet);
    // A portrait sheet on a long-edge press: the back goes to the press unturned.
    assert_eq!(back.turn, Quadrant::R0);
    let readings: Vec<Reading> = MeasurePoint::ALL
        .iter()
        .map(|&point| Reading {
            point,
            x: Some(Length::mm(-1.0)),
            y: Some(Length::mm(0.0)),
        })
        .collect();
    let c = calibrate(sheet, &back, &readings).expect("calibration");
    // Seen from the front the back lies 1 mm left; from behind, on the back output page, it
    // lies 1 mm right, so the correction moves it 1 mm left.
    assert!((c.offset.dx.to_pt() + MM).abs() < 1e-9, "{c:?}");
    assert!(c.offset.dy.to_pt().abs() < 1e-9, "{c:?}");
    assert!(c.offset.rotation.abs() < 1e-9, "{c:?}");
    assert!((c.offset.scale_x - 1.0).abs() < 1e-12, "{c:?}");
    assert!((c.offset.scale_y - 1.0).abs() < 1e-12, "{c:?}");
    assert!(c.offset.shear.abs() < 1e-12, "{c:?}");
    assert!(c.residual < 1e-9, "{c:?}");
}

#[test]
fn the_correction_cancels_a_simulated_error() {
    let mut turns = Vec::new();
    for size in [(320.0, 450.0), (450.0, 320.0)] {
        for turn in ["long_edge", "short_edge"] {
            for orientation in [OutputOrientation::AsSheet, OutputOrientation::Portrait] {
                let p = digital(turn);
                let job = make(&p, size);
                let sheet = sheet_of(&job);
                let back = back_page(&job, &p, orientation);
                turns.push(back.turn);
                let page = page_of(sheet, &back);
                let e = error().transform(page);
                let readings = simulate(sheet, &back, e);
                let c = calibrate(sheet, &back, &readings).expect("calibration");
                let left = worst(c.offset.transform(page).then(e), page);
                assert!(left < 0.001, "{size:?} {turn} {orientation:?}: {left} mm");
                assert!(c.residual < 1e-6, "{c:?}");
                // Without the correction the error is well visible.
                assert!(worst(e, page) > 0.5);
            }
        }
    }
    // Straight, quarter-turned and half-turned backs were all covered.
    for q in [Quadrant::R0, Quadrant::R180] {
        assert!(turns.contains(&q), "{turns:?}");
    }
    assert!(turns.iter().any(|t| t.is_sideways()), "{turns:?}");
}

#[test]
fn a_correction_in_force_is_replaced() {
    // Large enough that applying it before or after the new one makes a difference.
    let old = DuplexOffset {
        dx: Length::mm(-2.0),
        dy: Length::mm(1.5),
        rotation: -0.8,
        scale_x: 0.995,
        scale_y: 1.006,
        shear: 0.004,
    };
    for orientation in [OutputOrientation::AsSheet, OutputOrientation::Portrait] {
        let p = press("digital", "short_edge", [5.0; 4], Some(old));
        let job = make(&p, (450.0, 320.0));
        let sheet = sheet_of(&job);
        let back = back_page(&job, &p, orientation);
        assert_eq!(back.registration, Some(old));
        let page = page_of(sheet, &back);
        let e = error().transform(page);
        // The press prints the old correction, then its error.
        let readings = simulate(sheet, &back, old.transform(page).then(e));
        let c = calibrate(sheet, &back, &readings).expect("calibration");
        let left = worst(c.offset.transform(page).then(e), page);
        assert!(left < 0.001, "{orientation:?}: {left} mm");
        // Read back with the new correction in force, nothing is left to correct.
        let again = ComposePage {
            registration: Some(c.offset),
            ..back.clone()
        };
        let readings = simulate(sheet, &again, c.offset.transform(page).then(e));
        assert!(readings.iter().all(|r| {
            r.x.expect("x").to_pt().abs() < 0.001 * MM && r.y.expect("y").to_pt().abs() < 0.001 * MM
        }));
        let same = calibrate(sheet, &again, &readings).expect("calibration");
        assert!(worst(same.offset.transform(page).then(e), page) < 0.001);
    }
}

#[test]
fn too_few_or_collinear_readings() {
    let p = digital("long_edge");
    let job = make(&p, (320.0, 450.0));
    let sheet = sheet_of(&job);
    let back = back_page(&job, &p, OutputOrientation::AsSheet);
    let read = |point, x: Option<f64>, y: Option<f64>| Reading {
        point,
        x: x.map(Length::mm),
        y: y.map(Length::mm),
    };
    use MeasurePoint::{A, B, C, D, E};
    // Two points per axis.
    let two = [read(A, Some(0.1), Some(0.1)), read(B, Some(0.1), Some(0.1))];
    assert_eq!(
        calibrate(sheet, &back, &two),
        Err(CalibrationError::TooFewReadings)
    );
    // A, E and C lie on the diagonal.
    let diagonal = [
        read(A, Some(0.1), Some(0.1)),
        read(E, Some(0.1), Some(0.1)),
        read(C, Some(0.1), Some(0.1)),
    ];
    assert_eq!(
        calibrate(sheet, &back, &diagonal),
        Err(CalibrationError::TooFewReadings)
    );
    // Enough x readings, but the y axis has only two.
    let lopsided = [
        read(A, Some(0.1), Some(0.1)),
        read(B, Some(0.1), None),
        read(C, Some(0.1), None),
        read(D, Some(0.1), Some(0.1)),
    ];
    assert_eq!(
        calibrate(sheet, &back, &lopsided),
        Err(CalibrationError::TooFewReadings)
    );
    // Three points off one line on each axis are enough.
    let three = [
        read(A, Some(0.1), None),
        read(B, Some(0.1), Some(0.1)),
        read(C, Some(0.1), Some(0.1)),
        read(D, None, Some(0.1)),
    ];
    let c = calibrate(sheet, &back, &three).expect("calibration");
    assert!(c.residual < 1e-9);
}

#[test]
fn a_wrong_reading_raises_the_residual() {
    let p = digital("long_edge");
    let job = make(&p, (320.0, 450.0));
    let sheet = sheet_of(&job);
    let back = back_page(&job, &p, OutputOrientation::AsSheet);
    let page = page_of(sheet, &back);
    let mut readings = simulate(sheet, &back, error().transform(page));
    assert!(calibrate(sheet, &back, &readings).expect("ok").residual < 1e-6);
    // Misread by a millimetre at point B.
    let b = &mut readings[1];
    assert_eq!(b.point, MeasurePoint::B);
    b.x = Some(Length::mm(b.x.expect("x").to_pt() / MM + 1.0));
    let c = calibrate(sheet, &back, &readings).expect("calibration");
    // Four corners and the centre: a corner carries 0.7 of its own reading, so 0.3 mm of
    // the slip stays as residual, at B and at the opposite corner D.
    assert!((c.residual - 0.3).abs() < 1e-6, "{c:?}");
    assert!(c.residual > RESIDUAL_WARNING, "{c:?}");
}

#[test]
fn a_mirroring_reading_is_degenerate() {
    let p = digital("long_edge");
    let job = make(&p, (320.0, 450.0));
    let sheet = sheet_of(&job);
    let back = back_page(&job, &p, OutputOrientation::AsSheet);
    // The back seen mirrored about the sheet's middle: x readings of −2·(x − middle).
    let middle = sheet.paper_rect.center().x;
    let readings: Vec<Reading> = MeasurePoint::ALL
        .iter()
        .map(|&point| {
            let at = point.locate(sheet.printable_rect).x;
            Reading {
                point,
                x: Some(Length::mm(-2.0 * (at - middle) / MM)),
                y: Some(Length::mm(0.0)),
            }
        })
        .collect();
    assert_eq!(
        calibrate(sheet, &back, &readings),
        Err(CalibrationError::Degenerate)
    );
}

#[test]
fn correction_in_force_for_a_sheet() {
    let sheet_correction = DuplexOffset {
        dx: Length::mm(0.4),
        ..DuplexOffset::default()
    };
    let press_correction = DuplexOffset {
        dy: Length::mm(-0.2),
        ..DuplexOffset::default()
    };
    let mut t = TestJob::new(4, (100.0, 100.0), 0.0).layout(
        Generator::Manual { slots: Vec::new() },
        (320.0, 450.0),
        spork_model::layout::WorkStyle::WorkAndBack,
    );
    let mut library = LibrarySnapshots::default();
    let digital_id = AssetId::new("press.digital").expect("id");
    let offset_id = AssetId::new("press.offset").expect("id");
    library.presses.insert(
        digital_id.clone(),
        press("digital", "short_edge", [5.0; 4], Some(press_correction)),
    );
    library.presses.insert(
        offset_id.clone(),
        press("offset", "short_edge", [5.0; 4], Some(press_correction)),
    );
    let job = make(&digital("long_edge"), (320.0, 450.0));
    let mut sheet = sheet_of(&job).clone();
    sheet.id.layout = layout_id(0);
    let resolve = |t: &TestJob| press_output(&t.job, &library, &sheet);

    // The press of the sheet setup, its correction.
    t.last_layout().sheet.press = Some(digital_id.clone());
    assert_eq!(
        resolve(&t),
        PressOutput {
            duplex_turn: Some(DuplexTurn::ShortEdge),
            back_registration: Some(press_correction),
        }
    );
    // The sheet setup's correction comes first.
    t.last_layout().sheet.back_registration = Some(sheet_correction);
    assert_eq!(resolve(&t).back_registration, Some(sheet_correction));
    // An offset press turns nothing; its correction still holds.
    t.last_layout().sheet.press = Some(offset_id);
    t.last_layout().sheet.back_registration = None;
    assert_eq!(
        resolve(&t),
        PressOutput {
            duplex_turn: None,
            back_registration: Some(press_correction),
        }
    );
    // Without a press only the sheet setup's correction.
    t.last_layout().sheet.press = None;
    assert_eq!(resolve(&t), PressOutput::default());
    t.last_layout().sheet.back_registration = Some(sheet_correction);
    assert_eq!(
        resolve(&t),
        PressOutput {
            duplex_turn: None,
            back_registration: Some(sheet_correction),
        }
    );
    // A press the library lacks counts as none.
    t.last_layout().sheet.press = Some(AssetId::new("press.missing").expect("id"));
    assert_eq!(resolve(&t).duplex_turn, None);
    // A sheet of no layout of the job gets neither.
    let mut stray = sheet.clone();
    stray.id.layout = layout_id(7);
    assert_eq!(
        press_output(&t.job, &library, &stray),
        PressOutput::default()
    );
}
