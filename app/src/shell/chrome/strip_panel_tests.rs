// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the sheet strip in the shell (`docs/specs/ui/panels-core.md` 4.8): which sheets the
//! filter leaves, how a jump and the keys move, what a click on a side sends, and which sheets
//! the panel asks for.

use egui::{Event, Key, Modifiers, PointerButton, Pos2, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use spork_geom::Side;
use spork_i18n::Lang;
use spork_model::IssueLoc;
use spork_session::{Recording, Request, Response, Settings, Slice, SliceData, ViewChange};

use super::settings_tests::{Probe, rig_on};
use super::tests::{recording, recording_with_layout, recording_with_layouts};
use super::*;

/// The shell of a recording on the workspace "Impose", which has the strip at its foot.
fn on_impose(rec: Recording) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "impose" })),
    );
    h.run_steps(10);
    (h, probe)
}

/// The accessible names of the sheets in the strip, in view.
fn sheets(h: &Harness<'static, Shell>) -> Vec<String> {
    h.query_all_by_role(Role::ListBoxOption)
        .filter_map(|node| node.accesskit_node().label())
        .collect()
}

/// The `show` requests sent so far: layout index, sheet, side.
fn shown(probe: &Probe) -> Vec<(u32, Side)> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::UpdateView {
                change: ViewChange::Show { sheet, side, .. },
                ..
            } => Some((sheet, side)),
            _ => None,
        })
        .collect()
}

/// The indices of the sheets the session was asked for.
fn asked(probe: &Probe) -> Vec<u32> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::GetSlice {
                slice: Slice::Sheet { index, .. },
                ..
            } => Some(index),
            _ => None,
        })
        .collect()
}

fn click_at(h: &mut Harness<'static, Shell>, at: Pos2) {
    click_with(h, at, Modifiers::NONE);
}

fn click_with(h: &mut Harness<'static, Shell>, at: Pos2, modifiers: Modifiers) {
    h.event_modifiers(Event::PointerMoved(at), modifiers);
    h.run_steps(2);
    for pressed in [true, false] {
        h.event_modifiers(
            Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers,
            },
            modifiers,
        );
        h.step();
    }
    h.run_steps(3);
}

fn filter_findings(h: &mut Harness<'static, Shell>) {
    h.get_by_role_and_label(Role::Button, "With findings")
        .click();
    h.run_steps(4);
}

fn jump_to(h: &mut Harness<'static, Shell>, number: &str) {
    h.get_by_role_and_label(Role::TextInput, "Sheet number")
        .focus();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.key_press(Key::Backspace);
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, "Sheet number")
        .type_text(number);
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(8);
}

#[test]
fn the_filter_leaves_the_sheets_with_findings_and_they_keep_their_numbers() {
    let (mut h, _probe) = on_impose(recording("large-500-sheets"));
    h.run_steps(6);
    assert!(
        sheets(&h).len() > 3,
        "without the filter every sheet in view is listed"
    );
    filter_findings(&mut h);
    assert_eq!(
        sheets(&h),
        vec![
            "Sheet 3 of 500, one warning".to_owned(),
            "Sheet 217 of 500, one warning".to_owned(),
            "Sheet 497 of 500, one warning".to_owned(),
        ]
    );
}

#[test]
fn the_findings_of_the_strip_are_those_of_the_issues_slice_that_name_a_sheet() {
    let rec = recording("large-500-sheets");
    let numbers: Vec<u32> = rec
        .exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice {
                data: SliceData::Issues { issues, hidden: 0 },
                ..
            }) => Some(issues),
            _ => None,
        })
        .expect("the issues slice")
        .iter()
        .filter_map(|issue| match &issue.location {
            IssueLoc::Sheet { index, .. } => Some(index + 1),
            _ => None,
        })
        .collect();
    assert_eq!(numbers, vec![3, 217, 497]);
    let (mut h, _probe) = on_impose(rec);
    h.run_steps(6);
    filter_findings(&mut h);
    let shown: Vec<String> = sheets(&h);
    for number in numbers {
        let name = format!("Sheet {number} of 500, one warning");
        assert!(shown.contains(&name), "{shown:?}");
    }
}

#[test]
fn a_jump_outside_the_filter_switches_to_all_and_focuses_the_sheet() {
    let (mut h, _probe) = on_impose(recording("large-500-sheets"));
    h.run_steps(6);
    filter_findings(&mut h);
    jump_to(&mut h, "350");
    let node = h.get_by_role_and_label(Role::ListBoxOption, "Sheet 350 of 500");
    assert!(node.accesskit_node().is_focused());
    assert!(sheets(&h).len() > 3, "the filter is off");
}

#[test]
fn home_and_end_of_the_filtered_list_go_to_its_first_and_last_sheet() {
    let (mut h, probe) = on_impose(recording("large-500-sheets"));
    h.run_steps(6);
    filter_findings(&mut h);
    h.get_by_role_and_label(Role::ListBoxOption, "Sheet 217 of 500, one warning")
        .focus();
    h.run_steps(3);
    probe.clear();
    h.key_press(Key::Home);
    h.run_steps(4);
    assert_eq!(shown(&probe), vec![(2, Side::Front)]);
    probe.clear();
    h.get_by_role_and_label(Role::ListBoxOption, "Sheet 3 of 500, one warning")
        .focus();
    h.run_steps(3);
    h.key_press(Key::End);
    h.run_steps(4);
    assert_eq!(shown(&probe), vec![(496, Side::Front)]);
}

/// The session says that sheet `index` of the first layout is shown.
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

#[test]
fn the_page_keys_of_the_filtered_list_go_to_the_next_and_previous_sheet_with_findings() {
    let (mut h, probe) = on_impose(recording("large-500-sheets"));
    h.run_steps(6);
    filter_findings(&mut h);
    // Sheet 3 is shown; the sheets between it and the next one with findings are left out.
    show_sheet(&mut h, &probe, 2);
    h.get_by_role_and_label(Role::ListBoxOption, "Sheet 3 of 500, one warning")
        .focus();
    h.run_steps(3);
    probe.clear();
    h.key_press(Key::PageDown);
    h.run_steps(4);
    assert_eq!(shown(&probe), vec![(216, Side::Front)]);
    show_sheet(&mut h, &probe, 216);
    h.get_by_role_and_label(Role::ListBoxOption, "Sheet 217 of 500, one warning")
        .focus();
    h.run_steps(3);
    probe.clear();
    h.key_press(Key::PageUp);
    h.run_steps(4);
    assert_eq!(shown(&probe), vec![(2, Side::Front)]);
    // At the first sheet with findings there is nothing before it.
    show_sheet(&mut h, &probe, 2);
    h.get_by_role_and_label(Role::ListBoxOption, "Sheet 3 of 500, one warning")
        .focus();
    h.run_steps(3);
    probe.clear();
    h.key_press(Key::PageUp);
    h.run_steps(4);
    assert!(shown(&probe).is_empty(), "{:?}", probe.requests());
}

#[test]
fn a_click_on_the_back_of_a_sheet_shows_the_back() {
    let (mut h, probe) = on_impose(recording("booklet-saddle-16"));
    h.run_steps(6);
    let names = sheets(&h);
    assert!(names.len() >= 2, "{names:?}");
    let rect = h
        .get_by_role_and_label(Role::ListBoxOption, &names[1])
        .rect();
    probe.clear();
    // The right half of the entry is the back.
    click_at(
        &mut h,
        Pos2::new(rect.min.x + rect.width() * 0.75, rect.center().y),
    );
    assert_eq!(shown(&probe), vec![(1, Side::Back)]);
    probe.clear();
    click_at(
        &mut h,
        Pos2::new(rect.min.x + rect.width() * 0.2, rect.center().y),
    );
    assert_eq!(shown(&probe), vec![(1, Side::Front)]);
}

#[test]
fn only_the_sheets_in_view_are_asked_for() {
    let (mut h, probe) = on_impose(recording("large-500-sheets"));
    h.run_steps(10);
    let asked = asked(&probe);
    assert!(
        !asked.is_empty() && asked.iter().all(|&i| i < 40),
        "of 500 sheets only the first screenful is asked for: {asked:?}"
    );
}

#[test]
fn every_sheet_in_view_is_asked_for_even_when_more_are_in_view_than_one_frame_may_ask() {
    // The limit of requests per frame is 4 in the tests: the sheets in view beyond the first
    // four have to come in the frames after it, not never.
    let (mut h, probe) = on_impose(recording("large-500-sheets"));
    h.run_steps(20);
    let in_view: Vec<u32> = sheets(&h)
        .iter()
        .filter_map(|name| name.strip_prefix("Sheet "))
        .filter_map(|rest| rest.split(' ').next()?.parse::<u32>().ok())
        .map(|number| number - 1)
        .collect();
    assert!(
        in_view.len() > 4,
        "the test needs more sheets in view: {in_view:?}"
    );
    let asked = asked(&probe);
    for index in &in_view {
        assert!(
            asked.contains(index),
            "sheet {index} was not asked for: {asked:?}"
        );
    }
}

#[test]
fn the_names_and_headers_are_german_in_the_german_interface() {
    let (mut h, _probe) = rig_on(recording("large-500-sheets"), Lang::De, Settings::default());
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "impose" })),
    );
    h.run_steps(10);
    h.get_by_role_and_label(Role::Button, "Mit Prüfmeldungen")
        .click();
    h.run_steps(4);
    assert_eq!(
        sheets(&h)[1],
        "Bogen 217 von 500, eine Warnung".to_owned(),
        "{:?}",
        sheets(&h)
    );
}

/// The accessible names of the headers of the groups: their buttons that end in a number of
/// sheets.
fn headers(h: &Harness<'static, Shell>) -> Vec<String> {
    h.query_all_by_role(Role::Button)
        .filter_map(|node| node.accesskit_node().label())
        .filter(|name| name.contains(" · "))
        .collect()
}

#[test]
fn a_group_is_headed_by_its_part_and_the_number_of_its_sheets() {
    let (mut h, _probe) = on_impose(recording("book-perfect-cover"));
    h.run_steps(6);
    h.get_by_role_and_label(Role::Button, "By part").click();
    h.run_steps(4);
    let names = headers(&h);
    assert!(
        names.iter().any(|name| name.starts_with("Umschlag · ")),
        "{names:?}"
    );
    assert!(
        names.iter().any(|name| name.starts_with("Inhalt · ")),
        "{names:?}"
    );
}

#[test]
fn the_headers_of_groups_by_layout_name_every_layout_without_another_panel_loading_it() {
    // The canvas asks only for the layout it shows, and the structure panel is a background tab
    // of the workspace: the strip asks for the layouts of its headers itself.
    let (mut h, probe) = on_impose(recording_with_layouts("book-perfect-cover"));
    h.run_steps(6);
    h.get_by_role_and_label(Role::Button, "By layout").click();
    h.run_steps(8);
    let asked_layouts = probe
        .requests()
        .into_iter()
        .filter(|request| {
            matches!(
                request,
                Request::GetSlice {
                    slice: Slice::Layout { .. },
                    ..
                }
            )
        })
        .count();
    assert!(
        asked_layouts >= 2,
        "the layouts were asked for: {asked_layouts}"
    );
    let names = headers(&h);
    for name in ["Layout 0", "Layout 1"] {
        assert!(
            names.iter().any(|header| header.starts_with(name)),
            "{name} is missing in {names:?}"
        );
    }
}

#[test]
fn a_folded_group_shows_only_its_header_and_opens_again() {
    let (mut h, _probe) = on_impose(recording("book-perfect-cover"));
    h.run_steps(6);
    h.get_by_role_and_label(Role::Button, "By part").click();
    h.run_steps(4);
    // The cover is the group of sheet 1.
    assert!(
        sheets(&h)[0].starts_with("Sheet 1 of 9"),
        "{:?}",
        sheets(&h)
    );
    let header = headers(&h).into_iter().next().expect("a header");
    h.get_by_role_and_label(Role::Button, &header).click();
    h.run_steps(4);
    assert!(
        sheets(&h)[0].starts_with("Sheet 2 of 9"),
        "the cover is folded away: {:?}",
        sheets(&h)
    );
    let header = headers(&h).into_iter().next().expect("a header");
    h.get_by_role_and_label(Role::Button, &header).click();
    h.run_steps(4);
    assert!(
        sheets(&h)[0].starts_with("Sheet 1 of 9"),
        "{:?}",
        sheets(&h)
    );
}

#[test]
fn a_jump_to_a_sheet_of_a_folded_group_opens_the_group_and_focuses_the_sheet() {
    let (mut h, _probe) = on_impose(recording("book-perfect-cover"));
    h.run_steps(6);
    h.get_by_role_and_label(Role::Button, "By part").click();
    h.run_steps(4);
    let header = headers(&h).into_iter().next().expect("a header");
    h.get_by_role_and_label(Role::Button, &header).click();
    h.run_steps(4);
    assert!(
        sheets(&h)[0].starts_with("Sheet 2 of 9"),
        "the cover is folded away: {:?}",
        sheets(&h)
    );
    // Sheet 1 lies in the folded group: the jump opens the group instead of waiting for a cell
    // that is not drawn.
    jump_to(&mut h, "1");
    let focused = h
        .query_all_by_role(Role::ListBoxOption)
        .filter(|node| node.accesskit_node().is_focused())
        .filter_map(|node| node.accesskit_node().label())
        .collect::<Vec<_>>();
    assert!(
        focused.iter().any(|name| name.starts_with("Sheet 1 of 9")),
        "{focused:?} of {:?}",
        sheets(&h)
    );
}

#[test]
fn without_a_filter_the_page_keys_change_the_view_as_the_sheet_commands_do() {
    let (mut h, probe) = on_impose(recording_with_layout("booklet-saddle-16"));
    h.run_steps(6);
    let names = sheets(&h);
    h.get_by_role_and_label(Role::ListBoxOption, &names[0])
        .focus();
    h.run_steps(3);
    probe.clear();
    h.key_press(Key::PageDown);
    h.run_steps(4);
    assert!(
        probe.requests().iter().any(|request| matches!(
            request,
            Request::UpdateView {
                change: ViewChange::StepSheet { delta: 1 },
                ..
            }
        )),
        "{:?}",
        probe.requests()
    );
    probe.clear();
    h.key_press(Key::End);
    h.run_steps(4);
    assert!(
        probe.requests().iter().any(|request| matches!(
            request,
            Request::UpdateView {
                change: ViewChange::LastSheet,
                ..
            }
        )),
        "{:?}",
        probe.requests()
    );
}

#[test]
fn a_click_with_ctrl_picks_a_sheet_without_showing_it() {
    let (mut h, probe) = on_impose(recording("booklet-saddle-16"));
    h.run_steps(6);
    let names = sheets(&h);
    let rect = h
        .get_by_role_and_label(Role::ListBoxOption, &names[1])
        .rect();
    probe.clear();
    click_with(&mut h, rect.center(), Modifiers::COMMAND);
    assert!(shown(&probe).is_empty(), "{:?}", probe.requests());
}

#[test]
fn ctrl_g_takes_the_focus_to_the_jump_field() {
    let (mut h, _probe) = on_impose(recording("booklet-saddle-16"));
    h.run_steps(6);
    let names = sheets(&h);
    h.get_by_role_and_label(Role::ListBoxOption, &names[0])
        .focus();
    h.run_steps(3);
    h.key_press_modifiers(Modifiers::COMMAND, Key::G);
    h.run_steps(4);
    assert!(
        h.get_by_role_and_label(Role::TextInput, "Sheet number")
            .accesskit_node()
            .is_focused()
    );
}
