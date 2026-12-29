// SPDX-License-Identifier: GPL-3.0-or-later

//! The hot folders in the shell (`hotfolder.md` 9.2, 9.3, 11.1, 12.1): the field of the status
//! bar, the automation workspace without a job, "Im Programm ausführen" and stopping it.

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use egui::accesskit::Toggled;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spork_i18n::Lang;

use super::tests::{harness, nothing, wide, workspace_toggled};
use super::*;
use crate::automation::Link;
use crate::automation::control::Outcome;
use crate::automation::link::Mode;
use crate::automation::testing::Scripted;

fn run(h: &mut Harness<'static, Shell>, id: &str) {
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, &Invocation::new(id));
    h.run_steps(5);
}

/// Frames until `done` holds: the link answers on threads of its own.
fn settle(h: &mut Harness<'static, Shell>, done: impl Fn(&Shell) -> bool) {
    for _ in 0..400 {
        h.run_steps(1);
        if done(h.state()) {
            h.run_steps(2);
            return;
        }
        thread::sleep(Duration::from_millis(5));
    }
    panic!("the shell did not get there");
}

fn toasts(h: &Harness<'static, Shell>) -> Vec<String> {
    h.state()
        .toasts()
        .items()
        .iter()
        .map(|t| t.text.clone())
        .collect()
}

#[test]
fn a_service_shows_its_state_in_the_status_bar_and_a_click_opens_the_workspace_without_a_job() {
    let script = Scripted::new();
    let shell =
        nothing(Lang::En).with_automation(Link::new(Some(script.connect(Mode::User, true)), None));
    let mut h = harness(shell, wide());
    settle(&mut h, |s| s.automation().live().is_some());
    h.get_by_label("Hot folder: watching").click();
    h.run_steps(4);
    assert_eq!(h.state().workspace(), "automation");
    assert_eq!(workspace_toggled(&h, "Automation"), Some(Toggled::True));
    assert_eq!(h.state().active(), None, "no job is needed");
    h.get_by_label("User service");
    h.get_by_label("Version 1.2.3");
}

#[test]
fn without_a_service_the_panel_offers_to_run_the_hot_folders_in_the_app_and_stops_them() {
    let script = Scripted::new();
    let shell = nothing(Lang::En).with_automation(Link::new(
        Some(script.connect(Mode::User, false)),
        Some(script.connect(Mode::InApp, true)),
    ));
    let mut h = harness(shell, wide());
    settle(&mut h, |s| {
        !s.automation().trying() && s.automation().error().is_some()
    });
    assert!(
        h.query_by_label("Hot folder: not connected").is_none(),
        "no field while no service ever answered"
    );

    run(&mut h, "automation.hotfolders");
    assert_eq!(h.state().workspace(), "automation");
    h.get_by_label("No hot folder service connected");
    h.get_by_label("Hot folder: not connected");

    h.get_by_label("Run in the app").click();
    settle(&mut h, |s| s.automation().mode() == Some(Mode::InApp));
    assert!(
        toasts(&h).contains(
            &"The hot folders now run in the app. They stop when the app closes.".to_owned()
        ),
        "{:?}",
        toasts(&h)
    );
    h.get_by_label("In the app");
    h.get_by_label("Hot folder: watching");

    run(&mut h, "automation.service_start");
    assert!(toasts(&h).contains(&"The hot folders are already running.".to_owned()));

    run(&mut h, "automation.service_stop");
    assert_eq!(h.state().automation().mode(), None);
    assert!(toasts(&h).contains(&"Hot folders stopped".to_owned()));
    for _ in 0..400 {
        if script.was_halted() {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert!(script.was_halted(), "the runtime in the app was halted");
    h.get_by_label("Hot folder: not connected");
}

#[test]
fn stopping_the_service_gives_no_warning_when_its_notifications_end_before_the_stop_returns() {
    let script = Arc::new(Scripted::new());
    let ended = Arc::clone(&script);
    let shell = nothing(Lang::En)
        .with_automation(Link::new(Some(script.connect(Mode::Service, true)), None))
        .with_service_control(Arc::new(move |_, op, _| {
            // The service ends its notifications first; the stop command returns later.
            ended.end();
            thread::sleep(Duration::from_millis(300));
            Outcome::Done(op)
        }));
    let mut h = harness(shell, wide());
    settle(&mut h, |s| s.automation().live().is_some());

    run(&mut h, "automation.service_stop");
    settle(&mut h, |s| s.automation().live().is_none());
    settle(&mut h, |s| !s.controlling());
    assert_eq!(toasts(&h), ["Hot folders stopped".to_owned()]);
}

#[test]
fn a_failed_stop_keeps_warning_when_the_link_is_lost_later() {
    let script = Arc::new(Scripted::new());
    let shell = nothing(Lang::En)
        .with_automation(Link::new(Some(script.connect(Mode::Service, true)), None))
        .with_service_control(Arc::new(|_, _, _| {
            Outcome::Failed("access denied".to_owned())
        }));
    let mut h = harness(shell, wide());
    settle(&mut h, |s| s.automation().live().is_some());

    run(&mut h, "automation.service_stop");
    settle(&mut h, |s| !s.controlling());
    script.end();
    settle(&mut h, |s| s.automation().live().is_none());
    let texts = toasts(&h);
    assert!(
        texts.iter().any(|t| t.contains("access denied")),
        "{texts:?}"
    );
    assert!(
        texts.contains(&"The connection to the hot folder service was lost.".to_owned()),
        "{texts:?}"
    );
}
