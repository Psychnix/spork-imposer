// SPDX-License-Identifier: GPL-3.0-or-later

//! The row every field sits in (`shell.md` 12.2): label, the column of the origin symbol (24 ×
//! 24 px), the input and the unit, with the message of the check under the field. A dock narrower
//! than 280 px puts the label above the input.

use egui::{
    Align, CursorIcon, Label, Layout, Response, RichText, Role, Sense, Ui, Vec2, WidgetInfo,
};
use spork_geom::DecimalStyle;

use crate::design::icons::{self, Icon};
use crate::design::{self, chrome, size, space};
use crate::texts::Texts;

/// A dock narrower than this puts the label above the input.
pub const NARROW: f32 = 280.0;

/// What a field needs from the program: the texts and the way numbers are written.
#[derive(Clone, Copy, Debug)]
pub struct Ctx<'a> {
    /// The texts of the language.
    pub texts: &'a Texts,
    /// Decimal comma in German, point in English (`7.1` no. 16).
    pub style: DecimalStyle,
}

impl<'a> Ctx<'a> {
    /// The context of `texts`: the decimal style follows the language.
    #[must_use]
    pub fn new(texts: &'a Texts) -> Self {
        let style = match texts.lang() {
            spork_i18n::Lang::De => DecimalStyle::Comma,
            spork_i18n::Lang::En => DecimalStyle::Point,
        };
        Self { texts, style }
    }
}

/// Where the value of a field comes from (`panels-core.md` 5.2). The first rule that applies
/// wins; without one the column stays empty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Origin {
    /// Nothing to say.
    #[default]
    None,
    /// `✎` set by hand over the automatic value; a click goes back to automatic.
    Manual,
    /// `ƒ` computed by the engine or the analysis.
    Computed,
    /// `⬡` equal to a preset.
    Preset,
    /// `↳` inherited from a higher level.
    Inherited,
}

impl Origin {
    /// The Fluent message of the state a screen reader says after the value of the field.
    #[must_use]
    pub fn state_key(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Manual => Some("field-origin-state-manual"),
            Self::Computed => Some("field-origin-state-computed"),
            Self::Preset => Some("field-origin-state-preset"),
            Self::Inherited => Some("field-origin-state-inherited"),
        }
    }

    /// The Fluent message of the name (`inspector.ftl`).
    #[must_use]
    pub fn name_key(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Manual => Some("field-origin-manual"),
            Self::Computed => Some("field-origin-computed"),
            Self::Preset => Some("field-origin-preset"),
            Self::Inherited => Some("field-origin-inherited"),
        }
    }
}

/// How serious the message under a field is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// The value cannot be used.
    Error,
    /// The value is allowed but doubtful.
    Warning,
    /// A hint.
    Info,
}

/// A message of the check, shown under the field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    /// How serious.
    pub level: Level,
    /// The text, already in the language of the interface.
    pub text: String,
}

impl Message {
    /// An error message.
    #[must_use]
    pub fn error(text: impl Into<String>) -> Self {
        Self {
            level: Level::Error,
            text: text.into(),
        }
    }
}

/// The context menu of the label of a row: draws its entries.
#[derive(Clone, Copy)]
pub struct Menu<'a>(pub &'a dyn Fn(&mut Ui));

impl std::fmt::Debug for Menu<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Menu")
    }
}

/// What the row around a field shows.
#[derive(Clone, Debug, Default)]
pub struct Row<'a> {
    /// The label.
    pub label: &'a str,
    /// The origin symbol.
    pub origin: Origin,
    /// The tooltip of the origin symbol (the target value of the reset, the name of the preset).
    pub origin_hint: Option<&'a str>,
    /// The unit behind the input.
    pub unit: Option<&'a str>,
    /// The message under the field.
    pub message: Option<&'a Message>,
    /// The label can be dragged to change the value (the number field).
    pub drag_label: bool,
    /// How many lines tall the input is (0 and 1: one line; more for a text area).
    pub lines: u8,
    /// Set to `true` when the origin symbol `✎` is clicked or activated with the keyboard: the
    /// caller then sends the reset (`panels-core.md` 5.2.1). The components pass the row on, so
    /// every field reports it the same way.
    pub reset: Option<&'a std::cell::Cell<bool>>,
    /// The context menu of the label (sharing the field as a template parameter).
    pub menu: Option<Menu<'a>>,
    /// A small badge before the label, with its tooltip (the template parameter the field is
    /// shared as).
    pub badge: Option<(&'a str, &'a str)>,
}

/// What the row gives back besides the result of the input.
#[derive(Debug)]
pub struct RowOut<R> {
    /// What the input returned.
    pub inner: R,
    /// The label (drag it for a number field).
    pub label: Response,
    /// The origin symbol, when there is one: a click resets (`Origin::Manual`).
    pub origin: Option<Response>,
}

/// What a screen reader says after the value of an input: its unit and where the value comes
/// from ("mm, manually overridden").
#[must_use]
pub fn description(ctx: &Ctx<'_>, spec: &Row<'_>) -> Option<String> {
    let parts: Vec<String> = spec
        .unit
        .map(str::to_owned)
        .into_iter()
        .chain(spec.origin.state_key().map(|key| ctx.texts.get(key)))
        .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// Draws the row and calls `input` for the input cell; it gets the label's response, which a
/// number field reads for the drag.
pub fn row<R>(
    ui: &mut Ui,
    ctx: &Ctx<'_>,
    spec: &Row<'_>,
    input: impl FnOnce(&mut Ui, &Response) -> R,
) -> RowOut<R> {
    let appearance = design::current_appearance(ui.ctx());
    let height = design::row_height(appearance.density) * f32::from(spec.lines.max(1));
    let tall = spec.lines > 1;
    let narrow = ui.available_width() < NARROW;
    let mut origin = None;
    let mut label = None;
    let mut inner = None;
    ui.vertical(|ui| {
        if narrow {
            label = Some(label_cell(ui, spec, height));
            horizontal(ui, tall, |ui| {
                origin = origin_cell(ui, ctx, spec);
                note_reset(spec, origin.as_ref());
                let width = (ui.available_width() - unit_width(ui, spec)).max(40.0);
                inner = Some(input_cell(ui, width, height, tall, label.as_ref(), input));
                unit_cell(ui, spec);
            });
        } else {
            horizontal(ui, tall, |ui| {
                let label_width = (ui.available_width() * 0.38).clamp(80.0, 160.0);
                let align = if tall { Align::Min } else { Align::Center };
                label = Some(
                    ui.allocate_ui_with_layout(
                        Vec2::new(label_width, height),
                        Layout::left_to_right(align),
                        |ui| {
                            // The column keeps its width: the inputs of all rows start together.
                            ui.set_min_size(Vec2::new(label_width, height));
                            label_cell(ui, spec, height)
                        },
                    )
                    .inner,
                );
                origin = origin_cell(ui, ctx, spec);
                note_reset(spec, origin.as_ref());
                let width = (ui.available_width() - unit_width(ui, spec)).max(40.0);
                inner = Some(input_cell(ui, width, height, tall, label.as_ref(), input));
                unit_cell(ui, spec);
            });
        }
        if let Some(message) = spec.message {
            message_line(ui, message);
        }
    });
    RowOut {
        inner: inner.expect("the input was drawn"),
        label: label.expect("the label was drawn"),
        origin,
    }
}

/// Tells the caller that the symbol of a manual value was clicked.
fn note_reset(spec: &Row<'_>, origin: Option<&Response>) {
    if let (Some(flag), Some(response)) = (spec.reset, origin)
        && spec.origin == Origin::Manual
        && response.clicked()
    {
        flag.set(true);
    }
}

/// The ring round a custom-drawn field that has the keyboard focus.
pub fn focus_ring(ui: &Ui, response: &Response, rect: egui::Rect) {
    if response.has_focus() {
        let t = design::current(ui.ctx());
        let width = design::current_appearance(ui.ctx()).look.focus_width();
        ui.painter().rect_stroke(
            rect.shrink(width * 0.5),
            design::radius::FIELD,
            egui::Stroke::new(width, t.accent),
            egui::StrokeKind::Inside,
        );
    }
}

/// A horizontal line whose cells sit at the top when the input is tall.
fn horizontal<R>(ui: &mut Ui, tall: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    if tall {
        ui.horizontal_top(add).inner
    } else {
        ui.horizontal(add).inner
    }
}

fn label_cell(ui: &mut Ui, spec: &Row<'_>, height: f32) -> Response {
    let t = design::current(ui.ctx());
    let text = RichText::new(spec.label)
        .size(size::SM)
        .color(t.text_secondary);
    let sense = if spec.drag_label {
        Sense::click_and_drag()
    } else if spec.menu.is_some() {
        Sense::click()
    } else {
        Sense::hover()
    };
    if let Some((badge, hint)) = spec.badge {
        ui.label(RichText::new(badge).size(size::XS).color(t.accent))
            .on_hover_text(hint);
    }
    let response = ui.add(Label::new(text).sense(sense).truncate());
    let _ = height;
    if let Some(menu) = spec.menu {
        response.context_menu(|ui| (menu.0)(ui));
    }
    if spec.drag_label {
        response.on_hover_cursor(CursorIcon::ResizeHorizontal)
    } else {
        response
    }
}

fn origin_cell(ui: &mut Ui, ctx: &Ctx<'_>, spec: &Row<'_>) -> Option<Response> {
    let side = Vec2::splat(chrome::TARGET);
    let Some(key) = spec.origin.name_key() else {
        // The column stays: the inputs of all rows start at the same place.
        ui.allocate_exact_size(side, Sense::hover());
        return None;
    };
    let clickable = matches!(spec.origin, Origin::Manual);
    let (rect, response) = ui.allocate_exact_size(
        side,
        if clickable {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let name = if clickable {
        ctx.texts.fmt(key, &[("field", spec.label)])
    } else {
        ctx.texts.get(key)
    };
    let role = if clickable { Role::Button } else { Role::Label };
    response.widget_info(|| WidgetInfo::labeled(role, true, &name));
    let t = design::current(ui.ctx());
    let colour = if response.hovered() || response.has_focus() {
        t.text_primary
    } else {
        t.text_secondary
    };
    let painter = ui.painter();
    if clickable && (response.hovered() || response.has_focus()) {
        painter.rect_filled(rect, design::radius::FIELD, t.surface_2);
    }
    let glyph = rect.shrink(4.0);
    match spec.origin {
        Origin::Manual => icons::paint(painter, glyph, Icon::Pencil, colour),
        Origin::Preset => icons::paint(painter, glyph, Icon::Hexagon, colour),
        Origin::Computed | Origin::Inherited => {
            let text = if spec.origin == Origin::Computed {
                "ƒ"
            } else {
                "↳"
            };
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                text,
                egui::FontId::proportional(size::MD),
                colour,
            );
        }
        Origin::None => {}
    }
    let hint = match spec.origin_hint {
        Some(hint) => format!("{name}: {hint}"),
        None => name,
    };
    Some(response.on_hover_text(hint))
}

/// What the unit takes behind the input: the gap and the text, at least a fixed column so the
/// inputs of rows with different units end together.
fn unit_width(ui: &Ui, spec: &Row<'_>) -> f32 {
    let Some(unit) = spec.unit else {
        return 0.0;
    };
    let text = ui.painter().layout_no_wrap(
        unit.to_owned(),
        egui::FontId::proportional(size::SM),
        egui::Color32::PLACEHOLDER,
    );
    (ui.spacing().item_spacing.x + text.size().x.ceil()).max(space::S6 + space::S2)
}

fn input_cell<R>(
    ui: &mut Ui,
    width: f32,
    height: f32,
    tall: bool,
    label: Option<&Response>,
    input: impl FnOnce(&mut Ui, &Response) -> R,
) -> R {
    let none;
    let label = match label {
        Some(label) => label,
        None => {
            none = ui.label("");
            &none
        }
    };
    ui.allocate_ui_with_layout(
        Vec2::new(width, height),
        Layout::left_to_right(if tall { Align::Min } else { Align::Center }),
        |ui| input(ui, label),
    )
    .inner
}

fn unit_cell(ui: &mut Ui, spec: &Row<'_>) {
    if let Some(unit) = spec.unit {
        let t = design::current(ui.ctx());
        ui.label(RichText::new(unit).size(size::SM).color(t.text_secondary));
    }
}

/// The message of the check: symbol and text in the colour of its level, under the field.
fn message_line(ui: &mut Ui, message: &Message) {
    let t = design::current(ui.ctx());
    let (icon, colour) = match message.level {
        Level::Error => (Icon::Error, t.danger),
        Level::Warning => (Icon::Warning, t.warning),
        Level::Info => (Icon::Info, t.info),
    };
    ui.horizontal(|ui| {
        ui.add_space(space::S1);
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
        icons::paint(ui.painter(), rect, icon, colour);
        let response = ui.label(RichText::new(&message.text).size(size::SM).color(colour));
        response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &message.text));
    });
}
