// SPDX-License-Identifier: GPL-3.0-or-later

//! Runs the QR oracle on whole sheets: composes them into one PDF, checks it with qpdf, renders
//! every page with the render worker and checks every placement.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use spork_geom::{Quadrant, Side, Size};
use spork_model::analysis::SourceAnalysis;
use spork_model::compose::{ComposeFile, ComposePage, ComposeRequest, ComposeSource, FileContent};
use spork_model::imposed::Placement;
use spork_model::job::{RenderContext, SourceKind};
use spork_model::output::OutputSettings;
use spork_model::{ImposedSheet, SourceId};
use spork_render::{Image, RenderWorker};

use super::{Fixture, FixturePage, Rendered, check_placement};

/// Render resolution: about 4 pixels per module of the fixtures' 22 mm codes.
pub const DPI: f64 = 200.0;
/// Resolution of the render diff baselines (`tests/snapshots/qr-*.png`).
pub const DIFF_DPI: f64 = 50.0;

/// The PDFium library for the render worker, or `None` (the test is skipped) if it has not
/// been fetched. With `SPORK_REQUIRE_PDFIUM` set, a missing library fails.
pub fn pdfium() -> Option<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let library = spork_render::pdfium::dev_library(&root)?;
    if library.is_file() {
        return Some(library);
    }
    assert!(
        std::env::var_os("SPORK_REQUIRE_PDFIUM").is_none(),
        "PDFium missing at {}; run `cargo xtask fetch-pdfium`",
        library.display()
    );
    eprintln!("SKIPPED: PDFium missing at {}", library.display());
    None
}

/// A render worker with PDFium, or `None` without it.
pub fn spawn() -> Option<RenderWorker> {
    let library = pdfium()?;
    let exe = Path::new(env!("CARGO_BIN_EXE_spork-render-worker"));
    Some(RenderWorker::spawn(exe, Some(&library)).expect("spawn render worker"))
}

/// An empty directory for the output of one test.
pub fn temp_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

/// The id of the `n`-th source (from 1) of an oracle run.
pub fn source_id(n: u128) -> SourceId {
    SourceId(uuid::Uuid::from_u128(n))
}

/// The analysis of a fixture.
pub fn analyzed(fixture: &Fixture) -> SourceAnalysis {
    spork_pdf::analyze::analyze(&fixture.path, None, &mut |_, _| true).expect("analysis")
}

/// One source of an oracle run.
pub struct Source<'a> {
    /// The fixture.
    pub fixture: &'a Fixture,
    /// Its analysis.
    pub analysis: SourceAnalysis,
}

/// Compares a rendered page with its baseline.
pub type Snapshot<'a> = &'a dyn Fn(&str, &Image);

/// Pixels the render worker sends back at most for one page, with room for rounding.
const MAX_PIXELS: f64 = 14.0 * 1024.0 * 1024.0;

/// The resolution for a page of `size` points: `max_dpi`, or less where the image would be
/// larger than the render worker sends back.
pub fn dpi_for(size: Size, max_dpi: f64) -> f64 {
    let fits = 72.0 * (MAX_PIXELS / (size.w * size.h)).sqrt();
    max_dpi.min(fits.floor())
}

/// Composes `sheets` from `sources` (source ids 1, 2, …) into one file, renders every page
/// at up to `max_dpi` (see [`dpi_for`]) and runs the oracle on every placement. Returns the
/// problems found, or `None` without PDFium. With `snapshot`, every page is also rendered at
/// [`DIFF_DPI`] and compared under the name `qr-<name>-<page>`.
pub fn run(
    name: &str,
    sources: &[Source<'_>],
    sheets: Vec<ImposedSheet>,
    max_dpi: f64,
    snapshot: Option<Snapshot<'_>>,
) -> Option<Vec<String>> {
    let mut worker = spawn()?;
    let dir = temp_dir(&format!("qr-oracle-{name}"));
    let out = dir.join("out.pdf");
    let compose_sources = sources
        .iter()
        .zip(1..)
        .map(|(s, n)| ComposeSource {
            id: source_id(n),
            path: s.fixture.path.display().to_string(),
            kind: SourceKind::Pdf,
            fallback_dpi: None,
            analysis: s.analysis.clone(),
        })
        .collect();
    let pages = sheets
        .iter()
        .zip(0..)
        .flat_map(|(s, i)| {
            let sides: &[Side] = if s.back.is_some() {
                &[Side::Front, Side::Back]
            } else {
                &[Side::Front]
            };
            sides.iter().map(move |&side| ComposePage {
                sheet: i,
                side,
                turn: Quadrant::R0,
                registration: None,
                label: None,
            })
        })
        .collect::<Vec<_>>();
    let request = ComposeRequest {
        title: format!("QR-Orakel {name}"),
        producer: "Spork Imposer test".into(),
        context: RenderContext::default(),
        settings: OutputSettings::default(),
        sources: compose_sources,
        sheets,
        files: vec![ComposeFile {
            path: out.display().to_string(),
            pages: pages.clone(),
            content: FileContent::All,
            header: None,
        }],
        output_intent: None,
        cut_layer: false,
    };
    spork_pdf::compose::compose(&request, &BTreeMap::new(), &mut |_, _| true).expect("compose");
    let report = spork_qpdf::check_file(&out).expect("check");
    assert!(report.is_clean(), "{}", report.output);

    let by_id: BTreeMap<SourceId, &Fixture> = sources
        .iter()
        .zip(1..)
        .map(|(s, n)| (source_id(n), s.fixture))
        .collect();
    let doc = worker.open(&out, None).expect("open");
    let mut problems = Vec::new();
    for (number, page) in pages.iter().enumerate() {
        let sheet = &request.sheets[page.sheet as usize];
        let surface = match page.side {
            Side::Front => &sheet.front,
            Side::Back => sheet.back.as_ref().expect("back"),
        };
        let size = sheet.paper_rect.size();
        let rendered = render(&mut worker, doc.doc, number, size, dpi_for(size, max_dpi));
        if let Some(compare) = snapshot {
            let small = render(&mut worker, doc.doc, number, size, DIFF_DPI);
            compare(&format!("qr-{name}-{}", number + 1), &small.image);
        }
        for placement in surface.placements.iter().filter(|p| p.source.is_some()) {
            let page = fixture_page(&by_id, placement);
            problems.extend(
                check_placement(&rendered, placement, page)
                    .into_iter()
                    .map(|p| format!("output page {}: {p}", number + 1)),
            );
        }
    }
    worker.close(doc.doc).expect("close");
    Some(problems)
}

fn fixture_page<'a>(
    by_id: &BTreeMap<SourceId, &'a Fixture>,
    placement: &Placement,
) -> &'a FixturePage {
    let source = placement.source.expect("placed page");
    &by_id[&source.source].pages[source.page_index as usize]
}

/// Renders output page `page` (from 0) of `size` points at `dpi`.
pub fn render(
    worker: &mut RenderWorker,
    doc: spork_render::DocId,
    page: usize,
    size: Size,
    dpi: f64,
) -> Rendered {
    let scale = dpi / 72.0;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (w, h) = (
        (size.w * scale).round() as u32,
        (size.h * scale).round() as u32,
    );
    let image = worker
        .thumbnail(doc, u32::try_from(page).expect("page"), w, h)
        .expect("render");
    Rendered { image, size }
}

/// Fails with every problem the oracle found; passes when it was skipped.
pub fn assert_clean(problems: Option<Vec<String>>) {
    if let Some(problems) = problems {
        assert!(problems.is_empty(), "QR oracle:\n{}", problems.join("\n"));
    }
}
