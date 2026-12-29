// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the frame of the shell with recordings of the session (`shell.md` 14).

use std::path::Path;
use std::time::Instant;

use egui::{Role, Vec2, accesskit::Toggled};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use spork_i18n::Lang;
use spork_model::AssetKind;
use spork_session::{
    DocId, DocumentInfo, Exchange, MockSession, Recording, Request, Response, SessionClient, Slice,
    SliceData, TaskId, TaskSpec,
};

use super::*;
use crate::commands::menu_model::{CommandItem, Item};

pub(super) fn recording(name: &str) -> Recording {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures/mock-session")
        .join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path).expect("a recording");
    serde_json::from_str(&text).expect("a recording")
}

/// A document of the list of documents.
pub(super) fn doc(n: u64, path: Option<&str>, dirty: bool, read_only: bool) -> Value {
    json!({
        "doc": n,
        "job_id": "00000000-0000-0000-0000-000050000009",
        "name": "Job",
        "path": path,
        "dirty": dirty,
        "read_only": read_only,
        "revision": 1,
    })
}

/// A shell on a recording of `fixtures/mock-session`, with these documents open. The recordings
/// start after a job was opened, so the list of documents is added to them.
fn shell_with(name: &str, docs: &[Value], lang: Lang) -> Shell {
    shell_from(recording(name), docs, lang)
}

pub(super) fn shell_from(rec: Recording, docs: &[Value], lang: Lang) -> Shell {
    shell_in(rec, docs, lang, None)
}

/// The same with a configuration folder, where the workspaces are kept.
pub(super) fn shell_in(rec: Recording, docs: &[Value], lang: Lang, config: Option<&Path>) -> Shell {
    let client = MockSession::new(with_lists(rec, docs));
    shell_on(Box::new(client), lang, config)
}

/// `rec` with the list of documents and the list of tasks the shell asks for at the start.
pub(super) fn with_lists(mut rec: Recording, docs: &[Value]) -> Recording {
    rec.exchanges
        .retain(|e| !matches!(e.request, Request::ListDocuments | Request::ListTasks));
    let documents: Vec<DocumentInfo> = docs
        .iter()
        .map(|d| serde_json::from_value(d.clone()).expect("a document"))
        .collect();
    rec.exchanges.push(Exchange {
        request: Request::ListDocuments,
        result: Ok(Response::Documents { documents }),
        events: Vec::new(),
    });
    rec.exchanges.push(Exchange {
        request: Request::ListTasks,
        result: Ok(Response::Tasks { items: Vec::new() }),
        events: Vec::new(),
    });
    // The library panel of the start workspace lists the presses (its first tab); a recording
    // that has no such list answers with an empty one.
    let presses = Request::ListAssets {
        kind: AssetKind::Press,
        query: None,
        layer: None,
    };
    if !rec.exchanges.iter().any(|e| e.request == presses) {
        rec.exchanges.push(Exchange {
            request: presses,
            result: Ok(Response::Assets { items: Vec::new() }),
            events: Vec::new(),
        });
    }
    // The library panel of the start workspace shows the template gallery (`panels-core.md`
    // 12.1); a recording without the list answers with an empty one.
    if !rec
        .exchanges
        .iter()
        .any(|e| e.request == Request::ListTemplates)
    {
        rec.exchanges.push(Exchange {
            request: Request::ListTemplates,
            result: Ok(Response::Templates { items: Vec::new() }),
            events: Vec::new(),
        });
    }
    rec
}

/// A shell on any client of the session.
pub(super) fn shell_on(
    client: Box<dyn SessionClient + Send>,
    lang: Lang,
    config: Option<&Path>,
) -> Shell {
    let mut connection = Connection::new(client, Instant::now());
    connection.bootstrap();
    Shell::new(
        connection,
        Texts::new(lang),
        config.map(Path::to_path_buf),
        Os::Linux,
    )
}

/// The recording of `name` plus the answer for the layout slice of its first layout, which the
/// recordings do not contain: it is taken from their job slice.
pub(super) fn recording_with_layout(name: &str) -> Recording {
    let mut rec = recording(name);
    let (revision, layout) = rec
        .exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice {
                revision,
                data: SliceData::Job { job },
            }) if e.request
                == (Request::GetSlice {
                    doc: DocId(1),
                    slice: Slice::Job,
                }) =>
            {
                Some((*revision, job.layouts.iter().next()?.clone()))
            }
            _ => None,
        })
        .expect("the job slice with a layout");
    rec.exchanges.push(Exchange {
        request: Request::GetSlice {
            doc: DocId(1),
            slice: Slice::Layout { id: layout.id },
        },
        result: Ok(Response::Slice {
            revision,
            data: SliceData::Layout {
                layout: Box::new(layout),
            },
        }),
        events: Vec::new(),
    });
    rec
}

/// `recording` with the `layout` slice of every layout of the job slice (the recordings keep the
/// one the canvas asks for, if any): what the structure panel asks for.
pub(super) fn recording_with_layouts(name: &str) -> Recording {
    let mut rec = recording(name);
    let (revision, layouts) = rec
        .exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice {
                revision,
                data: SliceData::Job { job },
            }) if e.request
                == (Request::GetSlice {
                    doc: DocId(1),
                    slice: Slice::Job,
                }) =>
            {
                Some((*revision, job.layouts.iter().cloned().collect::<Vec<_>>()))
            }
            _ => None,
        })
        .expect("the job slice with layouts");
    for layout in layouts {
        let request = Request::GetSlice {
            doc: DocId(1),
            slice: Slice::Layout { id: layout.id },
        };
        if rec.exchanges.iter().any(|e| e.request == request) {
            continue;
        }
        rec.exchanges.push(Exchange {
            request,
            result: Ok(Response::Slice {
                revision,
                data: SliceData::Layout {
                    layout: Box::new(layout),
                },
            }),
            events: Vec::new(),
        });
    }
    rec
}

/// The recording of the booklet.
pub(super) fn booklet_recording() -> Recording {
    recording("booklet-saddle-16")
}

pub(super) fn booklet(lang: Lang) -> Shell {
    shell_with(
        "booklet-saddle-16",
        &[doc(1, Some("/jobs/booklet.spork"), false, false)],
        lang,
    )
}

/// A session without documents.
pub(super) fn nothing(lang: Lang) -> Shell {
    shell_with("empty", &[], lang)
}

pub(super) fn harness(shell: Shell, size: Vec2) -> Harness<'static, Shell> {
    let mut h = Harness::builder()
        .with_size(size)
        .with_context_setup(design::fonts::install)
        .build_ui_state(|ui, shell: &mut Shell| shell.ui(ui, &mut |_, _| {}), shell);
    h.run_steps(12);
    h
}

pub(super) fn wide() -> Vec2 {
    Vec2::new(1440.0, 900.0)
}

pub(super) fn toggled(h: &Harness<'static, Shell>, role: Role, label: &str) -> Option<Toggled> {
    h.get_by_role_and_label(role, label)
        .accesskit_node()
        .toggled()
}

/// The tab list of the workspaces: the docks have tabs of their own, with the names of panels
/// that are also the names of workspaces ("Pages", "Marks", "Output").
pub(super) fn workspace_list<'h>(h: &'h Harness<'static, Shell>) -> egui_kittest::Node<'h> {
    let name = match h.state().texts().lang() {
        Lang::De => "Arbeitsbereiche",
        Lang::En => "Workspaces",
    };
    h.get_by_role_and_label(Role::TabList, name)
}

/// Whether the tab of a workspace is the selected one.
pub(super) fn workspace_toggled(h: &Harness<'static, Shell>, label: &str) -> Option<Toggled> {
    workspace_list(h)
        .get_by_role_and_label(Role::Tab, label)
        .accesskit_node()
        .toggled()
}

#[test]
fn without_a_document_only_the_start_and_the_hot_folders_can_be_chosen() {
    let h = harness(nothing(Lang::En), wide());
    let list = workspace_list(&h);
    let tabs = list.query_all_by_role(Role::Tab).collect::<Vec<_>>();
    assert_eq!(tabs.len(), 7, "seven workspaces and no document");
    for tab in &tabs {
        let node = tab.accesskit_node();
        let label = node.label().unwrap_or_default();
        assert_eq!(
            node.is_disabled(),
            label != "Start" && label != "Automation",
            "{label}"
        );
    }
    assert_eq!(workspace_toggled(&h, "Start"), Some(Toggled::True));
    assert_eq!(h.state().active(), None);
}

#[test]
fn a_document_gets_a_tab_and_opens_in_the_impose_workspace() {
    let h = harness(booklet(Lang::En), wide());
    assert_eq!(workspace_toggled(&h, "Impose"), Some(Toggled::True));
    assert_eq!(workspace_toggled(&h, "Start"), Some(Toggled::False));
    // The name is the file name without its extension; one tab besides the seven workspaces.
    assert_eq!(toggled(&h, Role::Tab, "booklet"), Some(Toggled::True));
    assert_eq!(workspace_list(&h).query_all_by_role(Role::Tab).count(), 7);
    let jobs = h.state().texts().get("ui-documents");
    let jobs = h.get_by_role_and_label(Role::TabList, &jobs);
    assert_eq!(jobs.query_all_by_role(Role::Tab).count(), 1);
}

#[test]
fn a_document_without_a_file_is_untitled_and_the_marks_are_in_its_name() {
    let docs = [
        doc(1, None, true, false),
        doc(2, Some("/jobs/locked.spork"), false, true),
    ];
    let h = harness(shell_with("empty", &docs, Lang::En), wide());
    h.get_by_role_and_label(Role::Tab, "Untitled, unsaved changes");
    h.get_by_role_and_label(Role::Tab, "locked, read-only");
}

#[test]
fn every_document_keeps_its_own_workspace() {
    let docs = [
        doc(1, Some("/jobs/one.spork"), false, false),
        doc(2, Some("/jobs/two.spork"), false, false),
    ];
    let mut h = harness(shell_with("empty", &docs, Lang::En), wide());
    assert_eq!(h.state().active(), Some(DocId(1)));
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "marks" })),
    );
    h.run_steps(3);
    assert_eq!(workspace_toggled(&h, "Marks"), Some(Toggled::True));
    h.get_by_role_and_label(Role::Tab, "two").click();
    h.run_steps(3);
    assert_eq!(h.state().active(), Some(DocId(2)));
    assert_eq!(workspace_toggled(&h, "Impose"), Some(Toggled::True));
    h.get_by_role_and_label(Role::Tab, "one").click();
    h.run_steps(3);
    assert_eq!(workspace_toggled(&h, "Marks"), Some(Toggled::True));
}

#[test]
fn the_german_interface_uses_the_german_names() {
    let h = harness(booklet(Lang::De), wide());
    assert_eq!(workspace_toggled(&h, "Ausschießen"), Some(Toggled::True));
    h.get_by_role_and_label(Role::Button, "Rückgängig");
}

#[test]
fn the_nine_tools_are_toggles_and_the_active_one_is_marked() {
    let h = harness(booklet(Lang::En), wide());
    let names = [
        "Select",
        "Hand",
        "Zoom",
        "Assign page",
        "Transform slots",
        "Mark",
        "Guide",
        "Measure",
        "Text",
    ];
    for name in names {
        let state = toggled(&h, Role::Button, name);
        assert_eq!(
            state,
            Some(if name == "Select" {
                Toggled::True
            } else {
                Toggled::False
            }),
            "{name}"
        );
    }
    // The recording has an active layout but the free montage is not its generator.
    let transform = h.get_by_role_and_label(Role::Button, "Transform slots");
    assert!(transform.accesskit_node().is_disabled());
    let assign = h.get_by_role_and_label(Role::Button, "Assign page");
    assert!(!assign.accesskit_node().is_disabled());
}

#[test]
fn without_a_document_the_tools_are_greyed() {
    let h = harness(nothing(Lang::En), wide());
    for name in ["Select", "Hand", "Zoom", "Measure"] {
        let tool = h.get_by_role_and_label(Role::Button, name);
        assert!(tool.accesskit_node().is_disabled(), "{name}");
    }
}

#[test]
fn a_tool_button_asks_the_session_to_change_the_tool() {
    let mut h = harness(booklet(Lang::En), wide());
    h.get_by_role_and_label(Role::Button, "Hand").click();
    h.run_steps(6);
    // The recording has no tool change, so the session answers "not recorded": the request was
    // sent, and its failure is shown as a toast.
    let toast = h
        .state()
        .toasts()
        .items()
        .iter()
        .any(|t| t.text == "This request is not part of the recording.");
    assert!(toast, "{:?}", h.state().toasts().items());
}

#[test]
fn a_tool_the_job_cannot_use_any_more_is_replaced_by_the_select_tool() {
    // The layout data has to be there: the transform tool needs a manual layout, which the
    // booklet has not.
    let shell = shell_from(
        recording_with_layout("booklet-saddle-16"),
        &[doc(1, Some("/jobs/booklet.spork"), false, false)],
        Lang::En,
    );
    let mut h = harness(shell, wide());
    let doc = h.state().active().expect("a document is active");
    assert!(
        h.state().layout_data_of(doc),
        "the layout slice has arrived"
    );
    assert!(h.state().toasts().is_empty(), "nothing failed so far");
    h.state_mut()
        .connection
        .state_mut()
        .views
        .get_mut(&doc)
        .expect("the view of the document")
        .tool = spork_session::Tool::Transform;
    h.run_steps(6);
    // The recording has no tool change; its "not recorded" answer shows the request was sent.
    let sent = h
        .state()
        .toasts()
        .items()
        .iter()
        .any(|t| t.text == "This request is not part of the recording.");
    assert!(sent, "{:?}", h.state().toasts().items());
}

#[test]
fn a_tool_stays_while_the_layout_data_has_not_arrived() {
    // The standard recording has no layout slice, so the data never arrives: the shell cannot
    // tell whether the tool is usable and leaves it alone (no request, no toast).
    let mut h = harness(booklet(Lang::En), wide());
    let doc = h.state().active().expect("a document is active");
    assert!(!h.state().layout_data_of(doc));
    h.state_mut()
        .connection
        .state_mut()
        .views
        .get_mut(&doc)
        .expect("the view of the document")
        .tool = spork_session::Tool::Transform;
    h.run_steps(6);
    assert!(
        h.state().toasts().is_empty(),
        "{:?}",
        h.state().toasts().items()
    );
}

#[test]
fn the_search_field_opens_the_palette() {
    let mut h = harness(booklet(Lang::En), wide());
    assert!(!h.state().palette().is_open());
    h.get_by_role_and_label(Role::Button, "Search or command …")
        .click();
    h.run_steps(3);
    assert!(h.state().palette().is_open());
}

#[test]
fn the_job_actions_follow_the_state_of_the_job() {
    let h = harness(booklet(Lang::En), wide());
    // Nothing to undo in a fresh recording; the job can be exported.
    assert!(
        h.get_by_role_and_label(Role::Button, "Undo")
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        h.get_by_role_and_label(Role::Button, "Redo")
            .accesskit_node()
            .is_disabled()
    );
    let export = h.get_by_role_and_label(Role::Button, "Export");
    assert!(!export.accesskit_node().is_disabled());
}

#[test]
fn the_issues_badge_counts_errors_and_warnings() {
    let h = harness(
        shell_with(
            "issues",
            &[doc(1, Some("/jobs/issues.spork"), false, false)],
            Lang::En,
        ),
        wide(),
    );
    let issues = match h
        .state()
        .connection
        .state()
        .store_of(DocId(1))
        .and_then(|s| s.get(&Slice::Issues))
        .and_then(|e| e.data.as_ref())
    {
        Some(SliceData::Issues { issues, .. }) => issues.clone(),
        other => panic!("no findings: {other:?}"),
    };
    assert!(!issues.is_empty());
    let count = |s: Severity| issues.iter().filter(|i| i.severity == s).count();
    let name = format!(
        "{} errors, {} warnings, {} notes",
        count(Severity::Error),
        count(Severity::Warning),
        count(Severity::Info)
    );
    h.get_by_role_and_label(Role::Button, &name);
}

#[test]
fn the_status_bar_shows_the_figures_of_the_job() {
    let h = harness(booklet(Lang::En), wide());
    let stats = match h
        .state()
        .connection
        .state()
        .store_of(DocId(1))
        .and_then(|s| s.get(&Slice::Stats))
        .and_then(|e| e.data.as_ref())
    {
        Some(SliceData::Stats { stats }) => *stats,
        other => panic!("no figures: {other:?}"),
    };
    h.get_by_label(&format!("Forms {}", stats.plates));
    h.get_by_label(&format!("Usage {} %", (stats.utilization * 100.0).round()));
    h.get_by_label("Background tasks: No tasks");
}

#[test]
fn a_narrow_window_keeps_the_job_the_workspace_and_the_export() {
    // 1024 x 640 is the smallest window (`shell.md` 2.1).
    let h = harness(booklet(Lang::En), Vec2::new(1024.0, 640.0));
    h.get_by_role_and_label(Role::Tab, "booklet");
    h.get_by_role_and_label(Role::Tab, "Impose");
    h.get_by_role_and_label(Role::Button, "Export");
    h.get_by_role_and_label(Role::Button, "Search or command …");
}

#[test]
fn many_documents_go_under_more_and_the_active_one_stays() {
    let docs: Vec<Value> = (1..=14)
        .map(|n| {
            doc(
                n,
                Some(&format!("/jobs/a-rather-long-job-name-{n}.spork")),
                false,
                false,
            )
        })
        .collect();
    let mut h = harness(
        shell_with("empty", &docs, Lang::En),
        Vec2::new(1024.0, 640.0),
    );
    h.get_by_role_and_label(Role::Tab, "a-rather-long-job-name-1");
    assert!(
        h.query_by_role_and_label(Role::Tab, "a-rather-long-job-name-14")
            .is_none()
    );
    h.get_by_label("More").click();
    h.run_steps(3);
    h.get_by_label("a-rather-long-job-name-14").click();
    h.run_steps(4);
    assert_eq!(h.state().active(), Some(DocId(14)));
    h.get_by_role_and_label(Role::Tab, "a-rather-long-job-name-14");
}

#[test]
fn a_read_only_job_greys_what_changes_it() {
    let docs = [doc(1, Some("/jobs/locked.spork"), false, true)];
    let h = harness(shell_with("read-only", &docs, Lang::En), wide());
    h.get_by_role_and_label(Role::Tab, "locked, read-only");
    let facts = h.state().facts(&h.ctx);
    assert!(facts.read_only);
    // What changes the job is greyed with the reason "writable", whatever else it needs.
    let simplex = registry::get("sheet.work_style.simplex").unwrap();
    let ready = Facts {
        layout: true,
        ..facts
    };
    let failing = simplex.availability(&ready).expect_err("read-only");
    assert_eq!(failing.why(), "cmd-why-writable");
}

#[test]
fn a_failed_request_becomes_a_toast_with_its_text() {
    let mut h = harness(booklet(Lang::En), wide());
    h.state_mut().connection.send(Request::GetSettings);
    h.state_mut().connection.send(Request::ListTasks);
    // `get_settings` is recorded; a request that is not gives "not recorded".
    h.state_mut().connection.send(Request::Close {
        doc: DocId(9),
        discard: false,
    });
    h.run_steps(6);
    let texts: Vec<_> = h
        .state()
        .toasts()
        .items()
        .iter()
        .map(|t| t.text.clone())
        .collect();
    assert_eq!(texts, ["This request is not part of the recording."]);
    // The toast is on the screen as a live region and has a button to close it.
    h.get_by_label("This request is not part of the recording.");
    h.get_by_role_and_label(Role::Button, "Close message")
        .click();
    h.run_steps(3);
    assert!(h.state().toasts().is_empty());
}

#[test]
fn a_finished_export_is_a_toast_with_a_button_for_the_folder() {
    let docs = [doc(1, Some("/jobs/booklet.spork"), false, false)];
    let mut h = harness(shell_with("export", &docs, Lang::En), wide());
    let spec: TaskSpec =
        serde_json::from_value(json!({"kind": "export", "doc": 1, "dir": "/export/ausgabe"}))
            .expect("a task");
    h.state_mut().connection.start_task(spec);
    h.run_steps(8);
    let toast = h
        .state()
        .toasts()
        .items()
        .first()
        .cloned()
        .expect("a toast");
    assert_eq!(toast.kind, Kind::Success);
    assert_eq!(toast.text, "Export: 1 files");
    h.get_by_role_and_label(Role::Button, "Open folder");
    // The task panel lists it.
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": "tasks" })),
    );
    h.run_steps(4);
    assert!(h.query_by_label("No background tasks").is_none());
    h.get_by_label("Remove finished");
}

/// The node lies inside the window.
fn inside(h: &Harness<'static, Shell>, size: Vec2, role: Role, label: &str) {
    let node = h.get_by_role_and_label(role, label);
    let rect = node.rect();
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
    assert!(
        window.contains_rect(rect),
        "{label}: {rect:?} is not inside {window:?}"
    );
}

#[test]
fn at_200_percent_in_the_smallest_window_the_important_things_stay_reachable() {
    // 1024 x 640 at 200 % leaves 512 x 320 points (`shell.md` 14 no. 4).
    let size = Vec2::new(512.0, 320.0);
    let docs = [doc(1, Some("/jobs/issues.spork"), true, false)];
    let h = harness(shell_with("issues", &docs, Lang::En), size);
    inside(&h, size, Role::Tab, "issues, unsaved changes");
    inside(&h, size, Role::Tab, "Impose");
    inside(&h, size, Role::Button, "Export");
    inside(&h, size, Role::Button, "Search or command …");
    let badge = h
        .query_all_by_role(Role::Button)
        .find(|b| {
            b.accesskit_node()
                .label()
                .is_some_and(|l| l.contains("errors"))
        })
        .expect("the badge of the findings");
    assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(badge.rect()));
}

#[test]
fn a_menu_that_does_not_fit_collapses_under_one_button_left_of_the_window_buttons() {
    let size = Vec2::new(512.0, 320.0);
    let h = harness(booklet(Lang::En), size);
    let menu = h.get_by_role_and_label(Role::Button, "Menu");
    let minimize = h.get_by_role_and_label(Role::Button, "Minimize");
    assert!(menu.rect().max.x <= minimize.rect().min.x);
    assert!(h.query_by_role_and_label(Role::Button, "File").is_none());
    // The titles of the bar stay available where there is room.
    let h = harness(booklet(Lang::En), wide());
    h.get_by_role_and_label(Role::Button, "File");
    assert!(h.query_by_role_and_label(Role::Button, "Menu").is_none());
}

#[test]
fn a_low_window_keeps_the_first_tools_in_view_and_scrolls_the_rest() {
    let size = Vec2::new(512.0, 320.0);
    let h = harness(booklet(Lang::En), size);
    inside(&h, size, Role::Button, "Select");
    // The column clips what does not fit; its last tool is still part of the tree.
    h.get_by_role_and_label(Role::Button, "Text");
}

#[test]
fn the_window_buttons_have_names_and_the_close_button_quits() {
    let mut h = harness(booklet(Lang::En), wide());
    h.get_by_role_and_label(Role::Button, "Minimize");
    h.get_by_role_and_label(Role::Button, "Maximize");
    h.get_by_role_and_label(Role::Button, "Close");
    let close = h.get_by_role_and_label(Role::Button, "Close");
    assert!(close.rect().max.x > wide().x - 60.0, "at the right edge");
    close.click();
    h.run_steps(2);
    // The command asked the window to close; the shell resets its flag in the same frame.
    assert!(!h.state().quit_requested());
}

#[test]
fn the_shortcuts_of_the_keymap_work_in_the_shell() {
    let mut h = harness(booklet(Lang::En), wide());
    // What a keyboard reports on Linux: Ctrl, which egui also counts as the command key.
    let ctrl = egui::Modifiers {
        ctrl: true,
        command: true,
        ..egui::Modifiers::NONE
    };
    h.key_press_modifiers(ctrl, egui::Key::K);
    h.run_steps(3);
    assert!(h.state().palette().is_open());
}

#[test]
fn a_refused_shortcut_says_why_in_a_toast() {
    let mut h = harness(nothing(Lang::En), wide());
    // `help.whats_new` is not available yet; the toast says so.
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, &Invocation::new("help.whats_new"));
    h.run_steps(3);
    let texts: Vec<_> = h
        .state()
        .toasts()
        .items()
        .iter()
        .map(|t| t.text.clone())
        .collect();
    assert_eq!(texts, [Texts::new(Lang::En).get("cmd-why-not-yet")]);
}

#[test]
fn a_running_export_shows_its_progress_and_can_be_cancelled() {
    let docs = [doc(1, Some("/jobs/booklet.spork"), false, false)];
    let mut h = harness(shell_with("export", &docs, Lang::En), wide());
    let spec: TaskSpec =
        serde_json::from_value(json!({"kind": "export", "doc": 1, "dir": "/export/ausgabe"}))
            .expect("a task");
    {
        let tasks = &mut h.state_mut().connection.state_mut().tasks;
        tasks.started(TaskId(40), spec);
        tasks.progress(TaskId(40), 45, 100, "task-step-export");
    }
    h.run_steps(3);
    h.get_by_label("Export 45 %");
    h.get_by_label("Background tasks: Export 45 %");
    h.get_by_role_and_label(Role::Button, "Cancel export")
        .click();
    h.run_steps(4);
    // `cancel_task` is not in the recording, so the session says so; the request was sent.
    let toast = h
        .state()
        .toasts()
        .items()
        .iter()
        .any(|t| t.text == "This request is not part of the recording.");
    assert!(toast);
}

#[test]
fn the_task_panel_lists_running_and_finished_tasks() {
    let docs = [doc(1, Some("/jobs/booklet.spork"), false, false)];
    let mut h = harness(shell_with("export", &docs, Lang::En), wide());
    let spec: TaskSpec =
        serde_json::from_value(json!({"kind": "export", "doc": 1, "dir": "/export/ausgabe"}))
            .expect("a task");
    {
        let tasks = &mut h.state_mut().connection.state_mut().tasks;
        tasks.started(TaskId(40), spec.clone());
        tasks.progress(TaskId(40), 10, 100, "task-step-export");
        tasks.started(TaskId(41), spec);
        tasks.finished(
            TaskId(41),
            spork_session::TaskOutcome::Done {
                files: vec!["/export/ausgabe/bogen.pdf".to_owned()],
                issues: Vec::new(),
                result: None,
            },
        );
    }
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": "tasks" })),
    );
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "Cancel");
    h.get_by_role_and_label(Role::Button, "Open");
    h.get_by_role_and_label(Role::Button, "Show in folder");
    h.get_by_label("Writing files");
    h.get_by_role_and_label(Role::Button, "Remove finished")
        .click();
    h.run_steps(3);
    assert_eq!(h.state().connection.state().tasks.ordered().len(), 1);
}

#[test]
fn a_tool_is_not_replaced_while_the_layout_data_is_on_its_way() {
    use crate::commands::condition::GenKind;
    use spork_session::Tool;
    // The transform tool needs a manual layout. Without the layout data the generator is unknown
    // and the tool only looks unusable.
    let unknown = Facts {
        doc: true,
        layout: true,
        ..Facts::default()
    };
    assert!(!must_replace(Tool::Transform, &unknown, true));
    assert!(must_replace(Tool::Transform, &unknown, false));
    // With the data the answer is the real one.
    let manual = Facts {
        generator: Some(GenKind::Manual),
        ..unknown.clone()
    };
    assert!(!must_replace(Tool::Transform, &manual, false));
    let stepped = Facts {
        generator: Some(GenKind::StepRepeat),
        ..unknown
    };
    assert!(must_replace(Tool::Transform, &stepped, false));
    // A tool that needs no layout data is never replaced for the lack of it.
    assert!(!must_replace(Tool::Select, &Facts::default(), true));
}

#[test]
fn task_kinds_are_named_from_the_loaded_texts() {
    let texts = Texts::new(Lang::De);
    assert_eq!(task_kind_key(&texts, "export"), "task-kind-export");
    assert_eq!(
        task_kind_key(&texts, "add_sources"),
        "task-kind-add-sources"
    );
    assert_eq!(
        task_kind_key(&texts, "preview_sheet"),
        "task-kind-preview-sheet"
    );
    assert_eq!(task_kind_key(&texts, "no-such-kind"), "task-kind-other");
}

#[test]
fn delete_in_the_task_panel_cancels_the_selected_task_and_is_not_a_shortcut() {
    let docs = [doc(1, Some("/jobs/booklet.spork"), false, false)];
    let mut h = harness(shell_with("export", &docs, Lang::En), wide());
    let spec: TaskSpec =
        serde_json::from_value(json!({"kind": "export", "doc": 1, "dir": "/export/ausgabe"}))
            .expect("a task");
    {
        let tasks = &mut h.state_mut().connection.state_mut().tasks;
        tasks.started(TaskId(40), spec);
        tasks.progress(TaskId(40), 45, 100, "task-step-export");
    }
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": "tasks" })),
    );
    h.run_steps(4);
    h.get_by_role_and_label(Role::ListItem, "Export, booklet")
        .click();
    h.run_steps(3);
    h.key_press(egui::Key::Delete);
    h.run_steps(4);
    let texts: Vec<_> = h
        .state()
        .toasts()
        .items()
        .iter()
        .map(|t| t.text.clone())
        .collect();
    // `cancel_task` is not in the recording, so the session says so: the panel got the key and
    // sent the request. The shortcut `edit.delete` would have said "not yet available" instead.
    assert!(
        texts
            .iter()
            .any(|t| t == "This request is not part of the recording."),
        "{texts:?}"
    );
    assert!(
        !texts.contains(&Texts::new(Lang::En).get("cmd-why-not-yet")),
        "{texts:?}"
    );
}

#[test]
fn the_search_field_of_the_palette_is_no_text_focus_for_its_commands() {
    use crate::commands::{dispatch, registry};
    let mut h = harness(booklet(Lang::En), wide());
    h.state_mut().palette.open();
    h.run_steps(4);
    let ctx = h.ctx.clone();
    assert!(
        ctx.egui_wants_keyboard_input(),
        "the search field has the focus"
    );
    let facts = h.state().facts(&ctx);
    assert!(!facts.text_focus);
    for id in ["tool.hand", "sheet.flip"] {
        let spec = registry::get(id).expect("a command");
        assert!(dispatch::status(spec, &facts).is_ok(), "{id}");
    }
}

/// Scrolls the low task panel down with the mouse wheel: its list is taller than the panel.
fn wheel_down(h: &mut Harness<'static, Shell>) {
    h.hover_at(egui::pos2(300.0, 800.0));
    h.run_steps(1);
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -300.0),
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    });
    h.run_steps(3);
}

#[test]
fn every_file_of_a_task_can_be_reached_in_the_task_panel() {
    let docs = [doc(1, Some("/jobs/booklet.spork"), false, false)];
    // The bottom dock takes a share of the height: a tall window shows the five rows.
    let mut h = harness(
        shell_with("export", &docs, Lang::En),
        Vec2::new(1440.0, 2400.0),
    );
    let spec: TaskSpec =
        serde_json::from_value(json!({"kind": "export", "doc": 1, "dir": "/export/ausgabe"}))
            .expect("a task");
    {
        let tasks = &mut h.state_mut().connection.state_mut().tasks;
        tasks.started(TaskId(50), spec);
        tasks.finished(
            TaskId(50),
            spork_session::TaskOutcome::Done {
                files: (1..=5)
                    .map(|n| format!("/export/ausgabe/bogen-{n}.pdf"))
                    .collect(),
                issues: Vec::new(),
                result: None,
            },
        );
    }
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": "tasks" })),
    );
    h.run_steps(4);
    let opens =
        |h: &Harness<'static, Shell>| h.query_all_by_role_and_label(Role::Button, "Open").count();
    // The list starts with three files and says how many there are.
    h.get_by_label("5 files");
    assert_eq!(opens(&h), 3);
    h.get_by_label("bogen-3.pdf");
    assert!(h.query_by_label("bogen-4.pdf").is_none());
    wheel_down(&mut h);
    h.get_by_role_and_label(Role::Button, "Show all 5 files")
        .click();
    h.run_steps(3);
    assert_eq!(opens(&h), 5);
    h.get_by_label("bogen-5.pdf");
    wheel_down(&mut h);
    h.get_by_role_and_label(Role::Button, "Show fewer").click();
    h.run_steps(3);
    assert_eq!(opens(&h), 3);
}

#[test]
fn the_buttons_in_a_task_row_get_their_clicks() {
    let docs = [doc(1, Some("/jobs/booklet.spork"), false, false)];
    let mut h = harness(shell_with("export", &docs, Lang::En), wide());
    let spec: TaskSpec =
        serde_json::from_value(json!({"kind": "export", "doc": 1, "dir": "/export/ausgabe"}))
            .expect("a task");
    {
        let tasks = &mut h.state_mut().connection.state_mut().tasks;
        tasks.started(TaskId(60), spec);
        tasks.progress(TaskId(60), 20, 100, "task-step-export");
    }
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": "tasks" })),
    );
    h.run_steps(4);
    // The "Cancel" of the row, not the one of the status bar ("Cancel export").
    h.get_by_role_and_label(Role::Button, "Cancel").click();
    h.run_steps(4);
    // `cancel_task` is not in the recording: its answer shows the button got the click.
    let sent = h
        .state()
        .toasts()
        .items()
        .iter()
        .any(|t| t.text == "This request is not part of the recording.");
    assert!(sent, "{:?}", h.state().toasts().items());
}

/// The menus of the frame, as the menu bar of the system takes them.
fn native_menus(h: &mut Harness<'static, Shell>) -> Native {
    h.run_steps(2);
    h.state_mut()
        .take_native_menus()
        .expect("the shell hands its menus over")
}

#[test]
fn without_a_menu_bar_of_the_system_the_window_has_a_title_row_and_keeps_its_menus() {
    let mut h = harness(booklet(Lang::En), wide());
    assert!(h.state().areas().present().contains(&Area::Title));
    h.run_steps(2);
    assert!(h.state_mut().take_native_menus().is_none());
}

#[test]
fn with_the_menu_bar_of_the_system_the_title_row_is_left_out() {
    let mut shell = booklet(Lang::En);
    shell.set_native_menu(true);
    let h = harness(shell, wide());
    let areas = h.state().areas().present();
    assert!(!areas.contains(&Area::Title), "{areas:?}");
    assert!(areas.contains(&Area::Documents), "{areas:?}");
    // The egui menu bar is not drawn either.
    assert!(h.query_by_label("File").is_none());
}

#[test]
fn the_window_draws_its_own_menu_bar_again_when_the_system_cannot() {
    let mut shell = booklet(Lang::En);
    shell.set_native_menu(true);
    let mut h = harness(shell, wide());
    assert!(!h.state().areas().present().contains(&Area::Title));
    h.state_mut().set_native_menu(false);
    h.run_steps(3);
    assert!(h.state().areas().present().contains(&Area::Title));
    h.get_by_role_and_label(Role::Button, "File");
}

#[test]
fn the_shell_hands_over_the_menus_of_the_job_with_what_can_run() {
    let mut shell = booklet(Lang::En);
    shell.set_native_menu(true);
    let mut h = harness(shell, wide());
    let menus = native_menus(&mut h);
    let titles: Vec<_> = menus.menus.iter().map(|m| m.title.as_str()).collect();
    assert_eq!(titles.first(), Some(&"File"));
    assert_eq!(titles.last(), Some(&"Help"));
    let app: Vec<_> = menus.app.iter().map(|c| c.id).collect();
    assert_eq!(app, ["help.about", "file.settings", "file.quit"]);
    let quit = menus.app.iter().find(|c| c.id == "file.quit").unwrap();
    assert!(quit.enabled);
    // The chord of the keymap is what the application menu shows and what its item reads.
    assert_eq!(quit.shortcut.as_deref(), Some("Ctrl+Q"));
    assert_eq!(quit.accelerator.as_deref(), Some("Cmd+Q"));
    let about = menus.app.iter().find(|c| c.id == "help.about").unwrap();
    assert_eq!(about.accelerator, None);
}

#[test]
fn the_menus_follow_the_state_of_the_job() {
    // With a document the job menu has what a start without a document greys out.
    let enabled = |shell: Shell| {
        let mut shell = shell;
        shell.set_native_menu(true);
        let mut h = harness(shell, wide());
        let menus = native_menus(&mut h);
        let mut found = Vec::new();
        for top in &menus.menus {
            collect_commands(&top.items, &mut found);
        }
        found
            .into_iter()
            .filter(|c| c.enabled)
            .map(|c| c.id)
            .collect::<std::collections::BTreeSet<_>>()
    };
    let with = enabled(booklet(Lang::En));
    let without = enabled(nothing(Lang::En));
    assert!(with.len() > without.len(), "{with:?} {without:?}");
    assert!(with.contains("sheet.flip"), "{with:?}");
    assert!(!without.contains("sheet.flip"), "{without:?}");
}

fn collect_commands<'a>(items: &'a [Item], out: &mut Vec<&'a CommandItem>) {
    for item in items {
        match item {
            Item::Command(c) => out.push(c),
            Item::Submenu { items, .. } => collect_commands(items, out),
            Item::Placeholder(_) | Item::Separator => {}
        }
    }
}

#[test]
fn a_command_chosen_in_the_menu_bar_of_the_system_runs_in_the_next_frame() {
    let mut shell = booklet(Lang::En);
    shell.set_native_menu(true);
    let mut h = harness(shell, wide());
    assert_eq!(workspace_toggled(&h, "Impose"), Some(Toggled::True));
    let ctx = h.ctx.clone();
    h.state_mut().run_native(
        &ctx,
        [Invocation::with(
            "window.workspace",
            json!({ "id": "marks" }),
        )],
    );
    h.run_steps(3);
    assert_eq!(workspace_toggled(&h, "Marks"), Some(Toggled::True));
    // It ran once.
    h.run_steps(3);
    assert_eq!(workspace_toggled(&h, "Marks"), Some(Toggled::True));
}

#[test]
fn the_canvas_draws_the_sheet_of_the_active_document() {
    let shell = shell_from(
        recording_with_layout("booklet-saddle-16"),
        &[doc(1, Some("/jobs/booklet.spork"), false, false)],
        Lang::En,
    );
    let h = harness(shell, wide());
    let shell = h.state();
    assert_eq!(shell.active(), Some(DocId(1)));
    let canvas = shell
        .canvases
        .get(&(None, DocId(1)))
        .expect("the window has a canvas for the document");
    // The scenes were built once, not in every frame.
    assert_eq!(canvas.scenes.builds(), 1);
    assert!(
        canvas.viewport.is_some(),
        "the sheet is fitted into the area"
    );
    // The status bar shows the zoom of the view.
    let zoom = shell.canvas.zoom.expect("a zoom");
    assert!((0.05..8.0).contains(&zoom), "{zoom}");
}

#[test]
fn a_zoom_command_moves_the_viewport_of_the_window_that_got_it() {
    let shell = shell_from(
        recording_with_layout("booklet-saddle-16"),
        &[doc(1, Some("/jobs/booklet.spork"), false, false)],
        Lang::En,
    );
    let mut h = harness(shell, wide());
    let before = h.state().canvas.zoom.unwrap();
    h.state_mut()
        .canvases
        .get_mut(&(None, DocId(1)))
        .unwrap()
        .apply(canvas::Change::Zoom(canvas::Zoom::In));
    h.run_steps(2);
    let after = h.state().canvas.zoom.unwrap();
    assert!(after > before, "{before} -> {after}");
    h.state_mut()
        .canvases
        .get_mut(&(None, DocId(1)))
        .unwrap()
        .apply(canvas::Change::Zoom(canvas::Zoom::Fit));
    h.run_steps(2);
    assert!((h.state().canvas.zoom.unwrap() - before).abs() < 1e-3);
}
