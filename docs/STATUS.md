# STATUS

> At most about 3,000 tokens. Older entries move to `docs/status-archive/` (files up to M6a are German, newer ones English). Update after every completed task.

## Current
- **Milestone:** M7 App shell and design system (Block B, **Sonnet**), started 2026-12-10, in five parts M7a–M7e (one PR each, `docs/plan/10-meilensteine.md`). M6b was accepted and merged (PR #8); the pre-release stays 0.1.0.
- **Now:** M7a is finished and in review (PR). Next: M7b commands (registry, menu tree, keymaps, palette). The walking-skeleton viewer (M4) stays reachable as `spork-app --viewer` and keeps `--check` for CI until the app can do what it does (M9). The shell starts with `spork-app --shell` and becomes the default with M7d (then the CI test package README and plan 9.5 change).
- **Blocked:** –
- **M7 so far:**
  - 2026-12-10 – Started. M6b details are in `docs/status-archive/2026-12-m6b.md`. Milestone split into M7a–M7e in the plan.
  - 2026-12-10 – **M7a done:** `app/src/session/` (`Connection` over `SessionClient`, `SliceStore` with revision rules and eviction after 10 s, `TaskStore` with the last 50 finished tasks, tested against the recording `booklet-saddle-16`); `app/src/design/` (tokens of three looks – dark, light, high contrast –, ten accents with status fallback pairs, density 28/24 px, `ui_scale` as zoom factor, system theme followed live, fonts Inter, Inter SemiBold, JetBrains Mono; colour test over every accent and look: contrast, CIEDE2000, high contrast text ≥ 7 : 1 and edges ≥ 4.5 : 1); `app/src/shell/` (session in its own thread and settings awaited before the window, render worker started in parallel before the window, `--startup-report`, `window-state.json`, DirectX 12 on Windows); `ui.ftl` (DE/EN) with the shared reader `crate::texts::Texts`.
  - 2026-12-10 – **CI scope (owner's wish, ADR-0026):** test package only after merges, with the label `package` or by hand; documentation-only PRs skip building and testing; only `main` writes the build cache; findings are pushed once per review round. A code push costs about 45 instead of 102 job minutes.

## Done
Details on M0 and M1: `docs/status-archive/2026-12-m0-m1.md`, on M2: `docs/status-archive/2026-12-m2.md`, on M3: `docs/status-archive/2026-12-m3.md`, on M4: `docs/status-archive/2026-12-m4.md`, on M5: `docs/status-archive/2026-12-m5.md`, on M6a: `docs/status-archive/2026-12-m6a.md`, on M6b: `docs/status-archive/2026-12-m6b.md`.
- 2026-12-05 – **M0:** requirements and master plan, split into `docs/plan/`, ADR 0001–0012; review 1 (Fable) with ADR 0014–0016, chapter 07b and section 10.7.
- 2026-12-06 – **UI native in Rust** (ADR-0017). Supported systems: Windows 10 22H2 and 11, macOS 13 or later (ADR-0005), Linux with glibc 2.35 or later, X11 or Wayland.
- 2026-12-07 – **M1 done (acceptance point 1):** native dependencies without CMake (ADR-0018), PDF and render workers as child processes (ADR-0014, ADR-0019), CI on three systems, toolkit egui with DirectX 12 on Windows (ADR-0013), design prototype with the proposals U1–U11 (`docs/specs/ui-vorschlaege.md`). PR #1 merged.
- 2026-12-07 – **M2 done:** geometry, expressions, data model with schema and migration, library with built-in data v1, Fluent texts DE/EN, session with undo, transactions and lock file. PR #2 merged after 13 review fixes.
- 2026-12-07 – **M3 done:** source analysis, image input, composition with marks and fonts, output in the PDF worker with a prompt before replacing, PDF/X check, QR oracle, structure and render comparison. PR #3 merged after several review rounds.
- 2026-12-07 – **CachyOS in CI** (owner's wish): test job `Test (cachyos)` in the container `cachyos/cachyos-v3`, its spike PDFs join the byte comparison (1.5, 9.5). First run green: GCC 16.2.1, 101 tests, spike PDFs byte-identical with the three other systems. Ubuntu stays the reference and build system.
- 2026-12-08 – **M4 done** except the JDF fold catalog (caught up in M6a): pipeline, page geometry, fold simulation, signatures, work styles, step & repeat, cut & stack, n-up and head-to-head binding, creep, bleed, marks, issues, statistics, folded products, spreads, determinism; acceptance with invariants, 55 golden jobs, QR oracle and benchmarks; walking-skeleton viewer. PR #4 merged after many review rounds.
- 2026-12-09 – **M5 done (acceptance point 2):** signature plan "Auto" with blank strategies, cover with spine width, mixed trim sizes, guillotine cut plan, gang forms with run-length LP and block arrangement, tiling, auto-planning with cost model, duplex registration correction with test sheet, variable data with streaming and separate output. Acceptance: ganging with 30 entries 51 ms, VDP 100,000 records with 676 bytes per record, cut plans of all golden layouts checked. Two owner findings (block arrangement, crop marks in the variable file) implemented. PR #5 merged.
- 2026-12-09 – **M6a done:** exports JDF 1.7 and XJDF 2.1/2.2 (validated against the CIP4 schemas), CIP3 PPF 3.0 (checked against the wording of the specification; the test oracle folds by model and by PPF), cut data CSV/DXF/SVG, cut plan, proofs, job report; CLI with nine commands, exit codes, `--json` and 30 golden tests. PR #6 merged. **Pre-release 0.1.0** (technical preview, CLI only) for Windows, macOS arm64/x64 and Linux with checksums on GitHub, published with the merge of PR #7.
- 2026-12-10 – **M6b done (acceptance point 3):** session RPC with slices, revisions, tasks, library and settings; canvas core `spork-canvas`; UI specs `docs/specs/ui/` for shell, files, canvas, 23 panels and seven workspaces; hotfolder spec; 23 MockSession recordings; design prototype at spec level with 57 tests and 16 snapshots. Owner accepted; PR #8 merged together with English documentation (ADR-0025), the English README and the CLI and viewer in the CI test package.

## Deviations from the plan
- Fable was not planned. The review ran at the explicit request of the project owner; the model rule in 10.5 was extended accordingly.
- UI native in Rust instead of Tauri + React (owner's decision, ADR-0017), toolkit egui (ADR-0013); M1 grew from L to XL.
- Native dependencies (qpdf, zlib, libjpeg, libzint) are built with the `cc` crate instead of CMake; libjpeg (IJG) replaces libjpeg-turbo (ADR-0018).
- `SECURITY.md` brought forward from M13 (chapter 11), because the repository is already public.
- Linux AppImage of the test package brought forward from `release.yml` (M13): built by the job "spike" (since 2026-12-10 in `package.yml`, see below) (owner's wish, so Linux testers can test sooner; 9.5). For this there are the new folders `packaging/linux/` and `packaging/test/` (README of the test package), which 3.2 does not foresee yet.
- Test package (jobs `notices` and `spike`) in its own workflow `package.yml` instead of in `ci.yml` (9.5): built after merges to `main`, for PRs with the label `package` and by hand, not on every push. Documentation-only PRs skip building and testing. Owner's wish to stay within the Actions quota (ADR-0026).
- macOS 13 or later instead of 11 or later (1.5), because the prebuilt PDFium binaries require macOS 13 (ADR-0005, owner's decision).
- Text shaping with `harfrust` instead of `rustybuzz`, because `rustybuzz` is no longer maintained (RUSTSEC-2026-0206; 6.4 point 5, ADR-0020).
- New crate `spork-data` (CSV, TSV, XLSX with `csv`, `encoding_rs`, `calamine`), which 3.2 does not foresee. For large VDP jobs `spork-pdf` writes the pages itself onto a qpdf base instead of building everything in qpdf, because qpdf keeps about 2.2 KB per page (ADR-0021).
- CIP4 schemas not in `fixtures/schemas/` (8.4) but fetched at test time, because their license requires a membership (ADR-0022).
- Job report without Typst (8.7): PDF from an own drawing description; the HTML template is customisable (ADR-0023).
- Pre-release 0.1 through its own workflow `preview.yml` with archives instead of installers; `release.yml` with installers and signing stays with M13 (9.5, 9.7). New folder `packaging/cli/`. Pre-releases are created when a new 0.x version is merged to `main`, not by a tag (9.5 foresees tags), because cloud sessions may not push tags.
- Fold catalog under `fixtures/folds/` instead of `resources/library/folds/` (M4 task in 10-meilensteine): it is a test oracle, not a library asset.
- Session client (`SessionHandle`, `MockSession`, recording) in `crates/spork-session` instead of `app/src/session/` (3.3), so that recording, service and CLI work without the app (ADR-0024).
- Toolkit spike in `spikes/` (one crate per candidate plus a common core) instead of one crate `spork-app` per candidate: this keeps `app/` free for the chosen app, and both candidates use the same logic and measurement.
- Documentation in English from 2026-12-10 instead of German (plan 0.2, owner's decision, ADR-0025). German files are translated step by step, one whole file at a time.

## Open points
- PPF fold sequences inexact or missing in three cases (spec exports section 5, "Offen"): unequal panel widths (up to 2 mm off), the same signature several times on the press sheet (one block around all copies, head-to-head copies without rotation) and folded products from montage pages (no fold sequence). The export needs frame, rotation and the actual fold positions per copy from the engine – with M6b or on request.
- Catalog ids for cross fold 16/32, gate fold 8, roll fold 6/8 and zigzag fold 8: they match the catalog drawing only rotated or turned. The JDF export would have to include this position in `Orientation` (spec exports section 3) – with M6b or on request.

Later:
- Message text `E_INVALID_VALUE`: it names only `{ $value }`. Messages with field and reason (marks, profiles, signatures, VDP binding) therefore show a gap. Texts per field and reason (DE/EN) – with the message list of the UI (M7).
- VDP with object streams or linearisation: the qpdf post-pass holds the whole file (about 15 KB per record). The memory promise therefore holds only without these options (ADR-0021). A remedy would be an own writer for object streams – with the service (M12).
- Open a data source (`spork_data::DataSet` to `Input.records`) in app and service – with their commands (M7 ff.). The CLI does it since M6a.
- Check dimensions and position of the bundled cutter profiles (`resources/library/marks/markset.cutter.*.json`, spec marks 7.14) against the manufacturers' documents. Today they are starting values from public information – before version 1.0.
- `E_SOURCE_ENCRYPTED` is so far reported only by the CLI (since M6a). Hotfolder and app set the message with their commands (8.x, M7 ff.).
- Screen reader, keyboard, dead keys and IME on real computers with `spike-egui` and the design prototype (checklist steps 9–18). The shell spec is done; the test on real computers belongs to acceptance point 3, at the latest before M7.
- Start-up (M7a): `--startup-report` measures settings, render worker, window, fonts and first frame. The phase "first thumbnail" is added with the tile service (M8). Measured once in a debug build under Xvfb with software Vulkan: window visible at 381 ms. The 300 ms target belongs to the release build on the reference computer (ADR-0013); CI stores the values per system with M7d, when the shell is the default and CI can start it.
- Window state (M7a): position, size and maximised state are restored; a saved position on a screen that is gone is left to the window system (it moves such a window back). Checking it against the real screen list needs winit's monitor list, which eframe does not give before the window exists – decide with the settings page (M7e) whether a reset ("centre window") is enough.
- System language (M7a): `language = null` follows the locale variables (`LC_ALL`, `LC_MESSAGES`, `LANG`); on Windows these are usually unset, so it falls back to English until the settings page offers the choice (M7e) or a safe locale query is added.
- Performance budgets (9.4): CI checks the budgets themselves today. Failing on more than 20 % regression needs stored reference values per runner type – with the app budgets (cold start, frame rate) in M7/M8.
- **English gaps (ADR-0025),** each closed by the milestone that works on the area, all by M13:
  - names of the built-in library assets (presets, marks, mark sets, templates) are German only (`resources/library/`);
  - hard-coded German start error of the viewer (`app/src/viewer/mod.rs`);
  - UI specs give many labels only in German; the English text follows the glossary (M7–M11);
  - plan, specs and ADRs 0001–0024 are German; translated step by step (ADR-0025 point 2).
- No. 8: confirm "GPL-3.0 or later" (before the first public release).
- No. 9: real, anonymised test jobs for acceptance point 2 (before M5).
- No. 10: target environment for the hotfolder (before M12).
- Apple developer account, SignPath application (before M13); beta testers (before M15); pictogram license (M13); short legal review of the AGPL worker (before M15).

The full list is in `docs/plan/12-risiken-glossar.md` section 12.2.
