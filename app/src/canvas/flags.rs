// SPDX-License-Identifier: GPL-3.0-or-later

//! What the user hid or locked in a document (spec `ui/panels-core` 6.4). The two sets belong to
//! the app, not to the job: they live in `workspace-state/<job-id>.json`, make no history step
//! and change nothing of the engine or the output. The structure panel sets them; the canvas
//! follows them: a hidden slot or mark is drawn at 15 % opacity, a locked one is not hit and not
//! dragged. A flag on a layout or on a side of a sheet holds for everything on it.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use spork_canvas::Scene;
use spork_canvas::hit::ItemId;
use spork_geom::Side;
use spork_model::imposed::MarkOrigin;
use spork_model::layout::SlotKey;
use spork_model::{LayoutId, MarkId};
use spork_session::DocId;

/// How strongly a hidden slot or mark is drawn (spec 6.4).
pub const HIDDEN_ALPHA: f32 = 0.15;

/// What a flag can be set on.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Item {
    /// A layout, with all its sheets and marks.
    Layout {
        /// Layout.
        layout: LayoutId,
    },
    /// One side of a sheet.
    Side {
        /// Layout.
        layout: LayoutId,
        /// Sheet index in the layout.
        sheet: u32,
        /// Side.
        side: Side,
    },
    /// A slot of a sheet.
    Slot {
        /// Layout.
        layout: LayoutId,
        /// Sheet index in the layout.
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

/// The two flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    /// Drawn at 15 % opacity.
    Hidden,
    /// Not hit and not dragged on the canvas.
    Locked,
}

/// The hidden and the locked items of one document.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Flags {
    #[serde(default)]
    hidden: BTreeSet<Item>,
    #[serde(default)]
    locked: BTreeSet<Item>,
}

/// A change of one flag, as the structure panel asks for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    /// The document.
    pub doc: DocId,
    /// Which flag.
    pub flag: Flag,
    /// On what.
    pub item: Item,
    /// Set or cleared.
    pub on: bool,
}

static NONE: Flags = Flags::new();

impl Flags {
    /// No item is hidden or locked.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            hidden: BTreeSet::new(),
            locked: BTreeSet::new(),
        }
    }

    /// The flags of a document that has none.
    #[must_use]
    pub fn none() -> &'static Self {
        &NONE
    }

    /// Whether nothing is hidden or locked.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.hidden.is_empty() && self.locked.is_empty()
    }

    fn of(&self, flag: Flag) -> &BTreeSet<Item> {
        match flag {
            Flag::Hidden => &self.hidden,
            Flag::Locked => &self.locked,
        }
    }

    /// Whether the flag is set on exactly this item.
    #[must_use]
    pub fn is_set(&self, flag: Flag, item: &Item) -> bool {
        self.of(flag).contains(item)
    }

    /// Whether the flag holds for the item: set on it, or on the layout or the side of the sheet
    /// it belongs to.
    #[must_use]
    pub fn applies(&self, flag: Flag, item: &Item) -> bool {
        if self.of(flag).is_empty() {
            return false;
        }
        if self.is_set(flag, item) {
            return true;
        }
        match *item {
            Item::Layout { .. } => false,
            Item::Side { layout, .. } | Item::Mark { layout, .. } => {
                self.is_set(flag, &Item::Layout { layout })
            }
            Item::Slot {
                layout,
                sheet,
                slot,
            } => {
                self.is_set(flag, &Item::Layout { layout })
                    || self.is_set(
                        flag,
                        &Item::Side {
                            layout,
                            sheet,
                            side: slot.side,
                        },
                    )
            }
        }
    }

    /// Sets or clears the flag on an item; whether anything changed.
    pub fn set(&mut self, flag: Flag, item: Item, on: bool) -> bool {
        let set = match flag {
            Flag::Hidden => &mut self.hidden,
            Flag::Locked => &mut self.locked,
        };
        if on {
            set.insert(item)
        } else {
            set.remove(&item)
        }
    }

    /// The slots and marks of each side shown that the flag holds for.
    #[must_use]
    pub fn by_side(
        &self,
        flag: Flag,
        layout: LayoutId,
        sheet: u32,
        scenes: &[Scene],
    ) -> BTreeMap<Side, BTreeSet<ItemId>> {
        scenes
            .iter()
            .map(|scene| (scene.side, self.in_scene(flag, layout, sheet, scene)))
            .filter(|(_, found)| !found.is_empty())
            .collect()
    }

    /// The slots and marks of one side of a sheet the flag holds for: the slots by key and the
    /// marks by their index on the surface.
    #[must_use]
    pub fn in_scene(
        &self,
        flag: Flag,
        layout: LayoutId,
        sheet: u32,
        scene: &Scene,
    ) -> BTreeSet<ItemId> {
        let mut found = BTreeSet::new();
        if self.of(flag).is_empty() {
            return found;
        }
        let whole = self.is_set(flag, &Item::Layout { layout })
            || self.is_set(
                flag,
                &Item::Side {
                    layout,
                    sheet,
                    side: scene.side,
                },
            );
        for slot in &scene.slots {
            let item = Item::Slot {
                layout,
                sheet,
                slot: slot.key,
            };
            if whole || self.is_set(flag, &item) {
                found.insert(ItemId::Slot(slot.key));
            }
        }
        for mark in &scene.marks {
            let own = match &mark.origin {
                MarkOrigin::Instance { layout, id } => self.is_set(
                    flag,
                    &Item::Mark {
                        layout: *layout,
                        id: *id,
                    },
                ),
                _ => false,
            };
            if whole || own {
                found.insert(ItemId::Mark(mark.index));
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(n: u128) -> LayoutId {
        LayoutId::from(uuid::Uuid::from_u128(n))
    }

    fn slot(index: u32, side: Side) -> SlotKey {
        SlotKey { side, index }
    }

    #[test]
    fn a_flag_on_a_layout_or_a_side_holds_for_what_lies_on_it() {
        let mut flags = Flags::new();
        let (a, b) = (layout(1), layout(2));
        let on = |layout, sheet, slot| Item::Slot {
            layout,
            sheet,
            slot,
        };
        assert!(flags.set(Flag::Locked, Item::Layout { layout: a }, true));
        assert!(!flags.set(Flag::Locked, Item::Layout { layout: a }, true));
        assert!(flags.applies(Flag::Locked, &on(a, 3, slot(0, Side::Front))));
        assert!(!flags.applies(Flag::Locked, &on(b, 3, slot(0, Side::Front))));
        // The other flag is not touched.
        assert!(!flags.applies(Flag::Hidden, &on(a, 3, slot(0, Side::Front))));
        flags.set(Flag::Locked, Item::Layout { layout: a }, false);
        assert!(flags.is_empty());
        // A side holds for its slots on that sheet only.
        flags.set(
            Flag::Hidden,
            Item::Side {
                layout: a,
                sheet: 1,
                side: Side::Back,
            },
            true,
        );
        assert!(flags.applies(Flag::Hidden, &on(a, 1, slot(2, Side::Back))));
        assert!(!flags.applies(Flag::Hidden, &on(a, 1, slot(2, Side::Front))));
        assert!(!flags.applies(Flag::Hidden, &on(a, 2, slot(2, Side::Back))));
    }

    #[test]
    fn the_flags_are_written_with_their_items_and_read_back() {
        let mut flags = Flags::new();
        flags.set(
            Flag::Hidden,
            Item::Slot {
                layout: layout(7),
                sheet: 4,
                slot: slot(5, Side::Back),
            },
            true,
        );
        flags.set(
            Flag::Locked,
            Item::Mark {
                layout: layout(7),
                id: MarkId::from(uuid::Uuid::from_u128(9)),
            },
            true,
        );
        let text = serde_json::to_string(&flags).expect("json");
        assert!(text.contains(r#""kind":"slot""#), "{text}");
        let back: Flags = serde_json::from_str(&text).expect("read");
        assert_eq!(back, flags);
        // What is missing is empty, and what is not known is not taken.
        let none: Flags = serde_json::from_str("{}").expect("empty");
        assert!(none.is_empty());
    }
}
