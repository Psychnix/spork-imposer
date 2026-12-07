# STATUS

> Höchstens rund 3.000 Token. Älteres wandert nach `docs/status-archive/`. Nach jedem erledigten Aufgabenpunkt aktualisieren.

## Aktuell
- **Meilenstein:** M2 Kernmodell, Ausdrücke, Bibliothek, Session (Block A, **Opus**), begonnen 2026-12-07.
- **Gerade:** `spork-model` (Entitäten 4.3–4.8, Schema, Migration).
- **Reihenfolge in M2:** spork-geom → spork-expr → spork-model (Schema, Migration) → spork-library (Daten v1 per Sonnet) → spork-session → spork-i18n.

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
- Bildschirmleser, Tastatur, Tote Tasten und IME auf echten Rechnern mit `spike-egui` und dem Design-Prototyp (Prüfliste Schritte 9–18) – vor der Shell-Spec in M6b.
- Nr. 8: „GPL-3.0 oder später“ bestätigen (vor dem ersten öffentlichen Release).
- Nr. 9: echte, anonymisierte Testaufträge für Abnahmepunkt 2 (vor M5).
- Nr. 10: Zielumgebung für Hotfolder (vor M12).
- Apple-Developer-Account, SignPath-Antrag (vor M13); Beta-Tester (vor M15); Pictogramm-Lizenz (M13); juristische Kurzprüfung des AGPL-Workers (vor M15).

Die vollständige Liste steht in `docs/plan/12-risiken-glossar.md` Abschnitt 12.2.
