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

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::time::Instant;

use egui::Vec2;
use egui_kittest::{Harness, SnapshotError, SnapshotOptions, try_image_snapshot_options};
use serde_json::{Value, json};
use spork_app::commands::invocation::Invocation;
use spork_app::commands::keymap::Os;
use spork_app::design;
use spork_app::session::Connection;
use spork_app::shell::chrome::Shell;
use spork_app::texts::Texts;
use spork_i18n::Lang;
use spork_session::{
    DocId, DocumentInfo, Exchange, MockSession, Recording, Request, Response, Settings, Slice,
    SliceData, Theme,
};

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

fn require() -> bool {
    std::env::var("SPORK_SNAPSHOTS").is_ok_and(|v| v == "require")
}

/// The recording `name` with the list of documents and the (empty) list of tasks the shell asks
/// for at the start; the recordings begin after a job was opened. The canvas asks for the layout
/// of the sheet it draws, which the recordings do not hold; it is taken from the job slice.
fn recording(name: &str, docs: &[Value]) -> Recording {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures/mock-session")
        .join(format!("{name}.json"));
    let text = std::fs::read_to_string(path).expect("a recording");
    let mut rec: Recording = serde_json::from_str(&text).expect("a recording");
    rec.exchanges
        .retain(|e| !matches!(e.request, Request::ListDocuments | Request::ListTasks));
    add_layout_slice(&mut rec);
    let documents: Vec<DocumentInfo> = docs
        .iter()
        .map(|d| serde_json::from_value(d.clone()).expect("a document"))
        .collect();
    rec.exchanges.push(Exchange {
        request: Request::ListDocuments,
        result: Ok(Response::Documents { documents }),
        events: Vec::new(),
    });
    rec.exchanges.push(Exchange {
        request: Request::ListTasks,
        result: Ok(Response::Tasks { items: Vec::new() }),
        events: Vec::new(),
    });
    rec
}

/// The first layout of the job slice of document 1, answered as the `layout` slice.
fn add_layout_slice(rec: &mut Recording) {
    let job = Request::GetSlice {
        doc: DocId(1),
        slice: Slice::Job,
    };
    let Some((revision, layout)) = rec.exchanges.iter().find_map(|e| match &e.result {
        Ok(Response::Slice {
            revision,
            data: SliceData::Job { job: data },
        }) if e.request == job => Some((*revision, data.layouts.iter().next()?.clone())),
        _ => None,
    }) else {
        return;
    };
    rec.exchanges.push(Exchange {
        request: Request::GetSlice {
            doc: DocId(1),
            slice: Slice::Layout { id: layout.id },
        },
        result: Ok(Response::Slice {
            revision,
            data: SliceData::Layout {
                layout: Box::new(layout),
            },
        }),
        events: Vec::new(),
    });
}

fn booklet_document() -> Value {
    json!({
        "doc": 1,
        "job_id": "00000000-0000-0000-0000-000050000009",
        "name": "Job",
        "path": "/jobs/booklet.spork",
        "dirty": false,
        "read_only": false,
        "revision": 1,
    })
}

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

/// A shell without a document, or with the booklet, in this look.
fn shell(with_booklet: bool, look: Look) -> Shell {
    let rec = if with_booklet {
        recording("booklet-saddle-16", &[booklet_document()])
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

/// The mean of the colour channels over all pixels of `rgba` (four bytes each), 0 to 255.
fn mean_brightness(rgba: &[u8]) -> f64 {
    let (pixels, _) = rgba.as_chunks::<4>();
    let sum: u64 = pixels
        .iter()
        .map(|p| u64::from(p[0]) + u64::from(p[1]) + u64::from(p[2]))
        .sum();
    sum as f64 / (rgba.len() / 4 * 3) as f64
}

/// Renders the shell and compares it with the baseline. Returns the reason when there is no
/// renderer.
fn check(h: &mut Harness<'static, Shell>, name: &str, light: bool) -> Result<(), String> {
    // Creating the wgpu renderer panics when there is no adapter.
    let image = match catch_unwind(AssertUnwindSafe(|| h.render())) {
        Ok(Ok(image)) => image,
        Ok(Err(reason)) => return Err(reason),
        Err(_) => return Err("no wgpu adapter available".to_owned()),
    };
    // The image has the look that its name says (a light image once came out dark).
    assert_eq!(mean_brightness(image.as_raw()) > 127.0, light, "{name}");
    let name = format!("shell-{name}");
    let options = SnapshotOptions::new().threshold(0.6).max_failed_pixels(600);
    match try_image_snapshot_options(&image, &name, &options) {
        Ok(()) => {}
        Err(SnapshotError::Diff {
            name,
            diff,
            diff_path,
            ..
        }) if !require() => {
            println!(
                "WARNING: snapshot differs: {name}, {diff} pixels, differences in {}",
                diff_path.display()
            );
        }
        Err(SnapshotError::OpenSnapshot { path, .. }) if !require() => {
            // No baseline yet: write it.
            image.save(&path).expect("write the baseline");
            println!(
                "WARNING: snapshot differs: baseline {} was missing and has been written",
                path.display()
            );
        }
        Err(error) => panic!("{error}"),
    }
    Ok(())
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
