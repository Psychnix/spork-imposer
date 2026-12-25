// SPDX-License-Identifier: GPL-3.0-or-later

//! The output preview (spec `canvas.md` 2): the sheet as the output PDF shows it, rendered.
//!
//! The session writes the PDF of one sheet (task `preview_sheet`); the tile service draws its
//! pages like any other. The window asks for a preview when the mode is entered and again when
//! the sheet it shows changes; a running task is cancelled first, so at most one runs per window.
//! Until the new result is there the old image stays, marked as being updated. The pages lie as
//! the file has them (orientation, back turned as the output setting says), not in the
//! coordinates of the sheet.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use egui::{Align2, FontId, Pos2, Stroke, Ui};
use sha2::{Digest, Sha256};
use spork_canvas::{Arrangement, ScreenPoint, ScreenSize, SideMode, Viewport, ruler};
use spork_geom::{Point, Rect, Side};
use spork_model::LayoutId;
use spork_session::{TaskId, ViewState};

use super::Canvas;
use super::scenes;
use super::surface::{self, Env, MARGIN, Status};
use super::window::Pair;
use crate::render::key::Sha;
use crate::render::service::{Frame, PageInfo, Region, Status as DrawStatus, TileService, Visible};
use crate::session::{SliceStore, TaskStatus};

/// What a preview was made for. Another sheet or a newer revision of it needs another preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Want {
    /// Layout of the sheet.
    pub layout: LayoutId,
    /// Index of the sheet in the layout.
    pub sheet: u32,
    /// Revision of the sheet slice: it changes with every `imposed_changed`.
    pub revision: u64,
    /// Pages of the preview: 2 with a back.
    pub sides: u32,
    /// How often the settings of the job changed: the output settings turn and size the pages
    /// without a change of the layout, so the revision of the sheet does not tell.
    pub settings: u64,
}

/// What the window needs a preview of, once the sheet it shows has arrived.
#[must_use]
pub fn wanted(store: &SliceStore, view: &ViewState) -> Option<Want> {
    let loaded = scenes::load(store, view)?;
    Some(Want {
        layout: loaded.layout.id,
        sheet: loaded.sheet.id.index,
        revision: loaded.sheet_revision,
        sides: 1 + u32::from(loaded.sheet.back.is_some()),
        settings: store.settings_epoch(),
    })
}

/// What the session said to the start of a task.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Answer {
    /// Not yet: the answer comes in a later frame.
    #[default]
    Pending,
    /// The session accepted the task.
    Task(TaskId),
    /// The session refused it (no workers, say): there is no task.
    Refused,
}

/// Where the answer of the session arrives to a task that is started in the background: it comes
/// in a later frame.
#[derive(Clone, Debug, Default)]
pub struct Slot(Arc<Mutex<Answer>>);

impl Slot {
    /// The session accepted the task.
    pub fn set(&self, id: TaskId) {
        self.put(Answer::Task(id));
    }

    /// The session refused the task: there is nothing to follow.
    pub fn refuse(&self) {
        self.put(Answer::Refused);
    }

    fn put(&self, answer: Answer) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = answer;
    }

    fn answer(&self) -> Answer {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The task, once the session has accepted it.
    #[must_use]
    pub fn get(&self) -> Option<TaskId> {
        match self.answer() {
            Answer::Task(id) => Some(id),
            Answer::Pending | Answer::Refused => None,
        }
    }
}

/// The finished preview a window shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    /// What it was made for.
    pub want: Want,
    /// The PDF.
    pub path: PathBuf,
    /// Names the PDF for the tile service.
    pub key: Sha,
    /// The size of its pages in points, as the session says (the paper or the plate, before a
    /// turn of the page); `None` when it did not.
    pub media: Option<(f64, f64)>,
}

/// What the shell does after [`State::drive`].
#[derive(Debug, Default)]
pub struct Todo {
    /// Tasks to cancel.
    pub cancel: Vec<TaskId>,
    /// A preview to start; the slot gets its number.
    pub start: Option<(Want, Slot)>,
}

/// The preview of a window.
#[derive(Debug, Default)]
pub struct State {
    /// What the last started preview was for.
    requested: Option<Want>,
    /// The task that makes it.
    running: Option<Slot>,
    /// Tasks that were replaced before the session had told their number.
    superseded: Vec<Slot>,
    /// The last result.
    output: Option<Output>,
    /// A newer preview is on its way.
    refreshing: bool,
    /// The last preview failed.
    failed: bool,
    /// How the output pages lie on the surface.
    viewport: Option<Viewport>,
    /// What the viewport was fitted to; another one fits again.
    fitted: Option<(LayoutId, u32, Pair, bool)>,
}

impl State {
    /// How the pages lie on the surface; made with the first picture.
    #[must_use]
    pub fn viewport(&self) -> Option<&Viewport> {
        self.viewport.as_ref()
    }

    /// The same, to change it.
    pub fn viewport_mut(&mut self) -> Option<&mut Viewport> {
        self.viewport.as_mut()
    }

    /// The last result, the old one while a newer one is on its way.
    #[must_use]
    pub fn output(&self) -> Option<&Output> {
        self.output.as_ref()
    }

    /// Whether a newer preview is on its way.
    #[must_use]
    pub fn is_refreshing(&self) -> bool {
        self.refreshing
    }

    /// Whether the last preview failed.
    #[must_use]
    pub fn has_failed(&self) -> bool {
        self.failed
    }

    /// Whether a task of this window may still run.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.running.is_some() || !self.superseded.is_empty()
    }

    /// A preview for `want` is there: the PDF in `file`.
    pub fn deliver(&mut self, want: Want, file: &str, result: Option<&serde_json::Value>) {
        self.output = Some(Output {
            want,
            path: file.into(),
            key: key_of(Path::new(file)),
            media: result.and_then(media_of),
        });
        self.refreshing = false;
        self.failed = false;
    }

    /// One step of the window: takes in a finished task and says what to start or cancel so that
    /// the preview follows `wanted` (`None` outside the mode). `status` is what the task list
    /// knows of a task.
    pub fn drive(
        &mut self,
        wanted: Option<Want>,
        status: impl Fn(TaskId) -> Option<TaskStatus>,
    ) -> Todo {
        let mut todo = Todo::default();
        if let Some(slot) = &self.running {
            if slot.answer() == Answer::Refused {
                // No task was made, so no status will ever come.
                self.give_up(true);
                self.running = None;
            } else if let Some(id) = slot.get()
                && let Some(status) = status(id)
            {
                match status {
                    TaskStatus::Running => {}
                    TaskStatus::Done { files, result, .. } => {
                        match (self.requested, files.first()) {
                            (Some(want), Some(file)) => self.deliver(want, file, result.as_ref()),
                            _ => self.give_up(true),
                        }
                        self.running = None;
                    }
                    TaskStatus::Failed(_) => {
                        self.give_up(true);
                        self.running = None;
                    }
                    TaskStatus::Cancelled => {
                        self.give_up(false);
                        self.running = None;
                    }
                }
            }
        }
        if let Some(want) = wanted
            && self.requested != Some(want)
        {
            self.superseded.extend(self.running.take());
            let slot = Slot::default();
            self.running = Some(slot.clone());
            self.requested = Some(want);
            self.refreshing = true;
            self.failed = false;
            todo.start = Some((want, slot));
        }
        // A task whose number came after it was replaced is cancelled now.
        self.superseded.retain(|slot| match slot.answer() {
            Answer::Task(id) => {
                todo.cancel.push(id);
                false
            }
            Answer::Refused => false,
            Answer::Pending => true,
        });
        todo
    }

    fn give_up(&mut self, failed: bool) {
        self.refreshing = false;
        self.failed = failed;
    }
}

/// Names the preview file for the tile service. Every preview lies in a folder of its own, so
/// the path with the size and the time of the file is enough; the content is not read.
fn key_of(path: &Path) -> Sha {
    let mut hash = Sha256::new();
    hash.update(b"spork-preview\0");
    hash.update(path.as_os_str().as_encoded_bytes());
    if let Ok(meta) = std::fs::metadata(path) {
        hash.update(meta.len().to_le_bytes());
        let modified = meta
            .modified()
            .ok()
            .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok());
        hash.update(modified.map_or(0, |d| d.as_nanos()).to_le_bytes());
    }
    let hex = format!("{:x}", hash.finalize());
    Sha::new(&hex).unwrap_or_else(|| unreachable!("a SHA-256 is 64 hex digits"))
}

/// A rectangle of the world on the surface.
fn on_screen(viewport: &Viewport, origin: Pos2, r: Rect) -> egui::Rect {
    let (a, b) = viewport.rect_to_screen(r);
    egui::Rect::from_two_pos(
        Pos2::new(origin.x + a.x as f32, origin.y + a.y as f32),
        Pos2::new(origin.x + b.x as f32, origin.y + b.y as f32),
    )
}

/// The fixed notice at the top left and, while a newer preview is on its way, the note at the
/// top right.
fn notes(painter: &egui::Painter, env: &Env<'_>, full: egui::Rect, refreshing: bool) {
    let t = env.tokens;
    let chip = |anchor: Pos2, align: Align2, text: String| {
        let galley = painter.layout_no_wrap(text, FontId::proportional(12.0), t.text_primary);
        let rect = align
            .anchor_size(anchor, galley.size() + egui::vec2(12.0, 6.0))
            .intersect(full);
        painter.rect_filled(rect, 3.0, t.surface_1);
        painter.galley(rect.min + egui::vec2(6.0, 3.0), galley, t.text_primary);
    };
    chip(
        full.min + egui::vec2(6.0, 4.0),
        Align2::LEFT_TOP,
        env.texts.get("canvas-preview-accuracy"),
    );
    if refreshing {
        chip(
            Pos2::new(full.max.x - 6.0, full.min.y + 4.0),
            Align2::RIGHT_TOP,
            env.texts.get("ui-refreshing"),
        );
    }
}

/// The side of the file a panel shows.
fn page_of(side: Side) -> u32 {
    u32::from(side == Side::Back)
}

/// The shape of the pages as the worker reported it, asked for a page that is on the screen:
/// the sides of a sheet have one size, but only a page that was rendered is known, and with the
/// back alone on the screen that is the back and not the front. `known` answers for the page of
/// the file with that number.
fn shape_of(
    mode: SideMode,
    sides: u32,
    known: impl Fn(u32) -> Option<(u32, u32)>,
) -> Option<(u32, u32)> {
    let (front, back) = (page_of(Side::Front), page_of(Side::Back));
    match (mode, sides > 1) {
        (SideMode::Back, true) => known(back),
        (SideMode::SideBySide | SideMode::SeeThrough, true) => known(front).or_else(|| known(back)),
        _ => known(front),
    }
}

/// Draws the output preview into `full` and returns what the status bar shows.
pub fn show(
    ui: &mut Ui,
    full: egui::Rect,
    response: &egui::Response,
    env: &Env<'_>,
    canvas: &mut Canvas,
) -> Status {
    let status = pages(ui, full, response, env, canvas);
    notes(
        &ui.painter_at(full),
        env,
        full,
        canvas.preview.is_refreshing(),
    );
    status
}

/// The size of the pages the session says a finished preview has (`{"media": {"w", "h"}}`, in
/// points); `None` for anything else, also for a size that is not positive.
fn media_of(result: &serde_json::Value) -> Option<(f64, f64)> {
    let media = result.get("media")?;
    let (w, h) = (media.get("w")?.as_f64()?, media.get("h")?.as_f64()?);
    (w > 0.0 && h > 0.0).then_some((w, h))
}

/// The size of an output page in the world, in points: of the shape the page has once it is
/// known, as long as the longest edge of the media of the file (the paper, or the plate when the
/// output is made for it). Without the media the paper stands in.
fn page_size(paper: Rect, media: Option<(f64, f64)>, shape: Option<(u32, u32)>) -> (f64, f64) {
    let (across, down) = media.unwrap_or((paper.width(), paper.height()));
    let longest = across.max(down);
    match shape {
        Some((w, h)) if w >= h => (longest, longest * f64::from(h) / f64::from(w)),
        Some((w, h)) => (longest * f64::from(w) / f64::from(h), longest),
        None => (across, down),
    }
}

/// The pages of the output.
fn pages(
    ui: &mut Ui,
    full: egui::Rect,
    response: &egui::Response,
    env: &Env<'_>,
    canvas: &mut Canvas,
) -> Status {
    let mut status = Status::default();
    let Some(loaded) = scenes::load(env.store, env.view) else {
        surface::centred(ui, full, &env.texts.get("canvas-no-sheet"), env.tokens);
        return status;
    };
    let Some(output) = canvas.preview.output.clone() else {
        // Nothing to show yet: the first preview is on its way, or it failed.
        let key = if canvas.preview.failed {
            "canvas-preview-failed"
        } else {
            "ui-refreshing"
        };
        surface::centred(ui, full, &env.texts.get(key), env.tokens);
        return status;
    };
    let t = env.tokens;
    let size = ScreenSize::new(f64::from(full.width()), f64::from(full.height()));

    // The pages have the size of the paper unless the worker has said otherwise.
    let paper = loaded.sheet.paper_rect;
    let info = |index: u32, size_pt: (f32, f32)| {
        Arc::new(PageInfo {
            source: output.key.clone(),
            path: output.path.clone(),
            password: None,
            index,
            size_pt,
        })
    };
    let mode = match canvas.view.pair.side_mode(env.view.active_side) {
        SideMode::SeeThrough => SideMode::SideBySide,
        other => other,
    };
    let (across, down) = output.media.unwrap_or((paper.width(), paper.height()));
    let guess = (across as f32, down as f32);
    let shape =
        surface::tiles(&mut canvas.tiles, ui.ctx(), env.render, env.settings).and_then(|service| {
            shape_of(mode, output.want.sides, |index| {
                service.page_shape(&info(index, guess))
            })
        });
    let (width, height) = page_size(paper, output.media, shape);
    let page = Rect::new(0.0, 0.0, width, height);
    let size_pt = (width as f32, height as f32);

    let arrangement = Arrangement::new(
        page,
        loaded.sheet.work_style,
        output.want.sides > 1,
        mode,
        size,
        MARGIN,
    );

    // The viewport follows the size of the surface; another sheet or a page of another shape is
    // fitted, a newer preview of the same sheet keeps the view.
    let key = (
        loaded.layout.id,
        loaded.sheet.id.index,
        canvas.view.pair,
        shape.is_some(),
    );
    let mut viewport = canvas.preview.viewport.take().unwrap_or_else(|| {
        let mut v = Viewport::new(size);
        v.fit(arrangement.bounds, MARGIN);
        v
    });
    if canvas.preview.fitted != Some(key) {
        viewport.size = size;
        viewport.fit(arrangement.bounds, MARGIN);
        canvas.preview.fitted = Some(key);
    } else if viewport.size != size {
        let (dx, dy) = (
            (size.w - viewport.size.w) / 2.0,
            (size.h - viewport.size.h) / 2.0,
        );
        viewport.size = size;
        viewport.pan_by(dx, dy);
    }
    if let Some(command) = canvas.pending_zoom.take() {
        surface::zoom(&mut viewport, command, &arrangement, &[]);
    }
    surface::navigate(ui, response, &mut viewport, full.min);

    // The pages on the screen.
    let ppp = f64::from(ui.ctx().pixels_per_point());
    let centre = viewport.size.center();
    let mut frame = Frame::default();
    let mut laid: Vec<(egui::Rect, usize)> = Vec::new();
    for panel in &arrangement.panels {
        let screen = on_screen(&viewport, full.min, panel.transform.apply_rect(page));
        let visible = screen.intersect(full);
        if visible.width() <= 0.0 || visible.height() <= 0.0 {
            continue;
        }
        let (w, h) = (screen.width(), screen.height());
        let at = |p: Pos2| {
            (
                f64::from((p.x - screen.min.x) / w),
                f64::from((p.y - screen.min.y) / h),
            )
        };
        let (x0, y0) = at(visible.min);
        let (x1, y1) = at(visible.max);
        frame.visible.push(Visible {
            page: info(page_of(panel.side), size_pt),
            needed_edge: f64::from(w.max(h)) * ppp,
            region: Region { x0, y0, x1, y1 },
            distance: viewport
                .to_screen(panel.transform.apply(page.center()))
                .distance(centre),
        });
        laid.push((screen, frame.visible.len() - 1));
    }
    let drawings = surface::tiles(&mut canvas.tiles, ui.ctx(), env.render, env.settings)
        .map(|service: &mut TileService| {
            let drawings = service.frame(&frame);
            status.images_unavailable = service.unavailable().is_some();
            drawings
        })
        .unwrap_or_default();
    status.images_unavailable |= env.render.backend.is_none();

    let painter = ui.painter_at(full);
    for (screen, index) in &laid {
        let drawing = drawings.get(*index);
        if let Some(drawing) = drawing
            && !drawing.pieces.is_empty()
        {
            surface::pieces(&painter, *screen, drawing);
        } else {
            painter.rect_filled(*screen, 0.0, t.paper);
            if let Some(DrawStatus::Failed(_)) = drawing.map(|d| &d.status) {
                painter.with_clip_rect(*screen).text(
                    screen.center(),
                    Align2::CENTER_CENTER,
                    env.texts.get("canvas-render-failed-short"),
                    FontId::proportional(12.0),
                    t.danger,
                );
            }
        }
        painter.rect_stroke(
            *screen,
            0.0,
            Stroke::new(1.0, t.border_strong),
            egui::StrokeKind::Outside,
        );
    }

    // The pointer on a page, from its lower left corner, in the unit of the display.
    status.zoom = Some((viewport.percent() / 100.0) as f32);
    if let Some(pointer) = response.hover_pos().filter(|p| full.contains(*p)) {
        let world = viewport.to_world(ScreenPoint::new(
            f64::from(pointer.x - full.min.x),
            f64::from(pointer.y - full.min.y),
        ));
        let unit = ruler::unit_of(env.settings.units);
        status.cursor = arrangement.panels.iter().rev().find_map(|panel| {
            let p: Point = panel.to_sheet(world);
            page.contains_point(p)
                .then(|| (unit.from_pt(p.x), unit.from_pt(p.y)))
        });
    }
    if canvas.tiles.as_ref().is_some_and(TileService::busy) {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(50));
    }
    canvas.preview.viewport = Some(viewport);
    status
}

#[cfg(test)]
mod tests {
    use super::*;

    fn want(sheet: u32, revision: u64) -> Want {
        Want {
            layout: LayoutId(uuid::Uuid::from_u128(1)),
            sheet,
            revision,
            sides: 2,
            settings: 0,
        }
    }

    fn done(file: &str) -> TaskStatus {
        TaskStatus::Done {
            files: vec![file.to_owned()],
            issues: Vec::new(),
            result: None,
        }
    }

    #[test]
    fn the_size_of_the_page_comes_with_the_finished_preview() {
        let finished = |result: Option<serde_json::Value>| {
            let mut state = State::default();
            let (first, slot) = state.drive(Some(want(0, 5)), |_| None).start.unwrap();
            slot.set(TaskId(1));
            state.drive(Some(first), |_| {
                Some(TaskStatus::Done {
                    files: vec!["/tmp/a/1.pdf".to_owned()],
                    issues: Vec::new(),
                    result: result.clone(),
                })
            });
            state.output().expect("a result").media
        };
        assert_eq!(
            finished(Some(
                serde_json::json!({"media": {"w": 2000.5, "h": 1400.0}})
            )),
            Some((2000.5, 1400.0))
        );
        // A session that says nothing, or something else, leaves the paper to be used.
        assert_eq!(finished(None), None);
        assert_eq!(finished(Some(serde_json::json!({"media": {"w": 5}}))), None);
        assert_eq!(
            finished(Some(serde_json::json!({"media": {"w": 0, "h": 9}}))),
            None
        );
    }

    #[test]
    fn the_page_is_as_large_as_the_media_the_file_has() {
        let paper = Rect::new(0.0, 0.0, 1800.0, 1200.0);
        let plate = Some((2000.0, 1500.0));
        // Of the shape the page has, as long as the longest edge of the media: the plate is
        // larger than the paper, so its page is.
        assert_eq!(page_size(paper, plate, Some((4, 3))), (2000.0, 1500.0));
        assert_eq!(page_size(paper, plate, Some((3, 4))), (1500.0, 2000.0));
        // Without the media of the file, the paper tells the scale.
        assert_eq!(page_size(paper, None, Some((3, 2))), (1800.0, 1200.0));
        // The shape is not known yet: the media itself, else the paper.
        assert_eq!(page_size(paper, plate, None), (2000.0, 1500.0));
        assert_eq!(page_size(paper, None, None), (1800.0, 1200.0));
    }

    #[test]
    fn nothing_starts_outside_the_mode() {
        let mut state = State::default();
        let todo = state.drive(None, |_| None);
        assert!(todo.start.is_none() && todo.cancel.is_empty());
        assert!(!state.is_refreshing() && !state.is_running());
    }

    #[test]
    fn a_preview_starts_once_for_what_is_wanted() {
        let mut state = State::default();
        let todo = state.drive(Some(want(0, 5)), |_| None);
        let (started, slot) = todo.start.expect("a start");
        assert_eq!(started, want(0, 5));
        assert!(state.is_refreshing() && state.is_running());
        // The same wish in the next frames starts nothing, also before the number is known.
        assert!(state.drive(Some(want(0, 5)), |_| None).start.is_none());
        slot.set(TaskId(7));
        assert!(
            state
                .drive(Some(want(0, 5)), |_| Some(TaskStatus::Running))
                .start
                .is_none()
        );
    }

    #[test]
    fn the_old_image_stays_until_the_new_one_arrives() {
        let mut state = State::default();
        let (first, slot) = state.drive(Some(want(0, 5)), |_| None).start.unwrap();
        slot.set(TaskId(1));
        state.drive(Some(first), |_| Some(done("/tmp/a/1.pdf")));
        let shown = state.output().expect("a result").clone();
        assert_eq!(shown.want, want(0, 5));
        assert_eq!(shown.path, PathBuf::from("/tmp/a/1.pdf"));
        assert!(!state.is_refreshing() && !state.is_running());

        // The sheet changed: the old image stays, marked as being updated.
        let todo = state.drive(Some(want(0, 6)), |_| None);
        assert!(todo.start.is_some());
        assert!(state.is_refreshing());
        assert_eq!(state.output(), Some(&shown));
    }

    #[test]
    fn a_running_task_is_cancelled_when_the_wish_changes() {
        let mut state = State::default();
        let (_, slot) = state.drive(Some(want(0, 5)), |_| None).start.unwrap();
        slot.set(TaskId(1));
        let todo = state.drive(Some(want(1, 5)), |_| Some(TaskStatus::Running));
        assert_eq!(todo.cancel, [TaskId(1)]);
        assert_eq!(todo.start.expect("the next preview").0, want(1, 5));
    }

    #[test]
    fn a_task_replaced_before_its_number_is_known_is_cancelled_when_it_arrives() {
        let mut state = State::default();
        let (_, first) = state.drive(Some(want(0, 5)), |_| None).start.unwrap();
        // The session has not answered yet when the sheet changes.
        let todo = state.drive(Some(want(1, 5)), |_| None);
        assert!(todo.cancel.is_empty() && todo.start.is_some());
        assert!(state.is_running());
        first.set(TaskId(1));
        let todo = state.drive(Some(want(1, 5)), |_| None);
        assert_eq!(todo.cancel, [TaskId(1)]);
        assert!(todo.start.is_none());
    }

    #[test]
    fn a_failed_preview_is_not_started_again_until_the_wish_changes() {
        let mut state = State::default();
        let (_, slot) = state.drive(Some(want(0, 5)), |_| None).start.unwrap();
        slot.set(TaskId(1));
        let failed = |_| {
            Some(TaskStatus::Failed(spork_session::RpcError {
                code: "no-such-sheet".into(),
                message: String::new(),
                holder: None,
                missing: None,
            }))
        };
        assert!(state.drive(Some(want(0, 5)), failed).start.is_none());
        assert!(state.has_failed() && !state.is_refreshing() && !state.is_running());
        assert!(state.drive(Some(want(0, 5)), |_| None).start.is_none());
        assert!(state.drive(Some(want(0, 6)), |_| None).start.is_some());
        assert!(!state.has_failed());
    }

    #[test]
    fn a_task_the_session_refuses_ends_the_wait_and_counts_as_a_failed_preview() {
        let mut state = State::default();
        let (_, slot) = state.drive(Some(want(0, 5)), |_| None).start.unwrap();
        assert!(state.is_refreshing() && state.is_running());
        // `NoWorkers` and the like: no number will ever come.
        slot.refuse();
        assert!(state.drive(Some(want(0, 5)), |_| None).start.is_none());
        assert!(state.has_failed() && !state.is_refreshing() && !state.is_running());
        // The wish changes: the next preview starts as after any failure.
        assert!(state.drive(Some(want(0, 6)), |_| None).start.is_some());
        assert!(!state.has_failed() && state.is_refreshing());
    }

    #[test]
    fn a_replaced_task_that_the_session_refuses_is_forgotten() {
        let mut state = State::default();
        let (_, first) = state.drive(Some(want(0, 5)), |_| None).start.unwrap();
        let (_, second) = state.drive(Some(want(1, 5)), |_| None).start.unwrap();
        assert!(state.is_running());
        first.refuse();
        second.set(TaskId(2));
        let todo = state.drive(Some(want(1, 5)), |_| Some(TaskStatus::Running));
        // Nothing is left to cancel for the refused one, and the second keeps running.
        assert!(todo.cancel.is_empty() && todo.start.is_none());
        assert!(state.is_running());
        state.drive(Some(want(1, 5)), |_| Some(done("/tmp/b/2.pdf")));
        assert!(!state.is_running());
    }

    #[test]
    fn the_shape_is_asked_for_the_page_that_is_on_the_screen() {
        // Only page `n` of the file has been rendered.
        let only = |n: u32| move |index: u32| (index == n).then_some((300, 200));
        // The back alone: its shape is known once the back is rendered, whatever the front did.
        assert_eq!(shape_of(SideMode::Back, 2, only(1)), Some((300, 200)));
        assert_eq!(shape_of(SideMode::Back, 2, only(0)), None);
        // The front alone, and a sheet with a front only.
        assert_eq!(shape_of(SideMode::Front, 2, only(0)), Some((300, 200)));
        assert_eq!(shape_of(SideMode::Front, 2, only(1)), None);
        assert_eq!(shape_of(SideMode::Back, 1, only(0)), Some((300, 200)));
        // Both: either one tells.
        assert_eq!(shape_of(SideMode::SideBySide, 2, only(0)), Some((300, 200)));
        assert_eq!(shape_of(SideMode::SideBySide, 2, only(1)), Some((300, 200)));
        assert_eq!(shape_of(SideMode::SideBySide, 2, |_| None), None);
    }

    #[test]
    fn a_change_of_the_job_settings_asks_for_a_new_preview() {
        use spork_session::Changes;
        let (mut store, view) = crate::canvas::testing::store_of("booklet-saddle-16");
        let before = wanted(&store, &view).expect("the sheet is there");
        // The pages and the meta data are in the key of the layout: the revision of the sheet
        // tells, and the settings are not touched.
        store.job_changed(
            store.highest_revision() + 1,
            &Changes {
                meta: true,
                ..Changes::default()
            },
        );
        assert_eq!(wanted(&store, &view), Some(before));
        // The output settings turn and size the pages of the file without a change of any
        // layout: only the settings tell that the preview is out of date.
        store.job_changed(
            store.highest_revision() + 1,
            &Changes {
                settings: true,
                ..Changes::default()
            },
        );
        let after = wanted(&store, &view).expect("the sheet is there");
        assert_ne!(after, before);
        assert_eq!((after.layout, after.sheet), (before.layout, before.sheet));
        // The preview of the old settings is replaced by one for the new.
        let mut state = State::default();
        let (started, slot) = state.drive(Some(before), |_| None).start.expect("a start");
        assert_eq!(started, before);
        slot.set(TaskId(1));
        state.drive(Some(before), |_| Some(done("/tmp/a/1.pdf")));
        let todo = state.drive(Some(after), |_| None);
        assert_eq!(todo.start.map(|(want, _)| want), Some(after));
    }

    #[test]
    fn the_key_names_the_file() {
        let a = key_of(Path::new("/tmp/spork-preview-x/1/job.pdf"));
        let b = key_of(Path::new("/tmp/spork-preview-x/2/job.pdf"));
        assert_ne!(a, b);
        assert_eq!(a, key_of(Path::new("/tmp/spork-preview-x/1/job.pdf")));
    }

    #[test]
    fn the_want_comes_from_the_sheet_that_is_shown() {
        let (store, view) = crate::canvas::testing::store_of("booklet-saddle-16");
        let want = wanted(&store, &view).expect("the sheet is there");
        assert_eq!(want.sheet, view.active_sheet);
        assert_eq!(want.sides, 2);
        assert!(want.revision > 0);
    }
}
