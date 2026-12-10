// SPDX-License-Identifier: GPL-3.0-or-later

//! The panels of the shell (spec `shell.md` 3; one folder per panel). The registry names all of
//! them ([`registry`]); the tasks panel belongs to M7, the others come with M9, M10 and M12 and
//! show a note until then.

pub mod registry;
pub mod tasks;

pub use registry::{ALL, PanelId, Zone};
