// SPDX-License-Identifier: GPL-3.0-or-later

//! The dimensions over the sheet and the editor that opens on one (spec `canvas.md` 7, test 10).
//!
//! The core says what is measured and whether a command changes it
//! ([`spork_canvas::dimension`]); this module places the labels on the screen, keeps the ones
//! that fit, takes the presses that land on them away from the tools and runs the editor: a
//! small field with the input of the number field (units and sums, `shell.md` 12.2). `Enter`
//! and leaving the field send the value as one step, `Esc` throws it away, and a value that
//! cannot be used stays as a draft with its message under the field.

use egui::{
    Area, CursorIcon, FontId, Frame as Pane, Id, Key, Order, Pos2, Rect, Sense, Stroke, StrokeKind,
    TextEdit, Ui, Vec2,
};
use spork_canvas::dimension::{self, Dimension, Edge, Kind};
use spork_canvas::gesture::{Context, Effect, Hint};
use spork_canvas::ruler::unit_of;
use spork_canvas::{Panel, ScreenPoint};
use spork_geom::{DecimalStyle, Length, Side, Unit};
use spork_i18n::Lang;
use spork_model::LayoutId;

use super::gestures::{Frame, Input};
use super::options::unit_label;
use super::paint::Ctx;
use crate::design::icons::{self, Icon};
use crate::design::size;
use crate::inspector::fields::number::{self, InputError, NumberKind, Value};
use crate::texts::Texts;

/// Labels closer than this to a label that is kept are left out, in pixels (spec 7).
const SPACING_PX: f32 = 40.0;

/// How near to the line of a dimension the pointer makes it the one that stays, in pixels.
const NEAR_PX: f32 = 8.0;

/// The longest time between the clicks of a double click, in seconds.
const DOUBLE_CLICK_SECONDS: f64 = 0.5;

/// How far the second click of a double click may be from the first, in pixels.
const DOUBLE_CLICK_PX: f32 = 4.0;

/// How far the label of a slot size lies from the edge it measures, in pixels.
const OUTSIDE_PX: f32 = 10.0;

/// The width of the editor, in pixels.
const EDITOR_WIDTH: f32 = 112.0;

/// One dimension as it lies on the screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    /// What it measures and whether it can be typed into.
    pub dimension: Dimension,
    /// The side of the sheet it belongs to.
    pub side: Side,
    /// The line that is measured, on the screen.
    pub line: [Pos2; 2],
    /// The line runs from left to right on the screen (the sheet is not turned).
    pub across_x: bool,
    /// The chip with the value, on the screen.
    pub rect: Rect,
    /// The value in the display unit, with its unit.
    pub text: String,
    /// The pointer is over the chip.
    pub over: bool,
}

/// What the editor in front of a dimension holds.
#[derive(Clone, Debug)]
struct Editor {
    side: Side,
    kind: Kind,
    /// The sheet the dimension was opened on: another one closes the editor.
    layout: LayoutId,
    sheet: u32,
    /// The revisions of the layout and of the sheet the draft was typed on. A request names the
    /// newest revision the data is known to be right at, which an edit elsewhere moves on; so
    /// it cannot tell a layout that changed under the draft from one that did not, and the
    /// draft would be sent against values it knows nothing of. Another read of the data closes
    /// the editor.
    data: (u64, u64),
    /// Where the editor lies (the lower left corner of the label it came from).
    at: Pos2,
    /// What stands in the field.
    draft: String,
    /// What the field showed when it opened: a draft equal to it is no change.
    base: String,
    /// Why the draft was refused.
    error: Option<InputError>,
    /// The field has not asked for the focus yet.
    fresh: bool,
}

/// What the editor did in a frame.
enum Done {
    /// A value in points was entered.
    Value(f64),
    /// The editor is closed and nothing is sent.
    Close,
}

/// The dimensions of a window: where the labels lie, and the editor that is open.
#[derive(Debug, Default)]
pub struct State {
    labels: Vec<Label>,
    editor: Option<Editor>,
    /// A dimension a command asked to edit, opened by the next frame (it knows the labels).
    wanted: Option<(Side, Kind)>,
    /// When and where the last click went up, to tell a double click.
    last_click: Option<(f64, Pos2)>,
}

impl State {
    /// The labels the last frame placed.
    #[must_use]
    pub fn labels(&self) -> &[Label] {
        &self.labels
    }

    /// Whether an editor is open.
    #[must_use]
    pub fn is_editing(&self) -> bool {
        self.editor.is_some()
    }

    /// The dimension the editor is open on.
    #[must_use]
    pub fn editing(&self) -> Option<(Side, Kind)> {
        self.editor.as_ref().map(|e| (e.side, e.kind))
    }

    /// Asks the next frame to open the editor on a dimension.
    pub fn open(&mut self, side: Side, kind: Kind) {
        self.wanted = Some((side, kind));
    }

    /// Whether a dimension was asked for or is being typed into: the labels are there then even
    /// when the overlay is off.
    #[must_use]
    pub fn wants(&self) -> bool {
        self.wanted.is_some() || self.editor.is_some()
    }

    /// Forgets the labels (the surface does not show a sheet).
    pub fn clear(&mut self) {
        self.labels.clear();
        self.editor = None;
        self.wanted = None;
    }

    /// Whether `at` (on the screen) is on a label, which then takes the press.
    #[must_use]
    pub fn covers(&self, at: Pos2) -> bool {
        self.labels.iter().any(|l| l.rect.expand(2.0).contains(at))
    }

    /// Places the labels of the frame, takes the input that belongs to them and runs the
    /// editor. What it returns is sent with the effects of the gestures.
    pub(super) fn frame(
        &mut self,
        f: &Frame<'_>,
        ctx: &Context<'_>,
        on: bool,
        input: &mut Input,
    ) -> Vec<Effect> {
        self.labels.clear();
        if !on {
            self.editor = None;
            self.wanted = None;
            return Vec::new();
        }
        let unit = unit_of(f.env.settings.units);
        let style = style_of(f.env.texts);
        let hover = input.hover.map(|p| screen(f.area, p));
        // A dimension a command asked for, or a double click on a label that can be typed into.
        let wanted = self.wanted.take();
        let found = self.place(f, ctx, unit, style, hover, wanted);
        self.labels = found;
        let click = f.ui.input(|i| {
            i.pointer
                .primary_clicked()
                .then(|| i.pointer.interact_pos().map(|p| (i.time, p)))
                .flatten()
        });
        // Two clicks in a short time on one place (the toolkit's own count depends on the time
        // between two frames).
        let double = match (click, self.last_click) {
            (Some((now, at)), Some((before, was))) => {
                now - before <= DOUBLE_CLICK_SECONDS && at.distance(was) <= DOUBLE_CLICK_PX
            }
            _ => false,
        };
        if let Some(click) = click {
            self.last_click = (!double).then_some(click);
        }
        let clicked = click.map(|(_, at)| at);
        let mut effects = Vec::new();
        if self.editor.is_none() {
            let label = match (wanted, double.then_some(clicked).flatten()) {
                (Some((side, kind)), _) => self
                    .labels
                    .iter()
                    .find(|l| l.side == side && l.dimension.kind == kind),
                (None, Some(at)) => self
                    .labels
                    .iter()
                    .find(|l| l.rect.contains(at) && l.dimension.editable),
                (None, None) => None,
            };
            if label.is_some() && ctx.read_only {
                // The value cannot be typed into: the field does not open and the status bar
                // says why.
                effects.push(Effect::Hint(Hint::ReadOnly));
            } else if let Some(label) = label {
                self.editor = Some(Editor {
                    side: label.side,
                    kind: label.dimension.kind,
                    layout: ctx.layout.id,
                    sheet: ctx.sheet,
                    data: (f.loaded.layout_revision, f.loaded.sheet_revision),
                    at: label.rect.left_bottom() + Vec2::new(0.0, 2.0),
                    draft: field_text(label.dimension.value, unit, style),
                    base: field_text(label.dimension.value, unit, style),
                    error: None,
                    fresh: true,
                });
            }
        }
        // What the pointer does on a label is not a gesture of the sheet.
        input.block(|p| self.covers(screen(f.area, p)));
        if self.labels.iter().any(|l| l.over && l.dimension.editable)
            && self.editor.is_none()
            && !ctx.read_only
        {
            f.ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        effects.extend(self.run_editor(f, ctx, unit, style, input));
        effects
    }

    /// The labels of the sides that are shown, the ones that fit. The one a command asked for
    /// (`wanted`) is placed whether it fits or not: its field has to open where the command
    /// pointed to it.
    fn place(
        &self,
        f: &Frame<'_>,
        ctx: &Context<'_>,
        unit: Unit,
        style: DecimalStyle,
        hover: Option<Pos2>,
        wanted: Option<(Side, Kind)>,
    ) -> Vec<Label> {
        let painter = f.ui.painter();
        let colour = f.env.tokens.text_primary;
        let mut all: Vec<((bool, bool), Label)> = Vec::new();
        for panel in f.arrangement.panels.iter().filter(|p| !p.faded) {
            for dimension in dimension::dimensions(ctx, panel.side) {
                let line = [
                    project(f, ctx, panel, dimension.from),
                    project(f, ctx, panel, dimension.to),
                ];
                // Nothing of it on the surface. A gutter of no width stays: it is the one a
                // value is typed into first.
                let span = line[0].distance(line[1]);
                let asked = wanted == Some((panel.side, dimension.kind));
                if !asked
                    && !f
                        .area
                        .expand(40.0)
                        .intersects(Rect::from_two_pos(line[0], line[1]))
                {
                    continue;
                }
                let text = format!(
                    "{} {}",
                    field_text(dimension.value, unit, style),
                    unit_text(unit)
                );
                let galley =
                    painter.layout_no_wrap(text.clone(), FontId::proportional(size::XS), colour);
                let chip = galley.size() + Vec2::new(8.0, 4.0);
                let mid = line[0].lerp(line[1], 0.5);
                let across_x = dimension.horizontal;
                // The size of a slot lies outside its edge, clear of the grips on it. Other
                // dimensions sit on their line, or beside it when the line is shorter than the
                // chip is long.
                let along = if across_x { chip.x } else { chip.y };
                let centre = match dimension.kind {
                    Kind::Width(_) => mid + Vec2::new(0.0, chip.y / 2.0 + OUTSIDE_PX),
                    Kind::Height(_) => mid + Vec2::new(chip.x / 2.0 + OUTSIDE_PX, 0.0),
                    _ if span >= along + 8.0 => mid,
                    _ if across_x => mid - Vec2::new(0.0, chip.y / 2.0 + 6.0),
                    _ => mid + Vec2::new(chip.x / 2.0 + 6.0, 0.0),
                };
                let rect = Rect::from_center_size(centre, chip);
                let near = hover.is_some_and(|h| {
                    rect.contains(h) || distance_to_line(h, line[0], line[1]) <= NEAR_PX
                });
                let over = hover.is_some_and(|h| rect.contains(h));
                all.push((
                    (asked, near),
                    Label {
                        dimension,
                        side: panel.side,
                        line,
                        across_x,
                        rect,
                        text,
                        over,
                    },
                ));
            }
        }
        // The one a command asked for and the one the pointer is at stay; then the order the core
        // lists them in.
        all.sort_by_key(|(rank, _)| (!rank.0, !rank.1));
        let mut kept: Vec<Label> = Vec::new();
        for ((asked, _), label) in all {
            let fits = kept.iter().all(|k| {
                k.rect.center().distance(label.rect.center()) >= SPACING_PX
                    && !k.rect.expand(2.0).intersects(label.rect)
            });
            if asked || fits {
                kept.push(label);
            }
        }
        kept
    }

    /// The editor, if one is open: its field, and what came of it.
    fn run_editor(
        &mut self,
        f: &Frame<'_>,
        ctx: &Context<'_>,
        unit: Unit,
        style: DecimalStyle,
        input: &mut Input,
    ) -> Vec<Effect> {
        let Some(editor) = self.editor.as_mut() else {
            return Vec::new();
        };
        // The editor lives while its dimension does: another sheet, a layout that changed under
        // it (another window, an undo) or a selection that moved on close it.
        let alive = editor.layout == ctx.layout.id
            && editor.sheet == ctx.sheet
            && editor.data == (f.loaded.layout_revision, f.loaded.sheet_revision)
            && dimension::dimensions(ctx, editor.side)
                .iter()
                .any(|d| d.kind == editor.kind && d.editable);
        if !alive {
            self.editor = None;
            return Vec::new();
        }
        // While a value is typed the sheet takes no input.
        input.block_all();
        let done = show_editor(f, editor, unit, style);
        let Some(done) = done else {
            return Vec::new();
        };
        let (side, kind) = (editor.side, editor.kind);
        let effects = match done {
            Done::Close => Vec::new(),
            Done::Value(pt) => {
                let effects = dimension::edit(ctx, side, kind, pt);
                // A value that reads as a length but that this dimension cannot have (a slot of
                // no size, a gutter wider than its fields allow) stays as a draft with its
                // message, as an unreadable one does, and does not end in a bare failure.
                if matches!(effects.as_slice(), [Effect::Hint(Hint::Failed)]) {
                    editor.error = Some(InputError::OutOfRange);
                    return Vec::new();
                }
                effects
            }
        };
        self.editor = None;
        effects
    }

    /// Draws the lines and the labels.
    pub fn paint(&self, ctx: &Ctx<'_>) {
        let tokens = ctx.tokens;
        let ink = tokens.accent;
        for label in &self.labels {
            let [a, b] = label.line;
            let stroke = Stroke::new(1.0, ink.gamma_multiply(if label.over { 1.0 } else { 0.7 }));
            ctx.painter.line_segment([a, b], stroke);
            // The ends of the measured line.
            let across = if label.across_x {
                Vec2::new(0.0, 4.0)
            } else {
                Vec2::new(4.0, 0.0)
            };
            for end in [a, b] {
                ctx.painter
                    .line_segment([end - across, end + across], stroke);
            }
            let border = if label.over {
                ink
            } else if label.dimension.editable {
                tokens.border_strong
            } else {
                tokens.border
            };
            ctx.painter.rect_filled(label.rect, 3.0, tokens.surface_1);
            ctx.painter.rect_stroke(
                label.rect,
                3.0,
                Stroke::new(1.0, border),
                StrokeKind::Inside,
            );
            let text = if label.dimension.editable {
                tokens.text_primary
            } else {
                tokens.text_secondary
            };
            ctx.painter.text(
                label.rect.center(),
                egui::Align2::CENTER_CENTER,
                &label.text,
                FontId::proportional(size::XS),
                text,
            );
            if label.over && label.dimension.editable {
                let pencil = Rect::from_min_size(
                    Pos2::new(label.rect.right() + 3.0, label.rect.center().y - 6.0),
                    Vec2::splat(12.0),
                );
                icons::paint(ctx.painter, pencil, Icon::Pencil, ink);
            }
        }
    }
}

/// The decimal style of the language.
pub(super) fn style_of(texts: &Texts) -> DecimalStyle {
    match texts.lang() {
        Lang::De => DecimalStyle::Comma,
        Lang::En => DecimalStyle::Point,
    }
}

pub(super) fn unit_text(unit: Unit) -> &'static str {
    use spork_session::Units;
    unit_label(match unit {
        Unit::Cm => Units::Cm,
        Unit::In => Units::In,
        Unit::Pt => Units::Pt,
        _ => Units::Mm,
    })
}

/// A length of `pt` points as the number field shows it, in `unit`.
fn field_text(pt: f64, unit: Unit, style: DecimalStyle) -> String {
    number::text_of(
        NumberKind::Length(unit),
        Value::Length(Length::from_pt_in(pt, unit)),
        style,
    )
}

/// A point of the surface on the screen.
fn screen(area: Rect, p: ScreenPoint) -> Pos2 {
    Pos2::new(area.min.x + p.x as f32, area.min.y + p.y as f32)
}

/// A point of a side of the sheet on the screen.
fn project(f: &Frame<'_>, ctx: &Context<'_>, panel: &Panel, p: spork_geom::Point) -> Pos2 {
    screen(f.area, ctx.viewport.to_screen(panel.to_world(p)))
}

/// How far `p` is from the segment `a`–`b`.
fn distance_to_line(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let length_sq = ab.length_sq();
    if length_sq <= f32::EPSILON {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / length_sq).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// The Fluent message of what the editor edits.
pub(super) fn caption(kind: Kind) -> &'static str {
    match kind {
        Kind::Gutter(_) => "canvas-dimension-gutter",
        Kind::Margin(Edge::Left) => "canvas-dimension-margin-left",
        Kind::Margin(Edge::Right) => "canvas-dimension-margin-right",
        Kind::Margin(Edge::Bottom) => "canvas-dimension-margin-bottom",
        Kind::Margin(Edge::Top) => "canvas-dimension-margin-top",
        Kind::Width(_) => "canvas-dimension-width",
        Kind::Height(_) => "canvas-dimension-height",
    }
}

/// Reads what was typed: a length that is not negative, in points.
fn read(text: &str, unit: Unit, style: DecimalStyle) -> Result<f64, InputError> {
    match number::parse(NumberKind::Length(unit), text, style)? {
        Value::Length(length) if length.to_pt() >= 0.0 => Ok(length.to_pt()),
        _ => Err(InputError::OutOfRange),
    }
}

/// Draws the editor and says what came of it in this frame.
fn show_editor(
    f: &Frame<'_>,
    editor: &mut Editor,
    unit: Unit,
    style: DecimalStyle,
) -> Option<Done> {
    let tokens = f.env.tokens;
    let texts = f.env.texts;
    let id = f.ui.scope_id().with("dimension-editor");
    let edit_id = id.with("edit");
    let escape = f.ui.input(|i| i.key_pressed(Key::Escape));
    let mut done = None;
    let frame_ink = if editor.error.is_some() {
        tokens.danger
    } else {
        tokens.accent
    };
    Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(editor.at)
        .constrain_to(f.area)
        .show(f.ui.ctx(), |ui| {
            Pane::popup(ui.style())
                .stroke(Stroke::new(1.0, frame_ink))
                .show(ui, |ui| {
                    ui.set_width(EDITOR_WIDTH);
                    let name = ui.label(
                        egui::RichText::new(texts.get(caption(editor.kind)))
                            .size(size::XS)
                            .color(tokens.text_secondary),
                    );
                    let mut edit = TextEdit::singleline(&mut editor.draft)
                        .id(edit_id)
                        .align(egui::Align2::RIGHT_CENTER)
                        .desired_width(f32::INFINITY)
                        .font(FontId::proportional(size::MD));
                    if editor.error.is_some() {
                        edit = edit.text_color(tokens.danger);
                    }
                    let response = ui.add(edit).labelled_by(name.id);
                    if editor.fresh {
                        response.request_focus();
                        editor.fresh = false;
                    }
                    if response.gained_focus() {
                        select_all(ui, edit_id, &editor.draft);
                    }
                    if response.changed() {
                        editor.error = None;
                    }
                    if escape {
                        done = Some(Done::Close);
                    } else if response.lost_focus() {
                        if editor.draft == editor.base {
                            done = Some(Done::Close);
                        } else {
                            match read(&editor.draft, unit, style) {
                                Ok(pt) => done = Some(Done::Value(pt)),
                                Err(error) => editor.error = Some(error),
                            }
                        }
                    }
                    if let Some(error) = editor.error {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(texts.get(error.message_id()))
                                    .size(size::XS)
                                    .color(tokens.danger),
                            )
                            .sense(Sense::hover()),
                        );
                    }
                });
        });
    done
}

/// Selects the whole text of the edit, as a field of numbers does when it is entered.
fn select_all(ui: &Ui, edit_id: Id, text: &str) {
    use egui::text::{CCursor, CCursorRange};
    if let Some(mut state) = TextEdit::load_state(ui.ctx(), edit_id) {
        let end = text.chars().count();
        state
            .cursor
            .set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(end))));
        state.store(ui.ctx(), edit_id);
    }
}
