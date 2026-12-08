// SPDX-License-Identifier: GPL-3.0-or-later

//! Fold simulation (plan 5.3): which page of a signature lands on which cell of the unfolded
//! sheet, and which way its head points. Nothing about page positions is stored in a fold
//! scheme; it follows from the folds.
//!
//! The sheet lies front side up and the viewer looks at it from above. Cells are counted from
//! the bottom left (column, row), as in PDF space. A fold reflects the moving part about the
//! fold line, reverses its layers and puts it on top (`Over`) or below (`Under`) the part that
//! stays. After the last fold all cells lie on one stack; head, foot and face are trimmed, so
//! every cell becomes a leaf joined at the spine. Leaf `i` from the top carries pages `2i + 1`
//! (its upper face) and `2i + 2` (its lower face).

use spork_geom::{Edge, Quadrant, Size};
use spork_model::common::Grid;
use spork_model::job::ReadingDirection;
use spork_model::marks::{
    Fold, FoldAxis, FoldDirection, FoldPart, FoldPosition, FoldScheme, PanelWidth,
};

/// An absolute fold position may miss a panel boundary by this much (points).
const ABSOLUTE_TOLERANCE: f64 = 1.0;

/// A fold given as a fraction may miss a panel boundary by this share of the extent.
const FRACTION_TOLERANCE: f64 = 0.02;

/// Sizes of the panels of the unfolded sheet.
#[derive(Clone, Debug, PartialEq)]
pub struct Panels {
    /// Width of each column, from the left.
    pub cols: Vec<f64>,
    /// Height of each row, from the bottom.
    pub rows: Vec<f64>,
}

impl Panels {
    /// Panels of size 1: folds can only be given as fractions.
    #[must_use]
    pub fn unit(grid: Grid) -> Self {
        Self {
            cols: vec![1.0; grid.cols as usize],
            rows: vec![1.0; grid.rows as usize],
        }
    }

    /// Panels for pages of `page` (points): rows as high as the page, columns as wide as the
    /// page unless the scheme's width rules say otherwise (roll folds, plan 5.21).
    #[must_use]
    pub fn of(scheme: &FoldScheme, page: Size) -> Self {
        let mut cols = vec![page.w; scheme.grid.cols as usize];
        for rule in &scheme.panels {
            if let Some(c) = cols.get_mut(rule.panel as usize) {
                *c = match rule.width {
                    PanelWidth::Equal => page.w,
                    PanelWidth::Shorter { by } => page.w - by.to_pt(),
                    PanelWidth::Fixed { width } => width.to_pt(),
                };
            }
        }
        Self {
            cols,
            rows: vec![page.h; scheme.grid.rows as usize],
        }
    }
}

/// Where the spine of the folded signature is when it is read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpineSide {
    /// Left-to-right reading.
    #[default]
    Left,
    /// Right-to-left reading.
    Right,
    /// Head binding (calendars, pads): the spine is at the top.
    Top,
}

impl SpineSide {
    /// The spine side of a bound product.
    #[must_use]
    pub fn of(reading: ReadingDirection, head_bind: bool) -> Self {
        match (head_bind, reading) {
            (true, _) => Self::Top,
            (false, ReadingDirection::Ltr) => Self::Left,
            (false, ReadingDirection::Rtl) => Self::Right,
        }
    }

    fn normal(self) -> Vec2 {
        match self {
            Self::Left => Vec2(-1, 0),
            Self::Right => Vec2(1, 0),
            Self::Top => Vec2(0, 1),
        }
    }
}

/// One page on a cell of the unfolded sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoldCell {
    /// Page number within the signature, from 1.
    pub folio: u32,
    /// Turn of the page on the sheet: `R0` has the head at the top, `R90` at the right.
    pub head: Quadrant,
    /// Edge of the cell, in the same view, that lies at the spine.
    pub spine: Edge,
    /// Leaf of the folded signature, from 0 at the top.
    pub leaf: u32,
    /// The cell lies on the same side of the spine fold as the first leaf (the front half of
    /// the signature).
    pub first_half: bool,
}

/// A piece of a fold line on the unfolded sheet: one cell long, on a line between cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crease {
    /// Index of the fold in the scheme, from 0.
    pub fold: u32,
    /// Direction of the line: `V` lies between columns, `H` between rows.
    pub axis: FoldAxis,
    /// The line: the column (for `V`) or row (for `H`) the crease lies before.
    pub line: u32,
    /// The row (for `V`) or column (for `H`) the piece runs along.
    pub along: u32,
    /// Over (valley) or under (mountain), seen on the front of the sheet.
    pub direction: FoldDirection,
}

/// The pages of a fold scheme on the unfolded sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoldLayout {
    /// Columns and rows of cells.
    pub grid: Grid,
    /// The front, seen from above: index `row * cols + col`, row 0 at the bottom.
    pub front: Vec<FoldCell>,
    /// The back, seen after turning the sheet over its vertical axis; indexed the same way
    /// in that view.
    pub back: Vec<FoldCell>,
    /// Fold lines on the front, in fold order.
    pub creases: Vec<Crease>,
}

impl FoldLayout {
    /// Pages printed on this sheet.
    #[must_use]
    pub fn pages(&self) -> u32 {
        2 * self.grid.cols * self.grid.rows
    }

    /// Cell of the front at `col`, `row`.
    #[must_use]
    pub fn front_at(&self, col: u32, row: u32) -> FoldCell {
        self.front[(row * self.grid.cols + col) as usize]
    }

    /// Cell of the back at `col`, `row` in the back view.
    #[must_use]
    pub fn back_at(&self, col: u32, row: u32) -> FoldCell {
        self.back[(row * self.grid.cols + col) as usize]
    }
}

/// Why a fold scheme cannot be simulated.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum FoldError {
    /// The grid has no cells.
    #[error("the fold scheme has no cells")]
    Empty,
    /// The page count does not match the cells (two pages per cell).
    #[error("the fold scheme names {named} pages, its {cells} cells give {}", 2 * cells)]
    Pages {
        /// Pages named by the scheme.
        named: u32,
        /// Cells of the grid.
        cells: u32,
    },
    /// A fold does not lie on a cell boundary inside the folded sheet.
    #[error("fold {index} does not lie between two cells")]
    Position {
        /// Index of the fold, from 0.
        index: usize,
    },
    /// After all folds the cells do not lie on one stack.
    #[error("the folds leave {stacks} stacks instead of one")]
    NotOneStack {
        /// Stacks left.
        stacks: usize,
    },
    /// The scheme has no fold that could form the spine.
    #[error("the spine fold {index} does not exist")]
    Spine {
        /// The fold index asked for.
        index: u32,
    },
}

/// Integer vector in sheet or stack space (x right, y up).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Vec2(i32, i32);

/// Integer 2×2 matrix with determinant ±1: quarter turns and mirrors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Mat([[i32; 2]; 2]);

impl Mat {
    const IDENTITY: Self = Self([[1, 0], [0, 1]]);
    const MIRROR_X: Self = Self([[-1, 0], [0, 1]]);
    const MIRROR_Y: Self = Self([[1, 0], [0, -1]]);

    fn apply(self, v: Vec2) -> Vec2 {
        let [[a, b], [c, d]] = self.0;
        Vec2(a * v.0 + b * v.1, c * v.0 + d * v.1)
    }

    /// `self` after `other`.
    fn mul(self, other: Self) -> Self {
        let [[a, b], [c, d]] = self.0;
        let [[e, f], [g, h]] = other.0;
        Self([
            [a * e + b * g, a * f + b * h],
            [c * e + d * g, c * f + d * h],
        ])
    }

    /// The inverse; the entries are 0 and ±1 with determinant ±1.
    fn inverse(self) -> Self {
        let [[a, b], [c, d]] = self.0;
        let det = a * d - b * c;
        Self([[d * det, -b * det], [-c * det, a * det]])
    }

    /// Rotation clockwise by `q`.
    fn turn(q: Quadrant) -> Self {
        match q {
            Quadrant::R0 => Self::IDENTITY,
            Quadrant::R90 => Self([[0, 1], [-1, 0]]),
            Quadrant::R180 => Self([[-1, 0], [0, -1]]),
            Quadrant::R270 => Self([[0, -1], [1, 0]]),
        }
    }
}

/// The quarter turn that points the head (up vector) in direction `v`.
fn head_of(v: Vec2) -> Quadrant {
    match v {
        Vec2(1, 0) => Quadrant::R90,
        Vec2(0, -1) => Quadrant::R180,
        Vec2(-1, 0) => Quadrant::R270,
        _ => Quadrant::R0,
    }
}

fn edge_of(v: Vec2) -> Edge {
    match v {
        Vec2(1, 0) => Edge::Right,
        Vec2(0, -1) => Edge::Bottom,
        Vec2(-1, 0) => Edge::Left,
        _ => Edge::Top,
    }
}

/// State of one cell while folding.
#[derive(Clone, Copy, Debug)]
struct Cell {
    /// Position in the folded packet.
    x: i32,
    y: i32,
    /// Layer; higher is nearer the viewer.
    z: i64,
    /// Sheet vectors → packet vectors.
    lin: Mat,
    /// The front of the sheet faces away from the viewer.
    flipped: bool,
    /// The cell moved in the spine fold.
    spine_moved: bool,
}

/// Simulates `scheme` for a signature read with its spine at `spine`, with panels of equal
/// size: folds given as absolute distances fail.
///
/// # Errors
/// See [`FoldError`].
pub fn simulate(scheme: &FoldScheme, spine: SpineSide) -> Result<FoldLayout, FoldError> {
    simulate_sized(scheme, spine, &Panels::unit(scheme.grid))
}

/// Simulates `scheme` with panels of the given sizes. A fold lies on the panel boundary
/// nearest its position: within 1 pt for absolute distances, within 2 % of the current extent
/// for fractions.
///
/// # Errors
/// See [`FoldError`].
pub fn simulate_sized(
    scheme: &FoldScheme,
    spine: SpineSide,
    panels: &Panels,
) -> Result<FoldLayout, FoldError> {
    let mut layouts = simulate_stack(scheme, spine, panels, 1)?;
    Ok(layouts.swap_remove(0))
}

/// Simulates a section of `sheets` sheets laid on each other and folded together (plan 5.4,
/// Lagen). Sheet 0 lies on top with its front facing up. Returns one layout per sheet; leaves
/// and page numbers count through the whole section.
///
/// # Errors
/// See [`FoldError`].
pub fn simulate_stack(
    scheme: &FoldScheme,
    spine: SpineSide,
    panels: &Panels,
    sheets: u32,
) -> Result<Vec<FoldLayout>, FoldError> {
    let Grid { cols, rows } = scheme.grid;
    let count = cols * rows;
    if count == 0 {
        return Err(FoldError::Empty);
    }
    if scheme.pages != 2 * count {
        return Err(FoldError::Pages {
            named: scheme.pages,
            cells: count,
        });
    }
    let spine_index = match scheme.spine_fold_index {
        Some(i) => i as usize,
        None => scheme.folds.len().saturating_sub(1),
    };
    if !scheme.folds.is_empty() && spine_index >= scheme.folds.len() {
        return Err(FoldError::Spine {
            index: spine_index as u32,
        });
    }
    let sheets = sheets.max(1);
    let per_sheet = count as usize;

    let to_i32 = |n: u32| i32::try_from(n).unwrap_or(i32::MAX);
    // Cell `s * count + row * cols + col`; every sheet of the stack folds alike, so positions
    // and creases are read from sheet 0.
    let mut cells: Vec<Cell> = (0..sheets)
        .flat_map(|s| (0..rows).flat_map(move |r| (0..cols).map(move |c| (s, c, r))))
        .map(|(s, c, r)| Cell {
            x: to_i32(c),
            y: to_i32(r),
            z: -i64::from(s),
            lin: Mat::IDENTITY,
            flipped: false,
            spine_moved: false,
        })
        .collect();
    let (mut w, mut h) = (to_i32(cols), to_i32(rows));
    // Outward normal of the spine crease, in the sheet space of `spine_cell`.
    let mut crease: Option<(usize, Vec2)> = None;
    let mut creases: Vec<Crease> = Vec::new();

    for (index, fold) in scheme.folds.iter().enumerate() {
        let extent = match fold.axis {
            FoldAxis::V => w,
            FoldAxis::H => h,
        };
        let p = boundary(fold, &cells[..per_sheet], extent, panels, cols)
            .ok_or(FoldError::Position { index })?;
        let coord = |c: &Cell| match fold.axis {
            FoldAxis::V => c.x,
            FoldAxis::H => c.y,
        };
        let moves = |c: &Cell| match fold.which {
            FoldPart::First => coord(c) < p,
            FoldPart::Second => coord(c) >= p,
        };
        let (top_still, bottom_still) = cells
            .iter()
            .filter(|c| !moves(c))
            .fold((i64::MIN, i64::MAX), |(t, b), c| (t.max(c.z), b.min(c.z)));
        let (top_moving, bottom_moving) = cells
            .iter()
            .filter(|c| moves(c))
            .fold((i64::MIN, i64::MAX), |(t, b), c| (t.max(c.z), b.min(c.z)));
        if top_moving == i64::MIN || top_still == i64::MIN {
            return Err(FoldError::Position { index });
        }
        // Normal of the crease seen from the moving part, in packet space.
        let normal = match (fold.axis, fold.which) {
            (FoldAxis::V, FoldPart::First) => Vec2(1, 0),
            (FoldAxis::V, FoldPart::Second) => Vec2(-1, 0),
            (FoldAxis::H, FoldPart::First) => Vec2(0, 1),
            (FoldAxis::H, FoldPart::Second) => Vec2(0, -1),
        };
        let mirror = match fold.axis {
            FoldAxis::V => Mat::MIRROR_X,
            FoldAxis::H => Mat::MIRROR_Y,
        };
        // The paper creases where it is continuous across the fold line: a moving cell whose
        // neighbour on the sheet lies right across the line and stays.
        for (i, cell) in cells[..per_sheet].iter().enumerate() {
            if !moves(cell) {
                continue;
            }
            let n = cell.lin.inverse().apply(normal);
            let (c, r) = (i as u32 % cols, i as u32 / cols);
            let col = i64::from(c) + i64::from(n.0);
            let row = i64::from(r) + i64::from(n.1);
            let inside = (0..i64::from(cols)).contains(&col) && (0..i64::from(rows)).contains(&row);
            let Some(j) = usize::try_from(row * i64::from(cols) + col)
                .ok()
                .filter(|_| inside)
            else {
                continue;
            };
            let other = &cells[j];
            if other.x != cell.x + normal.0 || other.y != cell.y + normal.1 || moves(other) {
                continue;
            }
            // Over brings the faces that look up together: a valley on the front unless the
            // back looks up.
            let direction = match (fold.direction, cell.flipped) {
                (d, false) => d,
                (FoldDirection::Over, true) => FoldDirection::Under,
                (FoldDirection::Under, true) => FoldDirection::Over,
            };
            let (line, along) = match fold.axis {
                FoldAxis::V => (c.max(u32::try_from(col).unwrap_or(0)), r),
                FoldAxis::H => (r.max(u32::try_from(row).unwrap_or(0)), c),
            };
            creases.push(Crease {
                fold: index as u32,
                axis: fold.axis,
                line,
                along,
                direction,
            });
            if index == spine_index && crease.is_none() {
                crease = Some((i, n));
            }
        }
        for cell in &mut cells {
            if index == spine_index {
                cell.spine_moved = moves(cell);
            }
            if !moves(cell) {
                continue;
            }
            match fold.axis {
                FoldAxis::V => cell.x = 2 * p - 1 - cell.x,
                FoldAxis::H => cell.y = 2 * p - 1 - cell.y,
            }
            cell.lin = mirror.mul(cell.lin);
            cell.flipped = !cell.flipped;
            cell.z = match fold.direction {
                FoldDirection::Over => top_still + 1 + (top_moving - cell.z),
                FoldDirection::Under => bottom_still - 1 - (cell.z - bottom_moving),
            };
        }
        // Back into the first quadrant.
        let (min_x, min_y) = cells
            .iter()
            .fold((i32::MAX, i32::MAX), |(x, y), c| (x.min(c.x), y.min(c.y)));
        for cell in &mut cells {
            cell.x -= min_x;
            cell.y -= min_y;
        }
        w = cells.iter().map(|c| c.x).max().unwrap_or(0) + 1;
        h = cells.iter().map(|c| c.y).max().unwrap_or(0) + 1;
    }
    if w != 1 || h != 1 {
        let mut stacks: Vec<(i32, i32)> = cells.iter().map(|c| (c.x, c.y)).collect();
        stacks.sort_unstable();
        stacks.dedup();
        return Err(FoldError::NotOneStack {
            stacks: stacks.len(),
        });
    }

    // Spine of the stack, then the reading view that puts it where it belongs.
    let stack_spine = match crease {
        Some((i, n)) => cells[i].lin.apply(n),
        // A single leaf: its left edge.
        None => Vec2(-1, 0),
    };
    let view = Quadrant::ALL
        .into_iter()
        .map(Mat::turn)
        .find(|m| m.apply(stack_spine) == spine.normal())
        .unwrap_or(Mat::IDENTITY);
    let up = Vec2(0, 1);
    // The lower face is read after turning the leaf over the spine.
    let up_lower = match spine {
        SpineSide::Left | SpineSide::Right => up,
        SpineSide::Top => Vec2(0, -1),
    };
    let spine_view = spine.normal();

    let mut order: Vec<usize> = (0..cells.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(cells[i].z));
    let first_side = cells[order[0]].spine_moved;
    let blank = FoldCell {
        folio: 0,
        head: Quadrant::R0,
        spine: Edge::Left,
        leaf: 0,
        first_half: true,
    };
    let mut layouts: Vec<FoldLayout> = (0..sheets)
        .map(|_| FoldLayout {
            grid: scheme.grid,
            front: vec![blank; per_sheet],
            back: vec![blank; per_sheet],
            creases: creases.clone(),
        })
        .collect();
    for (leaf, &i) in order.iter().enumerate() {
        let cell = &cells[i];
        let leaf = leaf as u32;
        // View vector → front-view sheet vector.
        let to_sheet = cell.lin.inverse().mul(view.inverse());
        let layout = &mut layouts[i / per_sheet];
        let local = (i % per_sheet) as u32;
        let col = local % cols;
        let row = local / cols;
        let first_half = cell.spine_moved == first_side;
        let faces = [
            (2 * leaf + 1, up, !cell.flipped),
            (2 * leaf + 2, up_lower, cell.flipped),
        ];
        for (folio, head, on_front) in faces {
            let head = to_sheet.apply(head);
            let spine = to_sheet.apply(spine_view);
            if on_front {
                layout.front[(row * cols + col) as usize] = FoldCell {
                    folio,
                    head: head_of(head),
                    spine: edge_of(spine),
                    leaf,
                    first_half,
                };
            } else {
                // Turned over the vertical axis: columns and x run the other way.
                let mirrored = |v: Vec2| Vec2(-v.0, v.1);
                layout.back[(row * cols + (cols - 1 - col)) as usize] = FoldCell {
                    folio,
                    head: head_of(mirrored(head)),
                    spine: edge_of(mirrored(spine)),
                    leaf,
                    first_half,
                };
            }
        }
    }
    Ok(layouts)
}

/// The cell boundary (1 to `extent` − 1) a fold lies on. Each position of the current extent
/// is as wide as the widest panel stacked there.
fn boundary(fold: &Fold, cells: &[Cell], extent: i32, panels: &Panels, cols: u32) -> Option<i32> {
    let n = usize::try_from(extent).ok()?;
    let mut widths = vec![0.0_f64; n];
    for (i, c) in cells.iter().enumerate() {
        let (at, size) = match fold.axis {
            FoldAxis::V => (c.x, panels.cols.get(i % cols as usize)),
            FoldAxis::H => (c.y, panels.rows.get(i / cols as usize)),
        };
        let slot = widths.get_mut(usize::try_from(at).ok()?)?;
        *slot = slot.max(size.copied().unwrap_or(1.0));
    }
    let total: f64 = widths.iter().sum();
    let (target, tolerance) = match fold.at {
        FoldPosition::Fraction { value } => (value * total, FRACTION_TOLERANCE * total),
        FoldPosition::Absolute { offset } => (offset.to_pt(), ABSOLUTE_TOLERANCE),
    };
    let mut best: Option<(i32, f64)> = None;
    let mut acc = 0.0;
    for (k, w) in (1..extent).zip(&widths) {
        acc += w;
        let d = (acc - target).abs();
        if d <= tolerance && best.is_none_or(|(_, b)| d < b) {
            best = Some((k, d));
        }
    }
    best.map(|(k, _)| k)
}

#[cfg(test)]
mod tests {
    use spork_model::AssetId;
    use spork_model::marks::Fold;

    use super::*;

    fn fold(axis: FoldAxis, which: FoldPart, direction: FoldDirection) -> Fold {
        Fold {
            axis,
            at: FoldPosition::Fraction { value: 0.5 },
            direction,
            which,
        }
    }

    fn scheme(cols: u32, rows: u32, folds: Vec<Fold>) -> FoldScheme {
        FoldScheme {
            id: AssetId::new("fold.test").expect("id"),
            name: "test".into(),
            pages: 2 * cols * rows,
            grid: Grid { cols, rows },
            folds,
            panels: vec![],
            spine_fold_index: None,
            jdf_name: None,
        }
    }

    fn folios(cells: &[FoldCell]) -> Vec<u32> {
        cells.iter().map(|c| c.folio).collect()
    }

    #[test]
    fn a_single_fold_gives_a_four_page_folder() {
        use FoldAxis::V;
        use FoldDirection::Under;
        use FoldPart::First;
        let layout = simulate(&scheme(2, 1, vec![fold(V, First, Under)]), SpineSide::Left)
            .expect("simulate");
        // Front: back cover left, front cover right; back: the two inner pages.
        assert_eq!(folios(&layout.front), [4, 1]);
        assert_eq!(folios(&layout.back), [2, 3]);
        assert!(
            layout
                .front
                .iter()
                .chain(&layout.back)
                .all(|c| c.head == Quadrant::R0)
        );
        // The spine is the middle of the sheet.
        assert_eq!(layout.front[0].spine, Edge::Right);
        assert_eq!(layout.front[1].spine, Edge::Left);
        assert_eq!(layout.back[0].spine, Edge::Right);
    }

    #[test]
    fn two_sheets_folded_together_nest() {
        use FoldAxis::V;
        use FoldDirection::Under;
        use FoldPart::First;
        let scheme = scheme(2, 1, vec![fold(V, First, Under)]);
        let stack = simulate_stack(&scheme, SpineSide::Left, &Panels::unit(scheme.grid), 2)
            .expect("simulate");
        // The top sheet wraps the other one, as in an eight-page saddle-stitched signature.
        assert_eq!(folios(&stack[0].front), [8, 1]);
        assert_eq!(folios(&stack[0].back), [2, 7]);
        assert_eq!(folios(&stack[1].front), [6, 3]);
        assert_eq!(folios(&stack[1].back), [4, 5]);
        // Page 1 lies on the right half: the front half of the signature.
        assert!(stack[0].front[1].first_half && !stack[0].front[0].first_half);
        assert!(stack[1].back[0].first_half);
        // One crease, a mountain on the front: the outside of the folder.
        assert_eq!(
            stack[0].creases,
            [Crease {
                fold: 0,
                axis: V,
                line: 1,
                along: 0,
                direction: Under,
            }]
        );
    }

    #[test]
    fn right_to_left_reading_mirrors_the_folder() {
        use FoldAxis::V;
        use FoldDirection::Under;
        use FoldPart::Second;
        let layout = simulate(
            &scheme(2, 1, vec![fold(V, Second, Under)]),
            SpineSide::Right,
        )
        .expect("simulate");
        assert_eq!(folios(&layout.front), [1, 4]);
        assert_eq!(layout.front[0].spine, Edge::Right);
    }

    #[test]
    fn cross_fold_eight_pages() {
        use FoldAxis::{H, V};
        use FoldDirection::Under;
        use FoldPart::{First, Second};
        // Fold the top half behind, then the left half behind.
        let layout = simulate(
            &scheme(2, 2, vec![fold(H, Second, Under), fold(V, First, Under)]),
            SpineSide::Left,
        )
        .expect("simulate");
        let mut all: Vec<u32> = folios(&layout.front);
        all.extend(folios(&layout.back));
        all.sort_unstable();
        assert_eq!(all, (1..=8).collect::<Vec<_>>());
        // The cover is on the front, upright, at the bottom right.
        assert_eq!(layout.front_at(1, 0).folio, 1);
        assert_eq!(layout.front_at(1, 0).head, Quadrant::R0);
        // The upper row is upside down: it was folded over the head.
        assert!((0..2).all(|c| layout.front_at(c, 1).head == Quadrant::R180));
        // Pages across the spine add up to pages + 1 (saddle stitch pairs).
        assert_eq!(layout.front_at(0, 0).folio + layout.front_at(1, 0).folio, 9);
    }

    #[test]
    fn head_binding_puts_the_spine_on_top() {
        use FoldAxis::H;
        use FoldDirection::Under;
        use FoldPart::Second;
        let layout = simulate(&scheme(1, 2, vec![fold(H, Second, Under)]), SpineSide::Top)
            .expect("simulate");
        // The front cover is the lower cell; its spine edge is its top.
        let cover = layout.front_at(0, 0);
        assert_eq!(
            (cover.folio, cover.head, cover.spine),
            (1, Quadrant::R0, Edge::Top)
        );
        // The page behind it hangs upside down until the leaf is turned up.
        let behind = layout.back_at(0, 0);
        assert_eq!((behind.folio, behind.head), (2, Quadrant::R180));
    }

    #[test]
    fn absolute_folds_land_on_panel_boundaries() {
        use spork_geom::Length;
        use spork_model::marks::PanelWidthRule;
        let at = |mm: f64| FoldPosition::Absolute {
            offset: Length::mm(mm),
        };
        // Letter fold: the inner right panel is 2 mm shorter and folds in first.
        let mut s = scheme(
            3,
            1,
            vec![
                Fold {
                    axis: FoldAxis::V,
                    at: at(198.0),
                    direction: FoldDirection::Over,
                    which: FoldPart::Second,
                },
                Fold {
                    axis: FoldAxis::V,
                    at: at(99.0),
                    direction: FoldDirection::Over,
                    which: FoldPart::First,
                },
            ],
        );
        s.panels = vec![PanelWidthRule {
            panel: 2,
            width: PanelWidth::Shorter {
                by: Length::mm(2.0),
            },
        }];
        let mm = 72.0 / 25.4;
        let panels = Panels::of(&s, Size::new(99.0 * mm, 210.0 * mm));
        assert!((panels.cols[2] - 97.0 * mm).abs() < 1e-9);
        let layout = simulate_sized(&s, SpineSide::Left, &panels).unwrap();
        let mut folios: Vec<u32> = layout
            .front
            .iter()
            .chain(&layout.back)
            .map(|c| c.folio)
            .collect();
        folios.sort_unstable();
        assert_eq!(folios, [1, 2, 3, 4, 5, 6]);
        assert_eq!(
            simulate(&s, SpineSide::Left),
            Err(FoldError::Position { index: 0 })
        );
    }

    #[test]
    fn errors() {
        use FoldAxis::V;
        use FoldDirection::Under;
        use FoldPart::First;
        let mut s = scheme(2, 1, vec![fold(V, First, Under)]);
        s.pages = 8;
        assert!(matches!(
            simulate(&s, SpineSide::Left),
            Err(FoldError::Pages { .. })
        ));
        let s = scheme(3, 1, vec![fold(V, First, Under)]);
        assert_eq!(
            simulate(&s, SpineSide::Left),
            Err(FoldError::Position { index: 0 })
        );
        let s = scheme(4, 1, vec![fold(V, First, Under)]);
        assert_eq!(
            simulate(&s, SpineSide::Left),
            Err(FoldError::NotOneStack { stacks: 2 })
        );
    }
}
