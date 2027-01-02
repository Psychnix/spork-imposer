<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Contributing to Spork Imposer

Thank you for helping. This page explains how to build the project, what the code expects of a change and how a change gets in. Please also read the [code of conduct](CODE_OF_CONDUCT.md). Security problems go to the private channel in [SECURITY.md](SECURITY.md), not to an issue.

## Getting started
- **Rust:** the version is pinned in `rust-toolchain.toml`; `rustup` installs it on the first `cargo` call in the repository.
- **C and C++ compiler:** GCC or Clang on Linux and macOS, MSVC on Windows. CMake is not needed: qpdf, zlib, libjpeg and libzint are built from the sources in the repository (ADR-0018).
- **Linux packages** for the desktop app: X11 or Wayland, xkbcommon, Fontconfig and Mesa; `xvfb` for the UI tests without a display.
- **Test tools:** `cargo-nextest` and `cargo-deny`.

```bash
cargo xtask fetch-pdfium
cargo xtask gen-fixtures
cargo build --workspace
cargo nextest run --workspace
```

`fetch-pdfium` downloads the pinned PDFium binaries and checks their checksum; the render worker needs them. `gen-fixtures` writes the test PDFs; without them the tests that need them skip themselves (set `SPORK_REQUIRE_FIXTURES=1` to make them fail instead, as CI does).

More commands (benchmarks, measurements, examples) are in [docs/dev/building.md](docs/dev/building.md).

## Before you open a pull request
Run what CI runs:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo nextest run --workspace
cargo deny check advisories bans licenses sources
cargo xtask check-deps
cargo xtask check-headers
```

Image snapshots of the UI compare against baselines rendered on Ubuntu. By default a difference only prints a warning and writes the new image next to the baseline; CI on Linux sets `SPORK_SNAPSHOTS=require` and fails on it. A deliberate change of the look is accepted by running the tests with `UPDATE_SNAPSHOTS=1` (egui_kittest), and the new baselines belong in the same pull request.

## What a change needs
A change is done when (plan 9.6):
- its tests pass, new behaviour has new tests, and there are no new warnings;
- every new text a user can see exists in German and English (`resources/i18n/de` and `en`; the test `languages_have_the_same_messages_and_variables` checks both files);
- an action has a command in the registry, so that it is in the menu and the command palette;
- UI works with the keyboard, shows focus and has accessible labels;
- the manual describes a new user function;
- `docs/STATUS.md` says what changed.

## Rules of the code
- **License header:** every source file starts with `SPDX-License-Identifier: GPL-3.0-or-later` (in the comment syntax of its language). Only `crates/spork-sep-worker` is `AGPL-3.0-or-later`.
- **Language:** code, identifiers, comments, commit messages and documentation are English (ADR-0025). German is the reference language of the user interface; English is a complete language pack.
- **Source PDFs are never changed.** Pages are placed as Form XObjects: no rasterizing, no color conversion, no edits of their content.
- **Foreign PDFs are read only in child processes** (ADR-0014). The app and the hot folder service must not link qpdf, PDFium or MuPDF; `cargo xtask check-deps` enforces this.
- **AGPL code** (MuPDF and the like) only in the separate `spork-sep-worker` process.
- **No telemetry and no network access nobody asked for** (ADR-0012). Allowed are the opt-in update check and targets the user sets up.
- **Deterministic engine:** no randomness, no system time and no unordered maps in the model and the engine (ADR-0016). The same input gives the same bytes on every system.
- **No secrets in files:** environment variables, credentials or dumps of the environment never go into files, logs, test data or diagnostic packages.
- **Dependencies** must have a license that `deny.toml` allows. Code from projects under non-commercial, source-available, SSPL, proprietary or otherwise incompatible licenses is not accepted.
- **Third-party material** (fonts, icons, images, sample files) needs its source and a compatible license, recorded next to it.

## Proposing features
Describe a wish as a requirement, not by pointing at another program: the work step, the input, the expected result and how to test it. The issue template "Feature request" asks for exactly these four parts. New technical terms go into the glossary first (plan 12.3, German and English).

Larger decisions are written down as an ADR in `docs/adr/`.

## Commits and pull requests
- **Conventional Commits:** `feat:`, `fix:`, `docs:`, `test:`, `refactor:`, `chore:`, `ci:`.
- **Developer Certificate of Origin:** sign off every commit with `git commit -s`. The line `Signed-off-by: Your Name <you@example.org>` states that you may contribute the change under the project's license ([developercertificate.org](https://developercertificate.org/)). There is no contributor license agreement.
- One topic per pull request. The pull request template lists what reviewers look for.

## Translations
The texts are Fluent files in `resources/i18n/<language>/`. German is the reference language, English ships complete with every release, and further languages will come through Weblate.

## Where things are
The architecture in short is in [docs/dev/architecture.md](docs/dev/architecture.md). The plan (`docs/plan/`), the specs (`docs/specs/`) and the decisions (`docs/adr/`) explain why things are as they are.
