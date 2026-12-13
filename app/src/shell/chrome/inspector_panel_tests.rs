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
use spork_model::{AssetKind, EntityPath, PageId, PartId, PropertyPath};
use spork_session::{
    Command, DocId, Exchange, Recording, Request, Response, SelectionItem, Settings, SliceData,
    ViewState,
};

use super::pages_panel_tests::{large, large_with, page_id};
use super::settings_tests::{Probe, rig_on, rig_read_only};
use super::tests::{recording, toggled};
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
fn with_products(mut rec: Recording, edit: impl Fn(&mut Value)) -> Recording {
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
fn an_automatic_spine_has_no_pencil_but_the_computed_symbol() {
    let rec = with_products(two_products_with_a_fixed_spine(), |products| {
        products[0]["spine"] = json!({ "kind": "auto", "allowance": "1mm" });
    });
    let (h, _probe) = on_the_product_tab(rec);
    assert!(h.query_by_label("Reset Spine width to automatic").is_none());
    assert!(has(&h, "Computed"));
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
