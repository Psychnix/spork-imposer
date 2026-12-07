// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork`: command-line interface. With the hidden subcommand `__worker` it is also the
//! PDF worker process of app and hotfolder service (ADR-0014).

mod worker;

use std::process::ExitCode;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "spork", version, about = "Spork Imposer command line")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Internal: run as worker process for app or service, speaking the worker protocol on
    /// stdin/stdout.
    #[command(name = "__worker", hide = true)]
    Worker {
        /// Worker kind; only `pdf` exists.
        kind: String,
    },
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Worker { kind } => worker::run(&kind),
    }
}
