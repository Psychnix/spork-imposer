<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Spec: Packaging, updates, manual and translation (M13)

> M13, written by Opus. Carried out in M13 (Block B rules). Basis: plan 9.5, 9.6, 9.7, 10.7 and chapter 11; ADR-0005 (supported systems), ADR-0012 (no telemetry), ADR-0014 (foreign PDFs only in child processes), ADR-0016 (determinism), ADR-0025 (English documentation), ADR-0026 (CI scope); specs `ui/files.md` 8 (help) and 13 (file types), `hotfolder.md` 9 (services) and 11.2 (notification area). Catalog entry K03.

## 1. Principles
1. **One build, many wrappers.** Every package of a release holds the same programs, built once per target by `release.yml`; installers only wrap them. A package never builds anything itself.
2. **No network without consent** (ADR-0012). The installers do not download anything. The app reaches the network only for the opt-in update check (section 6) and for targets the user sets up (webhooks).
3. **Unsigned is allowed, silent is not.** Signing runs when its secrets exist (section 5). Without them the release is built unsigned, and its notes say so and explain how to open the program anyway.
4. **User data stays.** Uninstalling removes the programs and what the installer wrote, never `<data>`, `<config>`, the user library, hot folder configurations or logs.
5. **Nothing is started behind the user's back.** The installers do not install or start the hot folder service and do not switch on autostart of the notification area. Both stay explicit steps (`spork-hotfolderd service install`, the setting in the Automation workspace).
6. **Reproducible.** `SOURCE_DATE_EPOCH` is the commit time of the tagged commit. Archives list their files in sorted order with fixed times where the format allows it.

## 2. Content of a package
| File | Role | Source |
|---|---|---|
| `spork-app` | desktop app | `app` |
| `spork` | command line, PDF worker (hidden `worker` command) | `crates/spork-cli` |
| `spork-render-worker` | render worker with PDFium | `crates/spork-render-worker` |
| `spork-hotfolderd` | hot folder service | `crates/spork-hotfolderd` |
| `spork-tray` | notification area without a console window | `crates/spork-hotfolderd` |
| PDFium library | loaded only by the render worker | `cargo xtask fetch-pdfium` (pinned, checksum) |
| `resources/` | `i18n`, `fonts`, `library`, `examples` (from `cargo xtask gen-examples`), `help/<lang>/` (section 7) | repository, built |
| `licenses/`, `THIRD-PARTY-*.html` | license texts and notices | `packaging/licenses.sh`, `cargo-about` |

- `spork-sep-worker` (AGPL) is not part of 0.9; it comes with M14 as its own download.
- The programs lie next to each other (render worker and PDFium next to `spork` and `spork-app`, ADR-0014), `resources/` next to them; inside the macOS bundle `Contents/MacOS/` and `Contents/Resources/` (`files.md` 8.1).
- The program version is the workspace version (`Cargo.toml`); `spork --version` and the About dialog show it with the commit.

## 3. Installers
### 3.1 Windows (x86_64)
- **NSIS installer** `SporkImposer-<version>-windows-x64-setup.exe`: for the current user (default, into `%LOCALAPPDATA%\Programs\Spork Imposer`) or for all users (`%ProgramFiles%\Spork Imposer`, asks for elevation).
- **MSI** `SporkImposer-<version>-windows-x64.msi`: for all users, for administrators who deploy software; same files and entries.
- Both: start menu entry, optional desktop icon, uninstaller in "Installed apps", file types `.spork`, `.sporkpack`, `.spork-template` with icon and "Open with Spork Imposer" (`files.md` 13), optional "Add `spork` to PATH" (off by default).
- An update installs over the old version without uninstalling first; settings stay.
- Tool choice (NSIS, the MSI toolset) and its licenses are recorded in an ADR of that part; every tool is pinned by version and checksum.

### 3.2 macOS (13 or later, ADR-0005)
- **App bundle** `Spork Imposer.app` as a universal binary (`arm64` and `x86_64`, `lipo`), `CFBundleIdentifier` `org.spork-imposer.app`, the document types of `files.md` 13 in `Info.plist`, `LSMinimumSystemVersion` 13.0.
- The bundle holds all programs of section 2 in `Contents/MacOS/`. `spork-tray` keeps its activation policy "Accessory" (no Dock icon).
- **Open files:** the app handles the system event for opening files (Finder, Dock, `open -a`). It goes the same way as program arguments (`files.md` 13.1): a running app takes the files, else the app starts with them. This closes the deviation from M11f1.
- **DMG** `SporkImposer-<version>-macos-universal.dmg` with the bundle and a link to `/Applications`.
- The command line is not put on the PATH; the manual shows the link command.

### 3.3 Linux (x86_64, glibc 2.35 or later)
- **AppImage** `SporkImposer-<version>-x86_64.AppImage`, built as the test AppImage (9.5) but with all programs of section 2. `AppRun` starts `spork-app`; `AppRun spork …`, `AppRun spork-hotfolderd …` and `AppRun spork-tray` start the others.
- **deb** and **rpm** `spork-imposer_<version>_amd64.deb`, `spork-imposer-<version>.x86_64.rpm`: programs under `/usr/lib/spork-imposer/`, links in `/usr/bin/` for `spork`, `spork-app`, `spork-hotfolderd`, `spork-tray`, `resources` under `/usr/share/spork-imposer/`, desktop file, icon, MIME types for the file types, the systemd units and the sysusers file from `packaging/linux/` (installed, not enabled).
- **Flatpak manifest** `packaging/linux/flatpak/org.spork_imposer.App.yml` for Flathub (section 8), built in CI with `flatpak-builder` as a check; the Flatpak itself is published by Flathub, not by this repository. Inside the sandbox the hot folder service runs only as "in the app" (`hotfolder.md` 9.2); the manual says so.
- The autostart entry of the notification area (`tray::autostart`) names the AppImage through `$APPIMAGE` with the argument `spork-tray`, not the temporary mount folder (open point of M12e4b).

## 4. Release workflow `release.yml`
- **Trigger:** a tag `v*` on `main`. A tag with a pre-release part (`v0.9.0-beta.1`) or a version below 1.0 makes a GitHub pre-release. `preview.yml` is removed when `release.yml` has produced its first release.
- **Jobs:** version check (tag = workspace version) → notices → build per target (Linux x86_64, Windows x86_64, macOS arm64 and x86_64) → installers per system (macOS joins both builds to one universal bundle) → checks (section 4.1) → SBOM, checksums, signatures → release.
- **Actions** are pinned by commit SHA (the open TODO in `preview.yml`).
- **SBOM:** `cargo-cyclonedx` per shipped program, one JSON file per program in the release.
- **Checksums:** `SHA256SUMS` over every asset, plus `SHA256SUMS.sig` when the signing key exists (section 5).
- **Changelog:** `git-cliff` from the Conventional Commits since the last tag, configuration `cliff.toml`, written in English (ADR-0025).
- **Update manifest:** `update.json` and `update.json.sig` (section 6.2) as assets of the release itself, and, as the last step after publishing, copied with `gh release upload --clobber` to the fixed release `update-manifest` as `beta.json` (every release) and `stable.json` (only releases without a pre-release part from 1.0 on), each with its `.sig`. `update-manifest` is a normal release (neither pre-release nor draft) with no installers, marked "not latest", and the job creates it if it is missing.

### 4.1 Checks before publishing
1. Each installer installs without interaction in the runner (NSIS `/S`, `msiexec /qn`, DMG mount and copy, `dpkg -i`, `rpm -i` in a container, AppImage run).
2. From the installed location: `spork --version`, `spork template list`, `spork impose` of the test PDF, `spork-app --check`, `spork-hotfolderd --version`, `spork-tray --help`.
3. `spork-app --startup-report` under Linux with `xvfb`.
4. Uninstalling leaves a prepared `<data>` folder untouched.
5. The version in each installer's metadata equals the tag.

## 5. Signing hooks
| Secret | Use | Without it |
|---|---|---|
| `WINDOWS_SIGN_*` (SignPath project, later) | sign `.exe`, `.msi` and the programs | unsigned; the notes explain SmartScreen |
| `APPLE_DEVELOPER_ID_CERT`, `APPLE_DEVELOPER_ID_PASSWORD`, `APPLE_TEAM_ID`, `APPLE_NOTARY_*` | `codesign` with hardened runtime, `notarytool`, `stapler` | unsigned; the notes explain "Open" in the context menu |
| `RELEASE_SIGNING_KEY` (Ed25519, minisign format) | sign `SHA256SUMS` and `update.json` | no `.sig` files; the update check refuses the manifest (section 6) |
| `GPG_PACKAGE_KEY` | sign deb and rpm | unsigned packages |

- Secrets are read only in the job that needs them, never echoed, never written to a file outside a temporary keychain or key file that the job deletes, never passed on the command line where the runner logs it.
- `docs/dev/release.md` names each secret, where it comes from and how to rotate it. The public half of `RELEASE_SIGNING_KEY` is checked in (`packaging/release-key.pub`) and compiled into the app.

## 6. Update check (opt-in)
### 6.1 Behaviour
- Runs only when `settings.update_check` is on: once at start, at most once per 24 hours (time of the last check in `<data>/update-check.json`), in a background thread.
- `help.check_updates` checks once on demand, also when the setting is off (`commands.md`), and always answers with a toast ("Spork Imposer <version> is the newest version", the new version, or the error).
- A found update shows a bar in the status area: version, "Show release notes" and "Download" (both open the release page in the system browser) and "Skip this version" (remembered in `update-check.json`). The app never downloads or installs anything itself in 0.9.
- The settings group "Updates" shows the address that is checked and the sentence that nothing else reaches the network.
- The request is one HTTPS GET for the manifest and one for its signature, with the user agent `SporkImposer/<version>` and nothing else: no identifiers, no system data, no cookies. Proxies of the system are used as `ureq` does.
- Errors of the automatic check (offline, timeout 10 s, bad signature) are only logged; a bad signature is logged as a warning.

### 6.2 Manifest
- Address: `https://github.com/Psychnix/spork-imposer/releases/download/update-manifest/stable.json` (stable) and `…/update-manifest/beta.json` (beta), plus `.sig`. The fixed tag is needed because GitHub's `releases/latest` never selects a pre-release, and every release below 1.0 is one (section 4). A setting `update_channel` chooses "stable" or "beta"; the default is "beta" for builds below 1.0 and "stable" from 1.0 on. The beta manifest always names the newest release of either kind, so a beta user is also told about a newer stable release. Until the first stable release `stable.json` does not exist; the check treats the answer 404 as "no update", not as an error.
- Content: `{ "version": "0.9.0", "channel": "beta", "published": "2027-…", "notes_url": "…", "download_url": "…" }`.
- The signature file is a minisign signature of the exact manifest bytes; the app checks it against the compiled-in public key before it reads the JSON. A manifest without a valid signature is ignored. Only a version greater than the running one (SemVer order) counts.
- Crates: `ureq` (already used, ADR-0029) and a minisign verifier (license checked with `cargo deny`).

## 7. Manual
- **Sources:** mdBook books in `docs/user/en/` and `docs/user/de/` (English first, ADR-0025 point 2.1; German follows in the same milestone). `docs/user/hotfolder-service.md` moves into the books.
- **Chapters:** getting started (install per system, first start, the example jobs), the window and workspaces, each workspace, each panel (one page per panel, as the placeholder pages now), the inspector, imposition topics (signatures, step and repeat, cut and stack, gang run, tiling, creep, marks, variable data, output, exports), the command line, hot folders and the service, keyboard shortcuts (generated from the command table), settings, files and folders, privacy (no telemetry; what lies in the cache, logs and `<data>`; how to delete it), troubleshooting and the diagnostic package, licenses.
- **Anchors:** each `help_id` of `app/src/help/anchors.rs` is an explicit `<a id="…"></a>` in the Markdown of its page. Page names stay as now (`panel-<name>.html`), so `anchors.rs` does not change.
- **Build:** `cargo xtask gen-help` runs `mdbook build` (pinned version) for both books into `target/help/<lang>/`; packages copy that into `resources/help/<lang>/`. The checked-in placeholder pages are removed; a development build without a built manual shows the existing toast.
- **Tests:** `every_help_id_resolves` becomes mandatory and reads the Markdown sources (every `help_id` has its page and its anchor in both books); a CI step builds both books and checks internal links.
- **License:** CC BY-SA 4.0 for the text (chapter 11), code examples GPL-3.0-or-later; the books say so on their first page.

## 8. Distribution and website
- **winget:** a manifest `packaging/winget/` for the NSIS installer, submitted to `microsoft/winget-pkgs` by hand after a release (no bot in 0.9).
- **Homebrew:** a cask `packaging/homebrew/spork-imposer.rb` for the DMG, submitted by hand.
- **Flathub:** the manifest of section 3.3 and the AppStream metadata `org.spork_imposer.App.metainfo.xml` (checked with `appstreamcli validate` in CI).
- **Website:** GitHub Pages from a workflow `pages.yml`: a start page (what the program does, screenshots from the snapshot baselines, downloads of the latest release) and both manuals. No trackers, no external fonts or scripts.
- Submissions to winget, Homebrew and Flathub need the owner's account; the repository only holds the files.

## 9. Translation
- **Completeness in CI:** the existing test `languages_have_the_same_messages_and_variables` is extended: the same attributes per message, no empty values, no English value equal to its German one except a list of allowed words (names, units, codes).
- **Built-in library names:** the built-in assets (presets, papers, presses, marks, mark sets, templates, fold schemes) keep their German `name` in the file; the app and the CLI show the Fluent message of the current language when it exists, else the name from the file. The message id is `library-` and the asset id with every character outside `A–Z a–z 0–9 - _` replaced by `-`, because Fluent ids cannot hold dots (`mark.bleed` → `library-mark-bleed`). User assets and marks copied into a job keep their own names; the JSON output of the CLI keeps the name from the file. No change in `spork-model`.
- **Viewer:** the hard-coded German start error of the viewer gets a message in both languages.
- **Weblate:** `docs/dev/translation.md` describes the components (one per `.ftl` file, file mask `resources/i18n/*/<file>.ftl`, base language German), the workflow (Weblate commits to a branch, a PR per batch) and the rule of chapter 11 (a language ships at 90 % translated and reviewed). Setting up the Weblate project needs the owner's account.

## 10. Community files
- `CONTRIBUTING.md` (setup, `cargo xtask` commands, architecture overview with links, conventions of `CLAUDE.md` in human words, test duties, i18n workflow, DCO with `Signed-off-by`), `CODE_OF_CONDUCT.md` (Contributor Covenant 2.1 with its attribution, CC BY 4.0), issue templates (bug with the diagnostic package hint, feature request as a requirement: step, input, expected result, acceptance test; print shop workflow), pull request template, `docs/dev/labels.md` (`area/*`, `good first issue`, `needs-spec`).
- Developer documentation in `docs/dev/`: architecture (chapters 03 and 04 in short, English), building per system, releasing (section 5), translation (section 9).
- `SECURITY.md` exists since M0.

## 11. Acceptance (plan 10, M13)
1. A tag `v0.9.0-beta.1` on a test fork or with `workflow_dispatch` produces installers for all three systems that pass the checks of 4.1.
2. Both manuals build, every `help_id` resolves, the website builds.
3. 100 % German and English keys with the checks of section 9.
4. The update check finds a newer version from a test manifest signed with a test key, refuses a manifest with a broken signature and makes no request while the setting is off (test with a local server).
5. After the merge of the acceptance part: version 0.9.0, tag `v0.9.0`, pre-release "0.9 Beta" with installers, for print shops (10.7).

## 12. Open decisions of the owner
- Apple Developer account (99 USD a year) and SignPath application (9.7, risk R7): without them 0.9 ships unsigned (principle 3).
- Accounts for Weblate, winget, Homebrew and Flathub submissions.
- Name check of "Spork Imposer" and the logo (chapter 11).
- Pictogram license (GPL-3.0 or CC BY-SA 4.0).
