// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the inspector in the shell (`docs/specs/ui/panels-core.md` 5.1 to 5.3.3): the tabs
//! and the path line, what a field sends and what a refusal shows under it, the pencil that
//! gives a value back to the automatic one, and the write to several parts at once.

use egui::accesskit::Toggled;
use egui::{Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use spork_i18n::Lang;
use spork_model::{AssetId, AssetKind, EntityPath, PageId, PartId, PropertyPath};
use spork_session::{
    Command, DocId, Exchange, Recording, Request, Response, RulerBox, RulerCorner, RulerOrigin,
    SelectionItem, Settings, SliceData, ViewChange, ViewState,
};

use super::pages_panel_tests::{large, large_with, page_id};
use super::preview_panel_tests::analysed;
use super::settings_tests::{Probe, rig_in_workspace_without, rig_on, rig_read_only};
use super::tests::{recording, recording_with_layout, recording_with_layouts, toggled};
use super::*;

/// The shell of a recording on the workspace "Impose" with the inspector in front.
fn on_inspector(rec: Recording) -> (Harness<'static, Shell>, Probe) {
    open_inspector(rig_on(rec, Lang::En, Settings::default()))
}

fn open_inspector(rig: (Harness<'static, Shell>, Probe)) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig;
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "impose" })),
    );
    h.run_steps(6);
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": "inspector" })),
    );
    h.run_steps(10);
    (h, probe)
}

/// `rec` with another answer for the products slice: `edit` changes the products as JSON.
pub(super) fn with_products(mut rec: Recording, edit: impl Fn(&mut Value)) -> Recording {
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Products { products },
            ..
        }) = &mut exchange.result
        {
            let mut value = serde_json::to_value(&*products).expect("products");
            edit(&mut value);
            *products = serde_json::from_value(value).expect("products");
        }
    }
    rec
}

/// `rec` with `issues` added to the answer for the findings slice.
pub(super) fn with_issues(mut rec: Recording, issues: Vec<spork_model::Issue>) -> Recording {
    let mut added = false;
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data:
                SliceData::Issues {
                    issues: list,
                    hidden: 0,
                },
            ..
        }) = &mut exchange.result
        {
            list.extend(issues.iter().cloned());
            added = true;
        }
    }
    if !added {
        rec.exchanges.push(Exchange {
            request: Request::GetSlice {
                doc: DocId(1),
                slice: Slice::Issues,
            },
            result: Ok(Response::Slice {
                revision: 1,
                data: SliceData::Issues { issues, hidden: 0 },
            }),
            events: Vec::new(),
        });
    }
    rec
}

/// `rec` with an answer for `request`.
fn answering(mut rec: Recording, request: Request, revision: u64) -> Recording {
    rec.exchanges.push(Exchange {
        request,
        result: Ok(Response::Done { revision }),
        events: Vec::new(),
    });
    rec
}

fn set_property(target: EntityPath, pointer: &str, value: Value) -> Command {
    Command::SetProperty {
        path: PropertyPath {
            target,
            pointer: pointer.to_owned(),
        },
        value,
    }
}

fn dispatch(command: Command, if_revision: Option<u64>) -> Request {
    Request::Dispatch {
        doc: DocId(1),
        command,
        if_revision,
    }
}

/// The part with `n` as its id in the recordings (`…0003` is the first).
fn part(n: u128) -> PartId {
    PartId::from(uuid::Uuid::from_u128(n))
}

/// The session says the selection is now `items`.
fn select(h: &mut Harness<'static, Shell>, probe: &Probe, items: Vec<SelectionItem>) {
    let mut view = h
        .state()
        .connection
        .state()
        .view(DocId(1))
        .cloned()
        .unwrap_or_else(ViewState::default);
    view.selection = items;
    probe.view_changed(DocId(1), view);
    h.run_steps(8);
}

/// Replaces the text of the field `label`.
fn type_into(h: &mut Harness<'static, Shell>, label: &str, text: &str) {
    type_into_input(h, None, label, text);
}

/// The same for a field whose label stands elsewhere as well (the tab of the Pages panel).
fn type_into_input(h: &mut Harness<'static, Shell>, role: Option<Role>, label: &str, text: &str) {
    fn node<'h>(
        h: &'h Harness<'static, Shell>,
        role: Option<Role>,
        label: &'h str,
    ) -> egui_kittest::Node<'h> {
        match role {
            Some(role) => h.get_by_role_and_label(role, label),
            None => h.get_by_label(label),
        }
    }
    node(h, role, label).focus();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.key_press(Key::Backspace);
    h.run_steps(2);
    node(h, role, label).type_text(text);
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(4);
}

/// Whether some node carries `label` (a label can stand twice: job and product both have a name).
fn has(h: &Harness<'static, Shell>, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}

/// The tab strip: the tabs by name and whether each can be used.
fn tabs(h: &Harness<'static, Shell>) -> Vec<(String, bool)> {
    h.query_all_by_role(Role::Tab)
        .filter_map(|node| {
            let label = node.accesskit_node().label()?;
            Some((label, !node.accesskit_node().is_disabled()))
        })
        .collect()
}

/// The sent `dispatch` requests.
fn dispatched(probe: &Probe) -> Vec<(Command, Option<u64>)> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::Dispatch {
                command,
                if_revision,
                ..
            } => Some((command, if_revision)),
            _ => None,
        })
        .collect()
}

#[test]
fn the_job_tab_has_the_job_data_the_single_product_and_its_parts() {
    let (h, _probe) = on_inspector(recording("booklet-saddle-16"));
    for label in ["Name", "Customer", "Order number", "Due date", "Notes"] {
        assert!(has(&h, label), "no field {label:?}");
    }
    // The only product has no tab of its own: its fields stand in the job tab.
    assert!(has(&h, "Kind"));
    assert!(has(&h, "Lip"), "saddle stitch has a lip");
    assert!(
        !has(&h, "Milling margin"),
        "only perfect binding has a milling margin"
    );
    let tabs = tabs(&h);
    assert!(
        !tabs.iter().any(|(name, _)| name == "Product"),
        "one product has no tab: {tabs:?}"
    );
    // The part of the job is a row of the list of parts.
    assert!(has(&h, "Inhalt · Body · 16 pages"));
}

/// Picks `kind` (its name in the menu) from the menu "Add part".
fn add_part_of_kind(h: &mut Harness<'static, Shell>, kind: &str) {
    // A tall window, so that the list of parts is in view.
    h.set_size(egui::vec2(1440.0, 2400.0));
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "Add part").click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, kind).click();
    h.run_steps(4);
}

/// The requests the panel sent that change the job: transactions and commands.
fn changes_sent(probe: &Probe) -> Vec<Request> {
    probe
        .requests()
        .into_iter()
        .filter(|request| {
            matches!(
                request,
                Request::BeginTx { .. } | Request::Dispatch { .. } | Request::CommitTx { .. }
            )
        })
        .collect()
}

#[test]
fn a_part_that_is_added_goes_to_the_product_of_the_job() {
    let (mut h, probe) = on_inspector(recording("booklet-saddle-16"));
    probe.clear();
    add_part_of_kind(&mut h, "Dust jacket");
    let sent = changes_sent(&probe);
    let [
        Request::Dispatch {
            command: Command::AddPart { product, part },
            ..
        },
    ] = sent.as_slice()
    else {
        panic!("one add_part was expected: {sent:?}");
    };
    assert_eq!(
        *product,
        spork_model::ProductId::from(uuid::Uuid::from_u128(2))
    );
    assert_eq!(part.kind, spork_model::job::PartKind::Jacket);
    assert_eq!(part.name, "Dust jacket");
    assert!(part.pages.is_empty());
    assert!(
        part.cover
            .as_ref()
            .is_some_and(|cover| cover.flaps.is_some()),
        "a dust jacket starts with flaps"
    );
}

#[test]
fn a_part_added_to_a_job_without_a_product_comes_with_a_product_in_one_transaction() {
    let rec = with_products(recording("booklet-saddle-16"), |products| {
        *products = json!([]);
    });
    let (mut h, probe) = on_inspector(rec);
    probe.clear();
    add_part_of_kind(&mut h, "Flat sheet");
    let sent = changes_sent(&probe);
    let [
        Request::BeginTx {
            label: Some(label), ..
        },
        Request::Dispatch {
            command: Command::AddProduct { product },
            ..
        },
        Request::Dispatch {
            command:
                Command::AddPart {
                    product: owner,
                    part,
                },
            ..
        },
        Request::CommitTx { .. },
    ] = sent.as_slice()
    else {
        panic!("a transaction with a product and a part was expected: {sent:?}");
    };
    assert_eq!(label.key, "history-add-part");
    assert_eq!(*owner, product.id, "the part goes to the new product");
    assert_eq!(product.kind, spork_model::job::ProductKind::Flat);
    assert_eq!(product.binding, spork_model::job::Binding::None);
    assert_eq!(part.kind, spork_model::job::PartKind::Flat);
    assert_eq!(part.name, "Flat sheet");
}

#[test]
fn a_part_cannot_be_added_while_several_products_leave_the_choice_open() {
    // Two products and nothing selected: the part would have no product to go to.
    let (mut h, probe) = on_inspector(two_products_with_a_fixed_spine());
    h.set_size(egui::vec2(1440.0, 2400.0));
    // No sheet shown and nothing selected: the part of a sheet would name its product.
    probe.view_changed(DocId(1), ViewState::default());
    h.run_steps(6);
    assert!(
        h.get_by_role_and_label(Role::Button, "Add part")
            .accesskit_node()
            .is_disabled()
    );
}

#[test]
fn the_tabs_without_an_object_are_grey_and_the_others_can_be_used() {
    let (h, _probe) = on_inspector(recording("booklet-saddle-16"));
    let tabs = tabs(&h);
    let usable = |name: &str| {
        tabs.iter()
            .find(|(tab, _)| tab == name)
            .map(|(_, usable)| *usable)
            .unwrap_or_else(|| panic!("no tab {name:?} in {tabs:?}"))
    };
    assert!(usable("Job"));
    assert!(usable("Output"));
    assert!(!usable("Page"), "no page is selected");
    assert!(!usable("Mark"), "no mark is selected");
}

#[test]
fn a_changed_text_goes_out_as_set_property_with_the_revision_it_was_shown_at() {
    let request = dispatch(
        set_property(EntityPath::Job, "/meta/customer", json!("Acme")),
        Some(1),
    );
    let rec = answering(recording("booklet-saddle-16"), request, 2);
    let (mut h, probe) = on_inspector(rec);
    probe.clear();
    type_into(&mut h, "Customer", "Acme");
    assert_eq!(
        dispatched(&probe),
        vec![(
            set_property(EntityPath::Job, "/meta/customer", json!("Acme")),
            Some(1)
        )]
    );
}

#[test]
fn a_refusal_of_the_session_stands_under_the_field() {
    // The job changed under the input: the session refuses the change.
    let (mut h, probe) = on_inspector(recording("booklet-saddle-16"));
    probe.clear();
    probe.refuse_dispatch();
    type_into(&mut h, "Customer", "Acme");
    assert_eq!(dispatched(&probe).len(), 1);
    assert!(
        h.query_by_label_contains("The job has changed in the meantime")
            .is_some(),
        "the reason is shown under the field"
    );
}

#[test]
fn an_empty_date_sends_null_and_an_invalid_one_is_not_sent() {
    let (mut h, probe) = on_inspector(recording("booklet-saddle-16"));
    probe.clear();
    type_into(&mut h, "Due date", "31.02.2026");
    assert!(
        dispatched(&probe).is_empty(),
        "a draft that is not a date is not sent"
    );
    assert!(h.query_by_label_contains("Not a valid date").is_some());
}

#[test]
fn a_part_that_is_selected_takes_the_part_tab_and_the_path_names_it() {
    let (mut h, probe) = on_inspector(recording("booklet-saddle-16"));
    select(&mut h, &probe, vec![SelectionItem::Part { id: part(3) }]);
    let tabs = tabs(&h);
    assert!(
        tabs.iter().any(|(name, usable)| name == "Part" && *usable),
        "{tabs:?}"
    );
    for label in ["Paper", "Colours", "Pages"] {
        assert!(has(&h, label), "no field {label:?}");
    }
    // A body has no cover fields.
    assert!(!has(&h, "Flaps"));
    assert!(
        h.query_all_by_role(Role::Link)
            .filter_map(|node| node.accesskit_node().label())
            .any(|name| name == "Inhalt"),
        "the part is the last link of the path line"
    );
}

#[test]
fn the_papers_are_asked_for_only_when_the_part_tab_shows_the_field() {
    let asked = |probe: &Probe| {
        probe.requests().iter().any(|request| {
            matches!(
                request,
                Request::ListAssets {
                    kind: AssetKind::Paper,
                    ..
                }
            )
        })
    };
    let (mut h, probe) = on_inspector(recording("booklet-saddle-16"));
    assert!(!asked(&probe), "the job tab has no paper field");
    select(&mut h, &probe, vec![SelectionItem::Part { id: part(3) }]);
    assert!(asked(&probe), "the part tab shows the paper");
}

#[test]
fn the_pin_keeps_the_tab_when_the_selection_changes() {
    let (mut h, probe) = on_inspector(recording("booklet-saddle-16"));
    h.get_by_role_and_label(Role::Switch, "Keep this tab")
        .click();
    h.run_steps(4);
    select(&mut h, &probe, vec![SelectionItem::Part { id: part(3) }]);
    assert_eq!(
        toggled(&h, Role::Tab, "Job"),
        Some(Toggled::True),
        "the job tab stays where the pin holds it"
    );
    // Without the pin the same selection goes to the part.
    h.get_by_role_and_label(Role::Switch, "Follow the selection again")
        .click();
    h.run_steps(4);
    select(&mut h, &probe, vec![]);
    select(&mut h, &probe, vec![SelectionItem::Part { id: part(3) }]);
    assert_eq!(toggled(&h, Role::Tab, "Part"), Some(Toggled::True));
}

/// The book with a second product, so that the product has a tab of its own, and a spine of 7 mm
/// that was typed in.
fn two_products_with_a_fixed_spine() -> Recording {
    with_products(recording("book-perfect-cover"), |products| {
        products[0]["spine"] = json!({ "kind": "fixed", "width": "7mm" });
        let mut second = products[0].clone();
        second["id"] = json!("00000000-0000-0000-0000-0000000000a1");
        second["name"] = json!("Second");
        second["parts"] = json!([]);
        products.as_array_mut().expect("a list").push(second);
    })
}

/// Opens the product tab of the first product.
fn on_the_product_tab(rec: Recording) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = on_inspector(rec);
    // A tall window, so that every row of the product is in view.
    h.set_size(egui::vec2(1440.0, 2400.0));
    h.run_steps(4);
    select(&mut h, &probe, vec![SelectionItem::Part { id: part(3) }]);
    h.get_by_role_and_label(Role::Tab, "Product").click();
    h.run_steps(4);
    (h, probe)
}

/// The product tab of a head-bound product with a hole margin of 10 mm.
fn on_a_head_bound_product(binding: &Value) -> (Harness<'static, Shell>, Probe) {
    let rec = with_products(two_products_with_a_fixed_spine(), |products| {
        products[0]["binding"] = binding.clone();
    });
    on_the_product_tab(rec)
}

#[test]
fn the_hole_margin_of_a_head_binding_can_be_cleared() {
    // The hole margin is optional with a head binding: empty is `null`, which the number field
    // cannot type, so a button of its own takes it away.
    let (mut h, probe) = on_a_head_bound_product(
        &json!({ "kind": "head_bind", "back": "rotated180", "hole_margin": "10mm" }),
    );
    probe.clear();
    h.get_by_role_and_label(Role::Button, "Clear the value")
        .click();
    h.run_steps(4);
    assert_eq!(
        dispatched(&probe),
        vec![(
            set_property(
                EntityPath::Product {
                    id: spork_model::ProductId::from(uuid::Uuid::from_u128(2)),
                },
                "/binding/hole_margin",
                Value::Null
            ),
            Some(1)
        )]
    );
}

#[test]
fn the_hole_margin_of_a_spiral_cannot_be_cleared() {
    // A spiral needs its hole margin: there is nothing to take away.
    let (h, _probe) = on_a_head_bound_product(&json!({ "kind": "spiral", "hole_margin": "8mm" }));
    assert!(
        h.query_by_role_and_label(Role::Button, "Clear the value")
            .is_none()
    );
    assert!(has(&h, "Hole margin"));
}

#[test]
fn a_fixed_spine_has_a_pencil_that_sends_the_automatic_value() {
    let product = EntityPath::Product {
        id: spork_model::ProductId::from(uuid::Uuid::from_u128(2)),
    };
    let reset = dispatch(
        set_property(
            product.clone(),
            "/spine",
            json!({ "kind": "auto", "allowance": "0mm" }),
        ),
        Some(1),
    );
    let (mut h, probe) = on_the_product_tab(answering(two_products_with_a_fixed_spine(), reset, 2));
    probe.clear();
    h.get_by_label("Reset Spine width to automatic").click();
    h.run_steps(4);
    assert_eq!(
        dispatched(&probe),
        vec![(
            set_property(
                product,
                "/spine",
                json!({ "kind": "auto", "allowance": "0mm" })
            ),
            Some(1)
        )]
    );
}

#[test]
fn a_write_after_an_edit_elsewhere_names_the_revision_the_session_is_at() {
    // The title is edited somewhere else at revision 2: the products are not fetched again, but
    // they hold at revision 2 too, and a write that names revision 1 would be refused as stale
    // for good.
    let (mut h, probe) = on_the_product_tab(two_products_with_a_fixed_spine());
    gesture_tests::edit_elsewhere(&mut h, &probe, 2);
    h.get_by_label("Reset Spine width to automatic").click();
    h.run_steps(4);
    let revisions: Vec<Option<u64>> = dispatched(&probe)
        .into_iter()
        .map(|(_, if_revision)| if_revision)
        .collect();
    assert_eq!(revisions, vec![Some(2)]);
}

#[test]
fn an_automatic_spine_has_no_pencil_but_the_computed_symbol() {
    let rec = with_products(two_products_with_a_fixed_spine(), |products| {
        products[0]["spine"] = json!({ "kind": "auto", "allowance": "1mm" });
    });
    let (h, _probe) = on_the_product_tab(rec);
    assert!(h.query_by_label("Reset Spine width to automatic").is_none());
    assert!(has(&h, "Computed"));
}

#[test]
fn an_automatic_spine_that_becomes_fixed_keeps_the_width_with_its_allowance() {
    // The computed width is leaves times thickness, and the width the cover is built with adds
    // the allowance: "Fixed" must keep the second one.
    let rec = with_products(two_products_with_a_fixed_spine(), |products| {
        products[0]["spine"] = json!({ "kind": "auto", "allowance": "1mm" });
    });
    let (widths, computeds): (Vec<f64>, Vec<f64>) = rec
        .exchanges
        .iter()
        .filter_map(|exchange| match &exchange.result {
            Ok(Response::Slice {
                data: SliceData::SignaturePlan { spines, .. },
                ..
            }) => spines.first().and_then(|s| Some((s.width?, s.computed?))),
            _ => None,
        })
        .unzip();
    assert!(
        widths
            .iter()
            .zip(&computeds)
            .all(|(w, c)| (w - c).abs() > 1.0),
        "the recording must have an allowance, or the test shows nothing"
    );
    let (mut h, probe) = on_the_product_tab(rec);
    probe.clear();
    // The size has a "Fixed" too, above the spine; the spine's lies beyond the right edge of
    // the window, so it is operated by its accessibility action.
    h.query_all_by_role_and_label(Role::RadioButton, "Fixed")
        .nth(1)
        .expect("the spine has a Fixed")
        .click_accesskit();
    h.run_steps(4);
    let written = dispatched(&probe)
        .into_iter()
        .find_map(|(command, _)| match command {
            Command::SetProperty { path, value } if path.pointer == "/spine" => Some(value),
            _ => None,
        })
        .expect("a write");
    let width = points(&written["width"]);
    assert!(
        widths.iter().any(|w| (w - width).abs() < 0.05),
        "{width} is none of {widths:?}"
    );
}

#[test]
fn a_job_that_cannot_be_changed_has_no_pencil_that_sends() {
    let (mut h, probe) = open_inspector(rig_read_only(two_products_with_a_fixed_spine()));
    h.set_size(egui::vec2(1440.0, 2400.0));
    h.run_steps(4);
    select(&mut h, &probe, vec![SelectionItem::Part { id: part(3) }]);
    h.get_by_role_and_label(Role::Tab, "Product").click();
    h.run_steps(4);
    probe.clear();
    h.get_by_label("Reset Spine width to automatic").click();
    h.run_steps(4);
    assert!(dispatched(&probe).is_empty(), "{:?}", probe.requests());
}

#[test]
fn a_change_of_several_parts_is_one_transaction_with_one_command_each() {
    // The two parts of the book, in the order the user selected them.
    let (first, second) = (part(3), part(4));
    let rec = recording("book-perfect-cover");
    let begin = Request::BeginTx {
        doc: DocId(1),
        label: Some(
            spork_session::Label::new("history-set-property")
                .arg("field", "Name")
                .arg("value", "Same"),
        ),
        if_revision: Some(1),
    };
    let name = |id| set_property(EntityPath::Part { id }, "/name", json!("Same"));
    let rec = answering(rec, begin.clone(), 1);
    let rec = answering(rec, dispatch(name(first), None), 2);
    let rec = answering(rec, dispatch(name(second), None), 3);
    let (mut h, probe) = on_inspector(rec);
    select(
        &mut h,
        &probe,
        vec![
            SelectionItem::Part { id: first },
            SelectionItem::Part { id: second },
        ],
    );
    assert!(has(&h, "Name"));
    assert!(h.query_by_label_contains("(2 objects)").is_some());
    probe.clear();
    type_into(&mut h, "Name", "Same");
    let sent: Vec<Request> = probe
        .requests()
        .into_iter()
        .filter(|request| {
            matches!(
                request,
                Request::BeginTx { .. } | Request::Dispatch { .. } | Request::CommitTx { .. }
            )
        })
        .collect();
    assert_eq!(
        sent,
        vec![
            begin,
            dispatch(name(first), None),
            dispatch(name(second), None),
            Request::CommitTx { doc: DocId(1) },
        ]
    );
}

#[test]
fn a_job_that_cannot_be_changed_has_fields_that_do_not_send() {
    let (mut h, probe) = open_inspector(rig_read_only(recording("booklet-saddle-16")));
    probe.clear();
    type_into(&mut h, "Customer", "Acme");
    assert!(dispatched(&probe).is_empty(), "{:?}", probe.requests());
}

/// The part tab of the first (and only) part of `rec`, selected.
fn on_the_part_tab(rec: Recording, id: u128) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = on_inspector(rec);
    // A tall window, so that every row of the part is in view.
    h.set_size(egui::vec2(1440.0, 2400.0));
    h.run_steps(4);
    select(&mut h, &probe, vec![SelectionItem::Part { id: part(id) }]);
    (h, probe)
}

/// `rec` with every layout slice changed by `edit`.
fn with_layouts(mut rec: Recording, edit: impl Fn(&mut spork_model::Layout)) -> Recording {
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Layout { layout },
            ..
        }) = &mut exchange.result
        {
            edit(layout);
        }
    }
    rec
}

#[test]
fn a_layout_that_names_no_part_gives_the_paper_to_a_part_without_one() {
    // A layout without parts takes every part (`spork-engine::spine`), so its paper is the one
    // the part is printed on, and the part tab says so.
    let rec = with_layouts(recording_with_layouts("booklet-saddle-16"), |layout| {
        layout.parts.clear();
        layout.sheet.paper = serde_json::from_value(json!("paper.coated-135")).ok();
    });
    let (h, _probe) = on_the_part_tab(rec, 3);
    assert!(has(&h, "Inherited"), "the paper comes from the layout");
}

#[test]
fn a_layout_without_a_paper_gives_nothing_to_a_part() {
    let rec = with_layouts(recording_with_layouts("booklet-saddle-16"), |layout| {
        layout.sheet.paper = None;
    });
    let (h, _probe) = on_the_part_tab(rec, 3);
    assert!(
        !has(&h, "Inherited"),
        "a layout without a paper sets no stock"
    );
}

#[test]
fn custom_colours_stay_in_edit_mode_when_the_numbers_match_a_preset() {
    // The part has 4/4, one of the usual ones: choosing "Custom" keeps those numbers, and the
    // two inputs for them stay on the screen.
    let rec = with_products(recording("booklet-saddle-16"), |products| {
        products[0]["parts"][0]["colors"] = json!({ "front": 4, "back": 4 });
    });
    let (mut h, _probe) = on_the_part_tab(rec, 3);
    assert!(!has(&h, "Back"), "a usual combination has no inputs");
    h.get_by_role_and_label(Role::ComboBox, "Colours").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Custom")
        .click_accesskit();
    h.run_steps(4);
    assert!(has(&h, "Front") && has(&h, "Back"), "no inputs for custom");
}

#[test]
fn custom_colours_can_be_chosen_while_the_selected_parts_have_different_colours() {
    // Two parts with colours of their own: "Custom" makes them the same, from the first one,
    // so that the two inputs have a value to show. Without a write the choice would change
    // nothing and the inputs would never come.
    let rec = with_products(two_covers(), |products| {
        let parts = products[0]["parts"].as_array_mut().expect("parts");
        parts[1]["colors"] = json!({ "front": 4, "back": 4 });
        parts[2]["colors"] = json!({ "front": 1, "back": 1 });
    });
    let (mut h, probe) = on_the_part_tab(rec, 4);
    select(
        &mut h,
        &probe,
        vec![
            SelectionItem::Part { id: part(0x14) },
            SelectionItem::Part { id: part(4) },
        ],
    );
    probe.clear();
    h.get_by_role_and_label(Role::ComboBox, "Colours").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Custom")
        .click_accesskit();
    h.run_steps(4);
    let writes: Vec<(EntityPath, String, Value)> = dispatched(&probe)
        .into_iter()
        .filter_map(|(command, _)| match command {
            Command::SetProperty { path, value } => Some((path.target, path.pointer, value)),
            _ => None,
        })
        .collect();
    let same = json!({ "front": 4, "back": 4 });
    assert_eq!(
        writes,
        vec![
            (
                EntityPath::Part { id: part(0x14) },
                "/colors".to_owned(),
                same.clone()
            ),
            (EntityPath::Part { id: part(4) }, "/colors".to_owned(), same),
        ],
        "both parts take the colours of the first one"
    );
}

#[test]
fn a_finding_of_a_part_that_is_not_the_first_selected_is_shown() {
    use spork_model::{Issue, IssueCode, IssueLoc};
    let text = "The preset “Gloss” has changed in the library.";
    let rec = with_issues(
        two_covers(),
        vec![
            Issue::new(IssueCode::PresetChanged, IssueLoc::Part { id: part(4) })
                .arg("name", "Gloss"),
        ],
    );
    let (mut h, probe) = on_the_part_tab(rec, 0x14);
    assert!(!has(&h, text), "the part without the finding shows none");
    select(
        &mut h,
        &probe,
        vec![
            SelectionItem::Part { id: part(0x14) },
            SelectionItem::Part { id: part(4) },
        ],
    );
    assert!(has(&h, text), "the finding of the second part is there too");
}

#[test]
fn dragging_a_finished_size_label_writes_the_size_once_at_the_end() {
    let rec = with_products(recording("booklet-saddle-16"), |products| {
        products[0]["finished_size"] =
            json!({ "kind": "fixed", "size": { "w": "100mm", "h": "150mm" } });
    });
    let (mut h, probe) = on_inspector(rec);
    h.set_size(egui::vec2(1440.0, 2400.0));
    h.run_steps(8);
    probe.clear();
    let from = h
        .query_all_by_role_and_label(Role::Label, "Width")
        .next()
        .expect("the size has a Width")
        .rect()
        .center();
    h.drag_at(from);
    h.run();
    h.hover_at(from + egui::vec2(8.0, 0.0));
    h.run();
    h.hover_at(from + egui::vec2(20.0, 0.0));
    h.run();
    h.drop_at(from + egui::vec2(20.0, 0.0));
    h.run_steps(4);
    let written: Vec<Value> = dispatched(&probe)
        .into_iter()
        .filter_map(|(command, _)| match command {
            Command::SetProperty { path, value } if path.pointer == "/finished_size" => Some(value),
            _ => None,
        })
        .collect();
    assert_eq!(written.len(), 1, "one undo step for the drag: {written:?}");
    assert_ne!(
        written[0]["size"]["w"],
        json!("100mm"),
        "the end of the drag carries the new width"
    );
}

#[test]
fn the_inside_page_of_a_cover_spread_can_be_cleared() {
    let rec = with_products(recording("book-perfect-cover"), |products| {
        let cover = &mut products[0]["parts"][1];
        let pages = cover["pages"].clone();
        cover["cover"]["source"] =
            json!({ "kind": "spread", "outside": pages[0], "inside": pages[1] });
    });
    let (mut h, probe) = on_the_part_tab(rec, 4);
    probe.clear();
    h.get_by_role_and_label(Role::Button, "Clear the page")
        .click();
    h.run_steps(4);
    assert_eq!(
        dispatched(&probe),
        vec![(
            set_property(
                EntityPath::Part { id: part(4) },
                "/cover/source/inside",
                Value::Null
            ),
            Some(1)
        )]
    );
}

#[test]
fn a_range_across_the_first_thousand_pages_keeps_every_page() {
    // 2000 pages come in chunks of 1000; the range crosses the border.
    let (mut h, probe) = on_the_part_tab(large(), 3);
    h.run_steps(6);
    probe.clear();
    type_into_input(&mut h, Some(Role::TextInput), "Pages", "990-1010");
    let sent = dispatched(&probe);
    let [(Command::SetPartPages { pages, .. }, _)] = sent.as_slice() else {
        panic!("one write expected, got {sent:?}");
    };
    let want: Vec<PageId> = (990..=1010).map(|n| page_id(1000 + n - 1)).collect();
    assert_eq!(pages, &want);
}

#[test]
fn the_pages_of_a_part_cannot_be_replaced_while_the_pool_is_incomplete() {
    // The second chunk never comes: a range could not be resolved, so nothing is sent.
    let (mut h, probe) = on_the_part_tab(large_with(&[0]), 3);
    h.run_steps(6);
    probe.clear();
    type_into_input(&mut h, Some(Role::TextInput), "Pages", "990-1010");
    assert!(dispatched(&probe).is_empty(), "{:?}", dispatched(&probe));
}

/// What a click on "Fixed" of the finished size writes into the product.
fn fixed_size_written(rec: Recording) -> Option<Value> {
    let (mut h, probe) = on_inspector(rec);
    // A tall window, so that the row is in view.
    h.set_size(egui::vec2(1440.0, 2400.0));
    h.run_steps(8);
    probe.clear();
    // The spine has a "Fixed" too, below the size.
    h.query_all_by_role_and_label(Role::RadioButton, "Fixed")
        .next()
        .expect("the size has a Fixed")
        .click();
    h.run_steps(4);
    dispatched(&probe)
        .into_iter()
        .find_map(|(command, _)| match command {
            Command::SetProperty { path, value } if path.pointer == "/finished_size" => Some(value),
            _ => None,
        })
}

/// The large job with the analysis of its source (a page for each of the 2000) and the pages of
/// its product turned, so that the first one lies at position 1500 of the pool.
fn first_page_beyond_the_first_chunk(starts: &[u32]) -> Recording {
    let mut rec = analysed(large_with(starts));
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Analysis { meta, .. },
            ..
        }) = &mut exchange.result
        {
            meta.pages = vec![meta.pages[0].clone(); 2000];
        }
    }
    with_products(rec, |products| {
        let pages = products[0]["parts"][0]["pages"]
            .as_array_mut()
            .expect("pages");
        pages.rotate_left(1500);
    })
}

#[test]
fn the_fixed_size_keeps_the_size_of_a_first_page_beyond_the_first_thousand() {
    // The size is read from the first page of the product wherever it lies in the pool.
    let usual = fixed_size_written(analysed(recording("booklet-saddle-16"))).expect("a write");
    let far = fixed_size_written(first_page_beyond_the_first_chunk(&[0, 1000])).expect("a write");
    assert_eq!(far, usual);
}

#[test]
fn the_fixed_size_is_not_written_while_the_first_page_is_not_found() {
    // The chunk that holds the first page never comes: the size is unknown, and the usual size
    // of a sheet of paper must not stand in for it.
    assert_eq!(
        fixed_size_written(first_page_beyond_the_first_chunk(&[0])),
        None
    );
}

#[test]
fn the_pages_a_size_comes_from_stay_wanted_after_they_are_loaded() {
    // The first page of the product lies in the second chunk of the pool. The chunk is not asked
    // for once the page is found, and the session keeps it only for a while: when the pages
    // change, the chunk has to be asked for again, or the size is read from old pages.
    // Without the Pages panel, which asks for chunks of its own.
    let (mut h, probe) = open_inspector(rig_in_workspace_without(
        first_page_beyond_the_first_chunk(&[0, 1000]),
        "impose",
        &[PanelId::Pages],
    ));
    h.set_size(egui::vec2(1440.0, 2400.0));
    h.run_steps(8);
    probe.clear();
    probe.job_changed(
        DocId(1),
        2,
        spork_session::Changes {
            page_order: true,
            ..spork_session::Changes::default()
        },
    );
    h.run_steps(6);
    let asked = probe.requests().iter().any(|request| {
        matches!(
            request,
            Request::GetSlice {
                slice: Slice::Pages { start: 1000, .. },
                ..
            }
        )
    });
    assert!(
        asked,
        "the chunk with the pages of the product is refreshed"
    );
}

/// `rec` with `/Rotate` on every page of the analysis.
fn turned(mut rec: Recording, rotate: spork_geom::Quadrant) -> Recording {
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Analysis { meta, .. },
            ..
        }) = &mut exchange.result
        {
            for page in &mut meta.pages {
                page.boxes.rotate = rotate;
            }
        }
    }
    rec
}

/// A length written as `"123.4pt"`, in points.
fn points(value: &Value) -> f64 {
    value
        .as_str()
        .and_then(|text| text.strip_suffix("pt"))
        .and_then(|text| text.parse().ok())
        .unwrap_or_else(|| panic!("not a length in points: {value}"))
}

#[test]
fn the_fixed_size_is_the_size_of_the_page_as_it_appears() {
    // A page with /Rotate 90 appears on its side: the size it has is the one the engine places.
    let upright = fixed_size_written(analysed(recording("booklet-saddle-16"))).expect("a write");
    let on_its_side = fixed_size_written(turned(
        analysed(recording("booklet-saddle-16")),
        spork_geom::Quadrant::R90,
    ))
    .expect("a write");
    let (w, h) = (points(&upright["size"]["w"]), points(&upright["size"]["h"]));
    assert!(w < h, "the page of the recording is upright");
    assert!((points(&on_its_side["size"]["w"]) - h).abs() < 0.01);
    assert!((points(&on_its_side["size"]["h"]) - w).abs() < 0.01);
}

#[test]
fn the_fixed_size_of_a_folded_product_is_the_closed_size() {
    // The pages of a folded product are the open sheet: the fixed size is one panel of it.
    let flat = fixed_size_written(analysed(recording("booklet-saddle-16"))).expect("a write");
    let folded = fixed_size_written(with_products(
        analysed(recording("booklet-saddle-16")),
        |products| products[0]["kind"] = json!({ "kind": "folded", "fold": "fold.test-three" }),
    ))
    .expect("a write");
    assert!((points(&folded["size"]["w"]) - points(&flat["size"]["w"]) / 3.0).abs() < 0.01);
    assert!((points(&folded["size"]["h"]) - points(&flat["size"]["h"])).abs() < 0.01);
}

/// `rec` with a page of `kind` as the first page of the first product.
fn first_page_as(mut rec: Recording, kind: &spork_model::job::PageKind) -> Recording {
    let first = rec
        .exchanges
        .iter()
        .find_map(|exchange| match &exchange.result {
            Ok(Response::Slice {
                data: SliceData::Products { products },
                ..
            }) => products[0].parts[0].pages.front().copied(),
            _ => None,
        })
        .expect("a first page");
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Pages { pages, .. },
            ..
        }) = &mut exchange.result
        {
            for page in pages.iter_mut().filter(|page| page.id == first) {
                page.kind = kind.clone();
            }
        }
    }
    rec
}

/// `rec` with a placeholder of `size` as the first page of the first product.
fn placeholder_first(rec: Recording, size: spork_geom::Size<spork_geom::Length>) -> Recording {
    first_page_as(rec, &spork_model::job::PageKind::Placeholder { size })
}

#[test]
fn the_fixed_size_is_the_size_most_pages_have_and_not_the_one_of_the_first() {
    // One small placeholder in front of the pages of the source: the engine imposes with the
    // size most of the pages share, so the fixed size is theirs.
    let usual = fixed_size_written(analysed(recording("booklet-saddle-16"))).expect("a write");
    let small = spork_geom::Size::new(spork_geom::Length::mm(100.0), spork_geom::Length::mm(150.0));
    let with_one_small = fixed_size_written(placeholder_first(
        analysed(recording("booklet-saddle-16")),
        small,
    ))
    .expect("a write");
    assert_eq!(with_one_small, usual);
}

#[test]
fn a_blank_in_front_does_not_change_the_fixed_size() {
    // A blank has no size: the first page that has one counts, and the usual size of a sheet of
    // paper must not stand in for it.
    let usual = fixed_size_written(analysed(recording("booklet-saddle-16"))).expect("a write");
    let after_a_blank = fixed_size_written(first_page_as(
        analysed(recording("booklet-saddle-16")),
        &spork_model::job::PageKind::Blank,
    ))
    .expect("a write");
    assert_eq!(after_a_blank, usual);
    assert!(
        (points(&usual["size"]["w"]) - 210.0 / 25.4 * 72.0).abs() > 1.0,
        "the recording must not have the fallback size, or the test shows nothing"
    );
}

#[test]
fn the_fixed_size_of_a_bound_product_is_the_size_of_its_body_and_not_of_its_cover() {
    // One page in the body and several in the cover, which has the size of the open sheet: counted
    // together the cover would win, but the engine takes the closed size from the body.
    let body = spork_geom::Size::new(spork_geom::Length::mm(100.0), spork_geom::Length::mm(150.0));
    let open = spork_geom::Size::new(spork_geom::Length::mm(300.0), spork_geom::Length::mm(220.0));
    let mut rec = with_products(recording("book-perfect-cover"), |products| {
        let pages = products[0]["parts"][0]["pages"]
            .as_array_mut()
            .expect("pages");
        pages.truncate(1);
    });
    let (body_pages, cover_pages): (Vec<_>, Vec<_>) = rec
        .exchanges
        .iter()
        .find_map(|exchange| match &exchange.result {
            Ok(Response::Slice {
                data: SliceData::Products { products },
                ..
            }) => Some((
                products[0].parts[0].pages.iter().copied().collect(),
                products[0].parts[1].pages.iter().copied().collect(),
            )),
            _ => None,
        })
        .expect("the products");
    assert!(
        cover_pages.len() > 1,
        "more pages in the cover than in the body"
    );
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Pages { pages, .. },
            ..
        }) = &mut exchange.result
        {
            for page in pages.iter_mut() {
                if body_pages.contains(&page.id) {
                    page.kind = spork_model::job::PageKind::Placeholder { size: body };
                } else if cover_pages.contains(&page.id) {
                    page.kind = spork_model::job::PageKind::Placeholder { size: open };
                }
            }
        }
    }
    let written = fixed_size_written(rec).expect("a write");
    assert!((points(&written["size"]["w"]) - 100.0 / 25.4 * 72.0).abs() < 0.05);
    assert!((points(&written["size"]["h"]) - 150.0 / 25.4 * 72.0).abs() < 0.05);
}

#[test]
fn the_fixed_size_of_a_placeholder_page_is_the_size_of_the_placeholder() {
    let size = spork_geom::Size::new(spork_geom::Length::mm(100.0), spork_geom::Length::mm(150.0));
    let written = fixed_size_written(placeholder_first(recording("booklet-saddle-16"), size))
        .expect("a write");
    assert!((points(&written["size"]["w"]) - 100.0 / 25.4 * 72.0).abs() < 0.05);
    assert!((points(&written["size"]["h"]) - 150.0 / 25.4 * 72.0).abs() < 0.05);
}

/// A fold scheme of three panels in a row, or of two.
fn fold_scheme(cols: u32) -> spork_model::marks::FoldScheme {
    spork_model::marks::FoldScheme {
        id: AssetId::new("fold.test-three").expect("an id"),
        name: "Test".to_owned(),
        pages: 6,
        grid: spork_model::common::Grid { cols, rows: 1 },
        folds: Vec::new(),
        panels: Vec::new(),
        spine_fold_index: None,
        jdf_name: None,
    }
}

#[test]
fn the_fixed_size_of_a_folded_product_takes_the_scheme_the_job_carries() {
    // The job has its own copy of the scheme (two panels); the library has three. The engine
    // imposes with the copy of the job, so the closed size is half of the open one.
    let mut rec = analysed(recording("booklet-saddle-16"));
    let mut found = false;
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Job { job },
            ..
        }) = &mut exchange.result
        {
            let scheme = fold_scheme(2);
            job.overrides.fold_schemes.insert(scheme.id.clone(), scheme);
            found = true;
        }
    }
    assert!(found, "the recording has the job");
    let flat = fixed_size_written(analysed(recording("booklet-saddle-16"))).expect("a write");
    let folded = fixed_size_written(with_products(rec, |products| {
        products[0]["kind"] = json!({ "kind": "folded", "fold": "fold.test-three" });
    }))
    .expect("a write");
    assert!((points(&folded["size"]["w"]) - points(&flat["size"]["w"]) / 2.0).abs() < 0.01);
}

#[test]
fn a_range_keeps_the_pages_a_part_repeats() {
    // A page that the part names twice stays there when the range is typed again.
    let rec = with_products(recording("booklet-saddle-16"), |products| {
        let pages = products[0]["parts"][0]["pages"].clone();
        products[0]["parts"][0]["pages"] = json!([pages[0], pages[1], pages[0]]);
    });
    // Without the Pages panel, which lists a repeated page twice under one widget id.
    let (mut h, probe) = open_inspector(rig_in_workspace_without(rec, "impose", &[PanelId::Pages]));
    h.set_size(egui::vec2(1440.0, 2400.0));
    h.run_steps(4);
    select(&mut h, &probe, vec![SelectionItem::Part { id: part(3) }]);
    h.run_steps(6);
    probe.clear();
    type_into_input(&mut h, Some(Role::TextInput), "Pages", "1, 2, 1");
    let sent = dispatched(&probe);
    let [(Command::SetPartPages { pages, .. }, _)] = sent.as_slice() else {
        panic!("one write expected, got {sent:?}");
    };
    assert_eq!(pages.len(), 3, "{pages:?}");
    assert_eq!(pages[0], pages[2]);
    assert_ne!(pages[0], pages[1]);
}

/// The book with a cover without a specification (`…0014`) and one that is a spread (`…0004`)
/// that has its inside page set, in this order.
fn two_covers() -> Recording {
    with_products(recording("book-perfect-cover"), |products| {
        let parts = products[0]["parts"].as_array_mut().expect("parts");
        let mut spread = parts[1].clone();
        let pages = spread["pages"].clone();
        spread["cover"]["source"] =
            json!({ "kind": "spread", "outside": pages[0], "inside": pages[1] });
        let mut plain = parts[1].clone();
        plain["id"] = json!(part(0x14).to_string());
        plain["name"] = json!("Umschlag 2");
        plain["cover"] = Value::Null;
        parts[1] = plain;
        parts.push(spread);
    })
}

#[test]
fn a_cover_change_on_several_parts_keeps_what_each_one_has() {
    let (mut h, probe) = on_the_part_tab(two_covers(), 4);
    select(
        &mut h,
        &probe,
        vec![
            SelectionItem::Part { id: part(0x14) },
            SelectionItem::Part { id: part(4) },
        ],
    );
    probe.clear();
    h.get_by_role_and_label(Role::Switch, "Flaps").click();
    h.run_steps(4);
    let flaps = json!({ "front": "80mm", "back": "80mm" });
    let writes: Vec<(EntityPath, String, Value)> = dispatched(&probe)
        .into_iter()
        .filter_map(|(command, _)| match command {
            Command::SetProperty { path, value } => Some((path.target, path.pointer, value)),
            _ => None,
        })
        .collect();
    assert_eq!(
        writes,
        vec![
            (
                EntityPath::Part { id: part(0x14) },
                "/cover".to_owned(),
                json!({ "source": { "kind": "single_pages" }, "flaps": flaps })
            ),
            (
                EntityPath::Part { id: part(4) },
                "/cover/flaps".to_owned(),
                flaps
            ),
        ],
        "the part with a spread keeps its source"
    );
}

#[test]
fn the_pages_of_a_cover_spread_are_not_offered_while_another_cover_has_single_pages() {
    // Outside and inside only exist on a cover with a spread: written to a cover with single
    // pages they would fail to read back, and the other cover would already be changed.
    let (mut h, probe) = on_the_part_tab(two_covers(), 4);
    assert!(
        has(&h, "Outside") && has(&h, "Inside"),
        "the spread cover alone shows its two pages"
    );
    select(
        &mut h,
        &probe,
        vec![
            SelectionItem::Part { id: part(4) },
            SelectionItem::Part { id: part(0x14) },
        ],
    );
    assert!(
        !has(&h, "Outside") && !has(&h, "Inside"),
        "a cover with single pages in the selection hides them"
    );
    select(
        &mut h,
        &probe,
        vec![
            SelectionItem::Part { id: part(0x14) },
            SelectionItem::Part { id: part(4) },
        ],
    );
    assert!(
        !has(&h, "Outside") && !has(&h, "Inside"),
        "whichever cover comes first"
    );
}

#[test]
fn dragging_the_label_of_a_custom_colour_count_writes_the_count_at_the_end() {
    let rec = with_products(recording("booklet-saddle-16"), |products| {
        products[0]["parts"][0]["colors"] = json!({ "front": 4, "back": 1 });
    });
    let (mut h, probe) = on_the_part_tab(rec, 3);
    h.get_by_role_and_label(Role::ComboBox, "Colours").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Custom")
        .click_accesskit();
    h.run_steps(4);
    probe.clear();
    let from = h
        .get_by_role_and_label(Role::Label, "Front")
        .rect()
        .center();
    h.drag_at(from);
    h.run();
    h.hover_at(from + egui::vec2(8.0, 0.0));
    h.run();
    h.hover_at(from + egui::vec2(20.0, 0.0));
    h.run();
    h.drop_at(from + egui::vec2(20.0, 0.0));
    h.run_steps(4);
    let written: Vec<Value> = dispatched(&probe)
        .into_iter()
        .filter_map(|(command, _)| match command {
            Command::SetProperty { path, value } if path.pointer == "/colors" => Some(value),
            _ => None,
        })
        .collect();
    assert_eq!(
        written,
        vec![json!({ "front": 9, "back": 1 })],
        "the end of the drag writes the count once"
    );
}

#[test]
fn a_spread_cover_on_several_parts_waits_for_the_part_without_pages() {
    let empty = with_products(two_covers(), |products| {
        products[0]["parts"][1]["pages"] = json!([]);
    });
    let (mut h, probe) = on_the_part_tab(empty, 4);
    select(
        &mut h,
        &probe,
        vec![
            SelectionItem::Part { id: part(0x14) },
            SelectionItem::Part { id: part(4) },
        ],
    );
    probe.clear();
    h.get_by_role_and_label(Role::RadioButton, "Spread").click();
    h.run_steps(4);
    assert!(
        dispatched(&probe).is_empty(),
        "nothing is written while one part cannot name its first page"
    );
    assert!(has(&h, "The part has no pages yet; add pages first."));
}

/// The page with `n` as its number in the recordings (1 is the first).
fn page_n(n: u128) -> PageId {
    PageId(uuid::Uuid::from_u128(999 + n))
}

fn on_the_page_tab(page: u128) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = on_inspector(recording("booklet-saddle-16"));
    h.set_size(egui::vec2(1440.0, 2400.0));
    h.run_steps(4);
    select(
        &mut h,
        &probe,
        vec![SelectionItem::Page { id: page_n(page) }],
    );
    (h, probe)
}

#[test]
fn a_page_that_is_selected_takes_the_page_tab_with_its_sections() {
    let (h, _probe) = on_the_page_tab(3);
    let tabs = tabs(&h);
    assert!(
        tabs.iter().any(|(name, usable)| name == "Page" && *usable),
        "{tabs:?}"
    );
    for label in [
        "Content",
        "Finished size from",
        "Rotation",
        "Scaling",
        "Offset",
        "Alignment in the slot",
        "Bleed",
        "Do not output",
    ] {
        assert!(has(&h, label), "no field {label:?}");
    }
    // The fields for experts and those of a choice that is not made stay away.
    assert!(!has(&h, "Custom finished size"));
    assert!(!has(&h, "Horizontal"));
}

#[test]
fn a_rotation_goes_out_as_a_number_for_the_page() {
    let (mut h, probe) = on_the_page_tab(3);
    probe.clear();
    h.get_by_role_and_label(Role::RadioButton, "90°").click();
    h.run_steps(4);
    assert_eq!(
        dispatched(&probe),
        vec![(
            set_property(
                EntityPath::Page { id: page_n(3) },
                "/adjust/rotate",
                json!(90)
            ),
            Some(1)
        )]
    );
}

/// `rec` with the page `n` blank.
fn with_blank_page(mut rec: Recording, n: u128) -> Recording {
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Pages { pages, .. },
            ..
        }) = &mut exchange.result
        {
            for page in pages.iter_mut().filter(|page| page.id == page_n(n)) {
                page.kind = spork_model::job::PageKind::Blank;
            }
        }
    }
    rec
}

#[test]
fn a_blank_page_cannot_be_changed_to_show_a_source_page_from_the_panel() {
    let (mut h, probe) = on_inspector(with_blank_page(recording("booklet-saddle-16"), 3));
    h.set_size(egui::vec2(1440.0, 2400.0));
    h.run_steps(4);
    select(&mut h, &probe, vec![SelectionItem::Page { id: page_n(3) }]);
    probe.clear();
    h.get_by_role_and_label(Role::RadioButton, "Source page")
        .click();
    h.run_steps(4);
    assert!(
        dispatched(&probe).is_empty(),
        "the choice cannot name the source"
    );
    assert!(has(&h, "Pick a source page in the Sources panel first."));
}

/// `rec` with the adjustments of the page `n` changed by `edit`.
fn with_page_adjust(
    mut rec: Recording,
    n: u128,
    edit: impl Fn(&mut spork_model::job::PageAdjust),
) -> Recording {
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Pages { pages, .. },
            ..
        }) = &mut exchange.result
        {
            for page in pages.iter_mut().filter(|page| page.id == page_n(n)) {
                edit(&mut page.adjust);
            }
        }
    }
    rec
}

#[test]
fn a_scale_in_percent_shows_both_values_and_writes_the_whole_scale() {
    let rec = with_page_adjust(recording("booklet-saddle-16"), 3, |adjust| {
        adjust.scale = spork_model::job::ScaleMode::Percent { x: 100.0, y: 100.0 };
    });
    let (mut h, probe) = on_inspector(rec);
    h.set_size(egui::vec2(1440.0, 2400.0));
    h.run_steps(4);
    select(&mut h, &probe, vec![SelectionItem::Page { id: page_n(3) }]);
    assert!(has(&h, "Horizontal") && has(&h, "Vertical"));
    probe.clear();
    type_into(&mut h, "Horizontal", "50");
    let sent = dispatched(&probe);
    assert_eq!(
        sent.iter()
            .map(|(command, _)| command.clone())
            .collect::<Vec<_>>(),
        vec![set_property(
            EntityPath::Page { id: page_n(3) },
            "/adjust/scale",
            json!({ "kind": "percent", "x": 50.0, "y": 100.0 })
        )]
    );
}

#[test]
fn pages_of_a_chunk_that_has_not_come_yet_hold_the_page_tab_back() {
    // The second chunk never comes: a change would reach the pages of the first one only.
    let (mut h, probe) = on_inspector(large_with(&[0]));
    h.set_size(egui::vec2(1440.0, 2400.0));
    h.run_steps(6);
    select(
        &mut h,
        &probe,
        vec![
            SelectionItem::Page { id: page_id(1000) },
            SelectionItem::Page { id: page_id(2500) },
        ],
    );
    assert!(!has(&h, "Rotation"), "the fields wait for every page");
    // The selection of loaded pages alone shows them.
    select(
        &mut h,
        &probe,
        vec![SelectionItem::Page { id: page_id(1000) }],
    );
    assert!(has(&h, "Rotation"));
}

#[test]
fn an_offset_edited_on_one_axis_keeps_the_other_axis_of_each_page() {
    let rec = with_page_adjust(recording("booklet-saddle-16"), 3, |adjust| {
        adjust.offset =
            spork_geom::Point::new(spork_geom::Length::mm(1.0), spork_geom::Length::mm(5.0));
    });
    let rec = with_page_adjust(rec, 4, |adjust| {
        adjust.offset =
            spork_geom::Point::new(spork_geom::Length::mm(2.0), spork_geom::Length::mm(7.0));
    });
    let (mut h, probe) = on_inspector(rec);
    h.set_size(egui::vec2(1440.0, 2400.0));
    h.run_steps(4);
    select(
        &mut h,
        &probe,
        vec![
            SelectionItem::Page { id: page_n(3) },
            SelectionItem::Page { id: page_n(4) },
        ],
    );
    probe.clear();
    type_into_input(&mut h, Some(Role::TextInput), "X", "3");
    let written: Vec<(EntityPath, Value)> = dispatched(&probe)
        .into_iter()
        .filter_map(|(command, _)| match command {
            Command::SetProperty { path, value } if path.pointer == "/adjust/offset" => {
                Some((path.target, value))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        written,
        vec![
            (
                EntityPath::Page { id: page_n(3) },
                json!({ "x": "3mm", "y": "5mm" })
            ),
            (
                EntityPath::Page { id: page_n(4) },
                json!({ "x": "3mm", "y": "7mm" })
            ),
        ]
    );
}

/// The sheet tab of the active sheet of `rec`.
fn on_the_sheet_tab(rec: Recording) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = on_inspector(rec);
    // Wide, so that the choices of a row lie in the window.
    h.set_size(egui::vec2(2400.0, 2400.0));
    h.run_steps(4);
    let tabs = tabs(&h);
    assert!(
        tabs.iter().any(|(name, usable)| name == "Sheet" && *usable),
        "{tabs:?}"
    );
    h.get_by_role_and_label(Role::Tab, "Sheet").click();
    h.run_steps(6);
    (h, probe)
}

#[test]
fn the_sheet_tab_has_the_sheet_sections_and_hides_the_expert_fields() {
    let (h, _probe) = on_the_sheet_tab(recording_with_layouts("book-perfect-cover"));
    for label in [
        "Paper",
        "Gripper margin",
        "Grain direction",
        "Sheet",
        "Orientation",
        "Printing method",
        "Side lay",
    ] {
        assert!(has(&h, label), "no field {label:?}");
    }
    assert!(!has(&h, "Plate"));
    assert!(!has(&h, "Printable area (margins)"));
}

/// The layout of the active sheet in the recordings.
const SHEET_LAYOUT: u128 = 100;

fn sheet_layout() -> EntityPath {
    EntityPath::Layout {
        id: spork_model::LayoutId::from(uuid::Uuid::from_u128(SHEET_LAYOUT)),
    }
}

#[test]
fn a_grain_direction_goes_out_for_the_layout_of_the_sheet() {
    let rec = with_layouts(recording_with_layouts("book-perfect-cover"), |layout| {
        layout.sheet.grain = spork_model::common::Grain::Long;
    });
    let (mut h, probe) = on_the_sheet_tab(rec);
    probe.clear();
    h.get_by_role_and_label(Role::RadioButton, "Short").click();
    h.run_steps(4);
    assert_eq!(
        dispatched(&probe),
        vec![(
            set_property(sheet_layout(), "/sheet/grain", json!("short")),
            Some(1)
        )]
    );
}

#[test]
fn a_fixed_sheet_size_shows_its_size_and_a_size_from_the_layout_shows_its_margins() {
    let rec = with_layouts(recording_with_layouts("book-perfect-cover"), |layout| {
        layout.sheet.sheet_size = spork_model::layout::SheetSizeSpec::FromLayout {
            margins: spork_geom::Insets::default(),
        };
    });
    let (h, _probe) = on_the_sheet_tab(rec);
    assert!(has(&h, "Margins around the block"));
    assert!(!has(&h, "Sheet size"));
    let rec = with_layouts(recording_with_layouts("book-perfect-cover"), |layout| {
        layout.sheet.sheet_size =
            serde_json::from_value(json!({"kind": "fixed", "size": {"w": "720mm", "h": "1020mm"}}))
                .expect("a fixed size");
    });
    let (h, _probe) = on_the_sheet_tab(rec);
    assert!(has(&h, "Sheet size"));
    assert!(!has(&h, "Margins around the block"));
}

#[test]
fn the_first_input_into_the_back_registration_writes_the_whole_correction() {
    let rec = with_layouts(recording_with_layouts("book-perfect-cover"), |layout| {
        layout.sheet.back_registration = None;
    });
    let (mut h, probe) = on_the_sheet_tab(rec);
    // The fields for experts stay under a header of their own.
    assert!(!has(&h, "Back registration: shift right"));
    h.get_all_by_label("Advanced")
        .next()
        .expect("the header of the expert fields")
        .click();
    h.run_steps(4);
    probe.clear();
    type_into(&mut h, "Back registration: shift right", "1.5");
    assert_eq!(
        dispatched(&probe),
        vec![(
            set_property(
                sheet_layout(),
                "/sheet/back_registration",
                json!({
                    "dx": "1.5mm", "dy": "0pt", "rotation": 0.0,
                    "scale_x": 1.0, "scale_y": 1.0, "shear": 0.0
                })
            ),
            Some(1)
        )]
    );
}

/// The inspector of a recording with slot `index` of the first sheet selected.
fn on_a_slot(rec: Recording, index: u32) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = on_inspector(rec);
    h.set_size(egui::vec2(2400.0, 2400.0));
    h.run_steps(4);
    let slot = menu_tests::slot_item(&h, index);
    select(&mut h, &probe, vec![slot]);
    (h, probe)
}

#[test]
fn a_slot_of_a_free_montage_shows_its_definition_and_what_the_engine_placed_in_it() {
    let (h, _probe) = on_a_slot(recording_with_layouts("manual-free"), 0);
    let tabs = tabs(&h);
    assert!(
        tabs.iter().any(|(name, usable)| name == "Slot" && *usable),
        "{tabs:?}"
    );
    for label in [
        "Trim box on the sheet",
        "Rotation (°)",
        "Bleed",
        "Content",
        "Crop marks: top left",
        "Crop marks: bottom right",
        "Position",
    ] {
        assert!(has(&h, label), "no field {label:?}");
    }
    // Neither the fields of the manual change nor those of a choice that is not made.
    assert!(!has(&h, "Leave empty"));
    assert!(!has(&h, "Bleed per edge"));
    assert!(!has(&h, "Label"));
}

#[test]
fn a_change_of_a_slot_of_a_free_montage_writes_the_whole_slot() {
    let (mut h, probe) = on_a_slot(recording_with_layouts("manual-free"), 1);
    probe.clear();
    type_into(&mut h, "Rotation (°)", "45");
    let sent = dispatched(&probe);
    let [(Command::SetProperty { path, value }, Some(_))] = sent.as_slice() else {
        panic!("one change expected: {sent:?}");
    };
    assert_eq!(path.target, sheet_layout());
    assert_eq!(path.pointer, "/generator/slots/1");
    // The slot as it was, with the new angle and nothing else changed.
    assert_eq!(value["rotation"], json!(45.0));
    assert_eq!(value["id"], json!("00000000-0000-0000-0000-0000000001f5"));
    assert_eq!(
        value["trim_rect"],
        json!({"x0": "120mm", "y0": "10mm", "x1": "170mm", "y1": "100mm"})
    );
    assert_eq!(value["content"], json!({"kind": "assigned", "index": 1}));
}

#[test]
fn a_slot_of_another_generator_gets_a_manual_change_and_can_give_it_back() {
    let (mut h, probe) = on_a_slot(recording_with_layouts("book-perfect-cover"), 0);
    for label in ["Shift", "Rotation", "Leave empty"] {
        assert!(has(&h, label), "no field {label:?}");
    }
    assert!(!has(&h, "Trim box on the sheet"));
    // Nothing is changed by hand yet: nothing to remove.
    assert!(!has(&h, "Remove manual change"));
    probe.clear();
    h.get_by_role_and_label(Role::Switch, "Leave empty").click();
    h.run_steps(4);
    let sent = dispatched(&probe);
    let [(Command::SetSlotOverride { layout, value }, Some(_))] = sent.as_slice() else {
        panic!("one change expected: {sent:?}");
    };
    assert_eq!(EntityPath::Layout { id: *layout }, sheet_layout());
    assert!(value.hidden);
    assert_eq!(value.slot.index, 0);
    assert_eq!(value.rotation, None);
}

#[test]
fn a_manual_change_of_a_slot_can_be_removed() {
    let rec = with_layouts(recording_with_layouts("book-perfect-cover"), |layout| {
        layout.overrides = vec![spork_model::layout::SlotOverride {
            slot: menu_tests::key(0),
            offset: spork_geom::Point {
                x: spork_geom::Length::mm(2.0),
                y: spork_geom::Length::mm(0.0),
            },
            rotation: None,
            hidden: false,
        }];
    });
    let (mut h, probe) = on_a_slot(rec, 0);
    probe.clear();
    h.get_by_label("Remove manual change").click();
    h.run_steps(4);
    assert_eq!(
        dispatched(&probe),
        vec![(
            Command::ClearSlotOverride {
                layout: spork_model::LayoutId::from(uuid::Uuid::from_u128(SHEET_LAYOUT)),
                slot: menu_tests::key(0),
            },
            Some(1)
        )]
    );
}

#[test]
fn the_page_link_of_a_slot_selects_the_page_the_engine_placed_in_it() {
    let (mut h, probe) = on_a_slot(recording_with_layouts("manual-free"), 0);
    probe.clear();
    h.get_by_label("Open page").click();
    h.run_steps(4);
    let selections = menu_tests::selections(&probe);
    let [(items, mode)] = selections.as_slice() else {
        panic!("one selection expected: {selections:?}");
    };
    assert_eq!(*mode, spork_session::SelectMode::Replace);
    assert!(
        matches!(items.as_slice(), [SelectionItem::Page { .. }]),
        "{items:?}"
    );
}

#[test]
fn the_pool_of_a_big_job_stays_wanted_in_full_while_a_slot_is_selected() {
    // The page of a manual slot is a field that stays read-only until the whole pool is in. The
    // Pages panel, which asks for chunks of its own, is not there. The store keeps only what the
    // tab wants: when the pages change, the second chunk has to come again.
    let (mut h, probe) = open_inspector(rig_in_workspace_without(
        large(),
        "impose",
        &[PanelId::Pages],
    ));
    h.set_size(egui::vec2(2400.0, 2400.0));
    h.run_steps(8);
    let slot = menu_tests::slot_item(&h, 0);
    select(&mut h, &probe, vec![slot]);
    probe.clear();
    probe.job_changed(
        DocId(1),
        2,
        spork_session::Changes {
            page_order: true,
            ..spork_session::Changes::default()
        },
    );
    h.run_steps(6);
    let asked = probe.requests().iter().any(|request| {
        matches!(
            request,
            Request::GetSlice {
                slice: Slice::Pages { start: 1000, .. },
                ..
            }
        )
    });
    assert!(asked, "the second chunk of the pool is not asked for");
}

#[test]
fn an_invalid_input_stays_with_the_slot_it_was_made_in() {
    let (mut h, probe) = on_a_slot(recording_with_layouts("manual-free"), 0);
    type_into(&mut h, "Rotation (°)", "abc");
    let shown = |h: &Harness<'static, Shell>| h.get_by_label("Rotation (°)").value();
    assert_eq!(shown(&h).as_deref(), Some("abc"), "the draft shows");
    let next = menu_tests::slot_item(&h, 1);
    select(&mut h, &probe, vec![next]);
    assert_ne!(
        shown(&h).as_deref(),
        Some("abc"),
        "the draft of the first slot shows in the second"
    );
    probe.clear();
    type_into(&mut h, "Rotation (°)", "30");
    let sent = dispatched(&probe);
    let [(Command::SetProperty { path, value }, _)] = sent.as_slice() else {
        panic!("one change expected: {sent:?}");
    };
    assert_eq!(path.pointer, "/generator/slots/1");
    assert_eq!(value["rotation"], json!(30.0));
}

/// The layout tab of the layout of the active sheet of `rec`.
fn on_the_layout_tab(rec: Recording) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = on_inspector(rec);
    // Wide and tall, so that the choices and every row lie in the window.
    h.set_size(egui::vec2(2400.0, 2400.0));
    h.run_steps(4);
    let tabs = tabs(&h);
    assert!(
        tabs.iter()
            .any(|(name, usable)| name == "Layout" && *usable),
        "{tabs:?}"
    );
    h.get_by_role_and_label(Role::Tab, "Layout").click();
    h.run_steps(6);
    (h, probe)
}

#[test]
fn the_layout_tab_of_a_signature_layout_has_its_sections_and_hides_the_rows_of_a_grid() {
    let (h, _probe) = on_the_layout_tab(recording_with_layouts("sig-creep"));
    for label in [
        "Name",
        "Fold scheme",
        "Sheets per section",
        "Signature plan",
        "Head trim",
        "Gutter between columns",
        "Block alignment",
    ] {
        assert!(has(&h, label), "no field {label:?}");
    }
    for label in ["Rows", "Slot size", "Horizontal gutter", "Small signature"] {
        assert!(!has(&h, label), "field {label:?} is shown");
    }
}

#[test]
fn the_layout_tab_of_a_grid_shows_the_grid_and_leaves_out_the_gutters_it_does_not_use() {
    let (h, _probe) = on_the_layout_tab(recording_with_layouts("cards-step-repeat"));
    for label in [
        "Rows",
        "Columns",
        "Slot size",
        "Spacing",
        "Horizontal gutter",
    ] {
        assert!(has(&h, label), "no field {label:?}");
    }
    for label in ["Fold scheme", "Gutter between columns"] {
        assert!(!has(&h, label), "field {label:?} is shown");
    }
}

#[test]
fn a_count_takes_auto_or_a_whole_number_and_refuses_the_rest() {
    let rec = with_layouts(recording_with_layouts("sig-creep"), |layout| {
        let mut generator = serde_json::to_value(&layout.generator).expect("a generator");
        generator["sheets_per_section"] = json!(2);
        layout.generator = serde_json::from_value(generator).expect("a generator");
    });
    let (mut h, probe) = on_the_layout_tab(rec);
    probe.clear();
    type_into(&mut h, "Sheets per section", "4");
    assert_eq!(
        dispatched(&probe),
        vec![(
            set_property(sheet_layout(), "/generator/sheets_per_section", json!(4)),
            Some(1)
        )]
    );
    probe.clear();
    type_into(&mut h, "Sheets per section", "0");
    assert!(dispatched(&probe).is_empty(), "0 is below the minimum");
    assert!(
        h.query_by_label_contains("Value outside the allowed range")
            .is_some()
    );
    type_into(&mut h, "Sheets per section", "many");
    assert!(dispatched(&probe).is_empty());
    assert!(h.query_by_label_contains("Number expected").is_some());
    type_into(&mut h, "Sheets per section", "auto");
    assert_eq!(
        dispatched(&probe),
        vec![(
            set_property(
                sheet_layout(),
                "/generator/sheets_per_section",
                json!("auto")
            ),
            Some(1)
        )]
    );
}

#[test]
fn a_plan_by_hand_starts_with_the_scheme_of_the_layout() {
    let (mut h, probe) = on_the_layout_tab(recording_with_layouts("sig-creep"));
    probe.clear();
    h.get_by_role_and_label(Role::RadioButton, "By hand")
        .click();
    h.run_steps(4);
    assert_eq!(
        dispatched(&probe),
        vec![(
            set_property(
                sheet_layout(),
                "/generator/signature_plan",
                json!({ "kind": "manual", "schemes": ["fold.f8"] })
            ),
            Some(1)
        )]
    );
}

#[test]
fn a_pitch_starts_with_the_slot_and_the_gutters_it_replaces() {
    let (x, y) = pitch_after_switching(0);
    // 85 mm + 3 mm and 55 mm + 2 mm, as points.
    assert!((x - 88.0 * 72.0 / 25.4).abs() < 0.01, "{x}");
    assert!((y - 57.0 * 72.0 / 25.4).abs() < 0.01, "{y}");
}

#[test]
fn a_pitch_follows_the_footprint_of_a_slot_turned_by_a_quarter() {
    // The grid advances by the pitch, so a slot turned to 55 x 85 mm needs 58 x 87 mm.
    for turn in [90, 270] {
        let (x, y) = pitch_after_switching(turn);
        assert!((x - 58.0 * 72.0 / 25.4).abs() < 0.01, "{turn}: {x}");
        assert!((y - 87.0 * 72.0 / 25.4).abs() < 0.01, "{turn}: {y}");
    }
    let (x, _) = pitch_after_switching(180);
    assert!((x - 88.0 * 72.0 / 25.4).abs() < 0.01, "{x}");
}

#[test]
fn a_pitch_for_the_best_fit_rotation_leaves_room_for_either_orientation() {
    // The engine picks the upright or the quarter-turned grid, so neither may overlap.
    let (x, y) = pitch_after_switching_with(&json!({ "kind": "auto_best" }));
    assert!((x - 88.0 * 72.0 / 25.4).abs() < 0.01, "{x}");
    assert!((y - 87.0 * 72.0 / 25.4).abs() < 0.01, "{y}");
}

#[test]
fn a_pitch_follows_the_row_heights_and_column_widths_that_replace_the_slot_size() {
    // The grid sizes a row by its height and a column by its width, whatever the slot is.
    let fixed = json!({ "kind": "fixed", "rotation": 0 });
    let (x, y) = pitch_in(
        &fixed,
        &json!({ "row_heights": ["100mm", "60mm"], "col_widths": ["90mm"] }),
    );
    assert!((x - 93.0 * 72.0 / 25.4).abs() < 0.01, "{x}");
    assert!((y - 102.0 * 72.0 / 25.4).abs() < 0.01, "{y}");
    // Smaller overrides leave the slot as it is.
    let (x, y) = pitch_in(
        &fixed,
        &json!({ "row_heights": ["20mm"], "col_widths": ["20mm"] }),
    );
    assert!((x - 88.0 * 72.0 / 25.4).abs() < 0.01, "{x}");
    assert!((y - 57.0 * 72.0 / 25.4).abs() < 0.01, "{y}");
}

#[test]
fn a_pitch_follows_the_rotations_of_the_rows() {
    let rows = |rotations: Value| {
        pitch_after_switching_with(&json!({ "kind": "per_row", "rotations": rotations }))
    };
    // Every row turned: the footprint is turned too.
    let (x, y) = rows(json!([90, 270]));
    assert!((x - 58.0 * 72.0 / 25.4).abs() < 0.01, "{x}");
    assert!((y - 87.0 * 72.0 / 25.4).abs() < 0.01, "{y}");
    // Some rows turned: room for both.
    let (x, y) = rows(json!([0, 90]));
    assert!((x - 88.0 * 72.0 / 25.4).abs() < 0.01, "{x}");
    assert!((y - 87.0 * 72.0 / 25.4).abs() < 0.01, "{y}");
    // None turned: the slot as it is.
    let (x, y) = rows(json!([0, 180]));
    assert!((x - 88.0 * 72.0 / 25.4).abs() < 0.01, "{x}");
    assert!((y - 57.0 * 72.0 / 25.4).abs() < 0.01, "{y}");
}

fn pitch_after_switching(turn: u32) -> (f64, f64) {
    pitch_after_switching_with(&json!({ "kind": "fixed", "rotation": turn }))
}

fn pitch_after_switching_with(rotation: &Value) -> (f64, f64) {
    pitch_in(rotation, &json!({}))
}

/// The pitch (across, down) in points that the choice "Pitch" writes for an 85 x 55 mm slot
/// with gutters of 3 and 2 mm and the given rotation.
fn pitch_in(rotation: &Value, extra: &Value) -> (f64, f64) {
    let rec = with_layouts(recording_with_layouts("cards-step-repeat"), |layout| {
        let mut generator = json!({
            "kind": "step_repeat", "rows": 5, "cols": 3,
            "slot_size": { "w": "85mm", "h": "55mm" },
            "rotation": rotation,
            "spacing": { "kind": "gutters", "h": "3mm", "v": "2mm" },
            "front": { "kind": "same_page" },
            "back": { "kind": "none" },
            "fill_last_sheet": "blank"
        });
        for (key, value) in extra.as_object().expect("an object") {
            generator[key] = value.clone();
        }
        layout.generator = serde_json::from_value(generator).expect("a grid");
    });
    let (mut h, probe) = on_the_layout_tab(rec);
    probe.clear();
    h.get_by_role_and_label(Role::RadioButton, "Pitch").click();
    h.run_steps(4);
    let sent = dispatched(&probe);
    assert_eq!(sent.len(), 1, "{sent:?}");
    let Command::SetProperty { path, value } = &sent[0].0 else {
        panic!("{sent:?}");
    };
    assert_eq!(path.pointer, "/generator/spacing");
    assert_eq!(value["kind"], "pitch");
    let pitch = |key: &str| {
        serde_json::from_value::<spork_geom::Length>(value[key].clone())
            .expect("a length")
            .to_pt()
    };
    (pitch("x"), pitch("y"))
}

// -------------------------------------------------------------------------------------------
// The section Layouts of the tab Job (`panels-core.md` 5.4) and what a new layout starts from
// -------------------------------------------------------------------------------------------

/// The job tab of a recording with the layouts in the store, in a window that shows the whole
/// list.
fn on_the_job_tab_with_layouts(rec: Recording) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = on_inspector(rec);
    h.set_size(egui::vec2(2400.0, 2400.0));
    h.run_steps(6);
    (h, probe)
}

#[test]
fn the_job_tab_lists_the_layouts_with_their_parts_sheets_and_pages() {
    let (h, _probe) = on_the_job_tab_with_layouts(recording_with_layouts("booklet-saddle-16"));
    assert!(has(&h, "Layouts"), "the section has a title");
    let rows: Vec<String> = h
        .query_all_by_role(Role::Button)
        .filter_map(|node| node.accesskit_node().label())
        .filter(|label| label.contains(" sheets · "))
        .collect();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(rows[0].contains("1 parts"), "{rows:?}");
    assert!(rows[0].contains("16 pages"), "{rows:?}");
}

/// The labels of the rows of the list of layouts.
fn layout_rows(h: &Harness<'static, Shell>) -> Vec<String> {
    h.query_all_by_role(Role::Button)
        .filter_map(|node| node.accesskit_node().label())
        .filter(|label| label.contains(" sheets · "))
        .collect()
}

#[test]
fn a_layout_whose_pages_are_divided_by_rules_shows_a_dash_for_the_pages() {
    // The pages that the rules, the layouts before it and the sheet limits leave a layout are the
    // engine's to count (E9): the sum of the pages of its parts would be wrong.
    let mut rec = recording_with_layouts("booklet-saddle-16");
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Layout { layout },
            ..
        }) = &mut exchange.result
        {
            layout
                .assignment
                .rules
                .push(spork_model::layout::AssignRule::SheetCount { first_n_sheets: 1 });
        }
    }
    let (h, _probe) = on_the_job_tab_with_layouts(rec);
    let rows = layout_rows(&h);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(rows[0].ends_with("– pages"), "{rows:?}");
}

#[test]
fn layouts_that_share_a_part_show_a_dash_for_the_pages() {
    let mut rec = recording_with_layouts("booklet-saddle-16");
    let mut second = None;
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Layout { layout },
            ..
        }) = &exchange.result
            && second.is_none()
        {
            let mut copy = (**layout).clone();
            copy.id = spork_model::LayoutId::from(uuid::Uuid::from_u128(0x77));
            second = Some(copy);
        }
    }
    let second = second.expect("a layout");
    // The layout comes late, after the job has moved on: the newest revision the recording knows.
    let revision = rec
        .exchanges
        .iter()
        .filter_map(|e| match &e.result {
            Ok(Response::Slice { revision, .. } | Response::Done { revision, .. }) => {
                Some(*revision)
            }
            _ => None,
        })
        .max()
        .expect("a revision");
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Layouts { layouts },
            ..
        }) = &mut exchange.result
        {
            layouts.push(second.id);
        }
    }
    rec.exchanges.push(Exchange {
        request: Request::GetSlice {
            doc: DocId(1),
            slice: Slice::Layout { id: second.id },
        },
        result: Ok(Response::Slice {
            revision,
            data: SliceData::Layout {
                layout: Box::new(second),
            },
        }),
        events: Vec::new(),
    });
    let (mut h, _probe) = on_the_job_tab_with_layouts(rec);
    h.run_steps(10);
    let rows = layout_rows(&h);
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(rows.iter().all(|row| row.ends_with("– pages")), "{rows:?}");
}

#[test]
fn a_click_on_a_layout_shows_its_first_sheet() {
    let (mut h, probe) = on_the_job_tab_with_layouts(recording_with_layouts("booklet-saddle-16"));
    probe.clear();
    let row = h
        .query_all_by_role(Role::Button)
        .find(|node| {
            node.accesskit_node()
                .label()
                .is_some_and(|l| l.contains(" sheets · "))
        })
        .expect("a layout row");
    row.click();
    h.run_steps(4);
    let shown = probe.requests().into_iter().any(|request| {
        matches!(
            request,
            Request::UpdateView {
                change: ViewChange::Show {
                    sheet: 0,
                    side: spork_geom::Side::Front,
                    ..
                },
                ..
            }
        )
    });
    assert!(shown, "{:?}", probe.requests());
}

#[test]
fn a_layout_is_copied_and_removed_by_the_buttons_of_its_row() {
    let (mut h, probe) = on_the_job_tab_with_layouts(recording_with_layouts("booklet-saddle-16"));
    probe.clear();
    let copy = h
        .query_all_by_role(Role::Button)
        .find(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l.starts_with("Copy layout"))
        })
        .expect("the copy button");
    copy.click();
    h.run_steps(4);
    assert!(
        dispatched(&probe)
            .iter()
            .any(|(c, _)| matches!(c, Command::DuplicateLayout { at: None, .. })),
        "{:?}",
        probe.requests()
    );
    probe.clear();
    let remove = h
        .query_all_by_role(Role::Button)
        .find(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l.starts_with("Remove layout"))
        })
        .expect("the remove button");
    remove.click();
    h.run_steps(4);
    assert!(
        dispatched(&probe)
            .iter()
            .any(|(c, _)| matches!(c, Command::RemoveLayout { .. })),
        "{:?}",
        probe.requests()
    );
}

#[test]
fn a_new_layout_of_a_kind_starts_with_the_defaults_and_is_shown() {
    let (mut h, probe) = on_the_job_tab_with_layouts(recording_with_layouts("booklet-saddle-16"));
    probe.clear();
    h.get_by_role_and_label(Role::Button, "New layout").click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "Step & repeat")
        .click();
    h.run_steps(4);
    let requests = probe.requests();
    assert!(
        requests
            .iter()
            .find(|r| !matches!(r, Request::GetSlice { .. }))
            .is_some_and(|r| matches!(r, Request::BeginTx { .. })),
        "{requests:?}"
    );
    let added: Vec<_> = dispatched(&probe)
        .into_iter()
        .filter_map(|(c, _)| match c {
            Command::AddLayout { layout, .. } => Some(layout),
            _ => None,
        })
        .collect();
    assert_eq!(added.len(), 1, "{requests:?}");
    assert_eq!(added[0].name, "Step & repeat 1");
    assert!(matches!(
        added[0].generator,
        spork_model::layout::Generator::StepRepeat { .. }
    ));
    assert!(
        requests
            .iter()
            .any(|r| matches!(r, Request::CommitTx { .. }))
    );
    assert!(matches!(
        requests.last(),
        Some(Request::UpdateView {
            change: ViewChange::Show { sheet: 0, .. },
            ..
        })
    ));
}

#[test]
fn the_rules_of_the_page_assignment_are_written_as_a_whole_list() {
    let (mut h, probe) = on_the_job_tab_with_layouts(recording_with_layouts("booklet-saddle-16"));
    probe.clear();
    h.get_by_role_and_label(Role::Button, "Add rule").click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "Page range").click();
    h.run_steps(4);
    let writes: Vec<_> = dispatched(&probe)
        .into_iter()
        .filter_map(|(c, _)| match c {
            Command::SetProperty { path, value } if path.pointer == "/assignment/rules" => {
                Some(value)
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        writes,
        vec![json!([{ "kind": "page_range", "range": "1-n" }])]
    );
}

#[test]
fn the_menu_command_for_a_new_layout_adds_one_that_takes_the_selected_part() {
    let (mut h, probe) = on_inspector(recording_with_layouts("booklet-saddle-16"));
    select(&mut h, &probe, vec![SelectionItem::Part { id: part(3) }]);
    probe.clear();
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::new("job.new_layout.signature"));
    h.run_steps(4);
    let added: Vec<_> = dispatched(&probe)
        .into_iter()
        .filter_map(|(c, _)| match c {
            Command::AddLayout { layout, .. } => Some(layout),
            _ => None,
        })
        .collect();
    assert_eq!(added.len(), 1, "{:?}", probe.requests());
    // The job has a signature layout already: the name counts on.
    assert_eq!(added[0].name, "Signature 2");
    assert_eq!(added[0].parts, vec![part(3)]);
    assert!(
        probe
            .requests()
            .iter()
            .any(|r| matches!(r, Request::UpdateView { .. })),
        "the new layout is shown"
    );
}

/// The layouts added by the requests the probe saw.
fn added_layouts(probe: &Probe) -> Vec<spork_model::Layout> {
    dispatched(probe)
        .into_iter()
        .filter_map(|(c, _)| match c {
            Command::AddLayout { layout, .. } => Some(*layout),
            _ => None,
        })
        .collect()
}

#[test]
fn a_new_layout_starts_from_the_entries_of_the_default_press_and_paper() {
    // The press decides the sheet, the work style and the plate, the paper the grain: the ids
    // alone, written after the layout was made, would leave all of that at the defaults.
    let settings = Settings {
        default_press: Some(AssetId::new("press.offset-52x74-perfector").expect("an id")),
        default_paper: Some(AssetId::new("paper.coated-100").expect("an id")),
        ..Settings::default()
    };
    let (mut h, probe) = open_inspector(rig_on(
        recording_with_layouts("booklet-saddle-16"),
        Lang::En,
        settings,
    ));
    probe.clear();
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::new("job.new_layout.signature"));
    h.run_steps(8);
    let added = added_layouts(&probe);
    assert_eq!(added.len(), 1, "{:?}", probe.requests());
    let sheet = &added[0].sheet;
    assert_eq!(
        sheet.press.as_ref().map(AssetId::as_str),
        Some("press.offset-52x74-perfector")
    );
    assert_eq!(
        sheet.paper.as_ref().map(AssetId::as_str),
        Some("paper.coated-100")
    );
    assert_eq!(sheet.work_style, spork_model::layout::WorkStyle::Perfecting);
    assert!(
        matches!(
            sheet.sheet_size,
            spork_model::layout::SheetSizeSpec::Fixed { .. }
        ),
        "{:?}",
        sheet.sheet_size
    );
    assert!(sheet.plate.is_some(), "the plate of the press");
    // The job and the entries are asked for first; then the transaction is whole and the layout
    // shown.
    let requests = probe.requests();
    let reads = |r: &Request| matches!(r, Request::GetAsset { .. } | Request::GetSlice { .. });
    assert!(requests.iter().take(3).all(reads), "{requests:?}");
    assert_eq!(
        requests
            .iter()
            .filter(|r| matches!(r, Request::GetAsset { .. }))
            .count(),
        2,
        "{requests:?}"
    );
    assert!(
        requests
            .iter()
            .find(|r| !reads(r))
            .is_some_and(|r| matches!(r, Request::BeginTx { .. })),
        "{requests:?}"
    );
    assert!(
        requests
            .iter()
            .any(|r| matches!(r, Request::CommitTx { .. }))
    );
    assert!(matches!(
        requests.last(),
        Some(Request::UpdateView {
            change: ViewChange::Show { .. },
            ..
        })
    ));
}

#[test]
fn a_new_layout_needs_no_panel_that_holds_the_job() {
    // No panel of the workspace asks for the meta data, the products or the layouts: the command
    // reads the job from the session itself instead of finding nothing in the store.
    let (mut h, probe) = rig_in_workspace_without(
        recording_with_layouts("booklet-saddle-16"),
        "impose",
        &[PanelId::Inspector, PanelId::Structure],
    );
    h.run_steps(6);
    probe.clear();
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::new("job.new_layout.signature"));
    h.run_steps(8);
    let added = added_layouts(&probe);
    assert_eq!(added.len(), 1, "{:?}", probe.requests());
    // The job has a signature layout already: the name counts on.
    assert_eq!(added[0].name, "Signature 2");
    assert!(
        probe
            .requests()
            .iter()
            .any(|r| matches!(r, Request::CommitTx { .. })),
        "{:?}",
        probe.requests()
    );
}

#[test]
fn a_new_layout_with_default_assets_is_not_added_while_another_transaction_is_open() {
    // The entries arrive before the transaction starts: if the session refuses its beginning,
    // the layout must not be dispatched, nor the commit of the other gesture's transaction.
    let settings = Settings {
        default_press: Some(AssetId::new("press.offset-52x74-perfector").expect("an id")),
        default_paper: Some(AssetId::new("paper.coated-100").expect("an id")),
        ..Settings::default()
    };
    let (mut h, probe) = open_inspector(rig_on(
        recording_with_layouts("booklet-saddle-16"),
        Lang::En,
        settings,
    ));
    probe.refuse_begin_tx();
    probe.clear();
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::new("job.new_layout.signature"));
    h.run_steps(8);
    let requests = probe.requests();
    assert!(
        requests
            .iter()
            .any(|r| matches!(r, Request::BeginTx { .. })),
        "{requests:?}"
    );
    assert!(
        !requests.iter().any(|r| matches!(
            r,
            Request::Dispatch { .. } | Request::CommitTx { .. } | Request::UpdateView { .. }
        )),
        "{requests:?}"
    );
}

/// The booklet with the sizes of its pages, whose product takes its finished size from them.
fn pages_of_a4_size_without_a_fixed_size() -> Recording {
    with_products(
        analysed(recording_with_layouts("booklet-saddle-16")),
        |products| {
            products[0]["finished_size"] = json!({ "kind": "from_pages" });
        },
    )
}

#[test]
fn the_slots_of_a_new_grid_layout_take_the_size_of_the_first_page() {
    // A product whose size comes from its pages has no size of its own: the slots start at the
    // trim of the first page (148 x 210 mm here), not at the size of a business card.
    let (mut h, probe) = on_inspector(pages_of_a4_size_without_a_fixed_size());
    select(&mut h, &probe, vec![SelectionItem::Part { id: part(3) }]);
    probe.clear();
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::new("job.new_layout.step_repeat"));
    h.run_steps(8);
    let added = added_layouts(&probe);
    assert_eq!(added.len(), 1, "{:?}", probe.requests());
    let spork_model::layout::Generator::StepRepeat { slot_size, .. } = &added[0].generator else {
        panic!("a grid layout: {:?}", added[0].generator);
    };
    let (w, h_) = (
        slot_size.w.convert(spork_geom::Unit::Mm).value(),
        slot_size.h.convert(spork_geom::Unit::Mm).value(),
    );
    assert!(
        (w - 148.0).abs() < 0.2 && (h_ - 210.0).abs() < 0.2,
        "{w} x {h_}"
    );
}

#[test]
fn distributing_pages_shows_the_job_tab_from_whatever_tab_the_inspector_is_on() {
    let (mut h, probe) = on_the_layout_tab(recording_with_layouts("booklet-saddle-16"));
    assert!(
        has(&h, "Fold scheme"),
        "the layout tab shows the fields of the layout"
    );
    probe.clear();
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::new("job.distribute_pages"));
    h.run_steps(6);
    assert!(
        has(&h, "Layouts"),
        "the job tab with the section Layouts is in front"
    );
    assert!(!has(&h, "Fold scheme"), "the layout tab is gone");
}

#[test]
fn another_kind_of_generator_replaces_the_whole_generator_by_its_defaults() {
    let (mut h, probe) = on_the_layout_tab(recording_with_layouts("booklet-saddle-16"));
    probe.clear();
    // The seven kinds side by side are wider than the window the other tests use.
    h.set_size(egui::vec2(3600.0, 2400.0));
    h.run_steps(4);
    h.get_by_role_and_label(Role::RadioButton, "Grid (step and repeat)")
        .click();
    h.run_steps(4);
    let writes: Vec<_> = dispatched(&probe)
        .into_iter()
        .filter_map(|(c, _)| match c {
            Command::SetProperty { path, value } if path.pointer == "/generator" => Some(value),
            _ => None,
        })
        .collect();
    assert_eq!(writes.len(), 1, "{:?}", probe.requests());
    assert_eq!(writes[0]["kind"], "step_repeat");
    // The whole object, with what the grid needs: not only its kind.
    assert!(writes[0].get("slot_size").is_some(), "{}", writes[0]);
    assert!(writes[0].get("rows").is_some(), "{}", writes[0]);
}

#[test]
fn a_grid_made_by_the_switch_of_the_generator_takes_the_size_of_the_first_page() {
    let (mut h, probe) = on_the_layout_tab(pages_of_a4_size_without_a_fixed_size());
    probe.clear();
    h.set_size(egui::vec2(3600.0, 2400.0));
    h.run_steps(4);
    h.get_by_role_and_label(Role::RadioButton, "Grid (step and repeat)")
        .click();
    h.run_steps(4);
    let written = dispatched(&probe)
        .into_iter()
        .find_map(|(c, _)| match c {
            Command::SetProperty { path, value } if path.pointer == "/generator" => Some(value),
            _ => None,
        })
        .expect("the generator is written");
    let mm = |v: &Value| -> f64 {
        v.as_str()
            .and_then(|s| s.strip_suffix("mm"))
            .and_then(|s| s.parse().ok())
            .unwrap_or(f64::NAN)
    };
    let (w, h_) = (
        mm(&written["slot_size"]["w"]),
        mm(&written["slot_size"]["h"]),
    );
    assert!(
        (w - 148.0).abs() < 0.2 && (h_ - 210.0).abs() < 0.2,
        "{}",
        written["slot_size"]
    );
}

// -----------------------------------------------------------------------------------------------
// U3: the lip of a saddle-stitched booklet (`panels-core.md` 13.1 no. 3, 5.2.1, 5.2.4)
// -----------------------------------------------------------------------------------------------

/// `booklet-saddle-16` with a lip of 8 mm in the binding of the product and `lip` in the cell
/// of its layout.
fn booklet_with_lip(lip: &Value) -> Recording {
    let rec = with_products(recording_with_layouts("booklet-saddle-16"), |products| {
        products[0]["binding"] = json!({ "kind": "saddle_stitch", "lip": "8mm" });
    });
    with_layouts(rec, |layout| {
        let mut generator = serde_json::to_value(&layout.generator).expect("a generator");
        generator["cell"]["lip"] = lip.clone();
        layout.generator = serde_json::from_value(generator).expect("a generator");
    })
}

fn booklet_layout() -> EntityPath {
    EntityPath::Layout {
        id: spork_model::LayoutId::from(uuid::Uuid::from_u128(100)),
    }
}

/// The text, the label and the description of the input of the lip.
fn lip_input(h: &Harness<'static, Shell>) -> (String, Option<String>) {
    let node = h.get_by_role_and_label(Role::TextInput, "Lip");
    let node = node.accesskit_node();
    (node.value().unwrap_or_default(), node.description())
}

#[test]
fn a_lip_of_zero_shows_the_lip_of_the_binding_and_a_sum_goes_out_as_a_length() {
    let (mut h, probe) = on_the_layout_tab(booklet_with_lip(&json!("0mm")));
    // ↳ with the value of the binding.
    assert_eq!(
        lip_input(&h),
        ("8".to_owned(), Some("mm, inherited".to_owned()))
    );
    assert!(h.query_by_label("Reset Lip to automatic").is_none());
    probe.clear();
    type_into(&mut h, "Lip", "10mm + 2pt");
    let sent = dispatched(&probe);
    assert_eq!(sent.len(), 1, "{sent:?}");
    let (Command::SetProperty { path, value }, revision) = &sent[0] else {
        panic!("{sent:?}");
    };
    assert_eq!(path.target, booklet_layout());
    assert_eq!(path.pointer, "/generator/cell/lip");
    assert_eq!(*revision, Some(1));
    let pt = serde_json::from_value::<spork_geom::Length>(value.clone())
        .expect("a length")
        .to_pt();
    assert!(
        // The model keeps a length to the micrometre.
        (pt - (spork_geom::Unit::Mm.to_pt(10.0) + 2.0)).abs() < 1e-4,
        "{value}"
    );
}

#[test]
fn a_lip_set_by_hand_has_a_pencil_that_sends_zero_and_the_screen_reader_says_so() {
    // The value the sum `10mm + 2pt` gives, as the session holds it after the change (and again
    // after an undo of the reset).
    let lip = serde_json::to_value(spork_geom::Length::pt(
        spork_geom::Unit::Mm.to_pt(10.0) + 2.0,
    ))
    .expect("a length");
    let (mut h, probe) = on_the_layout_tab(booklet_with_lip(&lip));
    // Rounded to the places of the unit; "Lip, 10.706, mm, manually overridden".
    assert_eq!(
        lip_input(&h),
        (
            "10.706".to_owned(),
            Some("mm, manually overridden".to_owned())
        )
    );
    probe.clear();
    h.get_by_label("Reset Lip to automatic").click();
    h.run_steps(4);
    assert_eq!(
        dispatched(&probe),
        vec![(
            set_property(booklet_layout(), "/generator/cell/lip", json!("0mm")),
            Some(1)
        )]
    );
}

#[test]
fn an_invalid_lip_stays_a_draft_and_escape_throws_it_away() {
    let (mut h, probe) = on_the_layout_tab(booklet_with_lip(&json!("0mm")));
    probe.clear();
    type_into(&mut h, "Lip", "10mm +");
    assert!(dispatched(&probe).is_empty());
    assert_eq!(lip_input(&h).0, "10mm +");
    h.get_by_role_and_label(Role::TextInput, "Lip").focus();
    h.run_steps(2);
    h.key_press(Key::Escape);
    h.run_steps(4);
    assert!(dispatched(&probe).is_empty());
    assert_eq!(lip_input(&h).0, "8");
}

// --- The position of a slot and the ruler origin (M11f2b) -----------------------------------

/// The free montage with a paper of 320 × 225 mm, a printable area 5 mm inside it and a plate
/// reaching 10 mm beyond it on the left and 20 mm below; its first slot is at 10 mm, 10 mm and
/// 90 × 50 mm large.
fn framed_montage(plate: bool) -> Recording {
    use spork_geom::Rect;

    let mut rec = recording_with_layout("manual-free");
    let mm = |v: f64| v * 72.0 / 25.4;
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Sheet { sheet, .. },
            ..
        }) = &mut exchange.result
        {
            let paper = sheet.paper_rect;
            sheet.printable_rect = Rect::new(
                paper.x0 + mm(5.0),
                paper.y0 + mm(5.0),
                paper.x1 - mm(5.0),
                paper.y1 - mm(5.0),
            );
            sheet.plate_rect = plate.then(|| {
                Rect::new(
                    paper.x0 - mm(10.0),
                    paper.y0 - mm(20.0),
                    paper.x1 + mm(10.0),
                    paper.y1 + mm(25.0),
                )
            });
        }
    }
    rec
}

/// The inspector with the first slot of the montage selected, the rulers at `origin`.
fn on_slot(area: RulerBox, corner: RulerCorner, plate: bool) -> (Harness<'static, Shell>, Probe) {
    let settings = Settings {
        ruler_origin: RulerOrigin { area, corner },
        ..Settings::default()
    };
    let (mut h, probe) = open_inspector(rig_on(framed_montage(plate), Lang::En, settings));
    h.set_size(egui::vec2(1440.0, 2400.0));
    h.run_steps(4);
    let item = menu_tests::slot_item(&h, 0);
    select(&mut h, &probe, vec![item]);
    probe.clear();
    (h, probe)
}

fn field_value(h: &Harness<'static, Shell>, label: &str) -> String {
    h.get_by_role_and_label(Role::TextInput, label)
        .accesskit_node()
        .value()
        .unwrap_or_default()
}

/// The trim rectangle of the slot that was written last, in millimetres `[x0, y0, x1, y1]`.
fn written_rect(probe: &Probe) -> [f64; 4] {
    let (command, _) = dispatched(probe).pop().expect("a write");
    let Command::SetProperty { path, value } = command else {
        panic!("{command:?}");
    };
    assert_eq!(path.pointer, "/generator/slots/0");
    ["x0", "y0", "x1", "y1"].map(|name| {
        let length: spork_geom::Length =
            serde_json::from_value(value["trim_rect"][name].clone()).expect("a length");
        length.to_pt() * 25.4 / 72.0
    })
}

fn close_to(a: [f64; 4], b: [f64; 4]) {
    assert!(
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3),
        "{a:?} {b:?}"
    );
}

#[test]
fn the_position_of_a_slot_is_that_of_the_corner_of_the_ruler_origin() {
    use RulerBox::{Plate, Printable, Sheet};
    use RulerCorner::{BottomLeft, TopLeft};

    for (area, corner, plate, x, y) in [
        (Sheet, BottomLeft, false, "10", "10"),
        (Sheet, TopLeft, false, "10", "165"),
        (Printable, BottomLeft, false, "5", "5"),
        (Printable, TopLeft, false, "5", "160"),
        (Plate, BottomLeft, true, "20", "30"),
        (Plate, TopLeft, true, "20", "190"),
        // Without a plate the rulers start at the paper.
        (Plate, TopLeft, false, "10", "165"),
    ] {
        let (h, _probe) = on_slot(area, corner, plate);
        let at = format!("{area:?} {corner:?} {plate}");
        assert!(
            field_value(&h, "x").starts_with(x),
            "{at}: {}",
            field_value(&h, "x")
        );
        assert!(
            field_value(&h, "y").starts_with(y),
            "{at}: {}",
            field_value(&h, "y")
        );
        assert!(field_value(&h, "Width").starts_with("90"), "{at}");
        assert!(field_value(&h, "Height").starts_with("50"), "{at}");
        // The line "Position" says the same.
        assert!(
            h.query_all_by_label_contains(&format!("x {x}"))
                .next()
                .is_some(),
            "{at}"
        );
    }
}

#[test]
fn a_montage_on_a_sheet_sized_from_the_layout_counts_from_its_margins() {
    // With a sheet size from the layout the engine puts the montage at the margins (here
    // 5 mm left, 8 mm below); the stored rectangles are relative to that point.
    let mm = |v: f64| v * 72.0 / 25.4;
    let mut rec = framed_montage(false);
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Sheet { sheet, .. },
            ..
        }) = &mut exchange.result
        {
            let paper = sheet.paper_rect;
            sheet.form_rect = Some(spork_geom::Rect::new(
                paper.x0 + mm(5.0),
                paper.y0 + mm(8.0),
                paper.x0 + mm(105.0),
                paper.y0 + mm(68.0),
            ));
        }
    }
    let (mut h, probe) = open_inspector(rig_on(rec, Lang::En, Settings::default()));
    h.set_size(egui::vec2(1440.0, 2400.0));
    h.run_steps(4);
    let item = menu_tests::slot_item(&h, 0);
    select(&mut h, &probe, vec![item]);
    probe.clear();
    assert!(
        field_value(&h, "x").starts_with("15"),
        "{}",
        field_value(&h, "x")
    );
    assert!(
        field_value(&h, "y").starts_with("18"),
        "{}",
        field_value(&h, "y")
    );
    type_into(&mut h, "x", "20");
    close_to(written_rect(&probe), [15.0, 10.0, 105.0, 60.0]);
}

#[test]
fn slots_on_different_sheets_each_count_from_their_own_sheet() {
    use spork_session::Slice;

    // Sheet 1 of the montage puts it 15 mm from the left edge, sheet 2 25 mm (other margins).
    let mm = |v: f64| v * 72.0 / 25.4;
    let mut rec = framed_montage(false);
    let mut second = None;
    for exchange in &mut rec.exchanges {
        if let (
            Request::GetSlice {
                doc,
                slice: Slice::Sheet { layout, .. },
            },
            Ok(Response::Slice {
                data: SliceData::Sheet { sheet, .. },
                ..
            }),
        ) = (&exchange.request, &mut exchange.result)
        {
            let paper = sheet.paper_rect;
            let at = |left: f64| {
                Some(spork_geom::Rect::new(
                    paper.x0 + mm(left),
                    paper.y0,
                    paper.x0 + mm(left + 100.0),
                    paper.y0 + mm(60.0),
                ))
            };
            sheet.form_rect = at(5.0);
            let mut result = exchange.result.clone();
            if let Ok(Response::Slice {
                data: SliceData::Sheet { sheet, .. },
                ..
            }) = &mut result
            {
                sheet.form_rect = at(15.0);
            }
            second = Some(Exchange {
                request: Request::GetSlice {
                    doc: *doc,
                    slice: Slice::Sheet {
                        layout: *layout,
                        index: 1,
                    },
                },
                result,
                events: Vec::new(),
            });
        }
    }
    rec.exchanges.push(second.expect("the sheet slice"));
    let (mut h, probe) = open_inspector(rig_on(rec, Lang::En, Settings::default()));
    h.set_size(egui::vec2(1440.0, 2400.0));
    h.run_steps(4);
    let first = menu_tests::slot_item(&h, 0);
    let SelectionItem::Slot { layout, slot, .. } = first else {
        panic!("{first:?}");
    };
    let other = SelectionItem::Slot {
        layout,
        sheet: 1,
        slot,
    };
    select(&mut h, &probe, vec![first, other]);
    h.run_steps(8);
    probe.clear();
    // The two slots lie at 15 and 25 mm: no common x; the same y.
    assert!(
        !field_value(&h, "x").starts_with("15"),
        "{}",
        field_value(&h, "x")
    );
    assert!(
        field_value(&h, "y").starts_with("10"),
        "{}",
        field_value(&h, "y")
    );
    // x = 20 mm puts each at 20 mm on its own sheet.
    type_into(&mut h, "x", "20");
    let written: Vec<f64> = dispatched(&probe)
        .into_iter()
        .filter_map(|(command, _)| match command {
            Command::SetProperty { value, .. } => {
                let length: spork_geom::Length =
                    serde_json::from_value(value["trim_rect"]["x0"].clone()).ok()?;
                Some(length.to_pt() * 25.4 / 72.0)
            }
            _ => None,
        })
        .collect();
    assert!(
        written.iter().any(|x| (x - 15.0).abs() < 1e-3)
            && written.iter().any(|x| (x - 5.0).abs() < 1e-3),
        "{written:?}"
    );
}

#[test]
fn what_is_typed_for_a_slot_is_written_in_sheet_coordinates() {
    use RulerBox::{Plate, Printable, Sheet};
    use RulerCorner::{BottomLeft, TopLeft};

    // Sheet, bottom left: ruler and sheet coordinates are the same.
    let (mut h, probe) = on_slot(Sheet, BottomLeft, false);
    type_into(&mut h, "y", "30");
    close_to(written_rect(&probe), [10.0, 30.0, 100.0, 80.0]);

    // Printable, top left: 20 mm below the top of the printable area (220 mm).
    let (mut h, probe) = on_slot(Printable, TopLeft, false);
    type_into(&mut h, "y", "20");
    close_to(written_rect(&probe), [10.0, 150.0, 100.0, 200.0]);

    // Plate, bottom left: the plate starts 10 mm left of the paper.
    let (mut h, probe) = on_slot(Plate, BottomLeft, true);
    type_into(&mut h, "x", "25");
    close_to(written_rect(&probe), [15.0, 10.0, 105.0, 60.0]);

    // Plate, top left: the height grows downwards, the top edge stays.
    let (mut h, probe) = on_slot(Plate, TopLeft, true);
    type_into(&mut h, "Height", "70");
    close_to(written_rect(&probe), [10.0, -10.0, 100.0, 60.0]);

    // Bottom left: the bottom edge stays.
    let (mut h, probe) = on_slot(Sheet, BottomLeft, false);
    type_into(&mut h, "Width", "100");
    close_to(written_rect(&probe), [10.0, 10.0, 110.0, 60.0]);

    // Smaller than a point is refused.
    let (mut h, probe) = on_slot(Sheet, BottomLeft, false);
    type_into(&mut h, "Width", "0");
    assert!(dispatched(&probe).is_empty());
}
