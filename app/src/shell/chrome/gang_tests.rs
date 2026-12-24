// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the panels "Sammelform", "Kacheln" and "Schnittplan" in the shell
//! (`docs/specs/ui/panels-domain.md` 8.8, 9.8 and 10.8).

use egui::accesskit::Toggled;
use egui::{Key, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use spork_i18n::Lang;
use spork_model::layout::GangItem;
use spork_model::{EntityPath, Generator};
use spork_session::{
    Command, DocId, Exchange, Label, Recording, Request, Response, Settings, Slice, SliceData,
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

/// The shell of `rec` with `panel` in front.
fn on(rec: Recording, panel: &str) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "output" })),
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

/// The values of the `set_property` commands sent for `pointer` of a layout.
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

/// The sheets the panel asked to show.
fn shown(probe: &Probe) -> Vec<u32> {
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
        .collect()
}

/// The accessible names of the nodes of `role` that contain `part`.
fn names(h: &Harness<'static, Shell>, role: Role, part: &str) -> Vec<String> {
    h.query_all_by_role(role)
        .filter_map(|n| n.accesskit_node().label())
        .filter(|l| l.contains(part))
        .collect()
}

/// The session says that sheet `index` of the active layout is shown.
fn show_sheet(h: &mut Harness<'static, Shell>, probe: &Probe, index: u32) {
    let mut view = h
        .state()
        .connection
        .state()
        .view(DocId(1))
        .expect("a view")
        .clone();
    view.active_sheet = index;
    probe.view_changed(DocId(1), view);
    h.run_steps(4);
}

/// The plans of the `gang_plans` slices of `rec`, changed by `change`.
fn with_gang_plans(
    mut rec: Recording,
    change: impl Fn(&mut Vec<spork_model::imposed::GangPlan>),
) -> Recording {
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::GangPlans { plans },
            ..
        }) = &mut exchange.result
        {
            change(plans);
        }
    }
    rec
}

// --- 8.8 ---------------------------------------------------------------------------------------

#[test]
fn gang_rows() {
    // gang-mixed: the result columns are those of the plan; a left-out item shows symbol and text.
    let rec = with_gang_plans(recording("gang-mixed"), |plans| {
        plans[0].items[1].produced = 0;
    });
    let (h, _) = on(rec, "gang");
    let rows = names(&h, Role::ListBoxOption, "quantity ");
    assert_eq!(rows.len(), 3, "{rows:?}");
    assert!(
        rows[0].contains("quantity 2500, printed 2512, overrun 12 (0.5 %)"),
        "{}",
        rows[0]
    );
    assert!(rows[0].ends_with("✓ fulfilled"), "{}", rows[0]);
    assert!(rows[1].contains("printed 0"), "{}", rows[1]);
    assert!(rows[1].ends_with("⚠ left out"), "{}", rows[1]);
    assert!(
        rows[2].contains("quantity 1200, printed 1200, overrun 0 (0 %)"),
        "{}",
        rows[2]
    );
    // The state is text in the table too, not only a colour.
    assert!(h.query_all_by_label_contains("⚠ left out").count() >= 2);
    // The lower bound of the plan.
    assert!(h.query_by_label_contains("At least 457 sheets").is_some());
}

#[test]
fn edit_quantity() {
    // A new quantity sends the whole list with only this change, against the revision shown.
    let rec = answering(recording("gang-mixed"), "history-edit-gang-items");
    let (mut h, probe) = on(rec, "gang");
    let field = h
        .query_all_by_role(Role::SpinButton)
        .find(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l.starts_with("Quantity "))
        })
        .expect("the first quantity field");
    // A click on a drag value turns it into a text field.
    field.click();
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.get_by_role_and_label(Role::SpinButton, "Quantity Produkt 0")
        .type_text("3000");
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(6);
    let begun: Vec<Request> = probe
        .requests()
        .into_iter()
        .filter(|r| matches!(r, Request::BeginTx { .. }))
        .collect();
    assert!(
        matches!(
            &begun[..],
            [Request::BeginTx { label: Some(l), if_revision: Some(1), .. }]
                if l.key == "history-edit-gang-items"
        ),
        "{begun:?}"
    );
    let values = sent(&probe, "/generator/items");
    assert_eq!(values.len(), 1, "{values:?}");
    let items: Vec<GangItem> = serde_json::from_value(values[0].clone()).expect("items");
    let quantities: Vec<u64> = items.iter().map(|i| i.quantity).collect();
    assert_eq!(quantities, vec![3000, 800, 1200]);
}

#[test]
fn add_product_tx() {
    // "Create product" sends one step with add_product, add_part and the items.
    let rec = answering(recording("gang-mixed"), "history-add-gang-product");
    let (mut h, probe) = on(rec, "gang");
    h.get_by_label("Create product").click_accesskit();
    h.run_steps(2);
    for (field, text) in [
        ("Name", "Postkarte"),
        ("Width", "148"),
        ("Height", "105"),
        ("Quantity", "750"),
    ] {
        h.get_by_role_and_label(Role::TextInput, field).click();
        h.run_steps(2);
        h.get_by_role_and_label(Role::TextInput, field)
            .type_text(text);
        h.run_steps(2);
    }
    h.get_by_role_and_label(Role::Button, "Create").click();
    h.run_steps(8);
    let requests = probe.requests();
    let commands: Vec<&Command> = requests
        .iter()
        .filter_map(|r| match r {
            Request::Dispatch { command, .. } => Some(command),
            _ => None,
        })
        .collect();
    assert!(
        matches!(requests.first(), Some(Request::BeginTx { label: Some(l), .. }) if l.key == "history-add-gang-product"),
        "{requests:?}"
    );
    assert!(matches!(commands[0], Command::AddProduct { product } if product.name == "Postkarte"));
    assert!(matches!(commands[1], Command::AddPart { .. }));
    let Command::SetProperty { path, value } = commands.last().expect("items") else {
        panic!("the items last");
    };
    assert_eq!(path.pointer, "/generator/items");
    let items: Vec<GangItem> = serde_json::from_value(value.clone()).expect("items");
    assert_eq!(items.len(), 4);
    assert_eq!(items[3].quantity, 750);
    assert!(matches!(requests.last(), Some(Request::CommitTx { .. })));
}

#[test]
fn run_lengths() {
    // The press sheets with spoilage of each form are those of the sheet list.
    let rec = recording("gang-mixed");
    let runs: Vec<(u64, u64)> = rec
        .exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice {
                data: SliceData::Imposed { sheets },
                ..
            }) => Some(sheets.iter().map(|s| (s.copies, s.run_length)).collect()),
            _ => None,
        })
        .expect("the sheet list");
    let (mut h, probe) = on(rec, "gang");
    let links = names(&h, Role::Link, "press sheets with spoilage");
    assert_eq!(links.len(), runs.len(), "{links:?}");
    for (n, (link, (copies, run))) in links.iter().zip(&runs).enumerate() {
        assert_eq!(
            link,
            &format!(
                "Form {}: run {copies}, {run} press sheets with spoilage",
                n + 1
            )
        );
    }
    let total: u64 = runs.iter().map(|r| r.1).sum();
    assert!(
        h.query_by_label_contains(&format!("Total: {total} press sheets"))
            .is_some()
    );
    h.get_by_role_and_label(Role::Link, &links[1])
        .click_accesskit();
    h.run_steps(4);
    assert_eq!(shown(&probe), vec![1]);
}

#[test]
fn the_keys_of_the_items_remove_and_add() {
    // Delete removes the focused item; Ctrl+N opens the list of products without an item.
    let rec = answering(recording("gang-mixed"), "history-edit-gang-items");
    let rec = with_job(rec, |job| {
        let layout = &mut job.layouts[0];
        if let Generator::Gang { items, .. } = &mut layout.generator {
            items.truncate(2);
        }
    });
    let (mut h, probe) = on(rec, "gang");
    let first = names(&h, Role::ListBoxOption, "quantity ")[0].clone();
    h.get_by_role_and_label(Role::ListBoxOption, &first).focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::N);
    h.run_steps(4);
    // The third product has no item: it is offered.
    assert!(h.query_by_label("Produkt 2").is_some());
    h.get_by_role_and_label(Role::ListBoxOption, &first).focus();
    h.run_steps(2);
    h.key_press(Key::Delete);
    h.run_steps(6);
    let values = sent(&probe, "/generator/items");
    assert_eq!(values.len(), 1, "{values:?}");
    let items: Vec<GangItem> = serde_json::from_value(values[0].clone()).expect("items");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].quantity, 800);
}

#[test]
fn a_layout_that_is_no_gang_offers_a_new_one() {
    let (h, _) = on(recording("cards-step-repeat"), "gang");
    assert!(h.query_by_label_contains("is not a gang run").is_some());
    assert!(h.query_by_label("New gang run").is_some());
}

// --- 9.8 ---------------------------------------------------------------------------------------

#[test]
fn tiling_fields() {
    // tiling-poster: the fields show the values; "right" sends /generator/glue_edge = right.
    let (h, _) = on(recording("tiling-poster"), "tiling");
    let overlap = h.get_by_role_and_label(Role::TextInput, "Overlap");
    assert_eq!(overlap.accesskit_node().value().as_deref(), Some("10"));
    assert_eq!(
        h.get_by_label("right").accesskit_node().toggled(),
        Some(Toggled::True)
    );
    assert_eq!(
        h.get_by_label("by rows").accesskit_node().toggled(),
        Some(Toggled::True)
    );
    assert_eq!(
        h.get_by_label("equal").accesskit_node().toggled(),
        Some(Toggled::True)
    );
    drop(h);
    let rec = with_job(recording("tiling-poster"), |job| {
        if let Generator::Tiling { glue_edge, .. } = &mut job.layouts[0].generator {
            *glue_edge = None;
        }
    });
    let (mut h, probe) = on(rec, "tiling");
    assert_eq!(
        h.get_by_label("right").accesskit_node().toggled(),
        Some(Toggled::False)
    );
    h.get_by_label("right").click_accesskit();
    h.run_steps(4);
    assert_eq!(sent(&probe, "/generator/glue_edge"), vec![json!("right")]);
}

#[test]
fn tile_overview() {
    // The number of tiles is the number of sheets of the layout.
    let rec = recording("tiling-poster");
    let count = rec
        .exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice {
                data: SliceData::Imposed { sheets },
                ..
            }) => Some(sheets.len()),
            _ => None,
        })
        .expect("the sheet list");
    let (mut h, probe) = on(rec, "tiling");
    let cells = names(&h, Role::GridCell, "Tile ");
    assert_eq!(cells.len(), count, "{cells:?}");
    assert_eq!(cells[0], format!("Tile 1 of {count}, glue edge right"));
    assert!(
        h.query_by_label_contains(&format!("{count} tiles"))
            .is_some()
    );
    // The keyboard: the first tile, one on, Enter shows its sheet.
    h.get_by_role_and_label(Role::GridCell, &cells[0]).focus();
    h.run_steps(2);
    h.key_press(Key::ArrowRight);
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(4);
    assert_eq!(shown(&probe), vec![1]);
}

// --- 10.8 --------------------------------------------------------------------------------------

/// The cuts of the form holding the first sheet of `rec`.
fn first_form_cuts(rec: &Recording) -> Vec<spork_model::imposed::Cut> {
    rec.exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice {
                data: SliceData::CutPlans { plans },
                ..
            }) => plans
                .iter()
                .find(|p| p.sheets.iter().any(|s| s.index == 0))
                .map(|p| p.cuts.clone()),
            _ => None,
        })
        .expect("a cut plan")
}

#[test]
fn cutplan_rows() {
    // cards-step-repeat: the rows are the cuts of the form of the active sheet, in mm with two
    // decimals.
    let rec = recording("cards-step-repeat");
    let cuts = first_form_cuts(&rec);
    let (h, _) = on(rec, "cut_plan");
    let rows = names(&h, Role::ListBoxOption, "from the back gauge");
    assert_eq!(rows.len(), cuts.len(), "{rows:?}");
    for (row, cut) in rows.iter().zip(&cuts) {
        let mm = format!("{:.2} mm", cut.measure / 72.0 * 25.4);
        assert!(row.starts_with(&format!("Cut {}, ", cut.number)), "{row}");
        assert!(row.contains(&mm), "{row} {mm}");
    }
    assert!(
        h.query_all_by_label_contains(&format!("{} cuts", cuts.len()))
            .next()
            .is_some()
    );
}

#[test]
fn row_highlights_line() {
    // The row with the focus marks its line in the picture.
    let (mut h, _) = on(recording("cards-step-repeat"), "cut_plan");
    let rows = names(&h, Role::ListBoxOption, "from the back gauge");
    h.get_by_role_and_label(Role::ListBoxOption, &rows[0])
        .focus();
    h.run_steps(2);
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    h.key_press(Key::ArrowDown);
    h.run_steps(3);
    let picture = names(&h, Role::Image, "Cut picture");
    assert_eq!(picture.len(), 1);
    assert!(picture[0].ends_with("cut 3 marked"), "{}", picture[0]);
}

/// The form the combo box shows.
fn form_shown(h: &Harness<'static, Shell>) -> Option<String> {
    h.query_all_by_role(Role::ComboBox).find_map(|n| {
        n.accesskit_node()
            .value()
            .filter(|v| v.starts_with("Form "))
    })
}

#[test]
fn follows_active_sheet() {
    // gang-mixed: each sheet is a form of its own; the next sheet changes the form.
    let (mut h, probe) = on(recording("gang-mixed"), "cut_plan");
    assert_eq!(form_shown(&h).as_deref(), Some("Form 1 · sheet 1"));
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, &Invocation::new("sheet.next"));
    h.run_steps(4);
    assert!(
        probe.requests().iter().any(|r| matches!(
            r,
            Request::UpdateView {
                change: ViewChange::StepSheet { delta: 1 },
                ..
            }
        )),
        "{:?}",
        probe.requests()
    );
    show_sheet(&mut h, &probe, 1);
    assert_eq!(form_shown(&h).as_deref(), Some("Form 2 · sheet 2"));
    // Page down goes on to the next form from the table.
    let rows = names(&h, Role::ListBoxOption, "from the back gauge");
    h.get_by_role_and_label(Role::ListBoxOption, &rows[0])
        .focus();
    h.run_steps(2);
    probe.clear();
    h.key_press(Key::PageDown);
    h.run_steps(4);
    assert_eq!(shown(&probe), vec![2]);
}

#[test]
fn large_job() {
    // large-500-sheets: the choice of the form draws only the entries in view, and showing the
    // panel asks for no sheet.
    let rec = recording("large-500-sheets");
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    h.run_steps(6);
    probe.clear();
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": "cut_plan" })),
    );
    h.run_steps(16);
    // One form over 500 sheets: the search field and its list, not a combo box.
    assert!(h.query_by_label("Find form").is_some());
    assert!(
        h.query_all_by_label_contains("Form 1 · sheets 1–500")
            .next()
            .is_some()
    );
    assert_eq!(form_shown(&h), None);
    let asked_for_sheets = probe.requests().iter().any(|r| {
        matches!(
            r,
            Request::GetSlice {
                slice: Slice::Sheet { .. },
                ..
            }
        )
    });
    assert!(!asked_for_sheets, "{:?}", probe.requests());
}

#[test]
fn cut_stack_turns() {
    // cut-stack-cards: turned cuts show the symbol and the text.
    let rec = recording("cut-stack-cards");
    let cuts = first_form_cuts(&rec);
    assert!(
        cuts.iter().any(|c| c.turned),
        "the recording turns the stack"
    );
    let (h, _) = on(rec, "cut_plan");
    let rows = names(&h, Role::ListBoxOption, "from the back gauge");
    for (row, cut) in rows.iter().zip(&cuts) {
        assert_eq!(row.contains("↻ turn the stack by 90°"), cut.turned, "{row}");
    }
    assert!(
        h.query_all_by_label_contains("↻ turn the stack by 90°")
            .next()
            .is_some()
    );
}

#[test]
fn show_in_canvas_turns_on_the_cut_lines() {
    let (mut h, probe) = on(recording("cards-step-repeat"), "cut_plan");
    h.get_by_role_and_label(Role::Button, "Show in canvas")
        .click_accesskit();
    h.run_steps(4);
    assert_eq!(shown(&probe), vec![0], "{:?}", probe.requests());
    // The output workspace has no canvas: the button opens one.
    assert!(
        h.state()
            .workspaces()
            .get("output")
            .is_some_and(|w| w.open_panels().contains(&PanelId::Canvas))
    );
    let canvas = h.state_mut().canvas_of(DocId(1));
    assert!(canvas.view.overlays.contains(canvas::Overlay::CutLines));
}

#[test]
fn typing_a_quantity_writes_once() {
    // Characters typed in separate frames make one step, written when the field is left.
    let rec = answering(recording("gang-mixed"), "history-edit-gang-items");
    let (mut h, probe) = on(rec, "gang");
    h.get_by_role_and_label(Role::SpinButton, "Quantity Produkt 0")
        .click();
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    for c in ["3", "0", "0", "0"] {
        h.get_by_role_and_label(Role::SpinButton, "Quantity Produkt 0")
            .type_text(c);
        h.run_steps(2);
    }
    assert!(sent(&probe, "/generator/items").is_empty());
    h.key_press(Key::Enter);
    h.run_steps(6);
    let values = sent(&probe, "/generator/items");
    assert_eq!(values.len(), 1, "{values:?}");
    let items: Vec<GangItem> = serde_json::from_value(values[0].clone()).expect("items");
    assert_eq!(items[0].quantity, 3000);
}

#[test]
fn the_cursor_stays_on_its_item_when_the_sort_changes() {
    let (mut h, _) = on(recording("gang-mixed"), "gang");
    let rows = names(&h, Role::ListBoxOption, "quantity ");
    // The cursor on "Produkt 2" (quantity 1200), then sort by quantity, largest first.
    h.get_by_role_and_label(Role::ListBoxOption, &rows[2])
        .focus();
    h.run_steps(2);
    h.get_by_label("Quantity").click_accesskit();
    h.run_steps(2);
    h.get_by_label("Quantity ↑").click_accesskit();
    h.run_steps(3);
    let selected: Vec<String> = h
        .query_all_by_role(Role::ListBoxOption)
        .filter(|n| n.accesskit_node().toggled() == Some(Toggled::True))
        .filter_map(|n| n.accesskit_node().label())
        .filter(|l| l.contains("quantity "))
        .collect();
    assert_eq!(selected.len(), 1, "{selected:?}");
    assert!(selected[0].starts_with("Produkt 2"), "{selected:?}");
}

#[test]
fn another_form_starts_at_its_first_cut() {
    let (mut h, probe) = on(recording("gang-mixed"), "cut_plan");
    let rows = names(&h, Role::ListBoxOption, "from the back gauge");
    h.get_by_role_and_label(Role::ListBoxOption, &rows[0])
        .focus();
    h.run_steps(2);
    h.key_press(Key::ArrowDown);
    h.run_steps(3);
    assert!(names(&h, Role::Image, "Cut picture")[0].ends_with("cut 2 marked"));
    show_sheet(&mut h, &probe, 1);
    h.run_steps(2);
    assert!(names(&h, Role::Image, "Cut picture")[0].ends_with("cut 1 marked"));
}

#[test]
fn a_field_left_by_a_click_on_its_check_box_writes_both_in_one_step() {
    let rec = answering(recording("gang-mixed"), "history-edit-gang-items");
    let (mut h, probe) = on(rec, "gang");
    h.get_by_role_and_label(Role::SpinButton, "Quantity Produkt 0")
        .click();
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.get_by_role_and_label(Role::SpinButton, "Quantity Produkt 0")
        .type_text("3000");
    h.run_steps(2);
    h.get_by_role_and_label(Role::CheckBox, "Rotation allowed Produkt 0")
        .click();
    h.run_steps(6);
    let begun = probe
        .requests()
        .into_iter()
        .filter(|r| matches!(r, Request::BeginTx { .. }))
        .count();
    assert_eq!(begun, 1);
    let values = sent(&probe, "/generator/items");
    assert_eq!(values.len(), 1, "{values:?}");
    let items: Vec<GangItem> = serde_json::from_value(values[0].clone()).expect("items");
    assert_eq!(items[0].quantity, 3000);
    assert!(!items[0].allow_rotation);
}

#[test]
fn a_quantity_left_by_picking_a_product_goes_into_the_same_step() {
    let rec = answering(recording("gang-mixed"), "history-edit-gang-items");
    let rec = with_job(rec, |job| {
        if let Generator::Gang { items, .. } = &mut job.layouts[0].generator {
            items.truncate(2);
        }
    });
    let (mut h, probe) = on(rec, "gang");
    let first = names(&h, Role::ListBoxOption, "quantity ")[0].clone();
    h.get_by_role_and_label(Role::ListBoxOption, &first).focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::N);
    h.run_steps(3);
    h.get_by_role_and_label(Role::SpinButton, "Quantity Produkt 0")
        .click();
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.get_by_role_and_label(Role::SpinButton, "Quantity Produkt 0")
        .type_text("3000");
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "Produkt 2").click();
    h.run_steps(6);
    let begun = probe
        .requests()
        .into_iter()
        .filter(|r| matches!(r, Request::BeginTx { .. }))
        .count();
    assert_eq!(begun, 1, "{:?}", probe.requests());
    let values = sent(&probe, "/generator/items");
    assert_eq!(values.len(), 1, "{values:?}");
    let items: Vec<GangItem> = serde_json::from_value(values[0].clone()).expect("items");
    assert_eq!(items.len(), 3);
    assert_eq!(items[0].quantity, 3000);
}

#[test]
fn saved_values_outside_the_drag_range_are_not_written_back() {
    // A priority of 150, a print run above `u32::MAX`, at most 250 forms and a form cost above the
    // drag range are valid saved values; showing the panel must not clamp and write them.
    let rec = answering(recording("gang-mixed"), "history-edit-gang-items");
    let rec = with_job(rec, |job| {
        if let Generator::Gang {
            items,
            max_forms,
            form_cost,
            ..
        } = &mut job.layouts[0].generator
        {
            items[0].priority = 150;
            items[1].quantity = 5_000_000_000;
            *max_forms = Some(250);
            *form_cost = 250_000.0;
        }
    });
    let (mut h, probe) = on(rec, "gang");
    h.run_steps(8);
    assert!(sent(&probe, "/generator/items").is_empty());
    assert!(sent(&probe, "/generator/max_forms").is_empty());
    assert!(sent(&probe, "/generator/form_cost").is_empty());
}
