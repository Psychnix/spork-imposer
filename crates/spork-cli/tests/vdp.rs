// SPDX-License-Identifier: GPL-3.0-or-later

//! Variable data through the PDF worker (spec `vdp` 8, requirement 7): the job is planned
//! with the records of a CSV file, and the worker asks for each sheet while it writes, which
//! the caller places just then.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use spork_data::DataSet;
use spork_engine::output::{PressOutput, plan_output};
use spork_engine::{ImposePlan, Input, MonoMeasure, Records};
use spork_geom::{Length, Size};
use spork_ipc::Worker;
use spork_ipc::pdf::PROTOCOL;
use spork_model::analysis::SourceAnalysis;
use spork_model::common::{Axis, MarkId, Orientation};
use spork_model::compose::{ComposeFile, ComposeRequest, ComposeSource};
use spork_model::job::{
    LogicalPage, PageAdjust, PageKind, PartKind, ProductKind, SourceKind, SourceStatus,
};
use spork_model::layout::{BlankSlots, SheetSizeSpec, StackOrder, WorkStyle};
use spork_model::marks::{MarkDef, MarkDefRef, MarkInstance};
use spork_model::output::OutputSettings;
use spork_model::{
    DataFormat, DataSource, Generator, Job, JobId, Layout, LayoutId, LibrarySnapshots, PageId,
    PartId, Product, ProductId, ProductPart, RenderContext, Severity, SourceDoc, SourceId,
};
use spork_session::{compose_in_worker, compose_stream_in_worker};

fn id(n: u128) -> uuid::Uuid {
    uuid::Uuid::from_u128(n)
}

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

/// The two-page spike source (A5 with 3 mm bleed) and its analysis.
fn source(dir: &Path) -> (PathBuf, SourceAnalysis) {
    let path = dir.join("source.pdf");
    spork_qpdf::spike::write_bleed_source(&path).expect("source");
    let analysis = spork_pdf::analyze::analyze(&path, None, &mut |_, _| true).expect("analysis");
    (path, analysis)
}

/// A CSV file with `n` addresses.
fn addresses(dir: &Path, n: u64) -> PathBuf {
    let path = dir.join("adressen.csv");
    let mut file = std::io::BufWriter::new(fs::File::create(&path).expect("csv"));
    writeln!(file, "Name;Straße;Ort").expect("write");
    for i in 1..=n {
        writeln!(
            file,
            "Kundin {i};Weg {};{:05} Stadt",
            i % 97 + 1,
            i % 99_999
        )
        .expect("write");
    }
    file.flush().expect("flush");
    path
}

/// Pages 1 and 2 of the source as a duplex pair, cut and stacked one per sheet, with variable
/// data from `data` and an address in each piece.
fn job(source: &Path, analysis: &SourceAnalysis, data: &Path) -> Job {
    let source_id = SourceId(id(1));
    let mut job = Job::new(JobId(id(0)));
    job.sources.push_back(SourceDoc {
        id: source_id,
        kind: SourceKind::Pdf,
        path_abs: source.display().to_string(),
        path_rel: None,
        sha256: analysis.sha256.clone(),
        size: analysis.size,
        mtime: None,
        page_count: 2,
        fallback_dpi: None,
        password: None,
        color_info_cache_key: None,
        status: SourceStatus::Ok,
    });
    let part_id = PartId(id(3));
    let mut part = ProductPart::new(part_id, "Karte", PartKind::Body);
    for i in 0..2 {
        let page = PageId(id(1_000 + i));
        job.pages.push_back(LogicalPage {
            id: page,
            kind: PageKind::Content {
                source: source_id,
                page_index: u32::try_from(i).expect("page"),
            },
            label: None,
            adjust: PageAdjust::default(),
        });
        part.pages.push_back(page);
    }
    let mut product = Product::new(ProductId(id(2)), "Mailing", ProductKind::Flat);
    product.parts.push_back(part);
    job.products.push_back(product);

    let mut layout = Layout::new(
        LayoutId(id(100)),
        "Mailing",
        Generator::CutStack {
            rows: 1,
            cols: 1,
            slot_size: Size::new(Length::mm(148.0), Length::mm(210.0)),
            stack_order: StackOrder::RowMajor,
            max_stack: None,
            blank_slots: BlankSlots::AtEnd,
            duplex: true,
            copies: 1,
            items_per_slot: 1,
            sequential_lanes: 0,
            lane_axis: Axis::Rows,
        },
    );
    layout.parts.push(part_id);
    layout.sheet.sheet_size = SheetSizeSpec::Fixed {
        size: Size::new(Length::mm(170.0), Length::mm(235.0)),
    };
    layout.sheet.orientation = Orientation::Portrait;
    layout.sheet.work_style = WorkStyle::WorkAndBack;
    layout.variable_data = true;
    let def: MarkDef = serde_json::from_value(serde_json::json!({
        "id": "test.address", "name": "Adresse",
        "kind": { "kind": "text", "template": "{data.Name}\n{data.Straße}\n{data.Ort}",
                  "font": "Inter", "size": "9pt" },
        "anchor": { "kind": "slot", "at": { "kind": "point", "anchor": "center" } },
        "repeat": { "kind": "per_slot" }
    }))
    .expect("mark");
    layout.marks.push(MarkInstance {
        id: MarkId(id(500)),
        def: MarkDefRef::Inline { def: Box::new(def) },
        enabled: true,
        overrides: serde_json::Map::new(),
        piece: 1,
    });
    job.layouts.push_back(layout);
    job.data = Some(DataSource::new(
        data.display().to_string(),
        DataFormat::delimited(),
    ));
    job
}

/// Plans `job` with `records`; it must have no errors.
fn plan(job: &Job, analysis: &SourceAnalysis, records: Arc<dyn Records>) -> ImposePlan {
    let mut sources = BTreeMap::new();
    sources.insert(SourceId(id(1)), analysis.meta.clone());
    let plan = spork_engine::plan(&Input {
        job,
        sources: &sources,
        library: &LibrarySnapshots::default(),
        context: &RenderContext::default(),
        measure: Arc::new(MonoMeasure),
        mark_files: &BTreeMap::new(),
        records: Some(records),
    });
    let errors: Vec<String> = plan
        .issues()
        .iter()
        .filter(|i| i.severity == Severity::Error)
        .map(|i| format!("{:?} {:?}", i.code, i.args))
        .collect();
    assert!(errors.is_empty(), "engine errors: {errors:?}");
    plan
}

/// The output of `plan` in one file `out`, with headers and without sheets.
fn request(
    plan: &ImposePlan,
    source: &Path,
    analysis: &SourceAnalysis,
    out: &Path,
) -> ComposeRequest {
    let settings = OutputSettings::default();
    let files = plan_output(&plan.outlines(), &settings, &|_| PressOutput::default());
    assert_eq!(files.len(), 1);
    let mut request = ComposeRequest {
        title: "Mailing".into(),
        producer: "test".into(),
        context: RenderContext::default(),
        settings,
        sources: vec![ComposeSource {
            id: SourceId(id(1)),
            path: source.display().to_string(),
            kind: SourceKind::Pdf,
            fallback_dpi: None,
            analysis: analysis.clone(),
        }],
        sheets: Vec::new(),
        files: files
            .into_iter()
            .map(|file| ComposeFile {
                path: out.display().to_string(),
                pages: file.pages,
                content: file.key.content,
                header: None,
            })
            .collect(),
        output_intent: None,
        cut_layer: false,
    };
    plan.set_headers(&mut request);
    request
}

fn page_count(path: &Path) -> usize {
    let mut composer = spork_qpdf::Composer::new().expect("qpdf");
    let source = composer.open_source(path).expect("open");
    composer.page_count(source).expect("pages")
}

#[test]
fn variable_data_streams_through_the_worker() {
    let dir = temp_dir("vdp-stream");
    let (source, analysis) = source(&dir);
    let data = addresses(&dir, 25);
    let job = job(&source, &analysis, &data);
    let records: Arc<dyn Records> =
        Arc::new(DataSet::open(&data, &DataFormat::delimited()).expect("data"));
    assert_eq!(records.len(), 25);
    let plan = plan(&job, &analysis, records);
    assert_eq!(plan.len(), 25);
    let out = dir.join("mailing.pdf");
    let mut req = request(&plan, &source, &analysis, &out);
    let mut worker = pdf_worker();

    let mut asked = Vec::new();
    compose_stream_in_worker(
        &mut worker,
        &req,
        &BTreeMap::new(),
        &mut |index| {
            asked.push(index);
            plan.sheet(index as usize).map(|(sheet, _)| sheet)
        },
        &mut |_, _| true,
    )
    .expect("streamed");
    // Front and back follow each other: each sheet is asked for once, in order.
    assert_eq!(asked, (0..25).collect::<Vec<u32>>());
    assert_eq!(page_count(&out), 50);
    assert!(spork_qpdf::check_file(&out).expect("check").is_clean());
    let streamed = fs::read(&out).expect("streamed output");
    fs::remove_file(&out).expect("remove");

    // The same request with every sheet in it gives the same bytes.
    req.sheets = (0..plan.len())
        .map(|i| plan.sheet(i).expect("sheet").0)
        .collect();
    compose_in_worker(&mut worker, &req, &BTreeMap::new(), &mut |_, _| true).expect("whole");
    assert_eq!(fs::read(&out).expect("whole output"), streamed);
    assert!(worker.shutdown().expect("shutdown").success());
}

/// Peak resident memory of a process in KiB (Linux), from `/proc/<pid>/status`.
fn peak_kib(pid: u32) -> Option<u64> {
    let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

/// What one streamed output of `n` records took.
struct Run {
    /// Peak memory of this process after the run, in KiB.
    planner: Option<u64>,
    /// Peak memory of the worker, in KiB.
    worker: Option<u64>,
    elapsed: Duration,
    bytes: u64,
}

/// Plans and writes `n` records, one piece per sheet with front and back, into one file,
/// without object streams: the qpdf post-pass that packs them holds the whole file, and the
/// streaming promise holds without it (ADR-0021). The pages are counted from the progress, so
/// that no qpdf in this process raises its peak.
fn stream_records(dir: &Path, n: u64) -> Run {
    let (source, analysis) = source(dir);
    let data = addresses(dir, n);
    let job = job(&source, &analysis, &data);
    let start = Instant::now();
    let records: Arc<dyn Records> =
        Arc::new(DataSet::open(&data, &DataFormat::delimited()).expect("data"));
    let plan = plan(&job, &analysis, records);
    assert_eq!(plan.len() as u64, n);
    let out = dir.join("mailing.pdf");
    let mut req = request(&plan, &source, &analysis, &out);
    req.settings.object_streams = false;
    let mut worker = pdf_worker();
    let pid = worker.id();
    let mut worker_peak = None;
    let mut steps = 0;
    compose_stream_in_worker(
        &mut worker,
        &req,
        &BTreeMap::new(),
        &mut |index| plan.sheet(index as usize).map(|(sheet, _)| sheet),
        &mut |done, total| {
            if done == total {
                // Every page is written; the worker waits for the commit.
                worker_peak = peak_kib(pid);
                steps = total;
            }
            true
        },
    )
    .expect("streamed");
    let elapsed = start.elapsed();
    assert!(worker.shutdown().expect("shutdown").success());
    let bytes = fs::metadata(&out).expect("output").len();
    // A step per page and one for the file.
    assert_eq!(steps, 2 * n + 1);
    fs::remove_file(&out).expect("remove");
    Run {
        planner: peak_kib(std::process::id()),
        worker: worker_peak,
        elapsed,
        bytes,
    }
}

/// Requirement 7 of spec `vdp`: 100,000 records, one piece per sheet with front and back,
/// into one file without object streams; the peak memory of planning and composition together
/// lies at most 1 KB per record above that of 10,000 records. Planning runs in this process and composition in
/// the worker: their growths add up. Linux only (peak memory from `/proc`). Run with
/// `cargo nextest run -p spork-cli --cargo-profile measure --run-ignored only
/// -E 'test(nightly_vdp)' --no-capture`.
#[test]
#[ignore = "nightly: 100,000 records"]
fn nightly_vdp_streaming_memory() {
    let dir = temp_dir("vdp-memory");
    // The smaller run first: the peak of this process can only grow.
    let small = stream_records(&dir, 10_000);
    let large = stream_records(&dir, 100_000);
    for (n, run) in [(10_000, &small), (100_000, &large)] {
        println!(
            "VDP {n} records: {:.1?}, {:.1} MB, planner peak {:?} KiB, worker peak {:?} KiB",
            run.elapsed,
            run.bytes as f64 / 1e6,
            run.planner,
            run.worker
        );
    }
    let (Some(p10), Some(p100), Some(w10), Some(w100)) =
        (small.planner, large.planner, small.worker, large.worker)
    else {
        println!("peak memory not measured on this system");
        return;
    };
    let growth = p100.saturating_sub(p10) + w100.saturating_sub(w10);
    // 1 KB per record more: 90,000 records, 1,000 bytes each.
    let budget = 90_000 * 1_000 / 1_024;
    println!(
        "VDP memory growth from 10,000 to 100,000 records: {growth} KiB ({:.0} bytes per record, budget 1,000)",
        growth as f64 * 1_024.0 / 90_000.0
    );
    assert!(
        growth <= budget,
        "growth {growth} KiB over budget {budget} KiB"
    );
}
