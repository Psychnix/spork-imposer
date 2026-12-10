// SPDX-License-Identifier: GPL-3.0-or-later

//! Screen space and the viewport: zoom, pan, fit (spec `canvas` 2 and 3).

use spork_geom::{Point, Rect};

/// A point on the screen in logical pixels, origin at the top left of the canvas, y down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScreenPoint {
    /// Right.
    pub x: f64,
    /// Down.
    pub y: f64,
}

impl ScreenPoint {
    /// A point.
    #[must_use]
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// Distance to another point in pixels.
    #[must_use]
    pub fn distance(self, other: Self) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

/// Size of the canvas in logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScreenSize {
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
}

impl ScreenSize {
    /// A size.
    #[must_use]
    pub const fn new(w: f64, h: f64) -> Self {
        Self { w, h }
    }

    /// The middle.
    #[must_use]
    pub fn center(self) -> ScreenPoint {
        ScreenPoint::new(self.w / 2.0, self.h / 2.0)
    }
}

/// Logical pixels per inch at 100 % (spec 3).
pub const LOGICAL_DPI: f64 = 96.0;

/// Smallest zoom in percent of the natural size.
pub const MIN_PERCENT: f64 = 2.0;

/// Largest zoom in percent of the natural size.
pub const MAX_PERCENT: f64 = 6400.0;

/// Zoom steps in percent for zooming in and out by key or with the zoom tool.
pub const ZOOM_STEPS: [f64; 23] = [
    2.0,
    3.0,
    5.0,
    8.0,
    12.5,
    100.0 / 6.0,
    25.0,
    100.0 / 3.0,
    50.0,
    200.0 / 3.0,
    100.0,
    150.0,
    200.0,
    300.0,
    400.0,
    600.0,
    800.0,
    1200.0,
    1600.0,
    2400.0,
    3200.0,
    4800.0,
    6400.0,
];

/// Factor of one notch of the mouse wheel.
pub const WHEEL_FACTOR: f64 = 1.2;

/// Pixels of the world that stay visible when panning (spec 3).
pub const KEEP_VISIBLE: f64 = 64.0;

/// How the world maps onto the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    /// Screen pixels per point.
    pub zoom: f64,
    /// Screen position of the world origin.
    pub pan: ScreenPoint,
    /// Size of the canvas.
    pub size: ScreenSize,
    /// Logical pixels per inch at 100 %.
    pub logical_dpi: f64,
}

impl Viewport {
    /// A viewport at 100 % with the world origin at the bottom left of the canvas.
    #[must_use]
    pub fn new(size: ScreenSize) -> Self {
        Self {
            zoom: LOGICAL_DPI / 72.0,
            pan: ScreenPoint::new(0.0, size.h),
            size,
            logical_dpi: LOGICAL_DPI,
        }
    }

    /// The zoom that shows the natural size.
    #[must_use]
    pub fn natural_zoom(&self) -> f64 {
        self.logical_dpi / 72.0
    }

    /// The zoom in percent of the natural size.
    #[must_use]
    pub fn percent(&self) -> f64 {
        self.zoom / self.natural_zoom() * 100.0
    }

    /// A point of the world on the screen.
    #[must_use]
    pub fn to_screen(&self, p: Point) -> ScreenPoint {
        ScreenPoint::new(self.pan.x + p.x * self.zoom, self.pan.y - p.y * self.zoom)
    }

    /// The point of the world under a point of the screen.
    #[must_use]
    pub fn to_world(&self, s: ScreenPoint) -> Point {
        Point::new(
            (s.x - self.pan.x) / self.zoom,
            (self.pan.y - s.y) / self.zoom,
        )
    }

    /// A rectangle of the world on the screen, as left, top, right, bottom.
    #[must_use]
    pub fn rect_to_screen(&self, r: Rect) -> (ScreenPoint, ScreenPoint) {
        (
            self.to_screen(Point::new(r.x0, r.y1)),
            self.to_screen(Point::new(r.x1, r.y0)),
        )
    }

    /// The rectangle of the world between two screen points.
    #[must_use]
    pub fn rect_to_world(&self, a: ScreenPoint, b: ScreenPoint) -> Rect {
        let (p, q) = (self.to_world(a), self.to_world(b));
        Rect::new(p.x.min(q.x), p.y.min(q.y), p.x.max(q.x), p.y.max(q.y))
    }

    /// The part of the world the canvas shows.
    #[must_use]
    pub fn visible(&self) -> Rect {
        self.rect_to_world(
            ScreenPoint::new(0.0, 0.0),
            ScreenPoint::new(self.size.w, self.size.h),
        )
    }

    /// A length in screen pixels as points.
    #[must_use]
    pub fn px(&self, pixels: f64) -> f64 {
        pixels / self.zoom
    }

    fn clamp_zoom(&self, zoom: f64) -> f64 {
        let n = self.natural_zoom();
        zoom.clamp(n * MIN_PERCENT / 100.0, n * MAX_PERCENT / 100.0)
    }

    /// Sets the zoom; the world point under `anchor` stays there.
    pub fn zoom_at(&mut self, zoom: f64, anchor: ScreenPoint) {
        let fixed = self.to_world(anchor);
        self.zoom = self.clamp_zoom(zoom);
        self.pan = ScreenPoint::new(
            anchor.x - fixed.x * self.zoom,
            anchor.y + fixed.y * self.zoom,
        );
    }

    /// Zooms by a factor about `anchor` (pinch).
    pub fn zoom_by(&mut self, factor: f64, anchor: ScreenPoint) {
        if factor.is_finite() && factor > 0.0 {
            self.zoom_at(self.zoom * factor, anchor);
        }
    }

    /// Zooms by notches of the mouse wheel about the pointer; positive zooms in.
    pub fn wheel(&mut self, notches: f64, anchor: ScreenPoint) {
        self.zoom_by(WHEEL_FACTOR.powf(notches), anchor);
    }

    /// Zooms with a pixel scroll and `Ctrl` held: scrolling up zooms in.
    pub fn scroll_zoom(&mut self, dy: f64, anchor: ScreenPoint) {
        self.zoom_by(2f64.powf(-dy / 200.0), anchor);
    }

    /// Moves the view by screen pixels.
    pub fn pan_by(&mut self, dx: f64, dy: f64) {
        self.pan = ScreenPoint::new(self.pan.x + dx, self.pan.y + dy);
    }

    /// The next zoom step above the current zoom, in percent.
    #[must_use]
    pub fn step_in_percent(&self) -> f64 {
        let now = self.percent();
        ZOOM_STEPS
            .iter()
            .copied()
            .find(|s| *s > now * 1.001)
            .unwrap_or(MAX_PERCENT)
    }

    /// The next zoom step below the current zoom, in percent.
    #[must_use]
    pub fn step_out_percent(&self) -> f64 {
        let now = self.percent();
        ZOOM_STEPS
            .iter()
            .rev()
            .copied()
            .find(|s| *s < now / 1.001)
            .unwrap_or(MIN_PERCENT)
    }

    /// Zooms in by one step about `anchor`.
    pub fn step_in(&mut self, anchor: ScreenPoint) {
        let zoom = self.natural_zoom() * self.step_in_percent() / 100.0;
        self.zoom_at(zoom, anchor);
    }

    /// Zooms out by one step about `anchor`.
    pub fn step_out(&mut self, anchor: ScreenPoint) {
        let zoom = self.natural_zoom() * self.step_out_percent() / 100.0;
        self.zoom_at(zoom, anchor);
    }

    /// Natural size; the middle of the canvas stays.
    pub fn actual_size(&mut self) {
        let zoom = self.natural_zoom();
        self.zoom_at(zoom, self.size.center());
    }

    /// Shows `rect` as large as fits with `margin` pixels around it, centred.
    pub fn fit(&mut self, rect: Rect, margin: f64) {
        let w = (self.size.w - 2.0 * margin).max(1.0);
        let h = (self.size.h - 2.0 * margin).max(1.0);
        let zoom = if rect.width() > 0.0 && rect.height() > 0.0 {
            (w / rect.width()).min(h / rect.height())
        } else if rect.width() > 0.0 {
            w / rect.width()
        } else if rect.height() > 0.0 {
            h / rect.height()
        } else {
            self.zoom
        };
        self.zoom = self.clamp_zoom(zoom);
        let c = rect.center();
        self.pan = ScreenPoint::new(
            self.size.w / 2.0 - c.x * self.zoom,
            self.size.h / 2.0 + c.y * self.zoom,
        );
    }

    /// The zoom `fit` would choose for `rect`.
    #[must_use]
    pub fn fit_zoom(&self, rect: Rect, margin: f64) -> f64 {
        let mut probe = *self;
        probe.fit(rect, margin);
        probe.zoom
    }

    /// Moves the view back so that at least [`KEEP_VISIBLE`] pixels of `content` stay on the
    /// canvas (all of it when it is smaller).
    pub fn clamp_pan(&mut self, content: Rect) {
        let (a, b) = self.rect_to_screen(content);
        let keep_x = KEEP_VISIBLE.min(b.x - a.x);
        let keep_y = KEEP_VISIBLE.min(b.y - a.y);
        let dx = if b.x < keep_x {
            keep_x - b.x
        } else if a.x > self.size.w - keep_x {
            self.size.w - keep_x - a.x
        } else {
            0.0
        };
        let dy = if b.y < keep_y {
            keep_y - b.y
        } else if a.y > self.size.h - keep_y {
            self.size.h - keep_y - a.y
        } else {
            0.0
        };
        self.pan_by(dx, dy);
    }
}
