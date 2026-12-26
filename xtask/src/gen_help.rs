// SPDX-License-Identifier: GPL-3.0-or-later

//! `gen-help`: the placeholder pages of the manual in `resources/help/<lang>/` until the manual
//! is written (M13). They come from the anchors of the app, so the two cannot drift apart.

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use spork_i18n::{I18n, Lang};

#[path = "../../app/src/help/anchors.rs"]
#[allow(dead_code, reason = "the app uses the rest")]
mod anchors;

/// Command line options of `gen-help`.
#[derive(Debug, clap::Args)]
pub struct Args {
    /// Output directory (default: `resources/help/`).
    #[arg(long)]
    out: Option<PathBuf>,
}

fn run_inner(args: &Args) -> Result<usize, String> {
    let out = args
        .out
        .clone()
        .unwrap_or_else(|| crate::workspace_root().join("resources").join("help"));
    let texts = I18n::new();
    let mut written = 0;
    for lang in Lang::ALL {
        let dir = out.join(lang.tag());
        fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let title = |panel: &str| {
            let key = format!("panel-{}-title", panel.replace('_', "-"));
            texts.message(lang, &key, &[])
        };
        let sentence = texts.message(lang, "ui-help-placeholder", &[]);
        for (name, content) in anchors::pages(lang.tag(), &sentence, &title) {
            let path = dir.join(name);
            fs::write(&path, content).map_err(|e| format!("{}: {e}", path.display()))?;
            written += 1;
        }
    }
    Ok(written)
}

pub fn run(args: &Args) -> ExitCode {
    match run_inner(args) {
        Ok(written) => {
            println!("{written} help pages written");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("gen-help: {e}");
            ExitCode::FAILURE
        }
    }
}
