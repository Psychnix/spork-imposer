// SPDX-License-Identifier: GPL-3.0-or-later

//! `spike-slint`: the Slint prototype of the M1 toolkit spike.

use std::process::ExitCode;

use spike_core::config::Config;
use spike_core::measure;

fn main() -> ExitCode {
    measure::mark_start();
    // `--demo a,b` (screenshots only) is ours; everything else belongs to the shared parser.
    let mut demo = String::new();
    let mut args = Vec::new();
    let mut raw = std::env::args().skip(1);
    while let Some(arg) = raw.next() {
        if arg == "--demo" {
            demo = raw.next().unwrap_or_default();
        } else {
            args.push(arg);
        }
    }
    let config = match Config::parse(args) {
        Ok(config) => config,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(64);
        }
    };
    match toolkit_slint::run(config, &demo) {
        Ok(code) => ExitCode::from(code),
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
