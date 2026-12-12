// SPDX-License-Identifier: GPL-3.0-or-later

//! Canvas budgets (plan 9.4, spec `ui/canvas` 13 and 15 test 18): panning and zooming a sheet of
//! 64 slots (8 × 8) with 200 marks, every overlay on and page images on the screen, at 60 frames
//! a second (a frame takes 16 ms at most), and a change of the job on the screen within 50 ms
//! of the `dispatch` that made it.
//!
//! A measurement, not a test: `cargo bench -p spork-app --bench canvas --profile measure`. It
//! draws the whole shell (title bar, rows, header line, rulers, canvas, status bar) at 1440 × 900
//! points in an `egui_kittest` harness and takes the time of a frame as the time of
//! `Harness::step` plus the tessellation of its shapes: the work the CPU does for a frame. What
//! the GPU does is not in it; the runners have none (plan 9.5). The page images come from
//! workers that answer with plain tiles, so the tile service, its queues and the upload of the
//! textures are in the figures, the rendering of a PDF is not.
//!
//! * **Pan:** 2 s at 60 frames a second (120 frames) of mouse wheel over the sheet.
//! * **Zoom:** from 25 % to 400 % with pinch events, 120 frames.
//! * **Overview scroll:** the overview of `large-500-sheets` scrolled to its end with the mouse
//!   wheel (spec 15 test 2); the run ends when the last sheet was asked for, and a run that did
//!   not get there fails.
//! * **Dispatch to frame:** 30 times a `dispatch` goes to a session that answers it as the real
//!   one does (the answer, `imposed_changed`, the new sheet when it is asked for), and the time
//!   runs until the frame that shows the sheet of the new revision (`CanvasStatus::sheet_revision`).
//!
//! The figures are the median and the 95th percentile (the largest frame is printed, not judged:
//! on a shared runner one frame is a matter of luck). The budgets: median of a frame ≤ 16 ms,
//! 95th percentile ≤ 16 ms plus the 20 % that plan 9.4 allows; dispatch to frame < 50 ms at the
//! 95th percentile. A figure over its budget ends the program with a failure, which fails the CI
//! step (`.github/workflows/ci.yml`).

#[path = "../tests/common/mod.rs"]
mod common;

use std::collections::VecDeque;
use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use egui::{Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, Pos2, TouchPhase, vec2};
use egui_kittest::Harness;
use spork_app::canvas::{Overlays, Preset, Render};
use spork_app::commands::invocation::Invocation;
use spork_app::commands::keymap::Os;
use spork_app::design;
use spork_app::render::pool::{Backend, Process, ProcessError};
use spork_app::session::Connection;
use spork_app::shell::chrome::Shell;
use spork_app::texts::Texts;
use spork_geom::{Length, Point, Quadrant, Rect, Size, Transform};
use spork_i18n::Lang;
use spork_model::common::Count;
use spork_model::imposed::{
    Label, LabelKind, MarkGeom, MarkOrigin, Path as DrawPath, PathSeg, PlacedMark, Stroke,
};
use spork_model::layout::SheetSizeSpec;
use spork_model::marks::MarkColor;
use spork_model::{AssetId, Generator, ImposedSheet};
use spork_render::{DocId as RenderDoc, Image};
use spork_session::{
    Event as SessionEvent, Message, MockSession, Recording, Request, RequestId, Response,
    SessionClient, Slice, SliceData,
};

const WINDOW: [f32; 2] = [1440.0, 900.0];
const COLS: u32 = 8;
const ROWS: u32 = 8;
const MARKS: u32 = 200;
/// Slot of the generated sheet: 60 × 40 mm on a sheet of 520 × 720 mm.
const SLOT_MM: (f64, f64) = (60.0, 40.0);
const SHEET_MM: (f64, f64) = (520.0, 720.0);
const MM: f64 = 72.0 / 25.4;

const PAN_FRAMES: usize = 120;
const ZOOM_FRAMES: usize = 120;
const DISPATCHES: usize = 30;
/// The most frames of the overview scroll (the end of 500 sheets is reached long before).
const OVERVIEW_FRAMES: usize = 600;

/// Plan 9.4: 60 frames a second.
const FRAME_BUDGET: Duration = Duration::from_millis(16);
/// The regression plan 9.4 allows on a budget.
const SLACK: f64 = 1.2;
/// Spec `canvas.md` 13: from `dispatch` to the frame with the new revision.
const RESULT_BUDGET: Duration = Duration::from_millis(50);

// --- the sheet ---------------------------------------------------------------------------------

/// A sheet of 8 × 8 slots with 200 crop marks, labels and cut lines, made from the first slot of a
/// recorded sheet: the same slot, moved and numbered.
fn grid(template: &ImposedSheet) -> ImposedSheet {
    let mut sheet = template.clone();
    let (sw, sh) = (SLOT_MM.0 * MM, SLOT_MM.1 * MM);
    let (pw, ph) = (SHEET_MM.0 * MM, SHEET_MM.1 * MM);
    let (fw, fh) = (f64::from(COLS) * sw, f64::from(ROWS) * sh);
    let (x0, y0) = ((pw - fw) / 2.0, (ph - fh) / 2.0);
    sheet.paper_rect = Rect::new(0.0, 0.0, pw, ph);
    sheet.printable_rect = sheet.paper_rect;
    sheet.plate_rect = None;
    sheet.form_rect = Some(Rect::new(x0, y0, x0 + fw, y0 + fh));
    sheet.yield_per_sheet = COLS * ROWS;

    let first = template.front.placements[0].clone();
    let label = template.front.labels.first().cloned().unwrap_or(Label {
        text: String::new(),
        at: Point::ORIGIN,
        rotation: Quadrant::R0,
        kind: LabelKind::Slot,
    });
    let surface = &mut sheet.front;
    surface.placements.clear();
    surface.labels.clear();
    surface.cut_lines.clear();
    surface.marks.clear();
    for row in 0..ROWS {
        for col in 0..COLS {
            let index = row * COLS + col;
            let left = x0 + f64::from(col) * sw;
            let top = y0 + fh - f64::from(row) * sh;
            let trim = Rect::new(left, top - sh, left + sw, top);
            let mut placement = first.clone();
            placement.slot.index = index;
            placement.folio = Some(index + 1);
            placement.trim_rect = trim;
            placement.clip = DrawPath::rect(trim);
            placement.ctm = Transform::new(1.0, 0.0, 0.0, 1.0, left, top - sh);
            surface.placements.push(placement);
            surface.labels.push(Label {
                text: (index + 1).to_string(),
                at: Point::new(left + sw / 2.0, top - sh / 2.0),
                ..label.clone()
            });
        }
    }
    for i in 0..=COLS {
        let x = x0 + f64::from(i) * sw;
        surface.cut_lines.push(spork_model::imposed::Line {
            from: Point::new(x, y0),
            to: Point::new(x, y0 + fh),
        });
    }
    for i in 0..=ROWS {
        let y = y0 + f64::from(i) * sh;
        surface.cut_lines.push(spork_model::imposed::Line {
            from: Point::new(x0, y),
            to: Point::new(x0 + fw, y),
        });
    }
    // Crop marks at the four corners of the first 50 slots: 200 marks.
    let reach = 8.0;
    for n in 0..MARKS {
        let slot = &surface.placements[(n / 4) as usize].trim_rect;
        let (x, dx) = if n % 2 == 0 {
            (slot.x0, -1.0)
        } else {
            (slot.x1, 1.0)
        };
        let (y, dy) = if n % 4 < 2 {
            (slot.y0, -1.0)
        } else {
            (slot.y1, 1.0)
        };
        let path = DrawPath(vec![
            PathSeg::MoveTo {
                to: Point::new(x + dx * reach, y),
            },
            PathSeg::LineTo {
                to: Point::new(x + dx * 2.0, y),
            },
            PathSeg::MoveTo {
                to: Point::new(x, y + dy * reach),
            },
            PathSeg::LineTo {
                to: Point::new(x, y + dy * 2.0),
            },
        ]);
        surface.marks.push(PlacedMark {
            origin: MarkOrigin::Set {
                set: AssetId::new("markset.offset").expect("an id"),
                index: n,
            },
            layer: None,
            overprint: false,
            above_content: true,
            knockout: None,
            clip: None,
            geom: MarkGeom::Path {
                path,
                stroke: Some(Stroke {
                    width: 0.25,
                    dash: Vec::new(),
                }),
                fill: false,
                color: MarkColor::Registration { tint: 1.0 },
            },
            variable: false,
            crop: true,
            bounds: Some(Rect::new(
                x.min(x + dx * reach),
                y.min(y + dy * reach),
                x.max(x + dx * reach),
                y.max(y + dy * reach),
            )),
        });
    }
    sheet.back = None;
    sheet
}

/// The recording of a job whose first layout is the grid.
struct Generated {
    recording: Recording,
    sheet: ImposedSheet,
    layout: spork_model::LayoutId,
    dispatch: Request,
}

fn generated() -> Generated {
    let mut recording = common::recording("cards-step-repeat", &[common::booklet_document()]);
    let patch_layout = |layout: &mut spork_model::Layout| {
        layout.sheet.sheet_size = SheetSizeSpec::Fixed {
            size: Size::new(Length::mm(SHEET_MM.0), Length::mm(SHEET_MM.1)),
        };
        if let Generator::StepRepeat {
            rows,
            cols,
            slot_size,
            ..
        } = &mut layout.generator
        {
            *rows = Count::Fixed(ROWS);
            *cols = Count::Fixed(COLS);
            *slot_size = Size::new(Length::mm(SLOT_MM.0), Length::mm(SLOT_MM.1));
        }
    };
    let mut sheet = None;
    let mut layout_id = None;
    let mut dispatch = None;
    for exchange in &mut recording.exchanges {
        if dispatch.is_none() && matches!(exchange.request, Request::Dispatch { .. }) {
            dispatch = Some(exchange.request.clone());
        }
        let Ok(Response::Slice { data, .. }) = &mut exchange.result else {
            continue;
        };
        match data {
            SliceData::Job { job } => {
                let mut layouts = job.layouts.clone();
                for layout in &mut layouts {
                    patch_layout(layout);
                }
                job.layouts = layouts;
            }
            SliceData::Layout { layout } => {
                patch_layout(layout);
                layout_id = Some(layout.id);
            }
            SliceData::Sheet {
                sheet: placed,
                issues,
            } if sheet.is_none() => {
                **placed = grid(placed);
                issues.clear();
                sheet = Some((**placed).clone());
            }
            SliceData::Imposed { sheets } => {
                for summary in sheets {
                    summary.paper_rect = Rect::new(0.0, 0.0, SHEET_MM.0 * MM, SHEET_MM.1 * MM);
                    summary.plate_rect = None;
                    summary.yield_per_sheet = COLS * ROWS;
                    summary.back = false;
                }
            }
            _ => {}
        }
    }
    Generated {
        recording,
        sheet: sheet.expect("a sheet in the recording"),
        layout: layout_id.expect("a layout in the recording"),
        dispatch: dispatch.expect("a dispatch in the recording"),
    }
}

// --- the session -------------------------------------------------------------------------------

/// The recorded session, except that a change of the job is answered as the real session does it
/// and the sheet that is asked for afterwards has the new revision.
struct Bench {
    inner: MockSession,
    queue: Mutex<VecDeque<Message>>,
    next: AtomicU64,
    revision: AtomicU64,
    sheet: ImposedSheet,
    layout: spork_model::LayoutId,
}

impl Bench {
    fn push(&self, message: Message) {
        self.queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(message);
    }

    fn id(&self) -> RequestId {
        RequestId(self.next.fetch_add(1, Ordering::SeqCst))
    }
}

impl SessionClient for Bench {
    fn request(&self, request: Request) -> RequestId {
        match request {
            Request::Dispatch { doc, .. } => {
                let revision = self.revision.fetch_add(1, Ordering::SeqCst) + 1;
                let id = self.id();
                self.push(Message::Response {
                    id,
                    result: Ok(Response::Done { revision }),
                });
                self.push(Message::Event {
                    event: SessionEvent::ImposedChanged {
                        doc,
                        revision,
                        layouts: vec![self.layout],
                        sheets: 1,
                    },
                });
                id
            }
            Request::GetSlice {
                slice: Slice::Sheet { .. },
                ..
            } if self.revision.load(Ordering::SeqCst) > 1 => {
                let id = self.id();
                self.push(Message::Response {
                    id,
                    result: Ok(Response::Slice {
                        revision: self.revision.load(Ordering::SeqCst),
                        data: SliceData::Sheet {
                            sheet: Box::new(self.sheet.clone()),
                            issues: Vec::new(),
                        },
                    }),
                });
                id
            }
            other => self.inner.request(other),
        }
    }

    fn try_recv(&self) -> Option<Message> {
        let own = self
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front();
        own.or_else(|| self.inner.try_recv())
    }
}

// --- page images -------------------------------------------------------------------------------

/// Workers that answer every tile with a plain one, so the service has real work (queues, cache,
/// textures) but no PDF is rendered.
struct Plain;

impl Backend for Plain {
    fn start(&self) -> Result<Box<dyn Process>, String> {
        Ok(Box::new(PlainProcess))
    }
}

struct PlainProcess;

fn solid(width: u32, height: u32) -> Image {
    let rgba = [236, 233, 226, 255].repeat(width as usize * height as usize);
    Image {
        width,
        height,
        rgba,
    }
}

impl Process for PlainProcess {
    fn open(&mut self, _: &Path, _: Option<&str>) -> Result<RenderDoc, ProcessError> {
        Ok(RenderDoc(2))
    }

    fn whole(&mut self, _: RenderDoc, _: u32, edge: u32) -> Result<Image, ProcessError> {
        Ok(solid(edge.min(256), edge.min(256) * 7 / 5))
    }

    fn tile(
        &mut self,
        _: RenderDoc,
        _: u32,
        edge: u32,
        _: u32,
        _: u32,
    ) -> Result<(Image, (u32, u32)), ProcessError> {
        Ok((solid(512, 512), (edge, edge * 7 / 5)))
    }

    fn close(&mut self, _: RenderDoc) -> Result<(), ProcessError> {
        Ok(())
    }
}

// --- the measurement ---------------------------------------------------------------------------

struct Rig {
    harness: Harness<'static, Shell>,
    dispatch: Request,
    _cache: tempfile::TempDir,
}

fn shell(session: Box<dyn SessionClient + Send>) -> (Harness<'static, Shell>, tempfile::TempDir) {
    let mut connection = Connection::new(session, Instant::now());
    connection.bootstrap();
    let cache = tempfile::tempdir().expect("a folder for the page images");
    let mut shell = Shell::new(connection, Texts::new(Lang::En), None, Os::Linux);
    shell.set_render(Render {
        backend: Some(Arc::new(Plain)),
        cache_dir: cache.path().to_path_buf(),
    });
    let harness = Harness::builder()
        .with_size(vec2(WINDOW[0], WINDOW[1]))
        .with_context_setup(design::fonts::install)
        .build_ui_state(|ui, shell: &mut Shell| shell.ui(ui, &mut |_, _| {}), shell);
    (harness, cache)
}

fn rig() -> Rig {
    let Generated {
        recording,
        sheet,
        layout,
        dispatch,
    } = generated();
    let session = Bench {
        inner: MockSession::new(recording),
        queue: Mutex::new(VecDeque::new()),
        next: AtomicU64::new(1_000_000),
        revision: AtomicU64::new(1),
        sheet,
        layout,
    };
    let (harness, cache) = shell(Box::new(session));
    Rig {
        harness,
        dispatch,
        _cache: cache,
    }
}

/// One frame: what the CPU does for it, the tessellation of the shapes included.
fn frame(h: &mut Harness<'static, Shell>) -> Duration {
    let started = Instant::now();
    h.step();
    let step = started.elapsed();
    // The clone of the shapes is the harness's, not the application's: it is not timed.
    let shapes = h.output().shapes.clone();
    let ppp = h.ctx.pixels_per_point();
    let started = Instant::now();
    let meshes = h.ctx.tessellate(shapes, ppp);
    std::hint::black_box(&meshes);
    step + started.elapsed()
}

fn percentile(sorted: &[Duration], p: f64) -> Duration {
    let at = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[at.min(sorted.len() - 1)]
}

struct Figures {
    name: &'static str,
    median: Duration,
    p95: Duration,
    max: Duration,
}

fn figures(name: &'static str, mut times: Vec<Duration>) -> Figures {
    times.sort();
    Figures {
        name,
        median: percentile(&times, 0.5),
        p95: percentile(&times, 0.95),
        max: *times.last().expect("a frame"),
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// Frames until the page images and the first scenes are there.
fn warm_up(h: &mut Harness<'static, Shell>) {
    // The window of the document is there after a few frames; it starts with the standard
    // overlays, and the budgets are for all of them (grid, grain, creep and the rest).
    for _ in 0..10 {
        h.step();
        std::thread::sleep(Duration::from_millis(4));
    }
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::new("view.overlay_preset.all"));
    for _ in 0..50 {
        h.step();
        std::thread::sleep(Duration::from_millis(4));
    }
    assert!(
        h.state().canvas.zoom.is_some(),
        "the canvas did not draw the sheet"
    );
    // The budgets are for the heaviest sheet: a window that shows less would be a lighter run.
    assert_eq!(
        h.state().canvas.view.overlays,
        Overlays::preset(Preset::All),
        "the window does not show every overlay"
    );
}

fn over_sheet() -> Pos2 {
    Pos2::new(WINDOW[0] / 2.0, WINDOW[1] / 2.0)
}

fn pan(h: &mut Harness<'static, Shell>) -> Vec<Duration> {
    h.hover_at(over_sheet());
    h.step();
    (0..PAN_FRAMES)
        .map(|i| {
            // Along a square of 30 frames to a side: right, down, left, up.
            let (dx, dy) = match (i / 30) % 4 {
                0 => (8.0, 0.0),
                1 => (0.0, 8.0),
                2 => (-8.0, 0.0),
                _ => (0.0, -8.0),
            };
            h.event(Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(dx, dy),
                phase: TouchPhase::Move,
                source: MouseWheelSource::Wheel,
                modifiers: Modifiers::NONE,
            });
            frame(h)
        })
        .collect()
}

fn zoom(h: &mut Harness<'static, Shell>) -> Vec<Duration> {
    h.hover_at(over_sheet());
    let zoom_of = |h: &Harness<'static, Shell>| h.state().canvas.zoom.expect("a zoom");
    // To 25 % first, unmeasured.
    for _ in 0..400 {
        if zoom_of(h) >= 0.25 {
            break;
        }
        h.event(Event::Zoom(1.05));
        h.step();
    }
    // 25 % to 400 % is a factor of 16.
    let factor = 16f32.powf(1.0 / ZOOM_FRAMES as f32);
    let mut times = Vec::new();
    for _ in 0..ZOOM_FRAMES {
        h.event(Event::Zoom(factor));
        times.push(frame(h));
    }
    println!(
        "  zoom reached {:.0} % (from 25 %)",
        f64::from(zoom_of(h)) * 100.0
    );
    times
}

fn results(rig: &mut Rig) -> Vec<Duration> {
    let Rig {
        harness: h,
        dispatch,
        ..
    } = rig;
    (0..DISPATCHES)
        .map(|_| {
            let shown = h
                .state()
                .canvas
                .sheet_revision
                .expect("a sheet on the screen");
            let started = Instant::now();
            h.state_mut().connection.send(dispatch.clone());
            loop {
                frame(h);
                if h.state().canvas.sheet_revision.is_some_and(|r| r > shown) {
                    break;
                }
                assert!(
                    started.elapsed() < Duration::from_secs(5),
                    "the new revision never came to the screen"
                );
            }
            started.elapsed()
        })
        .collect()
}

/// The overview measurement's session: the recording as it is, noting the highest sheet asked for.
struct Overview {
    inner: MockSession,
    highest: Arc<AtomicU64>,
}

impl SessionClient for Overview {
    fn request(&self, request: Request) -> RequestId {
        if let Request::GetSlice {
            slice: Slice::Sheet { index, .. },
            ..
        } = &request
        {
            self.highest.fetch_max(u64::from(*index), Ordering::SeqCst);
        }
        self.inner.request(request)
    }

    fn try_recv(&self) -> Option<Message> {
        self.inner.try_recv()
    }
}

/// The overview of `large-500-sheets` scrolled to its end (spec 15 test 2): the frames of a fast
/// scroll, 400 points a frame, until the last sheet was asked for. Returns the frames and the
/// highest sheet asked for.
fn overview() -> (Vec<Duration>, u64) {
    let highest = Arc::new(AtomicU64::new(0));
    let session = Overview {
        inner: MockSession::new(common::recording(
            "large-500-sheets",
            &[common::booklet_document()],
        )),
        highest: Arc::clone(&highest),
    };
    let (mut h, _cache) = shell(Box::new(session));
    for _ in 0..30 {
        h.step();
        std::thread::sleep(Duration::from_millis(4));
    }
    h.key_press(Key::Num2);
    for _ in 0..30 {
        h.step();
        std::thread::sleep(Duration::from_millis(4));
    }
    h.hover_at(over_sheet());
    h.step();
    let mut frames = Vec::new();
    while highest.load(Ordering::SeqCst) < 499 && frames.len() < OVERVIEW_FRAMES {
        h.event(Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, -400.0),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        });
        frames.push(frame(&mut h));
    }
    (frames, highest.load(Ordering::SeqCst))
}

fn report(f: &Figures, budget: Duration, p95_budget: Duration) -> bool {
    let ok = f.median <= budget && f.p95 <= p95_budget;
    println!(
        "{:<22} median {:6.2} ms   p95 {:6.2} ms   max {:6.2} ms   (budget {:.1} ms, p95 {:.1} ms) {}",
        f.name,
        ms(f.median),
        ms(f.p95),
        ms(f.max),
        ms(budget),
        ms(p95_budget),
        if ok { "ok" } else { "OVER BUDGET" }
    );
    ok
}

fn main() -> ExitCode {
    // `cargo bench` passes `--bench`; a test run of the bench targets passes nothing we need.
    let mut rig = rig();
    println!(
        "canvas: {ROWS} x {COLS} slots, {MARKS} marks, all overlays, window {}x{}",
        WINDOW[0], WINDOW[1]
    );
    warm_up(&mut rig.harness);
    let slack = |d: Duration| d.mul_f64(SLACK);
    let pan = figures("pan (2 s)", pan(&mut rig.harness));
    let zoom = figures("zoom (25 % to 400 %)", zoom(&mut rig.harness));
    let result = figures("dispatch to frame", results(&mut rig));
    drop(rig);
    let (frames, highest) = overview();
    let scroll = figures("overview scroll (500 sheets)", frames);
    let reached = highest >= 499;
    if !reached {
        eprintln!("canvas: the overview scroll asked for sheet {highest} at most, not for 499");
    }
    let ok = [
        report(&pan, FRAME_BUDGET, slack(FRAME_BUDGET)),
        report(&zoom, FRAME_BUDGET, slack(FRAME_BUDGET)),
        // Median and 95th percentile of the time to the new frame stay under 50 ms.
        report(&result, RESULT_BUDGET, RESULT_BUDGET),
        report(&scroll, FRAME_BUDGET, slack(FRAME_BUDGET)),
        reached,
    ];
    println!(
        "canvas,{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3}",
        ms(pan.median),
        ms(pan.p95),
        ms(zoom.median),
        ms(zoom.p95),
        ms(result.median),
        ms(result.p95),
        ms(scroll.median),
        ms(scroll.p95)
    );
    if ok.iter().all(|ok| *ok) {
        ExitCode::SUCCESS
    } else {
        eprintln!("canvas: a figure is over its budget");
        ExitCode::FAILURE
    }
}
