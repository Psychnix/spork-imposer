// SPDX-License-Identifier: GPL-3.0-or-later

//! Developer automation tasks, run via `cargo xtask <command>`.

mod bundle;
mod check_deps;
mod check_headers;
mod fetch_pdfium;
mod fetch_schemas;
mod gen_examples;
mod gen_fixtures;
mod gen_help;
mod gen_schema;
mod release;

use std::process::ExitCode;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "xtask", about = "Spork Imposer developer tasks")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Verify dependency rules (ADR-0014): no PDF parsers in app or service.
    CheckDeps,
    /// Verify SPDX license headers in all source files.
    CheckHeaders,
    /// Write the example jobs with their source files (`files.md` 7.3).
    GenExamples(gen_examples::Args),
    /// Write the placeholder pages of the manual into `resources/help/`.
    GenHelp(gen_help::Args),
    /// Generate test fixtures.
    GenFixtures(gen_fixtures::Args),
    /// Generate the JSON schemas of the file formats in `schema/`.
    GenSchema(gen_schema::Args),
    /// Fetch the pinned PDFium binaries into vendor/pdfium/.
    FetchPdfium(fetch_pdfium::Args),
    /// Fetch the pinned CIP4 schemas (JDF, XJDF) into vendor/cip4-schemas/ for tests.
    FetchSchemas(fetch_schemas::Args),
    /// Build platform bundles.
    Bundle,
    /// Run the release procedure.
    Release,
}

/// Exit code used by stub subcommands.
pub const NOT_IMPLEMENTED_EXIT: u8 = 2;

/// Root of the source checkout (the directory above `xtask/`).
pub fn workspace_root() -> &'static std::path::Path {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest.parent().unwrap_or(manifest)
}

/// Prints the standard stub message and returns the stub exit code.
pub fn not_implemented(name: &str) -> ExitCode {
    eprintln!("{name}: not implemented yet (planned in M1/M13)");
    ExitCode::from(NOT_IMPLEMENTED_EXIT)
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::CheckDeps => check_deps::run(),
        Command::CheckHeaders => check_headers::run(),
        Command::GenExamples(args) => gen_examples::run(&args),
        Command::GenHelp(args) => gen_help::run(&args),
        Command::GenFixtures(args) => gen_fixtures::run(&args),
        Command::GenSchema(args) => gen_schema::run(&args),
        Command::FetchPdfium(args) => fetch_pdfium::run(&args),
        Command::FetchSchemas(args) => fetch_schemas::run(&args),
        Command::Bundle => bundle::run(),
        Command::Release => release::run(),
    }
}
