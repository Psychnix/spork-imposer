// SPDX-License-Identifier: GPL-3.0-or-later

//! What a click of the secondary button is about (spec `ui/canvas` 9): the hit test, what the
//! click selects, and the dimension the entry "edit value" opens.
//!
//! The menu itself is the toolkit's. The core says what lies under the pointer, so that the
//! entries follow the item and not the tool: a locked guide is hit here (it can be unlocked
//! from its menu), where a press of the pointer passes through it.

use spork_geom::{Point, Side};
use spork_model::imposed::MarkOrigin;
use spork_model::layout::SlotKey;
use spork_session::{SelectMode, SelectionItem};

use crate::dimension::{Kind, dimensions};
use crate::gesture::{Context, Effect};
use crate::hit::{ItemId, hit};
use crate::scene::Scene;
use crate::viewport::ScreenPoint;

/// What the click is on.
#[derive(Clone, Debug, PartialEq)]
pub struct Opened {
    /// The side of the sheet it is on.
    pub side: Side,
    /// What lies there; the paper where nothing else does.
    pub item: ItemId,
    /// What the click selects when it was not selected yet: the menu waits until the view says
    /// so, because which commands are available follows the selection.
    pub select: Option<SelectionItem>,
    /// The request that selects it.
    pub effects: Vec<Effect>,
    /// What "edit value" opens: the gutter, or the margin of the block nearest to the click.
    /// `None` when no dimension of the item can be typed into.
    pub value: Option<Kind>,
    /// The block of slots on this side can be moved: the entries that put it somewhere make
    /// sense (spec 8.2).
    pub movable: bool,
}

/// The item under `at` and what the click does to the selection: the target is selected alone
/// unless it is selected already.
#[must_use]
pub fn open(ctx: &Context<'_>, at: ScreenPoint) -> Opened {
    let fallback = ctx.scenes.first().map_or(Side::Front, |scene| scene.side);
    let Some((panel, p)) = ctx.locate(at) else {
        return nothing(fallback);
    };
    let side = panel.side;
    let Some(scene) = ctx.scene(side) else {
        return nothing(side);
    };
    let mut options = ctx.hit_options(side);
    options.locked_guides.clear();
    let item = hit(scene, p, &options).unwrap_or(ItemId::Sheet);
    let wanted = selection_item(ctx, scene, item);
    let select = wanted.filter(|it| !ctx.selection.contains(it));
    let effects = select
        .iter()
        .map(|it| ctx.select(vec![*it], SelectMode::Replace))
        .collect();
    Opened {
        side,
        item,
        select,
        effects,
        value: value_of(ctx, side, item, p),
        movable: ctx.block_movable(side),
    }
}

/// The menu of an item that is named and not looked for: the keyboard opens the menu of the slot
/// or mark that has the focus, and a guide that crosses its middle, or a slot that lies over it,
/// must not take its place the way it takes the pointer. A mark that is not drawn, or an item
/// that is not on the sheet any more, opens nothing.
#[must_use]
pub fn open_item(ctx: &Context<'_>, side: Side, item: ItemId) -> Opened {
    let Some(scene) = ctx.scene(side) else {
        return nothing(side);
    };
    let there = match item {
        ItemId::Slot(key) => scene.slots.iter().any(|slot| slot.key == key),
        ItemId::Mark(index) => ctx.marks_shown && scene.marks.iter().any(|m| m.index == index),
        _ => false,
    };
    if !there {
        return nothing(side);
    }
    let wanted = selection_item(ctx, scene, item);
    let select = wanted.filter(|it| !ctx.selection.contains(it));
    let effects = select
        .iter()
        .map(|it| ctx.select(vec![*it], SelectMode::Replace))
        .collect();
    Opened {
        side,
        item,
        select,
        effects,
        // A slot and a mark offer no dimension to type into.
        value: None,
        movable: ctx.block_movable(side),
    }
}

fn nothing(side: Side) -> Opened {
    Opened {
        side,
        item: ItemId::Sheet,
        select: None,
        effects: Vec::new(),
        value: None,
        movable: false,
    }
}

/// What selecting `item` selects: a slot, or a mark of the layout. Everything else has no place
/// in the selection.
fn selection_item(ctx: &Context<'_>, scene: &Scene, item: ItemId) -> Option<SelectionItem> {
    let slot = |slot: SlotKey| SelectionItem::Slot {
        layout: ctx.layout.id,
        sheet: ctx.sheet,
        slot,
    };
    match item {
        ItemId::Slot(key) | ItemId::Handle(key, _) => Some(slot(key)),
        ItemId::Mark(i) => {
            let view = scene.marks.iter().find(|m| m.index == i)?;
            match view.origin {
                MarkOrigin::Instance { layout, id } if layout == ctx.layout.id => {
                    Some(SelectionItem::Mark { layout, id })
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// The dimension a gutter or the frame of the block offers to be typed into.
fn value_of(ctx: &Context<'_>, side: Side, item: ItemId, p: Point) -> Option<Kind> {
    let all = dimensions(ctx, side);
    match item {
        ItemId::Gutter(i) => all
            .iter()
            .find(|d| d.kind == Kind::Gutter(i) && d.editable)
            .map(|d| d.kind),
        ItemId::Block | ItemId::GridHandle(_) => all
            .iter()
            .filter(|d| matches!(d.kind, Kind::Margin(_)) && d.editable)
            .min_by(|a, b| distance(a.from, a.to, p).total_cmp(&distance(b.from, b.to, p)))
            .map(|d| d.kind),
        _ => None,
    }
}

/// The distance from `p` to the segment `a`–`b`.
fn distance(a: Point, b: Point, p: Point) -> f64 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let length = dx * dx + dy * dy;
    let t = if length > 0.0 {
        (((p.x - a.x) * dx + (p.y - a.y) * dy) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p.x - (a.x + t * dx)).hypot(p.y - (a.y + t * dy))
}
