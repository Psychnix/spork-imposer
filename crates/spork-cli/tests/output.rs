// SPDX-License-Identifier: GPL-3.0-or-later

//! Output as the app runs it (plan 6.4, ADR-0014): the session hands a compose request to the
//! PDF worker and reads progress and result. Also: sources stay replaceable while workers
//! run (plan 6.1, "Dateien nie sperren"); this matters on Windows.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use spork_geom::{Insets, Point, Quadrant, Rect, Side, Transform};
use spork_ipc::Worker;
use spork_ipc::pdf::{PROTOCOL, Request, Response};
use spork_model::compose::{ComposeFile, ComposePage, ComposeRequest, ComposeSource, FileContent};
use spork_model::imposed::{Path as ClipPath, Placement, SourcePage, Surface};
use spork_model::job::{RenderContext, SourceKind};
use spork_model::layout::{SlotKey, WorkStyle};
use spork_model::output::{FileConflict, OutputSettings};
use spork_model::{ImposedSheet, LayoutId, SheetKey, SourceId};
use spork_render::RenderWorker;
use spork_session::{OutputError, compose_in_worker, compose_stream_in_worker};

fn pdf_worker() -> Worker {
    let mut command = Command::new(env!("CARGO_BIN_EXE_spork"));
    command.args(["__worker", "pdf"]);
    Worker::spawn(command, PROTOCOL).expect("spawn pdf worker")
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn id() -> SourceId {
    SourceId(uuid::Uuid::from_u128(1))
}

/// Page 1 of the spike source centred on an A4 landscape sheet.
fn sheet() -> ImposedSheet {
    let (_, trim) = spork_qpdf::spike::source_boxes();
    let paper = Rect::new(0.0, 0.0, 842.0, 595.0);
    let on_sheet = Rect::new(100.0, 100.0, 100.0 + trim.width(), 100.0 + trim.height());
    let placement = Placement {
        slot: SlotKey {
            side: Side::Front,
            index: 0,
        },
        logical_page: None,
        source: Some(SourcePage {
            source: id(),
            page_index: 0,
        }),
        folio: None,
        trim_rect: on_sheet,
        clip: ClipPath::rect(on_sheet.outset(Insets::uniform(8.5))),
        ctm: Transform::translate(on_sheet.x0 - trim.llx, on_sheet.y0 - trim.lly),
        generated_bleed: None,
        creep_shift: Point::default(),
        is_override: false,
        head: Quadrant::R0,
        spine: None,
    };
    ImposedSheet {
        id: SheetKey {
            layout: LayoutId(uuid::Uuid::from_u128(2)),
            index: 0,
        },
        part: None,
        index_in_part: 0,
        copies: 1,
        work_style: WorkStyle::Simplex,
        paper_rect: paper,
        plate_rect: None,
        printable_rect: paper,
        form_rect: None,
        front: Surface {
            placements: vec![placement],
            ..Surface::default()
        },
        back: None,
        yield_per_sheet: 1,
        run_length: 1,
    }
}

/// A request for `pages` copies of the sheet in `out`.
fn request(source: &Path, out: &Path, pages: usize) -> ComposeRequest {
    ComposeRequest {
        title: "Ausgabe".into(),
        producer: "test".into(),
        context: RenderContext::default(),
        settings: OutputSettings::default(),
        sources: vec![ComposeSource {
            id: id(),
            path: source.display().to_string(),
            kind: SourceKind::Pdf,
            fallback_dpi: None,
            analysis: spork_pdf::analyze::analyze(source, None, &mut |_, _| true)
                .expect("analysis"),
        }],
        sheets: vec![sheet()],
        files: vec![ComposeFile {
            path: out.display().to_string(),
            pages: vec![
                ComposePage {
                    sheet: 0,
                    side: Side::Front,
                    turn: Quadrant::R0,
                    registration: None,
                    label: None,
                };
                pages
            ],
            content: FileContent::All,
            header: None,
        }],
        output_intent: None,
        cut_layer: false,
    }
}

fn files_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(dir)
        .expect("dir")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn the_worker_writes_the_output_and_reports_progress() {
    let dir = temp_dir("output-worker");
    let source = dir.join("source.pdf");
    spork_qpdf::spike::write_bleed_source(&source).expect("source");
    let out = dir.join("out.pdf");
    let mut req = request(&source, &out, 2);
    let mut worker = pdf_worker();

    let mut steps = Vec::new();
    let result = compose_in_worker(&mut worker, &req, &BTreeMap::new(), &mut |done, total| {
        steps.push((done, total));
        true
    })
    .expect("compose");
    assert_eq!(result.files, [out.display().to_string()]);
    assert_eq!(steps.last(), Some(&(3, 3)), "{steps:?}");
    assert!(spork_qpdf::check_file(&out).expect("check").is_clean());

    // Asked first: nothing is written, the worker goes on.
    req.settings.on_conflict = FileConflict::Ask;
    let before = fs::read(&out).expect("read");
    let err = compose_in_worker(&mut worker, &req, &BTreeMap::new(), &mut |_, _| true)
        .expect_err("files exist");
    assert!(matches!(&err, OutputError::FilesExist(f) if f == &[out.display().to_string()]));
    assert_eq!(fs::read(&out).expect("read"), before);

    // An encrypted source needs its password.
    let locked = dir.join("locked.pdf");
    spork_qpdf::write_encrypted_copy(&source, &locked, "user", "owner").expect("encrypt");
    let mut req = request(&source, &dir.join("locked-out.pdf"), 1);
    req.sources[0].path = locked.display().to_string();
    let err = compose_in_worker(&mut worker, &req, &BTreeMap::new(), &mut |_, _| true)
        .expect_err("password");
    assert!(matches!(&err, OutputError::PasswordRequired(s) if *s == id().to_string()));
    let passwords = BTreeMap::from([(id(), "user".to_owned())]);
    compose_in_worker(&mut worker, &req, &passwords, &mut |_, _| true).expect("with password");
    assert!(worker.shutdown().expect("shutdown").success());
}

#[test]
fn cancelling_in_the_worker_leaves_no_file() {
    let dir = temp_dir("output-worker-cancel");
    let source = dir.join("source.pdf");
    spork_qpdf::spike::write_bleed_source(&source).expect("source");
    let out = dir.join("out.pdf");
    let req = request(&source, &out, 5000);
    let mut worker = pdf_worker();
    let err = compose_in_worker(&mut worker, &req, &BTreeMap::new(), &mut |done, _| done < 1)
        .expect_err("cancelled");
    assert!(matches!(err, OutputError::Cancelled), "{err:?}");
    // The worker ends once it has cleaned up.
    assert!(worker.shutdown().expect("shutdown").success());
    assert_eq!(files_in(&dir), ["source.pdf"]);
}

/// A cancel on the last progress step comes before any destination is replaced, however
/// slowly the parent answers: the worker waits for it.
#[test]
fn cancelling_on_the_last_step_keeps_the_old_file() {
    let dir = temp_dir("output-worker-cancel-last");
    let source = dir.join("source.pdf");
    spork_qpdf::spike::write_bleed_source(&source).expect("source");
    let out = dir.join("out.pdf");
    fs::write(&out, b"old output").expect("old output");
    let req = request(&source, &out, 2);
    assert_eq!(req.settings.on_conflict, FileConflict::Overwrite);
    let mut worker = pdf_worker();
    let mut last = None;
    let err = compose_in_worker(&mut worker, &req, &BTreeMap::new(), &mut |done, total| {
        if done == total {
            std::thread::sleep(std::time::Duration::from_millis(300));
            last = Some(done);
            return false;
        }
        true
    })
    .expect_err("cancelled");
    assert!(matches!(err, OutputError::Cancelled), "{err:?}");
    assert_eq!(last, Some(3));
    assert!(worker.shutdown().expect("shutdown").success());
    assert_eq!(fs::read(&out).expect("read"), b"old output");
    assert_eq!(files_in(&dir), ["out.pdf", "source.pdf"]);
}

/// Two sheets in one file, the first one twice: pages 0, 1, 0.
fn streamed_request(source: &Path, out: &Path) -> ComposeRequest {
    let mut req = request(source, out, 3);
    let mut second = sheet();
    second.id.index = 1;
    for placement in &mut second.front.placements {
        placement.trim_rect = placement.trim_rect.translate(200.0, 0.0);
        placement.clip = ClipPath::rect(placement.trim_rect.outset(Insets::uniform(8.5)));
        placement.ctm = placement.ctm.then(Transform::translate(200.0, 0.0));
    }
    req.sheets.push(second);
    req.files[0].pages[1].sheet = 1;
    req
}

/// Gives every file of `request` the header computed from its sheets.
fn with_headers(request: &mut ComposeRequest) {
    let headers = spork_pdf::compose::file_headers(request).expect("headers");
    for (file, header) in request.files.iter_mut().zip(headers) {
        file.header = Some(header);
    }
}

/// The sheets of `request`, handed over one at a time; notes each index asked for.
fn hand_over<'a>(
    request: &'a ComposeRequest,
    asked: &'a mut Vec<u32>,
) -> impl FnMut(u32) -> Option<ImposedSheet> + 'a {
    move |index| {
        asked.push(index);
        request.sheets.get(index as usize).cloned()
    }
}

#[test]
fn the_worker_asks_for_each_sheet_and_writes_the_same_bytes() {
    let dir = temp_dir("output-worker-stream");
    let source = dir.join("source.pdf");
    spork_qpdf::spike::write_bleed_source(&source).expect("source");
    let out = dir.join("out.pdf");
    let mut req = streamed_request(&source, &out);
    let mut worker = pdf_worker();
    compose_in_worker(&mut worker, &req, &BTreeMap::new(), &mut |_, _| true).expect("whole");
    let whole = fs::read(&out).expect("whole output");
    fs::remove_file(&out).expect("remove");

    with_headers(&mut req);
    let mut asked = Vec::new();
    let mut steps = Vec::new();
    let result = compose_stream_in_worker(
        &mut worker,
        &req,
        &BTreeMap::new(),
        &mut hand_over(&req, &mut asked),
        &mut |done, total| {
            steps.push((done, total));
            true
        },
    )
    .expect("streamed");
    assert_eq!(result.files, [out.display().to_string()]);
    // Only the last sheet is kept: sheet 0 is asked for again.
    assert_eq!(asked, [0, 1, 0]);
    assert_eq!(steps.last(), Some(&(4, 4)), "{steps:?}");
    assert_eq!(fs::read(&out).expect("streamed output"), whole);
    assert!(spork_qpdf::check_file(&out).expect("check").is_clean());
    assert!(worker.shutdown().expect("shutdown").success());
}

#[test]
fn a_streamed_output_stops_cleanly() {
    let dir = temp_dir("output-worker-stream-stop");
    let source = dir.join("source.pdf");
    spork_qpdf::spike::write_bleed_source(&source).expect("source");
    let out = dir.join("out.pdf");
    let mut req = streamed_request(&source, &out);
    let mut worker = pdf_worker();

    // Without headers the worker writes nothing and goes on.
    let err = compose_stream_in_worker(
        &mut worker,
        &req,
        &BTreeMap::new(),
        &mut |_| None,
        &mut |_, _| true,
    )
    .expect_err("no header");
    assert!(
        matches!(&err, OutputError::Failed(m) if m.contains("header")),
        "{err:?}"
    );

    with_headers(&mut req);
    // A sheet the caller does not have ends the output without a file; the worker goes on.
    let mut asked = Vec::new();
    let mut known = hand_over(&req, &mut asked);
    let err = compose_stream_in_worker(
        &mut worker,
        &req,
        &BTreeMap::new(),
        &mut |index| if index == 1 { None } else { known(index) },
        &mut |_, _| true,
    )
    .expect_err("missing sheet");
    assert!(matches!(err, OutputError::MissingSheet(1)), "{err:?}");
    assert_eq!(files_in(&dir), ["source.pdf"]);
    assert!(matches!(
        worker.request::<_, Response>(&Request::Ping),
        Ok(Response::Pong)
    ));

    // A cancel while the worker waits for sheets leaves no file either.
    let err = compose_stream_in_worker(
        &mut worker,
        &req,
        &BTreeMap::new(),
        &mut hand_over(&req, &mut Vec::new()),
        &mut |done, _| done < 1,
    )
    .expect_err("cancelled");
    assert!(matches!(err, OutputError::Cancelled), "{err:?}");
    assert!(worker.shutdown().expect("shutdown").success());
    assert_eq!(files_in(&dir), ["source.pdf"]);
}

/// The render worker next to `spork` with the fetched PDFium, or `None` to skip.
fn render_worker() -> Option<RenderWorker> {
    let exe = Path::new(env!("CARGO_BIN_EXE_spork")).with_file_name(format!(
        "spork-render-worker{}",
        std::env::consts::EXE_SUFFIX
    ));
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let library = spork_render::pdfium::dev_library(&root).filter(|l| l.is_file());
    match (exe.is_file(), library) {
        (true, Some(library)) => {
            Some(RenderWorker::spawn(&exe, Some(&library)).expect("spawn render worker"))
        }
        _ => {
            assert!(
                std::env::var_os("SPORK_REQUIRE_PDFIUM").is_none(),
                "render worker or PDFium missing (build the workspace, `cargo xtask fetch-pdfium`)"
            );
            eprintln!("SKIPPED: render worker or PDFium missing");
            None
        }
    }
}

/// A customer replaces a source while the job is open (plan 6.1): the PDF worker holds no
/// file after a request, the render worker keeps its documents open but lets them be
/// replaced and deleted. Windows refuses both while a file is open without
/// `FILE_SHARE_DELETE`.
#[test]
fn sources_stay_replaceable_while_workers_run() {
    let dir = temp_dir("output-replace");
    let source = dir.join("source.pdf");
    let other = dir.join("other.pdf");
    spork_qpdf::spike::write_bleed_source(&source).expect("source");
    let mut pdf = pdf_worker();
    let answer: Response = pdf
        .request(&Request::PageCount {
            path: source.display().to_string(),
        })
        .expect("page count");
    assert_eq!(answer, Response::PageCount { pages: 2 });
    let out = dir.join("out.pdf");
    compose_in_worker(
        &mut pdf,
        &request(&source, &out, 1),
        &BTreeMap::new(),
        &mut |_, _| true,
    )
    .expect("compose");

    // After analysis and output the source can be replaced and deleted.
    fs::copy(&out, &other).expect("copy");
    fs::rename(&other, &source).expect("replace after the PDF worker");
    let answer: Response = pdf
        .request(&Request::PageCount {
            path: source.display().to_string(),
        })
        .expect("page count");
    assert_eq!(answer, Response::PageCount { pages: 1 });
    fs::remove_file(&out).expect("delete the output");

    // The render worker keeps the document open between requests.
    if let Some(mut render) = render_worker() {
        let open = render.open(&source, None).expect("open");
        assert_eq!(open.pages, 1);
        spork_qpdf::spike::write_bleed_source(&other).expect("new version");
        fs::rename(&other, &source).expect("replace while the render worker has it open");
        let reopened = render.open(&source, None).expect("open the new version");
        assert_eq!(reopened.pages, 2);
        fs::remove_file(&source).expect("delete while the render worker has it open");
        render.close(open.doc).expect("close");
        render.close(reopened.doc).expect("close");
        assert!(render.shutdown().expect("shutdown").success());
    }
    assert!(pdf.shutdown().expect("shutdown").success());
}

/// The A5 pages of `book-1024` with 3 mm bleed, 16 to a sheet (4 × 2 a side), 64 sheets:
/// every page of the book once, front and back as 128 output pages.
fn book_request(book: &Path, out: &Path) -> ComposeRequest {
    const MM: f64 = 72.0 / 25.4;
    let (trim_w, trim_h, bleed) = (148.0 * MM, 210.0 * MM, 3.0 * MM);
    let paper = Rect::new(0.0, 0.0, 4.0 * trim_w + 40.0 * MM, 2.0 * trim_h + 30.0 * MM);
    let side = |side: Side, first: u32| Surface {
        placements: (0..8)
            .map(|i| {
                let (col, row) = (f64::from(i % 4), f64::from(i / 4));
                let x = 20.0 * MM + col * trim_w;
                let y = 15.0 * MM + row * trim_h;
                let trim = Rect::new(x, y, x + trim_w, y + trim_h);
                Placement {
                    slot: SlotKey { side, index: i },
                    logical_page: None,
                    source: Some(SourcePage {
                        source: id(),
                        page_index: first + i,
                    }),
                    folio: None,
                    trim_rect: trim,
                    clip: ClipPath::rect(trim.outset(Insets::uniform(bleed))),
                    ctm: Transform::translate(x - bleed, y - bleed),
                    generated_bleed: None,
                    creep_shift: Point::default(),
                    is_override: false,
                    head: Quadrant::R0,
                    spine: None,
                }
            })
            .collect(),
        ..Surface::default()
    };
    let sheets: Vec<ImposedSheet> = (0..64)
        .map(|n| ImposedSheet {
            id: SheetKey {
                layout: LayoutId(uuid::Uuid::from_u128(2)),
                index: n,
            },
            part: None,
            index_in_part: n,
            copies: 1,
            work_style: WorkStyle::Perfecting,
            paper_rect: paper,
            plate_rect: None,
            printable_rect: paper,
            form_rect: None,
            front: side(Side::Front, 16 * n),
            back: Some(side(Side::Back, 16 * n + 8)),
            yield_per_sheet: 1,
            run_length: 1,
        })
        .collect();
    let pages = (0..64)
        .flat_map(|n| {
            [Side::Front, Side::Back].map(|side| ComposePage {
                sheet: n,
                side,
                turn: Quadrant::R0,
                registration: None,
                label: None,
            })
        })
        .collect();
    ComposeRequest {
        title: "book-1024".into(),
        producer: "test".into(),
        context: RenderContext::default(),
        settings: OutputSettings::default(),
        sources: vec![ComposeSource {
            id: id(),
            path: book.display().to_string(),
            kind: SourceKind::Pdf,
            fallback_dpi: None,
            analysis: spork_pdf::analyze::analyze(book, None, &mut |_, _| true).expect("analysis"),
        }],
        sheets,
        files: vec![ComposeFile {
            path: out.display().to_string(),
            pages,
            content: FileContent::All,
            header: None,
        }],
        output_intent: None,
        cut_layer: false,
    }
}

/// Peak resident memory of a process in MiB (Linux), from `/proc/<pid>/status`.
fn peak_mib(pid: u32) -> Option<f64> {
    let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
    let kib: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kib / 1024.0)
}

/// Export budget (plan 9.4: 1,024 pages in under 60 s and 1.5 GB): `book-1024` imposed
/// 16-up through the PDF worker, as the app does it. Needs `cargo xtask gen-fixtures --only
/// book-1024`. Run with `cargo nextest run -p spork-cli --release --run-ignored only
/// -E 'test(measure_export)' --no-capture`; a debug build runs qpdf unoptimized.
#[test]
#[ignore = "measurement; needs fixtures/generated/book-1024.pdf"]
fn measure_export_book_1024() {
    let book = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/generated/book-1024.pdf");
    assert!(
        book.is_file(),
        "run `cargo xtask gen-fixtures --only book-1024` first"
    );
    let dir = temp_dir("output-measure");
    let out = dir.join("book-16up.pdf");
    let req = book_request(&book, &out);
    let mut worker = pdf_worker();
    let pid = worker.id();
    let start = std::time::Instant::now();
    let result =
        compose_in_worker(&mut worker, &req, &BTreeMap::new(), &mut |_, _| true).expect("compose");
    let elapsed = start.elapsed();
    let peak = peak_mib(pid);
    assert!(worker.shutdown().expect("shutdown").success());
    assert_eq!(result.files.len(), 1);
    let size = fs::metadata(&out).expect("output").len();
    println!("PDF worker, export of book-1024 (1,024 pages, 64 sheets 16-up, 128 output pages):");
    println!("  time:        {elapsed:.2?} (budget 60 s)");
    match peak {
        Some(mib) => println!("  peak memory: {mib:.0} MiB (budget 1,536 MiB)"),
        None => println!("  peak memory: not measured on this system"),
    }
    println!("  output:      {:.1} MB", size as f64 / 1e6);
    assert!(elapsed.as_secs() < 60, "over budget: {elapsed:?}");
    assert!(
        peak.is_none_or(|mib| mib < 1536.0),
        "over budget: {peak:?} MiB"
    );
}
