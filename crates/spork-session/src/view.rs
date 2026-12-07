// SPDX-License-Identifier: GPL-3.0-or-later

//! View state shared by all windows of a document: selection, active sheet, tool (plan 4.9).
//! It is not part of the job and not undoable.

use serde::{Deserialize, Serialize};
use spork_geom::Side;
use spork_model::layout::SlotKey;
use spork_model::{Job, LayoutId, MarkId, PageId, PartId, ProductId, SourceId};

/// Something the user can select.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SelectionItem {
    /// A source.
    Source {
        /// Id.
        id: SourceId,
    },
    /// A logical page.
    Page {
        /// Id.
        id: PageId,
    },
    /// A product.
    Product {
        /// Id.
        id: ProductId,
    },
    /// A part.
    Part {
        /// Id.
        id: PartId,
    },
    /// A layout.
    Layout {
        /// Id.
        id: LayoutId,
    },
    /// A slot on a sheet.
    Slot {
        /// Layout.
        layout: LayoutId,
        /// Sheet index.
        sheet: u32,
        /// Slot.
        slot: SlotKey,
    },
    /// A mark of a layout.
    Mark {
        /// Layout.
        layout: LayoutId,
        /// Mark.
        id: MarkId,
    },
}

impl SelectionItem {
    /// Whether the item still exists in the job.
    #[must_use]
    pub fn exists_in(&self, job: &Job) -> bool {
        let layout = |id: LayoutId| job.layouts.iter().find(|l| l.id == id);
        match *self {
            SelectionItem::Source { id } => job.source(id).is_some(),
            SelectionItem::Page { id } => job.page(id).is_some(),
            SelectionItem::Product { id } => job.products.iter().any(|p| p.id == id),
            SelectionItem::Part { id } => job.part(id).is_some(),
            SelectionItem::Layout { id } | SelectionItem::Slot { layout: id, .. } => {
                layout(id).is_some()
            }
            SelectionItem::Mark { layout: l, id } => {
                layout(l).is_some_and(|l| l.marks.iter().any(|m| m.id == id))
            }
        }
    }
}

/// Active tool on the canvas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    /// Select and move.
    #[default]
    Select,
    /// Pan the view.
    Hand,
    /// Zoom.
    Zoom,
    /// Measure distances.
    Measure,
    /// Draw slots by hand.
    Slot,
    /// Place marks.
    Mark,
}

/// The view state of a document.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ViewState {
    /// Selected items, in selection order.
    pub selection: Vec<SelectionItem>,
    /// Layout shown on the canvas.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_layout: Option<LayoutId>,
    /// Sheet shown, by index in the layout.
    pub active_sheet: u32,
    /// Side shown.
    pub active_side: Side,
    /// Active tool.
    pub tool: Tool,
}

impl ViewState {
    /// Drops what no longer exists after a change of the job. Returns whether anything changed.
    pub fn prune(&mut self, job: &Job) -> bool {
        let before = self.clone();
        self.selection.retain(|item| item.exists_in(job));
        if let Some(layout) = self.active_layout
            && !job.layouts.iter().any(|l| l.id == layout)
        {
            self.active_layout = job.layouts.front().map(|l| l.id);
            self.active_sheet = 0;
        }
        if self.active_layout.is_none() {
            self.active_layout = job.layouts.front().map(|l| l.id);
        }
        *self != before
    }
}
