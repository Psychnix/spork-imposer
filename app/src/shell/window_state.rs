// SPDX-License-Identifier: GPL-3.0-or-later

//! Position, size and maximised state of the main window (`docs/specs/ui/shell.md` 2.1),
//! kept in `<config>/window-state.json` and restored at the next start.
//!
//! A window with no saved position opens centred. A saved position that is plainly wrong
//! (not a number, far outside any screen) is dropped; a position that lies on a screen that
//! is gone is left to the window system, which moves such a window back.

use std::io;
use std::path::{Path, PathBuf};

use egui::{ViewportBuilder, ViewportInfo};
use serde::{Deserialize, Serialize};

/// Size of a new window.
pub const DEFAULT_SIZE: [f32; 2] = [1440.0, 900.0];
/// Smallest size of the window.
pub const MIN_SIZE: [f32; 2] = [1024.0, 640.0];
/// No coordinate or edge beyond this is believed.
const LIMIT: f32 = 30_000.0;

/// The file name inside the configuration folder.
pub const FILE: &str = "window-state.json";

/// The saved state of the main window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowState {
    /// Left edge of the window in points; with `y`, `None` means centred.
    pub x: Option<f32>,
    /// Top edge of the window in points.
    pub y: Option<f32>,
    /// Width of the content in points.
    pub width: f32,
    /// Height of the content in points.
    pub height: f32,
    /// Whether the window is maximised (position and size stay those of the normal window).
    pub maximized: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            width: DEFAULT_SIZE[0],
            height: DEFAULT_SIZE[1],
            maximized: false,
        }
    }
}

fn sane(value: f32, min: f32, max: f32) -> Option<f32> {
    (value.is_finite() && (min..=max).contains(&value)).then_some(value)
}

impl WindowState {
    /// The path of the file in `config_dir`.
    #[must_use]
    pub fn path(config_dir: &Path) -> PathBuf {
        config_dir.join(FILE)
    }

    /// The state in `config_dir`; the default when there is none or it cannot be read.
    #[must_use]
    pub fn load(config_dir: &Path) -> Self {
        std::fs::read_to_string(Self::path(config_dir))
            .ok()
            .and_then(|text| serde_json::from_str::<Self>(&text).ok())
            .unwrap_or_default()
            .sanitized()
    }

    /// Writes the state to `config_dir` (through a temporary file, so a crash leaves the old
    /// state).
    ///
    /// # Errors
    /// If the folder or file cannot be written.
    pub fn save(&self, config_dir: &Path) -> io::Result<()> {
        std::fs::create_dir_all(config_dir)?;
        let path = Self::path(config_dir);
        let temporary = path.with_extension("json.tmp");
        let mut text = serde_json::to_string_pretty(self)?;
        text.push('\n');
        std::fs::write(&temporary, text)?;
        std::fs::rename(&temporary, &path)
    }

    /// The state with values that cannot be right replaced: sizes below the minimum rise to
    /// it, sizes that are no numbers become the default, a position that is no position is
    /// dropped.
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        self.width = sane(self.width, 1.0, LIMIT).map_or(DEFAULT_SIZE[0], |w| w.max(MIN_SIZE[0]));
        self.height = sane(self.height, 1.0, LIMIT).map_or(DEFAULT_SIZE[1], |h| h.max(MIN_SIZE[1]));
        match (
            self.x.and_then(|x| sane(x, -LIMIT, LIMIT)),
            self.y.and_then(|y| sane(y, -LIMIT, LIMIT)),
        ) {
            (Some(x), Some(y)) => {
                self.x = Some(x);
                self.y = Some(y);
            }
            _ => {
                self.x = None;
                self.y = None;
            }
        }
        self
    }

    /// Whether the window opens centred (no saved position).
    #[must_use]
    pub fn centred(&self) -> bool {
        self.x.is_none() || self.y.is_none()
    }

    /// Adds size, minimum size, position and maximised state to `builder`.
    #[must_use]
    pub fn apply(&self, builder: ViewportBuilder) -> ViewportBuilder {
        let builder = builder
            .with_inner_size([self.width, self.height])
            .with_min_inner_size(MIN_SIZE)
            .with_maximized(self.maximized);
        match (self.x, self.y) {
            (Some(x), Some(y)) => builder.with_position([x, y]),
            _ => builder,
        }
    }

    /// Takes over what the window reports. A maximised window keeps the geometry of the
    /// normal window. Returns whether the state changed.
    ///
    /// The window reports its rectangles in egui points, which the interface scale
    /// (`zoom`, egui's zoom factor) stretches; the builder that restores them takes points
    /// without it. They are converted here, so a window at 125 % keeps its size and place
    /// from one start to the next.
    pub fn update(&mut self, info: &ViewportInfo, zoom: f32) -> bool {
        let before = self.clone();
        let maximized = info.maximized.unwrap_or(false);
        let fullscreen = info.fullscreen.unwrap_or(false);
        let minimized = info.minimized.unwrap_or(false);
        self.maximized = maximized;
        if !maximized
            && !fullscreen
            && !minimized
            && zoom.is_finite()
            && zoom > 0.0
            && let (Some(inner), Some(outer)) = (info.inner_rect, info.outer_rect)
        {
            let (x, y) = (outer.min.x * zoom, outer.min.y * zoom);
            let (w, h) = (inner.width() * zoom, inner.height() * zoom);
            if sane(x, -LIMIT, LIMIT).is_some()
                && sane(y, -LIMIT, LIMIT).is_some()
                && w >= MIN_SIZE[0]
                && h >= MIN_SIZE[1]
            {
                self.x = Some(x);
                self.y = Some(y);
                self.width = w;
                self.height = h;
            }
        }
        *self != before
    }
}

#[cfg(test)]
mod tests {
    use egui::{Rect, pos2, vec2};

    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("spork-window-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn info(x: f32, y: f32, w: f32, h: f32, maximized: bool) -> ViewportInfo {
        ViewportInfo {
            inner_rect: Some(Rect::from_min_size(pos2(x + 1.0, y + 30.0), vec2(w, h))),
            outer_rect: Some(Rect::from_min_size(pos2(x, y), vec2(w + 2.0, h + 31.0))),
            maximized: Some(maximized),
            ..ViewportInfo::default()
        }
    }

    #[test]
    fn a_new_window_is_centred_with_the_start_size() {
        let s = WindowState::default();
        assert!(s.centred());
        assert_eq!([s.width, s.height], DEFAULT_SIZE);
        assert!(!s.maximized);
    }

    #[test]
    fn the_state_survives_a_round_trip_and_a_missing_file_gives_the_default() {
        let dir = temp_dir("round");
        assert_eq!(WindowState::load(&dir), WindowState::default());
        let s = WindowState {
            x: Some(120.0),
            y: Some(80.0),
            width: 1300.0,
            height: 800.0,
            maximized: true,
        };
        s.save(&dir).expect("save");
        assert_eq!(WindowState::load(&dir), s);
        assert!(!dir.join("window-state.json.tmp").exists());
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[test]
    fn broken_files_and_impossible_values_do_not_break_the_start() {
        let dir = temp_dir("broken");
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(WindowState::path(&dir), "{ not json").expect("write");
        assert_eq!(WindowState::load(&dir), WindowState::default());
        std::fs::write(
            WindowState::path(&dir),
            r#"{"x": 1e9, "y": 5, "width": 10, "height": -3, "maximized": true}"#,
        )
        .expect("write");
        let s = WindowState::load(&dir);
        assert!(s.centred(), "an absurd position is dropped");
        assert_eq!(s.width, MIN_SIZE[0]);
        assert_eq!(s.height, DEFAULT_SIZE[1]);
        assert!(s.maximized);
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[test]
    fn unknown_fields_are_ignored_and_missing_ones_default() {
        let s: WindowState =
            serde_json::from_str(r#"{"maximized": true, "future": 1}"#).expect("parse");
        assert!(s.maximized);
        assert_eq!(s.width, DEFAULT_SIZE[0]);
    }

    #[test]
    fn the_viewport_gets_size_minimum_and_position() {
        let s = WindowState {
            x: Some(10.0),
            y: Some(20.0),
            width: 1200.0,
            height: 700.0,
            maximized: false,
        };
        let v = s.apply(ViewportBuilder::default());
        assert_eq!(v.inner_size, Some(vec2(1200.0, 700.0)));
        assert_eq!(v.min_inner_size, Some(vec2(MIN_SIZE[0], MIN_SIZE[1])));
        assert_eq!(v.position, Some(pos2(10.0, 20.0)));
        let centred = WindowState::default().apply(ViewportBuilder::default());
        assert_eq!(centred.position, None);
    }

    #[test]
    fn moving_and_resizing_updates_the_state() {
        let mut s = WindowState::default();
        assert!(s.update(&info(100.0, 60.0, 1200.0, 800.0, false), 1.0));
        assert_eq!((s.x, s.y), (Some(100.0), Some(60.0)));
        assert_eq!((s.width, s.height), (1200.0, 800.0));
        assert!(!s.update(&info(100.0, 60.0, 1200.0, 800.0, false), 1.0));
    }

    #[test]
    fn a_maximised_window_keeps_the_geometry_of_the_normal_window() {
        let mut s = WindowState::default();
        s.update(&info(100.0, 60.0, 1200.0, 800.0, false), 1.0);
        assert!(s.update(&info(0.0, 0.0, 1920.0, 1080.0, true), 1.0));
        assert!(s.maximized);
        assert_eq!((s.x, s.y), (Some(100.0), Some(60.0)));
        assert_eq!((s.width, s.height), (1200.0, 800.0));
    }

    #[test]
    fn the_interface_scale_is_taken_out_of_the_reported_geometry() {
        // A 1440 x 900 window at 125 % reports 1152 x 720 points at (80, 48) -> (100, 60).
        let mut s = WindowState::default();
        s.update(&info(80.0, 48.0, 1152.0, 720.0, false), 1.25);
        assert_eq!((s.width, s.height), (1440.0, 900.0));
        assert_eq!((s.x, s.y), (Some(100.0), Some(60.0)));
        // Restoring and reporting again gives the same state: nothing drifts.
        let again = s.update(&info(80.0, 48.0, 1152.0, 720.0, false), 1.25);
        assert!(!again);
        // At 200 % the same window reports 720 x 450, below the minimum in points, but
        // not in native size.
        let mut big = WindowState::default();
        big.update(&info(40.0, 30.0, 720.0, 450.0, false), 2.0);
        assert_eq!((big.width, big.height), (1440.0, 900.0));
        assert_eq!((big.x, big.y), (Some(80.0), Some(60.0)));
    }

    #[test]
    fn a_zoom_that_is_no_number_changes_nothing() {
        let mut s = WindowState::default();
        assert!(!s.update(&info(10.0, 10.0, 1300.0, 800.0, false), f32::NAN));
        assert!(!s.update(&info(10.0, 10.0, 1300.0, 800.0, false), 0.0));
        assert_eq!(s, WindowState::default());
    }

    #[test]
    fn a_window_below_the_minimum_size_is_not_saved() {
        let mut s = WindowState::default();
        s.update(&info(0.0, 0.0, 300.0, 200.0, false), 1.0);
        assert_eq!((s.width, s.height), (DEFAULT_SIZE[0], DEFAULT_SIZE[1]));
    }
}
