// SPDX-License-Identifier: GPL-3.0-or-later

//! The keyboard and the accessibility tree of the surface (spec `ui/canvas` 14, test 17): the
//! tree has the names of the spec, `Tab` walks the slots and the marks, `Space` selects like a
//! click, the arrow keys move the selection like the core says, and the menu key opens the
//! context menu of the item in focus.

use egui::accesskit::Role;
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use spork_canvas::dimension::Kind;
use spork_geom::Side;
use spork_i18n::Lang;
use spork_session::{Request, Settings};

use super::dimension_tests::find;
use super::gesture_tests::{commands, drag, pointer_of};
use super::menu_tests::{
    canvas, centre_of_slot, key, layout_id, scene, select, selections, shown, slot_item,
};
use super::settings_tests::{Probe, rig_on, rig_read_only};
use super::tests::recording_with_layout;
use super::*;
use crate::canvas::access::Node;
use crate::canvas::context_menu::Target;
use spork_canvas::hit::ItemId;

/// Whether a list item is an entry of the findings panel and not a node of the canvas.
fn is_finding(label: &str) -> bool {
    [
        "Error: ",
        "Warning: ",
        "Hint: ",
        "Fehler: ",
        "Warnung: ",
        "Hinweis: ",
    ]
    .iter()
    .any(|severity| label.starts_with(severity))
}

/// The labels of the nodes with this role, without the entries of the findings panel.
fn labels(h: &Harness<'static, Shell>, role: Role) -> Vec<String> {
    h.query_all_by_role(role)
        .filter_map(|node| node.accesskit_node().label())
        .filter(|label| !is_finding(label))
        .collect()
}

/// Gives the keyboard focus to the node of a slot, as a screen reader or `Tab` would.
fn focus_slot(h: &mut Harness<'static, Shell>, number: u32) {
    let label = labels(h, Role::ListItem)
        .into_iter()
        .find(|l| l.starts_with(&format!("Slot {number},")))
        .unwrap_or_else(|| panic!("no node for slot {number}"));
    h.get_by_role_and_label(Role::ListItem, &label).focus();
    h.run_steps(3);
}

fn focused(h: &Harness<'static, Shell>) -> Option<Node> {
    canvas(h).access.focused(&h.ctx)
}

fn press(h: &mut Harness<'static, Shell>, modifiers: Modifiers, key: Key) {
    h.key_press_modifiers(modifiers, key);
    h.run_steps(3);
}

#[test]
fn the_surface_is_a_group_named_after_the_sheet_with_a_group_per_side_and_a_node_per_slot() {
    let (h, _probe) = shown("nup-2x2-duplex");
    let groups = labels(&h, Role::Group);
    assert!(
        groups
            .iter()
            .any(|g| g.starts_with("Sheet 1 of 3, Front, ")),
        "{groups:?}"
    );
    assert!(groups.iter().any(|g| g == "Front"), "{groups:?}");
    assert_eq!(
        labels(&h, Role::ListItem),
        [
            "Slot 1, Page 1, source.pdf page 1, Sheet 1 Front",
            "Slot 2, Page 3, source.pdf page 3, Sheet 1 Front",
            "Slot 3, Page 5, source.pdf page 5, Sheet 1 Front",
            "Slot 4, Page 7, source.pdf page 7, Sheet 1 Front",
        ]
    );
}

#[test]
fn the_slots_hang_under_the_group_of_their_side_and_that_under_the_surface() {
    let (h, _probe) = shown("nup-2x2-duplex");
    let slot = h.get_by_label_contains("Slot 1,");
    let side = slot.accesskit_node().parent().expect("a group of the side");
    assert_eq!(side.label().as_deref(), Some("Front"));
    let surface = side.parent().expect("the surface");
    assert!(
        surface
            .label()
            .is_some_and(|l| l.starts_with("Sheet 1 of 3, Front, ")),
        "{:?}",
        surface.label()
    );
}

#[test]
fn the_names_come_in_german_too() {
    let (mut h, _probe) = rig_on(
        recording_with_layout("nup-2x2-duplex"),
        Lang::De,
        Settings::default(),
    );
    h.run_steps(8);
    let groups = labels(&h, Role::Group);
    assert!(
        groups
            .iter()
            .any(|g| g.starts_with("Bogen 1 von 3, Vorderseite, ")),
        "{groups:?}"
    );
    assert!(groups.iter().any(|g| g == "Vorderseite"), "{groups:?}");
    assert_eq!(
        labels(&h, Role::ListItem)[0],
        "Nutzen 1, Seite 1, source.pdf Seite 1, Bogen 1 Vorderseite"
    );
}

#[test]
fn a_node_says_whether_its_slot_is_selected() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    let selected = |h: &Harness<'static, Shell>| -> Vec<bool> {
        h.query_all_by_role(Role::ListItem)
            .filter(|n| !n.accesskit_node().label().is_some_and(|l| is_finding(&l)))
            .map(|n| n.accesskit_node().is_selected() == Some(true))
            .collect()
    };
    assert_eq!(selected(&h), [false; 4]);
    let item = slot_item(&h, 1);
    select(&mut h, &probe, vec![item]);
    assert_eq!(selected(&h), [false, true, false, false]);
}

#[test]
fn the_dimensions_that_can_be_typed_into_are_nodes_too() {
    let (h, _probe) = shown("nup-2x2-duplex");
    let buttons = labels(&h, Role::Button);
    for want in ["Gutter: 0 mm", "Left margin: 12 mm", "Top margin: 30 mm"] {
        assert!(buttons.iter().any(|b| b == want), "{want}: {buttons:?}");
    }
    assert!(labels(&h, Role::Group).iter().any(|g| g == "Dimensions"));
}

#[test]
fn tab_walks_the_slots_in_the_order_of_their_numbers_and_then_the_marks() {
    let (mut h, _probe) = shown("marks-custom");
    focus_slot(&mut h, 1);
    let mut seen = vec![focused(&h).expect("the first slot has the focus")];
    for _ in 0..200 {
        press(&mut h, Modifiers::NONE, Key::Tab);
        match focused(&h) {
            Some(node) if node != *seen.last().unwrap() => seen.push(node),
            _ => break,
        }
    }
    let slots: Vec<u32> = seen
        .iter()
        .map_while(|n| match n {
            Node::Slot(_, slot) => Some(slot.index),
            _ => None,
        })
        .collect();
    let scene = canvas(&h).scenes.scene(Side::Front).expect("the front");
    let mut want: Vec<u32> = scene.slots.iter().map(|s| s.key.index).collect();
    want.sort_unstable();
    assert_eq!(slots, want, "the slots come in the order of their numbers");
    let marks = seen[slots.len()..]
        .iter()
        .take_while(|n| matches!(n, Node::Mark(..)))
        .count();
    assert!(marks > 0, "the marks follow the slots: {seen:?}");
    assert_eq!(marks, scene.marks.len());
}

#[test]
fn shift_tab_goes_back_and_the_last_node_lets_tab_leave_the_surface() {
    let (mut h, _probe) = shown("nup-2x2-duplex");
    focus_slot(&mut h, 3);
    press(&mut h, Modifiers::SHIFT, Key::Tab);
    assert_eq!(focused(&h), Some(Node::Slot(Side::Front, key(1))));
    // After the dimensions there is nothing more on the surface: the next `Tab` goes on.
    h.get_by_label_contains("Top margin:").focus();
    h.run_steps(3);
    assert!(matches!(focused(&h), Some(Node::Dimension(..))));
    for _ in 0..8 {
        press(&mut h, Modifiers::NONE, Key::Tab);
        if focused(&h).is_none() {
            return;
        }
    }
    panic!("Tab does not leave the surface: {:?}", focused(&h));
}

#[test]
fn space_selects_the_slot_in_focus_like_a_click_and_the_modifiers_add_and_toggle() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    // The click on the slot, for comparison.
    let at = centre_of_slot(&h, 1);
    drag(&mut h, at, at, 1);
    let by_mouse = selections(&probe);
    probe.clear();
    assert_eq!(by_mouse.len(), 1, "{by_mouse:?}");

    focus_slot(&mut h, 2);
    press(&mut h, Modifiers::NONE, Key::Space);
    let by_key = selections(&probe);
    assert_eq!(by_key, by_mouse, "the same request as the click");
    assert_eq!(by_key[0].0, [slot_item(&h, 1)]);

    probe.clear();
    press(&mut h, Modifiers::SHIFT, Key::Space);
    press(&mut h, Modifiers::COMMAND, Key::Space);
    let modes: Vec<_> = selections(&probe)
        .into_iter()
        .map(|(_, mode)| mode)
        .collect();
    assert_eq!(
        modes,
        [
            spork_session::SelectMode::Add,
            spork_session::SelectMode::Toggle
        ]
    );
}

#[test]
fn the_arrow_keys_move_the_selection_and_the_focus_stays_where_it_is() {
    let (mut h, probe) = shown("manual-free");
    // With the mouse: a drag of the slot changes the slots of the manual layout.
    let from = centre_of_slot(&h, 0);
    drag(&mut h, from, from + egui::vec2(60.0, 0.0), 4);
    let by_mouse: Vec<String> = commands(&probe)
        .iter()
        .map(|c| pointer_of(c).to_owned())
        .collect();
    probe.clear();
    assert!(!by_mouse.is_empty());

    // With the keys only: focus the node, select it, move it.
    focus_slot(&mut h, 1);
    press(&mut h, Modifiers::NONE, Key::Space);
    let item = slot_item(&h, 0);
    select(&mut h, &probe, vec![item]);
    probe.clear();
    focus_slot(&mut h, 1);
    press(&mut h, Modifiers::NONE, Key::ArrowRight);
    let requests = probe.requests();
    let moved: Vec<&Request> = requests
        .iter()
        .filter(|r| matches!(r, Request::BeginTx { .. } | Request::Dispatch { .. }))
        .collect();
    assert_eq!(moved.len(), 1, "one command, no transaction: {requests:?}");
    let by_key: Vec<String> = commands(&probe)
        .iter()
        .map(|c| pointer_of(c).to_owned())
        .collect();
    assert_eq!(by_key.first(), by_mouse.first(), "the same property");
    assert!(
        matches!(
            moved[0],
            Request::Dispatch {
                if_revision: Some(_),
                ..
            }
        ),
        "{moved:?}"
    );
    assert_eq!(
        focused(&h),
        Some(Node::Slot(Side::Front, key(0))),
        "the arrow keys do not move the focus"
    );
}

#[test]
fn the_arrow_keys_work_on_the_surface_after_a_click_too() {
    let (mut h, probe) = shown("manual-free");
    let at = centre_of_slot(&h, 0);
    drag(&mut h, at, at, 1);
    let item = slot_item(&h, 0);
    select(&mut h, &probe, vec![item]);
    probe.clear();
    press(&mut h, Modifiers::NONE, Key::ArrowLeft);
    assert_eq!(commands(&probe).len(), 1, "{:?}", probe.requests());
}

#[test]
fn the_menu_key_and_shift_f10_open_the_context_menu_of_the_item_in_focus() {
    for (modifiers, menu_key) in [(Modifiers::NONE, Key::Menu), (Modifiers::SHIFT, Key::F10)] {
        let (mut h, probe) = shown("nup-2x2-duplex");
        focus_slot(&mut h, 2);
        press(&mut h, modifiers, menu_key);
        // The menu selects what it was opened on and waits until the session says so.
        assert_eq!(selections(&probe).len(), 1, "{menu_key:?}");
        let item = slot_item(&h, 1);
        select(&mut h, &probe, vec![item]);
        let menu = &canvas(&h).menu;
        assert!(menu.is_open(), "{menu_key:?}");
        assert!(
            matches!(
                menu.target(),
                Some(Target::Item {
                    item: ItemId::Slot(slot),
                    ..
                }) if slot == key(1)
            ),
            "{:?}",
            menu.target()
        );
        press(&mut h, Modifiers::NONE, Key::Escape);
        assert!(!canvas(&h).menu.is_open());
    }
}

#[test]
fn enter_on_a_dimension_opens_its_field() {
    let (mut h, _probe) = shown("nup-2x2-duplex");
    let label = find(&h, |l| {
        l.dimension.editable && matches!(l.dimension.kind, Kind::Margin(_))
    });
    let caption = h.state().texts().get(match label.dimension.kind {
        Kind::Margin(spork_canvas::dimension::Edge::Left) => "canvas-dimension-margin-left",
        _ => "canvas-dimension-margin-right",
    });
    let name = format!("{caption}: {}", label.text);
    h.get_by_role_and_label(Role::Button, &name).focus();
    h.run_steps(3);
    assert!(!canvas(&h).dimensions.is_editing());
    press(&mut h, Modifiers::NONE, Key::Enter);
    assert!(canvas(&h).dimensions.is_editing());
}

#[test]
fn in_a_read_only_job_the_keys_select_but_move_nothing() {
    let (mut h, probe): (Harness<'static, Shell>, Probe) =
        rig_read_only(recording_with_layout("manual-free"));
    h.run_steps(8);
    probe.clear();
    focus_slot(&mut h, 1);
    press(&mut h, Modifiers::NONE, Key::Space);
    assert_eq!(selections(&probe).len(), 1);
    let item = slot_item(&h, 0);
    select(&mut h, &probe, vec![item]);
    probe.clear();
    focus_slot(&mut h, 1);
    press(&mut h, Modifiers::NONE, Key::ArrowRight);
    assert!(
        !probe.requests().iter().any(|r| matches!(
            r,
            Request::BeginTx { .. } | Request::Dispatch { .. } | Request::CommitTx { .. }
        )),
        "{:?}",
        probe.requests()
    );
    assert_eq!(
        canvas(&h).gestures.hint(),
        Some(spork_canvas::gesture::Hint::ReadOnly)
    );
}

// Review of the keyboard route (PR #22), round 2.

#[test]
fn the_imposition_pattern_has_no_nodes_that_nothing_operates() {
    let (mut h, _probe) = shown("nup-2x2-duplex");
    assert!(!labels(&h, Role::ListItem).is_empty(), "the sheet has them");
    h.state_mut()
        .canvases
        .get_mut(&(None, DocId(1)))
        .unwrap()
        .apply(canvas::Change::Mode(canvas::Mode::Scheme));
    h.run_steps(4);
    // The keys of the nodes run in sheet mode only: a node in the pattern would take the focus
    // and then do nothing (`Space` selects nothing, the menu key opens nothing).
    assert!(
        labels(&h, Role::ListItem).is_empty(),
        "{:?}",
        labels(&h, Role::ListItem)
    );
    // `Tab` finds nothing to stop at on the surface.
    press(&mut h, Modifiers::NONE, Key::Tab);
    assert_eq!(focused(&h), None);
    // And the sheet has them again when it is shown again.
    h.state_mut()
        .canvases
        .get_mut(&(None, DocId(1)))
        .unwrap()
        .apply(canvas::Change::Mode(canvas::Mode::Sheet));
    h.run_steps(4);
    assert!(!labels(&h, Role::ListItem).is_empty());
}

// Review of the keyboard route (PR #22), round 3.

/// The session answers the layout again, one revision later, with `guide` added: another window
/// drew a guide.
fn add_guide(h: &mut Harness<'static, Shell>, guide: spork_model::layout::Guide) {
    let layout = layout_id(h);
    let store = h.state_mut().connection.state_mut().store(DocId(1));
    let again: Vec<_> = store
        .entries()
        .iter()
        .filter(|e| match &e.slice {
            Slice::Layout { id } => *id == layout,
            Slice::Sheet { layout: id, .. } => *id == layout,
            _ => false,
        })
        .filter_map(|e| Some((e.slice.clone(), e.revision + 1, e.data.clone()?)))
        .collect();
    for (slice, revision, mut data) in again {
        if let SliceData::Layout { layout } = &mut data {
            layout.guides.push(guide);
        }
        store.apply(&slice, Ok((revision, data)));
    }
    h.run_steps(3);
}

#[test]
fn the_menu_key_opens_the_menu_of_the_slot_in_focus_though_a_guide_crosses_its_centre() {
    let (mut h, probe) = shown("nup-2x2-duplex");
    let centre = scene(&h)
        .slots
        .iter()
        .find(|slot| slot.key == key(1))
        .expect("slot 2")
        .trim
        .center();
    let paper = scene(&h).paper;
    add_guide(
        &mut h,
        spork_model::layout::Guide {
            orientation: spork_model::layout::GuideOrientation::Vertical,
            position: spork_geom::Length::pt(centre.x - paper.x0),
            locked: false,
        },
    );
    // A right click on the centre finds the guide, not the slot: the keys must not.
    assert!(
        matches!(hit_at(&h, centre), Some(ItemId::Guide(_)),),
        "the guide covers the centre of the slot"
    );
    focus_slot(&mut h, 2);
    probe.clear();
    press(&mut h, Modifiers::NONE, Key::Menu);
    // The menu is about the slot in focus: it selects that slot and nothing else.
    let selected = selections(&probe);
    assert_eq!(selected.len(), 1, "{selected:?}");
    assert_eq!(selected[0].0, vec![slot_item(&h, 1)]);
    let item = slot_item(&h, 1);
    select(&mut h, &probe, vec![item]);
    assert!(
        matches!(
            canvas(&h).menu.target(),
            Some(Target::Item {
                item: ItemId::Slot(slot),
                ..
            }) if slot == key(1)
        ),
        "{:?}",
        canvas(&h).menu.target()
    );
}

#[test]
fn the_marks_have_no_nodes_while_their_overlay_is_off() {
    let (mut h, _probe) = shown("marks-custom");
    let marks = |h: &Harness<'static, Shell>| {
        labels(h, Role::ListItem)
            .into_iter()
            .filter(|label| !label.starts_with("Slot "))
            .count()
    };
    assert!(marks(&h) > 0, "the marks are nodes while they are shown");
    h.state_mut()
        .canvases
        .get_mut(&(None, DocId(1)))
        .unwrap()
        .apply(canvas::Change::Overlay(canvas::Overlay::Marks));
    h.run_steps(4);
    assert_eq!(marks(&h), 0, "{:?}", labels(&h, Role::ListItem));
    // `Tab` walks the slots and then leaves the surface: no mark takes the focus.
    focus_slot(&mut h, 1);
    for _ in 0..40 {
        press(&mut h, Modifiers::NONE, Key::Tab);
        assert!(
            !matches!(focused(&h), Some(Node::Mark(..))),
            "{:?}",
            focused(&h)
        );
    }
}

/// What lies at `p` of the sheet as a right click finds it.
fn hit_at(h: &Harness<'static, Shell>, p: spork_geom::Point) -> Option<ItemId> {
    spork_canvas::hit::hit(scene(h), p, &spork_canvas::hit::HitOptions::at_zoom(1.0))
}
