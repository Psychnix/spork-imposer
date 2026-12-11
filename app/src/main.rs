// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork-app`: the desktop application.
//!
//! The shell of M7 ([`spork_app::shell`]) is what starts. The walking-skeleton viewer of M4
//! ([`spork_app::viewer`]) stays reachable with `--viewer` until the application does what the
//! viewer does (M9). It also starts for what only the viewer can do: `--check` (CI runs the
//! whole pipeline without a window) and a PDF named on the command line (the shell opens
//! jobs, not PDFs, until M9). `--shell` is accepted and means what no option means.

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let viewer = spork_app::shell::belongs_to_viewer(&args);
    args.retain(|a| a != "--viewer" && a != "--shell");
    if viewer {
        spork_app::viewer::run(args)
    } else {
        spork_app::shell::run(args)
    }
}
