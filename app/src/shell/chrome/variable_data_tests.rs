// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the panel "Variable Daten" in the shell (`docs/specs/ui/panels-domain.md` 3.8). The
//! tests 6 and 7 of the spec need the session requests PD5 and PD4, which do not exist yet.

use egui::{Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use spork_i18n::Lang;
use spork_session::{
    Command, DocId, Exchange, Recording, Request, Response, Settings, Slice, SliceData, TaskSpec,
};

use super::settings_tests::{Probe, rig_on};
use super::tests::recording;
use super::*;
use crate::panels::variable_data::model::PAGE;

/// The shell of a recording on the workspace "Impose" with the panel in front.
fn on_data(rec: Recording) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "impose" })),
    );
    h.run_steps(6);
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.panel", json!({ "panel": "variable_data" })),
    );
    h.run_steps(12);
    (h, probe)
}

/// Clicks a widget through the accessibility tree: the panel is small, and the widget may be
/// below its visible part.
fn click(h: &mut Harness<'static, Shell>, role: Role, label: &str) {
    h.get_by_role_and_label(role, label).click_accesskit();
    h.run_steps(4);
}

/// The commands the session got through `dispatch`, in order.
fn commands(probe: &Probe) -> Vec<Command> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::Dispatch { command, .. } => Some(command),
            _ => None,
        })
        .collect()
}

/// The tasks that were started.
fn started(probe: &Probe) -> Vec<TaskSpec> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::StartTask { task } => Some(*task),
            _ => None,
        })
        .collect()
}

/// The start of every request for records, in order.
fn asked_records(probe: &Probe) -> Vec<(u64, u32)> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::GetSlice {
                slice: Slice::Records { start, count },
                ..
            } => Some((start, count)),
            _ => None,
        })
        .collect()
}

fn set_property(command: &Command) -> Option<(&spork_model::EntityPath, &str, &serde_json::Value)> {
    match command {
        Command::SetProperty { path, value } => Some((&path.target, path.pointer.as_str(), value)),
        _ => None,
    }
}

/// `vdp-tickets` with a table of 10,000 records: every page of 20 is answered.
fn big_table() -> Recording {
    let mut rec = recording("vdp-tickets");
    rec.exchanges.retain(|e| {
        !matches!(
            e.request,
            Request::GetSlice {
                slice: Slice::Records { .. },
                ..
            }
        )
    });
    let fields = vec!["Name".to_owned(), "Ort".to_owned(), "Reihe".to_owned()];
    for page in 0..(10_000 / PAGE) {
        let start = page * PAGE;
        rec.exchanges.push(Exchange {
            request: Request::GetSlice {
                doc: DocId(1),
                slice: Slice::Records {
                    start,
                    count: PAGE as u32,
                },
            },
            result: Ok(Response::Slice {
                revision: 1,
                data: SliceData::Records {
                    fields: fields.clone(),
                    start,
                    records: (start..start + PAGE)
                        .map(|n| vec![format!("Name {n}"), format!("Ort {n}"), "A".to_owned()])
                        .collect(),
                    total: 10_000,
                },
            }),
            events: Vec::new(),
        });
    }
    rec
}

/// `vdp-tickets` whose records were not read yet: the session answers `no-data`.
fn not_opened() -> Recording {
    let mut rec = recording("vdp-tickets");
    for exchange in &mut rec.exchanges {
        if matches!(
            exchange.request,
            Request::GetSlice {
                slice: Slice::Records { .. },
                ..
            }
        ) {
            exchange.result = Err(spork_session::RpcError {
                code: "no-data".into(),
                message: "no data".into(),
                holder: None,
                missing: None,
            });
        }
    }
    rec
}

#[test]
fn data_empty_state() {
    let (mut h, probe) = on_data(recording("empty"));
    h.get_by_label("No data source.");
    // The same words in the other tabs.
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::new("job.data.preview"));
    h.run_steps(4);
    // The command needs a data source: the tab stays where it was.
    h.get_by_label("No data source.");
    probe.clear();
    // The command `job.data.source` asks the dialog; a file makes the data source and reads it.
    h.state().files.script.answer(Some("/in/tickets.csv"));
    click(&mut h, Role::Button, "Choose data source…");
    h.run_steps(6);
    let asked = h.state().files.script.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(
        asked[0].purpose,
        crate::shell::files::Purpose::DataFile { doc: DocId(1) }
    );
    assert_eq!(asked[0].kind, crate::shell::files::Kind::DataFile);
    let sent = commands(&probe);
    let [one] = &sent[..] else {
        panic!("one change: {sent:?}");
    };
    let (target, pointer, value) = set_property(one).expect("set_property");
    assert_eq!(target, &spork_model::EntityPath::Job);
    assert_eq!(pointer, "/data");
    assert_eq!(value["path_abs"], "/in/tickets.csv");
    assert_eq!(value["format"]["kind"], "delimited");
    assert_eq!(started(&probe), [TaskSpec::OpenData { doc: DocId(1) }]);
}

#[test]
fn a_spreadsheet_is_read_as_a_spreadsheet() {
    let (mut h, probe) = on_data(recording("empty"));
    probe.clear();
    h.state().files.script.answer(Some("/in/list.XLSX"));
    click(&mut h, Role::Button, "Choose data source…");
    h.run_steps(6);
    let sent = commands(&probe);
    let (_, _, value) = set_property(&sent[0]).expect("set_property");
    assert_eq!(value["format"]["kind"], "spreadsheet");
}

#[test]
fn a_cancelled_dialog_changes_nothing() {
    let (mut h, probe) = on_data(recording("empty"));
    probe.clear();
    h.state().files.script.answer(None);
    click(&mut h, Role::Button, "Choose data source…");
    h.run_steps(6);
    assert!(commands(&probe).is_empty());
    assert!(started(&probe).is_empty());
}

#[test]
fn data_source_fields() {
    let (mut h, probe) = on_data(recording("vdp-tickets"));
    // The file, its state, the format, the selection and the binding.
    h.get_by_label("/fixtures/mock-session/data/tickets.csv");
    h.get_by_label("open · 20 records · 3 fields");
    let delimiter = h.get_by_role_and_label(Role::ComboBox, "Delimiter");
    assert_eq!(delimiter.value().as_deref(), Some("automatic"));
    let encoding = h.get_by_role_and_label(Role::ComboBox, "Encoding");
    assert_eq!(encoding.value().as_deref(), Some("automatic"));
    h.get_by_role_and_label(Role::CheckBox, "The first line names the fields");
    let binding = h.get_by_role_and_label(Role::CheckBox, "Variable data · Layout 0");
    assert_eq!(
        binding.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True)
    );
    assert!(!binding.accesskit_node().is_disabled());
    probe.clear();
    // A new delimiter is written, and the data is read again once the session accepted it.
    click(&mut h, Role::ComboBox, "Delimiter");
    click(&mut h, Role::Button, "Semicolon");
    h.run_steps(4);
    let sent = commands(&probe);
    let [one] = &sent[..] else {
        panic!("one change: {sent:?}");
    };
    let (target, pointer, value) = set_property(one).expect("set_property");
    assert_eq!(target, &spork_model::EntityPath::Job);
    assert_eq!(pointer, "/data/format/delimiter");
    assert_eq!(value, &json!("semicolon"));
    let requests = probe.requests();
    let at = |wanted: &dyn Fn(&Request) -> bool| requests.iter().position(wanted);
    let set = at(&|r| matches!(r, Request::Dispatch { .. })).expect("the change");
    let open = at(&|r| matches!(r, Request::StartTask { .. })).expect("the task");
    assert!(set < open, "the task follows the change: {requests:?}");
    assert_eq!(started(&probe), [TaskSpec::OpenData { doc: DocId(1) }]);
}

#[test]
fn the_selection_is_written_when_the_field_is_left() {
    let (mut h, probe) = on_data(recording("vdp-tickets"));
    probe.clear();
    let count = h.get_by_role_and_label(Role::TextInput, "Count");
    count.focus();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, "Count")
        .type_text("5");
    h.run_steps(2);
    // Nothing is sent while the user is typing.
    assert!(commands(&probe).is_empty());
    h.key_press(Key::Enter);
    h.run_steps(6);
    let sent = commands(&probe);
    let [one] = &sent[..] else {
        panic!("one change: {sent:?}");
    };
    let (_, pointer, value) = set_property(one).expect("set_property");
    assert_eq!(pointer, "/data/count");
    assert_eq!(value, &json!(5));
    assert_eq!(started(&probe).len(), 1);
}

#[test]
fn what_was_typed_is_written_when_the_tab_is_changed() {
    let (mut h, probe) = on_data(recording("vdp-tickets"));
    probe.clear();
    h.get_by_role_and_label(Role::TextInput, "Count").focus();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, "Count")
        .type_text("5");
    h.run_steps(2);
    assert!(commands(&probe).is_empty());
    // The click on another tab takes the field away in the same frame: it never loses the
    // keyboard, and what was typed is sent all the same, once.
    click(&mut h, Role::Tab, "Records");
    h.run_steps(4);
    click(&mut h, Role::Tab, "Data source");
    h.run_steps(4);
    let sent = commands(&probe);
    let [one] = &sent[..] else {
        panic!("one change: {sent:?}");
    };
    let (_, pointer, value) = set_property(one).expect("set_property");
    assert_eq!(pointer, "/data/count");
    assert_eq!(value, &json!(5));
}

#[test]
fn the_binding_is_written_to_the_layout() {
    let (mut h, probe) = on_data(recording("vdp-tickets"));
    probe.clear();
    click(&mut h, Role::CheckBox, "Variable data · Layout 0");
    let sent = commands(&probe);
    let [one] = &sent[..] else {
        panic!("one change: {sent:?}");
    };
    let (target, pointer, value) = set_property(one).expect("set_property");
    assert!(matches!(target, spork_model::EntityPath::Layout { .. }));
    assert_eq!(pointer, "/variable_data");
    assert_eq!(value, &json!(false));
    // A change of the binding is not a change of the table.
    assert!(started(&probe).is_empty());
}

#[test]
fn records_virtualized() {
    let (mut h, probe) = on_data(big_table());
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::new("job.data.preview"));
    h.run_steps(12);
    // The first rows are there, and only the pages around them were asked for.
    h.get_by_label("Record 1: Name 0, Ort 0, A");
    let asked = asked_records(&probe);
    assert!(!asked.is_empty());
    for (start, count) in &asked {
        assert!(*count <= 1_000, "{count} records in one request");
        assert_eq!(start % PAGE, 0, "whole pages");
        assert!(*start < 5 * PAGE, "page at {start} is far from the view");
    }
    // The navigator tells the number of records.
    h.get_by_label("of 10000");
    // The last record: the table scrolls there and asks for the pages around it, not for those
    // in between.
    probe.clear();
    h.get_by_role_and_label(Role::Row, "Record 1: Name 0, Ort 0, A")
        .focus();
    h.run_steps(2);
    h.key_press(Key::End);
    h.run_steps(12);
    h.get_by_label("Record 10000: Name 9999, Ort 9999, A");
    let asked = asked_records(&probe);
    assert!(
        asked.iter().any(|(start, _)| *start == 9_980),
        "the last page: {asked:?}"
    );
    for (start, count) in &asked {
        assert!(*count <= 1_000);
        assert!(
            *start >= 10_000 - 5 * PAGE || *start == 0,
            "page at {start} is far from the view: {asked:?}"
        );
    }
}

#[test]
fn the_navigator_moves_to_a_row() {
    let (mut h, _probe) = on_data(big_table());
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::new("job.data.preview"));
    h.run_steps(12);
    click(&mut h, Role::Button, "Next record");
    let row = h.get_by_role_and_label(Role::Row, "Record 2: Name 1, Ort 1, A");
    assert!(row.accesskit_node().is_selected().unwrap_or(false));
    click(&mut h, Role::Button, "Previous record");
    let row = h.get_by_role_and_label(Role::Row, "Record 1: Name 0, Ort 0, A");
    assert!(row.accesskit_node().is_selected().unwrap_or(false));
}

#[test]
fn binding_disabled_for_signature() {
    let (h, _probe) = on_data(recording("booklet-saddle-16"));
    h.get_by_label("No data source.");
    let binding = h.get_by_role_and_label(Role::CheckBox, "Variable data · Layout 0");
    assert!(binding.accesskit_node().is_disabled());
    h.get_by_label("Only with cut and stack and continuous n-up.");
}

#[test]
fn field_usage() {
    let (mut h, _probe) = on_data(recording("vdp-tickets"));
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, &Invocation::new("job.data.fields"));
    h.run_steps(8);
    for field in ["Name", "Ort", "Reihe"] {
        h.get_by_role_and_label(Role::RowHeader, field);
    }
    h.get_by_label("Anna Berger");
    // The mark "Adresse" has `{data.Name}` and `{data.Ort}` in its template; nothing uses
    // `Reihe`.
    assert_eq!(h.query_all_by_label("Adresse").count(), 2);
    assert_eq!(h.query_all_by_label("–").count(), 1);
}

#[test]
fn a_text_mark_is_added_for_a_field() {
    let (mut h, probe) = on_data(recording("vdp-tickets"));
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, &Invocation::new("job.data.fields"));
    h.run_steps(8);
    probe.clear();
    click(&mut h, Role::Button, "Add a text mark for Reihe");
    let sent = commands(&probe);
    let Some(Command::AddMark { mark, .. }) = sent.first() else {
        panic!("a mark was added: {sent:?}");
    };
    let spork_model::marks::MarkDefRef::Inline { def } = &mark.def else {
        panic!("an inline mark");
    };
    assert!(crate::panels::variable_data::model::uses_field(
        def, "Reihe"
    ));
    assert_eq!(def.repeat, spork_model::marks::RepeatRule::PerSlot);
}

#[test]
fn the_check_waits_for_the_session() {
    let (mut h, _probe) = on_data(recording("vdp-tickets"));
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, &Invocation::new("job.data.check"));
    h.run_steps(8);
    let button = h.get_by_role_and_label(Role::Button, "Check records");
    assert!(button.accesskit_node().is_disabled());
}

#[test]
fn control_tab_changes_the_tab() {
    let (mut h, _probe) = on_data(recording("vdp-tickets"));
    let selected = |h: &Harness<'static, Shell>, tab: &str| {
        h.get_by_role_and_label(Role::Tab, tab)
            .accesskit_node()
            .toggled()
            == Some(egui::accesskit::Toggled::True)
    };
    assert!(selected(&h, "Data source"));
    h.get_by_role_and_label(Role::Tab, "Data source").focus();
    h.run_steps(3);
    h.key_press_modifiers(Modifiers::CTRL, Key::Tab);
    h.run_steps(4);
    assert!(selected(&h, "Fields"));
    h.key_press_modifiers(Modifiers::CTRL, Key::Tab);
    h.run_steps(4);
    assert!(selected(&h, "Records"));
    h.key_press_modifiers(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab);
    h.run_steps(4);
    assert!(selected(&h, "Fields"));
}

#[test]
fn removing_the_source_sets_the_data_to_null() {
    let (mut h, probe) = on_data(recording("vdp-tickets"));
    probe.clear();
    click(&mut h, Role::Button, "Remove");
    let sent = commands(&probe);
    let [one] = &sent[..] else {
        panic!("one change: {sent:?}");
    };
    let (target, pointer, value) = set_property(one).expect("set_property");
    assert_eq!(target, &spork_model::EntityPath::Job);
    assert_eq!(pointer, "/data");
    assert!(value.is_null());
}

#[test]
fn reading_again_starts_the_task() {
    let (mut h, probe) = on_data(recording("vdp-tickets"));
    probe.clear();
    click(&mut h, Role::Button, "Read again");
    assert_eq!(started(&probe), [TaskSpec::OpenData { doc: DocId(1) }]);
}

#[test]
fn a_source_that_was_not_read_offers_to_open_it() {
    let (mut h, probe) = on_data(not_opened());
    h.get_by_label("not open");
    let ctx = h.ctx.clone();
    for command in ["job.data.fields", "job.data.preview", "job.data.check"] {
        h.state_mut().run(&ctx, &Invocation::new(command));
        h.run_steps(6);
        h.get_by_label("Data source not open");
    }
    probe.clear();
    click(&mut h, Role::Button, "Open");
    assert_eq!(started(&probe), [TaskSpec::OpenData { doc: DocId(1) }]);
}

#[test]
fn while_the_data_is_read_the_tabs_show_the_step() {
    let (mut h, _probe) = on_data(not_opened());
    let task = TaskId(5);
    let spec = TaskSpec::OpenData { doc: DocId(1) };
    let tasks = &mut h.state_mut().connection.state_mut().tasks;
    tasks.started(task, spec);
    tasks.progress(task, 1, 4, "task-step-read-data");
    h.run_steps(4);
    // The source tab and the other tabs say it.
    h.get_by_label("Reading data");
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::new("job.data.preview"));
    h.run_steps(6);
    h.get_by_label("Loading the records …");
    h.state_mut().run(&ctx, &Invocation::new("job.data.fields"));
    h.run_steps(6);
    h.get_by_label("Reading data");
    // The table is not drawn while the data is read.
    assert!(h.query_by_role(Role::Row).is_none());
    // The read fails: the text of the task and a button for another file.
    h.state_mut().connection.state_mut().tasks.finished(
        task,
        spork_session::TaskOutcome::Failed {
            error: spork_session::RpcError {
                code: "task-failed".into(),
                message: "tickets.csv: no such file".into(),
                holder: None,
                missing: None,
            },
        },
    );
    h.run_steps(6);
    h.get_by_label("Error: tickets.csv: no such file");
    h.get_by_role_and_label(Role::Button, "Choose file…");
}

#[test]
fn a_read_keeps_the_source_it_was_started_for() {
    let (mut h, _probe) = on_data(recording("vdp-tickets"));
    click(&mut h, Role::Button, "Read again");
    h.run_steps(6);
    let state = h.state_mut().connection.state_mut();
    let source = state
        .store_of(DocId(1))
        .and_then(|store| match store.get(&Slice::Job)?.data.as_ref()? {
            SliceData::Job { job } => job.data.clone(),
            _ => None,
        })
        .expect("the job names a source");
    assert_eq!(
        state.data_reads.values().collect::<Vec<_>>(),
        [&source],
        "the started read is tied to the source"
    );
}
