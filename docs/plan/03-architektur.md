# 03 – Architektur & Tech-Stack

> Modell: **Opus** (M1 Tech-Spike, M2). Jede Entscheidung hier wird in M0/M1 als ADR in `docs/adr/` festgehalten.

## 3.1 Entscheidungen (ADR-Kandidaten)
| ADR | Entscheidung | Begründung | Fallback (wenn Spike M1 scheitert) |
|---|---|---|---|
| 001 | **Lizenz GPL-3.0-or-later** für alles Eigene | Benutzerentscheidung; Forks bleiben offen; kompatibel mit Apache/MIT/BSD/MPL/LGPL-Bibliotheken | – |
| 002 | **Rust-Kern** (Engine, PDF, Session, CLI, Hotfolder) | Ein Kern für GUI/CLI/Dienst, Performance, Sicherheit, gute FFI | – |
| 003 | *(abgelöst durch 017)* Tauri v2 + React 19 + TypeScript als App-Shell | – | – |
| 004 | **qpdf (Apache-2.0, C++)** als PDF-Kompositions-Engine über eigene schmale C++-Shim-Schicht (`cxx`) | Goldstandard für strukturtreues Umschreiben (Form-XObjects via `getFormXObjectForPage`, `copyForeignObject`, Reparatur defekter PDFs, >2 GB, Annotation-Flattening) | **lopdf** (MIT) + eigene Page→XObject-Konvertierung |
| 005 | **PDFium** (BSD/Apache) via `pdfium-render` (MIT/Apache) für Rendering & Objekt-Analyse, in **Render-Worker-Prozessen** | Schnell, robust, permissiv; Worker-Prozesse lösen Thread-Unsicherheit + Absturzisolation + Parallelität | `hayro` (Rust) beobachten |
| 006 | **MuPDF (AGPL-3.0)** nur als **optionaler separater Worker-Prozess** `spork-sep-worker` für Separationen, Überdrucken-Vorschau, Farbauftrag/TAC, CIP3-Farbzonen-Vorschaubilder | Einzige OSS-Option für Separationen mit Tempo; Prozessgrenze hält Hauptprogramm reines GPL-3.0, Komponente klar getrennt lizenziert | Ghostscript `tiffsep` als externes Werkzeug |
| 007 | *(abgelöst durch 017)* dockview für das Docking | – | – |
| 008 | **Fluent** (Project Fluent, Apache-2.0) für i18n über `fluent-rs` | Eine Übersetzungsquelle für UI, CLI, Engine-Meldungen; Weblate-Support | – |
| 009 | *(abgelöst durch 017)* Canvas2D und Kacheln per Custom-Protocol | – | – |
| 010 | **libzint** (BSD-3, C, vendored) für Barcodes mit Vektor-Ausgabe | Lineare, gestapelte, 2D- und Postcodes (Umfang laut Kap. 02, Bereich F) ohne eigene Encoder, Vektorausgabe → PDF-Pfade | `rxing`/`qrcodegen`, sofern sie diesen Umfang abdecken |
| 011 | **Kein JDFLibJ** (CIP4-Lizenz mit Mitgliedschaftsklausel, vermutlich GPL-inkompatibel) – eigener (X)JDF-Serializer aus den XSDs | Lizenzhygiene | – |
| 012 | **Keine Telemetrie.** Keine unaufgeforderten Netzwerkzugriffe: nur der Update-Check (opt-in) und Ziele, die Benutzer oder Admin selbst einrichten (Webhooks im Hotfolder) | Vertrauen, Datenschutz, Druckereien mit Kundendaten | – |
| 013 | *(geplant in M1)* **Wahl des GUI-Toolkits:** egui (mit `egui_dock`) oder Slint, einschließlich Mehrfenster-Technik | Ergebnis des Toolkit-Spikes mit den Kriterien des M1-Tors (10, M1; 7.3, R2, R15, R24) | der jeweils andere Kandidat (ADR-017) |
| 014 | **Kein C/C++-PDF-Parser im Hauptprozess.** qpdf, PDFium und MuPDF lesen fremde Dateien nur in Kindprozessen; alle qpdf-Arbeit läuft über die CLI als Worker | Kunden-PDFs sind nicht vertrauenswürdig; ein Absturz oder Hänger darf weder App noch Hotfolder-Dienst mitreißen; GUI und CLI nutzen denselben Exportweg | In-Prozess-Aufruf, falls die Startkosten des Kindprozesses im Spike stören |
| 015 | **Session-RPC ohne festen Transport.** Befehle und Ereignisse sind serde-Typen; die App ruft sie im selben Prozess auf; lokaler Socket, stdio und später REST sind dünne Adapter | Eine Schnittstelle für App, Dienst und spätere REST-API; die Oberflächentechnik bleibt austauschbar | – |
| 016 | **Determinismus-Regeln** (geordnete Maps, `libm` für freie Winkel, feste Rundung beim Schreiben, `IdGen`, `now` als Parameter) | Bitidentische Ausgabe über Plattformen, stabile Golden-Tests, reproduzierbare Hotfolder-Läufe | – |
| 017 | **Native Rust-Oberfläche** ohne Web-Engine (kein Webview, kein Electron, kein TypeScript); Toolkit laut ADR-013 | Eine Sprache für Kern und Oberfläche, keine Bindings, gleiche Darstellung auf allen Systemen, kein Webview-Risiko auf Linux | der jeweils andere Toolkit-Kandidat (ADR-013) |
| 018 | **Native Abhängigkeiten ohne CMake:** Quellen von qpdf, zlib, libjpeg (IJG) und libzint liegen im Repo; gebaut wird mit der `cc`-Crate (C++-Shim mit `cxx-build`), Config-Header je Ziel von Hand gepflegt | Weniger Werkzeuge in CI und Entwicklungsumgebung, gleicher Bauweg auf allen drei Systemen; Vorbild ist der `vendored`-Build der Crate `qpdf-sys`, Linux-Probebau am 2026-12-06 erfolgreich | CMake über die `cmake`-Crate |

## 3.2 Repository-Struktur (Monorepo)
```
spork-imposer/
├─ Cargo.toml                    # Workspace, gemeinsame Lints/Profile
├─ rust-toolchain.toml           # gepinnte stable-Version (MSRV)
├─ crates/
│  ├─ spork-geom/                # Einheiten, Längen-Parser, Geometrie, Transformationen
│  ├─ spork-model/               # Domänenmodell (Kap. 04), serde, schemars, Migrationen
│  ├─ spork-expr/                # Mini-Ausdruckssprache (Einheiten-Mathe, Marken-Bedingungen, Templates)
│  ├─ spork-engine/              # Imposition (Kap. 05), rein & deterministisch
│  ├─ spork-pdf/                 # Analyse + Komposition (nutzt spork-qpdf, spork-barcode, Fonts) – nur von der CLI gelinkt, nie von App oder Dienst
│  ├─ spork-qpdf/                # cxx-Shim um qpdf C++-API + Build ohne CMake (qpdf, zlib, libjpeg; ADR-018)
│  ├─ spork-barcode/             # libzint-FFI → Vektor-Primitive
│  ├─ spork-ipc/                 # Worker-Protokoll: Frames, Handshake, Kindprozesse (ADR-019)
│  ├─ spork-render/              # RenderService-Trait, PDFium-Backend, Render-Nachrichten, Kachel-Cache
│  ├─ spork-render-worker/       # Binary: PDFium-Worker-Prozess
│  ├─ spork-sep-worker/          # Binary (AGPL-3.0!): MuPDF-Separationen – eigenes LICENSE, optional
│  ├─ spork-exports/             # JDF 1.7, XJDF 2.x, CIP3 PPF, DXF/SVG/CSV-Schnittdaten, Berichte
│  ├─ spork-library/             # Bibliothek (Presets) laden/speichern/überlagern (eingebaut/Team/Benutzer)
│  ├─ spork-session/             # Offene Jobs, Undo/Redo, Befehle, Inkrement-Cache, Hintergrundaufgaben
│  ├─ spork-canvas/              # Canvas-Kern ohne Toolkit: Koordinaten, Szenengraph, Treffertest, Snapping, Geste → Befehl
│  ├─ spork-automation/          # Hotfolder-Watcher, Queue, Regeln, Sidecar-Dateien
│  ├─ spork-i18n/                # Fluent-Bundles für Rust-Seite
│  ├─ spork-cli/                 # Binary `spork` – zugleich PDF-Worker für App und Dienst (`spork __worker …`)
│  └─ spork-hotfolderd/          # Binary: Hotfolder-Dienst (headless, Service-Integration)
├─ app/                          # Crate `spork-app`: Desktop-App in Rust (Toolkit laut ADR-013, siehe 3.5)
├─ resources/
│  ├─ library/                   # eingebaute Presets (Pressen, Papiere, Formate, Falzschemata, Marken, Vorlagen)
│  ├─ fonts/                     # OFL-Schriften für Marken (z. B. Inter, Noto Sans, DejaVu Sans Mono)
│  ├─ i18n/{de,en}/*.ftl         # Fluent-Dateien (gemeinsam für App, CLI und Dienst)
│  └─ samples/                   # Beispielaufträge + generierte Beispiel-PDFs
├─ schema/                       # job.schema.json, template.schema.json, hotfolders.schema.json, sidecar.schema.json (generiert, versioniert)
├─ fixtures/                     # Test-PDF-Generator-Ausgaben (gitignored) + Golden-Dateien (versioniert)
├─ xtask/                        # cargo xtask: gen-fixtures, gen-schema, bundle, release
├─ docs/  (plan/, adr/, specs/, user/, dev/, STATUS.md)
└─ .github/ (workflows/, ISSUE_TEMPLATE/, PULL_REQUEST_TEMPLATE.md)
```

## 3.3 Prozessmodell
```
┌───────────────────── Desktop-App (Rust, nativ) ──────────────────────┐
│ UI-Thread (Toolkit) ── Session-API (Kanäle) ──► Session-Thread        │
│        ▲                                         ├─ spork-session      │
│        └── Kacheln als GPU-Texturen ◄────────────├─ spork-engine       │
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
- **Kachel-Weg:** Render-Worker liefern Kacheln (512 px, höchstens rund 1 MB roh) über ihre Pipe an den App-Prozess. Dort werden sie als GPU-Texturen hochgeladen und im Kachel-Cache gehalten; eine zweite Brücke zur Oberfläche gibt es nicht. M1 misst Zeit bis zum ersten Bild und Bildrate auf allen drei Systemen.
- **Export** läuft als Hintergrundaufgabe mit Fortschritt und Abbrechen. Die UI bleibt bedienbar; der Job-Snapshot wird beim Start eingefroren (`Arc<Job>`).
- **Mehrere Fenster:** Der Zustand liegt in der Session (Job, Auswahl, aktiver Bogen), nicht im Fenster. Jedes Fenster ist nur eine Ansicht darauf.
  - Fenster sind native Fenster des Toolkits (egui: Viewports; Slint: eigene Fenster). Panels lassen sich lösen und wieder andocken; der Zustand bleibt in der Session.
  - Der Toolkit-Spike in M1 prüft das auf allen drei Systemen (ADR-013).

## 3.4 Session-Vertrag (Oberfläche ↔ Kern)
- **Befehle:** `session.open/close/save/…`, `job.dispatch(Command)`, `job.begin_tx/commit_tx/cancel_tx`, `job.undo/redo/goto_history`, `job.get_snapshot`, `engine.get_imposed(layout?)`, `library.*`, `render.request_tiles`, `export.start/cancel`, `analysis.*`, `automation.*`, `settings.*`.
- **Ereignisse:** `job://changed {job_id, revision, changed_layouts}`, `imposed://updated`, `task://progress`, `source://changed`, `automation://status`, `render://ready`.
- **Typen:** Rust-Typen aus `spork-session`, von der Oberfläche direkt benutzt. Für Socket und REST werden sie mit serde serialisiert; die JSON-Schemata erzeugt `schemars` (`schema/`, 3.2).
- **Session-Client** in der App (`app/src/session/`): `SessionHandle` (Produktion, Kanäle zum Session-Thread; der UI-Thread wartet nie auf die Engine) und `MockSession` (Tests und Komponenten-Galerie, liest aufgezeichnete Fixtures). Kein Panel greift an der Session vorbei auf Engine oder Dateien zu.
- **Revisionsnummern:** jede Job-Änderung erhöht `revision`; UI verwirft veraltete Antworten (Race-Schutz beim Ziehen).
- **Ausschnitte statt Gesamtzustand:** Die UI abonniert Ausschnitte (`job.meta`, `pages[range]`, `layout[id]`, `imposed.sheet[id]`, `issues`). Änderungsereignisse nennen die betroffenen Ausschnitte; virtualisierte Panels laden nur, was sichtbar ist. Ein Auftrag mit 5.000 Seiten wird nie als Ganzes kopiert oder neu gezeichnet.
- **Ansichtszustand** (Auswahl, aktiver Bogen, Werkzeug) gehört zur Session, damit alle Fenster synchron sind (4.9).
- **Transportunabhängig (ADR-015):** Die App nutzt die Schnittstelle im selben Prozess. Der Socket des Dienstes und die spätere REST-API sind dünne Adapter darum.

## 3.5 Oberflächen-Architektur (`app/`, Rust)
| Bereich | Wahl | Lizenz |
|---|---|---|
| GUI-Toolkit | egui (eframe) oder Slint, Wahl im M1-Spike (ADR-013) | MIT/Apache-2.0 bzw. GPL-3.0 |
| Docking | `egui_dock` bzw. eigene Dock-Komponente (bei Slint) | MIT |
| Bedienhilfen | AccessKit über das Toolkit (Screenreader auf allen drei Systemen) | MIT/Apache-2.0 |
| Grafik | `wgpu` über das Toolkit; Kacheln als GPU-Texturen | MIT/Apache-2.0 |
| Zustand (UI-lokal) | Viewport, Panel-Zustände, Eingabezustand in der App; Job-Zustand **nur** aus der Session | – |
| Lange Listen | virtualisierte Listen des Toolkits (nur Sichtbares wird gebaut) | – |
| Icons | Lucide + eigenes Imposition-Pictogramm-Set (SVG, im Repo), gerastert mit `resvg` | ISC / GPL |
| 3D-Falzvorschau | eigener kleiner Renderer auf `wgpu` | MIT/Apache-2.0 |
| Native Menüs, Tray | `muda` (macOS-Menüleiste), `tray-icon` | MIT/Apache-2.0 |
| i18n | `fluent-rs` (gemeinsame .ftl) | Apache-2.0 |
| Tests | Testschnittstelle des Toolkits (`egui_kittest` bzw. Slint-Testing), Bild-Snapshots, Komponenten-Galerie als eigenes Programm | – |
- **Ordner (`app/src/`):** `session/` (Session-Client, MockSession), `commands/` (Registry, Keymaps, Befehlspalette), `workspaces/`, `panels/<name>/`, `canvas/` (Zeichnen, Werkzeuge, Overlays auf Basis von `spork-canvas`), `inspector/` (Feld-Komponenten, Sektionen pro Entitätstyp), `design/` (Tokens, Komponenten), `i18n/`, `features/` (Wizard, Vorschläge, Export …); dazu `app/gallery/` (Komponenten-Galerie).
- **Canvas-Renderer:** Szenengraph aus `spork-canvas` (Bögen → Slots → Kacheln/Overlays), neu gezeichnet nur bei Änderung, Kacheln als GPU-Texturen, Vektor-Overlays (Marken, Linien, Maße) aus `ImposedJob`. Ziel: 60 fps bei 64 Nutzen + Marken auf Mittelklasse-Hardware.

## 3.6 Querschnitt
- **Fehler:** `thiserror` in Bibliotheken, `anyhow` nur in Binaries; jede Benutzer-Fehlermeldung hat Fluent-Schlüssel + technische Details aufklappbar.
- **Logging:** `tracing` + rotierende Logdateien im Log-Verzeichnis; „Diagnosepaket erstellen“ (Logs + Systeminfo, **ohne** Kundendateien, vom Benutzer geprüft) für Bug-Reports.
- **Absturz:** Panic-Hook schreibt Crash-Datei; Autosave alle 60 s (konfigurierbar) in Recovery-Ordner; beim Start „Wiederherstellen?“.
- **Pfade:** `directories`-Crate (Config/Data/Cache je OS).
- **Sicherheit:** keine eingebettete Web-Engine und keine Remote-Inhalte; die Oberfläche greift auf Dateien nur über Session-Befehle mit Pfadprüfung zu; ZIP-Entpacken (.sporkpack, .spork-settings) mit Zip-Slip-Schutz, XML-Ausgabe nur über Writer mit Escaping, Hotfolder-Pfade kanonisieren.
- **Updates:** eigener Update-Check mit signierten Manifesten (minisign), **opt-in**, Kanal stable/beta; installiert wird über den Installer bzw. den Paketmanager.
- **Betriebssystem-Integration:** Dateizuordnung für `.spork`, `.sporkpack` und `.spork-template` mit eigenen Icons. Einzelinstanz: Ein zweiter Start reicht seine Dateien an die laufende App weiter. Eine PDF auf dem App-Icon startet den Schnellstart.
- **Datenschutz:** Kachel-Cache und Protokolle können personenbezogene Inhalte enthalten (variable Daten). Der Cache-Ort ist dokumentiert; es gibt „Cache leeren“, eine Ablauffrist und die Möglichkeit, den Disk-Cache abzuschalten. Diagnosepakete enthalten nie Kachel- oder Datensatz-Inhalte.
- **Pfade und Dateien:** Unicode-, lange (über 260 Zeichen) und UNC-Pfade unter Windows. Quelldateien werden nie dauerhaft gesperrt (6.3).
- **Sprache und Region:** Zahlen-, Datums- und Papierformat-Darstellung folgen der Sprache; gespeichert wird neutral.
- **Abhängigkeiten nativ:** qpdf, zlib, libjpeg (IJG) und libzint mit Quellen im Repo, statisch gebaut über die `cc`-Crate ohne CMake (ADR-018); PDFium als vorgebautes Binary (pdfium-binaries, BSD/Apache) mitgeliefert; MuPDF nur im optionalen Worker.

## 3.7 Fremdcode und Lizenzen
- **Bibliotheken vor Eigenbau:** Gepflegte Bibliotheken übernehmen abgegrenzte Aufgaben, wenn Lizenz (9.5), Pflegezustand und deterministisches Verhalten (ADR-016) passen und die Prozessregel aus 3.3 (ADR-014) eingehalten ist. Das gilt auch für Module freier Anwendungen mit kompatibler Lizenz, mit Herkunftsangabe. Sonst Eigenbau (z. B. Ausdrucks-Parser 4.2, (X)JDF-Serializer ADR-011, qpdf-Shim ADR-004).
- **Kompatible Lizenzen:** Abhängigkeiten und Code Dritter brauchen eine Lizenz, die mit GPL-3.0-or-later vereinbar ist; die Erlaubnisliste steht in `deny.toml` (9.5), `cargo deny` prüft sie in jeder PR. Fremder Quelltext im Repository nennt Herkunft, Urheber und Lizenz im Dateikopf und erscheint in den Drittsoftware-Hinweisen; Beiträge laufen über DCO (beides Kap. 11).
- **AGPL:** nur im optionalen `spork-sep-worker` hinter einer Prozessgrenze (ADR-006). In die übrigen Crates gelangt AGPL-Code weder gelinkt noch als Quelltext, weil er die AGPL-Pflichten auf das Hauptprogramm ausdehnen würde.
- **Nutzungsbeschränkte oder unklare Lizenzen** (nicht-kommerziell, quellverfügbar, SSPL, proprietär, CIP4-Lizenz, ADR-011): kein Code, keine Abhängigkeit. Ist eine Lizenz unklar, gilt das, bis sie geklärt ist.
