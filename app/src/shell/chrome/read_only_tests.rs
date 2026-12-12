// SPDX-License-Identifier: GPL-3.0-or-later

//! A job that was opened read-only (spec `ui/canvas` 15, test 16): the pointer still selects,
//! pans and measures, but gestures, inline dimensions and drops send nothing that changes the
//! job, and the status bar says why.

use egui::{Event, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use spork_canvas::dimension::Kind;
use spork_canvas::gesture::Hint;
use spork_canvas::payload::DragPayload;
use spork_model::{AssetId, AssetKind, AssetRef};
use spork_session::{Request, Tool};

use super::dimension_tests::{double_click, find, gutter_across};
use super::drop_tests::drop_files;
use super::gesture_tests::{drag, use_tool};
use super::menu_tests::{canvas, centre_of_slot};
use super::settings_tests::{Probe, rig_read_only};
use super::tests::recording_with_layout;
use super::*;

fn shown(name: &str) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_read_only(recording_with_layout(name));
    h.run_steps(8);
    probe.clear();
    (h, probe)
}

/// Whether anything the session was asked for would change the job.
fn changes(probe: &Probe) -> bool {
    probe.requests().iter().any(|request| {
        matches!(
            request,
            Request::BeginTx { .. }
                | Request::Dispatch { .. }
                | Request::CommitTx { .. }
                | Request::AssignPages { .. }
                | Request::SwapSlots { .. }
                | Request::StartTask { .. }
        )
    })
}

fn hint(h: &Harness<'static, Shell>) -> Option<Hint> {
    canvas(h).gestures.hint()
}

fn press(h: &mut Harness<'static, Shell>, pos: Pos2, pressed: bool) {
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(2);
}

#[test]
fn the_tab_and_the_commands_know_the_job_is_read_only() {
    let (h, _probe) = shown("nup-2x2-duplex");
    assert!(h.state().facts(&h.ctx).read_only);
}

#[test]
fn a_drag_of_a_slot_selects_it_and_sends_no_change() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    let from = centre_of_slot(&h, 0);
    drag(&mut h, from, from + egui::vec2(60.0, 0.0), 4);
    assert!(!changes(&probe), "{:?}", probe.requests());
    assert!(
        probe
            .requests()
            .iter()
            .any(|r| matches!(r, Request::UpdateView { .. })),
        "the press selects as before: {:?}",
        probe.requests()
    );
    assert_eq!(hint(&h), Some(Hint::ReadOnly));
}

#[test]
fn the_status_bar_says_why_nothing_happened() {
    let (mut h, _probe) = shown("nup-2x2-duplex");
    let from = centre_of_slot(&h, 0);
    drag(&mut h, from, from + egui::vec2(60.0, 0.0), 4);
    let text = h.state().texts().get("canvas-hint-read-only");
    assert!(!text.is_empty());
    assert!(
        h.query_by_label_contains(&text).is_some(),
        "the status bar shows {text:?}"
    );
}

#[test]
fn the_tools_that_change_the_job_send_nothing() {
    for tool in [Tool::Transform, Tool::Assign, Tool::Mark, Tool::Text] {
        let (mut h, probe) = shown("nup-2x2-duplex");
        use_tool(&mut h, &probe, tool);
        let (from, to) = (centre_of_slot(&h, 0), centre_of_slot(&h, 3));
        // A click and a drag with the tool.
        press(&mut h, from, true);
        press(&mut h, from, false);
        drag(&mut h, from, to, 4);
        assert!(!changes(&probe), "{tool:?}: {:?}", probe.requests());
    }
}

#[test]
fn a_guide_cannot_be_dragged_out_of_a_ruler_or_placed_with_the_tool() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    let area = canvas(&h).area.expect("the surface was drawn");
    // From the top ruler onto the sheet.
    let from = Pos2::new(area.min.x + 200.0, area.min.y - 6.0);
    drag(&mut h, from, from + egui::vec2(0.0, 80.0), 4);
    assert!(!changes(&probe), "{:?}", probe.requests());

    use_tool(&mut h, &probe, Tool::Guide);
    let at = centre_of_slot(&h, 0);
    press(&mut h, at, true);
    press(&mut h, at, false);
    assert!(!changes(&probe), "{:?}", probe.requests());
}

#[test]
fn a_dimension_cannot_be_typed_into() {
    let (mut h, probe) = shown("cards-step-repeat");
    let gutter = find(&h, |l| {
        matches!(l.dimension.kind, Kind::Gutter(_)) && gutter_across(l, &h)
    });
    // The label is there and could be typed into on a job that can be changed.
    assert!(gutter.dimension.editable);
    double_click(&mut h, gutter.rect.center());
    assert!(!canvas(&h).dimensions.is_editing());
    assert_eq!(hint(&h), Some(Hint::ReadOnly));
    assert!(!changes(&probe), "{:?}", probe.requests());

    // The command that opens the field does not either.
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with(
            "canvas.edit_value",
            json!({ "side": "front", "kind": "gutter", "index": 0 }),
        ),
    );
    h.run_steps(3);
    assert!(!canvas(&h).dimensions.is_editing());
    assert!(!changes(&probe), "{:?}", probe.requests());
}

#[test]
fn drops_of_pages_assets_and_files_send_nothing() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    let over = centre_of_slot(&h, 1);

    egui::DragAndDrop::set_payload(
        &h.ctx,
        DragPayload::Pages(vec![spork_model::PageId::from(uuid::Uuid::from_u128(1))]),
    );
    h.event(Event::PointerMoved(over));
    h.run_steps(2);
    assert_eq!(hint(&h), Some(Hint::ReadOnly));
    press(&mut h, over, false);
    assert!(!changes(&probe), "{:?}", probe.requests());

    for kind in [AssetKind::Press, AssetKind::SheetFormat, AssetKind::MarkSet] {
        let asset = AssetRef::new(kind, AssetId::new("x-1").expect("an id"));
        egui::DragAndDrop::set_payload(&h.ctx, DragPayload::Asset(asset));
        h.event(Event::PointerMoved(over));
        h.run_steps(2);
        press(&mut h, over, false);
        assert!(!changes(&probe), "{kind:?}: {:?}", probe.requests());
        assert!(
            !probe
                .requests()
                .iter()
                .any(|r| matches!(r, Request::GetAsset { .. } | Request::GetSlice { .. })),
            "{kind:?}: nothing is even asked for"
        );
    }

    // A PDF dropped from the system is not added to the job either.
    h.event(Event::PointerMoved(over));
    h.run_steps(2);
    drop_files(&mut h, &["/in/a.pdf"]);
    assert!(!changes(&probe), "{:?}", probe.requests());
    assert_eq!(hint(&h), Some(Hint::ReadOnly));
}

#[test]
fn the_commands_on_all_guides_send_nothing_to_a_job_that_cannot_change() {
    // They concern the layout and go out in every view mode, so they have their own way to the
    // session; it holds the same gate as the gestures.
    for mode in [
        canvas::Mode::Sheet,
        canvas::Mode::Scheme,
        canvas::Mode::Overview,
    ] {
        for op in [canvas::GuideOp::Lock, canvas::GuideOp::Clear] {
            let (mut h, probe) = shown("manual-free");
            h.state_mut()
                .canvas_of(DocId(1))
                .apply(canvas::Change::Mode(mode));
            h.run_steps(4);
            probe.clear();
            h.state_mut()
                .canvas_of(DocId(1))
                .apply(canvas::Change::Guides(op));
            h.run_steps(4);
            assert!(!changes(&probe), "{mode:?} {op:?}: {:?}", probe.requests());
            assert!(
                canvas(&h).pending.is_empty(),
                "{mode:?} {op:?}: the command is answered, not kept waiting"
            );
        }
    }
}

#[test]
fn the_status_bar_says_why_the_commands_on_all_guides_did_nothing() {
    let (mut h, _probe) = shown("manual-free");
    h.state_mut()
        .canvas_of(DocId(1))
        .apply(canvas::Change::Guides(canvas::GuideOp::Clear));
    h.run_steps(4);
    assert_eq!(hint(&h), Some(Hint::ReadOnly));
}
