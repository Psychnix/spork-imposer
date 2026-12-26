// SPDX-License-Identifier: GPL-3.0-or-later

//! The session client of the app (plan 3.4, spec `shell.md` 13).
//!
//! [`Connection`] talks to a [`SessionClient`](spork_session::SessionClient): the real session
//! on its own thread in the program, a recording in tests and in the gallery. It never waits:
//! requests go out at once, answers and events are taken in every frame ([`Connection::pump`]).
//! What the session said ends up in [`State`], from which panels read. Panels show slices of
//! a job through the [`SliceStore`] and change a job only with commands.

mod connection;
mod state;
mod store;
mod tasks;

pub use connection::{Callback, Connection};
pub(crate) use state::PressSaved;
pub use state::{LibraryFolders, Notice, State, SuggestionPreview, TemplateRun};
pub use store::{Entry, KEEP, Need, SliceState, SliceStore};
pub use tasks::{KEEP_FINISHED, Task, TaskStatus, TaskStore};
