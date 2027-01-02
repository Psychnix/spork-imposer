# 10 – Meilensteine, Modellzuweisung, Abnahmekriterien

> Legende: `[OPUS]` / `[SONNET]` = Modell der Hauptsitzung. `↳ Sonnet-Subagent` = innerhalb eines Opus-Blocks per Agent-Tool (`model: "sonnet"`) delegierte, mechanische Teilaufgabe mit präzisem Auftrag; Opus prüft das Ergebnis (Diff-Review + Tests). `↳ Opus-Eskalation` = innerhalb eines Sonnet-Blocks einmalige Opus-Subagent-Konsultation (`model: "opus"`) – nur bei definierten Auslösern.
> Umfang in Sitzungen: S = 1, M = 2–3, L = 4–6, XL = 7+.
> **Kontext-Einstieg** = genau diese Dateien lesen, nichts anderes (plus `CLAUDE.md` automatisch und `docs/STATUS.md`).

## Block A – `[OPUS]` Fundament & vollständige Engine (M0–M6b)

### M0 – Plan ins Repo & Projektrahmen `[OPUS]` · S – ✅ erledigt 2026-12-05
- **Ziel:** Dieser Plan wird dauerhaft und kompaktierungssicher im Repo abgelegt.
- **Aufgaben:**
  - [x] Plan-Datei per Skript an den Datei-Markern (HTML-Kommentare der Form „@file docs/plan/…“) in `docs/plan/00-index.md` bis `12-*.md` zerlegen (Inhalt unverändert; der Teil vor dem ersten Marker wird `00-index.md`).
  - [x] Größenprüfung: jede Datei ≤ ~8k Token (≈ 30 KB); sonst weiter teilen. Ergebnis in `00-index.md` dokumentieren.
  - [x] Sitzungs-Plandatei auf einen kurzen Verweis reduzieren (verhindert großes Nachladen nach Auto-Compact).
  - [x] `CLAUDE.md` (≤ 150 Zeilen): Projektkurzbeschreibung, Konventionen, Wiedereinstiegs-Protokoll (10.6), Modellregeln (10.5), Befehle (Build/Test), „Was niemals tun“ (z. B. AGPL-Code ins Hauptprogramm, Engine-Semantik in Sonnet-Blöcken ändern).
  - [x] `docs/STATUS.md` (Vorlage: aktueller Meilenstein, erledigt, Abweichungen vom Plan, offene Punkte; ≤ 3k Token, Älteres nach `docs/status-archive/`).
  - [x] `docs/adr/0001…0012` aus Tabelle 3.1 (je ½ Seite).
  - [x] `LICENSE` (GPL-3.0-Volltext), `README.md` (DE/EN-Kurzfassung, Status „in Planung“), `.gitignore`, `.editorconfig`.
- **Abnahme:** Alle Plan-Dateien vorhanden, Index-Links stimmen, Größen dokumentiert, Commit + Push + PR.

### M1 – Tech-Spike, Umgebung & Design-Prototyp `[OPUS]` · XL
- **Kontext-Einstieg:** `00-index`, `03-architektur`, `09-qualitaet` (9.1, 9.3, 9.5), `07-ui-ux` (7.1–7.3, 7.12), ADR-0017.
- **Aufgaben:**
  - [x] **Entwicklungsumgebung:** Setup-Skript der Cloud-Umgebung (Rust-Toolchain, Systempakete der GUI-Toolkits für X11/Wayland, xvfb für Oberflächentests; CMake nur, falls ein Baustein es doch braucht, ADR-018) und die nötigen Netzwerk-Freigaben (Download der PDFium-Binaries). Festhalten, was hier testbar ist (Linux-Build, Oberflächentests) und was nur über die CI oder auf Rechnern des Projektinhabers läuft (Windows, macOS).
    - Testaufteilung (geklärt 2026-12-06, 12.2 Nr. 7): Linux in der Cloud-Umgebung und der CI, Windows 10 auf dem Rechner des Projektinhabers, macOS beim Mac-Tester; die CI läuft bei jedem PR auf allen drei Systemen.
  - [x] **Unterstützte Systeme (1.5):** Deployment-Targets in Build und CI setzen (macOS 13.0 seit Abnahmepunkt 1, ADR-0005; Windows-MSVC-Ziel). Die Linux-Untergrenze (glibc der Build-Basis, X11/Wayland, Grafik-API des Toolkits) aus dem Toolkit-Spike ableiten und in ADR-013 und 1.5 eintragen.
  - [x] ↳ Sonnet-Subagent: Cargo-Workspace mit allen Crates aus 3.2 als Skelette (lib.rs, Lints, Lizenzkopf), `rust-toolchain.toml`, `xtask`-Gerüst.
  - [x] ↳ Sonnet-Subagent: Crate `spork-app` je Toolkit-Kandidat (egui mit `egui_dock`, Slint) als „Hallo Welt“ mit 3 angedockten Panels. (Umgesetzt als `spikes/toolkit-egui` und `spikes/toolkit-slint`, siehe STATUS „Abweichungen“.)
  - [x] `spork-qpdf`: cxx-Shim + Build ohne CMake (ADR-018) auf Win/macOS/Linux: Quellen von qpdf, zlib und libjpeg (IJG) mit Versions-, Herkunfts- und Prüfsummen-Liste im Repo, statisch gebaut mit `cc` bzw. `cxx-build`. Spike: 2 Quellseiten **mit Anschnitt** als Form-XObjects auf einen Bogen, schreiben, `qpdf --check` ok, Anschnitt sichtbar (BBox-Korrektur aus 6.4).
    - Vorab geprüft am 2026-12-06: Der `vendored`-Build von `qpdf-sys` läuft hier ohne CMake (53 s). Was je System noch offen ist und warum libjpeg statt libjpeg-turbo, steht in ADR-0018.
    - Ergebnis: Bau und Spike-Test grün auf Linux, Windows und macOS; die Spike-PDFs sind auf allen drei Systemen Byte für Byte gleich.
  - [x] PDF-Arbeit als CLI-Kindprozess (ADR-014): Analyse und Komposition über `spork __worker`; Startkosten messen.
  - [x] `spork-render`: Worker-Protokoll (postcard-Frames, versioniert) + PDFium-Worker (pdfium-binaries via `xtask fetch-pdfium`), Thumbnails einer 1.024-Seiten-Fixture.
  - [x] In beiden Kandidaten zeigt die Bogenansicht 64 Thumbnails mit Pan und Zoom, Kacheln als GPU-Texturen. **Kachel-Weg messen** (Worker → Textur): fps und Zeit bis zum ersten Bild.
    - Linux wird hier gemessen.
    - Für Windows und macOS baut die CI ein Spike-Programm, das seine Messwerte selbst anzeigt; der Projektinhaber startet es auf echten Rechnern. CI-Runner haben keine Grafikkarte, ihre Werte gelten nur als Untergrenze.
    - Ergebnis: Werte aus Cloud-Umgebung und CI in ADR-0013; Werte echter Rechner über `spikes/PRUEFLISTE.md` (seit M7f `docs/dev/real-computer-checklist.md`).
  - [x] **Toolkit-Spike (ADR-013):** In beiden Kandidaten derselbe Mini-Prototyp: Docking mit 3 Panels, Bogenansicht (oben), ein `NumberField` mit Einheiten-Ausdruck, Befehlspalette, zweites Fenster mit gespiegeltem Session-Zustand (3.3). Dazu prüfen: Screenreader (Narrator/NVDA, VoiceOver, Orca) liest Panel-Titel, Feldname und Wert; Texteingabe mit IME und Dead Keys; HiDPI 100–200 %; Lizenz (ADR-0017). Ergebnis → ADR-013.
    - Ergebnis: egui, entschieden vom Projektinhaber am Abnahmepunkt 1 (ADR-0013); der Slint-Spike ist entfernt. Bildschirmleser, Tastatur, IME und HiDPI auf echten Rechnern prüft der Projektinhaber mit `spike-egui` und dem Design-Prototyp vor der Shell-Spec in M6b (Prüfliste).
  - [x] **Test-Spike:** Testschnittstelle der Kandidaten (Abfragen über den Bedienhilfen-Baum, Bild-Snapshots) in der CI auf allen drei Systemen (9.1). Ergebnis: Beide laufen auf allen drei Systemen; alle Bild-Snapshots stimmen dort mit den Linux-Vorlagen überein (ADR-0013).
  - [x] ↳ Sonnet-Subagent: libzint mit Quellen im Repo, gebaut mit `cc` ohne PNG-Ausgabe (ADR-018), + QR als Vektorpfad in die Spike-PDF.
  - [x] ↳ Sonnet-Subagent: CI-Skelett (`ci.yml`, Caching), `deny.toml` nach 9.5, Matrix Linux/Windows/macOS bei jedem PR (9.5). (Von Opus selbst geschrieben, siehe STATUS.)
  - [x] ↳ Sonnet-Subagent: `xtask gen-fixtures` v0 (10 Basis-Fixtures mit QR/Seitenzahl/Anschnittrahmen nach 9.3).
  - [x] **Design-Prototyp** (7.12): Opus legt Aufbau und Gestaltung fest, ein Sonnet-Subagent baut ihn im gewählten Toolkit; die CI baut ihn für alle drei Systeme; Feedback in Kap. 07 einarbeiten.
    - Ergebnis: gebaut (`prototype/`), in den CI-Paketen, Lücken in `docs/specs/design-prototyp.md` Abschnitt 10. Die Gestaltungsvorschläge des Projektinhabers gelten als seine Rückmeldung (Abnahmepunkt 1, 2026-12-07); sie sind geprüft und als U1–U11 in Kap. 07 eingearbeitet (`docs/specs/ui-vorschlaege.md`). Der Prototyp übernimmt sie in M6b.
  - [x] **Entscheidungstor mit festen Kriterien:**
    1. Canvas mit 64 Nutzen läuft auf allen drei Systemen mit mindestens 50 Bildern pro Sekunde.
    2. Das erste Vorschaubild steht nach höchstens 300 ms.
    3. Ein zweites Fenster funktioniert auf allen drei Systemen (natives Fenster mit gespiegeltem Zustand).
    4. qpdf baut statisch und ohne CMake auf allen drei Systemen; der CI-Lauf mit Cache bleibt unter 15 Minuten.
    5. Screenreader und Tastatur: Panel-Titel, Feldname und Wert werden auf allen drei Systemen vorgelesen; jedes Bedienelement ist per Tastatur erreichbar.
    - Ergebnis 2026-12-06 (Details ADR-0013): Kriterien 1, 3 und 4 erfüllt. Kriterium 2 verfehlen beide Kandidaten auf einem echten Windows-Rechner (egui 628–899 ms, Slint 454–1.098 ms); es bleibt Ziel der App in M7. Kriterium 5 ist im Bedienhilfen-Baum geprüft, auf echten Rechnern noch offen. Der Projektinhaber hat egui gewählt, weil Robustheit auf allen Systemen vorgeht.
    - Gewählt wird der Kandidat, der 1, 2, 3 und 5 auf allen Systemen erfüllt. Erfüllen beide, entscheiden Texteingabe, HiDPI, Aufwand fürs Docking und Lizenz. Erfüllt keiner, entscheidet der Projektinhaber am Abnahmepunkt 1 über Abstriche; eine Web-Engine bleibt ausgeschlossen (ADR-0017). Fällt 4 durch → lopdf statt qpdf (ADR-004).
- **Abnahme:** CI grün; Spike-PDF valide mit sichtbarem Anschnitt; Messwerte und Tor-Entscheidung in den ADRs; Prototyp vom Projektinhaber kommentiert.
- **Halt (Abnahmepunkt 1):** Rückmeldung des Projektinhabers zu Prototyp und Tor abwarten.
  - Abgeschlossen 2026-12-07: Tor entschieden (egui, ADR-0013), Rückmeldung zum Prototyp eingearbeitet, Standard-Akzentfarbe bestätigt.

### M2 – Kernmodell, Ausdrücke, Bibliothek, Session `[OPUS]` · L – ✅ umgesetzt 2026-12-07
- **Kontext-Einstieg:** `00-index`, `04-domaenenmodell`, `03-architektur` (3.4, 3.6).
- **Aufgaben:**
  - [x] `spork-geom` komplett (4.2) inkl. Formatkatalog-Daten.
  - [x] `spork-expr`: Pratt-Parser für Einheiten-Mathe, Vergleiche/Logik, Variablen, String-Templates mit Formatierern (`{date:%Y}`, `{n:03}`, Teilstrings, Bedingungen `{if …}`).
  - [x] `spork-model`: alle Entitäten aus 4.3–4.8, serde, `schemars` → `schema/*.json`, Validierungsregeln, Migrationsrahmen (v1).
  - [x] `spork-library`: Laden/Überlagern Eingebaut/Team/Benutzer, Snapshots im Job, Änderungserkennung.
  - [x] `spork-session`: Job-Store, `Command`-Enum + `SetProperty`, Transaktionen, Snapshot-Undo, Revisionen, Cache-Keys (blake3), Multi-Dokument.
  - [x] `spork-i18n`: Fluent-Bundles, Issue-Texte DE/EN.
  - [x] Aus dem Review: Produkt-Ebene (Job › Produkt › Teil), `InputMapping` und Vorlagen-Parameter mit Bindungen, `IdGen`, sprachabhängiger Zahlenparser, `ViewState`, Lock-Datei, Session-RPC als transportunabhängige Typen (ADR-015).
  - [x] ↳ Sonnet-Subagent: eingebaute Bibliotheksdaten v1 nach Liste (Pressen: generische Offset 50×70, 52×74, 64×90, 70×100, 72×102; Digital 32×45 (SRA3), 33×48,3 (13×19 in), 33×48,8, 33×70; Papiere gestrichen/ungestrichen 80–350 g mit Dicken; Bogenformate; Markensätze „Standard“, „Minimal“, „Offset“, „Digital“; Ausgabeprofile „PDF/X-4“, „PDF 1.7“, „Proof“).
- **Abnahme:** Property-Tests (Undo/Redo, Migration, Parser-Roundtrip) grün; Schema generiert & versioniert; 100 % der Kap.-04-Entitäten implementiert.

### M3 – PDF-Ebene `[OPUS]` · L – ✅ umgesetzt 2026-12-07
- **Kontext-Einstieg:** `00-index`, `06-pdf-pipeline`, `09-qualitaet` (9.1–9.3).
- **Aufgaben:**
  - [x] Analyse (6.2) → `SourceMeta`, `PreflightReport`, Analyse-Cache.
  - [x] Bild-Eingang (6.1) → Wrapper-PDF.
  - [x] Komposition (6.4 Punkte 1–11), Ausgabevarianten, reproduzierbarer Modus, Fortschritt/Abbruch, atomares Schreiben.
  - [x] Marken-Content-Builder: Pfade, Text (skrifa + subsetter + Type0), Barcodes (spork-barcode), Farben (Separation /All, Spot, CMYK, Tönung), Überdrucken, Freistellrand, OCG-Ebenen.
  - [x] OFL-Schriften in `resources/fonts` + Lizenzdateien.
  - [x] Aus dem Review: CLI-Grundgerüst mit Worker-Modus (ADR-014); Shaping und Schriftwahl; `UserUnit` für große Bögen; PDF/X-Voraussetzungsprüfung; Test „Quelle ersetzbar bei offenem Auftrag“ in der Windows-CI.
  - [x] Test-Infrastruktur: Struktur-Assertions, `qpdf --check`-Runner, Render-Diff, **QR-Orakel** (Render + rxing-Decode je Nutzen).
- **Abnahme:** QR-Orakel grün für 2-up/4-up/8-up inkl. Rotationen & Rotate/UserUnit-Fixtures; PDF/X-4-Strukturchecks; Export-Benchmark im Budget.

### M4 – Engine I: Kern-Ausschießen `[OPUS]` · XL – ✅ umgesetzt 2026-12-08 (JDF-Falzkatalog offen)
- **Kontext-Einstieg:** `00-index`, `05-engine` (5.1–5.8, 5.11–5.13, 5.18–5.19), `04-domaenenmodell` (4.4–4.6, 4.8).
- **Aufgaben:**
  - [x] Pipeline (5.1), Seitengeometrie & CTM/Clip (5.2).
  - [ ] Falzsimulation (5.3) + ↳ Sonnet-Subagent transkribiert den CIP4-Falzkatalog als JSON (`resources/library/folds/jdf-catalog.json`); Opus klärt jede Abweichung zwischen Simulation und Katalog. *(Simulation fertig; der Katalog wartet auf die JDF-Spezifikation, siehe STATUS „Blockiert“.)*
  - [x] Signaturen: Sammeln/Stecken, `n_up`, StripCellParams (5.3.7, 5.4 Teil Sammeln).
  - [x] Druckarten & Platte (5.5); Step & Repeat inkl. Auto-Fit, Dutch Cut, Zeilenrotation, Belegungsmuster, gleiche Rückseite für alle Nutzen (5.6); Schneiden & Stapeln (5.7); N-up fortlaufend & Kopfbindung (5.8).
  - [x] Creep (5.11); Anschnitt-Kappung & -Erzeugung (5.12); Markenauflösung inkl. Bedingungen & Kollisionen (5.13).
  - [x] Issues (5.18), Statistik (5.19).
  - [x] Aus dem Review: Lagen, Doppelnutzen, beide Arten der Kopfbindung, Reihenmodus für Schneid- und Rillautomaten, Raster per Schrittweite, Falzprodukte (5.21), Doppelseiten teilen (5.22), Ergiebigkeit, Determinismus über Plattformen (5.23).
  - [x] ↳ Sonnet-Subagent: **Durchstich-Viewer** in der App mit dem gewählten Toolkit (PDF öffnen, Vorlage wählen, Bögen ansehen, exportieren). Kein Design; er dient der Sichtprüfung der Engine und gibt dem Projektinhaber früh etwas zum Anfassen.
- **Abnahme:** Invarianten 9.2 #1–#7 grün; ≥ 50 Golden-Jobs; QR-Orakel für Rückstich 8/16/32/64 S., Klebebindung mit gemischten Falzbögen, Umschlagen/Umstülpen, Schneiden & Stapeln 1.000, Kopfbindung (Umklappen/Wenden); Engine-Benchmarks im Budget.

### M5 – Engine II: Optimierung & Spezialfälle `[OPUS]` · L
- **Kontext-Einstieg:** `00-index`, `05-engine` (5.4, 5.9, 5.10, 5.14–5.17, 5.20).
- **Aufgaben:**
  - [x] Signaturplan-Optimierer + Vakat-Strategien + Mehrteiler/Rückenbreite (5.4).
  - [x] Seitenverteilung auf Layouts (5.16).
  - [x] Sammelform: Mustergenerierung + Auflagen-LP (5.9).
  - [x] Kacheln (5.10); Guillotine-Schnittplan (5.20).
  - [x] Auto-Planung/Vorschläge + Kostenmodell (5.14) – Testfälle mit erwarteten Top-3 (von Opus fachlich begründet).
  - [x] Duplex-Passerkorrektur + Passer-Testbogen-Generator (5.15).
  - [x] VDP: CSV/TSV/XLSX, Felder, Streaming, getrennte Ausgabe von Hintergrund und variablen Daten (5.17).
  - [x] Aus dem Review: Druckauflage mit Zuschuss, Kostenfelder der Presse, Umschlag als Montagefläche mit Rückenprüfung, `auto_layout` für Vorlagen (Engine-Seite: `SuggestRequest::within`; das Anwenden der Vorlage gehört zu `spork-automation`).
- **Abnahme:** Ganging 30 Items < 2 s; Vorschlagstests grün; VDP 100k Datensätze mit konstantem RAM; Schnittplan für alle Golden-Rasterlayouts valide.
- **Halt (Abnahmepunkt 2):** Der Projektinhaber prüft ausgeschossene PDFs aus der CLI und den Durchstich-Viewer an echten Aufträgen.

### M6a – Exporte & CLI `[OPUS]` · M – ✅ umgesetzt 2026-12-09
- **Kontext-Einstieg:** `00-index`, `08-automation-schnittstellen`.
- **Aufgaben:**
  - [x] `spork-exports`: JDF 1.7, XJDF 2.x (Mapping durch Opus), CIP3 PPF ohne Vorschaubilder, DXF/SVG/CSV, Schnittplan-PDF, Proofs (Leseexemplar, Ausschießmuster, Falzdummy), Auftragsbericht (Typst).
  - [x] ↳ Sonnet-Subagent: CLI-Befehle exakt nach 8.2 auf dem Grundgerüst aus M3; Opus verdrahtet Semantik, Exit-Codes, `--json`; CLI-Golden-Tests.
  - [x] **Vorab-Release 0.1** (Technical Preview, nur CLI) aus der CI.
- **Abnahme:** JDF/XJDF validieren gegen XSD; CLI-Golden grün; 0.1 installierbar.

### M6b – UI-Verträge, Canvas-Kern, Specs `[OPUS]` · L
- **Kontext-Einstieg:** `00-index`, `07-ui-ux`, `07b-ui-canvas-inspector-menues`, `03-architektur` (3.3–3.5).
- **Aufgaben:**
  - [x] Session-RPC finalisieren (Befehle, Ereignisse, Ausschnitte, Ansichtszustand), Revisionslogik.
  - [x] **Canvas-Kern** als eigenständige, getestete Rust-Crate `spork-canvas` ohne Toolkit-Abhängigkeit: Koordinatenräume und Transformationen, Szenengraph, Treffertest, Snapping, Zuordnung Geste → Befehl mit Transaktionen. Das ist der schwierigste Teil der Oberfläche; Sonnet baut in M8 darauf Werkzeuge und Overlays.
  - [x] **Sonnet-taugliche UI-Spezifikationen** `docs/specs/ui/*.md`. Je Panel (7.4) und Arbeitsbereich: angezeigte Daten, aufgerufene Befehle, Zustände (leer, lädt, Fehler), Tastenkürzel, Abnahmetests. Je Menübefehl (7.7) der RPC-Aufruf. Diese Specs sind der Schlüssel für die günstige Sonnet-Umsetzung.
  - [x] MockSession-Fixtures: aufgezeichnete Antworten des Kerns für rund 20 Referenzaufträge.
  - [x] Hotfolder-Spezifikation auf Implementierungsniveau `docs/specs/hotfolder.md` (Zustandsautomat, Journal, Fehlerfälle, Tests).
  - [x] Design-Prototyp auf den Stand der Specs bringen (7.12).
- **Abnahme:** Vollständigkeits-Checkliste: jedes Panel, jeder Menübefehl, jede Geste hat eine Spec; Canvas-Kern-Tests grün.
- **Halt (Abnahmepunkt 3):** Der Projektinhaber sieht Specs und Prototyp. Das ist die letzte günstige Gelegenheit für Änderungen an der Oberfläche. Auf Wunsch läuft hier ein zweites Fable-Review über die Specs.

## Block B – `[SONNET]` App & UI (M7–M13)
> **Modellwechsel 1: Opus → Sonnet.** Regeln: Sonnet ändert keine Semantik in `spork-engine`, `spork-pdf`, `spork-model`, `spork-exports` (nur DTO-Ergänzungen mit Tests). Bedarf → `docs/specs/engine-backlog.md`. Blockiert ein Punkt die Arbeit: einmalige ↳ Opus-Eskalation mit engem Auftrag.

### M7 – App-Shell & Designsystem `[SONNET]` · L
- **Kontext-Einstieg:** `00-index`, `07-ui-ux` (7.1–7.3, 7.9), `07b-ui-canvas-inspector-menues` (7.7), `docs/specs/ui/shell.md`, `03-architektur` (3.4, 3.5).
- **Aufgaben:** Startzeit nach ADR-0013 (Windows: DirectX 12 fest einstellen; Fensteraufbau und Render-Worker je unter 300 ms bringen, Worker vor dem Fenster starten; Ziel erstes Vorschaubild ≤ 300 ms); Session-Anbindung (Befehle, Ereignisse, Fensterzustand), native macOS-Menüleiste + eigene Titelleiste Win/Linux; Session-Client + UI-Zustand; Design-Tokens, Themes, Komponentenbibliothek inkl. aller Feldkomponenten (7.6) in der Komponenten-Galerie; Fluent-Integration; Befehlsregistry + Keymaps (2 Presets, Import/Export) + Befehlspalette (Befehle, Einstellungssuche, Panels, Bögen, Dateien) mit angehefteten Befehlen + Parameterschema der Befehle (4.9); Dock-Arbeitsbereiche (7 Standard), Persistenz, Popout, Fokusmodus; Statusleiste mit Hinweisen; Aufgaben-Center, Toasts; Einstellungsseite mit Suche.
- **Teilmeilensteine (ein PR je Teil, festgelegt 2026-12-10):**
  - [x] M7a Fundament: Session-Client mit `SliceStore` und `TaskStore`, Designsystem (Tokens, Themes, Dichte, Skalierung), Fluent-Texte der Shell, Startmessung `--startup-report`, Fensterzustand.
  - [x] M7b Befehle: Registry, Menübaum, Keymaps, Befehlspalette (Spec `shell.md` 2.3, 7, 8; `commands.md`). Umgesetzt sind 47 Befehle ohne Dialog oder Panel (mit M7d 57); die übrigen folgen mit ihren Meilensteinen (STATUS, „Later“).
  - [x] M7c Shell-Rahmen: Titelleiste, Dokument- und Arbeitsbereichszeile, Werkzeugleiste, Werkzeugoptionen, Statusleiste, Toasts, Panel Aufgaben. Das Panel Aufgaben sitzt bis zu den Docks (M7d) in einem Behelfsbereich unten; Einzelheiten in STATUS, „Later“.
  - [x] M7d Docks und Arbeitsbereiche: `egui_dock`, Panel-Registry, Speichern, Fokusmodus, Popout, zweites Fenster, `F6`-Zyklus. Die Shell ist ab hier der Standardstart von `spork-app`; was bewusst später folgt, steht in STATUS, „Later“.
  - [x] M7e Feldkomponenten, Komponenten-Galerie (`spork-gallery`, Bild-Snapshots je Komponente und Look), Einstellungsseite mit Tastenkürzeln und Verwaltung der Arbeitsbereiche (Bild-Snapshots je Gruppe). Abnahmetests 8 bis 10 aus `shell.md` 14; Abweichungen und Offenes in STATUS, „Later“.
  - [x] M7f native macOS-Menüleiste (`muda`, aus denselben Menüdaten wie die egui-Leiste, Baumvergleich als Test), visuelle Baselines der Shell (36 Bilder), Entfernen der Spikes (ADR-0013). Aus M7e herausgelöst am 2026-12-11, weil ein PR sonst zu groß wird; Abnahmetests 1 und 2 aus `shell.md` 14. Die native Leiste ist übersetzt und geprüft (CI-Läufer macOS), aber noch nicht auf einem echten Mac gelaufen (STATUS, „Later“).
- **Abnahme:** Visuelle Baselines Shell (Dunkel/Hell, DE/EN); alle Menübefehle aus 7.7 registriert und in der Befehlspalette; komplette Tastaturbedienung.

### M8 – Canvas `[SONNET]` · L
- **Kontext-Einstieg:** `00-index`, `07b-ui-canvas-inspector-menues` (7.5), `docs/specs/ui/canvas.md`, `03-architektur` (3.5).
- **Aufgaben:** Baut auf dem Canvas-Kern aus M6b auf (Koordinaten, Treffertest, Snapping und Gesten sind dort fertig und getestet). Renderer & Kachel-Pipeline (LOD), Ansichtsmodi, alle Overlays, Werkzeuge (Auswahl, Hand, Zoom, Zuweisen, Transformieren, Hilfslinie, Messen, Marke/Text), Snapping + Ausrichthilfen mit Abstandsanzeige, Inline-Maße, Ziehen von Stegen/Rändern als Transaktionen, Hover-Karte, Kontextmenüs.
- **↳ Opus-Eskalation:** wenn das 60-fps-Budget nach zwei Optimierungsrunden verfehlt wird.
- **Teilmeilensteine (ein PR je Teil, festgelegt 2026-12-11 nach Bestandsaufnahme von Kern, App, Render-Protokoll und Session):**
  - [x] M8a Kern-Erweiterungen in `spork-canvas` nach `ui/canvas.md` 5.3 (Duplizieren durch Ziehen, Mitschieben, Raster-Griffe, `GutterTarget::commands_for_width`), `DragPayload`, Verlaufstexte `history-duplicate-items` und `history-grid-size`. Keine App-Änderung.
  - [x] M8b Session-Lücken L1 (`assign_pages`, `swap_slots`), L8 (Ausschnitt `analysis`), L10 (`locate_pages`) und L9 (Aufgabe `preview_sheet`, `impose --sheet N` im CLI-Worker) mit Spec-Abschnitten in `session-rpc.md`, Verlaufstexten DE/EN, Schema und Tests.
  - [x] M8c Render-Protokoll Version 3 mit `Tile`, Kachel-Dienst `app/src/render/` (Pool, Stufen, RAM- und Platten-Cache, Warteschlange, Fehler und Platzhalter), Abnahmetest 4.
  - [x] M8d Rahmen des Canvas `app/src/canvas/`: Fensterzustand (Ansichtsmodus, Seitenmodus, Zoom, Einblendungen, Fangen), Szenen aus den Ausschnitten `sheet` und `layout`, Modus Bogen mit allen Einblendungen, Kopfzeile, Lineale, Mini-Navigator, Statusleiste, Befehle `view.*`; Abnahmetests 1 (Bogen) und 5.
  - [x] M8e Übrige Ansichtsmodi (Übersicht, Leseansicht, Ausschießmuster, Ausgabevorschau, Separationen als Platzhalter, 3D über Taste 7) und die dafür nötigen Aufnahmen in `fixtures/mock-session/`; Abnahmetests 1 bis 3.
  - [x] M8f Werkzeuge und Gesten: Effekte ausführen, Transaktionen und `refused`, Werkzeugoptionen, Fangen und Ausrichthilfen, Marke, Text, Hilfslinie, Messen, Zoom, Hand; Abnahmetests 6 bis 9.
  - [x] M8g Inline-Maße, Hover-Karte, Kontextmenüs, Ablegen von Seiten, Dateien und Assets; Abnahmetests 10 bis 14. In vier Schritten (wie M7f von M7e): M8g-1 Inline-Maße (Test 10), M8g-2 Hover-Karte (Test 13), M8g-3 Kontextmenüs (Test 14) und M8g-4 Ablegen und Tauschen (Tests 11 und 12).
  - [x] M8h Tastatur und Bedienhilfen-Baum, mehrere Fenster und `workspace-state`, Schreibschutz, Benchmark `app/benches/canvas.rs` mit CI-Budgets; Abnahmetests 15 bis 18.
- **Abnahme:** Performance-Budget (9.4); jede Geste = genau ein Undo-Schritt; Interaktionstests über die Testschnittstelle des Toolkits mit MockSession. Erfüllt am 2026-12-12: alle 18 Abnahmetests aus `docs/specs/ui/canvas.md` 15 (Test 6: jede Geste ein Verlaufsschritt); die Budgets misst der CI-Schritt „Canvas budgets“ auf Ubuntu, macOS und Windows, Zahlen in STATUS.

### M9 – Kern-Panels & Schnellstart `[SONNET]` · L
- **Kontext-Einstieg:** `00-index`, `07-ui-ux` (7.4, 7.8), `07b-ui-canvas-inspector-menues` (7.6), `docs/specs/ui/panels-core.md`.
- **Aufgaben:** Quellen, Seiten, Bogenleiste, Inspector (alle Kontexte, Herkunftssymbole), Struktur, Prüfungen (mit Beheben), Verlauf (mit Werten des letzten Schritts), Bibliothek (alle Asset-Typen, Bereiche), Schnellstart-Panel, Layout-Vorschläge.
- **Teilmeilensteine (ein PR je Teil, festgelegt 2026-12-12 nach Bestandsaufnahme von App, Session und Spec; Abschnittsnummern nach `docs/specs/ui/panels-core.md`):**
  - [x] M9a Session und Kern für die Panels, ohne Oberfläche: `instantiate_template` (L2), `defaults::layout`, `part` und `product` (L6, 5.5), Befehl `split_layout_by_size` (PC1), Einstellung `favorite_assets` (PC2), Passwort geschützter Quellen (PC3), `preview_suggestion` (PC8), `HitOptions.locked` im Treffertest (PC4), Ergänzungen der Aufnahmen nach 13.2 (nur `booklet-saddle-16` und `issues` `locate_pages`; die Meldungen auf Bögen und Rückseiten ziehen mit M9c); Verlaufstexte DE/EN, Schema, Tests. Der Schlüsselbund kommt als `SecretStore` von der App (siehe STATUS, Später).
  - [x] M9b Rahmen der Panels (Ausschnitte anfordern, Zustand, `DragPayload` erzeugen) und die Panels Quellen, Seiten und Seitenvorschau (Abschnitte 2 und 3).
  - [x] M9c Bogenleiste, Struktur (mit Sichtbarkeit und Sperre) und Verlauf mit den Werten des letzten Schritts (4, 6, 9); dazu die Aufnahme `large-500-sheets` (Meldungen auf den Bögen 3, 217, 497) nach 13.2. Die Warnung auf der Rückseite von Bogen 3 in `issues` zieht mit M9f um (die Engine ortet Slot-Meldungen nur am ersten Bogen eines Formenblocks).
  - [x] M9d Inspector 1: Kontext-Tabs, Pfadzeile, Herkunftssymbole und Zurücksetzen (5.1, 5.2), Kontexte Auftrag, Produkt und Teil (5.3.1 bis 5.3.3) mit dem Test `inspector_fields_match_spec`.
  - [x] M9e Inspector 2: Layout, Bogen, Nutzen und Seite (5.3.4 bis 5.3.7), Sektion Layouts im Tab Auftrag (5.4), Vorgaben für neue Layouts und Teile (5.5). In Teilen mit je einem PR (festgelegt 2026-12-16, der Umfang ist größer als die übrigen Teile): M9e1 Seite (5.3.7) · M9e2 Bogen (5.3.5) und Nutzen (5.3.6) · M9e3 Layout (5.3.4) · M9e4 Sektion Layouts (5.4) und Vorgaben (5.5).
  - [x] M9f Prüfungen mit Beheben und Bibliothek mit allen Asset-Typen, Bereichen und Vorlagen-Galerie (8, 7); dazu die Aufnahme `issues` mit der Warnung auf der Rückseite von Bogen 3 (Engine-Bedarf in `docs/specs/engine-backlog.md`). In Teilen mit je einem PR (festgelegt 2026-12-19, der Umfang ist größer als die übrigen Teile): M9f1 Prüfungen (8) mit der Aufnahme `issues` · M9f2 Bibliothek (7.1 bis 7.4 Anwenden, 7.6, 7.7) · M9f3 Vorlagen-Galerie und Vorlage speichern (7.4, 7.5).
  - [x] M9g Layout-Vorschläge und Schnellstart mit Ablagefläche `drop_area` (10, 11). In Teilen mit je einem PR (festgelegt 2026-12-19; R1 hat den Schnellstart und das Panel in einer ersten Fassung gebracht, es fehlen die Eingaben, die Bogenbilder, die Abnahmetests und Teile des Ablaufs): M9g1 Layout-Vorschläge (10) mit Eingaben, Mini-Bogen über `preview_suggestion` (PC8) und den Abnahmetests 10.6 · M9g2 Schnellstart und Ablagefläche (11, 12.1 `drop_area`): Zurück und `replace_last`, Tastatur, Quellenzeilen mit Anschnitt und Farben, Dateiauswahl, Karte „Vorlage …“, Abnahmetests 11.7.
  - [x] M9h Arbeitsbereiche Start, Seiten und Ausschießen (12), Bild-Snapshots je Panel und Arbeitsbereich, Ende-zu-Ende „PDF ablegen → Broschüren-Vorschlag → Export“ (13.1 Nr. 4), Abnahme. `recent`, `examples` und `news` bleiben bis M11 Platzhalter (Zuletzt geöffnet und Beispielaufträge sind Aufgaben von M11, `files.md` 2.3 und 7.3).
- **Abnahme:** Spec-Checklisten erfüllt; E2E „PDF ablegen → Broschüren-Vorschlag → Export“ in der echten App.

### M10 – Fach-Panels `[SONNET]` · L
- **Kontext-Einstieg:** `00-index`, `07-ui-ux` (7.4), `docs/specs/ui/panels-domain.md`, `02-feature-katalog`.
- **Aufgaben:** Marken-Liste/-Editor + Markensätze; Variable Daten; Falzschema-Editor + 3D-Vorschau (`wgpu`); Sammelform-Editor (Items, Mengen, Ergebnis); Kacheln; Schnittplan-Ansicht; Ausgabe-Arbeitsbereich (Profile, Dateiliste-Vorschau, Datenexporte, exakte Ausgabevorschau); Statistik & Kosten; Kalibrier-Assistent der Duplex-Passerkorrektur.
- **Teilmeilensteine (ein PR je Teil, festgelegt 2026-12-20 nach Bestandsaufnahme von App, Session und Spec; Abschnittsnummern nach `docs/specs/ui/panels-domain.md`):** Die Engine-Lücken PD2, PD4, PD5, PD8, PD9, PD12 und PD13 (`docs/specs/engine-backlog.md` E2 bis E8) baut Block B nicht; ihre Stellen zeigen den Zwischenstand nach 1.4 („–“ oder ausgegraut mit `ui-not-available`), außer eine Opus-Eskalation (10.5) ist für ein Panel nötig.
  - [x] M10a Session ohne Oberfläche: Ausschnitt `output_files` (PD3), Aufgabe `export_registration_test` mit CLI `--registration-test` (PD6), `calibrate_registration` (PD7), `export` mit `on_conflict` (PD10), Einstellung `open_after_export` (PD11), die Verlaufstexte aus 1.3 (`LABEL_KEYS`, `session.ftl` DE/EN, Test `labels_exist`); Schema, Tests.
  - [x] M10b Marken-Liste und Marken-Editor mit Markensätzen und dem Inspector-Kontext Marke (2). In Teilen mit je einem PR (festgelegt 2026-12-20, der Umfang ist größer als die übrigen Teile): M10b1 Liste, Markensätze und Aktionen (2.3.1, 2.4 bis 2.7; Abnahmetests 1–3, 7, 10–12) · M10b2 Inspector-Kontext Marke mit Feldern je Art und Vorlagenfeldern (2.3.2 bis 2.3.4; Abnahmetests 4–6, 8, 9).
  - [x] M10c Variable Daten (3); Datensatzprüfung und Navigator im Zwischenstand bis PD4 und PD5.
  - [x] M10d1 Falzschema-Editor (4); Planobogen aus dem Endzustand von `simulate`, Schrittsteuerung ausgegraut bis PD2 (E2).
  - [x] M10d2 3D-Falzvorschau (5), Renderer auf der CPU statt `wgpu` (ADR-0028); Falzmodus im Zwischenstand bis PD2.
  - [x] M10e Signaturplan-Tabelle und Bundzuwachs-Tabelle (6, 7); Tiefen und Kalibrierung im Zwischenstand bis PD9.
  - [x] M10f Sammelform, Kacheln und Schnittplan (8, 9, 10); Kachel-Bezeichnung und -Größe im Zwischenstand bis PD14.
  - [x] M10g Ausgabe und Ausgabevorschau (11) mit Dateiliste, Datenexporten und Exportablauf; geteilt (festgelegt 2026-12-24) in M10g1 (Panels Ausgabe und Ausgabevorschau, Profile, Dateiliste, Datenexporte, Aufnahme `export`) und M10g2 (Exportablauf 11.4: Prüfung, Konflikt-Dialog, Fortschritt, Ergebnis, Öffnen danach).
  - [x] M10h Statistik & Kosten (12; Kosten im Zwischenstand bis PD8), Kalibrier-Assistent der Duplex-Passerkorrektur (13) und der Platzhalter Separationen (14); geteilt (festgelegt 2026-12-24) in M10h1 (Statistik & Kosten und Platzhalter Separationen) und M10h2 (Kalibrier-Assistent).
  - [x] M10i Arbeitsbereiche Marken, Falzen und Ausgabe (15), Funktions-Checkliste `feature_reachability` (16.1), visuelle Tests (16.2), Querschnittstests (16.3), Abnahme, Vorabversion 0.5. Die Arbeitsbereiche selbst stehen seit M7d samt Snapshots in DE und EN; geteilt (festgelegt 2026-12-24) in M10i1 (Panel-Snapshots 16.2 mit 200 % und hohem Kontrast, Test `workspace_defaults` 15.4), M10i2 (`feature_reachability` 16.1 und Querschnittstests 16.3), M10i2b (die registrierten, aber noch nicht verdrahteten Befehle der Checkliste und die Panel-Aktionen ohne Befehl, die M10i2 gefunden hat) und M10i3 (Abnahme, Vorabversion 0.5). M10i3 ist geteilt (festgelegt 2026-12-25): M10i3a schließt die Lücken der Checkliste, die nur die App betreffen (B05 `pages.rotate.auto`, B06 `pages.split_spreads` mit Popover, C21 `sheet.align.*` mit Bezug in den Werkzeugoptionen, D07 Wendeart der Presse im Bibliothekseditor); M10i3b ist die Abnahme mit Version 0.5.0, dem Archiv der STATUS-Einträge und der Vorabversion mit App im Paket. A09 `file.pack` bleibt bei M11 (L3), G03 und die übrigen Engine-Lücken stehen im Engine-Backlog. Erledigt am 2026-12-25.
- **Abnahme:** Jede Funktion mit Status 1.0 aus Kap. 02 ist in der UI erreichbar (Funktions-Checkliste abgehakt); visuelle Tests. Erfüllt am 2026-12-25: `feature_reachability` prüft die Checkliste; Ausnahmen sind A09 `file.pack` (M11, L3), G03 Datenfeld einfügen (Engine-Backlog), die Engine-Lücken G07 (Datensatzprüfung, PD4) und I06 (freier Winkel, PD13) sowie H08 (M14); von J04–J10 (Hotfolder) prüft die Checkliste nur den Befehl `automation.hotfolders`, Dienst und Panels kommen mit M12; visuelle Tests sind die Panel-Snapshots 16.2 und die Baselines der Arbeitsbereiche.

### M11 – Persistenz, Robustheit, Onboarding `[SONNET]` · M
- **Kontext-Einstieg:** `00-index`, `04-domaenenmodell` (4.10), `07-ui-ux` (7.10), `docs/specs/ui/files.md`.
- **Aufgaben:** Speichern/Laden/Autosave/Wiederherstellung, Relink/Ersetzen/Dateiüberwachung, `.sporkpack` erstellen/öffnen (Zip-Slip-Schutz), zuletzt geöffnet, Bibliotheksverwaltung (Team-Ordner), Einstellungen vollständig inkl. Sichern und Wiederherstellen (`*.spork-settings`), Erst-Start, Tour, Beispielaufträge, Offline-Hilfe (`F1`), Diagnosepaket, Fehler-UX. Dazu aus dem Review: Dateizuordnung und Einzelinstanz, Cache- und Datenschutz-Einstellungen, Lineal-Ursprung, zweites Fenster.
- **Teile** (festgelegt 2026-12-25 nach Bestandsaufnahme gegen `docs/specs/ui/files.md`; ein PR je Teil):
  - [x] M11a Grundlage und Wiederherstellung: Ordner nach `files.md` 1.1, Log-Dateien mit Rotation (9.1), Panic-Hook und Crash-Dateien, Laufmarke `instance.json` (3.3), Benutzer und Rechner in der Sperre, Benutzer-Bibliothek aus `<data>/library`, Einstellungsfelder A3, A1 und A2 in der Session, Autosave (3.2), Karte „Wiederherstellung“ (3.4). Tests 16 Nr. 3, 4, 5. (2026-12-25)
  - [x] M11b Verknüpfungen, Sperre, Öffnen: A6 bis A8, Prüfen beim Öffnen und bei Fokus, Hinweisleisten im Dokument, Neu verknüpfen mit Seitenvergleich, Ordner durchsuchen, geänderte Quellen (6), Seite „gesperrt“ mit `platform/process.rs` (4), Fehlerseite im Tab und Migrationsleiste (2.1). Tests Nr. 2, 6, 7, 8. (2026-12-25)
  - [x] M11c Paket: L3 `pack`, Öffnen von `.sporkpack` mit Schutz beim Entpacken, A5 und Übernahme der Presets (5). Tests Nr. 11, 12. (2026-12-25)
  - [x] M11d Onboarding und Hilfe: Erst-Start (7.1), Tour (7.2), Beispielaufträge (7.3), Panel Zuletzt geöffnet mit Vorschaubildern (2.3), `F1` mit `help_id` und Platzhalterseiten (8). Tests Nr. 9, 10, 18. (2026-12-25)
  - [x] M11e1 (2026-12-26) Bibliothek und Cache: Abschnitt Bibliothek mit Team-Ordnern, A4 (`reload_library`, `library_status`), Konflikt beim Speichern (12), Abschnitt Speicher, Frist und L4 (10). Tests Nr. 14, 15.
  - [x] M11e2 (2026-12-26) Einstellungen sichern und Diagnose: Sichern und Wiederherstellen `*.spork-settings` (11), Diagnosepaket und Fehler melden (9). Tests Nr. 13, 16.
  - [x] M11f1 Betriebssystem-Integration: Programmargumente, Dateizuordnung, Einzelinstanz (13). Test Nr. 17. (2026-12-27)
  - [x] M11f2a Fehleranzeige mit Details und `confirmations.json` (14, 14.1). Test Nr. 19. (2026-12-28)
  - [x] M11f2b Zweites Fenster wiederherstellen, Lineal-Ursprung in Messen und Positionsfeldern (15, 15.1), Abnahme M11. Test Nr. 1. (2026-12-28)
- **Abnahme:** Crash-Recovery-Test, Relink-Szenarien, Erst-Start-Test. Erfüllt am 2026-12-28: die 19 Abnahmetests aus `files.md` 16 bestehen, darunter Nr. 3 (Absturz und Wiederherstellung), Nr. 7 (Relink) und Nr. 9 (Erst-Start).

### M12 – Automatisierung `[SONNET]` · M
- **Kontext-Einstieg:** `00-index`, `08-automation-schnittstellen` (8.2, 8.3), `docs/specs/hotfolder.md`.
- **Aufgaben:** `spork-automation` nach Spec, `spork-hotfolderd` + OS-Dienst-Integration (Windows-Dienst, systemd, launchd), Statusanzeige im Infobereich, JSON-RPC-IPC, Arbeitsbereich Automatisierung, Sidecar-Dateien & Dateinamen-Variablen, Verkettung, Protokolle; Gleichwertigkeit von GUI und CLI prüfen (8.2). Dazu aus dem Review: Journal und Wiederanlauf, Polling-Rückfall, Kindprozess je Auftrag mit Limits, Vorlagen mit automatischer Planung, Aufbewahrungsfristen.
- **Teile** (Bestandsaufnahme 2026-12-28: `spork-automation` und `spork-hotfolderd` sind leere Gerüste, `spork hotfolder run` meldet „kommt mit M12“, die Lücken H1 bis H3 aus `hotfolder.md` 13 sind offen, der Arbeitsbereich `automation` hat nur Platzhalter-Panels; ein PR je Teil):
  - [x] M12a Konfiguration und CLI-Lücken: Typen `spork_automation::config`, Lesen und Prüfung nach `hotfolder.md` 3, Sidecar-Typen (4.4), Dateinamen-Variablen und Muster (6.3), H3 `spork schema hotfolders|sidecar` mit `gen-schema`, H1 `auto_layout` in `spork impose --template`, H2 `--dry-run` und `--pages`. Texte `hotfolder.ftl`.
  - [x] M12b Laufzeit: Erkennen mit Ereignissen und Polling, Stabilität, Modus Einzeln und Dateigruppe, Parameter-Vorrang, variable Daten, Journal, Warteschlange, Kindprozess je Auftrag mit Grenzen, Wiederholen, Wiederanlauf, ein Besitzer (4, 5, 6.1, 9.1). Tests Nr. 1 bis 8, 10 bis 13, 15. (2026-12-28, PR 66)
  - [x] M12c Nachaktionen, Verkettung, Aufbewahrung, Protokolle (7, 8, 10.2). Tests Nr. 9, 14, 17, 18. (2026-12-28)
  - [x] M12d Betrieb: IPC (10.1) über Unix-Socket und Named Pipe mit Zugriffsschutz, `spork-hotfolderd run|status|service`, `spork hotfolder run`, systemd-, launchd- und Windows-Dienst, Installationsdoku je System (9.2). Test Nr. 16. Der offene Punkt Nr. 10 ist geklärt (Windows-Dienst mit SMB-Freigaben zuerst). Teile, ein PR je Teil:
    - [x] M12d1 Steuerung der Laufzeit: Schnittstelle `AutomationClient` im Prozess mit allen Methoden aus 10.1 (Status, Aufträge, Pausieren, Abbrechen, Erneut versuchen, Nachaktionen erneut, Konfiguration lesen, prüfen und speichern mit Neuladen, Testlauf, Benachrichtigungen), ohne Transport.
    - [x] M12d2 IPC: JSON-RPC je Zeile über Unix-Socket und Named Pipe mit Zugriffsschutz, `hello` mit Versionsprüfung, `spork-hotfolderd run|status`, `spork hotfolder run`, Dienstprotokoll `service.log`. Test Nr. 16.
    - [x] M12d3 Dienste: `spork-hotfolderd service install|uninstall|start|stop` für den Windows-Dienst, Units für systemd, plist für launchd, Installationsdoku je System (Windows zuerst).
  - [x] M12e Oberfläche: Arbeitsbereich Automatisierung (12.1 bis 12.6), Statusleiste (11.1), „Im Programm ausführen“, Infobereich `spork-hotfolderd tray` (11.2), Gleichwertigkeit GUI und CLI (8.2), Abnahme M12. Test Nr. 19. Teile, ein PR je Teil:
    - [x] M12e1 Verbindung: die App verbindet sich mit dem Dienst (erst Adresse des Dienstes, dann die des Benutzers, alle 10 s erneut), Benachrichtigungen, Statusleiste „Hotfolder ●“ mit vier Zuständen und Klick zum Arbeitsbereich (11.1), Dienst starten/stoppen je System (9.3), „Im Programm ausführen“ mit der Laufzeit im Prozess (9.2).
    - [x] M12e2 Hotfolder-Liste, Warteschlange, Protokoll mit Filter, Details und Statistik (12.1, 12.3, 12.4, 12.6).
    - [x] M12e3 in zwei Teilen, je ein PR:
      - [x] M12e3a Regel-Editor (12.2) mit den Gruppen Allgemein, Eingang, Vorlage, Dateinamen, Ausgabe und Grenzen, Live-Prüfung, Testlauf und Speichern mit Konfliktfall; Schreiben einzelner Hotfolder in den Text der Datei, ohne Kommentare und unveränderte Einträge anzufassen; in der Hotfolder-Liste „Neu“, „Duplizieren“ und „Löschen“ (12.1).
      - [x] M12e3b Formulare für Nachaktionen, Fehleraktionen und variable Daten, Seite „Dienst“ (12.2) und CLI-Befehlsgenerator (12.5).
    - [x] M12e4 Infobereich `spork-hotfolderd tray` mit Autostart und Benachrichtigung (11.2), in zwei Teilen:
      - [x] M12e4a Programm im Infobereich: Symbol mit vier Zuständen, Tooltip, Menü, „Alle anhalten“/„Alle fortsetzen“, Protokollordner, Benachrichtigung bei neuem Fehler, „Spork Imposer öffnen“ über `spork-app --workspace automation` (auch an eine laufende App).
      - [x] M12e4b Autostart (Windows `Run`, macOS LaunchAgent, Linux XDG-Autostart) und die Einstellungen Autostart und Benachrichtigungen im Arbeitsbereich Automatisierung, Benutzerdoku.
    - [x] M12e5 Test Nr. 19 mit Bild-Snapshots, Gleichwertigkeit GUI und CLI (8.2), Abnahme M12. Der Nachweis zu 8.2 fand eine Lücke: dem kopierten Aufruf fehlten `--user`, `--host` und `--lang` des Exports; jetzt enthält er sie. (2027-01-01)
- **Abnahme:** Integrationstests (Stabilität, Fehlerpfad, Verkettung, Parallelität, Sicherheitsfälle Symlink/Traversal); Installationsdoku je OS. Erfüllt am 2027-01-01: Tests Nr. 1 bis 18 in `crates/spork-cli/tests/hotfolder.rs` (Stabilität 1, Fehlerpfad 6, Verkettung 9, Parallelität 10, Symlink und Traversal 11), Test Nr. 19 in der App mit Bild-Snapshots, Gleichwertigkeit GUI und CLI in `crates/spork-cli/tests/gui_cli.rs`; Installationsdoku je System in `docs/user/hotfolder-service.md`.

### M13 – Packaging, Doku, Übersetzung `[SONNET]` · M
- **Kontext-Einstieg:** `00-index`, `09-qualitaet` (9.5, 9.7), `11-open-source`, `docs/specs/release.md`.
- **Aufgaben:** Installer 3 OS, Updater (opt-in), Signier-Hooks (Secrets dokumentiert), Third-Party-Notices, SBOM; Benutzerhandbuch DE/EN (mdBook, offline mitgeliefert, `F1`-Anker), Entwicklerdoku, Weblate-Konfiguration, i18n-Vollständigkeit in CI, Projektwebsite (GitHub Pages). Verteilkanäle: winget, Homebrew-Cask, Flathub.
- **Teile** (Bestandsaufnahme 2027-01-02: `preview.yml` baut Archive ohne Installer mit `spork`, `spork-app` und Render-Worker, ohne `spork-hotfolderd` und `spork-tray`; `xtask release` und `bundle` sind Stubs; das Handbuch besteht aus Platzhalterseiten; der Update-Check ist nur eine Einstellung; `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md` und Vorlagen fehlen; die Prüfung gleicher Fluent-Schlüssel gibt es, die Namen der eingebauten Bibliothek sind nur deutsch. Spec `docs/specs/release.md`, ein PR je Teil):
  - [x] M13a Spec `release.md`, Aufteilung, Community-Dateien und Entwicklerdoku (Spec 10).
  - [x] M13b Übersetzung: erweiterte Vollständigkeitsprüfung, englische Namen der eingebauten Bibliothek, Startfehler des Viewers, Weblate-Beschreibung (Spec 9).
  - [ ] M13c Handbuch: mdBook EN und DE, Anker, `gen-help` mit mdBook, `every_help_id_resolves` Pflicht, Link-Prüfung in CI, Datenschutzkapitel (Spec 7).
  - [ ] M13d Update-Check mit signiertem Manifest, Leiste, `help.check_updates`, Kanal (Spec 6).
  - [ ] M13e Installer und `release.yml` (Spec 2 bis 5), in drei Teilen: M13e1 Workflow, Linux (AppImage, deb, rpm, Flatpak-Manifest), SBOM, Prüfsummen, Changelog, Signier-Hooks; M13e2 Windows (NSIS, MSI); M13e3 macOS (Universal-Bundle, DMG, Ereignis „Dateien öffnen“).
  - [ ] M13f Verteilung und Website: winget, Homebrew, Flathub-Metadaten, `pages.yml` (Spec 8).
  - [ ] M13g Abnahme, Version 0.9.0, Archiv der STATUS-Einträge, Vorabversion 0.9 Beta (Spec 11).
- **Abnahme:** Installierbare Artefakte aus CI für 3 OS; Doku-Site baut; 100 % DE/EN-Schlüssel.

## Block C – `[OPUS]` Härtung, Separationen, Audit (M14)
> **Modellwechsel 2: Sonnet → Opus.**

### M14 – Härtung & Audit `[OPUS]` · L
- **Kontext-Einstieg:** `00-index`, `docs/STATUS.md`, `docs/specs/engine-backlog.md`, `06-pdf-pipeline` (6.3), `07-ui-ux` (7.1, 7.11), `02-feature-katalog`, `09-qualitaet`.
- **Aufgaben:**
  - [ ] `spork-sep-worker` (MuPDF, AGPL, eigene LICENSE/NOTICE): Separationen, Überdrucken-Vorschau, Farbauftrag/TAC, CIP3-Farbzonen-Vorschaubilder; Spec für das Separationen-Panel.
  - [ ] Engine-Backlog aus Block B abarbeiten.
  - [ ] Realkorpus-Tests, Fuzzing-Kampagne, Profiling & Performance-Fixes.
  - [ ] Sicherheitsreview (Session-Schnittstelle, Socket des Dienstes, Hotfolder, ZIP, XML, Pfade) + Fixes.
  - [ ] UX-Audit: Bild-Snapshots aller Arbeitsbereiche, Prüfung gegen 7.1/7.11; Funktions-Checkliste (Kap. 02) – mit `/code-review` auf Hochrisiko-Code aus Block B (Canvas-Transaktionen, Nebenläufigkeit zwischen Oberfläche und Session).
  - [ ] Ergebnis: `docs/specs/rc-fixes.md` – priorisierte, Sonnet-taugliche Aufgaben.
- **Abnahme:** Keine offenen Error-Befunde in Engine/PDF/Security; Fix-Liste vollständig spezifiziert.

## Block D – `[SONNET]` Release 1.0 (M15)
> **Modellwechsel 3: Opus → Sonnet.**

### M15 – Release 1.0 `[SONNET]` · M
- **Kontext-Einstieg:** `00-index`, `docs/specs/rc-fixes.md`, `09-qualitaet` (9.7).
- **Aufgaben:** rc-fixes umsetzen, Separationen-Panel, Feinschliff, Übersetzungen, Doku, Release-Notes; `v1.0.0-rc.1` → Druckereien als Beta-Tester → Feedback einarbeiten → `v1.0.0`.
- **Abnahme:** Release-Checkliste (9.5–9.7) vollständig grün.

## Nach 1.0 (2.x) – Grobplanung
- **Block E `[OPUS]`:** Freiform-Nesting (Stanzkonturen, No-Fit-Polygone), Rollen-/Bahnplanung, JDF/XJDF-Eingang + JMF, PDF/VT, Skripting-/Plugin-Architektur (Rhai, WASM), REST-API-Design, PDF/X-6.
- **Block F `[SONNET]`:** UI dafür, REST-Server, Workflow-Anbindung (Konnektor), weitere Sprachen, Community-Bibliothek-Repo, PS/EPS-Import via Ghostscript, Direktdruck.

## 10.5 Modellregeln (gilt für alle Blöcke)
| Opus | Sonnet |
|---|---|
| Architektur, Datenmodell, ADRs | Projektgerüst, Konfiguration, CI-YAML |
| Algorithmen (Geometrie, Falzen, Nesting, Optimierung, Creep) | UI-Komponenten, Panels, Formulare, Styling |
| PDF-Interna, Farbe, Schriften, Standards (JDF, CIP3, PDF/X) | Serializer/Boilerplate nach fertiger Spec |
| Sicherheits-/Korrektheits-Audits, schwierige Querschnitts-Bugs | Tests nach vorgegebenen Fällen, Fixtures nach Liste |
| **Specs für Sonnet schreiben** | i18n-Texte, Doku, Packaging, Release |
- **Wechselminimierung:** 1.0 braucht genau **3 Modellwechsel** (A→B→C→D); ein Fable-Review auf Wunsch kommt dazu. Innerhalb eines Blocks wird nicht gewechselt; Ausnahmen laufen über Subagenten (Opus delegiert Mechanisches an Sonnet-Subagenten; Sonnet eskaliert ≤ 2× je Meilenstein an einen Opus-Subagenten).
- **Fable** ist nicht eingeplant. Es läuft nur auf ausdrücklichen Wunsch des Projektinhabers als Review an einer Blockgrenze. Das erste Review über den Gesamtplan war am 2026-12-05 (Protokoll: `13-review-protokoll.md`); der sinnvollste weitere Zeitpunkt ist Abnahmepunkt 3 nach M6b.
- **Explore-/Such-Subagenten** laufen mit Sonnet (breite Codesuche, nur Ergebnis zurück).
- **Pläne/Specs** immer mit Opus (Benutzervorgabe).

## 10.6 Wiedereinstiegs-Protokoll (jede neue Sitzung / nach Auto-Compact)
1. `CLAUDE.md` (automatisch) → `docs/plan/00-index.md` → `docs/STATUS.md`.
2. Nur die unter „Kontext-Einstieg“ des aktuellen Meilensteins gelisteten Dateien lesen – **nie den ganzen Plan**.
3. Arbeiten in kleinen Commits; nach jedem abgeschlossenen Aufgabenpunkt `STATUS.md` aktualisieren (so geht bei Kompaktierung nichts verloren).
4. Meilenstein-Ende: Tests/CI grün, `STATUS.md` + Checkboxen im Meilenstein aktualisieren, Push, PR (ein PR je Meilenstein oder Teil-Meilenstein).
5. Abweichungen vom Plan → in `STATUS.md` „Abweichungen“ + ggf. ADR; Plan-Dateien nur bei echten Entscheidungsänderungen anpassen.

## 10.7 Abnahmepunkte und Vorab-Releases
Die Oberfläche entsteht spät. Damit Überraschungen früh auffallen, gibt es feste Haltepunkte, an denen der Projektinhaber etwas sieht und entscheidet.

| Wann | Was liegt vor | Wer |
|---|---|---|
| nach M1 | Design-Prototyp, Messwerte, Toolkit-Wahl und Tor-Entscheidung | Projektinhaber (Abnahmepunkt 1) |
| nach M5 | ausgeschossene PDFs aus der CLI, Durchstich-Viewer | Projektinhaber (Abnahmepunkt 2), fachliche Prüfung an echten Aufträgen |
| nach M6a | **0.1 Technical Preview** (nur CLI) | Tester |
| nach M6b | Specs und aktualisierter Prototyp | Projektinhaber (Abnahmepunkt 3) |
| nach M10 | **0.5 Alpha** (App mit allen Funktionen, raue Kanten) | Tester |
| nach M13 | **0.9 Beta** (Installer, Handbuch) | Druckereien |
| nach M15 | **1.0** | alle |
