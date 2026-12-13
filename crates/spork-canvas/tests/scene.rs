// SPDX-License-Identifier: GPL-3.0-or-later

//! Acceptance tests 4–6 of spec `canvas` 11: hit test, gutters, snapping.

mod support;

use spork_canvas::Scene;
use spork_canvas::gutter::{Grab, gutter_target};
use std::collections::BTreeSet;

use spork_canvas::hit::{Handle, HitOptions, ItemId, ROTATE_LIFT_PX, hit, touched_slots};
use spork_canvas::scene::{EdgeRole, GuideView, MarkView};
use spork_canvas::snap::{
    Feature, SnapSettings, Target, TargetKind, Targets, gaps, snap_point, snap_rect, targets,
};
use spork_geom::{Edge, Length, Point, Rect, Side, Unit};
use spork_model::imposed::{MarkGeom, MarkOrigin, Path, PlacedMark, Stroke};
use spork_model::job::Binding;
use spork_model::layout::{GuideOrientation, SlotKey};
use spork_model::marks::MarkColor;
use spork_session::Command;
use support::common::MM;
use support::{first_sheet, front_scene, grid_2x2, sig_16};

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn key(index: u32) -> SlotKey {
    SlotKey {
        side: Side::Front,
        index,
    }
}

fn natural() -> f64 {
    96.0 / 72.0
}

// --- 4. Hit test -----------------------------------------------------------------------------

#[test]
fn ranks_mark_over_guide_over_gutter_over_slot_over_paper() {
    let mut scene = front_scene(&grid_2x2());
    let opts = HitOptions::at_zoom(natural());
    let slot = scene.slots[0].clone();
    let c = slot.trim.center();
    assert_eq!(hit(&scene, c, &opts), Some(ItemId::Slot(slot.key)));
    // Bleed outside the trim still hits the slot.
    let outside = Point::new(slot.trim.x0 - 1.0, c.y);
    let left_column = scene.slots.iter().all(|s| s.trim.x0 >= slot.trim.x0 - 1e-6);
    assert!(left_column);
    assert_eq!(hit(&scene, outside, &opts), Some(ItemId::Slot(slot.key)));
    // Paper outside all slots.
    let corner = Point::new(scene.paper.x0 + 2.0, scene.paper.y0 + 2.0);
    assert_eq!(hit(&scene, corner, &opts), Some(ItemId::Sheet));
    assert_eq!(hit(&scene, Point::new(-50.0, -50.0), &opts), None);
    // The gutter between the columns lies over the bleed of both.
    let g = scene
        .gutters
        .iter()
        .position(|g| g.orientation == GuideOrientation::Vertical)
        .expect("vertical gutter");
    let in_gutter = Point::new(scene.gutters[g].rect.center().x, c.y);
    assert_eq!(hit(&scene, in_gutter, &opts), Some(ItemId::Gutter(g)));
    // A guide through the slot wins over the slot.
    scene.guides.push(GuideView {
        index: 0,
        orientation: GuideOrientation::Vertical,
        at: c.x,
    });
    assert_eq!(hit(&scene, c, &opts), Some(ItemId::Guide(0)));
    // A locked guide is not hit.
    let locked = HitOptions {
        locked_guides: vec![0],
        ..opts.clone()
    };
    assert_eq!(hit(&scene, c, &locked), Some(ItemId::Slot(slot.key)));
    // A mark over the guide wins.
    scene.marks.push(MarkView {
        index: 3,
        origin: MarkOrigin::RegistrationTest,
        bounds: Rect::new(c.x - 5.0, c.y - 5.0, c.x + 5.0, c.y + 5.0),
        parts: Vec::new(),
    });
    assert_eq!(hit(&scene, c, &opts), Some(ItemId::Mark(3)));
}

/// A locked slot or mark (spec `ui/panels-core` 6.4) is not hit: the press goes to what lies
/// under it, and a locked slot shows no grips.
#[test]
fn a_locked_slot_or_mark_is_not_hit_and_leaves_what_lies_under_it() {
    let mut scene = front_scene(&grid_2x2());
    let slot = scene.slots[0].clone();
    let other = scene.slots[1].clone();
    let c = slot.trim.center();
    let mut opts = HitOptions::at_zoom(natural());
    assert_eq!(hit(&scene, c, &opts), Some(ItemId::Slot(slot.key)));
    // A locked slot lets the press through to the paper, trim and bleed; the others stay.
    opts.locked.insert(ItemId::Slot(slot.key));
    assert_eq!(hit(&scene, c, &opts), Some(ItemId::Sheet));
    let in_bleed = Point::new(slot.trim.x0 - 1.0, c.y);
    assert_ne!(hit(&scene, in_bleed, &opts), Some(ItemId::Slot(slot.key)));
    assert_eq!(
        hit(&scene, other.trim.center(), &opts),
        Some(ItemId::Slot(other.key))
    );
    // A locked slot shows no grips; an unlocked one does.
    let corner = Handle::ALL[0].position(slot.trim, ROTATE_LIFT_PX * opts.px);
    opts.handles = vec![slot.key];
    assert!(!matches!(
        hit(&scene, corner, &opts),
        Some(ItemId::Handle(..))
    ));
    opts.locked.clear();
    assert!(matches!(
        hit(&scene, corner, &opts),
        Some(ItemId::Handle(key, _)) if key == slot.key
    ));
    // A locked mark leaves the slot under it to the press.
    scene.marks.push(MarkView {
        index: 3,
        origin: MarkOrigin::RegistrationTest,
        bounds: Rect::new(c.x - 5.0, c.y - 5.0, c.x + 5.0, c.y + 5.0),
        parts: Vec::new(),
    });
    let mut opts = HitOptions::at_zoom(natural());
    assert_eq!(hit(&scene, c, &opts), Some(ItemId::Mark(3)));
    opts.locked.insert(ItemId::Mark(3));
    assert_eq!(hit(&scene, c, &opts), Some(ItemId::Slot(slot.key)));
}

/// A mark whose drawing is several separate pieces (the crop marks of a whole block are one
/// mark) is hit at its pieces, not in the empty space its bounding box holds.
#[test]
fn a_mark_of_separate_pieces_is_hit_only_at_the_pieces() {
    let t = grid_2x2();
    let mut sheet = first_sheet(&t);
    let paper = sheet.paper_rect;
    let near = Point::new(paper.x0 + 20.0, paper.y0 + 20.0);
    let far = Point::new(paper.x1 - 20.0, paper.y1 - 20.0);
    let mut path = Path::line(near, Point::new(near.x + 10.0, near.y));
    path.0
        .extend(Path::line(far, Point::new(far.x - 10.0, far.y)).0);
    let mark = PlacedMark {
        origin: MarkOrigin::RegistrationTest,
        layer: None,
        overprint: false,
        above_content: false,
        knockout: None,
        clip: None,
        geom: MarkGeom::Path {
            path,
            stroke: Some(Stroke {
                width: 1.0,
                dash: Vec::new(),
            }),
            fill: false,
            color: MarkColor::Registration { tint: 1.0 },
        },
        variable: false,
        crop: true,
        // The engine gives the box around all pieces.
        bounds: Some(Rect::new(near.x, near.y, far.x, far.y)),
    };
    sheet.front.marks.push(mark);
    let scene = Scene::build(&sheet, Side::Front, &t.job.layouts[0].guides).expect("front");
    let opts = HitOptions::at_zoom(1.0);
    let slot = scene.slots[0].clone();
    let middle = slot.trim.center();
    assert_eq!(
        hit(&scene, middle, &opts),
        Some(ItemId::Slot(slot.key)),
        "the empty middle of the box belongs to the slot"
    );
    let on_piece = Point::new(near.x + 5.0, near.y);
    assert_eq!(hit(&scene, on_piece, &opts), Some(ItemId::Mark(0)));
    let on_far_piece = Point::new(far.x - 5.0, far.y);
    assert_eq!(hit(&scene, on_far_piece, &opts), Some(ItemId::Mark(0)));
}

#[test]
fn marks_and_guides_that_are_not_drawn_cannot_be_hit() {
    let mut scene = front_scene(&grid_2x2());
    let slot = scene.slots[0].clone();
    let c = slot.trim.center();
    scene.guides.push(GuideView {
        index: 0,
        orientation: GuideOrientation::Vertical,
        at: c.x,
    });
    scene.marks.push(MarkView {
        index: 3,
        origin: MarkOrigin::RegistrationTest,
        bounds: Rect::new(c.x - 5.0, c.y - 5.0, c.x + 5.0, c.y + 5.0),
        parts: Vec::new(),
    });
    let shown = HitOptions::at_zoom(natural());
    assert_eq!(hit(&scene, c, &shown), Some(ItemId::Mark(3)));
    // Without the marks the guide is next; without both the slot under them is hit.
    let no_marks = HitOptions {
        marks: false,
        ..shown.clone()
    };
    assert_eq!(hit(&scene, c, &no_marks), Some(ItemId::Guide(0)));
    let neither = HitOptions {
        guides: false,
        ..no_marks
    };
    assert_eq!(hit(&scene, c, &neither), Some(ItemId::Slot(slot.key)));
}

#[test]
fn tolerance_is_in_screen_pixels() {
    let mut scene = front_scene(&grid_2x2());
    let c = scene.slots[0].trim.center();
    scene.guides.push(GuideView {
        index: 0,
        orientation: GuideOrientation::Horizontal,
        at: c.y,
    });
    let p = Point::new(c.x, c.y + 5.0);
    // 4 px are 12 pt at 25 % and 0.75 pt at 400 %.
    assert_eq!(
        hit(&scene, p, &HitOptions::at_zoom(0.25 * natural())),
        Some(ItemId::Guide(0))
    );
    assert_eq!(
        hit(&scene, p, &HitOptions::at_zoom(4.0 * natural())),
        Some(ItemId::Slot(scene.slots[0].key))
    );
}

#[test]
fn block_frame_is_hit_only_when_movable() {
    let scene = front_scene(&grid_2x2());
    let form = scene.form.expect("form rect");
    let p = Point::new(form.x0 + 1.0, scene.slots[0].trim.center().y);
    let mut opts = HitOptions::at_zoom(natural());
    assert_ne!(hit(&scene, p, &opts), Some(ItemId::Block));
    opts.block_movable = true;
    assert_eq!(hit(&scene, p, &opts), Some(ItemId::Block));
}

#[test]
fn rubber_band_selects_touched_slots() {
    let scene = front_scene(&grid_2x2());
    let a = scene.slots[0].trim;
    let band = Rect::new(a.x0 + 1.0, a.y0 + 1.0, a.x0 + 2.0, a.y0 + 2.0);
    assert_eq!(
        touched_slots(&scene, band, &BTreeSet::new()),
        vec![scene.slots[0].key]
    );
    assert_eq!(
        touched_slots(&scene, scene.paper, &BTreeSet::new()).len(),
        4
    );
    // A locked slot is not touched by the band, as it is not hit.
    let locked = BTreeSet::from([ItemId::Slot(scene.slots[0].key)]);
    assert_eq!(touched_slots(&scene, scene.paper, &locked).len(), 3);
    assert!(touched_slots(&scene, band, &locked).is_empty());
}

// --- 5. Gutters ------------------------------------------------------------------------------

#[test]
fn grid_has_one_gutter_each_way_with_spacing_targets() {
    let t = grid_2x2();
    let scene = front_scene(&t);
    assert_eq!(scene.gutters.len(), 2, "{:?}", scene.gutters);
    let layout = &t.job.layouts[0];
    for g in &scene.gutters {
        assert_eq!(g.low.len(), 2);
        assert_eq!(g.high.len(), 2);
        let target = gutter_target(layout, Binding::None, g, &scene.slots).expect("draggable");
        let p = &target.params(Grab::High, false)[0];
        match g.orientation {
            GuideOrientation::Vertical => {
                assert_eq!(p.pointer, "/generator/spacing/h");
                assert!(close(g.width(), 6.0 * MM));
            }
            GuideOrientation::Horizontal => {
                assert_eq!(p.pointer, "/generator/spacing/v");
                assert!(close(g.width(), 8.0 * MM));
            }
        }
        assert!(close(p.factor, 1.0));
    }
}

#[test]
fn gutter_commands_are_absolute_and_never_negative() {
    let t = grid_2x2();
    let scene = front_scene(&t);
    let g = scene
        .gutters
        .iter()
        .find(|g| g.orientation == GuideOrientation::Vertical)
        .expect("vertical");
    let target = gutter_target(&t.job.layouts[0], Binding::None, g, &scene.slots).expect("t");
    let value = |delta: f64| {
        let commands = target.commands(Grab::High, false, delta, Unit::Mm, |v| v);
        let [Command::SetProperty { value, .. }] = commands.as_slice() else {
            panic!("{commands:?}");
        };
        serde_json::from_value::<Length>(value.clone()).expect("length")
    };
    assert!(close(value(4.0 * MM).to_pt(), 10.0 * MM));
    assert!(close(value(-100.0 * MM).to_pt(), 0.0));
}

/// The commands for an absolute width, as `(pointer, value in points)`.
fn width_fields(target: &spork_canvas::GutterTarget, width: f64) -> Vec<(String, f64)> {
    target
        .commands_for_width(width, Unit::Mm)
        .into_iter()
        .map(|c| {
            let Command::SetProperty { path, value } = c else {
                panic!("{c:?}");
            };
            let length = serde_json::from_value::<Length>(value).expect("length");
            (path.pointer, length.to_pt())
        })
        .collect()
}

#[test]
fn an_absolute_width_writes_the_fields_of_every_gutter_row() {
    // Every row of the table in spec 6.3 that the two fixtures contain: a gutter that already
    // has the width leaves its fields as they are, and a wider one raises each field by its
    // factor times the change; no field goes below zero; nothing is rounded.
    for t in [grid_2x2(), sig_16()] {
        let scene = front_scene(&t);
        let layout = &t.job.layouts[0];
        let mut rows = BTreeSet::new();
        for g in &scene.gutters {
            let Some(target) = gutter_target(layout, Binding::None, g, &scene.slots) else {
                continue;
            };
            assert!(close(target.width, g.width()));
            let same = width_fields(&target, g.width());
            let split = target.params(Grab::Low, true);
            assert_eq!(same.len(), split.len());
            for ((pointer, pt), param) in same.iter().zip(split) {
                assert_eq!(pointer, &param.pointer);
                assert!(close(*pt, param.start.to_pt()), "{pointer}: {pt}");
                rows.insert(pointer.clone());
            }
            let wider = width_fields(&target, g.width() + 2.0 * MM);
            for ((pointer, pt), param) in wider.iter().zip(split) {
                assert!(
                    close(*pt, param.start.to_pt() + param.factor * 2.0 * MM),
                    "{pointer}"
                );
            }
            // The fields never go below zero.
            for (pointer, pt) in width_fields(&target, 0.0 - 1000.0 * MM) {
                assert!(close(pt, 0.0), "{pointer}: {pt}");
            }
        }
        assert!(!rows.is_empty());
        if t.job.layouts[0].name == "Layout 0" && rows.contains("/generator/spacing/h") {
            // The grid: 6 mm between the columns becomes 4 mm.
            let g = scene
                .gutters
                .iter()
                .find(|g| g.orientation == GuideOrientation::Vertical)
                .expect("vertical");
            let target = gutter_target(layout, Binding::None, g, &scene.slots).expect("target");
            let fields = width_fields(&target, 4.0 * MM);
            assert_eq!(fields.len(), 1);
            assert_eq!(fields[0].0, "/generator/spacing/h");
            assert!(close(fields[0].1, 4.0 * MM));
        }
        if rows.contains("/generator/cell/spine") {
            for pointer in [
                "/generator/cell/spine",
                "/generator/cell/trim_face",
                "/generator/cell/cut_gutter_h",
            ] {
                assert!(rows.contains(pointer), "{rows:?}");
            }
        }
    }
}

#[test]
fn an_absolute_width_moves_both_sides_by_half_each_when_their_roles_differ() {
    let t = sig_16();
    let scene = front_scene(&t);
    let layout = &t.job.layouts[0];
    // A folded gutter between a head (3 mm) and a foot (4 mm), 7 mm wide.
    let mut g = scene
        .gutters
        .iter()
        .find(|g| g.folded && g.low_role == Some(EdgeRole::Head))
        .expect("head gutter")
        .clone();
    g.high_role = Some(EdgeRole::Foot);
    g.rect.y1 = g.rect.y0 + 7.0 * MM;
    let target = gutter_target(layout, Binding::None, &g, &scene.slots).expect("draggable");
    // 9 mm: 1 mm more on each side.
    let fields = width_fields(&target, 9.0 * MM);
    assert_eq!(
        fields.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(),
        ["/generator/cell/trim_head", "/generator/cell/trim_foot"]
    );
    assert!(close(fields[0].1, 4.0 * MM), "{fields:?}");
    assert!(close(fields[1].1, 5.0 * MM), "{fields:?}");
}

#[test]
fn signature_gutters_know_spine_head_face_and_cut() {
    let t = sig_16();
    let scene = front_scene(&t);
    let layout = &t.job.layouts[0];
    let mut found = Vec::new();
    for g in &scene.gutters {
        let Some(target) = gutter_target(layout, Binding::None, g, &scene.slots) else {
            continue;
        };
        let p = &target.params(Grab::Low, false)[0];
        found.push((
            p.pointer.clone(),
            p.factor,
            g.folded,
            g.low_role,
            g.high_role,
        ));
    }
    let has = |pointer: &str, factor: f64| {
        found
            .iter()
            .any(|(p, f, ..)| p == pointer && close(*f, factor))
    };
    assert!(has("/generator/cell/spine", 1.0), "{found:?}");
    assert!(has("/generator/cell/trim_face", 0.5), "{found:?}");
    assert!(
        has("/generator/cell/trim_head", 0.5) || has("/generator/cell/trim_foot", 0.5),
        "{found:?}"
    );
    assert!(has("/generator/cell/cut_gutter_h", 1.0), "{found:?}");
    // Every folded gutter has roles on both sides.
    assert!(
        found
            .iter()
            .filter(|f| f.2)
            .all(|f| f.3.is_some() && f.4.is_some())
    );
    // The spine gutter is the spine width (no milling).
    let spine = scene
        .gutters
        .iter()
        .find(|g| g.low_role == Some(EdgeRole::Spine) && g.high_role == Some(EdgeRole::Spine))
        .expect("spine gutter");
    assert!(close(spine.width(), 2.0 * MM));
}

#[test]
fn mixed_roles_change_the_grabbed_side_or_both_with_alt() {
    let t = sig_16();
    let scene = front_scene(&t);
    let layout = &t.job.layouts[0];
    // A folded gutter between a head (3 mm) and a foot (4 mm).
    let mut g = scene
        .gutters
        .iter()
        .find(|g| g.folded && g.low_role == Some(EdgeRole::Head))
        .expect("head gutter")
        .clone();
    g.high_role = Some(EdgeRole::Foot);
    g.rect.y1 = g.rect.y0 + 7.0 * MM;
    let target = gutter_target(layout, Binding::None, &g, &scene.slots).expect("draggable");
    let low = target.params(Grab::Low, false);
    let high = target.params(Grab::High, false);
    let both = target.params(Grab::Low, true);
    assert_eq!(low.len(), 1);
    assert_eq!(low[0].pointer, "/generator/cell/trim_head");
    assert!(close(low[0].factor, 1.0));
    assert_eq!(high[0].pointer, "/generator/cell/trim_foot");
    assert_eq!(both.len(), 2);
    assert!(both.iter().all(|p| close(p.factor, 0.5)));
}

#[test]
fn a_gutter_wider_than_its_fields_is_not_draggable() {
    let t = grid_2x2();
    let mut scene = front_scene(&t);
    let i = scene
        .gutters
        .iter()
        .position(|g| g.orientation == GuideOrientation::Vertical)
        .expect("vertical");
    scene.gutters[i].rect.x1 += 5.0;
    assert!(
        gutter_target(
            &t.job.layouts[0],
            Binding::None,
            &scene.gutters[i],
            &scene.slots
        )
        .is_none()
    );
    // Free montage, tiling and ganging have no draggable gutters either.
    let mut manual = t.job.layouts[0].clone();
    manual.generator = spork_model::layout::Generator::Manual { slots: Vec::new() };
    scene.gutters[i].rect.x1 -= 5.0;
    assert!(gutter_target(&manual, Binding::None, &scene.gutters[i], &scene.slots).is_none());
}

// --- 6. Snapping -----------------------------------------------------------------------------

fn target(at: f64, kind: TargetKind) -> Target {
    Target {
        at,
        kind,
        extent: Rect::new(0.0, 0.0, 10.0, 10.0),
    }
}

#[test]
fn axes_snap_independently() {
    let targets = Targets {
        x: vec![
            target(100.0, TargetKind::Slot),
            target(103.0, TargetKind::Slot),
        ],
        y: vec![target(500.0, TargetKind::Paper)],
    };
    let r = Rect::new(0.0, 0.0, 50.0, 20.0);
    // Right edge at 98 → 100 (2 pt), y stays (480 pt away).
    let s = snap_rect(r, 48.0, 10.0, &targets, 4.0);
    assert!(close(s.dx, 50.0));
    assert!(close(s.dy, 10.0));
    assert_eq!(s.x.map(|a| a.feature), Some(Feature::High));
    assert!(s.y.is_none());
    assert_eq!(s.lines.len(), 1);
}

#[test]
fn ties_go_to_the_target_order_then_the_smaller_feature() {
    let targets = Targets {
        x: vec![
            target(100.0, TargetKind::Paper),
            target(100.0, TargetKind::Guide),
        ],
        y: vec![
            target(-5.0, TargetKind::Slot),
            target(15.0, TargetKind::Slot),
        ],
    };
    let r = Rect::new(0.0, 0.0, 10.0, 10.0);
    let s = snap_rect(r, 98.0, 0.0, &targets, 4.0);
    assert_eq!(s.x.map(|a| a.target.kind), Some(TargetKind::Guide));
    // Low (−5) and high (15) are both 5 away: the low edge wins.
    let s = snap_rect(r, 0.0, 0.0, &targets, 6.0);
    assert_eq!(s.y.map(|a| a.feature), Some(Feature::Low));
    assert!(close(s.dy, -5.0));
}

#[test]
fn snap_tolerance_follows_the_zoom() {
    let scene = front_scene(&grid_2x2());
    let settings = SnapSettings::default();
    let moving = vec![scene.slots[0].key];
    let t = targets(&scene, &settings, &moving);
    // Moving slot 0 is no target, the others are.
    let own = scene.slots[0].trim;
    let other = scene.slots[1].trim;
    assert!(
        t.x.iter()
            .any(|x| close(x.at, other.x0) || close(x.at, other.x1))
    );
    let p = Point::new(scene.paper.x0 + 3.0, scene.paper.center().y + 37.0);
    let tol = |zoom: f64| settings.tolerance_px / zoom;
    // 3 pt from the paper edge: 6 px are 18 pt at 25 %, 0.375 pt at 1600 %.
    assert!(snap_point(p, &t, tol(0.25 * natural())).x.is_some());
    assert!(snap_point(p, &t, tol(16.0 * natural())).x.is_none());
    let _ = own;
}

#[test]
fn switched_off_targets_do_not_snap() {
    let scene = front_scene(&grid_2x2());
    let none = SnapSettings {
        guides: false,
        slots: false,
        paper: false,
        centres: false,
        printable: false,
        ..SnapSettings::default()
    };
    let t = targets(&scene, &none, &[]);
    assert!(t.x.is_empty() && t.y.is_empty());
}

#[test]
fn gaps_to_the_nearest_neighbours() {
    let moving = Rect::new(100.0, 100.0, 200.0, 200.0);
    let others = [
        Rect::new(230.0, 150.0, 300.0, 400.0),
        Rect::new(260.0, 100.0, 300.0, 200.0),
        Rect::new(0.0, 0.0, 90.0, 50.0),
        Rect::new(120.0, 0.0, 180.0, 60.0),
    ];
    let g = gaps(moving, &others);
    let side = |e: Edge| g.iter().find(|x| x.side == e).map(|x| x.distance);
    assert_eq!(side(Edge::Right), Some(30.0));
    assert_eq!(side(Edge::Bottom), Some(40.0));
    // The rectangle on the left does not overlap vertically.
    assert_eq!(side(Edge::Left), None);
    assert_eq!(side(Edge::Top), None);
}

#[test]
fn unsnapped_values_round_to_a_smooth_step() {
    use spork_canvas::ruler::{round_pt, rounding_step};
    // At 400 % one pixel is 0.066 mm: the step is 0.05 mm.
    let step = rounding_step(4.0 * natural(), Unit::Mm);
    assert!(close(step, 0.05));
    assert!(close(round_pt(12.34 * MM, step, Unit::Mm) / MM, 12.35));
    let _ = key(0);
}
