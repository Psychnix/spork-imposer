// SPDX-License-Identifier: GPL-3.0-or-later

//! Small shared types of the prototype: workspaces, inspector contexts, provenance, selection.

/// The seven workspaces in the tab row (spec section 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Workspace {
    /// Start page with the quick start.
    Start,
    /// Page grid and sources.
    Pages,
    /// The sheet canvas (main picture).
    Impose,
    /// Marks (empty state).
    Marks,
    /// Folds (empty state).
    Folds,
    /// Output.
    Output,
    /// Automation (empty state).
    Automation,
}

impl Workspace {
    /// All workspaces in tab order.
    pub const ALL: [Self; 7] = [
        Self::Start,
        Self::Pages,
        Self::Impose,
        Self::Marks,
        Self::Folds,
        Self::Output,
        Self::Automation,
    ];

    /// Position in [`Self::ALL`].
    #[must_use]
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|w| *w == self).unwrap_or(0)
    }

    /// Whether the workspace only shows an empty state.
    #[must_use]
    pub fn is_empty_state(self) -> bool {
        matches!(self, Self::Marks | Self::Folds | Self::Automation)
    }
}

/// Inspector contexts (spec section 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Ctx {
    /// Whole job.
    Job,
    /// Part.
    Part,
    /// Layout.
    Layout,
    /// Sheet.
    Sheet,
    /// Imposed copy ("Nutzen").
    Cell,
    /// Source page.
    Page,
    /// Mark.
    Mark,
    /// Output.
    Output,
}

impl Ctx {
    /// All contexts in tab order.
    pub const ALL: [Self; 8] = [
        Self::Job,
        Self::Part,
        Self::Layout,
        Self::Sheet,
        Self::Cell,
        Self::Page,
        Self::Mark,
        Self::Output,
    ];
}

/// Where a field value comes from (spec section 5, the five provenance symbols).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Prov {
    /// Plain input without provenance.
    None,
    /// ƒ computed.
    Computed,
    /// ✎ overridden manually.
    Manual,
    /// ⬡ from a template or preset.
    Preset,
    /// ↳ inherited.
    Inherited,
    /// ⚠ produces a check message.
    Warning,
}

/// Severity of a check message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// Warning.
    Warning,
    /// Hint.
    Info,
}

/// What the user has selected: drives the inspector context and the canvas highlight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    /// Active inspector context.
    pub ctx: Ctx,
    /// Sheet 0 or 1.
    pub sheet: usize,
    /// Imposed copy 0..8 (row by row from top left), numbered by its front position.
    pub cell: Option<usize>,
    /// Source page 1..=32.
    pub page: u8,
}

impl Default for Selection {
    fn default() -> Self {
        Self {
            ctx: Ctx::Sheet,
            sheet: 0,
            cell: None,
            page: 17,
        }
    }
}

/// Which side(s) of the sheet the canvas shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideView {
    /// Front only.
    Front,
    /// Back only.
    Back,
    /// Front and back next to each other at the same scale.
    SideBySide,
    /// The back shown faintly through the front.
    SeeThrough,
}

/// One side of a sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Front ("Vorder").
    Front,
    /// Back ("Rück").
    Back,
}

/// Tools of the tool bar (spec section 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// Select (V).
    Select,
    /// Hand (H).
    Hand,
    /// Zoom (Z).
    Zoom,
    /// Assign page (A).
    Assign,
    /// Transform imposed copies (T).
    Transform,
    /// Mark (M).
    Mark,
    /// Guide (G).
    Guide,
    /// Measure (I).
    Measure,
    /// Text (X).
    Text,
}

impl Tool {
    /// All tools in tool bar order.
    pub const ALL: [Self; 9] = [
        Self::Select,
        Self::Hand,
        Self::Zoom,
        Self::Assign,
        Self::Transform,
        Self::Mark,
        Self::Guide,
        Self::Measure,
        Self::Text,
    ];
}

/// Keyboard regions cycled by F6 (spec section 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Region {
    /// Header with menu, tab row and tool options.
    Header,
    /// Tool bar.
    Toolbar,
    /// Left dock.
    LeftDock,
    /// Canvas.
    Canvas,
    /// Right dock.
    RightDock,
    /// Bottom dock.
    BottomDock,
    /// Status bar.
    Status,
}

impl Region {
    /// All regions in F6 order.
    pub const ALL: [Self; 7] = [
        Self::Header,
        Self::Toolbar,
        Self::LeftDock,
        Self::Canvas,
        Self::RightDock,
        Self::BottomDock,
        Self::Status,
    ];
}

/// Identifies a stateful inspector field.
pub type FieldId = (Ctx, &'static str);
