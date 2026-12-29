// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork schema` and `spork hotfolder` (spec `cli` 3).

use std::path::PathBuf;

use clap::{Args, Subcommand};
use serde_json::{Value, json};
use spork_automation::ipc::Address;
use spork_hotfolderd::{RunError, RunOptions};
use spork_model::schema::SchemaKind;

use crate::common::{Ctx, Failure, Outcome};

/// Arguments of `spork schema`.
#[derive(Debug, Args)]
pub struct SchemaArgs {
    /// Which schema: job (default), template, asset, session, hotfolders or sidecar.
    #[arg(value_name = "KIND")]
    pub kind: Option<String>,
}

/// `spork schema`.
///
/// # Errors
/// Exit code 2 for an unknown kind.
pub fn schema(ctx: &Ctx, args: &SchemaArgs) -> Result<Outcome, Failure> {
    let name = args.kind.as_deref().unwrap_or("job");
    if name == "session" {
        return schema_outcome(&spork_session::session_schema(), "session.schema.json");
    }
    if name == "hotfolders" {
        return schema_outcome(&spork_automation::config_schema(), "hotfolders.schema.json");
    }
    if name == "sidecar" {
        return schema_outcome(&spork_automation::sidecar_schema(), "sidecar.schema.json");
    }
    let kind = match name {
        "job" => SchemaKind::Job,
        "template" => SchemaKind::Template,
        "asset" => SchemaKind::Asset,
        other => {
            return Err(Failure::input(format!(
                "unknown schema `{other}`; use job, template, asset, session, hotfolders or sidecar"
            )));
        }
    };
    let _ = ctx;
    schema_outcome(&kind.text(), kind.file_name())
}

fn schema_outcome(text: &str, file: &str) -> Result<Outcome, Failure> {
    let mut outcome = Outcome::default();
    outcome.line(text.trim_end_matches('\n'));
    let parsed: Value = serde_json::from_str(text)
        .map_err(|e| Failure::internal(format!("the schema is not JSON: {e}")))?;
    outcome.field("schema", parsed);
    outcome.field("schema_file", json!(file));
    Ok(outcome)
}

/// The `hotfolder` subcommands.
#[derive(Debug, Subcommand)]
pub enum HotfolderCommand {
    /// Run the hotfolders of a configuration file in the foreground, until Ctrl+C.
    Run {
        /// The hotfolders.toml; default: the one in the configuration folder of the user.
        #[arg(value_name = "FILE")]
        file: Option<PathBuf>,
        /// Listen at this socket or pipe instead of the address of the user.
        #[arg(long, value_name = "ADDRESS")]
        address: Option<PathBuf>,
    },
}

/// `spork hotfolder …` (spec `hotfolder` 2, 9.2): the runtime with its IPC server; the
/// library options of the command line also go to the jobs.
///
/// # Errors
/// Exit code 1 for a configuration with errors, 2 without an address, 3 when the address is
/// taken or another process owns the configuration.
pub fn hotfolder(ctx: &Ctx, command: &HotfolderCommand) -> Result<Outcome, Failure> {
    let HotfolderCommand::Run { file, address } = command;
    let config = file
        .clone()
        .or_else(|| spork_hotfolderd::default_config(false))
        .ok_or_else(|| Failure::input("the configuration folder of the user is unknown"))?;
    let address = match address {
        Some(path) => Address::new(path),
        None => Address::user()
            .ok_or_else(|| Failure::input("the address of the user is unknown; use --address"))?,
    };
    let cli = std::env::current_exe()
        .map_err(|e| Failure::internal(format!("the path of this program: {e}")))?;
    let options = RunOptions {
        config,
        service: false,
        address,
        cli,
        library_dirs: ctx.global.library_dir.clone(),
        no_user_library: ctx.global.no_user_library,
        log_to_stderr: true,
    };
    spork_hotfolderd::run(&options).map_err(|error| match error {
        RunError::Config(_) => Failure::unmet(error.message()),
        RunError::Usage(message) => Failure::input(message),
        RunError::Io(message) => Failure::io(message),
    })?;
    let mut outcome = Outcome::default();
    outcome.line("hotfolder service stopped");
    Ok(outcome)
}
