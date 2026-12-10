// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork-app`: the desktop application.
//!
//! Until the shell has a window (M7c) the walking-skeleton viewer of M4 is what starts; see
//! [`spork_app::viewer`]. `--viewer` selects it explicitly and stays valid after M7d, until the
//! application does what the viewer does (M9). `--check` belongs to the viewer: CI runs the
//! whole pipeline without a window.

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    args.retain(|a| a != "--viewer");
    spork_app::viewer::run(args)
}
