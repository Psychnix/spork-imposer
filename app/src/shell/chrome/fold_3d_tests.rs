// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the panel "3D-Falzvorschau" in the shell (`docs/specs/ui/panels-domain.md` 5.8).
//! The tests 1 and 2 are unit tests of `panels/fold_3d/geometry.rs`; these are 3 and 4, and the
//! states of the panel.

use egui::{Key, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use spork_i18n::Lang;
use spork_model::Generator;
use spork_session::{Recording, Request, Response, Settings, SliceData};

use super::settings_tests::{Probe, rig_on};
use super::tests::recording;
use super::*;

/// The shell of `rec` on the workspace "Falzen" with the 3D preview in front.
fn on_3d(rec: Recording, settings: Settings) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on(rec, Lang::En, settings);
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "folding" })),
    );
    h.run_steps(6);
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": "fold_3d" })),
    );
    h.run_steps(16);
    (h, probe)
}

/// The accessible name of the drawing: what it shows.
fn state(h: &Harness<'static, Shell>) -> String {
    h.get_by_role(Role::Image)
        .accesskit_node()
        .label()
        .unwrap_or_default()
}

/// Switches to the reader copy and puts the keyboard on the drawing.
fn reader(h: &mut Harness<'static, Shell>) {
    h.get_by_role_and_label(Role::Button, "Reader proof")
        .click_accesskit();
    h.run_steps(4);
    h.get_by_role(Role::Image).focus();
    h.run_steps(2);
}

fn reduced() -> Settings {
    Settings {
        reduce_motion: true,
        ..Settings::default()
    }
}

#[test]
fn reader_order() {
    // booklet-saddle-16: the reader copy shows pages 1 to 16 in reading order.
    let rec = recording("booklet-saddle-16");
    let job = rec
        .exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice {
                data: SliceData::Job { job },
                ..
            }) => Some((**job).clone()),
            _ => None,
        })
        .expect("a job");
    let (pages, _, _) =
        crate::panels::fold_3d::reader_pages(&job, None).expect("a part with pages");
    let part = &job.products[0].parts[0];
    assert_eq!(pages.len(), 16);
    assert_eq!(
        pages,
        part.pages.iter().map(|p| Some(*p)).collect::<Vec<_>>(),
        "the pages of the part, in their order"
    );

    let (mut h, _probe) = on_3d(rec, reduced());
    reader(&mut h);
    let mut seen = vec![state(&h)];
    for _ in 0..8 {
        h.key_press(Key::ArrowRight);
        h.run_steps(2);
        seen.push(state(&h));
    }
    let mut want = vec!["Page 1".to_owned()];
    want.extend((1..8).map(|k| format!("Pages {} and {}", 2 * k, 2 * k + 1)));
    want.push("Page 16".to_owned());
    assert_eq!(seen, want);
    // Home goes back to the start, End to the back cover.
    h.key_press(Key::Home);
    h.run_steps(2);
    assert_eq!(state(&h), "Page 1");
    h.key_press(Key::End);
    h.run_steps(2);
    assert_eq!(state(&h), "Page 16");
}

#[test]
fn reduced_motion() {
    // With the setting, → turns the page at once.
    let (mut h, _probe) = on_3d(recording("booklet-saddle-16"), reduced());
    reader(&mut h);
    h.key_press(Key::ArrowRight);
    h.step();
    assert_eq!(state(&h), "Pages 2 and 3", "the first frame shows the end");

    // Without it the leaf turns over several frames: one frame later it is still under way.
    let (mut h, _probe) = on_3d(recording("booklet-saddle-16"), Settings::default());
    reader(&mut h);
    h.key_press(Key::ArrowRight);
    h.step();
    assert_eq!(state(&h), "Page 1", "the first frame of the turn");
    h.run_steps(90);
    assert_eq!(state(&h), "Pages 2 and 3");
}

#[test]
fn reduced_motion_playback_keeps_its_pace() {
    // Play with movement reduced: every turn jumps to its end, and the next one follows after
    // one period of the speed (1x: 1 / 1.6 s; a step of the harness is 0.25 s).
    let (mut h, _probe) = on_3d(recording("booklet-saddle-16"), reduced());
    reader(&mut h);
    h.key_press(Key::Space);
    h.step();
    assert_eq!(state(&h), "Pages 2 and 3", "the first turn at once");
    h.step();
    assert_eq!(
        state(&h),
        "Pages 2 and 3",
        "the spread stays for its period"
    );
    h.run_steps(2);
    assert_eq!(
        state(&h),
        "Pages 4 and 5",
        "the next turn follows by itself"
    );
    h.run_steps(30);
    assert_eq!(
        state(&h),
        "Page 16",
        "the playback runs to the end and stops"
    );
}

#[test]
fn the_fold_mode_shows_the_folded_signature_of_the_layout_and_greys_out_the_steps() {
    let (h, _probe) = on_3d(recording("booklet-saddle-16"), Settings::default());
    // The layout folds with `fold.f8`: one sheet, four leaves.
    assert_eq!(state(&h), "Folded sheet, 8 pages");
    let panel = h.get_by_role_and_label(Role::Group, "3D fold preview");
    for label in ["Play", "Step"] {
        let button = panel.get_by_role_and_label(Role::Button, label);
        assert!(
            button.accesskit_node().is_disabled(),
            "{label} is greyed out"
        );
    }
}

#[test]
fn without_a_scheme_the_fold_mode_offers_to_choose_one() {
    let rec = recording("booklet-saddle-16");
    let rec = strip_signatures(rec);
    let (h, _probe) = on_3d(rec, Settings::default());
    assert!(h.query_by_role(Role::Image).is_none());
    assert!(
        h.query_by_role_and_label(Role::Button, "Choose a fold scheme")
            .is_some()
    );
}

/// `rec` whose layouts point at a scheme neither the job nor the library has.
fn strip_signatures(mut rec: Recording) -> Recording {
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Job { job },
            ..
        }) = &mut exchange.result
        {
            let mut changed = (**job).clone();
            changed.overrides.fold_schemes.clear();
            for layout in &mut changed.layouts {
                if let Generator::Signature { scheme, .. } = &mut layout.generator {
                    *scheme = spork_model::AssetId::new("fold.missing").expect("an id");
                }
            }
            **job = changed;
        }
    }
    rec
}

#[test]
fn the_camera_buttons_and_keys_leave_the_job_alone() {
    let (mut h, probe) = on_3d(recording("booklet-saddle-16"), Settings::default());
    probe.clear();
    for label in ["Top view", "Side view", "Reset"] {
        h.get_by_role_and_label(Role::Button, label)
            .click_accesskit();
        h.run_steps(2);
    }
    h.get_by_role(Role::Image).focus();
    h.run_steps(2);
    for key in [Key::Plus, Key::Minus, Key::R] {
        h.key_press(key);
        h.run_steps(2);
    }
    assert!(
        probe
            .requests()
            .iter()
            .all(|r| !matches!(r, Request::Dispatch { .. })),
        "the preview only looks"
    );
}
