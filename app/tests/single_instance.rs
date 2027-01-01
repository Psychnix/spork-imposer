// SPDX-License-Identifier: GPL-3.0-or-later

//! One application per user with a real session and the real program as the second instance
//! (`docs/specs/ui/files.md` 16 no. 17, 13.1).

#![cfg(unix)]

use std::fs;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use egui::Vec2;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spork_app::commands::keymap::Os;
use spork_app::design;
use spork_app::instance::{self, Start};
use spork_app::session::Connection;
use spork_app::shell::chrome::Shell;
use spork_app::texts::Texts;
use spork_i18n::Lang;
use spork_library::{Library, LibraryDirs};
use spork_session::{Identity, Session, SessionHandle};

fn harness(shell: Shell) -> Harness<'static, Shell> {
    let mut ready = false;
    let mut harness = Harness::builder()
        .with_size(Vec2::new(1400.0, 900.0))
        .build_ui_state(
            move |ui, shell: &mut Shell| {
                if !ready {
                    design::fonts::install(ui.ctx());
                    ready = true;
                }
                shell.ui(ui, &mut |_, _| {});
            },
            shell,
        );
    harness.step();
    harness
}

fn shell(data: &Path, messages: mpsc::Receiver<instance::Wish>) -> Shell {
    let identity = Identity {
        user: "tester".into(),
        host: "test-host".into(),
    };
    let library = Library::load(&LibraryDirs {
        team: Vec::new(),
        user: Some(data.join("library")),
    });
    let session =
        Session::new(Arc::new(library), identity).with_library_dirs(Some(data.join("library")));
    let connection = Connection::new(
        Box::new(SessionHandle::spawn(session, || {})),
        Instant::now(),
    );
    let mut connection = connection;
    assert!(spork_app::shell::await_settings(
        &mut connection,
        Duration::from_secs(5)
    ));
    Shell::new(connection, Texts::new(Lang::En), None, Os::Linux).with_instance(messages)
}

fn run_until(h: &mut Harness<'static, Shell>, what: &str, done: impl Fn(&Shell) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        h.step();
        if done(h.state()) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn documents(shell: &Shell) -> Vec<PathBuf> {
    shell
        .connection
        .state()
        .documents
        .iter()
        .filter_map(|d| d.path.as_ref().map(PathBuf::from))
        .collect()
}

/// The real program as the second instance.
fn second(data: &Path, config: &Path, files: &[&str], current: &Path) -> (Option<i32>, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_spork-app"))
        .arg("--data-dir")
        .arg(data)
        .arg("--config-dir")
        .arg(config)
        .args(files)
        .current_dir(current)
        .stderr(Stdio::piped())
        .spawn()
        .expect("started");
    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        if let Some(status) = child.try_wait().expect("waited") {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            panic!("the second instance did not end");
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let mut errors = String::new();
    child
        .stderr
        .take()
        .expect("piped")
        .read_to_string(&mut errors)
        .expect("read");
    (status.code(), errors)
}

/// Sends bytes as they are and returns the answer.
fn raw(socket: &Path, bytes: &[u8]) -> String {
    let mut stream = UnixStream::connect(socket).expect("connected");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("set");
    stream.write_all(bytes).expect("sent");
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let mut answer = String::new();
    stream.read_to_string(&mut answer).expect("answered");
    answer
}

#[test]
fn a_second_instance_hands_its_file_to_the_first_and_bad_messages_open_nothing() {
    let dir = tempfile::tempdir().expect("a folder");
    let data = dir.path().join("data");
    let example =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../resources/examples/folded-flyer/job.spork");
    let job = dir.path().join("flyer.spork");
    fs::copy(example, &job).expect("copied");

    // The first instance.
    let address = instance::address(Some(&data), Some(&data), None).expect("an address");
    let (sender, messages) = mpsc::channel();
    let start = instance::start(
        &address,
        &instance::Wish::default(),
        Box::new(move |wish| {
            let _ = sender.send(wish);
        }),
    );
    assert!(matches!(start, Start::Listening), "{start:?}");
    let mut h = harness(shell(&data, messages));

    // Wrong messages first: nothing of them is opened.
    let socket = data.join("spork-imposer.sock");
    let missing = dir.path().join("missing.spork");
    let good = job.to_string_lossy();
    let message = serde_json::json!({ "open": [good, missing] }).to_string() + "\n";
    assert_eq!(raw(&socket, message.as_bytes()), "{\"ok\":false}\n");
    let long = serde_json::json!({ "open": vec![good.clone(); 4000] }).to_string() + "\n";
    assert!(long.len() > 64 * 1024);
    assert_eq!(raw(&socket, long.as_bytes()), "{\"ok\":false}\n");
    let config = dir.path().join("config");
    let (code, errors) = second(&data, &config, &["missing.spork"], dir.path());
    assert_eq!(code, Some(1), "{errors}");
    assert!(errors.contains("does not exist"), "{errors}");
    for _ in 0..20 {
        h.step();
    }
    assert_eq!(documents(h.state()), Vec::<PathBuf>::new());

    // A relative path is taken from the folder the second instance starts in.
    let (code, errors) = second(&data, &config, &["flyer.spork"], dir.path());
    assert_eq!(code, Some(0), "{errors}");
    run_until(&mut h, "the job", |s| !documents(s).is_empty());
    let opened = documents(h.state());
    assert_eq!(opened.len(), 1);
    assert_eq!(
        opened[0].canonicalize().expect("there"),
        job.canonicalize().expect("there")
    );
    // Nothing of the second instance is left behind: no log, no run marker.
    assert!(!data.join("logs").exists());

    // The notification area of the hotfolder service asks for the Automation workspace.
    let (code, errors) = second(&data, &config, &["--workspace", "automation"], dir.path());
    assert_eq!(code, Some(0), "{errors}");
    run_until(&mut h, "the automation workspace", |s| {
        s.workspace() == "automation"
    });
    let (code, errors) = second(&data, &config, &["--workspace", "impose"], dir.path());
    assert_eq!(code, Some(64), "{errors}");
    assert!(errors.contains("start or automation only"), "{errors}");
}

#[test]
fn a_template_file_is_imported_when_asked_and_then_chosen_in_the_gallery() {
    let dir = tempfile::tempdir().expect("a folder");
    let data = dir.path().join("data");
    let builtin = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../resources/library/templates/template.flat-nup.spork-template");
    // A template the library does not have yet.
    let file = dir.path().join("mine.spork-template");
    let text = fs::read_to_string(builtin).expect("a template");
    fs::write(
        &file,
        text.replace("template.flat-nup", "template.from-file"),
    )
    .expect("written");

    let (_sender, messages) = mpsc::channel();
    let mut shell = shell(&data, messages);
    shell.open_files(vec![file.to_string_lossy().into_owned()]);
    let mut h = harness(shell);
    run_until(&mut h, "the templates", |s| {
        s.connection.state().templates.is_some()
    });
    h.get_by_role_and_label(Role::Button, "Add").click();
    let has = |s: &Shell| {
        s.connection
            .state()
            .templates
            .as_ref()
            .is_some_and(|t| t.iter().any(|t| t.id.as_str() == "template.from-file"))
    };
    run_until(&mut h, "the import", has);
    for _ in 0..5 {
        h.step();
    }
    h.get_by_role_and_label(Role::Button, "Create job");
}

#[test]
fn a_template_file_whose_id_the_library_has_keeps_the_template_there() {
    let dir = tempfile::tempdir().expect("a folder");
    let data = dir.path().join("data");
    let builtin = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../resources/library/templates/template.flat-nup.spork-template");
    // A file of the built-in template: adding it to the user layer would hide the built-in one.
    let file = dir.path().join("theirs.spork-template");
    fs::copy(builtin, &file).expect("copied");

    let (_sender, messages) = mpsc::channel();
    let mut shell = shell(&data, messages);
    shell.open_files(vec![file.to_string_lossy().into_owned()]);
    let mut h = harness(shell);
    run_until(&mut h, "the templates", |s| {
        s.connection.state().templates.is_some()
    });
    // The question's button; the gallery has an "Add" of its own for a known template.
    h.get_all_by_role_and_label(Role::Button, "Add")
        .last()
        .expect("the question")
        .click();
    run_until(&mut h, "the answer", |s| {
        s.toasts()
            .items()
            .iter()
            .any(|t| t.text.contains("in the library already"))
    });
    // Nothing was written to the user layer.
    let user = data.join("library");
    let written = walk(&user);
    assert!(written.is_empty(), "{written:?}");
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .flat_map(|e| {
            let path = e.path();
            if path.is_dir() {
                walk(&path)
            } else {
                vec![path]
            }
        })
        .collect()
}
