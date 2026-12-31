// SPDX-License-Identifier: GPL-3.0-or-later

//! The control calls of a hotfolder service in the process (spec `hotfolder` 10.1, part
//! M12d1): status, jobs, pause, cancel, retry, actions again, configuration and test run.
//! They need the built `spork` program for the runs.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use spork_automation::SystemClock;
use spork_automation::control::{
    AutomationClient, ErrorCode, JobQuery, Notification, Service, ServiceOptions, Validator,
};
use spork_automation::journal::{Entry, JobState, Journal, last_states};
use spork_automation::runtime::{FolderState, RuntimeOptions};
use tempfile::TempDir;

const SPORK: &str = env!("CARGO_BIN_EXE_spork");
const BOOKLET: &str = "template.booklet-saddle";
const NUP: &str = "template.flat-nup";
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

struct Site {
    root: TempDir,
}

impl Site {
    fn new() -> Self {
        Self {
            root: tempfile::tempdir().expect("temp dir"),
        }
    }

    fn path(&self) -> &Path {
        self.root.path()
    }

    fn state(&self) -> PathBuf {
        self.path().join("state")
    }

    fn dir(&self, hotfolder: &str, which: &str) -> PathBuf {
        let dir = self.path().join(hotfolder).join(which);
        fs::create_dir_all(&dir).expect("folder");
        dir
    }

    fn config_path(&self) -> PathBuf {
        self.path().join("hotfolders.toml")
    }

    /// One `[[hotfolder]]` table.
    fn folder(&self, name: &str, template: &str, extra: &str) -> String {
        let text = |path: PathBuf| format!("'{}'", path.display());
        format!(
            "[[hotfolder]]\nname = \"{name}\"\ninput_dir = {}\noutput_dir = {}\n\
             error_dir = {}\ndone = {{ dir = {} }}\ntemplate = \"{template}\"\n\
             stability = {{ interval_seconds = 0.1, checks = 2, max_wait_minutes = 1.0 }}\n\
             {extra}\n",
            text(self.dir(name, "in")),
            text(self.dir(name, "out")),
            text(self.dir(name, "error")),
            text(self.dir(name, "done")),
        )
    }

    fn toml(&self, service: &str, folders: &str) -> String {
        format!(
            "schema_version = 1\n[service]\nstate_dir = '{}'\nlanguage = \"de\"\n\
             poll_seconds = 0.3\n{service}\n{folders}",
            self.state().display()
        )
    }

    fn start(&self, toml: &str) -> Service {
        fs::write(self.config_path(), toml).expect("write configuration");
        let mut runtime = RuntimeOptions::new(PathBuf::from(SPORK), Arc::new(SystemClock::new()));
        runtime.extra_args = vec!["--no-user-library".to_owned()];
        let validate: Validator = Arc::new(|_| Vec::new());
        Service::start(ServiceOptions {
            config_path: self.config_path(),
            default_state_dir: self.state(),
            runtime,
            validate,
        })
        .expect("start")
    }

    fn jobs(&self, hotfolder: &str) -> Vec<Entry> {
        last_states(&Journal::load(&self.state(), hotfolder).expect("journal").0)
    }

    fn wait_state(&self, hotfolder: &str, state: JobState, count: usize) -> Vec<Entry> {
        wait_for(&format!("{count} job(s) {state:?}"), || {
            self.jobs(hotfolder)
                .iter()
                .filter(|e| e.state == state)
                .count()
                >= count
        });
        self.jobs(hotfolder)
    }
}

fn drop_file(source: &Path, dir: &Path, name: &str) {
    let part = dir.join(format!("{name}.part"));
    fs::copy(source, &part).expect("copy");
    fs::rename(part, dir.join(name)).expect("rename");
}

fn drain(receiver: &Receiver<Notification>) -> Vec<Notification> {
    receiver.try_iter().collect()
}

/// `status`, `list_jobs`, `get_job` and `subscribe` follow one job.
#[test]
fn status_jobs_and_notifications_follow_a_job() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let folders = site.folder("a", BOOKLET, "") + &site.folder("off", BOOKLET, "enabled = false");
    let service = site.start(&site.toml("", &folders));
    let notes = service.subscribe();
    drop_file(&source, &site.dir("a", "in"), "brochure.pdf");
    let jobs = site.wait_state("a", JobState::Done, 1);
    let id = jobs[0].job.clone();

    wait_for("the status of the done job", || {
        service
            .status()
            .expect("status")
            .hotfolders
            .iter()
            .any(|h| h.name == "a" && h.done_24h == 1)
    });
    let status = service.status().expect("status");
    assert_eq!(status.config_hash.len(), 64);
    // Absolute paths, so the tray in another working folder finds the logs.
    assert!(Path::new(&status.config_path).is_absolute());
    assert_eq!(
        status.state_dir.as_deref().map(PathBuf::from),
        Some(std::path::absolute(site.state()).expect("absolute"))
    );
    assert!(status.owner.is_some_and(|o| o.contains("spork-hotfolderd")));
    let a = &status.hotfolders[0];
    assert!(matches!(
        a.state,
        FolderState::Watching | FolderState::Polling
    ));
    assert_eq!((a.waiting, a.running, a.errors_24h), (0, 0, 0));
    let off = &status.hotfolders[1];
    assert_eq!((off.name.as_str(), off.enabled), ("off", false));
    assert_eq!(off.state, FolderState::Paused);

    let list = service.list_jobs(&JobQuery::default()).expect("list");
    assert_eq!(list.jobs.len(), 1);
    assert!(!list.more);
    assert_eq!(list.jobs[0].hotfolder, "a");
    assert_eq!(list.jobs[0].entry.job, id);
    let only_errors = JobQuery {
        states: vec![JobState::Error],
        ..JobQuery::default()
    };
    assert!(
        service
            .list_jobs(&only_errors)
            .expect("list")
            .jobs
            .is_empty()
    );
    let unpaged = JobQuery {
        before_seq: Some(3),
        ..JobQuery::default()
    };
    assert_eq!(
        service.list_jobs(&unpaged).unwrap_err().code,
        ErrorCode::InvalidParams
    );
    let paged = JobQuery {
        hotfolder: Some("a".to_owned()),
        before_seq: Some(list.jobs[0].entry.seq),
        ..JobQuery::default()
    };
    assert!(service.list_jobs(&paged).expect("list").jobs.is_empty());

    let detail = service.get_job("a", &id).expect("job");
    let states: Vec<JobState> = detail.entries.iter().map(|e| e.state).collect();
    assert_eq!(
        states,
        [JobState::Waiting, JobState::Running, JobState::Done]
    );
    assert!(detail.log.is_some_and(|log| log.contains("brochure.pdf")));
    assert_eq!(
        service.get_job("a", "nope").unwrap_err().code,
        ErrorCode::NoSuchJob
    );
    assert_eq!(
        service.get_job("b", &id).unwrap_err().code,
        ErrorCode::NoSuchHotfolder
    );

    let seen = drain(&notes);
    let changed: Vec<JobState> = seen
        .iter()
        .filter_map(|n| match n {
            Notification::JobChanged { hotfolder, entry } if hotfolder == "a" => Some(entry.state),
            _ => None,
        })
        .collect();
    assert_eq!(changed, states);
    assert!(
        seen.iter()
            .any(|n| matches!(n, Notification::StatusChanged { .. }))
    );
    service.stop();
}

/// `pause` keeps new files out until `resume`; a disabled hotfolder cannot be paused.
#[test]
fn pause_and_resume() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let folders = site.folder("a", BOOKLET, "") + &site.folder("off", BOOKLET, "enabled = false");
    let service = site.start(&site.toml("", &folders));
    service.pause("a").expect("pause");
    let paused = |service: &Service| {
        service.status().expect("status").hotfolders[0].state == FolderState::Paused
    };
    wait_for("the paused state", || paused(&service));
    drop_file(&source, &site.dir("a", "in"), "brochure.pdf");
    thread::sleep(Duration::from_secs(2));
    assert!(site.jobs("a").is_empty(), "no job while paused");
    service.resume("a").expect("resume");
    site.wait_state("a", JobState::Done, 1);
    assert!(!paused(&service));
    assert_eq!(
        service.pause("off").unwrap_err().code,
        ErrorCode::NotAllowed
    );
    assert_eq!(
        service.pause("nope").unwrap_err().code,
        ErrorCode::NoSuchHotfolder
    );
    service.stop();
}

/// `cancel` ends a running and a waiting job on the error path; `retry` puts the inputs back
/// as a new job that names the old one.
#[test]
fn cancel_and_retry() {
    let Some(source) = fixture("book-1024.pdf") else {
        return;
    };
    let site = Site::new();
    let folders = site.folder("a", NUP, "concurrency = 1");
    let service = site.start(&site.toml("max_parallel = 1", &folders));
    let input = site.dir("a", "in");
    drop_file(&source, &input, "one.pdf");
    wait_for("the first job running", || {
        site.jobs("a").iter().any(|e| e.state == JobState::Running)
    });
    drop_file(&source, &input, "two.pdf");
    wait_for("the second job waiting", || {
        site.jobs("a")
            .iter()
            .any(|e| e.state == JobState::Waiting && e.inputs[0].name == "two.pdf")
    });
    let jobs = site.jobs("a");
    let by_name = |name: &str| {
        jobs.iter()
            .find(|e| e.inputs[0].name == name)
            .expect("job")
            .job
            .clone()
    };
    let (one, two) = (by_name("one.pdf"), by_name("two.pdf"));
    service.cancel("a", &two).expect("cancel waiting");
    service.cancel("a", &one).expect("cancel running");
    let jobs = site.wait_state("a", JobState::Error, 2);
    for job in &jobs {
        assert_eq!(job.error.as_ref().expect("error").code, "E_HF_CANCELLED");
    }
    let error = site.dir("a", "error");
    assert!(error.join("one.pdf").exists() && error.join("two.pdf").exists());
    assert_eq!(
        service.cancel("a", &one).unwrap_err().code,
        ErrorCode::NotAllowed
    );
    assert_eq!(
        service.retry_actions("a", &one).unwrap_err().code,
        ErrorCode::NotAllowed
    );

    let again = service.retry("a", &two).expect("retry");
    assert!(!error.join("two.pdf").exists());
    wait_for("the new job", || {
        site.jobs("a").iter().any(|e| e.job == again)
    });
    let new = site
        .jobs("a")
        .into_iter()
        .find(|e| e.job == again)
        .expect("new job");
    assert_eq!(new.retry_of.as_deref(), Some(two.as_str()));
    assert_eq!(new.inputs[0].name, "two.pdf");
    assert_eq!(
        service.retry("a", &again).unwrap_err().code,
        ErrorCode::NotAllowed,
        "the new job has not failed"
    );
    service.cancel("a", &again).expect("cancel the new job");
    service.stop();
}

/// `retry_actions` runs a failed post action again once its cause is gone.
#[test]
fn failed_actions_run_again() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let copies = site.path().join("copies");
    // A file where the folder should be: the copy fails.
    fs::write(&copies, b"in the way").expect("blocker");
    let extra = format!(
        "post_actions = [ {{ copy = {{ to = '{}' }} }} ]",
        copies.display()
    );
    let folders = site.folder("a", BOOKLET, &extra);
    let service = site.start(&site.toml("", &folders));
    drop_file(&source, &site.dir("a", "in"), "brochure.pdf");
    wait_for("the failed action", || {
        site.jobs("a")
            .iter()
            .any(|e| e.actions.iter().any(|a| !a.ok))
    });
    let id = site.jobs("a")[0].job.clone();
    fs::remove_file(&copies).expect("remove blocker");
    fs::create_dir(&copies).expect("folder");
    service.retry_actions("a", &id).expect("retry actions");
    // The retry journals the job without the failed result first: wait for the new one.
    wait_for("the action again", || {
        let actions = &site.jobs("a")[0].actions;
        !actions.is_empty() && actions.iter().all(|a| a.ok)
    });
    assert_eq!(fs::read_dir(&copies).expect("copies").count(), 1);
    assert_eq!(
        service.retry_actions("a", &id).unwrap_err().code,
        ErrorCode::NotAllowed,
        "no action failed any more"
    );
    service.stop();
}

/// `get_config`, `validate_config` and `save_config` with its hash check; a saved
/// configuration runs at once.
#[test]
fn configuration_is_read_checked_and_saved() {
    let site = Site::new();
    let first = site.toml("", &site.folder("a", BOOKLET, ""));
    let service = site.start(&first);
    let read = service.get_config().expect("read");
    assert_eq!(read.toml, first);
    let broken = service.validate_config("schema_version = ").expect("check");
    assert_eq!(broken[0].code, "E_HF_CONFIG_SYNTAX");
    assert!(service.validate_config(&first).expect("check").is_empty());

    let second = site.toml(
        "",
        &(site.folder("a", BOOKLET, "") + &site.folder("b", BOOKLET, "")),
    );
    let stale = service.save_config(&second, "0000").unwrap_err();
    assert_eq!(stale.code, ErrorCode::Conflict);
    let invalid = service
        .save_config("schema_version = ", &read.hash)
        .unwrap_err();
    assert_eq!(invalid.code, ErrorCode::InvalidConfig);
    assert_eq!(invalid.findings[0].code, "E_HF_CONFIG_SYNTAX");
    assert_eq!(fs::read_to_string(site.config_path()).expect("file"), first);

    let saved = service.save_config(&second, &read.hash).expect("save");
    assert_eq!(
        fs::read_to_string(site.config_path()).expect("file"),
        second
    );
    let status = service.status().expect("status");
    assert_eq!(status.config_hash, saved.hash);
    let names: Vec<&str> = status.hotfolders.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(names, ["a", "b"]);
    assert_eq!(
        service.save_config(&first, &read.hash).unwrap_err().code,
        ErrorCode::Conflict,
        "the old hash no longer matches"
    );
    service.stop();
}

/// `test_file` says whether and how a file would be processed, with the planned outputs.
#[test]
fn a_test_run_explains_a_file() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let extra = "filter = { glob = ['*.pdf'] }\nparams = { bleed = '3mm' }";
    let service = site.start(&site.toml("", &site.folder("a", BOOKLET, extra)));
    service.pause("a").expect("pause");
    let input = site.dir("a", "in");
    fs::copy(&source, input.join("brochure.pdf")).expect("copy");
    fs::write(input.join("notes.txt"), b"x").expect("text");
    fs::copy(&source, input.join(".hidden.pdf")).expect("copy");

    let good = service
        .test_file("a", &input.join("brochure.pdf"))
        .expect("test");
    assert!(good.candidate, "{good:?}");
    assert!(good.reasons.is_empty());
    assert_eq!(good.template, BOOKLET);
    assert_eq!(good.params["bleed"].value, "3mm");
    assert_eq!(good.params["bleed"].origin, "hotfolder");
    let outputs = good.outputs.expect("outputs");
    assert!(outputs.iter().any(|o| o.ends_with(".pdf")), "{outputs:?}");
    assert!(
        fs::read_dir(input.join("..").join("out"))
            .expect("out")
            .count()
            == 0
    );

    let text = service
        .test_file("a", &input.join("notes.txt"))
        .expect("test");
    assert!(!text.candidate);
    assert_eq!(text.reasons, ["no-glob-match"]);
    let hidden = service
        .test_file("a", &input.join(".hidden.pdf"))
        .expect("test");
    assert_eq!(hidden.reasons, ["hidden"]);
    assert_eq!(
        service
            .test_file("b", &input.join("brochure.pdf"))
            .unwrap_err()
            .code,
        ErrorCode::NoSuchHotfolder
    );
    service.stop();
}

fn write_in(dir: &Path, name: &str, bytes: &[u8]) {
    let part = dir.join(format!("{name}.part"));
    fs::write(&part, bytes).expect("write");
    fs::rename(part, dir.join(name)).expect("rename");
}

/// Two failed jobs of the same name: `retry` takes back the files of the job it names, from
/// where they went in the error folder, with their data source, under their own names.
#[test]
fn a_retry_takes_back_the_files_of_its_own_job() {
    let site = Site::new();
    let folders = site.folder("a", NUP, "data = { pattern = '{name}.csv' }");
    let service = site.start(&site.toml("", &folders));
    let input = site.dir("a", "in");
    write_in(&input, "x.csv", b"name\nfirst\n");
    write_in(&input, "x.pdf", b"first, not a PDF");
    site.wait_state("a", JobState::Error, 1);
    write_in(&input, "x.csv", b"name\nsecond\n");
    write_in(&input, "x.pdf", b"second, not a PDF");
    let jobs = site.wait_state("a", JobState::Error, 2);
    service.pause("a").expect("pause");
    let second = jobs
        .iter()
        .find(|e| e.error_files.iter().any(|f| f.to == "x-2.pdf"))
        .expect("the second job names its numbered input");
    assert!(
        second
            .error_files
            .iter()
            .any(|f| f.name == "x.csv" && f.to == "x-2.csv"),
        "{:?}",
        second.error_files
    );
    let error = site.dir("a", "error");
    let again = service.retry("a", &second.job).expect("retry");
    assert_eq!(
        fs::read(input.join("x.pdf")).expect("input"),
        b"second, not a PDF"
    );
    assert_eq!(
        fs::read(input.join("x.csv")).expect("data"),
        b"name\nsecond\n"
    );
    assert_eq!(
        fs::read(error.join("x.pdf")).expect("first"),
        b"first, not a PDF"
    );
    assert!(!error.join("x-2.pdf").exists() && !error.join("x-2.csv").exists());
    service.resume("a").expect("resume");
    wait_for("the new job", || {
        site.jobs("a").iter().any(|e| e.job == again)
    });
    let new = site
        .jobs("a")
        .into_iter()
        .find(|e| e.job == again)
        .expect("new job");
    assert_eq!(new.retry_of.as_deref(), Some(second.job.as_str()));
    assert_ne!(
        new.error.as_ref().map(|e| e.code.as_str()),
        Some("E_HF_DATA_MISSING")
    );
    service.stop();
}

/// The planned outputs follow `output_pattern` and the sidecar's `output_subdir`.
#[test]
fn a_test_run_names_the_outputs_as_a_job_would() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let extra = "output_pattern = '{name}-{hotfolder}.pdf'";
    let service = site.start(&site.toml("", &site.folder("a", BOOKLET, extra)));
    service.pause("a").expect("pause");
    let input = site.dir("a", "in");
    fs::write(
        input.join("brochure.spork.json"),
        r#"{"schema_version":1,"output_subdir":"sub"}"#,
    )
    .expect("sidecar");
    fs::copy(&source, input.join("brochure.pdf")).expect("copy");
    let test = service
        .test_file("a", &input.join("brochure.pdf"))
        .expect("test");
    assert_eq!(
        test.outputs,
        Some(vec!["sub/brochure-a.pdf".to_owned()]),
        "{test:?}"
    );
    service.stop();
}

/// A sidecar of another delivery in the input folder stops `retry`: it would set the
/// template and parameters of the new job.
#[test]
fn a_retry_refuses_a_sidecar_in_the_way() {
    let site = Site::new();
    let service = site.start(&site.toml("", &site.folder("a", NUP, "")));
    let input = site.dir("a", "in");
    write_in(&input, "x.spork.json", br#"{"schema_version":1}"#);
    write_in(&input, "x.pdf", b"not a PDF");
    let jobs = site.wait_state("a", JobState::Error, 1);
    service.pause("a").expect("pause");
    let error = site.dir("a", "error");
    assert!(error.join("x.spork.json").exists());
    fs::write(
        input.join("x.spork.json"),
        br#"{"schema_version":1,"output_subdir":"other"}"#,
    )
    .expect("other sidecar");
    let refused = service.retry("a", &jobs[0].job).unwrap_err();
    assert_eq!(refused.code, ErrorCode::NotAllowed, "{refused}");
    assert!(error.join("x.pdf").exists() && error.join("x.spork.json").exists());
    assert!(!input.join("x.pdf").exists());
    service.stop();
}

/// An input rejected without a run (too large) keeps the id and `retry_of` its retry
/// announced.
#[test]
fn a_rejected_retry_keeps_its_announced_id() {
    let site = Site::new();
    let service = site.start(&site.toml("", &site.folder("a", NUP, "max_file_mb = 1")));
    let input = site.dir("a", "in");
    write_in(&input, "big.pdf", &vec![b'x'; 1_500_000]);
    let jobs = site.wait_state("a", JobState::Error, 1);
    let first = jobs[0].job.clone();
    let again = service.retry("a", &first).expect("retry");
    wait_for("the announced job", || {
        site.jobs("a").iter().any(|e| e.job == again)
    });
    let new = site
        .jobs("a")
        .into_iter()
        .find(|e| e.job == again)
        .expect("new job");
    assert_eq!(new.state, JobState::Error);
    assert_eq!(new.retry_of.as_deref(), Some(first.as_str()));
    service.stop();
}

/// Two failed batches retried within one quiet window stay two jobs, each with the id its
/// retry announced.
#[test]
fn retried_batches_keep_their_boundaries() {
    let site = Site::new();
    let folders = site.folder("a", NUP, "mode = { batch = { quiet_seconds = 1.0 } }");
    let service = site.start(&site.toml("", &folders));
    let input = site.dir("a", "in");
    write_in(&input, "a.pdf", b"not a PDF");
    write_in(&input, "b.pdf", b"not a PDF");
    site.wait_state("a", JobState::Error, 1);
    write_in(&input, "c.pdf", b"not a PDF");
    write_in(&input, "d.pdf", b"not a PDF");
    let jobs = site.wait_state("a", JobState::Error, 2);
    assert!(jobs.iter().all(|j| j.inputs.len() == 2), "{jobs:?}");
    service.pause("a").expect("pause");
    let first = service.retry("a", &jobs[0].job).expect("retry");
    let second = service.retry("a", &jobs[1].job).expect("retry");
    service.resume("a").expect("resume");
    wait_for("both announced jobs", || {
        let all = site.jobs("a");
        [&first, &second]
            .iter()
            .all(|id| all.iter().any(|e| &&e.job == id))
    });
    for (id, old) in [(&first, &jobs[0]), (&second, &jobs[1])] {
        let new = site
            .jobs("a")
            .into_iter()
            .find(|e| &e.job == id)
            .expect("job");
        assert_eq!(new.retry_of.as_deref(), Some(old.job.as_str()));
        let names: Vec<&str> = new.inputs.iter().map(|i| i.name.as_str()).collect();
        let before: Vec<&str> = old.inputs.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, before);
    }
    service.stop();
}

/// A retried job that waits when the runtime restarts (here by `save_config`) keeps its
/// `retry_of` in every later journal line.
#[test]
fn a_restart_keeps_the_retry_of_a_waiting_job() {
    let Some(source) = fixture("book-1024.pdf") else {
        return;
    };
    let site = Site::new();
    let folders = site.folder("a", NUP, "concurrency = 1");
    let toml = site.toml("max_parallel = 1", &folders);
    let service = site.start(&toml);
    let input = site.dir("a", "in");
    write_in(&input, "x.pdf", b"not a PDF");
    let failed = site.wait_state("a", JobState::Error, 1)[0].job.clone();
    drop_file(&source, &input, "slow.pdf");
    wait_for("the slow job running", || {
        site.jobs("a").iter().any(|e| e.state == JobState::Running)
    });
    let again = service.retry("a", &failed).expect("retry");
    wait_for("the retried job waiting", || {
        site.jobs("a")
            .iter()
            .any(|e| e.job == again && e.state == JobState::Waiting)
    });
    let hash = service.get_config().expect("config").hash;
    service
        .save_config(&format!("{toml}# saved again\n"), &hash)
        .expect("save");
    let slow = site
        .jobs("a")
        .into_iter()
        .find(|e| e.inputs[0].name == "slow.pdf")
        .expect("slow job")
        .job;
    let _ = service.cancel("a", &slow);
    wait_for("the retried job to end", || {
        site.jobs("a")
            .iter()
            .any(|e| e.job == again && e.state == JobState::Error)
    });
    let lines: Vec<Entry> = Journal::load(&site.state(), "a")
        .expect("journal")
        .0
        .into_iter()
        .filter(|e| e.job == again)
        .collect();
    assert!(lines.len() >= 3, "{lines:?}");
    for line in &lines {
        assert_eq!(line.retry_of.as_deref(), Some(failed.as_str()), "{line:?}");
    }
    service.stop();
}

/// A cancel acknowledged just before the service stops still ends the job with
/// `E_HF_CANCELLED`. The window where the stop overtakes the result is too narrow to hit
/// reliably; this guards the outcome either way.
#[test]
fn a_cancel_before_a_stop_is_kept() {
    let Some(source) = fixture("book-1024.pdf") else {
        return;
    };
    let site = Site::new();
    let toml = site.toml("max_parallel = 1", &site.folder("a", NUP, ""));
    let service = site.start(&toml);
    drop_file(&source, &site.dir("a", "in"), "one.pdf");
    wait_for("the job running", || {
        site.jobs("a").iter().any(|e| e.state == JobState::Running)
    });
    let id = site.jobs("a")[0].job.clone();
    service.cancel("a", &id).expect("cancel");
    service.stop();
    let last = site
        .jobs("a")
        .into_iter()
        .find(|e| e.job == id)
        .expect("job");
    assert_eq!(last.state, JobState::Error, "{last:?}");
    assert_eq!(last.error.as_ref().expect("error").code, "E_HF_CANCELLED");
}

/// `retry_actions` journals the retry before it starts: one that a reload interrupts runs
/// again afterwards.
#[cfg(unix)]
#[test]
fn an_interrupted_action_retry_runs_again() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let marker = site.path().join("go");
    let count = site.path().join("count");
    let script = format!(
        "if [ -f '{}' ]; then echo x >> '{}'; sleep 60; else exit 1; fi",
        marker.display(),
        count.display()
    );
    let extra = format!(
        "post_actions = [ {{ run = {{ program = '/bin/sh', args = ['-c', \"{script}\"] }} }} ]"
    );
    let toml = site.toml("", &site.folder("a", BOOKLET, &extra));
    let service = site.start(&toml);
    drop_file(&source, &site.dir("a", "in"), "brochure.pdf");
    wait_for("the failed action", || {
        site.jobs("a")
            .iter()
            .any(|e| e.actions.iter().any(|a| !a.ok))
    });
    let id = site.jobs("a")[0].job.clone();
    fs::write(&marker, b"").expect("marker");
    service.retry_actions("a", &id).expect("retry actions");
    let runs = || fs::read_to_string(&count).map_or(0, |t| t.lines().count());
    wait_for("the retried action running", || runs() == 1);
    let hash = service.get_config().expect("config").hash;
    service
        .save_config(&format!("{toml}# saved again\n"), &hash)
        .expect("save");
    wait_for("the action running again", || runs() == 2);
    service.stop();
}

/// A file that replaces a restored input before it is stable is another delivery: its job
/// gets its own id and no `retry_of`.
#[test]
fn a_replaced_retry_input_is_another_delivery() {
    let site = Site::new();
    let service = site.start(&site.toml("", &site.folder("a", NUP, "")));
    let input = site.dir("a", "in");
    // Not rejected at once: the restored file waits for stability, so the replacement wins.
    write_in(&input, "x.pdf", b"not a PDF");
    let first = site.wait_state("a", JobState::Error, 1)[0].job.clone();
    let again = service.retry("a", &first).expect("retry");
    fs::write(input.join("x.pdf"), b"another file, not a PDF either").expect("replace");
    let jobs = site.wait_state("a", JobState::Error, 2);
    let new = jobs.iter().find(|e| e.job != first).expect("new job");
    assert_ne!(new.job, again, "{new:?}");
    assert_eq!(new.retry_of, None, "{new:?}");
    service.stop();
}

/// A restart between `retry` and the new job keeps the restored inputs in the input folder:
/// the job is made afterwards, under the announced id.
#[test]
fn a_restart_after_a_retry_keeps_its_inputs() {
    let site = Site::new();
    let toml = site.toml("", &site.folder("a", NUP, ""));
    let service = site.start(&toml);
    let input = site.dir("a", "in");
    write_in(&input, "x.pdf", b"not a PDF");
    let first = site.wait_state("a", JobState::Error, 1)[0].job.clone();
    service.pause("a").expect("pause");
    let again = service.retry("a", &first).expect("retry");
    let hash = service.get_config().expect("config").hash;
    service
        .save_config(&format!("{toml}# saved again\n"), &hash)
        .expect("save");
    wait_for("the announced job", || {
        site.jobs("a").iter().any(|e| e.job == again)
    });
    let new = site
        .jobs("a")
        .into_iter()
        .find(|e| e.job == again)
        .expect("new job");
    assert_eq!(new.retry_of.as_deref(), Some(first.as_str()));
    service.stop();
}

/// `test_file` leaves out the data source of another input, as discovery does.
#[test]
fn a_test_run_names_a_data_source() {
    let site = Site::new();
    let extra = "filter = { glob = ['*'] }\ndata = { pattern = 'shared.csv' }";
    let service = site.start(&site.toml("", &site.folder("a", NUP, extra)));
    service.pause("a").expect("pause");
    let input = site.dir("a", "in");
    write_in(&input, "x.pdf", b"not a PDF");
    write_in(&input, "shared.csv", b"a,b\n1,2\n");
    let data = service
        .test_file("a", &input.join("shared.csv"))
        .expect("test");
    assert!(!data.candidate, "{data:?}");
    assert_eq!(data.reasons, ["data-source"]);
    service.stop();
}

/// A data rule that names the input itself does not let a retry replace a newer delivery.
#[test]
fn a_retry_keeps_a_newer_delivery_of_its_own_data_source() {
    let site = Site::new();
    let extra = "data = { pattern = '{name}.{ext}' }";
    let service = site.start(&site.toml("", &site.folder("a", NUP, extra)));
    let input = site.dir("a", "in");
    write_in(&input, "x.pdf", b"not a PDF");
    let first = site.wait_state("a", JobState::Error, 1)[0].job.clone();
    service.pause("a").expect("pause");
    write_in(&input, "x.pdf", b"the newer delivery");
    let refused = service.retry("a", &first).unwrap_err();
    assert_eq!(refused.code, ErrorCode::NotAllowed, "{refused:?}");
    assert_eq!(
        fs::read(input.join("x.pdf")).expect("newer"),
        b"the newer delivery"
    );
    service.stop();
}

/// A restored job cancelled while its sidecar is not yet stable takes the sidecar along: a
/// later file of the same name does not get its parameters.
#[test]
fn a_cancelled_restored_job_takes_its_sidecar() {
    let Some(source) = fixture("book-1024.pdf") else {
        return;
    };
    let site = Site::new();
    let folders = site.folder("a", NUP, "concurrency = 1");
    let toml = site.toml("max_parallel = 1", &folders);
    let service = site.start(&toml);
    let input = site.dir("a", "in");
    drop_file(&source, &input, "slow.pdf");
    wait_for("the slow job running", || {
        site.jobs("a").iter().any(|e| e.state == JobState::Running)
    });
    write_in(
        &input,
        "x.spork.json",
        br#"{"schema_version":1,"params":{}}"#,
    );
    write_in(&input, "x.pdf", b"not a PDF");
    wait_for("x waiting", || {
        site.jobs("a")
            .iter()
            .any(|e| e.inputs[0].name == "x.pdf" && e.state == JobState::Waiting)
    });
    let x = site
        .jobs("a")
        .into_iter()
        .find(|e| e.inputs[0].name == "x.pdf")
        .expect("x")
        .job;
    // A long stability interval after the reload: the restored job stays held.
    let hash = service.get_config().expect("config").hash;
    let slow = toml.replace("interval_seconds = 0.1", "interval_seconds = 60");
    service.save_config(&slow, &hash).expect("save");
    service.cancel("a", &x).expect("cancel");
    let error = site.dir("a", "error");
    wait_for("x in the error folder", || error.join("x.pdf").exists());
    assert!(error.join("x.spork.json").exists());
    assert!(!input.join("x.spork.json").exists());
    service.stop();
}
