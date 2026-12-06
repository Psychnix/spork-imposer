// SPDX-License-Identifier: GPL-3.0-or-later

//! `check-deps`: enforces ADR-0014 (no C/C++ PDF parser in app or service process).

use std::process::{Command, ExitCode};

/// Packages whose dependency trees must stay free of PDF parsers.
const GUARDED: [&str; 2] = ["spork-app", "spork-hotfolderd"];
/// Toolkit spike programs (M1): app-like, guarded while they exist.
const GUARDED_IF_PRESENT: [&str; 3] = ["spike-core", "toolkit-egui", "toolkit-slint"];
/// Crates forbidden in the trees of guarded packages.
const FORBIDDEN: [&str; 4] = [
    "spork-qpdf",
    "spork-pdf",
    "spork-sep-worker",
    "pdfium-render",
];
/// The only crate that may depend on `spork-sep-worker` (none; it is a standalone process).
const SEP_WORKER: &str = "spork-sep-worker";

/// Returns the forbidden crate names found in `cargo tree --prefix none --format "{p}"` output.
fn forbidden_hits(tree: &str) -> Vec<&'static str> {
    FORBIDDEN
        .iter()
        .copied()
        .filter(|bad| {
            tree.lines()
                .filter_map(|line| line.split_whitespace().next())
                .any(|name| name == *bad)
        })
        .collect()
}

/// Returns true if `tree` (the normal+build tree of some package) contains `spork-sep-worker`
/// as a dependency other than the root line itself.
fn depends_on_sep_worker(tree: &str) -> bool {
    tree.lines()
        .filter_map(|line| line.split_whitespace().next())
        .skip(1)
        .any(|name| name == SEP_WORKER)
}

fn cargo_tree(package: &str) -> Result<String, String> {
    let out = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .args([
            "tree",
            "-p",
            package,
            "-e",
            "normal,build",
            "--prefix",
            "none",
            "--format",
            "{p}",
        ])
        .output()
        .map_err(|e| format!("cannot run cargo tree for {package}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "cargo tree failed for {package}: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn workspace_packages() -> Result<Vec<String>, String> {
    let out = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .output()
        .map_err(|e| format!("cannot run cargo metadata: {e}"))?;
    if !out.status.success() {
        return Err("cargo metadata failed".into());
    }
    package_names(&out.stdout)
}

/// Names of the workspace packages in `cargo metadata --no-deps` JSON output.
fn package_names(metadata: &[u8]) -> Result<Vec<String>, String> {
    let value: serde_json::Value =
        serde_json::from_slice(metadata).map_err(|e| format!("bad cargo metadata: {e}"))?;
    let packages = value["packages"]
        .as_array()
        .ok_or("cargo metadata has no `packages` array")?;
    Ok(packages
        .iter()
        .filter_map(|p| p["name"].as_str().map(str::to_owned))
        .collect())
}

fn check() -> Result<Vec<String>, String> {
    let mut problems = Vec::new();
    let packages = workspace_packages()?;
    let present = GUARDED_IF_PRESENT
        .into_iter()
        .filter(|p| packages.iter().any(|q| q == p));
    for pkg in GUARDED.into_iter().chain(present) {
        let tree = cargo_tree(pkg)?;
        for bad in forbidden_hits(&tree) {
            problems.push(format!(
                "{pkg} depends on forbidden crate `{bad}` (ADR-0014: no C/C++ PDF parser in app or service)"
            ));
        }
    }
    for pkg in packages {
        if pkg == SEP_WORKER {
            continue;
        }
        if depends_on_sep_worker(&cargo_tree(&pkg)?) {
            problems.push(format!(
                "{pkg} depends on `{SEP_WORKER}`; only it may do so (AGPL isolation)"
            ));
        }
    }
    Ok(problems)
}

pub fn run() -> ExitCode {
    match check() {
        Ok(problems) if problems.is_empty() => {
            println!("check-deps: ok");
            ExitCode::SUCCESS
        }
        Ok(problems) => {
            for p in problems {
                eprintln!("check-deps: {p}");
            }
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("check-deps: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_package_names_from_metadata() {
        let json = br#"{"packages":[{"name":"spork-app","dependencies":[{"name":"serde"}]},{"name":"xtask"}]}"#;
        assert_eq!(package_names(json).unwrap(), vec!["spork-app", "xtask"]);
    }

    #[test]
    fn finds_forbidden_crates() {
        let tree = "spork-app v0.0.0 (/x/app)\nserde v1.0.0\nspork-qpdf v0.0.0 (/x/q)\n";
        assert_eq!(forbidden_hits(tree), vec!["spork-qpdf"]);
    }

    #[test]
    fn clean_tree_has_no_hits() {
        let tree = "spork-app v0.0.0 (/x/app)\nspork-pdf-ish v1.0.0\n";
        assert!(forbidden_hits(tree).is_empty());
    }

    #[test]
    fn sep_worker_root_is_not_a_dependency() {
        assert!(!depends_on_sep_worker(
            "spork-sep-worker v0.0.0 (/x)\nserde v1\n"
        ));
        assert!(depends_on_sep_worker(
            "spork-cli v0.0.0 (/x)\nspork-sep-worker v0.0.0 (/y)\n"
        ));
    }
}
