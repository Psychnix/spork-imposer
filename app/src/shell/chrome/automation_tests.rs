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
fn the_panel_switches_autostart_and_notifications_of_the_notification_area() {
    use crate::automation::tray::Tray;
    use spork_hotfolderd::tray::autostart::Autostart;

    let dir = tempfile::tempdir().expect("temporary folder");
    let program = dir.path().join("spork-tray");
    std::fs::write(&program, "").expect("program");
    let entry = dir
        .path()
        .join("autostart")
        .join("spork-imposer-tray.desktop");
    let settings = dir.path().join("tray.toml");
    let tray = Tray::new(
        Some(Autostart::in_file(entry.clone(), program)),
        Some(settings.clone()),
    );
    let script = Scripted::new();
    let shell = nothing(Lang::En)
        .with_automation(Link::new(Some(script.connect(Mode::User, false)), None).with_tray(tray));
    let mut h = harness(shell, wide());
    run(&mut h, "automation.hotfolders");
    h.get_by_label("Notification area");

    h.get_by_label("Show in the notification area at login")
        .click();
    h.run_steps(4);
    assert!(entry.is_file(), "the autostart entry was written");
    assert!(h.state().automation().tray().autostart());

    h.get_by_label("Notify me of new errors").click();
    h.run_steps(4);
    let text = std::fs::read_to_string(&settings).expect("settings");
    assert!(
        !spork_hotfolderd::tray::places::notifications_on(Some(&text)),
        "{text}"
    );

    h.get_by_label("Show in the notification area at login")
        .click();
    h.run_steps(4);
    assert!(!entry.exists(), "the autostart entry was removed");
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
    // The panels Hotfolder, Warteschlange and Protokoll say so.
    assert!(
        h.query_all_by_label("No hot folder service connected")
            .count()
            >= 1
    );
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

mod panels {
    use spork_automation::journal::JobState;

    use super::*;
    use crate::automation::rules::Rules;
    use crate::automation::testing::{Board, line, row};

    const CONFIG: &str = r#"schema_version = 1
[[hotfolder]]
name = "flyer"
input_dir = "/hot/flyer/in"
template = "template.flat-nup"
output_dir = "/hot/flyer/out"
done = "delete"
error_dir = "/hot/flyer/error"
"#;

    /// The shell in the automation workspace, connected to a service in memory with a waiting
    /// job and a failed one.
    fn opened() -> (Arc<Board>, Scripted, Harness<'static, Shell>) {
        opened_with(CONFIG)
    }

    fn opened_with(config: &str) -> (Arc<Board>, Scripted, Harness<'static, Shell>) {
        let board = Board::default();
        config.clone_into(&mut board.toml.lock().unwrap());
        let mut failed = line(
            1,
            "2026-12-29T09:00:00Z",
            "j1",
            JobState::Error,
            &["broken.pdf"],
        );
        failed.error = Some(spork_automation::journal::JobError {
            code: "E_HF_ENCRYPTED".to_owned(),
            args: BTreeMap::new(),
        });
        board.rows.lock().unwrap().extend([
            row("flyer", failed),
            row(
                "flyer",
                line(
                    2,
                    "2026-12-29T10:00:00Z",
                    "j2",
                    JobState::Waiting,
                    &["new.pdf"],
                ),
            ),
        ]);
        let board = Arc::new(board);
        let script = Scripted::new();
        let client: Arc<dyn spork_automation::control::AutomationClient> = Arc::clone(&board) as _;
        let shell = nothing(Lang::En).with_automation(Link::new(
            Some(script.connect_to(Mode::User, true, client, &["flyer"])),
            None,
        ));
        let mut h = harness(shell, wide());
        settle(&mut h, |s| s.automation().live().is_some());
        h.get_by_label("Hot folder: watching").click();
        settle(&mut h, |s| {
            s.automation().desk().queue.is_some() && s.automation().desk().folders.is_some()
        });
        (board, script, h)
    }

    #[test]
    fn the_list_shows_the_hot_folders_and_pauses_the_chosen_one() {
        let (board, _script, mut h) = opened();
        h.get_by_label("Input folder");
        h.get_by_label("/hot/flyer/in");
        h.get_by_label("Choose a hot folder for its actions.");
        // The name in the list, not the hot folder column of the queue.
        h.get_by(|n| {
            n.label().as_deref() == Some("flyer") && n.role() == egui::accesskit::Role::Button
        })
        .click();
        h.run_steps(3);
        h.get_by_label("Pause").click();
        settle(&mut h, |_| board.calls().iter().any(|c| c == "pause flyer"));
        settle(&mut h, |s| {
            s.toasts()
                .items()
                .iter()
                .any(|t| t.text == "Hot folder paused")
        });
    }

    #[test]
    fn the_queue_cancels_the_chosen_job_after_a_question() {
        let (board, _script, mut h) = opened();
        h.get_by_label("Progress");
        h.get_by_label("new.pdf").click();
        h.run_steps(3);
        h.get_by_label("Cancel").click();
        h.run_steps(3);
        h.get_by_label("Cancel the job in the hot folder “flyer”?");
        h.get_by_label("Cancel job").click();
        settle(&mut h, |_| {
            board.calls().iter().any(|c| c == "cancel flyer j2")
        });
    }

    #[test]
    fn delete_on_a_job_of_the_queue_asks_before_it_cancels() {
        let (board, _script, mut h) = opened();
        h.get_by_label("new.pdf").click();
        h.run_steps(3);
        h.key_press(egui::Key::Delete);
        h.run_steps(3);
        h.get_by_label("Keep it running").click();
        h.run_steps(3);
        assert!(
            h.query_by_label("Cancel job").is_none(),
            "the question is gone"
        );
        assert!(!board.calls().iter().any(|c| c.starts_with("cancel")));
    }

    #[test]
    fn a_job_that_comes_ahead_of_the_chosen_one_does_not_change_the_choice() {
        let (board, script, mut h) = opened();
        h.get_by_label("new.pdf").click();
        h.run_steps(3);
        let newer = line(
            3,
            "2026-12-29T11:00:00Z",
            "j3",
            JobState::Waiting,
            &["newer.pdf"],
        );
        board.rows.lock().unwrap().push(row("flyer", newer.clone()));
        script.send(spork_automation::control::Notification::JobChanged {
            hotfolder: "flyer".to_owned(),
            entry: Box::new(newer),
        });
        settle(&mut h, |s| {
            s.automation()
                .desk()
                .queue
                .as_ref()
                .is_some_and(|q| q.len() == 2)
        });
        h.run_steps(3);
        h.key_press(egui::Key::Delete);
        h.run_steps(3);
        h.get_by_label("Cancel job").click();
        settle(&mut h, |_| {
            board.calls().iter().any(|c| c.starts_with("cancel"))
        });
        assert!(
            board.calls().iter().any(|c| c == "cancel flyer j2"),
            "{:?}",
            board.calls()
        );
    }

    #[test]
    fn the_log_shows_the_details_of_a_failed_job_and_tries_it_again() {
        let (board, _script, mut h) = opened();
        h.get_by_label("Log").click();
        settle(&mut h, |s| s.automation().desk().log.loaded);
        h.get_by_label("Choose a job for its details.");
        h.get_by_label("broken.pdf");
        h.get_by_label(&crate::panels::hotfolders::common::local_time(
            "2026-12-29T09:00:00Z",
        ))
        .click();
        settle(&mut h, |s| s.automation().desk().detail.is_some());
        h.get_by_label("Try again").click();
        settle(&mut h, |_| {
            board.calls().iter().any(|c| c == "retry flyer j1")
        });
        h.get_by_label("Statistics").click();
        settle(&mut h, |s| s.automation().desk().stats.is_some());
        h.get_by_label("Most frequent errors");
    }

    #[test]
    fn a_done_job_whose_post_action_failed_is_marked_in_the_log() {
        let (board, _script, mut h) = opened();
        let mut moved = line(
            3,
            "2026-12-29T11:00:00Z",
            "j3",
            JobState::Done,
            &["moved.pdf"],
        );
        moved.actions = vec![spork_automation::journal::ActionResult {
            index: 0,
            ok: false,
            message: "move: target missing".to_owned(),
        }];
        board.rows.lock().unwrap().push(row("flyer", moved));
        h.get_by_label("Log").click();
        settle(&mut h, |s| s.automation().desk().log.loaded);
        h.get_by_label("moved.pdf");
        h.get_by_label("post action failed");
    }

    #[test]
    fn f5_reads_the_queue_again_while_a_row_has_the_keyboard_focus() {
        let (board, _script, mut h) = opened();
        h.get_by_label("new.pdf").click();
        h.run_steps(3);
        // The pointer leaves the window; the chosen row keeps the focus.
        h.event(egui::Event::PointerGone);
        h.run_steps(3);
        let before = board
            .calls()
            .iter()
            .filter(|c| c.starts_with("list_jobs"))
            .count();
        h.key_press(egui::Key::F5);
        settle(&mut h, |_| {
            board
                .calls()
                .iter()
                .filter(|c| c.starts_with("list_jobs"))
                .count()
                > before
        });
    }

    /// Clicks the button `label` of the hot folder list: the tool bar and the rule editor may
    /// have one of that name, left and right of it.
    fn click_in_list(h: &Harness<'static, Shell>, label: &str) {
        h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
            .find(|n| (40.0..1000.0).contains(&n.rect().min.x) && n.rect().min.y > 100.0)
            .unwrap()
            .click();
    }

    #[test]
    fn new_opens_a_new_hot_folder_in_the_rule_editor_and_saves_it() {
        let (board, _script, mut h) = opened();
        settle(&mut h, |s| s.automation().rules().is_some());
        click_in_list(&h, "New");
        settle(&mut h, |s| {
            s.automation().rules().is_some_and(|r| r.entries.len() == 2)
        });
        assert_eq!(
            h.state().automation().rules().unwrap().chosen_name(),
            Some("hotfolder")
        );
        h.get_by_label("Unsaved changes");
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Input folder")
            .focus();
        h.run_steps(2);
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Input folder")
            .type_text("/hot/new/in");
        h.run_steps(3);
        let rules = h.state().automation().rules().unwrap();
        assert_eq!(
            rules.entries[1].config.input_dir,
            PathBuf::from("/hot/new/in")
        );
        h.get_by_label("Save").click();
        settle(&mut h, |_| {
            board.calls().iter().any(|c| c.starts_with("save_config"))
        });
        settle(&mut h, |s| {
            s.automation().rules().is_some_and(|r| !r.dirty())
        });
        let saved = board.toml.lock().unwrap().clone();
        assert!(saved.contains("name = \"hotfolder\""), "{saved}");
        assert!(saved.contains("/hot/new/in"));
        assert!(toasts(&h).contains(&"Configuration saved.".to_owned()));
    }

    #[test]
    fn quitting_with_unsaved_rules_asks_first() {
        let (_board, _script, mut h) = opened();
        settle(&mut h, |s| s.automation().rules().is_some());
        click_in_list(&h, "New");
        settle(&mut h, |s| s.automation().rules().is_some_and(Rules::dirty));
        run(&mut h, "file.quit");
        h.get_by_label_contains("have changes that are not saved");
        // The queue has a button of that name as well; the question is drawn over it.
        h.query_all_by_role_and_label(egui::accesskit::Role::Button, "Cancel")
            .last()
            .expect("the question offers to cancel")
            .click();
        h.run_steps(3);
        assert!(!h.state().files.quit_confirmed, "the program stays");
        assert!(h.state().automation().rules().is_some_and(Rules::dirty));
        run(&mut h, "file.quit");
        h.get_by_label("Discard and quit").click();
        h.run_steps(3);
        assert!(h.state().files.quit_confirmed, "the program ends");
        assert!(
            h.state().automation().rules().is_some_and(|r| !r.dirty()),
            "the draft is given up"
        );
    }

    #[test]
    fn the_close_button_asks_about_unsaved_rules_without_an_open_job() {
        let (_board, _script, mut h) = opened();
        settle(&mut h, |s| s.automation().rules().is_some());
        click_in_list(&h, "New");
        settle(&mut h, |s| s.automation().rules().is_some_and(Rules::dirty));
        h.input_mut()
            .viewports
            .entry(ViewportId::ROOT)
            .or_default()
            .events
            .push(egui::ViewportEvent::Close);
        h.run_steps(3);
        h.get_by_label_contains("have changes that are not saved");
        assert!(!h.state().files.quit_confirmed, "the window stays");
    }

    /// Opens the hot folder "flyer" in the rule editor from the list.
    fn edit_flyer(h: &mut Harness<'static, Shell>) {
        settle(h, |s| s.automation().rules().is_some());
        h.get_by(|n| {
            n.label().as_deref() == Some("flyer") && n.role() == egui::accesskit::Role::Button
        })
        .click();
        h.run_steps(3);
        h.key_press(egui::Key::Enter);
        settle(h, |s| {
            s.automation().rules().is_some_and(|r| r.chosen == Some(0))
        });
    }

    #[test]
    fn a_post_action_is_added_with_its_form_and_saved() {
        let (board, _script, mut h) = opened();
        edit_flyer(&mut h);
        // The first "Add a step" belongs to the post actions, the second to the error actions.
        h.query_all_by_label("Add a step")
            .next()
            .expect("post actions can be added")
            .scroll_to_me();
        h.run_steps(4);
        h.query_all_by_label("Add a step")
            .next()
            .expect("post actions can be added")
            .click();
        h.run_steps(3);
        h.get_by_label("Copy").click();
        h.run_steps(3);
        let field = || h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Target folder");
        field().focus();
        h.run_steps(2);
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Target folder")
            .type_text("/archive");
        h.run_steps(3);
        let rules = h.state().automation().rules().unwrap();
        assert_eq!(
            rules.entries[0].config.post_actions,
            vec![spork_automation::config::Action::Copy {
                to: PathBuf::from("/archive"),
                subdir: None,
            }]
        );
        assert!(rules.entries[0].config.on_error.is_empty());
        h.get_by_label("Save").click();
        settle(&mut h, |_| {
            board.calls().iter().any(|c| c.starts_with("save_config"))
        });
        settle(&mut h, |s| {
            s.automation().rules().is_some_and(|r| !r.dirty())
        });
        let saved = board.toml.lock().unwrap().clone();
        assert!(
            saved.contains(r#"post_actions = [{ copy = { to = "/archive" } }]"#),
            "{saved}"
        );
    }

    #[test]
    fn variable_data_is_switched_on_with_a_pattern_and_its_preview() {
        let (_board, _script, mut h) = opened();
        edit_flyer(&mut h);
        let label = "Variable data from a data source next to the input";
        h.get_by_label(label).scroll_to_me();
        h.run_steps(4);
        h.get_by_label(label).click();
        h.run_steps(3);
        let data = h.state().automation().rules().unwrap().entries[0]
            .config
            .data
            .clone();
        assert_eq!(
            data,
            Some(spork_automation::config::DataRule {
                pattern: "{name}.csv".to_owned()
            })
        );
        h.get_by_label_contains("goes with the data source “flyer_A4_100.csv”");
        h.get_by_label(label).click();
        h.run_steps(3);
        assert_eq!(
            h.state().automation().rules().unwrap().entries[0]
                .config
                .data,
            None
        );
    }

    #[test]
    fn the_service_page_edits_the_service_values_and_saves_them() {
        let (board, _script, mut h) = opened();
        edit_flyer(&mut h);
        if let Some(rules) = h.state_mut().automation.link.rules_mut() {
            rules.service_page = true;
        }
        h.run_steps(3);
        h.get_by_label_contains("These values hold for all hot folders");
        assert!(
            h.query_by_role_and_label(egui::accesskit::Role::TextInput, "Input folder")
                .is_none(),
            "the page shows no hot folder"
        );
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Password file")
            .focus();
        h.run_steps(2);
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Password file")
            .type_text("/etc/spork/passwords.txt");
        h.run_steps(3);
        assert!(h.state().automation().rules().is_some_and(Rules::dirty));
        h.get_by_label("Save").click();
        settle(&mut h, |_| {
            board.calls().iter().any(|c| c.starts_with("save_config"))
        });
        settle(&mut h, |s| {
            s.automation().rules().is_some_and(|r| !r.dirty())
        });
        let saved = board.toml.lock().unwrap().clone();
        assert!(
            saved.contains("[service]\npassword_file = \"/etc/spork/passwords.txt\"\n"),
            "{saved}"
        );
        assert!(saved.contains("name = \"flyer\""), "{saved}");
    }

    #[test]
    fn the_cli_generator_builds_the_call_and_copies_it() {
        let (_board, _script, mut h) = opened();
        settle(&mut h, |s| s.automation().rules().is_some());
        let ctx = h.ctx.clone();
        h.state_mut().show_automation(&ctx, PanelId::CliGenerator);
        h.run_steps(5);
        // The text field of the call and its text both carry the value.
        let call = |h: &Harness<'static, Shell>| {
            h.query_all_by(|n| {
                n.value()
                    .is_some_and(|v| v.starts_with("spork impose --template"))
            })
            .next()
            .and_then(|n| n.value())
            .unwrap_or_default()
        };
        assert_eq!(
            call(&h),
            r#"spork impose --template "<template>" "<input.pdf>" -o "<output folder>""#
        );
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Template ID")
            .focus();
        h.run_steps(2);
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Template ID")
            .type_text("template.flat-nup");
        h.run_steps(3);
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Output folder")
            .focus();
        h.run_steps(2);
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Output folder")
            .type_text("/out");
        h.run_steps(3);
        h.get_by_label("Output as JSON (--json)").scroll_to_me();
        h.run_steps(4);
        h.get_by_label("Output as JSON (--json)").click();
        h.run_steps(3);
        let expected =
            r#"spork impose --template template.flat-nup "<input.pdf>" -o "/out" --json"#;
        assert_eq!(call(&h), expected);
        assert_eq!(h.state().automation.link.cli.output, "/out");
        h.query_all_by_role_and_label(egui::accesskit::Role::Button, "Copy")
            .last()
            .expect("the generator copies")
            .scroll_to_me();
        h.run_steps(4);
        h.query_all_by_role_and_label(egui::accesskit::Role::Button, "Copy")
            .last()
            .expect("the generator copies")
            .click();
        h.run_steps(3);
        assert!(toasts(&h).contains(&"CLI command copied to the clipboard".to_owned()));
    }

    #[test]
    fn a_field_shows_its_finding_after_the_check() {
        let (board, _script, mut h) = opened();
        settle(&mut h, |s| s.automation().rules().is_some());
        h.get_by(|n| {
            n.label().as_deref() == Some("flyer") && n.role() == egui::accesskit::Role::Button
        })
        .click();
        h.run_steps(3);
        // `Enter` on the chosen row opens it in the rule editor.
        h.key_press(egui::Key::Enter);
        settle(&mut h, |s| {
            s.automation().rules().is_some_and(|r| r.chosen == Some(0))
        });
        *board.findings.lock().unwrap() = vec![
            spork_automation::Finding::new("E_HF_CONFIG_DIR")
                .hotfolder("flyer")
                .field("error_dir")
                .arg("path", "/hot/flyer/error"),
        ];
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Error folder")
            .focus();
        h.run_steps(2);
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Error folder")
            .type_text("x");
        h.run_steps(2);
        thread::sleep(crate::automation::rules::CHECK_DELAY);
        settle(&mut h, |s| {
            s.automation()
                .rules()
                .is_some_and(|r| !r.findings().is_empty())
        });
        h.get_by_label_contains("⚠");
    }

    #[test]
    fn opening_a_hot_folder_keeps_numbers_outside_the_field_ranges() {
        // Valid in the file, but below the steps the fields offer.
        let config = CONFIG.replace(
            "error_dir = \"/hot/flyer/error\"\n",
            "error_dir = \"/hot/flyer/error\"\ntimeout_minutes = 0.05\n",
        );
        assert!(config.contains("timeout_minutes = 0.05"));
        let (_board, _script, mut h) = opened_with(&config);
        settle(&mut h, |s| s.automation().rules().is_some());
        h.get_by(|n| {
            n.label().as_deref() == Some("flyer") && n.role() == egui::accesskit::Role::Button
        })
        .click();
        h.run_steps(3);
        h.key_press(egui::Key::Enter);
        settle(&mut h, |s| {
            s.automation().rules().is_some_and(|r| r.chosen == Some(0))
        });
        h.run_steps(4);
        let rules = h.state().automation().rules().expect("draft");
        assert!(!rules.dirty(), "showing the hot folder changes nothing");
        assert!((rules.entries[0].config.timeout_minutes - 0.05).abs() < 1e-9);
    }

    #[test]
    fn delete_asks_and_removes_the_hot_folder_from_the_file() {
        let (board, _script, mut h) = opened();
        settle(&mut h, |s| s.automation().rules().is_some());
        h.get_by(|n| {
            n.label().as_deref() == Some("flyer") && n.role() == egui::accesskit::Role::Button
        })
        .click();
        h.run_steps(3);
        click_in_list(&h, "Delete");
        h.run_steps(3);
        h.get_by_label("Delete hot folder “flyer” from the configuration?");
        h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Delete")
            .last()
            .unwrap()
            .click();
        settle(&mut h, |_| {
            board.calls().iter().any(|c| c.starts_with("save_config"))
        });
        settle(&mut h, |s| {
            s.automation().rules().is_some_and(|r| r.entries.is_empty())
        });
        assert!(!board.toml.lock().unwrap().contains("flyer"));
        assert!(toasts(&h).contains(&"Hot folder “flyer” deleted.".to_owned()));
    }
}
