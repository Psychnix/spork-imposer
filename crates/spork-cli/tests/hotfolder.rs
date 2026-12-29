// SPDX-License-Identifier: GPL-3.0-or-later

//! Integration tests of the hotfolder runtime (spec `hotfolder` 14) with real folders and the
//! built `spork` program. They live here because they need that program.
//!
//! Tests with a fixture (`cargo xtask gen-fixtures`) are skipped with a note when it is missing,
//! unless `SPORK_REQUIRE_FIXTURES` is set.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use spork_automation::config::{self, Config};
use spork_automation::journal::{
    Entry, InputRecord, JobState, Journal, format_utc, last_states, new_job_id, sha256_file,
};
use spork_automation::runtime::{RuntimeHandle, RuntimeOptions, start};
use spork_automation::{Clock as _, SystemClock, stability};
use tempfile::TempDir;

const SPORK: &str = env!("CARGO_BIN_EXE_spork");
const BOOKLET: &str = "template.booklet-saddle";
const NUP: &str = "template.flat-nup";
const DEADLINE: Duration = Duration::from_secs(90);

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/generated")
}

/// A fixture file, or `None` with a note when it is missing (an error with
/// `SPORK_REQUIRE_FIXTURES`).
fn fixture(name: &str) -> Option<PathBuf> {
    let path = fixtures_dir().join(name);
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

/// The folders of one test.
struct Site {
    root: TempDir,
}

/// The settings of one hotfolder.
struct Folder<'a> {
    name: &'a str,
    template: &'a str,
    checks: u32,
    max_wait_minutes: f64,
    /// More keys of the `[[hotfolder]]` table.
    extra: &'a str,
}

impl<'a> Folder<'a> {
    fn new(name: &'a str) -> Self {
        Self {
            name,
            template: BOOKLET,
            checks: 2,
            max_wait_minutes: 1.0,
            extra: "",
        }
    }
}

impl Site {
    fn new() -> Self {
        Self {
            root: tempfile::tempdir().expect("temp dir"),
        }
    }

    fn state(&self) -> PathBuf {
        self.root.path().join("state")
    }

    fn dir(&self, hotfolder: &str, which: &str) -> PathBuf {
        let dir = self.root.path().join(hotfolder).join(which);
        fs::create_dir_all(&dir).expect("folder");
        dir
    }

    fn config(&self, service: &str, folders: &[Folder<'_>]) -> Config {
        let text = |path: PathBuf| format!("'{}'", path.display());
        let mut toml = format!(
            "schema_version = 1\n[service]\nstate_dir = {}\nlanguage = \"de\"\n{service}\n",
            text(self.state())
        );
        if !service.contains("poll_seconds") {
            toml.push_str("poll_seconds = 0.3\n");
        }
        for folder in folders {
            let name = folder.name;
            toml.push_str(&format!(
                "[[hotfolder]]\nname = \"{name}\"\ninput_dir = {}\noutput_dir = {}\n\
                 error_dir = {}\ndone = {{ dir = {} }}\ntemplate = \"{}\"\n\
                 stability = {{ interval_seconds = 0.1, checks = {}, max_wait_minutes = {} }}\n\
                 {}\n",
                text(self.dir(name, "in")),
                text(self.dir(name, "out")),
                text(self.dir(name, "error")),
                text(self.dir(name, "done")),
                folder.template,
                folder.checks,
                folder.max_wait_minutes,
                folder.extra,
            ));
        }
        config::parse(&toml).expect("configuration")
    }

    fn journal(&self, hotfolder: &str) -> Vec<Entry> {
        Journal::load(&self.state(), hotfolder).expect("journal").0
    }

    /// The last entry of every job.
    fn jobs(&self, hotfolder: &str) -> Vec<Entry> {
        last_states(&self.journal(hotfolder))
    }

    fn wait_states(&self, hotfolder: &str, state: JobState, count: usize) -> Vec<Entry> {
        wait_for(&format!("{count} job(s) {state:?} in {hotfolder}"), || {
            self.jobs(hotfolder)
                .iter()
                .filter(|e| e.state == state)
                .count()
                >= count
        });
        self.jobs(hotfolder)
    }
}

fn options() -> RuntimeOptions {
    let mut options = RuntimeOptions::new(PathBuf::from(SPORK), Arc::new(SystemClock::new()));
    options.extra_args = vec!["--no-user-library".to_owned()];
    options
}

fn run(config: Config) -> RuntimeHandle {
    start(config, options()).expect("start")
}

fn names(dir: &Path) -> BTreeSet<String> {
    fs::read_dir(dir)
        .expect("read folder")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect()
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// Puts a file into a folder in one step.
fn drop_file(source: &Path, dir: &Path, name: &str) {
    let part = dir.join(format!("{name}.part"));
    fs::copy(source, &part).expect("copy");
    fs::rename(part, dir.join(name)).expect("rename");
}

/// The bytes of a plain run of the command line with the input, template and time of a
/// finished job. The document ids of a PDF come from the request, which holds the paths of the
/// inputs and outputs, so the run uses the same ones: the input folder and the staging folder
/// of the job. The runtime must be stopped.
fn plain_run(site: &Site, template: &str, source: &Path, job: &Entry) -> Vec<u8> {
    let input = site.dir("a", "in").join(&job.inputs[0].name);
    fs::copy(source, &input).expect("copy");
    let staging = site.dir("a", "out").join(".spork-staging").join(&job.job);
    let out = spork_automation::exec::out_dir(&staging);
    fs::create_dir_all(&out).expect("folder");
    let output = Command::new(SPORK)
        .current_dir(&out)
        .args(["impose", "--template", template])
        .arg(&input)
        .arg("-o")
        .arg(&out)
        .args(["--now", &format_utc(job.now), "--lang", "de"])
        .args(["--no-user-library", "--json"])
        .output()
        .expect("run spork");
    assert!(output.status.success(), "{}", output.status);
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).expect("report");
    let path = report["files"][0]["path"].as_str().expect("a file");
    let bytes = fs::read(path).expect("output");
    fs::remove_dir_all(staging).expect("remove");
    fs::remove_file(input).expect("remove");
    bytes
}

fn only_file(dir: &Path) -> PathBuf {
    let files = names(dir);
    let mut files = files.iter().filter(|n| !n.starts_with('.'));
    let file = files.next().expect("a file");
    assert!(files.next().is_none(), "one file in {}", dir.display());
    dir.join(file)
}

fn staging_is_empty(site: &Site, hotfolder: &str) -> bool {
    let staging = site.dir(hotfolder, "out").join(".spork-staging");
    !staging.exists() || names(&staging).is_empty()
}

/// Waits until the staging folder is empty. The runtime journals a job's state before it
/// removes the staging folder of the attempt (a restart clears folders left behind), so a
/// test that saw the state may look before the folder is gone.
fn wait_for_empty_staging(site: &Site, hotfolder: &str) {
    wait_for("an empty staging folder", || {
        staging_is_empty(site, hotfolder)
    });
}

/// Spec 14.1: a file written in pieces is one job, made after the last piece.
#[test]
fn a_file_written_in_pieces_is_one_job() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let mut folder = Folder::new("a");
    folder.checks = 8;
    let handle = run(site.config("", &[folder]));
    let bytes = fs::read(&source).expect("fixture");
    let mut file = fs::File::create(site.dir("a", "in").join("x.pdf")).expect("create");
    for piece in bytes.chunks(bytes.len().div_ceil(10)) {
        file.write_all(piece).expect("write");
        file.flush().expect("flush");
        thread::sleep(Duration::from_millis(200));
    }
    drop(file);
    let jobs = site.wait_states("a", JobState::Done, 1);
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].inputs[0].size, bytes.len() as u64);

    // A file renamed from `.part` is one job too.
    drop_file(&source, &site.dir("a", "in"), "y.pdf");
    let jobs = site.wait_states("a", JobState::Done, 2);
    thread::sleep(Duration::from_secs(1));
    assert_eq!(jobs.len(), 2);
    assert_eq!(site.jobs("a").len(), 2);
    handle.stop();
}

/// Spec 14.2 and 14.3: one file, and the same bytes as the command line writes.
#[test]
fn one_file_gives_the_bytes_of_the_command_line() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let config = site.config("", &[Folder::new("a")]);
    drop_file(&source, &site.dir("a", "in"), "a5.pdf");
    let handle = run(config);
    let jobs = site.wait_states("a", JobState::Done, 1);
    wait_for("the input in done", || {
        names(&site.dir("a", "done")) == set(&["a5.pdf"])
    });
    let states: Vec<JobState> = site.journal("a").iter().map(|e| e.state).collect();
    assert_eq!(
        states,
        [JobState::Waiting, JobState::Running, JobState::Done]
    );
    assert!(names(&site.dir("a", "in")).is_empty());
    let output = only_file(&site.dir("a", "out"));
    assert_eq!(
        jobs[0].outputs,
        [output.file_name().unwrap().to_string_lossy().into_owned()]
    );
    assert!(jobs[0].issues.is_some());
    wait_for_empty_staging(&site, "a");
    handle.stop();
    // Not `assert_eq!`: a difference would print both files.
    assert!(
        fs::read(&output).expect("output") == plain_run(&site, BOOKLET, &source, &jobs[0]),
        "the bytes differ"
    );
}

/// Spec 14.4: files of one group are one job.
#[test]
fn a_group_is_one_job() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let mut folder = Folder::new("a");
    folder.extra = "mode = { batch = { quiet_seconds = 1.5, \
                    group = '(?P<group>.+)_(cover|inhalt)\\.pdf' } }";
    let config = site.config("", &[folder]);
    let input = site.dir("a", "in");
    let handle = run(config);
    let written = Instant::now();
    drop_file(&source, &input, "x_inhalt.pdf");
    drop_file(&source, &input, "x_cover.pdf");
    drop_file(&source, &input, "y_cover.pdf");
    let jobs = site.wait_states("a", JobState::Done, 2);
    assert!(written.elapsed() >= Duration::from_millis(1500));
    let groups: BTreeSet<Vec<String>> = jobs
        .iter()
        .map(|j| j.inputs.iter().map(|i| i.name.clone()).collect())
        .collect();
    let expected: BTreeSet<Vec<String>> = [
        vec!["x_cover.pdf".to_owned(), "x_inhalt.pdf".to_owned()],
        vec!["y_cover.pdf".to_owned()],
    ]
    .into();
    assert_eq!(groups, expected);
    handle.stop();
}

/// A sidecar that changes while its input waits in a batch holds the batch back.
#[test]
fn a_changing_sidecar_holds_back_its_batch() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let mut folder = Folder::new("a");
    folder.extra = "mode = { batch = { quiet_seconds = 2.0 } }";
    let config = site.config("", &[folder]);
    let input = site.dir("a", "in");
    let sidecar = input.join("x.spork.json");
    let text = |n: u32| format!(r#"{{"schema_version":1,"params":{{"bleed":"{n}mm"}}}}"#);
    fs::write(&sidecar, text(0)).expect("sidecar");
    let handle = run(config);
    drop_file(&source, &input, "x.pdf");
    // Stable after a few tenths of a second: the input waits in its batch.
    thread::sleep(Duration::from_millis(800));
    // Longer than the rest of the quiet time: no job while the sidecar changes.
    let started = Instant::now();
    let mut n = 0;
    while started.elapsed() < Duration::from_millis(3000) {
        n += 1;
        fs::write(&sidecar, text(n % 3 + 1)).expect("sidecar");
        thread::sleep(Duration::from_millis(150));
    }
    assert!(site.jobs("a").is_empty(), "a job while the sidecar changed");
    let jobs = site.wait_states("a", JobState::Done, 1);
    assert_eq!(jobs[0].params["bleed"], format!("{}mm", n % 3 + 1));
    handle.stop();
}

/// A data source that a pending candidate needs stays in the input folder.
#[test]
fn a_shared_data_source_stays_for_pending_inputs() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let mut folder = Folder::new("a");
    folder.max_wait_minutes = 0.05;
    folder.extra = "data = { pattern = 'shared.csv' }";
    let config = site.config("", &[folder]);
    let input = site.dir("a", "in");
    fs::write(input.join("shared.csv"), "name\nA\n").expect("data");
    drop_file(&source, &input, "a.pdf");
    let handle = run(config);
    // `b.pdf` keeps changing until the job of `a.pdf` has ended.
    let b = input.join("b.pdf");
    let mut n = 0_u8;
    loop {
        n = n.wrapping_add(1);
        fs::write(&b, [n]).expect("write");
        thread::sleep(Duration::from_millis(50));
        let ended = site
            .jobs("a")
            .iter()
            .any(|e| matches!(e.state, JobState::Done | JobState::Error));
        if ended {
            break;
        }
    }
    assert!(
        input.join("shared.csv").exists(),
        "the data source was taken away"
    );
    wait_for("a job for b.pdf that ended", || {
        site.jobs("a").iter().any(|e| {
            e.inputs.first().is_some_and(|i| i.name == "b.pdf")
                && matches!(e.state, JobState::Done | JobState::Error)
        })
    });
    let b_job = site
        .jobs("a")
        .into_iter()
        .find(|e| e.inputs.first().is_some_and(|i| i.name == "b.pdf"))
        .expect("job of b.pdf");
    let code = b_job.error.map(|e| e.code);
    assert_ne!(code.as_deref(), Some("E_HF_DATA_MISSING"));
    handle.stop();
}

/// A batch whose inputs name different data sources does not run with one of them.
#[test]
fn a_batch_with_two_data_sources_fails() {
    let site = Site::new();
    let mut folder = Folder::new("a");
    folder.extra = "mode = { batch = { quiet_seconds = 0.5, group = '(?P<group>.+)_(a|b)\\.pdf' } }\n\
                    data = { pattern = '{name}.csv' }";
    let config = site.config("", &[folder]);
    let input = site.dir("a", "in");
    for name in ["x_a", "x_b"] {
        fs::write(input.join(format!("{name}.csv")), "name\nA\n").expect("data");
        fs::write(input.join(format!("{name}.pdf")), b"not even a PDF").expect("input");
    }
    let handle = run(config);
    let jobs = site.wait_states("a", JobState::Error, 1);
    assert_eq!(jobs[0].inputs.len(), 2);
    assert_eq!(jobs[0].error.as_ref().unwrap().code, "E_HF_DATA_CONFLICT");
    handle.stop();
    let errors = names(&site.dir("a", "error"));
    assert!(
        errors.contains("x_a.csv") && errors.contains("x_b.csv"),
        "{errors:?}"
    );
}

/// Spec 14.5: sidecar before file name before hotfolder.
#[test]
fn the_sidecar_wins_over_the_file_name_and_the_hotfolder() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let mut folder = Folder::new("a");
    folder.extra = "params = { bleed = \"3mm\" }\nfilename_vars = '(?P<bleed>\\d+mm)_.*'";
    let config = site.config("", &[folder]);
    let input = site.dir("a", "in");
    fs::write(
        input.join("2mm_x.spork.json"),
        r#"{"schema_version":1,"params":{"bleed":"1mm"},"output_subdir":"sub"}"#,
    )
    .expect("sidecar");
    drop_file(&source, &input, "2mm_x.pdf");
    drop_file(&source, &input, "2mm_y.pdf");
    let handle = run(config);
    let jobs = site.wait_states("a", JobState::Done, 2);
    let by_name: BTreeMap<&str, &Entry> = jobs
        .iter()
        .map(|j| (j.inputs[0].name.as_str(), j))
        .collect();
    assert_eq!(by_name["2mm_x.pdf"].params["bleed"], "1mm");
    assert_eq!(by_name["2mm_y.pdf"].params["bleed"], "2mm");
    assert!(by_name["2mm_x.pdf"].outputs[0].starts_with("sub/"));
    wait_for("the sidecar in done", || {
        names(&site.dir("a", "done")).contains("2mm_x.spork.json")
    });
    handle.stop();
}

/// The output pattern takes the hotfolder variables; the variables of the job stay.
#[test]
fn the_output_pattern_names_the_results() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let mut folder = Folder::new("a");
    folder.extra = "params = { bleed = \"2mm\" }\n\
                    output_pattern = '{name}-{param.bleed}-{hotfolder}-{job.name}.pdf'";
    let config = site.config("", &[folder]);
    drop_file(&source, &site.dir("a", "in"), "flyer.pdf");
    let handle = run(config);
    let jobs = site.wait_states("a", JobState::Done, 1);
    assert_eq!(jobs[0].outputs, ["flyer-2mm-a-Broschüre.pdf"]);
    handle.stop();
}

/// Spec 14.6 without the `on_error` action, which comes with M12c.
#[test]
fn an_encrypted_file_takes_the_error_path() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let config = site.config("", &[Folder::new("a")]);
    let locked = site.root.path().join("locked.pdf");
    spork_qpdf::write_encrypted_copy(&source, &locked, "user", "owner").expect("encrypt");
    drop_file(&locked, &site.dir("a", "in"), "locked.pdf");
    let handle = run(config);
    let jobs = site.wait_states("a", JobState::Error, 1);
    let error = jobs[0].error.as_ref().expect("error");
    assert_eq!(error.code, "E_HF_ENCRYPTED");
    assert_eq!(jobs[0].exit_code, Some(2));
    assert_eq!(jobs[0].attempt, 1);
    let dir = site.dir("a", "error");
    assert_eq!(
        names(&dir),
        set(&[
            "locked.pdf",
            "locked.pdf.error.txt",
            "locked.pdf.error.json"
        ])
    );
    let text = fs::read_to_string(dir.join("locked.pdf.error.txt")).expect("text");
    assert!(text.contains("Fehler: E_HF_ENCRYPTED"), "{text}");
    assert!(text.contains("E_SOURCE_ENCRYPTED"), "{text}");
    wait_for_empty_staging(&site, "a");
    wait_for("the error in the snapshot", || {
        handle.snapshot().hotfolders["a"].error == 1
    });
    handle.stop();
}

/// Spec 14.7, first half: a job that a stop ends runs again and gives the same bytes.
#[test]
fn a_stopped_job_runs_again_with_the_same_bytes() {
    let Some(source) = fixture("book-1024.pdf") else {
        return;
    };
    let site = Site::new();
    let mut folder = Folder::new("a");
    folder.template = NUP;
    let folders = [folder];
    drop_file(&source, &site.dir("a", "in"), "book.pdf");
    let handle = run(site.config("", &folders));
    wait_for("the run", || {
        site.journal("a")
            .iter()
            .any(|e| e.state == JobState::Running)
    });
    handle.stop();
    assert_eq!(site.jobs("a")[0].state, JobState::Running);
    assert!(names(&site.dir("a", "in")).contains("book.pdf"));

    let handle = run(site.config("", &folders));
    let jobs = site.wait_states("a", JobState::Done, 1);
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].attempt, 2);
    assert!(
        handle
            .history()
            .iter()
            .any(|e| e.state == JobState::Running && e.attempt == 2)
    );
    handle.stop();
    let output = only_file(&site.dir("a", "out"));
    assert!(
        fs::read(output).expect("output") == plain_run(&site, NUP, &source, &jobs[0]),
        "the bytes differ"
    );
}

/// Writes the journal of one job of hotfolder `a` for `input`; returns the job id.
fn write_journal(site: &Site, input: &Path, states: &[(JobState, u32)]) -> String {
    let probe = stability::probe(input).expect("probe");
    let mut journal = Journal::open(&site.state(), "a").expect("journal");
    let job = new_job_id();
    for &(state, attempt) in states {
        journal
            .append(Entry {
                seq: 0,
                // Now, so that compaction keeps it.
                at: format_utc(SystemClock::new().now_unix()),
                job: job.clone(),
                state,
                attempt,
                inputs: vec![InputRecord {
                    name: input.file_name().unwrap().to_string_lossy().into_owned(),
                    size: probe.size,
                    mtime_ns: probe.mtime_ns,
                    sha256: sha256_file(input).expect("hash"),
                }],
                now: 1_800_000_000,
                params: BTreeMap::new(),
                template: BOOKLET.to_owned(),
                outputs: Vec::new(),
                exit_code: None,
                error: None,
                issues: None,
                duration_ms: None,
                actions: Vec::new(),
                actions_planned: None,
                action_files: Vec::new(),
                action_base: None,
                action_names: Vec::new(),
                actions_wait: false,
                params_cut: Vec::new(),
                retry_of: None,
                error_files: Vec::new(),
                retried: None,
            })
            .expect("append");
    }
    job
}

/// Spec 14.7, second half: a finished job whose input was not moved yet does not run again.
#[test]
fn a_finished_job_is_only_cleared_away() {
    let site = Site::new();
    let config = site.config("", &[Folder::new("a")]);
    let input = site.dir("a", "in").join("x.pdf");
    fs::write(&input, b"not even a PDF").expect("write");
    write_journal(
        &site,
        &input,
        &[
            (JobState::Waiting, 0),
            (JobState::Running, 1),
            (JobState::Done, 1),
        ],
    );
    let handle = run(config);
    wait_for("the input in done", || {
        names(&site.dir("a", "done")) == set(&["x.pdf"])
    });
    thread::sleep(Duration::from_secs(1));
    assert!(handle.history().is_empty());
    assert!(names(&site.dir("a", "in")).is_empty());
    handle.stop();
}

/// A failed job whose input did not reach the error folder finishes its move after a restart
/// and does not run again.
#[test]
fn a_failed_job_is_only_moved_to_the_error_folder() {
    let site = Site::new();
    let config = site.config("", &[Folder::new("a")]);
    let input = site.dir("a", "in").join("x.pdf");
    fs::write(&input, b"not even a PDF").expect("write");
    write_journal(
        &site,
        &input,
        &[
            (JobState::Waiting, 0),
            (JobState::Running, 1),
            (JobState::Error, 1),
        ],
    );
    let handle = run(config);
    wait_for("the input in error", || {
        names(&site.dir("a", "error")).contains("x.pdf")
    });
    thread::sleep(Duration::from_secs(1));
    assert!(handle.history().is_empty());
    assert!(names(&site.dir("a", "in")).is_empty());
    handle.stop();
    let jobs = site.jobs("a");
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].state, JobState::Error);
}

/// A failed job whose input reached the error folder but whose sidecar and data source did
/// not: a restart moves them after it, and leaves a newer sidecar of a file still to come.
#[test]
fn a_restart_moves_the_sidecar_left_behind_by_a_failed_job() {
    let site = Site::new();
    let mut folder = Folder::new("a");
    folder.extra = "data = { pattern = '{name}.csv' }";
    let config = site.config("", &[folder]);
    let input_dir = site.dir("a", "in");
    let input = input_dir.join("x.pdf");
    fs::write(&input, b"not even a PDF").expect("write");
    write_journal(
        &site,
        &input,
        &[
            (JobState::Waiting, 0),
            (JobState::Running, 1),
            (JobState::Error, 1),
        ],
    );
    // The input is in the error folder; its sidecar and data source stayed behind.
    fs::rename(&input, site.dir("a", "error").join("x.pdf")).expect("move");
    fs::write(input_dir.join("x.spork.json"), "{}").expect("sidecar");
    fs::write(input_dir.join("x.csv"), "name\nA\n").expect("data");
    let handle = run(config);
    wait_for("sidecar and data in error", || {
        let error = names(&site.dir("a", "error"));
        error.contains("x.spork.json") && error.contains("x.csv")
    });
    assert!(names(&input_dir).is_empty());
    assert!(handle.history().is_empty());
    handle.stop();
}

/// A sidecar written after the failed job was made belongs to a file still to come: a restart
/// leaves it.
#[test]
fn a_restart_leaves_a_newer_sidecar_of_a_moved_input() {
    let site = Site::new();
    let config = site.config("", &[Folder::new("a")]);
    let input_dir = site.dir("a", "in");
    let input = input_dir.join("x.pdf");
    fs::write(&input, b"not even a PDF").expect("write");
    write_journal(
        &site,
        &input,
        &[
            (JobState::Waiting, 0),
            (JobState::Running, 1),
            (JobState::Error, 1),
        ],
    );
    fs::rename(&input, site.dir("a", "error").join("x.pdf")).expect("move");
    let sidecar = input_dir.join("x.spork.json");
    fs::write(&sidecar, "{}").expect("sidecar");
    // Later than the time the journal gives the job.
    let later = std::time::UNIX_EPOCH + Duration::from_secs(1_900_000_000);
    fs::File::options()
        .write(true)
        .open(&sidecar)
        .and_then(|f| f.set_modified(later))
        .expect("set time");
    let handle = run(config);
    thread::sleep(Duration::from_secs(2));
    assert!(names(&input_dir).contains("x.spork.json"));
    handle.stop();
}

/// Clearing away a finished job at the start keeps a data source that an unfinished job of
/// the journal still needs.
#[test]
fn a_restart_keeps_the_data_source_of_an_unfinished_job() {
    let site = Site::new();
    let mut folder = Folder::new("a");
    folder.extra = "data = { pattern = 'shared.csv' }";
    let config = site.config("", &[folder]);
    let input = site.dir("a", "in");
    fs::write(input.join("shared.csv"), "name\nA\n").expect("data");
    let done = input.join("a.pdf");
    fs::write(&done, b"not even a PDF").expect("write");
    write_journal(
        &site,
        &done,
        &[
            (JobState::Waiting, 0),
            (JobState::Running, 1),
            (JobState::Done, 1),
        ],
    );
    let waiting = input.join("b.pdf");
    fs::write(&waiting, b"not a PDF either").expect("write");
    write_journal(&site, &waiting, &[(JobState::Waiting, 0)]);
    let handle = run(config);
    wait_for("the job of b.pdf ended", || {
        site.jobs("a").iter().any(|e| {
            e.inputs[0].name == "b.pdf" && matches!(e.state, JobState::Done | JobState::Error)
        })
    });
    handle.stop();
    let b = site
        .jobs("a")
        .into_iter()
        .find(|e| e.inputs[0].name == "b.pdf")
        .expect("job of b.pdf");
    assert_ne!(
        b.error.map(|e| e.code).as_deref(),
        Some("E_HF_DATA_MISSING")
    );
    assert!(names(&site.dir("a", "done")).contains("a.pdf"));
}

/// A job of the journal waits until its sidecar is stable again before it runs.
#[test]
fn a_restored_job_waits_for_a_changing_sidecar() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let mut folder = Folder::new("a");
    // Half a second of quiet: a slow runner may pause between two writes.
    folder.checks = 5;
    let config = site.config("", &[folder]);
    let input = site.dir("a", "in");
    drop_file(&source, &input, "x.pdf");
    let sidecar = input.join("x.spork.json");
    let text = |n: u32| format!(r#"{{"schema_version":1,"params":{{"bleed":"{n}mm"}}}}"#);
    fs::write(&sidecar, text(0)).expect("sidecar");
    write_journal(&site, &input.join("x.pdf"), &[(JobState::Waiting, 0)]);
    let handle = run(config);
    let started = Instant::now();
    let mut n = 0;
    while started.elapsed() < Duration::from_millis(2000) {
        n += 1;
        fs::write(&sidecar, text(n % 3 + 1)).expect("sidecar");
        thread::sleep(Duration::from_millis(150));
    }
    assert!(
        site.jobs("a").iter().all(|e| e.state == JobState::Waiting),
        "the job ran while its sidecar changed"
    );
    let jobs = site.wait_states("a", JobState::Done, 1);
    handle.stop();
    assert_eq!(jobs[0].params["bleed"], format!("{}mm", n % 3 + 1));
}

/// A job of the journal whose data source is gone does not run without its records.
#[test]
fn a_restored_job_without_its_data_source_fails() {
    let site = Site::new();
    let mut folder = Folder::new("a");
    folder.extra = "data = { pattern = '{name}.csv' }";
    let config = site.config("", &[folder]);
    let input = site.dir("a", "in").join("b.pdf");
    fs::write(&input, b"not even a PDF").expect("write");
    write_journal(&site, &input, &[(JobState::Waiting, 0)]);
    let handle = run(config);
    let jobs = site.wait_states("a", JobState::Error, 1);
    handle.stop();
    assert_eq!(jobs[0].error.as_ref().unwrap().code, "E_HF_DATA_MISSING");
}

/// An output subfolder of a sidecar that leads out of the output folder through a link is
/// refused before the run.
#[cfg(unix)]
#[test]
fn a_sidecar_subfolder_through_a_link_is_refused() {
    let site = Site::new();
    let config = site.config("", &[Folder::new("a")]);
    let outside = site.root.path().join("outside");
    fs::create_dir_all(&outside).expect("outside");
    std::os::unix::fs::symlink(&outside, site.dir("a", "out").join("link")).expect("link");
    let input = site.dir("a", "in");
    fs::write(
        input.join("x.spork.json"),
        r#"{"schema_version":1,"output_subdir":"link"}"#,
    )
    .expect("sidecar");
    fs::write(input.join("x.pdf"), b"not even a PDF").expect("write");
    let handle = run(config);
    let jobs = site.wait_states("a", JobState::Error, 1);
    handle.stop();
    assert_eq!(jobs[0].error.as_ref().unwrap().code, "E_HF_SIDECAR_INVALID");
    assert!(names(&outside).is_empty());
}

/// Spec 14.8: stops at random times lose nothing and make nothing twice.
#[test]
fn stops_at_random_times_never_run_a_job_twice() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let mut folder = Folder::new("a");
    folder.extra = "output_pattern = '{name}.pdf'\nconcurrency = 2";
    let folders = [folder];
    let inputs: BTreeSet<String> = (0..20).map(|i| format!("in{i:02}.pdf")).collect();
    for name in &inputs {
        drop_file(&source, &site.dir("a", "in"), name);
    }
    // A small linear congruential generator with a fixed seed.
    let mut seed: u64 = 20_261_228;
    for _ in 0..5 {
        let handle = run(site.config("max_parallel = 2", &folders));
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        thread::sleep(Duration::from_millis(300 + (seed >> 33) % 900));
        handle.stop();
    }
    let handle = run(site.config("max_parallel = 2", &folders));
    let jobs = site.wait_states("a", JobState::Done, 20);
    wait_for("all inputs in done", || {
        names(&site.dir("a", "done")) == inputs
    });
    thread::sleep(Duration::from_secs(1));
    assert_eq!(jobs.len(), 20);
    assert_eq!(site.jobs("a").len(), 20);
    let done = site
        .journal("a")
        .iter()
        .filter(|e| e.state == JobState::Done)
        .count();
    assert_eq!(done, 20);
    let mut outputs = names(&site.dir("a", "out"));
    outputs.remove(".spork-staging");
    assert_eq!(outputs, inputs);
    wait_for_empty_staging(&site, "a");
    assert!(names(&site.dir("a", "in")).is_empty());
    assert!(names(&site.dir("a", "error")).is_empty());
    handle.stop();
}

/// Spec 14.10: never more than `max_parallel` jobs, the hotfolders in turn.
#[test]
fn hotfolders_take_turns_within_the_limit() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let folders = [Folder::new("a"), Folder::new("b"), Folder::new("c")];
    let config = site.config("max_parallel = 2", &folders);
    for folder in ["a", "b", "c"] {
        for i in 0..3 {
            drop_file(&source, &site.dir(folder, "in"), &format!("{i}.pdf"));
        }
    }
    let handle = run(config);
    for folder in ["a", "b", "c"] {
        site.wait_states(folder, JobState::Done, 3);
    }
    assert!(handle.max_running_seen() <= 2);
    let started: Vec<String> = handle
        .history()
        .into_iter()
        .filter(|e| e.state == JobState::Running)
        .map(|e| e.hotfolder)
        .collect();
    assert_eq!(started.len(), 9);
    assert_eq!(started[..3], ["a", "b", "c"]);
    handle.stop();
}

/// Spec 14.11: links, sidecars that reach out and files that are too large.
#[test]
fn unsafe_inputs_are_refused() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let mut large = Folder::new("large");
    large.extra = "max_file_mb = 0";
    let config = site.config("", &[Folder::new("a"), large]);
    let input = site.dir("a", "in");
    #[cfg(unix)]
    {
        let outside = site.root.path().join("outside.pdf");
        fs::copy(&source, &outside).expect("copy");
        std::os::unix::fs::symlink(&outside, input.join("link.pdf")).expect("link");
    }
    fs::write(
        input.join("up.spork.json"),
        r#"{"schema_version":1,"output_subdir":"../x"}"#,
    )
    .expect("sidecar");
    fs::write(
        input.join("act.spork.json"),
        r#"{"schema_version":1,"post_actions":[]}"#,
    )
    .expect("sidecar");
    drop_file(&source, &input, "up.pdf");
    drop_file(&source, &input, "act.pdf");
    drop_file(&source, &site.dir("large", "in"), "big.pdf");
    let handle = run(config);
    let jobs = site.wait_states("a", JobState::Error, 2);
    assert!(
        jobs.iter()
            .all(|j| j.error.as_ref().unwrap().code == "E_HF_SIDECAR_INVALID")
    );
    let jobs = site.wait_states("large", JobState::Error, 1);
    assert_eq!(jobs[0].error.as_ref().unwrap().code, "E_HF_TOO_LARGE");
    thread::sleep(Duration::from_secs(1));
    assert_eq!(site.jobs("a").len(), 2);
    // A rejected input is not read, but it goes to the error folder all the same, once.
    assert_eq!(site.jobs("large").len(), 1);
    assert!(names(&site.dir("large", "error")).contains("big.pdf"));
    assert!(handle.history().iter().all(|e| e.state == JobState::Error));
    assert!(names(&site.dir("a", "error")).contains("up.spork.json"));
    #[cfg(unix)]
    assert_eq!(names(&input), set(&["link.pdf"]));
    assert!(!site.root.path().join("a/x").exists());
    handle.stop();
}

/// Spec 14.12: over the time limit twice.
#[test]
fn a_slow_job_times_out_after_a_second_attempt() {
    let Some(source) = fixture("book-1024.pdf") else {
        return;
    };
    let site = Site::new();
    let mut folder = Folder::new("a");
    folder.template = NUP;
    folder.extra = "timeout_minutes = 0.02";
    let config = site.config("", &[folder]);
    drop_file(&source, &site.dir("a", "in"), "book.pdf");
    let handle = run(config);
    let jobs = site.wait_states("a", JobState::Error, 1);
    assert_eq!(jobs[0].error.as_ref().unwrap().code, "E_HF_TIMEOUT");
    let attempts: Vec<u32> = site
        .journal("a")
        .iter()
        .filter(|e| e.state == JobState::Running)
        .map(|e| e.attempt)
        .collect();
    assert_eq!(attempts, [1, 2]);
    assert!(names(&site.dir("a", "error")).contains("book.pdf"));
    handle.stop();
}

/// A data source that changes while its job waits for a free place: the job waits until it is
/// stable again and does not run on the half-written file.
#[test]
fn a_queued_job_waits_for_a_changed_data_source() {
    let Some(source) = fixture("book-1024.pdf") else {
        return;
    };
    let site = Site::new();
    let mut folder = Folder::new("a");
    folder.template = NUP;
    folder.extra = "timeout_minutes = 0.05\nconcurrency = 1\ndata = { pattern = '{name}.csv' }";
    let config = site.config("", &[folder]);
    let input = site.dir("a", "in");
    fs::write(input.join("book.csv"), "name\nA\n").expect("data");
    fs::write(input.join("small.csv"), "name\nA\n").expect("data");
    drop_file(&source, &input, "book.pdf");
    let handle = run(config);
    wait_for("the slow job running", || {
        site.jobs("a").iter().any(|e| e.state == JobState::Running)
    });
    fs::write(input.join("small.pdf"), b"not even a PDF").expect("write");
    wait_for("the small job waiting", || {
        site.jobs("a")
            .iter()
            .any(|e| e.inputs[0].name == "small.pdf" && e.state == JobState::Waiting)
    });
    // Rewritten while it waits behind the slow job.
    fs::write(input.join("small.csv"), "name\nA\nB\n").expect("data");
    let small = |e: &&Entry| e.inputs[0].name == "small.pdf";
    wait_for("the small job ended", || {
        site.jobs("a")
            .iter()
            .filter(small)
            .any(|e| matches!(e.state, JobState::Done | JobState::Error))
    });
    handle.stop();
    let states: Vec<(JobState, u32)> = site
        .journal("a")
        .iter()
        .filter(small)
        .map(|e| (e.state, e.attempt))
        .collect();
    // The first start finds another content and goes back to waiting without counting.
    assert_eq!(
        &states[..4],
        [
            (JobState::Waiting, 0),
            (JobState::Running, 1),
            (JobState::Waiting, 0),
            (JobState::Running, 1)
        ],
        "{states:?}"
    );
}

/// An input replaced while its job waits: the old job fails, and the replacement stays in the
/// input folder as a new job.
#[test]
fn a_replaced_input_is_not_taken_by_the_failing_old_job() {
    let Some(source) = fixture("book-1024.pdf") else {
        return;
    };
    let site = Site::new();
    let mut folder = Folder::new("a");
    folder.template = NUP;
    folder.extra = "timeout_minutes = 0.05\nconcurrency = 1";
    let config = site.config("", &[folder]);
    let input = site.dir("a", "in");
    drop_file(&source, &input, "book.pdf");
    let handle = run(config);
    wait_for("the slow job running", || {
        site.jobs("a").iter().any(|e| e.state == JobState::Running)
    });
    fs::write(input.join("small.pdf"), b"not even a PDF").expect("write");
    wait_for("the small job waiting", || {
        site.jobs("a")
            .iter()
            .any(|e| e.inputs[0].name == "small.pdf" && e.state == JobState::Waiting)
    });
    // Replaced while it waits behind the slow job.
    fs::write(input.join("small.pdf"), b"another file, not a PDF either").expect("write");
    let small = |e: &&Entry| e.inputs[0].name == "small.pdf";
    wait_for("a second job for the replacement", || {
        site.jobs("a").iter().filter(small).count() >= 2
    });
    handle.stop();
    let jobs: Vec<Entry> = site.jobs("a").into_iter().filter(|e| small(&e)).collect();
    let first = jobs
        .iter()
        .find(|e| e.state == JobState::Error)
        .expect("the old job failed");
    assert_eq!(first.error.as_ref().unwrap().code, "E_HF_INPUT_CHANGED");
}

/// A memory limit that the command line cannot work in: it ends with a signal.
#[cfg(target_os = "linux")]
#[test]
fn a_job_over_the_memory_limit_fails() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let mut folder = Folder::new("a");
    folder.extra = "memory_mb = 16";
    let config = site.config("", &[folder]);
    drop_file(&source, &site.dir("a", "in"), "a5.pdf");
    let handle = run(config);
    let jobs = site.wait_states("a", JobState::Error, 1);
    assert_eq!(jobs[0].error.as_ref().unwrap().code, "E_HF_MEMORY");
    assert_eq!(jobs[0].attempt, 2);
    handle.stop();
}

/// Spec 5.5: the report of a successful attempt is taken over without a run; a result never
/// replaces a file.
#[test]
fn a_successful_attempt_is_taken_over_without_a_run() {
    let site = Site::new();
    let config = site.config("", &[Folder::new("a")]);
    let input = site.dir("a", "in").join("x.pdf");
    fs::write(&input, b"not even a PDF").expect("write");
    let job = write_journal(
        &site,
        &input,
        &[(JobState::Waiting, 0), (JobState::Running, 1)],
    );
    let out = site.dir("a", "out");
    let staging = out.join(".spork-staging").join(&job);
    let results = spork_automation::exec::out_dir(&staging);
    fs::create_dir_all(&results).expect("staging");
    fs::write(results.join("r.pdf"), b"new").expect("result");
    fs::write(out.join("r.pdf"), b"old").expect("existing");
    let report = serde_json::json!({ "files": [{ "path": results.join("r.pdf") }] });
    fs::write(staging.join("result.json"), report.to_string()).expect("report");
    let handle = run(config);
    let jobs = site.wait_states("a", JobState::Done, 1);
    assert_eq!(jobs[0].outputs, ["r-2.pdf"]);
    assert_eq!(fs::read(out.join("r.pdf")).expect("old"), b"old");
    assert_eq!(fs::read(out.join("r-2.pdf")).expect("new"), b"new");
    wait_for("the input in done", || {
        names(&site.dir("a", "done")) == set(&["x.pdf"])
    });
    assert!(handle.history().iter().all(|e| e.state == JobState::Done));
    wait_for_empty_staging(&site, "a");
    handle.stop();
}

/// A successful attempt delivers into the output subfolder it was run for, also when its data
/// source is gone by the restart.
#[test]
fn a_taken_over_attempt_keeps_its_output_subfolder() {
    let site = Site::new();
    let mut folder = Folder::new("a");
    folder.extra = "data = { pattern = '{name}.csv' }";
    let config = site.config("", &[folder]);
    let input = site.dir("a", "in").join("x.pdf");
    fs::write(&input, b"not even a PDF").expect("write");
    let job = write_journal(
        &site,
        &input,
        &[(JobState::Waiting, 0), (JobState::Running, 1)],
    );
    let out = site.dir("a", "out");
    let staging = out.join(".spork-staging").join(&job);
    let results = spork_automation::exec::out_dir(&staging);
    fs::create_dir_all(&results).expect("staging");
    fs::write(results.join("r.pdf"), b"new").expect("result");
    fs::write(staging.join("subdir"), "sub").expect("subfolder");
    let report = serde_json::json!({ "files": [{ "path": results.join("r.pdf") }] });
    fs::write(staging.join("result.json"), report.to_string()).expect("report");
    let handle = run(config);
    let jobs = site.wait_states("a", JobState::Done, 1);
    handle.stop();
    assert_eq!(jobs[0].outputs, ["sub/r.pdf"]);
    assert_eq!(fs::read(out.join("sub/r.pdf")).expect("result"), b"new");
}

/// A job that was interrupted again and again without a result does not run for ever.
#[test]
fn a_job_that_always_ends_the_service_fails() {
    let site = Site::new();
    let config = site.config("", &[Folder::new("a")]);
    let input = site.dir("a", "in").join("x.pdf");
    fs::write(&input, b"not even a PDF").expect("write");
    let mut states = vec![(JobState::Waiting, 0)];
    states.extend((1..=4).map(|n| (JobState::Running, n)));
    write_journal(&site, &input, &states);
    let handle = run(config);
    let jobs = site.wait_states("a", JobState::Error, 1);
    assert_eq!(jobs[0].error.as_ref().unwrap().code, "E_HF_INTERNAL");
    assert!(handle.history().iter().all(|e| e.state == JobState::Error));
    assert!(names(&site.dir("a", "error")).contains("x.pdf"));
    handle.stop();
}

/// Spec 4.5: an input whose data source does not appear fails.
#[test]
fn a_missing_data_source_fails_after_the_waiting_time() {
    let site = Site::new();
    let mut folder = Folder::new("a");
    folder.max_wait_minutes = 0.02;
    folder.extra = "data = { pattern = '{name}.csv' }";
    let handle = run(site.config("", &[folder]));
    fs::write(site.dir("a", "in").join("x.pdf"), b"not even a PDF").expect("write");
    let jobs = site.wait_states("a", JobState::Error, 1);
    assert_eq!(jobs[0].error.as_ref().unwrap().code, "E_HF_DATA_MISSING");
    handle.stop();
}

/// Spec 14.13: polling finds files without events.
#[test]
fn polling_finds_files_without_events() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let mut polled = Folder::new("a");
    polled.extra = "polling_only = true";
    let handle = run(site.config("", &[polled]));
    thread::sleep(Duration::from_millis(500));
    drop_file(&source, &site.dir("a", "in"), "a.pdf");
    site.wait_states("a", JobState::Done, 1);
    handle.stop();

    let site = Site::new();
    let mut options = options();
    options.events = false;
    let handle = start(site.config("", &[Folder::new("a")]), options).expect("start");
    thread::sleep(Duration::from_millis(500));
    drop_file(&source, &site.dir("a", "in"), "a.pdf");
    site.wait_states("a", JobState::Done, 1);
    handle.stop();
}

/// Spec 14.15: one owner per state folder.
#[test]
fn a_second_runtime_does_not_start() {
    let site = Site::new();
    let first = run(site.config("", &[Folder::new("a")]));
    let second = start(site.config("", &[Folder::new("a")]), options());
    assert_eq!(second.expect_err("owned").code, "E_HF_OWNED");
    first.stop();
    run(site.config("", &[Folder::new("a")])).stop();
}

/// The log of a job: `<state_dir>/logs/<hotfolder>/<day>/<job>.log`.
fn job_log(site: &Site, hotfolder: &str, job: &Entry) -> String {
    let day: String = format_utc(job.now).chars().take(10).collect();
    let path = site
        .state()
        .join("logs")
        .join(hotfolder)
        .join(day)
        .join(format!("{}.log", job.job));
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Waits until the last entry of the only job of `hotfolder` has `count` action results.
fn wait_actions(site: &Site, hotfolder: &str, count: usize) -> Entry {
    wait_for(&format!("{count} action result(s) in {hotfolder}"), || {
        site.jobs(hotfolder)
            .first()
            .is_some_and(|e| e.actions.len() >= count)
    });
    site.jobs(hotfolder).remove(0)
}

/// Spec 14.6, last part: the error action copies the inputs from the error folder, and the
/// log of the job says so.
#[test]
fn the_error_path_runs_its_error_action() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let copies = site.root.path().join("copies");
    let extra = format!(
        "on_error = [ {{ copy = {{ to = '{}' }} }} ]",
        copies.display()
    );
    let config = site.config(
        "",
        &[Folder {
            extra: &extra,
            ..Folder::new("a")
        }],
    );
    let locked = site.root.path().join("locked.pdf");
    spork_qpdf::write_encrypted_copy(&source, &locked, "user", "owner").expect("encrypt");
    drop_file(&locked, &site.dir("a", "in"), "locked.pdf");
    let handle = run(config);
    let job = wait_actions(&site, "a", 1);
    assert_eq!(job.state, JobState::Error);
    assert_eq!(job.actions_planned, Some(1));
    assert!(job.actions[0].ok, "{:?}", job.actions);
    assert_eq!(names(&copies), set(&["locked.pdf"]));
    assert!(site.dir("a", "error").join("locked.pdf").exists(), "a copy");
    handle.stop();
    let log = job_log(&site, "a", &job);
    assert!(log.contains("Fehler: E_HF_ENCRYPTED"), "{log}");
    assert!(log.contains("Fehleraktion 1 (copy): ok"), "{log}");
    let error_file = fs::read_to_string(site.dir("a", "error").join("locked.pdf.error.txt"))
        .expect("error file");
    assert!(
        log.starts_with(&error_file),
        "the error file is a copy of the log"
    );
}

/// An error action works on the inputs in the error folder: while they cannot get there, it
/// waits, and it runs once they arrived.
#[test]
fn an_error_action_waits_for_its_inputs() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let copies = site.root.path().join("copies");
    let extra = format!(
        "on_error = [ {{ copy = {{ to = '{}' }} }} ]",
        copies.display()
    );
    let config = site.config(
        "",
        &[Folder {
            extra: &extra,
            ..Folder::new("a")
        }],
    );
    let handle = run(config);
    // A file in place of the error folder: the inputs cannot be moved there.
    let error_dir = site.dir("a", "error");
    fs::remove_dir_all(&error_dir).expect("remove error folder");
    fs::write(&error_dir, b"").expect("block error folder");
    let locked = site.root.path().join("locked.pdf");
    spork_qpdf::write_encrypted_copy(&source, &locked, "user", "owner").expect("encrypt");
    drop_file(&locked, &site.dir("a", "in"), "locked.pdf");
    wait_for("the error actions wait", || {
        site.jobs("a").first().is_some_and(|e| e.actions_wait)
    });
    assert!(!copies.exists(), "no action ran yet");
    fs::remove_file(&error_dir).expect("unblock");
    fs::create_dir(&error_dir).expect("error folder");
    let job = wait_actions(&site, "a", 1);
    handle.stop();
    assert!(job.actions[0].ok, "{:?}", job.actions);
    assert!(!job.actions_wait);
    assert_eq!(names(&copies), set(&["locked.pdf"]));
    assert!(error_dir.join("locked.pdf").exists());
}

/// Spec 14.9: hotfolder A hands its output on to B, which takes only the whole file; a cycle
/// is refused.
#[test]
fn a_chain_hands_finished_outputs_on() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let config = site.config(
        "",
        &[
            Folder {
                extra: "post_actions = [ { chain = { hotfolder = \"b\" } } ]",
                ..Folder::new("a")
            },
            Folder {
                template: NUP,
                ..Folder::new("b")
            },
        ],
    );
    drop_file(&source, &site.dir("a", "in"), "x.pdf");
    let handle = run(config);
    let b = site.wait_states("b", JobState::Done, 1);
    let a = wait_actions(&site, "a", 1);
    handle.stop();
    assert!(a.actions[0].ok, "{:?}", a.actions);
    assert_eq!(b.len(), 1, "one job in b: {b:?}");
    let output = Path::new(&a.outputs[0])
        .file_name()
        .unwrap()
        .to_string_lossy();
    assert_eq!(b[0].inputs[0].name, output);
    let produced = site.dir("a", "out").join(&a.outputs[0]);
    assert_eq!(
        b[0].inputs[0].sha256,
        sha256_file(&produced).expect("hash"),
        "b took the whole file"
    );
    assert!(log_has(
        &job_log(&site, "a", &a),
        "Nachaktion 1 (chain): ok"
    ));

    let cycle = site.config(
        "",
        &[
            Folder {
                extra: "post_actions = [ { chain = { hotfolder = \"b\" } } ]",
                ..Folder::new("a")
            },
            Folder {
                extra: "post_actions = [ { chain = { hotfolder = \"a\" } } ]",
                ..Folder::new("b")
            },
        ],
    );
    let environment = config::RealEnvironment::new(false, |_| None);
    let findings = config::validate(&cycle, &environment);
    assert!(
        findings.iter().any(|f| f.code == "E_HF_CYCLE"),
        "{findings:?}"
    );
}

fn log_has(log: &str, line: &str) -> bool {
    log.lines().any(|l| l.starts_with(line))
}

/// Post actions the journal does not list as done run after a restart, on the files the
/// journal names; done ones do not run again.
#[test]
fn a_restart_runs_the_missing_post_actions() {
    let site = Site::new();
    let first = site.root.path().join("first");
    let second = site.root.path().join("second");
    let extra = format!(
        "post_actions = [ {{ copy = {{ to = '{}' }} }}, {{ copy = {{ to = '{}' }} }} ]",
        first.display(),
        second.display()
    );
    let config = site.config(
        "",
        &[Folder {
            extra: &extra,
            ..Folder::new("a")
        }],
    );
    let output = site.dir("a", "out").join("x-sheets.pdf");
    fs::write(&output, b"output").expect("write");
    let input = site.root.path().join("x.pdf");
    fs::write(&input, b"input").expect("write");
    let job = write_journal(
        &site,
        &input,
        &[(JobState::Waiting, 0), (JobState::Running, 1)],
    );
    {
        let mut journal = Journal::open(&site.state(), "a").expect("journal");
        let mut entry = site.journal("a").pop().expect("entry");
        assert_eq!(entry.job, job);
        entry.state = JobState::Done;
        entry.outputs = vec!["x-sheets.pdf".to_owned()];
        entry.actions_planned = Some(2);
        entry.action_files = vec![output.to_string_lossy().into_owned()];
        entry.actions = vec![spork_automation::journal::ActionResult {
            index: 0,
            ok: true,
            message: "1 → first".to_owned(),
        }];
        journal.append(entry).expect("append");
    }
    let handle = run(config);
    let entry = wait_actions(&site, "a", 2);
    handle.stop();
    assert!(entry.actions.iter().all(|a| a.ok), "{:?}", entry.actions);
    assert!(!first.exists(), "a done action does not run again");
    assert_eq!(
        fs::read(second.join("x-sheets.pdf")).expect("copy"),
        b"output"
    );
}

/// Spec 14.14: old files of the hotfolder in `done` go, a foreign file stays, and the journal
/// does not forget the old job of a younger file (an input moved late): the file must still
/// count as the hotfolder's own when it expires. Until then that run does not compact.
#[test]
fn old_files_go_and_foreign_files_stay() {
    let site = Site::new();
    let config = site.config("retention_days = 30", &[Folder::new("a")]);
    let done = site.dir("a", "done");
    let old = std::time::SystemTime::now() - Duration::from_secs(31 * 86_400);
    let age = |path: &Path| {
        fs::File::options()
            .write(true)
            .open(path)
            .expect("open")
            .set_modified(old)
            .expect("time");
    };
    for name in ["x.pdf", "x-2.pdf", "x.spork.json", "foreign.pdf"] {
        fs::write(done.join(name), b"old").expect("write");
        age(&done.join(name));
    }
    fs::write(done.join("y.pdf"), b"young").expect("write");
    let logs = site.state().join("logs").join("a").join("2026-01-01");
    fs::create_dir_all(&logs).expect("logs");
    fs::write(logs.join("old.log"), b"old").expect("write");
    age(&logs.join("old.log"));
    {
        let mut journal = Journal::open(&site.state(), "a").expect("journal");
        for name in ["x.pdf", "y.pdf"] {
            journal
                .append(Entry {
                    seq: 0,
                    at: "2020-01-01T00:00:00Z".to_owned(),
                    job: new_job_id(),
                    state: JobState::Done,
                    attempt: 1,
                    inputs: vec![InputRecord {
                        name: name.to_owned(),
                        size: 3,
                        mtime_ns: 0,
                        sha256: String::new(),
                    }],
                    now: 1_577_836_800,
                    params: BTreeMap::new(),
                    template: BOOKLET.to_owned(),
                    outputs: Vec::new(),
                    exit_code: Some(0),
                    error: None,
                    issues: None,
                    duration_ms: None,
                    actions: Vec::new(),
                    actions_planned: None,
                    action_files: Vec::new(),
                    action_base: None,
                    action_names: Vec::new(),
                    actions_wait: false,
                    params_cut: Vec::new(),
                    retry_of: None,
                    error_files: Vec::new(),
                    retried: None,
                })
                .expect("append");
        }
    }
    let handle = run(config);
    handle.stop();
    assert_eq!(names(&done), set(&["foreign.pdf", "y.pdf"]));
    assert!(!site.state().join("logs").join("a").exists() || !logs.exists());
    let left: Vec<String> = site
        .journal("a")
        .iter()
        .flat_map(|e| e.inputs.iter().map(|i| i.name.clone()))
        .collect();
    assert!(left.contains(&"y.pdf".to_owned()), "{left:?}");
}

/// Spec 8: two hotfolders share an error folder. The sweep of one keeps an old file that the
/// unfinished actions of the other still work on, even when its name counts as its own too.
#[test]
fn a_shared_error_folder_keeps_files_of_unfinished_actions() {
    let site = Site::new();
    let copies = site.dir("b", "copies");
    let extra = format!(
        "on_error = [ {{ copy = {{ to = '{}' }} }} ]",
        copies.display()
    );
    let mut config = site.config(
        "retention_days = 30",
        &[
            Folder::new("a"),
            Folder {
                extra: &extra,
                ..Folder::new("b")
            },
        ],
    );
    let shared = config.hotfolders[0].error_dir.clone();
    config.hotfolders[1].error_dir.clone_from(&shared);
    let pending = shared.join("x-2.pdf");
    fs::write(&pending, b"of b").expect("write");
    fs::File::options()
        .write(true)
        .open(&pending)
        .expect("open")
        .set_modified(std::time::SystemTime::now() - Duration::from_secs(31 * 86_400))
        .expect("time");
    for (hotfolder, state, planned, files) in [
        ("a", JobState::Done, None, Vec::new()),
        (
            "b",
            JobState::Error,
            Some(1),
            vec![pending.to_string_lossy().into_owned()],
        ),
    ] {
        let mut journal = Journal::open(&site.state(), hotfolder).expect("journal");
        journal
            .append(Entry {
                seq: 0,
                at: "2020-01-01T00:00:00Z".to_owned(),
                job: new_job_id(),
                state,
                attempt: 1,
                inputs: vec![InputRecord {
                    name: "x.pdf".to_owned(),
                    size: 4,
                    mtime_ns: 0,
                    sha256: String::new(),
                }],
                now: 1_577_836_800,
                params: BTreeMap::new(),
                template: BOOKLET.to_owned(),
                outputs: Vec::new(),
                exit_code: None,
                error: None,
                issues: None,
                duration_ms: None,
                actions: Vec::new(),
                actions_planned: planned,
                action_files: files,
                action_base: None,
                action_names: Vec::new(),
                actions_wait: false,
                params_cut: Vec::new(),
                retry_of: None,
                error_files: Vec::new(),
                retried: None,
            })
            .expect("append");
    }
    let handle = run(config);
    let copied = copies.join("x-2.pdf");
    let deadline = Instant::now() + Duration::from_secs(20);
    while !copied.exists() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
    handle.stop();
    assert!(pending.exists(), "the sweep of a kept the file of b");
    assert_eq!(fs::read(&copied).expect("copy"), b"of b");
}

/// Spec 5.5: a rejected input (no hash) whose move into the error folder failed before a stop
/// is still in the input folder after the restart: the error actions wait for it and then copy
/// it, instead of running on nothing.
#[test]
fn a_rejected_input_left_behind_keeps_its_error_actions_waiting() {
    let site = Site::new();
    let copies = site.dir("a", "copies");
    let extra = format!(
        "on_error = [ {{ copy = {{ to = '{}' }} }} ]",
        copies.display()
    );
    let config = site.config(
        "",
        &[Folder {
            extra: &extra,
            ..Folder::new("a")
        }],
    );
    let input = site.dir("a", "in").join("big.pdf");
    fs::write(&input, b"too large").expect("write");
    let probe = stability::probe(&input).expect("probe");
    {
        let mut journal = Journal::open(&site.state(), "a").expect("journal");
        journal
            .append(Entry {
                seq: 0,
                at: "2026-01-01T00:00:00Z".to_owned(),
                job: new_job_id(),
                state: JobState::Error,
                attempt: 1,
                inputs: vec![InputRecord {
                    name: "big.pdf".to_owned(),
                    size: probe.size,
                    mtime_ns: probe.mtime_ns,
                    sha256: String::new(),
                }],
                now: 1_767_225_600,
                params: BTreeMap::new(),
                template: BOOKLET.to_owned(),
                outputs: Vec::new(),
                exit_code: None,
                error: None,
                issues: None,
                duration_ms: None,
                actions: Vec::new(),
                actions_planned: Some(1),
                action_files: Vec::new(),
                action_base: None,
                action_names: Vec::new(),
                actions_wait: true,
                params_cut: Vec::new(),
                retry_of: None,
                error_files: Vec::new(),
                retried: None,
            })
            .expect("append");
    }
    let job = Journal::load(&site.state(), "a").expect("load").0[0]
        .job
        .clone();
    let handle = run(config);
    let copied = copies.join("big.pdf");
    let deadline = Instant::now() + Duration::from_secs(20);
    while !copied.exists() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
    handle.stop();
    assert_eq!(fs::read(&copied).expect("copy"), b"too large");
    assert!(site.dir("a", "error").join("big.pdf").exists());
    assert!(!input.exists());
    // The copy belongs to the recovered job and names the moved input.
    let (entries, _) = Journal::load(&site.state(), "a").expect("load");
    let last = entries.iter().rev().find(|e| e.job == job).expect("job");
    assert!(!last.actions_wait);
    assert_eq!(last.action_files.len(), 1, "{last:?}");
    assert!(entries.iter().all(|e| e.job == job), "no new job");
}

/// Reads one HTTP request; answers 200.
fn answer_one(listener: &std::net::TcpListener) -> String {
    use std::io::{BufRead as _, BufReader, Read as _};
    let (stream, _) = listener.accept().expect("accept");
    let mut reader = BufReader::new(stream.try_clone().expect("clone"));
    let mut head = String::new();
    let mut length = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).expect("read");
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().expect("length");
        }
        head.push_str(&line);
        if line == "\r\n" || line.is_empty() {
            break;
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).expect("body");
    let mut stream = stream;
    stream
        .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
        .expect("answer");
    head + &String::from_utf8_lossy(&body)
}

fn contains_bytes(dir: &Path, needle: &[u8]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).expect("read folder") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            found.extend(contains_bytes(&path, needle));
        } else if fs::read(&path)
            .expect("read")
            .windows(needle.len())
            .any(|w| w == needle)
        {
            found.push(path);
        }
    }
    found
}

/// Spec 14.18: the header value of a webhook reaches the server and nothing in the state
/// folder.
#[test]
fn a_webhook_secret_stays_out_of_the_state_folder() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    const SECRET: &str = "Bearer s3cr3t-7f3a-only-for-the-hook";
    // The runtime reads the value from its own environment; the test runs itself again with
    // it, and without a proxy, which would not reach the local server.
    if std::env::var_os("SPORK_TEST_HOOK_TOKEN").is_none() {
        let status = Command::new(std::env::current_exe().expect("test program"))
            .args([
                "a_webhook_secret_stays_out_of_the_state_folder",
                "--exact",
                "--nocapture",
            ])
            .env("SPORK_TEST_HOOK_TOKEN", SECRET)
            .env_remove("HTTP_PROXY")
            .env_remove("http_proxy")
            .env_remove("HTTPS_PROXY")
            .env_remove("https_proxy")
            .env_remove("ALL_PROXY")
            .env_remove("all_proxy")
            .status()
            .expect("run the test again");
        assert!(status.success(), "{status}");
        return;
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listen");
    let port = listener.local_addr().expect("address").port();
    let server = thread::spawn(move || answer_one(&listener));
    let site = Site::new();
    let extra = format!(
        "post_actions = [ {{ webhook = {{ url = \"http://127.0.0.1:{port}/hook\", \
         header = \"Authorization\", header_env = \"SPORK_TEST_HOOK_TOKEN\" }} }} ]"
    );
    let config = site.config(
        "",
        &[Folder {
            extra: &extra,
            ..Folder::new("a")
        }],
    );
    drop_file(&source, &site.dir("a", "in"), "x.pdf");
    let handle = run(config);
    let job = wait_actions(&site, "a", 1);
    handle.stop();
    assert!(job.actions[0].ok, "{:?}", job.actions);
    let request = server.join().expect("server");
    assert!(
        request
            .to_ascii_lowercase()
            .contains(&format!("authorization: {}", SECRET.to_ascii_lowercase())),
        "{request}"
    );
    let body = &request[request.find("\r\n\r\n").expect("head") + 4..];
    let body: serde_json::Value = serde_json::from_str(body).expect("JSON body");
    assert_eq!(body["state"], "done");
    assert_eq!(body["job"], job.job.as_str());
    assert_eq!(body["outputs"], serde_json::json!(job.outputs));
    assert!(job_log(&site, "a", &job).contains("(webhook): ok"));
    let leaks = contains_bytes(&site.state(), SECRET.as_bytes());
    assert!(leaks.is_empty(), "the secret is in {leaks:?}");
    let token = contains_bytes(&site.state(), b"s3cr3t");
    assert!(token.is_empty(), "part of the secret is in {token:?}");
}

/// Spec 8: the retention of a moved input counts from the move, not from when it was made.
#[test]
fn a_moved_input_counts_from_the_move() {
    let site = Site::new();
    let config = site.config("retention_days = 30", &[Folder::new("a")]);
    let input = site.dir("a", "in").join("x.pdf");
    fs::write(&input, b"not even a PDF").expect("write");
    let old = std::time::SystemTime::now() - Duration::from_secs(40 * 86_400);
    fs::File::options()
        .write(true)
        .open(&input)
        .expect("open")
        .set_modified(old)
        .expect("time");
    write_journal(
        &site,
        &input,
        &[
            (JobState::Waiting, 0),
            (JobState::Running, 1),
            (JobState::Done, 1),
        ],
    );
    let handle = run(config);
    let moved = site.dir("a", "done").join("x.pdf");
    wait_for("the input in done", || moved.exists());
    handle.stop();
    let age = fs::metadata(&moved)
        .and_then(|m| m.modified())
        .expect("time")
        .elapsed()
        .unwrap_or_default();
    assert!(age < Duration::from_secs(3600), "{age:?}");
}

/// Resident memory of this process in bytes; `None` outside Linux.
fn resident_bytes() -> Option<u64> {
    let statm = fs::read_to_string("/proc/self/statm").ok()?;
    let pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    Some(pages * 4096)
}

/// Spec 14.17: a 16-page A5 booklet from "stable" to "done" in under 5 s, and 100 waiting jobs
/// leave the memory of the service at most 10 % above its value after the first job. The
/// runtime runs in this process, the command line in children. Run by the CI measurement step.
#[test]
#[ignore = "measurement; run with --run-ignored only"]
fn measure_hotfolder_throughput() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let site = Site::new();
    let config = site.config("", &[Folder::new("a")]);
    let input = site.dir("a", "in");
    let handle = run(config);
    let started = Instant::now();
    drop_file(&source, &input, "first.pdf");
    site.wait_states("a", JobState::Done, 1);
    let first = started.elapsed();
    // From the stable entry on: the stability check waits on purpose.
    let entries = site.journal("a");
    let at = |state: JobState| {
        entries
            .iter()
            .find(|e| e.state == state)
            .map(|e| e.at.clone())
            .expect("entry")
    };
    eprintln!(
        "hotfolder, first job {:.2} s (waiting {} → done {})",
        first.as_secs_f64(),
        at(JobState::Waiting),
        at(JobState::Done)
    );
    let job = site.jobs("a").remove(0);
    let duration = Duration::from_millis(job.duration_ms.expect("duration"));
    eprintln!("hotfolder, command line {:.2} s", duration.as_secs_f64());
    assert!(
        first < Duration::from_secs(5),
        "first job took {first:?}, budget 5 s"
    );
    let before = resident_bytes();
    for n in 0..100 {
        drop_file(&source, &input, &format!("x{n:03}.pdf"));
    }
    let started = Instant::now();
    site.wait_states("a", JobState::Done, 101);
    eprintln!(
        "hotfolder, 100 jobs {:.1} s",
        started.elapsed().as_secs_f64()
    );
    let after = resident_bytes();
    handle.stop();
    if let (Some(before), Some(after)) = (before, after) {
        eprintln!(
            "hotfolder, memory {} KiB → {} KiB",
            before / 1024,
            after / 1024
        );
        assert!(
            after * 10 <= before * 11,
            "memory grew from {before} to {after} bytes"
        );
    }
}
