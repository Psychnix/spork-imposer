# 03 – Architektur & Tech-Stack

> Modell: **Opus** (M1 Tech-Spike, M2). Jede Entscheidung hier wird in M0/M1 als ADR in `docs/adr/` festgehalten.

## 3.1 Entscheidungen (ADR-Kandidaten)
| ADR | Entscheidung | Begründung | Fallback (wenn Spike M1 scheitert) |
|---|---|---|---|
| 001 | **Lizenz GPL-3.0-or-later** für alles Eigene | Benutzerentscheidung; Forks bleiben offen; kompatibel mit Apache/MIT/BSD/MPL/LGPL-Bibliotheken | – |
| 002 | **Rust-Kern** (Engine, PDF, Session, CLI, Hotfolder) | Ein Kern für GUI/CLI/Dienst, Performance, Sicherheit, gute FFI | – |
| 003 | **Tauri v2 + React 19 + TypeScript (strict) + Vite** als App-Shell | Web-UI-Technik mit großem Komponenten-Ökosystem (Docking, zugängliche Bedienelemente, Komponententests), kleine Binaries, Rust-Backend direkt; UI bleibt shell-agnostisch (Bridge-Abstraktion) | **Electron** (gleicher UI-Code; Rust-Kern als Sidecar über die Session-RPC, ADR-015), falls WebKitGTK/Linux bzw. WebView-Performance nicht reicht |
| 004 | **qpdf (Apache-2.0, C++)** als PDF-Kompositions-Engine über eigene schmale C++-Shim-Schicht (`cxx`) | Goldstandard für strukturtreues Umschreiben (Form-XObjects via `getFormXObjectForPage`, `copyForeignObject`, Reparatur defekter PDFs, >2 GB, Annotation-Flattening) | **lopdf** (MIT) + eigene Page→XObject-Konvertierung |
| 005 | **PDFium** (BSD/Apache) via `pdfium-render` (MIT/Apache) für Rendering & Objekt-Analyse, in **Render-Worker-Prozessen** | Schnell, robust, permissiv; Worker-Prozesse lösen Thread-Unsicherheit + Absturzisolation + Parallelität | `hayro` (Rust) beobachten |
| 006 | **MuPDF (AGPL-3.0)** nur als **optionaler separater Worker-Prozess** `spork-sep-worker` für Separationen, Überdrucken-Vorschau, Farbauftrag/TAC, CIP3-Farbzonen-Vorschaubilder | Einzige OSS-Option für Separationen mit Tempo; Prozessgrenze hält Hauptprogramm reines GPL-3.0, Komponente klar getrennt lizenziert | Ghostscript `tiffsep` als externes Werkzeug |
| 007 | **dockview** (nur MIT-Pakete, **nie** `dockview-enterprise`) | Docking, Floating, Popout-Fenster, Serialisierung | FlexLayout (MIT) |
| 008 | **Fluent** (Project Fluent, Apache-2.0) für i18n in Rust (`fluent-rs`) **und** TS (`@fluent/react`) | Eine Übersetzungsquelle für UI, CLI, Engine-Meldungen; Weblate-Support | i18next |
| 009 | **Canvas2D** (kein WebGL) für die Bogenansicht; Kacheln/Thumbnails werden **nativ** von PDFium gerendert und per Custom-Protocol als Rohdaten geliefert | Umgeht WebKitGTK-WebGL-Probleme (laut Tauri-Doku), bleibt schnell, da nur Bitmaps + Vektor-Overlays komponiert werden | OffscreenCanvas im Worker |
| 010 | **libzint** (BSD-3, C, vendored) für Barcodes mit Vektor-Ausgabe | Lineare, gestapelte, 2D- und Postcodes (Umfang laut Kap. 02, Bereich F) ohne eigene Encoder, Vektorausgabe → PDF-Pfade | `rxing`/`qrcodegen`, sofern sie diesen Umfang abdecken |
| 011 | **Kein JDFLibJ** (CIP4-Lizenz mit Mitgliedschaftsklausel, vermutlich GPL-inkompatibel) – eigener (X)JDF-Serializer aus den XSDs | Lizenzhygiene | – |
| 012 | **Keine Telemetrie.** Keine unaufgeforderten Netzwerkzugriffe: nur der Update-Check (opt-in) und Ziele, die Benutzer oder Admin selbst einrichten (Webhooks im Hotfolder) | Vertrauen, Datenschutz, Druckereien mit Kundendaten | – |
| 013 | *(geplant in M1)* **Mehrfenster-Technik:** dockview-Popout oder eigenständige Fenster mit gespiegeltem Session-Zustand | Zweites Fenster auf allen drei Systemen (7.3, R15) | Electron (ADR-003), wenn beides scheitert |
| 014 | **Kein C/C++-PDF-Parser im Hauptprozess.** qpdf, PDFium und MuPDF lesen fremde Dateien nur in Kindprozessen; alle qpdf-Arbeit läuft über die CLI als Worker | Kunden-PDFs sind nicht vertrauenswürdig; ein Absturz oder Hänger darf weder App noch Hotfolder-Dienst mitreißen; GUI und CLI nutzen denselben Exportweg | In-Prozess-Aufruf, falls die Startkosten des Kindprozesses im Spike stören |
| 015 | **Session-RPC ohne festen Transport.** Befehle und Ereignisse sind serde-Typen; Tauri-Commands, lokaler Socket, stdio-Sidecar und später REST sind dünne Adapter | Hält den Electron-Fallback billig, bedient App ↔ Dienst und spätere REST-API mit einer Schnittstelle | – |
| 016 | **Determinismus-Regeln** (geordnete Maps, `libm` für freie Winkel, feste Rundung beim Schreiben, `IdGen`, `now` als Parameter) | Bitidentische Ausgabe über Plattformen, stabile Golden-Tests, reproduzierbare Hotfolder-Läufe | – |

## 3.2 Repository-Struktur (Monorepo)
```
spork-imposer/
├─ Cargo.toml                    # Workspace, gemeinsame Lints/Profile
├─ rust-toolchain.toml           # gepinnte stable-Version (MSRV)
├─ package.json / pnpm-workspace.yaml
├─ crates/
│  ├─ spork-geom/                # Einheiten, Längen-Parser, Geometrie, Transformationen
│  ├─ spork-model/               # Domänenmodell (Kap. 04), serde, schemars, Migrationen
│  ├─ spork-expr/                # Mini-Ausdruckssprache (Einheiten-Mathe, Marken-Bedingungen, Templates)
│  ├─ spork-engine/              # Imposition (Kap. 05), rein & deterministisch
│  ├─ spork-pdf/                 # Analyse + Komposition (nutzt spork-qpdf, spork-barcode, Fonts) – nur von der CLI gelinkt, nie von App oder Dienst
│  ├─ spork-qpdf/                # cxx-Shim um qpdf C++-API + vendored Build (qpdf, zlib, libjpeg-turbo)
│  ├─ spork-barcode/             # libzint-FFI → Vektor-Primitive
│  ├─ spork-render/              # RenderService-Trait, PDFium-Backend, Worker-Protokoll, Kachel-Cache
│  ├─ spork-render-worker/       # Binary: PDFium-Worker-Prozess
│  ├─ spork-sep-worker/          # Binary (AGPL-3.0!): MuPDF-Separationen – eigenes LICENSE, optional
│  ├─ spork-exports/             # JDF 1.7, XJDF 2.x, CIP3 PPF, DXF/SVG/CSV-Schnittdaten, Berichte
│  ├─ spork-library/             # Bibliothek (Presets) laden/speichern/überlagern (eingebaut/Team/Benutzer)
│  ├─ spork-session/             # Offene Jobs, Undo/Redo, Befehle, Inkrement-Cache, Hintergrundaufgaben
│  ├─ spork-automation/          # Hotfolder-Watcher, Queue, Regeln, Sidecar-Dateien
│  ├─ spork-i18n/                # Fluent-Bundles für Rust-Seite
│  ├─ spork-cli/                 # Binary `spork` – zugleich PDF-Worker für App und Dienst (`spork __worker …`)
│  └─ spork-hotfolderd/          # Binary: Hotfolder-Dienst (headless, Service-Integration)
├─ app/
│  ├─ src-tauri/                 # Tauri-Backend: Commands, Events, Custom-Protocol, Menüs, Fenster
│  └─ ui/                        # React-Frontend (siehe 3.5)
├─ resources/
│  ├─ library/                   # eingebaute Presets (Pressen, Papiere, Formate, Falzschemata, Marken, Vorlagen)
│  ├─ fonts/                     # OFL-Schriften für Marken (z. B. Inter, Noto Sans, DejaVu Sans Mono)
│  ├─ i18n/{de,en}/*.ftl         # Fluent-Dateien (gemeinsam für Rust & UI)
│  └─ samples/                   # Beispielaufträge + generierte Beispiel-PDFs
├─ schema/                       # job.schema.json, template.schema.json, hotfolders.schema.json, sidecar.schema.json (generiert, versioniert)
├─ fixtures/                     # Test-PDF-Generator-Ausgaben (gitignored) + Golden-Dateien (versioniert)
├─ xtask/                        # cargo xtask: gen-fixtures, gen-schema, gen-bindings, bundle, release
├─ docs/  (plan/, adr/, specs/, user/, dev/, STATUS.md)
└─ .github/ (workflows/, ISSUE_TEMPLATE/, PULL_REQUEST_TEMPLATE.md)
```

## 3.3 Prozessmodell
```
┌──────────────────────── Desktop-App (Tauri) ─────────────────────────┐
│ WebView(s) (React UI) ── Session-RPC (JSON) ──► Rust-Main             │
│        ▲                                         ├─ spork-session      │
│        └── Bitmaps (Transport laut M1-Messung) ◄─├─ spork-engine       │
│                                                  └─ Worker-Verwaltung  │
└───────────────┬──────────────────────┬──────────────────────┬─────────┘
                ▼                      ▼                      ▼
     spork-render-worker ×N     spork (CLI) als         spork-sep-worker
     (PDFium)                   PDF-Worker (qpdf)       (MuPDF, optional)

spork (CLI)       → Engine + qpdf im selben Prozess; die CLI ist selbst die Isolationsgrenze
spork-hotfolderd  → startet je Auftrag einen CLI-Kindprozess; die App verbindet sich per Session-RPC über einen lokalen Socket
```
- **Regel (ADR-014):** Im Hauptprozess der App und im Dienst läuft kein C/C++-PDF-Parser. Fremde Dateien werden nur in Kindprozessen gelesen. Reine Rust-Decoder (Bilder) und libzint (verarbeitet nur eigene Daten) dürfen im Hauptprozess laufen. Eine zusätzliche Sandbox der Worker auf Betriebssystemebene ist ein 1.x-Thema.
- **Render-Worker:** N = min(CPU-Kerne − 1, 4). Stürzt ein Worker ab, wird er neu gestartet und die Kachel neu angefordert; scheitert sie erneut, erscheint die Meldung „Seite X konnte nicht gerendert werden“. Das Protokoll ist versioniert.
- **Kachel-/Thumbnail-Cache:** Key = (SourceHash, Seite, Skalierungsstufe, Kachel-Index, Renderoptionen). RAM-LRU (Standard 512 MB) plus Disk-Cache im Cache-Verzeichnis (zstd, Standard 2 GB, abschaltbar). LOD-Stufen: 128 px, 512 px, 2048 px, darüber 512er-Kacheln.
- **Bitmap-Transport:** Kacheln bleiben klein (512 px, höchstens rund 1 MB roh). Tauri empfiehlt für Binärdaten Rohbytes-Antworten oder Channels; ein Maintainer nennt das eigene URL-Schema als schnellsten Weg, und unter Windows gilt die IPC als langsamer. Belastbare Zahlen gibt es nicht. M1 misst deshalb drei Varianten auf allen drei Systemen und legt eine fest.
- **Export** läuft als Hintergrundaufgabe mit Fortschritt und Abbrechen. Die UI bleibt bedienbar; der Job-Snapshot wird beim Start eingefroren (`Arc<Job>`).
- **Mehrere Fenster:** Der Zustand liegt in der Session (Job, Auswahl, aktiver Bogen), nicht im Fenster. Jedes Fenster ist nur eine Ansicht darauf.
  - Bevorzugt: dockview-Popout. Tauri bietet dafür seit Version 2.8 einen Handler für `window.open`. Ob das neue Fenster auf allen drei Systemen vom Hauptfenster aus skriptbar bleibt, ist nicht belegt.
  - Rückfall: eigenständige Tauri-Fenster mit eigener Webview, die denselben Session-Zustand spiegeln. Das funktioniert sicher, kostet aber eigenes Layout-Management je Fenster.
  - M1 entscheidet (ADR-013).

## 3.4 IPC-Vertrag (Tauri ↔ UI)
- **Commands:** `session.open/close/save/…`, `job.dispatch(Command)`, `job.begin_tx/commit_tx/cancel_tx`, `job.undo/redo/goto_history`, `job.get_snapshot`, `engine.get_imposed(layout?)`, `library.*`, `render.request_tiles`, `export.start/cancel`, `analysis.*`, `automation.*`, `settings.*`.
- **Events:** `job://changed {job_id, revision, changed_layouts}`, `imposed://updated`, `task://progress`, `source://changed`, `automation://status`, `render://ready`.
- **Typen:** Rust-DTOs → TypeScript via `specta` + `tauri-specta` (generiert in `app/ui/src/bindings.ts`, CI prüft Aktualität). Keine handgeschriebenen Duplikat-Typen. `tauri-specta` ist für Tauri 2 noch ein Release Candidate (rc.29, November 2026): Version festnageln; Rückfall ist `specta` allein mit einem kleinen eigenen Generator für die Befehlsliste.
- **Bridge-Abstraktion** im UI (`ui/src/bridge/`): `TauriBridge` (Produktion), `MockBridge` (Tests/Storybook, liest aufgezeichnete JSON-Fixtures), später ggf. `ElectronBridge`. Kein Komponenten-Code ruft `invoke` direkt.
- **Revisionsnummern:** jede Job-Änderung erhöht `revision`; UI verwirft veraltete Antworten (Race-Schutz beim Ziehen).
- **Ausschnitte statt Gesamtzustand:** Die UI abonniert Ausschnitte (`job.meta`, `pages[range]`, `layout[id]`, `imposed.sheet[id]`, `issues`). Änderungsereignisse nennen die betroffenen Ausschnitte; virtualisierte Panels laden nur, was sichtbar ist. Ein Auftrag mit 5.000 Seiten geht nie als Ganzes über die Brücke.
- **Ansichtszustand** (Auswahl, aktiver Bogen, Werkzeug) gehört zur Session-RPC, damit alle Fenster synchron sind (4.9).
- **Transportunabhängig (ADR-015):** Die Tauri-Commands sind dünne Adapter um die Session-RPC. Dieselbe Schnittstelle bedient den Socket des Dienstes und einen möglichen Electron-Sidecar.

## 3.5 Frontend-Architektur (`app/ui`)
| Bereich | Wahl | Lizenz |
|---|---|---|
| Framework | React 19 + TS strict + Vite | MIT |
| Docking | dockview (core + react) | MIT |
| Zugängliche Primitive | React Aria Components | Apache-2.0 |
| Styling | Tailwind CSS v4 + Design-Tokens als CSS-Variablen | MIT |
| Zustand (UI-lokal) | Zustand + Immer (Selektion, Viewport, Panel-Zustände); Job-Zustand **nur** gespiegelt aus Rust | MIT |
| Virtualisierung | TanStack Virtual | MIT |
| Icons | Lucide + eigenes Imposition-Pictogramm-Set (SVG, im Repo) | ISC / GPL |
| 3D-Falzvorschau | three.js | MIT |
| i18n | @fluent/react (+ gemeinsame .ftl) | Apache-2.0 |
| Tests | Vitest, Testing Library, Playwright (Browser + MockBridge), Storybook (Komponentenkatalog) | MIT |
- **Ordner:** `bridge/`, `commands/` (Registry, Keymaps, Befehlspalette), `workspaces/`, `panels/<name>/`, `canvas/` (Szene, Renderer, Tools, Snapping, Overlays), `inspector/` (Feld-Komponenten, Sektionen pro Entitätstyp), `design/` (Tokens, Komponenten), `i18n/`, `state/`, `features/` (Wizard, Vorschläge, Export …).
- **Canvas-Renderer:** eigener leichter Szenengraph (Bögen → Slots → Bitmaps/Overlays), Dirty-Rect-Rendering, `requestAnimationFrame`-Takt, Bitmaps als `ImageBitmap` (aus `fetch('spork://…')` + `createImageBitmap`), Vektor-Overlays (Marken, Linien, Maße) aus `ImposedJob`. Ziel: 60 fps bei 64 Nutzen + Marken auf Mittelklasse-Hardware.

## 3.6 Querschnitt
- **Fehler:** `thiserror` in Bibliotheken, `anyhow` nur in Binaries; jede Benutzer-Fehlermeldung hat Fluent-Schlüssel + technische Details aufklappbar.
- **Logging:** `tracing` + rotierende Logdateien im Log-Verzeichnis; „Diagnosepaket erstellen“ (Logs + Systeminfo, **ohne** Kundendateien, vom Benutzer geprüft) für Bug-Reports.
- **Absturz:** Panic-Hook schreibt Crash-Datei; Autosave alle 60 s (konfigurierbar) in Recovery-Ordner; beim Start „Wiederherstellen?“.
- **Pfade:** `directories`-Crate (Config/Data/Cache je OS).
- **Sicherheit:** Tauri-Capabilities minimal (kein `fs`/`shell`-Plugin für das Frontend; Dateizugriff nur über eigene Commands mit Pfadprüfung), strikte CSP, keine Remote-Inhalte, ZIP-Entpacken (.sporkpack, .spork-settings) mit Zip-Slip-Schutz, XML-Ausgabe nur über Writer mit Escaping, Hotfolder-Pfade kanonisieren.
- **Updates:** `tauri-plugin-updater` mit signierten Manifesten, **opt-in**, Kanal stable/beta.
- **Betriebssystem-Integration:** Dateizuordnung für `.spork`, `.sporkpack` und `.spork-template` mit eigenen Icons. Einzelinstanz: Ein zweiter Start reicht seine Dateien an die laufende App weiter. Eine PDF auf dem App-Icon startet den Schnellstart.
- **Datenschutz:** Kachel-Cache und Protokolle können personenbezogene Inhalte enthalten (variable Daten). Der Cache-Ort ist dokumentiert; es gibt „Cache leeren“, eine Ablauffrist und die Möglichkeit, den Disk-Cache abzuschalten. Diagnosepakete enthalten nie Kachel- oder Datensatz-Inhalte.
- **Pfade und Dateien:** Unicode-, lange (über 260 Zeichen) und UNC-Pfade unter Windows. Quelldateien werden nie dauerhaft gesperrt (6.3).
- **Sprache und Region:** Zahlen-, Datums- und Papierformat-Darstellung folgen der Sprache; gespeichert wird neutral.
- **Abhängigkeiten nativ:** qpdf, zlib, libjpeg-turbo, libzint vendored & statisch (CMake via `cmake`-Crate); PDFium als vorgebautes Binary (pdfium-binaries, BSD/Apache) mitgeliefert; MuPDF nur im optionalen Worker.

## 3.7 Fremdcode und Lizenzen
- **Bibliotheken vor Eigenbau:** Gepflegte Bibliotheken übernehmen abgegrenzte Aufgaben, wenn Lizenz (9.5), Pflegezustand und deterministisches Verhalten (ADR-016) passen und die Prozessregel aus 3.3 (ADR-014) eingehalten ist. Das gilt auch für Module freier Anwendungen mit kompatibler Lizenz, mit Herkunftsangabe. Sonst Eigenbau (z. B. Ausdrucks-Parser 4.2, (X)JDF-Serializer ADR-011, qpdf-Shim ADR-004).
- **Kompatible Lizenzen:** Abhängigkeiten und Code Dritter brauchen eine Lizenz, die mit GPL-3.0-or-later vereinbar ist; die Erlaubnisliste steht in `deny.toml` (9.5), `cargo deny` prüft sie in jeder PR. Fremder Quelltext im Repository nennt Herkunft, Urheber und Lizenz im Dateikopf und erscheint in den Drittsoftware-Hinweisen; Beiträge laufen über DCO (beides Kap. 11).
- **AGPL:** nur im optionalen `spork-sep-worker` hinter einer Prozessgrenze (ADR-006). In die übrigen Crates gelangt AGPL-Code weder gelinkt noch als Quelltext, weil er die AGPL-Pflichten auf das Hauptprogramm ausdehnen würde.
- **Nutzungsbeschränkte oder unklare Lizenzen** (nicht-kommerziell, quellverfügbar, SSPL, proprietär, CIP4-Lizenz, ADR-011): kein Code, keine Abhängigkeit. Ist eine Lizenz unklar, gilt das, bis sie geklärt ist.
