// SPDX-License-Identifier: GPL-3.0-or-later

//! Builds zlib, IJG libjpeg, qpdf and the cxx shim from the vendored sources with the `cc`
//! crate, without CMake (ADR-0018).
//!
//! The qpdf source list is read from qpdf's own `libqpdf/CMakeLists.txt` (we only read the
//! file list, CMake itself is never run), so a qpdf update needs no hand-edited list.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const ZLIB_SOURCES: &[&str] = &[
    "adler32", "compress", "crc32", "deflate", "infback", "inffast", "inflate", "inftrees",
    "trees", "uncompr", "zutil",
];

const JPEG_SOURCES: &[&str] = &[
    "jaricom", "jcapimin", "jcapistd", "jcarith", "jccoefct", "jccolor", "jcdctmgr", "jchuff",
    "jcinit", "jcmainct", "jcmarker", "jcmaster", "jcomapi", "jcparam", "jcprepct", "jcsample",
    "jctrans", "jdapimin", "jdapistd", "jdarith", "jdatadst", "jdatasrc", "jdcoefct", "jdcolor",
    "jddctmgr", "jdhuff", "jdinput", "jdmainct", "jdmarker", "jdmaster", "jdmerge", "jdpostct",
    "jdsample", "jdtrans", "jerror", "jfdctflt", "jfdctfst", "jfdctint", "jidctflt", "jidctfst",
    "jidctint", "jquant1", "jquant2", "jutils", "jmemmgr", "jmemnobs",
];

/// Defines shared by every compilation unit that sees zlib or qpdf headers.
/// `Z_PREFIX` renames all zlib symbols to `z_*`, so our zlib cannot clash with another
/// zlib that some other crate might link into the same binary.
const COMMON_DEFINES: &[(&str, &str)] = &[
    ("Z_PREFIX", "1"),
    ("POINTERHOLDER_TRANSITION", "4"),
    ("QPDF_DISABLE_QTC", "1"),
];

fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let target = env::var("TARGET").expect("TARGET");
    let msvc = target.ends_with("-msvc");

    let config = root.join("config");
    let vendor = root.join("vendor");
    let zlib = vendor.join("zlib");
    let jpeg = vendor.join("libjpeg");
    let qpdf = vendor.join("qpdf");

    // zlib
    let mut build = c_build(msvc);
    build.include(&zlib);
    build.files(ZLIB_SOURCES.iter().map(|f| zlib.join(format!("{f}.c"))));
    build.compile("spork_zlib");

    // libjpeg (IJG)
    let mut build = c_build(msvc);
    build.include(&config).include(&jpeg);
    build.files(JPEG_SOURCES.iter().map(|f| jpeg.join(format!("{f}.c"))));
    build.compile("spork_jpeg");

    // qpdf: C parts of the native crypto provider
    let lib = qpdf.join("libqpdf");
    let (cc_files, c_files) = qpdf_sources(&lib);
    let mut build = c_build(msvc);
    build
        .include(&config)
        .include(qpdf.join("include"))
        .include(&lib);
    build.files(c_files);
    build.compile("spork_qpdf_c");

    // qpdf: C++ library
    let mut build = cpp_build(cc::Build::new(), msvc);
    build
        .include(&config)
        .include(qpdf.join("include"))
        .include(&lib)
        .include(&zlib)
        .include(&jpeg)
        .files(cc_files);
    build.compile("spork_qpdf_cpp");

    // cxx bridge and our shim
    let mut build = cpp_build(cxx_build::bridge("src/lib.rs"), msvc);
    build
        .warnings(true)
        .include(&config)
        .include(qpdf.join("include"))
        .include(&zlib)
        .include(&jpeg)
        .file("src/shim.cc")
        .file("src/scan.cc");
    build.compile("spork_qpdf_shim");

    if target.contains("-windows-") {
        // CryptGenRandom in qpdf's SecureRandomDataProvider.
        println!("cargo:rustc-link-lib=advapi32");
    }

    for path in [
        "src/lib.rs",
        "src/shim.cc",
        "src/shim.h",
        "src/scan.cc",
        "config",
        "vendor",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }
}

fn c_build(msvc: bool) -> cc::Build {
    let mut build = cc::Build::new();
    build.warnings(false).extra_warnings(false);
    for (key, value) in COMMON_DEFINES {
        build.define(key, *value);
    }
    if msvc {
        build.define("_CRT_SECURE_NO_WARNINGS", None);
    } else {
        // Same floating-point results on every system (ADR-0016): no fused multiply-add.
        build.flag("-ffp-contract=off");
    }
    build
}

fn cpp_build(mut build: cc::Build, msvc: bool) -> cc::Build {
    build.cpp(true).warnings(false).extra_warnings(false);
    for (key, value) in COMMON_DEFINES {
        build.define(key, *value);
    }
    if msvc {
        build
            .flag("/std:c++20")
            .flag("/EHsc")
            .flag("/utf-8")
            .flag("/Zc:__cplusplus")
            .define("_CRT_SECURE_NO_WARNINGS", None)
            .define("NOMINMAX", None);
    } else {
        build.flag("-std=c++20").flag("-ffp-contract=off");
    }
    build
}

/// Reads `libqpdf_SOURCES` and `libqpdf_crypto_native` from qpdf's CMakeLists.txt and
/// returns the C++ and C files (in that order), sorted for a stable build.
fn qpdf_sources(lib: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let cmake = fs::read_to_string(lib.join("CMakeLists.txt")).expect("libqpdf/CMakeLists.txt");
    let mut names = cmake_list(&cmake, "libqpdf_SOURCES");
    names.extend(cmake_list(&cmake, "libqpdf_crypto_native"));
    names.sort();
    names.dedup();
    assert!(names.len() > 50, "unexpected qpdf source list: {names:?}");
    let mut cc_files = Vec::new();
    let mut c_files = Vec::new();
    for name in names {
        let path = lib.join(&name);
        assert!(path.is_file(), "qpdf source missing: {}", path.display());
        if name.ends_with(".c") {
            c_files.push(path);
        } else {
            cc_files.push(path);
        }
    }
    (cc_files, c_files)
}

/// Extracts the items of `set(<name> a b c)` from a CMake file.
fn cmake_list(cmake: &str, name: &str) -> Vec<String> {
    let start = format!("set({name}");
    let begin = cmake
        .find(&start)
        .unwrap_or_else(|| panic!("`{start}` not found in libqpdf/CMakeLists.txt"))
        + start.len();
    let end = begin + cmake[begin..].find(')').expect("unterminated set(");
    cmake[begin..end]
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}
