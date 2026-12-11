// SPDX-License-Identifier: GPL-3.0-or-later

//! "Push neighbours": slots of free montage that stand in the way of a moved slot give way
//! (spec `ui/canvas` 5.3 no. 2).
//!
//! The slots that are not moved are pushed along the main axis of the total movement, far
//! enough that their trim plus the layout gutters no longer overlaps the moved slot; a pushed
//! slot pushes the next one in turn. Everything is computed from the start state and the total
//! movement, so the result does not depend on the pointer events in between.

use std::collections::VecDeque;

use spork_geom::Rect;

/// Overlap below this many points does not count.
const EPS: f64 = 1e-6;

/// What a slot does while the others are moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Moves with the pointer.
    Moving,
    /// Stays where it is and is never pushed (the originals while copies are dragged).
    Fixed,
    /// Stays unless a moved or pushed slot comes too close.
    Free,
}

/// The shift of every slot for a total movement `(dx, dy)` of the moving ones, in points.
///
/// `rects` are the trimmed rectangles on the sheet at the start, `gap` is the gutter between
/// columns and between rows that must stay free. The main axis is the one with the larger
/// movement (x on a tie); only slots whose centre lay ahead of the pusher in its direction at
/// the start are pushed, so slots behind it are left alone however far the pusher goes.
#[must_use]
pub fn push_neighbours(
    rects: &[Rect],
    roles: &[Role],
    dx: f64,
    dy: f64,
    gap: (f64, f64),
) -> Vec<(f64, f64)> {
    let n = rects.len().min(roles.len());
    let mut current: Vec<Rect> = (0..n)
        .map(|i| match roles[i] {
            Role::Moving => rects[i].translate(dx, dy),
            _ => rects[i],
        })
        .collect();
    let horizontal = dx.abs() >= dy.abs();
    let along = if horizontal { dx } else { dy };
    if along == 0.0 {
        return shifts(rects, &current);
    }
    let dir = along.signum();
    let (gx, gy) = gap;
    let mut queue: VecDeque<usize> = (0..n).filter(|&i| roles[i] == Role::Moving).collect();
    // A slot only ever moves forward, so the loop ends; the cap is a safety net.
    let mut budget = n * n + 16;
    while let Some(m) = queue.pop_front() {
        for j in 0..n {
            if roles[j] != Role::Free {
                continue;
            }
            let (a, b) = (current[m], current[j]);
            let overlaps = a.x0 < b.x1 + gx - EPS
                && b.x0 - gx + EPS < a.x1
                && a.y0 < b.y1 + gy - EPS
                && b.y0 - gy + EPS < a.y1;
            if !overlaps {
                continue;
            }
            // Ahead or behind is decided at the start, so a mover that has reached or passed
            // the centre of a slot still pushes it on.
            let (sa, sb) = (rects[m], rects[j]);
            let ahead = if horizontal {
                (sb.center().x - sa.center().x) * dir > 0.0
            } else {
                (sb.center().y - sa.center().y) * dir > 0.0
            };
            if !ahead {
                continue;
            }
            let shift = match (horizontal, dir > 0.0) {
                (true, true) => a.x1 + gx - b.x0,
                (true, false) => a.x0 - gx - b.x1,
                (false, true) => a.y1 + gy - b.y0,
                (false, false) => a.y0 - gy - b.y1,
            };
            if shift * dir <= EPS {
                continue;
            }
            current[j] = if horizontal {
                b.translate(shift, 0.0)
            } else {
                b.translate(0.0, shift)
            };
            queue.push_back(j);
            budget = budget.saturating_sub(1);
            if budget == 0 {
                return shifts(rects, &current);
            }
        }
    }
    shifts(rects, &current)
}

fn shifts(start: &[Rect], now: &[Rect]) -> Vec<(f64, f64)> {
    now.iter()
        .zip(start)
        .map(|(n, s)| (n.x0 - s.x0, n.y0 - s.y0))
        .collect()
}
