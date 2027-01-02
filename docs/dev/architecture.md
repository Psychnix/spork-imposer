<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Architecture in short

An overview for new contributors. The full picture is in the plan (`docs/plan/03-architektur.md`, German); the reasons are in the ADRs (`docs/adr/`).

## Programs
| Program | Crate | What it does |
|---|---|---|
| `spork-app` | `app/` | Desktop app in Rust with egui (ADR-0013, ADR-0017) |
| `spork` | `spork-cli` | Command line; also the PDF worker of app and service (`spork __worker`) |
| `spork-render-worker` | `spork-render-worker` | Draws pages with PDFium in its own process (ADR-0005) |
| `spork-hotfolderd` | `spork-hotfolderd` | Hot folder service without a window |
| `spork-tray` | `spork-hotfolderd` | Notification area icon for the service |
| `spork-sep-worker` | `spork-sep-worker` | Optional separations with MuPDF, AGPL, separate process (ADR-0006); not shipped in 0.9 |

## Layers
```
app  ───────────┐            spork-hotfolderd ── spork-automation
  │             │                    │
spork-canvas    └── spork-session ───┘
                      │   │
          spork-engine    spork-library, spork-data, spork-exports
                      │
          spork-model, spork-geom, spork-expr
                      ⋮ child processes (spork-ipc)
          spork __worker: spork-pdf + spork-qpdf     spork-render-worker: PDFium
```

- **Model** (`spork-model`, `spork-geom`, `spork-expr`): the job as data, with schemas and migrations; units and geometry; a small expression language for marks and templates.
- **Engine** (`spork-engine`): turns a job into sheets, slots and marks. Pure and deterministic (ADR-0016): no I/O, no time, no randomness, no unordered maps.
- **Session** (`spork-session`): open jobs, undo and redo, commands, a cache and background tasks. App, CLI and service all talk to it through the same requests (ADR-0015); recordings of real sessions drive the UI tests (ADR-0024).
- **PDF** (`spork-pdf`, `spork-qpdf`): analysis and composition. Source pages are placed as Form XObjects and never changed. This code runs only in the worker process of the command line, so a broken PDF cannot take the app or the service down (ADR-0014, ADR-0019).
- **Exports** (`spork-exports`): JDF, XJDF, CIP3 PPF, cutting data, proofs and the job report.
- **Automation** (`spork-automation`, `spork-hotfolderd`): hot folders, rules, queue, post actions and the IPC with app and notification icon.
- **App** (`app/`): shell with docks and workspaces, canvas, panels, inspector, command registry, menus and key maps. Texts come from Fluent files in `resources/i18n/` (ADR-0008).

## Where to find things in the app
| Folder | Contents |
|---|---|
| `app/src/shell` | Window, title bar, docks, status bar, toasts, first start |
| `app/src/commands` | Command registry, menus, key maps, command palette |
| `app/src/canvas` | View modes, tools, gestures, overlays |
| `app/src/panels`, `app/src/inspector` | Panels and the inspector |
| `app/src/session` | Connection to the session thread, slices, tasks |
| `app/src/render` | Tiles from the render worker |
| `app/src/automation` | Automation workspace: rules, queue, service control |
| `app/src/help` | Help anchors (F1) |

## Resources
`resources/library` holds the built-in presets (paper, marks, fold schemes, templates), `resources/fonts` the bundled OFL fonts, `resources/i18n` the texts, `resources/help` the manual and `resources/examples` the example jobs.

## Tests
Unit and property tests live next to the code. Golden files check the engine and the exports byte for byte; a QR code oracle checks that every page lands where it should. UI tests run headless with egui_kittest and compare image snapshots. Slow measurements and nightly runs are marked `measure_` and `nightly_`; see [building.md](building.md).
