// SPDX-License-Identifier: GPL-3.0-or-later

//! View state shared by all windows of a document: selection, active sheet, tool (plan 4.9).
//! It is not part of the job and not undoable.

use serde::{Deserialize, Serialize};
use spork_geom::Side;
use spork_model::layout::SlotKey;
use spork_model::{Job, LayoutId, MarkId, PageId, PartId, ProductId, SourceId};

/// Something the user can select.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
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

/// Active tool on the canvas (toolbar, plan 7.2).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    /// Select and move (`V`).
    #[default]
    Select,
    /// Pan the view (`H`, `Space` while held).
    Hand,
    /// Zoom (`Z`).
    Zoom,
    /// Assign pages to slots (`A`).
    Assign,
    /// Move, scale and turn slots in free montage (`T`).
    Transform,
    /// Place marks (`M`).
    Mark,
    /// Draw guides (`G`).
    Guide,
    /// Measure distances (`I`).
    Measure,
    /// Place text marks (`X`).
    Text,
}

/// How a selection changes.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SelectMode {
    /// The items become the selection.
    #[default]
    Replace,
    /// The items are added at the end.
    Add,
    /// The items are taken out.
    Remove,
    /// Selected items are taken out, others added.
    Toggle,
}

/// What "select all" covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SelectScope {
    /// The slots of the side shown of the active sheet.
    SlotsOfSheet,
    /// The marks of the active layout.
    MarksOfLayout,
    /// All pages of the pool.
    Pages,
}

/// Similar items to select (Edit › Select, spec `session-rpc` 7.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Similar {
    /// Slots of the active layout showing a selected slot's page.
    SamePage,
    /// Slots of the side shown whose centre is level with a selected slot's.
    SameRow,
    /// Slots of the side shown whose centre is above or below a selected slot's.
    SameColumn,
    /// Slots of the active sheet named by a finding.
    WithIssues,
    /// Slots of the active layout with an override.
    Overrides,
}

/// One change of the view state (spec `session-rpc` 7.2).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ViewChange {
    /// Changes the selection.
    Select {
        /// Items.
        items: Vec<SelectionItem>,
        /// How.
        #[serde(default)]
        mode: SelectMode,
    },
    /// Selects everything of a scope.
    SelectAll {
        /// Scope.
        scope: SelectScope,
    },
    /// Selects what of a scope is not selected.
    InvertSelection {
        /// Scope.
        scope: SelectScope,
    },
    /// Selects items similar to the selection.
    SelectSimilar {
        /// Which.
        to: Similar,
    },
    /// Shows a sheet.
    Show {
        /// Layout.
        layout: LayoutId,
        /// Sheet index in the layout.
        sheet: u32,
        /// Side.
        side: Side,
    },
    /// Moves by `delta` sheets in output order (Page Up/Down).
    StepSheet {
        /// Steps; negative goes back.
        delta: i32,
    },
    /// Shows the first sheet (Home).
    FirstSheet,
    /// Shows the last sheet (End).
    LastSheet,
    /// Shows the other side (`F`).
    FlipSide,
    /// Changes the tool.
    Tool {
        /// Tool.
        tool: Tool,
    },
}

/// Applies a selection change; items that do not exist in `job` are left out.
pub(crate) fn select(view: &mut ViewState, job: &Job, items: &[SelectionItem], mode: SelectMode) {
    let items: Vec<SelectionItem> = items.iter().filter(|i| i.exists_in(job)).copied().collect();
    let sel = &mut view.selection;
    match mode {
        SelectMode::Replace => {
            sel.clear();
            for item in items {
                if !sel.contains(&item) {
                    sel.push(item);
                }
            }
        }
        SelectMode::Add => {
            for item in items {
                if !sel.contains(&item) {
                    sel.push(item);
                }
            }
        }
        SelectMode::Remove => sel.retain(|s| !items.contains(s)),
        SelectMode::Toggle => {
            for item in items {
                if let Some(at) = sel.iter().position(|s| *s == item) {
                    sel.remove(at);
                } else {
                    sel.push(item);
                }
            }
        }
    }
}

/// The view state of a document.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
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
