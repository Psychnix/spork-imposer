// SPDX-License-Identifier: GPL-3.0-or-later

//! The canvas of the app (spec `canvas.md`): what a window shows of the sheet and how it is
//! drawn. The core `spork-canvas` knows the geometry, the hit test and the gestures; this folder
//! holds the state a window owns, the scenes built from the session's slices, the drawing and
//! the parts around the surface (header, rulers, navigator).

pub mod colours;
pub mod pages;
pub mod paint;
pub mod scenes;
#[cfg(test)]
pub(crate) mod testing;
pub mod window;

pub use window::{Change, Mode, Overlay, Overlays, Pair, Preset, Snap, WindowView, Zoom};

/// One canvas window of one document: the state of the window and what a command asked of the
/// viewport. The drawing fills it in as the window grows (scenes, viewport).
#[derive(Clone, Debug, Default)]
pub struct Canvas {
    /// What the window shows.
    pub view: WindowView,
    /// A zoom command waiting for the next frame, which knows the size of the surface and the
    /// selection.
    pub pending_zoom: Option<Zoom>,
}

impl Canvas {
    /// A canvas with the defaults of spec 12: sheet mode, one side, the standard overlays.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Applies what a `view.*` command asked.
    pub fn apply(&mut self, change: Change) {
        match change {
            Change::Zoom(zoom) => self.pending_zoom = Some(zoom),
            other => self.view.apply(other),
        }
    }
}
