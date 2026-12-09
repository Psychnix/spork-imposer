// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork schema` and `spork hotfolder` (spec `cli` 3).

use std::path::PathBuf;

use clap::{Args, Subcommand};
use serde_json::{Value, json};
use spork_model::schema::SchemaKind;

use crate::common::{Ctx, Failure, Outcome};

/// Arguments of `spork schema`.
#[derive(Debug, Args)]
pub struct SchemaArgs {
    /// Which schema: job (default), template or asset.
    #[arg(value_name = "KIND")]
    pub kind: Option<String>,
}

/// `spork schema`.
///
/// # Errors
/// Exit code 2 for an unknown kind, and for the kinds that come with M12.
pub fn schema(ctx: &Ctx, args: &SchemaArgs) -> Result<Outcome, Failure> {
    let name = args.kind.as_deref().unwrap_or("job");
    let kind = match name {
        "job" => SchemaKind::Job,
        "template" => SchemaKind::Template,
        "asset" => SchemaKind::Asset,
        "hotfolders" | "sidecar" => {
            return Err(Failure::later(&format!("the schema `{name}`"), "M12"));
        }
        other => {
            return Err(Failure::input(format!(
                "unknown schema `{other}`; use job, template or asset"
            )));
        }
    };
    let text = kind.text();
    let mut outcome = Outcome::default();
    outcome.line(text.trim_end_matches('\n'));
    let parsed: Value = serde_json::from_str(&text)
        .map_err(|e| Failure::internal(format!("the schema is not JSON: {e}")))?;
    outcome.field("schema", parsed);
    outcome.field("schema_file", json!(kind.file_name()));
    let _ = ctx;
    Ok(outcome)
}

/// The `hotfolder` subcommands.
#[derive(Debug, Subcommand)]
pub enum HotfolderCommand {
    /// Run the hotfolder service on a configuration file.
    Run {
        /// The hotfolders.toml.
        #[arg(value_name = "FILE")]
        file: PathBuf,
    },
}

/// `spork hotfolder …`.
///
/// # Errors
/// Always exit code 2: the service comes with M12.
pub fn hotfolder(ctx: &Ctx, command: &HotfolderCommand) -> Result<Outcome, Failure> {
    let _ = (ctx, command);
    Err(Failure::later("the hotfolder service", "M12"))
}
