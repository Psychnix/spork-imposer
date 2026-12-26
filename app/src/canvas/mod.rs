// SPDX-License-Identifier: GPL-3.0-or-later

//! The canvas of the app (spec `canvas.md`): what a window shows of the sheet and how it is
//! drawn. The core `spork-canvas` knows the geometry, the hit test and the gestures; this folder
//! holds the state a window owns, the scenes built from the session's slices, the drawing and
//! the parts around the surface (header, rulers, navigator).

pub mod access;
pub mod bleed;
pub mod card;
pub mod clip;
pub mod colours;
pub mod context_menu;
pub mod dimensions;
pub mod drops;
pub mod fill;
pub mod flags;
pub mod gestures;
pub mod header;
pub mod host;
pub mod interaction;
pub mod navigator;
pub mod options;
pub mod overview;
pub mod pages;
pub mod paint;
pub mod preview;
pub mod reader;
pub mod rulers;
pub mod saved;
pub mod scenes;
pub mod surface;
#[cfg(test)]
pub(crate) mod testing;
pub mod window;

use spork_canvas::Viewport;
use spork_model::LayoutId;
use spork_session::Slice;

pub use header::Asks;
pub use host::Host;
pub use surface::{Render, Status};
pub use window::{
    Align, Change, Edit, GuideOp, ItemOp, Mode, Overlay, Overlays, Pair, Preset, Snap, Tools,
    WindowView, Zoom,
};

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
    /// Where the sheet lay when the window was closed the last time (`saved`): the first sheet
    /// of that layout is put there instead of being fitted.
    restore: Option<saved::Place>,
    /// The overview: its grid, its scenes and the sheets its cells need.
    pub overview: overview::State,
    /// The reader view: its list of spreads and the sources the pages on the screen need.
    pub reader: reader::State,
    /// The output preview: the PDF of the sheet the session wrote and how its pages lie.
    pub preview: preview::State,
    /// The page images of this window, made with the first sheet.
    tiles: Option<TileService>,
    /// What is typed into the fields of the header line.
    typing: header::Typing,
    /// The gesture that runs on the sheet and what it left to draw.
    pub gestures: gestures::Driver,
    /// The dimensions over the sheet and the editor that is open on one.
    pub dimensions: dimensions::State,
    /// The hover card over a slot or a mark.
    pub card: card::State,
    /// The context menu over the sheet or a ruler.
    pub menu: context_menu::State,
    /// What is dropped on the sheet: pages, files, assets.
    pub drops: drops::State,
    /// The nodes of the accessibility tree and the keys that work on them.
    pub access: access::State,
    /// What the tool options and the guide commands asked for and the next frame does, because
    /// only a frame knows the sheet.
    pub pending: Vec<gestures::Pending>,
    /// Where the surface was drawn in the last frame (the tests and the pop-ups read it).
    pub area: Option<egui::Rect>,
    /// Whether the window drew the surface since its shell last looked: a window whose
    /// workspace or tab shows something else draws no canvas, and nothing then takes in the
    /// answers its gesture waits for.
    pub drawn: bool,
    /// The mode the window had before the panel "Ausgabevorschau" fixed the output preview
    /// (`panels-domain.md` 11.3); it comes back when the canvas is drawn without that panel.
    pub forced_from: Option<Mode>,
    /// The egui pass in which the canvas was last drawn: a second panel that shows it in the
    /// same pass shows the fallback.
    pub drawn_in: Option<u64>,
}

impl Canvas {
    /// The tile service of this window, once it has started.
    pub(crate) fn tiles_mut(&mut self) -> Option<&mut TileService> {
        self.tiles.as_mut()
    }

    /// A canvas with the defaults of spec 12: sheet mode, one side, the standard overlays.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The slices the mode asks for besides those of [`scenes::slices_for`]: the sheets of the
    /// cells of the overview that are on the screen, the sources of the pages of the reader.
    #[must_use]
    pub fn wanted_by_the_mode(&self) -> &[Slice] {
        match self.view.mode {
            Mode::Overview => &self.overview.wanted,
            Mode::Reader => &self.reader.wanted,
            _ => &[],
        }
    }

    /// How the world lies on the surface in the mode the window is in: the grid of the overview,
    /// the list of spreads of the reader, the pages of the output preview or the sheet.
    #[must_use]
    pub fn current_viewport(&self) -> Option<&Viewport> {
        match self.view.mode {
            Mode::Overview => self.overview.viewport(),
            Mode::Reader => self.reader.viewport(),
            Mode::OutputPreview => self.preview.viewport(),
            _ => self.viewport.as_ref(),
        }
    }

    /// The same, to change it.
    pub fn current_viewport_mut(&mut self) -> Option<&mut Viewport> {
        match self.view.mode {
            Mode::Overview => self.overview.viewport_mut(),
            Mode::Reader => self.reader.viewport_mut(),
            Mode::OutputPreview => self.preview.viewport_mut(),
            _ => self.viewport.as_mut(),
        }
    }

    /// Applies what a `view.*` command asked.
    pub fn apply(&mut self, change: Change) {
        match change {
            Change::Zoom(zoom) => self.pending_zoom = Some(zoom),
            Change::Guides(op) => self.pending.push(gestures::Pending::Guides(op)),
            Change::Item(op) => self.pending.push(gestures::Pending::Item(op)),
            other => self.view.apply(other),
        }
    }

    /// Applies what an option of a tool asked.
    pub fn edit(&mut self, edit: Edit) {
        if let Some(position) = self.view.edit(edit) {
            let orientation = self.view.tools.guide;
            self.pending
                .push(gestures::Pending::Guide(orientation, position));
        }
    }
}
