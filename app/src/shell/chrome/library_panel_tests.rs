// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the library panel in the shell (`docs/specs/ui/panels-core.md` 7.8): the entries in
//! the order of the session with the hidden built-in one, the copy into the user layer, the one
//! modal question before a deletion, the transaction of an application, the keyboard and the star.

use egui::{Event, Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::Value;
use spork_model::{Asset, AssetId, AssetKind, AssetRef};
use spork_session::{
    AssetInfo, Command, DocId, Exchange, Label, LibraryLayer, Recording, Request, Response,
};
use std::path::Path;

use super::settings_tests::{Probe, rig_in_workspace_on_docs};
use super::tests::{doc, recording_with_layout};
use super::*;
use crate::panels::registry::PanelId;

/// The shell of `rec` on the workspace "Impose" with the library in front of the right group.
fn on_library(rec: Recording) -> (Harness<'static, Shell>, Probe) {
    on_library_with(rec, &[doc(1, Some("/jobs/booklet.spork"), false, false)])
}

/// The same as [`on_library`] with these documents open, all on the workspace "Impose".
fn on_library_with(rec: Recording, docs: &[Value]) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_in_workspace_on_docs(rec, "impose", &[PanelId::Inspector], docs);
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", serde_json::json!({ "panel": "library" })),
    );
    h.run_steps(10);
    (h, probe)
}

fn library() -> (Harness<'static, Shell>, Probe) {
    on_library(recording_with_layout("library"))
}

fn tab(h: &mut Harness<'static, Shell>, name: &str) {
    h.get_by_role_and_label(Role::Tab, name).click();
    h.run_steps(8);
}

/// The accessible names of the entries of the list of `kind` ("Paper", "Press" …).
fn entries(h: &Harness<'static, Shell>, kind: &str) -> Vec<String> {
    let marker = format!(", {kind}, ");
    h.get_all_by_role(Role::ListItem)
        .filter_map(|n| n.accesskit_node().label())
        .filter(|label| label.contains(&marker))
        .collect()
}

fn choose(h: &mut Harness<'static, Shell>, name: &str) {
    h.get_by_role_and_label(Role::ListItem, name).click();
    h.run_steps(8);
}

fn button(h: &mut Harness<'static, Shell>, name: &str) {
    h.get_by_role_and_label(Role::Button, name).click();
    h.run_steps(8);
}

fn press(h: &mut Harness<'static, Shell>, key: Key, modifiers: Modifiers) {
    for pressed in [true, false] {
        h.event(Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        });
    }
    h.run_steps(6);
}

fn selected(h: &Harness<'static, Shell>, name: &str) -> bool {
    h.get_by_role_and_label(Role::ListItem, name)
        .accesskit_node()
        .is_selected()
        == Some(true)
}

fn delete_requests(probe: &Probe) -> Vec<Request> {
    probe
        .requests()
        .into_iter()
        .filter(|r| matches!(r, Request::DeleteAsset { .. }))
        .collect()
}

fn toast_texts(h: &Harness<'static, Shell>) -> Vec<String> {
    h.state()
        .toasts()
        .items()
        .iter()
        .map(|t| t.text.clone())
        .collect()
}

const OWN: &str = "Mein Bilderdruck 135 g/m², Paper, User";
const HIDDEN: &str = "Bilderdruck gestrichen 135 g/m², Paper, Built-in, hidden";
const PRESS: &str = "Offset 50 × 70, Press, Built-in";

#[test]
fn the_entries_come_in_the_order_of_the_session_with_the_hidden_built_in_one() {
    let (mut h, _probe) = library();
    tab(&mut h, "Papers");
    let names = entries(&h, "Paper");
    assert_eq!(names.first().map(String::as_str), Some(OWN), "{names:?}");
    let own = names.iter().position(|n| n == OWN).expect("the user copy");
    let hidden = names
        .iter()
        .position(|n| n == HIDDEN)
        .expect("the hidden entry");
    assert!(own < hidden, "{names:?}");
    // The other built-in papers are not hidden.
    assert!(
        names.contains(&"Bilderdruck gestrichen 100 g/m², Paper, Built-in".to_owned()),
        "{names:?}"
    );
}

#[test]
fn a_copy_of_a_built_in_paper_goes_into_the_user_layer_with_its_own_id() {
    let (mut h, probe) = library();
    tab(&mut h, "Papers");
    choose(&mut h, "Bilderdruck gestrichen 100 g/m², Paper, Built-in");
    probe.clear();
    button(&mut h, "Duplicate");
    let saved: Vec<(Asset, LibraryLayer)> = probe
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::SaveAsset { asset, layer } => Some((*asset, layer)),
            _ => None,
        })
        .collect();
    let [(asset, layer)] = saved.as_slice() else {
        panic!("one save_asset was expected: {saved:?}");
    };
    assert_eq!(*layer, LibraryLayer::User);
    assert_eq!(
        asset.asset_ref(),
        AssetRef::new(
            AssetKind::Paper,
            AssetId::new("paper.coated-100-kopie").expect("id")
        )
    );
    assert_eq!(asset.name(), "Bilderdruck gestrichen 100 g/m² (copy)");
    // The copy opens in the editor.
    h.get_by_label("Edit Bilderdruck gestrichen 100 g/m² (copy)");
}

#[test]
fn a_deletion_asks_once_and_only_the_answer_deletes() {
    let (mut h, probe) = library();
    tab(&mut h, "Papers");
    // A built-in entry cannot be deleted: its button is off.
    choose(&mut h, HIDDEN);
    assert!(
        h.get_by_role_and_label(Role::Button, "Delete")
            .accesskit_node()
            .is_disabled()
    );
    choose(&mut h, OWN);
    probe.clear();
    button(&mut h, "Delete");
    let title = "Delete Mein Bilderdruck 135 g/m²?";
    assert_eq!(
        h.query_all_by_label(title).count(),
        1,
        "exactly one question"
    );
    assert!(
        delete_requests(&probe).is_empty(),
        "nothing deleted before the answer"
    );
    // "Cancel" closes the question without a request.
    button(&mut h, "Cancel");
    assert_eq!(h.query_all_by_label(title).count(), 0);
    assert!(delete_requests(&probe).is_empty());
    // Escape too.
    button(&mut h, "Delete");
    assert_eq!(h.query_all_by_label(title).count(), 1);
    press(&mut h, Key::Escape, Modifiers::NONE);
    assert_eq!(h.query_all_by_label(title).count(), 0);
    assert!(delete_requests(&probe).is_empty());
    // The answer deletes the entry of the user layer.
    button(&mut h, "Delete");
    h.get_all_by_role_and_label(Role::Button, "Delete")
        .last()
        .expect("the button of the question")
        .click();
    h.run_steps(10);
    assert_eq!(
        delete_requests(&probe),
        vec![Request::DeleteAsset {
            reference: AssetRef::new(
                AssetKind::Paper,
                AssetId::new("paper.coated-135").expect("id")
            ),
            layer: LibraryLayer::User,
        }]
    );
    assert_eq!(h.query_all_by_label(title).count(), 0);
    // The toast names the entry that applies now.
    assert!(
        toast_texts(&h).contains(
            &"Deleted Mein Bilderdruck 135 g/m²; Bilderdruck gestrichen 135 g/m² (Built-in) \
              applies now."
                .to_owned()
        ),
        "{:?}",
        toast_texts(&h)
    );
    // The library changed: the list is asked for again.
    let lists = probe
        .requests()
        .into_iter()
        .filter(|r| {
            matches!(
                r,
                Request::ListAssets {
                    kind: AssetKind::Paper,
                    ..
                }
            )
        })
        .count();
    assert!(lists >= 1, "the paper list is read again");
}

/// `rec` with an answer for the transaction of applying `name`.
fn answering_apply(mut rec: Recording, name: &str) -> Recording {
    let mut label = Label::new("history-apply-asset");
    label.args.insert("name".into(), name.to_owned());
    rec.exchanges.push(Exchange {
        request: Request::BeginTx {
            doc: DocId(1),
            label: Some(label),
            if_revision: None,
        },
        result: Ok(Response::Done { revision: 1 }),
        events: Vec::new(),
    });
    rec
}

#[test]
fn applying_a_press_sends_one_transaction_with_press_gripper_and_plate() {
    let rec = answering_apply(recording_with_layout("library"), "Offset 50 × 70");
    let (mut h, probe) = on_library(rec);
    choose(&mut h, PRESS);
    probe.clear();
    button(&mut h, "Apply");
    h.run_steps(6);
    let sent: Vec<Request> = probe
        .requests()
        .into_iter()
        .filter(|r| {
            matches!(
                r,
                Request::BeginTx { .. } | Request::Dispatch { .. } | Request::CommitTx { .. }
            )
        })
        .collect();
    let Some(Request::BeginTx {
        label: Some(label), ..
    }) = sent.first()
    else {
        panic!("a transaction was expected: {sent:?}");
    };
    assert_eq!(label.key, "history-apply-asset");
    assert!(
        matches!(sent.last(), Some(Request::CommitTx { .. })),
        "{sent:?}"
    );
    let pointers: Vec<String> = sent
        .iter()
        .filter_map(|r| match r {
            Request::Dispatch {
                command: Command::SetProperty { path, .. },
                ..
            } => Some(path.pointer.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(pointers, ["/sheet/press", "/sheet/gripper", "/sheet/plate"]);
}

#[test]
fn the_keyboard_moves_through_the_list_and_finds_the_search() {
    let (mut h, probe) = library();
    tab(&mut h, "Papers");
    let names = entries(&h, "Paper");
    assert!(names.len() >= 3, "{names:?}");
    // The first two are the user copy and a built-in paper: go to the built-in one.
    let names = names[1..].to_vec();
    choose(&mut h, &names[0]);
    assert!(selected(&h, &names[0]));
    press(&mut h, Key::ArrowDown, Modifiers::NONE);
    assert!(selected(&h, &names[1]), "the arrow moves the choice");
    press(&mut h, Key::ArrowUp, Modifiers::NONE);
    assert!(selected(&h, &names[0]));
    // A built-in entry: Delete asks nothing and F2 opens no editor.
    probe.clear();
    press(&mut h, Key::Delete, Modifiers::NONE);
    assert_eq!(h.query_all_by_label_contains("Delete ").count(), 0);
    press(&mut h, Key::F2, Modifiers::NONE);
    assert_eq!(h.query_all_by_label_contains("Edit ").count(), 0);
    // Ctrl+F puts the cursor into the search.
    press(&mut h, Key::F, Modifiers::COMMAND);
    let search = h
        .get_all_by_role(Role::TextInput)
        .find(|n| n.accesskit_node().placeholder() == Some("Search (id or name)"))
        .expect("the search field");
    assert!(search.is_focused(), "the search has the focus");
}

#[test]
fn the_star_makes_an_entry_a_favourite_that_comes_first() {
    let (mut h, probe) = library();
    tab(&mut h, "Papers");
    probe.clear();
    h.get_by_role_and_label(Role::CheckBox, "Favourite: Bilderdruck gestrichen 100 g/m²")
        .click();
    h.run_steps(10);
    let favourites: Vec<Vec<AssetRef>> = probe
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::SetSettings { settings } => Some(settings.favorite_assets),
            _ => None,
        })
        .collect();
    let paper = AssetRef::new(
        AssetKind::Paper,
        AssetId::new("paper.coated-100").expect("id"),
    );
    assert_eq!(favourites, vec![vec![paper]]);
    let names = entries(&h, "Paper");
    assert_eq!(
        names.first().map(String::as_str),
        Some("Bilderdruck gestrichen 100 g/m², Paper, Built-in, Favourite"),
        "{names:?}"
    );
}

/// A built-in asset as the session gives it: the file without its schema version.
fn builtin(path: &str) -> Asset {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../resources/library")
        .join(path);
    let mut value: Value =
        serde_json::from_str(&std::fs::read_to_string(file).expect("asset file")).expect("json");
    value
        .as_object_mut()
        .expect("an object")
        .remove("schema_version");
    serde_json::from_value(value).expect("an asset")
}

#[test]
fn a_fold_scheme_without_a_folded_product_or_signature_is_not_applicable_here() {
    let fold = builtin("folds/fold.cross-16.json");
    let reference = fold.asset_ref();
    let name = fold.name().to_owned();
    let mut rec = recording_with_layout("library");
    rec.exchanges.push(Exchange {
        request: Request::ListAssets {
            kind: AssetKind::FoldScheme,
            query: None,
            layer: None,
        },
        result: Ok(Response::Assets {
            items: vec![AssetInfo {
                reference: reference.clone(),
                layer: LibraryLayer::Builtin,
                name: name.clone(),
                hidden: false,
                writable: false,
            }],
        }),
        events: Vec::new(),
    });
    rec.exchanges.push(Exchange {
        request: Request::GetAsset { reference },
        result: Ok(Response::Asset {
            asset: Box::new(fold),
            layer: LibraryLayer::Builtin,
        }),
        events: Vec::new(),
    });
    let (mut h, probe) = on_library(rec);
    tab(&mut h, "Fold schemes");
    choose(&mut h, &format!("{name}, Fold scheme, Built-in"));
    probe.clear();
    button(&mut h, "Apply");
    h.get_by_label("Not applicable here.");
    assert!(
        !probe
            .requests()
            .iter()
            .any(|r| matches!(r, Request::BeginTx { .. } | Request::Dispatch { .. })),
        "nothing is sent"
    );
}

#[test]
fn the_arrow_keys_walk_past_the_visible_part_of_a_long_list() {
    let (mut h, _probe) = library();
    tab(&mut h, "Papers");
    let first = entries(&h, "Paper");
    choose(&mut h, &first[0]);
    // The papers are more than the panel shows at once: walk well past the last visible row.
    let steps = first.len() + 4;
    for _ in 0..steps {
        press(&mut h, Key::ArrowDown, Modifiers::NONE);
    }
    let shown = entries(&h, "Paper");
    let selected: Vec<&String> = shown.iter().filter(|n| selected(&h, n)).collect();
    assert_eq!(selected.len(), 1, "{shown:?}");
    let name = selected[0];
    assert!(
        !first.contains(name),
        "the choice left the rows shown at the start: {name}"
    );
    assert!(
        h.get_by_role_and_label(Role::ListItem, name).is_focused(),
        "the chosen row has the focus"
    );
}

/// A writable team entry hidden by the user copy of the same id: the session gives the user copy
/// for its id, so nothing of that copy is shown, applied, copied or saved as the team entry.
#[test]
fn a_hidden_entry_is_never_read_from_the_entry_that_hides_it() {
    let mut rec = recording_with_layout("library");
    let reference = AssetRef::new(
        AssetKind::Paper,
        AssetId::new("paper.coated-135").expect("id"),
    );
    for exchange in &mut rec.exchanges {
        if let (
            Request::ListAssets {
                kind: AssetKind::Paper,
                ..
            },
            Ok(Response::Assets { items }),
        ) = (&exchange.request, &mut exchange.result)
        {
            for item in items.iter_mut().filter(|i| i.hidden) {
                item.layer = LibraryLayer::Team(0);
                item.writable = true;
            }
        }
    }
    let Asset::Paper(mut own) = builtin("papers/paper.coated-135.json") else {
        panic!("a paper");
    };
    own.name = "Mein Bilderdruck 135 g/m²".into();
    // The session gives the user copy for the id (the recording may hold that question already).
    let request = Request::GetAsset { reference };
    rec.exchanges.retain(|e| e.request != request);
    rec.exchanges.push(Exchange {
        request,
        result: Ok(Response::Asset {
            asset: Box::new(Asset::Paper(own)),
            layer: LibraryLayer::User,
        }),
        events: Vec::new(),
    });
    let (mut h, probe) = on_library(answering_apply(rec, "Bilderdruck gestrichen 135 g/m²"));
    tab(&mut h, "Papers");
    let hidden = "Bilderdruck gestrichen 135 g/m², Paper, Team 1, hidden";
    assert!(entries(&h, "Paper").iter().any(|n| n == hidden));
    choose(&mut h, hidden);
    probe.clear();
    for name in ["Apply", "Duplicate", "Edit"] {
        assert!(
            // The last one: "Edit" is a menu of the menu bar too.
            h.get_all_by_role_and_label(Role::Button, name)
                .last()
                .expect("the button")
                .accesskit_node()
                .is_disabled(),
            "{name} is offered for a hidden entry"
        );
    }
    // The keys ask anyway: Enter, F2 and Ctrl+D do nothing but say why.
    for (key, modifiers) in [
        (Key::Enter, Modifiers::NONE),
        (Key::F2, Modifiers::NONE),
        (Key::D, Modifiers::COMMAND),
    ] {
        press(&mut h, key, modifiers);
    }
    let writes: Vec<Request> = probe
        .requests()
        .into_iter()
        .filter(|r| {
            matches!(
                r,
                Request::SaveAsset { .. } | Request::BeginTx { .. } | Request::Dispatch { .. }
            )
        })
        .collect();
    assert!(writes.is_empty(), "{writes:?}");
    assert!(
        h.query_by_label_contains("Edit Mein Bilderdruck").is_none()
            && h.query_by_label_contains("Edit Bilderdruck gestrichen 135")
                .is_none(),
        "an editor opened"
    );
    h.get_by_label_contains("Hidden by the entry in the User layer");
}

/// A copy asked for while its asset is still on the way, then another tab: the copy does not
/// follow with the ids of the other kind (it could take the id of an existing copy and overwrite
/// it); it is dropped with the tab change.
#[test]
fn a_copy_that_waits_for_its_asset_is_dropped_when_the_tab_changes() {
    let (mut h, probe) = library();
    tab(&mut h, "Papers");
    probe.hold_assets(true);
    choose(&mut h, "Bilderdruck gestrichen 100 g/m², Paper, Built-in");
    probe.clear();
    button(&mut h, "Duplicate");
    tab(&mut h, "Presses");
    probe.hold_assets(false);
    probe.answer_assets();
    h.run_steps(10);
    let saves: Vec<Request> = probe
        .requests()
        .into_iter()
        .filter(|r| matches!(r, Request::SaveAsset { .. }))
        .collect();
    assert!(saves.is_empty(), "{saves:?}");
}

/// Every word `"doc": 1` in `value` becomes `"doc": 2`; whether there was one.
fn to_second_doc(value: &mut Value) -> bool {
    match value {
        Value::Object(map) => {
            let mut found = false;
            for (key, item) in map.iter_mut() {
                if key == "doc" && item.as_u64() == Some(1) {
                    *item = Value::from(2);
                    found = true;
                } else {
                    found |= to_second_doc(item);
                }
            }
            found
        }
        Value::Array(items) => items.iter_mut().fold(false, |f, i| to_second_doc(i) | f),
        _ => false,
    }
}

/// `rec` with what it answers for document 1 answered for document 2 too: two jobs alike.
fn twice(mut rec: Recording) -> Recording {
    let copies: Vec<Exchange> = rec
        .exchanges
        .iter()
        .filter_map(|e| {
            let mut value = serde_json::to_value(e).expect("an exchange");
            to_second_doc(&mut value).then(|| serde_json::from_value(value).expect("an exchange"))
        })
        .collect();
    rec.exchanges.extend(copies);
    rec
}

/// An application asked for while its asset is still on the way belongs to the active document:
/// another document taking its place drops it, and the asset arriving later lands in no job,
/// neither in the other document nor in the first one once it is active again.
#[test]
fn an_application_that_waits_for_its_asset_is_dropped_when_the_document_changes() {
    let rec = answering_apply(twice(recording_with_layout("library")), "Offset 50 × 70");
    let docs = [
        doc(1, Some("/jobs/booklet.spork"), false, false),
        doc(2, Some("/jobs/flyer.spork"), false, false),
    ];
    let (mut h, probe) = on_library_with(rec, &docs);
    probe.hold_assets(true);
    choose(&mut h, PRESS);
    probe.clear();
    button(&mut h, "Apply");
    h.state_mut().active = Some(DocId(2));
    h.run_steps(4);
    probe.hold_assets(false);
    probe.answer_assets();
    h.run_steps(6);
    h.state_mut().active = Some(DocId(1));
    h.run_steps(10);
    let sent: Vec<Request> = probe
        .requests()
        .into_iter()
        .filter(|r| matches!(r, Request::BeginTx { .. } | Request::Dispatch { .. }))
        .collect();
    assert!(sent.is_empty(), "{sent:?}");
}

/// Presses the pointer on the row `name` and moves it away: whether a drag of an asset began.
fn drags(h: &mut Harness<'static, Shell>, name: &str) -> bool {
    let at = h
        .get_by_role_and_label(Role::ListItem, name)
        .rect()
        .center();
    h.event(Event::PointerMoved(at));
    h.run_steps(2);
    h.event(Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(2);
    for step in 1..=6 {
        h.event(Event::PointerMoved(at + egui::vec2(8.0 * step as f32, 0.0)));
        h.run_steps(1);
    }
    let dragging =
        egui::DragAndDrop::has_payload_of_type::<spork_canvas::payload::DragPayload>(&h.ctx);
    h.event(Event::PointerButton {
        pos: at + egui::vec2(48.0, 0.0),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(4);
    dragging
}

/// A hidden entry is not dragged onto the canvas either: the drop would apply the entry that
/// hides it.
#[test]
fn a_hidden_entry_cannot_be_dragged() {
    let (mut h, _probe) = library();
    tab(&mut h, "Papers");
    assert!(drags(
        &mut h,
        "Bilderdruck gestrichen 100 g/m², Paper, Built-in"
    ));
    assert!(!drags(&mut h, HIDDEN));
}

/// The question before a deletion is modal for the whole window: a shortcut of the shell (here
/// the workspace "Start") does not run while it is open, and does once it is answered.
/// Ctrl+Alt+1, the workspace "Start".
const START: Modifiers = Modifiers {
    alt: true,
    ctrl: true,
    shift: false,
    mac_cmd: false,
    command: true,
};

#[test]
fn the_question_before_a_deletion_holds_the_shortcuts_of_the_shell() {
    let (mut h, _probe) = library();
    tab(&mut h, "Papers");
    choose(&mut h, OWN);
    button(&mut h, "Delete");
    assert_eq!(h.state().workspace(), "impose");
    press(&mut h, Key::Num1, START);
    h.run_steps(4);
    assert_eq!(h.state().workspace(), "impose", "the shortcut ran");
    h.get_by_label("Cancel");
    press(&mut h, Key::Escape, Modifiers::NONE);
    h.run_steps(4);
    press(&mut h, Key::Num1, START);
    h.run_steps(4);
    assert_eq!(h.state().workspace(), "start");
}

/// The library of the recording with the user copy of `paper.coated-135` read in full (the
/// recording asked for it before the copy was saved); with `saved`, saving it again goes through.
fn with_own_copy(saved: bool) -> (Harness<'static, Shell>, Probe) {
    let mut rec = recording_with_layout("library");
    let Asset::Paper(mut own) = builtin("papers/paper.coated-135.json") else {
        panic!("a paper");
    };
    own.name = "Mein Bilderdruck 135 g/m²".into();
    let own = Asset::Paper(own);
    let request = Request::GetAsset {
        reference: own.asset_ref(),
    };
    rec.exchanges.retain(|e| e.request != request);
    rec.exchanges.push(Exchange {
        request,
        result: Ok(Response::Asset {
            asset: Box::new(own.clone()),
            layer: LibraryLayer::User,
        }),
        events: Vec::new(),
    });
    if saved {
        rec.exchanges.push(Exchange {
            request: Request::SaveAsset {
                asset: Box::new(own),
                layer: LibraryLayer::User,
            },
            result: Ok(Response::AssetSaved {
                path: "/library/user/papers/paper.coated-135.json".into(),
            }),
            events: Vec::new(),
        });
    }
    let (mut h, probe) = on_library(rec);
    tab(&mut h, "Papers");
    choose(&mut h, OWN);
    last_button(&mut h, "Edit");
    (h, probe)
}

/// The last button named `name` ("Edit" is a menu of the menu bar too).
fn last_button(h: &mut Harness<'static, Shell>, name: &str) {
    h.get_all_by_role_and_label(Role::Button, name)
        .last()
        .expect("the button")
        .click();
    h.run_steps(8);
}

const EDITOR: &str = "Edit Mein Bilderdruck 135 g/m²";

/// The text field of the editor that holds `value`.
fn name_field<'h>(h: &'h Harness<'static, Shell>, value: &str) -> egui_kittest::Node<'h> {
    h.get_all_by_role(Role::TextInput)
        .find(|n| n.accesskit_node().value().as_deref() == Some(value))
        .unwrap_or_else(|| panic!("no field holds {value}"))
}

/// A save the session refuses keeps the editor with what was typed, for another try (the
/// session of the recording knows no save of a paper with this name).
#[test]
fn the_editor_stays_with_its_values_when_the_save_fails() {
    let (mut h, probe) = with_own_copy(false);
    h.get_by_label(EDITOR);
    name_field(&h, "Mein Bilderdruck 135 g/m²").focus();
    h.run_steps(2);
    name_field(&h, "Mein Bilderdruck 135 g/m²").type_text(" neu");
    h.run_steps(4);
    probe.clear();
    last_button(&mut h, "Save");
    h.run_steps(6);
    assert!(
        probe
            .requests()
            .iter()
            .any(|r| matches!(r, Request::SaveAsset { .. })),
        "{:?}",
        probe.requests()
    );
    h.get_by_label(EDITOR);
    h.get_by_label_contains("Not saved");
    name_field(&h, "Mein Bilderdruck 135 g/m² neu");
}

/// A save that went through closes the editor.
#[test]
fn the_editor_closes_once_the_save_went_through() {
    let (mut h, _probe) = with_own_copy(true);
    h.get_by_label(EDITOR);
    last_button(&mut h, "Save");
    h.run_steps(6);
    assert!(
        h.query_by_label(EDITOR).is_none(),
        "the editor is still open"
    );
    assert!(
        toast_texts(&h)
            .iter()
            .any(|t| t.contains("Saved Mein Bilderdruck 135 g/m²")),
        "{:?}",
        toast_texts(&h)
    );
}

/// While the save is on its way the fields of the editor take no typing: the editor closes with
/// the values that were saved, and nothing typed meanwhile is lost with it.
#[test]
fn the_fields_of_the_editor_hold_still_while_it_saves() {
    let (mut h, probe) = with_own_copy(true);
    h.get_by_label(EDITOR);
    assert!(
        !name_field(&h, "Mein Bilderdruck 135 g/m²")
            .accesskit_node()
            .is_disabled()
    );
    probe.hold_assets(true);
    last_button(&mut h, "Save");
    h.get_by_label(EDITOR);
    assert!(
        name_field(&h, "Mein Bilderdruck 135 g/m²")
            .accesskit_node()
            .is_disabled()
    );
}
