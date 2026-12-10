// SPDX-License-Identifier: GPL-3.0-or-later

//! When a command is available (spec `commands.md` 2). A command lists its conditions; all must
//! hold. The conditions are evaluated against [`Facts`], a plain snapshot of what the program
//! knows, so the same code serves menus, the palette and shortcuts, and tests build the facts
//! by hand.

use spork_model::Generator;
use spork_session::{DocId, Slice, SliceData, ViewState};

use crate::session::State;

/// The kind of an object in the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A source.
    Source,
    /// A page.
    Page,
    /// A product.
    Product,
    /// A part.
    Part,
    /// A layout.
    Layout,
    /// A slot on a sheet.
    Slot,
    /// A mark.
    Mark,
}

impl Kind {
    /// All kinds, in the order of the counts in [`Selection`].
    pub const ALL: [Kind; 7] = [
        Kind::Source,
        Kind::Page,
        Kind::Product,
        Kind::Part,
        Kind::Layout,
        Kind::Slot,
        Kind::Mark,
    ];

    const fn index(self) -> usize {
        self as usize
    }

    /// Name in Fluent keys and the spec.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Kind::Source => "source",
            Kind::Page => "page",
            Kind::Product => "product",
            Kind::Part => "part",
            Kind::Layout => "layout",
            Kind::Slot => "slot",
            Kind::Mark => "mark",
        }
    }
}

/// The kind of layout generator.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GenKind {
    /// Folded signatures.
    Signature,
    /// Step and repeat.
    StepRepeat,
    /// Cut and stack.
    CutStack,
    /// Sequential n-up.
    Nup,
    /// Gang run.
    Gang,
    /// Tiling.
    Tiling,
    /// Free montage.
    Manual,
}

impl GenKind {
    /// The kind of a generator of the model.
    #[must_use]
    pub fn of(generator: &Generator) -> Self {
        match generator {
            Generator::Signature { .. } => GenKind::Signature,
            Generator::StepRepeat { .. } => GenKind::StepRepeat,
            Generator::CutStack { .. } => GenKind::CutStack,
            Generator::NUpSequential { .. } => GenKind::Nup,
            Generator::Gang { .. } => GenKind::Gang,
            Generator::Tiling { .. } => GenKind::Tiling,
            Generator::Manual { .. } => GenKind::Manual,
        }
    }

    /// Name in Fluent keys and the spec.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            GenKind::Signature => "signature",
            GenKind::StepRepeat => "step-repeat",
            GenKind::CutStack => "cut-stack",
            GenKind::Nup => "nup",
            GenKind::Gang => "gang",
            GenKind::Tiling => "tiling",
            GenKind::Manual => "manual",
        }
    }
}

/// A list of conditions; all must hold.
pub type Cond = &'static [Condition];

/// One condition of the table in `commands.md` 2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condition {
    /// Always.
    Always,
    /// A document is active.
    Doc,
    /// A document is active and not read-only.
    Writable,
    /// The document has a file.
    Saved,
    /// A step can be undone and no transaction is open.
    CanUndo,
    /// A step can be redone and no transaction is open.
    CanRedo,
    /// No transaction is open (gesture, dragging in a number field).
    NoTx,
    /// No export runs for the document.
    NoExport,
    /// Something is selected.
    Selection,
    /// At least one object of the kind is selected.
    Sel(Kind),
    /// Exactly one object is selected, and it has this kind.
    Sel1(Kind),
    /// At least this many slots are selected.
    Slots(u32),
    /// Exactly this many slots are selected.
    SlotsExactly(u32),
    /// An active layout is set.
    Layout,
    /// The generator of the active layout has this kind.
    Gen(GenKind),
    /// The generator is a grid: step and repeat, cut and stack, or n-up.
    Grid,
    /// The job has a data source.
    Data,
    /// The clipboard holds Spork objects.
    Clipboard,
    /// The hot folder service can be reached.
    Service,
    /// The separations worker is installed.
    SepWorker,
    /// No input field has the keyboard focus (for single keys).
    NoTextFocus,
    /// One of several alternatives holds; `why` is the reason shown when none does.
    Any {
        /// Fluent key of the reason.
        why: &'static str,
        /// Alternatives, each a list of conditions.
        of: &'static [Cond],
    },
}

/// Cut, copy, duplicate: slots of the free montage or marks.
pub const CUT_COPY: Condition = Condition::Any {
    why: "cmd-why-cut-copy",
    of: &[
        &[Condition::Sel(Kind::Slot), Condition::Gen(GenKind::Manual)],
        &[Condition::Sel(Kind::Mark)],
    ],
};

/// Open the source file: exactly one page or one source.
pub const OPEN_SOURCE: Condition = Condition::Any {
    why: "cmd-why-open-source",
    of: &[
        &[Condition::Sel1(Kind::Page)],
        &[Condition::Sel1(Kind::Source)],
    ],
};

/// The objects of the selection, counted by kind.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    counts: [u32; 7],
}

impl Selection {
    /// A selection with these counts.
    #[must_use]
    pub fn with(counts: &[(Kind, u32)]) -> Self {
        let mut selection = Self::default();
        for &(kind, n) in counts {
            selection.counts[kind.index()] = n;
        }
        selection
    }

    /// Counts the selection of a view state.
    #[must_use]
    pub fn of(view: &ViewState) -> Self {
        use spork_session::SelectionItem as Item;
        let mut selection = Self::default();
        for item in &view.selection {
            let kind = match item {
                Item::Source { .. } => Kind::Source,
                Item::Page { .. } => Kind::Page,
                Item::Product { .. } => Kind::Product,
                Item::Part { .. } => Kind::Part,
                Item::Layout { .. } => Kind::Layout,
                Item::Slot { .. } => Kind::Slot,
                Item::Mark { .. } => Kind::Mark,
            };
            selection.counts[kind.index()] += 1;
        }
        selection
    }

    /// Number of objects of `kind`.
    #[must_use]
    pub fn count(&self, kind: Kind) -> u32 {
        self.counts[kind.index()]
    }

    /// Number of objects of all kinds.
    #[must_use]
    pub fn total(&self) -> u32 {
        self.counts.iter().sum()
    }
}

/// What the program knows, as far as conditions are concerned.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    /// A document is active.
    pub doc: bool,
    /// It was opened read-only.
    pub read_only: bool,
    /// It has a file.
    pub saved: bool,
    /// The history has a step before the cursor.
    pub can_undo: bool,
    /// The history has a step after the cursor.
    pub can_redo: bool,
    /// A transaction is open (a gesture, dragging in a number field).
    pub tx_open: bool,
    /// An export of the document runs.
    pub exporting: bool,
    /// The selection of the document.
    pub selection: Selection,
    /// The document has an active layout.
    pub layout: bool,
    /// Generator of the active layout, when known.
    pub generator: Option<GenKind>,
    /// The job has a data source.
    pub data: bool,
    /// The clipboard holds Spork objects.
    pub clipboard: bool,
    /// The hot folder service can be reached.
    pub service: bool,
    /// The separations worker is installed.
    pub sep_worker: bool,
    /// An input field has the keyboard focus.
    pub text_focus: bool,
}

/// Facts of the window that the session does not know.
#[derive(Clone, Copy, Debug, Default)]
pub struct WindowFacts {
    /// A transaction is open.
    pub tx_open: bool,
    /// An input field has the keyboard focus.
    pub text_focus: bool,
    /// The clipboard holds Spork objects.
    pub clipboard: bool,
    /// The hot folder service can be reached.
    pub service: bool,
    /// The separations worker is installed.
    pub sep_worker: bool,
}

impl Facts {
    /// The facts for `doc` out of what the app holds. Slices that are not loaded count as
    /// "no": this never asks for anything, see [`Self::slices_needed`].
    #[must_use]
    pub fn from_state(state: &State, doc: Option<DocId>, window: WindowFacts) -> Self {
        let mut facts = Facts {
            tx_open: window.tx_open,
            text_focus: window.text_focus,
            clipboard: window.clipboard,
            service: window.service,
            sep_worker: window.sep_worker,
            ..Facts::default()
        };
        let Some(doc) = doc else { return facts };
        let Some(info) = state.document(doc) else {
            return facts;
        };
        facts.doc = true;
        facts.read_only = info.read_only;
        facts.saved = info.path.is_some();
        facts.exporting = state
            .tasks
            .ordered()
            .iter()
            .any(|t| t.is_running() && t.doc == Some(doc) && t.kind.starts_with("export"));
        let view = state.view(doc);
        if let Some(view) = view {
            facts.selection = Selection::of(view);
            facts.layout = view.active_layout.is_some();
        }
        if let Some(store) = state.store_of(doc) {
            if let Some(entry) = store.get(&Slice::History)
                && let Some(SliceData::History { items, cursor, .. }) = entry.data.as_ref()
            {
                facts.can_undo = *cursor > 0 && !window.tx_open;
                facts.can_redo = *cursor < items.len() && !window.tx_open;
            }
            if let Some(layout) = view.and_then(|v| v.active_layout)
                && let Some(entry) = store.get(&Slice::Layout { id: layout })
                && let Some(SliceData::Layout { layout }) = entry.data.as_ref()
            {
                facts.generator = Some(GenKind::of(&layout.generator));
            }
            if let Some(entry) = store.get(&Slice::Job)
                && let Some(SliceData::Job { job }) = entry.data.as_ref()
            {
                facts.data = job.data.is_some();
            }
        }
        facts
    }

    /// The slices of `doc` whose content the conditions need; the shell asks for them while a
    /// document is active (`Connection::want`).
    #[must_use]
    pub fn slices_needed(state: &State, doc: DocId) -> Vec<Slice> {
        let mut slices = vec![Slice::History];
        if let Some(layout) = state.view(doc).and_then(|v| v.active_layout) {
            slices.push(Slice::Layout { id: layout });
        }
        slices
    }
}

impl Condition {
    /// Whether the condition holds.
    #[must_use]
    pub fn holds(&self, facts: &Facts) -> bool {
        match *self {
            Condition::Always => true,
            Condition::Doc => facts.doc,
            Condition::Writable => facts.doc && !facts.read_only,
            Condition::Saved => facts.doc && facts.saved,
            Condition::CanUndo => facts.doc && facts.can_undo && !facts.tx_open,
            Condition::CanRedo => facts.doc && facts.can_redo && !facts.tx_open,
            Condition::NoTx => !facts.tx_open,
            Condition::NoExport => !facts.exporting,
            Condition::Selection => facts.selection.total() > 0,
            Condition::Sel(kind) => facts.selection.count(kind) > 0,
            Condition::Sel1(kind) => {
                facts.selection.total() == 1 && facts.selection.count(kind) == 1
            }
            Condition::Slots(n) => facts.selection.count(Kind::Slot) >= n,
            Condition::SlotsExactly(n) => facts.selection.count(Kind::Slot) == n,
            Condition::Layout => facts.doc && facts.layout,
            Condition::Gen(kind) => facts.layout && facts.generator == Some(kind),
            Condition::Grid => {
                facts.layout
                    && matches!(
                        facts.generator,
                        Some(GenKind::StepRepeat | GenKind::CutStack | GenKind::Nup)
                    )
            }
            Condition::Data => facts.doc && facts.data,
            Condition::Clipboard => facts.clipboard,
            Condition::Service => facts.service,
            Condition::SepWorker => facts.sep_worker,
            Condition::NoTextFocus => !facts.text_focus,
            Condition::Any { of, .. } => of.iter().any(|alt| holds_all(alt, facts)),
        }
    }

    /// Fluent key of the reason shown when the condition does not hold (`cmd-why-<name>`).
    #[must_use]
    pub fn why(&self) -> &'static str {
        match *self {
            Condition::Always => "cmd-why-always",
            Condition::Doc => "cmd-why-doc",
            Condition::Writable => "cmd-why-writable",
            Condition::Saved => "cmd-why-saved",
            Condition::CanUndo => "cmd-why-can-undo",
            Condition::CanRedo => "cmd-why-can-redo",
            Condition::NoTx => "cmd-why-no-tx",
            Condition::NoExport => "cmd-why-no-export",
            Condition::Selection => "cmd-why-selection",
            Condition::Sel(kind) => match kind {
                Kind::Source => "cmd-why-sel-source",
                Kind::Page => "cmd-why-sel-page",
                Kind::Product => "cmd-why-sel-product",
                Kind::Part => "cmd-why-sel-part",
                Kind::Layout => "cmd-why-sel-layout",
                Kind::Slot => "cmd-why-sel-slot",
                Kind::Mark => "cmd-why-sel-mark",
            },
            Condition::Sel1(kind) => match kind {
                Kind::Source => "cmd-why-sel1-source",
                Kind::Page => "cmd-why-sel1-page",
                Kind::Product => "cmd-why-sel1-product",
                Kind::Part => "cmd-why-sel1-part",
                Kind::Layout => "cmd-why-sel1-layout",
                Kind::Slot => "cmd-why-sel1-slot",
                Kind::Mark => "cmd-why-sel1-mark",
            },
            Condition::Slots(2) => "cmd-why-slots-2",
            Condition::Slots(_) => "cmd-why-slots-3",
            Condition::SlotsExactly(_) => "cmd-why-slots-eq-2",
            Condition::Layout => "cmd-why-layout",
            Condition::Gen(kind) => match kind {
                GenKind::Signature => "cmd-why-gen-signature",
                GenKind::StepRepeat => "cmd-why-gen-step-repeat",
                GenKind::CutStack => "cmd-why-gen-cut-stack",
                GenKind::Nup => "cmd-why-gen-nup",
                GenKind::Gang => "cmd-why-gen-gang",
                GenKind::Tiling => "cmd-why-gen-tiling",
                GenKind::Manual => "cmd-why-gen-manual",
            },
            Condition::Grid => "cmd-why-grid",
            Condition::Data => "cmd-why-data",
            Condition::Clipboard => "cmd-why-clipboard",
            Condition::Service => "cmd-why-service",
            Condition::SepWorker => "cmd-why-sep-worker",
            Condition::NoTextFocus => "cmd-why-no-text-focus",
            Condition::Any { why, .. } => why,
        }
    }
}

/// Whether every condition of the list holds.
#[must_use]
pub fn holds_all(conditions: &[Condition], facts: &Facts) -> bool {
    conditions.iter().all(|c| c.holds(facts))
}

/// The first condition of the list that does not hold.
#[must_use]
pub fn first_failing(conditions: &[Condition], facts: &Facts) -> Option<Condition> {
    conditions.iter().copied().find(|c| !c.holds(facts))
}
