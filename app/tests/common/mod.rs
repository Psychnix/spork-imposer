// SPDX-License-Identifier: GPL-3.0-or-later

//! What the image snapshot tests of the shell and of the canvas share: the recordings of the
//! session they run on and the policy for comparing an image with its baseline.
//!
//! Policy via `SPORK_SNAPSHOTS`: unset or `lenient` writes the new image and a diff next to the
//! baseline, prints `WARNING: snapshot differs` and passes; without a renderer it prints
//! `SKIPPED: <reason>` and passes. `require` fails on a difference or a missing renderer.

#![allow(dead_code, reason = "each test uses a part of this")]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use egui_kittest::{Harness, SnapshotError, SnapshotOptions, try_image_snapshot_options};
use serde_json::{Value, json};
use spork_model::AssetKind;
use spork_session::{
    DocId, DocumentInfo, Exchange, Recording, Request, Response, Slice, SliceData,
};

/// Whether a difference or a missing renderer fails the test.
pub fn require() -> bool {
    std::env::var("SPORK_SNAPSHOTS").is_ok_and(|v| v == "require")
}

/// The recording `name` with the list of documents and the (empty) list of tasks the shell asks
/// for at the start; the recordings begin after a job was opened. The canvas asks for the layout
/// of the sheet it draws, which the recordings do not hold; it is taken from the job slice.
pub fn recording(name: &str, docs: &[Value]) -> Recording {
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
    add_press_list(&mut rec);
    add_mark_assets(&mut rec);
    add_from_library(&mut rec, &Request::ListTemplates);
    rec
}

/// The answer to `request` from the recording `library`, when `rec` has none: the template
/// gallery the library panel shows in the start workspace (`panels-core.md` 12.1).
fn add_from_library(rec: &mut Recording, request: &Request) {
    if rec.exchanges.iter().any(|e| &e.request == request) {
        return;
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/mock-session/library.json");
    let text = std::fs::read_to_string(path).expect("the library recording");
    let library: Recording = serde_json::from_str(&text).expect("a recording");
    let exchange = library
        .exchanges
        .into_iter()
        .find(|e| &e.request == request)
        .expect("the library recording has the request");
    rec.exchanges.push(exchange);
}

/// The list of presses the library panel of the start workspace shows first, taken from the
/// recording `library` when `rec` has none.
fn add_press_list(rec: &mut Recording) {
    let presses = Request::ListAssets {
        kind: AssetKind::Press,
        query: None,
        layer: None,
    };
    if rec.exchanges.iter().any(|e| e.request == presses) {
        return;
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/mock-session/library.json");
    let text = std::fs::read_to_string(path).expect("the library recording");
    let library: Recording = serde_json::from_str(&text).expect("a recording");
    let exchange = library
        .exchanges
        .into_iter()
        .find(|e| e.request == presses)
        .expect("the library recording lists the presses");
    rec.exchanges.push(exchange);
}

/// The marks, mark sets and fold schemes of the built-in library as `get_asset` answers: what
/// the marks panel and the fold scheme editor ask for.
fn add_mark_assets(rec: &mut Recording) {
    let library = spork_library::Library::builtin();
    // The list of mark sets the head row of the marks panel offers, as the session gives it.
    // The fold schemes the catalog of the fold scheme editor lists, likewise.
    for kind in [AssetKind::MarkSet, AssetKind::FoldScheme] {
        let list = Request::ListAssets {
            kind,
            query: None,
            layer: None,
        };
        if rec.exchanges.iter().any(|e| e.request == list) {
            continue;
        }
        let mut session = spork_session::Session::new(
            std::sync::Arc::new(spork_library::Library::builtin()),
            spork_session::Identity::default(),
        );
        rec.exchanges.push(Exchange {
            result: Ok(session.handle(list.clone()).expect("the built-in assets")),
            request: list,
            events: Vec::new(),
        });
    }
    for kind in [
        AssetKind::MarkDef,
        AssetKind::MarkSet,
        AssetKind::FoldScheme,
    ] {
        for found in library.list(kind) {
            let id = match found.doc {
                spork_model::Asset::MarkDef(def) => def.id.clone(),
                spork_model::Asset::MarkSet(set) => set.id.clone(),
                spork_model::Asset::FoldScheme(scheme) => scheme.id.clone(),
                _ => continue,
            };
            rec.exchanges.push(Exchange {
                request: Request::GetAsset {
                    reference: spork_model::AssetRef { kind, id },
                },
                result: Ok(Response::Asset {
                    asset: Box::new(found.doc.clone()),
                    layer: spork_session::LibraryLayer::Builtin,
                }),
                events: Vec::new(),
            });
        }
    }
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

/// The one open document, as the session lists it.
pub fn booklet_document() -> Value {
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

/// The mean of the colour channels over the opaque pixels in the first `rows` rows of `rgba`,
/// `width` pixels wide (four bytes per pixel), 0 to 255. The top rows hold the menu or the
/// header line, which take the look of the app; a sheet of white paper in the middle does not
/// tip this the other way. Transparent pixels (the margin of the harness) do not count.
pub fn top_brightness(rgba: &[u8], width: usize, rows: usize) -> f64 {
    let top = &rgba[..(width * rows * 4).min(rgba.len())];
    let (pixels, _) = top.as_chunks::<4>();
    let (sum, count) = pixels
        .iter()
        .filter(|p| p[3] > 0)
        .fold((0u64, 0u64), |(sum, count), p| {
            (
                sum + u64::from(p[0]) + u64::from(p[1]) + u64::from(p[2]),
                count + 1,
            )
        });
    sum as f64 / (count.max(1) * 3) as f64
}

/// Renders `h` and compares the image with the baseline `name` by the policy at the top. With
/// `grey` the image is turned into shades of grey first, as it would be printed in black.
/// `light` says whether the image is light or dark: the look is checked as well (a light image
/// once came out dark). `Err` with the reason when there is no renderer.
pub fn snapshot<S>(
    h: &mut Harness<'static, S>,
    name: &str,
    light: bool,
    grey: bool,
) -> Result<(), String> {
    snapshot_of(h, name, light, grey, None)
}

/// The same as [`snapshot`] for the part `rect` of the window (in points), such as one panel of
/// the shell.
pub fn snapshot_part<S>(
    h: &mut Harness<'static, S>,
    name: &str,
    light: bool,
    rect: egui::Rect,
) -> Result<(), String> {
    snapshot_of(h, name, light, false, Some(rect))
}

fn snapshot_of<S>(
    h: &mut Harness<'static, S>,
    name: &str,
    light: bool,
    grey: bool,
    part: Option<egui::Rect>,
) -> Result<(), String> {
    // Creating the wgpu renderer panics when there is no adapter.
    let mut image = match catch_unwind(AssertUnwindSafe(|| h.render())) {
        Ok(Ok(image)) => image,
        Ok(Err(reason)) => return Err(reason),
        Err(_) => return Err("no wgpu adapter available".to_owned()),
    };
    if let Some(rect) = part {
        let scale = h.ctx.pixels_per_point();
        let (x, y) = ((rect.min.x * scale).round(), (rect.min.y * scale).round());
        let x = (x.max(0.0) as u32).min(image.width());
        let y = (y.max(0.0) as u32).min(image.height());
        let w = ((rect.width() * scale).round() as u32).min(image.width() - x);
        let h = ((rect.height() * scale).round() as u32).min(image.height() - y);
        image = image::imageops::crop_imm(&image, x, y, w, h).to_image();
    }
    let width = image.width() as usize;
    assert_eq!(
        top_brightness(image.as_raw(), width, 20) > 127.0,
        light,
        "{name}"
    );
    if grey {
        for p in image.pixels_mut() {
            let [r, g, b, a] = p.0;
            let luma = (0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b)).round();
            let luma = luma as u8;
            p.0 = [luma, luma, luma, a];
        }
    }
    let options = SnapshotOptions::new().threshold(0.6).max_failed_pixels(600);
    match try_image_snapshot_options(&image, name, &options) {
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
