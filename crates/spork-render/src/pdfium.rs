// SPDX-License-Identifier: GPL-3.0-or-later

//! Where the PDFium library comes from and where it lives.
//!
//! We use prebuilt PDFium binaries of a fixed release; `cargo xtask fetch-pdfium` downloads
//! them, checks the SHA-256 and unpacks them into `vendor/pdfium/<platform>/` (not in git).

use std::path::{Path, PathBuf};

/// Release tag of the PDFium binaries we use.
pub const RELEASE: &str = "chromium/8179";

/// One downloadable PDFium build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Platform {
    /// Directory name under `vendor/pdfium/`, e.g. `linux-x64`.
    pub name: &'static str,
    /// Archive name in the release.
    pub asset: &'static str,
    /// SHA-256 of the archive, checked before unpacking.
    pub sha256: &'static str,
    /// Path of the library inside the unpacked archive.
    pub library: &'static str,
}

/// All platforms we build for. The macOS builds require macOS 13, our floor (ADR-0005).
pub const PLATFORMS: [Platform; 4] = [
    Platform {
        name: "linux-x64",
        asset: "pdfium-linux-x64.tgz",
        sha256: "b4766a6bf2856efbcc6c3cc7d6ae9022bdc6bb36ddc1acdd92d1f1873f773f4b",
        library: "lib/libpdfium.so",
    },
    Platform {
        name: "mac-arm64",
        asset: "pdfium-mac-arm64.tgz",
        sha256: "44b7c6f55dd33454d0909728bd0adf6c86a8e141b36f07a6b6f50e228e1dfb46",
        library: "lib/libpdfium.dylib",
    },
    Platform {
        name: "mac-x64",
        asset: "pdfium-mac-x64.tgz",
        sha256: "b29bbfe37efcad5b443fa3556c0485ec96fc1992d5b19d84df49d48fbed1d0d2",
        library: "lib/libpdfium.dylib",
    },
    Platform {
        name: "win-x64",
        asset: "pdfium-win-x64.tgz",
        sha256: "836a77c9053f624839c66010cddea7b675628a36b8831d2330178bb169d241b6",
        library: "bin/pdfium.dll",
    },
];

/// The platform this program was built for, if we support it.
#[must_use]
pub fn host() -> Option<&'static Platform> {
    let name = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "linux-x64",
        ("macos", "aarch64") => "mac-arm64",
        ("macos", "x86_64") => "mac-x64",
        ("windows", "x86_64") => "win-x64",
        _ => return None,
    };
    by_name(name)
}

/// The platform with directory name `name`.
#[must_use]
pub fn by_name(name: &str) -> Option<&'static Platform> {
    PLATFORMS.iter().find(|p| p.name == name)
}

/// File name of the PDFium library on this system (`libpdfium.so`, `pdfium.dll` …).
#[must_use]
pub fn library_file_name() -> &'static str {
    match std::env::consts::OS {
        "windows" => "pdfium.dll",
        "macos" => "libpdfium.dylib",
        _ => "libpdfium.so",
    }
}

/// The library of the host platform in a source checkout at `workspace_root`, as unpacked by
/// `cargo xtask fetch-pdfium`. For development and tests; it need not exist.
#[must_use]
pub fn dev_library(workspace_root: &Path) -> Option<PathBuf> {
    host().map(|p| {
        workspace_root
            .join("vendor")
            .join("pdfium")
            .join(p.name)
            .join(p.library)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platforms_are_consistent() {
        for p in &PLATFORMS {
            assert_eq!(p.sha256.len(), 64, "{}", p.name);
            assert!(p.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
            assert_eq!(by_name(p.name), Some(p));
            assert!(p.asset.starts_with("pdfium-") && p.asset.ends_with(".tgz"));
        }
        if let Some(host) = host() {
            assert!(host.library.ends_with(library_file_name()));
        }
    }
}
