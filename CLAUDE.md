# CLAUDE.md – Spork Imposer

Open-source imposition software for prepress: desktop app, CLI and hotfolder service.
License GPL-3.0-or-later. Platforms Windows, macOS and Linux. The binding feature scope is in `docs/plan/02-feature-katalog.md`.

## Getting back in (every session, also after auto-compact)
1. Read `docs/plan/00-index.md` (decisions, roadmap, model blocks).
2. Read `docs/STATUS.md` (current milestone, deviations, open points).
3. In `docs/plan/10-meilensteine.md` read **only the current milestone**. After that, read **only** the files listed there under "Kontext-Einstieg".
4. **Never read the whole plan.** For broad code searches use Explore subagents that return only the result.

## Model rules (details: `docs/plan/10-meilensteine.md` section 10.5)
- Block A M0–M6b on **Opus**. Block B M7–M13 on **Sonnet**. Block C M14 on **Opus**. Block D M15 on **Sonnet**. Fable runs only at the explicit request of the project owner, and then for reviews.
- **Hold points:** After M1, M5 and M6b, stop at the acceptance points and wait for the project owner (`docs/plan/10-meilensteine.md` section 10.7).
- Opus blocks: mechanical work goes to Sonnet subagents (Agent tool, `model: "sonnet"`) with a precise brief. Opus then checks the diff and the tests.
- Sonnet blocks: **no semantic changes** in `spork-engine`, `spork-pdf`, `spork-model`, `spork-exports`. Only DTO additions with tests are allowed. Needs go to `docs/specs/engine-backlog.md`. At most two Opus escalations (subagent, `model: "opus"`) per milestone, only for blockers.
- Plans and specs are always written by Opus.

## Conventions
- **Language (ADR-0025):** documentation, plan, ADRs, specs, STATUS, pull requests and issues in **English**. German documents are translated step by step, one whole file at a time; until then small edits follow the language of the file. Code, identifiers, comments and commit messages in English.
- **UI texts:** German is the reference language, English a complete switchable language pack (Fluent). Every new user-visible text gets German and English in the same change. Known English gaps are closed by the milestone that works on the area; open gaps are listed in `docs/STATUS.md` under "Later".
- Every source file starts with `SPDX-License-Identifier: GPL-3.0-or-later`. The only exception is `crates/spork-sep-worker` with AGPL-3.0-or-later.
- Commits follow Conventional Commits (`feat:`, `fix:`, `docs:`, `test:`, `refactor:`, `chore:`, `ci:`).
- One PR per milestone or partial milestone. Update `docs/STATUS.md` after every completed task.
- Every push repeats the CI (ADR-0026): check locally first, collect review findings and fix them together, push once per round. The test package is built after merges and for PRs with the label `package`.
- Architecture decisions live in `docs/adr/`. Deviations from the plan need an ADR and an entry in STATUS under "Deviations".
- New domain terms go into the glossary first (`docs/plan/12-risiken-glossar.md` section 12.3, DE/EN, short explanation); UI terms follow the glossary.
- A wish is written down as a requirement before it enters the catalog, a spec or the backlog: work step, input, expected result, acceptance test.
- Definition of Done: `docs/plan/09-qualitaet-ci-release.md` section 9.6.

## Never
- Link AGPL code (MuPDF, Ghostscript …) into the main program. MuPDF is only allowed in the separate `spork-sep-worker`.
- Take code from projects with an incompatible license (non-commercial or source-available licenses, SSPL, proprietary, the CIP4 license as with CIP4 JDFLibJ).
- Add third-party material (fonts, icons, images, sample files) without a source and a compatible license (`fixtures/CORPUS.md`, third-party notices).
- Rasterize, colour-convert or alter source PDF content. Pages are placed as Form XObjects.
- Build in telemetry or unsolicited network access. Only the opt-in update check and targets set up by the user are allowed.
- Write environment variables, credentials or environment dumps into files, logs, test data or diagnostic packages.
- Link qpdf, PDFium or MuPDF into the crates of the app or the service. Foreign PDFs are read only in child processes (ADR-0014).
- Use randomness, system time or unordered maps in model and engine (ADR-0016).
- Load the whole plan into the context.

## Commands
- Build: `cargo build --workspace` · PDFium for render tests: `cargo xtask fetch-pdfium` · Tests: `cargo nextest run --workspace`
- Lints: `cargo clippy --workspace --all-targets -- -D warnings` · Format: `cargo fmt --all --check`
- Rules: `cargo xtask check-deps` (ADR-0014) · `cargo xtask check-headers` (SPDX header)
- Environment and test split: `docs/dev/umgebung.md`

## Structure (target, see `docs/plan/03-architektur.md` section 3.2)
`crates/` (Rust core) · `app/` (desktop app in Rust, ADR-0017) · `resources/` (library, fonts, i18n) · `schema/` · `fixtures/` · `xtask/` · `docs/` (plan, adr, specs, user, dev).
