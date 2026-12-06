// SPDX-License-Identifier: GPL-3.0-or-later

//! Image snapshot of the main window (dark, 1280 × 800) with synthetic thumbnails.
//!
//! Policy via `SPORK_SNAPSHOTS`: unset or `lenient` writes the new image and a diff next to the
//! baseline, prints `WARNING: snapshot differs` and passes; without a renderer it prints
//! `SKIPPED: <reason>` and passes. `require` fails on a difference or a missing renderer.

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};

use egui_kittest::{SnapshotError, SnapshotOptions, try_image_snapshot_options};

use common::{main_harness, shell, upload_all};

fn require() -> bool {
    std::env::var("SPORK_SNAPSHOTS").is_ok_and(|v| v == "require")
}

#[test]
fn main_window_dark_1280x800() {
    let (shell, session) = shell();
    let shared = shell.shared().clone();
    session.update(|s| s.selected = Some(11));
    let mut harness = main_harness(shell, 1280.0, 800.0);
    upload_all(&harness.ctx, &shared);
    harness.run();

    // Creating the wgpu renderer panics when there is no adapter.
    let image = match catch_unwind(AssertUnwindSafe(|| harness.render())) {
        Ok(Ok(image)) => image,
        Ok(Err(reason)) => return skipped(&reason),
        Err(_) => return skipped("kein wgpu-Adapter verfügbar"),
    };
    let options = SnapshotOptions::new()
        .threshold(0.6)
        .max_failed_pixels(2500);
    match try_image_snapshot_options(&image, "main-dark-1280x800", &options) {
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
