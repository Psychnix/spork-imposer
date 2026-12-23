// SPDX-License-Identifier: GPL-3.0-or-later

//! Draws a book of [`geometry`](super::geometry) into the panel (ADR-0028).
//!
//! The leaves are projected on the processor and painted back to front as egui meshes, lit by
//! one directional light, without shadows. Leaves never pass through each other, so each pair
//! is ordered by the planes of the two: the leaf on the far side of the other's plane is painted
//! first. Each visible face carries its page number, turned with the page; page images follow
//! (see `docs/STATUS.md`).

use egui::epaint::{Mesh, TextShape, Vertex, WHITE_UV};
use egui::{Color32, FontId, Painter, Pos2, Rect, Shape, pos2, vec2};
use spork_engine::fold::SpineSide;

use super::geometry::{Book, FOV, Quad, V3, View};

/// Colours of the drawing.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    /// The paper.
    pub paper: Color32,
    /// The edges of a leaf.
    pub edge: Color32,
    /// The page numbers.
    pub number: Color32,
}

/// Where a face lands on the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drawn {
    /// Index of the leaf.
    pub leaf: usize,
    /// The recto is the face drawn.
    pub recto: bool,
    /// Its corners on the screen, upright as the page is read: bottom left, bottom right, top
    /// right, top left.
    pub corners: [Pos2; 4],
}

/// The direction the light comes from.
const LIGHT: V3 = V3::new(0.35, -0.45, 0.82);
/// The share of the light that falls on every face.
const AMBIENT: f32 = 0.62;
/// Width of the edge of a face, as a share of the shorter side.
const EDGE: f32 = 0.012;
/// Smallest depth in front of the eye that is drawn, in points.
const NEAR: f32 = 1.0;

/// Paints `book` at `s` turned leaves, seen through `view`, into `rect`. Returns the faces drawn,
/// back to front.
pub fn paint(
    painter: &Painter,
    rect: Rect,
    book: &Book,
    s: f32,
    view: &View,
    look: Look,
) -> Vec<Drawn> {
    let quads = book.quads(s);
    let focal = rect.height().min(rect.width()) / 2.0 / (FOV / 2.0).tan();
    let project = |p: V3| -> Option<Pos2> {
        let c = view.to_camera(p);
        (c.z > NEAR).then(|| rect.center() + vec2(c.x, -c.y) * (focal / c.z))
    };
    let mut drawn = Vec::new();
    for i in order(&quads, view) {
        let quad = &quads[i];
        let recto = view.sees_recto(quad);
        let corners = upright(quad, recto, book.spine);
        let Some(screen) = corners
            .iter()
            .map(|&c| project(c))
            .collect::<Option<Vec<Pos2>>>()
        else {
            continue;
        };
        let screen = [screen[0], screen[1], screen[2], screen[3]];
        let normal = if recto { quad.normal() } else { -quad.normal() };
        let shade = AMBIENT + (1.0 - AMBIENT) * normal.dot(LIGHT.normalized()).max(0.0);
        let mut mesh = Mesh::default();
        face(&mut mesh, screen, 0.0, tint(look.edge, shade));
        face(&mut mesh, screen, EDGE, tint(look.paper, shade));
        painter.add(Shape::mesh(mesh));
        let leaf = book.leaves[quad.leaf];
        if let Some(page) = if recto { leaf.recto } else { leaf.verso } {
            number(painter, screen, page.number, tint(look.number, shade));
        }
        drawn.push(Drawn {
            leaf: quad.leaf,
            recto,
            corners: screen,
        });
    }
    drawn
}

/// The corners of the face that is seen, in the order of an upright page: the verso of a leaf
/// turning about a vertical spine is the recto mirrored left to right, about a spine at the top
/// mirrored top to bottom.
fn upright(quad: &Quad, recto: bool, spine: SpineSide) -> [V3; 4] {
    let [c0, c1, c2, c3] = quad.corners;
    match (recto, spine) {
        (true, _) => [c0, c1, c2, c3],
        (false, SpineSide::Left | SpineSide::Right) => [c1, c0, c3, c2],
        (false, SpineSide::Top) => [c3, c2, c1, c0],
    }
}

/// A colour darkened by the light.
fn tint(colour: Color32, shade: f32) -> Color32 {
    let k = shade.clamp(0.0, 1.0);
    let scale = |c: u8| (f32::from(c) * k).round() as u8;
    Color32::from_rgba_unmultiplied(
        scale(colour.r()),
        scale(colour.g()),
        scale(colour.b()),
        colour.a(),
    )
}

/// Adds the face with corners `c`, shrunk by `inset` of its sides, to `mesh`.
fn face(mesh: &mut Mesh, c: [Pos2; 4], inset: f32, colour: Color32) {
    let at = |u: f32, v: f32| {
        let bottom = c[0] + (c[1] - c[0]) * u;
        let top = c[3] + (c[2] - c[3]) * u;
        bottom + (top - bottom) * v
    };
    let (lo, hi) = (inset, 1.0 - inset);
    let base = u32::try_from(mesh.vertices.len()).unwrap_or(u32::MAX);
    for (u, v) in [(lo, lo), (hi, lo), (hi, hi), (lo, hi)] {
        mesh.vertices.push(Vertex {
            pos: at(u, v),
            uv: WHITE_UV,
            color: colour,
        });
    }
    mesh.indices
        .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// The page number in the middle of the face, upright with the page and as large as it fits.
fn number(painter: &Painter, c: [Pos2; 4], number: u32, colour: Color32) {
    let across = c[1] - c[0];
    let up = c[3] - c[0];
    // A face seen from behind on the screen (mirrored) or edge on carries no number.
    if across.x * up.y - across.y * up.x >= 0.0 {
        return;
    }
    let height = up.length().min(across.length() * 1.4);
    if height < 18.0 {
        return;
    }
    let centre = pos2(
        (c[0].x + c[1].x + c[2].x + c[3].x) / 4.0,
        (c[0].y + c[1].y + c[2].y + c[3].y) / 4.0,
    );
    let font = FontId::proportional((height * 0.3).clamp(8.0, 96.0));
    let galley = painter.layout_no_wrap(number.to_string(), font, colour);
    let angle = across.y.atan2(across.x);
    // Turn the text about its middle: the galley is placed by its top left corner.
    let half = galley.size() / 2.0;
    let (sin, cos) = angle.sin_cos();
    let offset = vec2(half.x * cos - half.y * sin, half.x * sin + half.y * cos);
    let mut text = TextShape::new(centre - offset, galley, colour);
    text.angle = angle;
    painter.add(text);
}

/// The order to paint the leaves in, back to front. A leaf comes before another when it lies
/// wholly on the far side of the other's plane, or the other wholly on the near side of its
/// own; leaves that no plane separates (none, as leaves never pass through each other) follow
/// their depth.
fn order(quads: &[Quad], view: &View) -> Vec<usize> {
    let n = quads.len();
    let depth: Vec<f32> = quads.iter().map(|q| view.to_camera(q.centre()).z).collect();
    // `before[a]` lists the leaves that must be painted after `a`.
    let mut before: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut waiting = vec![0usize; n];
    for a in 0..n {
        for b in 0..n {
            if a != b && behind(&quads[a], &quads[b], view.eye) {
                before[a].push(b);
                waiting[b] += 1;
            }
        }
    }
    let mut done = vec![false; n];
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        // The farthest leaf nothing waits for; on a cycle, the farthest left.
        let pick = (0..n)
            .filter(|&i| !done[i] && waiting[i] == 0)
            .max_by(|&a, &b| depth[a].total_cmp(&depth[b]))
            .or_else(|| {
                (0..n)
                    .filter(|&i| !done[i])
                    .max_by(|&a, &b| depth[a].total_cmp(&depth[b]))
            });
        let Some(i) = pick else { break };
        done[i] = true;
        out.push(i);
        for &j in &before[i] {
            waiting[j] = waiting[j].saturating_sub(1);
        }
    }
    out
}

/// `a` lies behind `b` for an eye at `eye`.
fn behind(a: &Quad, b: &Quad, eye: V3) -> bool {
    const EPS: f32 = 1e-3;
    let side = |plane: &Quad, p: V3| (p - plane.corners[0]).dot(plane.normal());
    let eye_b = side(b, eye);
    let eye_a = side(a, eye);
    // `a` wholly on the far side of `b`'s plane.
    let far = eye_b.abs() > EPS && a.corners.iter().all(|&c| side(b, c) * eye_b <= EPS);
    // `b` wholly on the near side of `a`'s plane.
    let near = eye_a.abs() > EPS && b.corners.iter().all(|&c| side(a, c) * eye_a >= -EPS);
    let overlap_far = a.corners.iter().any(|&c| side(b, c) * eye_b < -EPS);
    let overlap_near = b.corners.iter().any(|&c| side(a, c) * eye_a > EPS);
    (far && overlap_far) || (near && overlap_near)
}

/// The middle of the drawn faces, for tests: where the face of `leaf` was drawn.
#[must_use]
pub fn centre_of(drawn: &[Drawn], leaf: usize) -> Option<Pos2> {
    drawn.iter().rev().find(|d| d.leaf == leaf).map(|d| {
        let c = d.corners;
        pos2(
            (c[0].x + c[1].x + c[2].x + c[3].x) / 4.0,
            (c[0].y + c[1].y + c[2].y + c[3].y) / 4.0,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::super::geometry::{Camera, OPTICAL_THICKNESS};
    use super::*;

    fn book(pages: usize) -> Book {
        Book::of_pages(
            &vec![None; pages],
            (420.0, 595.0),
            SpineSide::Left,
            OPTICAL_THICKNESS,
        )
    }

    #[test]
    fn a_closed_book_paints_its_top_leaf_last() {
        let b = book(8);
        let view = Camera::default().view(b.centre(), b.radius());
        let quads = b.quads(0.0);
        let painted = order(&quads, &view);
        assert_eq!(painted.last(), Some(&0), "the first leaf lies on top");
        assert_eq!(painted.first(), Some(&3), "the last leaf at the bottom");
        // Seen from below the table, the other way round.
        let under = Camera {
            pitch: -0.9,
            ..Camera::default()
        };
        let view = under.view(b.centre(), b.radius());
        assert_eq!(order(&quads, &view).last(), Some(&3));
    }

    #[test]
    fn a_turning_leaf_is_painted_over_both_sides() {
        let b = book(8);
        let view = Camera::default().view(b.centre(), b.radius());
        for s in [0.3, 0.5, 1.5, 1.7, 2.5] {
            let quads = b.quads(s);
            let painted = order(&quads, &view);
            let turning = s.floor() as usize;
            assert_eq!(painted.last(), Some(&turning), "s = {s}");
        }
    }

    #[test]
    fn the_seen_face_reads_upright() {
        let b = book(4);
        let view = Camera::top().view(b.centre(), b.radius());
        let quads = b.quads(1.0);
        // Leaf 0 turned shows its verso: upright, its bottom left lies left of its bottom right.
        assert!(!view.sees_recto(&quads[0]));
        let c = upright(&quads[0], false, SpineSide::Left);
        assert!(c[0].x < c[1].x && c[3].y > c[0].y);
        let top = Book::of_pages(
            &[None; 4],
            (420.0, 595.0),
            SpineSide::Top,
            OPTICAL_THICKNESS,
        );
        let quads = top.quads(1.0);
        let c = upright(&quads[0], false, SpineSide::Top);
        assert!(c[0].x < c[1].x && c[3].y > c[0].y, "{c:?}");
    }
}
