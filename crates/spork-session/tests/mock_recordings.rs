// SPDX-License-Identifier: GPL-3.0-or-later

//! Recorded sessions for the panel tests of the user interface (spec `session-rpc` 11,
//! `fixtures/mock-session/README.md`).
//!
//! Every test opens one reference job in a real session with fixed ids and a fixed render
//! context, sends a script of requests through a [`Recorder`], and compares the recording
//! with `fixtures/mock-session/<name>.json`. Then it replays the file through a
//! [`MockSession`] and checks that every answer and every event equals the recording.
//!
//! Policy, selected with the environment variable `SPORK_SNAPSHOTS` (as for the golden files
//! of the engine):
//!
//! - `update`: the file is written and the test passes.
//! - The file is missing: with `require` or `lenient` the test fails; without the variable the
//!   file is written, a warning is printed and the test passes.
//! - The file differs: the test fails and names the first differing line.
//!
//! Paths of temporary folders and of the fixture folder are replaced by `/fixtures` before the
//! comparison; everything else in a recording is deterministic.

#[path = "../../spork-engine/tests/common/mod.rs"]
mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::{MM, PRODUCT, TestJob, id, layout_id, page_id, part_id};
use serde_json::{Value, json};
use spork_geom::{Insets, Length, Point, Quadrant, Rect, Rotation, Side, Size};
use spork_library::{Library, LibraryDirs};
use spork_model::analysis::{
    ANALYSIS_VERSION, ColorFamily, ColorUse, ImageColor, ImageFormat, ImageSource, ImageUse,
    PageObjects, PageReport, PreflightReport, SourceAnalysis,
};
use spork_model::common::{Axis, Count, Grain, Grid, LengthRect};
use spork_model::job::{
    Binding, CoverSource, CoverSpec, LogicalPage, PageAdjust, PageKind, PartKind, ProductPart,
    SizeSpec, SourceDoc, SourceKind, SourceStatus, SpineWidth,
};
use spork_model::layout::{
    BackPattern, BlankSlots, BleedSource, BleedSpec, BlockContent, Collect, CreepAmount,
    CreepMethod, DuplexMode, FillLastSheet, GangItem, GangStrategy, Generator, Guide,
    GuideOrientation, NUpOrder, Pattern, SignaturePlan, SlotContent, SlotDef, SlotKey,
    SlotOverride, SlotRotation, Spacing, StackOrder, StripCellParams, WorkStyle,
};
use spork_model::library::{Coating, MarkSet, Paper, PaperThickness};
use spork_model::marks::{
    Fold, FoldAxis, FoldDirection, FoldPart, FoldPosition, FoldScheme, MarkDefRef, MarkInstance,
};
use spork_model::suggest::{SuggestRequest, Suggestions};
use spork_model::{
    Asset, AssetId, AssetKind, AssetRef, EntityPath, GangItemId, Job, JobId, LayoutId, MarkId,
    PartId, ProductId, PropertyPath, RenderContext, SeededIdGen, SlotId, SourceId,
};
use spork_session::{
    Cancel, Command, DataExport, DocId, Event, ExportJob, ExportKind, Exported, Identity, Label,
    LibraryLayer, Message, MockSession, Proof, Recorder, Recording, Request, Response, RpcError,
    SelectMode, SelectionItem, Session, SessionClient, Similar, Slice, SliceData, SpreadSplit,
    TaskOutcome, TaskSpec, ViewChange, Workers, task_error,
};

// ---------------------------------------------------------------------------------------------
// Snapshot policy (as in the golden tests of the engine)

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("repository root")
        .to_path_buf()
}

fn fixtures_dir() -> PathBuf {
    repo_root().join("fixtures")
}

fn snapshot_path(name: &str) -> PathBuf {
    fixtures_dir()
        .join("mock-session")
        .join(format!("{name}.json"))
}

fn write_snapshot(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("create fixture directory");
    std::fs::write(path, text).expect("write fixture file");
}

/// Compares `actual` with the file of the recording `name` according to the policy above.
fn check_snapshot(name: &str, actual: &str) {
    let path = snapshot_path(name);
    let policy = std::env::var("SPORK_SNAPSHOTS").unwrap_or_default();
    if policy == "update" {
        write_snapshot(&path, actual);
        return;
    }
    let expected = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            assert!(
                policy != "require" && policy != "lenient",
                "recording missing; create it with SPORK_SNAPSHOTS=update: {}",
                path.display()
            );
            write_snapshot(&path, actual);
            eprintln!(
                "WARNING: recording {} was missing and has been written",
                path.display()
            );
            return;
        }
        Err(e) => panic!("cannot read {}: {e}", path.display()),
    };
    if expected == actual {
        return;
    }
    let (mut want, mut got) = (expected.lines(), actual.lines());
    let mut line = 0;
    loop {
        line += 1;
        let (w, g) = (want.next(), got.next());
        assert!(
            w == g,
            "recording {} differs at line {line}:\n  expected: {}\n  actual:   {}\n\
             After reviewing the change, rerun with SPORK_SNAPSHOTS=update.",
            path.display(),
            w.unwrap_or("<end of file>"),
            g.unwrap_or("<end of file>"),
        );
        assert!(
            w.is_some(),
            "recording {} differs in line endings or the final newline",
            path.display()
        );
    }
}

/// Replaces the folders of this machine in every text of the recording by `/fixtures`, so
/// the files are the same everywhere.
fn normalize(recording: &Recording, folders: &[PathBuf]) -> Recording {
    let mut prefixes: Vec<String> = Vec::new();
    for folder in folders {
        prefixes.push(folder.display().to_string());
        if let Ok(real) = folder.canonicalize() {
            prefixes.push(real.display().to_string());
        }
    }
    // Longest first, so that a folder inside another one is replaced as a whole.
    prefixes.sort_by_key(|p| std::cmp::Reverse(p.len()));
    prefixes.dedup();
    fn walk(value: &mut Value, prefixes: &[String]) {
        match value {
            Value::String(text) => {
                let mut changed = false;
                for prefix in prefixes {
                    if text.contains(prefix.as_str()) {
                        *text = text.replace(prefix.as_str(), "/fixtures");
                        changed = true;
                    }
                }
                if changed {
                    *text = text.replace('\\', "/");
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|v| walk(v, prefixes)),
            Value::Object(map) => map.values_mut().for_each(|v| walk(v, prefixes)),
            _ => {}
        }
    }
    let mut value = serde_json::to_value(recording).expect("recording to JSON");
    walk(&mut value, &prefixes);
    serde_json::from_value(value).expect("recording from JSON")
}

/// Replays `text` in recorded order and checks every answer and every event.
fn replay(text: &str) {
    let mock = MockSession::from_json(text).expect("the file is a recording");
    for (n, exchange) in mock.recording().exchanges.iter().enumerate() {
        mock.request(exchange.request.clone());
        let Some(Message::Response { result, .. }) = mock.try_recv() else {
            panic!("exchange {n}: no answer");
        };
        assert_eq!(result, exchange.result, "exchange {n}: answer");
        let mut events = Vec::new();
        while let Some(message) = mock.try_recv() {
            let Message::Event { event } = message else {
                panic!("exchange {n}: a second answer");
            };
            events.push(event);
        }
        assert_eq!(events, exchange.events, "exchange {n}: events");
    }
}

// ---------------------------------------------------------------------------------------------
// Recording rig

fn render_context() -> RenderContext {
    RenderContext {
        now: 1_781_000_000,
        utc_offset_minutes: 60,
        user: "mock".into(),
        host: "mock-host".into(),
    }
}

/// Workers that analyse nothing and write nothing; exports answer with the names they would
/// have written.
struct FakeWorkers;

impl Workers for FakeWorkers {
    fn analyze(
        &self,
        file: &Path,
        _password: Option<&spork_session::Secret>,
        _fallback_dpi: Option<u32>,
        _progress: &mut dyn FnMut(u64, u64),
    ) -> Result<SourceAnalysis, RpcError> {
        Err(task_error(
            "task-failed",
            format!("{}: not analysed in recordings", file.display()),
        ))
    }

    fn export(
        &self,
        _job: &Job,
        export: &ExportJob,
        _cancel: &Cancel,
    ) -> Result<Exported, RpcError> {
        let output = export
            .output
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let files = match &export.kind {
            ExportKind::Output => vec![format!("{output}/bogen.pdf")],
            ExportKind::Data(_) | ExportKind::Proof(_) | ExportKind::RegistrationTest(_) => {
                vec![output]
            }
            ExportKind::Sheet(position) => vec![format!("{output}/sheet-{position}.pdf")],
        };
        Ok(Exported {
            files,
            issues: Vec::new(),
        })
    }
}

#[derive(Default)]
struct Options {
    library: Option<Library>,
    workers: Option<Arc<dyn Workers>>,
    read_only: bool,
}

/// A real session with one open document, wrapped in a recorder.
struct Rig {
    name: &'static str,
    rec: Recorder,
    doc: DocId,
    /// Folders whose names are replaced in the recording.
    folders: Vec<PathBuf>,
    /// Keeps the folders alive.
    _dirs: Vec<tempfile::TempDir>,
}

fn session(name: &str, library: Library, workers: Option<Arc<dyn Workers>>) -> Session {
    let mut s = Session::new(
        Arc::new(library),
        Identity {
            user: "mock".into(),
            host: "mock-host".into(),
        },
    )
    .with_context(render_context)
    .with_id_gen(SeededIdGen::new("mock-session", name.as_bytes()));
    if let Some(workers) = workers {
        s = s.with_workers(workers);
    }
    s
}

/// The job with the presets of the test job embedded, and the analyses of its sources.
fn parts(t: &TestJob) -> (Job, Vec<SourceAnalysis>) {
    let mut job = t.job.clone();
    job.overrides = t.library.clone();
    let analyses = t
        .sources
        .iter()
        .map(|(source, meta)| SourceAnalysis {
            version: ANALYSIS_VERSION,
            sha256: t.job.source(*source).expect("source").sha256.clone(),
            size: 1,
            meta: meta.clone(),
            report: PreflightReport::default(),
        })
        .collect();
    (job, analyses)
}

/// Opens `job` from a file, like the program does, with its analyses known.
fn open(
    name: &'static str,
    description: &str,
    mut job: Job,
    analyses: Vec<SourceAnalysis>,
    options: Options,
) -> Rig {
    let dir = tempfile::tempdir().expect("temporary folder");
    job.id = JobId(id(0x5000_0000 + name.len() as u128));
    let path = dir.path().join(format!("{name}.spork"));
    std::fs::write(&path, spork_model::to_file_string(&job)).expect("write the job file");
    let library = options.library.unwrap_or_else(Library::builtin);
    let mut s = session(name, library, options.workers);
    for analysis in analyses {
        s.add_analysis(analysis);
    }
    let Response::Opened { doc, read_only, .. } = s
        .handle(Request::Open {
            path: path.display().to_string(),
            read_only: options.read_only,
            take_over_lock: false,
            unpack_to: None,
        })
        .expect("open the job")
    else {
        panic!("not opened");
    };
    assert_eq!(read_only, options.read_only);
    s.settle();
    s.take_events();
    Rig {
        name,
        rec: Recorder::new(s, name, description),
        doc,
        folders: vec![dir.path().to_path_buf(), fixtures_dir()],
        _dirs: vec![dir],
    }
}

fn rig(name: &'static str, description: &str, t: &TestJob) -> Rig {
    let (job, analyses) = parts(t);
    open(name, description, job, analyses, Options::default())
}

impl Rig {
    fn send(&mut self, request: Request) -> Result<Response, RpcError> {
        self.rec.send(request)
    }

    fn ok(&mut self, request: Request) -> Response {
        let text = format!("{request:?}");
        self.send(request)
            .unwrap_or_else(|e| panic!("{}: {text} failed: {e:?}", self.name))
    }

    /// A request that must fail with `code`.
    fn fail(&mut self, request: Request, code: &str) -> RpcError {
        let text = format!("{request:?}");
        match self.send(request) {
            Ok(r) => panic!("{}: {text} gave {r:?}, not {code}", self.name),
            Err(e) => {
                assert_eq!(e.code, code, "{}: {text}: {e:?}", self.name);
                e
            }
        }
    }

    fn revision(&mut self) -> u64 {
        self.rec
            .session_mut()
            .document(self.doc)
            .expect("document")
            .revision()
    }

    fn slice(&mut self, slice: Slice) -> SliceData {
        let doc = self.doc;
        match self.ok(Request::GetSlice { doc, slice }) {
            Response::Slice { data, .. } => data,
            other => panic!("{other:?}"),
        }
    }

    fn command(&mut self, command: Command) {
        let doc = self.doc;
        self.ok(Request::Dispatch {
            doc,
            command,
            if_revision: None,
        });
    }

    fn set(&mut self, target: EntityPath, pointer: &str, value: Value) {
        self.command(set_property(target, pointer, value));
    }

    fn view(&mut self, change: ViewChange) {
        let doc = self.doc;
        self.ok(Request::UpdateView { doc, change });
    }

    /// Starts a task; the recorder runs it to its end and records its outcome as an event.
    fn task(&mut self, spec: TaskSpec) {
        let Response::TaskStarted { .. } = self.ok(Request::StartTask {
            task: Box::new(spec),
        }) else {
            panic!("no task");
        };
    }

    /// The requests every recording starts with.
    fn base(&mut self, first_layout: Option<LayoutId>) {
        self.base_sized(first_layout, true, 1000);
    }

    /// The base script; `full` asks for the whole job, `pages` for that many pages.
    fn base_sized(&mut self, first_layout: Option<LayoutId>, full: bool, pages: u32) {
        let doc = self.doc;
        self.ok(Request::GetView { doc });
        let mut slices = vec![Slice::Meta];
        if full {
            slices.push(Slice::Job);
        }
        slices.extend([
            Slice::Sources,
            Slice::Pages {
                start: 0,
                count: pages,
            },
            Slice::Products,
            Slice::Layouts,
            Slice::Issues,
            Slice::Imposed { layout: None },
        ]);
        for slice in slices {
            self.ok(Request::GetSlice { doc, slice });
        }
        if let Some(layout) = first_layout {
            // A layout without sheets answers with an error; that is recorded as well.
            let _ = self.send(Request::GetSlice {
                doc,
                slice: Slice::Sheet { layout, index: 0 },
            });
        }
        for slice in [
            Slice::Stats,
            Slice::SignaturePlan,
            Slice::CutPlans,
            Slice::GangPlans,
            Slice::History,
        ] {
            self.ok(Request::GetSlice { doc, slice });
        }
        self.ok(Request::GetSettings);
    }

    /// Writes or checks the file and replays it.
    fn finish(self) {
        let name = self.name;
        let folders = self.folders.clone();
        let recording = normalize(&self.rec.finish(), &folders);
        let mut text = serde_json::to_string_pretty(&recording).expect("serialize");
        text.push('\n');
        check_snapshot(name, &text);
        // What is replayed is what is in the file.
        let on_disk = std::fs::read_to_string(snapshot_path(name)).expect("read the recording");
        replay(&on_disk);
        assert!(
            on_disk.len() < 1_000_000,
            "{name}.json is {} bytes",
            on_disk.len()
        );
    }
}

fn set_property(target: EntityPath, pointer: &str, value: Value) -> Command {
    Command::SetProperty {
        path: PropertyPath {
            target,
            pointer: pointer.to_owned(),
        },
        value,
    }
}

fn layout(n: u128) -> EntityPath {
    EntityPath::Layout { id: layout_id(n) }
}

fn product() -> EntityPath {
    EntityPath::Product {
        id: ProductId(id(PRODUCT)),
    }
}

fn first_layout(t: &TestJob) -> Option<LayoutId> {
    t.job.layouts.front().map(|l| l.id)
}

/// The slot `index` on the front of sheet `sheet` of layout `n`.
fn slot(n: u128, sheet: u32, index: u32) -> SelectionItem {
    SelectionItem::Slot {
        layout: layout_id(n),
        sheet,
        slot: SlotKey {
            side: Side::Front,
            index,
        },
    }
}

fn select(items: Vec<SelectionItem>) -> ViewChange {
    ViewChange::Select {
        items,
        mode: SelectMode::Replace,
    }
}

// ---------------------------------------------------------------------------------------------
// Reference jobs (the builders of the engine's golden tests)

fn mm(v: f64) -> Length {
    Length::mm(v)
}

const A5: (f64, f64) = (148.0, 210.0);
const CARD: (f64, f64) = (85.0, 55.0);
const SHEET: (f64, f64) = (320.0, 450.0);

fn nup(rows: u32, cols: u32, (w, h): (f64, f64), duplex_mode: DuplexMode) -> Generator {
    Generator::NUpSequential {
        rows,
        cols,
        slot_size: Size::new(mm(w), mm(h)),
        order: NUpOrder::ZRow,
        copies_per_page: 1,
        fill_last_sheet: FillLastSheet::Blank,
        duplex_mode,
    }
}

fn step(rows: u32, cols: u32, (w, h): (f64, f64), front: Pattern, back: BackPattern) -> Generator {
    Generator::StepRepeat {
        rows: Count::Fixed(rows),
        cols: Count::Fixed(cols),
        slot_size: Size::new(mm(w), mm(h)),
        rotation: SlotRotation::Fixed {
            rotation: Quadrant::R0,
        },
        spacing: Spacing::default(),
        row_heights: None,
        col_widths: None,
        front,
        back,
        fill_last_sheet: FillLastSheet::Blank,
    }
}

fn cut(rows: u32, cols: u32) -> Generator {
    Generator::CutStack {
        rows,
        cols,
        slot_size: Size::new(mm(90.0), mm(50.0)),
        stack_order: StackOrder::RowMajor,
        max_stack: None,
        blank_slots: BlankSlots::AtEnd,
        duplex: false,
        copies: 1,
        items_per_slot: 1,
        sequential_lanes: 0,
        lane_axis: Axis::Rows,
    }
}

fn named(mut t: TestJob, name: &str) -> TestJob {
    t.job.meta.name = name.into();
    t
}

fn with_mark_set(mut t: TestJob, set: &str) -> TestJob {
    t.job.mark_sets.push(AssetId::new(set).expect("id"));
    t
}

fn half(axis: FoldAxis, which: FoldPart) -> Fold {
    Fold {
        axis,
        at: FoldPosition::Fraction { value: 0.5 },
        direction: FoldDirection::Under,
        which,
    }
}

fn scheme(id: &str, cols: u32, rows: u32, folds: Vec<Fold>) -> FoldScheme {
    FoldScheme {
        id: AssetId::new(id).expect("id"),
        name: id.into(),
        pages: 2 * cols * rows,
        grid: Grid { cols, rows },
        folds,
        panels: vec![],
        spine_fold_index: None,
        jdf_name: None,
    }
}

fn f4() -> FoldScheme {
    scheme("fold.f4", 2, 1, vec![half(FoldAxis::V, FoldPart::First)])
}

fn f8() -> FoldScheme {
    use FoldAxis::{H, V};
    use FoldPart::{First, Second};
    scheme("fold.f8", 2, 2, vec![half(H, Second), half(V, First)])
}

fn f16() -> FoldScheme {
    use FoldAxis::{H, V};
    use FoldPart::{First, Second};
    scheme(
        "fold.f16",
        4,
        2,
        vec![half(V, First), half(H, Second), half(V, First)],
    )
}

/// Margins that leave only the spine without a gap.
fn open_spine() -> StripCellParams {
    StripCellParams {
        trim_head: mm(3.0),
        trim_foot: mm(4.0),
        trim_face: mm(5.0),
        ..StripCellParams::default()
    }
}

fn signature(
    scheme: &FoldScheme,
    collect: Collect,
    plan: SignaturePlan,
    cell: StripCellParams,
) -> Generator {
    Generator::Signature {
        scheme: scheme.id.clone(),
        n_up: Grid::default(),
        block_content: BlockContent::Successive,
        collect,
        sheets_per_section: Count::Auto,
        signature_plan: plan,
        blanks: Default::default(),
        cell,
    }
}

/// A job of `pages` A5 pages with a signature layout on `sheet`; the schemes go into the job.
fn sig_job(
    pages: usize,
    generator: Generator,
    schemes: &[FoldScheme],
    sheet: (f64, f64),
) -> TestJob {
    let mut t = TestJob::new(pages, A5, 3.0).layout(generator, sheet, WorkStyle::WorkAndBack);
    // The schemes have a vertical spine: run the grain the same way.
    t.last_layout().sheet.grain = if sheet.0 > sheet.1 {
        Grain::Short
    } else {
        Grain::Long
    };
    for s in schemes {
        t.library.fold_schemes.insert(s.id.clone(), s.clone());
    }
    t
}

fn with_paper(t: &mut TestJob, um: f64) {
    let id = AssetId::new("paper.test").expect("id");
    t.library.papers.insert(
        id.clone(),
        Paper {
            id: id.clone(),
            name: "Test".into(),
            size: None,
            grain: Grain::Long,
            weight_gsm: 100.0,
            thickness: PaperThickness::Micrometers { um },
            coating: Coating::default(),
            price_per_1000: None,
        },
    );
    for layout in &mut t.job.layouts {
        layout.sheet.paper = Some(id.clone());
    }
}

/// An A5 brochure with 16 pages, saddle stitched, on 700 × 500 mm, work and back.
fn brochure() -> TestJob {
    let generator = signature(
        &f8(),
        Collect::Inserting,
        SignaturePlan::default(),
        open_spine(),
    );
    let t = sig_job(16, generator, &[f8()], (700.0, 500.0))
        .binding(Binding::SaddleStitch { lip: mm(0.0) });
    named(
        with_mark_set(t, "markset.standard"),
        "Broschüre A5, 16 Seiten",
    )
}

/// A perfect-bound book: 128 A5 pages in 16-page signatures and a cover of single pages.
fn book() -> TestJob {
    let cover_part = PartId(id(4));
    let cover_page = |i: usize| page_id(500 + i);
    let generator = signature(
        &f16(),
        Collect::Gathering,
        SignaturePlan::default(),
        StripCellParams {
            trim_head: mm(3.0),
            trim_foot: mm(3.0),
            trim_face: mm(3.0),
            ..StripCellParams::default()
        },
    );
    let mut t = TestJob::new(128, A5, 3.0)
        .binding(Binding::PerfectBound { milling: mm(3.0) })
        .layout(
            signature(
                &f4(),
                Collect::Gathering,
                SignaturePlan::default(),
                open_spine(),
            ),
            (700.0, 500.0),
            WorkStyle::WorkAndBack,
        )
        .layout(generator, (700.0, 500.0), WorkStyle::WorkAndBack);
    t.job.meta.name = "Buch 128 Seiten mit Umschlag".into();
    t.job.products[0].quantity = Some(1000);
    t.job.products[0].spine = SpineWidth::Auto { allowance: mm(1.0) };
    t.job.products[0].parts[0].paper = Some(AssetId::new("paper.uncoated-100").expect("id"));
    for s in [f4(), f16()] {
        t.library.fold_schemes.insert(s.id.clone(), s);
    }
    // The cover's pages follow the body's in the source.
    let source = SourceId(id(common::SOURCE));
    let meta = t.sources.get_mut(&source).expect("source");
    let mut part = ProductPart::new(cover_part, "Umschlag", PartKind::Cover);
    part.cover = Some(CoverSpec {
        source: CoverSource::SinglePages,
        flaps: None,
    });
    for i in 0..4 {
        let page = meta.pages[0].clone();
        meta.pages.push(page);
        t.job.pages.push_back(LogicalPage {
            id: cover_page(i),
            kind: PageKind::Content {
                source,
                page_index: u32::try_from(128 + i).expect("index"),
            },
            label: None,
            adjust: PageAdjust::default(),
        });
        part.pages.push_back(cover_page(i));
    }
    t.job.sources[0].page_count = 132;
    t.job.products[0].parts.push_back(part);
    t.job.layouts[0].parts = vec![cover_part];
    t
}

fn manual_slot(
    n: u128,
    (x, y): (f64, f64),
    (w, h): (f64, f64),
    rotation: Rotation,
    content: SlotContent,
) -> SlotDef {
    SlotDef {
        id: SlotId(id(n)),
        trim_rect: LengthRect {
            x0: mm(x),
            y0: mm(y),
            x1: mm(x + w),
            y1: mm(y + h),
        },
        rotation,
        bleed: Default::default(),
        content,
        crop_marks: Default::default(),
        label: None,
    }
}

/// A gang of `items` (size in mm, pages, quantity, priority) with `bleed` mm of bleed box.
fn gang(items: &[((f64, f64), usize, u64, u32)], blocks: bool) -> TestJob {
    let mut t = TestJob::new(0, (10.0, 10.0), 0.0);
    let mut list = Vec::new();
    let mut parts = Vec::new();
    for (n, &(size, pages, quantity, priority)) in items.iter().enumerate() {
        let (product, part) = t.add_product(n as u128, size, 3.0, pages);
        parts.push(part);
        list.push(GangItem {
            id: GangItemId(id(4_000 + n as u128)),
            product,
            quantity,
            allow_rotation: true,
            priority,
        });
    }
    let generator = Generator::Gang {
        items: list,
        strategy: GangStrategy::MinSheets,
        guillotine_only: false,
        blocks,
        spacing: Length::ZERO,
        max_forms: None,
        form_cost: 0.0,
    };
    let mut t = t.layout(generator, (450.0, 320.0), WorkStyle::WorkAndBack);
    t.last_layout().parts = parts;
    t
}

/// A folded flyer on the built-in fold scheme `fold`, a montage of the open flyer.
fn flyer() -> TestJob {
    use spork_model::job::ProductKind;
    let mut t = TestJob::new(2, (295.0, 210.0), 3.0);
    let product = &mut t.job.products[0];
    product.kind = ProductKind::Folded {
        fold: AssetId::new("fold.roll-6").expect("id"),
    };
    product.finished_size = SizeSpec::Fixed {
        size: Size::new(mm(99.0), mm(210.0)),
    };
    let generator = step(
        2,
        1,
        (295.0, 210.0),
        Pattern::SamePage,
        BackPattern::DuplexPairs,
    );
    named(
        t.layout(generator, SHEET, WorkStyle::WorkAndBack),
        "Flyer Wickelfalz 6 Seiten",
    )
}

fn inline_mark(n: u128, def: Value, piece: u32) -> MarkInstance {
    MarkInstance {
        id: MarkId(id(n)),
        def: MarkDefRef::Inline {
            def: Box::new(serde_json::from_value(def).expect("mark definition")),
        },
        enabled: true,
        overrides: serde_json::Map::new(),
        piece,
    }
}

fn printable_mark(id: &str, name: &str, kind: &Value, anchor: &str, offset: (&str, &str)) -> Value {
    json!({
        "id": id, "name": name, "kind": kind,
        "anchor": { "kind": "printable_area", "anchor": anchor,
                     "offset": { "x": offset.0, "y": offset.1 } },
        "repeat": { "kind": "per_side" },
        "visibility": { "sides": "both", "sheets": "all", "parts": [] },
        "rotation": 0, "stacking": "above", "color": { "kind": "registration" },
        "overprint": false
    })
}

/// An instance of a definition of the library, with `overrides` (a merge patch).
fn library_mark(n: u128, def: &str, enabled: bool, overrides: &Value) -> MarkInstance {
    MarkInstance {
        id: MarkId(id(n)),
        def: MarkDefRef::Library {
            id: AssetId::new(def).expect("id"),
        },
        enabled,
        overrides: overrides.as_object().cloned().unwrap_or_default(),
        piece: 1,
    }
}

fn text_mark(n: u128) -> MarkInstance {
    let kind = json!({
        "kind": "text", "template": "{job.name} · Bogen {sheet.index}/{sheet.count}",
        "font": "Inter", "size": "6pt", "align": "left", "wrap": false, "fit": "none"
    });
    inline_mark(
        n,
        printable_mark(
            "mock.text",
            "Auftragszeile",
            &kind,
            "top_left",
            ("5mm", "2mm"),
        ),
        1,
    )
}

fn registration_mark(n: u128) -> MarkInstance {
    let kind = json!({ "kind": "registration", "style": "cross_circle", "size": "5mm" });
    inline_mark(
        n,
        printable_mark(
            "mock.registration",
            "Passkreuz",
            &kind,
            "left",
            ("0mm", "0mm"),
        ),
        1,
    )
}

fn barcode_mark(n: u128) -> MarkInstance {
    let kind = json!({
        "kind": "barcode", "symbology": { "kind": "code128" }, "data": "{job.name}",
        "size": { "w": "30mm", "h": "6mm" }
    });
    inline_mark(
        n,
        printable_mark(
            "mock.barcode",
            "Strichcode",
            &kind,
            "bottom_right",
            ("5mm", "2mm"),
        ),
        1,
    )
}

/// A source with pages of `size` mm: the same fields as the job builders of the engine.
fn extra_source(t: &TestJob, n: u128, path: &str, kind: SourceKind, pages: u32) -> SourceDoc {
    let mut source = t.job.sources[0].clone();
    source.id = SourceId(id(n));
    source.kind = kind;
    source.path_abs = path.into();
    source.sha256 = format!("{n:x}").repeat(64)[..64].to_owned();
    source.page_count = pages;
    source
}

// ---------------------------------------------------------------------------------------------
// Recordings

#[test]
fn empty() {
    let dir = tempfile::tempdir().expect("temporary folder");
    let s = session("empty", Library::builtin(), None);
    let mut rig = Rig {
        name: "empty",
        rec: Recorder::new(s, "empty", "Neuer Auftrag ohne Quellen, Seiten und Layouts"),
        doc: DocId(1),
        folders: vec![dir.path().to_path_buf(), fixtures_dir()],
        _dirs: vec![dir],
    };
    let Response::Opened { doc, .. } = rig.ok(Request::New {
        name: "Unbenannt".into(),
    }) else {
        panic!("not opened");
    };
    assert_eq!(doc, rig.doc);
    rig.base(None);
    rig.ok(Request::ListDocuments);
    for kind in [
        AssetKind::Press,
        AssetKind::Paper,
        AssetKind::SheetFormat,
        AssetKind::FoldScheme,
        AssetKind::MarkDef,
        AssetKind::MarkSet,
        AssetKind::OutputProfile,
    ] {
        rig.ok(Request::ListAssets {
            kind,
            query: None,
            layer: None,
        });
    }
    rig.ok(Request::ListTemplates);
    rig.finish();
}

#[test]
fn booklet_saddle_16() {
    let t = brochure();
    let mut rig = rig(
        "booklet-saddle-16",
        "A5-Broschüre, Rückstichheftung, 16 Seiten, Schön- und Widerdruck, Markensatz Standard, am Ende aufgelöst",
        &t,
    );
    let (doc, l0) = (rig.doc, layout_id(0));
    rig.base(first_layout(&t));
    // The workspace Ausgabe (at the first revision, as it opens): the output profiles and the files next to the job file.
    rig.ok(Request::ListAssets {
        kind: AssetKind::OutputProfile,
        query: None,
        layer: None,
    });
    rig.slice(Slice::OutputFiles {
        dir: Some("/jobs".into()),
    });
    rig.set(
        EntityPath::Job,
        "/meta/name",
        json!("Broschüre A5, Rückstich"),
    );
    rig.view(select(vec![slot(0, 0, 0)]));
    rig.view(ViewChange::Show {
        layout: l0,
        sheet: 1,
        side: Side::Front,
    });
    // The second sheet, as the overview and the sheet list of a window ask for it.
    rig.slice(Slice::Sheet {
        layout: l0,
        index: 1,
    });
    rig.view(ViewChange::FlipSide);
    rig.view(ViewChange::StepSheet { delta: -1 });
    // A drag on the spine gutter: one step of the history.
    let revision = rig.revision();
    rig.ok(Request::BeginTx {
        doc,
        label: Some(Label::new("history-drag-gutter")),
        if_revision: Some(revision),
    });
    rig.set(layout(0), "/generator/cell/spine", json!("1mm"));
    rig.set(layout(0), "/generator/cell/spine", json!("2mm"));
    rig.ok(Request::CommitTx { doc });
    rig.ok(Request::Undo { doc });
    rig.ok(Request::Redo { doc });
    rig.slice(Slice::History);
    rig.ok(Request::ReplaceLast {
        doc,
        commands: vec![set_property(
            layout(0),
            "/generator/cell/spine",
            json!("3mm"),
        )],
        label: None,
        if_revision: None,
    });
    // The lip of the signature, set from the inspector (panel spec 13.1 test 3).
    rig.set(layout(0), "/generator/cell/lip", json!("3mm"));
    rig.fail(
        Request::Dispatch {
            doc,
            command: set_property(layout(0), "/generator/cell/spine", json!("4mm")),
            if_revision: Some(1),
        },
        "stale",
    );
    // The mark set of the job unpacked into marks of the layout, in one step: the sheet is
    // asked for before and after (the marks stay the same; only their origin changes).
    let set = match Library::builtin().get(&AssetRef {
        kind: AssetKind::MarkSet,
        id: AssetId::new("markset.standard").expect("id"),
    }) {
        Some(Asset::MarkSet(set)) => set.clone(),
        other => panic!("no mark set: {other:?}"),
    };
    rig.slice(Slice::Sheet {
        layout: l0,
        index: 0,
    });
    let revision = rig.revision();
    rig.ok(Request::BeginTx {
        doc,
        label: Some(Label::new("history-unpack-mark-set").arg("name", &set.name)),
        if_revision: Some(revision),
    });
    for (n, def) in (800u128..).zip(&set.marks) {
        rig.command(Command::AddMark {
            layout: l0,
            mark: MarkInstance {
                id: MarkId(id(n)),
                def: def.clone(),
                enabled: true,
                overrides: serde_json::Map::new(),
                piece: 1,
            },
        });
    }
    rig.set(EntityPath::Job, "/mark_sets", json!([]));
    rig.ok(Request::CommitTx { doc });
    rig.slice(Slice::Sheet {
        layout: l0,
        index: 0,
    });
    rig.finish();
}

/// The brochure as a template: 16 placeholders of A5 and no files at all.
fn template_brochure() -> TestJob {
    let mut t = brochure();
    let size = Size::new(mm(A5.0), mm(A5.1));
    for i in 0..t.job.pages.len() {
        t.job.pages[i].kind = PageKind::Placeholder { size };
    }
    t.job.sources = Default::default();
    t.sources.clear();
    named(t, "Vorlage Broschüre A5, 16 Seiten")
}

#[test]
fn template_booklet_16() {
    let t = template_brochure();
    let mut rig = rig(
        "template-booklet-16",
        "Vorlage einer A5-Broschüre mit 16 Platzhalterseiten und ohne Dateien (Ausschießmuster mit n)",
        &t,
    );
    rig.base(first_layout(&t));
    rig.finish();
}

#[test]
fn book_perfect_cover() {
    let t = book();
    let mut rig = rig(
        "book-perfect-cover",
        "Klebebindung, Inhalt 128 Seiten in 16er-Signaturen, Umschlag mit Rückenbreite aus dem Papier",
        &t,
    );
    rig.base(first_layout(&t));
    rig.set(product(), "/quantity", json!(2500));
    rig.set(
        EntityPath::Part { id: part_id() },
        "/paper",
        json!("paper.coated-135"),
    );
    rig.slice(Slice::SignaturePlan);
    rig.finish();
}

#[test]
fn cards_step_repeat() {
    let page = page_id(1);
    let generator = step(
        5,
        3,
        CARD,
        Pattern::SamePage,
        BackPattern::SamePage { page },
    );
    let t = named(
        TestJob::new(2, CARD, 3.0).layout(generator, SHEET, WorkStyle::WorkAndBack),
        "Visitenkarten 85 × 55",
    )
    .quantity(500);
    let mut rig = rig(
        "cards-step-repeat",
        "Visitenkarten 85 × 55 mm im Step-and-Repeat auf SRA3, je eine Seite für Vorder- und Rückseite",
        &t,
    );
    rig.base(first_layout(&t));
    rig.set(layout(0), "/generator/rows", json!(4));
    rig.set(layout(0), "/generator/cols", json!(3));
    rig.view(select(vec![slot(0, 0, 4)]));
    rig.view(ViewChange::SelectSimilar {
        to: Similar::SameRow,
    });
    rig.view(ViewChange::SelectSimilar {
        to: Similar::SameColumn,
    });
    rig.finish();
}

#[test]
fn step_overrides() {
    let overridden = |index: u32, offset: (f64, f64), rotation, hidden| SlotOverride {
        slot: SlotKey {
            side: Side::Front,
            index,
        },
        offset: Point::new(mm(offset.0), mm(offset.1)),
        rotation,
        hidden,
    };
    let mut t = named(
        TestJob::new(1, (90.0, 50.0), 3.0)
            .layout(
                step(2, 2, (90.0, 50.0), Pattern::SamePage, BackPattern::None),
                (320.0, 225.0),
                WorkStyle::Simplex,
            )
            .quantity(100),
        "Step-and-Repeat mit Überschreibungen",
    );
    t.last_layout().overrides = vec![
        overridden(1, (5.0, -3.0), None, false),
        overridden(
            2,
            (0.0, 0.0),
            Some(Rotation::Quadrant(Quadrant::R180)),
            false,
        ),
        overridden(3, (0.0, 0.0), None, true),
    ];
    let mut rig = rig(
        "step-overrides",
        "Step-and-Repeat 2 × 2 mit einem verschobenen, einem gedrehten und einem ausgeblendeten Nutzen",
        &t,
    );
    let (doc, l0) = (rig.doc, layout_id(0));
    rig.base(first_layout(&t));
    rig.view(ViewChange::SelectSimilar {
        to: Similar::Overrides,
    });
    rig.ok(Request::Dispatch {
        doc,
        command: Command::ClearSlotOverrides {
            layout: l0,
            slots: Some(vec![SlotKey {
                side: Side::Front,
                index: 1,
            }]),
        },
        if_revision: None,
    });
    rig.ok(Request::Dispatch {
        doc,
        command: Command::ClearSlotOverrides {
            layout: l0,
            slots: None,
        },
        if_revision: None,
    });
    rig.finish();
}

#[test]
fn nup_2x2_duplex() {
    let mut t = named(
        TestJob::new(24, A5, 3.0).layout(
            nup(2, 2, A5, DuplexMode::DuplexPairs),
            SHEET,
            WorkStyle::WorkAndBack,
        ),
        "A5 vierfach, beidseitig",
    );
    t.last_layout().alignment = spork_model::layout::BlockAlignment::Gripper;
    let mut rig = rig(
        "nup-2x2-duplex",
        "Fortlaufendes 2 × 2 Nutzen, Schön- und Widerdruck, 24 Seiten A5 auf drei Bögen",
        &t,
    );
    rig.base(first_layout(&t));
    rig.set(layout(0), "/sheet/work_style", json!("work_and_turn"));
    rig.view(ViewChange::LastSheet);
    rig.finish();
}

#[test]
fn cut_stack_cards() {
    let t = named(
        TestJob::new(100, (90.0, 50.0), 0.0).layout(cut(4, 3), SHEET, WorkStyle::Simplex),
        "100 Karten im Zusammentragen",
    );
    let mut rig = rig(
        "cut-stack-cards",
        "Cut-and-Stack, 100 Karten auf 4 × 3 Nutzen",
        &t,
    );
    rig.base(first_layout(&t));
    rig.set(layout(0), "/generator/max_stack", json!(10));
    rig.slice(Slice::Imposed { layout: None });
    rig.finish();
}

#[test]
fn gang_mixed() {
    let t = named(
        gang(
            &[
                ((105.0, 74.0), 2, 2_500, 0),
                ((148.0, 105.0), 1, 800, 0),
                ((99.0, 210.0), 2, 1_200, 0),
            ],
            true,
        ),
        "Sammelform mit drei Produkten",
    );
    let mut rig = rig(
        "gang-mixed",
        "Sammelform mit drei Produkten in Blöcken, Schön- und Widerdruck",
        &t,
    );
    rig.base(first_layout(&t));
    rig.set(layout(0), "/generator/items/0/quantity", json!(4000));
    rig.slice(Slice::GangPlans);
    rig.finish();
}

#[test]
fn tiling_poster() {
    let t = named(
        TestJob::new(1, (841.0, 594.0), 3.0).layout(
            Generator::Tiling {
                overlap: mm(10.0),
                glue_edge: Some(spork_geom::Edge::Right),
                tile_order: Axis::Rows,
                tile_size: spork_model::layout::TileSize::Equal,
                labels: true,
                align_marks: true,
            },
            (420.0, 297.0),
            WorkStyle::Simplex,
        ),
        "Plakat A1 auf A3",
    );
    let mut rig = rig(
        "tiling-poster",
        "A1-Plakat in Kacheln auf A3, Klebekante rechts",
        &t,
    );
    rig.base(first_layout(&t));
    rig.set(layout(0), "/generator/overlap", json!("15mm"));
    rig.finish();
}

#[test]
fn manual_free() {
    let quarter = Rotation::Quadrant(Quadrant::R0);
    let mut t = named(
        TestJob::new(4, (90.0, 50.0), 3.0).layout(
            Generator::Manual {
                slots: vec![
                    manual_slot(
                        500,
                        (10.0, 10.0),
                        (90.0, 50.0),
                        quarter,
                        SlotContent::Assigned { index: 0 },
                    ),
                    manual_slot(
                        501,
                        (120.0, 10.0),
                        (50.0, 90.0),
                        Rotation::Quadrant(Quadrant::R90),
                        SlotContent::Assigned { index: 1 },
                    ),
                    manual_slot(
                        502,
                        (20.0, 110.0),
                        (90.0, 50.0),
                        quarter,
                        SlotContent::Assigned { index: 2 },
                    ),
                ],
            },
            (320.0, 225.0),
            WorkStyle::Simplex,
        ),
        "Freie Montage",
    );
    t.last_layout().guides = vec![
        Guide {
            orientation: GuideOrientation::Vertical,
            position: mm(115.0),
            locked: false,
        },
        Guide {
            orientation: GuideOrientation::Horizontal,
            position: mm(70.0),
            locked: false,
        },
    ];
    let mut rig = rig(
        "manual-free",
        "Freie Montage mit drei Nutzen, einem gedrehten, und zwei Hilfslinien",
        &t,
    );
    rig.base(first_layout(&t));
    rig.set(
        layout(0),
        "/generator/slots/1/trim_rect",
        json!({ "x0": "130mm", "y0": "20mm", "x1": "180mm", "y1": "110mm" }),
    );
    rig.set(
        layout(0),
        "/guides",
        json!([
            { "orientation": "vertical", "position": "115mm" },
            { "orientation": "horizontal", "position": "70mm" },
            { "orientation": "vertical", "position": "200mm" }
        ]),
    );
    rig.set(layout(0), "/guides/2/locked", json!(true));
    rig.finish();
}

#[test]
fn folded_flyer_6() {
    let t = flyer();
    let mut rig = rig(
        "folded-flyer-6",
        "Gefalzter Flyer, Wickelfalz mit sechs Seiten, eingebautes Falzschema",
        &t,
    );
    rig.base(first_layout(&t));
    rig.ok(Request::GetAsset {
        reference: AssetRef::new(
            AssetKind::FoldScheme,
            AssetId::new("fold.roll-6").expect("id"),
        ),
    });
    rig.ok(Request::ListAssets {
        kind: AssetKind::FoldScheme,
        query: None,
        layer: None,
    });
    rig.finish();
}

#[test]
fn sig_creep() {
    let generator = signature(
        &f8(),
        Collect::Inserting,
        SignaturePlan::default(),
        open_spine(),
    );
    let mut t = sig_job(32, generator, &[f8()], (700.0, 500.0));
    with_paper(&mut t, 100.0);
    t.last_layout().creep = spork_model::layout::CreepSettings {
        method: CreepMethod::Shift {
            zero_leaf: spork_model::layout::LeafIndex::default(),
        },
        amount: CreepAmount::default(),
    };
    let t = named(t, "Broschüre 32 Seiten mit Schachtelung");
    let mut rig = rig(
        "sig-creep",
        "Signatur mit 32 Seiten und Ausgleich der Schachtelung durch Verschieben",
        &t,
    );
    rig.base(first_layout(&t));
    rig.set(layout(0), "/creep/method", json!({ "kind": "scale" }));
    rig.finish();
}

#[test]
fn sig_auto_plan() {
    let plan = SignaturePlan::Auto {
        schemes: vec![f8().id, f4().id],
        small: spork_model::layout::SmallSignatures::Auto,
        weights: spork_model::layout::PlanWeights::default(),
    };
    let generator = signature(&f16(), Collect::Gathering, plan, StripCellParams::default());
    let t = named(
        sig_job(52, generator, &[f16(), f8(), f4()], (700.0, 500.0))
            .binding(Binding::PerfectBound { milling: mm(3.0) }),
        "Buch 52 Seiten mit Planung",
    );
    let mut rig = rig(
        "sig-auto-plan",
        "Automatische Signaturplanung für 52 Seiten mit Blindseiten",
        &t,
    );
    rig.base(first_layout(&t));
    rig.slice(Slice::SignaturePlan);
    rig.set(
        layout(0),
        "/generator/blanks",
        json!({ "kind": "before_last" }),
    );
    rig.slice(Slice::SignaturePlan);
    rig.finish();
}

#[test]
fn marks_custom() {
    let mut t = named(
        TestJob::new(8, A5, 3.0).layout(
            nup(2, 2, A5, DuplexMode::DuplexPairs),
            (450.0, 640.0),
            WorkStyle::WorkAndBack,
        ),
        "Marken",
    );
    // Crop marks of the library drawn below the content, a switched-off centre mark, a mark
    // whose definition is gone: the groups, the symbols and the states of the list.
    t.last_layout().marks = vec![
        text_mark(700),
        registration_mark(701),
        library_mark(703, "mark.crop", true, &json!({ "stacking": "below" })),
        library_mark(704, "mark.center", false, &json!({})),
    ];
    let t = with_mark_set(t, "markset.offset");
    let mut rig = rig(
        "marks-custom",
        "Layout mit Markensatz Offset und eigenen Marken: Text und Passkreuz, dazu Strichcode",
        &t,
    );
    let (doc, l0) = (rig.doc, layout_id(0));
    rig.base(first_layout(&t));
    rig.ok(Request::Dispatch {
        doc,
        command: Command::AddMark {
            layout: l0,
            mark: barcode_mark(702),
        },
        if_revision: None,
    });
    rig.set(
        EntityPath::Mark {
            layout: l0,
            id: MarkId(id(700)),
        },
        "/overrides",
        json!({ "anchor": { "offset": { "x": "12mm", "y": "6mm" } } }),
    );
    rig.ok(Request::Dispatch {
        doc,
        command: Command::RemoveMark {
            layout: l0,
            id: MarkId(id(701)),
        },
        if_revision: None,
    });
    rig.view(select(vec![SelectionItem::Mark {
        layout: l0,
        id: MarkId(id(702)),
    }]));
    rig.finish();
}

#[test]
fn vdp_tickets() {
    let csv = fixtures_dir().join("mock-session/data/tickets.csv");
    let mut generator = cut(2, 2);
    if let Generator::CutStack { items_per_slot, .. } = &mut generator {
        *items_per_slot = 2;
    }
    let mut t = named(
        TestJob::new(1, (90.0, 50.0), 0.0).layout(generator, SHEET, WorkStyle::Simplex),
        "Nummerierte Eintrittskarten",
    );
    t.job
        .mark_sets
        .push(AssetId::new("markset.digital").expect("id"));
    t.last_layout().variable_data = true;
    t.job.data = Some(spork_model::DataSource::new(
        csv.display().to_string(),
        spork_model::DataFormat::delimited(),
    ));
    let number = json!({
        "id": "mock.number", "name": "Nummer",
        "kind": { "kind": "numbering", "start": 1, "digits": 4, "font": "Inter", "size": "7pt" },
        "anchor": { "kind": "slot", "at": { "kind": "point", "anchor": "top_left" },
                    "offset": { "x": "3mm", "y": "3mm" } },
        "repeat": { "kind": "per_slot" }
    });
    let address = json!({
        "id": "mock.address", "name": "Adresse",
        "kind": { "kind": "text", "template": "{data.Name}\n{data.Ort}", "font": "Inter", "size": "7pt" },
        "anchor": { "kind": "slot", "at": { "kind": "point", "anchor": "left" },
                    "offset": { "x": "3mm", "y": "0mm" } },
        "repeat": { "kind": "per_slot" }
    });
    let code = json!({
        "id": "mock.code", "name": "Code",
        "kind": { "kind": "barcode", "symbology": { "kind": "code128" }, "data": "{record}",
                  "size": { "w": "20mm", "h": "6mm" } },
        "anchor": { "kind": "slot", "at": { "kind": "point", "anchor": "right" },
                    "offset": { "x": "3mm", "y": "0mm" } },
        "repeat": { "kind": "per_slot" }
    });
    t.last_layout().marks = vec![
        inline_mark(700, number, 1),
        inline_mark(701, address, 1),
        inline_mark(702, code, 1),
        inline_mark(
            703,
            json!({
                "id": "mock.number2", "name": "Nummer 2",
                "kind": { "kind": "numbering", "start": 1, "digits": 4, "font": "Inter", "size": "7pt" },
                "anchor": { "kind": "slot", "at": { "kind": "point", "anchor": "top_left" },
                            "offset": { "x": "3mm", "y": "3mm" } },
                "repeat": { "kind": "per_slot" }
            }),
            2,
        ),
    ];
    let mut rig = rig(
        "vdp-tickets",
        "Nummerierte Eintrittskarten im Cut-and-Stack mit Datenquelle (20 Datensätze)",
        &t,
    );
    let doc = rig.doc;
    rig.base(first_layout(&t));
    rig.task(TaskSpec::OpenData { doc });
    rig.ok(Request::GetSlice {
        doc,
        slice: Slice::Records {
            start: 0,
            count: 20,
        },
    });
    rig.slice(Slice::Imposed { layout: None });
    rig.slice(Slice::Issues);
    rig.finish();
}

#[test]
fn spreads_split() {
    let mut t = named(
        TestJob::new(4, A5, 3.0).layout(nup(1, 1, A5, DuplexMode::Off), SHEET, WorkStyle::Simplex),
        "Auftrag mit Doppelseiten",
    );
    // Pages 2 and 3 are delivered as reader spreads.
    let (w, h, b) = (A5.0 * MM, A5.1 * MM, 3.0 * MM);
    let meta = t.sources.values_mut().next().expect("source");
    for page in &mut meta.pages[1..3] {
        let boxes = &mut page.boxes;
        boxes.media = Rect::new(0.0, 0.0, 2.0 * w + 2.0 * b, h + 2.0 * b);
        boxes.bleed = Some(boxes.media);
        boxes.trim = Some(Rect::new(b, b, b + 2.0 * w, b + h));
    }
    let mut rig = rig(
        "spreads-split",
        "Quelle mit zwei Doppelseiten, die in Einzelseiten geteilt werden",
        &t,
    );
    let doc = rig.doc;
    rig.base(first_layout(&t));
    rig.ok(Request::Dispatch {
        doc,
        command: Command::SplitSpreads {
            pages: vec![
                SpreadSplit {
                    page: page_id(1),
                    left: page_id(10),
                    right: page_id(11),
                },
                SpreadSplit {
                    page: page_id(2),
                    left: page_id(12),
                    right: page_id(13),
                },
            ],
        },
        if_revision: None,
    });
    rig.slice(Slice::Pages {
        start: 0,
        count: 1000,
    });
    rig.finish();
}

#[test]
fn issues() {
    // Four A5 pages without bleed, one source with RGB content and low resolution. Seven
    // manual slots ask for 3 mm of bleed: four for these pages, three for the pages added below.
    let slots = (0..7u32)
        .map(|n| {
            let (col, row) = (n % 4, n / 4);
            let mut def = manual_slot(
                500 + u128::from(n),
                (10.0 + 155.0 * f64::from(col), 10.0 + 220.0 * f64::from(row)),
                A5,
                Rotation::Quadrant(Quadrant::R0),
                SlotContent::Assigned { index: n },
            );
            def.bleed = BleedSpec {
                source: BleedSource::Fixed {
                    insets: Insets::uniform(mm(3.0)),
                },
                max: None,
            };
            def
        })
        .collect();
    let mut t = named(
        TestJob::new(4, A5, 0.0).layout(
            Generator::Manual { slots },
            (640.0, 450.0),
            WorkStyle::Simplex,
        ),
        "Auftrag mit Meldungen",
    );
    // A mark whose definition is not in the library: a finding located at the mark.
    t.last_layout().marks = vec![library_mark(710, "mark.gone", true, &json!({}))];
    let t = with_late_back_warning(t);
    let (mut job, mut analyses) = parts(&t);
    let first = job.sources[0].id;
    let page_meta = analyses[0].meta.pages[0].clone();
    // Low effective resolution on pages 2 and 4, RGB on pages 1 and 3.
    let image = |ppi: f64| ImageUse {
        bounds: Rect::new(10.0, 10.0, 300.0, 400.0),
        width_px: 600,
        height_px: 800,
        ppi,
    };
    for (i, page) in analyses[0].meta.pages.iter_mut().take(4).enumerate() {
        page.objects = Some(PageObjects {
            content: Some(Rect::new(10.0, 10.0, 300.0, 400.0)),
            images: if i % 2 == 1 {
                vec![image(99.0)]
            } else {
                vec![image(300.0)]
            },
        });
    }
    analyses[0].report.pages = (0..4)
        .map(|i| PageReport {
            colors: ColorUse {
                families: if i % 2 == 0 {
                    vec![ColorFamily::DeviceRgb]
                } else {
                    vec![ColorFamily::DeviceCmyk]
                },
                spots: Vec::new(),
            },
            ..PageReport::default()
        })
        .collect();
    // A second source whose file is gone, and an RGB photo of unknown resolution.
    let missing = extra_source(&t, 20, "/test/fehlt.pdf", SourceKind::Pdf, 2);
    let mut photo = extra_source(&t, 21, "/test/foto.jpg", SourceKind::Image, 1);
    photo.status = SourceStatus::Ok;
    let mut missing = missing;
    missing.status = SourceStatus::Missing;
    job.sources.push_back(missing);
    job.sources.push_back(photo);
    let mut extra_pages = Vec::new();
    for (n, source, index) in [(100, 20, 0), (101, 20, 1), (102, 21, 0)] {
        extra_pages.push(page_id(n));
        job.pages.push_back(LogicalPage {
            id: page_id(n),
            kind: PageKind::Content {
                source: SourceId(id(source)),
                page_index: index,
            },
            label: None,
            adjust: PageAdjust::default(),
        });
    }
    for page in extra_pages {
        job.products[0].parts[0].pages.push_back(page);
    }
    let mut photo_meta = analyses[0].meta.clone();
    photo_meta.pages = vec![page_meta];
    photo_meta.pages[0].objects = None;
    photo_meta.image = Some(ImageSource {
        format: ImageFormat::Jpeg,
        width_px: 1748,
        height_px: 2480,
        dpi: [300.0, 300.0],
        dpi_from_file: false,
        bits: 8,
        color: ImageColor::Rgb,
        alpha: false,
        icc: false,
    });
    analyses.push(SourceAnalysis {
        version: ANALYSIS_VERSION,
        sha256: job.source(SourceId(id(21))).expect("photo").sha256.clone(),
        size: 1,
        meta: photo_meta,
        report: PreflightReport {
            pages: vec![PageReport {
                colors: ColorUse {
                    families: vec![ColorFamily::DeviceRgb],
                    spots: Vec::new(),
                },
                ..PageReport::default()
            }],
            ..PreflightReport::default()
        },
    });
    assert_eq!(job.sources[0].id, first);
    let mut rig = open(
        "issues",
        "Auftrag mit fehlender Quelle, RGB-Bild, niedriger Auflösung und fehlendem Beschnitt",
        job,
        analyses,
        Options::default(),
    );
    let doc = rig.doc;
    rig.base(first_layout(&t));
    rig.ok(Request::Validate { doc });
    rig.ok(Request::GetSlice {
        doc,
        slice: Slice::Issues,
    });
    rig.ok(Request::CheckSources { doc });
    // The back of the third sheet of the book, where the warning of a slot stands (8.8 no. 2).
    rig.slice(Slice::Sheet {
        layout: layout_id(1),
        index: 2,
    });
    // Where pages with a bleed warning sit: the page list asks once for all pages in view
    // (panel spec 8.4).
    rig.ok(Request::LocatePages {
        doc,
        pages: vec![page_id(0), page_id(102)],
    });
    rig.finish();
}

/// `t` with a second product, a book of 40 pages in two signatures of 16 and one of 8 pages:
/// the third sheet starts a form of its own, and a slot of the back side moved into the gripper
/// margin gives a warning located at the back of sheet 3 (panel spec 13.2, test 8.8 no. 2).
/// The engine locates findings of a form at the first sheet of the form
/// (`docs/specs/engine-backlog.md` E13), so the warning stands on sheet 1 as well.
fn with_late_back_warning(mut t: TestJob) -> TestJob {
    use spork_model::job::ProductKind;
    let (product, part) = t.add_product(1, A5, 3.0, 40);
    if let Some(book) = t.job.products.iter_mut().find(|p| p.id == product) {
        book.kind = ProductKind::Bound;
        book.name = "Buch".into();
    }
    let plan = SignaturePlan::Manual {
        schemes: vec![f16().id, f16().id, f8().id],
    };
    let mut out = t.layout(
        signature(&f16(), Collect::Gathering, plan, StripCellParams::default()),
        (700.0, 500.0),
        WorkStyle::WorkAndBack,
    );
    let layout = out.last_layout();
    layout.name = "Buch".into();
    layout.parts = vec![part];
    layout.sheet.grain = Grain::Short;
    layout.sheet.gripper = mm(15.0);
    layout.overrides = vec![SlotOverride {
        slot: SlotKey {
            side: Side::Back,
            index: 0,
        },
        offset: Point::new(Length::ZERO, mm(-40.0)),
        rotation: None,
        hidden: false,
    }];
    for scheme in [f16(), f8()] {
        out.library.fold_schemes.insert(scheme.id.clone(), scheme);
    }
    out
}

/// The sheets of `large-500-sheets` the engine reports a finding on (positions from 1).
const FLAGGED_SHEETS: [u32; 3] = [3, 217, 497];

/// A mark set with one text mark that is shown on the sheets of [`FLAGGED_SHEETS`] only and lies
/// outside the printable area there: the engine reports `W_MARK_CLIPPED` once for each of those
/// sheets, located at the sheet (a finding of a mark set is located at the sheet it was found
/// on, a finding of a mark of the layout at the mark).
fn flagged_sheets_set() -> MarkSet {
    let kind = json!({
        "kind": "text", "template": "Hinweis", "font": "Inter", "size": "6pt",
        "align": "left", "wrap": false, "fit": "none"
    });
    let mut def = printable_mark(
        "mock.flagged-sheet",
        "Hinweis auf einzelnen Bögen",
        &kind,
        "top_left",
        ("-60mm", "2mm"),
    );
    let condition = FLAGGED_SHEETS
        .iter()
        .map(|n| format!("sheet.index == {n}"))
        .collect::<Vec<_>>()
        .join(" or ");
    def["visibility"]["condition"] = json!(condition);
    MarkSet {
        id: AssetId::new("mock.flagged-sheets").expect("id"),
        name: "Hinweise auf einzelnen Bögen".into(),
        marks: vec![MarkDefRef::Inline {
            def: Box::new(serde_json::from_value(def).expect("mark definition")),
        }],
    }
}

#[test]
fn large_500_sheets() {
    let mut t = named(
        TestJob::new(2000, A5, 3.0).layout(
            nup(2, 2, A5, DuplexMode::Off),
            SHEET,
            WorkStyle::Simplex,
        ),
        "Großer Auftrag, 500 Bögen",
    );
    // Findings on three of the 500 sheets, for the sheet strip and the list of findings.
    let set = flagged_sheets_set();
    t.job.mark_sets.push(set.id.clone());
    t.library.mark_sets.insert(set.id.clone(), set);
    let mut rig = rig(
        "large-500-sheets",
        "2000 Seiten fortlaufend 2 × 2 einseitig, 500 Bögen mit Meldungen auf den Bögen 3, 217 und 497; nur Bogenliste und drei Bögen",
        &t,
    );
    let (doc, l0) = (rig.doc, layout_id(0));
    // The whole job and a thousand pages would not fit a fixture of reasonable size: the base
    // script asks for the first 60 pages, the sheet list stands for the outlines.
    rig.base_sized(first_layout(&t), false, 60);
    for start in [1000, 1940] {
        rig.ok(Request::GetSlice {
            doc,
            slice: Slice::Pages { start, count: 60 },
        });
    }
    for index in [250, 499] {
        rig.ok(Request::GetSlice {
            doc,
            slice: Slice::Sheet { layout: l0, index },
        });
    }
    rig.finish();
}

#[test]
fn duplex_registration() {
    let mut t = named(
        TestJob::new(8, CARD, 3.0).layout(
            step(
                3,
                3,
                CARD,
                Pattern::Sequence { copies_per_page: 1 },
                BackPattern::DuplexPairs,
            ),
            SHEET,
            WorkStyle::WorkAndBack,
        ),
        "Digitaler Duplexauftrag",
    );
    t.last_layout().sheet.press = Some(AssetId::new("press.digital-32x45").expect("id"));
    let mut rig = rig(
        "duplex-registration",
        "Digitaler Duplexauftrag mit Passerkorrektur der Rückseite",
        &t,
    );
    rig.base(first_layout(&t));
    rig.set(
        layout(0),
        "/sheet/back_registration",
        json!({
            "dx": "0.4mm", "dy": "-0.3mm", "rotation": 0.05,
            "scale_x": 1.0005, "scale_y": 1.0, "shear": 0.0
        }),
    );
    rig.finish();
}

#[test]
fn read_only() {
    let t = brochure();
    let (job, analyses) = parts(&t);
    let mut rig = open(
        "read-only",
        "Die Broschüre schreibgeschützt geöffnet: Ändern, Rückgängig und Speichern scheitern mit read-only",
        job,
        analyses,
        Options {
            read_only: true,
            ..Options::default()
        },
    );
    let doc = rig.doc;
    rig.base(first_layout(&t));
    rig.ok(Request::ListDocuments);
    rig.fail(
        Request::Dispatch {
            doc,
            command: set_property(layout(0), "/generator/cell/spine", json!("4mm")),
            if_revision: None,
        },
        "read-only",
    );
    rig.fail(Request::Undo { doc }, "read-only");
    rig.fail(Request::Save { doc, force: false }, "read-only");
    rig.finish();
}

#[test]
fn export() {
    let t = brochure();
    let (job, analyses) = parts(&t);
    let mut rig = open(
        "export",
        "Die Broschüre mit Ausgabe, Datenexport (JDF) und Leseprobe; die Arbeit macht eine Attrappe",
        job,
        analyses,
        Options {
            workers: Some(Arc::new(FakeWorkers)),
            ..Options::default()
        },
    );
    let doc = rig.doc;
    rig.base(first_layout(&t));
    // The panel Ausgabe (panels-domain 11): the profiles, the profile in use and the file list,
    // without a folder (the job has no file) and with the folder chosen.
    rig.ok(Request::ListAssets {
        kind: AssetKind::OutputProfile,
        query: None,
        layer: None,
    });
    rig.ok(Request::GetAsset {
        reference: AssetRef::new(
            AssetKind::OutputProfile,
            AssetId::new("output.pdf-x4").expect("id"),
        ),
    });
    rig.slice(Slice::OutputFiles { dir: None });
    rig.slice(Slice::OutputFiles {
        dir: Some("/export/ausgabe".into()),
    });
    rig.task(TaskSpec::Export {
        doc,
        profile: None,
        dir: Some("/export/ausgabe".into()),
        on_conflict: None,
    });
    rig.task(TaskSpec::ExportData {
        doc,
        formats: vec![DataExport::Jdf],
        dir: "/export/auftrag.jdf".into(),
    });
    rig.task(TaskSpec::ExportProof {
        doc,
        proof: Proof::Reader,
        file: "/export/leseprobe.pdf".into(),
    });
    rig.ok(Request::ListTasks);
    rig.finish();
}

#[test]
fn suggestions() {
    // Quick start: a flyer without a layout. The planning chooses among the presses, papers
    // and sheet formats of the library; the part names its paper.
    let mut t = named(TestJob::new(2, A5, 3.0).quantity(2000), "Flyer ohne Layout");
    t.job.products[0].kind = spork_model::job::ProductKind::Flat;
    t.job.products[0].parts[0].paper = Some(AssetId::new("paper.coated-135").expect("id"));
    t.job.products[0].parts[0].colors = Some(spork_model::job::ColorIntent { front: 4, back: 4 });
    assert!(t.job.layouts.is_empty());
    let request = SuggestRequest::new(part_id(), layout_id(9));
    let (job, analyses) = parts(&t);
    let options = || Options {
        workers: Some(Arc::new(FakeWorkers)),
        ..Options::default()
    };
    // The first suggestion, from a session of its own.
    let mut scratch = open("suggestions", "", job.clone(), analyses.clone(), options());
    let doc = scratch.doc;
    scratch.task(TaskSpec::Suggest {
        doc,
        request: Box::new(request.clone()),
    });
    let rec = scratch.rec.finish();
    let outcome = rec
        .exchanges
        .iter()
        .flat_map(|e| &e.events)
        .find_map(|e| match e {
            Event::TaskFinished { outcome, .. } => Some(outcome.clone()),
            _ => None,
        })
        .expect("the task finished");
    let TaskOutcome::Done {
        result: Some(result),
        ..
    } = outcome
    else {
        panic!("{outcome:?}");
    };
    let suggestions: Suggestions = serde_json::from_value(result).expect("suggestions");
    let list = suggestions.list;
    let first = list.first().cloned().expect("a suggestion");

    let mut rig = open(
        "suggestions",
        "Flyer ohne Layout: Vorschläge der Auto-Planung aus der Bibliothek, Bogen jeder Karte und Übernahme des ersten",
        job,
        analyses,
        options(),
    );
    rig.base(first_layout(&t));
    rig.task(TaskSpec::Suggest {
        doc,
        request: Box::new(request),
    });
    // The sheet of every card (spec 10.3), in the order of the list.
    for suggestion in list {
        rig.ok(Request::PreviewSuggestion {
            doc,
            suggestion: Box::new(suggestion),
        });
    }
    rig.ok(Request::Dispatch {
        doc,
        command: Command::ApplySuggestion {
            suggestion: Box::new(first),
        },
        if_revision: None,
    });
    rig.slice(Slice::Imposed { layout: None });
    rig.finish();
}

#[test]
fn library() {
    let user = tempfile::tempdir().expect("temporary folder");
    let library = Library::load(&LibraryDirs {
        team: Vec::new(),
        user: Some(user.path().to_path_buf()),
    });
    let t = named(
        TestJob::new(4, A5, 3.0).layout(nup(2, 2, A5, DuplexMode::Off), SHEET, WorkStyle::Simplex),
        "Auftrag für die Bibliothek",
    );
    let (job, analyses) = parts(&t);
    let mut rig = open(
        "library",
        "Bibliothek: Suchen, Lesen, Speichern und Löschen im Benutzerordner, Vorlagen",
        job,
        analyses,
        Options {
            library: Some(library),
            ..Options::default()
        },
    );
    rig.folders.push(user.path().to_path_buf());
    rig._dirs.push(user);
    let doc = rig.doc;
    rig.base(first_layout(&t));
    let paper = |id: &str| AssetRef::new(AssetKind::Paper, AssetId::new(id).expect("id"));
    rig.ok(Request::ListAssets {
        kind: AssetKind::Paper,
        query: Some("COATED-135".into()),
        layer: None,
    });
    let Response::Asset { asset, .. } = rig.ok(Request::GetAsset {
        reference: paper("paper.coated-135"),
    }) else {
        panic!("no asset");
    };
    let mut own = serde_json::to_value(&*asset).expect("asset");
    own["paper"]["name"] = "Mein Bilderdruck 135 g/m²".into();
    let own: Asset = serde_json::from_value(own).expect("asset");
    rig.ok(Request::SaveAsset {
        asset: Box::new(own),
        layer: LibraryLayer::User,
    });
    rig.ok(Request::ListAssets {
        kind: AssetKind::Paper,
        query: Some("coated-135".into()),
        layer: None,
    });
    // The whole lists the library panel asks for: the user copy of the paper hides the
    // built-in one, which the list still holds; the press is read for applying it.
    rig.ok(Request::ListAssets {
        kind: AssetKind::Paper,
        query: None,
        layer: None,
    });
    rig.ok(Request::ListAssets {
        kind: AssetKind::Press,
        query: None,
        layer: None,
    });
    rig.ok(Request::GetAsset {
        reference: AssetRef::new(
            AssetKind::Press,
            AssetId::new("press.offset-50x70").expect("id"),
        ),
    });
    rig.fail(
        Request::DeleteAsset {
            reference: paper("paper.coated-135"),
            layer: LibraryLayer::Builtin,
        },
        "read-only",
    );
    rig.ok(Request::DeleteAsset {
        reference: paper("paper.coated-135"),
        layer: LibraryLayer::User,
    });
    rig.fail(
        Request::GetAsset {
            reference: paper("paper.gibt-es-nicht"),
        },
        "no-such-asset",
    );
    rig.ok(Request::SaveTemplate {
        doc,
        id: AssetId::new("template.mock-vierfach").expect("id"),
        name: "Vierfach einseitig".into(),
        parameters: Vec::new(),
        layer: LibraryLayer::User,
    });
    rig.ok(Request::ListTemplates);
    rig.finish();
}
