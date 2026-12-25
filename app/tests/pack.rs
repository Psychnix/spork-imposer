// SPDX-License-Identifier: GPL-3.0-or-later

//! Job packages in the app with a real session (`docs/specs/ui/files.md` 5): `file.pack`, the
//! action of the task list for missing files, and the presets a package brings.

#[path = "../../crates/spork-engine/tests/common/mod.rs"]
mod engine_common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use egui::Vec2;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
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
use spork_library::{Library, LibraryDirs};
use spork_model::analysis::{ANALYSIS_VERSION, PreflightReport, SourceAnalysis, sha256_of};
use spork_model::{AssetId, Job, RenderContext, load_job, to_file_string};
use spork_session::{
    Cancel, ExportJob, Exported, Identity, Request, Response, RpcError, Secret, Session,
    SessionHandle, TaskSpec, Workers, task_error,
};

const HOST: &str = "test-host";

/// Every file is a PDF of one page.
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
        progress(1, 1);
        let meta = TestJob::new(1, (210.0, 297.0), 3.0)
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

fn session(dir: &Path) -> Session {
    let identity = Identity {
        user: "tester".into(),
        host: HOST.into(),
    };
    let library = Library::load(&LibraryDirs {
        team: Vec::new(),
        user: Some(dir.join("library")),
    });
    Session::new(Arc::new(library), identity)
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
    let client = SessionHandle::spawn(session(dir), || {});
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
            assert!(
                Instant::now() < deadline,
                "waited in vain: {what}; {:?}",
                self.h.state().toasts().items()
            );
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

    fn open(&mut self, job: &Path) {
        let before = self.h.state().active();
        self.run(
            "file.open_recent",
            json!({"path": job.display().to_string()}),
        );
        self.until("the job", |h| {
            h.state().active().is_some() && h.state().active() != before
        });
        self.h.run_steps(4);
    }

    fn answer(&self, path: &Path) {
        locked(&self.dialogs.answers).push(path.to_path_buf());
    }

    fn click(&mut self, label: &str) {
        self.h
            .get_all_by_role_and_label(Role::Button, label)
            .last()
            .expect("the button")
            .click();
        self.h.run_steps(4);
    }

    fn shows(&mut self, label: &'static str) {
        self.until(label, |h| h.query_all_by_label(label).next().is_some());
    }

    fn told(&mut self, text: &'static str) {
        self.until(text, |h| {
            h.state()
                .toasts()
                .items()
                .iter()
                .any(|t| t.text.starts_with(text))
        });
    }
}

/// The number of the newest toast that says how an import went.
fn newest(h: &Harness<'static, Shell>) -> Option<u64> {
    h.state()
        .toasts()
        .items()
        .iter()
        .filter(|t| t.text.starts_with("Presets added: "))
        .map(|t| t.id)
        .max()
}

/// Saves a job with one source in `dir/job.spork`, in a session of its own.
fn saved_job(dir: &Path) -> PathBuf {
    let source = dir.join("input.pdf");
    fs::write(&source, "a page").expect("written");
    let path = dir.join("job.spork");
    let mut s = session(dir);
    let Ok(Response::Opened { doc, .. }) = s.handle(Request::New {
        name: "Cards".into(),
    }) else {
        panic!("no new job");
    };
    s.handle(Request::StartTask {
        task: Box::new(TaskSpec::AddSources {
            doc,
            files: vec![source.display().to_string()],
            part: None,
            at: None,
            after: None,
            passwords: Default::default(),
            remember: Default::default(),
        }),
    })
    .expect("started");
    assert!(s.wait_for_tasks(Duration::from_secs(30)));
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

#[test]
fn file_pack_proposes_the_name_of_the_job_and_writes_the_package() {
    let dir = tempfile::tempdir().expect("a folder");
    let job = saved_job(dir.path());
    let mut app = start(dir.path());
    app.open(&job);
    // Without the extension in the answer: the app adds it.
    app.answer(&dir.path().join("out"));
    app.run("file.pack", json!({}));
    let package = dir.path().join("out.sporkpack");
    app.until("the package", |_| package.is_file());
    let asked = locked(&app.dialogs.asked).clone();
    assert!(matches!(asked[0].purpose, Purpose::Pack(_)));
    assert_eq!(asked[0].name.as_deref(), Some("Cards.sporkpack"));
    app.told("Create package");
}

#[test]
fn a_missing_source_offers_to_pack_without_it() {
    let dir = tempfile::tempdir().expect("a folder");
    let job = saved_job(dir.path());
    fs::remove_file(dir.path().join("input.pdf")).expect("removed");
    let mut app = start(dir.path());
    app.open(&job);
    let package = dir.path().join("out.sporkpack");
    app.answer(&package);
    app.run("file.pack", json!({}));
    app.shows("Pack without missing files");
    assert!(!package.exists());
    assert!(
        app.h
            .query_all_by_label_contains("input.pdf")
            .next()
            .is_some()
    );
    app.click("Pack without missing files");
    app.until("the package", |_| package.is_file());
}

#[test]
fn the_presets_of_a_package_go_into_the_library() {
    let dir = tempfile::tempdir().expect("a folder");
    let job = saved_job(dir.path());
    let mut loaded = load_job(&fs::read_to_string(&job).expect("read"))
        .expect("a job")
        .doc;
    loaded
        .mark_sets
        .push(AssetId::new("markset.cutter.generic").expect("an id"));
    fs::write(&job, to_file_string(&loaded)).expect("written");
    let package = dir.path().join("cards.sporkpack");
    let mut app = start(dir.path());
    app.open(&job);
    app.answer(&package);
    app.run("file.pack", json!({}));
    app.until("the package", |_| package.is_file());

    let add = "Add to my library";
    app.open(&package);
    app.shows(add);
    app.click(add);
    app.told("Presets added: ");
    assert!(app.h.query_by_label(add).is_none(), "the bar is gone");
    let user = dir.path().join("library/marks");
    let count = || fs::read_dir(&user).map_or(0, Iterator::count);
    let added = count();
    assert!(added > 0);

    // Every preset is there now: each of the three answers once.
    for choice in ["Skip", "Replace", "As a copy"] {
        app.open(&package);
        app.shows(add);
        let last = newest(&app.h);
        app.click(add);
        let deadline = Instant::now() + Duration::from_secs(60);
        while newest(&app.h) <= last {
            assert!(Instant::now() < deadline, "{choice}");
            if app.h.query_by_label("The preset exists already").is_some() {
                app.click(choice);
                // Replacing is confirmed.
                if choice == "Replace" {
                    assert!(app.h.query_by_label("Replace preset?").is_some());
                    app.click("Replace");
                }
            }
            app.h.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        match choice {
            "As a copy" => assert!(count() > added, "copies"),
            _ => assert_eq!(count(), added, "{choice}"),
        }
    }
}
