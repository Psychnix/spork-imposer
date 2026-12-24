// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the panel "Statistik & Kosten" in the shell (`docs/specs/ui/panels-domain.md` 12.8).

use egui::{Event, OutputCommand, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use spork_geom::DecimalStyle;
use spork_i18n::Lang;
use spork_model::imposed::JobStats;
use spork_session::{
    DocId, Event as SessionEvent, Recording, Response, Settings, SliceData, TaskOutcome, TaskSpec,
};

use super::core_panel_tests::started;
use super::settings_tests::{Probe, rig_on};
use super::tests::recording;
use super::*;
use crate::panels::stats::model::{percent, square_metres};

/// The shell of `rec` with the panel in front.
fn on_stats(rec: Recording, lang: Lang) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on(rec, lang, Settings::default());
    let ctx = h.ctx.clone();
    for call in [
        Invocation::with("window.workspace", json!({ "id": "impose" })),
        Invocation::with("window.panel", json!({ "panel": "stats" })),
    ] {
        h.state_mut().run(&ctx, &call);
    }
    h.run_steps(12);
    (h, probe)
}

fn stats_of(rec: &Recording) -> JobStats {
    rec.exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice {
                data: SliceData::Stats { stats },
                ..
            }) => Some(*stats),
            _ => None,
        })
        .expect("the figures of the job")
}

fn has(h: &Harness<'static, Shell>, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}

/// The text the last frames copied to the clipboard.
fn copied(h: &mut Harness<'static, Shell>) -> Option<String> {
    for _ in 0..4 {
        h.step();
        let text = h
            .output()
            .platform_output
            .commands
            .iter()
            .find_map(|c| match c {
                OutputCommand::CopyText(text) => Some(text.clone()),
                _ => None,
            });
        if text.is_some() {
            return text;
        }
    }
    None
}

#[test]
fn stats_figures() {
    let stats = stats_of(&recording("booklet-saddle-16"));
    for (lang, style, names) in [
        (
            Lang::De,
            DecimalStyle::Comma,
            [
                "Bögen",
                "Platten",
                "Bedruckte Seiten",
                "Bogenausnutzung",
                "Abfallfläche",
                "Schnitte",
                "Vakatseiten",
                "Falzbögen",
            ],
        ),
        (
            Lang::En,
            DecimalStyle::Point,
            [
                "Sheets",
                "Plates",
                "Printed sides",
                "Sheet utilisation",
                "Waste area",
                "Cuts",
                "Blank pages",
                "Signatures",
            ],
        ),
    ] {
        let (h, _) = on_stats(recording("booklet-saddle-16"), lang);
        let values = [
            stats.sheets.to_string(),
            stats.plates.to_string(),
            stats.sides.to_string(),
            percent(stats.utilization, style),
            square_metres(stats.waste_area, style),
            stats.cuts.to_string(),
            stats.blank_pages.to_string(),
            stats.signatures.to_string(),
        ];
        for (name, value) in names.iter().zip(&values) {
            let row = format!("{name}: {value}");
            assert!(has(&h, &row), "{row}");
        }
    }
}

#[test]
fn the_utilisation_has_one_decimal_in_each_language() {
    // The figures of the spec (12.8 test 1), put into the answer of the recording.
    let with_share = || {
        let mut rec = recording("booklet-saddle-16");
        for exchange in &mut rec.exchanges {
            if let Ok(Response::Slice {
                data: SliceData::Stats { stats },
                ..
            }) = &mut exchange.result
            {
                stats.utilization = 0.873;
            }
        }
        rec
    };
    let (h, _) = on_stats(with_share(), Lang::De);
    assert!(has(&h, "Bogenausnutzung: 87,3 %"));
    let (h, _) = on_stats(with_share(), Lang::En);
    assert!(has(&h, "Sheet utilisation: 87.3%"));
}

#[test]
fn run_lengths() {
    let rec = recording("nup-2x2-duplex");
    let sheets = rec
        .exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice {
                data: SliceData::Imposed { sheets },
                ..
            }) => Some(sheets.clone()),
            _ => None,
        })
        .expect("the sheets");
    let total: u64 = sheets.iter().map(|s| s.run_length).sum();
    let (h, _) = on_stats(rec, Lang::En);
    let suffix = format!(", Total: {total}");
    assert!(
        h.query_all_by_label_contains(", Total: ").any(|node| {
            let text = node.accesskit_node();
            text.label()
                .or_else(|| text.value())
                .is_some_and(|l| l.ends_with(&suffix))
        }),
        "{suffix}"
    );
    assert!(has(&h, "Total: –"), "no costs without PD8");
}

/// What the planning of the recording `suggestions` answered.
fn answer() -> Value {
    recording("suggestions")
        .exchanges
        .iter()
        .flat_map(|e| e.events.iter())
        .find_map(|event| match event {
            SessionEvent::TaskFinished {
                outcome: TaskOutcome::Done { result, .. },
                ..
            } => result.clone(),
            _ => None,
        })
        .expect("the answer of the planning")
}

#[test]
fn compare_starts_suggest() {
    let rec = recording("suggestions");
    let part = rec
        .exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice {
                data: SliceData::Products { products },
                ..
            }) => products.first().and_then(|p| p.parts.front()).map(|p| p.id),
            _ => None,
        })
        .expect("a part");
    let (mut h, probe) = on_stats(rec, Lang::En);
    probe.answer_suggest_with(answer());
    probe.clear();
    h.get_by_role_and_label(Role::Button, "Compare")
        .click_accesskit();
    h.run_steps(12);
    let tasks = started(&probe);
    let [TaskSpec::Suggest { doc, request }] = &tasks[..] else {
        panic!("one suggest task: {tasks:?}");
    };
    assert_eq!(*doc, DocId(1));
    assert_eq!(request.part, part);
    assert_eq!(request.top, 3);
    for number in 1..=3 {
        let prefix = format!("Suggestion {number}, Cost index: ");
        assert!(
            h.query_all_by_label_contains(&prefix).next().is_some(),
            "row {number}"
        );
    }
    assert!(!has(&h, "Suggestion 4, Cost index: 100"));
}

#[test]
fn the_figures_are_copied_by_button_command_and_keyboard() {
    let stats = stats_of(&recording("booklet-saddle-16"));
    let (mut h, _) = on_stats(recording("booklet-saddle-16"), Lang::En);
    let first = format!("Sheets\t{}\n", stats.sheets);
    h.get_by_role_and_label(Role::Button, "Copy")
        .click_accesskit();
    let text = copied(&mut h).expect("the button copies");
    assert!(text.starts_with(&first), "{text}");
    assert!(text.contains("Layout\tSheets\t"), "{text}");

    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::new("panel.stats.copy"));
    assert_eq!(copied(&mut h), Some(text.clone()), "the command copies");

    h.get_by_role_and_label(Role::Unknown, "Statistics and costs")
        .focus();
    h.run_steps(3);
    h.event(Event::Copy);
    assert_eq!(copied(&mut h), Some(text.clone()), "Ctrl+C copies");

    // Backends that send Ctrl+C as a key: the shortcut `edit.copy` leaves it to the panel. The
    // event goes into the next frame's input, so `copied` sees the frame that copies.
    h.input_mut().events.push(Event::Key {
        key: egui::Key::C,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    });
    assert_eq!(copied(&mut h), Some(text), "Ctrl+C as a key copies");
}
