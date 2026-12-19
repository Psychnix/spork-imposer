// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the findings panel in the shell (`docs/specs/ui/panels-core.md` 8.8): where
//! "Go to" leads, what "Fix" opens and sends, the severity of a code from the context menu, a
//! place that is gone, and the announcements of the live region.

use egui::{Key, Modifiers, Role, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use spork_geom::Side;
use spork_i18n::Lang;
use spork_model::layout::SlotKey;
use spork_model::{Issue, IssueCode, IssueLoc, LayoutId, PageId, PropertyPath, SourceId};
use spork_session::{
    Command, HistoryItem, Label, Recording, Request, SelectionItem, Settings, SeverityOverride,
    Slice, SliceData, ViewChange,
};

use super::inspector_panel_tests::with_issues;
use super::menu_tests::select;
use super::settings_tests::{Probe, rig_on};
use super::tests::recording_with_layouts;
use super::*;

fn id(n: u128) -> uuid::Uuid {
    uuid::Uuid::from_u128(n)
}

/// The shell of a recording on the workspace "Impose" with the findings panel in front, tall
/// enough for every finding of the recording `issues` to be drawn.
fn on_findings(rec: Recording) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    h.set_size(vec2(1440.0, 3200.0));
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "impose" })),
    );
    h.run_steps(6);
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": "issues" })),
    );
    h.run_steps(10);
    probe.clear();
    (h, probe)
}

/// The accessible names of the findings in the list.
fn findings(h: &Harness<'static, Shell>) -> Vec<String> {
    h.query_all_by_role(Role::ListItem)
        .filter_map(|node| node.accesskit_node().label())
        .filter(|label| {
            ["Error: ", "Warning: ", "Hint: "]
                .iter()
                .any(|s| label.starts_with(s))
        })
        .collect()
}

/// The finding whose accessible name has `start` and then `part`.
fn finding(h: &Harness<'static, Shell>, start: &str, part: &str) -> String {
    findings(h)
        .into_iter()
        .find(|label| label.starts_with(start) && label.contains(part))
        .unwrap_or_else(|| panic!("no finding {start} … {part} in {:?}", findings(h)))
}

/// Gives the keyboard to a finding and presses `key` with `modifiers`.
fn press_on(h: &mut Harness<'static, Shell>, label: &str, modifiers: Modifiers, key: Key) {
    h.get_by_role_and_label(Role::ListItem, label).focus();
    h.run_steps(3);
    h.key_press_modifiers(modifiers, key);
    h.run_steps(6);
}

fn views(probe: &Probe) -> Vec<ViewChange> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::UpdateView { change, .. } => Some(change),
            _ => None,
        })
        .collect()
}

fn selected(probe: &Probe) -> Vec<Vec<SelectionItem>> {
    views(probe)
        .into_iter()
        .filter_map(|change| match change {
            ViewChange::Select { items, .. } => Some(items),
            _ => None,
        })
        .collect()
}

fn shows(probe: &Probe) -> Vec<(LayoutId, u32, Side)> {
    views(probe)
        .into_iter()
        .filter_map(|change| match change {
            ViewChange::Show {
                layout,
                sheet,
                side,
            } => Some((layout, sheet, side)),
            _ => None,
        })
        .collect()
}

fn has(h: &Harness<'static, Shell>, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}

#[test]
fn go_to_a_missing_source_selects_it_and_a_page_without_bleed_is_located() {
    let (mut h, probe) = on_findings(recording_with_layouts("issues"));
    let missing = finding(&h, "Error: ", "The source file is missing.");
    press_on(&mut h, &missing, Modifiers::NONE, Key::Enter);
    assert_eq!(
        selected(&probe),
        vec![vec![SelectionItem::Source {
            id: SourceId(id(0x14))
        }]]
    );

    probe.clear();
    let bleed = finding(&h, "Warning: ", "The page has no bleed.");
    press_on(&mut h, &bleed, Modifiers::NONE, Key::Enter);
    let located: Vec<Vec<PageId>> = probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::LocatePages { pages, .. } => Some(pages),
            _ => None,
        })
        .collect();
    assert_eq!(
        located,
        vec![vec![PageId(id(0x3e8))]],
        "{:?}",
        probe.requests()
    );
    assert_eq!(
        selected(&probe),
        vec![vec![SelectionItem::Page {
            id: PageId(id(0x3e8))
        }]]
    );
}

#[test]
fn a_warning_on_the_back_of_sheet_three_shows_that_side_and_selects_the_slot() {
    let (mut h, probe) = on_findings(recording_with_layouts("issues"));
    let warning = finding(&h, "Warning: A slot extends", "Sheet 3");
    assert!(warning.contains("Back"), "{warning}");
    press_on(&mut h, &warning, Modifiers::NONE, Key::Enter);
    let book = LayoutId(id(0x65));
    assert_eq!(shows(&probe), vec![(book, 2, Side::Back)]);
    assert_eq!(
        selected(&probe),
        vec![vec![SelectionItem::Slot {
            layout: book,
            sheet: 2,
            slot: SlotKey {
                side: Side::Back,
                index: 0
            }
        }]]
    );
    // The inspector comes to the front.
    assert!(
        probe
            .requests()
            .iter()
            .all(|r| !matches!(r, Request::Undo { .. })),
        "a jump changes nothing"
    );
    assert!(has(&h, "Inspector"));
}

#[test]
fn fix_on_a_page_without_bleed_opens_its_bleed_and_the_button_generates_it() {
    let (mut h, probe) = on_findings(recording_with_layouts("issues"));
    let bleed = finding(&h, "Warning: ", "The page has no bleed.");
    press_on(&mut h, &bleed, Modifiers::COMMAND, Key::Enter);
    assert_eq!(
        selected(&probe),
        vec![vec![SelectionItem::Page {
            id: PageId(id(0x3e8))
        }]]
    );
    // The session takes the selection; the inspector shows the page with its bleed open.
    select(
        &mut h,
        &probe,
        vec![SelectionItem::Page {
            id: PageId(id(0x3e8)),
        }],
    );
    h.run_steps(6);
    probe.clear();
    h.get_by_role_and_label(Role::Button, "Generate bleed (mirror)")
        .click();
    h.run_steps(4);
    let writes: Vec<(PropertyPath, serde_json::Value)> = probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::Dispatch {
                command: Command::SetProperty { path, value },
                ..
            } => Some((path, value)),
            _ => None,
        })
        .collect();
    assert_eq!(writes.len(), 1, "{:?}", probe.requests());
    assert_eq!(writes[0].0.pointer, "/adjust/bleed_source");
    assert_eq!(writes[0].1["kind"], "generate");

    // The session keeps the step in the history; "Undo" takes it back.
    let step = HistoryItem {
        label: Label::new("cmd-pages-bleed-mirror"),
        commands: vec![Command::SetProperty {
            path: writes[0].0.clone(),
            value: writes[0].1.clone(),
        }],
    };
    let store = h.state_mut().connection.state_mut().store(DocId(1));
    let revision = store.highest_revision();
    store.apply(
        &Slice::History,
        Ok((
            revision,
            SliceData::History {
                items: vec![step],
                cursor: 1,
                dropped: 0,
            },
        )),
    );
    probe.clear();
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, &Invocation::new("edit.undo"));
    h.run_steps(3);
    assert!(
        probe
            .requests()
            .iter()
            .any(|r| matches!(r, Request::Undo { .. })),
        "{:?}",
        probe.requests()
    );
}

#[test]
fn off_from_the_context_menu_sends_the_override_with_the_settings() {
    let rec = with_issues(
        recording_with_layouts("issues"),
        vec![Issue::new(IssueCode::BlanksAdded, IssueLoc::Job)],
    );
    let (mut h, probe) = on_findings(rec);
    let blanks = finding(&h, "Hint: ", "Blank pages were added.");
    h.get_by_role_and_label(Role::ListItem, &blanks)
        .click_secondary();
    h.run_steps(3);
    h.get_by_label("Severity of I_BLANKS_ADDED").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::RadioButton, "Off").click();
    h.run_steps(4);
    let sent: Vec<Settings> = probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::SetSettings { settings } => Some(*settings),
            _ => None,
        })
        .collect();
    assert_eq!(sent.len(), 1, "{:?}", probe.requests());
    assert_eq!(
        sent[0].severity_overrides.get("I_BLANKS_ADDED"),
        Some(&SeverityOverride::Off)
    );
    assert_eq!(
        serde_json::to_value(&sent[0].severity_overrides).unwrap(),
        json!({ "I_BLANKS_ADDED": "off" })
    );
}

#[test]
fn a_place_that_is_gone_says_so_and_shows_nothing() {
    let rec = with_issues(
        recording_with_layouts("issues"),
        vec![Issue::new(
            IssueCode::SlotOutsidePrintable,
            IssueLoc::Slot {
                layout: LayoutId(id(0x99)),
                sheet: 0,
                slot: SlotKey {
                    side: Side::Front,
                    index: 0,
                },
            },
        )],
    );
    let (mut h, probe) = on_findings(rec);
    let before = crate::panels::issues::announcements(&h.ctx, DocId(1));
    let lost = finding(&h, "Warning: A slot extends", "Layout");
    press_on(&mut h, &lost, Modifiers::NONE, Key::Enter);
    assert!(has(&h, "This place no longer exists"));
    assert!(shows(&probe).is_empty(), "{:?}", probe.requests());
    assert!(selected(&probe).is_empty(), "{:?}", probe.requests());
    assert!(
        probe.requests().iter().any(|r| matches!(
            r,
            Request::GetSlice {
                slice: Slice::Issues,
                ..
            }
        )),
        "the panel asks for the findings again: {:?}",
        probe.requests()
    );
    assert_eq!(
        crate::panels::issues::announcements(&h.ctx, DocId(1)),
        before,
        "the list the panel asked for itself is not announced"
    );
}

#[test]
fn the_live_region_announces_once_per_new_imposition() {
    let (mut h, probe) = on_findings(recording_with_layouts("issues"));
    let count =
        |h: &Harness<'static, Shell>| crate::panels::issues::announcements(&h.ctx, DocId(1));
    assert_eq!(count(&h), 1, "the first list is announced");
    h.run_steps(10);
    assert_eq!(count(&h), 1, "frames alone say nothing");
    probe.imposed_changed(DocId(1), 1, Vec::new());
    h.run_steps(10);
    assert_eq!(count(&h), 2, "one announcement for the imposition");
    h.run_steps(10);
    assert_eq!(count(&h), 2);

    // `job.check` validates and announces the list once more, also when it stays the same.
    probe.clear();
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, &Invocation::new("job.check"));
    h.run_steps(10);
    assert!(
        probe
            .requests()
            .iter()
            .any(|r| matches!(r, Request::Validate { .. })),
        "{:?}",
        probe.requests()
    );
    assert_eq!(count(&h), 3);
}
