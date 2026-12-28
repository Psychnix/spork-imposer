// SPDX-License-Identifier: GPL-3.0-or-later

//! `gen-schema`: writes the JSON schemas of the stored file formats to `schema/`.
//!
//! The title of each schema names the format version (`schema_version` in the files). Older
//! versions stay in the git history. `--check` compares instead of writing (CI).

use std::fs;
use std::process::ExitCode;

use spork_model::schema::SchemaKind;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Fail if a schema file is missing or out of date instead of writing it.
    #[arg(long)]
    check: bool,
}

pub fn run(args: &Args) -> ExitCode {
    let mut files: Vec<(&str, String)> = SchemaKind::ALL
        .iter()
        .map(|k| (k.file_name(), k.text()))
        .collect();
    files.push(("session.schema.json", spork_session::session_schema()));
    files.push(("hotfolders.schema.json", spork_automation::config_schema()));
    files.push(("sidecar.schema.json", spork_automation::sidecar_schema()));
    let dir = crate::workspace_root().join("schema");
    let mut stale = Vec::new();
    for (name, text) in &files {
        let path = dir.join(name);
        let current = fs::read_to_string(&path).ok();
        if current.as_deref() == Some(text.as_str()) {
            continue;
        }
        if args.check {
            stale.push(*name);
            continue;
        }
        if let Err(e) = fs::create_dir_all(&dir).and_then(|()| fs::write(&path, text)) {
            eprintln!("gen-schema: cannot write {}: {e}", path.display());
            return ExitCode::FAILURE;
        }
        println!("gen-schema: wrote schema/{name}");
    }
    if stale.is_empty() {
        if args.check {
            println!("gen-schema: {} schemas up to date", files.len());
        }
        ExitCode::SUCCESS
    } else {
        eprintln!(
            "gen-schema: out of date: {}. Run `cargo xtask gen-schema` and commit the result.",
            stale.join(", ")
        );
        ExitCode::FAILURE
    }
}
