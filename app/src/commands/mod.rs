// SPDX-License-Identifier: GPL-3.0-or-later

//! Commands (spec `docs/specs/ui/commands.md`, `shell.md` 2.3, 7 and 8): the registry of every
//! command with its availability, the menu tree, keymaps and the command palette.

pub mod condition;
pub mod dispatch;
pub mod invocation;
pub mod keymap;
pub mod lists;
pub mod menu;
pub mod menu_bar;
pub mod menu_model;
pub mod palette;
pub mod palette_ui;
pub mod registry;
mod table;

pub use condition::{Condition, Facts, GenKind, Kind, WindowFacts};
pub use registry::{CommandSpec, Group, all, get};
