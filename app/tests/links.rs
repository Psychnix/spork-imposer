// SPDX-License-Identifier: GPL-3.0-or-later

//! Linked files, a file changed outside the window and locked jobs with a real session
//! (`docs/specs/ui/files.md` 16 no. 2, 7 and 8; no. 6 is in the tests of the session).

#[path = "../../crates/spork-engine/tests/common/mod.rs"]
mod engine_common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use egui::accesskit::Role;
use egui::{Key, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use engine_common::TestJob;
use serde_json::{Value, json};
use spork_app::commands::invocation::Invocation;
use spork_app::commands::keymap::Os;
use spork_app::design;
use spork_app::session::Connection;
use spork_app::shell::chrome::Shell;
use spork_app::shell::files::{Answered, Ask, Picker, Purpose};
use spork_app::shell::recovery::Options;
use spork_app::texts::Texts;
use spork_i18n::Lang;
use spork_library::Library;
use spork_model::analysis::{ANALYSIS_VERSION, PreflightReport, SourceAnalysis, sha256_of};
use spork_model::job::PageKind;
use spork_model::{Job, RenderContext, load_job};
use spork_session::{
    Cancel, DocId, ExportJob, Exported, HistoryItem, Identity, Request, Response, RpcError, Secret,
    Session, SessionHandle, Settings, TaskSpec, Workers, task_error,
};

const HOST: &str = "test-host";

/// Reads a file whose content is `pages:<n>:<anything>`.
struct Reader;

impl Workers for Reader {
    fn analyze(
        &self,
        file: &Path,
        _password: Option<&Secret>,
        _fallback_dpi: Option<u32>,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<SourceAnalysis, RpcError> {
        let content = fs::read(file).map_err(|e| task_error("task-failed", e.to_string()))?;
        let pages: usize = String::from_utf8_lossy(&content)
            .strip_prefix("pages:")
            .and_then(|rest| rest.split(':').next())
            .and_then(|n| n.parse().ok())
            .ok_or_else(|| task_error("task-failed", "not a file"))?;
        progress(1, 1);
        let meta = TestJob::new(pages, (210.0, 297.0), 3.0)
            .sources
            .into_values()
            .next()
            .expect("a source");
        let (sha256, size) = sha256_of(content.as_slice()).expect("hashed");
        Ok(SourceAnalysis {
            version: ANALYSIS_VERSION,
            sha256,
            size,
            meta,
            report: PreflightReport::default(),
        })
    }

    fn export(
        &self,
        _job: &Job,
        _export: &ExportJob,
        _cancel: &Cancel,
    ) -> Result<Exported, RpcError> {
        Err(task_error("task-failed", "no export"))
    }
}

/// The dialogs of the system, answered from a list, and what was asked.
#[derive(Clone, Default)]
struct Dialogs {
    answers: Arc<Mutex<Vec<PathBuf>>>,
    asked: Arc<Mutex<Vec<Ask>>>,
    ready: Arc<Mutex<Vec<Answered>>>,
}

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Picker for Dialogs {
    fn ask(&mut self, ctx: &egui::Context, ask: Ask) {
        let path = {
            let mut answers = locked(&self.answers);
            (!answers.is_empty()).then(|| answers.remove(0))
        };
        locked(&self.ready).push(Answered {
            purpose: ask.purpose,
            path,
        });
        locked(&self.asked).push(ask);
        ctx.request_repaint();
    }

    fn poll(&mut self) -> Vec<Answered> {
        std::mem::take(&mut *locked(&self.ready))
    }

    fn busy(&self) -> bool {
        false
    }
}

fn session(dir: &Path, user: &str) -> Session {
    let identity = Identity {
        user: user.into(),
        host: HOST.into(),
    };
    Session::new(Arc::new(Library::builtin()), identity)
        .with_context(RenderContext::default)
        .with_workers(Arc::new(Reader))
        .with_recovery_dir(dir.join("recovery"))
}

struct App {
    h: Harness<'static, Shell>,
    dialogs: Dialogs,
}

fn start(dir: &Path) -> App {
    let dialogs = Dialogs::default();
    let client = SessionHandle::spawn(session(dir, "tester"), || {});
    let mut connection = Connection::new(Box::new(client), Instant::now());
    connection.bootstrap();
    let shell = Shell::new(connection, Texts::new(Lang::En), None, Os::Linux)
        .with_recovery(Options {
            host: HOST.into(),
            unexpected_end: false,
            interval: Some(Duration::from_secs(3600)),
        })
        .with_picker(Box::new(dialogs.clone()));
    let h = Harness::builder()
        .with_size(Vec2::new(1440.0, 900.0))
        .with_context_setup(design::fonts::install)
        .build_ui_state(|ui, shell: &mut Shell| shell.ui(ui, &mut |_, _| {}), shell);
    App { h, dialogs }
}

impl App {
    fn until(&mut self, what: &str, done: impl Fn(&Harness<'static, Shell>) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !done(&self.h) {
            assert!(Instant::now() < deadline, "waited in vain: {what}");
            self.h.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        self.h.run_steps(3);
    }

    fn run(&mut self, command: &str, args: Value) {
        let ctx = self.h.ctx.clone();
        self.h
            .state_mut()
            .run(&ctx, &Invocation::with(command, args));
        self.h.run_steps(4);
    }

    fn send(&mut self, request: Request) {
        self.h.state_mut().connection_mut().send(request);
        self.h.run_steps(2);
    }

    /// The answer of the session, waited for.
    fn ask(&mut self, request: Request) -> Response {
        let answer: Arc<Mutex<Option<Response>>> = Arc::default();
        let slot = Arc::clone(&answer);
        self.h
            .state_mut()
            .connection_mut()
            .request(request, move |_, result| {
                *locked(&slot) = result.ok();
            });
        self.until("an answer", |_| locked(&answer).is_some());
        locked(&answer).take().expect("answered")
    }

    fn open(&mut self, job: &Path) -> DocId {
        self.run(
            "file.open_recent",
            json!({"path": job.display().to_string()}),
        );
        self.until("the job", |h| h.state().active().is_some());
        self.h.state().active().expect("open")
    }

    /// Clicks the last button with this label: that of a question or window when shown.
    fn click(&mut self, label: &str) {
        self.h
            .get_all_by_role_and_label(Role::Button, label)
            .last()
            .expect("the button")
            .click();
        self.h.run_steps(4);
    }

    fn history(&mut self, doc: DocId) -> Vec<String> {
        match self.ask(Request::GetHistory { doc }) {
            Response::History { items, .. } => items
                .iter()
                .map(|i: &HistoryItem| i.label.key.clone())
                .collect(),
            other => panic!("{other:?}"),
        }
    }

    /// The job as saved to `path` now.
    fn saved(&mut self, doc: DocId, path: &Path) -> Job {
        self.ask(Request::Save { doc, force: true });
        load_job(&fs::read_to_string(path).expect("saved"))
            .expect("loads")
            .doc
    }
}

fn has(h: &Harness<'static, Shell>, label: &str) -> bool {
    h.query_by_label(label).is_some()
}

fn contains(h: &Harness<'static, Shell>, label: &str) -> bool {
    h.query_by_label_contains(label).is_some()
}

fn toasts(h: &Harness<'static, Shell>) -> Vec<String> {
    h.state()
        .toasts()
        .items()
        .iter()
        .map(|t| t.text.clone())
        .collect()
}

fn file(dir: &Path, name: &str, content: &str) -> PathBuf {
    let path = dir.join(name);
    fs::create_dir_all(path.parent().expect("a folder")).expect("folder");
    fs::write(&path, content).expect("written");
    path
}

/// Saves a job with the sources `files` in `dir/job.spork`, in a session of its own that
/// closes it again.
fn saved_job(dir: &Path, files: &[PathBuf]) -> PathBuf {
    let path = dir.join("job.spork");
    let mut s = session(dir, "maker");
    let Ok(Response::Opened { doc, .. }) = s.handle(Request::New { name: "Job".into() }) else {
        panic!("no new job");
    };
    if !files.is_empty() {
        s.handle(Request::StartTask {
            task: Box::new(TaskSpec::AddSources {
                doc,
                files: files.iter().map(|f| f.display().to_string()).collect(),
                part: None,
                at: None,
                after: None,
                passwords: Default::default(),
                remember: Default::default(),
            }),
        })
        .expect("started");
        assert!(s.wait_for_tasks(Duration::from_secs(30)));
    }
    s.handle(Request::SaveAs {
        doc,
        path: path.display().to_string(),
    })
    .expect("saved");
    s.handle(Request::Close {
        doc,
        discard: false,
    })
    .expect("closed");
    path
}

// --- no. 2 --------------------------------------------------------------------------------

#[test]
fn a_file_changed_outside_is_overwritten_after_the_question() {
    let dir = tempfile::tempdir().expect("a folder");
    let job = saved_job(dir.path(), &[]);
    let mut app = start(dir.path());
    let doc = app.open(&job);
    let changed = spork_session::Command::SetProperty {
        path: spork_model::PropertyPath {
            target: spork_model::common::EntityPath::Job,
            pointer: "/meta/name".into(),
        },
        value: json!("Mine"),
    };
    app.send(Request::Dispatch {
        doc,
        command: changed,
        if_revision: None,
    });
    let text = fs::read_to_string(&job).expect("the job");
    fs::write(&job, format!("{text}\n\n")).expect("changed outside");

    app.run("file.save", json!({}));
    app.until("the bar", |h| {
        has(h, "The file was changed outside this window.")
    });
    app.click("Overwrite");
    assert!(has(&app.h, "Overwrite the other changes?"));
    app.click("Overwrite");
    app.until("saved", |_| {
        fs::read_to_string(&job).is_ok_and(|t| t.contains("\"Mine\""))
    });
    app.until("the bar goes", |h| {
        !has(h, "The file was changed outside this window.")
    });
    let saved = load_job(&fs::read_to_string(&job).expect("saved"))
        .expect("loads")
        .doc;
    assert_eq!(saved.meta.name, "Mine");
}

// --- no. 7 --------------------------------------------------------------------------------

#[test]
fn a_renamed_file_is_relinked_from_the_bar_without_a_warning() {
    let dir = tempfile::tempdir().expect("a folder");
    let old = file(dir.path(), "in/a.pdf", "pages:2:a");
    let job = saved_job(dir.path(), std::slice::from_ref(&old));
    let renamed = dir.path().join("in/renamed.pdf");
    fs::rename(&old, &renamed).expect("renamed");

    let mut app = start(dir.path());
    let doc = app.open(&job);
    app.until("the bar", |h| has(h, "1 source is missing"));
    locked(&app.dialogs.answers).push(renamed.clone());
    app.click("Relink …");
    app.until("relinked", |h| !has(h, "1 source is missing"));
    let asked = locked(&app.dialogs.asked).clone();
    assert!(matches!(asked[0].purpose, Purpose::ReplaceSource(..)));
    assert_eq!(asked[0].name.as_deref(), Some("a.pdf"));
    assert!(
        !toasts(&app.h).iter().any(|t| t.contains("differs")),
        "{:?}",
        toasts(&app.h)
    );
    let saved = app.saved(doc, &job);
    assert_eq!(Path::new(&saved.sources[0].path_abs), renamed);
}

#[test]
fn a_moved_folder_is_searched_and_relinked_in_one_step() {
    let dir = tempfile::tempdir().expect("a folder");
    let files = [
        file(dir.path(), "old/a.pdf", "pages:2:a"),
        file(dir.path(), "old/b.pdf", "pages:3:b"),
    ];
    let home = dir.path().join("job");
    fs::create_dir(&home).expect("folder");
    let job = saved_job(&home, &files);
    fs::create_dir(dir.path().join("new")).expect("folder");
    fs::rename(dir.path().join("old"), dir.path().join("new/moved")).expect("moved");

    let mut app = start(dir.path());
    let doc = app.open(&job);
    app.until("the bar", |h| has(h, "2 sources are missing"));
    let before = app.history(doc).len();
    locked(&app.dialogs.answers).push(dir.path().join("new"));
    app.click("Search a folder …");
    app.until("the list", |h| has(h, "Files found"));
    app.click("Link");
    app.until("relinked", |h| !has(h, "2 sources are missing"));
    let history = app.history(doc);
    assert_eq!(history.len(), before + 1, "{history:?}");
    assert_eq!(
        history.last().map(String::as_str),
        Some("history-relink-sources")
    );
}

/// A job with a source of three pages whose file then holds one page, opened.
fn shortened(dir: &Path) -> (App, DocId, PathBuf, PathBuf) {
    let source = file(dir, "a.pdf", "pages:3:a");
    let job = saved_job(dir, std::slice::from_ref(&source));
    let mut app = start(dir);
    let doc = app.open(&job);
    fs::write(&source, "pages:1:new").expect("new version");
    app.run("file.check_links", json!({}));
    app.until("the bar", |h| has(h, "Source a.pdf has changed"));
    (app, doc, job, source)
}

#[test]
fn a_new_version_with_fewer_pages_asks_and_makes_blanks_in_one_step() {
    let dir = tempfile::tempdir().expect("a folder");
    let (mut app, doc, job, _) = shortened(dir.path());
    app.click("Reload");
    let question = "a.pdf: the new file has 1 pages instead of 3";
    app.until("the question", |h| has(h, question));
    assert!(
        toasts(&app.h).iter().any(|t| t.contains("differs")),
        "{:?}",
        toasts(&app.h)
    );
    let before = app.history(doc).len();
    app.click("Turn missing pages into blanks");
    app.until("answered", |h| !has(h, question));
    let history = app.history(doc);
    assert_eq!(history.len(), before + 1, "{history:?}");
    assert_eq!(
        history.last().map(String::as_str),
        Some("history-source-pages")
    );
    let saved = app.saved(doc, &job);
    let kinds: Vec<bool> = saved
        .pages
        .iter()
        .map(|p| matches!(p.kind, PageKind::Blank))
        .collect();
    assert_eq!(kinds, [false, true, true]);
}

#[test]
fn changed_sources_reload_by_themselves_when_set_and_ignored_ones_stay_quiet() {
    let dir = tempfile::tempdir().expect("a folder");
    let (mut app, _doc, _job, source) = shortened(dir.path());
    app.click("Ignore");
    assert!(!has(&app.h, "Source a.pdf has changed"));

    let settings = Settings {
        reload_changed_sources: true,
        ..Settings::default()
    };
    app.send(Request::SetSettings {
        settings: Box::new(settings),
    });
    // Another change, and the window gets the focus again after five seconds.
    fs::write(&source, "pages:2:newer").expect("newer");
    std::thread::sleep(Duration::from_millis(5100));
    app.h.input_mut().focused = false;
    app.h.run_steps(2);
    app.h.input_mut().focused = true;
    app.until("reloaded", |h| {
        toasts(h).iter().any(|t| t.contains("is read again"))
    });
    app.until("the question", |h| {
        has(h, "a.pdf: the new file has 2 pages instead of 3")
    });
}

// --- no. 8 --------------------------------------------------------------------------------

#[test]
fn a_job_open_elsewhere_gets_a_page_and_opens_read_only() {
    let dir = tempfile::tempdir().expect("a folder");
    let job = saved_job(dir.path(), &[]);
    let mut first = session(dir.path(), "anna");
    first
        .handle(Request::Open {
            path: job.display().to_string(),
            read_only: false,
            take_over_lock: false,
            unpack_to: None,
        })
        .expect("the first session");

    let mut app = start(dir.path());
    app.run(
        "file.open_recent",
        json!({"path": job.display().to_string()}),
    );
    app.until("the page", |h| {
        contains(h, "open for anna on test-host since")
    });
    assert!(!contains(&app.h, "has ended"));
    let button = app.h.get_by_role_and_label(Role::Button, "Open read-only");
    assert!(button.accesskit_node().is_focused(), "the focus is here");
    app.h.key_press(Key::Enter);
    app.until("the job", |h| h.state().active().is_some());
    app.until("the bar", |h| {
        has(h, "Opened read-only – anna on test-host is working on it")
    });
    let opened = &app.h.state_mut().connection_mut().state().documents[0];
    assert!(opened.read_only, "nothing is saved over the other session");
}

#[test]
fn a_lock_of_an_ended_program_of_this_computer_can_be_taken_over() {
    let dir = tempfile::tempdir().expect("a folder");
    let job = saved_job(dir.path(), &[]);
    let exe = std::env::current_exe().expect("the test program");
    let mut gone = std::process::Command::new(exe)
        .arg("--help")
        .stdout(std::process::Stdio::null())
        .spawn()
        .expect("a child");
    let pid = gone.id();
    gone.wait().expect("it ends");
    let lock = dir.path().join(".job.spork.lock");
    let content = json!({"user": "anna", "host": HOST, "pid": pid, "since": 0, "token": "t"});
    fs::write(&lock, content.to_string()).expect("a lock");

    let mut app = start(dir.path());
    app.run(
        "file.open_recent",
        json!({"path": job.display().to_string()}),
    );
    app.until("the page", |h| {
        contains(h, "program on this computer that has ended")
    });
    app.click("Take over the lock");
    assert!(contains(&app.h, "If anna is still working on the job"));
    app.click("Take over the lock");
    app.until("the job", |h| h.state().active().is_some());
    assert!(!app.h.state_mut().connection_mut().state().documents[0].read_only);
}
