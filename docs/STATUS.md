# STATUS

> Höchstens rund 3.000 Token. Älteres wandert nach `docs/status-archive/`. Nach jedem erledigten Aufgabenpunkt aktualisieren.

## Aktuell
- **Meilenstein:** M0 abgeschlossen, Plan einmal überarbeitet (Review 1). **Nächster:** M1 Tech-Spike, Umgebung und Design-Prototyp (Block A, **Opus**).
- **Wartet auf:** das Okay des Projektinhabers und seine Antwort auf den offenen Punkt 7 unten. M1 startet erst danach.

## Erledigt
- 2026-12-05 – Fachliche Anforderungen und Tech-Stack erarbeitet, Masterplan erstellt und freigegeben.
- 2026-12-05 – M0: Plan in `docs/plan/` aufgeteilt; `CLAUDE.md`, dieser STATUS, ADR 0001–0012, LICENSE (GPL-3.0), README, `.gitignore`, `.editorconfig`.
- 2026-12-05 – **Review 1 (Fable):** Gesamtplan auf Fehler und Lücken geprüft, neun riskante Annahmen an Quellen nachgeprüft, alles eingearbeitet. Protokoll: `docs/plan/13-review-protokoll.md`. Neu: ADR 0014–0016, Kapitel `07b`, Abschnitte 5.21–5.23, 7.12, 10.7; M1 erweitert, M6 in M6a und M6b geteilt.
- 2026-12-06 – **Oberflächentechnik geändert:** Die Desktop-App wird vollständig in Rust mit nativem GUI-Toolkit gebaut, ohne Web-Engine (ADR-0017, löst ADR-0003, -0007 und -0009 ab). Plan in 00, 03, 04, 07, 08, 09, 10, 11, 12 und in den ADRs angepasst.
- 2026-12-06 – CI-Regel vereinfacht: Das Repo ist öffentlich, die CI läuft bei jedem PR auf Linux, Windows und macOS (9.5); R18 erledigt.

## Abweichungen vom Plan
- Fable war nicht eingeplant. Das Review lief auf ausdrücklichen Wunsch des Projektinhabers; die Modellregel in 10.5 ist entsprechend ergänzt.
- Oberfläche nativ in Rust statt Tauri + React (Entscheidung des Projektinhabers, ADR-0017). Das Toolkit (egui oder Slint) wählt der Toolkit-Spike in M1 (ADR-013); M1 wächst dadurch von L auf XL.

## Offene Punkte
Vor M1 zu klären:
- **Nr. 7:** Welche Betriebssysteme hat der Projektinhaber für manuelle Tests (Windows, macOS, Linux)?

Später:
- Nr. 8: „GPL-3.0 oder später“ bestätigen (vor dem ersten öffentlichen Release).
- Nr. 9: echte, anonymisierte Testaufträge für Abnahmepunkt 2 (vor M5).
- Nr. 10: Zielumgebung für Hotfolder (vor M12).
- Apple-Developer-Account, SignPath-Antrag (vor M13); Beta-Tester (vor M15); Pictogramm-Lizenz (M13); juristische Kurzprüfung des AGPL-Workers (vor M15); Wahl des GUI-Toolkits, ADR-013 (Abnahmepunkt 1).

Die vollständige Liste steht in `docs/plan/12-risiken-glossar.md` Abschnitt 12.2.
