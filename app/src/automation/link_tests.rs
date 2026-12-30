// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::Ordering;

use spork_automation::control::HotfolderInfo;

use super::*;
use crate::automation::testing::{Scripted, folder, status};

/// Frames at `now` until `done` holds (the threads answer in their own time).
fn frames(
    link: &mut Link,
    ctx: &Context,
    now: Instant,
    wanted: bool,
    done: impl Fn(&Link) -> bool,
) -> Vec<Event> {
    let mut events = Vec::new();
    for _ in 0..400 {
        events.extend(link.frame(ctx, now, wanted));
        if done(link) {
            return events;
        }
        thread::sleep(Duration::from_millis(5));
    }
    panic!("the link did not get there: {link:?}");
}

#[test]
fn a_service_found_at_the_start_shows_its_state() {
    let script = Scripted::new();
    let mut link = Link::new(Some(script.connect(Mode::User, true)), None);
    let ctx = Context::default();
    let now = Instant::now();
    assert_eq!(link.badge(), None, "nothing is shown before an answer");
    let events = frames(&mut link, &ctx, now, false, |l| l.live().is_some());
    assert_eq!(events, vec![Event::Connected(Mode::User)]);
    assert_eq!(link.badge(), Some(Badge::Watching));
    assert_eq!(link.mode(), Some(Mode::User));
    assert_eq!(link.live().unwrap().version, "1.2.3");
}

#[test]
fn without_a_service_the_field_stays_hidden_until_the_workspace_opens_then_it_retries() {
    let script = Scripted::new();
    let mut link = Link::new(Some(script.connect(Mode::User, false)), None);
    let ctx = Context::default();
    let start = Instant::now();
    frames(&mut link, &ctx, start, false, |l| {
        !l.trying() && l.error().is_some()
    });
    assert_eq!(script.calls(), 1, "one quiet look at the start");
    assert_eq!(link.badge(), None, "no field without a service");

    // Opening the workspace: one attempt at once, then one every 10 seconds.
    frames(&mut link, &ctx, start, true, |_| script.calls() == 2);
    frames(&mut link, &ctx, start, true, |l| !l.trying());
    assert_eq!(link.badge(), Some(Badge::Offline));
    for _ in 0..5 {
        link.frame(&ctx, start + RETRY - Duration::from_millis(1), true);
    }
    assert_eq!(script.calls(), 2, "no attempt before 10 seconds");
    frames(&mut link, &ctx, start + RETRY, true, |_| {
        script.calls() == 3
    });
}

#[test]
fn notifications_change_the_state_and_their_end_loses_the_link() {
    let script = Scripted::new();
    let mut link = Link::new(Some(script.connect(Mode::Service, true)), None);
    let ctx = Context::default();
    let now = Instant::now();
    frames(&mut link, &ctx, now, false, |l| l.live().is_some());

    script.send(Notification::StatusChanged {
        status: status(&[
            folder("a", true, FolderState::Paused),
            folder("b", true, FolderState::Watching),
        ]),
    });
    frames(&mut link, &ctx, now, false, |l| {
        l.badge() == Some(Badge::Paused)
    });

    script.end();
    let events = frames(&mut link, &ctx, now, false, |l| l.live().is_none());
    assert_eq!(events, vec![Event::Lost(Mode::Service)]);
    assert_eq!(
        link.badge(),
        Some(Badge::Offline),
        "a link that was there stays in the status bar"
    );
    let calls = script.calls();
    frames(&mut link, &ctx, now + RETRY, false, |_| {
        script.calls() > calls
    });
}

#[test]
fn the_runtime_in_the_app_starts_only_without_a_service_and_halts() {
    let script = Scripted::new();
    let mut link = Link::new(
        Some(script.connect(Mode::User, false)),
        Some(script.connect(Mode::InApp, true)),
    );
    let ctx = Context::default();
    let now = Instant::now();
    script.hold();
    link.frame(&ctx, now, false);
    assert_eq!(
        link.run_in_app(&ctx),
        Err(Refusal::Busy),
        "the look at the start runs"
    );
    script.release();
    frames(&mut link, &ctx, now, false, |l| !l.trying());

    assert_eq!(link.run_in_app(&ctx), Ok(()));
    let events = frames(&mut link, &ctx, now, false, |l| l.live().is_some());
    assert_eq!(events, vec![Event::Connected(Mode::InApp)]);
    assert_eq!(link.run_in_app(&ctx), Err(Refusal::Running));

    assert!(link.halt_in_app(now));
    assert_eq!(link.mode(), None);
    for _ in 0..400 {
        if script.halted.load(Ordering::SeqCst) {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert!(
        script.halted.load(Ordering::SeqCst),
        "the runtime was halted"
    );
    assert!(!link.halt_in_app(now), "nothing left to halt");
}

#[test]
fn the_runtime_in_the_app_ends_with_the_app() {
    let script = Scripted::new();
    let mut link = Link::new(None, Some(script.connect(Mode::InApp, true)));
    let ctx = Context::default();
    link.run_in_app(&ctx).unwrap();
    frames(&mut link, &ctx, Instant::now(), false, |l| {
        l.live().is_some()
    });
    drop(link);
    assert!(script.halted.load(Ordering::SeqCst));
}

#[test]
fn a_service_is_never_halted_and_cannot_run_in_the_app_without_a_connector() {
    let script = Scripted::new();
    let mut link = Link::new(Some(script.connect(Mode::User, true)), None);
    let ctx = Context::default();
    let now = Instant::now();
    frames(&mut link, &ctx, now, false, |l| l.live().is_some());
    assert!(!link.halt_in_app(now));
    assert_eq!(link.mode(), Some(Mode::User));

    let mut bare = Link::default();
    bare.frame(&ctx, now, true);
    assert_eq!(bare.run_in_app(&ctx), Err(Refusal::Unavailable));
    assert_eq!(bare.badge(), Some(Badge::Offline));
}

#[test]
fn the_badge_puts_errors_before_paused_folders_and_ignores_disabled_ones() {
    use FolderState::{Error, Paused, Polling, Watching};
    let badge = |folders: &[HotfolderInfo]| Badge::of(Some(&status(folders)));
    assert_eq!(Badge::of(None), Badge::Offline);
    assert_eq!(badge(&[]), Badge::Watching);
    assert_eq!(
        badge(&[folder("a", true, Watching), folder("b", true, Polling)]),
        Badge::Watching
    );
    assert_eq!(badge(&[folder("a", false, Paused)]), Badge::Watching);
    assert_eq!(badge(&[folder("a", true, Paused)]), Badge::Paused);
    assert_eq!(
        badge(&[folder("a", true, Paused), folder("b", true, Error)]),
        Badge::Error
    );
}

#[test]
fn a_missing_configuration_is_written_empty_and_an_existing_one_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sub/hotfolders.toml");
    ensure_config(&path).unwrap();
    let config =
        spork_automation::config::parse(&fs::read_to_string(&path).unwrap()).expect("it parses");
    assert!(config.hotfolders.is_empty());

    fs::write(&path, "# mine\nschema_version = 1\n").unwrap();
    ensure_config(&path).unwrap();
    assert!(fs::read_to_string(&path).unwrap().starts_with("# mine"));
}

mod desk {
    use std::sync::Arc;

    use spork_automation::Finding;
    use spork_automation::control::ErrorCode;
    use spork_automation::journal::JobState;

    use super::*;
    use crate::automation::desk::{Act, Ask, Filter, Period};
    use crate::automation::testing::{Board, line, row};

    const CONFIG: &str = r#"schema_version = 1
[[hotfolder]]
name = "a"
input_dir = "/hot/a/in"
template = "template.flat-nup"
output_dir = "/hot/a/out"
done = "delete"
error_dir = "/hot/a/error"
"#;

    fn board() -> Arc<Board> {
        let board = Board::default();
        CONFIG.clone_into(&mut board.toml.lock().unwrap());
        board.rows.lock().unwrap().extend([
            row(
                "a",
                line(
                    1,
                    "2026-12-29T09:00:00Z",
                    "j1",
                    JobState::Done,
                    &["one.pdf"],
                ),
            ),
            row(
                "a",
                line(
                    2,
                    "2026-12-29T10:00:00Z",
                    "j2",
                    JobState::Waiting,
                    &["two.pdf"],
                ),
            ),
        ]);
        Arc::new(board)
    }

    fn connected(board: &Arc<Board>) -> (Scripted, Link, Context, Instant) {
        let script = Scripted::new();
        let client: Arc<dyn AutomationClient> = Arc::clone(board) as _;
        let mut link = Link::new(
            Some(script.connect_to(Mode::User, true, client, &["a"])),
            None,
        );
        let ctx = Context::default();
        let now = Instant::now();
        frames(&mut link, &ctx, now, true, |l| l.live().is_some());
        (script, link, ctx, now)
    }

    #[test]
    fn the_panels_ask_once_and_get_the_configuration_queue_and_log() {
        let board = board();
        let (_script, mut link, ctx, now) = connected(&board);
        assert!(link.needs(Kind::Config) && link.needs(Kind::Queue) && link.needs(Kind::Log));
        link.ask(&ctx, Ask::Config);
        link.ask(&ctx, Ask::Config);
        assert!(!link.needs(Kind::Config), "on its way");
        link.ask(&ctx, Ask::Queue);
        link.ask(
            &ctx,
            Ask::Log(Filter {
                period: Period::All,
                ..Filter::default()
            }),
        );
        frames(&mut link, &ctx, now, true, |l| {
            !l.asking(Kind::Config) && !l.asking(Kind::Queue) && !l.asking(Kind::Log)
        });
        let desk = link.desk();
        let folders = desk.folders.as_ref().unwrap();
        assert_eq!(folders.dirs["a"].input, PathBuf::from("/hot/a/in"));
        assert_eq!(desk.queue.as_ref().unwrap().len(), 1);
        assert_eq!(desk.log.jobs.len(), 2);
        assert!(!link.needs(Kind::Config) && !link.needs(Kind::Queue) && !link.needs(Kind::Log));
        let gets = board.calls().iter().filter(|c| *c == "get_config").count();
        assert_eq!(gets, 2, "the second question waited for the first answer");
    }

    #[test]
    fn a_notification_moves_a_job_from_the_queue_into_the_log_and_reads_its_details_again() {
        let board = board();
        let (script, mut link, ctx, now) = connected(&board);
        link.ask(&ctx, Ask::Queue);
        link.ask(&ctx, Ask::Log(Filter::default()));
        link.ask(
            &ctx,
            Ask::Job {
                hotfolder: "a".to_owned(),
                job: "j2".to_owned(),
            },
        );
        frames(&mut link, &ctx, now, true, |l| {
            l.desk().queue.is_some() && l.desk().log.loaded && l.desk().detail.is_some()
        });
        board.calls.lock().unwrap().clear();
        let mut done = line(
            3,
            "2026-12-29T10:05:00Z",
            "j2",
            JobState::Done,
            &["two.pdf"],
        );
        done.duration_ms = Some(1200);
        board.rows.lock().unwrap()[1].entry = done.clone();
        script.send(Notification::JobChanged {
            hotfolder: "a".to_owned(),
            entry: Box::new(done),
        });
        frames(&mut link, &ctx, now, true, |l| {
            l.desk().queue.as_ref().is_some_and(Vec::is_empty)
                && l.desk()
                    .detail
                    .as_ref()
                    .is_some_and(|d| d.entries[0].seq == 3)
        });
        assert_eq!(link.desk().log.jobs[0].entry.job, "j2");
        assert_eq!(
            board.calls(),
            ["get_job a j2"],
            "only the details are read again"
        );
    }

    #[test]
    fn a_notification_about_the_job_shown_before_does_not_replace_the_one_asked_for() {
        let board = board();
        let (script, mut link, ctx, now) = connected(&board);
        let job = |job: &str| Ask::Job {
            hotfolder: "a".to_owned(),
            job: job.to_owned(),
        };
        link.ask(&ctx, job("j2"));
        frames(&mut link, &ctx, now, true, |l| l.desk().detail.is_some());
        board.hold();
        link.ask(&ctx, job("j1"));
        script.send(Notification::JobChanged {
            hotfolder: "a".to_owned(),
            entry: Box::new(line(
                3,
                "2026-12-29T10:05:00Z",
                "j2",
                JobState::Done,
                &["two.pdf"],
            )),
        });
        thread::sleep(Duration::from_millis(50));
        link.frame(&ctx, now, true);
        board.release();
        frames(&mut link, &ctx, now, true, |l| !l.asking(Kind::Job));
        assert_eq!(link.desk().detail.as_ref().unwrap().job, "j1");
        assert_eq!(board.calls(), ["get_job a j2", "get_job a j1"]);
    }

    #[test]
    fn reload_asks_again_for_the_details_that_failed() {
        let board = board();
        let (_script, mut link, ctx, now) = connected(&board);
        link.ask(
            &ctx,
            Ask::Job {
                hotfolder: "a".to_owned(),
                job: "late".to_owned(),
            },
        );
        frames(&mut link, &ctx, now, true, |l| {
            l.failure(Kind::Job).is_some()
        });
        board.rows.lock().unwrap().push(row(
            "a",
            line(
                9,
                "2026-12-29T11:00:00Z",
                "late",
                JobState::Waiting,
                &["late.pdf"],
            ),
        ));
        link.reload(&ctx);
        frames(&mut link, &ctx, now, true, |l| l.desk().detail.is_some());
        assert_eq!(link.desk().detail.as_ref().unwrap().job, "late");
        assert!(link.failure(Kind::Job).is_none());
    }

    #[test]
    fn a_second_filter_change_builds_on_the_first_one_still_on_its_way() {
        let board = board();
        let (_script, mut link, ctx, now) = connected(&board);
        link.ask(&ctx, Ask::Log(Filter::default()));
        frames(&mut link, &ctx, now, true, |l| l.desk().log.loaded);
        board.hold();
        // The panel builds each change on the filter its controls show.
        let mut first = link.desk().log.wanted();
        first.hotfolder = Some("a".to_owned());
        link.ask(&ctx, Ask::Log(first));
        let mut second = link.desk().log.wanted();
        assert_eq!(
            second.hotfolder.as_deref(),
            Some("a"),
            "the controls keep it"
        );
        second.state = Some(JobState::Error);
        link.ask(&ctx, Ask::Log(second));
        board.release();
        frames(&mut link, &ctx, now, true, |l| !l.asking(Kind::Log));
        let shown = &link.desk().log.filter;
        assert_eq!(shown.hotfolder.as_deref(), Some("a"));
        assert_eq!(shown.state, Some(JobState::Error));
        assert!(link.desk().log.asked.is_none());
    }

    #[test]
    fn a_saved_configuration_reads_the_job_lists_again() {
        let board = board();
        let (script, mut link, ctx, now) = connected(&board);
        link.ask(&ctx, Ask::Queue);
        link.ask(&ctx, Ask::Log(Filter::default()));
        frames(&mut link, &ctx, now, true, |l| {
            l.desk().queue.as_ref().is_some_and(|q| q.len() == 1) && l.desk().log.loaded
        });
        // Another client saves a configuration without the hot folder of the waiting job.
        board.rows.lock().unwrap().retain(|r| r.entry.job != "j2");
        let mut status = link.live().unwrap().status.clone();
        status.config_hash = "changed".to_owned();
        script.send(Notification::StatusChanged { status });
        frames(&mut link, &ctx, now, true, |l| {
            l.desk().queue.as_ref().is_some_and(Vec::is_empty)
        });
        frames(&mut link, &ctx, now, true, |l| !l.asking(Kind::Log));
        assert!(link.desk().log.jobs.iter().all(|r| r.entry.job != "j2"));
    }

    #[test]
    fn an_action_reports_its_result_and_a_lost_link_forgets_the_desk() {
        let board = board();
        let (script, mut link, ctx, now) = connected(&board);
        link.ask(&ctx, Ask::Queue);
        link.ask(&ctx, Ask::Act(Act::Pause("a".to_owned())));
        let events = frames(&mut link, &ctx, now, true, |l| l.desk().queue.is_some());
        let mut events = events;
        if !events.iter().any(|e| matches!(e, Event::Acted(..))) {
            events = frames(&mut link, &ctx, now, true, |_| true);
        }
        assert!(
            events.contains(&Event::Acted(Act::Pause("a".to_owned()), Ok(None))),
            "{events:?}"
        );
        *board.refuse.lock().unwrap() = Some(ControlError::new(ErrorCode::NoSuchJob, "gone"));
        link.ask(
            &ctx,
            Ask::Act(Act::Cancel {
                hotfolder: "a".to_owned(),
                job: "j9".to_owned(),
            }),
        );
        let mut failed = Vec::new();
        for _ in 0..400 {
            failed.extend(link.frame(&ctx, now, true));
            if !failed.is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(
            matches!(&failed[0], Event::Acted(Act::Cancel { .. }, Err(e)) if e.contains("gone"))
        );

        script.end();
        frames(&mut link, &ctx, now, true, |l| l.live().is_none());
        assert!(
            link.desk().queue.is_none(),
            "nothing of the old connection stays"
        );
        assert!(!link.needs(Kind::Queue), "no question without a connection");
    }

    #[test]
    fn a_failed_question_is_not_asked_by_itself_again_until_reload() {
        let board = board();
        board.toml.lock().unwrap().clear();
        let (_script, mut link, ctx, now) = connected(&board);
        link.ask(&ctx, Ask::Config);
        frames(&mut link, &ctx, now, true, |l| !l.asking(Kind::Config));
        assert!(link.failure(Kind::Config).is_some());
        assert!(
            !link.needs(Kind::Config),
            "a failure is not asked again by itself"
        );
        CONFIG.clone_into(&mut board.toml.lock().unwrap());
        *board.findings.lock().unwrap() = vec![Finding::new("E_HF_CYCLE")];
        link.reload(&ctx);
        assert!(link.needs(Kind::Config), "F5 forgets the failure");
        link.ask(&ctx, Ask::Config);
        frames(&mut link, &ctx, now, true, |l| !l.asking(Kind::Config));
        assert!(link.failure(Kind::Config).is_none());
        assert!(link.desk().folders.as_ref().unwrap().broken());
    }

    #[test]
    fn the_statistics_are_computed_from_the_jobs_of_the_month() {
        let board = board();
        let hour_ago = desk_stamp(Timestamp::now() - jiff::SignedDuration::from_hours(1));
        board.rows.lock().unwrap()[0].entry.at = hour_ago;
        let (_script, mut link, ctx, now) = connected(&board);
        link.ask(&ctx, Ask::Stats);
        assert!(link.desk().stats_busy);
        frames(&mut link, &ctx, now, true, |l| !l.asking(Kind::Stats));
        let stats = &link.desk().stats.as_ref().unwrap().0;
        assert_eq!(stats[0].name, "a");
        assert_eq!(stats[0].done, [1, 1, 1], "the waiting job does not count");
        assert!(!link.desk().stats_busy);
    }

    #[test]
    fn a_notification_during_the_first_read_is_taken_into_the_answer() {
        let board = board();
        let (script, mut link, ctx, now) = connected(&board);
        board.hold();
        link.ask(&ctx, Ask::Queue);
        link.ask(&ctx, Ask::Log(Filter::default()));
        // The service read its journals: j2 waits. Then j2 finishes before the answer arrives.
        thread::sleep(Duration::from_millis(50));
        let mut done = line(
            3,
            "2026-12-29T10:05:00Z",
            "j2",
            JobState::Done,
            &["two.pdf"],
        );
        done.duration_ms = Some(10);
        script.send(Notification::JobChanged {
            hotfolder: "a".to_owned(),
            entry: Box::new(done),
        });
        frames(&mut link, &ctx, now, true, |l| {
            l.asking(Kind::Queue) && l.desk().queue.is_none()
        });
        thread::sleep(Duration::from_millis(50));
        link.frame(&ctx, now, true);
        board.release();
        frames(&mut link, &ctx, now, true, |l| {
            !l.asking(Kind::Queue) && !l.asking(Kind::Log)
        });
        assert_eq!(link.desk().queue.as_ref().unwrap().len(), 0, "j2 is done");
        let j2 = link
            .desk()
            .log
            .jobs
            .iter()
            .find(|r| r.entry.job == "j2")
            .unwrap();
        assert_eq!(j2.entry.state, JobState::Done);
    }

    /// The draft once the configuration was read.
    fn drafted(board: &Arc<Board>) -> (Scripted, Link, Context, Instant) {
        let (script, mut link, ctx, now) = connected(board);
        link.ask(&ctx, Ask::Config);
        frames(&mut link, &ctx, now, true, |l| l.rules().is_some());
        (script, link, ctx, now)
    }

    #[test]
    fn the_draft_is_checked_after_the_delay_and_saved_over_the_file_it_was_read_from() {
        let board = board();
        let (_script, mut link, ctx, now) = drafted(&board);
        board.calls.lock().unwrap().clear();
        let rules = link.rules_mut().unwrap();
        rules.chosen = Some(0);
        rules.edit(now).unwrap().input_dir = "/hot/a/new".into();
        link.tick_rules(&ctx, now);
        link.tick_rules(&ctx, now + Duration::from_millis(100));
        assert!(board.calls().is_empty(), "not before 300 ms");
        *board.findings.lock().unwrap() = vec![
            Finding::new("W_HF_SOMETHING")
                .hotfolder("a")
                .field("input_dir"),
        ];
        link.tick_rules(&ctx, now + crate::automation::rules::CHECK_DELAY);
        frames(&mut link, &ctx, now, true, |l| {
            l.rules().is_some_and(|r| !r.findings().is_empty())
        });
        assert_eq!(board.calls(), vec!["validate_config".to_owned()]);
        assert_eq!(link.rules().unwrap().field_findings("input_dir").count(), 1);

        link.save_rules(&ctx);
        assert!(link.rules().unwrap().saving);
        let events = frames(&mut link, &ctx, now, true, |l| !l.rules().unwrap().saving);
        assert!(events.contains(&Event::Saved(None, Ok(()))), "{events:?}");
        assert!(board.calls().contains(&"save_config hash".to_owned()));
        assert!(board.toml.lock().unwrap().contains("/hot/a/new"));
        let rules = link.rules().unwrap();
        assert_eq!(rules.base.hash, "hash-1");
        assert!(!rules.dirty());
        assert_eq!(rules.chosen_name(), Some("a"));
    }

    #[test]
    fn a_file_changed_meanwhile_is_a_conflict_that_can_be_reloaded_or_kept() {
        let board = board();
        let (_script, mut link, ctx, now) = drafted(&board);
        let rules = link.rules_mut().unwrap();
        rules.chosen = Some(0);
        rules.edit(now).unwrap().input_dir = "/hot/a/mine".into();
        board.saved_elsewhere(&CONFIG.replace("/hot/a/out", "/hot/a/theirs"));
        link.save_rules(&ctx);
        let events = frames(&mut link, &ctx, now, true, |l| {
            l.rules().is_some_and(|r| r.conflict && r.newer.is_some())
        });
        assert!(
            !events.iter().any(|e| matches!(e, Event::Saved(..))),
            "a conflict is shown in the editor, not as a toast"
        );
        assert!(
            board.toml.lock().unwrap().contains("/hot/a/theirs"),
            "nothing written"
        );

        // "Entwurf behalten": the next save goes over the newer file.
        link.rules_mut().unwrap().keep(now);
        link.save_rules(&ctx);
        frames(&mut link, &ctx, now, true, |l| !l.rules().unwrap().saving);
        assert!(board.toml.lock().unwrap().contains("/hot/a/mine"));
        assert!(board.calls().contains(&"save_config hash-1".to_owned()));

        // "Neu laden": the draft follows the file again.
        let rules = link.rules_mut().unwrap();
        rules.edit(now).unwrap().input_dir = "/hot/a/lost".into();
        board.saved_elsewhere(CONFIG);
        link.save_rules(&ctx);
        frames(&mut link, &ctx, now, true, |l| l.rules().unwrap().conflict);
        link.discard_rules(&ctx);
        frames(&mut link, &ctx, now, true, |l| {
            l.rules()
                .is_some_and(|r| r.base.hash == "hash-3" && !r.conflict)
        });
        let rules = link.rules().unwrap();
        assert!(!rules.dirty());
        assert_eq!(
            rules.entries[0].config.input_dir,
            PathBuf::from("/hot/a/in")
        );
    }

    #[test]
    fn an_invalid_draft_is_refused_with_its_findings() {
        let board = board();
        let (_script, mut link, ctx, now) = drafted(&board);
        let rules = link.rules_mut().unwrap();
        rules.chosen = Some(0);
        rules.edit(now).unwrap().input_dir = "".into();
        *board.findings.lock().unwrap() = vec![
            Finding::new("E_HF_CONFIG_DIR")
                .hotfolder("a")
                .field("input_dir"),
        ];
        link.save_rules(&ctx);
        let events = frames(&mut link, &ctx, now, true, |l| !l.rules().unwrap().saving);
        assert!(
            events
                .iter()
                .any(|e| matches!(e, Event::Saved(None, Err(_))))
        );
        let rules = link.rules().unwrap();
        assert!(rules.refused.is_some());
        assert_eq!(rules.field_findings("input_dir").count(), 1);
        assert!(rules.dirty(), "the draft stays");
    }

    #[test]
    fn delete_saves_the_file_without_the_hot_folder_and_keeps_the_other_changes() {
        let board = board();
        CONFIG
            .replace("name = \"a\"", "name = \"b\"")
            .replace("/hot/a/", "/hot/b/")
            .lines()
            .skip(1)
            .for_each(|line| {
                let mut toml = board.toml.lock().unwrap();
                toml.push_str(line);
                toml.push('\n');
            });
        let (_script, mut link, ctx, now) = drafted(&board);
        let rules = link.rules_mut().unwrap();
        assert_eq!(rules.entries.len(), 2);
        rules.chosen = Some(1);
        rules.edit(now).unwrap().input_dir = "/hot/b/new".into();
        rules.add(now);
        // Findings of the draft before the delete, such as an overlap with a.
        rules.checked = Some(("before".to_owned(), vec![Finding::new("E_HF_CYCLE")]));
        rules.changed_at = None;
        link.delete_hotfolder(&ctx, "a");
        let events = frames(&mut link, &ctx, now, true, |l| !l.rules().unwrap().saving);
        let rules = link.rules().unwrap();
        assert!(rules.findings().is_empty(), "the old findings are gone");
        assert!(
            rules.changed_at.is_some(),
            "the kept draft is checked again"
        );
        assert!(
            events.contains(&Event::Saved(Some("a".to_owned()), Ok(()))),
            "{events:?}"
        );
        let saved = board.toml.lock().unwrap().clone();
        assert!(!saved.contains("name = \"a\""));
        assert!(
            saved.contains("/hot/b/in"),
            "the edit of b is not saved with the delete"
        );
        let rules = link.rules().unwrap();
        let names: Vec<&str> = rules
            .entries
            .iter()
            .map(|e| e.config.name.as_str())
            .collect();
        assert_eq!(names, ["b", "hotfolder"]);
        assert_eq!(
            rules.entries[0].config.input_dir,
            PathBuf::from("/hot/b/new")
        );
        assert!(rules.dirty());

        // A new hot folder that was never saved only leaves the draft.
        board.calls.lock().unwrap().clear();
        link.delete_hotfolder(&ctx, "hotfolder");
        assert_eq!(link.rules().unwrap().entries.len(), 1);
        assert!(!board.calls().iter().any(|c| c.starts_with("save_config")));
    }

    #[test]
    fn a_file_is_tested_with_the_chosen_hot_folder() {
        let board = board();
        let (_script, mut link, ctx, now) = drafted(&board);
        *board.tested.lock().unwrap() = Some(FileTest {
            candidate: true,
            reasons: Vec::new(),
            params: BTreeMap::new(),
            template: "template.flat-nup".to_owned(),
            sidecar: None,
            outputs: Some(vec!["/hot/a/out/x.pdf".to_owned()]),
            output_error: None,
        });
        link.test_file(&ctx, "a", "/hot/a/in/x.pdf".into());
        frames(&mut link, &ctx, now, true, |l| {
            l.rules().is_some_and(|r| r.test.is_some())
        });
        assert!(
            board
                .calls()
                .contains(&"test_file a /hot/a/in/x.pdf".to_owned())
        );
        let (hotfolder, answer) = link.rules().unwrap().test.clone().unwrap();
        assert_eq!(hotfolder, "a");
        assert!(answer.unwrap().candidate);
    }

    #[test]
    fn the_draft_outlasts_a_lost_link() {
        let board = board();
        let (script, mut link, ctx, now) = drafted(&board);
        let rules = link.rules_mut().unwrap();
        rules.chosen = Some(0);
        rules.edit(now).unwrap().input_dir = "/hot/a/kept".into();
        script.end();
        frames(&mut link, &ctx, now, true, |l| l.live().is_none());
        let rules = link.rules().unwrap();
        assert!(rules.dirty());
        assert_eq!(
            rules.entries[0].config.input_dir,
            PathBuf::from("/hot/a/kept")
        );
    }

    #[test]
    fn a_save_lost_with_its_connection_can_be_made_again() {
        let board = board();
        let (script, mut link, ctx, now) = drafted(&board);
        let rules = link.rules_mut().unwrap();
        rules.chosen = Some(0);
        rules.edit(now).unwrap().input_dir = "/hot/a/kept".into();
        // A save on its way when the connection ends: its answer is dropped.
        rules.saving = true;
        script.end();
        frames(&mut link, &ctx, now, true, |l| l.live().is_none());
        let rules = link.rules().unwrap();
        assert!(!rules.saving);
        assert!(rules.dirty());
    }

    #[test]
    fn discard_waits_for_a_save_on_its_way() {
        let board = board();
        let (_script, mut link, ctx, now) = drafted(&board);
        let rules = link.rules_mut().unwrap();
        rules.chosen = Some(0);
        rules.edit(now).unwrap().input_dir = "/hot/a/mine".into();
        rules.saving = true;
        link.discard_rules(&ctx);
        let rules = link.rules().unwrap();
        assert!(rules.saving);
        assert!(rules.dirty(), "the draft is not thrown away under the save");
    }

    #[test]
    fn a_check_of_a_discarded_draft_shows_no_findings() {
        let board = board();
        let (_script, mut link, ctx, now) = drafted(&board);
        let rules = link.rules_mut().unwrap();
        rules.chosen = Some(0);
        rules.edit(now).unwrap().input_dir = "/hot/a/mine".into();
        // A check of this draft is on its way when it is thrown away.
        let pending = link.check_ticket;
        link.discard_rules(&ctx);
        frames(&mut link, &ctx, now, true, |l| {
            l.rules().is_some_and(|r| !r.dirty())
        });
        let generation = link.live.as_ref().unwrap().generation;
        link.sender
            .send(Message::Answer(
                generation,
                Answer::Checked {
                    ticket: pending,
                    toml: "stale".to_owned(),
                    result: Ok(vec![Finding {
                        hotfolder: Some("a".to_owned()),
                        field: Some("input_dir".to_owned()),
                        ..Finding::new("E_HF_CYCLE")
                    }]),
                },
            ))
            .unwrap();
        frames(&mut link, &ctx, now, true, |_| true);
        assert!(
            link.rules().unwrap().findings().is_empty(),
            "the discarded draft's findings are not shown"
        );
    }

    #[test]
    fn a_check_of_a_text_before_the_save_shows_no_findings() {
        let board = board();
        let (_script, mut link, ctx, now) = drafted(&board);
        let rules = link.rules_mut().unwrap();
        rules.chosen = Some(0);
        rules.edit(now).unwrap().input_dir = "/hot/a/mine".into();
        // A check of an earlier text is on its way when the draft is saved.
        let pending = link.check_ticket;
        link.save_rules(&ctx);
        frames(&mut link, &ctx, now, true, |l| {
            l.rules().is_some_and(|r| !r.saving && !r.dirty())
        });
        let generation = link.live.as_ref().unwrap().generation;
        link.sender
            .send(Message::Answer(
                generation,
                Answer::Checked {
                    ticket: pending,
                    toml: "earlier".to_owned(),
                    result: Ok(vec![Finding::new("E_HF_CYCLE")]),
                },
            ))
            .unwrap();
        frames(&mut link, &ctx, now, true, |_| true);
        assert!(
            link.rules().unwrap().findings().is_empty(),
            "the earlier text's findings are not shown over the saved draft"
        );
    }

    #[test]
    fn a_file_test_made_before_a_save_is_dropped() {
        let board = board();
        let (_script, mut link, ctx, now) = drafted(&board);
        let pending = link.test_ticket;
        let rules = link.rules_mut().unwrap();
        rules.chosen = Some(0);
        rules.edit(now).unwrap().input_dir = "/hot/a/mine".into();
        link.save_rules(&ctx);
        frames(&mut link, &ctx, now, true, |l| {
            l.rules().is_some_and(|r| !r.saving && !r.dirty())
        });
        let generation = link.live.as_ref().unwrap().generation;
        link.sender
            .send(Message::Answer(
                generation,
                Answer::Tested {
                    ticket: pending,
                    hotfolder: "a".to_owned(),
                    result: Ok(FileTest {
                        candidate: true,
                        reasons: Vec::new(),
                        params: BTreeMap::new(),
                        template: "template.flat-nup".to_owned(),
                        sidecar: None,
                        outputs: None,
                        output_error: None,
                    }),
                },
            ))
            .unwrap();
        frames(&mut link, &ctx, now, true, |_| true);
        assert!(
            link.rules().unwrap().test.is_none(),
            "the test ran against the settings before the save"
        );
    }

    #[test]
    fn a_file_test_made_before_a_newer_file_was_read_is_dropped() {
        let board = board();
        let (_script, mut link, ctx, now) = drafted(&board);
        let pending = link.test_ticket;
        // Another client saved the file meanwhile.
        board
            .toml
            .lock()
            .unwrap()
            .push_str("\n# Changed elsewhere.\n");
        *board.saves.lock().unwrap() += 1;
        link.ask(&ctx, Ask::Config);
        let hash = link.rules().unwrap().base.hash.clone();
        frames(&mut link, &ctx, now, true, |l| {
            l.rules().is_some_and(|r| r.base.hash != hash)
        });
        let generation = link.live.as_ref().unwrap().generation;
        link.sender
            .send(Message::Answer(
                generation,
                Answer::Tested {
                    ticket: pending,
                    hotfolder: "a".to_owned(),
                    result: Err(ControlError::new(ErrorCode::NoSuchJob, "late")),
                },
            ))
            .unwrap();
        frames(&mut link, &ctx, now, true, |_| true);
        assert!(
            link.rules().unwrap().test.is_none(),
            "the test ran against the settings before"
        );
    }

    #[test]
    fn a_late_answer_to_an_earlier_file_test_is_dropped() {
        let board = board();
        let (_script, mut link, ctx, now) = drafted(&board);
        let test = |candidate: bool| FileTest {
            candidate,
            reasons: Vec::new(),
            params: BTreeMap::new(),
            template: "template.flat-nup".to_owned(),
            sidecar: None,
            outputs: None,
            output_error: None,
        };
        *board.tested.lock().unwrap() = Some(test(true));
        link.test_file(&ctx, "a", "/hot/a/in/first.pdf".into());
        frames(&mut link, &ctx, now, true, |l| {
            l.rules().is_some_and(|r| r.test.is_some())
        });
        link.test_file(&ctx, "a", "/hot/a/in/second.pdf".into());
        frames(&mut link, &ctx, now, true, |l| {
            l.rules().is_some_and(|r| r.test.is_some())
        });
        // The answer to the first test comes last.
        let generation = link.live.as_ref().unwrap().generation;
        link.sender
            .send(Message::Answer(
                generation,
                Answer::Tested {
                    ticket: 1,
                    hotfolder: "a".to_owned(),
                    result: Ok(test(false)),
                },
            ))
            .unwrap();
        frames(&mut link, &ctx, now, true, |_| true);
        let (_, answer) = link.rules().unwrap().test.clone().unwrap();
        assert!(answer.unwrap().candidate, "the second test's answer stays");
    }

    #[test]
    fn a_change_made_offline_is_checked_once_the_link_is_back() {
        let board = board();
        let (script, mut link, ctx, now) = drafted(&board);
        script.end();
        frames(&mut link, &ctx, now, true, |l| l.live().is_none());
        let rules = link.rules_mut().unwrap();
        rules.chosen = Some(0);
        rules.edit(now).unwrap().input_dir = "/hot/a/offline".into();
        link.tick_rules(&ctx, now + crate::automation::rules::CHECK_DELAY);
        assert!(
            link.rules().unwrap().changed_at.is_some(),
            "the check stays due while there is no link"
        );
    }

    #[test]
    fn a_check_lost_with_the_link_is_made_again() {
        let board = board();
        let (script, mut link, ctx, now) = drafted(&board);
        let rules = link.rules_mut().unwrap();
        rules.chosen = Some(0);
        rules.edit(now).unwrap().input_dir = "/hot/a/lost".into();
        link.tick_rules(&ctx, now + crate::automation::rules::CHECK_DELAY);
        assert!(
            link.rules().unwrap().changed_at.is_none(),
            "the check is on its way"
        );
        script.end();
        frames(&mut link, &ctx, now, true, |l| l.live().is_none());
        assert!(
            link.rules().unwrap().changed_at.is_some(),
            "the draft is due for a check again"
        );
    }

    fn desk_stamp(at: Timestamp) -> String {
        crate::automation::desk::stamp(at)
    }
}
