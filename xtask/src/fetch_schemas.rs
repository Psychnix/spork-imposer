// SPDX-License-Identifier: GPL-3.0-or-later

//! `fetch-schemas`: downloads the official CIP4 XML schemas (JDF 1.7, XJDF 2.1 and 2.2) for
//! the validation tests of `spork-exports`.
//!
//! The schemas are under the CIP4 Software License, whose membership clause is not
//! compatible with the GPL. They are therefore never committed or shipped: this command
//! fetches them at pinned commits of the CIP4 repositories on GitHub, checks each file
//! against its SHA-256 and writes them to `vendor/cip4-schemas/` (ignored by git).
//! Network access happens only when a developer or the CI runs this command.
//!
//! libxml2 (`xmllint`), which the tests use, rejects the regular expression escape `\~` in
//! two patterns of `JDFTypes.xsd`. `~` needs no escape in XML Schema regular expressions,
//! so the local copy writes it plain; the meaning of the pattern does not change.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use sha2::{Digest, Sha256};

/// One schema set: a directory below the target and the files of one repository commit.
struct Set {
    dir: &'static str,
    repo: &'static str,
    commit: &'static str,
    files: &'static [(&'static str, &'static str)],
}

/// Branch `release/JDF_1.7` of `cip4/JDF-Schema`.
const JDF_17: Set = Set {
    dir: "jdf-1.7",
    repo: "cip4/JDF-Schema",
    commit: "89453604220cd69cb9d03000566e4bee4de2d8b8",
    files: &[
        (
            "JDF.xsd",
            "e456ca3cca591f91f2eb7453439cadb446425900a209926b1e5fe719ede634d0",
        ),
        (
            "JDFCapability.xsd",
            "469681b9d0faefcb4c1fb8103b60fdb9b956d2687227fd1762c3a60ac1dbbc1d",
        ),
        (
            "JDFCore.xsd",
            "2c1a0d77c1f98bff4b78aa7a0a26960779edd537132aea0e7732eb36917903f9",
        ),
        (
            "JDFMessage.xsd",
            "463d0f6a94da8ae93b62e84b4a164992c3073d5eae09e069494ab8a14b3e0455",
        ),
        (
            "JDFProcess.xsd",
            "14c240e395fcfc8fbb8f747367a3a249bc107684e5a8c2dca5f555fed6081235",
        ),
        (
            "JDFResource.xsd",
            "7e6b93a8ea4c173ab0a47216691ca55738be8543306d59d619f951558bf91fb0",
        ),
        (
            "JDFResourceElements.xsd",
            "e1f83fd728b01bfe57acd3480c0bbe83f4e99b8f70424307330fe804f81e659c",
        ),
        (
            "JDFTypes.xsd",
            "0f1a4509a44ffe2be38ace054bf228f3df45f3a3f35d30e03a93c2f0db4f0fe7",
        ),
    ],
};

/// Branch `release/JDF_2.1` of `cip4/XJDF-Schema`.
const XJDF_21: Set = Set {
    dir: "xjdf-2.1",
    repo: "cip4/XJDF-Schema",
    commit: "21b2217ea4aca6540460962cc782479d6be76556",
    files: &[(
        "xjdf.xsd",
        "74e322d4f21a586f973ad05d5c70eefc1d283ab7f062f2faec3459d71749e772",
    )],
};

/// Branch `release/JDF_2.2` of `cip4/XJDF-Schema`.
const XJDF_22: Set = Set {
    dir: "xjdf-2.2",
    repo: "cip4/XJDF-Schema",
    commit: "2913bee0c10fe5d61cd66090fb1db1f612eecf6b",
    files: &[(
        "xjdf.xsd",
        "fe74aca83f514f6f487ea0e6257e3ad5eda3e0d1e04b0440468c2bc44fd6a4ae",
    )],
};

const SETS: [&Set; 3] = [&JDF_17, &XJDF_21, &XJDF_22];

/// Name of the marker file written after a complete set.
const MARKER: &str = "SPORK-CIP4-SCHEMAS";

/// Command line options of `fetch-schemas`.
#[derive(Debug, clap::Args)]
pub struct Args {
    /// Target directory (default: `vendor/cip4-schemas/`).
    #[arg(long)]
    dest: Option<PathBuf>,
}

pub fn run(args: &Args) -> ExitCode {
    let dest = args
        .dest
        .clone()
        .unwrap_or_else(|| crate::workspace_root().join("vendor").join("cip4-schemas"));
    for set in SETS {
        match fetch(set, &dest) {
            Ok(dir) => println!("{}: {}", set.dir, dir.display()),
            Err(e) => {
                eprintln!("fetch-schemas: {}: {e}", set.dir);
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}

/// Fetches one set unless its marker shows it is complete; returns its directory.
fn fetch(set: &Set, dest: &Path) -> io::Result<PathBuf> {
    let dir = dest.join(set.dir);
    let marker = format!("{} {}\n", set.repo, set.commit);
    if fs::read_to_string(dir.join(MARKER)).ok().as_deref() == Some(marker.as_str()) {
        return Ok(dir);
    }
    let staging = dest.join(format!("{}.partial", set.dir));
    remove_dir_if_present(&staging)?;
    fs::create_dir_all(&staging)?;
    for (name, sha256) in set.files {
        let url = format!(
            "https://raw.githubusercontent.com/{}/{}/{name}",
            set.repo, set.commit
        );
        let bytes = download(&url)?;
        let actual = sha256_hex(&bytes);
        if actual != *sha256 {
            return Err(io::Error::other(format!(
                "{name}: SHA-256 mismatch: expected {sha256}, got {actual}"
            )));
        }
        fs::write(staging.join(name), for_libxml2(&bytes))?;
    }
    fs::write(staging.join(MARKER), marker)?;
    remove_dir_if_present(&dir)?;
    fs::rename(&staging, &dir)?;
    Ok(dir)
}

/// Writes the regular expression escape `\~` as plain `~` (see the module docs).
fn for_libxml2(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && bytes.get(i + 1) == Some(&b'~') {
            out.push(b'~');
            i += 2;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
}

/// Downloads one file with curl (present on all three systems).
fn download(url: &str) -> io::Result<Vec<u8>> {
    eprintln!("fetch-schemas: downloading {url}");
    let output = Command::new("curl")
        .args([
            "--fail",
            "--location",
            "--proto",
            "=https",
            "--tlsv1.2",
            "--silent",
            "--show-error",
        ])
        .arg(url)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "curl failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(output.stdout)
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut s, b| {
            use std::fmt::Write as _;
            let _ = write!(s, "{b:02x}");
            s
        })
}

fn remove_dir_if_present(dir: &Path) -> io::Result<()> {
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_tilde_escape_is_rewritten() {
        assert_eq!(for_libxml2(br"(\s*\~\s*)\d\\"), br"(\s*~\s*)\d\\".to_vec());
    }

    #[test]
    fn every_file_has_a_checksum() {
        for set in SETS {
            assert!(!set.files.is_empty());
            for (name, sha) in set.files {
                assert!(name.ends_with(".xsd"));
                assert_eq!(sha.len(), 64);
                assert!(sha.bytes().all(|b| b.is_ascii_hexdigit()));
            }
        }
    }
}
