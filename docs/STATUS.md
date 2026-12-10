# STATUS

> Höchstens rund 3.000 Token. Älteres wandert nach `docs/status-archive/`. Nach jedem erledigten Aufgabenpunkt aktualisieren.

## Aktuell
- **Meilenstein:** M6b UI-Verträge, Canvas-Kern, Specs (Block A, **Opus**), begonnen 2026-12-09. Danach Halt an Abnahmepunkt 3.
- **Gerade:** Design-Prototyp auf Spec-Stand bringen (7.12), danach Abnahme M6b. PR #8 ist offen und wächst bis zum Abnahmepunkt 3.
- **Blockiert:** nichts.
- **M6b bisher:**
  - 2026-12-09 – Begonnen. M6a-Einzelheiten stehen in `docs/status-archive/2026-12-m6a.md`.
  - 2026-12-09 – Spec `docs/specs/session-rpc.md` (Nachrichten, Revisionen, Ausschnitte, Ansichtszustand, Aufgaben, Bibliothek, Einstellungen, Fehlercodes, Abnahmetests).
  - 2026-12-09 – Session rechnet selbst: Ausschnitte `issues`, `imposed`, `sheet`, `stats`, `signature_plan`, `cut_plans`, `gang_plans`, `history`; `settle()` rechnet erst, wenn keine Anfrage wartet; `imposed_changed` nennt nur geänderte Layouts (Fingerabdruck je Layout); `if_revision` → `stale`; Ansichtsänderungen (Auswahl, Bogen, Seite, Werkzeug). Engine: `ImposePlan::head`, `gang_plans`.
  - 2026-12-09 – Neue Befehle `move_pages`, `duplicate_layout`, `clear_slot_overrides`, `apply_suggestion` mit Verlaufstexten DE/EN.
  - 2026-12-09 – Session-Thread `SessionHandle` (Antwort, dann ihre Ereignisse, dann eine Berechnung), `Recorder` und `MockSession` mit gemeinsamer Schnittstelle `SessionClient` (ADR-0024). 43 Tests.
  - 2026-12-09 – `check_sources` (ein Verlaufsschritt für geänderte Status), Bibliotheksanfragen (`list_assets` über alle Ebenen mit „verdeckt“, `get_asset`, `save_asset`, `delete_asset`, `list_templates`, `save_template`, Ereignis `library_changed`, danach neu rechnen) und Einstellungen (`settings.json`, unbekannte Felder bleiben, `settings_changed`). `spork-library`: `Library::entries`, `Library::delete`.
  - 2026-12-09 – Hintergrundaufgaben: `start_task`, `cancel_task`, `list_tasks`, `task_progress`, `task_finished`; Arten `add_sources`, `replace_source`, `new_from_template`, `suggest`, `export`, `export_data`, `export_proof`, `open_data` (mit Ausschnitt `records`). Worker über die Schnittstelle `Workers`; `ProcessWorkers` analysiert im PDF- und Render-Worker und exportiert über die CLI als Kindprozess, so gibt es nur eine Umsetzung der Ausgabe. Der Session-Thread wird von Aufgaben geweckt. Ende-zu-Ende-Test mit echten Prozessen in `spork-cli`.
  - 2026-12-10 – JSON-Schema der Session-Nachrichten (`schema/session.schema.json`). Engine-Ausgabe für den Canvas: `Placement.head` und `spine`, `ImposedSheet.form_rect`, `PlacedMark.bounds`; Modell: `Layout.guides` (Hilfslinien, sperrbar, ohne Einfluss auf Berechnung und Cache-Schlüssel), `WorkStyle::back_transform`.
  - 2026-12-10 – Canvas-Kern `spork-canvas` nach Spec `docs/specs/canvas.md`: Viewport und Anordnung der Bogenseiten (nebeneinander, durchscheinend, Übersicht), Lineale und Messen, Szene je Bogenseite mit Stegen, Treffertest, Fangen mit Ausrichthilfen, Stege als Layout-Parameter (Signatur, Step & Repeat, N-up, Schneiden & Stapeln) und Zustandsautomat für Gesten. Jede Geste mit Änderung ist eine Transaktion (`begin_tx` mit Revision, `dispatch` mit absoluten Werten, `commit_tx`) und damit ein Verlaufsschritt; `Esc` bricht ab. Verlaufstexte und Statusleisten-Hinweise DE/EN (`canvas.ftl`). 46 Tests, davon zwei gegen die echte Session. Die Fang-Einstellungen hält die App (Fensterzustand), nicht der Auftrag.
  - 2026-12-10 – UI-Specs `docs/specs/ui/`: README (Aufbau, gemeinsame Regeln, Vollständigkeits-Checkliste), `commands.md` (Registry, jeder Menübefehl → Session-Anfrage, Aliase, Lücken L1–L10), `shell.md`, `files.md`, `canvas.md`. Spec `docs/specs/hotfolder.md` (Konfiguration, Journal, Nachaktionen, IPC, 19 Tests). Neuer `docs/specs/engine-backlog.md` mit E1 (Anlage- und Greiferkante je Bogenseite). 30 Glossarbegriffe für Shell, Dateien, Canvas und Hotfolder.
  - 2026-12-10 – MockSession-Aufnahmen `fixtures/mock-session/` (23 Referenzaufträge, Liste im README dort), erzeugt mit `Recorder` gegen die echte Session; `SPORK_SNAPSHOTS=require` prüft sie in CI. Dabei gefunden und behoben: Ein schreibgeschützt geöffneter Auftrag nimmt keine Änderungen mehr an (`read-only` bei Befehlen, Rückgängig und Aufgaben, die den Auftrag ändern; `check_sources` meldet nur), und die Auto-Planung wählt aus allen Pressen, Papieren, Bogenformaten und Falzschemata der Bibliothek, nicht nur aus denen, auf die der Auftrag schon verweist.
  - 2026-12-10 – Panel-Specs `docs/specs/ui/panels-core.md` (Quellen, Seiten, Bogenleiste, Inspector mit Herkunftssymbolen, Struktur, Bibliothek, Prüfungen, Verlauf, Layout-Vorschläge, Schnellstart, drei Arbeitsbereiche) und `panels-domain.md` (Marken, Variable Daten, Falzschema-Editor, 3D-Falzvorschau, Signaturplan, Bundzuwachs, Sammelform, Kacheln, Schnittplan, Ausgabe, Statistik, Passerkorrektur, drei Arbeitsbereiche). Lücken der Session in `commands.md` 14 zusammengeführt (L1–L10, PC1–PC4, PC8, PD2–PD11); Engine-Backlog E2–E11. In der Session gleich geschlossen: `set_property` auf `/data` und `/overrides` des Auftrags (Kopie unter eigener ID, `null` entfernt), Datenquelle in `Changes.settings`, `Changes::affects(&Slice)`. U3-Prüffeld ist jetzt „Vorfalz“, weil der Kopfsteg kein eigenes Feld des Modells ist. 23 Glossarbegriffe.

## Erledigt
Einzelheiten zu M0 und M1: `docs/status-archive/2026-12-m0-m1.md`, zu M2: `docs/status-archive/2026-12-m2.md`, zu M3: `docs/status-archive/2026-12-m3.md`, zu M4: `docs/status-archive/2026-12-m4.md`, zu M5: `docs/status-archive/2026-12-m5.md`, zu M6a: `docs/status-archive/2026-12-m6a.md`.
- 2026-12-05 – **M0:** Anforderungen und Masterplan, Aufteilung in `docs/plan/`, ADR 0001–0012; Review 1 (Fable) mit ADR 0014–0016, Kapitel 07b und Abschnitt 10.7.
- 2026-12-06 – **Oberfläche nativ in Rust** (ADR-0017). Unterstützte Systeme: Windows 10 22H2 und 11, macOS ab 13 (ADR-0005), Linux mit glibc ab 2.35, X11 oder Wayland.
- 2026-12-07 – **M1 abgeschlossen (Abnahmepunkt 1):** Native Abhängigkeiten ohne CMake (ADR-0018), PDF- und Render-Worker als Kindprozesse (ADR-0014, ADR-0019), CI auf drei Systemen, Toolkit egui mit DirectX 12 unter Windows (ADR-0013), Design-Prototyp mit den Vorschlägen U1–U11 (`docs/specs/ui-vorschlaege.md`). PR #1 gemergt.
- 2026-12-07 – **M2 abgeschlossen:** Geometrie, Ausdrücke, Datenmodell mit Schema und Migration, Bibliothek mit eingebauten Daten v1, Fluent-Texte DE/EN, Session mit Undo, Transaktionen und Sperrdatei. PR #2 nach 13 Review-Korrekturen gemergt.
- 2026-12-07 – **M3 abgeschlossen:** Quellanalyse, Bild-Eingang, Komposition mit Marken und Schriften, Ausgabe im PDF-Worker mit Rückfrage vor dem Ersetzen, PDF/X-Prüfung, QR-Orakel, Struktur- und Render-Vergleich. PR #3 nach mehreren Review-Runden gemergt.
- 2026-12-07 – **CachyOS in der CI** (Wunsch des Projektinhabers): Testjob `Test (cachyos)` im Container `cachyos/cachyos-v3`, seine Spike-PDFs gehen in den Byte-Vergleich ein (1.5, 9.5). Erster Lauf grün: GCC 16.2.1, 101 Tests, Spike-PDFs bytegleich mit den drei anderen Systemen. Ubuntu bleibt Referenz und Bausystem.
- 2026-12-08 – **M4 abgeschlossen** bis auf den JDF-Falzkatalog (in M6a nachgeholt, siehe oben): Pipeline, Seitengeometrie, Faltsimulation, Signaturen, Druckarten, Step & Repeat, Schneiden & Stapeln, N-up und Kopfbindung, Bundzuwachs, Anschnitt, Marken, Meldungen, Statistik, Falzprodukte, Doppelseiten, Determinismus; Abnahme mit Invarianten, 55 Golden-Jobs, QR-Orakel und Benchmarks; Durchstich-Viewer. PR #4 nach vielen Review-Runden gemergt.
- 2026-12-09 – **M5 abgeschlossen (Abnahmepunkt 2):** Signaturplan „Auto“ mit Vakat-Strategien, Umschlag mit Rückenbreite, gemischte Endformate, Guillotine-Schnittplan, Sammelformen mit Auflagen-LP und Blockbelegung, Kacheln, Auto-Planung mit Kostenmodell, Duplex-Passerkorrektur mit Testbogen, variable Daten mit Streaming und getrennter Ausgabe. Abnahme: Ganging mit 30 Einträgen 51 ms, VDP 100.000 Datensätze mit 676 Byte je Datensatz, Schnittpläne aller Golden-Layouts geprüft. Zwei Befunde des Projektinhabers (Blockbelegung, Schnittmarken in der variablen Datei) umgesetzt. PR #5 gemergt.
- 2026-12-09 – **M6a abgeschlossen:** Exporte JDF 1.7 und XJDF 2.1/2.2 (gegen die CIP4-Schemas validiert), CIP3 PPF 3.0 (am Wortlaut der Spezifikation geprüft, Testorakel faltet nach Modell und nach PPF), Schnittdaten CSV/DXF/SVG, Schnittplan, Proofs, Auftragsbericht; CLI mit neun Befehlen, Exit-Codes, `--json` und 30 Golden-Tests. PR #6 gemergt. **Vorabversion 0.1.0** (Technical Preview, nur CLI) für Windows, macOS arm64/x64 und Linux mit Prüfsummen auf GitHub, veröffentlicht beim Merge von PR #7.

## Abweichungen vom Plan
- Fable war nicht eingeplant. Das Review lief auf ausdrücklichen Wunsch des Projektinhabers; die Modellregel in 10.5 ist entsprechend ergänzt.
- Oberfläche nativ in Rust statt Tauri + React (Entscheidung des Projektinhabers, ADR-0017), Toolkit egui (ADR-0013); M1 wuchs dadurch von L auf XL.
- Native Abhängigkeiten (qpdf, zlib, libjpeg, libzint) werden mit der `cc`-Crate statt über CMake gebaut; libjpeg (IJG) ersetzt libjpeg-turbo (ADR-0018).
- `SECURITY.md` aus M13 (Kap. 11) vorgezogen, weil das Repo schon öffentlich ist.
- Linux-AppImage des Testpakets aus `release.yml` (M13) vorgezogen: Jeder CI-Lauf baut es im Job „spike“ (Wunsch des Projektinhabers, damit Linux-Tester schneller testen; 9.5). Dafür gibt es den neuen Ordner `packaging/linux/`, den 3.2 noch nicht vorsieht.
- macOS ab 13 statt ab 11 (1.5), weil die vorgebauten PDFium-Binaries macOS 13 verlangen (ADR-0005, Entscheidung des Projektinhabers).
- Textformung mit `harfrust` statt `rustybuzz`, weil `rustybuzz` nicht mehr gepflegt wird (RUSTSEC-2026-0206; 6.4 Punkt 5, ADR-0020).
- Neues Crate `spork-data` (CSV, TSV, XLSX mit `csv`, `encoding_rs`, `calamine`), das 3.2 nicht vorsieht. Für große VDP-Aufträge schreibt `spork-pdf` die Seiten selbst auf einen qpdf-Sockel statt alles in qpdf aufzubauen, weil qpdf je Seite rund 2,2 KB behält (ADR-0021).
- CIP4-Schemas nicht in `fixtures/schemas/` (8.4), sondern zur Testzeit geholt, weil ihre Lizenz eine Mitgliedschaft verlangt (ADR-0022).
- Auftragsbericht ohne Typst (8.7): PDF über eigene Zeichnungsbeschreibung, anpassbar ist die HTML-Vorlage (ADR-0023).
- Vorab-Release 0.1 über einen eigenen Ablauf `preview.yml` mit Archiven statt Installern; `release.yml` mit Installern und Signierung bleibt bei M13 (9.5, 9.7). Neuer Ordner `packaging/cli/`. Vorabversionen entstehen beim Merge einer neuen 0.x-Version auf `main`, nicht erst durch einen Tag (9.5 sieht Tags vor), weil Cloud-Sitzungen keine Tags pushen dürfen.
- Falzkatalog unter `fixtures/folds/` statt `resources/library/folds/` (M4-Aufgabe in 10-meilensteine): er ist ein Testorakel und kein Bibliotheks-Asset.
- Session-Client (`SessionHandle`, `MockSession`, Aufzeichnung) in `crates/spork-session` statt `app/src/session/` (3.3), damit Aufzeichnen, Dienst und CLI ohne App auskommen (ADR-0024).
- Toolkit-Spike in `spikes/` (je Kandidat ein Crate plus gemeinsamer Kern) statt je einer Crate `spork-app` pro Kandidat: So bleibt `app/` frei für die gewählte App, und beide Kandidaten nutzen dieselbe Logik und Messung.

## Offene Punkte
- PPF-Falzfolgen in drei Fällen ungenau oder fehlend (Spec Exporte Abschnitt 5, „Offen“): ungleiche Feldbreiten (bis 2 mm daneben), derselbe Falzbogen mehrfach auf dem Druckbogen (ein Block um alle Kopien, Kopf-an-Kopf-Kopien ohne Drehung) und Falzprodukte aus Montageseiten (keine Falzfolge). Dafür braucht der Export je Kopie Rahmen, Drehung und die tatsächlichen Falzlagen aus der Engine – mit M6b oder auf Wunsch.
- Katalog-IDs für Kreuzfalz 16/32, Altarfalz 8, Wickelfalz 6/8 und Zickzackfalz 8: Sie passen nur gedreht oder gewendet zur Katalogzeichnung. Der JDF-Export müsste diese Lage in `Orientation` einrechnen (Spec Exporte Abschnitt 3) – mit M6b oder auf Wunsch.

Später:
- Meldungstext `E_INVALID_VALUE`: Er nennt nur `{ $value }`. Meldungen mit Feld und Grund (Marken, Profile, Signaturen, VDP-Bindung) zeigen deshalb eine Lücke. Texte je Feld und Grund (DE/EN) – mit der Meldungsliste der Oberfläche (M7).
- VDP mit Objektströmen oder Linearisierung: Der qpdf-Nachlauf hält die ganze Datei (rund 15 KB je Datensatz). Die Speicherzusage gilt deshalb nur ohne diese Optionen (ADR-0021). Abhilfe wäre ein eigener Schreiber für Objektströme – mit dem Dienst (M12).
- Datenquelle öffnen (`spork_data::DataSet` an `Input.records`) in App und Dienst – mit deren Befehlen (M7 ff.). Die CLI tut es seit M6a.
- Maße und Lage der mitgelieferten Schneidesystem-Profile (`resources/library/marks/markset.cutter.*.json`, Spec Marken 7.14) an den Herstellerunterlagen prüfen. Heute sind es Startwerte aus öffentlichen Angaben – vor Version 1.0.
- Namen eingebauter Presets übersetzbar machen (heute Deutsch) – spätestens M13.
- `E_SOURCE_ENCRYPTED` meldet bisher nur die CLI (seit M6a). Hotfolder und App setzen die Meldung mit ihren Befehlen (8.x, M7 ff.).
- Bildschirmleser, Tastatur, Tote Tasten und IME auf echten Rechnern mit `spike-egui` und dem Design-Prototyp (Prüfliste Schritte 9–18) – vor der Shell-Spec in M6b.
- Performance-Budgets (9.4): Die CI prüft heute die Budgets selbst. Das Scheitern bei mehr als 20 % Regression braucht gespeicherte Vergleichswerte je Runner-Typ – mit den App-Budgets (Kaltstart, Bildrate) in M7/M8.
- Nr. 8: „GPL-3.0 oder später“ bestätigen (vor dem ersten öffentlichen Release).
- Nr. 9: echte, anonymisierte Testaufträge für Abnahmepunkt 2 (vor M5).
- Nr. 10: Zielumgebung für Hotfolder (vor M12).
- Apple-Developer-Account, SignPath-Antrag (vor M13); Beta-Tester (vor M15); Pictogramm-Lizenz (M13); juristische Kurzprüfung des AGPL-Workers (vor M15).

Die vollständige Liste steht in `docs/plan/12-risiken-glossar.md` Abschnitt 12.2.
