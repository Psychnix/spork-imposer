// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork-app`: the desktop application (plan 3.5, spec `docs/specs/ui/shell.md`).
//!
//! The library holds everything that tests and the component gallery share; `main.rs` starts
//! the program. The job state lives in the session and nowhere else: every part of the
//! interface talks to it through [`session`].

pub mod automation;
pub mod backup;
pub mod canvas;
pub mod commands;
pub mod crash;
pub mod design;
pub mod diagnostics;
pub mod gallery;
pub mod help;
pub mod inspector;
pub mod instance;
pub mod logging;
pub mod panels;
pub mod platform;
pub mod render;
pub mod session;
pub mod shell;
pub mod texts;
pub mod viewer;
pub mod workers;
pub mod workspaces;
