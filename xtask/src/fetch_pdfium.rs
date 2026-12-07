// SPDX-License-Identifier: GPL-3.0-or-later

//! `fetch-pdfium`: downloads the pinned PDFium binaries for the render worker.
//!
//! The archive is fetched with `curl` (present on all three systems), checked against the
//! SHA-256 in `spork_render::pdfium::PLATFORMS` and unpacked into `vendor/pdfium/<platform>/`.
//! Downloads are kept in `vendor/pdfium/downloads/` and reused if their checksum matches.
//! Network access happens only when a developer or the CI runs this command.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use sha2::{Digest, Sha256};
use spork_render::pdfium::{self, Platform, RELEASE};

/// Base URL of the release downloads.
const BASE_URL: &str = "https://github.com/bblanchon/pdfium-binaries/releases/download";

/// Name of the marker file written after a complete unpack.
const MARKER: &str = "SPORK-PDFIUM-RELEASE";

/// Command line options of `fetch-pdfium`.
#[derive(Debug, clap::Args)]
pub struct Args {
    /// Platforms to fetch (`linux-x64`, `mac-arm64`, `mac-x64`, `win-x64`).
    /// Default: the system xtask runs on.
    #[arg(long)]
    platform: Vec<String>,
    /// Target directory (default: `vendor/pdfium/`).
    #[arg(long)]
    dest: Option<PathBuf>,
}

pub fn run(args: &Args) -> ExitCode {
    let dest = args
        .dest
        .clone()
        .unwrap_or_else(|| crate::workspace_root().join("vendor").join("pdfium"));
    let platforms: Vec<&Platform> = if args.platform.is_empty() {
        match pdfium::host() {
            Some(p) => vec![p],
            None => {
                eprintln!("fetch-pdfium: no PDFium build for this system");
                return ExitCode::FAILURE;
            }
        }
    } else {
        let mut list = Vec::new();
        for name in &args.platform {
            match pdfium::by_name(name) {
                Some(p) => list.push(p),
                None => {
                    eprintln!("fetch-pdfium: unknown platform {name}");
                    return ExitCode::FAILURE;
                }
            }
        }
        list
    };
    for platform in platforms {
        match fetch(platform, &dest) {
            Ok(library) => println!("{}: {}", platform.name, library.display()),
            Err(e) => {
                eprintln!("fetch-pdfium: {}: {e}", platform.name);
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}

/// Fetches and unpacks one platform; returns the path of its library.
fn fetch(platform: &Platform, dest: &Path) -> io::Result<PathBuf> {
    let target = dest.join(platform.name);
    let library = target.join(platform.library);
    let marker = format!("{RELEASE} {}\n", platform.sha256);
    if library.is_file() && fs::read_to_string(target.join(MARKER)).ok().as_deref() == Some(&marker)
    {
        return Ok(library);
    }

    let downloads = dest.join("downloads");
    fs::create_dir_all(&downloads)?;
    let archive = downloads.join(platform.asset);
    if !archive.is_file() || sha256_hex(&archive)? != platform.sha256 {
        download(platform, &archive)?;
    }

    let staging = dest.join(format!("{}.unpacking", platform.name));
    remove_dir_if_present(&staging)?;
    fs::create_dir_all(&staging)?;
    unpack(&archive, &staging)?;
    if !staging.join(platform.library).is_file() {
        return Err(io::Error::other(format!(
            "archive has no {}",
            platform.library
        )));
    }
    fs::write(staging.join(MARKER), marker)?;
    remove_dir_if_present(&target)?;
    fs::rename(&staging, &target)?;
    Ok(library)
}

/// Downloads the archive with curl and checks its SHA-256.
fn download(platform: &Platform, archive: &Path) -> io::Result<()> {
    let url = format!(
        "{BASE_URL}/{}/{}",
        RELEASE.replace('/', "%2F"),
        platform.asset
    );
    let partial = archive.with_extension("part");
    eprintln!("fetch-pdfium: downloading {url}");
    let status = Command::new("curl")
        .args([
            "--fail",
            "--location",
            "--proto",
            "=https",
            "--tlsv1.2",
            "--silent",
            "--show-error",
            "--output",
        ])
        .arg(&partial)
        .arg(&url)
        .status()?;
    if !status.success() {
        let _ = fs::remove_file(&partial);
        return Err(io::Error::other(format!("curl failed ({status})")));
    }
    let actual = sha256_hex(&partial)?;
    if actual != platform.sha256 {
        let _ = fs::remove_file(&partial);
        return Err(io::Error::other(format!(
            "SHA-256 mismatch: expected {}, got {actual}",
            platform.sha256
        )));
    }
    fs::rename(&partial, archive)
}

/// Unpacks a `.tgz` into `dir`. Only plain files and directories inside `dir` are accepted.
fn unpack(archive: &Path, dir: &Path) -> io::Result<()> {
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(File::open(archive)?));
    for entry in tar.entries()? {
        let mut entry = entry?;
        let kind = entry.header().entry_type();
        if !(kind.is_file() || kind.is_dir()) {
            return Err(io::Error::other(format!(
                "unexpected entry type in archive: {}",
                entry.path()?.display()
            )));
        }
        if !entry.unpack_in(dir)? {
            return Err(io::Error::other(format!(
                "archive entry outside the target: {}",
                entry.path()?.display()
            )));
        }
    }
    Ok(())
}

fn sha256_hex(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0_u8; 1 << 16];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .fold(String::with_capacity(64), |mut s, b| {
            use std::fmt::Write as _;
            let _ = write!(s, "{b:02x}");
            s
        }))
}

fn remove_dir_if_present(dir: &Path) -> io::Result<()> {
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}
