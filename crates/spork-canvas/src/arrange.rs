// SPDX-License-Identifier: GPL-3.0-or-later

//! Where the sides of a sheet lie in the world, and the overview grid (spec `canvas` 4).

use std::ops::Range;

use spork_geom::{Point, Rect, Side, Size, Transform};
use spork_model::layout::WorkStyle;

use crate::viewport::{ScreenSize, Viewport};

/// Which sides the sheet view shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SideMode {
    /// The front.
    #[default]
    Front,
    /// The back.
    Back,
    /// Both at the same scale, beside or below each other.
    SideBySide,
    /// The front with the back seen through it.
    SeeThrough,
}

/// One side as the canvas shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panel {
    /// The side.
    pub side: Side,
    /// Sheet space of the side to world space.
    pub transform: Transform,
    /// Drawn faintly and never hit (the back seen through the front).
    pub faded: bool,
}

impl Panel {
    /// A point of the world in sheet space of this side.
    #[must_use]
    pub fn to_sheet(&self, p: Point) -> Point {
        self.transform
            .inverse()
            .map_or(p, |inverse| inverse.apply(p))
    }

    /// A point of sheet space in the world.
    #[must_use]
    pub fn to_world(&self, p: Point) -> Point {
        self.transform.apply(p)
    }
}

/// The sides of one sheet in the world.
#[derive(Clone, Debug, PartialEq)]
pub struct Arrangement {
    /// Panels in drawing order.
    pub panels: Vec<Panel>,
    /// World rectangle of all panels.
    pub bounds: Rect,
}

/// Gap between front and back: 5 % of the paper along the arrangement, at least 36 pt.
#[must_use]
pub fn gap(length: f64) -> f64 {
    (length * 0.05).max(36.0)
}

impl Arrangement {
    /// The panels for `mode`. `area` and `margin` (pixels) decide whether the back goes beside
    /// or below the front: whichever shows both larger when fitted; beside on a tie.
    #[must_use]
    pub fn new(
        paper: Rect,
        work_style: WorkStyle,
        has_back: bool,
        mode: SideMode,
        area: ScreenSize,
        margin: f64,
    ) -> Self {
        let front = Panel {
            side: Side::Front,
            transform: Transform::default(),
            faded: false,
        };
        let panels = match (mode, has_back) {
            (SideMode::Back, true) => vec![Panel {
                side: Side::Back,
                ..front
            }],
            (SideMode::SideBySide, true) => {
                let beside = Rect::new(
                    paper.x0,
                    paper.y0,
                    paper.x1 + gap(paper.width()) + paper.width(),
                    paper.y1,
                );
                let below = Rect::new(
                    paper.x0,
                    paper.y0 - gap(paper.height()) - paper.height(),
                    paper.x1,
                    paper.y1,
                );
                let probe = Viewport::new(area);
                let back = if probe.fit_zoom(below, margin) > probe.fit_zoom(beside, margin) {
                    Transform::translate(0.0, -(gap(paper.height()) + paper.height()))
                } else {
                    Transform::translate(gap(paper.width()) + paper.width(), 0.0)
                };
                vec![
                    front,
                    Panel {
                        side: Side::Back,
                        transform: back,
                        faded: false,
                    },
                ]
            }
            (SideMode::SeeThrough, true) => vec![
                Panel {
                    side: Side::Back,
                    transform: work_style.back_transform(paper),
                    faded: true,
                },
                front,
            ],
            _ => vec![front],
        };
        let bounds = panels
            .iter()
            .map(|p| p.transform.apply_rect(paper))
            .reduce(Rect::union)
            .unwrap_or(paper);
        Self { panels, bounds }
    }

    /// The panel that is hit at a world point: the topmost one that is not faded.
    #[must_use]
    pub fn panel_at(&self, p: Point, paper: Rect) -> Option<&Panel> {
        self.panels
            .iter()
            .rev()
            .filter(|panel| !panel.faded)
            .find(|panel| paper.contains_point(panel.to_sheet(p)))
    }

    /// The panel of a side, if shown and not faded.
    #[must_use]
    pub fn panel(&self, side: Side) -> Option<&Panel> {
        self.panels.iter().find(|p| p.side == side && !p.faded)
    }
}

/// All sheets in a grid of equal cells (spec 4, Übersicht).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Overview {
    /// Cell: the largest paper.
    pub cell: Size,
    /// Gap between cells.
    pub gap: f64,
    /// Columns.
    pub columns: usize,
    /// Sheets.
    pub count: usize,
}

impl Overview {
    /// The grid for `count` sheets whose largest paper is `largest`, as wide as the viewport.
    #[must_use]
    pub fn new(largest: Size, count: usize, viewport: &Viewport) -> Self {
        let gap = 0.1 * largest.w.max(largest.h);
        let pitch = (largest.w + gap) * viewport.zoom;
        let columns = if pitch > 0.0 {
            // Saturating float to integer: a huge canvas gives many columns, never a panic.
            ((viewport.size.w / pitch).floor() as usize).max(1)
        } else {
            1
        };
        Self {
            cell: largest,
            gap,
            columns,
            count,
        }
    }

    /// Rows of the grid.
    #[must_use]
    pub fn rows(&self) -> usize {
        self.count.div_ceil(self.columns)
    }

    /// World rectangle of sheet `index`; row 0 at the top, rows go down.
    #[must_use]
    pub fn cell_rect(&self, index: usize) -> Rect {
        let (row, col) = (index / self.columns, index % self.columns);
        let x = col as f64 * (self.cell.w + self.gap);
        let top = -(row as f64) * (self.cell.h + self.gap);
        Rect::new(x, top - self.cell.h, x + self.cell.w, top)
    }

    /// World rectangle of the whole grid.
    #[must_use]
    pub fn bounds(&self) -> Rect {
        let cols = self.columns.min(self.count.max(1));
        let w = cols as f64 * (self.cell.w + self.gap) - self.gap;
        let h = self.rows().max(1) as f64 * (self.cell.h + self.gap) - self.gap;
        Rect::new(0.0, -h, w, 0.0)
    }

    /// Indices of the sheets whose cell touches the visible part of the world.
    #[must_use]
    pub fn visible(&self, viewport: &Viewport) -> Range<usize> {
        let view = viewport.visible();
        let pitch = self.cell.h + self.gap;
        // Row r spans y from -r·pitch - cell.h to -r·pitch.
        let first = ((-view.y1 - self.cell.h) / pitch).ceil().max(0.0);
        let last = (-view.y0 / pitch).floor();
        if last < first || self.count == 0 {
            return 0..0;
        }
        let first = (first as usize)
            .saturating_mul(self.columns)
            .min(self.count);
        let end = ((last as usize).saturating_add(1))
            .saturating_mul(self.columns)
            .min(self.count);
        first..end.max(first)
    }
}
