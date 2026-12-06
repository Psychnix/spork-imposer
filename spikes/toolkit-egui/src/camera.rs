// SPDX-License-Identifier: GPL-3.0-or-later

//! Camera of a sheet view: sheet points ↔ screen points, fit, 100 %, zoom at the cursor.
//! Every window has its own camera.

use spike_core::measure::Pose;
use spike_core::sheet::Rect;

/// Free space around the fitted sheet (fraction of the view).
const FIT_MARGIN: f64 = 0.96;
/// 100 %: one point is 96/72 logical pixels.
pub const SCALE_100: f64 = 96.0 / 72.0;

/// What a view shows of the sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    fit: bool,
    scale: f64,
    center: (f64, f64),
}

impl Default for Camera {
    fn default() -> Self {
        Self::new()
    }
}

/// Scale and centre in effect for a view size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Resolved {
    /// Screen points per sheet point.
    pub scale: f64,
    /// Sheet point in the middle of the view.
    pub center: (f64, f64),
}

impl Camera {
    /// A camera in "fit" mode.
    #[must_use]
    pub fn new() -> Self {
        Self {
            fit: true,
            scale: 1.0,
            center: (0.0, 0.0),
        }
    }

    /// Whether the camera follows the view size (fit mode).
    #[must_use]
    pub fn is_fit(&self) -> bool {
        self.fit
    }

    /// Back to "whole sheet visible".
    pub fn set_fit(&mut self) {
        self.fit = true;
    }

    /// Scale that makes the whole sheet visible in `view` (width, height).
    #[must_use]
    pub fn fit_scale(view: (f64, f64), sheet: &Rect) -> f64 {
        ((view.0 / sheet.w).min(view.1 / sheet.h) * FIT_MARGIN).max(1e-4)
    }

    /// Scale and centre for this view size and sheet.
    #[must_use]
    pub fn resolve(&self, view: (f64, f64), sheet: &Rect) -> Resolved {
        if self.fit {
            Resolved {
                scale: Self::fit_scale(view, sheet),
                center: (sheet.w / 2.0, sheet.h / 2.0),
            }
        } else {
            Resolved {
                scale: self.scale,
                center: self.center,
            }
        }
    }

    fn materialize(&mut self, view: (f64, f64), sheet: &Rect) -> Resolved {
        let r = self.resolve(view, sheet);
        self.scale = r.scale;
        self.center = r.center;
        self.fit = false;
        r
    }

    /// 100 %, keeping the centre.
    pub fn set_100(&mut self, view: (f64, f64), sheet: &Rect) {
        self.materialize(view, sheet);
        self.scale = SCALE_100;
    }

    /// Pans by a screen delta.
    pub fn pan(&mut self, delta: (f64, f64), view: (f64, f64), sheet: &Rect) {
        let r = self.materialize(view, sheet);
        self.center = (
            r.center.0 - delta.0 / r.scale,
            r.center.1 - delta.1 / r.scale,
        );
    }

    /// Zooms by `factor` keeping the sheet point under `cursor` (offset from the view centre,
    /// in screen points) where it is.
    pub fn zoom_at(&mut self, factor: f64, cursor: (f64, f64), view: (f64, f64), sheet: &Rect) {
        let r = self.materialize(view, sheet);
        let min = Self::fit_scale(view, sheet) * 0.2;
        let max = 40.0;
        let scale = (r.scale * factor).clamp(min, max);
        let under = (
            r.center.0 + cursor.0 / r.scale,
            r.center.1 + cursor.1 / r.scale,
        );
        self.scale = scale;
        self.center = (under.0 - cursor.0 / scale, under.1 - cursor.1 / scale);
    }

    /// Applies a benchmark pose (zoom relative to fit, centre as sheet fraction).
    pub fn set_pose(&mut self, pose: Pose, view: (f64, f64), sheet: &Rect) {
        self.fit = false;
        self.scale = Self::fit_scale(view, sheet) * pose.zoom;
        self.center = (sheet.w * pose.center.0, sheet.h * pose.center.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet() -> Rect {
        Rect {
            x: 0.0,
            y: 0.0,
            w: 2000.0,
            h: 3000.0,
        }
    }

    #[test]
    fn fit_shows_everything() {
        let c = Camera::new();
        let r = c.resolve((800.0, 600.0), &sheet());
        assert!(r.scale * 3000.0 <= 600.0);
        assert!((r.center.0 - 1000.0).abs() < 1e-9);
    }

    #[test]
    fn zoom_keeps_point_under_cursor() {
        let mut c = Camera::new();
        let view = (800.0, 600.0);
        let cursor = (100.0, -50.0);
        let before = c.resolve(view, &sheet());
        let point = (
            before.center.0 + cursor.0 / before.scale,
            before.center.1 + cursor.1 / before.scale,
        );
        c.zoom_at(2.0, cursor, view, &sheet());
        let after = c.resolve(view, &sheet());
        let point_after = (
            after.center.0 + cursor.0 / after.scale,
            after.center.1 + cursor.1 / after.scale,
        );
        assert!((point.0 - point_after.0).abs() < 1e-6);
        assert!((point.1 - point_after.1).abs() < 1e-6);
        assert!((after.scale / before.scale - 2.0).abs() < 1e-9);
    }

    #[test]
    fn hundred_percent_is_96_dpi() {
        let mut c = Camera::new();
        c.set_100((800.0, 600.0), &sheet());
        assert!((c.resolve((1.0, 1.0), &sheet()).scale - 96.0 / 72.0).abs() < 1e-12);
    }
}
