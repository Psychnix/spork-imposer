// SPDX-License-Identifier: GPL-3.0-or-later

//! Dimensions of the sheet and typing a value into one (spec `ui/canvas` 7 and 15, test 10).

mod support;

use serde_json::Value;
use spork_canvas::dimension::{Dimension, Edge, Kind, dimensions, edit};
use spork_canvas::gesture::{Effect, Hint};
use spork_geom::{Length, Side};
use spork_model::common::Count;
use spork_model::layout::{
    Generator, GuideOrientation, SlotKey, SlotOverride, SlotRotation, WorkStyle,
};
use spork_session::{Command, Request, SelectionItem};
use support::common::MM;
use support::{Fixture, grid_2x2, manual_row, sig_16};

fn mm(v: f64) -> f64 {
    v * MM
}

fn find(f: &Fixture, kind: Kind) -> Dimension {
    find_on(f, Side::Front, kind)
}

fn find_on(f: &Fixture, side: Side, kind: Kind) -> Dimension {
    dimensions(&f.ctx(), side)
        .into_iter()
        .find(|d| d.kind == kind)
        .unwrap_or_else(|| panic!("no dimension {kind:?}"))
}

fn select(f: &mut Fixture, indices: &[u32]) {
    let layout = f.job.job.layouts[0].id;
    f.selection = indices
        .iter()
        .map(|&index| SelectionItem::Slot {
            layout,
            sheet: 0,
            slot: SlotKey {
                side: Side::Front,
                index,
            },
        })
        .collect();
}

fn key(index: u32) -> SlotKey {
    SlotKey {
        side: Side::Front,
        index,
    }
}

/// The three requests of a typed value: begin with the revision, the command with the same
/// revision, commit.
fn the_step(effects: &[Effect], label: &str) -> Command {
    let requests: Vec<&Request> = effects
        .iter()
        .filter_map(|e| match e {
            Effect::Request(r) => Some(r),
            _ => None,
        })
        .collect();
    assert_eq!(requests.len(), 3, "{effects:?}");
    let Request::BeginTx {
        label: Some(l),
        if_revision: Some(7),
        ..
    } = requests[0]
    else {
        panic!("{:?}", requests[0]);
    };
    assert_eq!(l.key, label);
    let Request::Dispatch {
        command,
        if_revision: Some(7),
        ..
    } = requests[1]
    else {
        panic!("{:?}", requests[1]);
    };
    assert!(matches!(requests[2], Request::CommitTx { .. }));
    command.clone()
}

fn set(command: &Command) -> (&str, &Value) {
    let Command::SetProperty { path, value } = command else {
        panic!("{command:?}");
    };
    (path.pointer.as_str(), value)
}

fn length_of(value: &Value) -> f64 {
    serde_json::from_value::<Length>(value.clone())
        .expect("a length")
        .to_pt()
}

#[test]
fn a_grid_has_a_dimension_for_each_gutter_and_the_four_margins() {
    let f = Fixture::new(grid_2x2());
    let all = dimensions(&f.ctx(), Side::Front);
    let gutters: Vec<&Dimension> = all
        .iter()
        .filter(|d| matches!(d.kind, Kind::Gutter(_)))
        .collect();
    // One gutter between the columns and one between the rows.
    assert_eq!(gutters.len(), 2, "{gutters:?}");
    let widths: Vec<f64> = gutters.iter().map(|d| d.value).collect();
    assert!(
        widths.iter().any(|w| (w - mm(6.0)).abs() < 0.01),
        "{widths:?}"
    );
    assert!(
        widths.iter().any(|w| (w - mm(8.0)).abs() < 0.01),
        "{widths:?}"
    );
    assert!(gutters.iter().all(|d| d.editable));
    let scene = f.scene();
    let form = scene.form.expect("a block frame");
    let left = find(&f, Kind::Margin(Edge::Left));
    assert!((left.value - (form.x0 - scene.paper.x0)).abs() < 1e-9);
    assert_eq!((left.from.x, left.to.x), (scene.paper.x0, form.x0));
    assert!(left.editable);
    for edge in [Edge::Right, Edge::Bottom, Edge::Top] {
        assert!(find(&f, Kind::Margin(edge)).editable, "{edge:?}");
    }
    // Nothing is selected: no slot size.
    assert!(
        !all.iter()
            .any(|d| matches!(d.kind, Kind::Width(_) | Kind::Height(_)))
    );
}

#[test]
fn typing_a_width_for_a_gutter_is_one_step_with_the_revision_of_the_sheet() {
    let f = Fixture::new(grid_2x2());
    let ctx = f.ctx();
    let columns = dimensions(&ctx, Side::Front)
        .into_iter()
        .find(|d| matches!(d.kind, Kind::Gutter(_)) && (d.value - mm(6.0)).abs() < 0.01)
        .expect("the gutter of 6 mm");
    // "4mm+1" is 5 mm once the field has done the sum.
    let out = edit(&ctx, Side::Front, columns.kind, mm(5.0));
    let command = the_step(&out, "history-drag-gutter");
    let (pointer, value) = set(&command);
    assert_eq!(pointer, "/generator/spacing/h");
    assert!((length_of(value) - mm(5.0)).abs() < 1e-6);
}

#[test]
fn a_value_the_gutter_already_has_sends_nothing_and_a_negative_one_is_refused() {
    let f = Fixture::new(grid_2x2());
    let ctx = f.ctx();
    let gutter = dimensions(&ctx, Side::Front)
        .into_iter()
        .find(|d| matches!(d.kind, Kind::Gutter(_)))
        .expect("a gutter");
    assert!(edit(&ctx, Side::Front, gutter.kind, gutter.value).is_empty());
    assert_eq!(
        edit(&ctx, Side::Front, gutter.kind, -1.0),
        vec![Effect::Hint(Hint::Failed)]
    );
    assert_eq!(
        edit(&ctx, Side::Front, gutter.kind, f64::NAN),
        vec![Effect::Hint(Hint::Failed)]
    );
}

#[test]
fn a_gutter_wider_than_its_fields_cannot_be_edited() {
    // The width does not follow from the field alone (spec 6.3): the dimension is shown, there
    // is no pencil, and typing into it writes nothing.
    let mut f = Fixture::new(grid_2x2());
    let wide = f.scenes[0]
        .gutters
        .iter()
        .position(|g| g.orientation == GuideOrientation::Vertical)
        .expect("a vertical gutter");
    f.scenes[0].gutters[wide].rect.x1 += mm(5.0);
    let ctx = f.ctx();
    let all = dimensions(&ctx, Side::Front);
    let fixed = all
        .iter()
        .find(|d| d.kind == Kind::Gutter(wide))
        .expect("the wide gutter");
    assert!(!fixed.editable, "{fixed:?}");
    assert_eq!(
        edit(&ctx, Side::Front, fixed.kind, fixed.value + mm(1.0)),
        vec![Effect::Hint(Hint::Failed)]
    );
    // The other gutter stays editable.
    assert!(
        all.iter()
            .any(|d| matches!(d.kind, Kind::Gutter(i) if i != wide) && d.editable)
    );
    // Free montage has no gutters to type into at all.
    let mut f = Fixture::new(grid_2x2());
    f.job.job.layouts[0].generator = Generator::Manual { slots: Vec::new() };
    assert!(
        dimensions(&f.ctx(), Side::Front)
            .iter()
            .filter(|d| matches!(d.kind, Kind::Gutter(_)))
            .all(|d| !d.editable)
    );
}

#[test]
fn a_margin_is_the_offset_of_the_block_from_the_paper() {
    let f = Fixture::new(grid_2x2());
    let ctx = f.ctx();
    let scene = f.scene();
    let (form, paper, printable) = (scene.form.expect("form"), scene.paper, scene.printable);
    let cases = [
        // (edge, margin, offset.x, offset.y)
        (
            Edge::Left,
            mm(20.0),
            paper.x0 + mm(20.0) - printable.x0,
            form.y0 - printable.y0,
        ),
        (
            Edge::Right,
            mm(30.0),
            paper.x1 - mm(30.0) - form.width() - printable.x0,
            form.y0 - printable.y0,
        ),
        (
            Edge::Bottom,
            mm(40.0),
            form.x0 - printable.x0,
            paper.y0 + mm(40.0) - printable.y0,
        ),
        (
            Edge::Top,
            mm(50.0),
            form.x0 - printable.x0,
            paper.y1 - mm(50.0) - form.height() - printable.y0,
        ),
    ];
    for (edge, margin, x, y) in cases {
        let out = edit(&ctx, Side::Front, Kind::Margin(edge), margin);
        let command = the_step(&out, "history-move-block");
        let (pointer, value) = set(&command);
        assert_eq!(pointer, "/alignment");
        assert_eq!(value["kind"], "offset", "{edge:?}");
        let got = |axis: &str| length_of(&value["offset"][axis]);
        assert!((got("x") - x).abs() < 0.01, "{edge:?} x {} {x}", got("x"));
        assert!((got("y") - y).abs() < 0.01, "{edge:?} y {} {y}", got("y"));
    }
}

#[test]
fn a_margin_of_a_block_that_cannot_move_is_not_editable() {
    // Work and turn keeps the block in x, work and tumble in y.
    for (style, locked) in [
        (WorkStyle::WorkAndTurn, [Edge::Left, Edge::Right]),
        (WorkStyle::WorkAndTumble, [Edge::Bottom, Edge::Top]),
    ] {
        let mut t = grid_2x2();
        t.last_layout().sheet.work_style = style;
        let f = Fixture::new(t);
        for edge in [Edge::Left, Edge::Right, Edge::Bottom, Edge::Top] {
            let d = find(&f, Kind::Margin(edge));
            assert_eq!(d.editable, !locked.contains(&edge), "{style:?} {edge:?}");
        }
        let out = edit(&f.ctx(), Side::Front, Kind::Margin(locked[0]), mm(12.0));
        assert_eq!(out, vec![Effect::Hint(Hint::Failed)], "{style:?}");
    }
}

#[test]
fn a_slot_of_free_montage_keeps_its_lower_left_corner() {
    let mut f = Fixture::new(manual_row());
    select(&mut f, &[1]);
    let width = find(&f, Kind::Width(key(1)));
    assert!((width.value - mm(90.0)).abs() < 0.01);
    assert!(width.editable);
    let out = edit(&f.ctx(), Side::Front, Kind::Width(key(1)), mm(95.0));
    let command = the_step(&out, "history-transform-slot");
    let (pointer, value) = set(&command);
    assert_eq!(pointer, "/generator/slots/1");
    let slot = &value["trim_rect"];
    let at = |k: &str| length_of(&slot[k]);
    assert!((at("x0") - mm(110.0)).abs() < 0.01);
    assert!((at("x1") - mm(205.0)).abs() < 0.01);
    assert!((at("y0") - mm(10.0)).abs() < 0.01);
    assert!((at("y1") - mm(60.0)).abs() < 0.01);

    let out = edit(&f.ctx(), Side::Front, Kind::Height(key(1)), mm(40.0));
    let command = the_step(&out, "history-transform-slot");
    let (_, value) = set(&command);
    assert!((length_of(&value["trim_rect"]["y1"]) - mm(50.0)).abs() < 0.01);
    assert!((length_of(&value["trim_rect"]["y0"]) - mm(10.0)).abs() < 0.01);
}

#[test]
fn a_turned_slot_of_free_montage_and_a_size_of_zero_are_not_edited() {
    let mut t = manual_row();
    if let Generator::Manual { slots } = &mut t.last_layout().generator {
        slots[0].rotation = spork_geom::Rotation::Free(30.0);
    }
    let mut f = Fixture::new(t);
    select(&mut f, &[0, 1]);
    assert!(!find(&f, Kind::Width(key(0))).editable);
    assert!(!find(&f, Kind::Height(key(0))).editable);
    assert!(find(&f, Kind::Width(key(1))).editable);
    assert_eq!(
        edit(&f.ctx(), Side::Front, Kind::Width(key(0)), mm(50.0)),
        vec![Effect::Hint(Hint::Failed)]
    );
    assert_eq!(
        edit(&f.ctx(), Side::Front, Kind::Width(key(1)), 0.0),
        vec![Effect::Hint(Hint::Failed)]
    );
}

#[test]
fn the_size_of_a_grid_slot_is_the_slot_size_of_the_generator() {
    let mut f = Fixture::new(grid_2x2());
    select(&mut f, &[0]);
    let out = edit(&f.ctx(), Side::Front, Kind::Width(key(0)), mm(100.0));
    let command = the_step(&out, "history-transform-slot");
    let (pointer, value) = set(&command);
    assert_eq!(pointer, "/generator/slot_size/w");
    assert!((length_of(value) - mm(100.0)).abs() < 1e-6);
    let out = edit(&f.ctx(), Side::Front, Kind::Height(key(0)), mm(140.0));
    let command = the_step(&out, "history-transform-slot");
    let (pointer, _) = set(&command);
    assert_eq!(pointer, "/generator/slot_size/h");
}

#[test]
fn a_turned_grid_slot_swaps_the_fields_and_a_listed_width_is_not_editable() {
    // Turned a quarter, the width that is shown is the height of the slot.
    let mut t = grid_2x2();
    if let Generator::StepRepeat { rotation, .. } = &mut t.last_layout().generator {
        *rotation = SlotRotation::Fixed {
            rotation: spork_geom::Quadrant::R90,
        };
    }
    let mut f = Fixture::new(t);
    select(&mut f, &[0]);
    let shown = find(&f, Kind::Width(key(0)));
    assert!((shown.value - mm(148.0)).abs() < 0.01, "{shown:?}");
    let out = edit(&f.ctx(), Side::Front, Kind::Width(key(0)), mm(150.0));
    assert_eq!(
        set(&the_step(&out, "history-transform-slot")).0,
        "/generator/slot_size/h"
    );

    // A column with a width of its own: the slot size does not decide it.
    let mut t = grid_2x2();
    if let Generator::StepRepeat {
        col_widths, cols, ..
    } = &mut t.last_layout().generator
    {
        *cols = Count::Fixed(2);
        *col_widths = Some(vec![Length::mm(100.0), Length::mm(105.0)]);
    }
    let mut f = Fixture::new(t);
    select(&mut f, &[0]);
    assert!(!find(&f, Kind::Width(key(0))).editable);
    assert!(find(&f, Kind::Height(key(0))).editable);
}

#[test]
fn a_signature_takes_the_size_of_its_slots_from_the_final_format() {
    let mut f = Fixture::new(sig_16());
    select(&mut f, &[0]);
    assert!(!find(&f, Kind::Width(key(0))).editable);
    assert!(!find(&f, Kind::Height(key(0))).editable);
}

fn turn_slot(job: &mut support::common::TestJob, index: u32, rotation: spork_geom::Rotation) {
    job.last_layout().overrides.push(SlotOverride {
        slot: key(index),
        offset: Default::default(),
        rotation: Some(rotation),
        hidden: false,
    });
}

#[test]
fn a_grid_slot_that_an_override_turned_a_quarter_edits_the_field_its_shown_width_comes_from() {
    // The generator does not turn the slots, the override of slot 0 does: the width that is
    // shown is the height of the slot size.
    let mut t = grid_2x2();
    turn_slot(
        &mut t,
        0,
        spork_geom::Rotation::Quadrant(spork_geom::Quadrant::R90),
    );
    let mut f = Fixture::new(t);
    select(&mut f, &[0, 1]);
    let shown = find(&f, Kind::Width(key(0)));
    assert!((shown.value - mm(148.0)).abs() < 0.01, "{shown:?}");
    let out = edit(&f.ctx(), Side::Front, Kind::Width(key(0)), mm(150.0));
    assert_eq!(
        set(&the_step(&out, "history-transform-slot")).0,
        "/generator/slot_size/h"
    );
    let out = edit(&f.ctx(), Side::Front, Kind::Height(key(0)), mm(100.0));
    assert_eq!(
        set(&the_step(&out, "history-transform-slot")).0,
        "/generator/slot_size/w"
    );
    // The slot next to it is not turned and keeps its fields.
    let out = edit(&f.ctx(), Side::Front, Kind::Width(key(1)), mm(100.0));
    assert_eq!(
        set(&the_step(&out, "history-transform-slot")).0,
        "/generator/slot_size/w"
    );
}

#[test]
fn a_quarter_turn_override_on_a_slot_of_a_turned_grid_turns_it_back() {
    // The override replaces the rotation of the generator: slot 0 stands upright again.
    let mut t = grid_2x2();
    if let Generator::StepRepeat { rotation, .. } = &mut t.last_layout().generator {
        *rotation = SlotRotation::Fixed {
            rotation: spork_geom::Quadrant::R90,
        };
    }
    turn_slot(
        &mut t,
        0,
        spork_geom::Rotation::Quadrant(spork_geom::Quadrant::R0),
    );
    let mut f = Fixture::new(t);
    select(&mut f, &[0, 1]);
    let out = edit(&f.ctx(), Side::Front, Kind::Width(key(0)), mm(100.0));
    assert_eq!(
        set(&the_step(&out, "history-transform-slot")).0,
        "/generator/slot_size/w"
    );
    let out = edit(&f.ctx(), Side::Front, Kind::Width(key(1)), mm(150.0));
    assert_eq!(
        set(&the_step(&out, "history-transform-slot")).0,
        "/generator/slot_size/h"
    );
}

#[test]
fn a_slot_of_free_montage_that_an_override_turned_writes_the_other_side_of_its_rectangle() {
    let mut t = manual_row();
    turn_slot(
        &mut t,
        1,
        spork_geom::Rotation::Quadrant(spork_geom::Quadrant::R90),
    );
    let mut f = Fixture::new(t);
    select(&mut f, &[1]);
    // 90 × 50 mm turned about its centre: 50 wide and 90 high on the sheet.
    let shown = find(&f, Kind::Width(key(1)));
    assert!((shown.value - mm(50.0)).abs() < 0.01, "{shown:?}");
    let out = edit(&f.ctx(), Side::Front, Kind::Width(key(1)), mm(55.0));
    let command = the_step(&out, "history-transform-slot");
    let (pointer, value) = set(&command);
    assert_eq!(pointer, "/generator/slots/1");
    // The height of the rectangle grows; its width stays.
    assert!((length_of(&value["trim_rect"]["y1"]) - mm(65.0)).abs() < 0.01);
    assert!((length_of(&value["trim_rect"]["x1"]) - mm(200.0)).abs() < 0.01);
}

#[test]
fn a_slot_that_an_override_turned_by_a_free_angle_has_no_size_to_type() {
    // The scene holds the bounding box of the turned slot: no field of the generator is it.
    let mut t = grid_2x2();
    turn_slot(&mut t, 0, spork_geom::Rotation::Free(30.0));
    let mut f = Fixture::new(t);
    select(&mut f, &[0, 1]);
    assert!(!find(&f, Kind::Width(key(0))).editable);
    assert!(!find(&f, Kind::Height(key(0))).editable);
    assert!(find(&f, Kind::Width(key(1))).editable);
    assert_eq!(
        edit(&f.ctx(), Side::Front, Kind::Width(key(0)), mm(100.0)),
        vec![Effect::Hint(Hint::Failed)]
    );

    let mut t = manual_row();
    turn_slot(&mut t, 1, spork_geom::Rotation::Free(30.0));
    let mut f = Fixture::new(t);
    select(&mut f, &[1]);
    assert!(!find(&f, Kind::Width(key(1))).editable);
}

fn select_keys(f: &mut Fixture, keys: &[SlotKey]) {
    let layout = f.job.job.layouts[0].id;
    f.selection = keys
        .iter()
        .map(|&slot| SelectionItem::Slot {
            layout,
            sheet: 0,
            slot,
        })
        .collect();
}

fn back_key(index: u32) -> SlotKey {
    SlotKey {
        side: Side::Back,
        index,
    }
}

/// A job with the back of its first sheet in the scenes too.
fn with_back(mut f: Fixture) -> Fixture {
    let sheet = support::first_sheet(&f.job);
    let guides = f.job.job.layouts[0].guides.clone();
    f.scenes.push(
        spork_canvas::scene::Scene::build(&sheet, Side::Back, &guides).expect("the back scene"),
    );
    f
}

fn written_field(f: &Fixture, side: Side, kind: Kind, value: f64) -> String {
    let out = edit(&f.ctx(), side, kind, value);
    set(&the_step(&out, "history-transform-slot")).0.to_owned()
}

#[test]
fn the_back_of_a_slot_that_an_override_turned_follows_the_turn_of_the_front() {
    // `form::backing` takes the shape of a back slot from the front slot it backs, an override
    // of the front slot included: the back of slot 0 shows the turned size as well.
    let mut t = grid_2x2();
    t.last_layout().sheet.work_style = WorkStyle::WorkAndBack;
    turn_slot(
        &mut t,
        0,
        spork_geom::Rotation::Quadrant(spork_geom::Quadrant::R90),
    );
    let mut f = with_back(Fixture::new(t));
    select_keys(&mut f, &[back_key(0), back_key(1)]);
    let shown = find_on(&f, Side::Back, Kind::Width(back_key(0)));
    assert!((shown.value - mm(148.0)).abs() < 0.01, "{shown:?}");
    assert_eq!(
        written_field(&f, Side::Back, Kind::Width(back_key(0)), mm(150.0)),
        "/generator/slot_size/h"
    );
    assert_eq!(
        written_field(&f, Side::Back, Kind::Height(back_key(0)), mm(100.0)),
        "/generator/slot_size/w"
    );
    // The back of the slot next to it is not turned.
    assert_eq!(
        written_field(&f, Side::Back, Kind::Width(back_key(1)), mm(100.0)),
        "/generator/slot_size/w"
    );
}

#[test]
fn an_override_of_the_back_slot_replaces_the_turn_it_takes_from_the_front() {
    let mut t = grid_2x2();
    t.last_layout().sheet.work_style = WorkStyle::WorkAndBack;
    // The front of slot 0 is turned, its back is turned back; slot 1 is turned on the back only.
    turn_slot(
        &mut t,
        0,
        spork_geom::Rotation::Quadrant(spork_geom::Quadrant::R90),
    );
    t.last_layout().overrides.push(SlotOverride {
        slot: back_key(0),
        offset: Default::default(),
        rotation: Some(spork_geom::Rotation::Quadrant(spork_geom::Quadrant::R0)),
        hidden: false,
    });
    t.last_layout().overrides.push(SlotOverride {
        slot: back_key(1),
        offset: Default::default(),
        rotation: Some(spork_geom::Rotation::Quadrant(spork_geom::Quadrant::R90)),
        hidden: false,
    });
    let mut f = with_back(Fixture::new(t));
    select_keys(&mut f, &[back_key(0), back_key(1)]);
    assert_eq!(
        written_field(&f, Side::Back, Kind::Width(back_key(0)), mm(100.0)),
        "/generator/slot_size/w"
    );
    assert_eq!(
        written_field(&f, Side::Back, Kind::Width(back_key(1)), mm(150.0)),
        "/generator/slot_size/h"
    );
}

#[test]
fn a_back_slot_of_a_front_slot_turned_by_a_free_angle_has_no_size_to_type() {
    let mut t = grid_2x2();
    t.last_layout().sheet.work_style = WorkStyle::WorkAndBack;
    turn_slot(&mut t, 0, spork_geom::Rotation::Free(30.0));
    let mut f = with_back(Fixture::new(t));
    select_keys(&mut f, &[back_key(0), back_key(1)]);
    assert!(!find_on(&f, Side::Back, Kind::Width(back_key(0))).editable);
    assert!(find_on(&f, Side::Back, Kind::Width(back_key(1))).editable);
}

#[test]
fn the_turned_half_of_a_doubled_form_follows_the_turn_of_the_slot_it_repeats() {
    // Work and turn prints the block twice on the sheet: slots 4 to 7 are the turned copies of
    // slots 0 to 3 and show the size that an override gave the slot they copy.
    let mut t = grid_2x2();
    t.last_layout().sheet.work_style = WorkStyle::WorkAndTurn;
    turn_slot(
        &mut t,
        0,
        spork_geom::Rotation::Quadrant(spork_geom::Quadrant::R90),
    );
    let mut f = Fixture::new(t);
    assert_eq!(f.scene().slots.len(), 8);
    select_keys(&mut f, &[key(0), key(1), key(4), key(5)]);
    assert_eq!(
        written_field(&f, Side::Front, Kind::Width(key(4)), mm(150.0)),
        "/generator/slot_size/h"
    );
    assert_eq!(
        written_field(&f, Side::Front, Kind::Width(key(5)), mm(100.0)),
        "/generator/slot_size/w"
    );
}

// Review of the dimensions (PR #21), round 3.

fn list_columns(t: &mut support::common::TestJob, widths: &[f64]) {
    if let Generator::StepRepeat { col_widths, .. } = &mut t.last_layout().generator {
        *col_widths = Some(widths.iter().map(|w| Length::mm(*w)).collect());
    }
}

#[test]
fn a_quarter_turn_override_reads_the_list_of_the_other_axis_for_the_size_it_shows() {
    // The columns have widths of their own, the rows have not. Slot 0 is turned a quarter by its
    // override: it shows the height of its cell (a row, which the slot size gives) as its width
    // and the width of its column (listed) as its height.
    let mut t = grid_2x2();
    list_columns(&mut t, &[105.0, 105.0]);
    turn_slot(
        &mut t,
        0,
        spork_geom::Rotation::Quadrant(spork_geom::Quadrant::R90),
    );
    let mut f = Fixture::new(t);
    select(&mut f, &[0, 1]);
    let width = find(&f, Kind::Width(key(0)));
    assert!((width.value - mm(148.0)).abs() < 0.01, "{width:?}");
    assert!(width.editable, "{width:?}");
    assert_eq!(
        written_field(&f, Side::Front, Kind::Width(key(0)), mm(150.0)),
        "/generator/slot_size/h"
    );
    // The column fixes the height it shows: typing there would change nothing.
    let height = find(&f, Kind::Height(key(0)));
    assert!((height.value - mm(105.0)).abs() < 0.01, "{height:?}");
    assert!(!height.editable, "{height:?}");
    // The slot next to it is not turned: its width is the listed one, its height is free.
    assert!(!find(&f, Kind::Width(key(1))).editable);
    assert!(find(&f, Kind::Height(key(1))).editable);
}

#[test]
fn an_override_that_turns_like_the_generator_keeps_the_list_of_the_axis_it_shows() {
    // The generator and the override both turn a quarter: the cell is what the page shows, so the
    // listed column width is the width of the slot.
    let mut t = grid_2x2();
    if let Generator::StepRepeat { rotation, .. } = &mut t.last_layout().generator {
        *rotation = SlotRotation::Fixed {
            rotation: spork_geom::Quadrant::R90,
        };
    }
    list_columns(&mut t, &[148.0, 148.0]);
    turn_slot(
        &mut t,
        0,
        spork_geom::Rotation::Quadrant(spork_geom::Quadrant::R90),
    );
    let mut f = Fixture::new(t);
    select(&mut f, &[0]);
    let width = find(&f, Kind::Width(key(0)));
    assert!((width.value - mm(148.0)).abs() < 0.01, "{width:?}");
    assert!(!width.editable, "{width:?}");
    assert!(find(&f, Kind::Height(key(0))).editable);
    assert_eq!(
        written_field(&f, Side::Front, Kind::Height(key(0)), mm(100.0)),
        "/generator/slot_size/w"
    );
}

#[test]
fn a_quarter_turn_override_of_a_grid_whose_rotation_is_not_known_has_no_size_to_type_where_sizes_are_listed()
 {
    // With the rotation chosen by the engine the axis that a turned slot reads is not known, so
    // that nothing is offered that could change nothing or change other slots.
    let mut t = grid_2x2();
    if let Generator::StepRepeat { rotation, .. } = &mut t.last_layout().generator {
        *rotation = SlotRotation::AutoBest;
    }
    list_columns(&mut t, &[105.0, 105.0]);
    turn_slot(
        &mut t,
        0,
        spork_geom::Rotation::Quadrant(spork_geom::Quadrant::R90),
    );
    let mut f = Fixture::new(t);
    select(&mut f, &[0]);
    assert!(!find(&f, Kind::Width(key(0))).editable);
    assert!(!find(&f, Kind::Height(key(0))).editable);
}
