// SPDX-License-Identifier: GPL-3.0-or-later

//! Tasks of the session with the real worker processes, as the app runs them (spec
//! `session-rpc` 8): analysis in `spork __worker pdf`, exports through the command line
//! program.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use spork_library::Library;
use spork_model::{AssetId, RenderContext};
use spork_session::{
    DataExport, DocId, Event, Identity, ProcessWorkers, Proof, Request, Response, Session, TaskId,
    TaskOutcome, TaskSpec, Workers,
};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/generated")
        .join(name)
}

fn session() -> Session {
    let workers = ProcessWorkers {
        cli: PathBuf::from(env!("CARGO_BIN_EXE_spork")),
        render: None,
        pdfium: None,
    };
    Session::new(Arc::new(Library::builtin()), Identity::default())
        .with_context(|| RenderContext {
            now: 1_765_000_000,
            ..RenderContext::default()
        })
        .with_workers(Arc::new(workers) as Arc<dyn Workers>)
}

/// Runs a task to its end and returns how it ended, with the events.
fn run(s: &mut Session, spec: TaskSpec) -> (TaskOutcome, Vec<Event>) {
    let Response::TaskStarted { task } = s
        .handle(Request::StartTask {
            task: Box::new(spec),
        })
        .unwrap()
    else {
        panic!("not started");
    };
    assert!(s.wait_for_tasks(Duration::from_secs(120)), "task hangs");
    let events = s.take_events();
    (outcome(&events, task).clone(), events)
}

fn outcome(events: &[Event], task: TaskId) -> &TaskOutcome {
    events
        .iter()
        .find_map(|e| match e {
            Event::TaskFinished { task: t, outcome } if *t == task => Some(outcome),
            _ => None,
        })
        .expect("finished")
}

fn files(outcome: &TaskOutcome) -> Vec<PathBuf> {
    let TaskOutcome::Done { files, .. } = outcome else {
        panic!("{outcome:?}");
    };
    files.iter().map(PathBuf::from).collect()
}

#[test]
fn a_job_from_a_template_is_analysed_and_exported_by_the_workers() {
    let mut s = session();
    let (done, events) = run(
        &mut s,
        TaskSpec::NewFromTemplate {
            template: AssetId::new("template.flat-nup").unwrap(),
            params: BTreeMap::new(),
            files: vec![fixture("a5-bleed3.pdf").display().to_string()],
        },
    );
    let TaskOutcome::Done { result, .. } = &done else {
        panic!("{done:?}");
    };
    let doc: DocId = serde_json::from_value(result.as_ref().unwrap()["doc"].clone()).unwrap();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::TaskProgress { .. }))
    );
    let pages = s.document(doc).unwrap().job().pages.len();
    assert!(pages > 0);

    // More pages from the same file: one step of the history.
    let (added, _) = run(
        &mut s,
        TaskSpec::AddSources {
            doc,
            files: vec![fixture("a5-bleed3.pdf").display().to_string()],
            part: None,
            at: None,
        },
    );
    assert!(matches!(added, TaskOutcome::Done { .. }), "{added:?}");
    assert_eq!(s.document(doc).unwrap().job().pages.len(), pages * 2);

    let out = tempfile::tempdir().unwrap();
    let (exported, _) = run(
        &mut s,
        TaskSpec::Export {
            doc,
            profile: None,
            dir: Some(out.path().display().to_string()),
        },
    );
    let written = files(&exported);
    assert!(!written.is_empty());
    for file in &written {
        let bytes = std::fs::read(file).unwrap();
        assert!(bytes.starts_with(b"%PDF-"), "{}", file.display());
    }

    let (data, _) = run(
        &mut s,
        TaskSpec::ExportData {
            doc,
            formats: vec![DataExport::CutCsv],
            dir: out.path().join("schnitt.csv").display().to_string(),
        },
    );
    let written = files(&data);
    assert_eq!(written.len(), 1);
    assert!(written[0].is_file());

    let (proof, _) = run(
        &mut s,
        TaskSpec::ExportProof {
            doc,
            proof: Proof::Scheme,
            file: out.path().join("muster.pdf").display().to_string(),
        },
    );
    let written = files(&proof);
    assert!(std::fs::read(&written[0]).unwrap().starts_with(b"%PDF-"));

    // One sheet for a preview: a PDF in a folder of the session, no job exports, no history
    // step. Every preview gets a folder of its own.
    let history = s.document(doc).unwrap().history().len();
    let layout = s.document(doc).unwrap().job().layouts[0].id;
    let (first, _) = run(
        &mut s,
        TaskSpec::PreviewSheet {
            doc,
            layout,
            sheet: 0,
        },
    );
    let first = files(&first);
    assert_eq!(first.len(), 1, "{first:?}");
    assert!(std::fs::read(&first[0]).unwrap().starts_with(b"%PDF-"));
    let (second, _) = run(
        &mut s,
        TaskSpec::PreviewSheet {
            doc,
            layout,
            sheet: 0,
        },
    );
    let second = files(&second);
    assert_ne!(first[0].parent(), second[0].parent());
    assert_eq!(s.document(doc).unwrap().history().len(), history);
    drop(s);
    assert!(!first[0].exists(), "the previews go with the session");
}

#[test]
fn a_missing_file_fails_the_task() {
    let mut s = session();
    let Response::Opened { doc, .. } = s
        .handle(Request::New {
            name: String::new(),
        })
        .unwrap()
    else {
        panic!("not opened");
    };
    let (failed, _) = run(
        &mut s,
        TaskSpec::AddSources {
            doc,
            files: vec!["/nicht/da.pdf".into()],
            part: None,
            at: None,
        },
    );
    let TaskOutcome::Failed { error } = failed else {
        panic!("{failed:?}");
    };
    assert_eq!(error.code, "task-failed");
}
