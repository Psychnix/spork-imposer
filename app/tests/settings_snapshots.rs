// SPDX-License-Identifier: GPL-3.0-or-later

//! Image snapshots of the settings page (`docs/specs/ui/shell.md` 14.10): every group in German,
//! and the page of the accent colours with coral (dark) and emerald green (light). The page is
//! drawn on its own, without the frame of the shell, so the images stay as they are when the
//! frame changes.
//!
//! Policy via `SPORK_SNAPSHOTS`: unset or `lenient` writes the new image and a diff next to the
//! baseline, prints `WARNING: snapshot differs` and passes; without a renderer it prints
//! `SKIPPED: <reason>` and passes. `require` fails on a difference or a missing renderer.

use std::panic::{AssertUnwindSafe, catch_unwind};

use egui::Vec2;
use egui_kittest::{Harness, SnapshotError, SnapshotOptions, try_image_snapshot_options};
use spork_app::canvas::Render;
use spork_app::commands::condition::{Facts, WindowFacts};
use spork_app::commands::keymap::{Keymap, Os, Preset};
use spork_app::design;
use spork_app::panels::frame::Thumbs;
use spork_app::panels::settings::{self, Group};
use spork_app::session::State;
use spork_app::shell::chrome::{CanvasStatus, Env};
use spork_app::texts::Texts;
use spork_app::workspaces::store::Listed;
use spork_i18n::Lang;
use spork_session::{Accent, Accents, Settings, Theme};

/// The size of the page, in points.
const SIZE: Vec2 = Vec2::new(900.0, 640.0);

fn require() -> bool {
    std::env::var("SPORK_SNAPSHOTS").is_ok_and(|v| v == "require")
}

/// The workspaces the page lists: standard ones (one of them hidden) and two of the user's own.
fn managed() -> Vec<Listed> {
    let one = |id: &str, title: &str, builtin: bool, hidden: bool| Listed {
        id: id.to_owned(),
        title: title.to_owned(),
        builtin,
        hidden,
    };
    vec![
        one("start", "Start", true, false),
        one("impose", "Ausschießen", true, false),
        one("marks", "Marken", true, true),
        one("check", "Prüfen", true, false),
        one("mine", "Mein Plattenlauf", false, false),
        one("proof", "Proof am Schirm", false, false),
    ]
}

struct Page {
    managed: Vec<Listed>,
    texts: Texts,
    state: State,
    keymap: Keymap,
    group: Group,
}

fn harness(settings: Settings, group: Group) -> Harness<'static, Page> {
    let light = settings.theme == Theme::Light;
    let mut state = State::default();
    state.settings = settings;
    let page = Page {
        managed: managed(),
        texts: Texts::new(Lang::De),
        state,
        keymap: Keymap::preset(Preset::Standard, Os::Linux),
        group,
    };
    let mut harness = Harness::builder()
        .with_size(SIZE)
        .with_theme(if light {
            egui::Theme::Light
        } else {
            egui::Theme::Dark
        })
        .with_context_setup(design::fonts::install)
        .build_ui_state(
            |ui, page: &mut Page| {
                design::sync(ui.ctx(), &page.state.settings);
                let t = design::current(ui.ctx());
                let facts = Facts::from_state(
                    &page.state,
                    None,
                    WindowFacts {
                        tx_open: false,
                        text_focus: false,
                        clipboard: false,
                        service: false,
                        sep_worker: false,
                    },
                );
                let canvas = CanvasStatus::default();
                let render = Render {
                    backend: None,
                    cache_dir: std::env::temp_dir().join("spork-imposer"),
                };
                let thumbs = Thumbs::default();
                let env = Env {
                    first_run: false,
                    resources: &spork_app::shell::resources::Resources::default(),
                    cache_dir: None,
                    cache_sizes: None,
                    support: &Default::default(),
                    texts: &page.texts,
                    t: &t,
                    state: &page.state,
                    facts: &facts,
                    keymap: &page.keymap,
                    active: None,
                    workspace: "start",
                    workspaces: &[],
                    managed: &page.managed,
                    confirmations: &Default::default(),
                    panels: &[],
                    focus_mode: false,
                    canvas: &canvas,
                    os: Os::Linux,
                    custom_title: false,
                    native_menu: false,
                    link: &spork_app::automation::Link::default(),
                    render: &render,
                    thumbs: &thumbs,
                    flags: spork_app::canvas::flags::Flags::none(),
                    last_step: None,
                    parameters: &[],
                    output_dir: None,
                    export_line: None,
                    recovery: None,
                    bars: &[],
                    pages: &[],
                    page: None,
                    page_fresh: false,
                    decisions: &[],
                };
                let mut out = Vec::new();
                settings::goto(ui.ctx(), page.group, "");
                settings::show(ui, &env, &mut out);
            },
            page,
        );
    harness.run_steps(4);
    harness
}

/// Renders the page and compares it with the baseline. Returns the reason when there is no
/// renderer.
fn check(name: &str, settings: Settings, group: Group) -> Result<(), String> {
    let mut harness = harness(settings, group);
    // Creating the wgpu renderer panics when there is no adapter.
    let image = match catch_unwind(AssertUnwindSafe(|| harness.render())) {
        Ok(Ok(image)) => image,
        Ok(Err(reason)) => return Err(reason),
        Err(_) => return Err("no wgpu adapter available".to_owned()),
    };
    let name = format!("settings-{name}");
    let options = SnapshotOptions::new().threshold(0.6).max_failed_pixels(400);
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

fn run(cases: Vec<(&'static str, Settings, Group)>) {
    for (name, settings, group) in cases {
        if let Err(reason) = check(name, settings, group) {
            assert!(!require(), "no renderer for the image snapshot: {reason}");
            println!("SKIPPED: {reason}");
            return;
        }
    }
}

fn dark() -> Settings {
    Settings {
        theme: Theme::Dark,
        ..Settings::default()
    }
}

#[test]
fn every_group_in_the_dark_look() {
    run(Group::ALL
        .into_iter()
        .map(|g| {
            let name: &'static str = match g {
                Group::General => "general-dark",
                Group::Appearance => "appearance-dark",
                Group::Shortcuts => "shortcuts-dark",
                Group::Checks => "checks-dark",
                Group::History => "history-dark",
                Group::Library => "library-dark",
                Group::Workspaces => "workspaces-dark",
                Group::Updates => "updates-dark",
                Group::Backup => "backup-dark",
            };
            (name, dark(), g)
        })
        .collect());
}

#[test]
fn coral_in_the_dark_and_emerald_green_in_the_light_look() {
    run(vec![
        (
            "appearance-coral-dark",
            Settings {
                theme: Theme::Dark,
                accent: Accents {
                    dark: Accent::Coral,
                    light: Accent::Emerald,
                },
                ..Settings::default()
            },
            Group::Appearance,
        ),
        (
            "appearance-emerald-light",
            Settings {
                theme: Theme::Light,
                accent: Accents {
                    dark: Accent::Coral,
                    light: Accent::Emerald,
                },
                ..Settings::default()
            },
            Group::Appearance,
        ),
    ]);
}
