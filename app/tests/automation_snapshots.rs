// SPDX-License-Identifier: GPL-3.0-or-later

//! Image snapshots of acceptance test 19 of `hotfolder.md` 14: the workspace Automatisierung
//! with a connected service, in the dark and the light look, 1440 × 900 points at 100 %. The
//! list shows two hot folders, the queue is empty, the log shows a done and a failed job. The
//! functions against a real runtime are tested in `src/shell/chrome/automation_live_tests.rs`.
//!
//! The service is a fixed client in memory, so that the images do not depend on the clock: an
//! empty queue (its rows say how long ago) and the times of the log in UTC; in another time
//! zone the test is skipped (`TZ=UTC` runs it).
//!
//! Policy via `SPORK_SNAPSHOTS` as in `shell_snapshots.rs`.

mod common;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use common::{recording, require};
use egui::Vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use spork_app::automation::Link;
use spork_app::automation::link::{Connect, Connected, Mode};
use spork_app::commands::invocation::Invocation;
use spork_app::commands::keymap::Os;
use spork_app::design;
use spork_app::session::Connection;
use spork_app::shell::chrome::Shell;
use spork_app::texts::Texts;
use spork_automation::Finding;
use spork_automation::control::{
    AutomationClient, ConfigText, ControlError, ErrorCode, FileTest, HotfolderInfo, JobDetail,
    JobList, JobQuery, JobSummary, Notification, Saved, Status,
};
use spork_automation::journal::{Entry, InputRecord, JobError, JobState};
use spork_automation::runtime::FolderState;
use spork_i18n::Lang;
use spork_session::{MockSession, Settings, Theme};

const CONFIG: &str = r#"schema_version = 1

[[hotfolder]]
name = "flyer"
input_dir = "/hot/flyer/in"
output_dir = "/hot/flyer/out"
done = "delete"
error_dir = "/hot/flyer/error"
template = "template.flat-nup"

[[hotfolder]]
name = "booklet"
input_dir = "/hot/booklet/in"
output_dir = "/hot/booklet/out"
done = "delete"
error_dir = "/hot/booklet/error"
template = "template.booklet-saddle"
"#;

fn folder(name: &str, done: usize, errors: usize) -> HotfolderInfo {
    HotfolderInfo {
        name: name.to_owned(),
        enabled: true,
        state: FolderState::Watching,
        waiting: 0,
        running: 0,
        done_24h: done,
        errors_24h: errors,
        last_error: None,
    }
}

fn status() -> Status {
    Status {
        owner: None,
        config_path: "/hot/hotfolders.toml".to_owned(),
        config_hash: "hash".to_owned(),
        state_dir: None,
        hotfolders: vec![folder("flyer", 1, 1), folder("booklet", 0, 0)],
    }
}

fn line(seq: u64, at: &str, job: &str, state: JobState, input: &str) -> Entry {
    Entry {
        seq,
        at: at.to_owned(),
        job: job.to_owned(),
        state,
        attempt: 1,
        inputs: vec![InputRecord {
            name: input.to_owned(),
            size: 48_213,
            mtime_ns: 0,
            sha256: String::new(),
        }],
        now: 0,
        params: BTreeMap::new(),
        template: "template.flat-nup".to_owned(),
        outputs: Vec::new(),
        exit_code: None,
        error: None,
        issues: None,
        duration_ms: Some(2_400),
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

/// The last lines of the log, the newest first.
fn rows() -> Vec<JobSummary> {
    let mut failed = line(
        2,
        "2026-12-29T10:15:00Z",
        "j2",
        JobState::Error,
        "broken.pdf",
    );
    failed.exit_code = Some(3);
    failed.error = Some(JobError {
        code: "E_HF_ENCRYPTED".to_owned(),
        args: BTreeMap::new(),
    });
    let mut done = line(1, "2026-12-29T09:00:00Z", "j1", JobState::Done, "flyer.pdf");
    done.exit_code = Some(0);
    done.outputs = vec!["flyer-imposed.pdf".to_owned()];
    vec![
        JobSummary {
            hotfolder: "flyer".to_owned(),
            entry: failed,
        },
        JobSummary {
            hotfolder: "flyer".to_owned(),
            entry: done,
        },
    ]
}

fn refused() -> ControlError {
    ControlError::new(ErrorCode::Unavailable, "not in this test")
}

/// A service that answers with the same hot folders and jobs every time.
struct Fixed;

impl AutomationClient for Fixed {
    fn status(&self) -> Result<Status, ControlError> {
        Ok(status())
    }
    fn list_jobs(&self, query: &JobQuery) -> Result<JobList, ControlError> {
        let jobs = rows()
            .into_iter()
            // Every span holds these jobs, whatever the clock says: `since` is left out.
            .filter(|r| query.hotfolder.as_ref().is_none_or(|h| *h == r.hotfolder))
            .filter(|r| query.states.is_empty() || query.states.contains(&r.entry.state))
            .filter(|r| query.before_seq.is_none_or(|b| r.entry.seq < b))
            .collect();
        Ok(JobList { jobs, more: false })
    }
    fn get_job(&self, hotfolder: &str, job: &str) -> Result<JobDetail, ControlError> {
        let entry = rows()
            .into_iter()
            .find(|r| r.entry.job == job)
            .ok_or_else(|| ControlError::new(ErrorCode::NoSuchJob, job))?
            .entry;
        Ok(JobDetail {
            hotfolder: hotfolder.to_owned(),
            job: job.to_owned(),
            entries: vec![entry],
            log: None,
        })
    }
    fn pause(&self, _: &str) -> Result<(), ControlError> {
        Err(refused())
    }
    fn resume(&self, _: &str) -> Result<(), ControlError> {
        Err(refused())
    }
    fn cancel(&self, _: &str, _: &str) -> Result<(), ControlError> {
        Err(refused())
    }
    fn retry(&self, _: &str, _: &str) -> Result<String, ControlError> {
        Err(refused())
    }
    fn retry_actions(&self, _: &str, _: &str) -> Result<(), ControlError> {
        Err(refused())
    }
    fn get_config(&self) -> Result<ConfigText, ControlError> {
        Ok(ConfigText {
            toml: CONFIG.to_owned(),
            hash: "hash".to_owned(),
            base_dir: None,
        })
    }
    fn validate_config(&self, _: &str) -> Result<Vec<Finding>, ControlError> {
        Ok(Vec::new())
    }
    fn save_config(&self, _: &str, _: &str) -> Result<Saved, ControlError> {
        Err(refused())
    }
    fn test_file(&self, _: &str, _: &Path) -> Result<FileTest, ControlError> {
        Err(refused())
    }
    fn subscribe(&self) -> Receiver<Notification> {
        mpsc::channel().1
    }
}

fn connect() -> Connect {
    Arc::new(|| {
        // The connection lasts as long as its notifications can come.
        let (sender, notifications) = mpsc::channel();
        std::mem::forget(sender);
        Ok(Connected {
            client: Arc::new(Fixed),
            mode: Mode::Service,
            version: "1.0.0".to_owned(),
            status: status(),
            notifications,
            halt: None,
        })
    })
}

fn shell(light: bool, lang: Lang) -> Shell {
    let mut connection = Connection::new(
        Box::new(MockSession::new(recording("empty", &[]))),
        Instant::now(),
    );
    connection.bootstrap();
    // The answer to `GetSettings` is still on its way and would replace the look chosen here.
    connection.pump(Instant::now());
    connection.state_mut().settings = Settings {
        theme: if light { Theme::Light } else { Theme::Dark },
        ..Settings::default()
    };
    Shell::new(connection, Texts::new(lang), None, Os::Linux)
        .with_automation(Link::new(Some(connect()), None))
}

/// Frames until `done` holds: the link answers on threads of its own.
fn settle(h: &mut Harness<'static, Shell>, what: &str, done: impl Fn(&Shell) -> bool) {
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        h.run_steps(1);
        if done(h.state()) {
            h.run_steps(12);
            return;
        }
        assert!(Instant::now() < until, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn picture(light: bool, lang: Lang) {
    // The log shows local times: the baselines are drawn in UTC, the zone of the CI machines.
    let utc = rows().iter().all(|r| {
        r.entry
            .at
            .parse::<jiff::Timestamp>()
            .is_ok_and(|at| jiff::tz::TimeZone::system().to_offset(at) == jiff::tz::Offset::UTC)
    });
    if !utc {
        println!("SKIPPED: the local time zone is not UTC (TZ=UTC draws the image)");
        return;
    }
    let mut h = Harness::builder()
        .with_size(Vec2::new(1440.0, 900.0))
        .with_pixels_per_point(1.0)
        .with_theme(if light {
            egui::Theme::Light
        } else {
            egui::Theme::Dark
        })
        .with_context_setup(design::fonts::install)
        .build_ui_state(
            |ui, shell: &mut Shell| shell.ui(ui, &mut |_, _| {}),
            shell(light, lang),
        );
    h.run_steps(12);
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "automation" })),
    );
    settle(&mut h, "the connection", |s| {
        s.automation().live().is_some()
    });
    settle(&mut h, "the list and the queue", |s| {
        let desk = s.automation().desk();
        desk.folders.is_some() && desk.queue.is_some()
    });
    let log = match lang {
        Lang::De => "Protokoll",
        Lang::En => "Log",
    };
    h.get_by_label(log).click();
    settle(&mut h, "the log", |s| {
        let log = &s.automation().desk().log;
        log.loaded && log.jobs.len() == 2
    });
    settle(&mut h, "the rule editor", |s| {
        s.automation().rules().is_some()
    });
    // The pointer leaves the tab it clicked, so that nothing is drawn hovered.
    h.event(egui::Event::PointerGone);
    h.run_steps(12);
    let name = format!(
        "automation-service-{}-{}",
        if light { "light" } else { "dark" },
        match lang {
            Lang::De => "de",
            Lang::En => "en",
        }
    );
    if let Err(reason) = common::snapshot(&mut h, &name, light, false) {
        assert!(!require(), "no renderer for the image snapshot: {reason}");
        println!("SKIPPED: {reason}");
    }
}

#[test]
fn the_automation_workspace_in_the_dark_look_in_german() {
    picture(false, Lang::De);
}

#[test]
fn the_automation_workspace_in_the_light_look_in_german() {
    picture(true, Lang::De);
}

#[test]
fn the_automation_workspace_in_the_dark_look_in_english() {
    picture(false, Lang::En);
}

#[test]
fn the_automation_workspace_in_the_light_look_in_english() {
    picture(true, Lang::En);
}
