<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Building and testing

What you need to build Spork Imposer and the commands developers use most. The first steps are in [CONTRIBUTING.md](../../CONTRIBUTING.md); the cloud environment of the project is described in [umgebung.md](umgebung.md) (German).

## Tools
- **Rust:** pinned in `rust-toolchain.toml` (with clippy and rustfmt).
- **C and C++ compiler:** GCC or Clang on Linux and macOS, MSVC on Windows. qpdf, zlib, libjpeg and libzint are built from the sources in the repository by the `cc` crate; CMake is not needed (ADR-0018).
- **Test tools:** `cargo-nextest`, `cargo-deny`. The `qpdf` command line tool is used only to check outputs (`qpdf --check`) and is never linked.
- **Minimum systems:** `.cargo/config.toml` sets `MACOSX_DEPLOYMENT_TARGET=13.0`; Windows builds for `x86_64-pc-windows-msvc` (plan 1.5).

## Downloads and generated files
```bash
cargo xtask fetch-pdfium    # pinned PDFium binaries into vendor/pdfium/<platform>/, checksum-verified
cargo xtask gen-fixtures    # test PDFs into fixtures/generated/
cargo xtask gen-examples --out <folder>   # the example jobs with their PDFs
cargo xtask gen-schema      # JSON schemas of the file formats into schema/
cargo xtask gen-help        # the pages of the manual into resources/help/
```
None of the downloaded or generated files is committed, except `schema/` and, until the manual exists, the help placeholder pages.

## Everyday commands
```bash
cargo build --workspace
cargo nextest run --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
cargo deny check advisories bans licenses sources
cargo xtask check-deps       # the app and the service link no PDF parser (ADR-0014)
cargo xtask check-headers    # every source file has its SPDX header
```

Useful variables:
- `SPORK_REQUIRE_FIXTURES=1`: tests that need the generated PDFs or PDFium fail instead of skipping.
- `SPORK_SNAPSHOTS=require`: image snapshots fail on a difference (CI on Linux); `UPDATE_SNAPSHOTS=1` writes new baselines.

The desktop app's library tests start the command line as a child process: build it first with `cargo build -p spork-cli`.

## Measurements and long runs
Start of the workers and thumbnails of the 1,024-page fixture, on request and in CI:
```bash
cargo xtask gen-fixtures --only book-1024
cargo nextest run -p spork-cli -p spork-render-worker --run-ignored only -E 'test(/^measure_/)' --no-capture
```

The canvas benchmark checks its own budgets and fails above them:
```bash
cargo bench -p spork-app --bench canvas --profile measure
```

Long runs for the nightly workflow are called `nightly_…`, for example the memory test with 100,000 records:
```bash
cargo nextest run -p spork-cli --cargo-profile measure --run-ignored only -E 'test(/^nightly_/)' --no-capture
```

## Cross-checking Windows code on Linux
```bash
rustup target add x86_64-pc-windows-gnu
cargo clippy --target x86_64-pc-windows-gnu -p spork-hotfolderd -p spork-app --all-targets -- -D warnings
```
This only type-checks; the Windows tests run in CI.
