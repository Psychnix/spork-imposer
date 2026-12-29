// SPDX-License-Identifier: GPL-3.0-or-later

//! Test 16 of spec `hotfolder` 14: `spork hotfolder run` as its own process, every control
//! call through the socket or pipe, notifications, a conflict on `save_config` and the end on
//! SIGTERM. Needs the built `spork` program and the generated fixtures.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use spork_automation::control::{AutomationClient, ErrorCode, JobQuery, Notification};
use spork_automation::ipc::{Address, IpcClient};
use spork_automation::journal::{Entry, JobState};
use spork_automation::runtime::FolderState;
use tempfile::TempDir;

const SPORK: &str = env!("CARGO_BIN_EXE_spork");
const DEADLINE: Duration = Duration::from_secs(90);

fn fixture(name: &str) -> Option<PathBuf> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/generated")
        .join(name);
    if path.is_file() {
        return Some(path);
    }
    assert!(
        std::env::var_os("SPORK_REQUIRE_FIXTURES").is_none(),
        "{} is missing: run `cargo xtask gen-fixtures`",
        path.display()
    );
    eprintln!("SKIPPED: fixture {name} is missing (cargo xtask gen-fixtures)");
    None
}

fn wait_for(what: &str, mut ready: impl FnMut() -> bool) {
    let until = Instant::now() + DEADLINE;
    while !ready() {
        assert!(Instant::now() < until, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(50));
    }
}

fn drop_file(dir: &Path, name: &str, write: impl FnOnce(&Path)) {
    let part = dir.join(format!("{name}.part"));
    write(&part);
    fs::rename(part, dir.join(name)).expect("rename");
}

/// An address only this test uses.
fn address(root: &Path) -> Address {
    if cfg!(windows) {
        let unique = root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        Address::new(format!(r"\\.\pipe\spork-imposer-test-{unique}"))
    } else {
        Address::new(root.join("run").join("h.sock"))
    }
}

/// The service process; killed if the test fails before it ends it.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn entries(client: &IpcClient, query: &JobQuery) -> Vec<Entry> {
    client
        .list_jobs(query)
        .expect("list_jobs")
        .jobs
        .into_iter()
        .map(|summary| summary.entry)
        .collect()
}

fn config(root: &Path) -> String {
    let dir = |which: &str| {
        let dir = root.join("a").join(which);
        fs::create_dir_all(&dir).expect("folder");
        format!("'{}'", dir.display())
    };
    format!(
        "schema_version = 1\n[service]\nstate_dir = '{}'\npoll_seconds = 0.3\n\
         [[hotfolder]]\nname = \"a\"\ninput_dir = {}\noutput_dir = {}\nerror_dir = {}\n\
         done = {{ dir = {} }}\ntemplate = \"template.flat-nup\"\n\
         stability = {{ interval_seconds = 0.1, checks = 2, max_wait_minutes = 1.0 }}\n",
        root.join("state").display(),
        dir("in"),
        dir("out"),
        dir("error"),
        dir("done"),
    )
}

#[test]
fn every_call_goes_through_the_socket_of_a_running_service() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = TempDir::new().expect("temp dir");
    let root = site.path();
    let path = root.join("hotfolders.toml");
    fs::write(&path, config(root)).expect("configuration");
    let address = address(root);
    let mut service = Running(
        Command::new(SPORK)
            .arg("--no-user-library")
            .args(["hotfolder", "run"])
            .arg(&path)
            .arg("--address")
            .arg(address.path())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start the service"),
    );
    let mut connected = None;
    wait_for("the service to listen", || {
        if let Some(status) = service.0.try_wait().expect("child") {
            panic!("the service ended early: {status}");
        }
        connected = IpcClient::connect(&address, "test").ok();
        connected.is_some()
    });
    let client = connected.expect("client");
    assert_eq!(client.welcome().server_version, env!("CARGO_PKG_VERSION"));
    let events = client.subscribe();

    let status = client.status().expect("status");
    assert_eq!(status.hotfolders.len(), 1);
    assert!(matches!(
        status.hotfolders[0].state,
        FolderState::Watching | FolderState::Polling
    ));

    // A good job and a broken one.
    let input = root.join("a").join("in");
    drop_file(&input, "good.pdf", |to| {
        fs::copy(&source, to).expect("copy");
    });
    drop_file(&input, "broken.pdf", |to| {
        fs::write(to, b"this is no pdf").expect("write");
    });
    let query = JobQuery {
        hotfolder: Some("a".to_owned()),
        ..JobQuery::default()
    };
    wait_for("both jobs to end", || {
        let jobs = entries(&client, &query);
        jobs.len() == 2
            && jobs
                .iter()
                .all(|j| matches!(j.state, JobState::Done | JobState::Error))
    });
    let jobs = entries(&client, &query);
    let by_name = |name: &str| {
        jobs.iter()
            .find(|j| j.inputs[0].name == name)
            .expect("job")
            .clone()
    };
    let (good, broken) = (by_name("good.pdf"), by_name("broken.pdf"));
    assert_eq!(good.state, JobState::Done);
    assert_eq!(broken.state, JobState::Error);
    let detail = client.get_job("a", &good.job).expect("get_job");
    assert_eq!(detail.job, good.job);
    assert!(!detail.entries.is_empty());
    assert_eq!(
        client.get_job("a", "no-such-job").unwrap_err().code,
        ErrorCode::NoSuchJob
    );

    // The notification travels through the socket on its own: it can come after the
    // journal that the jobs were read from, so wait for it.
    let mut notified: Vec<Notification> = Vec::new();
    let until = Instant::now() + DEADLINE;
    while !notified.iter().any(|n| {
        matches!(n,
        Notification::JobChanged { entry, .. } if entry.job == good.job
            && entry.state == JobState::Done)
    }) {
        let left = until.saturating_duration_since(Instant::now());
        assert!(
            !left.is_zero(),
            "job_changed for the good job: {notified:?}"
        );
        if let Ok(note) = events.recv_timeout(left.min(Duration::from_millis(200))) {
            notified.push(note);
        }
    }

    // Retry puts the broken input back as a new job that names the old one.
    let again = client.retry("a", &broken.job).expect("retry");
    wait_for("the new job", || {
        entries(&client, &query)
            .iter()
            .any(|j| j.job == again && j.retry_of.as_deref() == Some(broken.job.as_str()))
    });
    assert_eq!(
        client.retry_actions("a", &good.job).unwrap_err().code,
        ErrorCode::NotAllowed
    );
    assert_eq!(
        client.cancel("a", &good.job).unwrap_err().code,
        ErrorCode::NotAllowed
    );

    client.pause("a").expect("pause");
    assert_eq!(
        client.status().expect("status").hotfolders[0].state,
        FolderState::Paused
    );
    client.resume("a").expect("resume");

    let test = client
        .test_file("a", &input.join("later.pdf"))
        .expect("test_file");
    assert!(!test.candidate, "the file does not exist yet");

    let text = client.get_config().expect("get_config");
    let changed = text
        .toml
        .replace("poll_seconds = 0.3", "poll_seconds = 0.4");
    let saved = client.save_config(&changed, &text.hash).expect("save");
    assert_ne!(saved.hash, text.hash);
    assert_eq!(
        client.save_config(&changed, &text.hash).unwrap_err().code,
        ErrorCode::Conflict,
        "the old hash no longer fits"
    );

    #[cfg(unix)]
    {
        let killed = Command::new("kill")
            .arg("-TERM")
            .arg(service.0.id().to_string())
            .status()
            .expect("kill");
        assert!(killed.success());
        let until = Instant::now() + DEADLINE;
        let status = loop {
            if let Some(status) = service.0.try_wait().expect("child") {
                break status;
            }
            assert!(Instant::now() < until, "the service does not end");
            thread::sleep(Duration::from_millis(50));
        };
        assert_eq!(status.code(), Some(0));
        assert!(!address.path().exists(), "the socket is removed");
        assert_eq!(
            client.status().unwrap_err().code,
            ErrorCode::Unavailable,
            "the service is gone"
        );
        let log = fs::read_to_string(root.join("state").join("logs").join("service.log"))
            .expect("service log");
        assert!(log.contains("hotfolder service started"), "{log}");
        assert!(log.contains("hotfolder service stopped"), "{log}");
    }
}
