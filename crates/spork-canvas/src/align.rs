// SPDX-License-Identifier: GPL-3.0-or-later

//! Aligning and distributing the slots of a free montage (`sheet.align.*`, spec `ui/canvas`
//! 6.1). The geometry is that of the trimmed sizes as the sheet shows them: with the override of
//! the slot applied, and the bounding box of a freely turned one. Only the definitions move.

use spork_geom::{Point, Rect, Rotation, Side, Size, Unit};
use spork_model::layout::{SlotDef, SlotKey, SlotOverride};

use crate::gesture::{length_rect, pt_rect, shown_def};

/// Shifts below this (in points) leave a slot where it is.
const STILL: f64 = 1e-6;

/// What the commands do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// Left edges on the reference's left edge.
    Left,
    /// Centres on the vertical axis of the reference.
    CenterH,
    /// Right edges on the reference's right edge.
    Right,
    /// Top edges on the reference's top edge.
    Top,
    /// Centres on the horizontal axis of the reference.
    CenterV,
    /// Bottom edges on the reference's bottom edge.
    Bottom,
    /// Equal gaps from left to right.
    DistributeH,
    /// Equal gaps from bottom to top.
    DistributeV,
}

impl Op {
    /// The operation of a command id `sheet.align.<name>`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "left" => Self::Left,
            "center_h" => Self::CenterH,
            "right" => Self::Right,
            "top" => Self::Top,
            "center_v" => Self::CenterV,
            "bottom" => Self::Bottom,
            "distribute_h" => Self::DistributeH,
            "distribute_v" => Self::DistributeV,
            _ => return None,
        })
    }

    /// How many slots it needs.
    #[must_use]
    pub const fn needs(self) -> usize {
        match self {
            Self::DistributeH | Self::DistributeV => 3,
            _ => 2,
        }
    }
}

/// What the slots are aligned to, in sheet coordinates (y up).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reference {
    /// The bounding box of the selected trimmed sizes.
    Selection,
    /// A fixed box: the paper or the printable area.
    Box(Rect),
}

/// The box a slot covers on the sheet.
fn footprint(def: &SlotDef, over: Option<&SlotOverride>, unit: Unit) -> Rect {
    let shown = shown_def(def, over, unit);
    let trim = pt_rect(shown.trim_rect);
    let Rotation::Free(degrees) = shown.rotation else {
        return trim;
    };
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (sin, cos) = (sin.abs(), cos.abs());
    let (w, h) = (trim.width(), trim.height());
    let (w, h) = (w * cos + h * sin, w * sin + h * cos);
    let c = trim.center();
    Rect::new(c.x - w / 2.0, c.y - h / 2.0, c.x + w / 2.0, c.y + h / 2.0)
}

/// Where the definitions have their origin on the sheet: the engine lays a free montage out
/// shifted by it (by the margins when the sheet is sized by the layout). Taken from the first of
/// `placed`, the slots of the front with their trimmed sizes on the sheet, that has a definition:
/// the centre there less the centre of what the definition shows with its override. Centres,
/// because the sheet gives a freely turned slot the bounding box of its turned trim, which has
/// the same centre. `None` when none has a definition.
#[must_use]
pub fn origin(
    defs: &[SlotDef],
    overrides: &[SlotOverride],
    placed: &[(u32, Rect)],
    unit: Unit,
) -> Option<Point> {
    placed.iter().find_map(|&(index, on_sheet)| {
        let def = defs.get(usize::try_from(index).ok()?)?;
        let key = SlotKey {
            side: Side::Front,
            index,
        };
        let over = overrides.iter().find(|o| o.slot == key);
        let shown = pt_rect(shown_def(def, over, unit).trim_rect);
        let (there, here) = (on_sheet.center(), shown.center());
        Some(Point::new(there.x - here.x, there.y - here.y))
    })
}

/// The trimmed size a definition shows with its override, before a free turn.
#[must_use]
pub fn shown_size(def: &SlotDef, over: Option<&SlotOverride>) -> Size<f64> {
    pt_rect(shown_def(def, over, Unit::Pt).trim_rect).size()
}

/// The shift of each box, in the order of `rects`.
#[must_use]
pub fn shifts(rects: &[Rect], reference: Reference, op: Op) -> Vec<Point> {
    let none = || vec![Point::new(0.0, 0.0); rects.len()];
    let Some(around) = rects.iter().copied().reduce(Rect::union) else {
        return none();
    };
    let to = match reference {
        Reference::Selection => around,
        Reference::Box(r) => r,
    };
    let each = |f: &dyn Fn(Rect) -> (f64, f64)| {
        rects
            .iter()
            .map(|&r| {
                let (x, y) = f(r);
                Point::new(x, y)
            })
            .collect()
    };
    match op {
        Op::Left => each(&|r| (to.x0 - r.x0, 0.0)),
        Op::CenterH => each(&|r| (to.center().x - r.center().x, 0.0)),
        Op::Right => each(&|r| (to.x1 - r.x1, 0.0)),
        Op::Top => each(&|r| (0.0, to.y1 - r.y1)),
        Op::CenterV => each(&|r| (0.0, to.center().y - r.center().y)),
        Op::Bottom => each(&|r| (0.0, to.y0 - r.y0)),
        Op::DistributeH | Op::DistributeV => {
            let across = op == Op::DistributeH;
            let span = |r: Rect| {
                if across { (r.x0, r.x1) } else { (r.y0, r.y1) }
            };
            // In the order of the centres; equal ones in the order given.
            let mut order: Vec<usize> = (0..rects.len()).collect();
            order.sort_by(|&a, &b| {
                let centre = |i: usize| {
                    let (lo, hi) = span(rects[i]);
                    lo + hi
                };
                centre(a).total_cmp(&centre(b)).then(a.cmp(&b))
            });
            let (first, last) = (order[0], order[order.len() - 1]);
            // With the selection as reference the outer two stay and the others share what
            // lies between them; else all of them share the reference, edge to edge.
            let (inner, mut at, end) = match reference {
                Reference::Selection if order.len() > 2 => (
                    &order[1..order.len() - 1],
                    span(rects[first]).1,
                    span(rects[last]).0,
                ),
                Reference::Selection => return none(),
                Reference::Box(_) => (&order[..], span(to).0, span(to).1),
            };
            let total: f64 = inner
                .iter()
                .map(|&i| span(rects[i]).1 - span(rects[i]).0)
                .sum();
            // Between kept outer slots there is one gap more than inner slots, between the
            // edges of a box one less.
            let gaps = match reference {
                Reference::Selection => inner.len() + 1,
                Reference::Box(_) => inner.len().saturating_sub(1),
            };
            if gaps == 0 {
                return none();
            }
            let gap = (end - at - total) / gaps as f64;
            if reference == Reference::Selection {
                at += gap;
            }
            let mut out = none();
            for &i in inner {
                let (lo, hi) = span(rects[i]);
                let d = at - lo;
                out[i] = if across {
                    Point::new(d, 0.0)
                } else {
                    Point::new(0.0, d)
                };
                at += hi - lo + gap;
            }
            out
        }
    }
}

/// The definitions after `op` on the slots `selected` (their indices; those that are not defined
/// or hidden take no part). `None` when too few take part or nothing moves.
#[must_use]
pub fn aligned(
    defs: &[SlotDef],
    overrides: &[SlotOverride],
    selected: &[u32],
    reference: Reference,
    op: Op,
    unit: Unit,
) -> Option<Vec<SlotDef>> {
    let mut taking = Vec::new();
    let mut rects = Vec::new();
    for (index, def) in (0_u32..).zip(defs) {
        if !selected.contains(&index) {
            continue;
        }
        let key = SlotKey {
            side: Side::Front,
            index,
        };
        let over = overrides.iter().find(|o| o.slot == key);
        if over.is_some_and(|o| o.hidden) {
            continue;
        }
        taking.push(index as usize);
        rects.push(footprint(def, over, unit));
    }
    if taking.len() < op.needs() {
        return None;
    }
    let mut out = defs.to_vec();
    let mut moved = false;
    for (i, shift) in taking.into_iter().zip(shifts(&rects, reference, op)) {
        if shift.x.abs() < STILL && shift.y.abs() < STILL {
            continue;
        }
        moved = true;
        let trim = pt_rect(out[i].trim_rect).translate(shift.x, shift.y);
        out[i].trim_rect = length_rect(trim, unit);
    }
    moved.then_some(out)
}

#[cfg(test)]
mod tests {
    use spork_geom::{Length, Quadrant};
    use spork_model::SlotId;
    use spork_model::common::LengthRect;

    use super::*;

    fn r(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect::new(x, y, x + w, y + h)
    }

    fn moved(rects: &[Rect], reference: Reference, op: Op) -> Vec<Rect> {
        rects
            .iter()
            .zip(shifts(rects, reference, op))
            .map(|(r, s)| r.translate(s.x, s.y))
            .collect()
    }

    #[test]
    fn edges_and_centres_go_to_those_of_the_reference() {
        let rects = [r(10.0, 10.0, 20.0, 10.0), r(50.0, 40.0, 30.0, 20.0)];
        let paper = Reference::Box(r(0.0, 0.0, 200.0, 100.0));
        for (op, expected) in [
            (Op::Left, [(0.0, 10.0), (0.0, 40.0)]),
            (Op::Right, [(180.0, 10.0), (170.0, 40.0)]),
            (Op::CenterH, [(90.0, 10.0), (85.0, 40.0)]),
            (Op::Top, [(10.0, 90.0), (50.0, 80.0)]),
            (Op::Bottom, [(10.0, 0.0), (50.0, 0.0)]),
            (Op::CenterV, [(10.0, 45.0), (50.0, 40.0)]),
        ] {
            let found: Vec<(f64, f64)> = moved(&rects, paper, op)
                .iter()
                .map(|r| (r.x0, r.y0))
                .collect();
            assert_eq!(found, expected, "{op:?}");
        }
        // With the selection as reference its bounding box holds them.
        let found = moved(&rects, Reference::Selection, Op::Right);
        assert_eq!((found[0].x1, found[1].x1), (80.0, 80.0));
    }

    #[test]
    fn distributing_keeps_the_outer_slots_or_fills_the_reference() {
        // Not in the order of their places.
        let rects = [
            r(80.0, 0.0, 20.0, 10.0),
            r(0.0, 0.0, 10.0, 10.0),
            r(15.0, 0.0, 30.0, 10.0),
        ];
        let kept = moved(&rects, Reference::Selection, Op::DistributeH);
        assert_eq!((kept[0], kept[1]), (rects[0], rects[1]));
        // 10 to 80 holds 30: two gaps of 20.
        assert_eq!(kept[2].x0, 30.0);
        let filled = moved(
            &rects,
            Reference::Box(r(0.0, 0.0, 120.0, 100.0)),
            Op::DistributeH,
        );
        // 120 holds 60: two gaps of 30, the outer ones on the edges.
        assert_eq!(
            (filled[1].x0, filled[2].x0, filled[0].x1),
            (0.0, 40.0, 120.0)
        );
        let up = [
            r(0.0, 0.0, 1.0, 10.0),
            r(0.0, 12.0, 1.0, 10.0),
            r(0.0, 50.0, 1.0, 10.0),
        ];
        assert_eq!(
            moved(&up, Reference::Selection, Op::DistributeV)[1].y0,
            25.0
        );
    }

    fn def(x: f64, y: f64, w: f64, h: f64, rotation: Rotation) -> SlotDef {
        SlotDef {
            id: SlotId::from(uuid::Uuid::from_u128(1)),
            trim_rect: LengthRect {
                x0: Length::pt(x),
                y0: Length::pt(y),
                x1: Length::pt(x + w),
                y1: Length::pt(y + h),
            },
            rotation,
            bleed: Default::default(),
            content: Default::default(),
            crop_marks: Default::default(),
            label: None,
        }
    }

    #[test]
    fn a_slot_counts_as_the_sheet_shows_it() {
        let upright = Rotation::Quadrant(Quadrant::R0);
        let defs = [
            def(0.0, 0.0, 10.0, 10.0, upright),
            // Turned by the override: 40 by 20 becomes 20 by 40 about its centre.
            def(100.0, 0.0, 40.0, 20.0, upright),
            // A freely turned quarter covers the same as a turned one.
            def(200.0, 0.0, 40.0, 20.0, Rotation::Free(90.0)),
        ];
        let turned = [SlotOverride {
            slot: SlotKey {
                side: Side::Front,
                index: 1,
            },
            offset: Point::new(Length::pt(5.0), Length::ZERO),
            rotation: Some(Rotation::Quadrant(Quadrant::R90)),
            hidden: false,
        }];
        let left = |i: usize, out: &[SlotDef]| out[i].trim_rect.x0.to_pt();
        let out = aligned(
            &defs,
            &turned,
            &[0, 1, 2],
            Reference::Selection,
            Op::Left,
            Unit::Pt,
        )
        .expect("moves");
        // Shown from 115 (100 + 5 offset + 10 for the turn): 115 to the left.
        assert!((left(1, &out) - -15.0).abs() < 1e-6, "{}", left(1, &out));
        // Shown from 210: 210 to the left.
        assert!((left(2, &out) - -10.0).abs() < 1e-6, "{}", left(2, &out));
        assert_eq!(out[0], defs[0]);
    }

    #[test]
    fn the_origin_is_what_the_sheet_shows_less_the_definition() {
        let defs = [def(10.0, 0.0, 40.0, 20.0, Rotation::Quadrant(Quadrant::R0))];
        let turned = [SlotOverride {
            slot: SlotKey {
                side: Side::Front,
                index: 0,
            },
            offset: Point::new(Length::pt(5.0), Length::ZERO),
            rotation: Some(Rotation::Quadrant(Quadrant::R90)),
            hidden: false,
        }];
        // Shown at 25, -10 in the definitions (offset, then turned about the centre).
        let placed = [(7, r(0.0, 0.0, 1.0, 1.0)), (0, r(55.0, 30.0, 20.0, 40.0))];
        let found = origin(&defs, &turned, &placed, Unit::Pt).expect("an origin");
        assert!((found.x - 30.0).abs() < 1e-6 && (found.y - 40.0).abs() < 1e-6);
        assert_eq!(origin(&defs, &turned, &placed[..1], Unit::Pt), None);
    }

    #[test]
    fn a_free_turn_does_not_shift_the_origin() {
        let defs = [def(10.0, 10.0, 40.0, 20.0, Rotation::Free(90.0))];
        // On fixed paper the sheet shows the box of the turned trim about the same centre.
        let found = origin(&defs, &[], &[(0, r(20.0, 0.0, 20.0, 40.0))], Unit::Pt);
        assert_eq!(found, Some(Point::new(0.0, 0.0)));
        // With margins of 30 and 40 it is shifted by them.
        let found = origin(&defs, &[], &[(0, r(50.0, 40.0, 20.0, 40.0))], Unit::Pt);
        assert_eq!(found, Some(Point::new(30.0, 40.0)));
    }

    #[test]
    fn too_few_hidden_or_unknown_slots_and_no_movement_give_nothing() {
        let upright = Rotation::Quadrant(Quadrant::R0);
        let defs = [
            def(0.0, 0.0, 10.0, 10.0, upright),
            def(0.0, 20.0, 10.0, 10.0, upright),
        ];
        let run = |selected: &[u32], op: Op| {
            aligned(&defs, &[], selected, Reference::Selection, op, Unit::Pt)
        };
        assert_eq!(run(&[0, 1], Op::Left), None);
        assert!(run(&[0, 1], Op::Bottom).is_some());
        assert_eq!(run(&[0], Op::Bottom), None);
        assert_eq!(run(&[0, 7], Op::Bottom), None);
        assert_eq!(run(&[0, 1], Op::DistributeV), None);
    }
}
