// SPDX-License-Identifier: GPL-3.0-or-later

//! Image snapshots of the component gallery (`docs/specs/ui/shell.md` 12.3 and 14.1): one image
//! per component in each of the three looks, German texts, on the recording `booklet-saddle-16`.
//!
//! Policy via `SPORK_SNAPSHOTS`: unset or `lenient` writes the new image and a diff next to the
//! baseline, prints `WARNING: snapshot differs` and passes; without a renderer it prints
//! `SKIPPED: <reason>` and passes. `require` fails on a difference or a missing renderer.

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use egui::Vec2;
use egui_kittest::{Harness, SnapshotError, SnapshotOptions, try_image_snapshot_options};
use spork_app::design::{self, Look};
use spork_app::gallery::{Component, Gallery};
use spork_i18n::Lang;

/// The recording the snapshots run on (an index of `RECORDINGS`: `booklet-saddle-16`).
const RECORDING: usize = 1;
/// The width of the gallery column, in points.
const WIDTH: f32 = 480.0;

fn require() -> bool {
    std::env::var("SPORK_SNAPSHOTS").is_ok_and(|v| v == "require")
}

fn harness(component: Component, look: Look) -> Harness<'static, Gallery> {
    let mut gallery = Gallery::new(Lang::De, RECORDING, look);
    gallery.component = component;
    let bottom = Rc::new(Cell::new(0.0_f32));
    let seen = Rc::clone(&bottom);
    let mut harness = Harness::builder()
        .with_size(Vec2::new(WIDTH, 2000.0))
        .with_theme(if look == Look::Light {
            egui::Theme::Light
        } else {
            egui::Theme::Dark
        })
        .with_context_setup(design::fonts::install)
        .build_ui_state(
            move |ui, gallery: &mut Gallery| {
                gallery.cases_ui(ui);
                seen.set(ui.min_rect().bottom());
            },
            gallery,
        );
    harness.run();
    // The width stays fixed (the fields fill it); only the height follows the content.
    harness.set_size(Vec2::new(WIDTH, bottom.get().ceil() + 8.0));
    harness.run();
    harness
}

/// Renders one component in one look and compares it with the baseline. Returns the reason when
/// there is no renderer.
fn check(component: Component, look: Look) -> Result<(), String> {
    let mut harness = harness(component, look);
    // Creating the wgpu renderer panics when there is no adapter.
    let image = match catch_unwind(AssertUnwindSafe(|| harness.render())) {
        Ok(Ok(image)) => image,
        Ok(Err(reason)) => return Err(reason),
        Err(_) => return Err("no wgpu adapter available".to_owned()),
    };
    let name = format!("gallery-{}-{}", component.slug(), look.slug());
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

fn all_components(look: Look) {
    for component in Component::ALL {
        if let Err(reason) = check(component, look) {
            assert!(!require(), "no renderer for the image snapshot: {reason}");
            println!("SKIPPED: {reason}");
            return;
        }
    }
}

#[test]
fn gallery_dark() {
    all_components(Look::Dark);
}

#[test]
fn gallery_light() {
    all_components(Look::Light);
}

#[test]
fn gallery_high_contrast() {
    all_components(Look::HighContrast);
}
