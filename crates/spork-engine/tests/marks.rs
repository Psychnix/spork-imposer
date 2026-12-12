// SPDX-License-Identifier: GPL-3.0-or-later

//! Mark resolution (plan 5.13, `docs/specs/engine-marken.md`): anchors and offsets, repeat
//! rules, visibility, shifts, variables, the mark kinds, mark sets, overrides and the checks.

mod common;

use common::{MM, TestJob, approx, id, page_no, part_id};
use serde_json::json;
use spork_geom::{Insets, Length, Point, Quadrant, Rect, Size};
use spork_model::common::{Count, Grain, Grid, MarkId, PartId};
use spork_model::imposed::{MarkGeom, MarkOrigin, PathSeg, PlacedMark};
use spork_model::layout::{
    BackPattern, BlankSlots, BlockContent, Collect, FillLastSheet, Generator, Pattern,
    SignaturePlan, SlotRotation, Spacing, StackOrder, StripCellParams, WorkStyle,
};
use spork_model::library::MarkSet;
use spork_model::marks::{
    Fold, FoldAxis, FoldDirection, FoldPart, FoldPosition, FoldScheme, MarkColor, MarkDef,
    MarkDefRef, MarkInstance,
};
use spork_model::{AssetId, ImposedJob, IssueCode, IssueLoc, Surface};

fn mm(v: f64) -> Length {
    Length::mm(v)
}

/// A grid of `rows` × `cols` slots of `w` × `h` mm with gutters of `gutter` mm.
fn grid(rows: u32, cols: u32, (w, h): (f64, f64), gutter: f64, rotation: Quadrant) -> Generator {
    Generator::StepRepeat {
        rows: Count::Fixed(rows),
        cols: Count::Fixed(cols),
        slot_size: Size::new(mm(w), mm(h)),
        rotation: SlotRotation::Fixed { rotation },
        spacing: Spacing::Gutters {
            h: mm(gutter),
            v: mm(gutter),
        },
        row_heights: None,
        col_widths: None,
        front: Pattern::SamePage,
        back: BackPattern::None,
        fill_last_sheet: FillLastSheet::Blank,
    }
}

fn def(v: serde_json::Value) -> MarkDef {
    serde_json::from_value(v).expect("mark definition")
}

/// Adds the mark `v` to the last layout.
fn add(t: &mut TestJob, n: u128, v: serde_json::Value) -> MarkId {
    let mark = MarkId(id(500 + n));
    t.last_layout().marks.push(MarkInstance {
        id: mark,
        def: MarkDefRef::Inline {
            def: Box::new(def(v)),
        },
        enabled: true,
        overrides: serde_json::Map::new(),
        piece: 1,
    });
    mark
}

fn crop(length: f64, offset: f64) -> serde_json::Value {
    json!({
        "id": "test.crop", "name": "Schnittmarken",
        "kind": { "kind": "crop", "length": format!("{length}mm"), "offset": format!("{offset}mm"), "width": "0.25pt" },
        "anchor": { "kind": "slot", "at": { "kind": "corner_each" } },
        "repeat": { "kind": "per_slot" }
    })
}

/// The strokes of a path mark.
fn segments(m: &PlacedMark) -> Vec<(Point, Point)> {
    let MarkGeom::Path { path, .. } = &m.geom else {
        panic!("no path: {m:?}")
    };
    let mut out = Vec::new();
    let mut from = None;
    for seg in &path.0 {
        match *seg {
            PathSeg::MoveTo { to } => from = Some(to),
            PathSeg::LineTo { to } => {
                out.push((from.expect("start"), to));
                from = Some(to);
            }
            _ => {}
        }
    }
    out
}

fn path_bounds(m: &PlacedMark) -> Rect {
    match &m.geom {
        MarkGeom::Path { path, .. } => path.bounds().expect("bounds"),
        other => panic!("no path: {other:?}"),
    }
}

fn near(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() < 1e-4 && (a.y - b.y).abs() < 1e-4
}

fn same_segment(s: (Point, Point), t: (Point, Point)) -> bool {
    (near(s.0, t.0) && near(s.1, t.1)) || (near(s.0, t.1) && near(s.1, t.0))
}

fn codes(job: &ImposedJob) -> Vec<IssueCode> {
    job.issues.iter().map(|i| i.code).collect()
}

fn texts(m: &PlacedMark) -> Vec<String> {
    match &m.geom {
        MarkGeom::Text { runs, .. } => runs.iter().map(|r| r.text.clone()).collect(),
        other => panic!("no text: {other:?}"),
    }
}

#[test]
fn crop_marks_sit_at_the_trim_corners() {
    let mut t = TestJob::new(1, (90.0, 50.0), 0.0).layout(
        grid(1, 1, (90.0, 50.0), 0.0, Quadrant::R0),
        (200.0, 150.0),
        WorkStyle::Simplex,
    );
    add(&mut t, 1, crop(5.0, 3.0));
    let job = t.impose();
    let front = &job.sheets[0].front;
    assert_eq!(front.marks.len(), 1, "one mark for all strokes");
    let r = front.placements[0].trim_rect;
    let (o, l) = (3.0 * MM, 8.0 * MM);
    let p = Point::new;
    let want = [
        (p(r.x0 - l, r.y0), p(r.x0 - o, r.y0)),
        (p(r.x1 + o, r.y0), p(r.x1 + l, r.y0)),
        (p(r.x0 - l, r.y1), p(r.x0 - o, r.y1)),
        (p(r.x1 + o, r.y1), p(r.x1 + l, r.y1)),
        (p(r.x0, r.y0 - l), p(r.x0, r.y0 - o)),
        (p(r.x0, r.y1 + o), p(r.x0, r.y1 + l)),
        (p(r.x1, r.y0 - l), p(r.x1, r.y0 - o)),
        (p(r.x1, r.y1 + o), p(r.x1, r.y1 + l)),
    ];
    let got = segments(&front.marks[0]);
    assert_eq!(got.len(), want.len(), "{got:?}");
    for w in want {
        assert!(
            got.iter().any(|g| same_segment(*g, w)),
            "{w:?} missing in {got:?}"
        );
    }
    assert!(front.marks[0].above_content);
    // Crop marks say so: a split output can draw them with the variable data.
    assert!(front.marks[0].crop);
    assert!(job.issues.is_empty(), "{:?}", job.issues);
}

/// Inner crop marks fill gutters wide enough and vanish from narrow ones (spec 7.4).
#[test]
fn inner_crop_marks_need_room() {
    let block_of = |s: &Surface| {
        s.placements
            .iter()
            .map(|p| p.trim_rect)
            .reduce(Rect::union)
            .expect("block")
    };
    let strictly_inside = |r: Rect, (a, b): (Point, Point)| {
        let m = Point::new(f64::midpoint(a.x, b.x), f64::midpoint(a.y, b.y));
        m.x > r.x0 + 1e-3 && m.x < r.x1 - 1e-3 && m.y > r.y0 + 1e-3 && m.y < r.y1 - 1e-3
    };
    for (gutter, inner) in [(4.0, false), (10.0, true)] {
        let mut t = TestJob::new(1, (90.0, 50.0), 0.0).layout(
            grid(2, 2, (90.0, 50.0), gutter, Quadrant::R0),
            (320.0, 250.0),
            WorkStyle::Simplex,
        );
        add(&mut t, 1, crop(5.0, 3.0));
        let job = t.impose();
        let front = &job.sheets[0].front;
        let block = block_of(front);
        let segs = segments(&front.marks[0]);
        // No stroke runs over a slot.
        for s in &segs {
            for p in &front.placements {
                let r = p.trim_rect;
                assert!(
                    !strictly_inside(r, *s),
                    "{s:?} over {r:?} (gutter {gutter})"
                );
            }
        }
        let inside = segs.iter().filter(|s| strictly_inside(block, **s)).count();
        if inner {
            // Across both gutters: two strokes per gutter crossing and side, joined.
            assert_eq!(inside, 4, "{segs:?}");
            let across = segs
                .iter()
                .filter(|(a, b)| (b.x - a.x).abs() > 5.9 * MM)
                .count();
            assert!(across >= 2, "joined strokes across the gutter: {segs:?}");
        } else {
            assert_eq!(inside, 0, "{segs:?}");
            // Outer corners and two strokes where each outer edge meets a gutter.
            assert_eq!(segs.len(), 16, "{segs:?}");
        }
    }
}

#[test]
fn box_anchors_align_inside_with_inward_offsets() {
    let mut t = TestJob::new(1, (90.0, 50.0), 0.0).layout(
        grid(1, 1, (90.0, 50.0), 0.0, Quadrant::R0),
        (300.0, 200.0),
        WorkStyle::Simplex,
    );
    let reg = |anchor: &str, x: f64, y: f64| {
        json!({
            "id": "test.registration", "name": "Passkreuz",
            "kind": { "kind": "registration", "style": "cross", "size": "10mm" },
            "anchor": { "kind": "printable_area", "anchor": anchor, "offset": { "x": format!("{x}mm"), "y": format!("{y}mm") } },
            "repeat": { "kind": "per_side" }
        })
    };
    add(&mut t, 1, reg("left", 2.0, 0.0));
    add(&mut t, 2, reg("top_right", 2.0, 3.0));
    let job = t.impose();
    let sheet = &job.sheets[0];
    let p = sheet.printable_rect;
    let half = 0.125;
    let left = path_bounds(&sheet.front.marks[0]);
    assert!(approx(left.x0, p.x0 + 2.0 * MM + half), "{left:?}");
    assert!(approx(left.center().y, p.center().y), "{left:?}");
    assert!(approx(left.width(), 10.0 * MM));
    let corner = path_bounds(&sheet.front.marks[1]);
    assert!(approx(corner.x1, p.x1 - 2.0 * MM - half), "{corner:?}");
    assert!(approx(corner.y1, p.y1 - 3.0 * MM - half), "{corner:?}");
    assert!(job.issues.is_empty(), "{:?}", job.issues);
}

#[test]
fn info_text_resolves_the_variables_on_both_sides() {
    let mut t = TestJob::new(2, (90.0, 50.0), 0.0).layout(
        grid(1, 1, (90.0, 50.0), 0.0, Quadrant::R0),
        (300.0, 200.0),
        WorkStyle::WorkAndBack,
    );
    t.job.meta.name = "Test".into();
    t.job.meta.order_number = "A-17".into();
    t.context.now = 1_700_000_000;
    t.context.utc_offset_minutes = 60;
    add(
        &mut t,
        1,
        json!({
            "id": "test.info", "name": "Infozeile",
            "kind": {
                "kind": "text",
                "template": "{job.name} {job.number} · {part.name} · Bogen {sheet.index}/{sheet.count} · {if side == 'front'}Vorderseite{else}Rückseite{end} · {date:%Y-%m-%d} {time}",
                "font": "Inter", "size": "10pt"
            },
            "anchor": { "kind": "printable_area", "anchor": "bottom_left", "offset": { "x": "5mm", "y": "2mm" } },
            "repeat": { "kind": "per_side" }
        }),
    );
    let job = t.impose();
    assert_eq!(job.sheets.len(), 2);
    let sheet = &job.sheets[1];
    let back = sheet.back.as_ref().expect("back");
    assert_eq!(
        texts(&sheet.front.marks[0]),
        ["Test A-17 · Inhalt · Bogen 2/2 · Vorderseite · 2023-11-14 23:13"]
    );
    assert_eq!(
        texts(&back.marks[0]),
        ["Test A-17 · Inhalt · Bogen 2/2 · Rückseite · 2023-11-14 23:13"]
    );
    assert!(!sheet.front.marks[0].crop, "a text is no crop mark");
    let MarkGeom::Text {
        runs, ctm, size, ..
    } = &sheet.front.marks[0].geom
    else {
        panic!("text")
    };
    let p = sheet.printable_rect;
    assert!(approx(*size, 10.0));
    // The box of the line: from the descender to the ascender (2.5 pt and 7.5 pt).
    assert!(near(runs[0].origin, Point::new(0.0, 2.5)), "{runs:?}");
    let origin = ctm.apply(Point::new(0.0, 0.0));
    assert!(
        near(origin, Point::new(p.x0 + 5.0 * MM, p.y0 + 2.0 * MM)),
        "{origin:?}"
    );
}

#[test]
fn text_frames_wrap_align_and_shrink() {
    let mut t = TestJob::new(1, (90.0, 50.0), 0.0).layout(
        grid(1, 1, (90.0, 50.0), 0.0, Quadrant::R0),
        (300.0, 200.0),
        WorkStyle::Simplex,
    );
    let text = |template: &str, frame: (f64, f64), wrap: bool, fit: &str, align: &str| {
        json!({
            "id": "test.text", "name": "Text",
            "kind": {
                "kind": "text", "template": template, "font": "Inter", "size": "10pt",
                "align": align, "frame": { "w": format!("{}pt", frame.0), "h": format!("{}pt", frame.1) },
                "wrap": wrap, "fit": fit
            },
            "anchor": { "kind": "printable_area", "anchor": "top_right" },
            "repeat": { "kind": "per_side" }
        })
    };
    // Five points per character: "aaaa bbbb" fills 45 pt exactly.
    add(
        &mut t,
        1,
        text("aaaa bbbb cccc", (45.0, 40.0), true, "none", "right"),
    );
    add(
        &mut t,
        2,
        text("abcdefgh", (30.0, 40.0), false, "shrink", "left"),
    );
    let job = t.impose();
    let front = &job.sheets[0].front;
    let MarkGeom::Text { runs, ctm, .. } = &front.marks[0].geom else {
        panic!("text")
    };
    let lines: Vec<_> = runs.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(lines, ["aaaa bbbb", "cccc"]);
    // Right aligned in the frame, first baseline an ascent below its top, then 1.2 × size.
    assert!(near(runs[0].origin, Point::new(0.0, 32.5)), "{runs:?}");
    assert!(near(runs[1].origin, Point::new(25.0, 20.5)), "{runs:?}");
    let p = job.sheets[0].printable_rect;
    let top_right = ctm.apply(Point::new(45.0, 40.0));
    assert!(near(top_right, Point::new(p.x1, p.y1)), "{top_right:?}");
    let MarkGeom::Text { size, .. } = &front.marks[1].geom else {
        panic!("text")
    };
    // 0.5 × size × 8 characters ≤ 30 pt: six 5 % steps from 10 pt.
    assert!(approx(*size, 10.0 * 0.95f64.powi(6)), "{size}");
}

#[test]
fn visibility_filters_sides_sheets_parts_and_conditions() {
    let mut t = TestJob::new(3, (90.0, 50.0), 0.0).layout(
        grid(1, 1, (90.0, 50.0), 0.0, Quadrant::R0),
        (300.0, 200.0),
        WorkStyle::WorkAndBack,
    );
    let shape = |vis: serde_json::Value| {
        json!({
            "id": "test.shape", "name": "Form",
            "kind": { "kind": "shape", "geom": { "kind": "rect", "size": { "w": "5mm", "h": "5mm" } }, "fill": true },
            "anchor": { "kind": "printable_area", "anchor": "bottom_left" },
            "repeat": { "kind": "per_side" },
            "visibility": vis
        })
    };
    add(&mut t, 1, shape(json!({ "sides": "front" })));
    add(&mut t, 2, shape(json!({ "sheets": "last" })));
    add(
        &mut t,
        3,
        shape(json!({ "condition": "sheet.index == 2 && side == 'back'" })),
    );
    add(&mut t, 4, shape(json!({ "parts": [PartId(id(999))] })));
    add(&mut t, 5, shape(json!({ "parts": [part_id()] })));
    let job = t.impose();
    assert_eq!(job.sheets.len(), 3);
    let origins = |marks: &[PlacedMark]| -> Vec<u128> {
        marks
            .iter()
            .map(|m| match &m.origin {
                MarkOrigin::Instance { id: mark, .. } => mark.0.as_u128() - id(500).as_u128(),
                MarkOrigin::Set { .. }
                | MarkOrigin::Tiling { .. }
                | MarkOrigin::RegistrationTest => panic!("{:?}", m.origin),
            })
            .collect()
    };
    let sides: Vec<(Vec<u128>, Vec<u128>)> = job
        .sheets
        .iter()
        .map(|s| {
            (
                origins(&s.front.marks),
                origins(&s.back.as_ref().expect("back").marks),
            )
        })
        .collect();
    assert_eq!(
        sides,
        [
            (vec![1, 5], vec![5]),
            (vec![1, 5], vec![3, 5]),
            (vec![1, 2, 5], vec![2, 5]),
        ]
    );
}

#[test]
fn shifts_move_marks_per_sheet() {
    let mut t = TestJob::new(3, (90.0, 50.0), 0.0).layout(
        grid(1, 1, (90.0, 50.0), 0.0, Quadrant::R0),
        (300.0, 200.0),
        WorkStyle::Simplex,
    );
    add(
        &mut t,
        1,
        json!({
            "id": "test.step", "name": "Stufe",
            "kind": { "kind": "shape", "geom": { "kind": "rect", "size": { "w": "5mm", "h": "5mm" } }, "fill": true },
            "anchor": { "kind": "printable_area", "anchor": "bottom_left" },
            "repeat": { "kind": "per_sheet" },
            "shift": { "x": "3mm * (sheet.index - 1)" }
        }),
    );
    let job = t.impose();
    let x: Vec<f64> = job
        .sheets
        .iter()
        .map(|s| path_bounds(&s.front.marks[0]).x0)
        .collect();
    assert!(
        approx(x[1] - x[0], 3.0 * MM) && approx(x[2] - x[0], 6.0 * MM),
        "{x:?}"
    );
}

#[test]
fn marks_repeat_along_an_edge_and_strips_span_it() {
    let mut t = TestJob::new(1, (90.0, 50.0), 0.0).layout(
        grid(1, 1, (90.0, 50.0), 0.0, Quadrant::R0),
        (200.0, 150.0),
        WorkStyle::Simplex,
    );
    add(
        &mut t,
        1,
        json!({
            "id": "test.dots", "name": "Punkte",
            "kind": { "kind": "shape", "geom": { "kind": "rect", "size": { "w": "5mm", "h": "5mm" } }, "fill": true },
            "anchor": { "kind": "printable_area", "anchor": "bottom_left" },
            "repeat": { "kind": "along_edge", "edge": "bottom", "spacing": "50mm" }
        }),
    );
    add(
        &mut t,
        2,
        json!({
            "id": "test.strip", "name": "Streifen",
            "kind": { "kind": "shape", "geom": { "kind": "strip", "edge": "top", "thickness": "4mm" }, "fill": true },
            "anchor": { "kind": "sheet", "anchor": "top", "offset": { "x": "0mm", "y": "1mm" } },
            "repeat": { "kind": "per_side" }
        }),
    );
    let job = t.impose();
    let front = &job.sheets[0].front;
    let xs: Vec<f64> = front.marks[..4]
        .iter()
        .map(|m| path_bounds(m).x0 / MM)
        .collect();
    for (x, want) in xs.iter().zip([0.0, 50.0, 100.0, 150.0]) {
        assert!((x - want).abs() < 1e-6, "{xs:?}");
    }
    let strip = path_bounds(&front.marks[4]);
    let paper = job.sheets[0].paper_rect;
    assert!(strip.approx_eq(Rect::new(
        paper.x0,
        paper.y1 - 5.0 * MM,
        paper.x1,
        paper.y1 - MM
    )));
    assert_eq!(front.marks.len(), 5);
}

#[test]
fn slot_marks_turn_with_the_page() {
    let mut t = TestJob::new(1, (90.0, 50.0), 0.0).layout(
        grid(1, 1, (90.0, 50.0), 0.0, Quadrant::R90),
        (300.0, 200.0),
        WorkStyle::Simplex,
    );
    add(
        &mut t,
        1,
        json!({
            "id": "test.foot", "name": "Fußzeile",
            "kind": { "kind": "text", "template": "S. {slot.page} {file.name}", "font": "Inter", "size": "8pt" },
            "anchor": { "kind": "slot", "at": { "kind": "point", "anchor": "bottom" }, "offset": { "x": "0mm", "y": "2mm" } },
            "repeat": { "kind": "per_slot" }
        }),
    );
    let job = t.impose();
    let front = &job.sheets[0].front;
    let trim = front.placements[0].trim_rect;
    let mark = &front.marks[0];
    assert_eq!(texts(mark), ["S. 1 source.pdf"]);
    let MarkGeom::Text { ctm, .. } = &mark.geom else {
        panic!("text")
    };
    // Head to the right: lines run downwards and the foot is the left edge of the slot.
    let dir = ctm.apply(Point::new(1.0, 0.0));
    let o = ctm.apply(Point::new(0.0, 0.0));
    assert!(near(
        Point::new(dir.x - o.x, dir.y - o.y),
        Point::new(0.0, -1.0)
    ));
    // The bottom of the text box (text space origin) lies 2 mm right of the slot's left edge.
    assert!(approx(o.x, trim.x0 + 2.0 * MM), "{o:?} {trim:?}");
    // On its own page, the text is no collision.
    assert!(
        !codes(&job).contains(&IssueCode::MarkOverlapsContent),
        "{:?}",
        job.issues
    );
}

fn f4() -> FoldScheme {
    FoldScheme {
        id: AssetId::new("fold.f4").expect("id"),
        name: "F4".into(),
        pages: 4,
        grid: Grid { cols: 2, rows: 1 },
        folds: vec![Fold {
            axis: FoldAxis::V,
            at: FoldPosition::Fraction { value: 0.5 },
            direction: FoldDirection::Under,
            which: FoldPart::First,
        }],
        panels: vec![],
        spine_fold_index: None,
        jdf_name: None,
    }
}

/// Twelve A5 pages, three gathered F4 signatures, one per sheet.
fn signatures(cell: StripCellParams) -> TestJob {
    let scheme = f4();
    let mut t = TestJob::new(12, (148.0, 210.0), 3.0).layout(
        Generator::Signature {
            scheme: scheme.id.clone(),
            n_up: Grid::default(),
            block_content: BlockContent::Successive,
            collect: Collect::Gathering,
            sheets_per_section: Count::Auto,
            signature_plan: SignaturePlan::default(),
            blanks: Default::default(),
            cell,
        },
        (400.0, 300.0),
        WorkStyle::WorkAndBack,
    );
    t.last_layout().sheet.grain = Grain::Short;
    t.library.fold_schemes.insert(scheme.id.clone(), scheme);
    t
}

#[test]
fn collating_marks_step_down_the_spine() {
    let mut t = signatures(StripCellParams::default());
    add(
        &mut t,
        1,
        json!({
            "id": "test.collating", "name": "Flattermarke",
            "kind": { "kind": "collating", "w": "3mm", "h": "6mm", "step": "6mm", "text": "{signature.index}" },
            "anchor": { "kind": "signature_spine" },
            "repeat": { "kind": "per_signature" }
        }),
    );
    let job = t.impose();
    assert_eq!(job.sheets.len(), 3);
    for (i, sheet) in job.sheets.iter().enumerate() {
        // The outside of the signature: the side with its first page.
        let first = 4 * i + 1;
        let side = std::iter::once(&sheet.front)
            .chain(sheet.back.as_ref())
            .find(|s| s.placements.iter().any(|p| page_no(p) == Some(first)))
            .expect("first page");
        let trim = |n: usize| {
            side.placements
                .iter()
                .find(|p| page_no(p) == Some(n))
                .expect("page")
                .trim_rect
        };
        let (a, b) = (trim(first), trim(first + 3));
        let spine = if a.x0 > b.x0 { a.x0 } else { a.x1 };
        assert_eq!(side.marks.len(), 2, "rectangle and text");
        let r = path_bounds(&side.marks[0]);
        let step = 6.0 * MM * i as f64;
        assert!(
            r.approx_eq(Rect::new(
                spine - 1.5 * MM,
                a.y1 - step - 6.0 * MM,
                spine + 1.5 * MM,
                a.y1 - step
            )),
            "{r:?}"
        );
        assert_eq!(texts(&side.marks[1]), [(i + 1).to_string()]);
        // The other side has no spine.
        let other = std::iter::once(&sheet.front)
            .chain(sheet.back.as_ref())
            .find(|s| !std::ptr::eq(*s, side))
            .expect("other side");
        assert!(other.marks.is_empty());
    }
    assert!(job.issues.is_empty(), "{:?}", job.issues);
}

#[test]
fn fold_marks_extend_the_fold_lines_beyond_the_content() {
    let mut t = signatures(StripCellParams {
        trim_head: mm(3.0),
        trim_foot: mm(4.0),
        trim_face: mm(5.0),
        ..StripCellParams::default()
    });
    add(
        &mut t,
        1,
        json!({
            "id": "test.fold", "name": "Falzmarken",
            "kind": { "kind": "fold", "length": "4mm", "width": "0.25pt", "dash": "1mm" },
            "anchor": { "kind": "fold_line" },
            "repeat": { "kind": "per_fold_line" }
        }),
    );
    let job = t.impose();
    let front = &job.sheets[0].front;
    assert_eq!(front.fold_lines.len(), 1);
    let line = front.fold_lines[0].line;
    let (lo, hi) = if line.from.y < line.to.y {
        (line.from, line.to)
    } else {
        (line.to, line.from)
    };
    let segs = segments(&front.marks[0]);
    let want = [
        (Point::new(hi.x, hi.y), Point::new(hi.x, hi.y + 4.0 * MM)),
        (Point::new(lo.x, lo.y - 4.0 * MM), Point::new(lo.x, lo.y)),
    ];
    assert_eq!(segs.len(), 2, "{segs:?}");
    for w in want {
        assert!(
            segs.iter().any(|s| same_segment(*s, w)),
            "{w:?} in {segs:?}"
        );
    }
    let MarkGeom::Path { stroke, .. } = &front.marks[0].geom else {
        panic!("path")
    };
    let dash = &stroke.as_ref().expect("stroke").dash;
    assert!(dash.len() == 2 && approx(dash[0], MM), "{dash:?}");
    assert!(!job.sheets[0].back.as_ref().expect("back").marks.is_empty());
}

#[test]
fn numbering_follows_the_stack_order() {
    let mut t = TestJob::new(6, (90.0, 50.0), 0.0).layout(
        Generator::CutStack {
            rows: 1,
            cols: 2,
            slot_size: Size::new(mm(90.0), mm(50.0)),
            stack_order: StackOrder::RowMajor,
            max_stack: None,
            blank_slots: BlankSlots::AtEnd,
            duplex: false,
            copies: 1,
            items_per_slot: 1,
            sequential_lanes: 0,
            lane_axis: spork_model::common::Axis::Rows,
        },
        (300.0, 200.0),
        WorkStyle::Simplex,
    );
    add(
        &mut t,
        1,
        json!({
            "id": "test.number", "name": "Nummer",
            "kind": { "kind": "numbering", "start": 1, "end": 5, "digits": 3, "prefix": "Nr. ", "font": "Inter", "size": "8pt" },
            "anchor": { "kind": "slot", "at": { "kind": "point", "anchor": "top_right" }, "offset": { "x": "2mm", "y": "2mm" } },
            "repeat": { "kind": "per_slot" }
        }),
    );
    let job = t.impose();
    let numbers: Vec<Vec<String>> = job
        .sheets
        .iter()
        .map(|s| s.front.marks.iter().flat_map(texts).collect())
        .collect();
    assert_eq!(
        numbers,
        [
            vec!["Nr. 001", "Nr. 004"],
            vec!["Nr. 002", "Nr. 005"],
            vec!["Nr. 003"]
        ]
    );
}

#[test]
fn marks_outside_the_printable_area_are_clipped_and_collisions_reported() {
    let mut t = TestJob::new(1, (90.0, 50.0), 0.0).layout(
        grid(1, 1, (90.0, 50.0), 0.0, Quadrant::R0),
        (200.0, 150.0),
        WorkStyle::Simplex,
    );
    t.last_layout().sheet.non_printable = Some(Insets::uniform(mm(10.0)));
    let rect = |anchor: &str, n: &str| {
        json!({
            "id": format!("test.{n}"), "name": n,
            "kind": { "kind": "shape", "geom": { "kind": "rect", "size": { "w": "20mm", "h": "20mm" } }, "fill": true },
            "anchor": { "kind": "sheet", "anchor": anchor },
            "repeat": { "kind": "per_side" }
        })
    };
    let corner = add(&mut t, 1, rect("bottom_left", "corner"));
    let middle = add(&mut t, 2, rect("center", "middle"));
    let job = t.impose();
    let sheet = &job.sheets[0];
    assert_eq!(sheet.front.marks[0].clip, Some(sheet.printable_rect));
    assert_eq!(sheet.front.marks[1].clip, None);
    let has = |code: IssueCode, id: MarkId| {
        job.issues.iter().any(|i| {
            i.code == code
                && i.location
                    == IssueLoc::Mark {
                        layout: common::layout_id(0),
                        id,
                    }
        })
    };
    assert!(has(IssueCode::MarkClipped, corner), "{:?}", job.issues);
    assert!(
        has(IssueCode::MarkOverlapsContent, middle),
        "{:?}",
        job.issues
    );
    assert!(!has(IssueCode::MarkOverlapsContent, corner));
}

#[test]
fn mark_sets_overrides_and_faults() {
    let mut t = TestJob::new(1, (90.0, 50.0), 0.0).layout(
        grid(1, 1, (90.0, 50.0), 0.0, Quadrant::R0),
        (200.0, 150.0),
        WorkStyle::Simplex,
    );
    let crop_def = def(crop(5.0, 3.0));
    t.library
        .mark_defs
        .insert(crop_def.id.clone(), crop_def.clone());
    let set = AssetId::new("markset.test").expect("id");
    t.library.mark_sets.insert(
        set.clone(),
        MarkSet {
            id: set.clone(),
            name: "Test".into(),
            marks: vec![
                MarkDefRef::Library {
                    id: crop_def.id.clone(),
                },
                MarkDefRef::Library {
                    id: AssetId::new("mark.missing").expect("id"),
                },
            ],
        },
    );
    t.job.mark_sets.push(set.clone());
    // The same crop marks from the layout, ten millimetres long.
    let mut long = serde_json::Map::new();
    long.insert("kind".into(), json!({ "length": "10mm" }));
    t.last_layout().marks.push(MarkInstance {
        id: MarkId(id(600)),
        def: MarkDefRef::Library {
            id: crop_def.id.clone(),
        },
        enabled: true,
        overrides: long,
        piece: 1,
    });
    // Repeat rule and anchor do not fit.
    let bad = add(
        &mut t,
        1,
        json!({
            "id": "test.bad", "name": "Falsch",
            "kind": { "kind": "registration", "size": "5mm" },
            "anchor": { "kind": "printable_area", "anchor": "left" },
            "repeat": { "kind": "per_slot" }
        }),
    );
    let job = t.impose();
    let front = &job.sheets[0].front;
    assert_eq!(front.marks.len(), 3);
    assert_eq!(
        front.marks[0].origin,
        MarkOrigin::Set {
            set: set.clone(),
            index: 0
        }
    );
    let length = |m: &PlacedMark| {
        let (a, b) = segments(m)[0];
        libm::hypot(b.x - a.x, b.y - a.y) / MM
    };
    assert!((length(&front.marks[0]) - 5.0).abs() < 1e-6);
    assert!((length(&front.marks[1]) - 10.0).abs() < 1e-6);
    assert!(
        job.issues.iter().any(|i| i.code == IssueCode::PresetMissing
            && i.args.get("id").map(String::as_str) == Some("mark.missing")),
        "{:?}",
        job.issues
    );
    assert!(
        job.issues.iter().any(|i| i.code == IssueCode::InvalidValue
            && i.location
                == IssueLoc::Mark {
                    layout: common::layout_id(0),
                    id: bad
                }),
        "{:?}",
        job.issues
    );
}

/// The built-in mark sets resolve on a signature job without faults: every mark lies in the
/// printable area and clear of the pages.
#[test]
fn builtin_mark_sets_resolve_cleanly() {
    let library = spork_library::Library::builtin();
    for set in [
        "markset.standard",
        "markset.offset",
        "markset.digital",
        "markset.minimal",
    ] {
        let mut t = signatures(StripCellParams {
            trim_head: mm(3.0),
            trim_foot: mm(4.0),
            trim_face: mm(5.0),
            ..StripCellParams::default()
        });
        for kind in [
            spork_model::AssetKind::MarkDef,
            spork_model::AssetKind::MarkSet,
        ] {
            for asset in library.list(kind) {
                t.library.insert(asset.doc.clone());
            }
        }
        t.job.meta.name = "Test".into();
        t.job.mark_sets.push(AssetId::new(set).expect("id"));
        let job = t.impose();
        assert!(job.issues.is_empty(), "{set}: {:?}", job.issues);
        let front = &job.sheets[0].front;
        assert!(!front.marks.is_empty(), "{set}");
        let info = front
            .marks
            .iter()
            .find(|m| matches!(m.geom, MarkGeom::Text { .. }));
        if let Some(info) = info {
            let line = texts(info).join("");
            assert!(
                line.starts_with("Test · Inhalt · Bogen 1/3 · Vorderseite"),
                "{line}"
            );
        }
    }
}

/// Module area of a barcode mark on the sheet.
fn code_area(m: &PlacedMark) -> Rect {
    match &m.geom {
        MarkGeom::Barcode { modules, ctm, .. } => {
            ctm.apply_rect(modules.bounds().expect("modules"))
        }
        other => panic!("no barcode: {other:?}"),
    }
}

#[test]
fn barcodes_fill_their_box_inside_the_quiet_zone() {
    let mut t = TestJob::new(1, (90.0, 50.0), 0.0).layout(
        grid(1, 1, (90.0, 50.0), 0.0, Quadrant::R0),
        (300.0, 200.0),
        WorkStyle::Simplex,
    );
    let code = |symbology: &str, data: &str, (w, h): (f64, f64), anchor: &str| {
        json!({
            "id": "test.barcode", "name": "Code",
            "kind": { "kind": "barcode", "symbology": { "kind": symbology }, "data": data,
                      "size": { "w": format!("{w}mm"), "h": format!("{h}mm") }, "quiet_zone": "1mm" },
            "anchor": { "kind": "printable_area", "anchor": anchor },
            "repeat": { "kind": "per_side" }
        })
    };
    add(
        &mut t,
        1,
        code("qr", "Bogen {sheet.index}", (20.0, 10.0), "bottom_left"),
    );
    add(
        &mut t,
        2,
        code(
            "code128",
            "S{sheet.index}/{sheet.count}",
            (40.0, 10.0),
            "top_left",
        ),
    );
    add(
        &mut t,
        3,
        code("ean13", "ABC", (40.0, 10.0), "bottom_right"),
    );
    add(&mut t, 4, code("qr", "x", (2.0, 2.0), "top_right"));
    let job = t.impose();
    let sheet = &job.sheets[0];
    let p = sheet.printable_rect;
    assert_eq!(sheet.front.marks.len(), 2, "{:?}", job.issues);
    // Two-dimensional: square modules, as high as the code area and centred in it.
    let qr = code_area(&sheet.front.marks[0]);
    assert!(
        approx(qr.height(), 8.0 * MM) && approx(qr.width(), 8.0 * MM),
        "{qr:?}"
    );
    assert!(
        approx(qr.x0, p.x0 + 6.0 * MM) && approx(qr.y0, p.y0 + 1.0 * MM),
        "{qr:?}"
    );
    // Linear: the bars fill the code area.
    let bars = code_area(&sheet.front.marks[1]);
    assert!(
        approx(bars.x0, p.x0 + MM) && approx(bars.x1, p.x0 + 39.0 * MM),
        "{bars:?}"
    );
    assert!(
        approx(bars.y1, p.y1 - MM) && approx(bars.y0, p.y1 - 9.0 * MM),
        "{bars:?}"
    );
    // Letters in an EAN-13 and a code without room are reported; those marks are left out.
    let faults: Vec<&str> = job
        .issues
        .iter()
        .filter(|i| i.code == IssueCode::InvalidValue)
        .filter_map(|i| i.args.get("field").map(String::as_str))
        .collect();
    assert_eq!(faults, ["data", "quiet_zone"]);
}

#[test]
fn colour_bars_show_the_inks_of_the_side() {
    let mut t = TestJob::new(1, (90.0, 50.0), 0.0).layout(
        grid(1, 1, (90.0, 50.0), 0.0, Quadrant::R0),
        (300.0, 200.0),
        WorkStyle::Simplex,
    );
    let meta = t.sources.values_mut().next().expect("source");
    meta.pages[0].spot_colors = vec!["Gold".into()];
    meta.spot_alternates = vec![spork_model::analysis::SpotAlternate {
        name: "Gold".into(),
        cmyk: [0.0, 0.2, 0.6, 0.1],
    }];
    add(
        &mut t,
        1,
        json!({
            "id": "test.bar", "name": "Farbkontrollstreifen",
            "kind": { "kind": "color_bar", "patches": { "kind": "from_analysis" },
                      "patch_size": { "w": "5mm", "h": "4mm" }, "tint_steps": [50.0], "gray_balance": true },
            "anchor": { "kind": "printable_area", "anchor": "bottom_left" },
            "repeat": { "kind": "per_side" },
            "color": { "kind": "per_separation" }
        }),
    );
    add(
        &mut t,
        2,
        json!({
            "id": "test.listed", "name": "Liste",
            "kind": { "kind": "color_bar", "patches": { "kind": "list", "colors": [{ "kind": "per_separation" }] },
                      "patch_size": { "w": "5mm", "h": "4mm" } },
            "anchor": { "kind": "printable_area", "anchor": "top_left" },
            "repeat": { "kind": "per_side" }
        }),
    );
    let job = t.impose();
    let sheet = &job.sheets[0];
    let colors: Vec<String> = sheet
        .front
        .marks
        .iter()
        .map(|m| match &m.geom {
            MarkGeom::Path { color, .. } => match color {
                MarkColor::Process { c, m, y, k } => format!("{c}/{m}/{y}/{k}"),
                MarkColor::Spot { name, tint, .. } => format!("{name} {tint}"),
                other => format!("{other:?}"),
            },
            other => panic!("no patch: {other:?}"),
        })
        .collect();
    assert_eq!(
        colors,
        [
            "1/0/0/0",
            "0.5/0/0/0",
            "0/1/0/0",
            "0/0.5/0/0",
            "0/0/1/0",
            "0/0/0.5/0",
            "0/0/0/1",
            "0/0/0/0.5",
            "0.5/0.4/0.4/0",
            "Gold 1",
            "Gold 0.5"
        ]
    );
    let p = sheet.printable_rect;
    for (i, m) in sheet.front.marks.iter().enumerate() {
        let r = path_bounds(m);
        assert!(approx(r.x0, p.x0 + 5.0 * MM * i as f64) && approx(r.height(), 4.0 * MM));
    }
    let MarkGeom::Path { color: gold, .. } = &sheet.front.marks[9].geom else {
        panic!("no patch")
    };
    assert!(
        matches!(gold, MarkColor::Spot { alt_cmyk, .. } if alt_cmyk.iter().zip([0.0, 0.2, 0.6, 0.1]).all(|(a, b)| approx(*a, b)))
    );
    assert_eq!(
        job.issues
            .iter()
            .filter_map(|i| i.args.get("field").map(String::as_str))
            .collect::<Vec<_>>(),
        ["patches"]
    );
}

#[test]
fn image_and_pdf_marks_place_the_file_at_its_size() {
    use spork_model::analysis::{PageMeta, SourceMeta};
    let mut t = TestJob::new(1, (90.0, 50.0), 0.0).layout(
        grid(1, 1, (90.0, 50.0), 0.0, Quadrant::R0),
        (300.0, 200.0),
        WorkStyle::WorkAndBack,
    );
    let page = |crop: Rect| PageMeta {
        boxes: spork_geom::PageBoxes {
            crop: Some(crop),
            ..spork_geom::PageBoxes::media_only(Rect::new(0.0, 0.0, 200.0, 200.0))
        },
        spot_colors: Vec::new(),
        objects: None,
    };
    t.mark_files.insert(
        "/marks/logo.pdf".into(),
        SourceMeta {
            pdf_version: "1.7".into(),
            spot_alternates: Vec::new(),
            pages: vec![
                page(Rect::new(0.0, 0.0, 50.0, 50.0)),
                page(Rect::new(10.0, 20.0, 110.0, 70.0)),
            ],
            spot_colors: Vec::new(),
            image: None,
        },
    );
    let mark = |kind: serde_json::Value| {
        json!({
            "id": "test.file", "name": "Datei", "kind": kind,
            "anchor": { "kind": "printable_area", "anchor": "bottom_left" },
            "repeat": { "kind": "per_side" }
        })
    };
    add(
        &mut t,
        1,
        mark(
            json!({ "kind": "pdf_mark", "source": "/marks/logo.pdf", "page": 2, "back": "mirrored" }),
        ),
    );
    add(
        &mut t,
        2,
        mark(json!({ "kind": "image", "path": "/marks/missing.png" })),
    );
    add(
        &mut t,
        3,
        mark(json!({ "kind": "pdf_mark", "source": "/marks/logo.pdf", "page": 3 })),
    );
    let job = t.impose();
    let sheet = &job.sheets[0];
    let form = |m: &PlacedMark| match &m.geom {
        MarkGeom::Form { source, ctm, .. } => (source.clone(), *ctm),
        other => panic!("no form: {other:?}"),
    };
    let p = sheet.printable_rect;
    let (source, front) = form(&sheet.front.marks[0]);
    assert_eq!(
        source,
        spork_model::imposed::FormSource::Pdf {
            path: "/marks/logo.pdf".into(),
            page: 1
        }
    );
    // The CropBox corner lands on the anchor point; the back shows the page mirrored.
    let a = front.apply(Point::new(10.0, 20.0));
    assert!(approx(a.x, p.x0) && approx(a.y, p.y0), "{a:?}");
    let back_marks = &sheet.back.as_ref().expect("back").marks;
    let (_, back) = form(&back_marks[0]);
    let pb = sheet.printable_rect;
    let b = back.apply(Point::new(10.0, 20.0));
    assert!(approx(b.x, pb.x0 + 100.0) && approx(b.y, pb.y0), "{b:?}");
    assert_eq!(sheet.front.marks.len(), 1);
    let found: Vec<(IssueCode, Option<&str>)> = job
        .issues
        .iter()
        .map(|i| (i.code, i.args.get("path").map(String::as_str)))
        .collect();
    assert_eq!(
        found,
        [
            (IssueCode::SourceMissing, Some("/marks/missing.png")),
            (IssueCode::PageIndexOutOfRange, Some("/marks/logo.pdf")),
        ]
    );
}

#[test]
fn cutter_registration_places_the_marks_of_its_profile() {
    let mut t = TestJob::new(1, (90.0, 50.0), 0.0).layout(
        grid(1, 1, (90.0, 50.0), 0.0, Quadrant::R0),
        (300.0, 200.0),
        WorkStyle::WorkAndBack,
    );
    let square = |anchor: &str| MarkDefRef::Inline {
        def: Box::new(def(json!({
            "id": "test.square", "name": "Quadrat",
            "kind": { "kind": "shape", "geom": { "kind": "rect", "size": { "w": "3mm", "h": "3mm" } }, "fill": true },
            "anchor": { "kind": "printable_area", "anchor": anchor },
            "repeat": { "kind": "per_side" }
        }))),
    };
    let profile = AssetId::new("markset.cutter.test").expect("id");
    t.library.mark_sets.insert(
        profile.clone(),
        MarkSet {
            id: profile.clone(),
            name: "Schneidesystem".into(),
            marks: vec![square("bottom_left"), square("top_right")],
        },
    );
    let nested = AssetId::new("markset.cutter.nested").expect("id");
    t.library.mark_sets.insert(
        nested.clone(),
        MarkSet {
            id: nested.clone(),
            name: "Verschachtelt".into(),
            marks: vec![MarkDefRef::Inline {
                def: Box::new(def(json!({
                    "id": "test.inner", "name": "Innen",
                    "kind": { "kind": "cutter_registration", "profile": "markset.cutter.test" },
                    "anchor": { "kind": "sheet", "anchor": "center" },
                    "repeat": { "kind": "per_side" }
                }))),
            }],
        },
    );
    let cutter = |n: u128, profile: &str| {
        json!({
            "id": format!("test.cutter{n}"), "name": "Passermarken",
            "kind": { "kind": "cutter_registration", "profile": profile },
            "anchor": { "kind": "sheet", "anchor": "center" },
            "repeat": { "kind": "per_side" },
            "visibility": { "sides": "front", "sheets": "all", "parts": [] },
            "shift": { "x": "2mm" }
        })
    };
    let mark = add(&mut t, 1, cutter(1, "markset.cutter.test"));
    add(&mut t, 2, cutter(2, "markset.cutter.missing"));
    add(&mut t, 3, cutter(3, "markset.cutter.nested"));
    let job = t.impose();
    let sheet = &job.sheets[0];
    let p = sheet.printable_rect;
    // Both profile marks, only on the front, shifted by the registration mark.
    assert_eq!(sheet.front.marks.len(), 2);
    assert!(sheet.back.as_ref().expect("back").marks.is_empty());
    let first = path_bounds(&sheet.front.marks[0]);
    assert!(approx(first.x0, p.x0 + 2.0 * MM), "{first:?}");
    let second = path_bounds(&sheet.front.marks[1]);
    assert!(approx(second.x1, p.x1 - 2.0 * MM), "{second:?}");
    assert_eq!(
        sheet.front.marks[0].origin,
        MarkOrigin::Instance {
            layout: common::layout_id(0),
            id: mark
        }
    );
    let found: Vec<(IssueCode, Option<&str>)> = job
        .issues
        .iter()
        .map(|i| {
            (
                i.code,
                i.args.get("field").or(i.args.get("id")).map(String::as_str),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            (IssueCode::PresetMissing, Some("markset.cutter.missing")),
            (IssueCode::InvalidValue, Some("profile")),
        ]
    );
}

/// The built-in cutter profiles place their marks clear of the block, in the printable area.
#[test]
fn builtin_cutter_profiles_frame_the_block() {
    let library = spork_library::Library::builtin();
    for (profile, count) in [
        ("generic", 4),
        ("duplo", 1),
        ("kongsberg", 4),
        ("mimaki", 8),
        ("summa-opos", 4),
        ("zuend", 4),
    ] {
        let mut t = TestJob::new(4, (90.0, 50.0), 0.0).layout(
            grid(2, 2, (90.0, 50.0), 0.0, Quadrant::R0),
            (320.0, 220.0),
            WorkStyle::Simplex,
        );
        for asset in library.list(spork_model::AssetKind::MarkSet) {
            t.library.insert(asset.doc.clone());
        }
        add(
            &mut t,
            1,
            json!({
                "id": "test.cutter", "name": "Passermarken",
                "kind": { "kind": "cutter_registration", "profile": format!("markset.cutter.{profile}") },
                "anchor": { "kind": "sheet", "anchor": "center" },
                "repeat": { "kind": "per_side" }
            }),
        );
        let job = t.impose();
        assert!(job.issues.is_empty(), "{profile}: {:?}", job.issues);
        let side = &job.sheets[0].front;
        assert_eq!(side.marks.len(), count, "{profile}");
        let block = side
            .placements
            .iter()
            .map(|p| p.trim_rect)
            .reduce(Rect::union)
            .expect("pages");
        for m in &side.marks {
            let r = path_bounds(m);
            assert!(
                r.intersect(block).is_none_or(Rect::is_empty),
                "{profile}: {r:?}"
            );
        }
        if profile == "mimaki" {
            // Both arms of the lower left angle meet 5 mm outside the corner of the block.
            let (h, v) = (path_bounds(&side.marks[0]), path_bounds(&side.marks[1]));
            for r in [h, v] {
                assert!(approx(r.x0, block.x0 - 5.0 * MM) && approx(r.y0, block.y0 - 5.0 * MM));
            }
            assert!(approx(h.width(), 10.0 * MM) && approx(v.height(), 10.0 * MM));
        }
    }
}

/// Points of a path mark.
fn path_points(m: &PlacedMark) -> Vec<Point> {
    match &m.geom {
        MarkGeom::Path { path, .. } => path
            .0
            .iter()
            .filter_map(|s| match *s {
                PathSeg::MoveTo { to } | PathSeg::LineTo { to } => Some(to),
                _ => None,
            })
            .collect(),
        other => panic!("no path: {other:?}"),
    }
}

#[test]
fn marks_turn_with_a_freely_rotated_slot() {
    use spork_model::common::LengthRect;
    use spork_model::layout::{SlotContent, SlotDef};
    let slot = SlotDef {
        id: spork_model::SlotId(id(700)),
        trim_rect: LengthRect {
            x0: Length::pt(200.0),
            y0: Length::pt(200.0),
            x1: Length::pt(300.0),
            y1: Length::pt(300.0),
        },
        rotation: spork_geom::Rotation::Free(30.0),
        bleed: Default::default(),
        content: SlotContent::Assigned { index: 0 },
        crop_marks: Default::default(),
        label: None,
    };
    let mut t = TestJob::new(1, (100.0 / MM, 100.0 / MM), 0.0).layout(
        Generator::Manual { slots: vec![slot] },
        (300.0, 300.0),
        WorkStyle::Simplex,
    );
    add(
        &mut t,
        1,
        json!({
            "id": "test.square", "name": "Quadrat",
            "kind": { "kind": "shape", "geom": { "kind": "rect", "size": { "w": "10pt", "h": "10pt" } }, "fill": true },
            "anchor": { "kind": "slot", "at": { "kind": "point", "anchor": "bottom_left" } },
            "repeat": { "kind": "per_slot" }
        }),
    );
    add(
        &mut t,
        2,
        json!({
            "id": "test.crop", "name": "Schnittmarken",
            "kind": { "kind": "crop", "length": "10pt", "offset": "5pt", "width": "0.25pt" },
            "anchor": { "kind": "slot", "at": { "kind": "corner_each" } },
            "repeat": { "kind": "per_slot" }
        }),
    );
    let job = t.impose();
    let side = &job.sheets[0].front;
    // Corners of the trim as printed: turned 30° clockwise about its centre.
    let (c, (sin, cos)) = (
        Point::new(250.0, 250.0),
        (libm::sin(30f64.to_radians()), libm::cos(30f64.to_radians())),
    );
    let turn = |x: f64, y: f64| {
        let (dx, dy) = (x - c.x, y - c.y);
        Point::new(c.x + dx * cos + dy * sin, c.y - dx * sin + dy * cos)
    };
    let corners = [
        turn(200.0, 200.0),
        turn(300.0, 200.0),
        turn(300.0, 300.0),
        turn(200.0, 300.0),
    ];
    // The square has a corner on the turned lower left corner of the trim.
    assert!(
        path_points(&side.marks[0])
            .iter()
            .any(|p| near(*p, corners[0])),
        "{:?}",
        path_points(&side.marks[0])
    );
    // Every crop stroke starts 5 pt from a turned corner, along a turned edge.
    let strokes = path_points(&side.marks[1]);
    assert_eq!(strokes.len(), 16);
    for pair in strokes.chunks(2) {
        let near_end = |p: Point| {
            corners
                .iter()
                .map(|k| libm::hypot(p.x - k.x, p.y - k.y))
                .fold(f64::INFINITY, f64::min)
        };
        let (a, b) = (near_end(pair[0]), near_end(pair[1]));
        assert!(
            approx(a.min(b), 5.0) && approx(a.max(b), 15.0),
            "{pair:?}: {a} {b}"
        );
    }
}

#[test]
fn marks_on_the_back_follow_a_freely_turned_front() {
    use spork_model::layout::{DuplexMode, NUpOrder, SlotKey, SlotOverride};
    for style in [WorkStyle::WorkAndBack, WorkStyle::Perfecting] {
        let mut t = TestJob::new(2, (100.0, 60.0), 0.0).layout(
            Generator::NUpSequential {
                rows: 1,
                cols: 1,
                slot_size: Size::new(mm(100.0), mm(60.0)),
                order: NUpOrder::ZRow,
                copies_per_page: 1,
                fill_last_sheet: FillLastSheet::Blank,
                duplex_mode: DuplexMode::DuplexPairs,
            },
            (320.0, 450.0),
            style,
        );
        t.last_layout().overrides.push(SlotOverride {
            slot: SlotKey {
                side: spork_geom::Side::Front,
                index: 0,
            },
            offset: Point::new(Length::ZERO, Length::ZERO),
            rotation: Some(spork_geom::Rotation::Free(30.0)),
            hidden: false,
        });
        add(
            &mut t,
            1,
            json!({
                "id": "test.square", "name": "Quadrat",
                "kind": { "kind": "shape", "geom": { "kind": "rect", "size": { "w": "10pt", "h": "10pt" } }, "fill": true },
                "anchor": { "kind": "slot", "at": { "kind": "point", "anchor": "bottom_left" } },
                "repeat": { "kind": "per_slot" }
            }),
        );
        let job = t.impose();
        let sheet = &job.sheets[0];
        for side in [&sheet.front, sheet.back.as_ref().expect("back")] {
            // Seen from the page, the square sits in its lower left corner, on both sides.
            let to_page = side.placements[0].ctm.inverse().expect("invertible");
            let square = path_points(&side.marks[0]);
            assert!(!square.is_empty());
            for p in &square {
                let q = to_page.apply(*p);
                assert!(
                    (-0.01..=10.01).contains(&q.x) && (-0.01..=10.01).contains(&q.y),
                    "{style:?}: {q:?} of {square:?}"
                );
            }
        }
    }
}

#[test]
fn pdf_marks_follow_page_rotation_and_user_unit() {
    use spork_model::analysis::{PageMeta, SourceMeta};
    let mut t = TestJob::new(1, (90.0, 50.0), 0.0).layout(
        grid(1, 1, (90.0, 50.0), 0.0, Quadrant::R0),
        (300.0, 200.0),
        WorkStyle::Simplex,
    );
    let boxes = spork_geom::PageBoxes {
        rotate: Quadrant::R90,
        user_unit: 2.0,
        ..spork_geom::PageBoxes::media_only(Rect::new(0.0, 0.0, 40.0, 20.0))
    };
    t.mark_files.insert(
        "/marks/turned.pdf".into(),
        SourceMeta {
            pdf_version: "1.7".into(),
            spot_alternates: Vec::new(),
            pages: vec![PageMeta {
                boxes,
                spot_colors: Vec::new(),
                objects: None,
            }],
            spot_colors: Vec::new(),
            image: None,
        },
    );
    add(
        &mut t,
        1,
        json!({
            "id": "test.file", "name": "Datei",
            "kind": { "kind": "pdf_mark", "source": "/marks/turned.pdf", "page": 1 },
            "anchor": { "kind": "printable_area", "anchor": "bottom_left" },
            "repeat": { "kind": "per_side" }
        }),
    );
    let job = t.impose();
    let sheet = &job.sheets[0];
    let p = sheet.printable_rect;
    let MarkGeom::Form { ctm, .. } = &sheet.front.marks[0].geom else {
        panic!("no form")
    };
    // 40 × 20 user units of 2 pt, turned upright: 40 pt wide, 80 pt high.
    let placed = ctm.apply_rect(Rect::new(0.0, 0.0, 40.0, 20.0));
    assert!(
        approx(placed.x0, p.x0)
            && approx(placed.y0, p.y0)
            && approx(placed.width(), 40.0)
            && approx(placed.height(), 80.0),
        "{placed:?}"
    );
    let expected = boxes
        .effective()
        .to_page
        .then(spork_geom::Transform::translate(p.x0, p.y0));
    let probe = Point::new(5.0, 3.0);
    assert!(near(ctm.apply(probe), expected.apply(probe)));
}

#[test]
fn manual_slots_keep_crop_marks_at_their_chosen_corners() {
    use spork_model::common::LengthRect;
    use spork_model::layout::{CornerSet, SlotContent, SlotDef};
    let slot = |crop_marks: CornerSet| SlotDef {
        id: spork_model::SlotId(id(710)),
        trim_rect: LengthRect {
            x0: Length::pt(100.0),
            y0: Length::pt(100.0),
            x1: Length::pt(200.0),
            y1: Length::pt(200.0),
        },
        rotation: spork_geom::Rotation::Quadrant(Quadrant::R0),
        bleed: Default::default(),
        content: SlotContent::Assigned { index: 0 },
        crop_marks,
        label: None,
    };
    let strokes = |crop_marks: CornerSet| {
        let mut t = TestJob::new(1, (100.0 / MM, 100.0 / MM), 0.0).layout(
            Generator::Manual {
                slots: vec![slot(crop_marks)],
            },
            (300.0 / MM, 300.0 / MM),
            WorkStyle::Simplex,
        );
        add(&mut t, 1, crop(5.0, 3.0));
        let job = t.impose();
        job.sheets[0]
            .front
            .marks
            .first()
            .map(segments)
            .unwrap_or_default()
    };
    assert_eq!(strokes(CornerSet::default()).len(), 8);
    // Top left and bottom right only: two strokes at each.
    let got = strokes(CornerSet {
        top_left: true,
        top_right: false,
        bottom_left: false,
        bottom_right: true,
    });
    let (o, l) = (3.0 * MM, 8.0 * MM);
    let p = Point::new;
    let want = [
        (p(100.0 - l, 200.0), p(100.0 - o, 200.0)),
        (p(100.0, 200.0 + o), p(100.0, 200.0 + l)),
        (p(200.0 + o, 100.0), p(200.0 + l, 100.0)),
        (p(200.0, 100.0 - l), p(200.0, 100.0 - o)),
    ];
    assert_eq!(got.len(), want.len(), "{got:?}");
    for w in want {
        assert!(
            got.iter().any(|g| same_segment(*g, w)),
            "{w:?} missing in {got:?}"
        );
    }
    assert!(
        strokes(CornerSet {
            top_left: false,
            top_right: false,
            bottom_left: false,
            bottom_right: false,
        })
        .is_empty()
    );
}

#[test]
fn back_only_slots_are_numbered() {
    let mut t = TestJob::new(2, (90.0, 50.0), 0.0).layout(
        grid(1, 2, (90.0, 50.0), 0.0, Quadrant::R0),
        (300.0, 200.0),
        WorkStyle::WorkAndBack,
    );
    if let Generator::StepRepeat { front, back, .. } = &mut t.last_layout().generator {
        *front = Pattern::Matrix {
            cells: vec![vec![Some(1), None]],
        };
        *back = BackPattern::Matrix {
            cells: vec![vec![Some(1), Some(2)]],
        };
    }
    add(
        &mut t,
        1,
        json!({
            "id": "test.number", "name": "Nummer",
            "kind": { "kind": "numbering", "start": 1, "end": 5, "digits": 3, "prefix": "Nr. ", "font": "Inter", "size": "8pt" },
            "anchor": { "kind": "slot", "at": { "kind": "point", "anchor": "top_right" }, "offset": { "x": "2mm", "y": "2mm" } },
            "repeat": { "kind": "per_slot" }
        }),
    );
    let job = t.impose();
    let numbers = |s: &Surface| {
        let mut v: Vec<String> = s.marks.iter().flat_map(texts).collect();
        v.sort();
        v
    };
    let sheet = &job.sheets[0];
    assert_eq!(numbers(&sheet.front), ["Nr. 001"]);
    // The second position has a page on the back alone; it still gets its own number.
    assert_eq!(
        numbers(sheet.back.as_ref().expect("back")),
        ["Nr. 001", "Nr. 002"],
        "{:?}",
        job.issues
    );
}

/// What the canvas relies on when a click hangs a mark on a box of the sheet: the kinds whose
/// definition needs a slot (crop, bleed, numbering), a fold line or the spine of a signature
/// (fold, collating) cannot be drawn there, and say so with an issue at the mark.
#[test]
fn kinds_that_need_another_anchor_say_so_under_a_box_anchor() {
    let mut t = TestJob::new(1, (90.0, 50.0), 0.0).layout(
        grid(1, 1, (90.0, 50.0), 0.0, Quadrant::R0),
        (200.0, 150.0),
        WorkStyle::Simplex,
    );
    let on_a_box = |kind: serde_json::Value| {
        json!({
            "id": "test.boxed", "name": "boxed",
            "kind": kind,
            "anchor": {
                "kind": "printable_area", "anchor": "center",
                "offset": { "x": "0mm", "y": "0mm" }
            },
            "repeat": { "kind": "per_side" }
        })
    };
    let kinds = [
        (
            "crop",
            json!({ "kind": "crop", "length": "5mm", "offset": "3mm", "width": "0.25pt" }),
        ),
        (
            "bleed",
            json!({ "kind": "bleed", "length": "2mm", "offset": "0mm", "width": "0.25pt" }),
        ),
        (
            "fold",
            json!({ "kind": "fold", "length": "4mm", "width": "0.25pt", "dash": "1mm" }),
        ),
        (
            "collating",
            json!({ "kind": "collating", "w": "3mm", "h": "6mm", "step": "6mm" }),
        ),
        (
            "numbering",
            json!({
                "kind": "numbering", "start": 1, "digits": 3, "font": "Inter", "size": "8pt"
            }),
        ),
        // The control: a kind that hangs on a box draws without a word.
        (
            "registration",
            json!({ "kind": "registration", "size": "5mm" }),
        ),
    ];
    let ids: Vec<(&str, MarkId)> = kinds
        .iter()
        .enumerate()
        .map(|(n, (name, kind))| (*name, add(&mut t, 20 + n as u128, on_a_box(kind.clone()))))
        .collect();
    let job = t.impose();
    for (name, mark) in ids {
        let said = job.issues.iter().any(|issue| {
            issue.code == IssueCode::InvalidValue
                && matches!(issue.location, IssueLoc::Mark { id, .. } if id == mark)
        });
        assert_eq!(said, name != "registration", "{name}: {:?}", job.issues);
    }
}
