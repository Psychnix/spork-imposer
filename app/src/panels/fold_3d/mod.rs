// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "3D-Falzvorschau" (`docs/specs/ui/panels-domain.md` 5): a folded sheet and the
//! finished product in three dimensions, to check the order and the lie of the pages.
//!
//! Two modes:
//! - "Falten" shows the signature of the scheme in the fold editor (else of the target the editor
//!   would take): the closed packet its leaves make. Until the session gives single fold steps
//!   (`engine-backlog.md` E2, PD2) the panel shows the final state and the step controls are
//!   greyed out with `ui-not-available`.
//! - "Leseexemplar" shows the pages of the part in reading order as a book to leaf through: the
//!   slider, the arrow keys or a click on a page turn the leaves.
//!
//! The panel only looks: the job never changes. Page images follow; until then every page shows
//! its number on white (5.3).

pub mod geometry;
pub mod render;

use egui::accesskit::{Live, Role};
use egui::{Id, Key, Modifiers, Pos2, Sense, Slider, Ui, UiBuilder, vec2};
use spork_engine::fold::SpineSide;
use spork_geom::Length;
use spork_model::job::{Binding, SizeSpec};
use spork_model::{AssetKind, Job, PageId};
use spork_session::{DocId, Slice, SliceData};

use self::geometry::{Book, Camera, OPTICAL_THICKNESS, folded};
use self::render::{Drawn, Look};
use super::fold_editor::model as fold_model;
use super::frame;
use crate::design::tokens::space;
use crate::session::SliceStore;
use crate::shell::chrome::{Env, Out, claim_key};

/// A page of the reader copy when the product names no size: A4.
const A4: (f32, f32) = (595.28, 841.89);
/// Leaves turned per second at speed 1×.
const RATE: f32 = 1.6;
/// Smallest height of the drawing surface.
const SURFACE_MIN_H: f32 = 160.0;

/// The two modes of the panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// The folded sheet.
    #[default]
    Fold,
    /// The finished product, leafed through.
    Reader,
}

/// Speed of the playback.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Speed {
    /// 0.5×.
    Half,
    /// 1×.
    #[default]
    One,
    /// 2×.
    Two,
}

impl Speed {
    fn factor(self) -> f32 {
        match self {
            Self::Half => 0.5,
            Self::One => 1.0,
            Self::Two => 2.0,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Half => "0,5×",
            Self::One => "1×",
            Self::Two => "2×",
        }
    }
}

/// What the panel keeps between frames, for each document.
#[derive(Clone, Debug, Default)]
struct Local {
    mode: Mode,
    /// Leaves turned in the reader copy, as drawn.
    turn: f32,
    /// Leaves the reader copy moves to.
    goal: f32,
    /// The reader copy turns on by itself.
    playing: bool,
    speed: Speed,
    camera: Camera,
    /// With movement reduced: when the playback turns the next leaf (input time in seconds).
    next_turn: Option<f64>,
}

fn local_id(doc: DocId) -> Id {
    Id::unique(("fold-3d-panel", doc.0))
}

/// Shows the mode `mode` the next time the panel of `doc` is drawn.
pub fn set_mode(ctx: &egui::Context, doc: DocId, mode: Mode) {
    let id = local_id(doc);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    local.mode = mode;
    ctx.data_mut(|d| d.insert_temp(id, local));
}

fn job_of(store: &SliceStore) -> Option<&Job> {
    match store.get(&Slice::Job)?.data.as_ref()? {
        SliceData::Job { job } => Some(job),
        _ => None,
    }
}

/// What the surface shows, or why it shows nothing.
enum Scene {
    /// A book, with the text that says what it shows.
    Book(Book),
    /// No scheme in the editor and no target (mode "Falten").
    NoScheme,
    /// The scheme does not fold; the text says why.
    Error(String),
    /// No part with pages (mode "Leseexemplar").
    NoPages,
}

/// The panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let Some(doc) = env.active else {
        return;
    };
    let ctx = ui.ctx().clone();
    let id = local_id(doc);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    frame::want(&ctx, doc, [Slice::Job]);
    let Some(job) = env.state.store_of(doc).and_then(job_of) else {
        note(ui, env, &env.texts.get("panel-fold-3d-loading"));
        return;
    };
    let scene = match local.mode {
        Mode::Fold => fold_scene(&ctx, env, doc, job, out),
        Mode::Reader => reader_scene(env, doc, job),
    };
    ui.scope_builder(
        UiBuilder::new()
            .accessibility_role(Role::Group)
            .accessibility_label(env.texts.get("panel-fold-3d-title")),
        |ui| {
            toolbar(ui, env, &mut local, &scene);
            ui.add_space(space::S1);
            body(ui, env, &mut local, &scene, out);
        },
    );
    ctx.data_mut(|d| d.insert_temp(id, local));
}

/// The drawing, or what stands in for it.
fn body(ui: &mut Ui, env: &Env<'_>, local: &mut Local, scene: &Scene, out: &mut Vec<Out>) {
    match scene {
        Scene::Book(book) => surface(ui, env, local, book),
        Scene::NoScheme => {
            ui.vertical_centered(|ui| {
                ui.add_space(space::S4);
                frame::command_button(ui, env, "sheet.fold_scheme", "panel-fold-3d-choose", out);
            });
        }
        Scene::Error(text) => {
            ui.colored_label(env.t.danger, text);
        }
        Scene::NoPages => note(ui, env, &env.texts.get("panel-fold-3d-no-pages")),
    }
}

/// A short note in the middle of the panel.
fn note(ui: &mut Ui, env: &Env<'_>, text: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(space::S4);
        ui.colored_label(env.t.text_secondary, text);
    });
}

/// The folded signature of the scheme the editor shows, else of the editor's target.
fn fold_scene(
    ctx: &egui::Context,
    env: &Env<'_>,
    doc: DocId,
    job: &Job,
    out: &mut Vec<Out>,
) -> Scene {
    out.push(Out::LoadAssets(AssetKind::FoldScheme));
    let assets = env.state.assets_of(AssetKind::FoldScheme).unwrap_or(&[]);
    for info in assets {
        if env.state.fold_scheme(&info.reference.id).is_none() {
            out.push(Out::LoadFoldScheme(info.reference.id.clone()));
        }
    }
    let rows = fold_model::rows(job, assets, |id| env.state.fold_scheme(id).flatten());
    let view = env.state.view(doc);
    let target = fold_model::target(
        job,
        view.map_or(&[][..], |v| v.selection.as_slice()),
        view.and_then(|v| v.active_layout),
    );
    let shown = super::fold_editor::shown(ctx, doc)
        .filter(|id| {
            rows.iter().any(|r| &r.id == id) || job.overrides.fold_schemes.contains_key(id)
        })
        .or_else(|| target.as_ref().map(|t| t.scheme().clone()));
    let Some((scheme, _)) = shown
        .as_ref()
        .and_then(|id| fold_model::scheme_of(job, &rows, id))
    else {
        return Scene::NoScheme;
    };
    let spine = target.as_ref().map_or(SpineSide::Left, |t| t.spine(job));
    match fold_model::plano(scheme, spine) {
        Ok(layout) => {
            let page = fold_model::PAGE;
            let (book, _) = folded(
                &layout,
                spine,
                (page.w as f32, page.h as f32),
                OPTICAL_THICKNESS,
            );
            Scene::Book(book)
        }
        Err(error) => {
            let (key, args) = fold_model::error_text(&error);
            let args: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
            Scene::Error(env.texts.fmt(key, &args))
        }
    }
}

/// The reader copy of the part the active layout prints, else of the first part with pages.
fn reader_scene(env: &Env<'_>, doc: DocId, job: &Job) -> Scene {
    let active = env.state.view(doc).and_then(|v| v.active_layout);
    match reader_pages(job, active) {
        Some((pages, size, spine)) => {
            Scene::Book(Book::of_pages(&pages, size, spine, OPTICAL_THICKNESS))
        }
        None => Scene::NoPages,
    }
}

/// The pages of a reader copy in reading order, the size of a page in points and the spine side.
pub type ReaderPages = (Vec<Option<PageId>>, (f32, f32), SpineSide);

/// The pages of the reader copy in reading order, the size of a page and the spine side.
#[must_use]
pub fn reader_pages(job: &Job, active: Option<spork_model::LayoutId>) -> Option<ReaderPages> {
    let from_layout = active
        .and_then(|id| job.layouts.iter().find(|l| l.id == id))
        .and_then(|l| l.parts.first())
        .and_then(|part| job.part(*part))
        .filter(|(_, part)| !part.pages.is_empty());
    let (product, part) = from_layout.or_else(|| {
        job.products
            .iter()
            .flat_map(|p| p.parts.iter().map(move |part| (p, part)))
            .find(|(_, part)| !part.pages.is_empty())
    })?;
    let size = match &product.finished_size {
        SizeSpec::Fixed { size } => (pt(size.w), pt(size.h)),
        SizeSpec::FromPages => A4,
    };
    let spine = SpineSide::of(
        product.reading_direction,
        matches!(product.binding, Binding::HeadBind { .. }),
    );
    Some((part.pages.iter().map(|p| Some(*p)).collect(), size, spine))
}

fn pt(length: Length) -> f32 {
    length.to_pt() as f32
}

/// The mode switch, the camera buttons and the controls of the mode.
fn toolbar(ui: &mut Ui, env: &Env<'_>, local: &mut Local, scene: &Scene) {
    let t = |key: &str| env.texts.get(key);
    ui.horizontal_wrapped(|ui| {
        for (mode, key) in [
            (Mode::Fold, "panel-fold-3d-mode-fold"),
            (Mode::Reader, "panel-fold-3d-mode-reader"),
        ] {
            if ui.selectable_label(local.mode == mode, t(key)).clicked() {
                local.mode = mode;
                local.playing = false;
            }
        }
        ui.separator();
        if ui.button(t("panel-fold-3d-top")).clicked() {
            local.camera = Camera::top();
        }
        if ui.button(t("panel-fold-3d-side")).clicked() {
            local.camera = Camera::side();
        }
        if ui.button(t("panel-fold-3d-reset")).clicked() {
            local.camera = Camera::default();
        }
    });
    ui.horizontal_wrapped(|ui| match (local.mode, scene) {
        (Mode::Reader, Scene::Book(book)) => {
            let turns = book.turns();
            let play_key = if local.playing {
                "panel-fold-3d-pause"
            } else {
                "panel-fold-3d-play"
            };
            if ui.button(t(play_key)).clicked() {
                local.playing = !local.playing;
                if local.playing && local.goal >= turns {
                    local.turn = 0.0;
                    local.goal = 0.0;
                }
            }
            let mut value = local.turn;
            let slider = ui.add(
                Slider::new(&mut value, 0.0..=turns)
                    .show_value(false)
                    .text(t("panel-fold-3d-leaf")),
            );
            if slider.changed() {
                local.turn = value;
                local.goal = value;
                local.playing = false;
            }
            for speed in [Speed::Half, Speed::One, Speed::Two] {
                ui.selectable_value(&mut local.speed, speed, speed.label());
            }
            ui.label(state_text(env, local, book));
        }
        (Mode::Fold, _) => {
            // Single fold steps need PD2 (engine backlog E2).
            let not_available = t("ui-not-available");
            for key in ["panel-fold-3d-play", "panel-fold-3d-step"] {
                ui.add_enabled(false, egui::Button::new(t(key)))
                    .on_disabled_hover_text(&not_available);
            }
            ui.label("–").on_hover_text(&not_available);
        }
        _ => {}
    });
}

/// What the surface shows, in words: its accessible name and the line above it.
fn state_text(env: &Env<'_>, local: &Local, book: &Book) -> String {
    match local.mode {
        Mode::Fold => env.texts.fmt(
            "panel-fold-3d-state-folded",
            &[("pages", &(2 * book.leaves.len()).to_string())],
        ),
        Mode::Reader => {
            let opened = book.opened(local.turn);
            match (opened.first, opened.second) {
                (Some(a), Some(b)) => env.texts.fmt(
                    "panel-fold-3d-state-pages",
                    &[
                        ("first", &a.number.to_string()),
                        ("second", &b.number.to_string()),
                    ],
                ),
                (Some(p), None) | (None, Some(p)) => env.texts.fmt(
                    "panel-fold-3d-state-page",
                    &[("page", &p.number.to_string())],
                ),
                (None, None) => "–".to_owned(),
            }
        }
    }
}

/// The drawing surface: the book, the camera gestures, the keys and the accessible state.
fn surface(ui: &mut Ui, env: &Env<'_>, local: &mut Local, book: &Book) {
    let size = vec2(
        ui.available_width(),
        ui.available_height().max(SURFACE_MIN_H),
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let ctx = ui.ctx().clone();
    let turns = book.turns();
    if local.mode == Mode::Fold {
        local.turn = 0.0;
        local.goal = 0.0;
        local.playing = false;
    }

    if response.dragged() {
        let d = response.drag_delta();
        local.camera.orbit(-d.x * 0.01, d.y * 0.01);
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            local.camera.zoom_by((scroll * 0.002).exp());
        }
    }
    if response.double_clicked() {
        local.camera = Camera::default();
    }
    if response.has_focus() {
        keys(&ctx, local, turns);
    }

    advance(&ctx, env, local, turns);

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, env.t.canvas_bg);
    let view = local.camera.view(book.centre(), book.radius());
    let look = Look {
        paper: env.t.paper,
        edge: env.t.border_strong,
        number: egui::Color32::from_gray(60),
    };
    let drawn = render::paint(&painter, rect, book, local.turn, &view, look);

    if local.mode == Mode::Reader
        && response.clicked()
        && !response.double_clicked()
        && let Some(pos) = response.interact_pointer_pos()
        && let Some(face) = hit(&drawn, pos)
    {
        // A click on a leaf not yet turned turns it; on a turned one turns it back.
        let next = local.goal.round();
        local.goal = if (face.leaf as f32) < next {
            (next - 1.0).max(0.0)
        } else {
            (next + 1.0).min(turns)
        };
        local.playing = false;
        response.request_focus();
    }

    let text = state_text(env, local, book);
    ctx.accesskit_node_builder(response.id, |node| {
        node.set_role(Role::Image);
        node.set_label(text.clone());
        node.set_live(Live::Polite);
    });
}

/// The face on top at `pos`.
fn hit(drawn: &[Drawn], pos: Pos2) -> Option<&Drawn> {
    drawn.iter().rev().find(|d| inside_quad(d.corners, pos))
}

/// `p` lies inside the convex quad `c`.
fn inside_quad(c: [Pos2; 4], p: Pos2) -> bool {
    let mut side: Option<bool> = None;
    for i in 0..4 {
        let (a, b) = (c[i], c[(i + 1) % 4]);
        let cross = (b - a).x * (p - a).y - (b - a).y * (p - a).x;
        if cross.abs() < f32::EPSILON {
            continue;
        }
        let left = cross > 0.0;
        match side {
            None => side = Some(left),
            Some(s) if s != left => return false,
            Some(_) => {}
        }
    }
    side.is_some()
}

/// The keys of the surface (5.6).
fn keys(ctx: &egui::Context, local: &mut Local, turns: f32) {
    for key in [
        Key::ArrowLeft,
        Key::ArrowRight,
        Key::Space,
        Key::Home,
        Key::End,
        Key::Plus,
        Key::Minus,
        Key::Equals,
        Key::R,
    ] {
        claim_key(ctx, key);
    }
    let pressed = |key: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    let reader = local.mode == Mode::Reader;
    if reader && pressed(Key::ArrowRight) {
        local.goal = (local.goal.round() + 1.0).min(turns);
        local.playing = false;
    }
    if reader && pressed(Key::ArrowLeft) {
        local.goal = (local.goal.round() - 1.0).max(0.0);
        local.playing = false;
    }
    if reader && pressed(Key::Space) {
        local.playing = !local.playing;
        if local.playing && local.goal >= turns {
            local.turn = 0.0;
            local.goal = 0.0;
        }
    }
    if reader && pressed(Key::Home) {
        local.goal = 0.0;
        local.playing = false;
    }
    if reader && pressed(Key::End) {
        local.goal = turns;
        local.playing = false;
    }
    if pressed(Key::Plus) || pressed(Key::Equals) {
        local.camera.zoom_by(1.2);
    }
    if pressed(Key::Minus) {
        local.camera.zoom_by(1.0 / 1.2);
    }
    if pressed(Key::R) {
        local.camera = Camera::default();
    }
}

/// Moves the reader copy towards its goal: at once when movement is reduced, else at the speed
/// of the playback.
fn advance(ctx: &egui::Context, env: &Env<'_>, local: &mut Local, turns: f32) {
    if local.mode != Mode::Reader {
        return;
    }
    local.goal = local.goal.clamp(0.0, turns);
    let reduced = env.state.settings.reduce_motion;
    if !local.playing {
        local.next_turn = None;
    }
    if local.playing && (local.turn - local.goal).abs() < 1e-4 {
        if local.goal >= turns {
            local.playing = false;
            local.next_turn = None;
        } else if reduced {
            // Each turn jumps to its end; the playback still keeps its pace, one leaf per
            // period of the chosen speed.
            let now = ctx.input(|i| i.time);
            let period = 1.0 / f64::from(RATE * local.speed.factor());
            match local.next_turn {
                Some(at) if now < at => {
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64(at - now));
                }
                _ => {
                    local.goal = (local.goal.round() + 1.0).min(turns);
                    local.next_turn = Some(now + period);
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64(period));
                }
            }
        } else {
            local.goal = (local.goal.round() + 1.0).min(turns);
        }
    }
    if (local.turn - local.goal).abs() < 1e-4 {
        local.turn = local.goal;
        return;
    }
    if reduced {
        local.turn = local.goal;
        return;
    }
    let dt = ctx.input(|i| i.stable_dt).clamp(0.0, 0.1);
    let step = dt * RATE * local.speed.factor();
    local.turn = if local.goal > local.turn {
        (local.turn + step).min(local.goal)
    } else {
        (local.turn - step).max(local.goal)
    };
    ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_is_inside_a_quad_whatever_its_winding() {
        let c = [
            Pos2::new(0.0, 0.0),
            Pos2::new(10.0, 0.0),
            Pos2::new(10.0, 10.0),
            Pos2::new(0.0, 10.0),
        ];
        assert!(inside_quad(c, Pos2::new(5.0, 5.0)));
        assert!(!inside_quad(c, Pos2::new(15.0, 5.0)));
        let reversed = [c[3], c[2], c[1], c[0]];
        assert!(inside_quad(reversed, Pos2::new(5.0, 5.0)));
    }
}
