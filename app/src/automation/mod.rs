// SPDX-License-Identifier: GPL-3.0-or-later

//! The hot folder service in the app (spec `hotfolder.md` 9.2, 9.3, 11.1): the link to a
//! service or to the runtime the app runs itself, and the control of the installed service.

pub mod cli;
pub mod control;
pub mod desk;
pub mod link;
pub mod rules;
#[cfg(test)]
pub(crate) mod testing;
pub mod tray;

pub use link::{Badge, Link, Mode};
