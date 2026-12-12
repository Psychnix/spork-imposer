// SPDX-License-Identifier: GPL-3.0-or-later

//! The keyboard and the accessibility tree of the surface (spec `canvas.md` 14, test 17).
//!
//! The surface is one group named after the sheet. Below it lies one group per side that is
//! shown, with one node for each slot and for each mark, and a last group with the dimensions
//! that can be typed into. The nodes are focusable but sense nothing: a click still reaches the
//! surface, while `Tab` and `Shift+Tab` walk the nodes in the order of the spec (the slots in
//! the order of their numbers, then the marks, then the dimensions). With a node in focus,
//! `Space` selects it (`Shift` adds, `Ctrl` toggles), the arrow keys move the selection the way
//! the core does ([`spork_canvas::gesture::Gesture::key`]), `Enter` opens a dimension for
//! typing, and `Shift+F10` or the menu key opens the context menu of the item.
//!
//! The nodes are made from what the frame holds anyway; the texts of a node are made only when
//! a screen reader asks for the tree, so a frame without one pays for the focus order only.

use egui::accesskit::Role;
use egui::{
    Event, EventFilter, FocusDirection, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder,
    Vec2,
};
use spork_canvas::dimension::Kind;
use spork_canvas::gesture::{self, Context, Effect, Key, Modifiers};
use spork_canvas::hit::ItemId;
use spork_canvas::{Panel, ScreenPoint, Viewport};
use spork_geom::{Point, Side};
use spork_model::imposed::{MarkOrigin, Surface};
use spork_model::layout::SlotKey;
use spork_session::{Request, SelectionItem, ViewChange};

use super::card::{self, Facts};
use super::dimensions::{self, Label, style_of};
use super::gestures::{Frame, Input, Secondary, modifiers};
use super::header;
use super::pages::Pages;
use super::scenes::{Loaded, Scenes};
use super::surface::Env;

/// How much room is kept around a node that is brought into view, in pixels.
const REVEAL_MARGIN: f32 = 24.0;

/// How far the ring of the focus lies outside a node, in pixels.
const RING_GAP: f32 = 2.0;

/// What a node of the tree stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Node {
    /// A slot of a side.
    Slot(Side, SlotKey),
    /// A mark of a side, by its index in `surface.marks`.
    Mark(Side, usize),
    /// A dimension of a side that can be typed into.
    Dimension(Side, Kind),
}

/// One node as the last frame made it.
#[derive(Clone, Copy, Debug)]
struct Entry {
    id: Id,
    node: Node,
    /// Where it lies on the screen.
    rect: Rect,
    /// A point on it, where a context menu of the item opens.
    point: Pos2,
}

/// The nodes of a window, as the last frame made them: the keys of the next frame read them.
#[derive(Debug, Default)]
pub struct State {
    entries: Vec<Entry>,
    /// The surface itself, which has the focus after a click.
    surface: Option<Id>,
    /// The widget whose focus was last taken care of (to bring a node into view once).
    seen: Option<Id>,
}

/// What the keys of a frame ask for.
#[derive(Debug, Default)]
pub(super) struct Typed {
    /// Selecting the item in focus.
    pub effects: Vec<Effect>,
    /// The arrow keys, which move the selection.
    pub arrows: Vec<(Key, Modifiers)>,
    /// A dimension to type into.
    pub edit: Option<(Side, Kind)>,
    /// How far the view moves to bring the node that got the focus onto the surface.
    pub reveal: Vec2,
}

impl State {
    /// Forgets the nodes (the surface does not show a sheet).
    pub fn clear(&mut self) {
        self.entries.clear();
        self.surface = None;
        self.seen = None;
    }

    /// The kind of node that has the focus, if one has.
    #[must_use]
    pub fn focused(&self, ctx: &egui::Context) -> Option<Node> {
        let id = ctx.memory(egui::Memory::focused)?;
        self.entries.iter().find(|e| e.id == id).map(|e| e.node)
    }

    /// Whether `id` is the surface or one of its nodes.
    #[must_use]
    pub fn owns(&self, id: Id) -> bool {
        self.surface == Some(id) || self.entries.iter().any(|e| e.id == id)
    }

    /// Whether the surface itself has the focus (after a click on it). It takes no text: the keys
    /// of the commands work then, the space bar is the hand. A node of the tree keeps the keys it
    /// is operated with (`Space`, `Shift+Space`, the arrows), like a field does.
    #[must_use]
    pub fn surface_focused(&self, ctx: &egui::Context) -> bool {
        self.surface.is_some() && ctx.memory(egui::Memory::focused) == self.surface
    }

    /// Reads the keys of the frame while the surface or one of its nodes has the focus.
    pub(super) fn keys(&mut self, f: &Frame<'_>, ctx: &Context<'_>, input: &mut Input) -> Typed {
        let mut typed = Typed::default();
        let egui_ctx = f.ui.ctx();
        let Some(focus) = egui_ctx.memory(egui::Memory::focused) else {
            self.seen = None;
            return typed;
        };
        let entry = self.entries.iter().find(|e| e.id == focus).copied();
        if entry.is_none() && self.surface != Some(focus) {
            self.seen = None;
            return typed;
        }
        // The arrow keys are ours while the surface or a node has the focus; `Tab` still moves on.
        egui_ctx.memory_mut(|m| {
            m.set_focus_lock_filter(
                focus,
                EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    tab: false,
                    escape: false,
                },
            );
        });
        if self.seen != Some(focus) {
            self.seen = Some(focus);
            if let Some(entry) = entry {
                typed.reveal = reveal(entry.rect, f.area);
            }
        }
        let pressed: Vec<(egui::Key, egui::Modifiers)> = f.ui.input(|i| {
            i.events
                .iter()
                .filter_map(|event| match event {
                    Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => Some((*key, *modifiers)),
                    _ => None,
                })
                .collect()
        });
        for (key, held) in pressed {
            let mods = modifiers(held);
            match key {
                egui::Key::Space => {
                    typed
                        .effects
                        .extend(entry.and_then(|e| select(ctx, e.node, mods)));
                }
                egui::Key::ArrowLeft => typed.arrows.push((Key::Left, mods)),
                egui::Key::ArrowRight => typed.arrows.push((Key::Right, mods)),
                egui::Key::ArrowUp => typed.arrows.push((Key::Up, mods)),
                egui::Key::ArrowDown => typed.arrows.push((Key::Down, mods)),
                egui::Key::Enter => {
                    if let Some(Entry {
                        node: Node::Dimension(side, kind),
                        ..
                    }) = entry
                    {
                        typed.edit = Some((side, kind));
                    }
                }
                egui::Key::Menu => input.secondary = Some(menu_at(f, entry)),
                egui::Key::F10 if held.shift => input.secondary = Some(menu_at(f, entry)),
                _ => {}
            }
        }
        typed
    }

    /// Makes the nodes of the frame: they are registered after the sheet is drawn, in the order
    /// `Tab` visits them.
    pub(super) fn show(&mut self, ui: &mut Ui, t: &Tree<'_>) {
        self.entries.clear();
        self.surface = Some(t.surface);
        let egui_ctx = ui.ctx().clone();
        egui_ctx.accesskit_node_builder(t.surface, |node| {
            node.set_role(Role::Group);
            node.set_label(surface_label(t));
        });
        let selected_marks = |layout, id| {
            t.env
                .view
                .selection
                .contains(&SelectionItem::Mark { layout, id })
        };
        let facts = facts(t);
        for (panel, surface) in t.sides.iter().filter(|(panel, _)| !panel.faded) {
            let Some(scene) = t.scenes.scene(panel.side) else {
                continue;
            };
            let back = panel.side == Side::Back;
            let group = ui.new_child(
                UiBuilder::new()
                    .id_salt(("canvas-side", back))
                    .max_rect(t.area)
                    .accessibility_parent(t.surface)
                    .accessibility_role(Role::Group)
                    .accessibility_label(side_word(t.env, panel.side)),
            );
            let mut slots: Vec<_> = scene.slots.iter().collect();
            slots.sort_by_key(|slot| slot.key.index);
            for slot in slots {
                let id = t.surface.with(("slot", back, slot.key.index));
                let rect = screen_rect(panel, t.viewport, t.area.min, slot.trim);
                group.interact(rect, id, Sense::focusable_noninteractive());
                let chosen = t.selection.contains(&slot.key);
                egui_ctx.accesskit_node_builder(id, |node| {
                    node.set_role(Role::ListItem);
                    node.set_selected(chosen);
                    let placement = surface.placements.iter().find(|p| p.slot == slot.key);
                    if let Some(placement) = placement {
                        node.set_label(slot_label(t, &facts, panel.side, placement));
                        let findings = card::issue_lines(&facts, slot.key);
                        if !findings.is_empty() {
                            let text: Vec<&str> =
                                findings.iter().map(|line| line.text.as_str()).collect();
                            node.set_description(text.join("; "));
                        }
                    }
                });
                self.entries.push(Entry {
                    id,
                    node: Node::Slot(panel.side, slot.key),
                    rect,
                    point: rect.center(),
                });
            }
            for mark in scene.marks.iter().filter(|_| t.marks) {
                let id = t.surface.with(("mark", back, mark.index));
                let rect = screen_rect(panel, t.viewport, t.area.min, mark.bounds);
                // A mark that is drawn as separate pieces is hit on a piece, not between them.
                let on = mark.parts.first().copied().unwrap_or(mark.bounds);
                let point = screen_rect(panel, t.viewport, t.area.min, on).center();
                group.interact(rect, id, Sense::focusable_noninteractive());
                let chosen = matches!(&mark.origin,
                    MarkOrigin::Instance { layout, id } if selected_marks(*layout, *id));
                egui_ctx.accesskit_node_builder(id, |node| {
                    node.set_role(Role::ListItem);
                    node.set_selected(chosen);
                    if let Some(placed) = surface.marks.get(mark.index) {
                        node.set_label(mark_label(t, &facts, placed));
                    }
                });
                self.entries.push(Entry {
                    id,
                    node: Node::Mark(panel.side, mark.index),
                    rect,
                    point,
                });
            }
        }
        let editable: Vec<&Label> = t
            .labels
            .iter()
            .filter(|label| label.dimension.editable)
            .collect();
        if !editable.is_empty() {
            let group = ui.new_child(
                UiBuilder::new()
                    .id_salt("canvas-dimensions")
                    .max_rect(t.area)
                    .accessibility_parent(t.surface)
                    .accessibility_role(Role::Group)
                    .accessibility_label(t.env.texts.get("canvas-access-dimensions")),
            );
            for label in editable {
                let id = t.surface.with((
                    "dimension",
                    label.side == Side::Back,
                    format!("{:?}", label.dimension.kind),
                ));
                group.interact(label.rect, id, Sense::focusable_noninteractive());
                egui_ctx.accesskit_node_builder(id, |node| {
                    node.set_role(Role::Button);
                    node.set_label(t.env.texts.fmt(
                        "canvas-access-dimension",
                        &[
                            (
                                "name",
                                &t.env.texts.get(dimensions::caption(label.dimension.kind)),
                            ),
                            ("value", &label.text),
                        ],
                    ));
                });
                self.entries.push(Entry {
                    id,
                    node: Node::Dimension(label.side, label.dimension.kind),
                    rect: label.rect,
                    point: label.rect.center(),
                });
            }
        }
        self.ring(ui, t);
    }

    /// The ring around what has the focus. It is drawn when the focus came by the keyboard: a
    /// click does not need to be told where it clicked.
    fn ring(&self, ui: &Ui, t: &Tree<'_>) {
        let egui_ctx = ui.ctx();
        let Some((focus, via)) = egui_ctx.memory(|m| m.focused().zip(m.focused_via())) else {
            return;
        };
        if via == FocusDirection::None {
            return;
        }
        let rect = if self.surface == Some(focus) {
            t.area.shrink(RING_GAP)
        } else if let Some(entry) = self.entries.iter().find(|e| e.id == focus) {
            entry.rect.expand(RING_GAP)
        } else {
            return;
        };
        ui.painter_at(t.area).rect_stroke(
            rect,
            2.0,
            Stroke::new(2.0, t.env.tokens.accent),
            StrokeKind::Outside,
        );
    }
}

/// What the tree is made from.
#[allow(
    missing_debug_implementations,
    reason = "borrows the state of the frame"
)]
pub(super) struct Tree<'a> {
    /// What the surface reads of the application.
    pub env: &'a Env<'a>,
    /// The sheet that is shown.
    pub loaded: &'a Loaded<'a>,
    /// The sides that are shown.
    pub sides: &'a [(Panel, &'a Surface)],
    /// The scenes of the sides.
    pub scenes: &'a Scenes,
    /// The labels of the dimensions.
    pub labels: &'a [Label],
    /// The sources of the sheet.
    pub pages: &'a Pages<'a>,
    /// How the world lies on the surface.
    pub viewport: &'a Viewport,
    /// The slots that are selected on the sheet.
    pub selection: &'a [SlotKey],
    /// Whether the marks are shown. A mark that is not drawn is not hit, so it has no node.
    pub marks: bool,
    /// Where the surface is on the screen.
    pub area: Rect,
    /// The widget of the surface.
    pub surface: Id,
}

fn facts<'a>(t: &'a Tree<'a>) -> Facts<'a> {
    Facts {
        texts: t.env.texts,
        unit: spork_canvas::ruler::unit_of(t.env.settings.units),
        style: style_of(t.env.texts),
        pages: t.pages,
        issues: t.loaded.issues,
        layout: t.loaded.layout,
        sheet: t.loaded.sheet,
    }
}

/// "Sheet 3 of 12, Front, Content · Layout 1".
fn surface_label(t: &Tree<'_>) -> String {
    let texts = t.env.texts;
    let side = side_word(t.env, t.env.view.active_side);
    let list = header::sheets(t.env.store);
    let summary = list.and_then(|sheets| {
        let layout = t.env.view.active_layout?;
        sheets
            .iter()
            .find(|s| s.id.layout == layout && s.id.index == t.env.view.active_sheet)
    });
    let caption = t
        .env
        .layout_name()
        .map(|layout| header::caption(texts, &layout, summary, t.env.products()))
        .unwrap_or_default();
    match list.and_then(|sheets| header::place(sheets, t.env.view)) {
        Some(place) => texts.fmt(
            "canvas-access-surface",
            &[
                ("sheet", &place.number.to_string()),
                ("total", &place.total.to_string()),
                ("side", &side),
                ("caption", &caption),
            ],
        ),
        None => texts.fmt(
            "canvas-access-surface-unplaced",
            &[("side", &side), ("caption", &caption)],
        ),
    }
}

/// "Front" or "Back".
fn side_word(env: &Env<'_>, side: Side) -> String {
    env.texts.get(match side {
        Side::Front => "canvas-card-side-front",
        Side::Back => "canvas-card-side-back",
    })
}

/// "Slot 5, page 12, brochure.pdf page 14, sheet 3 Front": what a screen reader says of a slot.
fn slot_label(
    t: &Tree<'_>,
    facts: &Facts<'_>,
    side: Side,
    placement: &spork_model::imposed::Placement,
) -> String {
    let texts = t.env.texts;
    let mut parts = vec![texts.fmt(
        "canvas-access-slot",
        &[("slot", &(placement.slot.index + 1).to_string())],
    )];
    parts.push(match placement.folio {
        Some(folio) => texts.fmt("canvas-access-page", &[("folio", &folio.to_string())]),
        None => texts.get("canvas-access-blank"),
    });
    if let Some(page) = placement.source {
        let file = facts
            .pages
            .file_name(page.source)
            .unwrap_or_else(|| texts.get("canvas-card-source-unknown"));
        parts.push(texts.fmt(
            "canvas-access-source",
            &[
                ("file", &file),
                ("page", &(page.page_index + 1).to_string()),
            ],
        ));
    }
    let number = header::sheets(t.env.store)
        .and_then(|sheets| header::place(sheets, t.env.view))
        .map(|place| place.number);
    if let Some(number) = number {
        parts.push(texts.fmt(
            "canvas-access-sheet",
            &[
                ("sheet", &number.to_string()),
                ("side", &side_word(t.env, side)),
            ],
        ));
    }
    parts.join(", ")
}

/// "Mark: Crop marks".
fn mark_label(t: &Tree<'_>, facts: &Facts<'_>, mark: &spork_model::imposed::PlacedMark) -> String {
    match card::inline_def(facts, mark) {
        Some(def) => t
            .env
            .texts
            .fmt("canvas-access-mark", &[("name", &def.name)]),
        None => card::mark_lines(facts, mark)
            .into_iter()
            .next()
            .map(|line| line.text)
            .unwrap_or_else(|| t.env.texts.get("canvas-card-mark-plain")),
    }
}

/// A rectangle of the sheet on the screen.
fn screen_rect(panel: &Panel, viewport: &Viewport, origin: Pos2, r: spork_geom::Rect) -> Rect {
    let at = |x: f64, y: f64| {
        let s = viewport.to_screen(panel.to_world(Point::new(x, y)));
        Pos2::new(origin.x + s.x as f32, origin.y + s.y as f32)
    };
    Rect::from_two_pos(at(r.x0, r.y0), at(r.x1, r.y1))
}

/// What `Space` selects: a slot, or a mark of the layout. The other marks are not part of the
/// selection.
fn select(ctx: &Context<'_>, node: Node, mods: Modifiers) -> Option<Effect> {
    let item = match node {
        Node::Slot(_, slot) => SelectionItem::Slot {
            layout: ctx.layout.id,
            sheet: ctx.sheet,
            slot,
        },
        Node::Mark(side, index) => {
            if !ctx.marks_shown {
                return None;
            }
            let scene = ctx.scenes.iter().find(|scene| scene.side == side)?;
            match scene.marks.iter().find(|m| m.index == index)?.origin {
                MarkOrigin::Instance { layout, id } if layout == ctx.layout.id => {
                    SelectionItem::Mark { layout, id }
                }
                _ => return None,
            }
        }
        Node::Dimension(..) => return None,
    };
    Some(Effect::Request(Request::UpdateView {
        doc: ctx.doc,
        change: ViewChange::Select {
            items: vec![item],
            mode: gesture::select_mode(mods),
        },
    }))
}

/// Where the context menu of the keyboard opens: on the item in focus, else in the middle of the
/// surface. In pixels of the surface.
fn menu_at(f: &Frame<'_>, entry: Option<Entry>) -> Secondary {
    let at = entry.map_or_else(|| f.area.center(), |e| e.point);
    let at = ScreenPoint::new(
        f64::from(at.x - f.area.min.x),
        f64::from(at.y - f.area.min.y),
    );
    // A slot or mark in focus is the item of its menu, whatever lies over its middle; the point
    // only says where the menu opens. The rest (a dimension, the surface) is found by the point.
    match entry.map(|e| e.node) {
        Some(Node::Slot(side, slot)) => Secondary::Item {
            at,
            side,
            item: ItemId::Slot(slot),
        },
        Some(Node::Mark(side, index)) => Secondary::Item {
            at,
            side,
            item: ItemId::Mark(index),
        },
        _ => Secondary::Surface(at),
    }
}

/// How far the view moves for `rect` to lie on `area`: nothing when it does, else just enough,
/// with some room around it. A node larger than the surface is not moved.
fn reveal(rect: Rect, area: Rect) -> Vec2 {
    let along = |lo: f32, hi: f32, area_lo: f32, area_hi: f32| {
        if hi - lo + 2.0 * REVEAL_MARGIN > area_hi - area_lo {
            0.0
        } else if lo < area_lo {
            area_lo - lo + REVEAL_MARGIN
        } else if hi > area_hi {
            area_hi - hi - REVEAL_MARGIN
        } else {
            0.0
        }
    };
    Vec2::new(
        along(rect.min.x, rect.max.x, area.min.x, area.max.x),
        along(rect.min.y, rect.max.y, area.min.y, area.max.y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_node_on_the_surface_does_not_move_the_view() {
        let area = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(400.0, 300.0));
        let node = Rect::from_min_max(Pos2::new(100.0, 100.0), Pos2::new(160.0, 160.0));
        assert_eq!(reveal(node, area), Vec2::ZERO);
    }

    #[test]
    fn a_node_beyond_the_edge_is_brought_in_with_room_to_spare() {
        let area = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(400.0, 300.0));
        let right = Rect::from_min_max(Pos2::new(500.0, 100.0), Pos2::new(560.0, 160.0));
        let left = Rect::from_min_max(Pos2::new(-90.0, 100.0), Pos2::new(-30.0, 160.0));
        assert_eq!(
            reveal(right, area),
            Vec2::new(400.0 - 560.0 - REVEAL_MARGIN, 0.0)
        );
        assert_eq!(reveal(left, area), Vec2::new(90.0 + REVEAL_MARGIN, 0.0));
    }

    #[test]
    fn a_node_larger_than_the_surface_stays_where_it_is() {
        let area = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(400.0, 300.0));
        let wide = Rect::from_min_max(Pos2::new(-100.0, 100.0), Pos2::new(900.0, 160.0));
        assert_eq!(reveal(wide, area).x, 0.0);
    }
}
