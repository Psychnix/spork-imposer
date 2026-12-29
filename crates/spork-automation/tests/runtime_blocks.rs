// SPDX-License-Identifier: GPL-3.0-or-later

//! The building blocks of the hotfolder runtime (spec `hotfolder` 4, 5, 6.1 and 9.1).

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use spork_automation::config::{DataRule, HotfolderConfig, Mode, Stability, parse};
use spork_automation::finding::codes;
use spork_automation::group::{Batcher, group_key};
use spork_automation::journal::{
    ActionResult, Entry, InputRecord, JobState, Journal, compact, format_utc, last_states,
    new_job_id, parse_utc, sha256_file,
};
use spork_automation::owner::{OwnerLock, read_owner};
use spork_automation::params::{Origin, load_sidecar, resolve, sidecar_path};
use spork_automation::queue::{Scheduler, default_max_parallel};
use spork_automation::retry::{Decision, Outcome, decide, input_code};
use spork_automation::scan::{Skip, classify, is_data_source, list_candidates, too_large};
use spork_automation::stability::{Probe, StabilityTracker, Verdict, probe};
use spork_automation::watch::Watcher;
use spork_automation::{Clock, FakeClock};
use tempfile::TempDir;

fn secs(s: u64) -> Duration {
    Duration::from_secs(s)
}

fn hotfolder() -> HotfolderConfig {
    parse(
        "schema_version = 1\n[[hotfolder]]\nname = \"a\"\ninput_dir = \"in\"\n\
         template = \"template.flat-nup\"\noutput_dir = \"out\"\ndone = \"delete\"\n\
         error_dir = \"err\"\n",
    )
    .expect("valid")
    .hotfolders
    .remove(0)
}

fn write(dir: &Path, name: &str, content: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, content).expect("write");
    path
}

#[test]
fn every_skip_reason() {
    let temp = TempDir::new().expect("temp");
    let input = temp.path().join("in");
    fs::create_dir_all(input.join("sub.pdf")).expect("dirs");
    let mut config = hotfolder();
    let check = |config: &HotfolderConfig, name: &str| {
        let path = input.join(name);
        if !path.exists() {
            write(&input, name, "x");
        }
        classify(&input, &path, config)
    };

    assert_eq!(check(&config, "a.pdf"), Ok(()));
    assert_eq!(check(&config, "B.PDF"), Ok(()));
    let outside = write(temp.path(), "o.pdf", "x");
    assert_eq!(
        classify(&input, &outside, &config),
        Err(Skip::NotDirectChild)
    );
    assert_eq!(check(&config, "sub.pdf"), Err(Skip::NotRegularFile));
    assert_eq!(
        classify(&input, &input.join("gone.pdf"), &config),
        Err(Skip::NotRegularFile)
    );
    for name in [".a.pdf", "~$a.pdf"] {
        assert_eq!(check(&config, name), Err(Skip::Hidden), "{name}");
    }
    for name in [
        "a.part",
        "a.TMP",
        "a.crdownload",
        "a.download",
        "a.partial",
        "a.!uT",
    ] {
        assert_eq!(check(&config, name), Err(Skip::Temporary), "{name}");
    }
    assert_eq!(check(&config, "a.spork.json"), Err(Skip::Sidecar));
    assert_eq!(check(&config, "a.txt"), Err(Skip::NoGlobMatch));
    config.filter.regex = "^job-".into();
    assert_eq!(check(&config, "a.pdf"), Err(Skip::NoRegexMatch));
    assert_eq!(check(&config, "job-1.pdf"), Ok(()));
}

#[cfg(unix)]
#[test]
fn links_and_odd_names_are_no_candidates() {
    use std::os::unix::ffi::OsStrExt as _;

    let temp = TempDir::new().expect("temp");
    let input = temp.path().join("in");
    fs::create_dir(&input).expect("dir");
    let target = write(temp.path(), "t.pdf", "x");
    let link = input.join("l.pdf");
    std::os::unix::fs::symlink(&target, &link).expect("link");
    assert_eq!(
        classify(&input, &link, &hotfolder()),
        Err(Skip::NotRegularFile)
    );
    assert!(probe(&link).is_none());

    let odd = input.join(std::ffi::OsStr::from_bytes(b"\xff.pdf"));
    // Some file systems refuse such names.
    if fs::write(&odd, "x").is_ok() {
        assert_eq!(classify(&input, &odd, &hotfolder()), Err(Skip::NotUnicode));
    }
}

#[test]
fn data_sources_are_no_candidates() {
    let temp = TempDir::new().expect("temp");
    let mut config = hotfolder();
    config.filter.glob = vec!["*.pdf".into(), "*.csv".into()];
    config.data = Some(DataRule {
        pattern: "{name}.csv".into(),
    });
    for name in ["b.pdf", "a.pdf", "a.csv", "lone.csv"] {
        write(temp.path(), name, "x");
    }
    let names: Vec<String> = ["a.csv", "a.pdf", "b.pdf", "lone.csv"]
        .map(String::from)
        .to_vec();
    assert!(is_data_source("a.csv", &names, &config));
    assert!(!is_data_source("lone.csv", &names, &config));
    assert!(!is_data_source("a.pdf", &names, &config));
    let found = list_candidates(temp.path(), &config).expect("list");
    let expected = ["a.pdf", "b.pdf", "lone.csv"].map(|n| temp.path().join(n));
    assert_eq!(found, expected);
}

#[test]
fn size_limit() {
    let mut config = hotfolder();
    config.max_file_mb = 1;
    assert!(!too_large(1024 * 1024, &config));
    assert!(too_large(1024 * 1024 + 1, &config));
}

fn seen(size: u64) -> Option<Probe> {
    Some(Probe {
        size,
        mtime_ns: 5,
        openable: true,
    })
}

#[test]
fn stability_over_checks() {
    let settings = Stability {
        interval_seconds: 2.0,
        checks: 3,
        max_wait_minutes: 1.0,
    };
    let mut tracker = StabilityTracker::new(&settings);
    let path = Path::new("a.pdf");
    for at in [0, 2, 4] {
        assert_eq!(tracker.observe(path, seen(1), secs(at)), Verdict::Pending);
    }
    // An equal look that comes too soon does not count.
    assert_eq!(tracker.observe(path, seen(1), secs(5)), Verdict::Pending);
    assert_eq!(tracker.observe(path, seen(1), secs(6)), Verdict::Stable);
    assert_eq!(tracker.observe(path, seen(1), secs(100)), Verdict::Stable);
    // A change counts at once, also within the interval.
    assert_eq!(
        tracker.observe(path, seen(9), secs(100) + Duration::from_millis(100)),
        Verdict::Pending
    );
    for at in [102, 104, 106] {
        assert_eq!(tracker.observe(path, seen(9), secs(at)), Verdict::Pending);
    }
    assert_eq!(
        tracker.observe(path, seen(1), secs(106) + Duration::from_millis(100)),
        Verdict::Pending
    );
    for at in [108, 110, 112] {
        assert_eq!(tracker.observe(path, seen(1), secs(at)), Verdict::Pending);
    }
    assert_eq!(tracker.observe(path, seen(1), secs(114)), Verdict::Stable);

    assert_eq!(tracker.observe(path, None, secs(116)), Verdict::Gone);
    assert_eq!(tracker.observe(path, seen(2), secs(118)), Verdict::Pending);
}

#[test]
fn unstable_after_the_longest_wait() {
    let settings = Stability {
        interval_seconds: 2.0,
        checks: 1,
        max_wait_minutes: 0.1,
    };
    let mut tracker = StabilityTracker::new(&settings);
    let growing = Path::new("grow.pdf");
    let locked = Path::new("locked.pdf");
    let shut = Some(Probe {
        size: 1,
        mtime_ns: 1,
        openable: false,
    });
    for at in 0..3 {
        let at = secs(at * 2);
        assert_eq!(
            tracker.observe(growing, seen(at.as_secs()), at),
            Verdict::Pending
        );
        assert_eq!(tracker.observe(locked, shut, at), Verdict::Pending);
    }
    assert_eq!(
        tracker.observe(growing, seen(100), secs(6)),
        Verdict::Unstable
    );
    assert_eq!(tracker.observe(locked, shut, secs(6)), Verdict::Unstable);
    assert_eq!(
        tracker.observe(growing, seen(100), secs(60)),
        Verdict::Unstable
    );
    tracker.forget(growing);
    assert_eq!(
        tracker.observe(growing, seen(100), secs(62)),
        Verdict::Pending
    );
}

#[test]
fn probe_reads_the_file() {
    let temp = TempDir::new().expect("temp");
    let path = write(temp.path(), "a.pdf", "abc");
    let found = probe(&path).expect("there");
    assert_eq!((found.size, found.openable), (3, true));
    assert!(found.mtime_ns > 0);
    assert!(probe(&temp.path().join("none")).is_none());
    assert!(probe(temp.path()).is_none());
}

#[test]
fn batches_wait_and_sort() {
    let all = Mode::Batch {
        quiet_seconds: 10.0,
        group: None,
    };
    let grouped = Mode::Batch {
        quiet_seconds: 10.0,
        group: Some("^(?P<group>[a-z]+)-".into()),
    };
    assert_eq!(group_key("x.pdf", &all), Some(String::new()));
    assert_eq!(group_key("ab-1.pdf", &grouped), Some("ab".into()));
    assert_eq!(group_key("1.pdf", &grouped), None);
    assert_eq!(group_key("x.pdf", &Mode::PerFile), None);

    let mut batch = Batcher::new();
    let add = |batch: &mut Batcher, name: &str, at: u64| {
        batch.add(Path::new(name), group_key(name, &grouped), secs(at));
    };
    add(&mut batch, "ab-b.pdf", 0);
    add(&mut batch, "ab-C.pdf", 1);
    add(&mut batch, "ab-a.pdf", 2);
    add(&mut batch, "cd-1.pdf", 0);
    add(&mut batch, "1.pdf", 5);
    add(&mut batch, "2.pdf", 5);
    // A file seen again does not restart the quiet time.
    add(&mut batch, "cd-1.pdf", 9);
    let quiet = secs(10);
    assert_eq!(batch.due(secs(10), quiet), [[PathBuf::from("cd-1.pdf")]]);
    assert_eq!(batch.due(secs(11), quiet), Vec::<Vec<PathBuf>>::new());
    assert_eq!(
        batch.due(secs(12), quiet),
        [["ab-a.pdf", "ab-b.pdf", "ab-C.pdf"].map(PathBuf::from)]
    );
    batch.remove(Path::new("2.pdf"));
    assert_eq!(batch.due(secs(15), quiet), [[PathBuf::from("1.pdf")]]);
    assert!(batch.due(secs(100), quiet).is_empty());
}

#[test]
fn sidecar_before_file_name_before_hotfolder() {
    let mut config = hotfolder();
    config.params = BTreeMap::from([
        ("a".into(), "hot".into()),
        ("b".into(), "hot".into()),
        ("c".into(), "hot".into()),
    ]);
    config.filename_vars = r"^(?P<b>\d+)x(?P<c>\d+)?_(?P<d>\w+)?".into();
    let temp = TempDir::new().expect("temp");
    let input = write(temp.path(), "7x_.pdf", "x");
    assert_eq!(sidecar_path(&input), temp.path().join("7x_.spork.json"));
    assert_eq!(load_sidecar(std::slice::from_ref(&input)), Ok(None));
    write(
        temp.path(),
        "7x_.spork.json",
        r#"{"schema_version":1,"params":{"a":true,"e":500}}"#,
    );
    let (_, sidecar) = load_sidecar(std::slice::from_ref(&input))
        .expect("valid")
        .expect("there");
    let values = resolve(&config, "7x_.pdf", Some(&sidecar));
    let expected = [
        ("a", "true", Origin::Sidecar),
        ("b", "7", Origin::FileName),
        ("c", "hot", Origin::Hotfolder),
        ("e", "500", Origin::Sidecar),
    ]
    .map(|(k, v, o)| (k.to_owned(), (v.to_owned(), o)));
    assert_eq!(values, BTreeMap::from(expected));
    let plain = resolve(&config, "other.pdf", None);
    assert!(plain.values().all(|(_, o)| *o == Origin::Hotfolder));
    assert_eq!(plain.len(), 3);
}

#[test]
fn sidecar_conflict_and_invalid() {
    let temp = TempDir::new().expect("temp");
    let inputs = ["a.pdf", "a.csv", "b.pdf"].map(|n| write(temp.path(), n, "x"));
    write(temp.path(), "a.spork.json", r#"{"schema_version":1}"#);
    // Two inputs with one sidecar are no conflict.
    let (path, _) = load_sidecar(&inputs).expect("one").expect("there");
    assert_eq!(path, temp.path().join("a.spork.json"));
    write(temp.path(), "b.spork.json", r#"{"schema_version":1}"#);
    let finding = load_sidecar(&inputs).expect_err("two");
    assert_eq!(finding.code, codes::SIDECAR_CONFLICT);

    write(temp.path(), "b.spork.json", "{");
    let finding = load_sidecar(&inputs[2..]).expect_err("json");
    assert_eq!(finding.code, codes::SIDECAR_INVALID);
    write(temp.path(), "b.spork.json", &" ".repeat(70_000));
    let finding = load_sidecar(&inputs[2..]).expect_err("size");
    assert_eq!(finding.args["problem"], "size");
    assert_eq!(finding.args["detail"], "70000");
}

fn entry(job: &str, state: JobState, at: i64) -> Entry {
    Entry {
        seq: 0,
        at: format_utc(at),
        job: job.to_owned(),
        state,
        attempt: 1,
        inputs: vec![InputRecord {
            name: "a.pdf".into(),
            size: 3,
            mtime_ns: 1_796_646_605_123_456_789,
            sha256: "ab".into(),
        }],
        now: at,
        params: BTreeMap::new(),
        template: "template.flat-nup".into(),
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
    }
}

#[test]
fn utc_text() {
    for (unix, text) in [
        (0, "1970-01-01T00:00:00Z"),
        (951_782_400, "2000-02-29T00:00:00Z"),
        (1_798_466_400, "2026-12-28T14:00:00Z"),
        (-1, "1969-12-31T23:59:59Z"),
    ] {
        assert_eq!(format_utc(unix), text);
        assert_eq!(parse_utc(text), Some(unix));
    }
    for bad in ["2026-02-30T00:00:00Z", "2026-12-28 14:00:00Z", "", "x"] {
        assert_eq!(parse_utc(bad), None, "{bad}");
    }
}

#[test]
fn journal_appends_and_recovers() {
    let temp = TempDir::new().expect("temp");
    let state = temp.path();
    assert_eq!(Journal::load(state, "a").expect("none"), (Vec::new(), 1));
    let mut first = entry("j1", JobState::Waiting, 100);
    first.params.insert("text".into(), "ä".repeat(300));
    let mut journal = Journal::open(state, "a").expect("open");
    journal.append(first).expect("append");
    journal
        .append(entry("j2", JobState::Waiting, 101))
        .expect("append");
    drop(journal);

    let path = state.join("journal/a.jsonl");
    let (entries, next) = Journal::load(state, "a").expect("load");
    assert_eq!(next, 3);
    assert_eq!(entries[0].params["text"].chars().count(), 200);
    assert_eq!(entries[0].params_cut, ["text"]);
    assert!(entries[1].params_cut.is_empty());
    // Written again, the shortened value stays marked.
    let mut journal = Journal::open(state, "a").expect("open");
    journal.append(entries[0].clone()).expect("append");
    drop(journal);
    let (again, _) = Journal::load(state, "a").expect("load");
    assert_eq!(again[2].params_cut, ["text"]);
    let lines = fs::read_to_string(&path).expect("read");
    fs::write(
        &path,
        lines
            .lines()
            .take(2)
            .map(|l| format!("{l}\n"))
            .collect::<String>(),
    )
    .expect("write");
    assert_eq!(entries[1].inputs[0].mtime_ns, 1_796_646_605_123_456_789);
    let good = fs::read(&path).expect("read");

    // A broken last line is dropped, with or without a line end.
    for tail in [&b"{\"seq\":3,\"at"[..], b"\0\0\0\n"] {
        fs::write(&path, [&good[..], tail].concat()).expect("write");
        assert_eq!(Journal::load(state, "a").expect("load").0.len(), 2);
        let mut journal = Journal::open(state, "a").expect("open");
        journal
            .append(entry("j1", JobState::Running, 102))
            .expect("append");
        let (entries, _) = Journal::load(state, "a").expect("load");
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[2].seq, 3);
    }

    // A good last line without line end stays.
    fs::write(&path, &good[..good.len() - 1]).expect("write");
    let mut journal = Journal::open(state, "a").expect("open");
    journal
        .append(entry("j1", JobState::Done, 103))
        .expect("append");
    assert_eq!(Journal::load(state, "a").expect("load").0.len(), 3);
    drop(journal);

    fs::write(&path, [b"broken\n", &good[..]].concat()).expect("write");
    let error = Journal::load(state, "a").expect_err("middle");
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    let error = Journal::open(state, "a").expect_err("middle");
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
}

#[test]
fn compacting_keeps_open_and_recent_jobs() {
    let temp = TempDir::new().expect("temp");
    let state = temp.path();
    let day = 86_400;
    let now = 100 * day;
    let mut journal = Journal::open(state, "a").expect("open");
    for e in [
        entry("waiting", JobState::Waiting, 0),
        entry("old-done", JobState::Waiting, 0),
        entry("old-done", JobState::Done, day),
        entry("old-error", JobState::Error, day),
        entry("running", JobState::Waiting, 0),
        entry("running", JobState::Running, 1),
        entry("new-done", JobState::Waiting, 0),
        entry("new-done", JobState::Done, now - day),
    ] {
        journal.append(e).expect("append");
    }
    let jobs = |entries: &[Entry]| -> Vec<String> {
        last_states(entries).into_iter().map(|e| e.job).collect()
    };
    compact(state, "b", 30, now).expect("no file");
    let journal = journal.compact(0, now).expect("keep all");
    assert_eq!(Journal::load(state, "a").expect("load").0.len(), 8);
    let mut journal = journal.compact(30, now).expect("compact");
    let (entries, _) = Journal::load(state, "a").expect("load");
    assert_eq!(entries.len(), 5);
    assert_eq!(jobs(&entries), ["waiting", "running", "new-done"]);
    assert_eq!(last_states(&entries)[1].state, JobState::Running);
    journal
        .append(entry("x", JobState::Waiting, now))
        .expect("append");
    assert_eq!(Journal::load(state, "a").expect("load").1, 10);
}

#[test]
fn compacting_keeps_jobs_with_unfinished_actions() {
    let temp = TempDir::new().expect("temp");
    let state = temp.path();
    let day = 86_400;
    let now = 100 * day;
    let result = |index| ActionResult {
        index,
        ok: true,
        message: String::new(),
    };
    let mut half = entry("half", JobState::Done, day);
    half.actions_planned = Some(2);
    half.actions = vec![result(0)];
    let mut all = entry("all", JobState::Done, day);
    all.actions_planned = Some(2);
    all.actions = vec![result(0), result(1)];
    let mut waiting = entry("waiting", JobState::Error, day);
    waiting.actions_planned = Some(1);
    waiting.actions_wait = true;
    let mut journal = Journal::open(state, "a").expect("open");
    for e in [half, all, waiting] {
        journal.append(e).expect("append");
    }
    journal.compact(30, now).expect("compact");
    let (entries, _) = Journal::load(state, "a").expect("load");
    let jobs: Vec<String> = last_states(&entries).into_iter().map(|e| e.job).collect();
    assert_eq!(jobs, ["half", "waiting"]);
}

#[test]
fn hashes_and_ids() {
    let temp = TempDir::new().expect("temp");
    let path = write(temp.path(), "a", "abc");
    assert_eq!(
        sha256_file(&path).expect("hash"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let id = new_job_id();
    assert_eq!((id.len(), &id[14..15]), (36, "7"));
}

#[test]
fn one_owner() {
    let temp = TempDir::new().expect("temp");
    let state = temp.path().join("state");
    let clock = FakeClock::new(1_798_466_400);
    assert_eq!(read_owner(&state), None);
    let lock = OwnerLock::acquire(&state, "spork-hotfolderd", &clock).expect("free");
    let finding = OwnerLock::acquire(&state, "app", &clock).expect_err("held");
    assert_eq!(finding.code, codes::OWNED);
    let owner = &finding.args["owner"];
    assert!(
        owner.contains(&format!("\"pid\":{}", std::process::id())),
        "{owner}"
    );
    assert!(
        owner.contains("\"program\":\"spork-hotfolderd\""),
        "{owner}"
    );
    assert!(
        owner.contains("\"started\":\"2026-12-28T14:00:00Z\""),
        "{owner}"
    );
    drop(lock);
    let _lock = OwnerLock::acquire(&state, "app", &clock).expect("free again");
    assert!(read_owner(&state).expect("text").contains("\"app\""));
}

#[test]
fn round_robin_with_limits() {
    let mut queue = Scheduler::new(2);
    for name in ["c", "a", "b"] {
        queue.set_concurrency(name, 1);
    }
    queue.push("a", "a2", 20);
    queue.push("a", "a1", 10);
    queue.push("a", "a3", 20);
    queue.push("b", "b1", 5);
    queue.push("c", "c1", 1);
    queue.push("c", "c2", 2);
    let pair = |h: &str, j: &str| Some((h.to_owned(), j.to_owned()));
    assert_eq!(queue.next(), pair("a", "a1"));
    assert_eq!(queue.next(), pair("b", "b1"));
    assert_eq!(queue.next(), None);
    assert_eq!((queue.running("a"), queue.waiting("a")), (1, 2));
    queue.finish("a");
    assert_eq!(queue.next(), pair("c", "c1"));
    queue.finish("b");
    assert_eq!(queue.next(), pair("a", "a2"));
    queue.finish("c");
    assert!(queue.remove("c", "c2"));
    assert!(!queue.remove("c", "c2"));
    assert!(!queue.remove("none", "c2"));
    assert_eq!(queue.next(), None);
    queue.finish("a");
    assert_eq!(queue.next(), pair("a", "a3"));

    assert_eq!(default_max_parallel(1), 1);
    assert_eq!(default_max_parallel(6), 3);
    assert_eq!(default_max_parallel(64), 4);
}

#[test]
fn retry_table() {
    let retry = |s| Decision::Retry { after: secs(s) };
    let fail = |code| Decision::Fail { code };
    assert_eq!(decide(Outcome::Exit(1), 1), fail(codes::CHECK));
    assert_eq!(decide(Outcome::Exit(2), 1), fail(codes::INPUT));
    assert_eq!(input_code(true), codes::ENCRYPTED);
    assert_eq!(input_code(false), codes::INPUT);
    assert_eq!(decide(Outcome::Exit(3), 1), retry(30));
    assert_eq!(decide(Outcome::Exit(3), 2), retry(120));
    assert_eq!(decide(Outcome::Exit(3), 3), fail(codes::IO));
    for (outcome, code) in [
        (Outcome::Exit(4), codes::INTERNAL),
        (Outcome::Exit(101), codes::INTERNAL),
        (Outcome::Crashed, codes::INTERNAL),
        (Outcome::Timeout, codes::TIMEOUT),
        (Outcome::Memory, codes::MEMORY),
    ] {
        assert_eq!(decide(outcome, 1), retry(0), "{outcome:?}");
        assert_eq!(decide(outcome, 2), fail(code), "{outcome:?}");
    }
    assert_eq!(decide(Outcome::InputChanged, 1), fail(codes::INPUT_CHANGED));
}

#[test]
fn polling_is_due_by_interval() {
    let temp = TempDir::new().expect("temp");
    let clock = FakeClock::new(0);
    let mut watcher = Watcher::new(temp.path(), secs(5), false);
    assert!(watcher.due_poll(clock.monotonic()));
    clock.advance(secs(4));
    assert!(!watcher.due_poll(clock.monotonic()));
    clock.advance(secs(1));
    assert!(watcher.due_poll(clock.monotonic()));
    assert_eq!(clock.now_unix(), 5);
    write(temp.path(), "a.pdf", "x");
    assert!(!watcher.take_dirty());
}

#[test]
fn events_mark_the_folder_dirty() {
    let temp = TempDir::new().expect("temp");
    let watcher = Watcher::new(temp.path(), secs(5), true);
    write(temp.path(), "a.pdf", "x");
    // Events are only a hint: a system without them relies on polling.
    let dirty = (0..200).any(|_| {
        std::thread::sleep(Duration::from_millis(10));
        watcher.take_dirty()
    });
    if cfg!(target_os = "linux") {
        assert!(dirty);
    }
}

/// Commits a result of the files `names` from a staging folder named after a job.
fn commit_result(out: &Path, staging: &Path, names: &[&str]) -> Vec<String> {
    let results = spork_automation::exec::out_dir(staging);
    fs::create_dir_all(&results).expect("staging");
    let mut files = Vec::new();
    for name in names {
        fs::write(results.join(name), name.as_bytes()).expect("result");
        files.push(serde_json::json!({ "path": results.join(name) }));
    }
    let report = serde_json::json!({ "files": files });
    spork_automation::exec::commit(staging, out, None, &report).expect("commit")
}

#[test]
fn a_result_of_several_files_stays_together_when_a_name_is_taken() {
    let dir = TempDir::new().expect("temp");
    let out = dir.path().join("out");
    fs::create_dir_all(&out).expect("out");
    // One file: numbered.
    fs::write(out.join("x.pdf"), b"old").expect("old");
    let single = commit_result(&out, &dir.path().join("0190aaaa-1111"), &["x.pdf"]);
    assert_eq!(single, ["x-2.pdf"]);
    // Several files that name each other: together in a folder of the job, names unchanged.
    fs::write(out.join("y.pdf"), b"old").expect("old");
    let set = commit_result(&out, &dir.path().join("0190bbbb-2222"), &["y.pdf", "y.jdf"]);
    assert_eq!(set, ["0190bbbb-2222/y.pdf", "0190bbbb-2222/y.jdf"]);
    assert_eq!(fs::read(out.join("y.pdf")).expect("old"), b"old");
    // A second job started in the same second has the same first characters: its own folder.
    let next = commit_result(&out, &dir.path().join("0190bbbb-4444"), &["y.pdf", "y.jdf"]);
    assert_eq!(next, ["0190bbbb-4444/y.pdf", "0190bbbb-4444/y.jdf"]);
    // Names taken in the folder of the job as well: the next free folder.
    fs::create_dir_all(out.join("0190bbbb-5555")).expect("folder");
    fs::write(out.join("0190bbbb-5555/y.pdf"), b"other").expect("other");
    let again = commit_result(&out, &dir.path().join("0190bbbb-5555"), &["y.pdf", "y.jdf"]);
    assert_eq!(again, ["0190bbbb-5555-2/y.pdf", "0190bbbb-5555-2/y.jdf"]);
    // No name taken: straight into the output folder.
    let free = commit_result(&out, &dir.path().join("0190cccc-3333"), &["z.pdf", "z.jdf"]);
    assert_eq!(free, ["z.pdf", "z.jdf"]);
}

#[test]
fn results_named_like_the_files_of_the_runtime_stay_as_they_are() {
    let dir = TempDir::new().expect("temp");
    let out = dir.path().join("out");
    fs::create_dir_all(&out).expect("out");
    let staging = dir.path().join("0190eeee");
    let taken = commit_result(&out, &staging, &["result.json", "commit.json", "stopped"]);
    assert_eq!(taken, ["result.json", "commit.json", "stopped"]);
    for name in taken {
        assert_eq!(fs::read(out.join(&name)).expect("result"), name.as_bytes());
    }
}

#[cfg(unix)]
#[test]
fn an_output_subfolder_may_not_lead_out_through_a_link() {
    let dir = TempDir::new().expect("temp");
    let out = dir.path().join("out");
    let outside = dir.path().join("outside");
    fs::create_dir_all(&out).expect("out");
    fs::create_dir_all(&outside).expect("outside");
    std::os::unix::fs::symlink(&outside, out.join("link")).expect("link");
    assert!(spork_automation::exec::subdir_escapes(&out, "link"));
    assert!(spork_automation::exec::subdir_escapes(&out, "link/deeper"));
    assert!(!spork_automation::exec::subdir_escapes(&out, "plain/new"));
    let staging = dir.path().join("0190dddd");
    let results = spork_automation::exec::out_dir(&staging);
    fs::create_dir_all(&results).expect("staging");
    fs::write(results.join("a.pdf"), b"a").expect("result");
    let report = serde_json::json!({ "files": [{ "path": results.join("a.pdf") }] });
    assert!(spork_automation::exec::commit(&staging, &out, Some("link"), &report).is_err());
    assert!(fs::read_dir(&outside).expect("outside").next().is_none());
}

/// The command line gets the variable that names the user folder of the library, so a
/// template of the service account is found. Runs itself again with the variable set.
#[test]
fn the_command_line_finds_the_user_library_of_the_service_account() {
    use std::ffi::OsStr;
    use std::process::Command;

    use spork_automation::config::ServiceConfig;
    use spork_automation::exec::{JobSpec, command};

    const NAME: &str = "the_command_line_finds_the_user_library_of_the_service_account";
    let var = if cfg!(windows) {
        "APPDATA"
    } else if cfg!(target_os = "macos") {
        // `HOME` names it there, and `HOME` is passed anyway.
        "HOME"
    } else {
        "XDG_DATA_HOME"
    };
    let place = std::env::temp_dir().join("spork-user-data");
    if std::env::var_os("SPORK_TEST_CHILD").is_none() {
        let status = Command::new(std::env::current_exe().expect("test binary"))
            .args(["--exact", NAME, "--nocapture"])
            .env("SPORK_TEST_CHILD", "1")
            .env(var, &place)
            .status()
            .expect("run the test again");
        assert!(status.success());
        return;
    }
    let spec = JobSpec {
        hotfolder: "a".into(),
        job: "0190aaaa".into(),
        inputs: vec![place.join("x.pdf")],
        template: "template.nup".into(),
        params: BTreeMap::new(),
        profile: None,
        data: None,
        pages: BTreeMap::new(),
        output_pattern: None,
        now: 0,
        attempt: 1,
        output_subdir: None,
        source_dir: None,
    };
    let built = command(
        &ServiceConfig::default(),
        Path::new("spork"),
        &[],
        &spec,
        &place,
    );
    let passed: BTreeMap<&OsStr, Option<&OsStr>> = built.get_envs().collect();
    assert_eq!(passed.get(OsStr::new(var)), Some(&Some(place.as_os_str())));
}
