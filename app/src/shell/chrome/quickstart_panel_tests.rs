// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the quick start and of the panel "Layout suggestions" in the shell
//! (`docs/specs/ui/panels-core.md` 10 and 11): what a dropped PDF starts, what the steps send to
//! the session and what a suggestion does when it is taken over.

use std::collections::BTreeMap;

use egui::{Event, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use spork_i18n::Lang;
use spork_model::job::PartKind;
use spork_model::{Generator, PartId};
use spork_session::{
    Command, DocId, Event as SessionEvent, Recording, Remember, Request, Response, Settings,
    SliceData, TaskOutcome, TaskSpec, ViewChange,
};

use super::core_panel_tests::started;
use super::drop_tests::drop_files;
use super::inspector_panel_tests::with_products;
use super::preview_panel_tests::analysed;
use super::settings_tests::{Probe, click, on, rig, rig_on, rig_read_only};
use super::tests::{doc, recording};
use super::*;
use crate::panels::quickstart::model::Card;

/// The booklet with its sources analysed and no product: its sixteen pages wait for the quick
/// start, on the start page.
fn unplaced() -> Recording {
    with_products(analysed(recording("booklet-saddle-16")), |products| {
        *products = json!([]);
    })
}

/// The shell of `rec` with the quick start in front (the workspace "Start").
fn on_start(rec: Recording) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "start" })),
    );
    h.run_steps(10);
    probe.clear();
    (h, probe)
}

/// The shell with no document, German, so that the name of a new document is the one of the
/// recording `empty`.
fn no_document() -> (Harness<'static, Shell>, Probe) {
    let (h, probe) = on(
        recording("empty"),
        Lang::De,
        Settings::default(),
        false,
        None,
    );
    probe.list_after_new(&doc(1, None, true, false));
    (h, probe)
}

/// Every button of that name (a command can have its button in the tool bar and on the page).
fn buttons<'h>(h: &'h Harness<'static, Shell>, label: &str) -> Vec<egui_kittest::Node<'h>> {
    h.query_all_by_role(Role::Button)
        .filter(|node| node.accesskit_node().label().as_deref() == Some(label))
        .collect()
}

/// The commands the session was asked to dispatch, in order.
fn dispatched(probe: &Probe) -> Vec<Command> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::Dispatch { command, .. } => Some(command),
            _ => None,
        })
        .collect()
}

/// The card of suggestion `number` (counted from 1).
fn variant<'h>(h: &'h Harness<'static, Shell>, number: usize) -> egui_kittest::Node<'h> {
    let prefix = format!("Variant {number}: ");
    h.query_all_by_role(Role::RadioButton)
        .find(|node| {
            node.accesskit_node()
                .label()
                .is_some_and(|label| label.starts_with(&prefix))
        })
        .unwrap_or_else(|| panic!("no card {number}"))
}

fn new_requests(probe: &Probe) -> Vec<String> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::New { name } => Some(name),
            _ => None,
        })
        .collect()
}

// --- No document ------------------------------------------------------------------------------

#[test]
fn with_no_document_the_start_page_asks_for_a_pdf_and_offers_new() {
    let (h, _) = rig(Lang::En, Settings::default(), false);
    h.get_by_label("Drop a PDF here or choose a file");
    let new = buttons(&h, "New");
    assert!(!new.is_empty());
    assert!(
        new.iter().all(|node| !node.accesskit_node().is_disabled()),
        "file.new runs"
    );
    let open = buttons(&h, "Open…");
    assert!(!open.is_empty());
    assert!(
        open.iter().all(|node| !node.accesskit_node().is_disabled()),
        "file.open runs"
    );
}

#[test]
fn a_pdf_dropped_on_the_start_page_makes_a_document_and_adds_the_file() {
    let (mut h, probe) = no_document();
    probe.clear();
    h.event(Event::PointerMoved(
        h.get_by_label("PDF hier ablegen oder Datei wählen")
            .rect()
            .center(),
    ));
    h.run_steps(2);
    drop_files(&mut h, &["/in/katalog.pdf", "/in/notes.txt"]);
    h.run_steps(6);
    assert_eq!(new_requests(&probe), vec!["Unbenannt".to_owned()]);
    assert_eq!(
        started(&probe),
        vec![TaskSpec::AddSources {
            doc: DocId(1),
            files: vec!["/in/katalog.pdf".to_owned()],
            part: None,
            at: None,
            passwords: BTreeMap::new(),
            remember: Remember::Session,
        }],
        "only the PDF is a source, and it is added to the document that was made"
    );
    assert_eq!(
        h.state().workspace_of.get(&DocId(1)).map(String::as_str),
        Some("start"),
        "the document stays where the quick start is"
    );
    assert_eq!(h.state().active, Some(DocId(1)));
}

#[test]
fn the_command_new_makes_an_empty_document_and_adds_nothing() {
    let (mut h, probe) = no_document();
    probe.clear();
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, &Invocation::new("file.new"));
    h.run_steps(6);
    assert_eq!(new_requests(&probe), vec!["Unbenannt".to_owned()]);
    assert!(started(&probe).is_empty());
    assert_eq!(h.state().active, Some(DocId(1)));
}

#[test]
fn a_path_typed_on_the_start_page_makes_a_document_too() {
    let (mut h, probe) = no_document();
    probe.clear();
    // The start workspace also shows the search field of the library: take the path field.
    const HINT: &str = "Pfad einer PDF oder eines Bilds";
    h.get_all_by_role(Role::TextInput)
        .find(|n| n.accesskit_node().placeholder() == Some(HINT))
        .expect("the path field")
        .focus();
    h.run_steps(2);
    h.get_all_by_role(Role::TextInput)
        .find(|n| n.accesskit_node().placeholder() == Some(HINT))
        .expect("the path field")
        .type_text("/in/flyer.pdf");
    h.run_steps(3);
    click(&mut h, Role::Button, "Datei hinzufügen");
    h.run_steps(4);
    assert_eq!(new_requests(&probe).len(), 1);
    let tasks = started(&probe);
    assert!(
        matches!(&tasks[..], [TaskSpec::AddSources { files, .. }] if files == &["/in/flyer.pdf"]),
        "{tasks:?}"
    );
}

// --- The steps --------------------------------------------------------------------------------

#[test]
fn the_first_step_lists_the_files_and_goes_on_when_they_are_checked() {
    let (mut h, _) = on_start(unplaced());
    h.get_by_label("Step 1 of 3, Source, current");
    h.get_by_label_contains("source.pdf · 16 pages");
    click(&mut h, Role::Button, "Next");
    h.get_by_label("What do you want to produce?");
    h.get_by_label("Step 2 of 3, Product, current");
}

#[test]
fn sixteen_a5_pages_suggest_the_brochure_and_next_sends_one_transaction() {
    let (mut h, probe) = on_start(unplaced());
    click(&mut h, Role::Button, "Next");
    h.get_by_label("Suggested from page count and format");
    assert!(
        h.get_by_role_and_label(Role::RadioButton, "Brochure (saddle stitch)")
            .accesskit_node()
            .toggled()
            .is_some_and(|t| t == egui::accesskit::Toggled::True),
        "the brochure is the chosen card"
    );
    probe.clear();
    click(&mut h, Role::Button, "Next");
    // The transaction goes out request by request.
    h.run_steps(30);
    let requests = probe.requests();
    let Some(Request::BeginTx { label, .. }) = requests.first() else {
        panic!("the transaction begins first: {requests:?}");
    };
    assert_eq!(label.as_ref().expect("a label").key, "history-quickstart");
    assert!(matches!(requests.last(), Some(Request::CommitTx { .. })));
    let commands = dispatched(&probe);
    assert!(
        matches!(&commands[0], Command::AddProduct { product } if product.kind == spork_model::job::ProductKind::Bound)
    );
    let Command::AddPart { part, .. } = &commands[1] else {
        panic!("add_part: {commands:?}");
    };
    assert_eq!(part.kind, PartKind::Body);
    assert_eq!(part.pages.len(), 16);
    assert!(
        matches!(&commands[2], Command::SetProperty { path, .. } if path.pointer == "/mark_sets")
    );
    h.get_by_label("Making the product…");
}

#[test]
fn free_mounting_adds_a_manual_layout_in_the_same_transaction() {
    let (mut h, probe) = on_start(unplaced());
    click(&mut h, Role::Button, "Next");
    click(&mut h, Role::RadioButton, "Free mounting");
    probe.clear();
    click(&mut h, Role::Button, "Next");
    h.run_steps(30);
    let layouts: Vec<_> = dispatched(&probe)
        .into_iter()
        .filter_map(|command| match command {
            Command::AddLayout { layout, .. } => Some(layout),
            _ => None,
        })
        .collect();
    assert_eq!(layouts.len(), 1);
    assert!(matches!(layouts[0].generator, Generator::Manual { .. }));
    let requests = probe.requests();
    assert!(matches!(requests.first(), Some(Request::BeginTx { .. })));
    assert!(matches!(requests.last(), Some(Request::CommitTx { .. })));
}

#[test]
fn the_product_cards_are_reached_with_tab_and_chosen_with_the_arrow_keys() {
    let (mut h, probe) = on_start(unplaced());
    click(&mut h, Role::Button, "Next");
    let focused = |h: &Harness<'static, Shell>, label: &str| {
        h.get_by_role_and_label(Role::RadioButton, label)
            .accesskit_node()
            .is_focused()
    };
    let chosen = |h: &Harness<'static, Shell>, label: &str| {
        h.get_by_role_and_label(Role::RadioButton, label)
            .accesskit_node()
            .toggled()
            .is_some_and(|t| t == egui::accesskit::Toggled::True)
    };
    for _ in 0..200 {
        if focused(&h, "Brochure (saddle stitch)") {
            break;
        }
        h.key_press(egui::Key::Tab);
        h.run_steps(2);
    }
    assert!(
        focused(&h, "Brochure (saddle stitch)"),
        "Tab reaches a card"
    );
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(3);
    assert!(focused(&h, "Book or catalogue (perfect bound)"));
    assert!(chosen(&h, "Book or catalogue (perfect bound)"));
    assert!(!chosen(&h, "Brochure (saddle stitch)"));
    // The cards that cannot be chosen are skipped, and the first card has no left neighbour.
    h.key_press(egui::Key::ArrowLeft);
    h.run_steps(3);
    assert!(chosen(&h, "Brochure (saddle stitch)"));
    h.key_press(egui::Key::ArrowLeft);
    h.run_steps(3);
    assert!(chosen(&h, "Brochure (saddle stitch)"));
    // The chosen card is what the next step makes.
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(3);
    probe.clear();
    click(&mut h, Role::Button, "Next");
    let commands = dispatched(&probe);
    assert!(
        matches!(&commands[0], Command::AddProduct { product } if matches!(product.binding, spork_model::job::Binding::PerfectBound { .. })),
        "the book is made: {commands:?}"
    );
}

#[test]
fn a_card_that_needs_more_of_the_app_cannot_be_chosen() {
    let (mut h, probe) = on_start(unplaced());
    click(&mut h, Role::Button, "Next");
    click(&mut h, Role::RadioButton, "Numbered tickets");
    probe.clear();
    click(&mut h, Role::Button, "Next");
    let commands = dispatched(&probe);
    assert!(
        matches!(&commands[0], Command::AddProduct { product } if product.kind == spork_model::job::ProductKind::Bound),
        "the brochure stays chosen: {commands:?}"
    );
}

#[test]
fn back_shows_the_first_step_again() {
    let (mut h, _) = on_start(unplaced());
    click(&mut h, Role::Button, "Next");
    click(&mut h, Role::Button, "Back");
    h.get_by_label("Step 1 of 3, Source, current");
}

#[test]
fn a_job_that_has_a_product_is_not_started_again() {
    let (mut h, probe) = on_start(analysed(recording("booklet-saddle-16")));
    h.get_by_label_contains("This job has a product already");
    probe.clear();
    click(&mut h, Role::Button, "Go to imposition");
    assert_eq!(
        h.state().workspace_of.get(&DocId(1)).map(String::as_str),
        Some("impose")
    );
}

#[test]
fn a_job_that_cannot_be_edited_has_no_quick_start() {
    let (mut h, _) = rig_read_only(unplaced());
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "start" })),
    );
    h.run_steps(10);
    h.get_by_label("The quick start needs a job that can be edited.");
}

// --- Choosing a file, dropping a job (M9g2) -----------------------------------------------------

#[test]
fn choose_a_file_on_the_start_page_asks_the_dialog_and_makes_a_document_for_the_file() {
    let (mut h, probe) = no_document();
    probe.clear();
    h.state().files.script.answer(Some("/in/flyer.pdf"));
    click(&mut h, Role::Button, "Datei wählen…");
    h.run_steps(6);
    let asked = h.state().files.script.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(
        asked[0].purpose,
        crate::shell::files::Purpose::AddSources(None)
    );
    assert_eq!(asked[0].kind, crate::shell::files::Kind::Source);
    assert_eq!(new_requests(&probe), vec!["Unbenannt".to_owned()]);
    let tasks = started(&probe);
    assert!(
        matches!(&tasks[..], [TaskSpec::AddSources { doc: DocId(1), files, .. }] if files == &["/in/flyer.pdf"]),
        "{tasks:?}"
    );
}

#[test]
fn choose_a_file_in_the_first_step_adds_it_to_the_document() {
    let (mut h, probe) = on_start(unplaced());
    h.state().files.script.answer(Some("/in/more.pdf"));
    click(&mut h, Role::Button, "Choose file…");
    h.run_steps(6);
    assert_eq!(
        h.state().files.script.asked()[0].purpose,
        crate::shell::files::Purpose::AddSources(Some(DocId(1)))
    );
    assert!(new_requests(&probe).is_empty(), "no new document");
    let tasks = started(&probe);
    assert!(
        matches!(&tasks[..], [TaskSpec::AddSources { doc: DocId(1), files, .. }] if files == &["/in/more.pdf"]),
        "{tasks:?}"
    );
}

#[test]
fn a_cancelled_dialog_adds_nothing() {
    let (mut h, probe) = no_document();
    probe.clear();
    h.state().files.script.answer(None);
    click(&mut h, Role::Button, "Datei wählen…");
    h.run_steps(6);
    assert!(new_requests(&probe).is_empty());
    assert!(started(&probe).is_empty());
}

#[test]
fn a_job_dropped_on_the_start_page_is_opened() {
    let (mut h, probe) = no_document();
    probe.clear();
    h.event(Event::PointerMoved(
        h.get_by_label("PDF hier ablegen oder Datei wählen")
            .rect()
            .center(),
    ));
    h.run_steps(2);
    drop_files(&mut h, &["/jobs/katalog.spork"]);
    h.run_steps(6);
    let opened: Vec<String> = probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::Open { path, .. } => Some(path),
            _ => None,
        })
        .collect();
    assert_eq!(opened, ["/jobs/katalog.spork"]);
    assert!(new_requests(&probe).is_empty(), "no new document for a job");
    assert!(started(&probe).is_empty());
}

#[test]
fn the_first_step_names_size_bleed_and_colours_of_each_file() {
    let (h, _) = on_start(unplaced());
    // A5 trimmed, bleed boxes beyond the trim boxes; the analysis names no colour space.
    h.get_by_label_contains("source.pdf · 16 pages · 148");
    h.get_by_label_contains(" · with bleed · ");
}

// --- Back, the step bar and the keys (M9g2) ----------------------------------------------------

/// The first product of the recording with its part and the pages of the part.
fn first_product(rec: &Recording) -> (spork_model::ProductId, PartId, Vec<spork_model::PageId>) {
    rec.exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice {
                data: SliceData::Products { products },
                ..
            }) => products.first().and_then(|product| {
                product.parts.front().map(|part| {
                    (
                        product.id,
                        part.id,
                        part.pages.iter().copied().collect::<Vec<_>>(),
                    )
                })
            }),
            _ => None,
        })
        .expect("a product")
}

/// The revision the shell knows document 1 at.
fn known_revision(h: &Harness<'static, Shell>) -> u64 {
    let state = h.state().connection.state();
    let listed = state.document(DocId(1)).map_or(0, |d| d.revision);
    let store = state.store_of(DocId(1)).expect("the store");
    crate::panels::suggestions::model::known_revision(listed, store)
}

/// The booklet with its product, at the third step of a quick start that made it as a brochure.
fn made_brochure() -> (Harness<'static, Shell>, Probe, spork_model::ProductId) {
    made_brochure_of(analysed(recording("booklet-saddle-16")), None, Vec::new())
}

/// `rec` at the third step of a quick start that made its first product as a brochure from the
/// first `made` pages of the part (all of them without a number), in a step that also removed
/// what `removals` removes.
fn made_brochure_of(
    rec: Recording,
    made: Option<usize>,
    removals: Vec<Command>,
) -> (Harness<'static, Shell>, Probe, spork_model::ProductId) {
    made_brochure_at(rec, made, removals, 0)
}

/// As [`made_brochure_of`], with the step committed `before` revisions before the one the
/// document is at.
fn made_brochure_at(
    rec: Recording,
    made: Option<usize>,
    removals: Vec<Command>,
    before: u64,
) -> (Harness<'static, Shell>, Probe, spork_model::ProductId) {
    let (product, part, mut pages) = first_product(&rec);
    if let Some(made) = made {
        pages.truncate(made);
    }
    let (mut h, probe) = on_start(rec);
    let ctx = h.ctx.clone();
    let ticket = crate::panels::quickstart::seed_made(
        &ctx,
        DocId(1),
        Card::Brochure,
        product,
        part,
        pages,
        (419.53, 595.28),
        removals,
    );
    // The session committed the step at the revision the document is at (or before it).
    let revision = known_revision(&h).wrapping_sub(before);
    h.state_mut()
        .connection
        .state_mut()
        .committed
        .insert(ticket, Some(revision));
    h.run_steps(8);
    h.get_by_label("Step 3 of 3, Layout, current");
    (h, probe, product)
}

#[test]
fn the_third_step_waits_for_the_session_to_answer_the_step() {
    // The products slice shows the part while the rest of the step is still on its way: step 3
    // waits until the session answered the transaction.
    let rec = analysed(recording("booklet-saddle-16"));
    let (product, part, pages) = first_product(&rec);
    let (mut h, _) = on_start(rec);
    let ctx = h.ctx.clone();
    let ticket = crate::panels::quickstart::seed_made(
        &ctx,
        DocId(1),
        Card::Brochure,
        product,
        part,
        pages,
        (419.53, 595.28),
        Vec::new(),
    );
    h.run_steps(8);
    h.get_by_label("Making the product…");
    let revision = known_revision(&h);
    h.state_mut()
        .connection
        .state_mut()
        .committed
        .insert(ticket, Some(revision));
    h.run_steps(8);
    assert!(h.query_by_label("Making the product…").is_none());
}

/// `rec` with the parts of its products emptied: the pages of its files are unassigned.
fn without_assigned_pages(mut rec: Recording) -> Recording {
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Products { products },
            ..
        }) = &mut exchange.result
        {
            for product in products {
                for part in &mut product.parts {
                    part.pages.clear();
                }
            }
        }
    }
    rec
}

#[test]
fn a_step_the_session_refused_can_be_confirmed_again() {
    let rec = analysed(recording("booklet-saddle-16"));
    let (product, part, pages) = first_product(&rec);
    let (mut h, probe) = on_start(without_assigned_pages(rec));
    let ctx = h.ctx.clone();
    let ticket = crate::panels::quickstart::seed_made(
        &ctx,
        DocId(1),
        Card::Brochure,
        product,
        part,
        pages,
        (419.53, 595.28),
        Vec::new(),
    );
    h.run_steps(8);
    h.get_by_label("Making the product…");
    h.state_mut()
        .connection
        .state_mut()
        .failed_steps
        .insert(ticket);
    h.run_steps(8);
    // Step 2 shows the choice again, and confirming it sends the step anew.
    h.get_by_label("Step 2 of 3, Product, current");
    assert!(h.query_by_label("Making the product…").is_none());
    probe.clear();
    click(&mut h, Role::Button, "Next");
    h.run_steps(30);
    assert!(!probe.requests().is_empty(), "the step is sent again");
}

#[test]
fn a_replacement_on_its_way_is_waited_for_before_the_choice_counts_again() {
    // The brochure was made, then the book replaces it; the session has not shown the book yet.
    let (mut h, probe, _) = made_brochure();
    click(&mut h, Role::Button, "Back");
    click(
        &mut h,
        Role::RadioButton,
        "Book or catalogue (perfect bound)",
    );
    click(&mut h, Role::Button, "Next");
    h.run_steps(30);
    h.get_by_label("Making the product…");
    // Back to the brochure, still made before: the quick start waits for the book instead of
    // taking the brochure as the step.
    click(&mut h, Role::Button, "Back");
    click(&mut h, Role::RadioButton, "Brochure (saddle stitch)");
    probe.clear();
    click(&mut h, Role::Button, "Next");
    h.run_steps(30);
    h.get_by_label("Making the product…");
    assert!(probe.requests().is_empty(), "{:?}", probe.requests());
}

#[test]
fn undoing_a_replacement_makes_the_restored_product_the_one_of_the_quick_start_again() {
    // The brochure was made, then replaced by a book in a new step, which was undone: the
    // brochure is back, with its pages.
    let (mut h, probe, _) = made_brochure();
    let ctx = h.ctx.clone();
    crate::panels::quickstart::seed_replaced(
        &ctx,
        DocId(1),
        Card::Book,
        spork_model::ProductId::from(uuid::Uuid::from_u128(0x600c)),
        PartId::from(uuid::Uuid::from_u128(0x600d)),
    );
    h.run_steps(8);
    h.get_by_label("Step 2 of 3, Product, current");
    // The brochure is the product of the quick start again: confirming it goes on without a
    // new step.
    probe.clear();
    click(&mut h, Role::Button, "Next");
    h.run_steps(30);
    h.get_by_label("Step 3 of 3, Layout, current");
    assert!(probe.requests().is_empty(), "{:?}", probe.requests());
}

#[test]
fn a_replacement_undone_and_redone_is_the_product_of_the_quick_start_again() {
    let book_product = spork_model::ProductId::from(uuid::Uuid::from_u128(0x600c));
    let book_part = PartId::from(uuid::Uuid::from_u128(0x600d));
    let (mut h, probe, brochure) = made_brochure();
    let ctx = h.ctx.clone();
    crate::panels::quickstart::seed_replaced(&ctx, DocId(1), Card::Book, book_product, book_part);
    // Undone: the brochure is back.
    h.run_steps(8);
    h.get_by_label("Step 2 of 3, Product, current");
    // Redone: the session has the book in place of the brochure.
    {
        let state = h.state_mut().connection.state_mut();
        let store = state.store(DocId(1));
        let entry = store.get(&Slice::Products).expect("the products");
        let revision = store.highest_revision();
        let Some(SliceData::Products { mut products }) = entry.data.clone() else {
            panic!("products");
        };
        for product in &mut products {
            if product.id == brochure {
                product.id = book_product;
                for part in &mut product.parts {
                    part.id = book_part;
                }
            }
        }
        store.apply(
            &Slice::Products,
            Ok((revision, SliceData::Products { products })),
        );
    }
    h.run_steps(8);
    // The book is the product of the quick start again: confirming it goes on to its
    // suggestions without a new step.
    probe.clear();
    click(&mut h, Role::Button, "Next");
    h.run_steps(30);
    h.get_by_label("Step 3 of 3, Layout, current");
    let steps: Vec<_> = probe
        .requests()
        .into_iter()
        .filter(|r| {
            matches!(
                r,
                Request::BeginTx { .. }
                    | Request::Dispatch { .. }
                    | Request::CommitTx { .. }
                    | Request::ReplaceLast { .. }
            )
        })
        .collect();
    assert!(steps.is_empty(), "{steps:?}");
}

#[test]
fn step_3_is_reached_through_step_2_again_once_there_are_pages_the_product_lacks() {
    // The brochure was made from four of the pages; the others are there to take now.
    let (mut h, _, _) = made_brochure_of(
        analysed(recording("booklet-saddle-16")),
        Some(4),
        Vec::new(),
    );
    click(
        &mut h,
        Role::ListItem,
        "Step 1 of 3, Source, reached, click to show",
    );
    h.get_by_label("Step 1 of 3, Source, current");
    h.get_by_label("Step 3 of 3, Layout, not current");
    h.get_by_label("Step 2 of 3, Product, reached, click to show");
}

#[test]
fn a_step_committed_and_undone_before_the_quick_start_looked_can_be_made_again() {
    let gone = PartId::from(uuid::Uuid::from_u128(0x6a7e));
    let rec = analysed(recording("booklet-saddle-16"));
    let (product, _, pages) = first_product(&rec);
    let pending = |ahead: u64| {
        let (mut h, _) = on_start(rec.clone());
        let ctx = h.ctx.clone();
        let ticket = crate::panels::quickstart::seed_made(
            &ctx,
            DocId(1),
            Card::Brochure,
            product,
            gone,
            pages.clone(),
            (419.53, 595.28),
            Vec::new(),
        );
        let valid_at = {
            let state = h.state().connection.state();
            let store = state.store_of(DocId(1)).expect("the store");
            store.get(&Slice::Products).expect("the products").valid_at
        };
        let revision = valid_at + ahead;
        h.state_mut()
            .connection
            .state_mut()
            .committed
            .insert(ticket, Some(revision));
        h.run_steps(8);
        h
    };
    // The products are read at the revision of the step, and the product is not there: undone.
    let h = pending(0);
    h.get_by_label("Step 2 of 3, Product, current");
    assert!(h.query_by_label("Making the product…").is_none());
    // The products are older than the step: the product is still to come.
    let h = pending(1);
    h.get_by_label("Making the product…");
}

#[test]
fn back_in_the_third_step_shows_the_choice_again() {
    let (mut h, _, _) = made_brochure();
    click(&mut h, Role::Button, "Back");
    h.get_by_label("Step 2 of 3, Product, current");
    assert!(
        h.get_by_role_and_label(Role::RadioButton, "Brochure (saddle stitch)")
            .accesskit_node()
            .toggled()
            .is_some_and(|t| t == egui::accesskit::Toggled::True),
        "the card made before is the chosen one"
    );
}

#[test]
fn another_card_confirmed_again_replaces_the_newest_step() {
    let (mut h, probe, _) = made_brochure();
    click(&mut h, Role::Button, "Back");
    click(
        &mut h,
        Role::RadioButton,
        "Book or catalogue (perfect bound)",
    );
    probe.clear();
    click(&mut h, Role::Button, "Next");
    let requests = probe.requests();
    assert!(
        !requests
            .iter()
            .any(|r| matches!(r, Request::BeginTx { .. } | Request::Dispatch { .. })),
        "no new step: {requests:?}"
    );
    let replaced: Vec<_> = requests
        .into_iter()
        .filter_map(|request| match request {
            Request::ReplaceLast {
                commands,
                label,
                if_revision,
                ..
            } => Some((commands, label, if_revision)),
            _ => None,
        })
        .collect();
    let [(commands, label, if_revision)] = &replaced[..] else {
        panic!("one replace_last: {replaced:?}");
    };
    assert_eq!(
        label.as_ref().map(|l| l.key.as_str()),
        Some("history-quickstart"),
        "the step keeps its name"
    );
    assert!(if_revision.is_some(), "bound to the revision of the step");
    assert!(
        matches!(&commands[0], Command::AddProduct { product } if matches!(product.binding, spork_model::job::Binding::PerfectBound { .. })),
        "{commands:?}"
    );
    let Command::AddPart { part, .. } = &commands[1] else {
        panic!("add_part: {commands:?}");
    };
    assert_eq!(part.pages.len(), 16, "the pages of the product made before");
    h.get_by_label("Step 3 of 3, Layout, current");
}

#[test]
fn confirmed_again_after_another_change_it_is_a_new_step_that_removes_the_old_product() {
    let (mut h, probe, product) = made_brochure();
    click(&mut h, Role::Button, "Back");
    probe.job_changed(
        DocId(1),
        99,
        spork_session::Changes {
            page_order: true,
            ..spork_session::Changes::default()
        },
    );
    h.run_steps(6);
    click(
        &mut h,
        Role::RadioButton,
        "Book or catalogue (perfect bound)",
    );
    probe.clear();
    click(&mut h, Role::Button, "Next");
    let requests = probe.requests();
    assert!(
        !requests
            .iter()
            .any(|r| matches!(r, Request::ReplaceLast { .. })),
        "{requests:?}"
    );
    let Some(Request::BeginTx {
        label, if_revision, ..
    }) = requests
        .iter()
        .find(|r| matches!(r, Request::BeginTx { .. }))
    else {
        panic!("a new step: {requests:?}");
    };
    assert_eq!(label.as_ref().expect("a label").key, "history-quickstart");
    assert_eq!(*if_revision, Some(99));
    let commands = dispatched(&probe);
    assert_eq!(commands[0], Command::RemoveProduct { id: product });
    assert!(
        matches!(&commands[1], Command::AddProduct { .. }),
        "{commands:?}"
    );
}

/// Whether `commands` name the job.
fn names_the_job(commands: &[Command]) -> bool {
    commands.iter().any(|command| {
        matches!(command, Command::SetProperty { path, .. } if path.pointer == "/meta/name")
    })
}

#[test]
fn a_step_made_anew_keeps_the_name_the_job_was_given_since() {
    // The step was made while the job had no name; the job is named after it.
    let (mut h, probe, _) = made_brochure();
    crate::panels::quickstart::seed_job_name(&h.ctx.clone(), DocId(1), "Untitled");
    click(&mut h, Role::Button, "Back");
    click(
        &mut h,
        Role::RadioButton,
        "Book or catalogue (perfect bound)",
    );
    // Replaced from the job before it, the step names the job again.
    probe.clear();
    click(&mut h, Role::Button, "Next");
    let replaced = probe
        .requests()
        .into_iter()
        .find_map(|request| match request {
            Request::ReplaceLast { commands, .. } => Some(commands),
            _ => None,
        })
        .expect("replace_last");
    assert!(names_the_job(&replaced), "{replaced:?}");

    let (mut h, probe, _) = made_brochure();
    crate::panels::quickstart::seed_job_name(&h.ctx.clone(), DocId(1), "Untitled");
    click(&mut h, Role::Button, "Back");
    // Another change since (the job was renamed): the new step leaves the name as it is.
    probe.job_changed(
        DocId(1),
        99,
        spork_session::Changes {
            meta: true,
            ..spork_session::Changes::default()
        },
    );
    h.run_steps(6);
    click(
        &mut h,
        Role::RadioButton,
        "Book or catalogue (perfect bound)",
    );
    probe.clear();
    click(&mut h, Role::Button, "Next");
    let commands = dispatched(&probe);
    assert!(
        matches!(&commands[0], Command::RemoveProduct { .. }),
        "a new step: {commands:?}"
    );
    assert!(!names_the_job(&commands), "{commands:?}");
}

/// The layouts of the job of `rec`.
fn layouts_of(rec: &Recording) -> Vec<spork_model::LayoutId> {
    rec.exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice {
                data: SliceData::Layouts { layouts },
                ..
            }) => Some(layouts.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// The quick start of the booklet back at step 2 after another change, with the layout the step
/// made and the pages it was made from set; then another card confirmed. The commands sent.
fn made_anew_with(
    layout: Option<spork_model::LayoutId>,
    pages: Option<Vec<spork_model::PageId>>,
) -> Vec<Command> {
    made_anew_sized(layout, pages, None)
}

/// As [`made_anew_with`], with the size of the first page the step was made from set too.
fn made_anew_sized(
    layout: Option<spork_model::LayoutId>,
    pages: Option<Vec<spork_model::PageId>>,
    size_pt: Option<(f64, f64)>,
) -> Vec<Command> {
    made_anew_of(
        analysed(recording("booklet-saddle-16")),
        layout,
        pages,
        size_pt,
    )
}

/// As [`made_anew_sized`], on `rec`.
fn made_anew_of(
    rec: Recording,
    layout: Option<spork_model::LayoutId>,
    pages: Option<Vec<spork_model::PageId>>,
    size_pt: Option<(f64, f64)>,
) -> Vec<Command> {
    let (mut h, probe, _) = made_brochure_of(rec, None, Vec::new());
    crate::panels::quickstart::seed_made_layout(&h.ctx.clone(), DocId(1), layout, pages, size_pt);
    click(&mut h, Role::Button, "Back");
    probe.job_changed(
        DocId(1),
        99,
        spork_session::Changes {
            layouts: Vec::new(),
            layout_order: true,
            ..spork_session::Changes::default()
        },
    );
    h.run_steps(6);
    click(
        &mut h,
        Role::RadioButton,
        "Book or catalogue (perfect bound)",
    );
    probe.clear();
    click(&mut h, Role::Button, "Next");
    h.run_steps(30);
    dispatched(&probe)
}

#[test]
fn a_step_followed_by_another_edit_is_not_replaced() {
    // The step was committed, then the job changed again before the quick start looked: the
    // newest step of the history is that other edit, so the step is made anew.
    let (mut h, probe, product) = made_brochure_at(
        analysed(recording("booklet-saddle-16")),
        None,
        Vec::new(),
        1,
    );
    click(&mut h, Role::Button, "Back");
    click(
        &mut h,
        Role::RadioButton,
        "Book or catalogue (perfect bound)",
    );
    probe.clear();
    click(&mut h, Role::Button, "Next");
    h.run_steps(30);
    let requests = probe.requests();
    assert!(
        !requests
            .iter()
            .any(|r| matches!(r, Request::ReplaceLast { .. })),
        "{requests:?}"
    );
    assert_eq!(
        dispatched(&probe)[0],
        Command::RemoveProduct { id: product }
    );
}

#[test]
fn the_step_keeps_the_revision_the_session_committed_it_at() {
    let (mut h, _) = on_start(unplaced());
    click(&mut h, Role::Button, "Next");
    click(&mut h, Role::Button, "Next");
    h.run_steps(30);
    let committed = &h.state().connection.state().committed;
    assert_eq!(committed.len(), 1, "{committed:?}");
}

#[test]
fn the_finished_size_follows_the_pages_left_after_a_file_was_removed() {
    // The first file of the step (here 100 × 100 pt) is gone: the size is the one of the pages
    // the job still has.
    let rec = analysed(recording("booklet-saddle-16"));
    let (_, _, pages) = first_product(&rec);
    let finished = |commands: Vec<Command>| {
        commands.into_iter().find_map(|c| match c {
            Command::AddProduct { product } => Some(product.finished_size),
            _ => None,
        })
    };
    let gone = spork_model::PageId::from(uuid::Uuid::from_u128(0x9a9f));
    let mut with_gone = vec![gone];
    with_gone.extend(pages.iter().copied());
    let made_anew = finished(made_anew_sized(None, Some(with_gone), Some((100.0, 100.0))));
    let as_made = finished(made_anew_sized(None, Some(pages), None));
    assert!(made_anew.is_some());
    assert_eq!(made_anew, as_made);
}

#[test]
fn the_finished_size_follows_pages_imported_after_the_part_was_emptied() {
    // All pages of the step were removed from the part and other pages came in since: the size
    // is the one of those pages, not the one the step was made with (here 100 × 100 pt).
    let finished = |commands: Vec<Command>| {
        commands.into_iter().find_map(|c| match c {
            Command::AddProduct { product } => Some(product.finished_size),
            _ => None,
        })
    };
    let rec = analysed(recording("booklet-saddle-16"));
    let (_, _, pages) = first_product(&rec);
    let rec = without_assigned_pages(rec);
    let made_anew = finished(made_anew_of(
        rec,
        None,
        Some(Vec::new()),
        Some((100.0, 100.0)),
    ));
    let as_made = finished(made_anew_sized(None, Some(pages), None));
    assert!(made_anew.is_some());
    assert_eq!(made_anew, as_made);
}

#[test]
fn pages_the_part_got_since_are_made_into_the_product_again() {
    // The step was made from half of the pages; the part holds all of them now (as after a
    // spread was split into two new pages): the new product takes the pages of the part.
    let rec = analysed(recording("booklet-saddle-16"));
    let (_, _, pages) = first_product(&rec);
    let half = pages[..pages.len() / 2].to_vec();
    let commands = made_anew_with(None, Some(half));
    let Some(Command::AddPart { part, .. }) = commands
        .iter()
        .find(|c| matches!(c, Command::AddPart { .. }))
    else {
        panic!("add_part: {commands:?}");
    };
    assert_eq!(part.pages.iter().copied().collect::<Vec<_>>(), pages);
}

#[test]
fn the_same_card_makes_its_layout_again_once_it_was_removed() {
    let gone = spork_model::LayoutId::from(uuid::Uuid::from_u128(0x5eee));
    let (mut h, probe, _) = made_brochure();
    crate::panels::quickstart::seed_made_layout(&h.ctx.clone(), DocId(1), Some(gone), None, None);
    click(&mut h, Role::Button, "Back");
    probe.clear();
    click(&mut h, Role::Button, "Next");
    h.run_steps(30);
    let requests = probe.requests();
    assert!(
        requests
            .iter()
            .any(|r| matches!(r, Request::ReplaceLast { .. })),
        "the step is made again: {requests:?}"
    );
    // While the layout is there, the same card changes nothing.
    let rec = analysed(recording("booklet-saddle-16"));
    let kept = *layouts_of(&rec).first().expect("a layout");
    let (mut h, probe, _) = made_brochure();
    crate::panels::quickstart::seed_made_layout(&h.ctx.clone(), DocId(1), Some(kept), None, None);
    click(&mut h, Role::Button, "Back");
    probe.clear();
    click(&mut h, Role::Button, "Next");
    h.run_steps(30);
    let requests = probe.requests();
    assert!(
        !requests
            .iter()
            .any(|r| matches!(r, Request::ReplaceLast { .. } | Request::BeginTx { .. })),
        "{requests:?}"
    );
}

#[test]
fn a_layout_removed_since_is_not_removed_again() {
    let gone = spork_model::LayoutId::from(uuid::Uuid::from_u128(0x5eed));
    let commands = made_anew_with(Some(gone), None);
    assert!(
        !commands
            .iter()
            .any(|c| matches!(c, Command::RemoveLayout { .. })),
        "{commands:?}"
    );
    assert!(
        matches!(&commands[0], Command::RemoveProduct { .. }),
        "{commands:?}"
    );
    // A layout the job still has is removed with the product.
    let rec = analysed(recording("booklet-saddle-16"));
    let kept = *layouts_of(&rec).first().expect("a layout");
    let commands = made_anew_with(Some(kept), None);
    assert_eq!(
        commands[0],
        Command::RemoveLayout { id: kept },
        "{commands:?}"
    );
}

#[test]
fn pages_of_a_file_removed_since_are_not_made_into_the_product_again() {
    let rec = analysed(recording("booklet-saddle-16"));
    let (_, _, mut pages) = first_product(&rec);
    let real = pages.len();
    let gone = spork_model::PageId::from(uuid::Uuid::from_u128(0x9a9e));
    pages.push(gone);
    let commands = made_anew_with(None, Some(pages));
    let Some(Command::AddPart { part, .. }) = commands
        .iter()
        .find(|c| matches!(c, Command::AddPart { .. }))
    else {
        panic!("add_part: {commands:?}");
    };
    assert!(!part.pages.contains(&gone), "{:?}", part.pages);
    assert_eq!(part.pages.len(), real);
}

#[test]
fn the_same_card_confirmed_again_changes_nothing() {
    let (mut h, probe, _) = made_brochure();
    click(&mut h, Role::Button, "Back");
    probe.clear();
    click(&mut h, Role::Button, "Next");
    assert!(
        !probe.requests().iter().any(|r| matches!(
            r,
            Request::ReplaceLast { .. } | Request::BeginTx { .. } | Request::Dispatch { .. }
        )),
        "{:?}",
        probe.requests()
    );
    h.get_by_label("Step 3 of 3, Layout, current");
}

#[test]
fn replacing_a_step_that_removed_an_earlier_product_removes_it_again() {
    // The step was a new one after another change: it removed the product of an earlier
    // confirmation. `replace_last` starts from the job before the step, so it removes it again.
    let earlier = spork_model::ProductId::from(uuid::Uuid::from_u128(77));
    let (mut h, probe, _) = made_brochure_of(
        analysed(recording("booklet-saddle-16")),
        None,
        vec![Command::RemoveProduct { id: earlier }],
    );
    click(&mut h, Role::Button, "Back");
    click(
        &mut h,
        Role::RadioButton,
        "Book or catalogue (perfect bound)",
    );
    probe.clear();
    click(&mut h, Role::Button, "Next");
    let commands: Vec<Command> = probe
        .requests()
        .into_iter()
        .find_map(|request| match request {
            Request::ReplaceLast { commands, .. } => Some(commands),
            _ => None,
        })
        .expect("a replace_last");
    assert_eq!(commands[0], Command::RemoveProduct { id: earlier });
    assert!(
        matches!(&commands[1], Command::AddProduct { .. }),
        "{commands:?}"
    );
}

#[test]
fn the_same_card_with_files_added_since_is_made_again_with_all_pages() {
    // The product holds 8 of the 16 pages: the other 8 came in after it was made.
    let rec = with_products(analysed(recording("booklet-saddle-16")), |products| {
        let pages = &mut products[0]["parts"][0]["pages"];
        let first: Vec<Value> = pages.as_array().expect("pages")[..8].to_vec();
        *pages = Value::Array(first);
    });
    let (mut h, probe, _) = made_brochure_of(rec, Some(8), Vec::new());
    click(&mut h, Role::Button, "Back");
    probe.clear();
    click(&mut h, Role::Button, "Next");
    let commands: Vec<Command> = probe
        .requests()
        .into_iter()
        .find_map(|request| match request {
            Request::ReplaceLast { commands, .. } => Some(commands),
            _ => None,
        })
        .expect("made again");
    let Some(Command::AddPart { part, .. }) = commands
        .iter()
        .find(|c| matches!(c, Command::AddPart { .. }))
    else {
        panic!("add_part: {commands:?}");
    };
    assert_eq!(part.pages.len(), 16, "the pages added since are in it");
}

#[test]
fn the_steps_reached_can_be_clicked() {
    let (mut h, _) = on_start(unplaced());
    h.get_by_label("Step 2 of 3, Product, not current");
    click(&mut h, Role::Button, "Next");
    h.get_by_label("Step 2 of 3, Product, current");
    click(
        &mut h,
        Role::ListItem,
        "Step 1 of 3, Source, reached, click to show",
    );
    h.get_by_label("Step 1 of 3, Source, current");
    // Step 2 was reached; step 3 was not.
    click(
        &mut h,
        Role::ListItem,
        "Step 2 of 3, Product, reached, click to show",
    );
    h.get_by_label("Step 2 of 3, Product, current");
    h.get_by_label("Step 3 of 3, Layout, not current");
}

#[test]
fn ctrl_enter_goes_on_and_alt_left_goes_back() {
    let (mut h, probe) = on_start(unplaced());
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Enter);
    h.run_steps(4);
    h.get_by_label("Step 2 of 3, Product, current");
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowLeft);
    h.run_steps(4);
    h.get_by_label("Step 1 of 3, Source, current");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Enter);
    h.run_steps(4);
    probe.clear();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Enter);
    h.run_steps(8);
    assert!(
        matches!(probe.requests().first(), Some(Request::BeginTx { .. })),
        "the transaction of step 2: {:?}",
        probe.requests()
    );
}

#[test]
fn the_template_card_opens_the_gallery_instead_of_making_a_product() {
    let (mut h, probe) = on_start(unplaced());
    click(&mut h, Role::Button, "Next");
    click(&mut h, Role::RadioButton, "Template…");
    probe.clear();
    click(&mut h, Role::Button, "Next");
    h.run_steps(8);
    assert!(
        !probe
            .requests()
            .iter()
            .any(|r| matches!(r, Request::BeginTx { .. } | Request::Dispatch { .. })),
        "{:?}",
        probe.requests()
    );
    assert!(
        probe
            .requests()
            .iter()
            .any(|r| matches!(r, Request::ListTemplates)),
        "the gallery asks for the templates: {:?}",
        probe.requests()
    );
}

#[test]
fn a_template_applied_from_the_quick_start_ends_it() {
    let (mut h, _) = on_start(unplaced());
    click(&mut h, Role::Button, "Next");
    click(&mut h, Role::RadioButton, "Template…");
    click(&mut h, Role::Button, "Next");
    h.run_steps(4);
    // The gallery replaced the job (the commit of its transaction was answered).
    h.state_mut()
        .connection
        .state_mut()
        .replaced_jobs
        .push(DocId(1));
    h.run_steps(4);
    assert!(
        !h.state().connection.state().start_docs.contains(&DocId(1)),
        "the quick start is over"
    );
    assert_eq!(
        h.state().workspace_of.get(&DocId(1)).map(String::as_str),
        Some(workspaces::DEFAULT),
        "the document goes on in the imposition workspace"
    );
    // Opened again, the quick start begins at the first step.
    h.state_mut()
        .workspace_of
        .insert(DocId(1), workspaces::START.to_owned());
    h.run_steps(4);
    h.get_by_label("Step 1 of 3, Source, current");
}

#[test]
fn no_step_of_the_quick_start_is_a_modal_dialog() {
    // Spec 11.7 test 5: no node with the role of a dialog in the accessibility tree.
    let no_dialog = |h: &Harness<'static, Shell>| {
        assert!(
            h.query_all_by_role(Role::Dialog)
                .chain(h.query_all_by_role(Role::AlertDialog))
                .next()
                .is_none()
        );
    };
    let (mut h, _) = on_start(unplaced());
    no_dialog(&h);
    click(&mut h, Role::Button, "Next");
    no_dialog(&h);
    click(&mut h, Role::RadioButton, "Free mounting");
    click(&mut h, Role::Button, "Next");
    no_dialog(&h);
    let (h, _, _) = made_brochure();
    no_dialog(&h);
}

// --- The suggestions --------------------------------------------------------------------------

/// What the planning of the recording `suggestions` answered: three suggestions.
fn answer() -> Value {
    let rec = recording("suggestions");
    rec.exchanges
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

/// The part of the first product of the recording.
fn first_part(rec: &Recording) -> PartId {
    rec.exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice {
                data: SliceData::Products { products },
                ..
            }) => products.first().and_then(|p| p.parts.front()).map(|p| p.id),
            _ => None,
        })
        .expect("a part")
}

fn on_suggestions() -> (Harness<'static, Shell>, Probe) {
    let rec = recording("suggestions");
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    probe.answer_suggest_with(answer());
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "impose" })),
    );
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": "suggestions" })),
    );
    h.run_steps(12);
    (h, probe)
}

#[test]
fn the_panel_plans_the_part_and_shows_a_card_for_each_suggestion() {
    let rec = recording("suggestions");
    let part = first_part(&rec);
    let (h, probe) = on_suggestions();
    let tasks = started(&probe);
    let Some(TaskSpec::Suggest { doc, request }) = tasks.first() else {
        panic!("a suggest task: {tasks:?}");
    };
    assert_eq!(*doc, DocId(1));
    assert_eq!(request.part, part);
    assert_eq!(request.top, 3);
    // Spec 10.6 test 1: three cards in the order of the answer, with the three figures.
    for number in 1..=3 {
        variant(&h, number);
    }
    // Test 2: the cost cannot be calculated on the basis of points.
    assert!(
        h.query_all_by_label_contains("Cost cannot be calculated")
            .next()
            .is_some(),
        "the status line and each card say so"
    );
    h.get_by_label_contains("Valid candidates: ");
}

#[test]
fn the_cards_follow_the_list_and_name_the_three_figures() {
    // Spec 10.6 test 1: the order of `list`, and utilisation, forms and cost index on each card.
    let (h, _) = on_suggestions();
    let list: Vec<Value> = answer()["list"].as_array().cloned().expect("a list");
    assert_eq!(list.len(), 3);
    for (number, suggestion) in list.iter().enumerate() {
        let label = variant(&h, number + 1)
            .accesskit_node()
            .label()
            .expect("a label");
        let percent = (suggestion["figures"]["utilization"]
            .as_f64()
            .expect("a share")
            * 100.0)
            .round() as i64;
        let forms = suggestion["figures"]["forms"].as_u64().expect("forms");
        let index = suggestion["index"].as_u64().expect("an index");
        let figures = format!("utilisation {percent} percent, {forms} forms, cost index {index}");
        assert!(label.contains(&figures), "card {}: {label}", number + 1);
    }
    assert!(
        h.query_all_by_role(Role::RadioButton).all(|node| !node
            .accesskit_node()
            .label()
            .is_some_and(|l| l.starts_with("Variant 4: "))),
        "no more cards than suggestions"
    );
}

#[test]
fn every_card_asks_for_its_sheet_and_names_the_ups_per_sheet() {
    // The mini sheet (PC8): one `preview_suggestion` per card, and the title takes the ups per
    // sheet from the sheet that answered.
    let (mut h, probe) = on_suggestions();
    h.run_steps(8);
    let asked: Vec<_> = probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::PreviewSuggestion { suggestion, .. } => Some(suggestion.index),
            _ => None,
        })
        .collect();
    assert_eq!(asked.len(), 3, "{asked:?}");
    let previews = &h.state().connection.state().suggestion_previews;
    assert_eq!(previews.len(), 3);
    let mut ups = Vec::new();
    for preview in previews.values() {
        let crate::session::SuggestionPreview::Sheet(sheet) = preview else {
            panic!("a sheet: {preview:?}");
        };
        ups.push(sheet.front.placements.len());
    }
    let label = variant(&h, 1).accesskit_node().label().expect("a label");
    assert!(
        label.starts_with(&format!("Variant 1: {} up, ", ups[0])),
        "{label}"
    );
    // The sheets are asked for once, not every frame.
    h.run_steps(10);
    let again = probe
        .requests()
        .into_iter()
        .filter(|request| matches!(request, Request::PreviewSuggestion { .. }))
        .count();
    assert_eq!(again, 3);
}

#[test]
fn an_answer_with_two_variants_shows_two_cards() {
    // Spec 10.6 test 5: a MockSession answer of its own with two entries in `list`.
    let rec = recording("suggestions");
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    let mut two = answer();
    two["list"].as_array_mut().expect("a list").truncate(2);
    two["valid"] = json!(2);
    probe.answer_suggest_with(two);
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "impose" })),
    );
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": "suggestions" })),
    );
    h.run_steps(12);
    let cards: Vec<String> = h
        .query_all_by_role(Role::RadioButton)
        .filter_map(|node| node.accesskit_node().label())
        .filter(|label| label.starts_with("Variant "))
        .collect();
    assert_eq!(cards.len(), 2, "{cards:?}");
}

#[test]
fn a_press_chosen_in_the_inputs_plans_again_with_that_press() {
    // Spec 10.6 test 4 through the inputs of the panel: the cards are outdated at once, and
    // the new computation asks only for the chosen press.
    let (mut h, probe) = on_suggestions();
    let before = started(&probe).len();
    for header in ["Inputs", "Presses: all"] {
        h.get_by_role_and_label(Role::DisclosureTriangle, header)
            .scroll_to_me();
        h.run_steps(2);
        click(&mut h, Role::DisclosureTriangle, header);
    }
    h.run_steps(4);
    // The check box may sit below the visible part of the panel: it is worked as a screen
    // reader does.
    h.get_by_role_and_label(Role::CheckBox, "Press digital-b")
        .click_accesskit();
    h.run_steps(2);
    assert!(
        h.get_by_role_and_label(Role::Button, "Use layout")
            .accesskit_node()
            .is_disabled(),
        "the old cards cannot be taken over"
    );
    h.run_steps(40);
    let tasks = started(&probe);
    assert!(tasks.len() > before, "{tasks:?}");
    let Some(TaskSpec::Suggest { request, .. }) = tasks.last() else {
        panic!("a suggest task");
    };
    assert_eq!(
        request
            .presses
            .iter()
            .map(spork_model::AssetId::as_str)
            .collect::<Vec<_>>(),
        vec!["digital-b"]
    );
}

#[test]
fn a_cost_weight_set_by_the_expert_reaches_the_request() {
    let (mut h, probe) = on_suggestions();
    let doc = DocId(1);
    let ctx = h.ctx.clone();
    // The sliders of the expert inputs write into the inputs of the document; the panel plans
    // again with them after the pause.
    let id = crate::panels::suggestions::inputs_id(doc);
    ctx.data_mut(|d| {
        let inputs: &mut crate::panels::suggestions::model::Inputs = d.get_temp_mut_or_default(id);
        inputs.narrow.costs.weights.plates = 4.5;
    });
    h.run_steps(40);
    let Some(TaskSpec::Suggest { request, .. }) = started(&probe).last().cloned() else {
        panic!("a suggest task");
    };
    assert!((request.costs.weights.plates - 4.5).abs() < f64::EPSILON);
}

#[test]
fn using_the_chosen_card_sends_apply_suggestion_and_then_shows_the_sheet() {
    let (mut h, probe) = on_suggestions();
    probe.clear();
    click(&mut h, Role::Button, "Use layout");
    let commands = dispatched(&probe);
    let list: Vec<Value> = answer()["list"].as_array().cloned().expect("a list");
    let Some(Command::ApplySuggestion { suggestion }) = commands.first() else {
        panic!("apply_suggestion: {commands:?}");
    };
    assert_eq!(
        serde_json::to_value(suggestion.layout.id).expect("an id"),
        list[0]["layout"]["id"],
        "the first card is the chosen one"
    );
    let shown = probe
        .requests()
        .into_iter()
        .find_map(|request| match request {
            Request::UpdateView {
                change:
                    ViewChange::Show {
                        layout,
                        sheet,
                        side,
                    },
                ..
            } => Some((layout, sheet, side)),
            _ => None,
        });
    assert_eq!(
        shown,
        Some((suggestion.layout.id, 0, spork_geom::Side::Front)),
        "then the first sheet of the layout is shown"
    );
}

#[test]
fn another_card_is_taken_over_when_it_is_chosen() {
    let (mut h, probe) = on_suggestions();
    variant(&h, 2).click();
    h.run_steps(4);
    probe.clear();
    click(&mut h, Role::Button, "Use layout");
    let list: Vec<Value> = answer()["list"].as_array().cloned().expect("a list");
    let Some(Command::ApplySuggestion { suggestion }) = dispatched(&probe).into_iter().next()
    else {
        panic!("apply_suggestion");
    };
    assert_eq!(
        serde_json::to_value(suggestion.layout.id).expect("an id"),
        list[1]["layout"]["id"]
    );
}

#[test]
fn enter_on_a_focused_card_takes_that_card_over() {
    let (mut h, probe) = on_suggestions();
    // The first card is chosen. Tab walks the focus to the third card without choosing it;
    // Enter then confirms the card that has the focus.
    let focused = |h: &Harness<'static, Shell>, number: usize| {
        variant(h, number).accesskit_node().is_focused()
    };
    for _ in 0..200 {
        if focused(&h, 3) {
            break;
        }
        h.key_press(egui::Key::Tab);
        h.run_steps(2);
    }
    assert!(focused(&h, 3), "the third card has the focus");
    probe.clear();
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    let list: Vec<Value> = answer()["list"].as_array().cloned().expect("a list");
    let Some(Command::ApplySuggestion { suggestion }) = dispatched(&probe).into_iter().next()
    else {
        panic!("apply_suggestion: {:?}", probe.requests());
    };
    assert_eq!(
        serde_json::to_value(suggestion.layout.id).expect("an id"),
        list[2]["layout"]["id"],
        "the card with the focus, not the chosen one"
    );
}

#[test]
fn the_down_and_up_keys_move_the_choice_between_the_suggestion_cards() {
    let (mut h, _probe) = on_suggestions();
    for _ in 0..200 {
        if variant(&h, 1).accesskit_node().is_focused() {
            break;
        }
        h.key_press(egui::Key::Tab);
        h.run_steps(2);
    }
    assert!(variant(&h, 1).accesskit_node().is_focused());
    h.key_press(egui::Key::ArrowDown);
    h.run_steps(3);
    assert!(
        variant(&h, 2).accesskit_node().is_focused(),
        "the focus moved"
    );
    assert_eq!(
        variant(&h, 2).accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True),
        "and the card is chosen"
    );
    h.key_press(egui::Key::ArrowUp);
    h.run_steps(3);
    assert!(variant(&h, 1).accesskit_node().is_focused());
}

#[test]
fn clearing_the_finished_tasks_keeps_the_cards_and_starts_nothing() {
    let (mut h, probe) = on_suggestions();
    let _ = variant(&h, 1);
    let before = started(&probe).len();
    // The task list is cleared, as the tasks panel does.
    h.state_mut().connection.state_mut().tasks.clear_finished();
    h.run_steps(6);
    let _ = variant(&h, 1);
    assert_eq!(started(&probe).len(), before, "no new computation");
}

#[test]
fn another_press_starts_a_new_computation_after_the_pause() {
    let (mut h, probe) = on_suggestions();
    let before = started(&probe).len();
    // The default press of the settings changes: the answer is outdated.
    let settings = Settings {
        default_press: Some(spork_model::AssetId::new("press.offset-a").expect("an id")),
        ..Settings::default()
    };
    probe.settings_changed(settings);
    h.run_steps(40);
    let tasks = started(&probe);
    assert!(tasks.len() > before, "{tasks:?}");
    let Some(TaskSpec::Suggest { request, .. }) = tasks.last() else {
        panic!("a suggest task");
    };
    assert_eq!(request.presses.len(), 1);
}

#[test]
fn a_change_of_the_library_outdates_the_answer_and_plans_again() {
    let (mut h, probe) = on_suggestions();
    let before = started(&probe).len();
    // A press of the library was saved or deleted: the suggestions were made against the old
    // assets, though the job and the settings stay as they are.
    probe.library_changed();
    h.run_steps(2);
    assert!(
        h.get_by_role_and_label(Role::Button, "Use layout")
            .accesskit_node()
            .is_disabled(),
        "the cards of the old answer cannot be taken over"
    );
    h.run_steps(40);
    assert!(started(&probe).len() > before, "{:?}", started(&probe));
    assert!(
        !h.get_by_role_and_label(Role::Button, "Use layout")
            .accesskit_node()
            .is_disabled(),
        "the new answer can"
    );
}

#[test]
fn a_job_change_outdates_the_cards_before_the_list_of_documents_answers() {
    let (mut h, probe) = on_suggestions();
    let before = started(&probe).len();
    // The event for revision 99 arrives; the list of documents still names the old revision.
    probe.job_changed(
        DocId(1),
        99,
        spork_session::Changes {
            page_order: true,
            ..spork_session::Changes::default()
        },
    );
    h.run_steps(2);
    assert!(
        h.get_by_role_and_label(Role::Button, "Use layout")
            .accesskit_node()
            .is_disabled(),
        "the cards were made for the old job"
    );
    h.run_steps(40);
    assert!(started(&probe).len() > before, "planned again");
    // What the new answer takes over is bound to the revision it was planned for.
    probe.clear();
    click(&mut h, Role::Button, "Use layout");
    let revision = probe
        .requests()
        .into_iter()
        .find_map(|request| match request {
            Request::Dispatch {
                command: Command::ApplySuggestion { .. },
                if_revision,
                ..
            } => Some(if_revision),
            _ => None,
        });
    assert_eq!(revision, Some(Some(99)));
}

#[test]
fn a_part_the_planning_cannot_handle_offers_the_default_layout() {
    // The saddle-stitched booklet of sixteen pages: its binding and its pages decide the layout.
    let rec = analysed(recording("booklet-saddle-16"));
    let part = first_part(&rec);
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    probe.answer_suggest_with(json!({
        "status": "unsupported", "list": [], "basis": "points", "candidates": 0, "valid": 0
    }));
    h.run_steps(4);
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "start" })),
    );
    h.run_steps(6);
    crate::panels::quickstart::seed_layout_step(&ctx, DocId(1), Card::Brochure, part);
    h.run_steps(10);
    probe.clear();
    click(&mut h, Role::Button, "Make a default layout");
    let layouts: Vec<_> = dispatched(&probe)
        .into_iter()
        .filter_map(|command| match command {
            Command::AddLayout { layout, .. } => Some(layout),
            _ => None,
        })
        .collect();
    assert_eq!(layouts.len(), 1);
    // The fallback reads the product of the job: saddle stitch inserts the sheets, and the
    // scheme comes from the sixteen pages.
    let Generator::Signature {
        collect, scheme, ..
    } = &layouts[0].generator
    else {
        panic!("a signature: {:?}", layouts[0].generator);
    };
    assert_eq!(*collect, spork_model::layout::Collect::Inserting);
    assert_eq!(scheme.as_str(), "fold.cross-16");
    assert_eq!(
        h.state().workspace_of.get(&DocId(1)).map(String::as_str),
        Some("impose")
    );
}

#[test]
fn the_third_step_embeds_the_suggestions_and_taking_one_goes_on_to_the_imposition() {
    let rec = recording("suggestions");
    let part = first_part(&rec);
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    probe.answer_suggest_with(answer());
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "start" })),
    );
    h.run_steps(6);
    crate::panels::quickstart::seed_layout_step(&ctx, DocId(1), Card::Brochure, part);
    h.run_steps(12);
    h.get_by_label("Step 3 of 3, Layout, current");
    variant(&h, 1);
    probe.clear();
    click(&mut h, Role::Button, "Use layout");
    assert!(
        matches!(
            dispatched(&probe).first(),
            Some(Command::ApplySuggestion { .. })
        ),
        "{:?}",
        probe.requests()
    );
    assert_eq!(
        h.state().workspace_of.get(&DocId(1)).map(String::as_str),
        Some("impose"),
        "the document goes on in the imposition workspace"
    );
}
