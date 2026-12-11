// SPDX-License-Identifier: GPL-3.0-or-later

//! What is dragged onto the canvas from a panel (spec `ui/canvas` 11).

use spork_model::AssetRef;
use spork_model::common::PageId;

/// The payload of a drag that starts in a panel and ends on the canvas.
///
/// Files from the system are not a payload of this kind: the window system delivers them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DragPayload {
    /// Pages of the pages panel in selection order; when the dragged page is not selected, only
    /// that one.
    Pages(Vec<PageId>),
    /// An asset of the library.
    Asset(AssetRef),
}

impl DragPayload {
    /// The pages, when this is a drag of pages.
    #[must_use]
    pub fn pages(&self) -> Option<&[PageId]> {
        match self {
            Self::Pages(pages) => Some(pages),
            Self::Asset(_) => None,
        }
    }

    /// The asset, when this is a drag from the library.
    #[must_use]
    pub fn asset(&self) -> Option<&AssetRef> {
        match self {
            Self::Asset(asset) => Some(asset),
            Self::Pages(_) => None,
        }
    }
}
