// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork`: command-line interface (spec `cli`). With the hidden subcommand `__worker` it is
//! also the PDF worker process of app and hotfolder service (ADR-0014).

mod auto_layout;
mod cmd;
mod common;
mod exports;
mod run;
mod worker;
mod write;

use std::process::ExitCode;

use clap::{Parser, Subcommand};

use crate::common::{Ctx, Failure, Global, Outcome, finish};

#[derive(Debug, Parser)]
#[command(
    name = "spork",
    version,
    about = "Spork Imposer command line",
    long_about = "Spork Imposer command line.\n\nExit codes: 0 success, 1 findings fail the run, 2 input cannot be used, 3 file system error, 4 internal error."
)]
struct Cli {
    #[command(flatten)]
    global: Global,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Impose a job or a template with input files and write the PDFs.
    Impose(cmd::impose::ImposeArgs),
    /// Impose without PDF output and write the exports (JDF, cut data, reports, proofs).
    ExportData(cmd::impose::ExportDataArgs),
    /// Show what the analysis finds in PDF files and images.
    Info(cmd::info::InfoArgs),
    /// Suggest layouts for PDF files.
    Suggest(cmd::suggest::SuggestArgs),
    /// Render a sheet of a job or a page of a PDF as PNG.
    Render(cmd::render::RenderArgs),
    /// Check a job or a template.
    Validate(cmd::validate::ValidateArgs),
    /// List, show and apply job templates.
    #[command(subcommand)]
    Template(cmd::template::TemplateCommand),
    /// List, import and export library assets and templates.
    #[command(subcommand)]
    Library(cmd::library::LibraryCommand),
    /// Print a JSON schema.
    Schema(cmd::misc::SchemaArgs),
    /// Hotfolder service.
    #[command(subcommand)]
    Hotfolder(cmd::misc::HotfolderCommand),
    /// Internal: run as worker process for app or service, speaking the worker protocol on
    /// stdin/stdout.
    #[command(name = "__worker", hide = true)]
    Worker {
        /// Worker kind; only `pdf` exists.
        kind: String,
    },
}

impl Command {
    fn name(&self) -> &'static str {
        match self {
            Self::Impose(_) => "impose",
            Self::ExportData(_) => "export-data",
            Self::Info(_) => "info",
            Self::Suggest(_) => "suggest",
            Self::Render(_) => "render",
            Self::Validate(_) => "validate",
            Self::Template(_) => "template",
            Self::Library(_) => "library",
            Self::Schema(_) => "schema",
            Self::Hotfolder(_) => "hotfolder",
            Self::Worker { .. } => "__worker",
        }
    }
}

fn dispatch(ctx: &Ctx, command: &Command) -> Result<Outcome, Failure> {
    match command {
        Command::Impose(args) => cmd::impose::run(ctx, args),
        Command::ExportData(args) => cmd::impose::run_export_data(ctx, args),
        Command::Info(args) => cmd::info::run(ctx, args),
        Command::Suggest(args) => cmd::suggest::run(ctx, args),
        Command::Render(args) => cmd::render::run(ctx, args),
        Command::Validate(args) => cmd::validate::run(ctx, args),
        Command::Template(command) => cmd::template::run(ctx, command),
        Command::Library(command) => cmd::library::run(ctx, command),
        Command::Schema(args) => cmd::misc::schema(ctx, args),
        Command::Hotfolder(command) => cmd::misc::hotfolder(ctx, command),
        Command::Worker { .. } => Err(Failure::internal("the worker is not a command")),
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Command::Worker { kind } = &cli.command {
        return worker::run(kind);
    }
    let name = cli.command.name();
    let ctx = match Ctx::new(cli.global.clone(), name) {
        Ok(ctx) => ctx,
        Err(failure) => {
            eprintln!("spork {name}: {}", failure.message);
            return ExitCode::from(failure.code);
        }
    };
    let result = dispatch(&ctx, &cli.command);
    ExitCode::from(finish(&ctx, &result))
}

#[cfg(test)]
mod tests {
    use clap::Parser;
    use spork_session::DataExport;

    use super::{Cli, Command};

    /// Every flag the session passes for a data export is one the command line knows.
    #[test]
    fn every_data_export_flag_parses() {
        for export in DataExport::ALL {
            let cli = Cli::try_parse_from(["spork", "export-data", "job.spork", export.flag()])
                .unwrap_or_else(|e| panic!("{export:?} ({}): {e}", export.flag()));
            let Command::ExportData(args) = cli.command else {
                panic!("not export-data");
            };
            assert_eq!(args.flags.kinds().len(), 1, "{export:?}");
        }
    }

    #[test]
    fn the_registration_test_flags_parse() {
        let cli = Cli::try_parse_from([
            "spork",
            "export-data",
            "job.spork",
            "--registration-test",
            "--layout",
            "00000000-0000-0000-0000-000000000001",
            "-o",
            "out.pdf",
        ])
        .unwrap();
        let Command::ExportData(args) = cli.command else {
            panic!("not export-data");
        };
        assert!(args.flags.registration_test);
        assert!(args.flags.layout.is_some());
    }
}
