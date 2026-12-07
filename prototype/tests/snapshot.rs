// SPDX-License-Identifier: GPL-3.0-or-later

//! Image snapshots of the four workspaces in both themes (1440 × 900).
//!
//! Policy via `SPORK_SNAPSHOTS`: unset or `lenient` writes the new image and a diff next to the
//! baseline, prints `WARNING: snapshot differs` and passes; without a renderer it prints
//! `SKIPPED: <reason>` and passes. `require` fails on a difference or a missing renderer.

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};

use egui_kittest::{SnapshotError, SnapshotOptions, try_image_snapshot_options};
use spork_prototype::model::Workspace;
use spork_prototype::tokens::Theme;

use common::harness;

fn require() -> bool {
    std::env::var("SPORK_SNAPSHOTS").is_ok_and(|v| v == "require")
}

fn snapshot(name: &str, ws: Workspace, theme: Theme) {
    let mut harness = harness(1440.0, 900.0, ws, theme);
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
fn output_dark() {
    snapshot("output-dark-1440x900", Workspace::Output, Theme::Dark);
}

#[test]
fn output_light() {
    snapshot("output-light-1440x900", Workspace::Output, Theme::Light);
}
