// SPDX-License-Identifier: GPL-3.0-or-later

//! Builds the vendored libzint (BSD-3-Clause) and our C shim with the `cc` crate, without
//! CMake (ADR-0018). Only encoders and the in-memory vector output are compiled; file and
//! raster output is replaced by `csrc/no_file_output.c` (see `vendor/README.md`).

use std::env;
use std::path::PathBuf;

/// Sources of libzint, sorted for a deterministic build. Mirrors `zint_COMMON_SRCS`,
/// `zint_ONEDIM_SRCS`, `zint_POSTAL_SRCS` and `zint_TWODIM_SRCS` of the upstream
/// `backend/CMakeLists.txt`, plus `output.c` and `vector.c` from `zint_OUTPUT_SRCS`.
const ZINT_SOURCES: &[&str] = &[
    "2of5",
    "2of5inter",
    "2of5inter_based",
    "auspost",
    "aztec",
    "bc412",
    "channel",
    "codabar",
    "codablock",
    "code",
    "code1",
    "code11",
    "code128",
    "code128_based",
    "code16k",
    "code49",
    "common",
    "composite",
    "dmatrix",
    "dotcode",
    "dxfilmedge",
    "eci",
    "filemem",
    "general_field",
    "gridmtx",
    "gs1",
    "hanxin",
    "imail",
    "large",
    "library",
    "mailmark",
    "maxicode",
    "medical",
    "output",
    "pdf417",
    "plessey",
    "postal",
    "qr",
    "reedsol",
    "rss",
    "telepen",
    "ultra",
    "upcean",
    "vector",
];

fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let target = env::var("TARGET").expect("TARGET");
    let msvc = target.ends_with("-msvc");

    let backend = root.join("vendor/zint/backend");
    let csrc = root.join("csrc");

    let mut sources: Vec<PathBuf> = ZINT_SOURCES
        .iter()
        .map(|f| backend.join(format!("{f}.c")))
        .collect();
    sources.push(csrc.join("no_file_output.c"));
    sources.push(csrc.join("shim.c"));
    sources.sort();
    for path in &sources {
        assert!(path.is_file(), "source missing: {}", path.display());
    }

    let mut build = cc::Build::new();
    build
        .warnings(false)
        .extra_warnings(false)
        .define("ZINT_NO_PNG", None)
        .include(&backend)
        .include(&csrc)
        .files(sources);
    if msvc {
        build.define("_CRT_SECURE_NO_WARNINGS", None);
    } else {
        // Same floating-point results on every system (ADR-0016): no fused multiply-add.
        build.flag("-ffp-contract=off").flag("-std=c99");
    }
    build.compile("spork_zint");

    for path in ["build.rs", "csrc", "vendor"] {
        println!("cargo:rerun-if-changed={path}");
    }
}
