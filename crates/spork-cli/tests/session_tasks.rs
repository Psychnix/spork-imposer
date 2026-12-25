// SPDX-License-Identifier: GPL-3.0-or-later

//! Tasks of the session with the real worker processes, as the app runs them (spec
//! `session-rpc` 8): analysis in `spork __worker pdf`, exports through the command line
//! program.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use spork_library::Library;
use spork_model::job::SecretRef;
use spork_model::output::FileConflict;
use spork_model::{AssetId, RenderContext};
use spork_session::{
    DataExport, DocId, Event, Identity, ProcessWorkers, Proof, Remember, Request, Response, Secret,
    Session, TaskId, TaskOutcome, TaskSpec, Workers,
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
            after: None,
            passwords: Default::default(),
            remember: Default::default(),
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
            on_conflict: None,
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

    // The CIP3 PPF goes through the flag the command line program knows (`--cip3`).
    let ppf_dir = out.path().join("ppf");
    let (ppf, _) = run(
        &mut s,
        TaskSpec::ExportData {
            doc,
            formats: vec![DataExport::Ppf],
            dir: ppf_dir.display().to_string(),
        },
    );
    let written = files(&ppf);
    assert!(!written.is_empty());
    assert!(written.iter().all(|f| f.is_file()), "{written:?}");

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
            after: None,
            passwords: Default::default(),
            remember: Default::default(),
        },
    );
    let TaskOutcome::Failed { error } = failed else {
        panic!("{failed:?}");
    };
    assert_eq!(error.code, "task-failed");
}

/// A job from a template and an encrypted copy of a fixture with this password.
fn job_and_locked(s: &mut Session, dir: &Path, password: &str) -> (DocId, String) {
    let (done, _) = run(
        s,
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
    let locked = dir.join("gesperrt.pdf");
    spork_qpdf::write_encrypted_copy(&fixture("a5-bleed3.pdf"), &locked, password, "owner")
        .expect("encrypt");
    (doc, locked.display().to_string())
}

#[test]
fn an_encrypted_source_is_added_with_its_password_and_exported_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = session();
    let (doc, locked) = job_and_locked(&mut s, dir.path(), "geheim");
    let spec = |password: Option<&str>| TaskSpec::AddSources {
        doc,
        files: vec![locked.clone()],
        part: None,
        at: None,
        after: None,
        passwords: password
            .map(|p| BTreeMap::from([(locked.clone(), Secret::new(p))]))
            .unwrap_or_default(),
        remember: Remember::Session,
    };

    // Without the password the file is refused; so is a wrong one.
    for password in [None, Some("falsch")] {
        let (outcome, _) = run(&mut s, spec(password));
        let TaskOutcome::Failed { error } = outcome else {
            panic!("{outcome:?}");
        };
        assert_eq!(error.code, "password-required");
    }
    let sources = s.document(doc).unwrap().job().sources.len();

    let (added, _) = run(&mut s, spec(Some("geheim")));
    assert!(matches!(added, TaskOutcome::Done { .. }), "{added:?}");
    let job = s.document(doc).unwrap().job().as_ref().clone();
    assert_eq!(job.sources.len(), sources + 1);
    assert_eq!(
        job.sources.last().unwrap().password,
        Some(SecretRef::Session)
    );
    assert!(!spork_model::to_file_string(&job).contains("geheim"));

    // The export reads the encrypted source: the program gets the password on its standard
    // input.
    let out = tempfile::tempdir().unwrap();
    let (exported, _) = run(
        &mut s,
        TaskSpec::Export {
            doc,
            profile: None,
            dir: Some(out.path().display().to_string()),
            on_conflict: None,
        },
    );
    let written = files(&exported);
    assert!(!written.is_empty());
    for file in &written {
        assert!(std::fs::read(file).unwrap().starts_with(b"%PDF-"));
    }
    // Nothing of it stays in the folder of the export.
    for entry in std::fs::read_dir(out.path()).unwrap() {
        let bytes = std::fs::read(entry.unwrap().path()).unwrap();
        assert!(!bytes.windows(6).any(|w| w == b"geheim"));
    }
}

#[test]
fn a_password_with_a_line_break_cannot_go_to_the_export_and_is_not_named() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = session();
    let password = "ein\nzwei";
    let (doc, locked) = job_and_locked(&mut s, dir.path(), password);
    let (added, _) = run(
        &mut s,
        TaskSpec::AddSources {
            doc,
            files: vec![locked.clone()],
            part: None,
            at: None,
            after: None,
            passwords: BTreeMap::from([(locked, Secret::new(password))]),
            remember: Remember::Session,
        },
    );
    assert!(matches!(added, TaskOutcome::Done { .. }), "{added:?}");
    let out = tempfile::tempdir().unwrap();
    let (exported, _) = run(
        &mut s,
        TaskSpec::Export {
            doc,
            profile: None,
            dir: Some(out.path().display().to_string()),
            on_conflict: None,
        },
    );
    let TaskOutcome::Failed { error } = exported else {
        panic!("{exported:?}");
    };
    assert_eq!(error.code, "task-failed");
    assert!(!error.message.contains("zwei"), "{}", error.message);
}

/// A document from a template whose layout prints on a digital press.
fn job_with_press(s: &mut Session) -> DocId {
    let (done, _) = run(
        s,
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
    let mut job = s.document(doc).unwrap().job().as_ref().clone();
    job.layouts[0].sheet.press = Some(AssetId::new("press.digital-32x45").unwrap());
    s.handle(Request::Dispatch {
        doc,
        command: spork_session::Command::ReplaceJob { job: Box::new(job) },
        if_revision: None,
    })
    .unwrap();
    doc
}

#[test]
fn an_export_numbers_its_files_when_asked_to_for_this_run() {
    let mut s = session();
    let doc = job_with_press(&mut s);
    let out = tempfile::tempdir().unwrap();
    let export = |on_conflict| TaskSpec::Export {
        doc,
        profile: None,
        dir: Some(out.path().display().to_string()),
        on_conflict,
    };
    let (first, _) = run(&mut s, export(None));
    let first = files(&first);
    assert_eq!(first.len(), 1, "{first:?}");
    // The job overwrites; this run numbers.
    let (second, _) = run(&mut s, export(Some(FileConflict::Number)));
    let second = files(&second);
    assert_eq!(second.len(), 1, "{second:?}");
    assert_ne!(first[0], second[0]);
    assert!(
        second[0]
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .ends_with("-2"),
        "{second:?}"
    );
    assert!(first[0].is_file() && second[0].is_file());
    // Without the setting the job's own rule applies: the first file is replaced.
    let (third, _) = run(&mut s, export(None));
    assert_eq!(files(&third), first);
    // `ask` cannot ask here: the program stops and the files stay.
    let (asked, _) = run(&mut s, export(Some(FileConflict::Ask)));
    assert!(matches!(asked, TaskOutcome::Failed { .. }), "{asked:?}");
}

#[test]
fn the_registration_test_sheet_is_written_by_the_workers() {
    let mut s = session();
    let doc = job_with_press(&mut s);
    let layout = s.document(doc).unwrap().job().layouts[0].id;
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("passer.pdf");
    let (done, _) = run(
        &mut s,
        TaskSpec::ExportRegistrationTest {
            doc,
            layout,
            file: file.display().to_string(),
        },
    );
    assert_eq!(files(&done), std::slice::from_ref(&file));
    let bytes = std::fs::read(&file).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
}
