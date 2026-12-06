// SPDX-License-Identifier: GPL-3.0-or-later

//! `check-headers`: every `.rs` and `.slint` file starts with the right SPDX line.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const GPL: &str = "// SPDX-License-Identifier: GPL-3.0-or-later";
const AGPL: &str = "// SPDX-License-Identifier: AGPL-3.0-or-later";
const AGPL_DIR: &str = "crates/spork-sep-worker";

/// The header a file at the given repo-relative path (with `/` separators) must start with.
fn expected_header(rel: &str) -> &'static str {
    if rel.starts_with(&format!("{AGPL_DIR}/")) {
        AGPL
    } else {
        GPL
    }
}

/// Returns an error message if `content` does not start with `expected` on its first line.
fn check_first_line(content: &str, expected: &str) -> Option<String> {
    let first = content.lines().next().unwrap_or("");
    (first != expected).then(|| format!("expected `{expected}`, found `{first}`"))
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let mut entries: Vec<_> = fs::read_dir(dir)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(fs::DirEntry::path);
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name();
        if path.is_dir() {
            if matches!(name.to_str(), Some("target" | ".git" | "vendor")) {
                continue;
            }
            collect(&path, out)?;
        } else if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("rs" | "slint")
        ) {
            out.push(path);
        }
    }
    Ok(())
}

fn repo_root() -> PathBuf {
    // xtask lives in <root>/xtask.
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

pub fn run() -> ExitCode {
    let root = repo_root();
    let mut files = Vec::new();
    if let Err(e) = collect(&root, &mut files) {
        eprintln!("check-headers: {e}");
        return ExitCode::FAILURE;
    }
    let mut offenders = 0;
    for file in &files {
        let rel = file
            .strip_prefix(&root)
            .unwrap_or(file)
            .to_string_lossy()
            .replace('\\', "/");
        match fs::read_to_string(file) {
            Ok(content) => {
                if let Some(msg) = check_first_line(&content, expected_header(&rel)) {
                    eprintln!("check-headers: {rel}: {msg}");
                    offenders += 1;
                }
            }
            Err(e) => {
                eprintln!("check-headers: {rel}: {e}");
                offenders += 1;
            }
        }
    }
    if offenders == 0 {
        println!("check-headers: ok ({} files)", files.len());
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_matching_header() {
        assert!(
            check_first_line(
                "// SPDX-License-Identifier: GPL-3.0-or-later\nfn x() {}",
                GPL
            )
            .is_none()
        );
    }

    #[test]
    fn rejects_missing_or_wrong_header() {
        assert!(check_first_line("fn x() {}", GPL).is_some());
        assert!(check_first_line("", GPL).is_some());
        assert!(check_first_line(&format!("{AGPL}\n"), GPL).is_some());
    }

    #[test]
    fn sep_worker_expects_agpl() {
        assert_eq!(expected_header("crates/spork-sep-worker/src/main.rs"), AGPL);
        assert_eq!(expected_header("crates/spork-cli/src/main.rs"), GPL);
    }
}
