// SPDX-License-Identifier: GPL-3.0-or-later

//! The gestures of a window (spec `canvas.md` 5 and 15, tests 6 and 7): the pointer and the
//! keys of the surface go to the state machine of the core, and what it asks for is run here.
//!
//! The core knows nothing of the toolkit. [`Input`] is what a frame read of the toolkit; the
//! [`Driver`] feeds it to the gesture and keeps what the next frame draws (the preview, the
//! hint). Requests that open or change a transaction are sent so that a refusal comes back to
//! the gesture (`stale`, `tx-open`, an invalid value): [`Refusals`] is the way back.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use egui::{CursorIcon, Event, PointerButton, Pos2, Rect, Ui};
use serde_json::{Map, Value};
use spork_canvas::gesture::{
    Button, Context, Effect, Gesture, Hint, Key, Modifiers, Preview, effective_anchor,
};
use spork_canvas::hit::ItemId;
use spork_canvas::place::{self, Reference};
use spork_canvas::ruler::{Ruler, unit_of};
use spork_canvas::{Arrangement, ScreenPoint, Viewport};
use spork_geom::{Length, Point, Side};
use spork_model::job::Binding;
use spork_model::layout::{BlockAlignment, Guide, GuideOrientation, Layout};
use spork_model::marks::{MarkAnchor, MarkDefRef};
use spork_model::{LayoutId, MarkId, Product, SlotId};
use spork_session::defaults;
use spork_session::{DocId, Request, RpcError, Slice, SliceData, Tool};

use super::Canvas;
use super::flags::Flag;
use super::header::Asks;
use super::scenes::Loaded;
use super::surface::{Env, selected_slots};
use super::window::{Align, GuideOp, ItemOp, Mode, Overlay};

/// What the session answered to the requests of a gesture that matter to it, until the next
/// frame takes it: a refusal of any request, and the acceptance of a `begin_tx`.
#[derive(Clone, Debug, Default)]
pub struct Refusals(Arc<Mutex<Vec<Answer>>>);

/// One answer of the session to a request of a gesture.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// The session refused the request.
    Refused(Box<(Request, RpcError)>),
    /// The session accepted this `begin_tx`: what the gesture sent after it may go out.
    Begun,
}

impl PartialEq for Refusals {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Refusals {
    /// Notes that `request` was refused (called when the answer arrives).
    pub fn push(&self, request: Request, error: RpcError) {
        self.note(Answer::Refused(Box::new((request, error))));
    }

    /// Notes that `request` was accepted: only the beginning of a transaction matters.
    pub fn accept(&self, request: &Request) {
        if matches!(request, Request::BeginTx { .. }) {
            self.note(Answer::Begun);
        }
    }

    fn note(&self, answer: Answer) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(answer);
    }

    pub(crate) fn take(&self) -> Vec<Answer> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// A request of a gesture whose refusal goes back to it.
#[derive(Clone, Debug, PartialEq)]
pub struct Tracked {
    /// The request.
    pub request: Request,
    /// Where a refusal is noted.
    pub refusals: Refusals,
}

/// One thing the pointer did in a frame, in screen pixels of the surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pointer {
    /// A button went down.
    Press(ScreenPoint, Button),
    /// The pointer moved.
    Move(ScreenPoint),
    /// The button went up.
    Release(ScreenPoint),
    /// The window lost the focus: a button that is held may go up outside of it with no release
    /// reaching the surface, so what is running ends.
    Lost,
    /// A button went down on a ruler: the top ruler makes a horizontal, the left a vertical
    /// guide.
    Ruler(ScreenPoint, GuideOrientation),
}

/// A press of the secondary button, which asks for a context menu (spec `ui/canvas` 9). The
/// system turns `Ctrl`+click on macOS into this press, so there is no second way to read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Secondary {
    /// On the sheet or the empty space around it.
    Surface(ScreenPoint),
    /// On an item that is named (the keyboard: the slot or mark in focus), not looked for at the
    /// point; the point is where the menu opens.
    Item {
        /// Where the menu opens.
        at: ScreenPoint,
        /// The side the item is on.
        side: Side,
        /// The item.
        item: ItemId,
    },
    /// On one of the rulers.
    Ruler(ScreenPoint),
}

/// What the tool options and the guide commands asked for: the next frame does it, because only a
/// frame knows the sheet.
#[derive(Clone, Debug, PartialEq)]
pub enum Pending {
    /// A guide at this ruler coordinate (the position field of the tool Guide).
    Guide(GuideOrientation, Length),
    /// A command on all guides of the layout.
    Guides(GuideOp),
    /// A command of a context menu on the item it was opened on.
    Item(ItemOp),
}

/// What a click or a press of the tool in use makes besides selecting (spec 5.2).
#[derive(Clone, Debug, PartialEq)]
pub enum Placing {
    /// The tool places nothing.
    Nothing,
    /// A click adds a mark. The definition is missing when the text of the tool is not valid.
    Mark {
        /// The definition the new mark starts from.
        def: Option<MarkDefRef>,
        /// What the instance starts with besides its anchor.
        overrides: Map<String, Value>,
        /// The box the anchor lies in.
        reference: Reference,
        /// The id of the new mark.
        id: MarkId,
    },
    /// A press starts a guide of this direction; `Shift` turns it.
    Guide(GuideOrientation),
}

/// How far the pointer may move between press and release and still be a click, in pixels.
const CLICK_PX: f64 = 4.0;

/// What a frame read of the toolkit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Input {
    /// Presses, moves and releases in the order they happened.
    pub pointer: Vec<Pointer>,
    /// Where the pointer rests over the surface, if it does.
    pub hover: Option<ScreenPoint>,
    /// The modifier keys.
    pub mods: Modifiers,
    /// The escape key went down.
    pub escape: bool,
    /// The time of the frame in seconds.
    pub time: f64,
    /// The space bar is held and no field wants the keys: the hand tool while it is held.
    pub space: bool,
    /// The secondary button went down: the last press of the frame asks for a menu.
    pub secondary: Option<Secondary>,
}

/// The modifier keys as the core knows them (`ctrl` is `⌘` on macOS).
#[must_use]
pub fn modifiers(m: egui::Modifiers) -> Modifiers {
    Modifiers {
        shift: m.shift,
        ctrl: m.command,
        alt: m.alt,
    }
}

/// Says whether the surface of `ui` owns the pointer at a point of the screen. Something that
/// lies over it (the list of a drop-down, a window, a menu, a field) takes the pointer where it
/// is, and what happens there is not meant for the sheet.
pub(super) fn owns_pointer(ui: &Ui) -> impl Fn(Pos2) -> bool + use<> {
    let layer = ui.layer_id();
    let ctx = ui.ctx().clone();
    move |pos: Pos2| ctx.layer_id_at(pos).is_none_or(|top| top == layer)
}

impl Input {
    /// Reads the frame. `area` is the surface on the screen and `full` the surface with its
    /// rulers; a press counts only where `free` says the pointer is not over something that lies
    /// on top of it (the navigator).
    #[must_use]
    pub fn read(ui: &Ui, full: Rect, area: Rect, free: bool) -> Self {
        let at =
            |p: Pos2| ScreenPoint::new(f64::from(p.x - area.min.x), f64::from(p.y - area.min.y));
        // Something that lies over the surface (the list of a drop-down, a window) owns the
        // pointer where it is: a press there is not meant for the sheet. The release of a
        // gesture that is running is not asked for this.
        let mine = owns_pointer(ui);
        let (events, hover, mods, escape, time, space) = ui.input(|i| {
            (
                i.events.clone(),
                i.pointer.hover_pos(),
                modifiers(i.modifiers),
                i.key_pressed(egui::Key::Escape),
                i.time,
                i.key_down(egui::Key::Space),
            )
        });
        let mut pointer = Vec::new();
        let mut secondary = None;
        for event in &events {
            match event {
                Event::PointerButton {
                    pos,
                    button: PointerButton::Secondary,
                    pressed: true,
                    ..
                } if free && full.contains(*pos) && mine(*pos) => {
                    secondary = Some(if area.contains(*pos) {
                        Secondary::Surface(at(*pos))
                    } else {
                        Secondary::Ruler(at(*pos))
                    });
                }
                Event::PointerButton {
                    pos,
                    button,
                    pressed: true,
                    ..
                } if free && area.contains(*pos) && mine(*pos) => {
                    // The middle button pans the view with every tool: the surface does that
                    // for all view modes, the same way.
                    if *button == PointerButton::Primary {
                        pointer.push(Pointer::Press(at(*pos), Button::Primary));
                    }
                }
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    ..
                } if free && full.contains(*pos) && mine(*pos) => {
                    if pos.y < area.min.y && pos.x >= area.min.x {
                        pointer.push(Pointer::Ruler(at(*pos), GuideOrientation::Horizontal));
                    } else if pos.x < area.min.x && pos.y >= area.min.y {
                        pointer.push(Pointer::Ruler(at(*pos), GuideOrientation::Vertical));
                    }
                }
                // Only the button that started a gesture ends it: the middle button, which pans,
                // goes up under a drag of the primary one without ending it.
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    ..
                } => pointer.push(Pointer::Release(at(*pos))),
                Event::PointerMoved(pos) => pointer.push(Pointer::Move(at(*pos))),
                Event::WindowFocused(false) => pointer.push(Pointer::Lost),
                _ => {}
            }
        }
        Self {
            pointer,
            hover: hover
                .filter(|p| free && area.contains(*p) && mine(*p))
                .map(at),
            mods,
            escape,
            time,
            space,
            secondary,
        }
    }
}

impl Input {
    /// Takes away the presses that begin where `covers` says something lies on top of the sheet
    /// (a dimension label), and the hover there. `covers` gets points of the surface.
    pub fn block(&mut self, covers: impl Fn(ScreenPoint) -> bool) {
        self.pointer.retain(|event| match event {
            Pointer::Press(at, _) | Pointer::Ruler(at, _) => !covers(*at),
            Pointer::Move(_) | Pointer::Release(_) | Pointer::Lost => true,
        });
        if self.hover.is_some_and(covers) {
            self.hover = None;
        }
    }

    /// Takes away everything the pointer and the escape key did: something that lies on top of
    /// the sheet has the input (an editor that is open).
    pub fn block_all(&mut self) {
        self.pointer.clear();
        self.hover = None;
        self.escape = false;
        self.secondary = None;
    }
}

/// The gestures of one canvas window.
#[derive(Debug, Default)]
pub struct Driver {
    gesture: Gesture,
    refusals: Refusals,
    /// What is drawn over the sheet while the gesture runs.
    preview: Option<Preview>,
    /// What the status bar says.
    hint: Option<Hint>,
    /// The tool the running gesture started with: another one ends it.
    started_with: Option<Tool>,
    /// The layout and the sheet the running gesture started on. What it holds (the slots of that
    /// layout, the overrides of its marks) belongs to them: it ends when the window shows
    /// another, as `PageDown` makes it do under a held button.
    origin: Option<(LayoutId, u32)>,
    /// Where the pointer was when the hint was last chosen by hovering.
    hovered: Option<ScreenPoint>,
    /// The running gesture is the hand of the space bar: it goes on when the key is let go.
    temporary: bool,
    /// What the session or the situation refused, shown for a few seconds over the hover hint.
    notice: Option<(Hint, f64)>,
    /// Where a click of a tool that places something went down.
    click: Option<ScreenPoint>,
    /// The last measurement, which stays until the next one.
    measure: Option<spork_canvas::Measure>,
    /// A `begin_tx` was sent and the session has not answered yet: nothing that belongs to the
    /// transaction may go out before it has (a refused begin would let it change the job outside
    /// of any transaction, or inside somebody else's).
    awaiting_begin: bool,
    /// What the gesture asked for meanwhile, in the order it asked.
    held: Vec<Request>,
}

/// How long a notice (`stale`, a refused value, nothing to assign here) stays in the status bar.
const NOTICE_SECONDS: f64 = 4.0;

impl Driver {
    /// What is drawn over the sheet while a gesture runs.
    #[must_use]
    pub fn preview(&self) -> Option<&Preview> {
        self.preview.as_ref()
    }

    /// The hint for the status bar: a notice while it lasts, else what the pointer is over.
    #[must_use]
    pub fn hint(&self) -> Option<Hint> {
        self.notice.map(|(hint, _)| hint).or(self.hint)
    }

    /// Until when a notice is shown, to wake the frame that takes it away.
    #[must_use]
    pub fn notice_until(&self) -> Option<f64> {
        self.notice.map(|(_, until)| until)
    }

    /// The last measurement of the tool Measure.
    #[must_use]
    pub fn measure(&self) -> Option<spork_canvas::Measure> {
        self.measure
    }

    /// An arrow key of the keyboard: it moves the selection the way the core says.
    pub fn arrow(&mut self, ctx: &Context<'_>, key: Key, mods: Modifiers) -> Vec<Effect> {
        self.gesture.key(ctx, key, mods)
    }

    /// Whether a press or drag is running.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.gesture.is_active() || self.click.is_some()
    }

    /// Whether a transaction is open.
    #[must_use]
    pub fn in_transaction(&self) -> bool {
        self.gesture.in_transaction()
    }

    /// Where a refusal of a request of a gesture is noted.
    #[must_use]
    pub fn refusals(&self) -> Refusals {
        self.refusals.clone()
    }

    /// The tool the next frame works with: the one of the view, the hand while the space bar is
    /// held, and the hand until its gesture ends once it has started that way.
    #[must_use]
    pub fn effective_tool(&self, view: Tool, space: bool) -> Tool {
        if (self.is_active() && self.temporary) || (!self.is_active() && space) {
            Tool::Hand
        } else {
            view
        }
    }

    /// Feeds one frame to the gesture and returns what it asks for. `placing` is what a click of
    /// the tool in use places.
    pub fn run(&mut self, ctx: &Context<'_>, input: &Input, placing: &Placing) -> Vec<Effect> {
        let mut out = Vec::new();
        if self.notice.is_some_and(|(_, until)| input.time >= until) {
            self.notice = None;
        }
        let (released, refused) = self.settle();
        out.extend(released.into_iter().map(Effect::Request));
        for (request, error) in refused {
            out.extend(self.gesture.refused(ctx, &request, &error));
        }
        // Another tool ends the gesture that is running (core 8.1 no. 5).
        if self.started_with != Some(ctx.tool) {
            self.click = None;
            if self.gesture.is_active() {
                out.extend(self.gesture.cancel(ctx));
            }
        }
        // The view a step of the gesture changed (the hand moves it) is the one the next event of
        // the same frame works from: a pointer that reports several moves per frame pans by all
        // of them, not by the last one.
        let mut view = *ctx.viewport;
        for event in &input.pointer {
            let ctx = &Context {
                viewport: &view,
                ..*ctx
            };
            let first = out.len();
            match *event {
                Pointer::Press(at, button) => {
                    self.started_with = Some(ctx.tool);
                    self.origin = Some((ctx.layout.id, ctx.sheet));
                    self.temporary = input.space && ctx.tool == Tool::Hand;
                    self.click = None;
                    match (placing, button) {
                        (Placing::Mark { .. }, Button::Primary) => {
                            out.extend(self.gesture.cancel(ctx));
                            self.click = Some(at);
                        }
                        (Placing::Guide(orientation), Button::Primary) => {
                            let orientation = if input.mods.shift {
                                turned(*orientation)
                            } else {
                                *orientation
                            };
                            out.extend(self.gesture.press_ruler(ctx, at, orientation));
                        }
                        _ => out.extend(self.gesture.press(ctx, at, button, input.mods)),
                    }
                }
                Pointer::Move(at) if self.gesture.is_active() => {
                    out.extend(self.gesture.drag(ctx, at, input.mods));
                }
                Pointer::Release(at) if self.gesture.is_active() => {
                    out.extend(self.gesture.release(ctx, at, input.mods));
                }
                Pointer::Release(at) if self.click.is_some() => {
                    out.extend(self.release_click(ctx, at, placing));
                }
                Pointer::Ruler(at, orientation) => {
                    self.started_with = Some(ctx.tool);
                    self.origin = Some((ctx.layout.id, ctx.sheet));
                    self.click = None;
                    out.extend(self.gesture.press_ruler(ctx, at, orientation));
                }
                Pointer::Lost => {
                    self.click = None;
                    self.temporary = false;
                    out.extend(self.gesture.cancel(ctx));
                }
                Pointer::Move(_) | Pointer::Release(_) => {}
            }
            if let Some(v) = out[first..].iter().rev().find_map(|effect| match effect {
                Effect::Viewport(v) => Some(*v),
                _ => None,
            }) {
                view = v;
            }
        }
        let ctx = &Context {
            viewport: &view,
            ..*ctx
        };
        if input.escape {
            self.click = None;
            out.extend(self.gesture.key(ctx, Key::Escape, input.mods));
        }
        out.extend(self.gesture.flush(ctx));
        if !self.is_active() && input.hover != self.hovered {
            self.hovered = input.hover;
            match input.hover {
                Some(at) => out.push(Effect::Hint(Gesture::hover(ctx, at))),
                None => self.hint = None,
            }
        }
        out
    }

    /// The button of a placing tool went up: a click that did not move places the mark.
    fn release_click(
        &mut self,
        ctx: &Context<'_>,
        at: ScreenPoint,
        placing: &Placing,
    ) -> Vec<Effect> {
        let Some(from) = self.click.take() else {
            return Vec::new();
        };
        if (at.x - from.x).hypot(at.y - from.y) > CLICK_PX {
            return Vec::new();
        }
        match placing {
            Placing::Mark {
                def: Some(def),
                overrides,
                reference,
                id,
            } => place::click_mark(ctx, from, *reference, def.clone(), *id, overrides.clone()),
            Placing::Mark { def: None, .. } => vec![Effect::Hint(Hint::Failed)],
            _ => Vec::new(),
        }
    }

    /// Tells the status bar for a while why nothing happened: a refusal, or a command that was
    /// turned away before it reached a gesture.
    pub fn notify(&mut self, hint: Hint, now: f64) {
        self.notice = Some((hint, now + NOTICE_SECONDS));
    }

    /// Runs what the gesture asked for: its requests are sent in order and a refusal comes back
    /// to the gesture; the viewport is changed in place.
    pub fn apply(
        &mut self,
        effects: Vec<Effect>,
        ctx: &Context<'_>,
        now: f64,
        viewport: &mut Viewport,
        asks: &mut Asks,
    ) {
        for effect in effects {
            match effect {
                // Every request of a gesture goes out in the order it was made: a step may
                // add a mark and then select it, or end with a commit in the frame that began it.
                // A refusal of any of them is told to the gesture.
                Effect::Request(request) => self.route(request, asks),
                Effect::Viewport(v) => *viewport = v,
                Effect::Preview(Preview::Clear) => self.preview = None,
                Effect::Preview(preview) => {
                    if let Preview::Measure { measure, .. } = &preview {
                        self.measure = Some(*measure);
                    }
                    self.preview = Some(preview);
                }
                Effect::Hint(
                    hint @ (Hint::Stale | Hint::Failed | Hint::AssignImpossible | Hint::ReadOnly),
                ) => self.notify(hint, now),
                Effect::Hint(hint) => self.hint = Some(hint),
                Effect::Assign {
                    layout,
                    sheet,
                    pages,
                    targets,
                } => asks.requests.push(Request::AssignPages {
                    doc: ctx.doc,
                    layout,
                    sheet,
                    pages,
                    targets,
                    if_revision: Some(ctx.revision),
                }),
                Effect::Swap {
                    layout,
                    sheet,
                    a,
                    b,
                } => asks.requests.push(Request::SwapSlots {
                    doc: ctx.doc,
                    layout,
                    sheet,
                    a,
                    b,
                    if_revision: Some(ctx.revision),
                }),
            }
        }
    }

    /// Takes in what the session answered: the requests that were held back for an accepted
    /// begin (they go out in order; a second begin among them holds back what follows it in
    /// turn), and the refusals, which the gesture hears of. A refused begin drops what was held.
    fn settle(&mut self) -> (Vec<Request>, Vec<(Request, RpcError)>) {
        let (mut released, mut refused) = (Vec::new(), Vec::new());
        for answer in self.refusals.take() {
            match answer {
                Answer::Begun => {
                    self.awaiting_begin = false;
                    released.extend(std::mem::take(&mut self.held));
                }
                Answer::Refused(refusal) => {
                    let (request, error) = *refusal;
                    if matches!(request, Request::BeginTx { .. }) {
                        self.awaiting_begin = false;
                        self.held.clear();
                        released.clear();
                    }
                    refused.push((request, error));
                }
            }
        }
        (released, refused)
    }

    /// The sheet is not what the window shows any more (another view mode): the gesture on it
    /// ends, and the transaction it holds open is cancelled, so that a release over something
    /// else cannot leave it open and a return to the sheet cannot take the drag up again.
    pub fn abandon(&mut self, doc: DocId, asks: &mut Asks) {
        if self.gesture.in_transaction() {
            // After whatever waits for the answer to its begin, so that the order holds.
            self.route(Request::CancelTx { doc }, asks);
        }
        if self.gesture.is_active() || self.click.is_some() {
            self.gesture = Gesture::default();
            self.preview = None;
            self.started_with = None;
            self.origin = None;
            self.click = None;
            self.temporary = false;
        }
    }

    /// Whether the driver has nothing running, nothing open and nothing held back.
    #[must_use]
    pub fn is_quiet(&self) -> bool {
        !self.is_active() && !self.in_transaction() && self.is_settled()
    }

    /// Whether nothing waits for the answer to a `begin_tx` any more: no request is held back.
    #[must_use]
    pub fn is_settled(&self) -> bool {
        !self.awaiting_begin && self.held.is_empty()
    }

    /// Takes in the answers to the requests of a gesture while the sheet does not run the
    /// gestures (another view mode): what waited for the begin of a transaction goes out, so the
    /// transaction is closed or cancelled and not left open until the sheet comes back. Nothing
    /// is active then, so a refusal has no gesture to tell.
    pub fn drain(&mut self, asks: &mut Asks) {
        let (released, _) = self.settle();
        for request in released {
            self.route(request, asks);
        }
    }

    /// The window shows `shown` (the layout and the sheet of the view, whether or not they are in
    /// the store yet). A gesture that started on another one ends and its transaction is
    /// cancelled: it still holds what it took from the first, and would write it into the second.
    pub fn keep_to(&mut self, doc: DocId, shown: Option<(LayoutId, u32)>, asks: &mut Asks) {
        if self.is_active() && self.origin != shown {
            self.abandon(doc, asks);
        }
    }

    /// Sends requests that do not come from a gesture (a command on the guides of the layout)
    /// in the order of the gesture's own: after what it still waits for, and each transaction
    /// after the answer to its begin.
    pub fn send(&mut self, requests: Vec<Request>, asks: &mut Asks) {
        for request in requests {
            self.route(request, asks);
        }
    }

    /// Sends a request of a gesture, or holds it back until the session has answered the begin of
    /// the transaction it belongs to.
    fn route(&mut self, request: Request, asks: &mut Asks) {
        if self.awaiting_begin {
            self.held.push(request);
            return;
        }
        self.awaiting_begin = matches!(request, Request::BeginTx { .. });
        asks.tracked.push(Tracked {
            request,
            refusals: self.refusals.clone(),
        });
    }

    /// Forgets what a gesture left: the document or the sheet changed under it.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Where the block goes for an entry of its menu.
fn alignment(align: Align) -> BlockAlignment {
    match align {
        Align::Center => BlockAlignment::Center,
        Align::Gripper => BlockAlignment::Gripper,
        Align::SideLay => BlockAlignment::SideLay,
    }
}

/// The other direction.
fn turned(orientation: GuideOrientation) -> GuideOrientation {
    match orientation {
        GuideOrientation::Vertical => GuideOrientation::Horizontal,
        GuideOrientation::Horizontal => GuideOrientation::Vertical,
    }
}

/// What a frame of the surface hands to the gestures.
#[allow(
    missing_debug_implementations,
    reason = "borrows the state of the frame"
)]
pub(super) struct Frame<'a> {
    /// The surface of the frame.
    pub ui: &'a Ui,
    /// What the surface reads of the application.
    pub env: &'a Env<'a>,
    /// The sheet that is shown.
    pub loaded: &'a Loaded<'a>,
    /// Where the sides of the sheet lie.
    pub arrangement: &'a Arrangement,
    /// The surface with its rulers.
    pub full: Rect,
    /// The surface without them.
    pub area: Rect,
    /// The pointer is not over something that lies on top of the surface.
    pub free: bool,
}

/// The effective anchors of the marks of a layout. A mark from the library has none here: the
/// canvas does not hold its definition, so it moves in the inspector only.
#[must_use]
pub fn mark_anchors(layout: &Layout) -> BTreeMap<MarkId, MarkAnchor> {
    layout
        .marks
        .iter()
        .filter_map(|mark| match &mark.def {
            MarkDefRef::Inline { def } => {
                Some((mark.id, effective_anchor(&def.anchor, &mark.overrides)))
            }
            MarkDefRef::Library { .. } => None,
        })
        .collect()
}

/// The binding of the product the layout places, which decides which gutters move.
fn binding_of(layout: &Layout, products: &[Product]) -> Binding {
    products
        .iter()
        .find(|product| {
            product
                .parts
                .iter()
                .any(|part| layout.parts.contains(&part.id))
        })
        .map(|product| product.binding)
        .unwrap_or_default()
}

/// What a click of `tool` places, from the options of the window.
fn placing(tool: Tool, tools: &super::window::Tools) -> Placing {
    let mark = |def: Option<MarkDefRef>| Placing::Mark {
        def,
        overrides: Map::new(),
        reference: tools.reference,
        id: MarkId::from(uuid::Uuid::now_v7()),
    };
    match tool {
        Tool::Mark => mark(Some(defaults::mark(tools.mark))),
        Tool::Text => mark(defaults::text(&tools.text, tools.text_size)),
        Tool::Guide => Placing::Guide(tools.guide),
        _ => Placing::Nothing,
    }
}

/// A guide at `position` in the ruler coordinates the settings choose.
fn guide_at_ruler(
    f: &Frame<'_>,
    ctx: &Context<'_>,
    orientation: GuideOrientation,
    position: Length,
) -> Vec<Effect> {
    let ruler = Ruler::new(f.loaded.sheet, f.env.settings.ruler_origin);
    let r = position.to_pt();
    let at = ruler.to_sheet(Point::new(r, r));
    let paper = f.loaded.sheet.paper_rect;
    let from_edge = match orientation {
        GuideOrientation::Vertical => at.x - paper.x0,
        GuideOrientation::Horizontal => at.y - paper.y0,
    };
    // The sums above leave dust in the last places of a value the user typed.
    let clean = (from_edge * 1e6).round() / 1e6;
    place::add_guide(
        ctx,
        orientation,
        Length::from_pt_in(clean, unit_of(f.env.settings.units)),
    )
}

/// All guides of the layout locked (or unlocked again when all are locked) or deleted: the
/// requests for it, none if nothing would change.
fn guides_of_layout(doc: DocId, revision: u64, layout: &Layout, op: GuideOp) -> Vec<Request> {
    let mut guides: Vec<Guide> = layout.guides.clone();
    match op {
        GuideOp::Lock => {
            let lock = guides.iter().any(|g| !g.locked);
            for guide in &mut guides {
                guide.locked = lock;
            }
        }
        GuideOp::Clear => guides.clear(),
    }
    if guides == layout.guides {
        return Vec::new();
    }
    place::guide_requests(doc, revision, layout.id, &guides)
}

/// The commands on all guides of the layout that the window was asked for. They concern the
/// layout, not the sheet, so they go out in every view mode and not only where the sheet runs
/// the gestures; what else was asked for a ruler position needs the sheet and does not outlast
/// the view that shows it. A layout that is not in the store yet keeps them waiting.
pub(super) fn layout_guides(env: &Env<'_>, canvas: &mut Canvas, asks: &mut Asks, now: f64) {
    if canvas.view.mode != Mode::Sheet {
        canvas
            .pending
            .retain(|item| matches!(item, Pending::Guides(_)));
    }
    let Some(id) = env.view.active_layout else {
        return;
    };
    let Some(entry) = env.store.get(&Slice::Layout { id }) else {
        return;
    };
    let Some(SliceData::Layout { layout }) = &entry.data else {
        return;
    };
    let (ops, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut canvas.pending)
        .into_iter()
        .partition(|item| matches!(item, Pending::Guides(_)));
    canvas.pending = rest;
    for item in ops {
        if let Pending::Guides(op) = item {
            // A job that cannot change takes no command on its guides, in any view mode: the
            // gestures and `place::set_guides` refuse the same way.
            if env.read_only() {
                canvas.gestures.notify(Hint::ReadOnly, now);
                continue;
            }
            let requests = guides_of_layout(env.doc, entry.valid_at, layout, op);
            canvas.gestures.send(requests, asks);
        }
    }
}

/// The pointer on the surface of the sheet: the gestures of the tool run, what they ask for is
/// sent and the cursor follows the hint.
pub(super) fn step(f: &Frame<'_>, canvas: &mut Canvas, viewport: &mut Viewport, asks: &mut Asks) {
    if canvas.view.mode != Mode::Sheet {
        canvas.dimensions.clear();
        canvas.card.clear();
        canvas.menu.clear();
        canvas.access.clear();
        return;
    }
    let mut input = Input::read(f.ui, f.full, f.area, f.free);
    let base = f.env.view.tool;
    // The space bar is the hand while no field and no node of the tree wants it; the surface
    // itself, which a click gave the focus, does not.
    let keys_free =
        !f.ui.ctx().egui_wants_keyboard_input() || canvas.access.surface_focused(f.ui.ctx());
    let tool = canvas
        .gestures
        .effective_tool(base, input.space && keys_free);
    let frozen = *viewport;
    let anchors = mark_anchors(f.loaded.layout);
    // Ids for the copies `Alt` drags off: one per selected slot, and one for the slot the press
    // itself selects.
    let ids: Vec<SlotId> = (0..=selected_slots(f.env.view, f.loaded).len())
        .map(|_| SlotId::from(uuid::Uuid::now_v7()))
        .collect();
    let placing = placing(tool, &canvas.view.tools);
    // The tool Measure has a unit of its own; everything else reads the unit of the settings.
    let units = match tool {
        Tool::Measure => canvas
            .view
            .tools
            .measure_unit
            .unwrap_or(f.env.settings.units),
        _ => f.env.settings.units,
    };
    let pending = std::mem::take(&mut canvas.pending);
    // What the user locked is not hit (spec `ui/panels-core` 6.4).
    let locked: BTreeSet<(Side, ItemId)> = f
        .env
        .flags
        .by_side(
            Flag::Locked,
            f.loaded.layout.id,
            f.loaded.sheet.id.index,
            canvas.scenes.all(),
        )
        .into_iter()
        .flat_map(|(side, items)| items.into_iter().map(move |item| (side, item)))
        .collect();
    let ctx = Context {
        doc: f.env.doc,
        revision: f.loaded.revision(),
        layout: f.loaded.layout,
        binding: binding_of(f.loaded.layout, f.loaded.products),
        sheet: f.loaded.sheet.id.index,
        scenes: canvas.scenes.all(),
        arrangement: f.arrangement,
        viewport: &frozen,
        selection: &f.env.view.selection,
        tool,
        units,
        snap: canvas.view.snap,
        mark_anchors: &anchors,
        new_slot_ids: &ids,
        push_neighbours: canvas.view.push_neighbours,
        marks_shown: canvas.view.overlays.contains(Overlay::Marks),
        guides_shown: canvas.view.overlays.contains(Overlay::Guides),
        locked: &locked,
        read_only: f.env.read_only(),
    };
    // The dimensions lie over the sheet: they take the presses on their labels and, while one is
    // typed into, all input; what is typed goes out as one step.
    // The labels step aside while a gesture runs: it draws its own distances.
    let on = (canvas.view.overlays.contains(Overlay::Dimensions) || canvas.dimensions.wants())
        && !canvas.gestures.is_active();
    // The keys of the surface and its nodes: Space selects, the arrow keys move the selection,
    // Enter opens a dimension, and the menu key asks for the context menu (which reads the
    // input after this).
    let typed = canvas.access.keys(f, &ctx, &mut input);
    if let Some((side, kind)) = typed.edit {
        canvas.dimensions.open(side, kind);
    }
    if typed.reveal != egui::Vec2::ZERO {
        viewport.pan_by(f64::from(typed.reveal.x), f64::from(typed.reveal.y));
    }
    // The context menu takes the pointer while it is up, and selects what it was opened on. A
    // request for it under a gesture (a press of the secondary button, or the menu key) asks for
    // nothing: a menu that came up then would take the release of the gesture (`block_all`), and
    // the gesture would go on with no button held.
    if canvas.gestures.is_active() {
        input.secondary = None;
    }
    let mut effects = typed.effects;
    effects.extend(canvas.menu.frame(f, &ctx, &mut input, &canvas.view, asks));
    effects.extend(canvas.dimensions.frame(f, &ctx, on, &mut input));
    effects.extend(canvas.gestures.run(&ctx, &input, &placing));
    for (key, mods) in typed.arrows {
        effects.extend(canvas.gestures.arrow(&ctx, key, mods));
    }
    // What a panel drags over the sheet, and the files of the system: after the gestures, so
    // that their hint is the one the status bar shows.
    effects.extend(canvas.drops.frame(
        f,
        &ctx,
        &canvas.view.tools,
        canvas.gestures.is_active(),
        asks,
    ));
    for item in pending {
        effects.extend(match item {
            Pending::Guide(orientation, position) => guide_at_ruler(f, &ctx, orientation, position),
            // The commands on all guides went out before the frame (`layout_guides`).
            Pending::Guides(_) => Vec::new(),
            Pending::Item(op) => match op {
                ItemOp::LockGuide(index) => place::lock_guide(&ctx, index),
                ItemOp::DeleteGuide(index) => place::delete_guide(&ctx, index),
                ItemOp::AlignBlock(align) => place::align_block(&ctx, alignment(align)),
                ItemOp::SwapSlots => place::swap_selected(&ctx),
                ItemOp::EditValue(side, kind) => {
                    canvas.dimensions.open(side, kind);
                    Vec::new()
                }
            },
        });
    }
    canvas
        .gestures
        .apply(effects, &ctx, input.time, viewport, asks);
    // The card of what the pointer rests on; it gives way to a gesture and to the editor.
    canvas
        .card
        .frame(f, &ctx, &input, canvas.gestures.is_active());
    if input.hover.is_some() || canvas.gestures.is_active() {
        f.ui.ctx().set_cursor_icon(cursor(
            canvas.gestures.hint(),
            tool,
            canvas.gestures.is_active(),
            input.mods.alt,
        ));
    }
    if let Some(icon) = canvas.drops.cursor() {
        f.ui.ctx().set_cursor_icon(icon);
    }
    if canvas.gestures.is_active() {
        f.ui.ctx().request_repaint();
    }
    if let Some(until) = canvas.gestures.notice_until() {
        f.ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(
                (until - input.time).max(0.0),
            ));
    }
}

/// The pointer the tool and the hint ask for (spec 5.1, column "Zeiger").
fn cursor(hint: Option<Hint>, tool: Tool, active: bool, alt: bool) -> CursorIcon {
    match tool {
        Tool::Hand if active => CursorIcon::Grabbing,
        Tool::Hand => CursorIcon::Grab,
        Tool::Zoom if alt => CursorIcon::ZoomOut,
        Tool::Zoom => CursorIcon::ZoomIn,
        Tool::Measure | Tool::Mark | Tool::Guide => CursorIcon::Crosshair,
        Tool::Text => CursorIcon::Text,
        _ => match hint {
            Some(Hint::Gutter | Hint::Grid) => CursorIcon::Move,
            Some(Hint::Ruler | Hint::Guide) => CursorIcon::Crosshair,
            Some(
                Hint::GutterFixed | Hint::MarkInspector | Hint::AssignImpossible | Hint::ReadOnly,
            ) => CursorIcon::NotAllowed,
            _ => CursorIcon::Default,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use spork_session::DocId;

    #[test]
    fn refusals_are_taken_once() {
        let refusals = Refusals::default();
        let error = RpcError {
            code: "stale".into(),
            message: String::new(),
            holder: None,
            missing: None,
        };
        refusals.push(Request::CommitTx { doc: DocId(1) }, error);
        refusals.accept(&Request::BeginTx {
            doc: DocId(1),
            label: None,
            if_revision: None,
        });
        // Only the begin of a transaction is told when it is accepted.
        refusals.accept(&Request::CommitTx { doc: DocId(1) });
        assert_eq!(refusals.take().len(), 2);
        assert!(refusals.take().is_empty());
    }

    fn begin() -> Request {
        Request::BeginTx {
            doc: DocId(1),
            label: None,
            if_revision: None,
        }
    }

    fn commit() -> Request {
        Request::CommitTx { doc: DocId(1) }
    }

    fn stale() -> RpcError {
        RpcError {
            code: "stale".into(),
            message: String::new(),
            holder: None,
            missing: None,
        }
    }

    fn sent(asks: &Asks) -> Vec<Request> {
        asks.tracked.iter().map(|t| t.request.clone()).collect()
    }

    #[test]
    fn what_follows_a_begin_waits_for_its_answer() {
        let mut driver = Driver::default();
        let mut asks = Asks::default();
        driver.route(begin(), &mut asks);
        driver.route(commit(), &mut asks);
        driver.route(commit(), &mut asks);
        assert_eq!(sent(&asks), [begin()], "only the begin goes out");
        // Nothing is answered yet.
        assert_eq!(driver.settle(), (Vec::new(), Vec::new()));
        // The session accepts the begin: what waited goes out, in order.
        driver.refusals.accept(&begin());
        assert_eq!(driver.settle(), (vec![commit(), commit()], Vec::new()));
        driver.route(commit(), &mut asks);
        assert_eq!(sent(&asks), [begin(), commit()], "nothing waits any longer");
    }

    #[test]
    fn a_refused_begin_drops_what_waited_for_it() {
        let mut driver = Driver::default();
        let mut asks = Asks::default();
        driver.route(begin(), &mut asks);
        driver.route(commit(), &mut asks);
        driver.refusals.push(begin(), stale());
        let (released, refused) = driver.settle();
        assert!(released.is_empty(), "{released:?}");
        assert_eq!(refused, [(begin(), stale())]);
        // The way is free for the next gesture.
        driver.route(begin(), &mut asks);
        assert_eq!(sent(&asks), [begin(), begin()]);
    }

    #[test]
    fn a_second_begin_among_the_held_requests_holds_back_what_follows_it() {
        let mut driver = Driver::default();
        let mut asks = Asks::default();
        for request in [begin(), commit(), begin(), commit()] {
            driver.route(request, &mut asks);
        }
        driver.refusals.accept(&begin());
        let (released, _) = driver.settle();
        // The frame that takes them in sends them again, one after the other.
        for request in released {
            driver.route(request, &mut asks);
        }
        assert_eq!(sent(&asks), [begin(), commit(), begin()]);
        driver.refusals.accept(&begin());
        let (released, _) = driver.settle();
        assert_eq!(released, [commit()]);
    }

    #[test]
    fn two_handles_to_the_same_place_are_equal() {
        let a = Refusals::default();
        assert_eq!(a, a.clone());
        assert_ne!(a, Refusals::default());
    }
}
