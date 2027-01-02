// SPDX-License-Identifier: GPL-3.0-or-later

//! Acceptance test 19 of `hotfolder.md` 14: the workspace Automatisierung against a real runtime
//! in the process (`spork_hotfolderd::start_in_process`, the same `AutomationClient` as "Im
//! Programm ausführen") with real folders and the built `spork` program next to the test. The
//! list, the rule editor with its live check, the test run, the queue, the log with a filter and
//! "Erneut versuchen". The pictures of the workspace are in `tests/automation_snapshots.rs`.
//!
//! The program comes from `cargo build` (the CI builds every target before the tests), the
//! fixture from `cargo xtask gen-fixtures`; without them the test is skipped unless
//! `SPORK_REQUIRE_FIXTURES` is set.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spork_automation::control::AutomationClient as _;
use spork_automation::journal::JobState;
use spork_i18n::Lang;

use super::tests::{harness, nothing, wide};
use super::*;
use crate::automation::Link;
use crate::automation::desk::{Act, Ask};
use crate::automation::link::{Connect, Connected, Mode};
use crate::automation::rules::RulesOp;

const DEADLINE: Duration = Duration::from_secs(90);

/// Something the test needs and the build may lack: a note and `None`, an error with
/// `SPORK_REQUIRE_FIXTURES`.
fn needed(path: PathBuf, how: &str) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path);
    }
    assert!(
        std::env::var_os("SPORK_REQUIRE_FIXTURES").is_none(),
        "{} is missing: {how}",
        path.display()
    );
    eprintln!("SKIPPED: {} is missing ({how})", path.display());
    None
}

/// The `spork` program of this build, in the profile folder above the test program (in `deps`
/// or further down, depending on the test runner).
fn cli() -> Option<PathBuf> {
    let exe = std::env::current_exe().expect("test program");
    let name = format!("spork{}", std::env::consts::EXE_SUFFIX);
    let found = exe
        .ancestors()
        .skip(1)
        .map(|dir| dir.join(&name))
        .find(|path| path.is_file());
    needed(
        found.unwrap_or_else(|| exe.with_file_name(&name)),
        "cargo build -p spork-cli",
    )
}

fn fixture(name: &str) -> Option<PathBuf> {
    needed(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../fixtures/generated")
            .join(name),
        "cargo xtask gen-fixtures",
    )
}

/// Frames until `done` holds; the runtime and the link answer on threads of their own.
fn wait(h: &mut Harness<'static, Shell>, what: &str, done: impl Fn(&Shell) -> bool) {
    let until = Instant::now() + DEADLINE;
    loop {
        h.run_steps(1);
        if done(h.state()) {
            h.run_steps(2);
            return;
        }
        assert!(Instant::now() < until, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(20));
    }
}

/// The folders of the hot folder "flyer" and its configuration.
struct Site {
    root: tempfile::TempDir,
}

impl Site {
    fn new() -> Self {
        let site = Self {
            root: tempfile::tempdir().expect("temp dir"),
        };
        for dir in ["in", "out", "error", "done", "state"] {
            fs::create_dir_all(site.dir(dir)).expect("folder");
        }
        let text = |dir: &str| format!("'{}'", site.dir(dir).display());
        let config = format!(
            "schema_version = 1\n\
             [service]\nstate_dir = {}\npoll_seconds = 0.3\n\
             [[hotfolder]]\nname = \"flyer\"\ninput_dir = {}\noutput_dir = {}\n\
             error_dir = {}\ndone = {{ dir = {} }}\ntemplate = \"template.booklet-saddle\"\n\
             stability = {{ interval_seconds = 0.1, checks = 2, max_wait_minutes = 1.0 }}\n",
            text("state"),
            text("in"),
            text("out"),
            text("error"),
            text("done"),
        );
        fs::write(site.config(), config).expect("configuration");
        site
    }

    fn dir(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn config(&self) -> PathBuf {
        self.root.path().join("hotfolders.toml")
    }

    /// Puts `name` into the input folder in one step (written next to it, then renamed).
    fn drop_in(&self, name: &str, bytes: &[u8]) {
        let part = self.dir("in").join(format!(".{name}.part"));
        fs::write(&part, bytes).expect("input");
        fs::rename(&part, self.dir("in").join(name)).expect("input");
    }

    /// Connects to a runtime in the process on this site, as "Im Programm ausführen" does.
    fn connect(&self, cli: PathBuf) -> Connect {
        let options = spork_hotfolderd::RunOptions {
            config: self.config(),
            service: false,
            address: spork_automation::ipc::Address::new(PathBuf::new()),
            cli,
            library_dirs: Vec::new(),
            no_user_library: true,
            log_to_stderr: false,
        };
        Arc::new(move || {
            let service =
                Arc::new(spork_hotfolderd::start_in_process(&options).map_err(|e| e.message())?);
            let notifications = service.subscribe();
            let status = service.status().map_err(|e| e.to_string())?;
            let halting = Arc::clone(&service);
            Ok(Connected {
                client: service,
                mode: Mode::InApp,
                version: spork_hotfolderd::VERSION.to_owned(),
                status,
                notifications,
                halt: Some(Box::new(move || halting.halt())),
            })
        })
    }
}

fn rows<'a>(shell: &'a Shell, input: &str) -> Vec<&'a spork_automation::control::JobSummary> {
    shell
        .automation()
        .desk()
        .log
        .jobs
        .iter()
        .filter(|row| row.entry.inputs.iter().any(|i| i.name == input))
        .collect()
}

#[test]
fn the_automation_workspace_works_against_a_runtime_in_the_app() {
    let (Some(cli), Some(flyer)) = (cli(), fixture("a5-bleed3.pdf")) else {
        return;
    };
    let site = Site::new();
    let shell = nothing(Lang::En).with_automation(Link::new(Some(site.connect(cli)), None));
    let mut h = harness(shell, wide());
    wait(&mut h, "the connection", |s| {
        s.automation().live().is_some()
    });
    let ctx = h.ctx.clone();
    h.get_by_label("Hot folder: watching").click();
    wait(&mut h, "the list and the queue", |s| {
        s.automation().desk().folders.is_some() && s.automation().desk().queue.is_some()
    });
    h.get_by_label_contains("In the app");

    // The list shows the hot folder with its input folder.
    h.get_by(|n| n.label().as_deref() == Some("flyer") && n.role() == Role::Button)
        .click();
    h.run_steps(3);
    // A long temporary folder (macOS) is cut at the front to fit the row, so only its end counts.
    let input = site.dir("in");
    let tail = Path::new(site.root.path().file_name().expect("name")).join("in");
    let tail = tail.display().to_string();
    assert!(input.display().to_string().ends_with(&tail));
    let ends = |text: Option<String>| text.is_some_and(|t| t.ends_with(&tail));
    assert!(
        h.get_all_by(|n| ends(n.label()) || ends(n.value()))
            .next()
            .is_some(),
        "the input folder {tail}"
    );
    // Paused, so that a file can lie in the input folder for the test run.
    h.get_by_label("Pause").click();
    wait(&mut h, "the pause", |s| {
        s.toasts()
            .items()
            .iter()
            .any(|t| t.text == "Hot folder paused")
    });
    site.drop_in("flyer.pdf", &fs::read(&flyer).expect("fixture"));

    // The rule editor checks the draft while it is typed: a missing error folder. `Enter` on
    // the chosen row opens it.
    h.get_by(|n| n.label().as_deref() == Some("flyer") && n.role() == Role::Button)
        .click();
    h.run_steps(3);
    h.key_press(egui::Key::Enter);
    wait(&mut h, "the rule editor", |s| {
        s.automation().rules().is_some_and(|r| r.chosen == Some(0))
    });
    h.get_by_role_and_label(Role::TextInput, "Error folder")
        .focus();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, "Error folder")
        .type_text("-missing");
    h.run_steps(2);
    thread::sleep(crate::automation::rules::CHECK_DELAY);
    wait(&mut h, "the finding of the check", |s| {
        s.automation().rules().is_some_and(|r| {
            r.findings()
                .iter()
                .any(|f| f.code == "E_HF_DIR_MISSING" && f.field.as_deref() == Some("error_dir"))
        })
    });
    assert!(
        h.query_all_by_label_contains("error-missing").count() >= 2,
        "the field and its finding name the folder"
    );

    // The test run asks the runtime how it would take a file (of the saved configuration).
    let waiting = site.dir("in").join("flyer.pdf");
    h.state()
        .files
        .script
        .answer(Some(&waiting.display().to_string()));
    h.state_mut().rules_op(&ctx, RulesOp::PickTest);
    wait(&mut h, "the answer of the test", |s| {
        s.automation().rules().is_some_and(|r| r.test.is_some())
    });
    h.get_by_label_contains("would process this file as template.booklet-saddle");

    // Going on, the good file goes through; a broken one fails.
    site.drop_in("broken.pdf", b"%PDF-1.7\nnot a PDF\n");
    h.state_mut()
        .automation
        .link
        .ask(&ctx, Ask::Act(Act::Resume("flyer".to_owned())));
    h.get_by_label("Log").click();
    let ask = |h: &mut Harness<'static, Shell>| {
        let ctx = h.ctx.clone();
        h.state_mut().automation.link.reload(&ctx);
    };
    let until = Instant::now() + DEADLINE;
    loop {
        ask(&mut h);
        h.run_steps(10);
        let done = rows(h.state(), "flyer.pdf")
            .iter()
            .any(|r| r.entry.state == JobState::Done);
        let failed = rows(h.state(), "broken.pdf")
            .iter()
            .any(|r| r.entry.state == JobState::Error);
        if done && failed {
            break;
        }
        assert!(Instant::now() < until, "the two jobs did not finish");
        thread::sleep(Duration::from_millis(200));
    }
    assert!(
        fs::read_dir(site.dir("out"))
            .expect("output folder")
            .any(|e| e.is_ok_and(|e| e.path().extension().is_some_and(|x| x == "pdf"))),
        "the output of flyer.pdf"
    );
    // The queue is empty again.
    wait(&mut h, "the empty queue", |s| {
        s.automation()
            .desk()
            .queue
            .as_ref()
            .is_some_and(Vec::is_empty)
    });

    // The filter "error" keeps only the broken file.
    h.get_by(|n| n.role() == Role::ComboBox && n.value().as_deref() == Some("All states"))
        .click();
    h.run_steps(3);
    h.get_by(|n| n.label().as_deref() == Some("error") && n.role() != Role::Label)
        .click();
    wait(&mut h, "the filtered log", |s| {
        let log = &s.automation().desk().log;
        log.loaded
            && log.filter.state == Some(JobState::Error)
            && log.jobs.iter().all(|r| r.entry.state == JobState::Error)
            && !log.jobs.is_empty()
    });
    assert!(
        rows(h.state(), "flyer.pdf").is_empty(),
        "the done job is filtered out"
    );

    // "Erneut versuchen" on the failed job makes a new attempt.
    let at = rows(h.state(), "broken.pdf")[0].entry.at.clone();
    h.get_by_label(&crate::panels::hotfolders::common::local_time(&at))
        .click();
    wait(&mut h, "the details", |s| {
        s.automation().desk().detail.is_some()
    });
    h.get_by_label("Try again").click();
    wait(&mut h, "the toast of the retry", |s| {
        s.toasts()
            .items()
            .iter()
            .any(|t| t.text == "The job is tried again")
    });
    let until = Instant::now() + DEADLINE;
    loop {
        ask(&mut h);
        h.run_steps(10);
        let retried = rows(h.state(), "broken.pdf")
            .iter()
            .any(|r| r.entry.retry_of.is_some() && r.entry.state == JobState::Error);
        if retried {
            break;
        }
        assert!(Instant::now() < until, "the retry did not run");
        thread::sleep(Duration::from_millis(200));
    }
}
