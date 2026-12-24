// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the panel "Passerkorrektur" in the shell (`docs/specs/ui/panels-domain.md` 13.8).

use egui::{Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use spork_geom::Length;
use spork_i18n::Lang;
use spork_model::layout::{DuplexOffset, Layout, WorkStyle};
use spork_model::{Asset, AssetId, AssetKind, AssetRef};
use spork_session::{
    Command, Exchange, LibraryLayer, Recording, RegistrationPoint, RegistrationReading, Request,
    Response, Settings, SliceData,
};

use super::settings_tests::{Probe, rig_on, rig_on_set};
use super::tests::recording;
use super::*;

/// The shell of `rec` with the panel in front.
fn on_registration(rec: Recording, lang: Lang) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on(rec, lang, Settings::default());
    let ctx = h.ctx.clone();
    for call in [
        Invocation::with("window.workspace", json!({ "id": "impose" })),
        Invocation::with("window.panel", json!({ "panel": "registration" })),
    ] {
        h.state_mut().run(&ctx, &call);
    }
    h.run_steps(12);
    (h, probe)
}

/// The correction of the sheet setup of the recording's first layout.
fn sheet_correction(rec: &Recording) -> DuplexOffset {
    rec.exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice {
                data: SliceData::Job { job },
                ..
            }) => job.layouts.iter().next()?.sheet.back_registration,
            _ => None,
        })
        .unwrap_or_default()
}

/// The recording with the first layout of its job slices changed by `change`.
fn with_layout(name: &str, change: impl Fn(&mut Layout)) -> Recording {
    let mut rec = recording(name);
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Job { job },
            ..
        }) = &mut exchange.result
        {
            change(job.layouts.iter_mut().next().expect("a layout"));
        }
    }
    rec
}

/// The duplex recording with the correction its `dispatch` writes already in the job.
fn duplex() -> Recording {
    with_layout("duplex-registration", |layout| {
        layout.sheet.back_registration = Some(DuplexOffset {
            dx: Length::mm(0.4),
            dy: Length::mm(-0.3),
            rotation: 0.05,
            scale_x: 1.0005,
            scale_y: 1.0,
            shear: 0.0,
        });
    })
}

fn has(h: &Harness<'static, Shell>, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}

fn type_into(h: &mut Harness<'static, Shell>, label: &str, text: &str) {
    h.get_by_label(label).focus();
    h.run_steps(2);
    h.get_by_label(label).type_text(text);
    h.run_steps(3);
}

fn field(point: char, axis: char) -> String {
    format!("Measuring point {point}, {axis} in millimetres")
}

fn calculate_disabled(h: &Harness<'static, Shell>) -> bool {
    h.get_by_role_and_label(Role::Button, "Calculate")
        .accesskit_node()
        .is_disabled()
}

fn press(h: &mut Harness<'static, Shell>, label: &str) {
    h.get_by_role_and_label(Role::Button, label)
        .click_accesskit();
    h.run_steps(8);
}

fn calibrations(probe: &Probe) -> Vec<Vec<RegistrationReading>> {
    probe
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::CalibrateRegistration { readings, .. } => Some(readings),
            _ => None,
        })
        .collect()
}

#[test]
fn effective_source() {
    let rec = duplex();
    assert_eq!(sheet_correction(&rec).rotation, 0.05);
    for (lang, lines) in [
        (
            Lang::De,
            [
                "Quelle: Bogen-Setup",
                "Versatz nach rechts: 0,4 mm",
                "Versatz nach oben: -0,3 mm",
                "Drehung: 0,05°",
                "Maßstab waagerecht: 1,0005",
            ],
        ),
        (
            Lang::En,
            [
                "Source: Sheet setup",
                "Shift right: 0.4 mm",
                "Shift up: -0.3 mm",
                "Rotation: 0.05°",
                "Scale horizontally: 1.0005",
            ],
        ),
    ] {
        let (h, _) = on_registration(duplex(), lang);
        for line in lines {
            assert!(has(&h, line), "{line}");
        }
    }
}

#[test]
fn readings_need_three_points() {
    let (mut h, _) = on_registration(duplex(), Lang::En);
    assert!(calculate_disabled(&h));
    for point in ['A', 'E', 'C'] {
        type_into(&mut h, &field(point, 'X'), "0.1");
        type_into(&mut h, &field(point, 'Y'), "0.1");
    }
    assert!(calculate_disabled(&h));
    assert!(has(
        &h,
        "The readings of an axis must not all lie on one line (A, E, C or B, E, D)."
    ));
    type_into(&mut h, &field('B', 'X'), "0.1");
    type_into(&mut h, &field('B', 'Y'), "0.1");
    assert!(!calculate_disabled(&h));
}

#[test]
fn calibrate_request() {
    let (mut h, probe) = on_registration(duplex(), Lang::En);
    for (point, axis, text) in [
        ('A', 'X', "0.4"),
        ('B', 'X', "0.2"),
        ('C', 'X', "-0.1"),
        ('A', 'Y', "0.3"),
        ('B', 'Y', "0"),
        ('D', 'Y', "1"),
    ] {
        type_into(&mut h, &field(point, axis), text);
    }
    press(&mut h, "Calculate");
    let reading = |point, x: Option<f64>, y: Option<f64>| RegistrationReading {
        point,
        x: x.map(Length::mm),
        y: y.map(Length::mm),
    };
    assert_eq!(
        calibrations(&probe),
        vec![vec![
            reading(RegistrationPoint::A, Some(0.4), Some(0.3)),
            reading(RegistrationPoint::B, Some(0.2), Some(0.0)),
            reading(RegistrationPoint::C, Some(-0.1), None),
            reading(RegistrationPoint::D, None, Some(1.0)),
        ]]
    );
}

fn computed() -> DuplexOffset {
    DuplexOffset {
        dx: Length::mm(0.1),
        dy: Length::mm(0.2),
        rotation: 0.01,
        scale_x: 1.001,
        scale_y: 0.999,
        shear: 0.0001,
    }
}

/// Fills in three points, calculates and returns once the answer is shown.
fn calculate(h: &mut Harness<'static, Shell>) {
    for point in ['A', 'B', 'C'] {
        type_into(h, &field(point, 'X'), "0.1");
        type_into(h, &field(point, 'Y'), "0.1");
    }
    press(h, "Calculate");
}

#[test]
fn apply_to_layout() {
    let (mut h, probe) = on_registration(duplex(), Lang::En);
    probe.answer_calibration_with(computed(), 0.02);
    calculate(&mut h);
    assert!(!has(&h, "A reading is probably swapped or wrong."));
    probe.clear();
    press(&mut h, "Apply to this layout");
    let sent = probe.requests();
    assert!(
        sent.iter().any(|r| matches!(
            r,
            Request::BeginTx { label: Some(label), if_revision: Some(_), .. }
                if *label == spork_session::Label::new("history-apply-registration")
        )),
        "{sent:?}"
    );
    let written = sent.iter().find_map(|r| match r {
        Request::Dispatch {
            command: Command::SetProperty { path, value },
            ..
        } if path.pointer == "/sheet/back_registration" => Some(value.clone()),
        _ => None,
    });
    assert_eq!(written, Some(serde_json::to_value(computed()).unwrap()));
    assert!(sent.iter().any(|r| matches!(r, Request::CommitTx { .. })));
}

#[test]
fn residual_warning() {
    for (lang, warning, calculate_label) in [
        (
            Lang::En,
            "A reading is probably swapped or wrong.",
            "Calculate",
        ),
        (
            Lang::De,
            "Wahrscheinlich ist eine Ablesung vertauscht oder falsch.",
            "Berechnen",
        ),
    ] {
        let (mut h, probe) = on_registration(duplex(), lang);
        probe.answer_calibration_with(computed(), 0.3);
        for point in ['A', 'B', 'C'] {
            for axis in ['X', 'Y'] {
                let name = match lang {
                    Lang::De => format!("Messpunkt {point}, {axis} in Millimetern"),
                    Lang::En => field(point, axis),
                };
                type_into(&mut h, &name, "0");
            }
        }
        assert!(!has(&h, warning));
        press(&mut h, calculate_label);
        assert!(has(&h, warning), "{warning}");
    }
}

#[test]
fn simplex_hint() {
    let hint = "The correction only affects sheets with a back of their own.";
    let (h, _) = on_registration(recording("cards-step-repeat"), Lang::En);
    assert!(!has(&h, hint));
    // The recording prints work and back: made one-sided, and turned, here.
    for style in [WorkStyle::Simplex, WorkStyle::WorkAndTurn] {
        let rec = with_layout("cards-step-repeat", |layout| {
            layout.sheet.work_style = style;
        });
        let (h, _) = on_registration(rec, Lang::En);
        assert!(has(&h, hint), "{style:?}");
    }
}

#[test]
fn ctrl_enter_calculates() {
    let (mut h, probe) = on_registration(duplex(), Lang::En);
    for point in ['A', 'B', 'C'] {
        type_into(&mut h, &field(point, 'X'), "0.1");
        type_into(&mut h, &field(point, 'Y'), "0.1");
    }
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.run_steps(8);
    assert_eq!(calibrations(&probe).len(), 1);
}

#[test]
fn save_in_the_press_offers_undo() {
    let reference = AssetRef::new(
        AssetKind::Press,
        AssetId::new("press.digital-32x45").expect("id"),
    );
    let Some(Asset::Press(mut press_asset)) =
        spork_library::Library::builtin().get(&reference).cloned()
    else {
        panic!("the press of the recording");
    };
    press_asset.back_registration = Some(computed());
    let saved = Request::SaveAsset {
        asset: Box::new(Asset::Press(press_asset)),
        layer: LibraryLayer::User,
    };
    let mut rec = duplex();
    rec.exchanges.push(Exchange {
        request: saved.clone(),
        result: Ok(Response::Done { revision: 1 }),
        events: Vec::new(),
    });
    let (mut h, probe) = rig_on_set(rec, Lang::En, |probe| probe.hold_assets(true));
    let ctx = h.ctx.clone();
    for call in [
        Invocation::with("window.workspace", json!({ "id": "impose" })),
        Invocation::with("window.panel", json!({ "panel": "registration" })),
    ] {
        h.state_mut().run(&ctx, &call);
    }
    h.run_steps(12);
    probe.answer_assets();
    probe.hold_assets(false);
    probe.answer_calibration_with(computed(), 0.0);
    h.run_steps(8);
    calculate(&mut h);
    press(&mut h, "Save in the press");
    assert!(probe.requests().contains(&saved), "{:?}", probe.requests());
    let toast = h.state().toasts().items().last().expect("a toast").clone();
    assert!(
        toast.text.contains("User copy of the press"),
        "{}",
        toast.text
    );
    // The built-in press is back once the user copy is gone.
    let undo = toast.action.expect("undo");
    assert_eq!(undo.label, "Undo");
    assert_eq!(
        undo.then,
        Out::Library(LibraryOp::Delete {
            reference,
            layer: LibraryLayer::User,
            done: "The previous version of the press is restored.".to_owned(),
        })
    );
}

#[test]
fn a_sheet_printed_with_another_correction_is_measured_again() {
    let rec = duplex();
    let effective = sheet_correction(&rec);
    let (mut h, probe) = on_registration(rec, Lang::En);
    let doc = h.state().active.expect("a document");
    let layout = h
        .state()
        .connection
        .state()
        .view(doc)
        .and_then(|v| v.active_layout)
        .expect("a layout");
    // The test sheet went out before the correction was changed.
    let (job, _) = h
        .state()
        .connection
        .state()
        .store_of(doc)
        .and_then(frame::job_of)
        .map(|(job, revision)| (job.clone(), revision))
        .expect("the job");
    let found = job
        .layouts
        .iter()
        .find(|l| l.id == layout)
        .expect("the layout");
    let press = found.sheet.press.as_ref().and_then(|id| {
        job.overrides.presses.get(id).cloned().or_else(|| {
            let reference = AssetRef::new(AssetKind::Press, id.clone());
            match h.state().connection.state().asset(&reference).flatten() {
                Some((Asset::Press(p), _)) => Some(p.clone()),
                _ => None,
            }
        })
    });
    let in_effect = crate::panels::registration::model::Printed::of(&job, found, press.as_ref());
    let sheet_now = in_effect.sheet.clone();
    let printed = crate::panels::registration::model::Printed {
        offset: DuplexOffset {
            dx: Length::pt(effective.dx.to_pt() + 3.0),
            ..effective
        },
        ..in_effect.clone()
    };
    let ctx = h.ctx.clone();
    crate::panels::registration::exported(&ctx, doc, layout, printed.clone(), None);
    h.run_steps(4);
    for point in ['A', 'B', 'C'] {
        type_into(&mut h, &field(point, 'X'), "0.1");
        type_into(&mut h, &field(point, 'Y'), "0.1");
    }
    // The session would compute against the correction in effect, not the printed one.
    assert!(calculate_disabled(&h));
    assert!(has(
        &h,
        "Print the test sheet again with the settings in effect first."
    ));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.run_steps(8);
    assert!(calibrations(&probe).is_empty());

    // A test sheet of another layout leaves this layout's record alone.
    let other = spork_model::LayoutId(uuid::Uuid::from_u128(0xfeed));
    crate::panels::registration::exported(&ctx, doc, other, printed.clone(), None);
    h.run_steps(4);
    assert!(calculate_disabled(&h));

    // Printed with the correction in effect but another sheet setup: the points are elsewhere.
    let mut resized = printed;
    resized.offset = effective;
    resized.sheet.work_style = WorkStyle::WorkAndTurn;
    crate::panels::registration::exported(&ctx, doc, layout, resized.clone(), None);
    h.run_steps(4);
    assert!(calculate_disabled(&h));

    // Printed with another back rotation of the output: the errors read in other directions.
    let mut turned = in_effect.clone();
    turned.output.back_rotation = Some(spork_model::output::BackRotation::R180);
    crate::panels::registration::exported(&ctx, doc, layout, turned, None);
    h.run_steps(4);
    assert!(calculate_disabled(&h));

    // Printed with what is in effect: calculating is possible.
    resized.sheet = sheet_now;
    crate::panels::registration::exported(&ctx, doc, layout, resized, None);
    h.run_steps(4);
    assert!(!calculate_disabled(&h));
}
