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
