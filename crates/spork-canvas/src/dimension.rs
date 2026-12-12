// SPDX-License-Identifier: GPL-3.0-or-later

//! The dimensions of the sheet and what typing one writes (spec `ui/canvas` 7): the width of each
//! gutter, the four margins between the block and the paper, and the size of the selected slots.
//!
//! The core lists them with the line they measure and whether there is a command that changes
//! them; the toolkit draws the labels and opens the field. Typing a value is one step of the
//! history: a `begin_tx` with the text of the change, one `dispatch` that only goes through when
//! the sheet is the one the user saw, and a `commit_tx`.

use spork_geom::{Length, Point, Quadrant, Rotation, Side, Size};
use spork_model::layout::{
    BlockAlignment, Generator, GuideOrientation, SlotKey, SlotRotation, WorkStyle,
};
use spork_session::{Command, Label, Request};

use crate::gesture::{Context, Effect, Hint};
use crate::gutter::{gutter_target, length_value, one_command};
use crate::scene::SlotView;

/// The tolerance when a displayed size is matched against a field, in points.
const NEAR: f64 = 0.01;

/// An edge of the block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// Left.
    Left,
    /// Right.
    Right,
    /// Bottom.
    Bottom,
    /// Top.
    Top,
}

/// What a dimension measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The gutter with this index in the scene.
    Gutter(usize),
    /// The space between the block and the paper at an edge.
    Margin(Edge),
    /// The width of a selected slot.
    Width(SlotKey),
    /// The height of a selected slot.
    Height(SlotKey),
}

/// One dimension on a side of the sheet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dimension {
    /// What it measures.
    pub kind: Kind,
    /// The length in points (negative where the block lies over the edge of the paper).
    pub value: f64,
    /// Where the measured line starts, in sheet points of the side.
    pub from: Point,
    /// Where it ends.
    pub to: Point,
    /// The line runs along the x axis of the side. It does not follow from the two points: a
    /// gutter of no width has the same one at both ends.
    pub horizontal: bool,
    /// Whether a command changes it.
    pub editable: bool,
}

/// The field of a generator that holds the size a slot shows.
enum Field {
    /// The definition of a slot of free montage; `true` where the slot is turned a quarter and
    /// shows the other side of its rectangle as its width.
    Manual(usize, bool),
    /// `/generator/slot_size/<w|h>`.
    Size(&'static str),
}

/// A quarter turn that swaps width and height.
fn swaps(turn: Quadrant) -> bool {
    turn.rotate_size(Size::new(1.0, 2.0)).w > 1.5
}

/// The rotation that decides the shape of the slot `key` where an override sets one: its own
/// override, else the one of the slot it repeats. `form::backing` takes the slots of the back, and
/// the turned half of a doubled form (work and turn, work and tumble), from the front slots after
/// their overrides, so a front slot that an override turned shows its turned size on every copy
/// that has no override of its own (an override of the copy replaces it).
fn override_rotation(ctx: &Context<'_>, key: SlotKey) -> Option<Rotation> {
    let of = |key: SlotKey| {
        ctx.layout
            .overrides
            .iter()
            .rev()
            .filter(|o| o.slot == key)
            .find_map(|o| o.rotation)
    };
    of(key).or_else(|| {
        let index = match key.side {
            Side::Back => key.index,
            Side::Front => {
                let doubled = matches!(
                    ctx.layout.sheet.work_style,
                    WorkStyle::WorkAndTurn | WorkStyle::WorkAndTumble
                );
                // The copies are numbered after the slots of the block.
                let block = u32::try_from(ctx.scene(Side::Front)?.slots.len() / 2).ok()?;
                if !doubled || block == 0 {
                    return None;
                }
                key.index.checked_sub(block)?
            }
        };
        of(SlotKey {
            side: Side::Front,
            index,
        })
    })
}

/// The field that gives the displayed `width` (else height) of `slot`, or `None` where nothing
/// of the generator sets it alone: signatures take the size from the final format, ganged and
/// tiled forms have their own, free montage has no field for a turned slot, and a column or
/// row that has a width or height of its own has no say from the slot size.
///
/// The override of a slot can turn it: a quarter turn replaces the rotation of the generator and
/// swaps what is shown (so the width is the other field), and a free angle shows the bounding box
/// of the turned slot, which no field holds.
fn slot_field(ctx: &Context<'_>, side: Side, slot: &SlotView, width: bool) -> Option<Field> {
    let turned_by_override = match override_rotation(ctx, slot.key) {
        Some(Rotation::Free(_)) => return None,
        Some(Rotation::Quadrant(turn)) => Some(turn),
        None => None,
    };
    match &ctx.layout.generator {
        Generator::Manual { slots } => {
            let index = usize::try_from(slot.key.index).ok()?;
            let def = slots.get(index)?;
            (side == Side::Front && def.rotation == Rotation::Quadrant(Quadrant::R0))
                .then_some(Field::Manual(index, turned_by_override.is_some_and(swaps)))
        }
        Generator::StepRepeat {
            slot_size,
            rotation,
            col_widths,
            row_heights,
            ..
        } => {
            // The list that fixes the size the slot shows: the width of its column for the width,
            // the height of its row for the height. An override that turns the slot the other way
            // than the generator does shows the other axis of its cell, so that it is read from
            // the other list; where the rotation of the generator is not the same for every slot
            // the axis is not known, and a list leaves nothing to type into.
            let across = match (turned_by_override, rotation) {
                (Some(turn), SlotRotation::Fixed { rotation }) => swaps(turn) != swaps(*rotation),
                (Some(_), _) if col_widths.is_some() || row_heights.is_some() => return None,
                _ => false,
            };
            if (if width != across {
                col_widths
            } else {
                row_heights
            })
            .is_some()
            {
                return None;
            }
            let (w, h) = (slot_size.w.to_pt(), slot_size.h.to_pt());
            let turned = match (turned_by_override, rotation) {
                (Some(turn), _) => swaps(turn),
                (None, SlotRotation::Fixed { rotation }) => swaps(*rotation),
                // The rotation of the slot is not in the generator: it shows in the size.
                (None, _) => {
                    if (w - h).abs() <= 2.0 * NEAR {
                        return None;
                    }
                    let shown = slot.trim.width();
                    if (shown - h).abs() <= NEAR {
                        true
                    } else if (shown - w).abs() <= NEAR {
                        false
                    } else {
                        return None;
                    }
                }
            };
            Some(Field::Size(if width != turned { "w" } else { "h" }))
        }
        Generator::CutStack { .. } | Generator::NUpSequential { .. } => {
            let turned = turned_by_override.is_some_and(swaps);
            Some(Field::Size(if width != turned { "w" } else { "h" }))
        }
        _ => None,
    }
}

/// Whether the block can be moved along the axis of `edge` (the work style that turns or tumbles
/// the sheet keeps one axis).
fn margin_editable(ctx: &Context<'_>, side: Side, edge: Edge) -> bool {
    let style = ctx.layout.sheet.work_style;
    let locked = match edge {
        Edge::Left | Edge::Right => style == WorkStyle::WorkAndTurn,
        Edge::Bottom | Edge::Top => style == WorkStyle::WorkAndTumble,
    };
    ctx.block_movable(side) && !locked
}

/// The dimensions shown on `side`: every gutter, the four margins when the block has a frame,
/// and the width and height of each selected slot.
#[must_use]
pub fn dimensions(ctx: &Context<'_>, side: Side) -> Vec<Dimension> {
    let Some(scene) = ctx.scene(side) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (index, gutter) in scene.gutters.iter().enumerate() {
        let (r, c) = (gutter.rect, gutter.rect.center());
        let (from, to) = match gutter.orientation {
            GuideOrientation::Vertical => (Point::new(r.x0, c.y), Point::new(r.x1, c.y)),
            GuideOrientation::Horizontal => (Point::new(c.x, r.y0), Point::new(c.x, r.y1)),
        };
        out.push(Dimension {
            kind: Kind::Gutter(index),
            value: gutter.width(),
            from,
            to,
            horizontal: gutter.orientation == GuideOrientation::Vertical,
            editable: gutter_target(ctx.layout, ctx.binding, gutter, &scene.slots).is_some(),
        });
    }
    if let Some(form) = scene.form {
        let (paper, c) = (scene.paper, form.center());
        let margins = [
            (
                Edge::Left,
                form.x0 - paper.x0,
                Point::new(paper.x0, c.y),
                Point::new(form.x0, c.y),
            ),
            (
                Edge::Right,
                paper.x1 - form.x1,
                Point::new(form.x1, c.y),
                Point::new(paper.x1, c.y),
            ),
            (
                Edge::Bottom,
                form.y0 - paper.y0,
                Point::new(c.x, paper.y0),
                Point::new(c.x, form.y0),
            ),
            (
                Edge::Top,
                paper.y1 - form.y1,
                Point::new(c.x, form.y1),
                Point::new(c.x, paper.y1),
            ),
        ];
        for (edge, value, from, to) in margins {
            out.push(Dimension {
                kind: Kind::Margin(edge),
                value,
                from,
                to,
                horizontal: matches!(edge, Edge::Left | Edge::Right),
                editable: margin_editable(ctx, side, edge),
            });
        }
    }
    for key in ctx.selected_slots(side) {
        let Some(slot) = scene.slot(key) else {
            continue;
        };
        let t = slot.trim;
        out.push(Dimension {
            kind: Kind::Width(key),
            value: t.width(),
            from: Point::new(t.x0, t.y0),
            to: Point::new(t.x1, t.y0),
            horizontal: true,
            editable: slot_field(ctx, side, slot, true).is_some(),
        });
        out.push(Dimension {
            kind: Kind::Height(key),
            value: t.height(),
            from: Point::new(t.x1, t.y0),
            to: Point::new(t.x1, t.y1),
            horizontal: false,
            editable: slot_field(ctx, side, slot, false).is_some(),
        });
    }
    out
}

/// The text of the history step and the command that give a dimension the length `value`
/// (points). `None` when it cannot be edited or the value is no length it can have: a gutter or
/// margin takes zero or more, a slot more than zero.
#[must_use]
pub fn command(
    ctx: &Context<'_>,
    side: Side,
    kind: Kind,
    value: f64,
) -> Option<(&'static str, Command)> {
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    let scene = ctx.scene(side)?;
    match kind {
        Kind::Gutter(index) => {
            let gutter = scene.gutters.get(index)?;
            let target = gutter_target(ctx.layout, ctx.binding, gutter, &scene.slots)?;
            let cell = match &ctx.layout.generator {
                Generator::Signature { cell, .. } => serde_json::to_value(cell).ok(),
                _ => None,
            };
            let commands = target.commands_for_width(value, ctx.unit());
            Some((
                "history-drag-gutter",
                one_command(ctx, cell.as_ref(), commands)?,
            ))
        }
        Kind::Margin(edge) => {
            if !margin_editable(ctx, side, edge) {
                return None;
            }
            let (form, paper, printable) = (scene.form?, scene.paper, scene.printable);
            let mut x = form.x0 - printable.x0;
            let mut y = form.y0 - printable.y0;
            match edge {
                Edge::Left => x = paper.x0 + value - printable.x0,
                Edge::Right => x = paper.x1 - value - form.width() - printable.x0,
                Edge::Bottom => y = paper.y0 + value - printable.y0,
                Edge::Top => y = paper.y1 - value - form.height() - printable.y0,
            }
            let alignment = BlockAlignment::Offset {
                offset: Point::new(ctx.length(x), ctx.length(y)),
            };
            Some((
                "history-move-block",
                ctx.layout_property(
                    "/alignment",
                    serde_json::to_value(alignment).unwrap_or(serde_json::Value::Null),
                ),
            ))
        }
        Kind::Width(key) | Kind::Height(key) => {
            if value <= 0.0 {
                return None;
            }
            let width = matches!(kind, Kind::Width(_));
            let slot = scene.slot(key)?;
            let command = match slot_field(ctx, side, slot, width)? {
                Field::Manual(index, turned) => {
                    let mut def = ctx.manual_slots().get(index)?.clone();
                    // The lower left corner stays where it is.
                    if width != turned {
                        def.trim_rect.x1 =
                            Length::from_pt_in(def.trim_rect.x0.to_pt() + value, ctx.unit());
                    } else {
                        def.trim_rect.y1 =
                            Length::from_pt_in(def.trim_rect.y0.to_pt() + value, ctx.unit());
                    }
                    ctx.layout_property(
                        &format!("/generator/slots/{index}"),
                        serde_json::to_value(&def).ok()?,
                    )
                }
                Field::Size(field) => ctx.layout_property(
                    &format!("/generator/slot_size/{field}"),
                    length_value(ctx.length(value)),
                ),
            };
            Some(("history-transform-slot", command))
        }
    }
}

/// Typing `value` (points) into a dimension: one step of the history. Nothing is sent when the
/// value is the one it has; a value that cannot be written gives the hint `Failed`.
///
/// The command is sent with the revision the user saw, so that a change made meanwhile refuses
/// it (`stale`); the `begin_tx` has the same condition, so a refusal of it leaves the command
/// unsent as well.
#[must_use]
pub fn edit(ctx: &Context<'_>, side: Side, kind: Kind, value: f64) -> Vec<Effect> {
    if dimensions(ctx, side)
        .iter()
        .find(|d| d.kind == kind)
        .is_some_and(|d| (d.value - value).abs() < 1e-6)
    {
        return Vec::new();
    }
    let Some((label, command)) = command(ctx, side, kind, value) else {
        return vec![Effect::Hint(Hint::Failed)];
    };
    vec![
        Effect::Request(Request::BeginTx {
            doc: ctx.doc,
            label: Some(Label::new(label)),
            if_revision: Some(ctx.revision),
        }),
        Effect::Request(Request::Dispatch {
            doc: ctx.doc,
            command,
            if_revision: Some(ctx.revision),
        }),
        Effect::Request(Request::CommitTx { doc: ctx.doc }),
    ]
}
