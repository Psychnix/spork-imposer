// SPDX-License-Identifier: GPL-3.0-or-later

//! M3 acceptance (plan 10, M3): the QR oracle passes for 2-up, 4-up and 8-up sheets with
//! every quarter turn and with the `/Rotate` and `/UserUnit` fixtures. Sheets are built here
//! the way the engine will build them (M4): trim to slot, turned, clipped to the bleed.
//!
//! Needs PDFium (`cargo xtask fetch-pdfium`) and the generated fixtures (`cargo xtask
//! gen-fixtures`); skipped without them unless `SPORK_REQUIRE_PDFIUM` or
//! `SPORK_REQUIRE_FIXTURES` is set.

mod diff;
mod oracle;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use Quadrant::{R0, R90, R180, R270};
use oracle::{Fixture, FixturePage, MM, Rendered, check_placement, fixture, place, turned_trim};
use spork_geom::{Point, Quadrant, Rect, Side, Size, Transform};
use spork_model::compose::{ComposeFile, ComposePage, ComposeRequest, ComposeSource};
use spork_model::imposed::{Placement, Surface};
use spork_model::job::{RenderContext, SourceKind};
use spork_model::layout::{SlotKey, WorkStyle};
use spork_model::output::OutputSettings;
use spork_model::{ImposedSheet, LayoutId, SheetKey, SourceId};
use spork_render::RenderWorker;

/// Render resolution: about 4 pixels per module of the fixtures' 22 mm codes.
const DPI: f64 = 200.0;
/// Resolution of the render diff baselines (`tests/snapshots/qr-*.png`).
const DIFF_DPI: f64 = 50.0;
/// Space between the trims: room for the bleed of both neighbours plus a little.
const GAP: f64 = 16.0 * MM;
/// Sheet margin around the slots.
const MARGIN: f64 = 12.0 * MM;

fn pdfium() -> Option<PathBuf> {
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

fn spawn() -> Option<RenderWorker> {
    let library = pdfium()?;
    let exe = Path::new(env!("CARGO_BIN_EXE_spork-render-worker"));
    Some(RenderWorker::spawn(exe, Some(&library)).expect("spawn render worker"))
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn source_id(n: u128) -> SourceId {
    SourceId(uuid::Uuid::from_u128(n))
}

/// One slot of a grid: page `index` of the fixture with id `source`, turned by `turn`.
#[derive(Clone, Copy)]
struct Cell<'a> {
    source: SourceId,
    fixture: &'a Fixture,
    index: u32,
    turn: Quadrant,
}

impl Cell<'_> {
    fn page(&self) -> &FixturePage {
        &self.fixture.pages[self.index as usize]
    }
}

/// One side: the cells in rows of `cols`, first row at the top. Column widths and row
/// heights fit the largest turned trim in them. Returns the surface and its size.
fn grid(side: Side, cells: &[Cell<'_>], cols: usize) -> (Surface, Size) {
    let rows = cells.len().div_ceil(cols);
    let size = |c: &Cell<'_>| turned_trim(c.page(), c.turn);
    let widths: Vec<f64> = (0..cols)
        .map(|col| {
            cells
                .iter()
                .skip(col)
                .step_by(cols)
                .map(|c| size(c).w)
                .fold(0.0, f64::max)
        })
        .collect();
    let heights: Vec<f64> = (0..rows)
        .map(|row| {
            cells[row * cols..cells.len().min((row + 1) * cols)]
                .iter()
                .map(|c| size(c).h)
                .fold(0.0, f64::max)
        })
        .collect();
    let width = 2.0 * MARGIN + widths.iter().sum::<f64>() + GAP * (cols - 1) as f64;
    let height = 2.0 * MARGIN + heights.iter().sum::<f64>() + GAP * (rows - 1) as f64;
    let placements = cells
        .iter()
        .enumerate()
        .map(|(i, cell)| {
            let (row, col) = (i / cols, i % cols);
            let x = MARGIN + widths[..col].iter().sum::<f64>() + GAP * col as f64;
            // Rows count from the top.
            let y = MARGIN + heights[row + 1..].iter().sum::<f64>() + GAP * (rows - 1 - row) as f64;
            place(
                cell.source,
                cell.index,
                cell.page(),
                SlotKey {
                    side,
                    index: u32::try_from(i).expect("slot"),
                },
                Point::new(x, y),
                cell.turn,
            )
        })
        .collect();
    (
        Surface {
            placements,
            ..Surface::default()
        },
        Size::new(width, height),
    )
}

/// A sheet from a front grid and an optional back grid of the same column count.
fn sheet(index: u32, front: &[Cell<'_>], back: &[Cell<'_>], cols: usize) -> ImposedSheet {
    let (front, front_size) = grid(Side::Front, front, cols);
    let back = (!back.is_empty()).then(|| grid(Side::Back, back, cols));
    let size = back.as_ref().map_or(front_size, |(_, s)| {
        Size::new(s.w.max(front_size.w), s.h.max(front_size.h))
    });
    let paper = Rect::from_size(size);
    ImposedSheet {
        id: SheetKey {
            layout: LayoutId(uuid::Uuid::from_u128(7)),
            index,
        },
        part: None,
        index_in_part: index,
        copies: 1,
        work_style: if back.is_some() {
            WorkStyle::Perfecting
        } else {
            WorkStyle::Simplex
        },
        paper_rect: paper,
        plate_rect: None,
        printable_rect: paper,
        front,
        back: back.map(|(surface, _)| surface),
        yield_per_sheet: 1,
        run_length: 1,
    }
}

/// Composes `sheets` from `fixtures` (source ids 1, 2, …) into one file, renders every page
/// and runs the oracle on every placement. Returns the problems found.
fn oracle(name: &str, fixtures: &[&Fixture], sheets: Vec<ImposedSheet>) -> Option<Vec<String>> {
    let mut worker = spawn()?;
    let dir = temp_dir(&format!("qr-oracle-{name}"));
    let out = dir.join("out.pdf");
    let sources = fixtures
        .iter()
        .zip(1..)
        .map(|(f, n)| ComposeSource {
            id: source_id(n),
            path: f.path.display().to_string(),
            kind: SourceKind::Pdf,
            fallback_dpi: None,
            analysis: spork_pdf::analyze::analyze(&f.path, None, &mut |_, _| true)
                .expect("analysis"),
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
                turn: R0,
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
        sources,
        sheets,
        files: vec![ComposeFile {
            path: out.display().to_string(),
            pages: pages.clone(),
        }],
        output_intent: None,
        cut_layer: false,
    };
    spork_pdf::compose::compose(&request, &BTreeMap::new(), &mut |_, _| true).expect("compose");
    let report = spork_qpdf::check_file(&out).expect("check");
    assert!(report.is_clean(), "{}", report.output);

    let by_id: BTreeMap<SourceId, &Fixture> = fixtures
        .iter()
        .zip(1..)
        .map(|(f, n)| (source_id(n), *f))
        .collect();
    let doc = worker.open(&out, None).expect("open");
    let mut problems = Vec::new();
    for (number, page) in pages.iter().enumerate() {
        let sheet = &request.sheets[page.sheet as usize];
        let surface = match page.side {
            Side::Front => &sheet.front,
            Side::Back => sheet.back.as_ref().expect("back"),
        };
        let rendered = render(&mut worker, doc.doc, number, sheet.paper_rect.size(), DPI);
        let small = render(
            &mut worker,
            doc.doc,
            number,
            sheet.paper_rect.size(),
            DIFF_DPI,
        );
        diff::compare(&format!("qr-{name}-{}", number + 1), &small.image);
        for placement in &surface.placements {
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

fn render(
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

fn assert_clean(problems: Option<Vec<String>>) {
    if let Some(problems) = problems {
        assert!(problems.is_empty(), "QR oracle:\n{}", problems.join("\n"));
    }
}

fn cells<'a>(source: SourceId, fixture: &'a Fixture, pages: &[(u32, Quadrant)]) -> Vec<Cell<'a>> {
    pages
        .iter()
        .map(|&(index, turn)| Cell {
            source,
            fixture,
            index,
            turn,
        })
        .collect()
}

/// 2-up head to head, front and back: A5 with 3 mm bleed.
#[test]
fn two_up_head_to_head_front_and_back() {
    let Some(a5) = fixture("a5-bleed3") else {
        return;
    };
    let s = source_id(1);
    let front = cells(s, &a5, &[(0, R0), (1, R180)]);
    let back = cells(s, &a5, &[(3, R180), (2, R0)]);
    assert_clean(oracle("2up", &[&a5], vec![sheet(0, &front, &back, 2)]));
}

/// 4-up with every quarter turn: A7 with 2 mm bleed.
#[test]
fn four_up_with_every_turn() {
    let Some(a7) = fixture("a7-bleed2") else {
        return;
    };
    let s = source_id(1);
    let front = cells(s, &a7, &[(0, R0), (1, R90), (2, R180), (3, R270)]);
    assert_clean(oracle("4up", &[&a7], vec![sheet(0, &front, &[], 2)]));
}

/// 8-up, top row turned for head-to-head: A6 whose crop box is its bleed box, inside a slug.
#[test]
fn eight_up_head_to_head_with_crop_box() {
    let Some(a6) = fixture("a6-bleed3-cropbox") else {
        return;
    };
    let s = source_id(1);
    let front = cells(
        s,
        &a6,
        &[
            (0, R180),
            (1, R180),
            (2, R180),
            (3, R180),
            (4, R0),
            (5, R0),
            (6, R0),
            (7, R0),
        ],
    );
    assert_clean(oracle("8up", &[&a6], vec![sheet(0, &front, &[], 4)]));
}

/// 8-up of two sources on two sheets: business cards in every turn next to A7 pages.
#[test]
fn eight_up_two_sources_two_sheets() {
    let (Some(card), Some(a7)) = (fixture("business-card"), fixture("a7-bleed2")) else {
        return;
    };
    let (c, a) = (source_id(1), source_id(2));
    let mut first = cells(c, &card, &[(0, R0), (1, R90), (0, R180), (1, R270)]);
    first.extend(cells(a, &a7, &[(0, R0), (1, R90), (2, R180), (3, R270)]));
    let mut second = cells(a, &a7, &[(3, R180), (2, R0), (1, R270), (0, R90)]);
    second.extend(cells(c, &card, &[(1, R0), (0, R0), (1, R180), (0, R180)]));
    assert_clean(oracle(
        "8up-two-sources",
        &[&card, &a7],
        vec![sheet(0, &first, &[], 4), sheet(1, &second, &[], 4)],
    ));
}

/// The `/Rotate` fixture: pages turned 0, 90, 180 and 270 degrees in the file, each placed
/// with another turn of its own.
#[test]
fn rotate_fixture_in_every_turn() {
    let Some(rotated) = fixture("rotate-0-90-180-270") else {
        return;
    };
    let s = source_id(1);
    let front = cells(s, &rotated, &[(0, R0), (1, R0), (2, R0), (3, R0)]);
    let back = cells(s, &rotated, &[(0, R90), (1, R180), (2, R270), (3, R90)]);
    assert_clean(oracle(
        "rotate",
        &[&rotated],
        vec![sheet(0, &front, &back, 2)],
    ));
}

/// The `/UserUnit 2` fixture: content in half-size units, A5 when printed.
#[test]
fn user_unit_fixture() {
    let Some(scaled) = fixture("userunit-2") else {
        return;
    };
    let s = source_id(1);
    let front = cells(s, &scaled, &[(0, R0), (1, R90)]);
    let back = cells(s, &scaled, &[(1, R270), (0, R180)]);
    assert_clean(oracle(
        "userunit",
        &[&scaled],
        vec![sheet(0, &front, &back, 2)],
    ));
}

/// The oracle itself notices mistakes: a page on another page's slot, a page turned other
/// than planned, a page moved away from its slot.
#[test]
fn the_oracle_notices_wrong_pages_and_turns() {
    let Some(a7) = fixture("a7-bleed2") else {
        return;
    };
    let Some(mut worker) = spawn() else { return };
    let s = source_id(1);
    let front = cells(s, &a7, &[(0, R0), (1, R90)]);
    let built = sheet(0, &front, &[], 2);
    let dir = temp_dir("qr-oracle-negative");
    let out = dir.join("out.pdf");
    let request = ComposeRequest {
        title: "Gegenprobe".into(),
        producer: "Spork Imposer test".into(),
        context: RenderContext::default(),
        settings: OutputSettings::default(),
        sources: vec![ComposeSource {
            id: s,
            path: a7.path.display().to_string(),
            kind: SourceKind::Pdf,
            fallback_dpi: None,
            analysis: spork_pdf::analyze::analyze(&a7.path, None, &mut |_, _| true)
                .expect("analysis"),
        }],
        sheets: vec![built.clone()],
        files: vec![ComposeFile {
            path: out.display().to_string(),
            pages: vec![ComposePage {
                sheet: 0,
                side: Side::Front,
                turn: R0,
                registration: None,
                label: None,
            }],
        }],
        output_intent: None,
        cut_layer: false,
    };
    spork_pdf::compose::compose(&request, &BTreeMap::new(), &mut |_, _| true).expect("compose");
    let doc = worker.open(&out, None).expect("open");
    let rendered = render(&mut worker, doc.doc, 0, built.paper_rect.size(), DPI);
    let placed = &built.front.placements;

    // As built: clean.
    assert!(check_placement(&rendered, &placed[0], &a7.pages[0]).is_empty());
    // Expecting page 3 where page 1 is.
    let wrong_page = check_placement(&rendered, &placed[0], &a7.pages[2]);
    assert!(
        wrong_page.iter().any(|p| p.contains("wrong page")),
        "{wrong_page:?}"
    );
    // Expecting the code of page 1 where it is, but spun by 90 degrees about its centre:
    // only the finder patterns tell.
    let centre = placed[0].ctm.apply(a7.pages[0].qr.center());
    let mut spun = placed[0].clone();
    spun.ctm = placed[0].ctm.then(
        Transform::translate(-centre.x, -centre.y)
            .then(Transform::quadrant(R90))
            .then(Transform::translate(centre.x, centre.y)),
    );
    let problems = check_placement(&rendered, &spun, &a7.pages[0]);
    assert!(
        problems.iter().any(|p| p.contains("finder pattern")),
        "{problems:?}"
    );
    assert!(
        !problems
            .iter()
            .any(|p| p.contains("no QR code") || p.contains("wrong page")),
        "{problems:?}"
    );
    // Expecting page 1 turned by 180 degrees in place of the upright one: the code is not
    // where that placement would put it.
    let trim = placed[0].trim_rect;
    let turned = place(
        s,
        0,
        &a7.pages[0],
        placed[0].slot,
        Point::new(trim.x0, trim.y0),
        R180,
    );
    assert!(!check_placement(&rendered, &turned, &a7.pages[0]).is_empty());
    // Expecting page 2 upright where it was placed turned by 90 degrees.
    let trim = placed[1].trim_rect;
    let upright = place(
        s,
        1,
        &a7.pages[1],
        placed[1].slot,
        Point::new(trim.x0, trim.y0),
        R0,
    );
    assert!(!check_placement(&rendered, &upright, &a7.pages[1]).is_empty());
    // Expecting page 1 10 mm further right: the trim edges do not match.
    let moved_trim = place(
        s,
        0,
        &a7.pages[0],
        placed[0].slot,
        Point::new(placed[0].trim_rect.x0 + 10.0 * MM, placed[0].trim_rect.y0),
        R0,
    );
    assert!(!check_placement(&rendered, &moved_trim, &a7.pages[0]).is_empty());
    worker.close(doc.doc).expect("close");
}
