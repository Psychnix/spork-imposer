// SPDX-License-Identifier: GPL-3.0-or-later

//! Cutting a page image at the clip path of its placement.
//!
//! The clip of a placement is the trim plus the bleed, cut back where a neighbour needs it. When
//! the page is turned freely on the sheet the clip turns with it: it is then a rectangle that is
//! not parallel to the axes, and its bounding box would show corners of the image that the
//! output cuts away. A painter can clip to a rectangle only, so the mesh of the image is cut
//! against the outline itself.

use egui::Pos2;
use egui::epaint::{Mesh, Vertex};

/// How far (in screen points) a point may lie outside an edge and still count as on it.
const SLACK: f32 = 1e-3;

/// The outline as a convex polygon to cut meshes against, or `None` when the rectangle of its
/// bounds does the same (an outline that is parallel to the axes) or when it is no convex
/// polygon (then the bounds are all there is).
///
/// `points` are the corners of one closed sub-path; the first point may be repeated at the end.
#[must_use]
pub fn outline(points: &[Pos2]) -> Option<Vec<Pos2>> {
    let mut corners: Vec<Pos2> = points.to_vec();
    if corners.len() > 1 && corners.first() == corners.last() {
        corners.pop();
    }
    if corners.len() < 3 {
        return None;
    }
    let n = corners.len();
    let edges = || (0..n).map(|i| (corners[i], corners[(i + 1) % n]));
    // Convex: every turn goes the same way.
    let mut turn = 0.0_f32;
    for i in 0..n {
        let (a, b, c) = (corners[i], corners[(i + 1) % n], corners[(i + 2) % n]);
        let cross = (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x);
        if cross.abs() <= SLACK {
            continue;
        }
        if turn != 0.0 && cross.signum() != turn.signum() {
            return None;
        }
        turn = cross;
    }
    if turn == 0.0 {
        return None;
    }
    if edges().all(|(a, b)| (a.x - b.x).abs() <= SLACK || (a.y - b.y).abs() <= SLACK) {
        return None;
    }
    Some(corners)
}

/// The signed distance of `p` inside the edge `a`→`b` of a polygon that runs the way `side`
/// says (1 or −1): positive inside, negative outside.
fn inside(a: Pos2, b: Pos2, side: f32, p: Pos2) -> f32 {
    let (e, d) = (b - a, p - a);
    let length = e.length().max(f32::EPSILON);
    side * (e.x * d.y - e.y * d.x) / length
}

/// Which way a polygon runs: 1 or −1 as the sign of its signed area.
fn side(polygon: &[Pos2]) -> f32 {
    let n = polygon.len();
    let area: f32 = (0..n)
        .map(|i| {
            let (a, b) = (polygon[i], polygon[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum();
    if area < 0.0 { -1.0 } else { 1.0 }
}

/// A vertex between two others, at `t` of the way from `a` to `b`.
fn mix(a: &Vertex, b: &Vertex, t: f32) -> Vertex {
    Vertex {
        pos: a.pos + (b.pos - a.pos) * t,
        uv: a.uv + (b.uv - a.uv) * t,
        color: a.color,
    }
}

/// The part of the convex polygon `subject` that lies inside the convex `outline`, with the
/// texture coordinates interpolated (the polygon of a page piece is a parallelogram on the
/// screen, so they are linear along it). Empty when nothing is left.
#[must_use]
pub fn cut(subject: &[Vertex], outline: &[Pos2]) -> Vec<Vertex> {
    let side = side(outline);
    let mut result: Vec<Vertex> = subject.to_vec();
    for i in 0..outline.len() {
        let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
        let input = std::mem::take(&mut result);
        for (j, current) in input.iter().enumerate() {
            let previous = &input[(j + input.len() - 1) % input.len()];
            let d_current = inside(a, b, side, current.pos);
            let d_previous = inside(a, b, side, previous.pos);
            let keep_current = d_current >= -SLACK;
            let keep_previous = d_previous >= -SLACK;
            if keep_current != keep_previous {
                // The edge of the subject crosses the line: the crossing is where the distance
                // is zero.
                let t = d_previous / (d_previous - d_current);
                result.push(mix(previous, current, t));
            }
            if keep_current {
                result.push(*current);
            }
        }
        if result.is_empty() {
            break;
        }
    }
    result
}

/// The mesh of the convex `polygon` (its vertices in order) as a fan of triangles, or `None`
/// when it has no area to draw.
#[must_use]
pub fn fan(texture: egui::TextureId, polygon: Vec<Vertex>) -> Option<Mesh> {
    if polygon.len() < 3 {
        return None;
    }
    let count = u32::try_from(polygon.len()).ok()?;
    let mut mesh = Mesh::with_texture(texture);
    mesh.vertices = polygon;
    for i in 1..count - 1 {
        mesh.indices.extend([0, i, i + 1]);
    }
    Some(mesh)
}

/// `mesh` of one convex polygon (its vertices in order, as the painter builds a piece) cut at
/// `outline`, or `None` when none of it is inside.
#[must_use]
pub fn cut_mesh(mesh: &Mesh, outline: &[Pos2]) -> Option<Mesh> {
    fan(mesh.texture_id, cut(&mesh.vertices, outline))
}

#[cfg(test)]
mod tests {
    use egui::Color32;

    use super::*;

    fn p(x: f32, y: f32) -> Pos2 {
        Pos2::new(x, y)
    }

    /// A square from 0 to `size` with the texture coordinates running 0 to 1 over it.
    fn square(size: f32) -> Mesh {
        let mut mesh = Mesh::default();
        for (x, y, u, v) in [
            (0.0, 0.0, 0.0, 0.0),
            (size, 0.0, 1.0, 0.0),
            (size, size, 1.0, 1.0),
            (0.0, size, 0.0, 1.0),
        ] {
            mesh.vertices.push(Vertex {
                pos: p(x, y),
                uv: p(u, v),
                color: Color32::WHITE,
            });
        }
        mesh.indices.extend([0, 1, 2, 0, 2, 3]);
        mesh
    }

    fn diamond() -> Vec<Pos2> {
        vec![p(50.0, 10.0), p(90.0, 50.0), p(50.0, 90.0), p(10.0, 50.0)]
    }

    fn area(polygon: &[Vertex]) -> f32 {
        let n = polygon.len();
        (0..n)
            .map(|i| {
                let (a, b) = (polygon[i].pos, polygon[(i + 1) % n].pos);
                a.x * b.y - b.x * a.y
            })
            .sum::<f32>()
            .abs()
            / 2.0
    }

    #[test]
    fn an_outline_parallel_to_the_axes_is_left_to_the_clip_rectangle() {
        let rect = [p(0.0, 0.0), p(10.0, 0.0), p(10.0, 5.0), p(0.0, 5.0)];
        assert!(outline(&rect).is_none());
        let closed = [rect[0], rect[1], rect[2], rect[3], rect[0]];
        assert!(outline(&closed).is_none());
    }

    #[test]
    fn a_turned_outline_is_used_whichever_way_it_runs() {
        let turned = diamond();
        assert_eq!(outline(&turned).unwrap(), turned);
        let mut backwards = turned.clone();
        backwards.reverse();
        assert_eq!(outline(&backwards).unwrap(), backwards);
        // The first point repeated at the end, as a closed path flattens.
        let mut closed = turned.clone();
        closed.push(turned[0]);
        assert_eq!(outline(&closed).unwrap(), turned);
    }

    #[test]
    fn an_outline_that_is_not_convex_or_not_an_area_is_left_to_the_bounds() {
        let dart = [p(0.0, 0.0), p(10.0, 5.0), p(0.0, 10.0), p(4.0, 5.0)];
        assert!(outline(&dart).is_none());
        assert!(outline(&[p(0.0, 0.0), p(5.0, 5.0)]).is_none());
        let line = [p(0.0, 0.0), p(5.0, 5.0), p(10.0, 10.0)];
        assert!(outline(&line).is_none());
    }

    #[test]
    fn a_mesh_is_cut_at_the_diamond_and_keeps_the_texture_where_it_was() {
        let cut = cut_mesh(&square(100.0), &diamond()).unwrap();
        // The diamond has half of the area of its bounds, which are 80 by 80.
        assert!(
            (area(&cut.vertices) - 3200.0).abs() < 0.5,
            "{}",
            area(&cut.vertices)
        );
        for v in &cut.vertices {
            // The texture coordinates follow the position: the square maps 0..100 to 0..1.
            assert!((v.uv.x - v.pos.x / 100.0).abs() < 1e-5, "{v:?}");
            assert!((v.uv.y - v.pos.y / 100.0).abs() < 1e-5, "{v:?}");
        }
        // As many triangles as the polygon needs.
        assert_eq!(cut.indices.len(), (cut.vertices.len() - 2) * 3);
    }

    #[test]
    fn what_lies_inside_stays_and_what_lies_outside_goes() {
        // A piece that is inside the diamond altogether stays as it is.
        let mut small = square(10.0);
        for v in &mut small.vertices {
            v.pos += egui::vec2(45.0, 45.0);
        }
        let whole = cut_mesh(&small, &diamond()).unwrap();
        assert_eq!(whole.vertices.len(), 4);
        assert!((area(&whole.vertices) - 100.0).abs() < 1e-3);
        // A piece beyond a corner is nothing.
        assert!(cut_mesh(&square(10.0), &diamond()).is_none());
    }

    #[test]
    fn the_polygon_may_run_either_way() {
        let mut backwards = diamond();
        backwards.reverse();
        let cut = cut_mesh(&square(100.0), &backwards).unwrap();
        assert!((area(&cut.vertices) - 3200.0).abs() < 0.5);
    }
}
