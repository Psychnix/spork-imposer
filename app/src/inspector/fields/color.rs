// SPDX-License-Identifier: GPL-3.0-or-later

//! The colour field of marks (`shell.md` 12.2, `MarkColor`): the kind (register colour, CMYK,
//! spot colour, per separation, white) and the values of the kind, with a swatch that is an
//! approximation of the colour on screen.

use egui::{Color32, Id, Role, Sense, Stroke, Ui, Vec2, WidgetInfo};
use spork_model::marks::MarkColor;

use super::choice::{Choice, Select, combo};
use super::group::How;
use super::number::{Event, NumberField, NumberKind, Value};
use super::row::{Ctx, Row, row};
use crate::design::{self, radius};

/// The kinds a mark colour can have, in the order of the list.
pub const KINDS: [Kind; 5] = [
    Kind::Registration,
    Kind::Process,
    Kind::Spot,
    Kind::PerSeparation,
    Kind::White,
];

/// The kind of a [`MarkColor`], without its values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// On all separations.
    Registration,
    /// Cyan, magenta, yellow, black.
    Process,
    /// A named spot colour with a tint.
    Spot,
    /// One patch per separation.
    PerSeparation,
    /// Knockout.
    White,
}

impl Kind {
    /// The kind of `color`.
    #[must_use]
    pub fn of(color: &MarkColor) -> Self {
        match color {
            MarkColor::Registration { .. } => Self::Registration,
            MarkColor::Process { .. } => Self::Process,
            MarkColor::Spot { .. } => Self::Spot,
            MarkColor::PerSeparation => Self::PerSeparation,
            MarkColor::White => Self::White,
        }
    }

    /// The Fluent message of the name.
    #[must_use]
    pub fn name_key(self) -> &'static str {
        match self {
            Self::Registration => "field-color-registration",
            Self::Process => "field-color-process",
            Self::Spot => "field-color-spot",
            Self::PerSeparation => "field-color-per-separation",
            Self::White => "field-color-white",
        }
    }

    /// The colour a switch to this kind starts with.
    #[must_use]
    pub fn start(self, spot_names: &[String]) -> MarkColor {
        match self {
            Self::Registration => MarkColor::Registration { tint: 1.0 },
            Self::Process => MarkColor::Process {
                c: 0.0,
                m: 0.0,
                y: 0.0,
                k: 1.0,
            },
            Self::Spot => MarkColor::Spot {
                name: spot_names.first().cloned().unwrap_or_default(),
                alt_cmyk: [0.0, 0.0, 0.0, 1.0],
                tint: 1.0,
            },
            Self::PerSeparation => MarkColor::PerSeparation,
            Self::White => MarkColor::White,
        }
    }
}

/// The colour on screen: the CMYK values mapped plainly to RGB. It is an approximation for the
/// swatch, never a conversion of the colour that is printed.
#[must_use]
pub fn swatch(color: &MarkColor) -> Color32 {
    fn cmyk(c: f64, m: f64, y: f64, k: f64) -> Color32 {
        let channel = |v: f64| {
            let value = ((1.0 - v.clamp(0.0, 1.0)) * (1.0 - k.clamp(0.0, 1.0)) * 255.0).round();
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            {
                value as u8
            }
        };
        Color32::from_rgb(channel(c), channel(m), channel(y))
    }
    let on_paper = |tint: f64| cmyk(0.0, 0.0, 0.0, tint.clamp(0.0, 1.0));
    match color {
        MarkColor::Registration { tint } => on_paper(*tint),
        MarkColor::Process { c, m, y, k } => cmyk(*c, *m, *y, *k),
        MarkColor::Spot {
            alt_cmyk: [c, m, y, k],
            tint,
            ..
        } => {
            let t = tint.clamp(0.0, 1.0);
            cmyk(c * t, m * t, y * t, k * t)
        }
        MarkColor::PerSeparation => Color32::from_gray(128),
        MarkColor::White => Color32::WHITE,
    }
}

/// What the user did in a colour field.
#[derive(Clone, Debug, PartialEq)]
pub struct ColorEvent {
    /// The whole colour after the change (the caller sends it as one object).
    pub color: MarkColor,
    /// How it changed (an input, an arrow key, a drag on a label).
    pub how: How,
}

/// The colour field. `color` is `None` for a mixed selection.
#[derive(Debug)]
pub struct ColorField<'a> {
    id: Id,
    color: Option<&'a MarkColor>,
    spot_names: &'a [String],
    read_only: bool,
}

impl<'a> ColorField<'a> {
    /// A field with the identity `id_salt` (unique within its panel). `spot_names` are the spot
    /// colours of the sources, from the analysis.
    #[must_use]
    pub fn new(
        id_salt: impl std::hash::Hash + std::fmt::Debug,
        color: Option<&'a MarkColor>,
        spot_names: &'a [String],
    ) -> Self {
        Self {
            id: Id::unique(id_salt),
            color,
            spot_names,
            read_only: false,
        }
    }

    /// Readable and focusable, but not editable.
    #[must_use]
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Draws the kind with the swatch and the values of the kind.
    pub fn show(self, ui: &mut Ui, ctx: &Ctx<'_>, spec: &Row<'_>) -> Option<ColorEvent> {
        let id = ui.make_persistent_id(self.id);
        let names: Vec<String> = KINDS.iter().map(|k| ctx.texts.get(k.name_key())).collect();
        let options: Vec<Choice<'_>> = names.iter().map(|n| Choice::new(n)).collect();
        let selected = self
            .color
            .and_then(|c| KINDS.iter().position(|k| *k == Kind::of(c)));
        let shown = match selected {
            Some(i) => names[i].clone(),
            None => ctx.texts.get("field-mixed"),
        };
        let swatch_name = ctx.texts.get("field-color-swatch");
        let mut picked = None;
        // The swatch and the list of kinds share the input cell of the row.
        row(ui, ctx, spec, |ui, label| {
            if let Some(color) = self.color {
                paint_swatch(ui, swatch(color), &swatch_name);
            }
            picked = combo(
                ui,
                id.with("kind"),
                label,
                &shown,
                selected,
                &options,
                self.read_only,
            );
        });
        let mut out = None;
        if let Some(index) = picked {
            let kind = KINDS[index];
            if self.color.map(Kind::of) != Some(kind) {
                out = Some(ColorEvent {
                    color: kind.start(self.spot_names),
                    how: How::Commit,
                });
            }
        }
        if let Some(color) = self.color
            && let Some(event) = self.values(ui, ctx, id, color)
        {
            out = Some(event);
        }
        out
    }

    /// The fields of the values of the kind.
    fn values(&self, ui: &mut Ui, ctx: &Ctx<'_>, id: Id, color: &MarkColor) -> Option<ColorEvent> {
        let percent = NumberKind::Percent {
            range: Some((0.0, 100.0)),
        };
        let mut out = None;
        let mut number =
            |ui: &mut Ui, key: &str, label: &str, fraction: f64| -> Option<(f64, How)> {
                let spec = Row {
                    label,
                    ..Row::default()
                };
                let event =
                    NumberField::new(id.with(key), percent, Some(Value::Number(fraction * 100.0)))
                        .read_only(self.read_only)
                        .show(ui, ctx, &spec)?;
                let (Event::Commit(Value::Number(v))
                | Event::Step {
                    value: Value::Number(v),
                    ..
                }
                | Event::Drag {
                    value: Value::Number(v),
                    ..
                }) = event
                else {
                    return None;
                };
                let how = match event {
                    Event::Commit(_) => How::Commit,
                    Event::Step { replace_last, .. } => How::Step { replace_last },
                    Event::Drag { phase, .. } => How::Drag(phase),
                };
                Some((v / 100.0, how))
            };
        match color {
            MarkColor::Registration { tint } => {
                if let Some((t, how)) =
                    number(ui, "tint", &ctx.texts.get("field-color-tint"), *tint)
                {
                    out = Some(ColorEvent {
                        color: MarkColor::Registration { tint: t },
                        how,
                    });
                }
            }
            MarkColor::Process { c, m, y, k } => {
                let mut next = [*c, *m, *y, *k];
                for (i, letter) in ["C", "M", "Y", "K"].into_iter().enumerate() {
                    if let Some((v, how)) = number(ui, letter, letter, next[i]) {
                        next[i] = v;
                        out = Some(ColorEvent {
                            color: MarkColor::Process {
                                c: next[0],
                                m: next[1],
                                y: next[2],
                                k: next[3],
                            },
                            how,
                        });
                    }
                }
            }
            MarkColor::Spot {
                name,
                alt_cmyk,
                tint,
            } => {
                out = self.spot(ui, ctx, id, name, *alt_cmyk, *tint, &mut number);
            }
            MarkColor::PerSeparation | MarkColor::White => {}
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn spot(
        &self,
        ui: &mut Ui,
        ctx: &Ctx<'_>,
        id: Id,
        name: &str,
        alt: [f64; 4],
        tint: f64,
        number: &mut impl FnMut(&mut Ui, &str, &str, f64) -> Option<(f64, How)>,
    ) -> Option<ColorEvent> {
        let mut out = None;
        // The names of the sources, and the one in use even when no source has it.
        let mut known: Vec<&str> = self.spot_names.iter().map(String::as_str).collect();
        if !name.is_empty() && !known.contains(&name) {
            known.push(name);
        }
        let options: Vec<Choice<'_>> = known.iter().map(|n| Choice::new(n)).collect();
        let selected = known.iter().position(|n| *n == name);
        let spec = Row {
            label: &ctx.texts.get("field-color-spot-name"),
            ..Row::default()
        };
        if let Some(index) = Select::new(id.with("spot"), &options, selected)
            .read_only(self.read_only)
            .show(ui, ctx, &spec)
        {
            out = Some(ColorEvent {
                color: MarkColor::Spot {
                    name: known[index].to_owned(),
                    alt_cmyk: alt,
                    tint,
                },
                how: How::Commit,
            });
        }
        if let Some((t, how)) = number(ui, "spot-tint", &ctx.texts.get("field-color-tint"), tint) {
            out = Some(ColorEvent {
                color: MarkColor::Spot {
                    name: name.to_owned(),
                    alt_cmyk: alt,
                    tint: t,
                },
                how,
            });
        }
        let mut next = alt;
        for (i, letter) in ["C", "M", "Y", "K"].into_iter().enumerate() {
            let key = format!("alt-{letter}");
            let label = ctx.texts.fmt("field-color-alt", &[("channel", letter)]);
            if let Some((v, how)) = number(ui, &key, &label, next[i]) {
                next[i] = v;
                out = Some(ColorEvent {
                    color: MarkColor::Spot {
                        name: name.to_owned(),
                        alt_cmyk: next,
                        tint,
                    },
                    how,
                });
            }
        }
        out
    }
}

/// The swatch: a square with the approximate colour and a thin outline.
fn paint_swatch(ui: &mut Ui, colour: Color32, name: &str) {
    let t = design::current(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, name));
    let painter = ui.painter();
    painter.rect_filled(rect, radius::FIELD, colour);
    painter.rect_stroke(
        rect,
        radius::FIELD,
        Stroke::new(1.0, t.border_strong),
        egui::StrokeKind::Inside,
    );
}
