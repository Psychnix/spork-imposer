# ADR-0027: System file dialogs with `rfd`

## Status
Accepted

## Date
2026-12-16

## Context
The file commands (`file.open`, `file.save_as`, `file.export` without a job file) need a dialog to choose a file or a folder (`docs/specs/ui/files.md` 2.1, `commands.md` 3). Plan 7.1 rule 8 allows the dialogs of the operating system as modal windows. The app is egui on Windows, macOS and Linux (X11 and Wayland); the Linux build must not need GTK at build time, because the CI images and the test package carry none (ADR-0018 keeps native dependencies out of the system).

## Decision
1. **The dialogs come from the crate `rfd` 0.18** (MIT) with `default-features = false` and the features `xdg-portal` and `wayland`. On Linux it talks to the desktop portal over D-Bus; on Windows and macOS it uses the system dialogs. `cargo deny` accepts it (licenses, advisories, bans, sources); the lock file gains `rfd` and `objc2-uniform-type-identifiers`.
2. **A dialog is started on the thread of the window and awaited on a worker thread:** the asynchronous interface of `rfd` makes the dialog when its method is called (some systems need that on the thread of the window), and a small own `block_on` on the worker waits for the answer, which comes back by a channel, so the frame never waits for a dialog. A second dialog is not started while one is open. The shell asks through a trait `Picker` (`app/src/shell/files.rs`); the tests replace it by a script that answers with a path or a cancel, and no test opens a real dialog.
3. **A dialog that cannot open is a cancel.** Without a portal on Linux the dialog does not appear and the command ends as if the user cancelled; nothing is written.
4. **The dialogs offer `*.spork`** for jobs and a folder chooser for the output folder; the filter for packs (`*.sporkpack`) comes with M11.

## Consequences
- The native dialogs cannot be tried in the cloud container (no desktop, no portal). The first run on a desktop shows whether they open on each system; the flows around them (questions, chains of save and close, recent files, export) are covered by tests with the scripted picker.
- A user without a desktop portal on Linux cannot choose a file by dialog; they can still open a job by dropping the file onto the sheet.
- The typed-path fields of the settings page (import and export of keymaps and workspaces) and "Check links" stay as they are and move to the dialog in their own parts.

## Alternatives/Fallback
- `rfd` with the GTK3 backend: rejected, it needs the GTK development files at build time.
- A file browser drawn in egui: rejected for now; it would have to be written and tested for three systems and would not know the places of the system. It stays the fallback if the portal turns out to be unreliable.
- `native-dialog` and `tinyfiledialogs`: not chosen; `rfd` has the larger user base and the asynchronous interface.

## References
- [`docs/specs/ui/files.md`](../specs/ui/files.md), [`docs/specs/ui/commands.md`](../specs/ui/commands.md)
- `app/src/shell/files.rs`, `app/src/shell/chrome/files.rs`
