// SPDX-License-Identifier: GPL-3.0-or-later

//! Filling the contours of a mark the way the output fills them: with the non-zero winding rule
//! over all contours of the path together, so that a contour that runs the other way round
//! inside another one is a hole (the rings of a MaxiCode finder are drawn like that).
//!
//! egui fills one convex polygon at a time. Contours that are convex and stand apart from each
//! other (the modules of most barcodes, the patches of a colour bar) stay convex polygons, which
//! egui draws with soft edges. Anything else (a hole, a contour inside another, a concave
//! outline) is cut into trapezoids between horizontal lines through every corner, and the
//! trapezoids that have a non-zero winding number are filled. Contours that cross each other are
//! filled approximately: the winding number is right where the trapezoids are, but their sides
//! are the edges, which cross within a trapezoid.

use egui::epaint::Mesh;
use egui::{Color32, Pos2, Shape, Stroke};

/// Corners closer than this on the screen (in pixels) are one corner.
const EPS: f32 = 1e-3;

/// The shapes that fill `contours` (each a closed outline; a repeated last point is ignored) with
/// the non-zero winding rule.
#[must_use]
pub fn shapes(contours: &[Vec<Pos2>], colour: Color32) -> Vec<Shape> {
    let contours: Vec<&[Pos2]> = contours
        .iter()
        .map(|c| open(c))
        .filter(|c| c.len() >= 3)
        .collect();
    if contours.is_empty() {
        return Vec::new();
    }
    if contours.iter().all(|c| convex(c)) && !overlap(&contours) {
        return contours
            .into_iter()
            .map(|c| Shape::convex_polygon(c.to_vec(), colour, Stroke::NONE))
            .collect();
    }
    let mesh = winding(&contours, colour);
    if mesh.is_empty() {
        Vec::new()
    } else {
        vec![Shape::mesh(mesh)]
    }
}

/// The contour without the point that repeats the first.
fn open(contour: &[Pos2]) -> &[Pos2] {
    match (contour.first(), contour.last()) {
        (Some(first), Some(last)) if contour.len() > 1 && first.distance(*last) < EPS => {
            &contour[..contour.len() - 1]
        }
        _ => contour,
    }
}

/// Whether the corners turn the same way all along. A contour with no area counts as convex.
fn convex(contour: &[Pos2]) -> bool {
    let n = contour.len();
    // Which way the first real turn goes.
    let mut left: Option<bool> = None;
    for i in 0..n {
        let (a, b, c) = (contour[i], contour[(i + 1) % n], contour[(i + 2) % n]);
        let turn = (b - a).x * (c - b).y - (b - a).y * (c - b).x;
        if turn.abs() < EPS * EPS {
            continue;
        }
        if *left.get_or_insert(turn > 0.0) != (turn > 0.0) {
            return false;
        }
    }
    true
}

/// The box of a contour: the smallest and the largest corner.
fn bounds(contour: &[Pos2]) -> (Pos2, Pos2) {
    contour.iter().fold(
        (Pos2::new(f32::MAX, f32::MAX), Pos2::new(f32::MIN, f32::MIN)),
        |(lo, hi), p| (lo.min(*p), hi.max(*p)),
    )
}

/// Whether the boxes of two contours share some area. Boxes that only touch do not: the modules
/// of a barcode lie side by side.
fn overlap(contours: &[&[Pos2]]) -> bool {
    let mut boxes: Vec<(Pos2, Pos2)> = contours.iter().map(|c| bounds(c)).collect();
    boxes.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
    for (i, a) in boxes.iter().enumerate() {
        for b in &boxes[i + 1..] {
            if b.0.x >= a.1.x - EPS {
                break;
            }
            if a.0.y < b.1.y - EPS && b.0.y < a.1.y - EPS {
                return true;
            }
        }
    }
    false
}

/// A side of a contour that is not horizontal, from its upper to its lower end.
struct Edge {
    top: Pos2,
    bottom: Pos2,
    /// +1 where the contour runs down, −1 where it runs up.
    direction: i32,
}

impl Edge {
    /// Where the edge is at height `y`.
    fn x_at(&self, y: f32) -> f32 {
        let t = (y - self.top.y) / (self.bottom.y - self.top.y);
        self.top.x + t * (self.bottom.x - self.top.x)
    }
}

/// The trapezoids of the places where the winding number of `contours` is not zero.
fn winding(contours: &[&[Pos2]], colour: Color32) -> Mesh {
    let mut edges = Vec::new();
    let mut heights = Vec::new();
    for contour in contours {
        for (i, a) in contour.iter().enumerate() {
            let b = contour[(i + 1) % contour.len()];
            heights.push(a.y);
            if (a.y - b.y).abs() < EPS {
                continue;
            }
            edges.push(if a.y < b.y {
                Edge {
                    top: *a,
                    bottom: b,
                    direction: 1,
                }
            } else {
                Edge {
                    top: b,
                    bottom: *a,
                    direction: -1,
                }
            });
        }
    }
    heights.sort_by(f32::total_cmp);
    heights.dedup_by(|a, b| (*a - *b).abs() < EPS);

    let mut mesh = Mesh::default();
    for band in heights.windows(2) {
        let (top, bottom) = (band[0], band[1]);
        let middle = (top + bottom) / 2.0;
        // The edges that run through the whole band, from left to right.
        let mut across: Vec<&Edge> = edges
            .iter()
            .filter(|e| e.top.y <= top + EPS && e.bottom.y >= bottom - EPS)
            .collect();
        across.sort_by(|a, b| a.x_at(middle).total_cmp(&b.x_at(middle)));
        let mut winding = 0;
        for pair in across.windows(2) {
            winding += pair[0].direction;
            if winding == 0 {
                continue;
            }
            let (left, right) = (pair[0], pair[1]);
            let first = mesh.vertices.len() as u32;
            for (x, y) in [
                (left.x_at(top), top),
                (right.x_at(top), top),
                (right.x_at(bottom), bottom),
                (left.x_at(bottom), bottom),
            ] {
                mesh.colored_vertex(Pos2::new(x, y), colour);
            }
            mesh.add_triangle(first, first + 1, first + 2);
            mesh.add_triangle(first, first + 2, first + 3);
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use egui::epaint::Mesh;

    use super::*;

    fn square(x0: f32, y0: f32, x1: f32, y1: f32, reversed: bool) -> Vec<Pos2> {
        let mut points = vec![
            Pos2::new(x0, y0),
            Pos2::new(x1, y0),
            Pos2::new(x1, y1),
            Pos2::new(x0, y1),
        ];
        if reversed {
            points.reverse();
        }
        // Closed, as the flattened paths are.
        points.push(points[0]);
        points
    }

    /// The area the triangles of a mesh cover.
    fn area(mesh: &Mesh) -> f32 {
        mesh.indices
            .chunks(3)
            .map(|t| {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| mesh.vertices[i as usize].pos);
                ((b - a).x * (c - a).y - (b - a).y * (c - a).x).abs() / 2.0
            })
            .sum()
    }

    /// Whether a point lies in a triangle of the mesh.
    fn covers(mesh: &Mesh, p: Pos2) -> bool {
        mesh.indices.chunks(3).any(|t| {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| mesh.vertices[i as usize].pos);
            let side = |u: Pos2, v: Pos2| (v - u).x * (p - u).y - (v - u).y * (p - u).x;
            let (x, y, z) = (side(a, b), side(b, c), side(c, a));
            (x >= 0.0 && y >= 0.0 && z >= 0.0) || (x <= 0.0 && y <= 0.0 && z <= 0.0)
        })
    }

    fn mesh_of(contours: &[Vec<Pos2>]) -> Mesh {
        let shapes = shapes(contours, Color32::BLACK);
        assert_eq!(shapes.len(), 1, "{shapes:?}");
        match shapes.into_iter().next() {
            Some(Shape::Mesh(mesh)) => std::sync::Arc::unwrap_or_clone(mesh),
            other => panic!("not a mesh: {other:?}"),
        }
    }

    #[test]
    fn side_by_side_convex_contours_stay_convex_polygons() {
        let squares = vec![
            square(0.0, 0.0, 10.0, 10.0, false),
            // Touches the first at an edge only.
            square(10.0, 0.0, 20.0, 10.0, false),
            square(30.0, 5.0, 40.0, 15.0, false),
        ];
        let shapes = shapes(&squares, Color32::BLACK);
        assert_eq!(shapes.len(), 3);
        assert!(shapes.iter().all(|s| matches!(s, Shape::Path(_))));
    }

    #[test]
    fn a_contour_that_runs_the_other_way_round_inside_another_is_a_hole() {
        let ring = vec![
            square(0.0, 0.0, 100.0, 100.0, false),
            square(30.0, 30.0, 70.0, 70.0, true),
        ];
        let mesh = mesh_of(&ring);
        assert!((area(&mesh) - (100.0 * 100.0 - 40.0 * 40.0)).abs() < 1e-2);
        assert!(covers(&mesh, Pos2::new(10.0, 10.0)));
        assert!(covers(&mesh, Pos2::new(50.0, 20.0)));
        assert!(!covers(&mesh, Pos2::new(50.0, 50.0)));
    }

    #[test]
    fn a_contour_that_runs_the_same_way_round_inside_another_is_not_a_hole() {
        // Non-zero winding: the inner part has the winding number 2, which is filled.
        let both = vec![
            square(0.0, 0.0, 100.0, 100.0, false),
            square(30.0, 30.0, 70.0, 70.0, false),
        ];
        let mesh = mesh_of(&both);
        assert!((area(&mesh) - 100.0 * 100.0).abs() < 1e-2);
        assert!(covers(&mesh, Pos2::new(50.0, 50.0)));
    }

    #[test]
    fn rings_inside_rings_leave_the_gaps_open() {
        // The finder of a MaxiCode: a disc, a ring in it and a ring in that.
        let rings = vec![
            square(0.0, 0.0, 100.0, 100.0, false),
            square(10.0, 10.0, 90.0, 90.0, true),
            square(20.0, 20.0, 80.0, 80.0, false),
            square(30.0, 30.0, 70.0, 70.0, true),
        ];
        let mesh = mesh_of(&rings);
        let expected = 100.0 * 100.0 - 80.0 * 80.0 + 60.0 * 60.0 - 40.0 * 40.0;
        assert!((area(&mesh) - expected).abs() < 1e-1, "{}", area(&mesh));
        assert!(covers(&mesh, Pos2::new(5.0, 50.0)));
        assert!(!covers(&mesh, Pos2::new(15.0, 50.0)));
        assert!(covers(&mesh, Pos2::new(25.0, 50.0)));
        assert!(!covers(&mesh, Pos2::new(50.0, 50.0)));
    }

    #[test]
    fn a_concave_outline_is_filled_inside_and_not_in_its_notch() {
        // An L: the square 0..20 without the corner 10..20 × 0..10.
        let l = vec![vec![
            Pos2::new(0.0, 0.0),
            Pos2::new(10.0, 0.0),
            Pos2::new(10.0, 10.0),
            Pos2::new(20.0, 10.0),
            Pos2::new(20.0, 20.0),
            Pos2::new(0.0, 20.0),
        ]];
        let mesh = mesh_of(&l);
        assert!((area(&mesh) - 300.0).abs() < 1e-2);
        assert!(covers(&mesh, Pos2::new(5.0, 5.0)));
        assert!(covers(&mesh, Pos2::new(15.0, 15.0)));
        assert!(!covers(&mesh, Pos2::new(15.0, 5.0)));
    }

    #[test]
    fn a_slanted_hole_follows_its_edges() {
        // A diamond hole in a square.
        let diamond = vec![
            Pos2::new(50.0, 20.0),
            Pos2::new(20.0, 50.0),
            Pos2::new(50.0, 80.0),
            Pos2::new(80.0, 50.0),
            Pos2::new(50.0, 20.0),
        ];
        let mesh = mesh_of(&[square(0.0, 0.0, 100.0, 100.0, false), diamond]);
        // The diamond has the area 2 · 30² = 1800.
        assert!(
            (area(&mesh) - (10_000.0 - 1800.0)).abs() < 1e-1,
            "{}",
            area(&mesh)
        );
        assert!(!covers(&mesh, Pos2::new(50.0, 50.0)));
        assert!(!covers(&mesh, Pos2::new(60.0, 40.0)));
        assert!(covers(&mesh, Pos2::new(22.0, 22.0)));
    }

    #[test]
    fn nothing_is_drawn_for_contours_without_area() {
        assert!(
            shapes(
                &[vec![Pos2::new(0.0, 0.0), Pos2::new(5.0, 5.0)]],
                Color32::BLACK
            )
            .is_empty()
        );
        assert!(shapes(&[], Color32::BLACK).is_empty());
    }
}
