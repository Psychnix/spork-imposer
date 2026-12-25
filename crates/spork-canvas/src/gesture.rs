// SPDX-License-Identifier: GPL-3.0-or-later

//! Gestures: pointer and key input that turns into session requests (spec `canvas` 8).
//!
//! The gesture remembers everything it changes at its start and sends absolute values for the
//! total movement, so repeated or lost pointer events never change the result.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};
use spork_geom::{Anchor9, Length, Point, Quadrant, Rect, Rotation, Side, Size, Unit};
use spork_model::common::{
    Count, EntityPath, LayoutId, LengthRect, MarkId, PageId, PropertyPath, SlotId,
};
use spork_model::imposed::{Line, MarkOrigin};
use spork_model::job::Binding;
use spork_model::layout::{
    BlockAlignment, Generator, Guide, GuideOrientation, Layout, SheetSizeSpec, SlotDef, SlotKey,
    SlotOverride, SlotRotation, Spacing, WorkStyle,
};
use spork_model::marks::{AnchorAt, MarkAnchor, MarkDef};
use spork_session::{
    Command, DocId, Label, Request, RpcError, SelectMode, SelectionItem, Tool, Units, ViewChange,
};

use crate::arrange::{Arrangement, Panel};
use crate::gutter::{Grab, GutterTarget, gutter_target};
use crate::hit::{GridEdge, Handle, HitOptions, ItemId, hit, inside, touched_slots};
use crate::push::{Role, push_neighbours};
use crate::ruler::{Measure, measure, round_pt, rounding_step, unit_of};
use crate::scene::{Scene, SlotView};
use crate::snap::{Gap, SnapSettings, Targets, gaps, snap_point, snap_rect, targets};
use crate::viewport::{ScreenPoint, Viewport};

/// Movement in screen pixels before a press becomes a drag.
pub const DRAG_THRESHOLD_PX: f64 = 4.0;

/// Margin of "zoom to rectangle", in pixels.
pub const ZOOM_RECT_MARGIN_PX: f64 = 24.0;

/// Smallest side of a slot resized by its grips, in points.
pub const MIN_SLOT_PT: f64 = 1.0;

/// Held modifier keys (`ctrl` is `⌘` on macOS).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    /// Shift.
    pub shift: bool,
    /// Control, or Command on macOS.
    pub ctrl: bool,
    /// Alt, or Option on macOS.
    pub alt: bool,
}

/// Mouse button of a press.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Button {
    /// Primary button.
    #[default]
    Primary,
    /// Middle button: pans with every tool.
    Middle,
}

/// Keys the canvas handles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// Arrow left.
    Left,
    /// Arrow right.
    Right,
    /// Arrow up.
    Up,
    /// Arrow down.
    Down,
    /// Escape.
    Escape,
}

/// Status bar hint; the Fluent id is `canvas-hint-<key>` (spec 8.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hint {
    /// Click selects, drag moves, Shift adds.
    Select,
    /// Drag moves the slot, Ctrl without snapping.
    Slot,
    /// Drag changes the gutter, Alt both sides.
    Gutter,
    /// The gutter follows from other values.
    GutterFixed,
    /// Drag moves the block.
    Block,
    /// Drag moves the mark.
    Mark,
    /// The mark moves in the inspector.
    MarkInspector,
    /// Drag moves the guide; drop on a ruler deletes it.
    Guide,
    /// Drag from the ruler adds a guide.
    Ruler,
    /// Hand tool.
    Pan,
    /// Zoom tool.
    Zoom,
    /// Measure tool.
    Measure,
    /// Assign tool.
    Assign,
    /// The job changed; the gesture was cancelled.
    Stale,
    /// The last value was invalid.
    Failed,
    /// Nothing can be assigned here.
    AssignImpossible,
    /// The job was opened read-only: what was asked for changes nothing.
    ReadOnly,
    /// Drag the grip to add or remove columns or rows.
    Grid,
    /// Mark tool: a click places a mark.
    PlaceMark,
    /// Text tool: a click places a text.
    PlaceText,
    /// Guide tool: drag out a guide.
    PlaceGuide,
}

impl Hint {
    /// Every hint.
    pub const ALL: [Self; 21] = [
        Self::Select,
        Self::Slot,
        Self::Gutter,
        Self::GutterFixed,
        Self::Block,
        Self::Mark,
        Self::MarkInspector,
        Self::Guide,
        Self::Ruler,
        Self::Pan,
        Self::Zoom,
        Self::Measure,
        Self::Assign,
        Self::Stale,
        Self::Failed,
        Self::AssignImpossible,
        Self::ReadOnly,
        Self::Grid,
        Self::PlaceMark,
        Self::PlaceText,
        Self::PlaceGuide,
    ];

    /// The Fluent id.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Select => "canvas-hint-select",
            Self::Slot => "canvas-hint-slot",
            Self::Gutter => "canvas-hint-gutter",
            Self::GutterFixed => "canvas-hint-gutter-fixed",
            Self::Block => "canvas-hint-block",
            Self::Mark => "canvas-hint-mark",
            Self::MarkInspector => "canvas-hint-mark-inspector",
            Self::Guide => "canvas-hint-guide",
            Self::Ruler => "canvas-hint-ruler",
            Self::Pan => "canvas-hint-pan",
            Self::Zoom => "canvas-hint-zoom",
            Self::Measure => "canvas-hint-measure",
            Self::Assign => "canvas-hint-assign",
            Self::Stale => "canvas-hint-stale",
            Self::Failed => "canvas-hint-failed",
            Self::AssignImpossible => "canvas-hint-assign-impossible",
            Self::ReadOnly => "canvas-hint-read-only",
            Self::Grid => "canvas-hint-grid",
            Self::PlaceMark => "canvas-hint-place-mark",
            Self::PlaceText => "canvas-hint-place-text",
            Self::PlaceGuide => "canvas-hint-place-guide",
        }
    }
}

/// What the app draws over the sheet while a gesture runs.
#[derive(Clone, Debug, PartialEq)]
pub enum Preview {
    /// Nothing.
    Clear,
    /// Rubber band in sheet space of `side`.
    RubberBand {
        /// Side.
        side: Side,
        /// Rectangle.
        rect: Rect,
    },
    /// Alignment lines and gaps in sheet space of `side`.
    Snap {
        /// Side.
        side: Side,
        /// Alignment lines.
        lines: Vec<Line>,
        /// Distances to neighbours.
        gaps: Vec<Gap>,
    },
    /// A guide being placed or moved in sheet space of `side`, the side where the gesture
    /// started; `at` is `None` when dropping deletes it.
    Guide {
        /// Side.
        side: Side,
        /// Direction.
        orientation: GuideOrientation,
        /// x or y in sheet space.
        at: Option<f64>,
    },
    /// A measured distance in sheet space of `side`.
    Measure {
        /// Side.
        side: Side,
        /// Start.
        from: Point,
        /// End.
        to: Point,
        /// Values in the display unit.
        measure: Measure,
    },
    /// The new number of columns or rows at its grip while the grip is dragged.
    Count {
        /// Side.
        side: Side,
        /// The grip.
        edge: GridEdge,
        /// Where the grip sits in sheet space.
        at: Point,
        /// Number of columns (rows) the drag would give.
        count: u32,
    },
    /// Zoom rectangle in world space.
    Zoom {
        /// Rectangle.
        rect: Rect,
    },
    /// The slots that pages dragged over the sheet would go to, in the order they get them
    /// (spec `ui/canvas` 11).
    DropTargets {
        /// Side.
        side: Side,
        /// Trim boxes of the target slots in sheet space, in drop order.
        slots: Vec<Rect>,
    },
}

/// What a gesture step asks the app to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// Send a request to the session.
    Request(Request),
    /// Show this viewport.
    Viewport(Viewport),
    /// Draw this preview.
    Preview(Preview),
    /// Show this hint in the status bar.
    Hint(Hint),
    /// Pages dropped on slots (spec 9).
    Assign {
        /// Layout.
        layout: LayoutId,
        /// Sheet index.
        sheet: u32,
        /// Pages in drop order.
        pages: Vec<PageId>,
        /// Target slots in selection order.
        targets: Vec<SlotKey>,
    },
    /// One slot dropped on another with the assign tool (spec 9).
    Swap {
        /// Layout.
        layout: LayoutId,
        /// Sheet index.
        sheet: u32,
        /// Dragged slot.
        a: SlotKey,
        /// Slot it was dropped on.
        b: SlotKey,
    },
}

/// What the gesture needs to know about the document and the view. The scenes are those of
/// the panels shown, built from the revision `revision`.
#[derive(Clone, Copy, Debug)]
pub struct Context<'a> {
    /// Document.
    pub doc: DocId,
    /// Revision the scenes come from.
    pub revision: u64,
    /// Active layout.
    pub layout: &'a Layout,
    /// Binding of the layout's product (for gutters).
    pub binding: Binding,
    /// Sheet index shown.
    pub sheet: u32,
    /// Scenes of the sides shown.
    pub scenes: &'a [Scene],
    /// Where the sides lie.
    pub arrangement: &'a Arrangement,
    /// The view.
    pub viewport: &'a Viewport,
    /// Selection of the session.
    pub selection: &'a [SelectionItem],
    /// Active tool.
    pub tool: Tool,
    /// Display unit.
    pub units: Units,
    /// Snap targets.
    pub snap: SnapSettings,
    /// Effective anchors of the layout's marks (definition with its overrides).
    pub mark_anchors: &'a BTreeMap<MarkId, MarkAnchor>,
    /// Ids for the copies that `Alt` drags off: as many as slots are selected (the core makes
    /// no ids). With fewer, `Alt` moves like a plain drag.
    pub new_slot_ids: &'a [SlotId],
    /// Push slots that stand in the way of moved slots of free montage (tool option).
    pub push_neighbours: bool,
    /// The marks are drawn. A mark that is not drawn cannot be hit, so it does not take a press
    /// from the slot under it.
    pub marks_shown: bool,
    /// The guides are drawn; the same holds for them.
    pub guides_shown: bool,
    /// Slots and marks the user locked (spec `ui/panels-core` 6.4), by side: a locked item is not
    /// hit, so the press goes to what lies under it, and it shows no grips. The marks are the
    /// indices in `surface.marks` of the side.
    pub locked: &'a BTreeSet<(Side, ItemId)>,
    /// The job was opened read-only: selecting, panning and measuring work, everything that
    /// would change the job answers with [`Hint::ReadOnly`] and sends nothing.
    pub read_only: bool,
}

impl Context<'_> {
    pub(crate) fn unit(&self) -> Unit {
        unit_of(self.units)
    }

    fn px(&self) -> f64 {
        self.viewport.px(1.0)
    }

    pub(crate) fn scene(&self, side: Side) -> Option<&Scene> {
        self.scenes.iter().find(|s| s.side == side)
    }

    /// The side and sheet point under a screen point.
    pub(crate) fn locate(&self, at: ScreenPoint) -> Option<(Panel, Point)> {
        let world = self.viewport.to_world(at);
        let paper = self.scenes.first()?.paper;
        let panel = *self.arrangement.panel_at(world, paper)?;
        Some((panel, panel.to_sheet(world)))
    }

    /// The panel a guide started at `world` belongs to: the one under the point or, off every
    /// paper (on a ruler), the nearest. Its coordinates are those of the guide.
    fn guide_panel(&self, world: Point) -> Panel {
        let shown = || self.arrangement.panels.iter().filter(|panel| !panel.faded);
        if let Some(paper) = self.scenes.first().map(|scene| scene.paper) {
            if let Some(panel) = self.arrangement.panel_at(world, paper) {
                return *panel;
            }
            let distance = |panel: &Panel| {
                let r = panel.transform.apply_rect(paper);
                let dx = (r.x0 - world.x).max(world.x - r.x1).max(0.0);
                let dy = (r.y0 - world.y).max(world.y - r.y1).max(0.0);
                dx.hypot(dy)
            };
            if let Some(panel) = shown().min_by(|a, b| distance(a).total_cmp(&distance(b))) {
                return *panel;
            }
        }
        Panel {
            side: Side::Front,
            transform: spork_geom::Transform::default(),
            faded: false,
        }
    }

    pub(crate) fn selected_slots(&self, side: Side) -> Vec<SlotKey> {
        self.selection
            .iter()
            .filter_map(|item| match *item {
                SelectionItem::Slot {
                    layout,
                    sheet,
                    slot,
                } if layout == self.layout.id && sheet == self.sheet && slot.side == side => {
                    Some(slot)
                }
                _ => None,
            })
            .collect()
    }

    pub(crate) fn is_manual(&self) -> bool {
        matches!(self.layout.generator, Generator::Manual { .. })
    }

    pub(crate) fn manual_slots(&self) -> &[SlotDef] {
        match &self.layout.generator {
            Generator::Manual { slots } => slots,
            _ => &[],
        }
    }

    /// Whether the block of the front can be moved (spec 8.2).
    pub(crate) fn block_movable(&self, side: Side) -> bool {
        side == Side::Front
            && matches!(self.layout.sheet.sheet_size, SheetSizeSpec::Fixed { .. })
            && matches!(
                self.layout.generator,
                Generator::Signature { .. }
                    | Generator::StepRepeat { .. }
                    | Generator::CutStack { .. }
                    | Generator::NUpSequential { .. }
            )
    }

    /// Whether the block frame of `side` shows its grid grips (spec `ui/canvas` 5.3 no. 3).
    fn grid_handles(&self, side: Side) -> bool {
        side == Side::Front
            && matches!(self.tool, Tool::Select | Tool::Transform)
            && matches!(
                self.layout.generator,
                Generator::StepRepeat { .. }
                    | Generator::CutStack { .. }
                    | Generator::NUpSequential { .. }
            )
    }

    /// Options for finding what lies under a point that nothing is pressed on (a drop, the end of
    /// a swap): what is not drawn cannot be touched, so a hidden mark or guide leaves the slot
    /// under it to the lookup, and a locked slot of `side` cannot be hit either.
    pub(crate) fn drawn_hit_options(&self, side: Side) -> HitOptions {
        HitOptions {
            locked: self.locked_items(side),
            marks: self.marks_shown,
            guides: self.guides_shown,
            ..HitOptions::at_zoom(self.viewport.zoom)
        }
    }

    /// The locked items of `side`.
    fn locked_items(&self, side: Side) -> BTreeSet<ItemId> {
        self.locked
            .iter()
            .filter(|(s, _)| *s == side)
            .map(|(_, item)| *item)
            .collect()
    }

    pub(crate) fn hit_options(&self, side: Side) -> HitOptions {
        HitOptions {
            px: self.px(),
            tolerance_px: crate::hit::TOLERANCE_PX,
            grid_handles: self.grid_handles(side),
            handles: if self.is_manual() && matches!(self.tool, Tool::Select | Tool::Transform) {
                self.selected_slots(side)
            } else {
                Vec::new()
            },
            block_movable: self.block_movable(side),
            locked_guides: self
                .layout
                .guides
                .iter()
                .enumerate()
                .filter(|(_, g)| g.locked)
                .map(|(i, _)| i)
                .collect(),
            locked: self.locked_items(side),
            marks: self.marks_shown,
            guides: self.guides_shown,
        }
    }

    pub(crate) fn round(&self, pt: f64) -> f64 {
        round_pt(
            pt,
            rounding_step(self.viewport.zoom, self.unit()),
            self.unit(),
        )
    }

    pub(crate) fn length(&self, pt: f64) -> Length {
        Length::from_pt_in(pt, self.unit())
    }

    fn slot_item(&self, slot: SlotKey) -> SelectionItem {
        SelectionItem::Slot {
            layout: self.layout.id,
            sheet: self.sheet,
            slot,
        }
    }

    pub(crate) fn select(&self, items: Vec<SelectionItem>, mode: SelectMode) -> Effect {
        Effect::Request(Request::UpdateView {
            doc: self.doc,
            change: ViewChange::Select { items, mode },
        })
    }

    pub(crate) fn layout_property(&self, pointer: &str, value: Value) -> Command {
        Command::SetProperty {
            path: PropertyPath {
                target: EntityPath::Layout { id: self.layout.id },
                pointer: pointer.to_owned(),
            },
            value,
        }
    }
}

/// The mode of a click or rubber band from the held modifiers.
#[must_use]
pub fn select_mode(mods: Modifiers) -> SelectMode {
    if mods.ctrl {
        SelectMode::Toggle
    } else if mods.shift {
        SelectMode::Add
    } else {
        SelectMode::Replace
    }
}

/// The sign that turns a move into the inward offset of a box anchor (spec Marken 2.1):
/// −1 in the right column and the top row.
#[must_use]
pub fn inward(anchor: Anchor9) -> (f64, f64) {
    use Anchor9::{BottomRight, Right, Top, TopLeft, TopRight};
    let x = if matches!(anchor, TopRight | Right | BottomRight) {
        -1.0
    } else {
        1.0
    };
    let y = if matches!(anchor, TopLeft | Top | TopRight) {
        -1.0
    } else {
        1.0
    };
    (x, y)
}

/// The box anchor of a mark, if it has one (sheet, plate, printable area, block).
fn box_anchor(anchor: &MarkAnchor) -> Option<AnchorAt> {
    match *anchor {
        MarkAnchor::Sheet(a)
        | MarkAnchor::Plate(a)
        | MarkAnchor::PrintableArea(a)
        | MarkAnchor::LayoutBlock(a) => Some(a),
        _ => None,
    }
}

fn with_box_anchor(anchor: &MarkAnchor, at: AnchorAt) -> MarkAnchor {
    match *anchor {
        MarkAnchor::Sheet(_) => MarkAnchor::Sheet(at),
        MarkAnchor::Plate(_) => MarkAnchor::Plate(at),
        MarkAnchor::PrintableArea(_) => MarkAnchor::PrintableArea(at),
        MarkAnchor::LayoutBlock(_) => MarkAnchor::LayoutBlock(at),
        other => other,
    }
}

/// The effective anchor of a mark: the definition's anchor with the `anchor` member of the
/// instance's overrides merged in (JSON merge patch, as the engine applies it).
#[must_use]
pub fn effective_anchor(def: &MarkAnchor, overrides: &Map<String, Value>) -> MarkAnchor {
    let Some(patch) = overrides.get("anchor") else {
        return *def;
    };
    let mut value = serde_json::to_value(def).unwrap_or(Value::Null);
    merge_patch(&mut value, patch);
    serde_json::from_value(value).unwrap_or(*def)
}

/// The effective definition of a mark: `def` with the instance's `overrides` as a JSON merge
/// patch (RFC 7386), the merge the engine applies (`spork-engine` marks). When the patch makes
/// the definition invalid (a half-typed value), the definition itself stays: the list of marks
/// still names the mark, and the engine reports the instance.
#[must_use]
pub fn effective_def(def: &MarkDef, overrides: &Map<String, Value>) -> MarkDef {
    if overrides.is_empty() {
        return def.clone();
    }
    let mut value = serde_json::to_value(def).unwrap_or(Value::Null);
    merge_patch(&mut value, &Value::Object(overrides.clone()));
    serde_json::from_value(value).unwrap_or_else(|_| def.clone())
}

fn merge_patch(target: &mut Value, patch: &Value) {
    let Value::Object(fields) = patch else {
        patch.clone_into(target);
        return;
    };
    if !target.is_object() {
        *target = Value::Object(Map::new());
    }
    if let Value::Object(map) = target {
        for (key, value) in fields {
            if value.is_null() {
                map.remove(key);
            } else {
                merge_patch(map.entry(key.clone()).or_insert(Value::Null), value);
            }
        }
    }
}

fn degrees(r: Rotation) -> f64 {
    match r {
        Rotation::Quadrant(Quadrant::R0) => 0.0,
        Rotation::Quadrant(Quadrant::R90) => 90.0,
        Rotation::Quadrant(Quadrant::R180) => 180.0,
        Rotation::Quadrant(Quadrant::R270) => 270.0,
        Rotation::Free(d) => d,
    }
}

pub(crate) fn length_rect(r: Rect, unit: Unit) -> LengthRect {
    LengthRect {
        x0: Length::from_pt_in(r.x0, unit),
        y0: Length::from_pt_in(r.y0, unit),
        x1: Length::from_pt_in(r.x1, unit),
        y1: Length::from_pt_in(r.y1, unit),
    }
}

pub(crate) fn pt_rect(r: LengthRect) -> Rect {
    Rect::new(r.x0.to_pt(), r.y0.to_pt(), r.x1.to_pt(), r.y1.to_pt())
}

/// A drag in progress, with everything it changes as it was at the press.
#[derive(Clone, Debug, PartialEq)]
enum Drag {
    RubberBand {
        mode: SelectMode,
    },
    Slots {
        keys: Vec<SlotKey>,
        /// Union of the trims at the start.
        bounds: Rect,
        targets: Targets,
        others: Vec<Rect>,
        overrides: Vec<SlotOverride>,
        defs: Vec<SlotDef>,
        /// Every slot of the side with its trim at the start (free montage: pushing).
        trims: Vec<(SlotKey, Rect)>,
        /// Gutters the pushed slots keep to the moved ones (between columns, between rows).
        gap: (f64, f64),
        /// Whether the slots in the way are pushed.
        push: bool,
        /// The locked slots that are not dragged: they stay and are never pushed.
        locked: Vec<SlotKey>,
        /// Ids of the copies when `Alt` dragged them off; empty for a plain move.
        copies: Vec<SlotId>,
    },
    Grid {
        edge: GridEdge,
        /// Number of columns (rows) at the start.
        count: u32,
        /// The distances that add or remove a column (row).
        pitches: Pitches,
        /// The block frame at the start.
        form: Rect,
    },
    Handle {
        index: usize,
        handle: Handle,
        def: SlotDef,
        /// Trim on the sheet at the start.
        trim: Rect,
    },
    Gutter {
        target: GutterTarget,
        grab: Grab,
        vertical: bool,
        cell: Option<Value>,
    },
    Block {
        start: Point,
        lock_x: bool,
        lock_y: bool,
    },
    Mark {
        id: MarkId,
        anchor: MarkAnchor,
        at: AnchorAt,
        overrides: Map<String, Value>,
    },
    Guide {
        index: Option<usize>,
        orientation: GuideOrientation,
        start: f64,
        guides: Vec<Guide>,
        targets: Targets,
    },
    Pan {
        last: ScreenPoint,
    },
    Zoom,
    Measure {
        from: Point,
        targets: Targets,
    },
    Swap {
        slot: SlotKey,
    },
    /// Pressed on something that does not move (a fixed gutter, a mark with another anchor).
    Inert,
}

#[derive(Clone, Debug, PartialEq)]
enum State {
    Idle,
    Pressed {
        at: ScreenPoint,
        panel: Panel,
        start: Point,
        drag: Drag,
        /// The click on press changed the selection already.
        selected_on_press: bool,
        item: Option<ItemId>,
        revision: u64,
    },
    Dragging {
        panel: Panel,
        start: Point,
        drag: Drag,
        tx: bool,
    },
}

/// The gesture state machine (spec 8.1).
#[derive(Clone, Debug, PartialEq)]
pub struct Gesture {
    state: State,
    /// The commands of the newest movement, not sent yet: usually one.
    pending: Vec<Command>,
    /// The commands sent last in this gesture.
    sent: Vec<Command>,
}

impl Default for Gesture {
    fn default() -> Self {
        Self::new()
    }
}

impl Gesture {
    /// An idle gesture.
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: State::Idle,
            pending: Vec::new(),
            sent: Vec::new(),
        }
    }

    /// Whether a press or drag is running.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.state != State::Idle
    }

    /// Whether a transaction is open.
    #[must_use]
    pub fn in_transaction(&self) -> bool {
        matches!(self.state, State::Dragging { tx: true, .. })
    }

    /// The hint for the pointer at `at` while no button is pressed.
    #[must_use]
    pub fn hover(ctx: &Context<'_>, at: ScreenPoint) -> Hint {
        match ctx.tool {
            Tool::Hand => return Hint::Pan,
            Tool::Zoom => return Hint::Zoom,
            Tool::Measure => return Hint::Measure,
            Tool::Assign => return Hint::Assign,
            Tool::Mark => return Hint::PlaceMark,
            Tool::Text => return Hint::PlaceText,
            Tool::Guide => return Hint::PlaceGuide,
            _ => {}
        }
        let Some((panel, p)) = ctx.locate(at) else {
            return Hint::Select;
        };
        let Some(scene) = ctx.scene(panel.side) else {
            return Hint::Select;
        };
        match hit(scene, p, &ctx.hit_options(panel.side)) {
            Some(ItemId::Handle(..)) => Hint::Slot,
            Some(ItemId::GridHandle(_)) => Hint::Grid,
            Some(ItemId::Mark(i)) => match mark_anchor(ctx, scene, i) {
                Some((_, a)) if box_anchor(&a).is_some() => Hint::Mark,
                _ => Hint::MarkInspector,
            },
            Some(ItemId::Guide(_)) => Hint::Guide,
            Some(ItemId::Gutter(i)) => {
                if gutter_target(ctx.layout, ctx.binding, &scene.gutters[i], &scene.slots).is_some()
                {
                    Hint::Gutter
                } else {
                    Hint::GutterFixed
                }
            }
            Some(ItemId::Block) => Hint::Block,
            Some(ItemId::Slot(_)) => Hint::Slot,
            Some(ItemId::Sheet) | None => Hint::Select,
        }
    }

    /// A button goes down at `at`.
    pub fn press(
        &mut self,
        ctx: &Context<'_>,
        at: ScreenPoint,
        button: Button,
        mods: Modifiers,
    ) -> Vec<Effect> {
        let mut out = self.abandon(ctx);
        let world = ctx.viewport.to_world(at);
        let fallback = Panel {
            side: Side::Front,
            transform: spork_geom::Transform::default(),
            faded: false,
        };
        let (panel, p) = ctx.locate(at).unwrap_or((fallback, world));
        let pressed = |drag: Drag, item: Option<ItemId>, selected: bool| State::Pressed {
            at,
            panel,
            start: p,
            drag,
            selected_on_press: selected,
            item,
            revision: ctx.revision,
        };
        if button == Button::Middle || ctx.tool == Tool::Hand {
            self.state = pressed(Drag::Pan { last: at }, None, false);
            out.push(Effect::Hint(Hint::Pan));
            return out;
        }
        match ctx.tool {
            Tool::Zoom => {
                self.state = pressed(Drag::Zoom, None, false);
                return out;
            }
            Tool::Measure => {
                let (targets, from) = ctx.scene(panel.side).map_or_else(
                    || (Targets::default(), p),
                    |scene| {
                        let t = targets(scene, &ctx.snap, &[]);
                        let from = snapped_point(ctx, &t, p, mods);
                        (t, from)
                    },
                );
                self.state = pressed(Drag::Measure { from, targets }, None, false);
                return out;
            }
            _ => {}
        }
        let Some(scene) = ctx.scene(panel.side) else {
            self.state = pressed(
                Drag::RubberBand {
                    mode: select_mode(mods),
                },
                None,
                false,
            );
            return out;
        };
        let item = hit(scene, p, &ctx.hit_options(panel.side));
        if ctx.tool == Tool::Assign {
            let drag = match item {
                Some(ItemId::Slot(slot)) => Drag::Swap { slot },
                _ => Drag::Inert,
            };
            self.state = pressed(drag, item, false);
            return out;
        }
        let mut selected = false;
        let drag = match item {
            Some(ItemId::Handle(key, handle)) => {
                let index = usize::try_from(key.index).unwrap_or(usize::MAX);
                match (ctx.manual_slots().get(index), scene.slot(key)) {
                    // Corner and edge grips size the page in its own axes: only upright
                    // slots have them; turned ones keep the turning grip.
                    (Some(def), Some(_))
                        if handle != Handle::Rotate
                            && degrees(def.rotation).rem_euclid(360.0) != 0.0 =>
                    {
                        Drag::Inert
                    }
                    (Some(def), Some(view)) => Drag::Handle {
                        index,
                        handle,
                        def: def.clone(),
                        trim: view.trim,
                    },
                    _ => Drag::Inert,
                }
            }
            Some(ItemId::Mark(i)) => match mark_anchor(ctx, scene, i) {
                Some((id, anchor)) => match box_anchor(&anchor) {
                    Some(a) => {
                        let overrides = ctx
                            .layout
                            .marks
                            .iter()
                            .find(|m| m.id == id)
                            .map(|m| m.overrides.clone())
                            .unwrap_or_default();
                        if !ctx.selection.contains(&SelectionItem::Mark {
                            layout: ctx.layout.id,
                            id,
                        }) {
                            out.push(ctx.select(
                                vec![SelectionItem::Mark {
                                    layout: ctx.layout.id,
                                    id,
                                }],
                                select_mode(mods),
                            ));
                            selected = true;
                        }
                        Drag::Mark {
                            id,
                            anchor,
                            at: a,
                            overrides,
                        }
                    }
                    None => {
                        out.push(Effect::Hint(Hint::MarkInspector));
                        Drag::Inert
                    }
                },
                None => Drag::Inert,
            },
            Some(ItemId::Guide(i)) => {
                let guide = ctx.layout.guides[i];
                Drag::Guide {
                    index: Some(i),
                    orientation: guide.orientation,
                    start: scene
                        .guides
                        .iter()
                        .find(|g| g.index == i)
                        .map_or(0.0, |g| g.at),
                    guides: ctx.layout.guides.clone(),
                    targets: guide_targets(ctx, scene, Some(i)),
                }
            }
            Some(ItemId::Gutter(i)) => {
                let g = &scene.gutters[i];
                match gutter_target(ctx.layout, ctx.binding, g, &scene.slots) {
                    Some(target) => {
                        let vertical = g.orientation == GuideOrientation::Vertical;
                        let mid = g.rect.center();
                        let grab = if (vertical && p.x < mid.x) || (!vertical && p.y < mid.y) {
                            Grab::Low
                        } else {
                            Grab::High
                        };
                        let cell = match &ctx.layout.generator {
                            Generator::Signature { cell, .. } => serde_json::to_value(cell).ok(),
                            _ => None,
                        };
                        Drag::Gutter {
                            target,
                            grab,
                            vertical,
                            cell,
                        }
                    }
                    None => {
                        out.push(Effect::Hint(Hint::GutterFixed));
                        Drag::Inert
                    }
                }
            }
            Some(ItemId::Block) => match (scene.form, ctx.layout.sheet.work_style) {
                (Some(form), style) => Drag::Block {
                    start: Point::new(form.x0 - scene.printable.x0, form.y0 - scene.printable.y0),
                    lock_x: style == WorkStyle::WorkAndTurn,
                    lock_y: style == WorkStyle::WorkAndTumble,
                },
                (None, _) => Drag::Inert,
            },
            Some(ItemId::Slot(key)) => {
                let mut keys = ctx.selected_slots(panel.side);
                if !keys.contains(&key) {
                    out.push(ctx.select(vec![ctx.slot_item(key)], select_mode(mods)));
                    selected = true;
                    keys = match select_mode(mods) {
                        SelectMode::Replace => vec![key],
                        _ => {
                            keys.push(key);
                            keys
                        }
                    };
                }
                keys.retain(|k| scene.slot(*k).is_some());
                // The selection may name a slot the user locked (made in the Structure panel or
                // with the keyboard): locked slots are not dragged along.
                keys.retain(|k| !ctx.locked.contains(&(panel.side, ItemId::Slot(*k))));
                if ctx.is_manual() {
                    // The turned half of a doubled form is generated from the slots of the work
                    // half: its slots have no definition of their own to move or to copy.
                    let defined = ctx.manual_slots().len();
                    keys.retain(|k| usize::try_from(k.index).is_ok_and(|i| i < defined));
                }
                if keys.is_empty() || (ctx.is_manual() && panel.side != Side::Front) {
                    Drag::Inert
                } else {
                    let bounds = keys
                        .iter()
                        .filter_map(|k| scene.slot(*k))
                        .map(|s| s.trim)
                        .reduce(Rect::union)
                        .unwrap_or(Rect::new(p.x, p.y, p.x, p.y));
                    Drag::Slots {
                        targets: targets(scene, &ctx.snap, &keys),
                        others: scene
                            .slots
                            .iter()
                            .filter(|s| !keys.contains(&s.key))
                            .map(|s| s.trim)
                            .collect(),
                        trims: scene.slots.iter().map(|s| (s.key, s.trim)).collect(),
                        gap: (
                            ctx.layout.gutters.between_columns.to_pt(),
                            ctx.layout.gutters.between_rows.to_pt(),
                        ),
                        push: ctx.push_neighbours && ctx.is_manual(),
                        locked: scene
                            .slots
                            .iter()
                            .map(|s| s.key)
                            .filter(|k| ctx.locked.contains(&(panel.side, ItemId::Slot(*k))))
                            .collect(),
                        copies: Vec::new(),
                        keys,
                        bounds,
                        overrides: ctx.layout.overrides.clone(),
                        defs: ctx.manual_slots().to_vec(),
                    }
                }
            }
            Some(ItemId::GridHandle(edge)) => grid_drag(ctx, scene, edge),
            Some(ItemId::Sheet) | None => Drag::RubberBand {
                mode: select_mode(mods),
            },
        };
        self.state = pressed(drag, item, selected);
        out
    }

    /// The pointer starts a guide: on a ruler (the top ruler makes a horizontal, the left a
    /// vertical guide) or with the tool Guide on the sheet. The guide belongs to the side under
    /// the pointer; from a ruler, which lies beside the sides, to the nearest one.
    pub fn press_ruler(
        &mut self,
        ctx: &Context<'_>,
        at: ScreenPoint,
        orientation: GuideOrientation,
    ) -> Vec<Effect> {
        let mut out = self.abandon(ctx);
        let world = ctx.viewport.to_world(at);
        let panel = ctx.guide_panel(world);
        let p = panel.to_sheet(world);
        let Some(scene) = ctx.scene(panel.side) else {
            return out;
        };
        self.state = State::Pressed {
            at,
            panel,
            start: p,
            drag: Drag::Guide {
                index: None,
                orientation,
                start: match orientation {
                    GuideOrientation::Vertical => p.x,
                    GuideOrientation::Horizontal => p.y,
                },
                guides: ctx.layout.guides.clone(),
                targets: guide_targets(ctx, scene, None),
            },
            selected_on_press: false,
            item: None,
            revision: ctx.revision,
        };
        out.push(Effect::Hint(Hint::Ruler));
        out
    }

    /// The pointer moves to `at` with the button held.
    pub fn drag(&mut self, ctx: &Context<'_>, at: ScreenPoint, mods: Modifiers) -> Vec<Effect> {
        let mut out = Vec::new();
        if let State::Pressed {
            at: from,
            panel,
            start,
            drag,
            revision,
            ..
        } = &self.state
        {
            if from.distance(at) <= DRAG_THRESHOLD_PX {
                return out;
            }
            let (panel, start, mut drag, revision) = (*panel, *start, drag.clone(), *revision);
            // `Alt` at the start of the drag leaves the slots of free montage where they are
            // and drags copies (spec `ui/canvas` 5.3 no. 1).
            if let Drag::Slots { keys, copies, .. } = &mut drag
                && mods.alt
                && ctx.is_manual()
                && panel.side == Side::Front
                && !keys.is_empty()
                && ctx.new_slot_ids.len() >= keys.len()
            {
                *copies = ctx.new_slot_ids[..keys.len()].to_vec();
            }
            let label = match &drag {
                Drag::Slots { copies, .. } if !copies.is_empty() => Some("history-duplicate-items"),
                Drag::Slots { .. } => Some("history-move-slots"),
                Drag::Grid { .. } => Some("history-grid-size"),
                Drag::Handle { .. } => Some("history-transform-slot"),
                Drag::Gutter { .. } => Some("history-drag-gutter"),
                Drag::Block { .. } => Some("history-move-block"),
                Drag::Mark { .. } => Some("history-move-mark"),
                Drag::Guide { .. } => Some("history-guide"),
                _ => None,
            };
            // A drag that would change the job does not start: the pointer goes on without
            // moving anything and the status bar says why.
            let (label, drag) = if ctx.read_only && label.is_some() {
                out.push(Effect::Hint(Hint::ReadOnly));
                (None, Drag::Inert)
            } else {
                (label, drag)
            };
            if let Some(label) = label {
                out.push(Effect::Request(Request::BeginTx {
                    doc: ctx.doc,
                    label: Some(Label::new(label)),
                    if_revision: Some(revision),
                }));
            }
            self.state = State::Dragging {
                panel,
                start,
                drag,
                tx: label.is_some(),
            };
            self.sent.clear();
        }
        let State::Dragging {
            panel, start, drag, ..
        } = &mut self.state
        else {
            return out;
        };
        let (panel, start) = (*panel, *start);
        let p = panel.to_sheet(ctx.viewport.to_world(at));
        let (dx, dy) = (p.x - start.x, p.y - start.y);
        match drag {
            Drag::RubberBand { .. } => {
                out.push(Effect::Preview(Preview::RubberBand {
                    side: panel.side,
                    rect: Rect::new(
                        start.x.min(p.x),
                        start.y.min(p.y),
                        start.x.max(p.x),
                        start.y.max(p.y),
                    ),
                }));
            }
            Drag::Pan { last } => {
                let mut v = *ctx.viewport;
                v.pan_by(at.x - last.x, at.y - last.y);
                v.clamp_pan(ctx.arrangement.bounds);
                *last = at;
                out.push(Effect::Viewport(v));
            }
            Drag::Zoom => {
                let a = ctx.viewport.to_world(at);
                let b = panel.to_world(start);
                out.push(Effect::Preview(Preview::Zoom {
                    rect: Rect::new(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y)),
                }));
            }
            Drag::Measure { from, targets } => {
                let to = snapped_point(ctx, targets, p, mods);
                out.push(Effect::Preview(Preview::Measure {
                    side: panel.side,
                    from: *from,
                    to,
                    measure: measure(*from, to, ctx.unit()),
                }));
            }
            Drag::Swap { .. } | Drag::Inert => {}
            Drag::Slots {
                keys,
                bounds,
                targets,
                others,
                overrides,
                defs,
                trims,
                gap,
                push,
                locked,
                copies,
            } => {
                let tol = ctx.snap.tolerance_px * ctx.px();
                let snapped = if mods.ctrl {
                    snap_rect(*bounds, dx, dy, &Targets::default(), 0.0)
                } else {
                    snap_rect(*bounds, dx, dy, targets, tol)
                };
                let base = keys.first().map_or(Point::new(0.0, 0.0), |k| {
                    let start = start_offset(overrides, *k, defs, ctx.is_manual());
                    if copies.is_empty() {
                        start
                    } else {
                        // A copy starts where its original is shown.
                        let shift = overrides
                            .iter()
                            .find(|o| o.slot == *k)
                            .map_or(Point::new(0.0, 0.0), |o| o.offset.to_pt());
                        Point::new(start.x + shift.x, start.y + shift.y)
                    }
                });
                let mx = if snapped.x.is_some() {
                    snapped.dx
                } else {
                    ctx.round(base.x + snapped.dx) - base.x
                };
                let my = if snapped.y.is_some() {
                    snapped.dy
                } else {
                    ctx.round(base.y + snapped.dy) - base.y
                };
                // The overrides that have to follow the copies (see `after_append`).
                let mut remapped: Option<Vec<SlotOverride>> = None;
                let command = if ctx.is_manual() {
                    let mut list = defs.clone();
                    // Slots in the way give way, each by its own shift. Copies dragged off push
                    // as moved slots do; the originals they come from stay where they are and
                    // are never pushed.
                    let shifts: Vec<(f64, f64)> = if *push {
                        let mut roles: Vec<Role> = trims
                            .iter()
                            .map(|(k, _)| match (keys.contains(k), copies.is_empty()) {
                                (true, true) => Role::Moving,
                                (true, false) => Role::Fixed,
                                (false, _) if locked.contains(k) => Role::Fixed,
                                (false, _) => Role::Free,
                            })
                            .collect();
                        let mut rects: Vec<Rect> = trims.iter().map(|(_, r)| *r).collect();
                        // A copy starts where its original is shown.
                        for k in keys.iter().take(copies.len()) {
                            if let Some((_, r)) = trims.iter().find(|(t, _)| t == k) {
                                rects.push(*r);
                                roles.push(Role::Moving);
                            }
                        }
                        push_neighbours(&rects, &roles, mx, my, *gap)
                    } else if copies.is_empty() {
                        trims
                            .iter()
                            .map(|(k, _)| {
                                if keys.contains(k) {
                                    (mx, my)
                                } else {
                                    (0.0, 0.0)
                                }
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };
                    for ((k, _), (sx, sy)) in trims.iter().zip(shifts) {
                        if (sx != 0.0 || sy != 0.0)
                            && let Some(def) =
                                usize::try_from(k.index).ok().and_then(|i| list.get_mut(i))
                        {
                            let r = pt_rect(def.trim_rect).translate(sx, sy);
                            def.trim_rect = length_rect(r, ctx.unit());
                        }
                    }
                    if !copies.is_empty() {
                        // The originals stay; the copies come after them, moved.
                        for (k, id) in keys.iter().zip(copies.iter()) {
                            if let Some(def) =
                                usize::try_from(k.index).ok().and_then(|i| defs.get(i))
                            {
                                // The copy has a new index, so it takes the slot as the sheet
                                // shows it: its override is baked into the definition.
                                let mut copy = shown_def(
                                    def,
                                    overrides.iter().find(|o| o.slot == *k),
                                    ctx.unit(),
                                );
                                copy.id = *id;
                                let r = pt_rect(copy.trim_rect).translate(mx, my);
                                copy.trim_rect = length_rect(r, ctx.unit());
                                list.push(copy);
                            }
                        }
                        remapped = after_append(
                            overrides,
                            ctx.layout.sheet.work_style,
                            defs.len(),
                            list.len() - defs.len(),
                        );
                    }
                    ctx.layout_property(
                        "/generator/slots",
                        serde_json::to_value(&list).unwrap_or(Value::Null),
                    )
                } else {
                    let mut list = overrides.clone();
                    for k in keys.iter() {
                        let i = match list.iter().position(|o| o.slot == *k) {
                            Some(i) => i,
                            None => {
                                list.push(SlotOverride {
                                    slot: *k,
                                    offset: Point::new(Length::ZERO, Length::ZERO),
                                    rotation: None,
                                    hidden: false,
                                });
                                list.len() - 1
                            }
                        };
                        let o = list[i].offset.to_pt();
                        list[i].offset = Point::new(ctx.length(o.x + mx), ctx.length(o.y + my));
                    }
                    ctx.layout_property(
                        "/overrides",
                        serde_json::to_value(&list).unwrap_or(Value::Null),
                    )
                };
                let moved = bounds.translate(mx, my);
                out.push(Effect::Preview(Preview::Snap {
                    side: panel.side,
                    lines: snapped.lines,
                    gaps: gaps(moved, others),
                }));
                self.pending = vec![command];
                if let Some(list) = remapped {
                    self.pending.push(ctx.layout_property(
                        "/overrides",
                        serde_json::to_value(&list).unwrap_or(Value::Null),
                    ));
                }
            }
            Drag::Grid {
                edge,
                count,
                pitches,
                form,
            } => {
                let across = if *edge == GridEdge::Columns { dx } else { dy };
                let new = pitches.count_after(*count, across);
                out.push(Effect::Preview(Preview::Count {
                    side: panel.side,
                    edge: *edge,
                    at: edge.position(*form),
                    count: new,
                }));
                let pointer = if *edge == GridEdge::Columns {
                    "/generator/cols"
                } else {
                    "/generator/rows"
                };
                self.pending = vec![ctx.layout_property(pointer, Value::from(new))];
            }
            Drag::Handle {
                index,
                handle,
                def,
                trim,
            } => {
                let mut def = def.clone();
                if *handle == Handle::Rotate {
                    let c = trim.center();
                    let angle = |q: Point| (q.y - c.y).atan2(q.x - c.x).to_degrees();
                    let mut turn = degrees(def.rotation) + angle(p) - angle(start);
                    if mods.shift {
                        turn = (turn / 15.0).round() * 15.0;
                    }
                    def.rotation = Rotation::Free(turn.rem_euclid(360.0));
                } else {
                    let r = resize(pt_rect(def.trim_rect), *handle, dx, dy, mods.shift);
                    let r = Rect::new(
                        ctx.round(r.x0),
                        ctx.round(r.y0),
                        ctx.round(r.x1),
                        ctx.round(r.y1),
                    );
                    def.trim_rect = length_rect(r, ctx.unit());
                }
                self.pending = vec![ctx.layout_property(
                    &format!("/generator/slots/{index}"),
                    serde_json::to_value(&def).unwrap_or(Value::Null),
                )];
            }
            Drag::Gutter {
                target,
                grab,
                vertical,
                cell,
            } => {
                let across = if *vertical { dx } else { dy };
                let delta = match grab {
                    Grab::Low => -across,
                    Grab::High => across,
                };
                let commands =
                    target.commands(*grab, mods.alt, delta, ctx.unit(), |v| ctx.round(v));
                self.pending = crate::gutter::one_command(ctx, cell.as_ref(), commands)
                    .into_iter()
                    .collect();
            }
            Drag::Block {
                start: offset,
                lock_x,
                lock_y,
            } => {
                let x = if *lock_x {
                    offset.x
                } else {
                    ctx.round(offset.x + dx)
                };
                let y = if *lock_y {
                    offset.y
                } else {
                    ctx.round(offset.y + dy)
                };
                let alignment = BlockAlignment::Offset {
                    offset: Point::new(ctx.length(x), ctx.length(y)),
                };
                self.pending = vec![ctx.layout_property(
                    "/alignment",
                    serde_json::to_value(alignment).unwrap_or(Value::Null),
                )];
            }
            Drag::Mark {
                id,
                anchor,
                at: anchor_at,
                overrides,
            } => {
                let (sx, sy) = inward(anchor_at.anchor);
                let o = anchor_at.offset.to_pt();
                let at = AnchorAt {
                    anchor: anchor_at.anchor,
                    offset: Point::new(
                        ctx.length(ctx.round(o.x + sx * dx)),
                        ctx.length(ctx.round(o.y + sy * dy)),
                    ),
                };
                let mut map = overrides.clone();
                map.insert(
                    "anchor".to_owned(),
                    serde_json::to_value(with_box_anchor(anchor, at)).unwrap_or(Value::Null),
                );
                self.pending = vec![Command::SetProperty {
                    path: PropertyPath {
                        target: EntityPath::Mark {
                            layout: ctx.layout.id,
                            id: *id,
                        },
                        pointer: "/overrides".to_owned(),
                    },
                    value: Value::Object(map),
                }];
            }
            Drag::Guide {
                index,
                orientation,
                start: from,
                guides,
                targets,
            } => {
                let scene_paper = ctx.scene(panel.side).map(|s| s.paper);
                let vertical = *orientation == GuideOrientation::Vertical;
                let raw = if vertical { *from + dx } else { *from + dy };
                let tol = ctx.snap.tolerance_px * ctx.px();
                let probe = if vertical {
                    Point::new(raw, p.y)
                } else {
                    Point::new(p.x, raw)
                };
                let snapped = if mods.ctrl {
                    None
                } else {
                    let s = snap_point(probe, targets, tol);
                    if vertical {
                        s.x.map(|a| a.target.at)
                    } else {
                        s.y.map(|a| a.target.at)
                    }
                };
                let paper = scene_paper.unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0));
                let origin = if vertical { paper.x0 } else { paper.y0 };
                let value = snapped.unwrap_or_else(|| origin + ctx.round(raw - origin));
                let visible = ctx.viewport.visible();
                let world = ctx.viewport.to_world(at);
                let off = !inside(visible, world);
                let mut list = guides.clone();
                let guide = Guide {
                    orientation: *orientation,
                    position: ctx.length(value - origin),
                    locked: false,
                };
                match (index, off) {
                    (Some(i), true) => {
                        list.remove(*i);
                    }
                    (Some(i), false) => list[*i] = guide,
                    (None, false) => list.push(guide),
                    (None, true) => {}
                }
                out.push(Effect::Preview(Preview::Guide {
                    side: panel.side,
                    orientation: *orientation,
                    at: (!off).then_some(value),
                }));
                self.pending = vec![ctx.layout_property(
                    "/guides",
                    serde_json::to_value(&list).unwrap_or(Value::Null),
                )];
            }
        }
        out
    }

    /// Sends the newest movement: at most one `dispatch` per frame of the app.
    pub fn flush(&mut self, ctx: &Context<'_>) -> Vec<Effect> {
        let commands = std::mem::take(&mut self.pending);
        if commands.is_empty() || self.sent == commands || !self.in_transaction() {
            return Vec::new();
        }
        self.sent.clone_from(&commands);
        commands
            .into_iter()
            .map(|command| {
                Effect::Request(Request::Dispatch {
                    doc: ctx.doc,
                    command,
                    if_revision: None,
                })
            })
            .collect()
    }

    /// The button goes up at `at`.
    pub fn release(&mut self, ctx: &Context<'_>, at: ScreenPoint, mods: Modifiers) -> Vec<Effect> {
        let mut out = Vec::new();
        match std::mem::replace(&mut self.state, State::Idle) {
            State::Idle => {}
            State::Pressed {
                panel,
                start,
                drag,
                selected_on_press,
                item,
                ..
            } => out.extend(click(
                ctx,
                panel,
                start,
                &drag,
                item,
                selected_on_press,
                mods,
            )),
            State::Dragging {
                panel,
                start,
                drag,
                tx,
            } => {
                if tx {
                    self.state = State::Dragging {
                        panel,
                        start,
                        drag: drag.clone(),
                        tx,
                    };
                    out.extend(self.drag(ctx, at, mods));
                    out.extend(self.flush(ctx));
                    self.state = State::Idle;
                    out.push(Effect::Request(Request::CommitTx { doc: ctx.doc }));
                    out.push(Effect::Preview(Preview::Clear));
                    // The copies that were dragged off are selected afterwards.
                    if let Drag::Slots { copies, defs, .. } = &drag
                        && !copies.is_empty()
                    {
                        let items = (0..copies.len())
                            .filter_map(|i| u32::try_from(defs.len() + i).ok())
                            .map(|index| {
                                ctx.slot_item(SlotKey {
                                    side: Side::Front,
                                    index,
                                })
                            })
                            .collect();
                        out.push(ctx.select(items, SelectMode::Replace));
                    }
                } else {
                    let p = panel.to_sheet(ctx.viewport.to_world(at));
                    out.extend(finish(ctx, panel, start, p, &drag, mods));
                }
            }
        }
        self.pending.clear();
        self.sent.clear();
        out
    }

    /// Escape, loss of focus or a change of tool: the gesture ends without effect.
    pub fn cancel(&mut self, ctx: &Context<'_>) -> Vec<Effect> {
        self.abandon(ctx)
    }

    fn abandon(&mut self, ctx: &Context<'_>) -> Vec<Effect> {
        let tx = self.in_transaction();
        let active = self.is_active();
        self.state = State::Idle;
        self.pending.clear();
        self.sent.clear();
        let mut out = Vec::new();
        if tx {
            out.push(Effect::Request(Request::CancelTx { doc: ctx.doc }));
        }
        if active {
            out.push(Effect::Preview(Preview::Clear));
        }
        out
    }

    /// The session refused a request of this gesture: a refused `begin_tx` ends the gesture
    /// (`stale`, `tx-open`), a refused `dispatch` keeps the last valid state.
    pub fn refused(
        &mut self,
        ctx: &Context<'_>,
        request: &Request,
        error: &RpcError,
    ) -> Vec<Effect> {
        match request {
            Request::BeginTx { .. } => {
                if let State::Dragging { tx, .. } = &mut self.state {
                    *tx = false;
                }
                let mut out = self.abandon(ctx);
                out.push(Effect::Hint(if error.code == "stale" {
                    Hint::Stale
                } else {
                    Hint::Failed
                }));
                out
            }
            Request::Dispatch { .. } => {
                self.sent.clear();
                vec![Effect::Hint(if error.code == "stale" {
                    Hint::Stale
                } else {
                    Hint::Failed
                })]
            }
            _ => Vec::new(),
        }
    }

    /// A key while the canvas has the focus.
    pub fn key(&mut self, ctx: &Context<'_>, key: Key, mods: Modifiers) -> Vec<Effect> {
        if key == Key::Escape {
            return self.cancel(ctx);
        }
        if self.is_active() {
            return Vec::new();
        }
        // What is selected on the sides that are shown moves: with the sides side by side the
        // selection may be on either of them (or on both), not only on the one drawn last. A
        // manual layout has the front only.
        let mut sides: Vec<Side> = ctx
            .arrangement
            .panels
            .iter()
            .filter(|p| !p.faded)
            .map(|p| p.side)
            .collect();
        if sides.is_empty() {
            sides.push(Side::Front);
        }
        let keys: Vec<SlotKey> = sides
            .into_iter()
            .filter(|side| !ctx.is_manual() || *side == Side::Front)
            .flat_map(|side| ctx.selected_slots(side))
            .collect();
        if keys.is_empty() {
            return Vec::new();
        }
        if ctx.read_only {
            return vec![Effect::Hint(Hint::ReadOnly)];
        }
        let step = match ctx.units {
            Units::Mm | Units::Cm => Length::mm(0.1).to_pt(),
            Units::In => Length::inch(0.01).to_pt(),
            Units::Pt => 1.0,
        } * if mods.shift { 10.0 } else { 1.0 };
        let (dx, dy) = match key {
            Key::Left => (-step, 0.0),
            Key::Right => (step, 0.0),
            Key::Up => (0.0, step),
            Key::Down => (0.0, -step),
            Key::Escape => (0.0, 0.0),
        };
        let command = if ctx.is_manual() {
            let mut list = ctx.manual_slots().to_vec();
            for k in &keys {
                if let Some(def) = usize::try_from(k.index).ok().and_then(|i| list.get_mut(i)) {
                    def.trim_rect =
                        length_rect(pt_rect(def.trim_rect).translate(dx, dy), ctx.unit());
                }
            }
            ctx.layout_property(
                "/generator/slots",
                serde_json::to_value(&list).unwrap_or(Value::Null),
            )
        } else {
            let mut list = ctx.layout.overrides.clone();
            for k in &keys {
                match list.iter_mut().find(|o| o.slot == *k) {
                    Some(o) => {
                        let v = o.offset.to_pt();
                        o.offset = Point::new(ctx.length(v.x + dx), ctx.length(v.y + dy));
                    }
                    None => list.push(SlotOverride {
                        slot: *k,
                        offset: Point::new(ctx.length(dx), ctx.length(dy)),
                        rotation: None,
                        hidden: false,
                    }),
                }
            }
            ctx.layout_property(
                "/overrides",
                serde_json::to_value(&list).unwrap_or(Value::Null),
            )
        };
        vec![Effect::Request(Request::Dispatch {
            doc: ctx.doc,
            command,
            if_revision: Some(ctx.revision),
        })]
    }

    /// Pages from the page panel dropped at `at` (spec 8.2, 9).
    #[must_use]
    pub fn drop_pages(ctx: &Context<'_>, at: ScreenPoint, pages: Vec<PageId>) -> Vec<Effect> {
        let Some((panel, p)) = ctx.locate(at) else {
            return Vec::new();
        };
        let Some(scene) = ctx.scene(panel.side) else {
            return Vec::new();
        };
        let Some(ItemId::Slot(slot)) = hit(scene, p, &ctx.drawn_hit_options(panel.side)) else {
            return Vec::new();
        };
        if matches!(
            ctx.layout.generator,
            Generator::Gang { .. } | Generator::Tiling { .. }
        ) {
            return vec![Effect::Hint(Hint::AssignImpossible)];
        }
        if ctx.read_only {
            return vec![Effect::Hint(Hint::ReadOnly)];
        }
        let mut selected = ctx.selected_slots(panel.side);
        selected.retain(|k| !ctx.locked.contains(&(panel.side, ItemId::Slot(*k))));
        let targets = if selected.contains(&slot) {
            selected
        } else {
            vec![slot]
        };
        vec![Effect::Assign {
            layout: ctx.layout.id,
            sheet: ctx.sheet,
            pages,
            targets,
        }]
    }
}

/// The mark instance and its effective anchor for the mark at index `i` of the scene.
fn mark_anchor(ctx: &Context<'_>, scene: &Scene, i: usize) -> Option<(MarkId, MarkAnchor)> {
    let view = scene.marks.iter().find(|m| m.index == i)?;
    match view.origin {
        MarkOrigin::Instance { layout, id } if layout == ctx.layout.id => {
            Some((id, *ctx.mark_anchors.get(&id)?))
        }
        _ => None,
    }
}

/// Distinct values of `values` that differ by more than a hundredth of a point, ascending.
fn distinct(values: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut v: Vec<f64> = values.collect();
    v.sort_by(f64::total_cmp);
    v.dedup_by(|a, b| (*a - *b).abs() <= 0.01);
    v
}

/// The slots of the work half: all of them, except on a form for work and turn (tumble), where
/// the turned half follows the work half across the axis the sheet turns about, the paper's
/// vertical (horizontal) centre line. The work half is the one at the low x (y) side.
fn work_half(style: WorkStyle, scene: &Scene) -> Vec<&SlotView> {
    let low = |s: &SlotView| match style {
        WorkStyle::WorkAndTurn => s.trim.center().x < (scene.paper.x0 + scene.paper.x1) / 2.0,
        _ => s.trim.center().y < (scene.paper.y0 + scene.paper.y1) / 2.0,
    };
    let doubled = scene.side == Side::Front
        && matches!(style, WorkStyle::WorkAndTurn | WorkStyle::WorkAndTumble);
    scene.slots.iter().filter(|s| !doubled || low(s)).collect()
}

/// The most columns (rows) a grip drag asks for.
const MAX_GRID_COUNT: u32 = 100_000;

/// The distance from each column (row) of a grid to the next, cell size and gutter together:
/// listed per index; past the list the rotations of the rows (`turned`, repeated) say it, as
/// the generator takes the slot turned as that row is for a row without a height of its own;
/// without rotations `default` is the slot size for a column (row) that has none.
#[derive(Clone, Debug, PartialEq)]
struct Pitches {
    listed: Vec<f64>,
    turned: Vec<f64>,
    default: f64,
}

impl Pitches {
    /// Every column (row) the same.
    fn uniform(step: f64) -> Self {
        Self {
            listed: Vec::new(),
            turned: Vec::new(),
            default: step,
        }
    }

    /// The distance from column (row) `index` to the next; never below one point.
    fn at(&self, index: u32) -> f64 {
        let i = usize::try_from(index).unwrap_or(usize::MAX);
        self.listed
            .get(i)
            .copied()
            .or_else(|| {
                // `%` by the length of a list that is not empty.
                (!self.turned.is_empty()).then(|| self.turned[i % self.turned.len()])
            })
            .unwrap_or(self.default)
            .max(1.0)
    }

    /// The smallest distance there is: what keeps two columns (rows) apart when they are
    /// counted from the sheet.
    fn smallest(&self) -> f64 {
        self.listed
            .iter()
            .chain(&self.turned)
            .copied()
            .fold(self.default, f64::min)
            .max(1.0)
    }

    /// The count after the grip moved `across` points outwards: the last column (row) is added
    /// or removed once the pointer passed half of its distance, and so on for the next ones.
    fn count_after(&self, count: u32, across: f64) -> u32 {
        let mut now = count.max(1);
        let mut travelled = 0.0;
        if across >= 0.0 {
            while now < MAX_GRID_COUNT {
                let pitch = self.at(now);
                if across < travelled + pitch / 2.0 {
                    break;
                }
                travelled += pitch;
                now += 1;
            }
        } else {
            while now > 1 {
                let pitch = self.at(now - 1);
                if -across < travelled + pitch / 2.0 {
                    break;
                }
                travelled += pitch;
                now -= 1;
            }
        }
        now
    }
}

/// The drag of a grid grip: number of columns (rows) now and the distances that add one.
fn grid_drag(ctx: &Context<'_>, scene: &Scene, edge: GridEdge) -> Drag {
    let Some(form) = scene.form else {
        return Drag::Inert;
    };
    let columns = edge == GridEdge::Columns;
    // A pitched grid sets each row (column) by the pitch from the top (left) edge of the first,
    // whatever the height (width) of the cells: the top of a row and the left edge of a column
    // are the places that are a pitch apart, the bottom of a row is not (rows of different
    // heights have bottoms that are neither the pitch nor a constant apart).
    let pitched = matches!(
        &ctx.layout.generator,
        Generator::StepRepeat {
            spacing: Spacing::Pitch { .. },
            ..
        }
    );
    let coord = |s: &SlotView| match (columns, pitched) {
        (true, _) => s.trim.x0,
        (false, true) => s.trim.y1,
        (false, false) => s.trim.y0,
    };
    // The generator counts the work half only; the turned half of a doubled form is no part
    // of its columns and rows.
    let half = work_half(ctx.layout.sheet.work_style, scene);
    // Slots with an override of their own (shifted, turned) say nothing about the grid: the
    // pitch and the size come from the slots the generator placed alone.
    let plain: Vec<&SlotView> = half.iter().copied().filter(|s| !s.is_override).collect();
    let seen = distinct(plain.iter().map(|s| coord(s)));
    let size = plain
        .first()
        .copied()
        .or(half.first().copied())
        .map_or(0.0, |s| {
            if columns {
                s.trim.width()
            } else {
                s.trim.height()
            }
        });
    let gutter = |pt: f64| size + pt;
    let (fixed, step) = match &ctx.layout.generator {
        Generator::StepRepeat {
            rows,
            cols,
            spacing,
            ..
        } => {
            let count = if columns { *cols } else { *rows };
            let step = match spacing {
                Spacing::Gutters { h, v } => gutter(if columns { h.to_pt() } else { v.to_pt() }),
                Spacing::Pitch { x, y, .. } => {
                    if columns {
                        x.to_pt()
                    } else {
                        y.to_pt()
                    }
                }
            };
            (
                match count {
                    Count::Fixed(n) => Some(n),
                    Count::Auto => None,
                },
                step,
            )
        }
        Generator::CutStack { rows, cols, .. } | Generator::NUpSequential { rows, cols, .. } => {
            let gap = if columns {
                ctx.layout.gutters.between_columns
            } else {
                ctx.layout.gutters.between_rows
            };
            (
                Some(if columns { *cols } else { *rows }),
                gutter(gap.to_pt()),
            )
        }
        _ => return Drag::Inert,
    };
    // With two or more columns (rows) the real pitch is on the sheet, except for a pitched grid,
    // where the pitch is the one that was set (the slots say it only when the cells are alike).
    let step = match seen.as_slice() {
        [a, b, ..] if !pitched => b - a,
        _ => step,
    };
    if step <= 0.0 {
        return Drag::Inert;
    }
    let mut pitches = Pitches::uniform(step);
    // Columns (rows) of their own width (height) have a pitch each: the first two coordinates
    // say nothing about the others. The generator takes the gutter and the slot size, turned
    // as the slots are, for a column (row) that has none.
    if let Generator::StepRepeat {
        slot_size,
        rotation,
        rows: row_count,
        spacing: Spacing::Gutters { h, v },
        col_widths,
        row_heights,
        ..
    } = &ctx.layout.generator
    {
        let (list, gap) = if columns {
            (col_widths, h.to_pt())
        } else {
            (row_heights, v.to_pt())
        };
        let slot = Size::new(slot_size.w.to_pt(), slot_size.h.to_pt());
        let across = |turn: Quadrant| {
            let s = turn.rotate_size(slot);
            gap + if columns { s.w } else { s.h }
        };
        let listed: Vec<f64> = list
            .iter()
            .flat_map(|sizes| sizes.iter())
            .map(|size| size.to_pt() + gap)
            .collect();
        let first = plain.first().copied().or(half.first().copied());
        match rotation {
            // Each row is turned as the list says, and a row without a height of its own is as
            // high as the slot turned that way: the rows are not one pitch apart.
            SlotRotation::PerRow { rotations } if !columns => {
                let mut turned: Vec<f64> = rotations.iter().map(|t| across(*t)).collect();
                if turned.is_empty() {
                    turned.push(across(Quadrant::R0));
                }
                pitches = Pitches {
                    listed,
                    turned,
                    default: step,
                };
            }
            // Rows turned in turn are of different widths too, and the sheet is as wide as its
            // widest row: a column more adds the width of the widest row that is there. The
            // first two coordinates are those of different rows and say nothing.
            SlotRotation::PerRow { rotations } if columns => {
                let used = match row_count {
                    Count::Fixed(n) => usize::try_from((*n).max(1)).unwrap_or(usize::MAX),
                    Count::Auto => usize::MAX,
                };
                let widest = rotations
                    .iter()
                    .take(used)
                    .map(|t| across(*t))
                    .reduce(f64::max)
                    .unwrap_or_else(|| across(Quadrant::R0));
                pitches = Pitches {
                    listed,
                    turned: Vec::new(),
                    default: widest,
                };
            }
            _ => {
                if let (Some(_), Some(first)) = (list, first) {
                    let turn = match rotation {
                        SlotRotation::Fixed { rotation } => *rotation,
                        _ => first.head,
                    };
                    pitches = Pitches {
                        listed,
                        turned: Vec::new(),
                        default: across(turn),
                    };
                }
            }
        }
    }
    // Automatic count: the columns (rows) the slots stand in, an override that only shifts a
    // slot a little does not make a column of its own. A hidden slot is not on the sheet, so
    // with one the columns (rows) that are all hidden cannot be counted: the grip then leaves
    // the count alone (set it in the layout).
    if fixed.is_none() && ctx.layout.overrides.iter().any(|o| o.hidden) {
        return Drag::Inert;
    }
    // Two columns (rows) are apart by at least the smallest pitch: rows of different heights
    // must not be taken for one.
    let floor = pitches.smallest();
    let per_row = matches!(
        &ctx.layout.generator,
        Generator::StepRepeat {
            rotation: SlotRotation::PerRow { .. },
            ..
        }
    );
    let count = fixed
        .unwrap_or_else(|| {
            if columns && per_row {
                // Each row has as many columns as fit its own width: the grid has as many as
                // its fullest row, not as many as there are distinct places across all rows.
                return distinct(half.iter().map(|s| s.trim.y0))
                    .into_iter()
                    .map(|y| {
                        half.iter()
                            .filter(|s| (s.trim.y0 - y).abs() <= 0.01)
                            .count()
                    })
                    .max()
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(1);
            }
            let all = distinct(half.iter().map(|s| coord(s)));
            let mut n = 0_u32;
            let mut last = f64::NEG_INFINITY;
            for v in all {
                if v - last > floor / 2.0 {
                    n = n.saturating_add(1);
                    last = v;
                }
            }
            n
        })
        .max(1);
    Drag::Grid {
        edge,
        count,
        pitches,
        form,
    }
}

fn guide_targets(ctx: &Context<'_>, scene: &Scene, moving: Option<usize>) -> Targets {
    let settings = SnapSettings {
        guides: false,
        ..ctx.snap
    };
    let mut t = targets(scene, &settings, &[]);
    if ctx.snap.guides {
        let other = Scene {
            guides: scene
                .guides
                .iter()
                .filter(|g| Some(g.index) != moving)
                .copied()
                .collect(),
            ..scene.clone()
        };
        let only = SnapSettings {
            guides: true,
            slots: false,
            paper: false,
            centres: false,
            printable: false,
            ..ctx.snap
        };
        let g = targets(&other, &only, &[]);
        t.x.splice(0..0, g.x);
        t.y.splice(0..0, g.y);
    }
    t
}

fn snapped_point(ctx: &Context<'_>, targets: &Targets, p: Point, mods: Modifiers) -> Point {
    if mods.ctrl {
        return p;
    }
    let s = snap_point(p, targets, ctx.snap.tolerance_px * ctx.px());
    Point::new(p.x + s.dx, p.y + s.dy)
}

/// The offset of the first moved slot at the start: its override, or for free montage the
/// corner of its trim (both only for rounding the move to a smooth value).
fn start_offset(overrides: &[SlotOverride], key: SlotKey, defs: &[SlotDef], manual: bool) -> Point {
    if manual {
        return usize::try_from(key.index)
            .ok()
            .and_then(|i| defs.get(i))
            .map_or(Point::new(0.0, 0.0), |d| {
                Point::new(d.trim_rect.x0.to_pt(), d.trim_rect.y0.to_pt())
            });
    }
    overrides
        .iter()
        .find(|o| o.slot == key)
        .map_or(Point::new(0.0, 0.0), |o| o.offset.to_pt())
}

/// The overrides after `added` slot definitions were appended to the `defined` ones of a manual
/// layout. On a form for work and turn (tumble) the turned half is numbered after the defined
/// slots, so appending moves it up: an override of a slot of that half goes along with its slot
/// and does not fall on a copy. `None` when no override has to move.
fn after_append(
    overrides: &[SlotOverride],
    style: WorkStyle,
    defined: usize,
    added: usize,
) -> Option<Vec<SlotOverride>> {
    let turned_half = matches!(style, WorkStyle::WorkAndTurn | WorkStyle::WorkAndTumble);
    let (Ok(defined), Ok(added)) = (u32::try_from(defined), u32::try_from(added)) else {
        return None;
    };
    if !turned_half || added == 0 {
        return None;
    }
    let moves = |o: &SlotOverride| o.slot.side == Side::Front && o.slot.index >= defined;
    if !overrides.iter().any(moves) {
        return None;
    }
    Some(
        overrides
            .iter()
            .map(|o| {
                let mut o = *o;
                if moves(&o) {
                    o.slot.index = o.slot.index.saturating_add(added);
                }
                o
            })
            .collect(),
    )
}

/// The definition of a manual slot as the sheet shows it: the override of the slot (shift,
/// replacement rotation) applied the way the engine applies it, so that a copy, which has an
/// index of its own and no override, looks the same.
pub(crate) fn shown_def(def: &SlotDef, over: Option<&SlotOverride>, unit: Unit) -> SlotDef {
    let Some(o) = over else {
        return def.clone();
    };
    let mut out = def.clone();
    let d = o.offset.to_pt();
    let mut trim = pt_rect(def.trim_rect).translate(d.x, d.y);
    let turn = match def.rotation {
        Rotation::Quadrant(q) => q,
        Rotation::Free(_) => Quadrant::R0,
    };
    if let Some(rotation) = o.rotation {
        // The slot turns about its centre and takes the page's proportions again.
        let page = turn.inverse().rotate_size(trim.size());
        let size = match rotation {
            Rotation::Quadrant(q) => q.rotate_size(page),
            Rotation::Free(_) => page,
        };
        let c = trim.center();
        trim = Rect::new(
            c.x - size.w / 2.0,
            c.y - size.h / 2.0,
            c.x + size.w / 2.0,
            c.y + size.h / 2.0,
        );
        out.rotation = rotation;
    }
    out.trim_rect = length_rect(trim, unit);
    out
}

/// A rectangle resized by a grip: the opposite side stays, Shift keeps the proportions at
/// corners, no side below [`MIN_SLOT_PT`].
#[must_use]
pub fn resize(r: Rect, handle: Handle, dx: f64, dy: f64, keep: bool) -> Rect {
    let (mut x0, mut y0, mut x1, mut y1) = (r.x0, r.y0, r.x1, r.y1);
    match handle {
        Handle::BottomLeft => (x0, y0) = (x0 + dx, y0 + dy),
        Handle::Bottom => y0 += dy,
        Handle::BottomRight => (x1, y0) = (x1 + dx, y0 + dy),
        Handle::Right => x1 += dx,
        Handle::TopRight => (x1, y1) = (x1 + dx, y1 + dy),
        Handle::Top => y1 += dy,
        Handle::TopLeft => (x0, y1) = (x0 + dx, y1 + dy),
        Handle::Left => x0 += dx,
        Handle::Rotate => {}
    }
    let corner = matches!(
        handle,
        Handle::BottomLeft | Handle::BottomRight | Handle::TopRight | Handle::TopLeft
    );
    if keep && corner && r.width() > 0.0 && r.height() > 0.0 {
        let scale = ((x1 - x0) / r.width()).max((y1 - y0) / r.height());
        let (w, h) = (r.width() * scale, r.height() * scale);
        match handle {
            Handle::BottomLeft => (x0, y0) = (x1 - w, y1 - h),
            Handle::BottomRight => (x1, y0) = (x0 + w, y1 - h),
            Handle::TopRight => (x1, y1) = (x0 + w, y0 + h),
            _ => (x0, y1) = (x1 - w, y0 + h),
        }
    }
    // The moved side stops before the fixed one.
    let moves_left = matches!(handle, Handle::BottomLeft | Handle::TopLeft | Handle::Left);
    let moves_bottom = matches!(
        handle,
        Handle::BottomLeft | Handle::Bottom | Handle::BottomRight
    );
    if x1 - x0 < MIN_SLOT_PT {
        if moves_left {
            x0 = x1 - MIN_SLOT_PT;
        } else {
            x1 = x0 + MIN_SLOT_PT;
        }
    }
    if y1 - y0 < MIN_SLOT_PT {
        if moves_bottom {
            y0 = y1 - MIN_SLOT_PT;
        } else {
            y1 = y0 + MIN_SLOT_PT;
        }
    }
    Rect::new(x0, y0, x1, y1)
}

/// A press without drag.
fn click(
    ctx: &Context<'_>,
    panel: Panel,
    start: Point,
    drag: &Drag,
    item: Option<ItemId>,
    selected_on_press: bool,
    mods: Modifiers,
) -> Vec<Effect> {
    let mode = select_mode(mods);
    if ctx.tool == Tool::Guide
        && let Drag::Guide {
            index: None,
            orientation,
            ..
        } = drag
    {
        return crate::place::click_guide(ctx, panel, start, *orientation);
    }
    match drag {
        Drag::Zoom => {
            let mut v = *ctx.viewport;
            let at = ctx.viewport.to_screen(panel.to_world(start));
            if mods.alt {
                v.step_out(at);
            } else {
                v.step_in(at);
            }
            return vec![Effect::Viewport(v)];
        }
        Drag::Pan { .. } | Drag::Measure { .. } | Drag::Swap { .. } => return Vec::new(),
        _ => {}
    }
    if ctx.tool == Tool::Assign {
        return Vec::new();
    }
    if selected_on_press {
        return Vec::new();
    }
    match item {
        Some(ItemId::Slot(slot) | ItemId::Handle(slot, _)) => {
            // Pressed on a selected slot: a plain click makes it the only one, Ctrl takes it
            // out, Shift keeps the selection.
            match mode {
                SelectMode::Replace => vec![ctx.select(vec![ctx.slot_item(slot)], mode)],
                SelectMode::Toggle => vec![ctx.select(vec![ctx.slot_item(slot)], mode)],
                _ => Vec::new(),
            }
        }
        Some(ItemId::Mark(i)) => {
            let Some(scene) = ctx.scene(panel.side) else {
                return Vec::new();
            };
            match scene.marks.iter().find(|m| m.index == i).map(|m| &m.origin) {
                Some(MarkOrigin::Instance { layout, id }) => vec![ctx.select(
                    vec![SelectionItem::Mark {
                        layout: *layout,
                        id: *id,
                    }],
                    mode,
                )],
                _ => Vec::new(),
            }
        }
        Some(ItemId::Sheet) | None if mode == SelectMode::Replace => {
            vec![ctx.select(Vec::new(), SelectMode::Replace)]
        }
        _ => Vec::new(),
    }
}

/// The end of a drag that opened no transaction.
fn finish(
    ctx: &Context<'_>,
    panel: Panel,
    start: Point,
    end: Point,
    drag: &Drag,
    _mods: Modifiers,
) -> Vec<Effect> {
    let mut out = vec![Effect::Preview(Preview::Clear)];
    match drag {
        Drag::RubberBand { mode } => {
            let rect = Rect::new(
                start.x.min(end.x),
                start.y.min(end.y),
                start.x.max(end.x),
                start.y.max(end.y),
            );
            let slots = ctx
                .scene(panel.side)
                .map(|s| touched_slots(s, rect, &ctx.hit_options(panel.side).locked))
                .unwrap_or_default();
            if !(slots.is_empty() && *mode != SelectMode::Replace) {
                out.push(ctx.select(slots.into_iter().map(|k| ctx.slot_item(k)).collect(), *mode));
            }
        }
        Drag::Zoom => {
            let (a, b) = (panel.to_world(start), panel.to_world(end));
            let rect = Rect::new(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y));
            let mut v = *ctx.viewport;
            v.fit(rect, ZOOM_RECT_MARGIN_PX);
            out.push(Effect::Viewport(v));
        }
        Drag::Measure { .. } => {
            // The measurement stays on screen until the next gesture.
            out.clear();
        }
        Drag::Swap { slot } => {
            if let Some(scene) = ctx.scene(panel.side)
                && let Some(ItemId::Slot(b)) = hit(scene, end, &ctx.drawn_hit_options(panel.side))
                && b != *slot
            {
                if matches!(
                    ctx.layout.generator,
                    Generator::Gang { .. } | Generator::Tiling { .. }
                ) {
                    out.push(Effect::Hint(Hint::AssignImpossible));
                } else if ctx.read_only {
                    out.push(Effect::Hint(Hint::ReadOnly));
                } else {
                    out.push(Effect::Swap {
                        layout: ctx.layout.id,
                        sheet: ctx.sheet,
                        a: *slot,
                        b,
                    });
                }
            }
        }
        _ => {}
    }
    out
}
