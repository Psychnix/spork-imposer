// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork-tray`: the notification area of the hot folders (spec 11.2) as the autostart entry
//! starts it. Under Windows it is a program without a console window; `spork-hotfolderd tray`
//! does the same from a terminal.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::ExitCode;

fn main() -> ExitCode {
    match spork_hotfolderd::tray::run(None) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // Without a console under Windows nobody reads this; the exit code stays.
            eprintln!("spork-tray: {}", error.message());
            ExitCode::from(error.exit_code())
        }
    }
}
