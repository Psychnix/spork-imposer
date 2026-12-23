// SPDX-License-Identifier: GPL-3.0-or-later

//! The geometry of the 3D fold preview (spec `panels-domain.md` 5.3), free of any GPU.
//!
//! Everything is a book of leaves turning around a spine:
//! - the folded signature of the mode "Falten" is the closed book its leaves make
//!   (`FoldCell.leaf` from the top), with the smaller folio of each leaf facing up;
//! - the reader copy is the book of the pages of a part in reading order.
//!
//! The book is built in a frame of its own: `a` is the distance from the spine, `b` runs along
//! the spine, `z` points up from the table. A leaf at rest on the starting side lies at `a ≥ 0`;
//! turning it rotates it about the spine to `a ≤ 0`. [`place`] maps the frame into space for
//! the spine side of the product: on the left, on the right or at the top.
//!
//! Leaves never pass through each other: the leaves on each side lie one sheet thickness apart,
//! and the turning leaf keeps its hinge above the side it lies over (see [`hinge`]).

use std::f32::consts::PI;
use std::ops::{Add, Mul, Neg, Sub};

use spork_engine::fold::{FoldLayout, SpineSide};
use spork_geom::Edge;
use spork_model::PageId;

/// Optical thickness of a sheet when the paper does not give one: 0.3 mm in points.
pub const OPTICAL_THICKNESS: f32 = 0.3 * 72.0 / 25.4;

/// A point or direction in space, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V3 {
    /// Across, to the right.
    pub x: f32,
    /// Up the page.
    pub y: f32,
    /// Up from the table, towards the viewer at rest.
    pub z: f32,
}

impl V3 {
    /// The point `x`, `y`, `z`.
    #[must_use]
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    /// Dot product.
    #[must_use]
    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    /// Cross product.
    #[must_use]
    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    /// Length.
    #[must_use]
    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    /// The same direction with length 1; zero stays zero.
    #[must_use]
    pub fn normalized(self) -> Self {
        let l = self.length();
        if l > f32::EPSILON {
            self * (1.0 / l)
        } else {
            self
        }
    }
}

impl Add for V3 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl Sub for V3 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl Mul<f32> for V3 {
    type Output = Self;
    fn mul(self, k: f32) -> Self {
        Self::new(self.x * k, self.y * k, self.z * k)
    }
}

impl Neg for V3 {
    type Output = Self;
    fn neg(self) -> Self {
        self * -1.0
    }
}

/// What a face of a leaf shows: the number of the page and, in the reader copy, the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Face {
    /// Page number: the folio in the mode "Falten", the number in the part in the reader copy.
    pub number: u32,
    /// The logical page, when there is one.
    pub page: Option<PageId>,
}

/// A leaf: the page on its recto (facing up while the leaf lies on the starting side) and on its
/// verso. `None` is a blank face.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Leaf {
    /// Recto.
    pub recto: Option<Face>,
    /// Verso.
    pub verso: Option<Face>,
}

/// A leaf in space: the corners of its recto as the recto is read upright, bottom left, bottom
/// right, top right, top left. The verso is the same quad seen from behind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quad {
    /// Corners.
    pub corners: [V3; 4],
    /// Index of the leaf in the book.
    pub leaf: usize,
}

impl Quad {
    /// The side the recto faces.
    #[must_use]
    pub fn normal(&self) -> V3 {
        let [c0, c1, _, c3] = self.corners;
        (c1 - c0).cross(c3 - c0).normalized()
    }

    /// The middle.
    #[must_use]
    pub fn centre(&self) -> V3 {
        let [c0, _, c2, _] = self.corners;
        (c0 + c2) * 0.5
    }

    /// The point at `u` across and `v` up the recto, both from 0 to 1.
    #[must_use]
    pub fn at(&self, u: f32, v: f32) -> V3 {
        let [c0, c1, _, c3] = self.corners;
        c0 + (c1 - c0) * u + (c3 - c0) * v
    }
}

/// A book: leaves of one size turning about a spine.
#[derive(Clone, Debug, PartialEq)]
pub struct Book {
    /// Leaves, from the first.
    pub leaves: Vec<Leaf>,
    /// Width of a page, in points.
    pub width: f32,
    /// Height of a page, in points.
    pub height: f32,
    /// Where the spine lies.
    pub spine: SpineSide,
    /// Thickness of a sheet, in points.
    pub thickness: f32,
}

/// The pages a book shows open at a whole number of turned leaves, in reading order: the page
/// before the spine and the page after it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Opened {
    /// The page read first (the verso of the last turned leaf).
    pub first: Option<Face>,
    /// The page read second (the recto of the first leaf not turned).
    pub second: Option<Face>,
}

impl Book {
    /// The reader copy of `pages` in reading order; `None` is a blank page.
    #[must_use]
    pub fn of_pages(
        pages: &[Option<PageId>],
        size: (f32, f32),
        spine: SpineSide,
        thickness: f32,
    ) -> Self {
        let face = |i: usize| {
            pages.get(i).map(|page| Face {
                number: u32::try_from(i + 1).unwrap_or(u32::MAX),
                page: *page,
            })
        };
        let leaves = (0..pages.len().div_ceil(2))
            .map(|k| Leaf {
                recto: face(2 * k),
                verso: face(2 * k + 1),
            })
            .collect();
        Self {
            leaves,
            width: size.0,
            height: size.1,
            spine,
            thickness,
        }
    }

    /// Turns from 0 (closed, the first recto up) to the number of leaves (closed, the last
    /// verso up).
    #[must_use]
    pub fn turns(&self) -> f32 {
        self.leaves.len() as f32
    }

    /// The leaves when `s` leaves are turned; between two whole numbers leaf `floor(s)` is
    /// under way. Bottom leaves come first.
    #[must_use]
    pub fn quads(&self, s: f32) -> Vec<Quad> {
        let n = self.leaves.len();
        let s = s.clamp(0.0, self.turns());
        let t = self.thickness;
        (0..n)
            .map(|k| {
                let theta = (s - k as f32).clamp(0.0, 1.0) * PI;
                let h = hinge(k, n, theta, t);
                let corners = self.corners().map(|(a, b)| {
                    let (sin, cos) = theta.sin_cos();
                    place(self.spine, a * cos, b, h + a * sin)
                });
                Quad { corners, leaf: k }
            })
            .collect()
    }

    /// The corners of a recto at rest, in the frame of the book (`a`, `b`), in the order of
    /// [`Quad::corners`].
    fn corners(&self) -> [(f32, f32); 4] {
        let (w, h) = (self.width, self.height);
        match self.spine {
            // The spine at the left edge of the recto.
            SpineSide::Left => [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)],
            // The spine at its right edge: the recto lies at negative x (see `place`).
            SpineSide::Right => [(w, 0.0), (0.0, 0.0), (0.0, h), (w, h)],
            // The spine at its head: the page hangs below the spine.
            SpineSide::Top => [(h, 0.0), (h, w), (0.0, w), (0.0, 0.0)],
        }
    }

    /// The pages shown when `s` rounded leaves are turned.
    #[must_use]
    pub fn opened(&self, s: f32) -> Opened {
        let k = s.clamp(0.0, self.turns()).round() as usize;
        Opened {
            first: k.checked_sub(1).and_then(|i| self.leaves[i].verso),
            second: self.leaves.get(k).and_then(|l| l.recto),
        }
    }

    /// Radius of a sphere about the middle of the closed book that holds the book at any turn.
    #[must_use]
    pub fn radius(&self) -> f32 {
        let away = match self.spine {
            SpineSide::Top => self.height,
            SpineSide::Left | SpineSide::Right => self.width,
        };
        let along = match self.spine {
            SpineSide::Top => self.width,
            SpineSide::Left | SpineSide::Right => self.height,
        };
        (away * away + (along / 2.0).powi(2)).sqrt()
    }

    /// The middle of the spine: what the camera looks at.
    #[must_use]
    pub fn centre(&self) -> V3 {
        let along = match self.spine {
            SpineSide::Top => self.width,
            SpineSide::Left | SpineSide::Right => self.height,
        };
        place(
            self.spine,
            0.0,
            along / 2.0,
            self.leaves.len() as f32 * self.thickness / 2.0,
        )
    }
}

/// Height of the hinge of leaf `k` of `n` at angle `theta` (0 at rest on the starting side, π at
/// rest on the other side), for sheets `t` thick.
///
/// On the starting side the leaves not turned lie with the first on top, `t` apart; on the other
/// side the turned leaves lie with the last turned on top. While the leaf lies over the starting
/// side (θ < π/2) its hinge stays at or above its height there, and over the other side
/// (θ > π/2) at or above its height there; it moves between the two only on the side where that
/// keeps it above the other leaves.
fn hinge(k: usize, n: usize, theta: f32, t: f32) -> f32 {
    let start = (n - 1 - k) as f32 * t;
    let end = k as f32 * t;
    let half = PI / 2.0;
    if end >= start {
        // Rise over the starting side, then rest.
        start + (end - start) * (theta / half).min(1.0)
    } else {
        // Rest over the starting side, then sink over the other.
        start + (end - start) * ((theta - half) / half).max(0.0)
    }
}

/// The point at `a` from the spine, `b` along it and `z` above the table, in space.
fn place(spine: SpineSide, a: f32, b: f32, z: f32) -> V3 {
    match spine {
        SpineSide::Left => V3::new(a, b, z),
        SpineSide::Right => V3::new(-a, b, z),
        SpineSide::Top => V3::new(b, -a, z),
    }
}

/// A face of the folded signature: where its spine lies when the page is read upright.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoldedFace {
    /// Folio.
    pub folio: u32,
    /// Leaf, from 0 at the top.
    pub leaf: u32,
    /// The face looks up in the closed signature.
    pub up: bool,
    /// The edge of the upright page that lies at the spine.
    pub spine: Edge,
}

/// The folded signature of `layout`: the closed book of its leaves, and its faces.
///
/// Each panel of the sheet becomes a leaf: the cell on the front and the cell behind it on the
/// back (the back is indexed after turning the sheet over its vertical axis). The face with the
/// smaller folio looks up.
#[must_use]
pub fn folded(
    layout: &FoldLayout,
    spine: SpineSide,
    size: (f32, f32),
    thickness: f32,
) -> (Book, Vec<FoldedFace>) {
    let cols = layout.grid.cols;
    let count = layout.front.len();
    let mut leaves = vec![Leaf::default(); count];
    let mut faces = Vec::with_capacity(2 * count);
    for (i, front) in layout.front.iter().enumerate() {
        let (c, r) = (i as u32 % cols, i as u32 / cols);
        let back = layout.back_at(cols - 1 - c, r);
        let front = *front;
        let (up, down) = if front.folio <= back.folio {
            (front, back)
        } else {
            (back, front)
        };
        let leaf = up.leaf as usize;
        if let Some(slot) = leaves.get_mut(leaf) {
            slot.recto = Some(Face {
                number: up.folio,
                page: None,
            });
            slot.verso = Some(Face {
                number: down.folio,
                page: None,
            });
        }
        for (cell, is_up) in [(up, true), (down, false)] {
            faces.push(FoldedFace {
                folio: cell.folio,
                leaf: cell.leaf,
                up: is_up,
                // The page is turned by `head` on the sheet: turning it back reads it upright.
                spine: cell.spine.rotated(cell.head.inverse()),
            });
        }
    }
    let book = Book {
        leaves,
        width: size.0,
        height: size.1,
        spine,
        thickness,
    };
    (book, faces)
}

/// The edge of an upright page at the spine: for the recto (facing up) and the verso. A leaf
/// turns about a vertical spine like a book page, so its verso reads with the spine on the
/// other side; about a spine at the top it flips up like a calendar sheet, so its verso reads
/// with the spine at the foot.
#[must_use]
pub fn spine_edges(spine: SpineSide) -> (Edge, Edge) {
    match spine {
        SpineSide::Left => (Edge::Left, Edge::Right),
        SpineSide::Right => (Edge::Right, Edge::Left),
        SpineSide::Top => (Edge::Top, Edge::Bottom),
    }
}

/// An orbit camera about a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// Turn about the vertical axis, in radians; 0 looks from the foot of the book.
    pub yaw: f32,
    /// Height of the eye over the table, in radians; π/2 looks straight down.
    pub pitch: f32,
    /// Distance as a multiple of the distance that fits the book.
    pub zoom: f32,
}

/// The highest the camera looks down: just short of straight down, so "right" stays defined.
const PITCH_MAX: f32 = PI / 2.0 - 0.001;

/// Field of view, vertical, in radians.
pub const FOV: f32 = 0.6;

impl Default for Camera {
    fn default() -> Self {
        Self {
            yaw: -0.35,
            pitch: 0.9,
            zoom: 1.0,
        }
    }
}

impl Camera {
    /// Straight down on the book.
    #[must_use]
    pub fn top() -> Self {
        Self {
            yaw: 0.0,
            pitch: PITCH_MAX,
            zoom: 1.0,
        }
    }

    /// From the foot of the book, just above the table.
    #[must_use]
    pub fn side() -> Self {
        Self {
            yaw: 0.0,
            pitch: 0.15,
            zoom: 1.0,
        }
    }

    /// Turns the camera by `dx` and `dy` radians.
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw = (self.yaw + dx).rem_euclid(2.0 * PI);
        self.pitch = (self.pitch + dy).clamp(-PITCH_MAX, PITCH_MAX);
    }

    /// Zooms in by `factor` (more than 1 comes closer).
    pub fn zoom_by(&mut self, factor: f32) {
        if factor > 0.0 {
            self.zoom = (self.zoom / factor).clamp(0.2, 5.0);
        }
    }

    /// The view of a scene of `radius` about `target`.
    #[must_use]
    pub fn view(&self, target: V3, radius: f32) -> View {
        let distance = radius.max(1.0) / (FOV / 2.0).sin() * 1.05 * self.zoom;
        let (sp, cp) = self.pitch.sin_cos();
        let (sy, cy) = self.yaw.sin_cos();
        let eye = target + V3::new(cp * sy, -cp * cy, sp) * distance;
        let forward = (target - eye).normalized();
        let right = forward.cross(V3::new(0.0, 0.0, 1.0)).normalized();
        let up = right.cross(forward);
        View {
            eye,
            right,
            up,
            forward,
        }
    }
}

/// Where the camera is and where it looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The eye.
    pub eye: V3,
    /// Right on the screen.
    pub right: V3,
    /// Up on the screen.
    pub up: V3,
    /// Into the screen.
    pub forward: V3,
}

impl View {
    /// `p` in the camera frame: across, up, depth.
    #[must_use]
    pub fn to_camera(&self, p: V3) -> V3 {
        let v = p - self.eye;
        V3::new(v.dot(self.right), v.dot(self.up), v.dot(self.forward))
    }

    /// The recto of `quad` faces the eye.
    #[must_use]
    pub fn sees_recto(&self, quad: &Quad) -> bool {
        (self.eye - quad.centre()).dot(quad.normal()) >= 0.0
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde_json::Value;
    use spork_engine::fold::simulate;
    use spork_model::marks::FoldScheme;

    use super::*;

    /// The built-in fold schemes of the library.
    fn builtin_schemes() -> Vec<FoldScheme> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../resources/library/folds");
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .expect("the fold folder")
            .map(|e| e.expect("an entry").path())
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
            .collect();
        files.sort();
        files
            .iter()
            .map(|f| {
                let value: Value =
                    serde_json::from_str(&std::fs::read_to_string(f).expect("a file"))
                        .expect("json");
                serde_json::from_value(value["fold_scheme"].clone()).expect("a fold scheme")
            })
            .collect()
    }

    const PAGE: (f32, f32) = (420.0, 595.0);
    const T: f32 = OPTICAL_THICKNESS;

    /// Smallest distance between `p` and the rectangle `q`.
    fn to_quad(p: V3, q: &Quad) -> f32 {
        let [c0, c1, _, c3] = q.corners;
        let (eu, ev) = (c1 - c0, c3 - c0);
        let d = p - c0;
        let u = (d.dot(eu) / eu.dot(eu)).clamp(0.0, 1.0);
        let v = (d.dot(ev) / ev.dot(ev)).clamp(0.0, 1.0);
        (p - (c0 + eu * u + ev * v)).length()
    }

    /// Area of the overlap of the footprints of two quads on the table, by sampling.
    fn shared_footprint(a: &Quad, b: &Quad) -> bool {
        let bounds = |q: &Quad| {
            let xs = q.corners.map(|c| c.x);
            let ys = q.corners.map(|c| c.y);
            (
                xs.iter().copied().fold(f32::MAX, f32::min),
                xs.iter().copied().fold(f32::MIN, f32::max),
                ys.iter().copied().fold(f32::MAX, f32::min),
                ys.iter().copied().fold(f32::MIN, f32::max),
            )
        };
        let (ax0, ax1, ay0, ay1) = bounds(a);
        let (bx0, bx1, by0, by1) = bounds(b);
        let w = ax1.min(bx1) - ax0.max(bx0);
        let h = ay1.min(by1) - ay0.max(by0);
        w > 0.5 && h > 0.5
    }

    /// Smallest distance between two quads, by sampling both.
    fn gap(a: &Quad, b: &Quad) -> f32 {
        const N: usize = 12;
        let mut best = f32::MAX;
        for i in 0..=N {
            for j in 0..=N {
                let (u, v) = (i as f32 / N as f32, j as f32 / N as f32);
                best = best.min(to_quad(a.at(u, v), b)).min(to_quad(b.at(u, v), a));
            }
        }
        best
    }

    /// Checks that no two leaves of `book` sharing space come closer than half a sheet, for every
    /// turn from 0 to the end in steps of 0.05.
    fn assert_apart(book: &Book) {
        let steps = (book.turns() / 0.05).round() as usize;
        for step in 0..=steps {
            let s = step as f32 * 0.05;
            let quads = book.quads(s);
            for (i, a) in quads.iter().enumerate() {
                for b in &quads[i + 1..] {
                    if shared_footprint(a, b) {
                        let g = gap(a, b);
                        assert!(
                            g >= book.thickness / 2.0 - 1e-3,
                            "leaves {} and {} are {g} apart at s = {s} ({:?})",
                            a.leaf,
                            b.leaf,
                            book.spine
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn fold_math_final_state() {
        let schemes = builtin_schemes();
        assert!(schemes.len() >= 8, "the library has its fold schemes");
        for scheme in &schemes {
            for spine in [SpineSide::Left, SpineSide::Right, SpineSide::Top] {
                let layout = simulate(scheme, spine).expect("a built-in scheme folds");
                let (book, faces) = folded(&layout, spine, PAGE, T);
                let id = scheme.id.as_str();
                // One leaf per panel, all filled.
                assert_eq!(book.leaves.len(), layout.front.len(), "{id}");
                assert!(
                    book.leaves
                        .iter()
                        .all(|l| l.recto.is_some() && l.verso.is_some()),
                    "{id}: every leaf has two pages"
                );
                // The closed book lies in the order of `FoldCell.leaf`: leaf 0 on top.
                let quads = book.quads(0.0);
                let mut by_height: Vec<&Quad> = quads.iter().collect();
                by_height.sort_by(|a, b| b.centre().z.total_cmp(&a.centre().z));
                let order: Vec<usize> = by_height.iter().map(|q| q.leaf).collect();
                assert_eq!(order, (0..quads.len()).collect::<Vec<_>>(), "{id}");
                for face in &faces {
                    let cell_leaf = face.leaf as usize;
                    let leaf = book.leaves[cell_leaf];
                    let shown = if face.up { leaf.recto } else { leaf.verso };
                    assert_eq!(
                        shown.map(|f| f.number),
                        Some(face.folio),
                        "{id}: folio {} lies on leaf {}",
                        face.folio,
                        face.leaf
                    );
                }
                // Head and spine as in `FoldLayout`: read upright, every page facing up has the
                // spine where the product has it, every page facing down the other way round.
                if scheme.id.as_str().starts_with("fold.") && is_signature(scheme) {
                    let (recto, verso) = spine_edges(spine);
                    for face in &faces {
                        let want = if face.up { recto } else { verso };
                        assert_eq!(
                            face.spine, want,
                            "{id} {spine:?}: folio {} has its spine at {:?}",
                            face.folio, face.spine
                        );
                    }
                }
            }
        }
    }

    /// A scheme that binds: its folded sheet reads 1, 2, 3 … down the leaves.
    fn is_signature(scheme: &FoldScheme) -> bool {
        let layout = simulate(scheme, SpineSide::Left).expect("folds");
        let (book, _) = folded(&layout, SpineSide::Left, PAGE, T);
        book.leaves.iter().enumerate().all(|(k, l)| {
            l.recto.map(|f| f.number) == Some(2 * k as u32 + 1)
                && l.verso.map(|f| f.number) == Some(2 * k as u32 + 2)
        })
    }

    #[test]
    fn the_folded_signatures_read_in_order() {
        for id in ["fold.single-4", "fold.cross-8", "fold.cross-16"] {
            let scheme = builtin_schemes()
                .into_iter()
                .find(|s| s.id.as_str() == id)
                .expect("a built-in scheme");
            assert!(is_signature(&scheme), "{id} reads 1, 2, 3 …");
        }
    }

    #[test]
    fn no_interpenetration() {
        for spine in [SpineSide::Left, SpineSide::Right, SpineSide::Top] {
            for pages in [1, 2, 3, 4, 8, 16, 32] {
                let book = Book::of_pages(&vec![None; pages], PAGE, spine, T);
                assert_apart(&book);
            }
            // The folded signatures too, closed and turned page by page.
            for scheme in builtin_schemes() {
                let layout = simulate(&scheme, spine).expect("folds");
                let (book, _) = folded(&layout, spine, PAGE, T);
                assert_apart(&book);
            }
        }
    }

    #[test]
    fn a_turned_leaf_lies_on_the_other_side_of_the_spine() {
        let book = Book::of_pages(&[None; 8], PAGE, SpineSide::Left, T);
        let quads = book.quads(1.0);
        assert!(quads[0].corners.iter().all(|c| c.x <= 1e-3));
        assert!(quads[1].corners.iter().all(|c| c.x >= -1e-3));
        // Its verso looks up now.
        assert!(quads[0].normal().z < -0.99);
        assert!(quads[1].normal().z > 0.99);
        let rtl = Book::of_pages(&[None; 8], PAGE, SpineSide::Right, T);
        assert!(rtl.quads(0.0)[0].corners.iter().all(|c| c.x <= 1e-3));
        assert!(rtl.quads(0.0)[0].normal().z > 0.99, "the recto looks up");
        let top = Book::of_pages(&[None; 8], PAGE, SpineSide::Top, T);
        assert!(top.quads(0.0)[0].corners.iter().all(|c| c.y <= 1e-3));
        assert!(top.quads(0.0)[0].normal().z > 0.99, "the recto looks up");
    }

    #[test]
    fn an_opened_book_shows_the_verso_before_and_the_recto_after_the_spine() {
        let book = Book::of_pages(&vec![None; 16], PAGE, SpineSide::Left, T);
        let opened = book.opened(2.0);
        assert_eq!(opened.first.map(|f| f.number), Some(4));
        assert_eq!(opened.second.map(|f| f.number), Some(5));
        assert_eq!(book.opened(0.0).first, None);
        assert_eq!(book.opened(0.0).second.map(|f| f.number), Some(1));
        assert_eq!(book.opened(8.0).first.map(|f| f.number), Some(16));
        assert_eq!(book.opened(8.0).second, None);
    }

    #[test]
    fn the_camera_looks_at_the_target_from_its_angles() {
        let target = V3::new(10.0, 20.0, 0.0);
        let view = Camera::top().view(target, 100.0);
        assert!(view.forward.z < -0.99, "straight down");
        let c = view.to_camera(target);
        assert!(c.x.abs() < 1e-2 && c.y.abs() < 1e-2 && c.z > 0.0);
        let side = Camera::side().view(target, 100.0);
        assert!(side.forward.y > 0.9, "from the foot");
        let mut cam = Camera::default();
        cam.orbit(0.0, 10.0);
        assert!(cam.pitch < PI / 2.0);
        cam.zoom_by(2.0);
        assert!((cam.zoom - 0.5).abs() < 1e-6);
    }
}
