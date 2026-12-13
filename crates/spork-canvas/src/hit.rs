// SPDX-License-Identifier: GPL-3.0-or-later

//! Hit test of a scene (spec `canvas` 6.2).

use std::collections::BTreeSet;

use spork_geom::{Point, Rect};
use spork_model::layout::{GuideOrientation, SlotKey};

use crate::scene::{Scene, SlotView};

/// A grip of a selected slot of free montage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Handle {
    /// Bottom left corner.
    BottomLeft,
    /// Bottom edge, middle.
    Bottom,
    /// Bottom right corner.
    BottomRight,
    /// Right edge, middle.
    Right,
    /// Top right corner.
    TopRight,
    /// Top edge, middle.
    Top,
    /// Top left corner.
    TopLeft,
    /// Left edge, middle.
    Left,
    /// Turning grip above the top edge.
    Rotate,
}

impl Handle {
    /// Every grip in drawing order.
    pub const ALL: [Self; 9] = [
        Self::BottomLeft,
        Self::Bottom,
        Self::BottomRight,
        Self::Right,
        Self::TopRight,
        Self::Top,
        Self::TopLeft,
        Self::Left,
        Self::Rotate,
    ];

    /// Where the grip sits on `rect`; the turning grip `lift` points above the top edge.
    #[must_use]
    pub fn position(self, rect: Rect, lift: f64) -> Point {
        let c = rect.center();
        match self {
            Self::BottomLeft => Point::new(rect.x0, rect.y0),
            Self::Bottom => Point::new(c.x, rect.y0),
            Self::BottomRight => Point::new(rect.x1, rect.y0),
            Self::Right => Point::new(rect.x1, c.y),
            Self::TopRight => Point::new(rect.x1, rect.y1),
            Self::Top => Point::new(c.x, rect.y1),
            Self::TopLeft => Point::new(rect.x0, rect.y1),
            Self::Left => Point::new(rect.x0, c.y),
            Self::Rotate => Point::new(c.x, rect.y1 + lift),
        }
    }
}

/// The edge of the block frame that carries a grid grip (spec `ui/canvas` 5.3 no. 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum GridEdge {
    /// Right edge, middle: adds or removes a column.
    Columns,
    /// Top edge, middle: adds or removes a row.
    Rows,
}

impl GridEdge {
    /// Both grips in drawing order.
    pub const ALL: [Self; 2] = [Self::Columns, Self::Rows];

    /// Where the grip sits on the block frame `form`.
    #[must_use]
    pub fn position(self, form: Rect) -> Point {
        let c = form.center();
        match self {
            Self::Columns => Point::new(form.x1, c.y),
            Self::Rows => Point::new(c.x, form.y1),
        }
    }
}

/// What lies under a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ItemId {
    /// A grip of a selected slot.
    Handle(SlotKey, Handle),
    /// A grid grip on the frame of the block.
    GridHandle(GridEdge),
    /// A mark, by index in `surface.marks`.
    Mark(usize),
    /// A guide, by index in `layout.guides`.
    Guide(usize),
    /// A gutter, by index in `scene.gutters`.
    Gutter(usize),
    /// The frame of the block.
    Block,
    /// A slot.
    Slot(SlotKey),
    /// The paper.
    Sheet,
}

/// Grip side in screen pixels.
pub const HANDLE_PX: f64 = 6.0;

/// Distance of the turning grip above the top edge, in screen pixels.
pub const ROTATE_LIFT_PX: f64 = 20.0;

/// Default hit tolerance in screen pixels.
pub const TOLERANCE_PX: f64 = 4.0;

/// Inputs of a hit test besides the scene.
#[derive(Clone, Debug, PartialEq)]
pub struct HitOptions {
    /// Points per screen pixel (`1/zoom`).
    pub px: f64,
    /// Tolerance in screen pixels.
    pub tolerance_px: f64,
    /// Slots of free montage that show grips (the selected ones).
    pub handles: Vec<SlotKey>,
    /// The block can be moved (spec 8.2).
    pub block_movable: bool,
    /// The block frame shows its grid grips (grid generators, spec `ui/canvas` 5.3 no. 3).
    pub grid_handles: bool,
    /// Indices of guides that are locked.
    pub locked_guides: Vec<usize>,
    /// Slots and marks that are locked (spec `ui/panels-core` 6.4): the canvas does not hit them
    /// (what lies under them is hit instead) and shows no grips for a locked slot. The selection
    /// through the structure panel and the keyboard is not a hit and stays possible.
    pub locked: BTreeSet<ItemId>,
    /// The marks are drawn: what is not drawn cannot be touched.
    pub marks: bool,
    /// The guides are drawn.
    pub guides: bool,
}

impl HitOptions {
    /// Options at `zoom` pixels per point with the default tolerance and nothing else.
    #[must_use]
    pub fn at_zoom(zoom: f64) -> Self {
        Self {
            px: 1.0 / zoom,
            tolerance_px: TOLERANCE_PX,
            handles: Vec::new(),
            block_movable: false,
            grid_handles: false,
            locked_guides: Vec::new(),
            locked: BTreeSet::new(),
            marks: true,
            guides: true,
        }
    }

    fn tolerance(&self) -> f64 {
        self.tolerance_px * self.px
    }
}

/// Whether `p` lies in `r`, edges included.
#[must_use]
pub fn inside(r: Rect, p: Point) -> bool {
    p.x >= r.x0 && p.x <= r.x1 && p.y >= r.y0 && p.y <= r.y1
}

/// Distance from `p` to the border of `r`.
fn border_distance(r: Rect, p: Point) -> f64 {
    let dx = (r.x0 - p.x).max(p.x - r.x1).max(0.0);
    let dy = (r.y0 - p.y).max(p.y - r.y1).max(0.0);
    if dx > 0.0 || dy > 0.0 {
        dx.hypot(dy)
    } else {
        (p.x - r.x0).min(r.x1 - p.x).min(p.y - r.y0).min(r.y1 - p.y)
    }
}

/// The topmost item under `p` (sheet space of the scene's side), by rank and then by drawing
/// order (spec 6.2).
#[must_use]
pub fn hit(scene: &Scene, p: Point, opts: &HitOptions) -> Option<ItemId> {
    let tol = opts.tolerance();
    // 1. Grips.
    let grip = HANDLE_PX / 2.0 * opts.px + tol;
    for &key in opts.handles.iter().rev() {
        if opts.locked.contains(&ItemId::Slot(key)) {
            continue;
        }
        let Some(slot) = scene.slot(key) else {
            continue;
        };
        for handle in Handle::ALL.iter().rev() {
            let at = handle.position(slot.trim, ROTATE_LIFT_PX * opts.px);
            if (at.x - p.x).abs() <= grip && (at.y - p.y).abs() <= grip {
                return Some(ItemId::Handle(key, *handle));
            }
        }
    }
    if opts.grid_handles
        && let Some(form) = scene.form
    {
        for edge in GridEdge::ALL.iter().rev() {
            let at = edge.position(form);
            if (at.x - p.x).abs() <= grip && (at.y - p.y).abs() <= grip {
                return Some(ItemId::GridHandle(*edge));
            }
        }
    }
    // 2. Marks.
    if opts.marks
        && let Some(m) = scene
            .marks
            .iter()
            .rev()
            .find(|m| !opts.locked.contains(&ItemId::Mark(m.index)) && m.hit_by(p, tol))
    {
        return Some(ItemId::Mark(m.index));
    }
    // 3. Guides.
    if opts.guides
        && let Some(g) = scene.guides.iter().rev().find(|g| {
            !opts.locked_guides.contains(&g.index)
                && match g.orientation {
                    GuideOrientation::Vertical => (p.x - g.at).abs() <= tol,
                    GuideOrientation::Horizontal => (p.y - g.at).abs() <= tol,
                }
        })
    {
        return Some(ItemId::Guide(g.index));
    }
    // 4. Gutters, narrow ones widened to twice the tolerance.
    if let Some(i) = (0..scene.gutters.len()).rev().find(|&i| {
        let g = &scene.gutters[i];
        let r = g.rect;
        let r = match g.orientation {
            GuideOrientation::Vertical if r.width() < 2.0 * tol => {
                let c = (r.x0 + r.x1) / 2.0;
                Rect::new(c - tol, r.y0, c + tol, r.y1)
            }
            GuideOrientation::Horizontal if r.height() < 2.0 * tol => {
                let c = (r.y0 + r.y1) / 2.0;
                Rect::new(r.x0, c - tol, r.x1, c + tol)
            }
            _ => r,
        };
        inside(r, p)
    }) {
        return Some(ItemId::Gutter(i));
    }
    // 5. Block frame.
    if opts.block_movable
        && let Some(form) = scene.form
        && border_distance(form, p) <= tol
    {
        return Some(ItemId::Block);
    }
    // 6. Slots: trim first, then bleed.
    let free = |s: &&SlotView| !opts.locked.contains(&ItemId::Slot(s.key));
    if let Some(s) = scene
        .slots
        .iter()
        .rev()
        .filter(free)
        .find(|s| inside(s.trim, p))
    {
        return Some(ItemId::Slot(s.key));
    }
    if let Some(s) = scene
        .slots
        .iter()
        .rev()
        .filter(free)
        .find(|s| inside(s.bleed, p))
    {
        return Some(ItemId::Slot(s.key));
    }
    // 7. Paper.
    inside(scene.paper, p).then_some(ItemId::Sheet)
}

/// The slots whose trim touches `rect`, in drawing order (rubber band, spec 6.2). A locked slot
/// (`HitOptions::locked`) is not touched, as it is not hit.
#[must_use]
pub fn touched_slots(scene: &Scene, rect: Rect, locked: &BTreeSet<ItemId>) -> Vec<SlotKey> {
    scene
        .slots
        .iter()
        .filter(|s| !locked.contains(&ItemId::Slot(s.key)))
        .filter(|s| {
            s.trim.x0 <= rect.x1
                && rect.x0 <= s.trim.x1
                && s.trim.y0 <= rect.y1
                && rect.y0 <= s.trim.y1
        })
        .map(|s| s.key)
        .collect()
}
