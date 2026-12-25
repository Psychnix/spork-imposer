// SPDX-License-Identifier: GPL-3.0-or-later

//! Autosave, crash and recovery with a real session (`docs/specs/ui/files.md` 16 no. 3 to 5).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use egui::accesskit::Role;
use egui::{Id, Key, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use spork_app::commands::invocation::Invocation;
use spork_app::commands::keymap::Os;
use spork_app::crash::{MARKER, RunMarker};
use spork_app::design;
use spork_app::session::Connection;
use spork_app::shell::chrome::Shell;
use spork_app::shell::recovery::Options;
use spork_app::texts::Texts;
use spork_i18n::Lang;
use spork_library::Library;
use spork_model::PropertyPath;
use spork_model::common::EntityPath;
use spork_session::{
    Command, DocId, Identity, Message, Request, RequestId, Response, Session, SessionClient,
    SessionHandle,
};

const HOST: &str = "test-host";
/// Set for the child process of the crash test: the folder it works in.
const CHILD: &str = "SPORK_CRASH_CHILD_DIR";

fn session(dir: &Path) -> Session {
    let identity = Identity {
        user: "tester".into(),
        host: HOST.into(),
    };
    Session::new(Arc::new(Library::builtin()), identity).with_recovery_dir(dir.join("recovery"))
}

/// Counts the recovery files that are asked for.
struct Counting {
    inner: SessionHandle,
    writes: Arc<AtomicUsize>,
}

impl SessionClient for Counting {
    fn request(&self, request: Request) -> RequestId {
        if matches!(request, Request::WriteRecovery { .. }) {
            self.writes.fetch_add(1, Ordering::SeqCst);
        }
        self.inner.request(request)
    }

    fn try_recv(&self) -> Option<Message> {
        self.inner.try_recv()
    }
}

struct App {
    h: Harness<'static, Shell>,
    writes: Arc<AtomicUsize>,
}

fn start(dir: &Path, unexpected_end: bool, interval: Duration) -> App {
    let writes = Arc::new(AtomicUsize::new(0));
    let client = Counting {
        inner: SessionHandle::spawn(session(dir), || {}),
        writes: Arc::clone(&writes),
    };
    let mut connection = Connection::new(Box::new(client), Instant::now());
    connection.bootstrap();
    let shell =
        Shell::new(connection, Texts::new(Lang::En), None, Os::Linux).with_recovery(Options {
            host: HOST.into(),
            unexpected_end,
            interval: Some(interval),
        });
    let h = Harness::builder()
        .with_size(Vec2::new(1440.0, 900.0))
        .with_context_setup(design::fonts::install)
        .build_ui_state(|ui, shell: &mut Shell| shell.ui(ui, &mut |_, _| {}), shell);
    App { h, writes }
}

/// The widget of an entry of the card, as the panel names it.
fn entry_id(entry: &str) -> Id {
    Id::unique(("recovery-entry", entry))
}

impl App {
    fn focused(&self) -> Option<Id> {
        self.h.ctx.memory(egui::Memory::focused)
    }

    fn press(&mut self, key: Key) {
        self.h.key_press(key);
        self.h.run_steps(3);
    }

    /// Runs frames until `done` holds; the session answers from a thread of its own.
    fn until(&mut self, what: &str, done: impl Fn(&Harness<'static, Shell>) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !done(&self.h) {
            assert!(Instant::now() < deadline, "waited in vain: {what}");
            self.h.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        self.h.run_steps(2);
    }

    fn wait(&mut self, time: Duration) {
        let end = Instant::now() + time;
        while Instant::now() < end {
            self.h.step();
            std::thread::sleep(Duration::from_millis(10));
        }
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

    fn open(&mut self, job: &Path) -> DocId {
        self.run(
            "file.open_recent",
            json!({"path": job.display().to_string()}),
        );
        self.until("the job", |h| h.state().active().is_some());
        self.h.state().active().expect("open")
    }

    /// Clicks the last button with this label: that of a question, when one is shown.
    fn click(&mut self, label: &str) {
        self.h
            .get_all_by_role_and_label(Role::Button, label)
            .last()
            .expect("the button")
            .click();
        self.h.run_steps(4);
    }
}

fn rename(doc: DocId, name: &str) -> Request {
    Request::Dispatch {
        doc,
        command: Command::SetProperty {
            path: PropertyPath {
                target: EntityPath::Job,
                pointer: "/meta/name".into(),
            },
            value: json!(name),
        },
        if_revision: None,
    }
}

/// A saved job `job.spork` in `dir`.
fn saved_job(dir: &Path) -> PathBuf {
    let job = dir.join("job.spork");
    let mut s = session(dir);
    let Ok(Response::Opened { doc, .. }) = s.handle(Request::New {
        name: "Flyer".into(),
    }) else {
        panic!("no new job");
    };
    s.handle(Request::SaveAs {
        doc,
        path: job.display().to_string(),
    })
    .expect("saved");
    job
}

/// The files of the recovery folder with this ending.
fn kept(dir: &Path, ending: &str) -> Vec<PathBuf> {
    fs::read_dir(dir.join("recovery"))
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == ending))
                .collect()
        })
        .unwrap_or_default()
}

fn has(h: &Harness<'static, Shell>, label: &str) -> bool {
    h.query_by_label(label).is_some()
}

/// The program that is killed: opens the job, changes it, waits for the recovery file and then
/// runs until the test ends it. Does nothing unless the crash test started it.
#[test]
#[ignore = "started by the crash test as a process of its own"]
fn crash_child() {
    let Some(dir) = std::env::var_os(CHILD).map(PathBuf::from) else {
        return;
    };
    let (_marker, _) = RunMarker::start(&dir, HOST);
    let mut app = start(&dir, false, Duration::from_millis(100));
    let doc = app.open(&dir.join("job.spork"));
    app.send(rename(doc, "Changed"));
    app.until("the recovery file", |_| !kept(&dir, "json").is_empty());
    fs::write(dir.join("ready"), "").expect("ready");
    // Never longer than a test may take, should the parent be gone.
    app.wait(Duration::from_secs(60));
}

#[test]
fn a_killed_program_offers_its_changes_and_saving_them_gives_the_same_bytes() {
    let dir = tempfile::tempdir().expect("a folder");
    let job = saved_job(dir.path());
    let original = fs::read(&job).expect("the job");

    let mut child = Process::new(std::env::current_exe().expect("the test program"))
        .args(["--exact", "crash_child", "--ignored"])
        .env(CHILD, dir.path())
        .stdout(std::process::Stdio::null())
        .spawn()
        .expect("the child");
    let deadline = Instant::now() + Duration::from_secs(60);
    while !dir.path().join("ready").exists() {
        let ended = child.try_wait().expect("the child");
        assert!(ended.is_none(), "the child ended on its own: {ended:?}");
        assert!(Instant::now() < deadline, "the child is not ready");
        std::thread::sleep(Duration::from_millis(20));
    }
    child.kill().expect("killed");
    child.wait().expect("ended");

    assert!(dir.path().join(MARKER).exists());
    assert!(dir.path().join(".job.spork.lock").exists());
    assert_eq!(fs::read(&job).expect("the job"), original, "not saved");
    let entry = kept(dir.path(), "spork");
    assert_eq!(entry.len(), 1);
    let changes = fs::read(&entry[0]).expect("the entry");

    let (marker, unexpected) = RunMarker::start(dir.path(), HOST);
    assert!(unexpected);
    let mut app = start(dir.path(), unexpected, Duration::from_secs(3600));
    app.until("the card", |h| has(h, "Restore"));
    assert!(has(&app.h, "Spork Imposer quit unexpectedly."));
    assert!(has(&app.h, "newer than the saved file"));
    let region = app.h.get_by_role_and_label(Role::Region, "Recovery");
    assert!(region.accesskit_node().label().is_some());

    // `F6` goes to the card first, before the title bar.
    app.press(Key::F6);
    let stem = entry[0].file_stem().expect("a name").to_string_lossy();
    assert_eq!(app.focused(), Some(entry_id(&stem)), "F6 reaches the card");

    app.click("Restore");
    app.until("the job", |h| h.state().active().is_some());
    assert!(!has(&app.h, "Restore"), "the card is gone");
    assert_eq!(fs::read(&job).expect("the job"), original, "not saved yet");
    app.run("file.save", json!({}));
    app.until("the entry is gone", |_| kept(dir.path(), "json").is_empty());
    assert_eq!(fs::read(&job).expect("saved"), changes);
    marker.finish();
    assert!(!dir.path().join(MARKER).exists());
}

/// Writes an entry as a run did that is gone, with the time `written`.
fn left_over(dir: &Path, name: &str, host: &str, written: u64) -> String {
    let mut s = session(dir);
    let Ok(Response::Opened { doc, .. }) = s.handle(Request::New { name: name.into() }) else {
        panic!("no new job");
    };
    let now = i64::try_from(written).expect("a time");
    let Ok(Response::RecoveryWritten { entry }) = s.handle(Request::WriteRecovery { doc, now })
    else {
        panic!("not written");
    };
    let exe = std::env::current_exe().expect("the test program");
    let mut gone = Process::new(exe)
        .arg("--help")
        .stdout(std::process::Stdio::null())
        .spawn()
        .expect("a child");
    let pid = gone.id();
    gone.wait().expect("it ends");
    let meta = dir.join("recovery").join(format!("{entry}.json"));
    let mut json: Value = serde_json::from_slice(&fs::read(&meta).expect("meta")).expect("json");
    json["pid"] = json!(pid);
    json["host"] = json!(host);
    fs::write(&meta, json.to_string()).expect("meta");
    entry
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after 1970")
        .as_secs()
}

#[test]
fn discarding_removes_the_files_and_only_entries_of_this_computer_are_offered() {
    let dir = tempfile::tempdir().expect("a folder");
    let shown = left_over(dir.path(), "Shown", HOST, now());
    let elsewhere = left_over(dir.path(), "Elsewhere", "another", now());
    let old = left_over(dir.path(), "Old", HOST, now() - 31 * 24 * 60 * 60);
    let exists = |entry: &str| {
        let folder = dir.path().join("recovery");
        folder.join(format!("{entry}.json")).exists()
            || folder.join(format!("{entry}.spork")).exists()
    };

    let mut app = start(dir.path(), false, Duration::from_secs(3600));
    app.until("the card", |h| has(h, "Restore"));
    app.until("the old entry goes", |_| !exists(&old));
    assert!(!has(&app.h, "Spork Imposer quit unexpectedly."));
    assert!(has(&app.h, "never saved"));
    assert_eq!(app.h.query_all_by_label("Restore").count(), 1);

    app.click("Discard");
    app.until("the question", |h| has(h, "Discard the recovery?"));
    app.click("Cancel");
    assert!(exists(&shown));
    app.click("Discard");
    app.until("the question", |h| has(h, "Discard the recovery?"));
    app.click("Discard");
    app.until("the files go", |_| !exists(&shown));
    assert!(!has(&app.h, "Restore"));
    assert!(exists(&elsewhere), "an entry of another computer stays");
}

#[test]
fn nothing_is_written_during_a_gesture_and_the_write_follows_its_end() {
    let dir = tempfile::tempdir().expect("a folder");
    let job = saved_job(dir.path());
    let interval = Duration::from_millis(150);
    let mut app = start(dir.path(), false, interval);
    let doc = app.open(&job);
    app.wait(interval * 3);
    assert_eq!(app.writes.load(Ordering::SeqCst), 0, "nothing changed");

    app.send(rename(doc, "One"));
    app.until("the first file", |_| !kept(dir.path(), "json").is_empty());
    app.wait(interval * 3);
    assert_eq!(app.writes.load(Ordering::SeqCst), 1, "once per revision");

    app.send(Request::BeginTx {
        doc,
        label: None,
        if_revision: None,
    });
    app.send(rename(doc, "Two"));
    app.wait(interval * 4);
    assert_eq!(
        app.writes.load(Ordering::SeqCst),
        1,
        "a gesture is under way"
    );

    app.send(Request::CommitTx { doc });
    app.until("the file after the gesture", |_| {
        kept(dir.path(), "json")
            .first()
            .and_then(|path| fs::read_to_string(path).ok())
            .is_some_and(|text| text.contains("Two"))
    });
    assert_eq!(app.writes.load(Ordering::SeqCst), 2);
}

#[test]
fn arrows_move_between_entries_and_one_that_cannot_be_read_keeps_its_row() {
    let dir = tempfile::tempdir().expect("a folder");
    // The newer one first on the card.
    let good = left_over(dir.path(), "Good", HOST, now());
    let broken = left_over(dir.path(), "Broken", HOST, now() - 60);
    let file = dir.path().join("recovery").join(format!("{broken}.spork"));
    fs::write(&file, "no job").expect("broken");

    let mut app = start(dir.path(), false, Duration::from_secs(3600));
    app.until("the card", |h| has(h, "Restore all"));
    app.press(Key::F6);
    assert_eq!(app.focused(), Some(entry_id(&good)));
    app.press(Key::ArrowDown);
    assert_eq!(app.focused(), Some(entry_id(&broken)));
    app.press(Key::ArrowDown);
    assert_eq!(app.focused(), Some(entry_id(&broken)));
    app.press(Key::ArrowUp);
    assert_eq!(app.focused(), Some(entry_id(&good)));

    app.click("Restore all");
    app.until("the job", |h| h.state().active().is_some());
    assert!(
        dir.path()
            .join("recovery")
            .join(format!("{broken}.json"))
            .exists()
    );
}
