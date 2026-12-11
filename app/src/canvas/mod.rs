// SPDX-License-Identifier: GPL-3.0-or-later

//! The canvas of the app (spec `canvas.md`): what a window shows of the sheet and how it is
//! drawn. The core `spork-canvas` knows the geometry, the hit test and the gestures; this folder
//! holds the state a window owns, the scenes built from the session's slices, the drawing and
//! the parts around the surface (header, rulers, navigator).

pub mod bleed;
pub mod clip;
pub mod colours;
pub mod fill;
pub mod header;
pub mod host;
pub mod navigator;
pub mod overview;
pub mod pages;
pub mod paint;
pub mod rulers;
pub mod scenes;
pub mod surface;
#[cfg(test)]
pub(crate) mod testing;
pub mod window;

use spork_canvas::Viewport;
use spork_model::LayoutId;

pub use header::Asks;
pub use host::Host;
pub use surface::{Render, Status};
pub use window::{Change, Mode, Overlay, Overlays, Pair, Preset, Snap, WindowView, Zoom};

use crate::render::service::TileService;
use scenes::Scenes;

/// One canvas window of one document: the state of the window, the scenes built for it, its
/// viewport and its tile service.
#[derive(Debug, Default)]
pub struct Canvas {
    /// What the window shows.
    pub view: WindowView,
    /// A zoom command waiting for the next frame, which knows the size of the surface and the
    /// selection.
    pub pending_zoom: Option<Zoom>,
    /// The scenes of the sheet that is shown.
    pub scenes: Scenes,
    /// How the world lies on the surface; made when the first sheet is drawn.
    pub viewport: Option<Viewport>,
    /// The layout and side arrangement the viewport was last fitted to; another one fits again.
    fitted: Option<(LayoutId, Pair)>,
    /// The overview: its grid, its scenes and the sheets its cells need.
    pub overview: overview::State,
    /// The page images of this window, made with the first sheet.
    tiles: Option<TileService>,
    /// What is typed into the fields of the header line.
    typing: header::Typing,
}

impl Canvas {
    /// A canvas with the defaults of spec 12: sheet mode, one side, the standard overlays.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// How the world lies on the surface in the mode the window is in: the grid of the overview
    /// or the sheet.
    #[must_use]
    pub fn current_viewport(&self) -> Option<&Viewport> {
        if self.view.mode == Mode::Overview {
            self.overview.viewport()
        } else {
            self.viewport.as_ref()
        }
    }

    /// The same, to change it.
    pub fn current_viewport_mut(&mut self) -> Option<&mut Viewport> {
        if self.view.mode == Mode::Overview {
            self.overview.viewport_mut()
        } else {
            self.viewport.as_mut()
        }
    }

    /// Applies what a `view.*` command asked.
    pub fn apply(&mut self, change: Change) {
        match change {
            Change::Zoom(zoom) => self.pending_zoom = Some(zoom),
            other => self.view.apply(other),
        }
    }
}
