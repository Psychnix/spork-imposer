// SPDX-License-Identifier: GPL-3.0-or-later

//! Hotfolder watcher, queue, rules and sidecar files.
//!
//! This layer holds the configuration (`hotfolders.toml`), its checks, the sidecar files, the
//! file name variables and the building blocks of the hotfolder runtime (spec `hotfolder`):
//! candidates, stability, groups, parameters, journal, owner lock, queue, retries and folder
//! watching. It reads no PDF and has no user interface. The runtime uses time only through the
//! [`Clock`] trait; the building blocks take the time from the caller.
//!
//! [`exec`] runs one attempt of a job and [`runtime`] ties everything together. [`control`]
//! answers the calls of spec 10.1 in the process and [`ipc`] carries them over a socket or pipe.

pub mod actions;
pub mod clock;
pub mod config;
pub mod control;
pub mod exec;
pub mod finding;
pub mod group;
pub mod ipc;
pub mod journal;
pub mod names;
pub mod owner;
pub mod params;
pub mod queue;
pub mod retention;
pub mod retry;
pub mod runtime;
pub mod scan;
pub mod schema;
pub mod service_log;
pub mod sidecar;
pub mod stability;
pub mod watch;
pub mod webhook;

pub use clock::{Clock, FakeClock, SystemClock};
pub use finding::{Finding, Severity};
pub use schema::{config_schema, sidecar_schema};
