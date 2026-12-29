// SPDX-License-Identifier: GPL-3.0-or-later

use jiff::{SignedDuration, Timestamp};
use spork_automation::Finding;
use spork_automation::control::{ConfigText, MAX_LIST};
use spork_automation::journal::{JobError, JobState};

use super::*;
use crate::automation::testing::{Board, line, row};

fn now() -> Timestamp {
    "2026-12-29T12:00:00Z".parse().unwrap()
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

fn jobs(rows: &[JobSummary]) -> Vec<String> {
    rows.iter()
        .map(|r| format!("{}/{}", r.hotfolder, r.entry.job))
        .collect()
}

#[test]
fn a_period_starts_its_span_before_now_as_the_journals_write_times() {
    assert_eq!(
        Period::Day.since(now()).as_deref(),
        Some("2026-12-28T12:00:00Z")
    );
    assert_eq!(
        Period::Week.since(now()).as_deref(),
        Some("2026-12-22T12:00:00Z")
    );
    assert_eq!(
        Period::Month.since(now()).as_deref(),
        Some("2026-11-29T12:00:00Z")
    );
    assert_eq!(Period::All.since(now()), None);
}

#[test]
fn the_filter_asks_for_the_hot_folder_state_and_span_and_looks_for_the_text_itself() {
    let filter = Filter {
        hotfolder: Some("a".to_owned()),
        state: Some(JobState::Error),
        period: Period::Day,
        text: "  FLY ".to_owned(),
    };
    let query = filter.query(now());
    assert_eq!(query.hotfolder.as_deref(), Some("a"));
    assert_eq!(query.states, vec![JobState::Error]);
    assert_eq!(query.since.as_deref(), Some("2026-12-28T12:00:00Z"));
    assert_eq!(query.limit, MAX_LIST);

    let failed = line(
        3,
        "2026-12-29T10:00:00Z",
        "j",
        JobState::Error,
        &["flyer.pdf"],
    );
    let since = query.since.as_deref();
    assert!(filter.admits("a", &failed, since));
    assert!(!filter.admits("b", &failed, since), "other hot folder");
    let done = line(
        4,
        "2026-12-29T10:00:00Z",
        "j",
        JobState::Done,
        &["flyer.pdf"],
    );
    assert!(!filter.admits("a", &done, since), "other state");
    let old = line(
        1,
        "2026-12-27T10:00:00Z",
        "j",
        JobState::Error,
        &["flyer.pdf"],
    );
    assert!(!filter.admits("a", &old, since), "before the span");

    assert!(filter.finds(&failed), "case and spaces do not count");
    let other = line(
        5,
        "2026-12-29T10:00:00Z",
        "k",
        JobState::Error,
        &["book.pdf"],
    );
    assert!(!filter.finds(&other));
    assert!(Filter::default().finds(&other), "no text finds everything");
}

#[test]
fn a_notification_puts_the_job_at_its_place_in_the_queue_and_the_log() {
    let mut desk = Desk {
        queue: Some(vec![
            row(
                "a",
                line(
                    5,
                    "2026-12-29T11:00:00Z",
                    "j2",
                    JobState::Waiting,
                    &["b.pdf"],
                ),
            ),
            row(
                "a",
                line(
                    4,
                    "2026-12-29T10:00:00Z",
                    "j1",
                    JobState::Running,
                    &["a.pdf"],
                ),
            ),
        ]),
        log: Log {
            filter: Filter::default(),
            since: Some("2026-12-22T12:00:00Z".to_owned()),
            jobs: vec![row(
                "a",
                line(3, "2026-12-29T09:00:00Z", "j0", JobState::Done, &["z.pdf"]),
            )],
            more: false,
            loaded: true,
            asked: None,
        },
        ..Desk::default()
    };

    // j1 is done: it leaves the queue and comes into the log, newest first.
    desk.take(
        "a",
        &line(6, "2026-12-29T11:30:00Z", "j1", JobState::Done, &["a.pdf"]),
    );
    assert_eq!(jobs(desk.queue.as_ref().unwrap()), ["a/j2"]);
    assert_eq!(jobs(&desk.log.jobs), ["a/j1", "a/j0"]);

    // A new job of another hot folder comes between the others by its time.
    desk.take(
        "b",
        &line(
            1,
            "2026-12-29T11:10:00Z",
            "k1",
            JobState::Waiting,
            &["c.pdf"],
        ),
    );
    assert_eq!(jobs(desk.queue.as_ref().unwrap()), ["b/k1", "a/j2"]);
    assert_eq!(jobs(&desk.log.jobs), ["a/j1", "b/k1", "a/j0"]);

    // A filter by state drops a job whose state left it.
    desk.log.filter.state = Some(JobState::Waiting);
    desk.take(
        "b",
        &line(
            2,
            "2026-12-29T11:40:00Z",
            "k1",
            JobState::Running,
            &["c.pdf"],
        ),
    );
    assert_eq!(jobs(&desk.log.jobs), ["a/j1", "a/j0"]);
    assert_eq!(jobs(desk.queue.as_ref().unwrap()), ["b/k1", "a/j2"]);
}

#[test]
fn nothing_is_taken_into_a_list_that_was_never_read() {
    let mut desk = Desk::default();
    desk.take(
        "a",
        &line(
            1,
            "2026-12-29T11:00:00Z",
            "j",
            JobState::Waiting,
            &["a.pdf"],
        ),
    );
    assert!(desk.queue.is_none());
    assert!(desk.log.jobs.is_empty());
}

/// `n` finished jobs of `hotfolder`, one a minute from `start` minutes after 00:00.
fn many(board: &Board, hotfolder: &str, n: u64, start: u64) {
    let mut rows = board.rows.lock().unwrap();
    for seq in 1..=n {
        let minute = start + seq;
        let at = format!("2026-12-29T{:02}:{:02}:00Z", minute / 60, minute % 60);
        rows.push(row(
            hotfolder,
            line(
                seq,
                &at,
                &format!("{hotfolder}{seq}"),
                JobState::Done,
                &["x.pdf"],
            ),
        ));
    }
}

#[test]
fn the_pages_of_one_hot_folder_follow_its_running_numbers() {
    let board = Board::default();
    many(&board, "a", 600, 0);
    let filter = Filter {
        hotfolder: Some("a".to_owned()),
        period: Period::All,
        ..Filter::default()
    };
    let first = filter.query(now());
    let (page, more) = next_page(&board, &first, &[], &names(&["a"])).unwrap();
    assert_eq!(page.len(), MAX_LIST);
    assert!(more);
    assert_eq!(page[0].entry.seq, 600);
    let (second, more) = next_page(&board, &first, &page, &names(&["a"])).unwrap();
    assert_eq!(second.len(), 100);
    assert!(!more);
    assert_eq!(second[0].entry.seq, 100);
    assert_eq!(second[99].entry.seq, 1);
    assert_eq!(
        board.calls(),
        ["list_jobs a None 500", "list_jobs a Some(101) 500"]
    );
}

#[test]
fn the_pages_of_all_hot_folders_are_the_newest_of_every_journal() {
    let board = Board::default();
    // a: 400 jobs from 00:01 to 06:40; b: 300 jobs from 05:01 to 10:00, all newer at the end.
    many(&board, "a", 400, 0);
    many(&board, "b", 300, 300);
    let first = Filter {
        period: Period::All,
        ..Filter::default()
    }
    .query(now());
    let all = names(&["a", "b"]);
    let (page, more) = next_page(&board, &first, &[], &all).unwrap();
    assert_eq!(page.len(), MAX_LIST);
    assert!(more);
    assert_eq!(jobs(&page[..2]), ["b/b300", "b/b299"]);
    let mut shown = page.clone();
    let (second, more) = next_page(&board, &first, &shown, &all).unwrap();
    assert!(!more);
    shown.extend(second);
    assert_eq!(shown.len(), 700, "every job once");
    let mut seen: Vec<String> = jobs(&shown);
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 700, "no job twice");
    assert!(
        shown.windows(2).all(|w| w[0].entry.at >= w[1].entry.at),
        "newest first over both pages"
    );
}

#[test]
fn a_journal_with_no_job_on_the_page_is_read_from_its_newest_job() {
    let board = Board::default();
    // b only has old jobs: none of them is among the newest 500.
    many(&board, "b", 5, 0);
    many(&board, "a", 520, 10);
    let first = Filter {
        period: Period::All,
        ..Filter::default()
    }
    .query(now());
    let all = names(&["a", "b"]);
    let (page, _) = next_page(&board, &first, &[], &all).unwrap();
    assert!(page.iter().all(|r| r.hotfolder == "a"));
    board.calls.lock().unwrap().clear();
    let (second, more) = next_page(&board, &first, &page, &all).unwrap();
    assert!(!more);
    assert_eq!(second.len(), 25);
    assert_eq!(
        board.calls(),
        ["list_jobs a Some(21) 500", "list_jobs b None 500"]
    );
}

#[test]
fn the_statistics_count_by_span_and_name_the_frequent_error_codes() {
    let mut rows = Vec::new();
    let mut add = |at: &str, state: JobState, ms: Option<u64>, code: Option<&str>| {
        let mut entry = line(rows.len() as u64 + 1, at, "j", state, &["x.pdf"]);
        entry.duration_ms = ms;
        entry.error = code.map(|c| JobError {
            code: c.to_owned(),
            args: BTreeMap::new(),
        });
        rows.push(row("a", entry));
    };
    add("2026-12-29T11:00:00Z", JobState::Done, Some(1000), None);
    add(
        "2026-12-29T10:00:00Z",
        JobState::Error,
        Some(500),
        Some("E_HF_INPUT"),
    );
    add("2026-12-25T10:00:00Z", JobState::Done, Some(3000), None);
    add(
        "2026-12-20T10:00:00Z",
        JobState::Error,
        None,
        Some("E_HF_IO"),
    );
    add(
        "2026-12-19T10:00:00Z",
        JobState::Error,
        None,
        Some("E_HF_INPUT"),
    );
    add(
        "2026-12-01T10:00:00Z",
        JobState::Error,
        None,
        Some("E_HF_TIMEOUT"),
    );
    add(
        "2026-10-01T10:00:00Z",
        JobState::Error,
        None,
        Some("E_HF_OLD"),
    );
    add("2026-12-29T11:59:00Z", JobState::Running, Some(10), None);
    let stats = stats(&rows, &names(&["a", "b"]), now());
    assert_eq!(stats.len(), 2);
    let a = &stats[0];
    assert_eq!(a.done, [1, 2, 2]);
    assert_eq!(a.errors, [1, 1, 4]);
    assert_eq!(a.mean_ms, Some(1500), "only attempts with a duration");
    assert_eq!(
        a.codes,
        [
            ("E_HF_INPUT".to_owned(), 2),
            ("E_HF_IO".to_owned(), 1),
            ("E_HF_TIMEOUT".to_owned(), 1)
        ]
    );
    assert_eq!(
        stats[1],
        FolderStats {
            name: "b".to_owned(),
            ..FolderStats::default()
        }
    );
}

#[test]
fn the_statistics_read_every_page_of_the_month() {
    let board = Board::default();
    many(&board, "a", 1200, 0);
    let (month, partial) = read_month(&board, &names(&["a"]), now()).unwrap();
    assert_eq!(month.len(), 1200);
    assert!(!partial);
    assert_eq!(board.calls().len(), 3);
}

#[test]
fn the_statistics_say_when_a_folder_had_more_pages_than_are_read() {
    let full = STATS_PAGES as u64 * 500;
    let board_of = |n: u64| {
        let board = Board::default();
        {
            let mut rows = board.rows.lock().unwrap();
            for seq in 1..=n {
                let at = (now() - SignedDuration::from_secs(60 * (n - seq + 1) as i64)).to_string();
                let job = format!("a{seq}");
                rows.push(row("a", line(seq, &at, &job, JobState::Done, &["x.pdf"])));
            }
        }
        board
    };
    let (month, partial) = read_month(&board_of(full + 1), &names(&["a"]), now()).unwrap();
    assert_eq!(month.len() as u64, full);
    assert!(partial, "the statistics are of the newest jobs only");
    assert!(
        !read_month(&board_of(full), &names(&["a"]), now())
            .unwrap()
            .1
    );
}

#[test]
fn the_folders_come_from_the_configuration_and_its_errors_make_the_list_read_only() {
    let text = ConfigText {
        toml: r#"schema_version = 1
[[hotfolder]]
name = "flyer"
input_dir = "/hot/flyer/in"
template = "template.flat-nup"
output_dir = "/hot/flyer/out"
done = "delete"
error_dir = "/hot/flyer/error"
"#
        .to_owned(),
        hash: String::new(),
        base_dir: None,
    };
    let folders = Folders::read(&text, Vec::new());
    assert_eq!(folders.dirs["flyer"].input, PathBuf::from("/hot/flyer/in"));
    assert!(!folders.broken());
    let warned = Folders::read(&text, vec![Finding::new("W_HF_SOMETHING")]);
    assert!(!warned.broken(), "a warning does not lock the list");
    let failed = Folders::read(&text, vec![Finding::new("E_HF_CONFIG_DIR")]);
    assert!(failed.broken());

    let unreadable = Folders::read(
        &ConfigText {
            toml: "schema_version = ".to_owned(),
            hash: String::new(),
            base_dir: None,
        },
        Vec::new(),
    );
    assert!(unreadable.dirs.is_empty());
    assert!(unreadable.broken());
    assert_eq!(unreadable.findings[0].code, "E_HF_CONFIG_SYNTAX");
}

#[test]
fn a_line_older_than_the_shown_one_changes_nothing() {
    let mut desk = Desk {
        queue: Some(vec![row(
            "a",
            line(
                7,
                "2026-12-29T11:00:00Z",
                "j",
                JobState::Running,
                &["a.pdf"],
            ),
        )]),
        ..Desk::default()
    };
    desk.take(
        "a",
        &line(
            6,
            "2026-12-29T10:59:00Z",
            "j",
            JobState::Waiting,
            &["a.pdf"],
        ),
    );
    let queue = desk.queue.as_ref().unwrap();
    assert_eq!(queue[0].entry.seq, 7, "the list was read after that line");
    assert_eq!(queue[0].entry.state, JobState::Running);
}

#[test]
fn the_queue_reads_every_page_of_the_waiting_and_running_jobs() {
    let board = Board::default();
    {
        let mut rows = board.rows.lock().unwrap();
        for seq in 1..=600_u64 {
            let at = format!("2026-12-29T{:02}:{:02}:00Z", seq / 60, seq % 60);
            rows.push(row(
                "a",
                line(seq, &at, &format!("a{seq}"), JobState::Waiting, &["x.pdf"]),
            ));
        }
        for seq in 1..=100_u64 {
            let at = format!("2026-12-29T{:02}:{:02}:30Z", seq / 60, seq % 60);
            rows.push(row(
                "b",
                line(seq, &at, &format!("b{seq}"), JobState::Running, &["y.pdf"]),
            ));
        }
        rows.push(row(
            "b",
            line(
                101,
                "2026-12-29T11:00:00Z",
                "done",
                JobState::Done,
                &["z.pdf"],
            ),
        ));
    }
    let (queue, more) = read_queue(&board, &names(&["a", "b"])).unwrap();
    assert!(!more);
    assert_eq!(
        queue.len(),
        700,
        "every waiting and running job, no finished one"
    );
    assert!(queue.windows(2).all(|w| w[0].entry.at >= w[1].entry.at));
}

#[test]
fn outputs_moved_by_a_post_action_are_found_at_their_new_place() {
    let mut entry = line(4, "2026-12-29T10:00:00Z", "j", JobState::Done, &["a.pdf"]);
    entry.outputs = vec!["sub/a-imposed.pdf".to_owned(), "a-report.pdf".to_owned()];
    let out = Path::new("/hot/out");
    assert_eq!(
        output_paths(&entry, out),
        [out.join("sub/a-imposed.pdf"), out.join("a-report.pdf")]
    );
    entry.action_files = vec![
        "/archive/sub/a-imposed.pdf".to_owned(),
        "/archive/a-report.pdf".to_owned(),
    ];
    assert_eq!(
        output_paths(&entry, out),
        [
            PathBuf::from("/archive/sub/a-imposed.pdf"),
            PathBuf::from("/archive/a-report.pdf")
        ]
    );
}

#[test]
fn relative_folders_are_read_from_the_working_folder_of_the_service() {
    let text = ConfigText {
        toml: r#"schema_version = 1
[[hotfolder]]
name = "flyer"
input_dir = "flyer/in"
template = "template.flat-nup"
output_dir = "/hot/flyer/out"
done = "delete"
error_dir = "flyer/error"
"#
        .to_owned(),
        hash: String::new(),
        base_dir: Some(PathBuf::from("/srv/hot")),
    };
    let dirs = &Folders::read(&text, Vec::new()).dirs["flyer"];
    assert_eq!(dirs.input, PathBuf::from("/srv/hot/flyer/in"));
    assert_eq!(dirs.output, PathBuf::from("/hot/flyer/out"));
    assert_eq!(dirs.error, PathBuf::from("/srv/hot/flyer/error"));
}
