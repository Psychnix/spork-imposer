// SPDX-License-Identifier: GPL-3.0-or-later

//! The context menus over the sheet and the rulers (spec `ui/canvas` 9, test 14).
//!
//! A press of the secondary button does the hit test first (the core says what lies there and
//! selects it alone when it was not selected), then a menu with the commands of what was hit
//! comes up. The entries are the commands of the registry: their texts, keys, check marks and
//! availability are those of the menu bar, and a command that is not available is not in the
//! menu. A command that exists but is not done yet stays in, greyed, as it does in the menu
//! bar, so that the menu has its shape from the start.
//!
//! What an entry does is a call as if it were chosen in the menu bar: the canvas hands it to the
//! shell, which runs it with the rules of every command. The commands that name the item they
//! were opened on carry it in their arguments (`canvas.guide.delete { guide }`).

use egui::{Align, Layout, Popup, PopupAnchor, PopupKind, Pos2};
use serde_json::{Value, json};
use spork_canvas::dimension::Kind;
use spork_canvas::gesture::{Context, Effect};
use spork_canvas::hit::ItemId;
use spork_canvas::menu::{self, Opened};
use spork_geom::Side;
use spork_model::LayoutId;
use spork_model::layout::SlotKey;
use spork_session::SelectionItem;

use super::gestures::{Frame, Input, Secondary};
use super::header::Asks;
use super::window::{WindowView, edit_value_args};
use crate::commands::condition::{Facts, Kind as Selected, Selection};
use crate::commands::dispatch;
use crate::commands::invocation::Invocation;
use crate::commands::lists::ListSource;
use crate::commands::menu::MenuNode::{self, Entry, List, Separator, Submenu};
use crate::commands::menu_bar;
use crate::commands::menu_model::{self, Item, MenuView};
use crate::commands::registry::CommandSpec;

/// How many frames the menu waits for the view to say that its target is selected. The commands
/// that are available follow the selection, and the answer of the session takes a frame or two.
const WAIT_FRAMES: u32 = 12;

/// What the menu was opened on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// Something on the sheet.
    Item {
        /// The side of the sheet.
        side: Side,
        /// What lies there.
        item: ItemId,
        /// The dimension "edit value" opens.
        value: Option<Kind>,
        /// The block can be moved.
        movable: bool,
    },
    /// A ruler.
    Ruler,
}

#[derive(Debug)]
struct Open {
    /// Where the menu comes up, on the screen.
    at: Pos2,
    /// What it was opened on.
    target: Target,
    /// The sheet it belongs to: another one closes it.
    layout: LayoutId,
    sheet: u32,
    revision: u64,
    /// What the click selected, and how many frames the menu has waited for the view to say so.
    waiting: Option<(SelectionItem, u32)>,
    /// A new one for each time it opens, so that the toolkit forgets the old position.
    serial: u64,
    /// What the last frame showed.
    shown: Vec<Item>,
}

/// The context menu of a canvas window.
#[derive(Debug, Default)]
pub struct State {
    open: Option<Open>,
    serial: u64,
}

impl State {
    /// What the menu is open on, if it is.
    #[must_use]
    pub fn target(&self) -> Option<Target> {
        self.open.as_ref().map(|open| open.target)
    }

    /// Whether a menu is open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The lines of the menu, as the last frame showed them; none while it is not up.
    #[must_use]
    pub fn lines(&self) -> &[Item] {
        self.open.as_ref().map_or(&[], |open| &open.shown)
    }

    /// The commands of the menu in the order they are shown.
    #[must_use]
    pub fn command_ids(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        menu_model::command_ids(self.lines(), &mut out);
        out
    }

    /// Closes the menu (the surface does not show a sheet).
    pub fn clear(&mut self) {
        self.open = None;
    }

    /// Opens the menu where `secondary` went down and runs the one that is open: the sheet and
    /// the pointer belong to it while it is up. What it returns is sent with the effects of the
    /// gestures.
    pub(super) fn frame(
        &mut self,
        f: &Frame<'_>,
        ctx: &Context<'_>,
        input: &mut Input,
        window: &WindowView,
        asks: &mut Asks,
    ) -> Vec<Effect> {
        let mut effects = Vec::new();
        if let Some(secondary) = input.secondary.take() {
            let (at, opened) = match secondary {
                Secondary::Surface(at) => (at, Some(menu::open(ctx, at))),
                Secondary::Item { at, side, item } => (at, Some(menu::open_item(ctx, side, item))),
                Secondary::Ruler(at) => (at, None),
            };
            let (target, selects) = match opened {
                Some(Opened {
                    side,
                    item,
                    select,
                    effects: select_effects,
                    value,
                    movable,
                }) => {
                    effects = select_effects;
                    let target = Target::Item {
                        side,
                        item,
                        value,
                        movable,
                    };
                    (target, select)
                }
                None => (Target::Ruler, None),
            };
            self.serial += 1;
            self.open = Some(Open {
                at: f.area.min + egui::vec2(at.x as f32, at.y as f32),
                target,
                layout: ctx.layout.id,
                sheet: ctx.sheet,
                revision: ctx.revision,
                waiting: selects.map(|item| (item, 0)),
                serial: self.serial,
                shown: Vec::new(),
            });
        }
        let Some(open) = self.open.as_mut() else {
            return effects;
        };
        // The menu is about one state of one sheet: when the sheet changes under it, what it
        // offers may no longer be there.
        if open.layout != ctx.layout.id || open.sheet != ctx.sheet || open.revision != ctx.revision
        {
            self.open = None;
            return effects;
        }
        // Nothing reaches the sheet while the menu is up: the click that closes it is the
        // menu's.
        input.block_all();
        if let Some((item, frames)) = &mut open.waiting {
            if f.env.view.selection.contains(item) || *frames >= WAIT_FRAMES {
                open.waiting = None;
            } else {
                *frames += 1;
                f.ui.ctx().request_repaint();
                return effects;
            }
        }
        let lines = lines(f, ctx, open.target, window);
        if lines.is_empty() {
            self.open = None;
            return effects;
        }
        open.shown.clone_from(&lines);
        let mut chosen: Option<Invocation> = None;
        let mut up = true;
        let id = f.ui.scope_id().with(("context-menu", open.serial));
        Popup::new(
            id,
            f.ui.ctx().clone(),
            PopupAnchor::Position(open.at),
            f.ui.layer_id(),
        )
        .kind(PopupKind::Menu)
        .layout(Layout::top_down_justified(Align::Min))
        .style(egui::containers::menu::menu_style)
        .accessible_name(f.env.texts.get("canvas-menu-label"))
        .open_bool(&mut up)
        .show(|ui| menu_bar::draw(ui, &lines, &mut chosen));
        if let Some(call) = chosen {
            asks.calls.push(call);
        }
        if !up {
            self.open = None;
        }
        effects
    }
}

/// The command that stands for a reason the command exists but does not run yet.
const NOT_YET: &str = "cmd-why-not-yet";

/// The lines of the menu of `target`, with the commands that are not available left out.
fn lines(f: &Frame<'_>, ctx: &Context<'_>, target: Target, window: &WindowView) -> Vec<Item> {
    let commands = &f.env.commands;
    let texts = f.env.texts;
    // The conditions decide what is in the menu; whether the command is done yet decides only
    // whether the entry is greyed.
    let page_facts = facts_of_the_pages(commands.facts, f, ctx, target);
    let status = |spec: &CommandSpec| -> Result<(), &'static str> {
        let facts = match &page_facts {
            Some(facts) if spec.id.starts_with("pages.") => facts,
            _ => commands.facts,
        };
        spec.availability(facts).map_err(|c| c.why())?;
        if dispatch::implemented(spec.target()) {
            Ok(())
        } else {
            Err(NOT_YET)
        }
    };
    let shortcut = |spec: &CommandSpec| commands.keymap.label(spec.id, texts);
    let no_accelerator = |_: &CommandSpec| None;
    let checked = |spec: &CommandSpec| {
        dispatch::checked(spec, commands.state, Some(f.env.doc), false, window)
    };
    let source = ListSource {
        state: Some(commands.state),
        doc: Some(f.env.doc),
        ..ListSource::new(&commands.state.settings, texts)
    };
    let lists = |spec: &CommandSpec| source.items(spec.id);
    let view = MenuView {
        texts,
        status: &status,
        shortcut: &shortcut,
        accelerator: &no_accelerator,
        checked: &checked,
        items: &lists,
        skip: &[],
    };
    let build = Menu {
        f,
        ctx,
        view: &view,
    };
    let raw = match target {
        Target::Ruler => menu_model::items(RULER, &view),
        Target::Item {
            side,
            item,
            value,
            movable,
        } => match item {
            ItemId::Slot(key) | ItemId::Handle(key, _) => build.slot(side, key),
            ItemId::Mark(_) => build.mark(),
            ItemId::Guide(index) => build.guide(index),
            ItemId::Gutter(_) => build.gutter(side, value),
            ItemId::Block | ItemId::GridHandle(_) => build.block(side, value, movable),
            ItemId::Sheet => menu_model::items(SHEET, &view),
        },
    };
    prune(raw, &texts.get(NOT_YET))
}

/// The facts the commands of the pages are judged by in the menu of a slot: a slot is not a page
/// for the registry, but what these commands work on is the page in it, so the selection they
/// see is the pages of the selected slots. `None` for what is no slot.
fn facts_of_the_pages(
    facts: &Facts,
    f: &Frame<'_>,
    ctx: &Context<'_>,
    target: Target,
) -> Option<Facts> {
    let Target::Item {
        item: ItemId::Slot(_) | ItemId::Handle(..),
        ..
    } = target
    else {
        return None;
    };
    let pages = ctx
        .selection
        .iter()
        .filter_map(|item| match *item {
            SelectionItem::Slot {
                layout,
                sheet,
                slot,
            } if layout == ctx.layout.id && sheet == ctx.sheet => Some(slot),
            _ => None,
        })
        .filter(|slot| {
            let surface = match slot.side {
                Side::Front => Some(&f.loaded.sheet.front),
                Side::Back => f.loaded.sheet.back.as_ref(),
            };
            surface
                .and_then(|s| s.placements.iter().find(|p| p.slot == *slot))
                .is_some_and(|p| p.source.is_some())
        })
        .count();
    Some(Facts {
        selection: Selection::with(&[(Selected::Page, u32::try_from(pages).unwrap_or(u32::MAX))]),
        ..facts.clone()
    })
}

/// What a menu is built from.
struct Menu<'a, 'f> {
    f: &'a Frame<'f>,
    ctx: &'a Context<'a>,
    view: &'a MenuView<'a>,
}

impl Menu<'_, '_> {
    /// One command, with its own text and arguments where the entry says more than the title.
    fn command(&self, id: &'static str, text: Option<&str>, args: Option<Value>) -> Vec<Item> {
        let Some(mut item) = menu_model::entry(id, self.view) else {
            return Vec::new();
        };
        if let Some(text) = text {
            item.text = text.to_owned();
        }
        item.args = args;
        vec![Item::Command(item)]
    }

    /// The command that opens the inspector, named for what the menu is about.
    fn inspector(&self, key: &str) -> Vec<Item> {
        let text = self.f.env.texts.get(key);
        self.command(
            "window.panel",
            Some(&text),
            Some(json!({ "panel": "inspector" })),
        )
    }

    fn texts(&self) -> &crate::texts::Texts {
        self.f.env.texts
    }

    fn slot(&self, side: Side, key: SlotKey) -> Vec<Item> {
        let surface = match side {
            Side::Front => Some(&self.f.loaded.sheet.front),
            Side::Back => self.f.loaded.sheet.back.as_ref(),
        };
        let is_override = surface
            .and_then(|s| s.placements.iter().find(|p| p.slot == key))
            .is_some_and(|p| p.is_override);
        let mut out = menu_model::items(SLOT_TOP, self.view);
        if is_override {
            out.extend(self.command("sheet.reset_overrides", None, None));
        }
        out.push(Item::Separator);
        out.extend(menu_model::items(SLOT_EDIT, self.view));
        out.push(Item::Separator);
        out.extend(self.inspector("canvas-menu-properties"));
        out
    }

    fn mark(&self) -> Vec<Item> {
        let mut out = menu_model::items(MARK, self.view);
        out.push(Item::Separator);
        out.extend(self.inspector("canvas-menu-properties"));
        out
    }

    fn guide(&self, index: usize) -> Vec<Item> {
        let locked = self
            .ctx
            .layout
            .guides
            .get(index)
            .is_some_and(|guide| guide.locked);
        let args = || Some(json!({ "guide": index }));
        let lock = self.texts().get(if locked {
            "canvas-menu-guide-unlock"
        } else {
            "canvas-menu-guide-lock"
        });
        let mut out = self.command("canvas.guide.lock", Some(&lock), args());
        // A locked guide cannot be deleted: it is unlocked first.
        if !locked {
            let delete = self.texts().get("canvas-menu-guide-delete");
            out.extend(self.command("canvas.guide.delete", Some(&delete), args()));
        }
        out.push(Item::Separator);
        out.extend(menu_model::items(GUIDES, self.view));
        out
    }

    fn gutter(&self, side: Side, value: Option<Kind>) -> Vec<Item> {
        let mut out = self.edit_value(side, value);
        out.extend(self.inspector("canvas-menu-gutters-inspector"));
        out
    }

    fn block(&self, side: Side, value: Option<Kind>, movable: bool) -> Vec<Item> {
        let mut out = Vec::new();
        if movable {
            out.extend(menu_model::items(BLOCK, self.view));
            out.push(Item::Separator);
        }
        out.extend(self.edit_value(side, value));
        out.extend(self.inspector("canvas-menu-block-inspector"));
        out
    }

    /// "Edit value": the dimension the click is on, when one can be typed into.
    fn edit_value(&self, side: Side, value: Option<Kind>) -> Vec<Item> {
        let Some(args) = value.and_then(|kind| edit_value_args(side, kind)) else {
            return Vec::new();
        };
        let text = self.texts().get("canvas-menu-edit-value");
        self.command("canvas.edit_value", Some(&text), Some(args))
    }
}

/// `lines` without what is not there: commands that are not available, lists without items,
/// submenus that end up empty, and separators that stand at an end or twice in a row.
fn prune(lines: Vec<Item>, not_yet: &str) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    for line in lines {
        let line = match line {
            Item::Command(command)
                if !command.enabled && command.reason.as_deref() != Some(not_yet) =>
            {
                continue;
            }
            Item::Placeholder(_) => continue,
            Item::Submenu { title, items } => {
                let items = prune(items, not_yet);
                if items.is_empty() {
                    continue;
                }
                Item::Submenu { title, items }
            }
            other => other,
        };
        if matches!(line, Item::Separator) && matches!(out.last(), None | Some(Item::Separator)) {
            continue;
        }
        out.push(line);
    }
    while matches!(out.last(), Some(Item::Separator)) {
        out.pop();
    }
    out
}

/// The commands of the menus, in the order of the spec (`ui/canvas` 9).
const ROTATE: &[MenuNode] = &[
    Entry("pages.rotate.cw"),
    Entry("pages.rotate.ccw"),
    Entry("pages.rotate.r180"),
    Entry("pages.rotate.auto"),
];
const SCALE: &[MenuNode] = &[
    Entry("pages.scale.none"),
    Entry("pages.scale.fit"),
    Entry("pages.scale.fill"),
    Entry("pages.scale.stretch"),
    Entry("pages.scale.percent"),
];
const BLEED: &[MenuNode] = &[
    Entry("pages.bleed.mirror"),
    Entry("pages.bleed.stretch"),
    Entry("pages.bleed.scale"),
    Entry("pages.bleed.remove"),
];
const PAGES: &[MenuNode] = &[
    Submenu("menu-rotate", ROTATE),
    Submenu("menu-scale", SCALE),
    Submenu("menu-bleed", BLEED),
    Separator,
    Entry("pages.replace"),
    Entry("pages.reset_adjust"),
    Entry("pages.open_source"),
];
const SLOTS: &[MenuNode] = &[
    Entry("sheet.slots.rotate"),
    Entry("sheet.slots.swap"),
    Entry("sheet.slots.fit_to_page"),
    Entry("sheet.slots.duplicate_right"),
    Entry("sheet.slots.duplicate_below"),
];
const ALIGN: &[MenuNode] = &[
    Entry("sheet.align.left"),
    Entry("sheet.align.center_h"),
    Entry("sheet.align.right"),
    Entry("sheet.align.top"),
    Entry("sheet.align.center_v"),
    Entry("sheet.align.bottom"),
    Separator,
    Entry("sheet.align.distribute_h"),
    Entry("sheet.align.distribute_v"),
];
const SIMILAR: &[MenuNode] = &[
    Entry("edit.select_similar.same_page"),
    Entry("edit.select_similar.same_row"),
    Entry("edit.select_similar.same_column"),
    Entry("edit.select_similar.with_issues"),
    Entry("edit.select_similar.overrides"),
];
/// A slot or a grip: pages, slots, align; the reset of overrides follows when the slot is one.
const SLOT_TOP: &[MenuNode] = &[
    Submenu("menu-pages", PAGES),
    Submenu("menu-slots", SLOTS),
    Submenu("menu-align", ALIGN),
];
const SLOT_EDIT: &[MenuNode] = &[
    Submenu("menu-select-similar", SIMILAR),
    Separator,
    Entry("edit.cut"),
    Entry("edit.copy"),
    Entry("edit.duplicate"),
    Entry("edit.delete"),
];
const MARK: &[MenuNode] = &[
    Entry("edit.cut"),
    Entry("edit.copy"),
    Entry("edit.duplicate"),
    Entry("edit.delete"),
    Separator,
    Entry("marks.stacking.above"),
    Entry("marks.stacking.below"),
    Entry("marks.save_set"),
];
const GUIDES: &[MenuNode] = &[Entry("view.guides.lock"), Entry("view.guides.clear")];
const BLOCK: &[MenuNode] = &[
    Entry("canvas.block.align.center"),
    Entry("canvas.block.align.gripper"),
    Entry("canvas.block.align.side_lay"),
];
const SHEET: &[MenuNode] = &[
    Entry("edit.paste"),
    Entry("edit.select_all"),
    Separator,
    Submenu(
        "menu-work-style",
        &[
            Entry("sheet.work_style.simplex"),
            Entry("sheet.work_style.work_and_back"),
            Entry("sheet.work_style.work_and_turn"),
            Entry("sheet.work_style.work_and_tumble"),
            Entry("sheet.work_style.perfecting"),
            Entry("sheet.work_style.work_and_twist"),
        ],
    ),
    Submenu(
        "menu-sheet-format",
        &[
            List("sheet.format"),
            Separator,
            Entry("sheet.format.from_layout"),
        ],
    ),
    Entry("sheet.orientation"),
    Separator,
    Submenu(
        "menu-guides",
        &[
            Entry("view.guides.show"),
            Entry("view.guides.lock"),
            Entry("view.guides.clear"),
        ],
    ),
    Submenu(
        "menu-snap",
        &[
            Entry("view.snap.guides"),
            Entry("view.snap.slots"),
            Entry("view.snap.paper"),
            Entry("view.snap.centres"),
            Entry("view.snap.printable"),
        ],
    ),
    Submenu(
        "menu-zoom",
        &[
            Entry("view.zoom_in"),
            Entry("view.zoom_out"),
            Entry("view.zoom_fit"),
            Entry("view.zoom_100"),
            Entry("view.zoom_selection"),
        ],
    ),
];
const RULER: &[MenuNode] = &[
    Submenu(
        "menu-ruler-origin",
        &[
            Entry("view.ruler_origin.sheet_bottom_left"),
            Entry("view.ruler_origin.sheet_top_left"),
            Entry("view.ruler_origin.plate_bottom_left"),
            Entry("view.ruler_origin.plate_top_left"),
            Entry("view.ruler_origin.printable_bottom_left"),
            Entry("view.ruler_origin.printable_top_left"),
        ],
    ),
    Submenu(
        "canvas-menu-units",
        &[
            Entry("view.units.mm"),
            Entry("view.units.cm"),
            Entry("view.units.in"),
            Entry("view.units.pt"),
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::registry;

    fn ids(nodes: &[MenuNode], out: &mut Vec<&'static str>) {
        for node in nodes {
            match node {
                Entry(id) | List(id) => out.push(id),
                Submenu(_, inner) => ids(inner, out),
                Separator => {}
            }
        }
    }

    #[test]
    fn every_entry_of_the_menus_is_a_command_of_the_registry() {
        let mut all = Vec::new();
        for nodes in [SLOT_TOP, SLOT_EDIT, MARK, GUIDES, BLOCK, SHEET, RULER] {
            ids(nodes, &mut all);
        }
        for id in all {
            assert!(registry::get(id).is_some(), "{id} is no command");
        }
    }
}
