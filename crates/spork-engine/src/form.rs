// SPDX-License-Identifier: GPL-3.0-or-later

//! Sheets and forms (plan 5.5): the sheet size, the printable area, where the block of slots
//! sits, the back side computed from the front by the turn of the work style, and the
//! user's slot overrides (plan 4.4).
//!
//! Conventions (`docs/specs/engine-geometrie.md`): every side is described as seen when it
//! faces the viewer, origin at the lower left corner of the paper, y up. The gripper edge is at
//! the bottom of every side. The back of a sheet printed with its own form is seen turned over
//! the vertical axis (work and back) or the horizontal axis (perfecting).

use spork_geom::{Edge, Insets, Length, Point, Quadrant, Rect, Rotation, Side, Size, Transform};
use spork_model::common::{Orientation, SideLay};
use spork_model::imposed::{FoldLine, Line};
use spork_model::layout::{
    BleedSpec, BlockAlignment, CornerSet, PlateSetup, SheetSetup, SheetSizeSpec, SlotKey,
    SlotOverride, WorkStyle,
};
use spork_model::library::Press;
use spork_model::marks::FoldDirection;

use crate::generator::Tile;

/// A slot of a block, relative to the block's lower left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BlockSlot {
    /// Trimmed rectangle.
    pub trim: Rect,
    /// Head of the page on the front.
    pub turn: Quadrant,
    /// Head of the backing page on the back, seen turned over the vertical axis.
    pub back_turn: Quadrant,
    /// Bleed the slot wants.
    pub bleed: BleedSpec,
    /// Sheet edge of the slot at the spine, for signatures.
    pub spine: Option<Edge>,
    /// Free rotation about the trim centre, clockwise in degrees.
    pub free: Option<f64>,
    /// Corners with crop marks, as seen on the front.
    pub crop: CornerSet,
    /// The part of a poster the slot shows (tiling).
    pub tile: Option<Tile>,
}

impl BlockSlot {
    /// A slot whose backing page has its head at the same edge of the leaf.
    pub fn new(trim: Rect, turn: Quadrant, bleed: BleedSpec) -> Self {
        Self {
            trim,
            turn,
            back_turn: turn.inverse(),
            bleed,
            spine: None,
            free: None,
            crop: CornerSet::default(),
            tile: None,
        }
    }
}

/// A fold line of a block, relative to the block, as seen on the front.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BlockFold {
    /// Position.
    pub line: Line,
    /// Over or under, seen from the front.
    pub direction: FoldDirection,
    /// Order, starting at 1.
    pub order: u32,
}

/// What a generator lays out: the slots of the work side.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Block {
    /// Size of the block.
    pub size: Size,
    /// Slots.
    pub slots: Vec<BlockSlot>,
    /// Fold lines.
    pub folds: Vec<BlockFold>,
    /// The slot positions are positions on the paper; the block is not aligned.
    pub absolute: bool,
    /// Gap between the work half and the turned half: horizontal for work and turn, vertical
    /// for work and tumble.
    pub split_gap: (f64, f64),
    /// What the guillotine cuts apart when it is not the slots: the signature sheets.
    pub pieces: Vec<Rect>,
}

/// A slot of a form, on the sheet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Slot {
    /// Address.
    pub key: SlotKey,
    /// Trimmed rectangle on the sheet.
    pub trim: Rect,
    /// Head of the page; `R0` when `free` is set, which then holds the whole rotation.
    pub turn: Quadrant,
    /// Free rotation about the trim centre, clockwise in degrees, from an override.
    pub free: Option<f64>,
    /// Bleed the slot wants.
    pub bleed: BleedSpec,
    /// Sheet edge at the spine.
    pub spine: Option<Edge>,
    /// Changed by an override.
    pub is_override: bool,
    /// Left empty by an override.
    pub hidden: bool,
    /// Corners with crop marks, on the sheet.
    pub crop: CornerSet,
    /// The part of a poster the slot shows (tiling).
    pub tile: Option<Tile>,
}

impl Slot {
    /// The free rotation about the trim centre as a transform on the sheet.
    pub fn free_turn(&self) -> Option<Transform> {
        self.free.map(|deg| {
            let c = self.trim.center();
            Transform::translate(-c.x, -c.y)
                .then(Transform::rotate_cw(deg))
                .then(Transform::translate(c.x, c.y))
        })
    }

    /// What the slot covers on the sheet: the trim, with a free rotation its bounding box.
    pub fn footprint(&self) -> Rect {
        self.free_turn()
            .map_or(self.trim, |t| t.apply_rect(self.trim))
    }

    /// Corners of the trim as printed, turned with a free rotation, counterclockwise.
    pub fn corners(&self) -> [Point; 4] {
        let r = self.trim;
        let corners = [
            Point::new(r.x0, r.y0),
            Point::new(r.x1, r.y0),
            Point::new(r.x1, r.y1),
            Point::new(r.x0, r.y1),
        ];
        match self.free_turn() {
            Some(t) => corners.map(|p| t.apply(p)),
            None => corners,
        }
    }

    /// Whether the printed trims of two slots overlap by more than `depth` in every direction
    /// (separating axes of the two quadrilaterals).
    pub fn overlaps(&self, other: &Self, depth: f64) -> bool {
        let (a, b) = (self.corners(), other.corners());
        let edges = |q: [Point; 4]| (0..4).map(move |i| (q[i], q[(i + 1) % 4]));
        edges(a).chain(edges(b)).all(|(p, q)| {
            let (dx, dy) = (q.x - p.x, q.y - p.y);
            let len = libm::hypot(dx, dy);
            if len <= f64::EPSILON {
                return true;
            }
            let (nx, ny) = (-dy / len, dx / len);
            let span = |quad: &[Point; 4]| {
                quad.iter()
                    .map(|c| c.x * nx + c.y * ny)
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                        (lo.min(v), hi.max(v))
                    })
            };
            let ((a0, a1), (b0, b1)) = (span(&a), span(&b));
            a1.min(b1) - a0.max(b0) > depth
        })
    }
}

/// One printing form with its sheet.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Form {
    /// Paper.
    pub paper: Rect,
    /// Plate, if any.
    pub plate: Option<Rect>,
    /// Printable area.
    pub printable: Rect,
    /// Slots of the front; for work and turn or tumble the turned half follows the work half.
    pub front: Vec<Slot>,
    /// Slots of the back, if it has a form of its own.
    pub back: Option<Vec<Slot>>,
    /// Fold lines of the front.
    pub front_folds: Vec<FoldLine>,
    /// Fold lines of the back.
    pub back_folds: Vec<FoldLine>,
    /// The front holds the backing pages too (work and turn, work and tumble).
    pub doubled: bool,
    /// What the guillotine cuts apart, if not the slots of the front (plan 5.20).
    pub pieces: Vec<Rect>,
}

/// Sheet settings with the press defaults filled in, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Setup {
    /// Printing method.
    pub work_style: WorkStyle,
    /// Size spec.
    pub size: SheetSizeSpec,
    /// Orientation for fixed sizes.
    pub orientation: Orientation,
    /// Non-printable margins.
    pub non_printable: Insets,
    /// Gripper margin.
    pub gripper: f64,
    /// Side lay.
    pub side_lay: SideLay,
    /// Plate.
    pub plate: Option<PlateSetup>,
    /// Block alignment.
    pub alignment: BlockAlignment,
}

impl Setup {
    /// The setup of `sheet` with values of `press` where the sheet gives none.
    pub fn new(sheet: &SheetSetup, press: Option<&Press>, alignment: BlockAlignment) -> Self {
        let non_printable = sheet
            .non_printable
            .or_else(|| press.map(|p| p.non_printable))
            .map_or(Insets::ZERO, Insets::to_pt);
        let gripper = if sheet.gripper == Length::ZERO {
            press.map_or(0.0, |p| p.gripper.to_pt())
        } else {
            sheet.gripper.to_pt()
        };
        Self {
            work_style: sheet.work_style,
            size: sheet.sheet_size,
            orientation: sheet.orientation,
            non_printable,
            gripper,
            side_lay: sheet.side_lay,
            plate: sheet.plate.or_else(|| press.and_then(|p| p.plate)),
            alignment,
        }
    }

    /// Whether the back is printed with the front form (one form for both sides).
    pub fn doubled(&self) -> bool {
        matches!(
            self.work_style,
            WorkStyle::WorkAndTurn | WorkStyle::WorkAndTumble
        )
    }

    /// Whether the back has a form of its own.
    pub fn has_back(&self) -> bool {
        matches!(
            self.work_style,
            WorkStyle::WorkAndBack | WorkStyle::Perfecting
        )
    }

    /// The fixed paper size, if the size does not follow from the layout.
    pub fn fixed_paper(&self) -> Option<Size> {
        match self.size {
            SheetSizeSpec::Fixed { size } => {
                let s = size.to_pt();
                let swap = match self.orientation {
                    Orientation::Portrait => s.w > s.h,
                    Orientation::Landscape => s.h > s.w,
                };
                Some(if swap { s.swapped() } else { s })
            }
            SheetSizeSpec::FromLayout { .. } => None,
        }
    }

    /// The printable area of `paper`.
    pub fn printable(&self, paper: Rect) -> Rect {
        let np = self.non_printable;
        let tumble = self.work_style == WorkStyle::WorkAndTumble;
        let top = if tumble {
            np.top.max(self.gripper)
        } else {
            np.top
        };
        let r = Rect::new(
            paper.x0 + np.left,
            paper.y0 + np.bottom.max(self.gripper),
            paper.x1 - np.right,
            paper.y1 - top,
        );
        if r.x1 < r.x0 || r.y1 < r.y0 {
            Rect::new(r.x0, r.y0, r.x0.max(r.x1), r.y0.max(r.y1))
        } else {
            r
        }
    }

    /// The printable area of a fixed sheet; `None` for sheets sized by the layout.
    pub fn area(&self) -> Option<Size> {
        Some(self.printable(Rect::from_size(self.fixed_paper()?)).size())
    }
}

/// Maps the front onto the back, both seen facing the viewer.
pub(crate) fn back_transform(style: WorkStyle, paper: Rect) -> Transform {
    match style {
        WorkStyle::Perfecting | WorkStyle::WorkAndTumble => {
            Transform::mirror_y(paper.y0 + paper.y1)
        }
        _ => Transform::mirror_x(paper.x0 + paper.x1),
    }
}

/// Head of a backing page seen turned over the horizontal axis, from its head seen turned over
/// the vertical axis.
fn back_turn(style: WorkStyle, vertical: Quadrant) -> Quadrant {
    match style {
        WorkStyle::Perfecting | WorkStyle::WorkAndTumble => vertical.then(Quadrant::R180),
        _ => vertical,
    }
}

/// The form for `block` on the sheet described by `setup`, with `overrides` applied.
/// Returns the form and whether the block fits on the paper.
pub(crate) fn build(block: &Block, setup: &Setup, overrides: &[SlotOverride]) -> (Form, bool) {
    let doubled = setup.doubled();
    let tumble = setup.work_style == WorkStyle::WorkAndTumble;
    let form_size = match (doubled, tumble) {
        (true, false) => Size::new(2.0 * block.size.w + block.split_gap.0, block.size.h),
        (true, true) => Size::new(block.size.w, 2.0 * block.size.h + block.split_gap.1),
        _ => block.size,
    };
    let (paper, margins) = match (setup.fixed_paper(), setup.size) {
        (Some(size), _) => (Rect::from_size(size), None),
        (None, SheetSizeSpec::FromLayout { margins }) => {
            let mut m = margins.to_pt();
            // A doubled form stays symmetric to the turning axis: both margins across it take
            // the larger value.
            match (doubled, tumble) {
                (true, false) => (m.left, m.right) = (m.left.max(m.right), m.left.max(m.right)),
                (true, true) => (m.bottom, m.top) = (m.bottom.max(m.top), m.bottom.max(m.top)),
                _ => {}
            }
            // Absolute blocks too: a doubled form needs room for its turned half.
            let size = Size::new(form_size.w + m.horizontal(), form_size.h + m.vertical());
            (Rect::from_size(size), Some(m))
        }
        (None, SheetSizeSpec::Fixed { .. }) => unreachable!("fixed sizes give a paper"),
    };
    let printable = setup.printable(paper);
    let origin = if block.absolute {
        margins.map_or(Point::new(0.0, 0.0), |m| Point::new(m.left, m.bottom))
    } else if let Some(m) = margins {
        Point::new(m.left, m.bottom)
    } else {
        align(setup, printable, paper, form_size)
    };
    let fits = paper.contains_rect(Rect::from_origin_size(origin, form_size)) || block.absolute;

    // Slots of the work side.
    let mut front: Vec<Slot> = block
        .slots
        .iter()
        .zip(0u32..)
        .map(|(s, index)| Slot {
            key: SlotKey {
                side: Side::Front,
                index,
            },
            trim: s.trim.translate(origin.x, origin.y),
            turn: s.turn,
            free: s.free,
            bleed: s.bleed,
            spine: s.spine,
            is_override: false,
            hidden: false,
            crop: s.crop,
            tile: s.tile,
        })
        .collect();
    apply_overrides(&mut front, Side::Front, overrides);
    let mut front_folds: Vec<FoldLine> = block
        .folds
        .iter()
        .map(|f| FoldLine {
            line: translate_line(f.line, origin),
            direction: f.direction,
            order: f.order,
        })
        .collect();
    let turn = back_transform(setup.work_style, paper);
    let mut pieces: Vec<Rect> = block
        .pieces
        .iter()
        .map(|r| r.translate(origin.x, origin.y))
        .collect();

    // The turned half of a doubled form: the backing pages at the positions the turn brings
    // them to, on the same side.
    if doubled {
        let turned: Vec<Rect> = pieces
            .iter()
            .map(|r| {
                let (a, b) = (
                    turn.apply(Point::new(r.x0, r.y0)),
                    turn.apply(Point::new(r.x1, r.y1)),
                );
                Rect::new(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y))
            })
            .collect();
        pieces.extend(turned);
        let n = u32::try_from(front.len()).unwrap_or(u32::MAX);
        let mut half = backing(block, &front, setup.work_style, turn, Side::Front, n);
        apply_overrides(&mut half, Side::Front, overrides);
        let folds = turned_folds(&front_folds, turn);
        front.extend(half);
        front_folds.extend(folds);
    }

    // The back, computed from the front so that front and back register.
    let (back, back_folds) = if setup.has_back() {
        let mut back = backing(block, &front, setup.work_style, turn, Side::Back, 0);
        apply_overrides(&mut back, Side::Back, overrides);
        (Some(back), turned_folds(&front_folds, turn))
    } else {
        (None, Vec::new())
    };

    let plate = setup.plate.map(|p| {
        let size = p.size.to_pt();
        Rect::from_origin_size(
            Point::new(
                paper.x0 + (paper.width() - size.w) / 2.0,
                paper.y0 - p.sheet_offset.to_pt(),
            ),
            size,
        )
    });
    (
        Form {
            paper,
            plate,
            printable,
            front,
            back,
            front_folds,
            back_folds,
            doubled,
            pieces,
        },
        fits,
    )
}

/// Lower left corner of a form of `size` aligned in the printable area.
fn align(setup: &Setup, printable: Rect, paper: Rect, size: Size) -> Point {
    let centre = |lo: f64, len: f64, inner: f64| lo + (len - inner) / 2.0;
    let mut x = centre(printable.x0, printable.width(), size.w);
    let mut y = centre(printable.y0, printable.height(), size.h);
    match setup.alignment {
        BlockAlignment::Center => {}
        BlockAlignment::Gripper => y = printable.y0,
        BlockAlignment::SideLay => {
            x = match setup.side_lay {
                SideLay::Left => printable.x0,
                SideLay::Right => printable.x1 - size.w,
            };
        }
        BlockAlignment::Offset { offset } => {
            let o = offset.to_pt();
            x = printable.x0 + o.x;
            y = printable.y0 + o.y;
        }
    }
    // A block that fits the paper but not the printable area stays on the paper.
    let clamp = |v: f64, lo: f64, len: f64, inner: f64| {
        if inner <= len {
            v.clamp(lo, lo + len - inner)
        } else {
            v
        }
    };
    x = clamp(x, paper.x0, paper.width(), size.w);
    y = clamp(y, paper.y0, paper.height(), size.h);
    // A form printed on both sides must be symmetric to the axis the sheet turns about.
    match setup.work_style {
        WorkStyle::WorkAndTurn => x = centre(paper.x0, paper.width(), size.w),
        WorkStyle::WorkAndTumble => y = centre(paper.y0, paper.height(), size.h),
        _ => {}
    }
    Point::new(x, y)
}

fn apply_overrides(slots: &mut [Slot], side: Side, overrides: &[SlotOverride]) {
    for o in overrides.iter().filter(|o| o.slot.side == side) {
        let Some(slot) = slots.iter_mut().find(|s| s.key == o.slot) else {
            continue;
        };
        let d = o.offset.to_pt();
        slot.trim = slot.trim.translate(d.x, d.y);
        match o.rotation {
            Some(Rotation::Quadrant(q)) => {
                // A quarter turn turns the slot about its centre.
                let c = slot.trim.center();
                let size = q.rotate_size(slot.turn.inverse().rotate_size(slot.trim.size()));
                slot.trim = Rect::from_origin_size(
                    Point::new(c.x - size.w / 2.0, c.y - size.h / 2.0),
                    size,
                );
                slot.turn = q;
                slot.free = None;
            }
            Some(Rotation::Free(deg)) => {
                // A free angle replaces the quarter turn: the slot takes the page's own
                // proportions about its centre before it turns.
                let c = slot.trim.center();
                let size = slot.turn.inverse().rotate_size(slot.trim.size());
                slot.trim = Rect::from_origin_size(
                    Point::new(c.x - size.w / 2.0, c.y - size.h / 2.0),
                    size,
                );
                slot.turn = Quadrant::R0;
                slot.free = Some(deg);
            }
            None => {}
        }
        slot.hidden = o.hidden;
        slot.is_override = true;
    }
}

/// The slots that back `front` (the first `block.slots.len()` of them), moved by `turn`,
/// numbered from `first`.
fn backing(
    block: &Block,
    front: &[Slot],
    style: WorkStyle,
    turn: Transform,
    side: Side,
    first: u32,
) -> Vec<Slot> {
    block
        .slots
        .iter()
        .zip(front)
        .zip(first..)
        .map(|((b, f), index)| {
            // The backing page keeps its relation to the front page when an override turns
            // the front: rotations in the plane commute.
            let extra = b.turn.then(b.back_turn);
            Slot {
                key: SlotKey { side, index },
                trim: turn.apply_rect(f.trim),
                // `backing_angle` holds the whole rotation of a freely turned page.
                turn: if f.free.is_some() {
                    Quadrant::R0
                } else {
                    back_turn(style, f.turn.inverse().then(extra))
                },
                free: f.free.map(|a| backing_angle(style, a, extra)),
                bleed: f.bleed,
                spine: f.spine.map(|e| mirror_edge(e, style)),
                is_override: false,
                hidden: false,
                crop: mirror_corners(f.crop, style),
                tile: None,
            }
        })
        .collect()
}

/// Free rotation of a backing page from the free rotation `a` of its front page: mirrored,
/// with the generator's front-to-back relation `extra` and, turned over the horizontal axis,
/// 180° more (as `back_turn` does for quarter turns); in (−180°, 180°].
fn backing_angle(style: WorkStyle, a: f64, extra: Quadrant) -> f64 {
    let turned = back_turn(style, extra);
    let d = (f64::from(turned.degrees()) - a).rem_euclid(360.0);
    if d > 180.0 { d - 360.0 } else { d }
}

fn turned_folds(folds: &[FoldLine], turn: Transform) -> Vec<FoldLine> {
    folds
        .iter()
        .map(|f| FoldLine {
            line: Line {
                from: turn.apply(f.line.from),
                to: turn.apply(f.line.to),
            },
            direction: flip(f.direction),
            order: f.order,
        })
        .collect()
}

fn translate_line(l: Line, by: Point) -> Line {
    Line {
        from: Point::new(l.from.x + by.x, l.from.y + by.y),
        to: Point::new(l.to.x + by.x, l.to.y + by.y),
    }
}

fn flip(d: FoldDirection) -> FoldDirection {
    match d {
        FoldDirection::Over => FoldDirection::Under,
        FoldDirection::Under => FoldDirection::Over,
    }
}

/// The corners of a backing slot: mirrored about the axis the sheet turns over.
fn mirror_corners(c: CornerSet, style: WorkStyle) -> CornerSet {
    match style {
        WorkStyle::Perfecting | WorkStyle::WorkAndTumble => CornerSet {
            top_left: c.bottom_left,
            top_right: c.bottom_right,
            bottom_left: c.top_left,
            bottom_right: c.top_right,
        },
        _ => CornerSet {
            top_left: c.top_right,
            top_right: c.top_left,
            bottom_left: c.bottom_right,
            bottom_right: c.bottom_left,
        },
    }
}

fn mirror_edge(e: Edge, style: WorkStyle) -> Edge {
    match style {
        WorkStyle::Perfecting | WorkStyle::WorkAndTumble => {
            if e.is_horizontal() {
                e.opposite()
            } else {
                e
            }
        }
        _ => {
            if e.is_horizontal() {
                e
            } else {
                e.opposite()
            }
        }
    }
}
