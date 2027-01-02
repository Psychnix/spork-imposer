// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the panel "Falzschema-Editor" in the shell (`docs/specs/ui/panels-domain.md` 4.8).
//! The tests 5 and 7 run on the final state of `simulate` until the session gives single fold
//! steps (`engine-backlog.md` E2).

use std::path::Path;

use egui::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use spork_engine::fold::{SpineSide, simulate};
use spork_i18n::Lang;
use spork_model::marks::{FoldPosition, FoldScheme};
use spork_model::{Asset, AssetKind, AssetRef, EntityPath, Generator, Job, ProductId};
use spork_session::{
    AssetInfo, Command, DocId, Exchange, Label, LibraryLayer, Recording, Request, Response,
    SelectionItem, Settings, SliceData, ViewState,
};

use super::settings_tests::{Probe, rig_on};
use super::tests::recording;
use super::*;

/// The fold schemes of the library.
const FOLDS: [&str; 9] = [
    "fold.cross-16",
    "fold.cross-32",
    "fold.cross-8",
    "fold.gate-8",
    "fold.roll-6",
    "fold.roll-8",
    "fold.single-4",
    "fold.zigzag-6",
    "fold.zigzag-8",
];

/// A built-in fold scheme as the session gives it.
fn builtin(id: &str) -> FoldScheme {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../resources/library/folds")
        .join(format!("{id}.json"));
    let value: Value =
        serde_json::from_str(&std::fs::read_to_string(file).expect("fold file")).expect("json");
    serde_json::from_value(value["fold_scheme"].clone()).expect("a fold scheme")
}

/// `rec` with the fold schemes of the library listed and loadable.
fn with_library(mut rec: Recording) -> Recording {
    let schemes: Vec<FoldScheme> = FOLDS.iter().map(|id| builtin(id)).collect();
    rec.exchanges.retain(|e| {
        !matches!(
            &e.request,
            Request::ListAssets {
                kind: AssetKind::FoldScheme,
                ..
            } | Request::GetAsset { .. }
        )
    });
    rec.exchanges.push(Exchange {
        request: Request::ListAssets {
            kind: AssetKind::FoldScheme,
            query: None,
            layer: None,
        },
        result: Ok(Response::Assets {
            items: schemes
                .iter()
                .map(|s| AssetInfo {
                    reference: AssetRef::new(AssetKind::FoldScheme, s.id.clone()),
                    layer: LibraryLayer::Builtin,
                    name: s.name.clone(),
                    hidden: false,
                    writable: false,
                })
                .collect(),
        }),
        events: Vec::new(),
    });
    for scheme in schemes {
        rec.exchanges.push(Exchange {
            request: Request::GetAsset {
                reference: AssetRef::new(AssetKind::FoldScheme, scheme.id.clone()),
            },
            result: Ok(Response::Asset {
                asset: Box::new(Asset::FoldScheme(scheme)),
                layer: LibraryLayer::Builtin,
            }),
            events: Vec::new(),
        });
    }
    rec
}

/// `rec` with its job changed by `change`.
fn with_job(mut rec: Recording, change: impl FnOnce(&mut Job)) -> Recording {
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

/// `rec` whose view selects `items`.
fn with_selection(mut rec: Recording, items: &[SelectionItem]) -> Recording {
    for exchange in &mut rec.exchanges {
        if let Ok(Response::View { view }) = &mut exchange.result {
            *view = ViewState {
                selection: items.to_vec(),
                ..view.clone()
            };
        }
    }
    rec
}

/// `rec` with an answer for a change of a scheme named `name`.
fn answering_edit(mut rec: Recording, name: &str) -> Recording {
    rec.exchanges.push(Exchange {
        request: Request::BeginTx {
            doc: DocId(1),
            label: Some(Label::new("history-edit-fold-scheme").arg("name", name)),
            if_revision: None,
        },
        result: Ok(Response::Done { revision: 1 }),
        events: Vec::new(),
    });
    rec
}

/// The layout of `booklet-saddle-16` points at `scheme`, and the job has no copies.
fn booklet_on(scheme: &str) -> Recording {
    let id = spork_model::AssetId::new(scheme).expect("an id");
    with_library(with_job(recording("booklet-saddle-16"), |job| {
        job.overrides.fold_schemes.clear();
        for layout in &mut job.layouts {
            if let Generator::Signature { scheme, .. } = &mut layout.generator {
                *scheme = id.clone();
            }
        }
    }))
}

/// The shell of a recording on the workspace "Falzen" with the panel in front.
fn on_folds(rec: Recording) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "folding" })),
    );
    h.run_steps(6);
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": "fold_editor" })),
    );
    h.run_steps(16);
    (h, probe)
}

fn click(h: &mut Harness<'static, Shell>, role: Role, label: &str) {
    h.get_by_role_and_label(role, label).click_accesskit();
    h.run_steps(6);
}

/// What the session got as `set_property`, in order: target, pointer, value.
fn set_properties(probe: &Probe) -> Vec<(EntityPath, String, Value)> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::Dispatch {
                command: Command::SetProperty { path, value },
                ..
            } => Some((path.target, path.pointer, value)),
            _ => None,
        })
        .collect()
}

/// The names of the rows of the catalog that are drawn.
fn catalog(h: &Harness<'static, Shell>) -> Vec<String> {
    let list = h.get_by_role_and_label(Role::List, "Catalog of fold schemes");
    list.query_all_by_role(Role::Button)
        .filter_map(|n| n.accesskit_node().label())
        .collect()
}

/// Opens the direction list of the first fold. A click on a list that was open before can
/// close the stale one first, so it clicks again until the choices show.
fn open_direction(h: &mut Harness<'static, Shell>) {
    for _ in 0..2 {
        let group = h.get_by_role_and_label(Role::Group, "Fold 1");
        group
            .get_by_role_and_label(Role::ComboBox, "Direction")
            .click_accesskit();
        h.run_steps(6);
        if h.query_by_label("mountain fold").is_some() {
            return;
        }
    }
}

#[test]
fn catalog_filter_shows_only_schemes_of_the_chosen_page_count() {
    let (mut h, _probe) = on_folds(booklet_on("fold.cross-8"));
    assert!(catalog(&h).len() > 1, "{:?}", catalog(&h));
    click(&mut h, Role::ComboBox, "Pages");
    click(&mut h, Role::Button, "16");
    let rows = catalog(&h);
    assert_eq!(rows, ["Cross fold, 16 pages"], "{rows:?}");
}

#[test]
fn apply_scheme_sets_the_scheme_of_the_layout() {
    let (mut h, probe) = on_folds(booklet_on("fold.cross-8"));
    click(&mut h, Role::Button, "Cross fold, 16 pages");
    probe.clear();
    click(&mut h, Role::Button, "Apply");
    let sent = set_properties(&probe);
    assert_eq!(sent.len(), 1, "{sent:?}");
    let (target, pointer, value) = &sent[0];
    assert!(matches!(target, EntityPath::Layout { .. }), "{target:?}");
    assert_eq!(pointer, "/generator/scheme");
    assert_eq!(value, &json!("fold.cross-16"));
}

#[test]
fn first_edit_copies_the_library_scheme_into_the_job_and_points_the_layout_at_it() {
    let rec = answering_edit(booklet_on("fold.cross-16"), "Cross fold, 16 pages (job)");
    let (mut h, probe) = on_folds(rec);
    probe.clear();
    let group = h.get_by_role_and_label(Role::Group, "Fold 1");
    group
        .get_by_role_and_label(Role::ComboBox, "Direction")
        .click_accesskit();
    h.run_steps(6);
    click(&mut h, Role::Button, "valley fold");
    let begun = probe.requests().into_iter().find_map(|r| match r {
        Request::BeginTx { label, .. } => label,
        _ => None,
    });
    assert_eq!(
        begun.map(|l| l.key),
        Some("history-edit-fold-scheme".to_owned())
    );
    let sent = set_properties(&probe);
    let pointers: Vec<&str> = sent.iter().map(|(_, p, _)| p.as_str()).collect();
    assert_eq!(
        pointers,
        [
            "/overrides/fold_schemes/job.fold.cross-16",
            "/generator/scheme"
        ],
        "{sent:?}"
    );
    let copy: FoldScheme = serde_json::from_value(sent[0].2.clone()).expect("a scheme");
    assert_eq!(copy.id.as_str(), "job.fold.cross-16");
    assert_eq!(copy.name, "Cross fold, 16 pages (job)");
    assert_eq!(
        copy.folds[0].direction,
        spork_model::marks::FoldDirection::Over
    );
    assert_eq!(sent[1].2, json!("job.fold.cross-16"));
}

#[test]
fn edit_after_the_copy_arrived_changes_the_copy_and_makes_no_second_one() {
    let rec = answering_edit(booklet_on("fold.cross-16"), "Cross fold, 16 pages (job)");
    let mut job = None;
    let rec = with_job(rec, |j| job = Some(j.clone()));
    let (mut h, probe) = on_folds(rec);
    // The library scheme is chosen in the catalog, then changed: the job gets a copy.
    click(&mut h, Role::Button, "● Cross fold, 16 pages");
    open_direction(&mut h);
    click(&mut h, Role::Button, "valley fold");
    let sent = set_properties(&probe);
    let copy: FoldScheme = serde_json::from_value(sent[0].2.clone()).expect("a scheme");
    // The session took the change: the job holds the copy and the layout names it.
    let mut job = job.expect("a job");
    job.overrides
        .fold_schemes
        .insert(copy.id.clone(), copy.clone());
    for layout in &mut job.layouts {
        if let Generator::Signature { scheme, .. } = &mut layout.generator {
            *scheme = copy.id.clone();
        }
    }
    probe.answer_job_with(2, job);
    probe.job_changed(
        DocId(1),
        2,
        spork_session::Changes {
            meta: true,
            ..spork_session::Changes::default()
        },
    );
    h.run_steps(8);
    probe.clear();
    open_direction(&mut h);
    click(&mut h, Role::Button, "mountain fold");
    let sent = set_properties(&probe);
    let pointers: Vec<&str> = sent.iter().map(|(_, p, _)| p.as_str()).collect();
    assert_eq!(
        pointers,
        ["/overrides/fold_schemes/job.fold.cross-16"],
        "{sent:?}"
    );
}

#[test]
fn second_edit_changes_the_copy_in_the_job_in_place() {
    let mut copy = builtin("fold.cross-16");
    copy.id = spork_model::AssetId::new("job.fold.cross-16").expect("an id");
    copy.name = "Cross fold, 16 pages (job)".to_owned();
    let rec = with_job(booklet_on("job.fold.cross-16"), |job| {
        job.overrides
            .fold_schemes
            .insert(copy.id.clone(), copy.clone());
    });
    let rec = answering_edit(rec, "Cross fold, 16 pages (job)");
    let (mut h, probe) = on_folds(rec);
    probe.clear();
    let group = h.get_by_role_and_label(Role::Group, "Fold 1");
    group
        .get_by_role_and_label(Role::ComboBox, "Direction")
        .click_accesskit();
    h.run_steps(6);
    click(&mut h, Role::Button, "valley fold");
    let sent = set_properties(&probe);
    let pointers: Vec<&str> = sent.iter().map(|(_, p, _)| p.as_str()).collect();
    assert_eq!(
        pointers,
        ["/overrides/fold_schemes/job.fold.cross-16"],
        "{sent:?}"
    );
}

#[test]
fn plano_matches_the_simulation_of_the_scheme() {
    let (h, _probe) = on_folds(booklet_on("fold.cross-16"));
    let scheme = builtin("fold.cross-16");
    let layout = simulate(&scheme, SpineSide::Left).expect("a fold layout");
    let sheet = h.get_by_role_and_label(Role::Table, "Flat sheet");
    let names: Vec<String> = sheet
        .query_all_by_role(Role::Label)
        .filter_map(|n| n.accesskit_node().value())
        .collect();
    let side = |q: spork_geom::Quadrant| match q {
        spork_geom::Quadrant::R0 => "top",
        spork_geom::Quadrant::R90 => "right",
        spork_geom::Quadrant::R180 => "bottom",
        spork_geom::Quadrant::R270 => "left",
    };
    for row in 0..layout.grid.rows {
        for col in 0..layout.grid.cols {
            let cell = layout.front_at(col, row);
            let prefix = format!("Page {}, head {},", cell.folio, side(cell.head));
            assert!(
                names.iter().any(|n| n.starts_with(&prefix)),
                "{prefix} in {names:?}"
            );
        }
    }
    assert_eq!(names.len(), layout.front.len(), "{names:?}");
}

#[test]
fn folded_product_in_the_selection_is_the_target() {
    let product = ProductId::from(uuid::Uuid::from_u128(2));
    let rec = with_selection(
        with_library(recording("folded-flyer-6")),
        &[SelectionItem::Product { id: product }],
    );
    let (mut h, probe) = on_folds(rec);
    click(&mut h, Role::Button, "Gate fold, 8 pages");
    probe.clear();
    click(&mut h, Role::Button, "Apply");
    let sent = set_properties(&probe);
    assert_eq!(sent.len(), 1, "{sent:?}");
    let (target, pointer, value) = &sent[0];
    assert_eq!(target, &EntityPath::Product { id: product });
    assert_eq!(pointer, "/kind/fold");
    assert_eq!(value, &json!("fold.gate-8"));
}

#[test]
fn fold_error_shows_its_text_and_the_last_valid_sheet_in_grey() {
    let mut good = builtin("fold.single-4");
    good.id = spork_model::AssetId::new("job.fold.single-4").expect("an id");
    let mut broken = good.clone();
    // The fold lies at a third of a sheet of two cells: not between two cells.
    broken.folds[0].at = FoldPosition::Fraction { value: 0.3 };
    let mut job = None;
    let rec = with_job(booklet_on("job.fold.single-4"), |j| {
        j.overrides
            .fold_schemes
            .insert(good.id.clone(), good.clone());
        job = Some(j.clone());
    });
    let (mut h, probe) = on_folds(rec);
    assert!(
        h.query_by_label_contains("does not lie between two cells")
            .is_none()
    );
    // The scheme changes under the panel.
    let mut job = job.expect("a job");
    job.overrides.fold_schemes.insert(broken.id.clone(), broken);
    probe.answer_job_with(2, job);
    probe.job_changed(
        DocId(1),
        2,
        spork_session::Changes {
            meta: true,
            ..spork_session::Changes::default()
        },
    );
    h.run_steps(8);
    // The editor and the 3D preview beside it both say why.
    assert_eq!(
        h.query_all_by_label("Fold 1 does not lie between two cells.")
            .count(),
        2
    );
    // The last valid sheet stays: its two cells are still there.
    let sheet = h.get_by_role_and_label(Role::Table, "Flat sheet");
    assert_eq!(sheet.query_all_by_role(Role::Label).count(), 2);
}

#[test]
fn back_side_shows_the_back_cells_in_their_own_order() {
    let (mut h, _probe) = on_folds(booklet_on("fold.single-4"));
    let scheme = builtin("fold.single-4");
    let layout = simulate(&scheme, SpineSide::Left).expect("a fold layout");
    click(&mut h, Role::Button, "Back");
    let sheet = h.get_by_role_and_label(Role::Table, "Flat sheet");
    // The cells from left to right on screen.
    let mut cells: Vec<(f32, String)> = sheet
        .query_all_by_role(Role::Label)
        .filter_map(|n| Some((n.rect().left(), n.accesskit_node().value()?)))
        .collect();
    cells.sort_by(|a, b| a.0.total_cmp(&b.0));
    let shown: Vec<String> = cells
        .iter()
        .map(|(_, n)| n.split(',').next().unwrap_or_default().to_owned())
        .collect();
    let expected: Vec<String> = (0..layout.grid.cols)
        .map(|col| format!("Page {}", layout.back_at(col, 0).folio))
        .collect();
    assert_eq!(shown, expected);
}

#[test]
fn a_smaller_grid_shows_the_last_valid_sheet_with_its_own_grid() {
    let mut good = builtin("fold.single-4");
    good.id = spork_model::AssetId::new("job.fold.single-4").expect("an id");
    let mut broken = good.clone();
    // One column fewer: the pages no longer match, and the grid is smaller than the last one.
    broken.grid.cols = 1;
    let mut job = None;
    let rec = with_job(booklet_on("job.fold.single-4"), |j| {
        j.overrides
            .fold_schemes
            .insert(good.id.clone(), good.clone());
        job = Some(j.clone());
    });
    let (mut h, probe) = on_folds(rec);
    let mut job = job.expect("a job");
    job.overrides.fold_schemes.insert(broken.id.clone(), broken);
    probe.answer_job_with(2, job);
    probe.job_changed(
        DocId(1),
        2,
        spork_session::Changes {
            meta: true,
            ..spork_session::Changes::default()
        },
    );
    h.run_steps(8);
    let sheet = h.get_by_role_and_label(Role::Table, "Flat sheet");
    assert_eq!(sheet.query_all_by_role(Role::Label).count(), 2);
}

#[test]
fn a_fold_can_be_added_while_the_scheme_misses_one() {
    let mut copy = builtin("fold.single-4");
    copy.id = spork_model::AssetId::new("job.fold.single-4").expect("an id");
    copy.name = "Einbruch (job)".to_owned();
    // Without its fold the scheme does not simulate: the sheet has no lines to click.
    copy.folds.clear();
    copy.spine_fold_index = None;
    let rec = with_job(booklet_on("job.fold.single-4"), |job| {
        job.overrides
            .fold_schemes
            .insert(copy.id.clone(), copy.clone());
    });
    let rec = answering_edit(rec, "Einbruch (job)");
    let (mut h, probe) = on_folds(rec);
    assert!(
        h.query_by_role_and_label(Role::Table, "Flat sheet")
            .is_none()
    );
    probe.clear();
    click(&mut h, Role::Button, "Add fold …");
    click(&mut h, Role::Button, "Add");
    let sent = set_properties(&probe);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].1, "/overrides/fold_schemes/job.fold.single-4");
    let scheme: FoldScheme = serde_json::from_value(sent[0].2.clone()).expect("a scheme");
    assert_eq!(scheme.folds.len(), 1);
    assert_eq!(scheme.folds[0].axis, spork_model::marks::FoldAxis::V);
    assert_eq!(
        scheme.folds[0].at,
        FoldPosition::Fraction { value: 0.5 },
        "{scheme:?}"
    );
}

#[test]
fn a_rename_as_the_first_edit_names_the_copy() {
    let rec = answering_edit(booklet_on("fold.cross-16"), "Mein Kreuzfalz");
    let (mut h, probe) = on_folds(rec);
    probe.clear();
    h.get_by_role_and_label(Role::TextInput, "Name").focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(Role::TextInput, "Name")
        .type_text("Mein Kreuzfalz");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    let sent = set_properties(&probe);
    assert_eq!(
        sent.first().map(|(_, p, _)| p.as_str()),
        Some("/overrides/fold_schemes/job.fold.cross-16"),
        "{sent:?}"
    );
    let copy: FoldScheme = serde_json::from_value(sent[0].2.clone()).expect("a scheme");
    assert_eq!(copy.name, "Mein Kreuzfalz");
}

#[test]
fn the_save_page_closes_when_another_scheme_is_shown() {
    let mut copy = builtin("fold.cross-16");
    copy.id = spork_model::AssetId::new("job.fold.cross-16").expect("an id");
    copy.name = "Cross fold, 16 pages (job)".to_owned();
    let rec = with_job(booklet_on("job.fold.cross-16"), |job| {
        job.overrides
            .fold_schemes
            .insert(copy.id.clone(), copy.clone());
    });
    let (mut h, probe) = on_folds(rec);
    click(&mut h, Role::Button, "Save to library …");
    assert!(h.query_by_role_and_label(Role::TextInput, "ID").is_some());
    click(&mut h, Role::Button, "Cross fold, 8 pages");
    assert!(
        h.query_by_role_and_label(Role::TextInput, "ID").is_none(),
        "the page stays open for another scheme"
    );
    probe.clear();
    assert!(h.query_by_role_and_label(Role::Button, "Save").is_none());
    assert!(probe.requests().is_empty(), "{:?}", probe.requests());
}

#[test]
fn a_change_of_the_copy_after_the_save_withdraws_the_switch() {
    let mut copy = builtin("fold.cross-16");
    copy.id = spork_model::AssetId::new("job.fold.cross-16").expect("an id");
    copy.name = "Cross fold, 16 pages (job)".to_owned();
    let mut job = None;
    let rec = with_job(booklet_on("job.fold.cross-16"), |j| {
        j.overrides
            .fold_schemes
            .insert(copy.id.clone(), copy.clone());
        job = Some(j.clone());
    });
    let mut rec = rec;
    let mut saved = copy.clone();
    saved.id = spork_model::AssetId::new("user.fold.cross-16").expect("an id");
    rec.exchanges.push(Exchange {
        request: Request::SaveAsset {
            asset: Box::new(Asset::FoldScheme(saved)),
            layer: LibraryLayer::User,
        },
        result: Ok(Response::AssetSaved {
            path: "/library/user/fold_schemes/user.fold.cross-16.json".into(),
        }),
        events: Vec::new(),
    });
    let (mut h, probe) = on_folds(rec);
    click(&mut h, Role::Button, "Save to library …");
    click(&mut h, Role::Button, "Save");
    h.run_steps(8);
    assert!(
        h.query_by_role_and_label(Role::Button, "Switch").is_some(),
        "the save offers the switch"
    );
    // The copy changes before the switch is taken.
    let mut job = job.expect("a job");
    let mut edited = copy.clone();
    edited.folds[0].direction = spork_model::marks::FoldDirection::Over;
    assert_ne!(edited, copy);
    job.overrides.fold_schemes.insert(edited.id.clone(), edited);
    probe.answer_job_with(2, job);
    probe.job_changed(
        DocId(1),
        2,
        spork_session::Changes {
            meta: true,
            ..spork_session::Changes::default()
        },
    );
    h.run_steps(8);
    assert!(
        h.query_by_role_and_label(Role::Button, "Switch").is_none(),
        "the switch would drop the change"
    );
}

#[test]
fn a_first_edit_that_breaks_the_scheme_shows_the_last_valid_sheet_of_the_copy() {
    let mut job = None;
    let rec = with_job(booklet_on("fold.single-4"), |j| job = Some(j.clone()));
    let rec = answering_edit(rec, "Single fold, 4 pages (job)");
    let (mut h, probe) = on_folds(rec);
    assert_eq!(
        h.get_by_role_and_label(Role::Table, "Flat sheet")
            .query_all_by_role(Role::Label)
            .count(),
        2
    );
    probe.clear();
    // The only fold goes: the job's copy does not simulate.
    let group = h.get_by_role_and_label(Role::Group, "Fold 1");
    group
        .get_by_role_and_label(Role::Button, "✕")
        .click_accesskit();
    h.run_steps(6);
    let sent = set_properties(&probe);
    assert_eq!(
        sent.first().map(|(_, p, _)| p.as_str()),
        Some("/overrides/fold_schemes/job.fold.single-4"),
        "{sent:?}"
    );
    let mut job = job.expect("a job");
    let copy: FoldScheme = serde_json::from_value(sent[0].2.clone()).expect("a scheme");
    assert!(copy.folds.is_empty());
    job.overrides.fold_schemes.insert(copy.id.clone(), copy);
    probe.answer_job_with(2, job);
    probe.job_changed(
        DocId(1),
        2,
        spork_session::Changes {
            meta: true,
            ..spork_session::Changes::default()
        },
    );
    h.run_steps(8);
    let sheet = h.get_by_role_and_label(Role::Table, "Flat sheet");
    assert_eq!(sheet.query_all_by_role(Role::Label).count(), 2);
}

#[test]
fn a_rename_left_by_a_click_on_a_fold_button_goes_in_one_transaction() {
    let rec = answering_edit(booklet_on("fold.cross-16"), "Mein Kreuzfalz");
    let (mut h, probe) = on_folds(rec);
    probe.clear();
    h.get_by_role_and_label(Role::TextInput, "Name").focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(Role::TextInput, "Name")
        .type_text("Mein Kreuzfalz");
    h.run_steps(2);
    // The click on the button takes the focus from the name field in the same frame.
    h.get_by_role_and_label(Role::Group, "Fold 1")
        .get_by_role_and_label(Role::Button, "✕")
        .click();
    h.run_steps(6);
    let sent: Vec<_> = set_properties(&probe)
        .into_iter()
        .filter(|(_, p, _)| p.starts_with("/overrides/fold_schemes/"))
        .collect();
    assert_eq!(sent.len(), 1, "{sent:?}");
    let begins = probe
        .requests()
        .iter()
        .filter(|r| matches!(r, Request::BeginTx { .. }))
        .count();
    assert_eq!(begins, 1);
    let copy: FoldScheme = serde_json::from_value(sent[0].2.clone()).expect("a scheme");
    assert_eq!(copy.name, "Mein Kreuzfalz");
    assert_eq!(copy.folds.len(), 2, "the first of three folds is gone");
}

#[test]
fn the_switch_is_not_offered_when_another_copy_holds_the_saved_id() {
    let mut copy = builtin("fold.cross-16");
    copy.id = spork_model::AssetId::new("job.fold.cross-16").expect("an id");
    copy.name = "Cross fold, 16 pages (job)".to_owned();
    // Another copy in the job already holds the id the save goes to.
    let mut other = builtin("fold.single-4");
    other.id = spork_model::AssetId::new("user.fold.cross-16").expect("an id");
    let rec = with_job(booklet_on("job.fold.cross-16"), |j| {
        j.overrides
            .fold_schemes
            .insert(copy.id.clone(), copy.clone());
        j.overrides
            .fold_schemes
            .insert(other.id.clone(), other.clone());
    });
    let mut rec = rec;
    let mut saved = copy.clone();
    saved.id = other.id.clone();
    rec.exchanges.push(Exchange {
        request: Request::SaveAsset {
            asset: Box::new(Asset::FoldScheme(saved)),
            layer: LibraryLayer::User,
        },
        result: Ok(Response::AssetSaved {
            path: "/library/user/fold_schemes/user.fold.cross-16.json".into(),
        }),
        events: Vec::new(),
    });
    let (mut h, probe) = on_folds(rec);
    click(&mut h, Role::Button, "Save to library …");
    click(&mut h, Role::Button, "Save");
    h.run_steps(8);
    assert!(
        probe
            .requests()
            .iter()
            .any(|r| matches!(r, Request::SaveAsset { .. })),
        "the save went out"
    );
    assert!(
        h.query_by_role_and_label(Role::Button, "Switch").is_none(),
        "the switch would reach the other copy"
    );
}

#[test]
fn a_position_left_by_removing_its_fold_does_not_move_the_next_fold() {
    let rec = answering_edit(booklet_on("fold.cross-16"), "Cross fold, 16 pages (job)");
    let (mut h, probe) = on_folds(rec);
    let library = builtin("fold.cross-16");
    probe.clear();
    h.get_by_role_and_label(Role::Group, "Fold 1")
        .get_by_role_and_label(Role::TextInput, "Position")
        .focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(Role::Group, "Fold 1")
        .get_by_role_and_label(Role::TextInput, "Position")
        .type_text("0.25");
    h.run_steps(2);
    // The click on the fold's ✕ takes the focus from its position field in the same frame.
    h.get_by_role_and_label(Role::Group, "Fold 1")
        .get_by_role_and_label(Role::Button, "✕")
        .click();
    h.run_steps(6);
    let sent: Vec<_> = set_properties(&probe)
        .into_iter()
        .filter(|(_, p, _)| p.starts_with("/overrides/fold_schemes/"))
        .collect();
    assert_eq!(sent.len(), 1, "{sent:?}");
    let copy: FoldScheme = serde_json::from_value(sent[0].2.clone()).expect("a scheme");
    // The first fold is gone; the two others are as they were.
    assert_eq!(copy.folds, library.folds[1..]);
}

#[test]
fn a_position_typed_before_the_save_goes_into_the_library() {
    let mut copy = builtin("fold.cross-16");
    copy.id = spork_model::AssetId::new("job.fold.cross-16").expect("an id");
    copy.name = "Cross fold, 16 pages (job)".to_owned();
    let rec = with_job(booklet_on("job.fold.cross-16"), |j| {
        j.overrides
            .fold_schemes
            .insert(copy.id.clone(), copy.clone());
    });
    let mut rec = answering_edit(rec, "Cross fold, 16 pages (job)");
    let mut saved = copy.clone();
    saved.id = spork_model::AssetId::new("user.fold.cross-16").expect("an id");
    saved.folds[0].at = FoldPosition::Fraction { value: 0.25 };
    rec.exchanges.push(Exchange {
        request: Request::SaveAsset {
            asset: Box::new(Asset::FoldScheme(saved)),
            layer: LibraryLayer::User,
        },
        result: Ok(Response::AssetSaved {
            path: "/library/user/fold_schemes/user.fold.cross-16.json".into(),
        }),
        events: Vec::new(),
    });
    let (mut h, probe) = on_folds(rec);
    click(&mut h, Role::Button, "Save to library …");
    probe.clear();
    h.get_by_role_and_label(Role::Group, "Fold 1")
        .get_by_role_and_label(Role::TextInput, "Position")
        .focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(Role::Group, "Fold 1")
        .get_by_role_and_label(Role::TextInput, "Position")
        .type_text("0.25");
    h.run_steps(2);
    // The click on "Save" takes the focus from the position field in the same frame.
    h.get_by_role_and_label(Role::Button, "Save").click();
    h.run_steps(6);
    let asset = probe
        .requests()
        .into_iter()
        .find_map(|r| match r {
            Request::SaveAsset { asset, .. } => Some(asset),
            _ => None,
        })
        .expect("a save");
    let Asset::FoldScheme(asset) = *asset else {
        panic!("a fold scheme");
    };
    assert_eq!(asset.folds[0].at, FoldPosition::Fraction { value: 0.25 });
}

#[test]
fn a_broken_scheme_picked_in_the_catalog_does_not_show_the_last_scheme_s_sheet() {
    // The job holds a broken copy; the layout runs on the valid cross fold.
    let mut broken = builtin("fold.single-4");
    broken.id = spork_model::AssetId::new("job.fold.single-4").expect("an id");
    broken.name = "Kaputt (job)".to_owned();
    broken.folds.clear();
    let rec = with_job(booklet_on("fold.cross-16"), |j| {
        j.overrides
            .fold_schemes
            .insert(broken.id.clone(), broken.clone());
    });
    let (mut h, _probe) = on_folds(rec);
    assert!(
        h.query_by_role_and_label(Role::Table, "Flat sheet")
            .is_some()
    );
    click(&mut h, Role::Button, "Kaputt (job)");
    h.run_steps(6);
    assert!(
        h.query_by_role_and_label(Role::Table, "Flat sheet")
            .is_none(),
        "the cross fold's sheet is not the broken scheme's"
    );
}
