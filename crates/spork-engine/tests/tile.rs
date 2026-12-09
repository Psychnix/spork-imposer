// SPDX-License-Identifier: GPL-3.0-or-later

//! Tiling (plan 5.10, spec `engine-geometrie` 7i): cells, overlap strips and the glue edge,
//! equal and smaller edge tiles, the turned grid, bleed, labels, alignment marks, the tile
//! variables and what cannot be tiled.

mod common;

use common::*;
use serde_json::json;
use spork_geom::{Edge, Length, Point, Quadrant, Rect, Rotation, Side, Size, Transform};
use spork_model::common::{Axis, Count};
use spork_model::imposed::{MarkGeom, MarkOrigin, PathSeg, Placement};
use spork_model::job::ScaleMode;
use spork_model::layout::{
    BackPattern, FillLastSheet, Generator, Pattern, SheetSizeSpec, SlotKey, SlotOverride,
    SlotRotation, Spacing, TileSize, WorkStyle,
};
use spork_model::marks::{MarkDef, MarkDefRef, MarkInstance};
use spork_model::{ImposedJob, IssueCode, MarkId};

/// Tiling settings.
struct Tiles {
    overlap_mm: f64,
    glue: Option<Edge>,
    order: Axis,
    size: TileSize,
    labels: bool,
    align: bool,
}

impl Default for Tiles {
    fn default() -> Self {
        Self {
            overlap_mm: 0.0,
            glue: None,
            order: Axis::Rows,
            size: TileSize::Equal,
            labels: false,
            align: true,
        }
    }
}

fn generator(t: &Tiles) -> Generator {
    Generator::Tiling {
        overlap: Length::mm(t.overlap_mm),
        glue_edge: t.glue,
        tile_order: t.order,
        tile_size: t.size,
        labels: t.labels,
        align_marks: t.align,
    }
}

/// `posters` posters of `size_mm` with `bleed_mm` of bleed, tiled on sheets of `sheet_mm`.
fn job(
    posters: usize,
    size_mm: (f64, f64),
    bleed_mm: f64,
    tiles: &Tiles,
    sheet_mm: (f64, f64),
) -> TestJob {
    TestJob::new(posters, size_mm, bleed_mm).layout(generator(tiles), sheet_mm, WorkStyle::Simplex)
}

/// The poster region (mm, y up, origin at the lower left of the trim) a rectangle of the sheet
/// shows.
fn region(p: &Placement, r: Rect, bleed_mm: f64) -> Rect {
    let back = p.ctm.inverse().expect("invertible").apply_rect(r);
    let b = bleed_mm * MM;
    Rect::new(
        (back.x0 - b) / MM,
        (back.y0 - b) / MM,
        (back.x1 - b) / MM,
        (back.y1 - b) / MM,
    )
}

fn close(a: Rect, b: Rect) -> bool {
    [(a.x0, b.x0), (a.y0, b.y0), (a.x1, b.x1), (a.y1, b.y1)]
        .iter()
        .all(|(x, y)| (x - y).abs() < 1e-6)
}

/// The only placement of each sheet.
fn placements(out: &ImposedJob) -> Vec<&Placement> {
    out.sheets
        .iter()
        .map(|s| {
            assert_eq!(s.front.placements.len(), 1);
            &s.front.placements[0]
        })
        .collect()
}

/// Every tile fits the printable area with its clip and the cut plans replay.
fn assert_sound(out: &ImposedJob) {
    for code in [
        IssueCode::SlotOutsideSheet,
        IssueCode::SlotOutsidePrintable,
        IssueCode::SheetTooSmall,
    ] {
        assert!(
            out.issues.iter().all(|i| i.code != code),
            "{code:?}: {:?}",
            out.issues
        );
    }
    for s in &out.sheets {
        let clip = s.front.placements[0].clip.bounds().unwrap();
        assert!(s.printable_rect.contains_rect(clip), "{clip:?}");
        assert_eq!(s.yield_per_sheet, 1);
    }
    assert_cut_plans(out);
}

#[test]
fn a_glue_edge_puts_the_strip_on_one_side() {
    // 800 × 500 on 450 × 320: two columns of 400 (the left one with a 10 mm glue strip on its
    // right), two rows of 250 (overlap on both inner edges, 10 mm each).
    let tiles = Tiles {
        overlap_mm: 10.0,
        glue: Some(Edge::Right),
        ..Tiles::default()
    };
    let out = job(1, (800.0, 500.0), 0.0, &tiles, (450.0, 320.0)).impose();
    assert_sound(&out);
    let want = [
        Rect::new(0.0, 240.0, 410.0, 500.0),
        Rect::new(400.0, 240.0, 800.0, 500.0),
        Rect::new(0.0, 0.0, 410.0, 260.0),
        Rect::new(400.0, 0.0, 800.0, 260.0),
    ];
    let got: Vec<Rect> = placements(&out)
        .iter()
        .map(|p| region(p, p.trim_rect, 0.0))
        .collect();
    assert_eq!(got.len(), 4);
    for (g, w) in got.iter().zip(want) {
        assert!(close(*g, w), "{g:?} vs {w:?}");
    }
    // Unscaled and upright.
    for p in placements(&out) {
        assert!(approx(p.ctm.a, 1.0) && approx(p.ctm.d, 1.0), "{:?}", p.ctm);
    }
}

#[test]
fn a_glue_edge_at_the_bottom_puts_the_strip_below() {
    // 500 × 800 on 320 × 450: two columns of 250 with 10 mm on both inner edges, two rows of
    // 400 where only the upper one carries the strip, on its lower edge.
    let tiles = Tiles {
        overlap_mm: 10.0,
        glue: Some(Edge::Bottom),
        ..Tiles::default()
    };
    let out = job(1, (500.0, 800.0), 0.0, &tiles, (320.0, 450.0)).impose();
    assert_sound(&out);
    let want = [
        Rect::new(0.0, 390.0, 260.0, 800.0),
        Rect::new(240.0, 390.0, 500.0, 800.0),
        Rect::new(0.0, 0.0, 260.0, 400.0),
        Rect::new(240.0, 0.0, 500.0, 400.0),
    ];
    let got: Vec<Rect> = placements(&out)
        .iter()
        .map(|p| region(p, p.trim_rect, 0.0))
        .collect();
    assert_eq!(got.len(), 4);
    for (g, w) in got.iter().zip(want) {
        assert!(close(*g, w), "{g:?} vs {w:?}");
    }
}

#[test]
fn without_a_glue_edge_both_neighbours_show_the_overlap() {
    let tiles = Tiles {
        overlap_mm: 10.0,
        ..Tiles::default()
    };
    let out = job(1, (800.0, 500.0), 0.0, &tiles, (450.0, 320.0)).impose();
    assert_sound(&out);
    let got: Vec<Rect> = placements(&out)
        .iter()
        .map(|p| region(p, p.trim_rect, 0.0))
        .collect();
    assert!(
        close(got[0], Rect::new(0.0, 240.0, 410.0, 500.0)),
        "{:?}",
        got[0]
    );
    assert!(
        close(got[1], Rect::new(390.0, 240.0, 800.0, 500.0)),
        "{:?}",
        got[1]
    );
}

#[test]
fn smaller_edges_fill_full_tiles_first() {
    let tiles = Tiles {
        size: TileSize::SmallerEdges,
        ..Tiles::default()
    };
    let out = job(1, (1000.0, 300.0), 0.0, &tiles, (450.0, 320.0)).impose();
    assert_sound(&out);
    let widths: Vec<f64> = placements(&out)
        .iter()
        .map(|p| (p.trim_rect.width() / MM * 1e6).round() / 1e6)
        .collect();
    assert_eq!(widths, [450.0, 450.0, 100.0]);
    let equal = job(1, (1000.0, 300.0), 0.0, &Tiles::default(), (450.0, 320.0)).impose();
    for p in placements(&equal) {
        assert!(approx(p.trim_rect.width(), 1000.0 / 3.0 * MM));
    }
}

#[test]
fn the_turned_grid_wins_with_fewer_tiles() {
    // A1 landscape on A3 landscape with 3 mm bleed and 10 mm overlap: upright 3 × 3 tiles,
    // turned 4 columns × 2 rows of the poster.
    let tiles = Tiles {
        overlap_mm: 10.0,
        ..Tiles::default()
    };
    let out = job(1, (841.0, 594.0), 3.0, &tiles, (420.0, 297.0)).impose();
    assert_sound(&out);
    assert_eq!(out.sheets.len(), 8);
    for p in placements(&out) {
        // Head to the right: x of the page runs down the sheet.
        assert!(approx(p.ctm.a, 0.0) && approx(p.ctm.b, -1.0), "{:?}", p.ctm);
    }
    // The cells tile the poster: each trim minus its strips, summed, is the poster.
    let area: f64 = placements(&out)
        .iter()
        .map(|p| {
            let r = region(p, p.trim_rect, 3.0);
            let strip = |inner: bool| if inner { 10.0 } else { 0.0 };
            let w = r.width() - strip(r.x0 > 1e-6) - strip(r.x1 < 841.0 - 1e-6);
            let h = r.height() - strip(r.y0 > 1e-6) - strip(r.y1 < 594.0 - 1e-6);
            w * h
        })
        .sum();
    assert!((area - 841.0 * 594.0).abs() < 1e-3, "{area}");

    // A square poster on a square sheet needs four tiles either way: upright wins the tie.
    let out = job(1, (800.0, 800.0), 0.0, &tiles, (450.0, 450.0)).impose();
    assert_sound(&out);
    assert_eq!(out.sheets.len(), 4);
    for p in placements(&out) {
        assert!(approx(p.ctm.a, 1.0) && approx(p.ctm.b, 0.0), "{:?}", p.ctm);
    }
}

#[test]
fn outer_edges_take_the_page_bleed_inner_cuts_the_largest() {
    let tiles = Tiles {
        overlap_mm: 10.0,
        glue: Some(Edge::Right),
        ..Tiles::default()
    };
    let out = job(1, (800.0, 500.0), 3.0, &tiles, (450.0, 320.0)).impose();
    assert_sound(&out);
    // The top left tile: poster edges left and top, inner cuts right and bottom; every edge
    // 3 mm here, so the clip is the trim grown by 3 mm.
    let p = placements(&out)[0];
    let clip = p.clip.bounds().unwrap();
    let t = p.trim_rect;
    let b = 3.0 * MM;
    assert!(close(
        Rect::new(clip.x0 / MM, clip.y0 / MM, clip.x1 / MM, clip.y1 / MM),
        Rect::new(
            (t.x0 - b) / MM,
            (t.y0 - b) / MM,
            (t.x1 + b) / MM,
            (t.y1 + b) / MM
        )
    ));
    // The clip shows poster content, also across inner cuts.
    let shown = region(p, clip, 3.0);
    assert!(
        close(shown, Rect::new(-3.0, 237.0, 413.0, 503.0)),
        "{shown:?}"
    );
}

#[test]
fn labels_and_alignment_marks() {
    let tiles = Tiles {
        overlap_mm: 10.0,
        glue: Some(Edge::Right),
        labels: true,
        ..Tiles::default()
    };
    let out = job(1, (800.0, 500.0), 0.0, &tiles, (450.0, 320.0)).impose();
    assert_sound(&out);
    let labels: Vec<String> = out
        .sheets
        .iter()
        .flat_map(|s| &s.front.marks)
        .filter_map(|m| match &m.geom {
            MarkGeom::Text { runs, .. } => Some(runs[0].text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(labels, ["A1", "A2", "B1", "B2"]);
    let first = &out.sheets[0];
    let p = &first.front.placements[0];
    for m in &first.front.marks {
        assert_eq!(
            m.origin,
            MarkOrigin::Tiling {
                layout: layout_id(0)
            }
        );
        assert!(m.above_content);
        match &m.geom {
            MarkGeom::Text { ctm, size, .. } => {
                // Left on the tile, the baseline 3.5 mm below it, inside the paper.
                assert!(approx(ctm.e, p.trim_rect.x0));
                assert!(approx(ctm.f, p.trim_rect.y0 - 3.5 * MM));
                assert!(ctm.f - 2.0 > first.printable_rect.y0);
                assert!(approx(*size, 8.0));
            }
            MarkGeom::Path { path, stroke, .. } => {
                assert!(approx(stroke.as_ref().unwrap().width, 0.25));
                // A1 has strips on the right (glue) and the bottom: three ticks each, from
                // the cell edge 5 mm into the strip.
                let t = p.trim_rect;
                let cell_right = t.x1 - 10.0 * MM;
                let cell_bottom = t.y0 + 10.0 * MM;
                let mut ticks = Vec::new();
                let mut from = None;
                for seg in &path.0 {
                    match *seg {
                        PathSeg::MoveTo { to } => from = Some(to),
                        PathSeg::LineTo { to } => ticks.push((from.unwrap(), to)),
                        _ => panic!("{seg:?}"),
                    }
                }
                assert_eq!(ticks.len(), 6, "{ticks:?}");
                for (a, b) in &ticks {
                    let on_right = approx(a.x, cell_right) && approx(b.x, cell_right + 5.0 * MM);
                    let on_bottom = approx(a.y, cell_bottom) && approx(b.y, cell_bottom - 5.0 * MM);
                    assert!(on_right || on_bottom, "{a:?} {b:?}");
                }
            }
            other => panic!("{other:?}"),
        }
    }
    // Columns first.
    let cols = Tiles {
        order: Axis::Cols,
        labels: true,
        ..tiles
    };
    let out = job(1, (800.0, 500.0), 0.0, &cols, (450.0, 320.0)).impose();
    let labels: Vec<String> = out
        .sheets
        .iter()
        .flat_map(|s| &s.front.marks)
        .filter_map(|m| match &m.geom {
            MarkGeom::Text { runs, .. } => Some(runs[0].text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(labels, ["A1", "B1", "A2", "B2"]);
}

#[test]
fn several_posters_number_their_labels() {
    let tiles = Tiles {
        labels: true,
        align: false,
        ..Tiles::default()
    };
    let out = job(2, (800.0, 300.0), 0.0, &tiles, (450.0, 320.0)).impose();
    assert_sound(&out);
    let labels: Vec<String> = out
        .sheets
        .iter()
        .flat_map(|s| &s.front.marks)
        .filter_map(|m| match &m.geom {
            MarkGeom::Text { runs, .. } => Some(runs[0].text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(labels, ["1 · A1", "1 · A2", "2 · A1", "2 · A2"]);
    assert_eq!(pages_of(&out.sheets[2].front.placements), [2]);
}

#[test]
fn without_overlap_or_when_turned_off_there_are_no_alignment_marks() {
    let out = job(1, (800.0, 500.0), 0.0, &Tiles::default(), (450.0, 320.0)).impose();
    assert!(out.sheets.iter().all(|s| s.front.marks.is_empty()));
    let off = Tiles {
        overlap_mm: 10.0,
        align: false,
        ..Tiles::default()
    };
    let out = job(1, (800.0, 500.0), 0.0, &off, (450.0, 320.0)).impose();
    assert!(out.sheets.iter().all(|s| s.front.marks.is_empty()));
}

#[test]
fn a_percent_scale_enlarges_the_poster() {
    // A4 at 400 % is 840 × 1188 mm.
    let mut t = job(1, (210.0, 297.0), 0.0, &Tiles::default(), (450.0, 320.0));
    t.job.pages[0].adjust.scale = ScaleMode::Percent { x: 400.0, y: 400.0 };
    let out = t.impose();
    assert_sound(&out);
    let p = placements(&out);
    let poster: f64 = p
        .iter()
        .map(|p| p.trim_rect.width() * p.trim_rect.height())
        .sum();
    assert!((poster - 840.0 * 1188.0 * MM * MM).abs() < 1e-3);
    // The page itself is scaled four times.
    let scale = (p[0].ctm.a.powi(2) + p[0].ctm.b.powi(2)).sqrt();
    assert!(approx(scale, 4.0), "{:?}", p[0].ctm);
}

#[test]
fn a_freely_turned_tile_turns_its_content_with_its_trim() {
    // The grid turns this poster a quarter; an override replaces that turn.
    let turned_to = |rotation| {
        let mut t = job(1, (600.0, 400.0), 3.0, &Tiles::default(), (450.0, 320.0));
        t.last_layout().overrides.push(SlotOverride {
            slot: SlotKey {
                side: Side::Front,
                index: 0,
            },
            offset: Point::new(Length::ZERO, Length::ZERO),
            rotation: Some(rotation),
            hidden: false,
        });
        t.impose()
    };
    let upright = turned_to(Rotation::Quadrant(Quadrant::R0));
    let turned = turned_to(Rotation::Free(30.0));
    let (a, b) = (placements(&upright)[0], placements(&turned)[0]);
    // Upright in the slot, then turned about the centre of the trim: content, clip and trim
    // turn together, as the crop marks and the footprint do.
    let c = a.trim_rect.center();
    let about = Transform::translate(-c.x, -c.y)
        .then(Transform::rotate_cw(30.0))
        .then(Transform::translate(c.x, c.y));
    for q in [
        Point::new(0.0, 0.0),
        Point::new(100.0, 50.0),
        Point::new(-20.0, 300.0),
    ] {
        let (x, y) = (b.ctm.apply(q), about.apply(a.ctm.apply(q)));
        assert!(
            (x.x - y.x).abs() < 1e-6 && (x.y - y.y).abs() < 1e-6,
            "{x:?} {y:?}"
        );
    }
    assert!(close(b.trim_rect, about.apply_rect(a.trim_rect)));
    let clip = |p: &Placement| p.clip.bounds().expect("clip");
    assert!(close(clip(b), about.apply_rect(clip(a))));
    assert!(!close(b.trim_rect, a.trim_rect));
}

#[test]
fn the_marks_of_a_freely_turned_tile_turn_with_it() {
    let tiles = Tiles {
        overlap_mm: 10.0,
        labels: true,
        ..Tiles::default()
    };
    let turned_to = |rotation| {
        let mut t = job(1, (600.0, 400.0), 3.0, &tiles, (450.0, 320.0));
        t.last_layout().overrides.push(SlotOverride {
            slot: SlotKey {
                side: Side::Front,
                index: 0,
            },
            offset: Point::new(Length::ZERO, Length::ZERO),
            rotation: Some(rotation),
            hidden: false,
        });
        t.impose()
    };
    let upright = turned_to(Rotation::Quadrant(Quadrant::R0));
    let turned = turned_to(Rotation::Free(30.0));
    let c = placements(&upright)[0].trim_rect.center();
    let about = Transform::translate(-c.x, -c.y)
        .then(Transform::rotate_cw(30.0))
        .then(Transform::translate(c.x, c.y));
    let tiling = |out: &ImposedJob| {
        out.sheets[0]
            .front
            .marks
            .iter()
            .filter(|m| matches!(m.origin, MarkOrigin::Tiling { .. }))
            .map(|m| m.geom.clone())
            .collect::<Vec<_>>()
    };
    let (a, b) = (tiling(&upright), tiling(&turned));
    assert_eq!(a.len(), 2, "alignment marks and label: {a:?}");
    assert_eq!(b.len(), 2);
    let near = |p: Point, q: Point| (p.x - q.x).abs() < 1e-6 && (p.y - q.y).abs() < 1e-6;
    let points = |segs: &[PathSeg]| -> Vec<Point> {
        segs.iter()
            .map(|s| match *s {
                PathSeg::MoveTo { to } | PathSeg::LineTo { to } => to,
                ref other => panic!("{other:?}"),
            })
            .collect()
    };
    match (&a[0], &b[0]) {
        (MarkGeom::Path { path: pa, .. }, MarkGeom::Path { path: pb, .. }) => {
            let (pa, pb) = (points(&pa.0), points(&pb.0));
            assert!(!pa.is_empty());
            assert_eq!(pa.len(), pb.len());
            for (p, q) in pa.iter().zip(&pb) {
                assert!(near(about.apply(*p), *q), "{p:?} {q:?}");
            }
        }
        other => panic!("{other:?}"),
    }
    match (&a[1], &b[1]) {
        (MarkGeom::Text { ctm: ca, .. }, MarkGeom::Text { ctm: cb, .. }) => {
            for q in [Point::new(0.0, 0.0), Point::new(50.0, 10.0)] {
                assert!(near(ca.then(about).apply(q), cb.apply(q)), "{ca:?} {cb:?}");
            }
        }
        other => panic!("{other:?}"),
    }
}

/// A text mark of `template` at the lower left of the printable area.
fn mark(template: &str) -> MarkInstance {
    let def: MarkDef = serde_json::from_value(json!({
        "id": "test.tile", "name": "Kachel",
        "kind": { "kind": "text", "template": template, "font": "Inter", "size": "8pt" },
        "anchor": { "kind": "printable_area", "anchor": "bottom_left" },
        "repeat": { "kind": "per_side" }
    }))
    .unwrap();
    MarkInstance {
        id: MarkId(id(500)),
        def: MarkDefRef::Inline { def: Box::new(def) },
        enabled: true,
        overrides: serde_json::Map::new(),
        piece: 1,
    }
}

/// The text of the first mark of each sheet.
fn first_texts(out: &ImposedJob) -> Vec<String> {
    out.sheets
        .iter()
        .map(|s| match &s.front.marks[0].geom {
            MarkGeom::Text { runs, .. } => runs[0].text.clone(),
            other => panic!("{other:?}"),
        })
        .collect()
}

const TEMPLATE: &str = "[{tile.label}] {tile.row}/{tile.col} {tile.index}/{tile.count}";

#[test]
fn tile_variables_reach_mark_texts() {
    let mut t = job(1, (800.0, 500.0), 0.0, &Tiles::default(), (450.0, 320.0));
    t.last_layout().marks.push(mark(TEMPLATE));
    assert_eq!(
        first_texts(&t.impose()),
        [
            "[A1] 1/1 1/4",
            "[A2] 1/2 2/4",
            "[B1] 2/1 3/4",
            "[B2] 2/2 4/4"
        ]
    );
    // Other layouts see empty tile variables.
    let mut t = TestJob::new(1, (100.0, 100.0), 0.0).layout(
        Generator::StepRepeat {
            rows: Count::Fixed(1),
            cols: Count::Fixed(1),
            slot_size: Size::new(Length::mm(100.0), Length::mm(100.0)),
            rotation: SlotRotation::Fixed {
                rotation: Quadrant::R0,
            },
            spacing: Spacing::Gutters {
                h: Length::ZERO,
                v: Length::ZERO,
            },
            row_heights: None,
            col_widths: None,
            front: Pattern::SamePage,
            back: BackPattern::None,
            fill_last_sheet: FillLastSheet::Blank,
        },
        (450.0, 320.0),
        WorkStyle::Simplex,
    );
    t.last_layout().marks.push(mark(TEMPLATE));
    assert_eq!(first_texts(&t.impose()), ["[] 0/0 0/0"]);
}

#[test]
fn what_cannot_be_tiled_is_reported() {
    // The overlap leaves no room for a cell.
    let tiles = Tiles {
        overlap_mm: 200.0,
        ..Tiles::default()
    };
    let out = job(1, (800.0, 500.0), 0.0, &tiles, (450.0, 320.0)).impose();
    assert!(out.sheets.is_empty());
    assert!(
        out.issues
            .iter()
            .any(|i| i.code == IssueCode::SheetTooSmall)
    );
    // No fixed sheet.
    let mut t = job(1, (800.0, 500.0), 0.0, &Tiles::default(), (450.0, 320.0));
    t.last_layout().sheet.sheet_size = SheetSizeSpec::FromLayout {
        margins: spork_geom::Insets::uniform(Length::ZERO),
    };
    let out = t.impose();
    assert!(out.sheets.is_empty());
    assert!(
        out.issues
            .iter()
            .any(|i| i.code == IssueCode::InvalidValue && i.args["field"] == "sheet.size")
    );
}
