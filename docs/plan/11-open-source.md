# 11 – Open-Source-Betrieb & Governance

> Modell: **Sonnet** (M0-Dateien durch Opus, Rest M13).

- **Lizenz:** GPL-3.0-or-later für alle eigenen Crates/Pakete; SPDX-Header in jeder Quelldatei (`// SPDX-License-Identifier: GPL-3.0-or-later`). Ausnahme: `spork-sep-worker` = AGPL-3.0-or-later (wegen MuPDF), eigener Ordner mit LICENSE + NOTICE. Bibliotheks-Presets und Vorlagen im Repo: CC0-1.0 (frei austauschbar). Pictogramme: GPL-3.0 (oder CC-BY-SA-4.0, Entscheidung in M13).
- **Beiträge:** DCO (`Signed-off-by`) statt CLA; `CONTRIBUTING.md` (Setup, Architekturüberblick, Konventionen, Test-Pflichten, i18n-Workflow), `CODE_OF_CONDUCT.md` (Contributor Covenant 2.1), `SECURITY.md` (privates Melden über GitHub Security Advisories), Issue-Vorlagen (Bug mit Diagnosepaket-Hinweis, Feature, Druckerei-Workflow), PR-Vorlage, Labels (`area/*`, `good first issue`, `needs-spec`).
- **Kommunikation:** GitHub Discussions, öffentliche Roadmap (GitHub Projects, aus Kap. 10 generiert), Changelog.
- **Übersetzung:** Hosted Weblate (kostenlos für Libre-Projekte) mit Fluent-Dateien; DE+EN Pflicht vor jedem Release, weitere Sprachen community-getrieben. Ausgeliefert wird eine Sprache, sobald Oberfläche und Meldungen zu 90 % übersetzt und geprüft sind.
- **Doku:** Benutzerhandbuch (DE/EN), Entwicklerdoku (Architektur aus Kap. 03/04), Format-Spezifikationen (Job-JSON, Sidecar, Hotfolder-TOML) öffentlich.
- **Community-Bibliothek:** separates Repo `spork-library` (Presets, Pressen, Papiere, Markensätze, Vorlagen, Falzschemata) – Import per URL/ZIP in der App (2.x: In-App-Browser).
- **Marke/Name:** Namensprüfung „Spork Imposer“ (Kollisionen/Marken) in M13; Logo/Icon-Design.
- **Drittsoftware-Hinweise:** automatisch generiert (`cargo-about`, npm-Lizenzliste) + manuelle Ergänzungen (PDFium, qpdf, libzint, Schriften, MuPDF im Worker).
- **Sichtbarkeit des Repos:** öffentlich (12.2 Nr. 6). Gründe: kostenlose CI auf allen drei Systemen, SignPath setzt ein veröffentlichtes Projekt voraus, frühe Rückmeldungen.
- **Verteilung:** eigene Downloads, winget, Homebrew-Cask, Flathub; kein Mac App Store (9.7).
- **Lizenz der Doku:** CC BY-SA 4.0 für Handbuch und Website; Code-Beispiele darin GPL-3.0-or-later.
- **Datenschutz-Hinweis:** kurze, ehrliche Erklärung im Handbuch: keine Telemetrie, was im Cache und in Protokollen liegt, wie man es löscht.
