// SPDX-License-Identifier: GPL-3.0-or-later

//! Image snapshots of the shell (`docs/specs/ui/shell.md` 14, test 1): the Start workspace
//! without a document and each of the seven standard workspaces with `booklet-saddle-16`, in the
//! dark and the light look, in German and English, 1440 × 900 points at 100 %. The impose
//! workspace is also drawn at 1024 × 640 at 200 %, the smallest window with the largest scale.
//!
//! The shell runs on recordings of the session (`fixtures/mock-session/`); nothing here talks to
//! an engine or a worker.
//!
//! Policy via `SPORK_SNAPSHOTS`: unset or `lenient` writes the new image and a diff next to the
//! baseline, prints `WARNING: snapshot differs` and passes; without a renderer it prints
//! `SKIPPED: <reason>` and passes. `require` fails on a difference or a missing renderer.

mod common;

use std::time::Instant;

use common::{booklet_document, recording, require};
use egui::Vec2;
use egui_kittest::Harness;
use serde_json::json;
use spork_app::commands::invocation::Invocation;
use spork_app::commands::keymap::Os;
use spork_app::design;
use spork_app::session::Connection;
use spork_app::shell::chrome::Shell;
use spork_app::texts::Texts;
use spork_i18n::Lang;
use spork_session::{MockSession, Settings, Theme};

/// The standard workspaces, in the order of their keys.
const WORKSPACES: [&str; 7] = [
    "start",
    "pages",
    "impose",
    "marks",
    "folding",
    "output",
    "automation",
];

#[derive(Clone, Copy)]
struct Look {
    light: bool,
    lang: Lang,
}

impl Look {
    fn name(self) -> String {
        format!(
            "{}-{}",
            if self.light { "light" } else { "dark" },
            match self.lang {
                Lang::De => "de",
                Lang::En => "en",
            }
        )
    }
}

/// The output preview of the workspace Ausgabe starts a task, which recordings leave out: here
/// it starts and is still running when the picture is taken.
fn refuse_previews(rec: &mut spork_session::Recording) {
    let layout = rec
        .exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(spork_session::Response::View { view }) => view.active_layout,
            _ => None,
        })
        .expect("the view of the booklet");
    for sheet in 0..2 {
        rec.exchanges.push(spork_session::Exchange {
            request: spork_session::Request::StartTask {
                task: Box::new(spork_session::TaskSpec::PreviewSheet {
                    doc: spork_session::DocId(1),
                    layout,
                    sheet,
                }),
            },
            result: Ok(spork_session::Response::TaskStarted {
                task: spork_session::TaskId(90 + u64::from(sheet)),
            }),
            events: Vec::new(),
        });
    }
}

/// A shell without a document, or with the booklet, in this look.
fn shell(with_booklet: bool, look: Look) -> Shell {
    let rec = if with_booklet {
        let mut rec = recording("booklet-saddle-16", &[booklet_document()]);
        refuse_previews(&mut rec);
        rec
    } else {
        recording("empty", &[])
    };
    let mut connection = Connection::new(Box::new(MockSession::new(rec)), Instant::now());
    connection.bootstrap();
    // The answer to `GetSettings` is still on its way and would replace the look chosen here.
    connection.pump(Instant::now());
    connection.state_mut().settings = Settings {
        theme: if look.light {
            Theme::Light
        } else {
            Theme::Dark
        },
        ..Settings::default()
    };
    Shell::new(connection, Texts::new(look.lang), None, Os::Linux)
}

/// `size` in points; `scale` is the factor of the display, so that 1024 × 640 pixels at 200 % are
/// 512 × 320 points.
fn harness(shell: Shell, look: Look, size: Vec2, scale: f32) -> Harness<'static, Shell> {
    let mut h = Harness::builder()
        .with_size(size)
        .with_pixels_per_point(scale)
        .with_theme(if look.light {
            egui::Theme::Light
        } else {
            egui::Theme::Dark
        })
        .with_context_setup(design::fonts::install)
        .build_ui_state(|ui, shell: &mut Shell| shell.ui(ui, &mut |_, _| {}), shell);
    h.run_steps(12);
    h
}

fn choose_workspace(h: &mut Harness<'static, Shell>, id: &str) {
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": id })),
    );
    h.run_steps(12);
    assert_eq!(h.state().workspace(), id);
}

/// Renders the shell and compares it with the baseline. Returns the reason when there is no
/// renderer.
fn check(h: &mut Harness<'static, Shell>, name: &str, light: bool) -> Result<(), String> {
    common::snapshot(h, &format!("shell-{name}"), light, false)
}

/// Every image of one look: Start without a document, the seven workspaces with the booklet, and
/// the impose workspace at 200 %.
fn all(look: Look) {
    let wide = Vec2::new(1440.0, 900.0);
    let mut cases: Vec<(String, Harness<'static, Shell>)> = Vec::new();
    cases.push((
        format!("start-empty-{}", look.name()),
        harness(shell(false, look), look, wide, 1.0),
    ));
    for id in WORKSPACES {
        let mut h = harness(shell(true, look), look, wide, 1.0);
        choose_workspace(&mut h, id);
        cases.push((format!("{id}-booklet-{}", look.name()), h));
    }
    let small = Vec2::new(512.0, 320.0);
    let mut h = harness(shell(true, look), look, small, 2.0);
    choose_workspace(&mut h, "impose");
    cases.push((format!("impose-booklet-200-{}", look.name()), h));
    for (name, mut h) in cases {
        if let Err(reason) = check(&mut h, &name, look.light) {
            assert!(!require(), "no renderer for the image snapshot: {reason}");
            println!("SKIPPED: {reason}");
            return;
        }
    }
}

#[test]
fn the_shell_in_the_dark_look_in_german() {
    all(Look {
        light: false,
        lang: Lang::De,
    });
}

#[test]
fn the_shell_in_the_dark_look_in_english() {
    all(Look {
        light: false,
        lang: Lang::En,
    });
}

#[test]
fn the_shell_in_the_light_look_in_german() {
    all(Look {
        light: true,
        lang: Lang::De,
    });
}

#[test]
fn the_shell_in_the_light_look_in_english() {
    all(Look {
        light: true,
        lang: Lang::En,
    });
}
