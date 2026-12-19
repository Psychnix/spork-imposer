// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the panels of the core group in the shell (`docs/specs/ui/panels-core.md` 2 and 3):
//! what they show of a recording and what they send to the session.

use egui::{Event, Key, Modifiers, PointerButton, Pos2, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use spork_i18n::Lang;
use spork_model::common::SourceId;
use spork_model::{Issue, IssueCode, IssueLoc, Severity};
use spork_session::{
    Exchange, Recording, Request, Response, SelectionItem, Settings, Slice, SliceData, TaskSpec,
};

use super::drop_tests::drop_files;
use super::menu_tests::selections;
use super::settings_tests::{Probe, rig_on, rig_read_only};
use super::tests::recording;
use super::window_tests::{popout_of, window_of};
use super::*;
use crate::panels::PanelId;
use crate::workspaces::dock;

/// The shell of a recording on the workspace "Pages", which holds the three panels.
pub(super) fn on_pages(rec: Recording) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    open_pages(&mut h);
    probe.clear();
    (h, probe)
}

pub(super) fn open_pages(h: &mut Harness<'static, Shell>) {
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "pages" })),
    );
    h.run_steps(10);
}

/// Two clicks in a row at `at`; the harness takes a quarter of a second for each frame, so the
/// time that makes two clicks a double click is widened.
pub(super) fn double_click(h: &mut Harness<'static, Shell>, at: Pos2) {
    h.ctx
        .options_mut(|o| o.input_options.max_double_click_delay = 2.0);
    h.event(Event::PointerMoved(at));
    h.run_steps(2);
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
    }
    h.run_steps(4);
}

pub(super) fn source(n: u128) -> SourceId {
    SourceId(uuid::Uuid::from_u128(n))
}

pub(super) fn started(probe: &Probe) -> Vec<TaskSpec> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::StartTask { task } => Some(*task),
            _ => None,
        })
        .collect()
}

/// The accessible name of a row of the sources table.
fn row(file: &str, state: &str, pages: u32, issues: &str) -> String {
    format!("{file}, {state}, {pages} pages, {issues}")
}

#[test]
fn the_sources_of_the_booklet_are_listed_with_their_state_and_pages() {
    let (h, _) = on_pages(recording("booklet-saddle-16"));
    h.get_by_role_and_label(Role::Row, &row("source.pdf", "✓ ok", 16, "no findings"));
    h.get_by_label("1 source · 16 pages");
}

#[test]
fn a_missing_source_shows_it_and_a_double_click_relinks_it() {
    let (mut h, probe) = on_pages(recording("issues"));
    h.get_by_label("3 sources · 47 pages · 1 missing");
    let name = row("fehlt.pdf", "✗ missing", 2, "1 findings");
    let at = h.get_by_role_and_label(Role::Row, &name).rect().center();
    double_click(&mut h, at);
    // There is no file dialog yet: the panel asks for the path in a field.
    h.get_by_role_and_label(Role::TextInput, "New file for fehlt.pdf")
        .focus();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, "New file for fehlt.pdf")
        .type_text("/new/fehlt.pdf");
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Relink").click();
    h.run_steps(4);
    assert_eq!(
        started(&probe),
        vec![TaskSpec::ReplaceSource {
            doc: DocId(1),
            source: source(0x14),
            file: "/new/fehlt.pdf".to_owned(),
            password: None,
            remember: Remember::Session,
        }]
    );
}

#[test]
fn two_files_dropped_on_the_empty_panel_are_added() {
    let (mut h, probe) = on_pages(recording("empty"));
    h.get_by_label("No sources yet. Drop a PDF or an image here or add sources.");
    // The pointer is over the panel on the left.
    h.event(Event::PointerMoved(Pos2::new(120.0, 300.0)));
    h.run_steps(2);
    drop_files(&mut h, &["/in/a.pdf", "/in/b.pdf"]);
    let tasks = started(&probe);
    assert_eq!(tasks.len(), 1, "{tasks:?}");
    let TaskSpec::AddSources { files, .. } = &tasks[0] else {
        panic!("{tasks:?}")
    };
    assert_eq!(files, &["/in/a.pdf".to_owned(), "/in/b.pdf".to_owned()]);
}

#[test]
fn in_a_read_only_job_adding_replacing_and_removing_are_greyed_but_showing_in_the_folder_is_not() {
    let (mut h, _) = rig_read_only(recording("read-only"));
    open_pages(&mut h);
    assert!(
        h.get_by_role_and_label(Role::Button, "Add sources")
            .accesskit_node()
            .is_disabled()
    );
    let name = row("source.pdf", "✓ ok", 16, "no findings");
    h.get_by_role_and_label(Role::Row, &name).click_secondary();
    h.run_steps(4);
    for greyed in ["Replace …", "Relink …", "Remove"] {
        assert!(
            h.get_by_label(greyed).accesskit_node().is_disabled(),
            "{greyed}"
        );
    }
    assert!(
        !h.get_by_label("Show in folder")
            .accesskit_node()
            .is_disabled()
    );
}

/// The accessible names of the rows of the sources table, in the order of the table.
fn row_names(h: &Harness<'static, Shell>) -> Vec<String> {
    h.query_all_by_role(Role::Row)
        .filter_map(|node| node.accesskit_node().label())
        .collect()
}

#[test]
fn the_arrow_keys_walk_down_the_rows_of_the_table_and_the_focus_goes_with_them() {
    let (mut h, probe) = on_pages(recording("issues"));
    let names = row_names(&h);
    assert_eq!(names.len(), 3, "{names:?}");
    h.get_by_role_and_label(Role::Row, &names[0]).focus();
    h.run_steps(2);
    probe.clear();
    for _ in 0..2 {
        h.key_press(Key::ArrowDown);
        h.run_steps(3);
    }
    let picked: Vec<Vec<SelectionItem>> = selections(&probe)
        .into_iter()
        .map(|(items, _)| items)
        .collect();
    assert_eq!(
        picked,
        vec![
            vec![SelectionItem::Source { id: source(0x14) }],
            vec![SelectionItem::Source { id: source(0x15) }],
        ],
        "the second key press goes on from the row the first one reached"
    );
}

/// The recording of the job with the findings, in which two of the three sources are protected.
fn two_protected() -> Recording {
    let mut rec = recording("issues");
    for exchange in &mut rec.exchanges {
        let Exchange {
            request:
                Request::GetSlice {
                    slice: Slice::Issues,
                    ..
                },
            result:
                Ok(Response::Slice {
                    data: SliceData::Issues { issues, hidden: 0 },
                    ..
                }),
            ..
        } = exchange
        else {
            continue;
        };
        for id in [0x14, 0x15] {
            issues.push(Issue::new(
                IssueCode::SourceEncrypted,
                IssueLoc::Source { id: source(id) },
            ));
        }
    }
    rec
}

#[test]
fn a_protected_source_asks_for_its_password_also_when_its_finding_is_only_a_warning() {
    // The settings make `E_SOURCE_ENCRYPTED` a warning: the session sends it so, the source still
    // needs its password.
    let mut rec = two_protected();
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Issues { issues, .. },
            ..
        }) = &mut exchange.result
        {
            for issue in issues.iter_mut() {
                if issue.code == IssueCode::SourceEncrypted {
                    issue.severity = Severity::Warning;
                }
            }
        }
    }
    let (h, _) = on_pages(rec);
    h.get_by_role_and_label(Role::PasswordInput, "Password for fehlt.pdf");
}

#[test]
fn what_is_typed_into_the_password_field_stays_when_two_sources_are_protected() {
    let (mut h, _) = on_pages(two_protected());
    // The first protected source of the table is asked first.
    let field = || (Role::PasswordInput, "Password for fehlt.pdf");
    h.get_by_role_and_label(field().0, field().1).focus();
    h.run_steps(2);
    h.get_by_role_and_label(field().0, field().1)
        .type_text("abc");
    h.run_steps(4);
    assert!(
        !h.get_by_role_and_label(Role::Button, "Open")
            .accesskit_node()
            .is_disabled(),
        "the text is still there: the button that sends it is enabled"
    );
}

#[test]
fn showing_the_pages_of_a_source_opens_the_pages_panel_when_it_is_not_there() {
    let (mut h, _) = rig_on(recording("issues"), Lang::En, Settings::default());
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "impose" })),
    );
    h.run_steps(10);
    {
        let workspace = h.state_mut().workspaces_mut().get_mut("impose").unwrap();
        dock::close(workspace, PanelId::Pages);
        dock::open(workspace, PanelId::Sources);
    }
    h.run_steps(4);
    assert!(!h.state().open_panels().contains(&PanelId::Pages));
    let name = row_names(&h)
        .into_iter()
        .find(|name| name.starts_with("source.pdf"))
        .expect("the row of the file that is there");
    let at = h.get_by_role_and_label(Role::Row, &name).rect().center();
    double_click(&mut h, at);
    assert!(
        h.state().open_panels().contains(&PanelId::Pages),
        "the pages of the source are shown, so the panel that shows them is there"
    );
}

#[test]
fn a_click_on_a_row_gives_it_the_keyboard_focus_so_the_arrow_keys_go_on_from_there() {
    let (mut h, probe) = on_pages(recording("issues"));
    let names = row_names(&h);
    assert_eq!(names.len(), 3, "{names:?}");
    // A click, not the focus of the accessibility tree: what a mouse does.
    h.get_by_role_and_label(Role::Row, &names[0]).click();
    h.run_steps(3);
    probe.clear();
    h.key_press(Key::ArrowDown);
    h.run_steps(3);
    let picked: Vec<Vec<SelectionItem>> = selections(&probe)
        .into_iter()
        .map(|(items, _)| items)
        .collect();
    assert_eq!(
        picked,
        vec![vec![SelectionItem::Source { id: source(0x14) }]],
        "the arrow key moves the selection to the next row"
    );
}

/// The recording of the job with the findings and the two protected sources, with so many more
/// sources that the table does not fit into a window.
fn crowded() -> Recording {
    let mut rec = two_protected();
    for exchange in &mut rec.exchanges {
        let Exchange {
            request:
                Request::GetSlice {
                    slice: Slice::Sources,
                    ..
                },
            result:
                Ok(Response::Slice {
                    data: SliceData::Sources { sources },
                    ..
                }),
            ..
        } = exchange
        else {
            continue;
        };
        let template = sources[0].clone();
        for n in 0..40_u128 {
            let mut more = template.clone();
            more.id = source(0x100 + n);
            more.path_abs = format!("/jobs/more-{n}.pdf");
            more.path_rel = None;
            sources.push(more);
        }
    }
    rec
}

#[test]
fn the_fields_below_the_table_stay_in_a_popout_that_the_table_would_fill() {
    let (h, _) = rig_on(crowded(), Lang::En, Settings::default());
    let mut shell = h.into_state();
    let key = popout_of(&mut shell, "pages", PanelId::Sources);
    let size = egui::vec2(720.0, 420.0);
    let mut h = window_of(shell, key, size);
    h.run_steps(8);
    let field = h.get_by_role_and_label(Role::PasswordInput, "Password for fehlt.pdf");
    let rect = field.rect();
    assert!(
        rect.max.y <= size.y,
        "the password field of a protected source is inside the window: {rect:?}"
    );
}
