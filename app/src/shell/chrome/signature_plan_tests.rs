// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the panels "Signaturplan" and "Bundzuwachs" in the shell
//! (`docs/specs/ui/panels-domain.md` 6.8 and 7.8).

use egui::{Key, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use spork_geom::Length;
use spork_i18n::Lang;
use spork_model::EntityPath;
use spork_model::layout::CreepAmount;
use spork_session::{
    Command, DocId, Exchange, Label, Recording, Request, Response, Settings, SliceData, Units,
    ViewChange,
};

use super::settings_tests::{Probe, rig_on};
use super::tests::recording;
use super::*;

/// `rec` that accepts the start of a step named `label` at revision 1.
fn answering(mut rec: Recording, label: &str) -> Recording {
    rec.exchanges.push(Exchange {
        request: Request::BeginTx {
            doc: DocId(1),
            label: Some(Label::new(label)),
            if_revision: Some(1),
        },
        result: Ok(Response::Done { revision: 2 }),
        events: Vec::new(),
    });
    rec
}

/// `rec` with its job changed by `change`.
fn with_job(mut rec: Recording, change: impl FnOnce(&mut spork_model::Job)) -> Recording {
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Job { job },
            ..
        }) = &mut exchange.result
        {
            let mut changed = (**job).clone();
            change(&mut changed);
            **job = changed;
            return rec;
        }
    }
    panic!("a job slice");
}

/// The shell of `rec` on the workspace "Falzen" with `panel` in front.
fn on(rec: Recording, panel: &str, settings: Settings) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on(rec, Lang::En, settings);
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "folding" })),
    );
    h.run_steps(6);
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": panel })),
    );
    h.run_steps(16);
    probe.clear();
    (h, probe)
}

/// The values of the `set_property` commands sent for `pointer`.
fn sent(probe: &Probe, pointer: &str) -> Vec<Value> {
    probe
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::Dispatch {
                command: Command::SetProperty { path, value },
                ..
            } if path.pointer == pointer && matches!(path.target, EntityPath::Layout { .. }) => {
                Some(value)
            }
            _ => None,
        })
        .collect()
}

/// The labels of the steps that were begun.
fn begun(probe: &Probe) -> Vec<String> {
    probe
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::BeginTx {
                label: Some(label), ..
            } => Some(label.key),
            _ => None,
        })
        .collect()
}

/// The accessible names of the rows of the signature table.
fn rows(h: &Harness<'static, Shell>) -> Vec<String> {
    h.query_all_by_role(Role::ListBoxOption)
        .filter_map(|n| n.accesskit_node().label())
        .filter(|l| l.contains("signature "))
        .collect()
}

// --- 6.8 ---------------------------------------------------------------------------------------

#[test]
fn sigplan_rows() {
    // sig-auto-plan: one row per signature of the slice, in order, with the right blank count.
    let (h, _) = on(
        recording("sig-auto-plan"),
        "signature_plan",
        Settings::default(),
    );
    let names = rows(&h);
    assert_eq!(names.len(), 4, "{names:?}");
    for (i, (name, (scheme, pages))) in names
        .iter()
        .zip([
            ("Fold", "1–16"),
            ("Fold", "17–32"),
            ("Fold", "33–48"),
            ("Fold", "49–52"),
        ])
        .enumerate()
    {
        assert!(
            name.starts_with(&format!("Inhalt, signature {}: sheet {}", i + 1, i + 1)),
            "{name}"
        );
        assert!(name.contains(&format!("pages {pages}")), "{name} {scheme}");
        assert!(name.contains("blank 0"), "{name}");
    }
    // The last signature is smaller than the others: marked as text.
    assert!(names[3].ends_with(", small"), "{}", names[3]);
    assert!(!names[0].contains("small"), "{}", names[0]);
}

#[test]
fn sigplan_rows_count_the_blanks() {
    // Two blank pages at the end of the last signature: its row says so, the others do not.
    let mut rec = recording("sig-auto-plan");
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::SignaturePlan { signatures, .. },
            ..
        }) = &mut exchange.result
        {
            let last = signatures.last_mut().expect("a signature");
            last.pages[2] = None;
            last.pages[3] = None;
        }
    }
    let (h, _) = on(rec, "signature_plan", Settings::default());
    let names = rows(&h);
    assert!(names[3].contains("pages 49–50, blank 2"), "{}", names[3]);
    assert!(names[3].ends_with(", small, 2 blank pages"), "{}", names[3]);
    assert!(names[2].contains("blank 0"), "{}", names[2]);
}

#[test]
fn switch_to_manual() {
    // sig-auto-plan: "Fixed" writes the schemes of the table in order, as one step.
    let rec = answering(recording("sig-auto-plan"), "history-edit-signature-plan");
    let (mut h, probe) = on(rec, "signature_plan", Settings::default());
    h.get_by_role_and_label(Role::Button, "Fixed").click();
    h.run_steps(6);
    assert_eq!(begun(&probe), vec!["history-edit-signature-plan"]);
    assert_eq!(
        sent(&probe, "/generator/signature_plan"),
        vec![json!({
            "kind": "manual",
            "schemes": ["fold.f16", "fold.f16", "fold.f16", "fold.f4"],
        })]
    );
}

/// Opens the positions of blank pages and types `text` with Enter.
fn type_positions(h: &mut Harness<'static, Shell>, text: &str) {
    if h.query_by_role_and_label(Role::TextInput, "Positions")
        .is_none()
    {
        h.get_by_role_and_label(Role::Button, "At positions")
            .click();
        h.run_steps(4);
    }
    h.get_by_role_and_label(Role::TextInput, "Positions")
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.get_by_role_and_label(Role::TextInput, "Positions")
        .type_text(text);
    h.key_press(Key::Enter);
    h.run_steps(6);
}

#[test]
fn blanks_at() {
    let rec = answering(recording("sig-auto-plan"), "history-edit-signature-plan");
    let (mut h, probe) = on(rec, "signature_plan", Settings::default());
    // "4, x" sends nothing and shows the error at the field.
    type_positions(&mut h, "4, x");
    assert!(
        sent(&probe, "/generator/blanks").is_empty(),
        "{:?}",
        probe.requests()
    );
    assert!(begun(&probe).is_empty());
    assert!(
        h.query_by_label_contains("separated by commas").is_some(),
        "the error shows"
    );
    // "4, 8" sends the positions as one step.
    type_positions(&mut h, "4, 8");
    assert_eq!(
        sent(&probe, "/generator/blanks"),
        vec![json!({ "kind": "at", "positions": [4, 8] })]
    );
    assert_eq!(begun(&probe), vec!["history-edit-signature-plan"]);
}

#[test]
fn spine_row() {
    // book-perfect-cover: spine width and computed value in the unit of the settings.
    let (h, _) = on(
        recording("book-perfect-cover"),
        "signature_plan",
        Settings::default(),
    );
    assert!(
        h.query_by_label_contains("64 leaves, spine width 9.32 mm, computed 8.32 mm")
            .is_some(),
        "the spine in millimetres"
    );
    let (h, _) = on(
        recording("book-perfect-cover"),
        "signature_plan",
        Settings {
            units: Units::Pt,
            ..Settings::default()
        },
    );
    assert!(
        h.query_by_label_contains("spine width 26.42 pt, computed 23.58 pt")
            .is_some(),
        "the spine in points"
    );
}

#[test]
fn the_sheet_link_and_enter_show_the_sheet() {
    let (mut h, probe) = on(
        recording("sig-auto-plan"),
        "signature_plan",
        Settings::default(),
    );
    h.get_by_role_and_label(Role::Link, "Sheet 3")
        .click_accesskit();
    h.run_steps(4);
    let shown = |probe: &Probe| {
        probe
            .requests()
            .into_iter()
            .filter_map(|r| match r {
                Request::UpdateView {
                    change: ViewChange::Show { sheet, .. },
                    ..
                } => Some(sheet),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&probe), vec![2]);
    probe.clear();
    // The keyboard: the first row, one down, Enter.
    h.query_all_by_role(Role::ListBoxOption)
        .find(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l.starts_with("Inhalt, signature 1"))
        })
        .expect("the first row")
        .focus();
    h.run_steps(2);
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(4);
    assert_eq!(shown(&probe), vec![1]);
    probe.clear();
    // Up reaches the row above, which is drawn before the focused one.
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    h.key_press(Key::ArrowUp);
    h.run_steps(2);
    h.key_press(Key::ArrowUp);
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(4);
    assert_eq!(shown(&probe), vec![0]);
}

#[test]
fn a_layout_without_signatures_says_so() {
    let rec = with_job(recording("sig-auto-plan"), |job| {
        for layout in &mut job.layouts {
            layout.generator = serde_json::from_value(json!({
                "kind": "step_repeat",
                "slot_size": { "w": "100mm", "h": "100mm" },
            }))
            .expect("a step and repeat generator");
        }
    });
    let (h, _) = on(rec, "signature_plan", Settings::default());
    assert!(
        h.query_by_label_contains("belongs to signature layouts")
            .is_some()
    );
}

// --- 7.8 ---------------------------------------------------------------------------------------

#[test]
fn creep_method_shift() {
    // sig-creep: "From inside" with leaf 0 writes the whole method as one step.
    let rec = answering(recording("sig-creep"), "history-edit-creep");
    let (mut h, probe) = on(rec, "creep", Settings::default());
    h.get_by_role_and_label(Role::Button, "From inside").click();
    h.run_steps(6);
    assert_eq!(begun(&probe), vec!["history-edit-creep"]);
    assert_eq!(
        sent(&probe, "/creep/method"),
        vec![json!({ "kind": "shift", "zero_leaf": { "from": "inside", "index": 0 } })]
    );
}

#[test]
fn table_edit() {
    // sig-creep with a table of two values: a new value at depth 3 writes the whole list.
    let rec = with_job(
        answering(recording("sig-creep"), "history-edit-creep"),
        |job| {
            job.layouts[0].creep.amount = CreepAmount::Table {
                per_leaf: vec![Length::mm(0.1), Length::mm(0.2)],
            };
        },
    );
    let (mut h, probe) = on(rec, "creep", Settings::default());
    let field = |h: &Harness<'static, Shell>| {
        h.query_all_by_role(Role::TextInput)
            .find(|n| n.accesskit_node().label().as_deref() == Some("Amount at depth 3"))
            .is_some()
    };
    assert!(field(&h), "a row for the next depth");
    h.query_all_by_role(Role::TextInput)
        .find(|n| n.accesskit_node().label().as_deref() == Some("Amount at depth 3"))
        .expect("the field")
        .click();
    h.run_steps(2);
    h.query_all_by_role(Role::TextInput)
        .find(|n| n.accesskit_node().label().as_deref() == Some("Amount at depth 3"))
        .expect("the field")
        .type_text("0.35");
    h.key_press(Key::Enter);
    h.run_steps(6);
    assert_eq!(begun(&probe), vec!["history-edit-creep"]);
    let expected = serde_json::to_value(vec![Length::mm(0.1), Length::mm(0.2), Length::mm(0.35)])
        .expect("a list");
    assert_eq!(sent(&probe, "/creep/amount/per_leaf"), vec![expected]);
}

#[test]
fn range_fallback() {
    // sig-creep without creep_details: outside and inside of each signature from creep_range.
    let (h, _) = on(recording("sig-creep"), "creep", Settings::default());
    for (n, outside, inside) in [(1, "0", "0.1"), (2, "0.2", "0.3"), (4, "0.6", "0.7")] {
        let name =
            format!("Inhalt, signature {n}, sheet {n}: outside {outside} mm, inside {inside} mm");
        assert!(h.query_by_label(&name).is_some(), "{name}");
    }
}

#[test]
fn calibration_waits_for_the_engine() {
    // The calibration needs creep_calibrate (PD9): greyed.
    let (h, _) = on(recording("sig-creep"), "creep", Settings::default());
    assert!(
        h.get_by_role_and_label(Role::Button, "Compute factor")
            .accesskit_node()
            .is_disabled()
    );
}

#[test]
fn without_paper_there_is_no_creep() {
    let rec = with_job(recording("sig-creep"), |job| {
        job.layouts[0].sheet.paper = None;
        for product in &mut job.products {
            for part in &mut product.parts {
                part.paper = None;
            }
        }
    });
    let (h, _) = on(rec, "creep", Settings::default());
    assert!(
        h.query_by_label("No creep without a paper thickness")
            .is_some()
    );
    assert!(
        h.query_by_role_and_label(Role::Link, "Choose the paper in the inspector")
            .is_some()
    );
}

#[test]
fn the_fixed_list_orders_with_alt_arrows_and_removes_with_delete() {
    let rec = with_job(
        answering(recording("sig-auto-plan"), "history-edit-signature-plan"),
        |job| {
            if let spork_model::Generator::Signature { signature_plan, .. } =
                &mut job.layouts[0].generator
            {
                *signature_plan = serde_json::from_value(json!({
                    "kind": "manual",
                    "schemes": ["fold.f16", "fold.f16", "fold.f16", "fold.f4"],
                }))
                .expect("a plan");
            }
        },
    );
    let (mut h, probe) = on(rec, "signature_plan", Settings::default());
    let entry = |h: &Harness<'static, Shell>, prefix: &str| {
        h.query_all_by_role(Role::Button)
            .find(|n| {
                n.accesskit_node()
                    .label()
                    .is_some_and(|l| l.starts_with(prefix))
            })
            .map(|n| n.accesskit_node().label().unwrap_or_default())
    };
    let last = entry(&h, "4. ").expect("the fourth entry");
    h.get_by_role_and_label(Role::Button, &last).focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::ALT, Key::ArrowUp);
    h.run_steps(6);
    // The keyboard follows the entry to its new place.
    let focused = h
        .query_all_by_role(Role::Button)
        .find(|n| n.accesskit_node().is_focused())
        .and_then(|n| n.accesskit_node().label())
        .unwrap_or_default();
    assert!(focused.starts_with("3. "), "{focused}");
    assert_eq!(
        sent(&probe, "/generator/signature_plan"),
        vec![json!({
            "kind": "manual",
            "schemes": ["fold.f16", "fold.f16", "fold.f4", "fold.f16"],
        })]
    );
    probe.clear();
    h.get_by_role_and_label(Role::Button, &last).focus();
    h.run_steps(2);
    h.key_press(Key::Delete);
    h.run_steps(6);
    assert_eq!(
        sent(&probe, "/generator/signature_plan"),
        vec![json!({
            "kind": "manual",
            "schemes": ["fold.f16", "fold.f16", "fold.f16"],
        })]
    );
}

#[test]
fn a_drag_on_the_zero_leaf_writes_its_end_value() {
    // sig-creep: shift from outside, leaf 0. A drag to the right writes the dragged index once.
    let rec = answering(recording("sig-creep"), "history-edit-creep");
    let (mut h, probe) = on(rec, "creep", Settings::default());
    let rect = h
        .get_by_role_and_label(Role::SpinButton, "Leaf (from 0)")
        .rect();
    gesture_tests::drag(
        &mut h,
        rect.center(),
        rect.center() + egui::vec2(60.0, 0.0),
        12,
    );
    h.run_steps(6);
    let sent = sent(&probe, "/creep/method");
    assert_eq!(sent.len(), 1, "{:?}", probe.requests());
    assert_eq!(sent[0]["zero_leaf"]["from"], json!("outside"));
    assert!(
        sent[0]["zero_leaf"]["index"]
            .as_u64()
            .is_some_and(|i| i > 0),
        "{sent:?}"
    );
}

#[test]
fn the_spine_link_selects_its_product_in_a_job_of_several() {
    // book-perfect-cover with a second product and a spine warning at product 02: the link
    // selects product 02 before the inspector shows its product tab.
    let product = spork_model::ProductId::from(uuid::Uuid::from_u128(2));
    let mut rec = with_job(recording("book-perfect-cover"), |job| {
        let mut other = job.products[0].clone();
        other.id = spork_model::ProductId::from(uuid::Uuid::from_u128(0x99));
        other.name = "Beilage".into();
        other.parts = Default::default();
        job.products.push_back(other);
    });
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Issues { issues, .. },
            ..
        }) = &mut exchange.result
        {
            issues.push(spork_model::Issue::new(
                spork_model::IssueCode::SpineWidthMismatch,
                spork_model::IssueLoc::Product { id: product },
            ));
        }
    }
    let (mut h, probe) = on(rec, "signature_plan", Settings::default());
    h.get_by_role_and_label(Role::Link, "Show in the inspector")
        .click_accesskit();
    h.run_steps(4);
    let selected: Vec<_> = probe
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::UpdateView {
                change: ViewChange::Select { items, .. },
                ..
            } => Some(items),
            _ => None,
        })
        .collect();
    assert_eq!(
        selected,
        vec![vec![spork_session::SelectionItem::Product { id: product }]]
    );
}

#[test]
fn a_layout_without_a_list_of_parts_takes_every_part() {
    // The engine plans every part of the job on a layout with an empty list of parts: the spine
    // shows, and the creep panel finds the paper of the parts.
    let rec = with_job(recording("book-perfect-cover"), |job| {
        for layout in &mut job.layouts {
            layout.parts = Default::default();
        }
    });
    let (h, _) = on(rec, "signature_plan", Settings::default());
    assert!(
        h.query_by_label_contains("64 leaves, spine width 9.32 mm")
            .is_some()
    );
    let rec = with_job(recording("sig-creep"), |job| {
        let paper = job.layouts[0]
            .sheet
            .paper
            .take()
            .expect("the sheet names a paper");
        job.layouts[0].parts = Default::default();
        for product in &mut job.products {
            for part in &mut product.parts {
                part.paper = Some(paper.clone());
            }
        }
    });
    let (h, _) = on(rec, "creep", Settings::default());
    assert!(
        h.query_by_label("No creep without a paper thickness")
            .is_none()
    );
}

/// The field of the creep table at `depth`, by its accessible name.
fn depth_field<'a>(h: &'a Harness<'static, Shell>, depth: usize) -> egui_kittest::Node<'a> {
    let name = format!("Amount at depth {depth}");
    h.query_all_by_role(Role::TextInput)
        .find(|n| n.accesskit_node().label().as_deref() == Some(name.as_str()))
        .expect("the field")
}

#[test]
fn a_click_elsewhere_commits_a_creep_value_and_escape_drops_it() {
    let rec = with_job(
        answering(recording("sig-creep"), "history-edit-creep"),
        |job| {
            job.layouts[0].creep.amount = CreepAmount::Table {
                per_leaf: vec![Length::mm(0.1), Length::mm(0.2)],
            };
        },
    );
    let (mut h, probe) = on(rec, "creep", Settings::default());
    // Escape drops the typed value.
    depth_field(&h, 3).click();
    h.run_steps(2);
    depth_field(&h, 3).type_text("0.5");
    h.key_press(Key::Escape);
    h.run_steps(6);
    assert!(sent(&probe, "/creep/amount/per_leaf").is_empty());
    // A click on another field commits it.
    depth_field(&h, 3).click();
    h.run_steps(2);
    depth_field(&h, 3).type_text("0.35");
    h.run_steps(2);
    depth_field(&h, 1).click();
    h.run_steps(6);
    let expected = serde_json::to_value(vec![Length::mm(0.1), Length::mm(0.2), Length::mm(0.35)])
        .expect("a list");
    assert_eq!(sent(&probe, "/creep/amount/per_leaf"), vec![expected]);
}
