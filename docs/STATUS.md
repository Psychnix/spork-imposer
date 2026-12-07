# STATUS

> Höchstens rund 3.000 Token. Älteres wandert nach `docs/status-archive/`. Nach jedem erledigten Aufgabenpunkt aktualisieren.

## Aktuell
- **Meilenstein:** M2 Kernmodell, Ausdrücke, Bibliothek, Session (Block A, **Opus**), begonnen 2026-12-07.
- **Gerade:** M2 ist umgesetzt; PR #2 wartet auf CI und Review. Danach M3 (PDF-Ebene). Nach M2 gibt es keinen Haltepunkt (10.7).

## Erledigt
Einzelheiten zu M0 und M1: `docs/status-archive/2026-12-m0-m1.md`.
- 2026-12-05 – **M0:** Anforderungen und Masterplan, Aufteilung in `docs/plan/`, ADR 0001–0012; Review 1 (Fable) mit ADR 0014–0016, Kapitel 07b und Abschnitt 10.7.
- 2026-12-06 – **Oberfläche nativ in Rust** (ADR-0017). Unterstützte Systeme: Windows 10 22H2 und 11, macOS ab 13 (ADR-0005), Linux mit glibc ab 2.35, X11 oder Wayland.
- 2026-12-07 – **M1 abgeschlossen (Abnahmepunkt 1):**
  - qpdf, zlib, libjpeg und libzint bauen ohne CMake auf allen drei Systemen (ADR-0018); die Spike-PDF mit Anschnitt und QR ist überall bytegleich.
  - PDF- und Render-Worker laufen als Kindprozesse (ADR-0014, ADR-0019); PDFium chromium/8179; Fixtures mit 1.024 Seiten; CI auf drei Systemen, mit Cache unter 8 min.
  - Toolkit egui (ADR-0013); das erste Vorschaubild in unter 300 ms ist Aufgabe für M7.
  - DirectX 12 gegen Vulkan gemessen (Projektinhaber, Windows 10, GTX 1060): bei warmem Start gleich schnell, erstes Vorschaubild nach 417–422 ms. Unter Windows wird DirectX 12 fest eingestellt (robuster, wie in der CI). Engpässe für M7: Fensteraufbau rund 400 ms, Render-Worker rund 350 ms (ADR-0013).
  - Design-Prototyp gebaut; die Gestaltungsvorschläge des Projektinhabers gelten als Rückmeldung und stehen als U1–U11 in `docs/specs/ui-vorschlaege.md` (Neutrales Pult, zehn Akzentfarben, Ausweichpaare für Statusfarben). Standard-Akzentfarbe Hellblau (Dunkel) und Dunkelblau (Hell) bestätigt.
  - PR #1 gemergt; Ruleset für `main` aktiv.
- 2026-12-07 – **CachyOS in der CI** (Wunsch des Projektinhabers): Testjob `Test (cachyos)` im Container `cachyos/cachyos-v3`, seine Spike-PDFs gehen in den Byte-Vergleich ein (1.5, 9.5). Erster Lauf grün: GCC 16.2.1, 101 Tests, Spike-PDFs bytegleich mit den drei anderen Systemen. Ubuntu bleibt Referenz und Bausystem.
- 2026-12-07 – **M2 `spork-geom`:** `Length` behält Zahl und Einheit wie eingegeben, Eingabe mit Dezimalkomma; Rechtecke, Abstände, Transformationen nach PDF, exakte Vierteldrehungen, Bezugspunkte, Kanten, `PageBoxes::effective` (ISO 32000, 14.11.2); Katalog mit 85 Standardformaten als Daten.
- 2026-12-07 – **M2 `spork-expr`:** Pratt-Parser für Einheitenrechnung (`210mm + 2*3mm`, `1/2in`, `=a4.w/2`), Vergleiche und Logik, Variablen und Funktionen; Platzhaltertexte mit Formatangaben und `{if}`; Bereichsausdrücke (B02, vorgezogen für die Eingangszuordnung). Property-Tests für den Parser-Roundtrip.

- 2026-12-07 – **M2 `spork-model`:** alle Entitäten aus 4.3–4.8 mit serde und JSON-Schema (`cargo xtask gen-schema` → `schema/job.schema.json`, `template.schema.json`, `asset.schema.json`; die CI prüft, dass sie aktuell sind). Strukturprüfung (eindeutige IDs, offene Verweise, Wertebereiche) mit festen Prüfmeldungs-Codes; Migrationsrahmen auf dem JSON mit v1 als Basis, neuere Dateien werden klar abgelehnt; reproduzierbare IDs (UUID v8 aus blake3) für Vorlagen und CLI. Goldene v1-Dateien decken jede Variante ab und bleiben dauerhaft ladbar.
- 2026-12-07 – **M2 `spork-library`:** Ebenen Eingebaut, Team (auch schreibgeschützt) und Benutzer; atomares Speichern, das fremde Änderungen nicht überschreibt; Snapshots der benutzten Presets im Auftrag, Änderungen in der Bibliothek werden gemeldet. Eingebaute Daten v1 (Sonnet): 13 Druckmaschinen, 24 Papiere, 10 Bogenformate, 11 Marken, 4 Markensätze, 3 Ausgabeprofile.
- 2026-12-07 – **M2 `spork-i18n`:** Fluent-Bundles DE/EN für alle Prüfmeldungen, Ausdrucksfehler, Verlaufseinträge und Session-Fehler; Tests prüfen gleiche Ids und Variablen in beiden Sprachen.
- 2026-12-07 – **M2 `spork-session`:** Befehle mit `SetProperty` über JSON-Pointer, Snapshot-Undo mit Speichergrenze, Transaktionen für Gesten, „Werte des letzten Schritts“, Revisionen und Änderungsmeldungen je Ausschnitt, Cache-Schlüssel je Layout (blake3), mehrere Dokumente, `ViewState`, Sperrdatei und Erkennung fremder Dateiänderungen, transportunabhängige Anfragen und Ereignisse (ADR-0015), UUID v7 für interaktive IDs. Property-Test für Undo/Redo/Transaktionen gegen ein Referenzmodell.

## Abweichungen vom Plan
- Fable war nicht eingeplant. Das Review lief auf ausdrücklichen Wunsch des Projektinhabers; die Modellregel in 10.5 ist entsprechend ergänzt.
- Oberfläche nativ in Rust statt Tauri + React (Entscheidung des Projektinhabers, ADR-0017), Toolkit egui (ADR-0013); M1 wuchs dadurch von L auf XL.
- Native Abhängigkeiten (qpdf, zlib, libjpeg, libzint) werden mit der `cc`-Crate statt über CMake gebaut; libjpeg (IJG) ersetzt libjpeg-turbo (ADR-0018).
- `SECURITY.md` aus M13 (Kap. 11) vorgezogen, weil das Repo schon öffentlich ist.
- macOS ab 13 statt ab 11 (1.5), weil die vorgebauten PDFium-Binaries macOS 13 verlangen (ADR-0005, Entscheidung des Projektinhabers).
- Toolkit-Spike in `spikes/` (je Kandidat ein Crate plus gemeinsamer Kern) statt je einer Crate `spork-app` pro Kandidat: So bleibt `app/` frei für die gewählte App, und beide Kandidaten nutzen dieselbe Logik und Messung.

## Offene Punkte
Projektinhaber:
- Nach dem ersten grünen Lauf `Test (cachyos)` als Pflicht-Check ins Ruleset aufnehmen. Indirekt gilt er schon, weil „Same bytes“ auf ihn wartet.

Später:
- Bedeutung von Ankern, Versätzen und Beschnittmarken festlegen (Engine, M4) und danach die Position der eingebauten Marken prüfen; Variablen der Infozeile gegen den Render-Kontext prüfen.
- Namen eingebauter Presets übersetzbar machen (heute Deutsch) – spätestens M13.
- Bildschirmleser, Tastatur, Tote Tasten und IME auf echten Rechnern mit `spike-egui` und dem Design-Prototyp (Prüfliste Schritte 9–18) – vor der Shell-Spec in M6b.
- Nr. 8: „GPL-3.0 oder später“ bestätigen (vor dem ersten öffentlichen Release).
- Nr. 9: echte, anonymisierte Testaufträge für Abnahmepunkt 2 (vor M5).
- Nr. 10: Zielumgebung für Hotfolder (vor M12).
- Apple-Developer-Account, SignPath-Antrag (vor M13); Beta-Tester (vor M15); Pictogramm-Lizenz (M13); juristische Kurzprüfung des AGPL-Workers (vor M15).

Die vollständige Liste steht in `docs/plan/12-risiken-glossar.md` Abschnitt 12.2.
