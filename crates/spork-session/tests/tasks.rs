// SPDX-License-Identifier: GPL-3.0-or-later

//! Background tasks of the session (spec `session-rpc` 8) with workers in the process.

#[path = "../../spork-engine/tests/common/mod.rs"]
mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{TestJob, layout_id, part_id};
use spork_geom::{Length, Size};
use spork_library::Library;
use spork_model::PageId;
use spork_model::analysis::{ANALYSIS_VERSION, PreflightReport, SourceAnalysis, sha256_of};
use spork_model::data::{DataFormat, DataSource};
use spork_model::layout::{DuplexMode, FillLastSheet, Generator, NUpOrder, PlateSetup, WorkStyle};
use spork_model::output::{FileConflict, OutputMedia};
use spork_model::suggest::SuggestRequest;
use spork_model::{Job, RenderContext};
use spork_session::{
    Cancel, Command, DocId, Event, ExportJob, ExportKind, Exported, Identity, Message, Proof,
    Request, Response, RpcError, Secret, Session, SessionClient, SessionHandle, Slice, SliceData,
    TaskId, TaskOutcome, TaskSpec, Workers, task_error,
};

/// Workers that know a few files by name and write nothing.
#[derive(Default)]
struct Fake {
    exports: Mutex<Vec<(ExportKind, Option<PathBuf>)>>,
    /// The export jobs as the workers got them.
    jobs: Mutex<Vec<ExportJob>>,
    /// Exports wait until they are cancelled.
    hold: AtomicBool,
}

fn analysis_of(name: &str, pages: usize) -> SourceAnalysis {
    let meta = TestJob::new(pages, (210.0, 297.0), 3.0)
        .sources
        .into_values()
        .next()
        .unwrap();
    SourceAnalysis {
        version: ANALYSIS_VERSION,
        sha256: sha256_of(name.as_bytes()).unwrap().0,
        size: name.len() as u64,
        meta,
        report: PreflightReport::default(),
    }
}

impl Workers for Fake {
    fn analyze(
        &self,
        file: &Path,
        _password: Option<&Secret>,
        _fallback_dpi: Option<u32>,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<SourceAnalysis, RpcError> {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let pages = match name.as_str() {
            "a.pdf" => 2,
            "b.pdf" => 3,
            "locked.pdf" => return Err(task_error("password-required", "locked.pdf")),
            _ => return Err(task_error("task-failed", format!("{name}: not found"))),
        };
        progress(0, pages);
        progress(pages, pages);
        Ok(analysis_of(&name, usize::try_from(pages).unwrap()))
    }

    fn export(
        &self,
        _job: &Job,
        export: &ExportJob,
        cancel: &Cancel,
    ) -> Result<Exported, RpcError> {
        while self.hold.load(Ordering::SeqCst) {
            if cancel.is_cancelled() {
                return Err(task_error("cancelled", "cancelled"));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        self.exports
            .lock()
            .unwrap()
            .push((export.kind.clone(), export.output.clone()));
        self.jobs.lock().unwrap().push(export.clone());
        Ok(Exported {
            files: vec!["out/job.pdf".into()],
            issues: Vec::new(),
        })
    }
}

/// Four A4 pages, two up on a sheet.
fn job() -> TestJob {
    TestJob::new(4, (210.0, 297.0), 3.0).layout(
        Generator::NUpSequential {
            rows: 1,
            cols: 2,
            slot_size: Size::new(Length::mm(216.0), Length::mm(303.0)),
            order: NUpOrder::ZRow,
            copies_per_page: 1,
            fill_last_sheet: FillLastSheet::Blank,
            duplex_mode: DuplexMode::Off,
        },
        (640.0, 450.0),
        WorkStyle::Simplex,
    )
}

fn session(fake: &Arc<Fake>) -> Session {
    Session::new(Arc::new(Library::builtin()), Identity::default())
        .with_context(RenderContext::default)
        .with_workers(Arc::clone(fake) as Arc<dyn Workers>)
}

fn open(s: &mut Session, job: &Job) -> DocId {
    let Response::Opened { doc, .. } = s
        .handle(Request::New {
            name: String::new(),
        })
        .unwrap()
    else {
        panic!("not opened");
    };
    let mut job = job.clone();
    job.id = s.document(doc).unwrap().job().id;
    s.handle(Request::Dispatch {
        doc,
        command: Command::ReplaceJob { job: Box::new(job) },
        if_revision: None,
    })
    .unwrap();
    s.settle();
    s.take_events();
    doc
}

fn start(s: &mut Session, spec: TaskSpec) -> TaskId {
    let Response::TaskStarted { task } = s
        .handle(Request::StartTask {
            task: Box::new(spec),
        })
        .unwrap()
    else {
        panic!("not started");
    };
    task
}

fn finished(events: &[Event], task: TaskId) -> &TaskOutcome {
    let found: Vec<&TaskOutcome> = events
        .iter()
        .filter_map(|e| match e {
            Event::TaskFinished { task: t, outcome } if *t == task => Some(outcome),
            _ => None,
        })
        .collect();
    assert_eq!(found.len(), 1, "{events:?}");
    found[0]
}

fn pool(s: &mut Session, doc: DocId) -> Vec<PageId> {
    s.document(doc)
        .unwrap()
        .job()
        .pages
        .iter()
        .map(|p| p.id)
        .collect()
}

#[test]
fn adding_sources_is_one_step_of_the_history() {
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let doc = open(&mut s, &job().job);
    let steps = s.document(doc).unwrap().history().items().len();
    let task = start(
        &mut s,
        TaskSpec::AddSources {
            doc,
            files: vec!["in/a.pdf".into(), "in/b.pdf".into()],
            part: Some(part_id()),
            at: None,
            after: None,
            passwords: Default::default(),
            remember: Default::default(),
        },
    );
    assert!(s.wait_for_tasks(Duration::from_secs(10)));
    let events = s.take_events();
    let TaskOutcome::Done { result, .. } = finished(&events, task) else {
        panic!("{events:?}");
    };
    assert_eq!(result.as_ref().unwrap()["pages"], 5);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::TaskProgress { .. }))
    );
    let progress_before_end = events
        .iter()
        .position(|e| matches!(e, Event::TaskProgress { .. }))
        .unwrap()
        < events
            .iter()
            .position(|e| matches!(e, Event::TaskFinished { .. }))
            .unwrap();
    assert!(progress_before_end);

    let document = s.document(doc).unwrap();
    assert_eq!(document.history().items().len(), steps + 1);
    assert_eq!(document.job().sources.len(), 3);
    assert_eq!(document.job().pages.len(), 9);
    let part = document.job().part(part_id()).unwrap().1;
    assert_eq!(part.pages.len(), 9);
    let label = document.history().items().last().unwrap().label.clone();
    assert_eq!(label.key, "history-add-sources");
    assert_eq!(label.args["count"], "2");
    // The analyses are known: the engine reports no missing source for them.
    s.settle();
    s.handle(Request::Undo { doc }).unwrap();
    assert_eq!(s.document(doc).unwrap().job().sources.len(), 1);
}

/// `after` places the new pages in the pool, within the step of the import.
#[test]
fn added_pages_stand_behind_the_given_page_of_the_pool() {
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let doc = open(&mut s, &job().job);
    let before: Vec<PageId> = pool(&mut s, doc);
    let steps = s.document(doc).unwrap().history().items().len();
    let added = |s: &mut Session, after: PageId| {
        start(
            s,
            TaskSpec::AddSources {
                doc,
                files: vec!["in/a.pdf".into()],
                part: None,
                at: None,
                after: Some(after),
                passwords: Default::default(),
                remember: Default::default(),
            },
        );
        assert!(s.wait_for_tasks(Duration::from_secs(10)));
        let now = pool(s, doc);
        let new: Vec<PageId> = now
            .iter()
            .copied()
            .filter(|p| !before.contains(p))
            .collect();
        (now, new)
    };
    let (now, new) = added(&mut s, before[0]);
    assert!(!new.is_empty());
    let mut expected = before.clone();
    expected.splice(1..1, new.iter().copied());
    assert_eq!(now, expected);
    assert_eq!(
        s.document(doc).unwrap().history().items().len(),
        steps + 1,
        "one step"
    );
    s.handle(Request::Undo { doc }).unwrap();
    assert_eq!(pool(&mut s, doc), before);
    // A page that is gone: the new ones stay at the end.
    let (now, new) = added(&mut s, PageId(uuid::Uuid::from_u128(u128::MAX)));
    assert_eq!(now[..before.len()], before[..]);
    assert_eq!(now[before.len()..], new[..]);
}

#[test]
fn a_failed_task_changes_nothing() {
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let doc = open(&mut s, &job().job);
    let before = s.document(doc).unwrap().revision();
    let task = start(
        &mut s,
        TaskSpec::AddSources {
            doc,
            files: vec!["a.pdf".into(), "locked.pdf".into()],
            part: None,
            at: None,
            after: None,
            passwords: Default::default(),
            remember: Default::default(),
        },
    );
    assert!(s.wait_for_tasks(Duration::from_secs(10)));
    let events = s.take_events();
    let TaskOutcome::Failed { error } = finished(&events, task) else {
        panic!("{events:?}");
    };
    assert_eq!(error.code, "password-required");
    assert_eq!(s.document(doc).unwrap().revision(), before);
    assert!(!events.iter().any(|e| matches!(e, Event::JobChanged { .. })));
}

#[test]
fn replacing_a_source_keeps_its_id() {
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let t = job();
    let doc = open(&mut s, &t.job);
    let source = t.job.sources[0].id;
    let task = start(
        &mut s,
        TaskSpec::ReplaceSource {
            doc,
            source,
            file: "b.pdf".into(),
            password: None,
            remember: Default::default(),
        },
    );
    assert!(s.wait_for_tasks(Duration::from_secs(10)));
    let events = s.take_events();
    assert!(matches!(finished(&events, task), TaskOutcome::Done { .. }));
    let job = s.document(doc).unwrap().job();
    let replaced = job.source(source).unwrap();
    assert_eq!(replaced.page_count, 3);
    assert!(replaced.path_abs.ends_with("b.pdf"));
    assert_eq!(replaced.sha256, analysis_of("b.pdf", 3).sha256);
    assert_eq!(
        s.document(doc)
            .unwrap()
            .history()
            .items()
            .last()
            .unwrap()
            .label
            .key,
        "history-replace-source"
    );
}

#[test]
fn exports_run_one_at_a_time_and_can_be_cancelled() {
    let fake = Arc::new(Fake::default());
    fake.hold.store(true, Ordering::SeqCst);
    let mut s = session(&fake);
    let doc = open(&mut s, &job().job);
    let task = start(
        &mut s,
        TaskSpec::Export {
            doc,
            profile: None,
            dir: Some("out".into()),
            on_conflict: None,
        },
    );
    let err = s
        .handle(Request::StartTask {
            task: Box::new(TaskSpec::ExportProof {
                doc,
                proof: Proof::Reader,
                file: "proof.pdf".into(),
            }),
        })
        .unwrap_err();
    assert_eq!(err.code, "busy");
    let Response::Tasks { items } = s.handle(Request::ListTasks).unwrap() else {
        panic!("no list");
    };
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].kind, "export");
    assert_eq!(items[0].doc, Some(doc));

    s.handle(Request::CancelTask { task }).unwrap();
    let events = s.take_events();
    assert_eq!(finished(&events, task), &TaskOutcome::Cancelled);
    assert!(s.wait_for_tasks(Duration::from_secs(1)));
    assert_eq!(
        s.handle(Request::CancelTask { task }).unwrap_err().code,
        "no-such-task"
    );
    // The cancelled export stops and its late answer is dropped.
    std::thread::sleep(Duration::from_millis(50));
    s.poll_tasks();
    assert!(s.take_events().is_empty());
    assert!(fake.exports.lock().unwrap().is_empty());

    // Now another export may run.
    fake.hold.store(false, Ordering::SeqCst);
    let task = start(
        &mut s,
        TaskSpec::ExportProof {
            doc,
            proof: Proof::Reader,
            file: "proof.pdf".into(),
        },
    );
    assert!(s.wait_for_tasks(Duration::from_secs(10)));
    let events = s.take_events();
    let TaskOutcome::Done { files, .. } = finished(&events, task) else {
        panic!("{events:?}");
    };
    assert_eq!(files, &vec!["out/job.pdf".to_owned()]);
    assert_eq!(
        fake.exports.lock().unwrap()[0],
        (
            ExportKind::Proof(Proof::Reader),
            Some(PathBuf::from("proof.pdf"))
        )
    );
}

#[test]
fn an_unsaved_job_needs_an_output_folder() {
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let doc = open(&mut s, &job().job);
    let err = s
        .handle(Request::StartTask {
            task: Box::new(TaskSpec::Export {
                doc,
                profile: None,
                dir: None,
                on_conflict: None,
            }),
        })
        .unwrap_err();
    assert_eq!(err.code, "no-path");
}

#[test]
fn closing_a_document_cancels_its_tasks() {
    let fake = Arc::new(Fake::default());
    fake.hold.store(true, Ordering::SeqCst);
    let mut s = session(&fake);
    let doc = open(&mut s, &job().job);
    let task = start(
        &mut s,
        TaskSpec::Export {
            doc,
            profile: None,
            dir: Some("out".into()),
            on_conflict: None,
        },
    );
    s.handle(Request::Close { doc, discard: true }).unwrap();
    let events = s.take_events();
    assert_eq!(finished(&events, task), &TaskOutcome::Cancelled);
    assert!(!s.has_tasks());
}

#[test]
fn tasks_that_read_files_need_workers() {
    let mut s = Session::new(Arc::new(Library::builtin()), Identity::default())
        .with_context(RenderContext::default);
    let doc = open(&mut s, &job().job);
    let err = s
        .handle(Request::StartTask {
            task: Box::new(TaskSpec::AddSources {
                doc,
                files: vec!["a.pdf".into()],
                part: None,
                at: None,
                after: None,
                passwords: Default::default(),
                remember: Default::default(),
            }),
        })
        .unwrap_err();
    assert_eq!(err.code, "no-workers");
}

#[test]
fn suggestions_come_from_a_task() {
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let t = job();
    let doc = open(&mut s, &t.job);
    let task = start(
        &mut s,
        TaskSpec::Suggest {
            doc,
            request: Box::new(SuggestRequest::new(part_id(), layout_id(0))),
        },
    );
    assert!(s.wait_for_tasks(Duration::from_secs(60)));
    let events = s.take_events();
    let TaskOutcome::Done { result, .. } = finished(&events, task) else {
        panic!("{events:?}");
    };
    assert!(result.as_ref().unwrap().get("status").is_some());
    // Planning changes nothing; taking a suggestion is `apply_suggestion`.
    assert!(!events.iter().any(|e| matches!(e, Event::JobChanged { .. })));
}

#[test]
fn suggestions_choose_among_the_whole_library() {
    // A flyer without a layout names no press and no sheet; the planning still has the
    // presses, papers, sheet formats and fold schemes of the library.
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let mut t = TestJob::new(2, (148.0, 210.0), 3.0);
    t.job.products[0].kind = spork_model::job::ProductKind::Flat;
    t.job.products[0].parts[0].paper = Some(spork_model::AssetId::new("paper.coated-135").unwrap());
    for (id, meta) in &t.sources {
        s.add_analysis(SourceAnalysis {
            version: ANALYSIS_VERSION,
            sha256: t.job.source(*id).unwrap().sha256.clone(),
            size: 1,
            meta: meta.clone(),
            report: PreflightReport::default(),
        });
    }
    assert!(t.job.layouts.is_empty());
    let doc = open(&mut s, &t.job);
    let task = start(
        &mut s,
        TaskSpec::Suggest {
            doc,
            request: Box::new(SuggestRequest::new(part_id(), layout_id(0))),
        },
    );
    assert!(s.wait_for_tasks(Duration::from_secs(60)));
    let events = s.take_events();
    let TaskOutcome::Done { result, .. } = finished(&events, task) else {
        panic!("{events:?}");
    };
    let result = result.as_ref().unwrap();
    assert_eq!(result["status"], "ok", "{result}");
    assert!(!result["list"].as_array().unwrap().is_empty());
}

#[test]
fn a_suggestion_is_previewed_on_a_copy_of_the_job() {
    // The mini sheet of a suggestion card (`panels-core` 10.3): the first sheet of the layout
    // the suggestion would add, while the job stays as it is.
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let mut t = TestJob::new(2, (148.0, 210.0), 3.0);
    t.job.products[0].kind = spork_model::job::ProductKind::Flat;
    t.job.products[0].parts[0].paper = Some(spork_model::AssetId::new("paper.coated-135").unwrap());
    for (id, meta) in &t.sources {
        s.add_analysis(SourceAnalysis {
            version: ANALYSIS_VERSION,
            sha256: t.job.source(*id).unwrap().sha256.clone(),
            size: 1,
            meta: meta.clone(),
            report: PreflightReport::default(),
        });
    }
    let doc = open(&mut s, &t.job);
    let task = start(
        &mut s,
        TaskSpec::Suggest {
            doc,
            request: Box::new(SuggestRequest::new(part_id(), layout_id(0))),
        },
    );
    assert!(s.wait_for_tasks(Duration::from_secs(60)));
    let events = s.take_events();
    let TaskOutcome::Done { result, .. } = finished(&events, task) else {
        panic!("{events:?}");
    };
    let suggestions: spork_model::suggest::Suggestions =
        serde_json::from_value(result.clone().unwrap()).unwrap();
    let suggestion = suggestions.list[0].clone();
    let before = Arc::clone(s.document(doc).unwrap().job());
    let revision = s.document(doc).unwrap().revision();
    let steps = s.document(doc).unwrap().history().items().len();

    let Response::Sheet { sheet } = s
        .handle(Request::PreviewSuggestion {
            doc,
            suggestion: Box::new(suggestion.clone()),
        })
        .unwrap()
    else {
        panic!("not a sheet");
    };
    assert_eq!(sheet.id.layout, suggestion.layout.id);
    assert_eq!(sheet.id.index, 0);
    assert!(
        sheet
            .front
            .placements
            .iter()
            .any(|p| p.logical_page.is_some()),
        "the sheet shows pages of the job"
    );
    // Nothing of the document changed.
    let document = s.document(doc).unwrap();
    assert_eq!(document.revision(), revision);
    assert_eq!(**document.job(), *before);
    assert!(document.job().layouts.is_empty());
    assert_eq!(document.history().items().len(), steps);

    let missing = s
        .handle(Request::PreviewSuggestion {
            doc: DocId(9_999),
            suggestion: Box::new(suggestion),
        })
        .unwrap_err();
    assert_eq!(missing.code, "no-such-document");
}

#[test]
fn a_template_makes_a_new_document() {
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let task = start(
        &mut s,
        TaskSpec::NewFromTemplate {
            template: spork_model::AssetId::new("template.flat-nup").unwrap(),
            params: BTreeMap::new(),
            files: vec!["a.pdf".into()],
        },
    );
    assert!(s.wait_for_tasks(Duration::from_secs(10)));
    let events = s.take_events();
    let TaskOutcome::Done { result, .. } = finished(&events, task) else {
        panic!("{events:?}");
    };
    let doc: DocId = serde_json::from_value(result.as_ref().unwrap()["doc"].clone()).unwrap();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::DocumentOpened { doc: d } if *d == doc))
    );
    let job = s.document(doc).unwrap().job();
    assert_eq!(job.sources.len(), 1);
    assert_eq!(job.pages.len(), 2);
    assert!(s.document(doc).unwrap().history().items().len() <= 1);

    let err = s
        .handle(Request::StartTask {
            task: Box::new(TaskSpec::NewFromTemplate {
                template: spork_model::AssetId::new("template.none").unwrap(),
                params: BTreeMap::new(),
                files: Vec::new(),
            }),
        })
        .unwrap_err();
    assert_eq!(err.code, "no-such-asset");
}

#[test]
fn data_records_are_read_by_a_task() {
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("adressen.csv");
    let mut text = String::from("Name;Ort\n");
    for i in 0..1_500 {
        text.push_str(&format!("Name {i};Ort {i}\n"));
    }
    std::fs::write(&file, text).unwrap();
    let mut t = job();
    t.job.data = Some(DataSource::new(
        file.display().to_string(),
        DataFormat::delimited(),
    ));
    let doc = open(&mut s, &t.job);
    let err = s
        .handle(Request::GetSlice {
            doc,
            slice: Slice::Records { start: 0, count: 2 },
        })
        .unwrap_err();
    assert_eq!(err.code, "no-data");

    let task = start(&mut s, TaskSpec::OpenData { doc });
    assert!(s.wait_for_tasks(Duration::from_secs(10)));
    let events = s.take_events();
    let TaskOutcome::Done { result, .. } = finished(&events, task) else {
        panic!("{events:?}");
    };
    assert_eq!(result.as_ref().unwrap()["records"], 1_500);
    // The engine computes again with the records.
    s.settle();
    assert!(
        s.take_events()
            .iter()
            .any(|e| matches!(e, Event::ImposedChanged { .. }))
    );
    let Response::Slice {
        data:
            SliceData::Records {
                fields,
                start,
                records,
                total,
            },
        ..
    } = s
        .handle(Request::GetSlice {
            doc,
            slice: Slice::Records {
                start: 1_000,
                count: 5_000,
            },
        })
        .unwrap()
    else {
        panic!("no records");
    };
    assert_eq!(fields, vec!["Name".to_owned(), "Ort".to_owned()]);
    assert_eq!((start, total), (1_000, 1_500));
    assert_eq!(records.len(), 500);
    assert_eq!(
        records[0],
        vec!["Name 1000".to_owned(), "Ort 1000".to_owned()]
    );
}

/// Writes a table of `rows` records into `dir` and answers the data source for it.
fn table(dir: &Path, name: &str, rows: usize) -> DataSource {
    let file = dir.join(name);
    let mut text = String::from("Name\n");
    for i in 0..rows {
        text.push_str(&format!("{name} {i}\n"));
    }
    std::fs::write(&file, text).unwrap();
    DataSource::new(file.display().to_string(), DataFormat::delimited())
}

fn set_data(s: &mut Session, doc: DocId, data: &DataSource) {
    s.handle(Request::Dispatch {
        doc,
        command: Command::SetProperty {
            path: spork_model::PropertyPath {
                target: spork_model::EntityPath::Job,
                pointer: "/data".into(),
            },
            value: serde_json::to_value(data).unwrap(),
        },
        if_revision: None,
    })
    .unwrap();
}

fn record_count(s: &mut Session, doc: DocId) -> Result<u64, String> {
    match s.handle(Request::GetSlice {
        doc,
        slice: Slice::Records { start: 0, count: 1 },
    }) {
        Ok(Response::Slice {
            data: SliceData::Records { total, .. },
            ..
        }) => Ok(total),
        Ok(other) => panic!("{other:?}"),
        Err(error) => Err(error.code),
    }
}

fn read_data(s: &mut Session, doc: DocId) -> TaskOutcome {
    let task = start(s, TaskSpec::OpenData { doc });
    assert!(s.wait_for_tasks(Duration::from_secs(10)));
    finished(&s.take_events(), task).clone()
}

#[test]
fn records_count_only_for_the_data_source_they_were_read_for() {
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let dir = tempfile::tempdir().unwrap();
    let a = table(dir.path(), "a.csv", 3);
    let b = table(dir.path(), "b.csv", 5);
    let mut t = job();
    t.job.data = Some(a.clone());
    let doc = open(&mut s, &t.job);
    assert!(matches!(read_data(&mut s, doc), TaskOutcome::Done { .. }));
    assert_eq!(record_count(&mut s, doc), Ok(3));

    // Another source: the table of the first one no longer counts, for the records and the
    // engine alike, until the new one is read.
    set_data(&mut s, doc, &b);
    assert_eq!(record_count(&mut s, doc), Err("no-data".into()));
    assert!(matches!(read_data(&mut s, doc), TaskOutcome::Done { .. }));
    assert_eq!(record_count(&mut s, doc), Ok(5));

    // Undo brings back the first source: the table read for the second one is left behind.
    s.handle(Request::Undo { doc }).unwrap();
    assert_eq!(s.document(doc).unwrap().job().data.as_ref(), Some(&a));
    assert_eq!(record_count(&mut s, doc), Err("no-data".into()));
    s.handle(Request::Redo { doc }).unwrap();
    assert_eq!(record_count(&mut s, doc), Ok(5));
}

#[test]
fn reading_the_records_again_reports_every_layout_as_changed() {
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let dir = tempfile::tempdir().unwrap();
    let a = table(dir.path(), "a.csv", 3);
    let mut t = job();
    t.job.data = Some(a);
    let doc = open(&mut s, &t.job);
    s.settle();
    s.take_events();
    // The table was edited outside and is read again: the job and its revision stay the same,
    // but what the sheets show may not.
    for _ in 0..2 {
        assert!(matches!(read_data(&mut s, doc), TaskOutcome::Done { .. }));
        s.settle();
        let layouts: Vec<_> = s
            .take_events()
            .into_iter()
            .filter_map(|e| match e {
                Event::ImposedChanged { layouts, .. } => Some(layouts),
                _ => None,
            })
            .collect();
        assert_eq!(layouts, vec![vec![layout_id(0)]]);
    }
}

#[test]
fn a_table_read_for_a_source_that_was_changed_meanwhile_is_dropped() {
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let dir = tempfile::tempdir().unwrap();
    let a = table(dir.path(), "a.csv", 3);
    let b = table(dir.path(), "b.csv", 5);
    let mut t = job();
    t.job.data = Some(a);
    let doc = open(&mut s, &t.job);
    // The read of the first source finishes only after the job names the second one.
    let early = start(&mut s, TaskSpec::OpenData { doc });
    set_data(&mut s, doc, &b);
    let late = start(&mut s, TaskSpec::OpenData { doc });
    assert!(s.wait_for_tasks(Duration::from_secs(10)));
    let events = s.take_events();
    assert!(matches!(finished(&events, early), TaskOutcome::Cancelled));
    assert!(matches!(finished(&events, late), TaskOutcome::Done { .. }));
    assert_eq!(record_count(&mut s, doc), Ok(5));
}

#[test]
fn a_change_of_the_record_range_keeps_the_table_that_was_read() {
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let dir = tempfile::tempdir().unwrap();
    let a = table(dir.path(), "a.csv", 3);
    let mut t = job();
    t.job.data = Some(a.clone());
    let doc = open(&mut s, &t.job);
    assert!(matches!(read_data(&mut s, doc), TaskOutcome::Done { .. }));

    // The range is applied when the job is computed: the file need not be read again, neither
    // after the change nor after undo.
    let narrow = DataSource {
        first: 2,
        count: Some(1),
        ..a.clone()
    };
    set_data(&mut s, doc, &narrow);
    assert_eq!(record_count(&mut s, doc), Ok(3));
    s.handle(Request::Undo { doc }).unwrap();
    assert_eq!(s.document(doc).unwrap().job().data.as_ref(), Some(&a));
    assert_eq!(record_count(&mut s, doc), Ok(3));

    // A read that finishes after a change of the range only is kept as well.
    let read = start(&mut s, TaskSpec::OpenData { doc });
    set_data(&mut s, doc, &narrow);
    assert!(s.wait_for_tasks(Duration::from_secs(10)));
    let events = s.take_events();
    assert!(matches!(finished(&events, read), TaskOutcome::Done { .. }));
    assert_eq!(record_count(&mut s, doc), Ok(3));
}

#[test]
fn the_session_thread_reports_tasks_without_being_asked() {
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let doc = open(&mut s, &job().job);
    let handle = SessionHandle::spawn(s, || {});
    handle.request(Request::StartTask {
        task: Box::new(TaskSpec::AddSources {
            doc,
            files: vec!["a.pdf".into()],
            part: None,
            at: None,
            after: None,
            passwords: Default::default(),
            remember: Default::default(),
        }),
    });
    let mut kinds = Vec::new();
    while let Some(message) = handle.recv_timeout(Duration::from_secs(10)) {
        let kind = match &message {
            Message::Response { .. } => "response",
            Message::Event { event } => match event {
                Event::TaskProgress { .. } => continue,
                Event::TaskFinished { .. } => "task_finished",
                Event::JobChanged { .. } => "job_changed",
                Event::ImposedChanged { .. } => "imposed_changed",
                _ => "other",
            },
        };
        kinds.push(kind);
        if kind == "imposed_changed" {
            break;
        }
    }
    assert_eq!(
        kinds,
        vec![
            "response",
            "job_changed",
            "task_finished",
            "imposed_changed"
        ]
    );
}

/// A session with the analysis of the job's source, so the engine places its sheets.
fn analysed(fake: &Arc<Fake>, t: &TestJob) -> (Session, DocId) {
    let mut s = session(fake);
    for (id, meta) in &t.sources {
        s.add_analysis(SourceAnalysis {
            version: ANALYSIS_VERSION,
            sha256: t.job.source(*id).unwrap().sha256.clone(),
            size: 1,
            meta: meta.clone(),
            report: PreflightReport::default(),
        });
    }
    let doc = open(&mut s, &t.job);
    (s, doc)
}

#[test]
fn a_sheet_preview_is_written_by_the_workers_into_a_folder_of_the_session() {
    let fake = Arc::new(Fake::default());
    let t = job();
    let (mut s, doc) = analysed(&fake, &t);

    // The second of the two sheets: position 1 in output order.
    let task = start(
        &mut s,
        TaskSpec::PreviewSheet {
            doc,
            layout: layout_id(0),
            sheet: 1,
        },
    );
    assert!(s.wait_for_tasks(Duration::from_secs(10)));
    let events = s.take_events();
    assert!(matches!(
        finished(&events, task),
        TaskOutcome::Done { files, .. } if files == &vec!["out/job.pdf".to_owned()]
    ));
    let first = {
        let seen = fake.exports.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, ExportKind::Sheet(1));
        seen[0].1.clone().expect("a folder")
    };
    assert!(first.is_dir(), "{}", first.display());
    assert!(first.ancestors().any(|a| {
        a.file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("spork-preview-"))
    }));

    // Every preview has a folder of its own, so a later one cannot replace a file in use.
    let task = start(
        &mut s,
        TaskSpec::PreviewSheet {
            doc,
            layout: layout_id(0),
            sheet: 0,
        },
    );
    assert!(s.wait_for_tasks(Duration::from_secs(10)));
    let _ = finished(&s.take_events(), task);
    let second = fake.exports.lock().unwrap()[1].1.clone().unwrap();
    assert_ne!(first, second);
    assert_eq!(fake.exports.lock().unwrap()[1].0, ExportKind::Sheet(0));

    // A sheet the layout does not have is refused when the task starts.
    let err = s
        .handle(Request::StartTask {
            task: Box::new(TaskSpec::PreviewSheet {
                doc,
                layout: layout_id(0),
                sheet: 9,
            }),
        })
        .unwrap_err();
    assert_eq!(err.code, "no-such-sheet");

    // The folder goes with the session.
    drop(s);
    assert!(!first.exists());
    assert!(!second.exists());
}

/// The size the preview of sheet 0 says its page has, in points.
fn media_of_the_preview(s: &mut Session, doc: DocId) -> (f64, f64) {
    let task = start(
        s,
        TaskSpec::PreviewSheet {
            doc,
            layout: layout_id(0),
            sheet: 0,
        },
    );
    assert!(s.wait_for_tasks(Duration::from_secs(10)));
    let events = s.take_events();
    let TaskOutcome::Done {
        result: Some(result),
        ..
    } = finished(&events, task)
    else {
        panic!(
            "a preview says the size of its page: {:?}",
            finished(&events, task)
        );
    };
    let size = &result["media"];
    (size["w"].as_f64().unwrap(), size["h"].as_f64().unwrap())
}

#[test]
fn a_sheet_preview_says_how_large_its_page_is() {
    let mm = 72.0 / 25.4;
    let fake = Arc::new(Fake::default());

    // On the paper, the page is the paper: 640 × 450 mm.
    let mut t = job();
    t.last_layout().sheet.plate = Some(PlateSetup {
        size: Size::new(Length::mm(700.0), Length::mm(500.0)),
        sheet_offset: Length::ZERO,
    });
    let (mut s, doc) = analysed(&fake, &t);
    let (w, h) = media_of_the_preview(&mut s, doc);
    assert!(
        (w - 640.0 * mm).abs() < 0.01 && (h - 450.0 * mm).abs() < 0.01,
        "{w} × {h}"
    );

    // On the plate, which is larger than the paper here, the page is the plate: 700 × 500 mm.
    t.job.output.media = OutputMedia::Plate;
    let (mut s, doc) = analysed(&fake, &t);
    let (w, h) = media_of_the_preview(&mut s, doc);
    assert!(
        (w - 700.0 * mm).abs() < 0.01 && (h - 500.0 * mm).abs() < 0.01,
        "{w} × {h}"
    );

    // Without a plate the page is the paper whatever the media says.
    let mut t = job();
    t.job.output.media = OutputMedia::Plate;
    let (mut s, doc) = analysed(&fake, &t);
    let (w, h) = media_of_the_preview(&mut s, doc);
    assert!(
        (w - 640.0 * mm).abs() < 0.01 && (h - 450.0 * mm).abs() < 0.01,
        "{w} × {h}"
    );
}

#[test]
fn a_preview_does_not_wait_for_an_export() {
    let fake = Arc::new(Fake::default());
    let t = job();
    let (mut s, doc) = analysed(&fake, &t);
    // Exports of a document run one at a time; a preview is no export.
    fake.hold.store(true, Ordering::SeqCst);
    let export = start(
        &mut s,
        TaskSpec::Export {
            doc,
            profile: None,
            dir: Some("out".into()),
            on_conflict: None,
        },
    );
    let preview = s
        .handle(Request::StartTask {
            task: Box::new(TaskSpec::PreviewSheet {
                doc,
                layout: layout_id(0),
                sheet: 0,
            }),
        })
        .expect("a preview starts while an export runs");
    assert!(matches!(preview, Response::TaskStarted { .. }));
    fake.hold.store(false, Ordering::SeqCst);
    s.handle(Request::CancelTask { task: export }).ok();
    assert!(s.wait_for_tasks(Duration::from_secs(10)));
}

#[test]
fn an_export_can_set_what_to_do_with_files_that_exist_for_its_run() {
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let doc = open(&mut s, &job().job);
    for on_conflict in [None, Some(FileConflict::Number), Some(FileConflict::Ask)] {
        let task = start(
            &mut s,
            TaskSpec::Export {
                doc,
                profile: None,
                dir: Some("out".into()),
                on_conflict,
            },
        );
        assert!(s.wait_for_tasks(Duration::from_secs(10)));
        let _ = finished(&s.take_events(), task);
    }
    let seen: Vec<Option<FileConflict>> = fake
        .jobs
        .lock()
        .unwrap()
        .iter()
        .map(|j| j.on_conflict)
        .collect();
    assert_eq!(
        seen,
        [None, Some(FileConflict::Number), Some(FileConflict::Ask)]
    );
    // The job itself keeps its setting.
    assert_eq!(
        s.document(doc).unwrap().job().output.on_conflict,
        FileConflict::Overwrite
    );
    // Other exports never carry one.
    let task = start(
        &mut s,
        TaskSpec::ExportProof {
            doc,
            proof: Proof::Scheme,
            file: "out/muster.pdf".into(),
        },
    );
    assert!(s.wait_for_tasks(Duration::from_secs(10)));
    let _ = finished(&s.take_events(), task);
    assert_eq!(fake.jobs.lock().unwrap().last().unwrap().on_conflict, None);

    // The field is written only when it is set.
    let spec = |on_conflict| TaskSpec::Export {
        doc,
        profile: None,
        dir: None,
        on_conflict,
    };
    let plain = serde_json::to_value(spec(None)).unwrap();
    assert!(plain.get("on_conflict").is_none());
    let set = serde_json::to_value(spec(Some(FileConflict::Number))).unwrap();
    assert_eq!(set["on_conflict"], "number");
}

#[test]
fn the_registration_test_sheet_is_exported_for_a_layout_with_a_press() {
    let fake = Arc::new(Fake::default());
    let mut t = job();
    t.last_layout().sheet.press = Some(spork_model::AssetId::new("press.digital-32x45").unwrap());
    let (mut s, doc) = analysed(&fake, &t);
    let spec = |layout| TaskSpec::ExportRegistrationTest {
        doc,
        layout,
        file: "out/passer.pdf".into(),
    };
    assert_eq!(spec(layout_id(0)).kind(), "export_registration_test");
    assert!(spec(layout_id(0)).is_export());
    let task = start(&mut s, spec(layout_id(0)));
    assert!(s.wait_for_tasks(Duration::from_secs(10)));
    assert!(matches!(
        finished(&s.take_events(), task),
        TaskOutcome::Done { .. }
    ));
    let seen = fake.exports.lock().unwrap();
    assert_eq!(seen[0].0, ExportKind::RegistrationTest(layout_id(0)));
    assert_eq!(seen[0].1, Some(PathBuf::from("out/passer.pdf")));
    drop(seen);

    // A layout without press is refused when the task starts.
    let err = s
        .handle(Request::StartTask {
            task: Box::new(spec(layout_id(5))),
        })
        .unwrap_err();
    assert_eq!(err.code, "no-press");
    let (mut s, doc) = analysed(&fake, &job());
    let err = s
        .handle(Request::StartTask {
            task: Box::new(TaskSpec::ExportRegistrationTest {
                doc,
                layout: layout_id(0),
                file: "out/passer.pdf".into(),
            }),
        })
        .unwrap_err();
    assert_eq!(err.code, "no-press");
}

#[test]
fn analyze_sources_reads_the_files_of_an_opened_job_without_changing_it() {
    let fake = Arc::new(Fake::default());
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.pdf");
    std::fs::write(&file, "a.pdf").unwrap();
    let saved = dir.path().join("job.spork");
    let mut first = session(&fake);
    let Response::Opened { doc, .. } = first
        .handle(Request::New {
            name: String::new(),
        })
        .unwrap()
    else {
        panic!("not opened");
    };
    start(
        &mut first,
        TaskSpec::AddSources {
            doc,
            files: vec![file.display().to_string()],
            part: None,
            at: None,
            after: None,
            passwords: Default::default(),
            remember: Default::default(),
        },
    );
    assert!(first.wait_for_tasks(Duration::from_secs(30)));
    first
        .handle(Request::SaveAs {
            doc,
            path: saved.display().to_string(),
        })
        .unwrap();
    drop(first);

    let mut s = session(&fake);
    let Response::Opened { doc, revision, .. } = s
        .handle(Request::Open {
            path: saved.display().to_string(),
            read_only: true,
            take_over_lock: false,
            unpack_to: None,
        })
        .unwrap()
    else {
        panic!("not opened");
    };
    let source = s
        .document(doc)
        .unwrap()
        .job()
        .sources
        .iter()
        .next()
        .unwrap()
        .id;
    let slice = Request::GetSlice {
        doc,
        slice: Slice::Analysis { source },
    };
    assert_eq!(s.handle(slice.clone()).unwrap_err().code, "no-analysis");
    start(&mut s, TaskSpec::AnalyzeSources { doc });
    assert!(s.wait_for_tasks(Duration::from_secs(30)));
    assert!(matches!(
        s.handle(slice).unwrap(),
        Response::Slice {
            data: SliceData::Analysis { .. },
            ..
        }
    ));
    let document = s.document(doc).unwrap();
    assert_eq!(document.revision(), revision);
    assert!(!document.is_dirty());
}
