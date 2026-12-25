// SPDX-License-Identifier: GPL-3.0-or-later

//! What the app asks the operating system: who works here, on which computer, and whether a
//! process still runs. The name of the user and of the computer go into lock files, recovery
//! files and the run marker only; they are never logged.

mod process;

pub use process::{is_running, os_version};

/// The name of this computer; empty if the system gives none.
#[must_use]
pub fn host_name() -> String {
    gethostname::gethostname().to_string_lossy().into_owned()
}

/// The login name of the user, from the one variable the system keeps it in; empty without it.
#[must_use]
pub fn user_name() -> String {
    let names: &[&str] = if cfg!(windows) {
        &["USERNAME"]
    } else {
        &["USER", "LOGNAME"]
    };
    names
        .iter()
        .filter_map(std::env::var_os)
        .find(|name| !name.is_empty())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}
