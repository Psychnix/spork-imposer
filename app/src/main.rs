// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork-app`: the desktop application.
//!
//! The shell of M7 ([`spork_app::shell`]) is what starts. The walking-skeleton viewer of M4
//! ([`spork_app::viewer`]) stays reachable with `--viewer` until the application does what the
//! viewer does (M9). It also starts for `--check` (CI runs the whole pipeline without a
//! window). Every argument without `-` is a file for the shell to open (`files.md` 13).
//! `--shell` is accepted and means what no option means.

use std::process::ExitCode;

fn main() -> ExitCode {
    // A file name that is not UTF-8 must not end the program here; it then fails to open.
    let mut args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let viewer = spork_app::shell::belongs_to_viewer(&args);
    args.retain(|a| a != "--viewer" && a != "--shell");
    if viewer {
        spork_app::viewer::run(args)
    } else {
        spork_app::shell::run(args)
    }
}
