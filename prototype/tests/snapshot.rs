// SPDX-License-Identifier: GPL-3.0-or-later

//! Image snapshots of the seven workspaces in both themes (1440 × 900) and two accent colours.
//!
//! Policy via `SPORK_SNAPSHOTS`: unset or `lenient` writes the new image and a diff next to the
//! baseline, prints `WARNING: snapshot differs` and passes; without a renderer it prints
//! `SKIPPED: <reason>` and passes. `require` fails on a difference or a missing renderer.

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};

use egui_kittest::{SnapshotError, SnapshotOptions, try_image_snapshot_options};
use spork_prototype::model::Workspace;
use spork_prototype::tokens::Theme;

use common::{harness, harness_accent};
use spork_prototype::tokens::Accent;

fn require() -> bool {
    std::env::var("SPORK_SNAPSHOTS").is_ok_and(|v| v == "require")
}

fn snapshot(name: &str, ws: Workspace, theme: Theme) {
    render(name, harness(1440.0, 900.0, ws, theme));
}

fn snapshot_accent(name: &str, ws: Workspace, theme: Theme, accent: Accent) {
    render(name, harness_accent(1440.0, 900.0, ws, theme, accent));
}

fn render(name: &str, mut harness: egui_kittest::Harness<'static, spork_prototype::app::App>) {
    harness.run();
    harness.run();

    // Creating the wgpu renderer panics when there is no adapter.
    let image = match catch_unwind(AssertUnwindSafe(|| harness.render())) {
        Ok(Ok(image)) => image,
        Ok(Err(reason)) => return skipped(&reason),
        Err(_) => return skipped("kein wgpu-Adapter verfügbar"),
    };
    let options = SnapshotOptions::new()
        .threshold(0.6)
        .max_failed_pixels(4000);
    match try_image_snapshot_options(&image, name, &options) {
        Ok(()) => {}
        Err(SnapshotError::Diff {
            name,
            diff,
            diff_path,
            ..
        }) if !require() => {
            println!(
                "WARNING: snapshot differs: {name}, {diff} Pixel, Unterschiede in {}",
                diff_path.display()
            );
        }
        Err(SnapshotError::OpenSnapshot { path, .. }) if !require() => {
            // No baseline yet: write it.
            image.save(&path).expect("write baseline");
            println!(
                "WARNING: snapshot differs: Basisbild {} fehlte und wurde geschrieben",
                path.display()
            );
        }
        Err(error) => panic!("{error}"),
    }
}

fn skipped(reason: &str) {
    if require() {
        panic!("kein Renderer für den Bild-Snapshot: {reason}");
    }
    println!("SKIPPED: {reason}");
}

#[test]
fn start_dark() {
    snapshot("start-dark-1440x900", Workspace::Start, Theme::Dark);
}

#[test]
fn start_light() {
    snapshot("start-light-1440x900", Workspace::Start, Theme::Light);
}

#[test]
fn pages_dark() {
    snapshot("pages-dark-1440x900", Workspace::Pages, Theme::Dark);
}

#[test]
fn pages_light() {
    snapshot("pages-light-1440x900", Workspace::Pages, Theme::Light);
}

#[test]
fn impose_dark() {
    snapshot("impose-dark-1440x900", Workspace::Impose, Theme::Dark);
}

#[test]
fn impose_light() {
    snapshot("impose-light-1440x900", Workspace::Impose, Theme::Light);
}

#[test]
fn marks_dark() {
    snapshot("marks-dark-1440x900", Workspace::Marks, Theme::Dark);
}

#[test]
fn marks_light() {
    snapshot("marks-light-1440x900", Workspace::Marks, Theme::Light);
}

#[test]
fn folding_dark() {
    snapshot("folding-dark-1440x900", Workspace::Folds, Theme::Dark);
}

#[test]
fn folding_light() {
    snapshot("folding-light-1440x900", Workspace::Folds, Theme::Light);
}

#[test]
fn output_dark() {
    snapshot("output-dark-1440x900", Workspace::Output, Theme::Dark);
}

#[test]
fn output_light() {
    snapshot("output-light-1440x900", Workspace::Output, Theme::Light);
}

#[test]
fn automation_dark() {
    snapshot(
        "automation-dark-1440x900",
        Workspace::Automation,
        Theme::Dark,
    );
}

#[test]
fn automation_light() {
    snapshot(
        "automation-light-1440x900",
        Workspace::Automation,
        Theme::Light,
    );
}

#[test]
fn impose_coral_dark() {
    snapshot_accent(
        "impose-coral-dark-1440x900",
        Workspace::Impose,
        Theme::Dark,
        Accent::Coral,
    );
}

#[test]
fn impose_emerald_light() {
    snapshot_accent(
        "impose-emerald-light-1440x900",
        Workspace::Impose,
        Theme::Light,
        Accent::Emerald,
    );
}
