// SPDX-License-Identifier: GPL-3.0-or-later

//! What dragging a gutter changes (spec `canvas` 6.3).

use serde_json::Value;
use spork_geom::{Length, Unit};
use spork_model::common::{EntityPath, LayoutId, PropertyPath};
use spork_model::job::Binding;
use spork_model::layout::{Generator, GuideOrientation, Layout, Spacing, StripCellParams};
use spork_model::{ImposedSheet, Job};
use spork_session::Command;

use crate::gesture::Context;
use crate::scene::{EPS, EdgeRole, Gutter, SlotView};

/// One layout field a gutter drag changes: `value = start + factor·Δ`.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    /// JSON pointer in the layout.
    pub pointer: String,
    /// Change of the field per point of drag.
    pub factor: f64,
    /// Value when the drag starts.
    pub start: Length,
}

/// The half of a gutter the pointer grabbed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grab {
    /// Left (vertical gutter) or bottom (horizontal gutter) half.
    Low,
    /// Right or top half.
    High,
}

/// What a draggable gutter changes.
#[derive(Clone, Debug, PartialEq)]
pub struct GutterTarget {
    /// Layout of the fields.
    pub layout: LayoutId,
    /// Width of the gutter in the scene, in points.
    pub width: f64,
    /// Fields when the low half is grabbed.
    pub low: Vec<Param>,
    /// Fields when the high half is grabbed.
    pub high: Vec<Param>,
    /// Fields with `Alt` held: both sides by half each when their roles differ.
    pub split: Vec<Param>,
}

impl GutterTarget {
    /// The fields for a grab.
    #[must_use]
    pub fn params(&self, grab: Grab, alt: bool) -> &[Param] {
        match (alt, grab) {
            (true, _) => &self.split,
            (false, Grab::Low) => &self.low,
            (false, Grab::High) => &self.high,
        }
    }

    /// The commands that widen the gutter by `delta` points: every field at its start value
    /// plus `factor·delta`, never below zero, rounded by `round` (points to points) and written
    /// in `unit`.
    #[must_use]
    pub fn commands(
        &self,
        grab: Grab,
        alt: bool,
        delta: f64,
        unit: Unit,
        round: impl Fn(f64) -> f64,
    ) -> Vec<Command> {
        self.params(grab, alt)
            .iter()
            .map(|p| {
                let pt = round((p.start.to_pt() + p.factor * delta).max(0.0)).max(0.0);
                Command::SetProperty {
                    path: PropertyPath {
                        target: EntityPath::Layout { id: self.layout },
                        pointer: p.pointer.clone(),
                    },
                    value: length_value(Length::from_pt_in(pt, unit)),
                }
            })
            .collect()
    }

    /// The commands that give the gutter the absolute `width` (points): the inline dimension of
    /// spec `ui/canvas` 7. Both sides move by half each when their roles differ (`Alt` of the
    /// drag), nothing is rounded, and no field goes below zero.
    #[must_use]
    pub fn commands_for_width(&self, width: f64, unit: Unit) -> Vec<Command> {
        self.commands(Grab::Low, true, width - self.width, unit, |v| v)
    }
}

/// The commands of a gutter as one: a single field is its own command; the two fields of a
/// cell become one command on the whole `cell` (the value it has now), so that a change is never
/// half written. `None` when they cannot be joined.
#[must_use]
pub(crate) fn one_command(
    ctx: &Context<'_>,
    cell: Option<&Value>,
    commands: Vec<Command>,
) -> Option<Command> {
    match (commands.len(), cell) {
        (1, _) => commands.into_iter().next(),
        (_, Some(cell)) => {
            let mut cell = cell.clone();
            for c in commands {
                if let Command::SetProperty { path, value } = c
                    && let Some(field) = path.pointer.strip_prefix("/generator/cell/")
                    && let Value::Object(map) = &mut cell
                {
                    map.insert(field.to_owned(), value);
                }
            }
            Some(ctx.layout_property("/generator/cell", cell))
        }
        _ => None,
    }
}

/// A length in the job file format.
#[must_use]
pub fn length_value(length: Length) -> Value {
    serde_json::to_value(length).unwrap_or(Value::Null)
}

/// The binding of the product a layout places: from its first part, else from the part of the
/// first placed page (as the engine does).
#[must_use]
pub fn binding_of(job: &Job, layout: &Layout, sheet: &ImposedSheet) -> Binding {
    if let Some((product, _)) = layout.parts.first().and_then(|&id| job.part(id)) {
        return product.binding;
    }
    let first = sheet.front.placements.iter().find_map(|p| p.logical_page);
    first
        .and_then(|page| {
            job.products
                .iter()
                .find(|product| product.parts.iter().any(|part| part.pages.contains(&page)))
        })
        .map(|product| product.binding)
        .unwrap_or_default()
}

/// Cell margins of signature pages, as the engine takes them (lip and milling margin fall back
/// to the binding's).
struct Margins {
    head: f64,
    foot: f64,
    face: f64,
    /// Half the spine gap plus the milling margin.
    spine: f64,
    lip: f64,
}

impl Margins {
    fn of(cell: &StripCellParams, binding: Binding) -> Self {
        let or = |own: f64, other: f64| if own > 0.0 { own } else { other };
        let (lip, milling) = match binding {
            Binding::SaddleStitch { lip } => (lip.to_pt(), 0.0),
            Binding::PerfectBound { milling } => (0.0, milling.to_pt()),
            _ => (0.0, 0.0),
        };
        Self {
            head: cell.trim_head.to_pt(),
            foot: cell.trim_foot.to_pt(),
            face: cell.trim_face.to_pt(),
            spine: cell.spine.to_pt() / 2.0 + or(cell.milling.to_pt(), milling),
            lip: or(cell.lip.to_pt(), lip),
        }
    }

    /// The widths an edge of `role` may take; the face may carry the lip.
    fn widths(&self, role: EdgeRole) -> Vec<f64> {
        match role {
            EdgeRole::Head => vec![self.head],
            EdgeRole::Foot => vec![self.foot],
            EdgeRole::Spine => vec![self.spine],
            EdgeRole::Face => vec![self.face, self.face + self.lip],
        }
    }

    /// Whether `width` is the sum of an edge of each role plus `extra`.
    fn fits(&self, low: EdgeRole, high: EdgeRole, extra: f64, width: f64) -> bool {
        self.widths(low).iter().any(|a| {
            self.widths(high)
                .iter()
                .any(|b| (a + b + extra - width).abs() <= EPS)
        })
    }
}

/// The cell field of a role and its change per point of the field (the spine field counts
/// half on each side).
fn cell_field(cell: &StripCellParams, role: EdgeRole) -> (&'static str, f64, Length) {
    match role {
        EdgeRole::Head => ("/generator/cell/trim_head", 1.0, cell.trim_head),
        EdgeRole::Foot => ("/generator/cell/trim_foot", 1.0, cell.trim_foot),
        EdgeRole::Face => ("/generator/cell/trim_face", 1.0, cell.trim_face),
        EdgeRole::Spine => ("/generator/cell/spine", 0.5, cell.spine),
    }
}

fn param(pointer: &str, factor: f64, start: Length) -> Param {
    Param {
        pointer: pointer.to_owned(),
        factor,
        start,
    }
}

fn single(layout: LayoutId, width: f64, p: Param) -> GutterTarget {
    GutterTarget {
        layout,
        width,
        low: vec![p.clone()],
        high: vec![p.clone()],
        split: vec![p],
    }
}

/// What dragging `gutter` changes, or `None` when it cannot be dragged: its generator has no
/// such field, or its width does not follow from the fields alone (spec 6.3, check).
#[must_use]
pub fn gutter_target(
    layout: &Layout,
    binding: Binding,
    gutter: &Gutter,
    slots: &[SlotView],
) -> Option<GutterTarget> {
    let width = gutter.width();
    let vertical = gutter.orientation == GuideOrientation::Vertical;
    let id = layout.id;
    match &layout.generator {
        Generator::Signature { cell, .. } => {
            let m = Margins::of(cell, binding);
            let (low, high) = (gutter.low_role?, gutter.high_role?);
            if gutter.folded {
                if !m.fits(low, high, 0.0, width) {
                    return None;
                }
                let (lp, lk, ls) = cell_field(cell, low);
                let (hp, hk, hs) = cell_field(cell, high);
                if low == high {
                    // Both edges take the same field: it counts twice.
                    return Some(single(id, width, param(lp, 1.0 / (2.0 * lk), ls)));
                }
                Some(GutterTarget {
                    layout: id,
                    width,
                    low: vec![param(lp, 1.0 / lk, ls)],
                    high: vec![param(hp, 1.0 / hk, hs)],
                    split: vec![param(lp, 0.5 / lk, ls), param(hp, 0.5 / hk, hs)],
                })
            } else {
                let (pointer, gap) = if vertical {
                    ("/generator/cell/cut_gutter_v", cell.cut_gutter_v)
                } else {
                    ("/generator/cell/cut_gutter_h", cell.cut_gutter_h)
                };
                m.fits(low, high, gap.to_pt(), width)
                    .then(|| single(id, width, param(pointer, 1.0, gap)))
            }
        }
        Generator::StepRepeat { spacing, .. } => {
            let (pointer, value, predicted) = match (spacing, vertical) {
                (Spacing::Gutters { h, .. }, true) => ("/generator/spacing/h", *h, h.to_pt()),
                (Spacing::Gutters { v, .. }, false) => ("/generator/spacing/v", *v, v.to_pt()),
                (Spacing::Pitch { x, y, .. }, _) => {
                    let low = slots.iter().find(|s| gutter.low.first() == Some(&s.key))?;
                    if vertical {
                        ("/generator/spacing/x", *x, x.to_pt() - low.trim.width())
                    } else {
                        ("/generator/spacing/y", *y, y.to_pt() - low.trim.height())
                    }
                }
            };
            ((predicted - width).abs() <= EPS)
                .then(|| single(id, width, param(pointer, 1.0, value)))
        }
        Generator::NUpSequential { .. } | Generator::CutStack { .. } => {
            let (pointer, value) = if vertical {
                ("/gutters/between_columns", layout.gutters.between_columns)
            } else {
                ("/gutters/between_rows", layout.gutters.between_rows)
            };
            ((value.to_pt() - width).abs() <= EPS)
                .then(|| single(id, width, param(pointer, 1.0, value)))
        }
        Generator::Gang { .. } | Generator::Tiling { .. } | Generator::Manual { .. } => None,
    }
}
