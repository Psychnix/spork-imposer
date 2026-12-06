# STATUS

> Höchstens rund 3.000 Token. Älteres wandert nach `docs/status-archive/`. Nach jedem erledigten Aufgabenpunkt aktualisieren.

## Aktuell
- **Meilenstein:** M1 Tech-Spike, Umgebung und Design-Prototyp (Block A, **Opus**) – gestartet 2026-12-06.
- **Gerade:** `spork-qpdf` (Quellen im Repo, Bau mit `cc`, cxx-Shim, Anschnitt-Spike). Plan-PR #3 wartet auf Merge; M1-Commits liegen bis dahin nur lokal bzw. folgen in einem eigenen PR.
- **Halt:** am Abnahmepunkt 1 (Ende M1) auf den Projektinhaber warten.

## Erledigt
- 2026-12-05 – Fachliche Anforderungen und Tech-Stack erarbeitet, Masterplan erstellt und freigegeben.
- 2026-12-05 – M0: Plan in `docs/plan/` aufgeteilt; `CLAUDE.md`, dieser STATUS, ADR 0001–0012, LICENSE (GPL-3.0), README, `.gitignore`, `.editorconfig`.
- 2026-12-05 – **Review 1 (Fable):** Gesamtplan auf Fehler und Lücken geprüft, neun riskante Annahmen an Quellen nachgeprüft, alles eingearbeitet. Protokoll: `docs/plan/13-review-protokoll.md`. Neu: ADR 0014–0016, Kapitel `07b`, Abschnitte 5.21–5.23, 7.12, 10.7; M1 erweitert, M6 in M6a und M6b geteilt.
- 2026-12-06 – **Oberflächentechnik geändert:** Die Desktop-App wird vollständig in Rust mit nativem GUI-Toolkit gebaut, ohne Web-Engine (ADR-0017, löst ADR-0003, -0007 und -0009 ab). Plan in 00, 03, 04, 07, 08, 09, 10, 11, 12 und in den ADRs angepasst.
- 2026-12-06 – CI-Regel vereinfacht: Das Repo ist öffentlich, die CI läuft bei jedem PR auf Linux, Windows und macOS (9.5); R18 erledigt.
- 2026-12-06 – **Offener Punkt 7 geklärt:** Windows 10 testet der Projektinhaber, macOS ein Mac-Tester, Linux die Cloud-Umgebung und die CI. **Unterstützte Systeme** in 1.5 und 0.2: Windows 10 22H2 und 11, macOS ab 11, Linux-Untergrenze aus dem Toolkit-Spike.
- 2026-12-06 – **Cloud-Umgebung** „Spork Imposer“ eingerichtet: eingeschränktes Netz (Paketmanager-Standardliste + `www.ijg.org`), keine Variablen, Setup-Skript für Toolkit-Pakete, xvfb, qpdf-CLI, Rust, nextest, cargo-deny und die persönliche Regel. Beschreibung und Testaufteilung: `docs/dev/umgebung.md`.
- 2026-12-06 – **Workspace-Gerüst** (Sonnet-Subagent, geprüft): alle Crates aus 3.2 als Skelette, `rust-toolchain.toml` (1.100.1), Lints, `clippy.toml` je deterministischem Crate (ADR-0016), `xtask` mit `check-deps` (ADR-0014) und `check-headers`.
- 2026-12-06 – **Bau ohne CMake geprüft:** Der `vendored`-Build von `qpdf-sys` 0.3.8 (qpdf 12.4.2, zlib, IJG libjpeg 9f) baut hier nur mit der `cc`-Crate in 53 s. Übernommen als ADR-0018 (vorläufig, Bestätigung im M1-Tor); M1, 3.1, 3.2, 3.6, 9.5, R1 angepasst.

## Abweichungen vom Plan
- Fable war nicht eingeplant. Das Review lief auf ausdrücklichen Wunsch des Projektinhabers; die Modellregel in 10.5 ist entsprechend ergänzt.
- Oberfläche nativ in Rust statt Tauri + React (Entscheidung des Projektinhabers, ADR-0017). Das Toolkit (egui oder Slint) wählt der Toolkit-Spike in M1 (ADR-013); M1 wächst dadurch von L auf XL.
- Native Abhängigkeiten (qpdf, zlib, libjpeg, libzint) werden mit der `cc`-Crate statt über CMake gebaut; libjpeg (IJG) ersetzt libjpeg-turbo (ADR-0018).

## Offene Punkte
Später:
- Nr. 8: „GPL-3.0 oder später“ bestätigen (vor dem ersten öffentlichen Release).
- Nr. 9: echte, anonymisierte Testaufträge für Abnahmepunkt 2 (vor M5).
- Nr. 10: Zielumgebung für Hotfolder (vor M12).
- Apple-Developer-Account, SignPath-Antrag (vor M13); Beta-Tester (vor M15); Pictogramm-Lizenz (M13); juristische Kurzprüfung des AGPL-Workers (vor M15); Wahl des GUI-Toolkits, ADR-013 (Abnahmepunkt 1).

Die vollständige Liste steht in `docs/plan/12-risiken-glossar.md` Abschnitt 12.2.
