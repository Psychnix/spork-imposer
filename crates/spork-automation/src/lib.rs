// SPDX-License-Identifier: GPL-3.0-or-later

//! Hotfolder watcher, queue, rules and sidecar files.
//!
//! This layer holds the configuration (`hotfolders.toml`), its checks, the sidecar files and the
//! file name variables of the hotfolder service (spec `hotfolder`). It reads no PDF, has no
//! user interface and uses no system time.

pub mod config;
pub mod finding;
pub mod names;
pub mod schema;
pub mod sidecar;

pub use finding::{Finding, Severity};
pub use schema::{config_schema, sidecar_schema};
