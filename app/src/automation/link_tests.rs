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
