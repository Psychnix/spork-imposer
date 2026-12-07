# CLAUDE.md – Spork Imposer

Open-Source-Programm zum Ausschießen (Imposition) für die Druckvorstufe: Desktop-App, CLI und Hotfolder-Dienst.
Lizenz GPL-3.0-or-later. Plattformen Windows, macOS und Linux. Der verbindliche Funktionsumfang steht in `docs/plan/02-feature-katalog.md`.

## Wiedereinstieg (jede Sitzung, auch nach Auto-Compact)
1. `docs/plan/00-index.md` lesen (Entscheidungen, Roadmap, Modellblöcke).
2. `docs/STATUS.md` lesen (aktueller Meilenstein, Abweichungen, offene Punkte).
3. In `docs/plan/10-meilensteine.md` **nur den aktuellen Meilenstein** lesen. Danach **nur** die Dateien, die dort unter „Kontext-Einstieg“ stehen.
4. **Nie den ganzen Plan lesen.** Für breite Codesuchen Explore-Subagenten verwenden, die nur das Ergebnis zurückgeben.

## Modellregeln (Details: `docs/plan/10-meilensteine.md` Abschnitt 10.5)
- Block A M0–M6b auf **Opus**. Block B M7–M13 auf **Sonnet**. Block C M14 auf **Opus**. Block D M15 auf **Sonnet**. Fable läuft nur auf ausdrücklichen Wunsch des Projektinhabers, und dann für Reviews.
- **Haltepunkte:** An den Abnahmepunkten nach M1, M5 und M6b anhalten und auf den Projektinhaber warten (`docs/plan/10-meilensteine.md` Abschnitt 10.7).
- Opus-Blöcke: Mechanisches geht an Sonnet-Subagenten (Agent-Tool, `model: "sonnet"`) mit präzisem Auftrag. Danach prüft Opus Diff und Tests.
- Sonnet-Blöcke: **keine Semantikänderungen** in `spork-engine`, `spork-pdf`, `spork-model`, `spork-exports`. Erlaubt sind nur DTO-Ergänzungen mit Tests. Bedarf kommt nach `docs/specs/engine-backlog.md`. Höchstens zwei Opus-Eskalationen (Subagent, `model: "opus"`) je Meilenstein, nur bei Blockern.
- Pläne und Specs schreibt immer Opus.

## Konventionen
- Doku, Plan, ADRs, UI-Texte in **Deutsch** (UI zusätzlich Englisch über Fluent). Code, Bezeichner, Kommentare und Commit-Messages in **Englisch**.
- Jede Quelldatei beginnt mit `SPDX-License-Identifier: GPL-3.0-or-later`. Einzige Ausnahme ist `crates/spork-sep-worker` mit AGPL-3.0-or-later.
- Commits nach Conventional Commits (`feat:`, `fix:`, `docs:`, `test:`, `refactor:`, `chore:`, `ci:`).
- Ein PR je Meilenstein oder Teil-Meilenstein. Nach jedem erledigten Aufgabenpunkt `docs/STATUS.md` aktualisieren.
- Architekturentscheidungen stehen in `docs/adr/`. Abweichungen vom Plan brauchen einen ADR und einen Eintrag in STATUS unter „Abweichungen“.
- Neue Fachbegriffe zuerst ins Glossar (`docs/plan/12-risiken-glossar.md` Abschnitt 12.3, DE/EN, Kurzerklärung); UI-Begriffe folgen dem Glossar.
- Ein Wunsch wird vor der Aufnahme in Katalog, Spec oder Backlog als Anforderung formuliert: Arbeitsschritt, Eingabe, erwartetes Ergebnis, Abnahmetest.
- Definition of Done: `docs/plan/09-qualitaet-ci-release.md` Abschnitt 9.6.

## Niemals
- AGPL-Code (MuPDF, Ghostscript …) ins Hauptprogramm linken. MuPDF ist nur im getrennten `spork-sep-worker` erlaubt.
- Code aus Projekten mit inkompatibler Lizenz übernehmen (nicht-kommerzielle oder quellverfügbare Lizenzen, SSPL, proprietär, CIP4-Lizenz wie bei CIP4 JDFLibJ).
- Fremdmaterial (Schriften, Icons, Bilder, Beispieldateien) ohne Quelle und kompatible Lizenz aufnehmen (`fixtures/CORPUS.md`, Drittsoftware-Hinweise).
- Quell-PDF-Inhalte rastern, farblich konvertieren oder verändern. Seiten werden als Form-XObjects platziert.
- Telemetrie oder unaufgeforderte Netzwerkzugriffe einbauen. Erlaubt sind nur der opt-in Update-Check und vom Benutzer eingerichtete Ziele.
- Umgebungsvariablen, Zugangsdaten oder Umgebungs-Dumps in Dateien, Logs, Testdaten oder Diagnosepakete schreiben.
- qpdf, PDFium oder MuPDF in die Crates der App oder des Dienstes linken. Fremde PDFs werden nur in Kindprozessen gelesen (ADR-0014).
- Zufall, Systemzeit oder ungeordnete Maps in Modell und Engine verwenden (ADR-0016).
- Den ganzen Plan in den Kontext laden.

## Befehle
- Bauen: `cargo build --workspace` · PDFium für Render-Tests: `cargo xtask fetch-pdfium` · Tests: `cargo nextest run --workspace`
- Lints: `cargo clippy --workspace --all-targets -- -D warnings` · Format: `cargo fmt --all --check`
- Regeln: `cargo xtask check-deps` (ADR-0014) · `cargo xtask check-headers` (SPDX-Kopf)
- Umgebung und Testaufteilung: `docs/dev/umgebung.md`

## Struktur (Ziel, siehe `docs/plan/03-architektur.md` Abschnitt 3.2)
`crates/` (Rust-Kern) · `app/` (Desktop-App in Rust, ADR-0017) · `resources/` (Bibliothek, Schriften, i18n) · `schema/` · `fixtures/` · `xtask/` · `docs/` (plan, adr, specs, user, dev).
