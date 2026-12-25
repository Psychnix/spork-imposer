// SPDX-License-Identifier: GPL-3.0-or-later

//! Passwords of protected sources (panels spec PC3, plan 4.9): given with the file, kept for
//! the session or in the key store, handed to the analysis and to exports, and nowhere else.

#[path = "../../spork-engine/tests/common/mod.rs"]
mod common;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::TestJob;
use spork_geom::{Length, Size};
use spork_library::Library;
use spork_model::analysis::{
    ANALYSIS_VERSION, Encryption, PreflightReport, SourceAnalysis, sha256_of,
};
use spork_model::job::SecretRef;
use spork_model::layout::{DuplexMode, FillLastSheet, Generator, NUpOrder, WorkStyle};
use spork_model::{Job, RenderContext, SourceId};
use spork_session::{
    Cancel, Command, DocId, Event, ExportJob, Exported, Identity, KEYRING_SERVICE, Message,
    MockSession, Recorder, Remember, Request, Response, RpcError, Secret, SecretError, SecretStore,
    Session, SessionClient, TaskOutcome, TaskSpec, Workers, task_error,
};

const PASSWORD: &str = "geheim-4711";
const OTHER: &str = "anderes-0815";

/// Workers that know a plain file and two files that need `PASSWORD`; they note what they
/// were given.
#[derive(Default)]
struct Fake {
    /// File name and password text of every analysis.
    analysed: Mutex<Vec<(String, Option<String>)>>,
    /// The passwords of every export, by source.
    exported: Mutex<Vec<BTreeMap<SourceId, String>>>,
}

fn analysis_of(name: &str, encrypted: bool) -> SourceAnalysis {
    let meta = TestJob::new(2, (210.0, 297.0), 3.0)
        .sources
        .into_values()
        .next()
        .unwrap();
    let mut report = PreflightReport::default();
    if encrypted {
        report.encryption = Some(Encryption {
            user_password: true,
        });
    }
    SourceAnalysis {
        version: ANALYSIS_VERSION,
        sha256: sha256_of(name.as_bytes()).unwrap().0,
        size: name.len() as u64,
        meta,
        report,
    }
}

impl Workers for Fake {
    fn analyze(
        &self,
        file: &Path,
        password: Option<&Secret>,
        _fallback_dpi: Option<u32>,
        _progress: &mut dyn FnMut(u64, u64),
    ) -> Result<SourceAnalysis, RpcError> {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let given = password.map(|p| p.expose().to_owned());
        self.analysed
            .lock()
            .unwrap()
            .push((name.clone(), given.clone()));
        match name.as_str() {
            "a.pdf" => Ok(analysis_of(&name, false)),
            "locked.pdf" | "locked2.pdf" if given.as_deref() == Some(PASSWORD) => {
                Ok(analysis_of(&name, true))
            }
            "other.pdf" if given.as_deref() == Some(OTHER) => Ok(analysis_of(&name, true)),
            "locked.pdf" | "locked2.pdf" | "other.pdf" => {
                Err(task_error("password-required", name))
            }
            _ => Err(task_error("task-failed", format!("{name}: not found"))),
        }
    }

    fn export(
        &self,
        _job: &Job,
        export: &ExportJob,
        _cancel: &Cancel,
    ) -> Result<Exported, RpcError> {
        self.exported.lock().unwrap().push(
            export
                .passwords
                .iter()
                .map(|(id, secret)| (*id, secret.expose().to_owned()))
                .collect(),
        );
        Ok(Exported::default())
    }
}

/// A key store in memory.
#[derive(Default)]
struct Store {
    entries: Mutex<BTreeMap<(String, String), String>>,
    refuse: bool,
}

impl SecretStore for Store {
    fn get(&self, service: &str, account: &str) -> Result<Option<Secret>, SecretError> {
        let entries = self.entries.lock().unwrap();
        Ok(entries
            .get(&(service.to_owned(), account.to_owned()))
            .map(Secret::new))
    }

    fn set(&self, service: &str, account: &str, secret: &Secret) -> Result<(), SecretError> {
        if self.refuse {
            return Err(SecretError("locked".into()));
        }
        self.entries.lock().unwrap().insert(
            (service.to_owned(), account.to_owned()),
            secret.expose().to_owned(),
        );
        Ok(())
    }
}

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

fn open(s: &mut Session) -> DocId {
    let Response::Opened { doc, .. } = s
        .handle(Request::New {
            name: String::new(),
        })
        .unwrap()
    else {
        panic!("not opened");
    };
    let mut job = job().job;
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
    assert!(s.wait_for_tasks(Duration::from_secs(10)), "task hangs");
    let events = s.take_events();
    let outcome = events
        .iter()
        .find_map(|e| match e {
            Event::TaskFinished { task: t, outcome } if *t == task => Some(outcome.clone()),
            _ => None,
        })
        .expect("finished");
    (outcome, events)
}

fn add(doc: DocId, file: &str, password: Option<&str>, remember: Remember) -> TaskSpec {
    TaskSpec::AddSources {
        doc,
        files: vec![file.into()],
        part: None,
        at: None,
        after: None,
        passwords: password
            .map(|p| BTreeMap::from([(file.to_owned(), Secret::new(p))]))
            .unwrap_or_default(),
        remember,
    }
}

fn replace(doc: DocId, source: SourceId, file: &str, password: Option<&str>) -> TaskSpec {
    TaskSpec::ReplaceSource {
        doc,
        source,
        file: file.into(),
        password: password.map(Secret::new),
        remember: Remember::Session,
    }
}

fn done(outcome: &TaskOutcome) {
    assert!(matches!(outcome, TaskOutcome::Done { .. }), "{outcome:?}");
}

fn failed_code(outcome: &TaskOutcome) -> &str {
    let TaskOutcome::Failed { error } = outcome else {
        panic!("{outcome:?}");
    };
    &error.code
}

fn last_source(s: &Session, doc: DocId) -> spork_model::job::SourceDoc {
    s.document(doc)
        .unwrap()
        .job()
        .sources
        .last()
        .unwrap()
        .clone()
}

/// The passwords of the last export of the fake.
fn exported_with(s: &mut Session, fake: &Fake, doc: DocId) -> BTreeMap<SourceId, String> {
    let (outcome, _) = run(
        s,
        TaskSpec::Export {
            doc,
            profile: None,
            dir: Some("out".into()),
            on_conflict: None,
        },
    );
    done(&outcome);
    fake.exported.lock().unwrap().last().cloned().unwrap()
}

#[test]
fn a_password_given_with_the_file_opens_it_and_stays_out_of_everything_else() {
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let doc = open(&mut s);
    let spec = add(doc, "locked.pdf", Some(PASSWORD), Remember::Session);
    // The request type hides the text from `Debug`.
    assert!(!format!("{spec:?}").contains(PASSWORD), "{spec:?}");
    let (outcome, events) = run(&mut s, spec);
    done(&outcome);
    assert!(
        fake.analysed
            .lock()
            .unwrap()
            .contains(&("locked.pdf".to_owned(), Some(PASSWORD.to_owned()))),
        "the worker got the password"
    );

    // The job names the place, not the text.
    let source = last_source(&s, doc);
    assert_eq!(source.password, Some(SecretRef::Session));
    let job_json = serde_json::to_string(s.document(doc).unwrap().job().as_ref()).unwrap();
    assert!(!job_json.contains(PASSWORD));
    // Neither the events nor the history carry it.
    assert!(!serde_json::to_string(&events).unwrap().contains(PASSWORD));
    assert!(!format!("{events:?}").contains(PASSWORD));
    let history = format!("{:?}", s.document(doc).unwrap().history().items());
    assert!(!history.contains(PASSWORD));
    let Response::Tasks { items } = s.handle(Request::ListTasks).unwrap() else {
        panic!("not tasks");
    };
    assert!(!format!("{items:?}").contains(PASSWORD));
}

#[test]
fn a_missing_or_wrong_password_fails_and_adds_nothing() {
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let doc = open(&mut s);
    let sources = s.document(doc).unwrap().job().sources.len();

    let (outcome, _) = run(&mut s, add(doc, "locked.pdf", None, Remember::Session));
    assert_eq!(failed_code(&outcome), "password-required");
    let (outcome, _) = run(
        &mut s,
        add(doc, "locked.pdf", Some("falsch"), Remember::Session),
    );
    assert_eq!(failed_code(&outcome), "password-required");
    assert_eq!(s.document(doc).unwrap().job().sources.len(), sources);
}

#[test]
fn a_password_a_file_does_not_need_is_not_kept() {
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let doc = open(&mut s);
    let (outcome, _) = run(&mut s, add(doc, "a.pdf", Some(PASSWORD), Remember::Session));
    done(&outcome);
    assert_eq!(last_source(&s, doc).password, None);
    assert!(exported_with(&mut s, &fake, doc).is_empty());
}

#[test]
fn a_file_given_by_a_relative_path_still_gets_its_password() {
    // The session makes paths absolute before it asks the worker; the password follows.
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let doc = open(&mut s);
    let (outcome, _) = run(
        &mut s,
        add(doc, "in/../locked.pdf", Some(PASSWORD), Remember::Session),
    );
    done(&outcome);
    assert_eq!(last_source(&s, doc).password, Some(SecretRef::Session));
}

#[test]
fn an_export_gets_the_passwords_the_session_holds() {
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let doc = open(&mut s);
    let (outcome, _) = run(
        &mut s,
        add(doc, "locked.pdf", Some(PASSWORD), Remember::Session),
    );
    done(&outcome);
    let id = last_source(&s, doc).id;
    assert_eq!(
        exported_with(&mut s, &fake, doc),
        BTreeMap::from([(id, PASSWORD.to_owned())])
    );
}

#[test]
fn replacing_a_source_takes_a_new_password_or_the_one_held_for_it() {
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let doc = open(&mut s);
    let (outcome, _) = run(
        &mut s,
        add(doc, "locked.pdf", Some(PASSWORD), Remember::Session),
    );
    done(&outcome);
    let id = last_source(&s, doc).id;

    // Without a password the one held for the source is tried.
    let (outcome, _) = run(&mut s, replace(doc, id, "locked2.pdf", None));
    done(&outcome);
    assert_eq!(
        fake.analysed.lock().unwrap().last().unwrap(),
        &("locked2.pdf".to_owned(), Some(PASSWORD.to_owned()))
    );
    assert_eq!(last_source(&s, doc).password, Some(SecretRef::Session));
    assert_eq!(
        exported_with(&mut s, &fake, doc),
        BTreeMap::from([(id, PASSWORD.to_owned())]),
        "the file that took over the held password is exported with it"
    );

    // A file that needs none drops the reference.
    let (outcome, _) = run(&mut s, replace(doc, id, "a.pdf", None));
    done(&outcome);
    assert_eq!(last_source(&s, doc).password, None);

    // Back to a protected file: it asks for a password, a new one is kept.
    let (outcome, _) = run(&mut s, replace(doc, id, "locked.pdf", None));
    assert_eq!(failed_code(&outcome), "password-required");
    let (outcome, _) = run(&mut s, replace(doc, id, "locked.pdf", Some(PASSWORD)));
    done(&outcome);
    assert_eq!(last_source(&s, doc).password, Some(SecretRef::Session));
    assert_eq!(
        exported_with(&mut s, &fake, doc),
        BTreeMap::from([(id, PASSWORD.to_owned())])
    );
}

#[test]
fn a_reopened_job_asks_for_its_session_password_again() {
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let doc = open(&mut s);
    let (outcome, _) = run(
        &mut s,
        add(doc, "locked.pdf", Some(PASSWORD), Remember::Session),
    );
    done(&outcome);
    let id = last_source(&s, doc).id;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("job.spork").display().to_string();
    s.handle(Request::SaveAs {
        doc,
        path: file.clone(),
    })
    .unwrap();
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(!saved.contains(PASSWORD), "the file holds no password");
    s.handle(Request::Close {
        doc,
        discard: false,
    })
    .unwrap();

    let Response::Opened { doc: again, .. } = s
        .handle(Request::Open {
            path: file,
            read_only: false,
            take_over_lock: false,
            unpack_to: None,
        })
        .unwrap()
    else {
        panic!("not opened");
    };
    s.settle();
    s.take_events();
    // The job still says "session"; a new session of the program does not have the text.
    assert_eq!(
        s.document(again)
            .unwrap()
            .job()
            .source(id)
            .unwrap()
            .password,
        Some(SecretRef::Session)
    );
    assert!(exported_with(&mut s, &fake, again).is_empty());
    let (outcome, _) = run(&mut s, replace(again, id, "locked.pdf", None));
    assert_eq!(failed_code(&outcome), "password-required");
}

#[test]
fn a_password_can_go_to_the_key_store_and_the_job_names_the_entry() {
    let fake = Arc::new(Fake::default());
    let store = Arc::new(Store::default());
    let mut s = session(&fake).with_secret_store(Arc::clone(&store) as Arc<dyn SecretStore>);
    let doc = open(&mut s);
    let (outcome, events) = run(
        &mut s,
        add(doc, "locked.pdf", Some(PASSWORD), Remember::Keyring),
    );
    done(&outcome);

    let source = last_source(&s, doc);
    let Some(SecretRef::Keyring { service, account }) = source.password.clone() else {
        panic!("{:?}", source.password);
    };
    assert_eq!(service, KEYRING_SERVICE);
    assert_eq!(account, format!("source:{}", source.sha256));
    assert_eq!(
        store.entries.lock().unwrap().get(&(service, account)),
        Some(&PASSWORD.to_owned())
    );
    let job_json = serde_json::to_string(s.document(doc).unwrap().job().as_ref()).unwrap();
    assert!(!job_json.contains(PASSWORD));
    assert!(!serde_json::to_string(&events).unwrap().contains(PASSWORD));

    // The export reads it from the store; the session itself holds no copy.
    assert_eq!(
        exported_with(&mut s, &fake, doc),
        BTreeMap::from([(source.id, PASSWORD.to_owned())])
    );
}

#[test]
fn remembering_in_a_key_store_that_is_not_there_is_refused_at_the_start() {
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let doc = open(&mut s);
    let err = s
        .handle(Request::StartTask {
            task: Box::new(add(doc, "locked.pdf", Some(PASSWORD), Remember::Keyring)),
        })
        .unwrap_err();
    assert_eq!(err.code, "no-secret-store");
    assert!(
        fake.analysed.lock().unwrap().is_empty(),
        "no file was analysed"
    );
    // Without a password nothing goes to the key store, so the choice does not matter.
    let (outcome, _) = run(&mut s, add(doc, "a.pdf", None, Remember::Keyring));
    done(&outcome);
}

#[test]
fn a_key_store_that_refuses_fails_the_task_and_changes_nothing() {
    let fake = Arc::new(Fake::default());
    let store = Arc::new(Store {
        refuse: true,
        ..Store::default()
    });
    let mut s = session(&fake).with_secret_store(store as Arc<dyn SecretStore>);
    let doc = open(&mut s);
    let sources = s.document(doc).unwrap().job().sources.len();
    let steps = s.document(doc).unwrap().history().items().len();
    let (outcome, _) = run(
        &mut s,
        add(doc, "locked.pdf", Some(PASSWORD), Remember::Keyring),
    );
    assert_eq!(failed_code(&outcome), "secret-store");
    assert_eq!(s.document(doc).unwrap().job().sources.len(), sources);
    assert_eq!(s.document(doc).unwrap().history().items().len(), steps);
}

#[test]
fn undo_and_redo_of_a_replaced_source_bring_back_the_password_that_belongs_to_each_file() {
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let doc = open(&mut s);
    let (outcome, _) = run(
        &mut s,
        add(doc, "locked.pdf", Some(PASSWORD), Remember::Session),
    );
    done(&outcome);
    let id = last_source(&s, doc).id;

    // A file with another password replaces it; the session holds both texts.
    let (outcome, _) = run(&mut s, replace(doc, id, "other.pdf", Some(OTHER)));
    done(&outcome);
    assert_eq!(
        exported_with(&mut s, &fake, doc),
        BTreeMap::from([(id, OTHER.to_owned())])
    );

    // Undo restores the old file and its reference: the old text has to come with it.
    s.handle(Request::Undo { doc }).unwrap();
    let restored = s
        .document(doc)
        .unwrap()
        .job()
        .source(id)
        .unwrap()
        .path_abs
        .clone();
    assert_eq!(
        Path::new(&restored).file_name().and_then(|n| n.to_str()),
        Some("locked.pdf"),
        "{restored}"
    );
    assert_eq!(
        exported_with(&mut s, &fake, doc),
        BTreeMap::from([(id, PASSWORD.to_owned())]),
        "undo: the export of the restored file gets its own password"
    );
    s.handle(Request::Redo { doc }).unwrap();
    assert_eq!(
        exported_with(&mut s, &fake, doc),
        BTreeMap::from([(id, OTHER.to_owned())]),
        "redo: and the replacing file its own"
    );
}

#[test]
fn a_protected_source_keeps_its_password_when_a_template_is_applied() {
    let fake = Arc::new(Fake::default());
    let mut s = session(&fake);
    let doc = open(&mut s);
    // The source the test job starts with is known to the session, as a template needs.
    let mut own = analysis_of("source.pdf", false);
    own.sha256 = "0".repeat(64);
    s.add_analysis(own);
    let (outcome, _) = run(
        &mut s,
        add(doc, "locked.pdf", Some(PASSWORD), Remember::Session),
    );
    done(&outcome);
    let id = last_source(&s, doc).id;

    let Response::Job { job, .. } = s
        .handle(Request::InstantiateTemplate {
            doc,
            template: spork_model::AssetId::new("template.flat-nup").unwrap(),
            params: BTreeMap::new(),
        })
        .unwrap()
    else {
        panic!("not a job");
    };
    // The client adopts the job as one step.
    s.handle(Request::BeginTx {
        doc,
        label: None,
        if_revision: None,
    })
    .unwrap();
    s.handle(Request::Dispatch {
        doc,
        command: Command::ReplaceJob { job },
        if_revision: None,
    })
    .unwrap();
    s.handle(Request::CommitTx { doc }).unwrap();

    let source = s.document(doc).unwrap().job().source(id).cloned();
    assert_eq!(
        source.and_then(|s| s.password),
        Some(SecretRef::Session),
        "the source has its id and its reference"
    );
    assert_eq!(
        exported_with(&mut s, &fake, doc),
        BTreeMap::from([(id, PASSWORD.to_owned())]),
        "the export of the adopted job opens the file"
    );
}

#[test]
fn a_recording_keeps_no_password_and_still_answers_the_request_that_had_one() {
    let fake = Arc::new(Fake::default());
    let mut rec = Recorder::new(session(&fake), "protected", "");
    let Response::Opened { doc, .. } = rec
        .send(Request::New {
            name: String::new(),
        })
        .unwrap()
    else {
        panic!("not opened");
    };
    let add_request = Request::StartTask {
        task: Box::new(add(doc, "locked.pdf", Some(PASSWORD), Remember::Session)),
    };
    rec.send(add_request.clone()).unwrap();
    let source = last_source(rec.session_mut(), doc).id;
    let replace_request = Request::StartTask {
        task: Box::new(replace(doc, source, "locked2.pdf", Some(PASSWORD))),
    };
    rec.send(replace_request.clone()).unwrap();
    let recording = rec.finish();

    // The text is in no part of the recording, in neither form of it.
    let json = serde_json::to_string(&recording).unwrap();
    assert!(!json.contains(PASSWORD), "the recording holds the password");
    assert!(!format!("{recording:?}").contains(PASSWORD));

    // A replay with the same requests, passwords included, still finds the exchanges.
    let mock = MockSession::new(recording);
    for request in [add_request, replace_request] {
        let id = mock.request(request);
        let Some(Message::Response { id: got, result }) = mock.try_recv() else {
            panic!("no answer");
        };
        assert_eq!(got, id);
        assert!(result.is_ok(), "not found in the recording: {result:?}");
        while mock.try_recv().is_some() {}
    }
}
