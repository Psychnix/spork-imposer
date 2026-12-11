// SPDX-License-Identifier: GPL-3.0-or-later

//! The tile service with the real render worker and PDFium (spec `ui/canvas` 3, acceptance
//! test 4). Needs `cargo xtask fetch-pdfium`, `cargo xtask gen-fixtures` and the built
//! `spork-render-worker`; without them the tests say so and pass, unless `SPORK_REQUIRE_PDFIUM`
//! is set (the CI sets it).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use spork_app::render::key::Sha;
use spork_app::render::level;
use spork_app::render::pool::{Backend, ProcessBackend};
use spork_app::render::service::{
    Drawing, Frame, Limits, PageInfo, Region, Status, TileService, Visible,
};
use spork_app::workers::Paths;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// Where `cargo build` puts `spork-render-worker`: the target folder of this build, which is
/// not necessarily next to the test program.
fn worker_exe() -> PathBuf {
    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    let file = format!("spork-render-worker{}", std::env::consts::EXE_SUFFIX);
    let targets = [
        std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from),
        Some(workspace_root().join("target")),
    ];
    targets
        .into_iter()
        .flatten()
        .map(|target| target.join(profile).join(&file))
        .find(|path| path.is_file())
        .unwrap_or_else(|| workspace_root().join("target").join(profile).join(file))
}

/// The programs and the fixture, or `None` when the test is to be skipped.
fn setup() -> Option<(Paths, PathBuf)> {
    let required = std::env::var_os("SPORK_REQUIRE_PDFIUM").is_some();
    let worker = worker_exe();
    let pdfium = spork_render::pdfium::dev_library(&workspace_root()).filter(|p| p.is_file());
    let source = workspace_root().join("fixtures/generated/a4-plain.pdf");
    let missing = [
        (!worker.is_file()).then(|| worker.display().to_string()),
        pdfium
            .is_none()
            .then(|| "PDFium (cargo xtask fetch-pdfium)".to_owned()),
        (!source.is_file()).then(|| source.display().to_string()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    if !missing.is_empty() {
        assert!(!required, "missing: {missing:?}");
        eprintln!("SKIPPED: missing {missing:?}");
        return None;
    }
    let paths = Paths {
        pdf_worker: PathBuf::new(),
        render_worker: worker,
        pdfium,
    };
    Some((paths, source))
}

fn page(path: &Path, index: u32) -> Arc<PageInfo> {
    Arc::new(PageInfo {
        source: Sha::new(&"c".repeat(64)).expect("sha"),
        path: path.to_owned(),
        password: None,
        index,
        size_pt: (595.28, 841.89),
    })
}

fn frame(page: &Arc<PageInfo>, zoom: f64, region: Region) -> Frame {
    Frame {
        visible: vec![Visible {
            page: page.clone(),
            needed_edge: level::needed_edge(841.89, 1.0, 96.0 / 72.0 * zoom, 1.0),
            region,
            distance: 0.0,
        }],
        ..Frame::default()
    }
}

fn settle(service: &mut TileService, frame: &Frame) -> Vec<Drawing> {
    let start = Instant::now();
    loop {
        let drawings = service.frame(frame);
        if !service.busy() {
            return drawings;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "hangs");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn service(paths: Paths, cache: &Path, workers: usize) -> TileService {
    TileService::new(
        &egui::Context::default(),
        &(Arc::new(ProcessBackend::new(paths)) as Arc<dyn Backend>),
        cache,
        Limits {
            ram_mb: 256,
            disk_mb: 64,
        },
        workers,
    )
}

#[test]
fn a_page_is_shown_at_the_level_the_zoom_needs_and_cached_on_the_disk() {
    let Some((paths, source)) = setup() else {
        return;
    };
    let cache = tempfile::tempdir().expect("cache");
    let a4 = page(&source, 0);

    // 25 %: the whole image of level 1 on top of level 0.
    let mut tiles = service(paths.clone(), cache.path(), 2);
    let small = settle(&mut tiles, &frame(&a4, 0.25, Region::WHOLE));
    assert_eq!(small[0].status, Status::Loading);
    assert_eq!(small[0].pieces.len(), 1);
    assert_eq!(small[0].pieces[0].level, 1);
    assert_eq!(small[0].pieces[0].region, Region::WHOLE);

    // 400 % of the top left corner: tiles of level 4.
    let corner = Region {
        x0: 0.0,
        y0: 0.0,
        x1: 0.2,
        y1: 0.1,
    };
    let big = settle(&mut tiles, &frame(&a4, 4.0, corner));
    assert!(big[0].pieces.len() > 1, "{:?}", big[0].pieces);
    assert!(big[0].pieces.iter().all(|p| p.level == 4));
    // The pieces cover the region without a gap: their regions together reach beyond it.
    let (x1, y1) = big[0].pieces.iter().fold((0.0_f64, 0.0_f64), |(x, y), p| {
        (x.max(p.region.x1), y.max(p.region.y1))
    });
    assert!(
        x1 >= corner.x1 - 1e-6 && y1 >= corner.y1 - 1e-6,
        "{x1} {y1}"
    );

    // What was rendered is on the disk, compressed: one file per image. The workers write after
    // they have answered, so wait for them.
    let images = tiles.textures();
    let start = Instant::now();
    while walk(&cache.path().join("tiles"))
        .iter()
        .filter(|f| f.ends_with(".zst"))
        .count()
        < images
    {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the disk cache is not written"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(tiles);
    let files: Vec<_> = walk(&cache.path().join("tiles"));
    assert!(files.iter().any(|f| f.ends_with("index.json")), "{files:?}");

    // A new run finds the images on the disk, with no worker started.
    let none = Paths {
        render_worker: PathBuf::from("/no/such/spork-render-worker"),
        ..paths
    };
    let mut again = service(none, cache.path(), 1);
    let from_disk = settle(&mut again, &frame(&a4, 0.25, Region::WHOLE));
    assert_eq!(from_disk[0].pieces[0].level, 1);
    assert_eq!(again.unavailable(), None);
}

fn walk(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(walk(&path));
        } else {
            out.push(path.display().to_string());
        }
    }
    out
}

#[test]
fn a_page_that_is_not_in_the_file_fails_and_the_others_still_work() {
    let Some((paths, source)) = setup() else {
        return;
    };
    let cache = tempfile::tempdir().expect("cache");
    let mut tiles = service(paths, cache.path(), 1);
    let (good, bad) = (page(&source, 0), page(&source, 99));
    let both = Frame {
        visible: vec![
            Visible {
                page: good,
                needed_edge: 400.0,
                region: Region::WHOLE,
                distance: 0.0,
            },
            Visible {
                page: bad,
                needed_edge: 400.0,
                region: Region::WHOLE,
                distance: 1.0,
            },
        ],
        ..Frame::default()
    };
    let drawings = settle(&mut tiles, &both);
    assert!(!drawings[0].pieces.is_empty());
    assert!(drawings[1].pieces.is_empty());
    assert!(
        matches!(drawings[1].status, Status::Failed(_)),
        "{:?}",
        drawings[1].status
    );
    assert_eq!(tiles.take_failures().len(), 1);
}

#[test]
fn without_a_render_worker_every_page_shows_the_unavailable_state() {
    let paths = Paths {
        pdf_worker: PathBuf::new(),
        render_worker: PathBuf::from("/no/such/spork-render-worker"),
        pdfium: None,
    };
    let cache = tempfile::tempdir().expect("cache");
    let mut tiles = service(paths, cache.path(), 1);
    let a4 = page(Path::new("whatever.pdf"), 0);
    let drawings = settle(&mut tiles, &frame(&a4, 1.0, Region::WHOLE));
    assert!(drawings[0].pieces.is_empty());
    assert!(matches!(drawings[0].status, Status::Unavailable(_)));
    assert!(tiles.unavailable().is_some());
}
