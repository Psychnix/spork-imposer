# Spork Imposer – Masterplan

> Einstieg und Steuerung. Jede Sitzung liest diese Datei, danach [`docs/STATUS.md`](../STATUS.md) und dann **nur** die Kapitel, die der aktuelle Meilenstein unter „Kontext-Einstieg“ nennt (siehe [10.6](10-meilensteine.md)).

## 0.1 Kontext
Wir bauen **Spork Imposer**, ein Open-Source-Programm zum Ausschießen (Imposition) für die Druckvorstufe, für Offset- und Digitaldruck gleichermaßen: Desktop-App, CLI und Hotfolder-Dienst aus einer Engine. Es führt vom gelieferten PDF zum fertigen Druckbogen: gebundene Produkte mit Falzschema-Katalog, 3D-Falzvorschau und Bundzuwachs, Falzflyer, Nutzen und Etiketten, Poster (Kacheln), Kalender und Blöcke mit Kopfbindung, Sammelformen mit automatischem Ganging sowie Schneiden & Stapeln. Die Auto-Planung schlägt Bogenbelegungen mit Kostenvergleich vor. Dazu kommen Marken, Nummerierung, Barcodes, variable Daten, Separationen und eine Live-Prüfung, außerdem die Anbindung an Druck und Weiterverarbeitung über JDF/XJDF, CIP3 und Schnittdaten. Verbindlich ist der Funktionskatalog in Kap. 02. Die Oberfläche arbeitet mit aufgabenorientierten Arbeitsbereichen, frei dockbaren Panels, Befehlspalette und direkter Manipulation und ist durchgehend nicht-modal; die Designprinzipien stehen in 7.1. Dieser Plan beschreibt das Projekt vollständig von Anfang bis Release 1.0 und skizziert 2.x.

## 0.2 Feste Entscheidungen
| Thema | Entscheidung | Quelle |
|---|---|---|
| Lizenz | **GPL-3.0-or-later** (MuPDF-Separations-Worker als getrennter AGPL-Prozess) | Benutzer |
| Plattformen | **Windows + macOS + Linux** ab 1.0: Windows 10 22H2 und 11, macOS ab 13 (ADR-0005), Linux-Untergrenze aus dem M1-Spike (1.5) | Benutzer |
| Produktumfang | **Desktop-App + CLI + Hotfolder-Dienst**, JDF/XJDF-Ausgabe inklusive | Benutzer |
| Priorität | **Offset und Digitaldruck gleichwertig** | Benutzer |
| Kern | Rust (Engine, PDF, Session, CLI, Dienst) | Plan (ADR-002) |
| Desktop-Oberfläche | Nativ in Rust, ohne Web-Engine; Toolkit egui mit `egui_dock`, gewählt im M1-Spike (ADR-013) | Benutzer (ADR-017) |
| PDF-Komposition | qpdf (Apache-2.0) über C++-Shim; Fallback lopdf | Plan (ADR-004) |
| Rendering | PDFium in Worker-Prozessen; MuPDF nur optional für Separationen | Plan (ADR-005/006) |
| i18n | Fluent, DE + EN zu 1.0 | Plan (ADR-008) |
| Modelle | Opus und Sonnet; Pläne/Specs immer Opus. Fable nur auf ausdrücklichen Wunsch für Reviews | Benutzer + Plan (10.5) |
| Prozessisolation | Fremde PDFs werden nur in Kindprozessen gelesen; Export läuft über die CLI | Review 1 (ADR-014) |
| Schnittstelle Kern ↔ UI | Session-RPC ohne festen Transport | Review 1 (ADR-015) |
| Auftragsmodell | Auftrag › Produkt › Teil; die Produkt-Ebene bleibt bei einem Produkt unsichtbar | Review 1 (4.3) |
| Sprache | Doku, Plan, Specs, PRs Englisch ab 2026-12-10, deutsche Dateien werden schrittweise übersetzt; Code, Bezeichner, Commits Englisch; Oberfläche Deutsch (Referenz) und Englisch als umschaltbares Sprachpaket | Benutzer (ADR-025) |

## 0.2a Nicht-Ziele
Spork Imposer ist kein RIP und kein Farbserver: Es wandelt keine Farben um und rastert nichts. Es ist kein PDF-Editor und kein Voll-Preflight; es repariert keine Kundendaten. Es ist keine Druckerei-Verwaltung und kein Webshop, bietet diesen aber Schnittstellen. Die Vorschau ist kein Proof.

## 0.3 Dokumentstruktur (nach M0 in `docs/plan/`)
| Datei | Inhalt | Gelesen in |
|---|---|---|
| [00-index.md](00-index.md) | dieses Kapitel | immer |
| [01-anforderungen.md](01-anforderungen.md) | Zielgruppen, Produktarten und Arbeitsablauf, Leistungsschwerpunkte, Bedienung, Rahmenbedingungen, Normen, Projektziel | bei Bedarf |
| [02-feature-katalog.md](02-feature-katalog.md) | verbindlicher Funktionskatalog mit Release- und Meilenstein-Zuordnung | M10, M14 |
| [03-architektur.md](03-architektur.md) | ADRs, Repo-Struktur, Prozessmodell, IPC, Frontend, Querschnitt | M1, M2, M6b–M8 |
| [04-domaenenmodell.md](04-domaenenmodell.md) | Entitäten, Layout-Modell, Marken, Bibliothek, ImposedJob, Undo, Dateiformate | M2, M4, M11 |
| [05-engine.md](05-engine.md) | Pipeline und alle Algorithmen | M4, M5 |
| [06-pdf-pipeline.md](06-pdf-pipeline.md) | Eingabe, Analyse, Rendering, Komposition, Ausgabe | M3, M14 |
| [07-ui-ux.md](07-ui-ux.md) | Designprinzipien, Fenster, Arbeitsbereiche, Panels, Schnellstart, Look & Feel, Design-Prototyp | M1, M6b–M11, M14 |
| [07b-ui-canvas-inspector-menues.md](07b-ui-canvas-inspector-menues.md) | Canvas, Inspector, vollständige Menüstruktur | M6b–M9 |
| [08-automation-schnittstellen.md](08-automation-schnittstellen.md) | Job-JSON-API, CLI, Hotfolder, JDF/XJDF, CIP3, Schnittdaten, Bericht | M6a, M6b, M12 |
| [09-qualitaet-ci-release.md](09-qualitaet-ci-release.md) | Tests, Invarianten, Fixtures, Budgets, CI, DoD, Releases | M1, M3, M13 |
| [10-meilensteine.md](10-meilensteine.md) | Meilensteine M0–M15 mit Aufgaben, Modell, Kontext-Einstieg, Abnahme; Modellregeln; Wiedereinstieg | immer (nur aktueller Meilenstein) |
| [11-open-source.md](11-open-source.md) | Lizenz, Beiträge, Übersetzung, Community | M13 |
| [12-risiken-glossar.md](12-risiken-glossar.md) | Risiken, offene Punkte, Glossar DE/EN | bei Bedarf |
| [13-review-protokoll.md](13-review-protokoll.md) | Was Reviews gefunden und geändert haben | bei Bedarf |
| [`docs/STATUS.md`](../STATUS.md) | laufender Stand, Abweichungen, offene Punkte | immer |
| `docs/specs/…` | von Opus geschriebene Umsetzungs-Specs für Sonnet (ab M6b) | je Meilenstein |

## 0.4 Plausibilitätscheck Größe (Auto-Compact-Sicherheit)
Stand 2026-12-06, gemessen:
- Gesamtplan: rund **194.000 Zeichen** in 15 Dateien, grob 60.000 Token. Als eine Datei wäre das zu groß, um nach jedem Auto-Compact neu eingelesen zu werden. Deshalb ist er aufgeteilt.
- Größte Dateien: `05-engine` und `04-domaenenmodell` (je rund 25 KB, rund 7.600 Token), `10-meilensteine` (rund 24 KB, rund 7.400 Token). Jede Datei bleibt unter der Grenze von etwa 8.000 Token. Das UI-Kapitel wurde dafür in `07` und `07b` geteilt.
- **Lese-Last je Sitzung:** Index (rund 3.000 Token) + STATUS (höchstens 3.000) + der aktuelle Meilenstein (rund 1.000) + 1–3 Kapitel oder Specs (höchstens rund 15.000). Das ergibt **höchstens rund 22.000 Token**. Den Gesamtplan liest keine Sitzung.
- Die Sitzungs-Plandatei ist nur ein kurzer Verweis; ein Auto-Compact lädt wenige hundert Token nach.
- Regel für die Zukunft: Wächst eine Datei über 26 KB, wird sie geteilt und der Index angepasst.

## 0.5 Modell-Strategie (Details: 10.5)
| Block | Modell | Meilensteine | Inhalt |
|---|---|---|---|
| A | **Opus** | M0–M6b | Plan ins Repo, Tech-Spike mit Design-Prototyp, Modell, PDF, komplette Engine, Exporte, CLI, Canvas-Kern, **Specs für Sonnet** |
| B | **Sonnet** | M7–M13 | App-Shell, Designsystem, Canvas, alle Panels, Persistenz, Hotfolder, Packaging, Doku |
| C | **Opus** | M14 | Separationen (MuPDF-Worker), Engine-Backlog, Härtung, Sicherheits- und UX-Audit, Fix-Liste |
| D | **Sonnet** | M15 | Fixes, Feinschliff, Release 1.0 |
- **Drei Modellwechsel bis 1.0.** Innerhalb eines Blocks wird nicht gewechselt. Mechanische Teilaufgaben in Opus-Blöcken gehen an Sonnet-Subagenten. Sonnet-Blöcke dürfen höchstens zweimal je Meilenstein einen Opus-Subagenten fragen.
- **Sparhebel:** Opus schreibt in M6b Specs auf Umsetzungsniveau und den Canvas-Kern, damit Sonnet den großen UI-Block ohne Designarbeit erledigen kann.
- **Haltepunkte:** An drei Abnahmepunkten (nach M1, M5 und M6b) sieht und entscheidet der Projektinhaber, bevor es weitergeht (10.7).

## 0.6 Roadmap
| M | Titel | Modell | Umfang | Abhängig von |
|---|---|---|---|---|
| M0 | Plan ins Repo & Projektrahmen | Opus | S | – |
| M1 | Tech-Spike mit Toolkit-Wahl, Umgebung, Design-Prototyp (Entscheidungstor, Abnahmepunkt 1) | Opus (+Sonnet-Subagenten) | XL | M0 |
| M2 | Kernmodell, Ausdrücke, Bibliothek, Session | Opus | L | M1 |
| M3 | PDF-Ebene (Analyse, Komposition, Marken-Builder, QR-Orakel) | Opus | L | M2 |
| M4 | Engine I: Kern-Ausschießen, Durchstich-Viewer | Opus (+Sonnet-Subagent) | XL | M2, M3 |
| M5 | Engine II: Optimierung & Spezialfälle (Abnahmepunkt 2) | Opus | L | M4 |
| M6a | Exporte & CLI; Vorab-Release 0.1 | Opus (+Sonnet-Subagent) | M | M5 |
| M6b | Session-RPC, Canvas-Kern, UI-/Hotfolder-Specs (Abnahmepunkt 3) | Opus | L | M6a |
| M7 | App-Shell & Designsystem | Sonnet | L | M6b |
| M8 | Canvas | Sonnet | L | M7 |
| M9 | Kern-Panels & Schnellstart | Sonnet | L | M8 |
| M10 | Fach-Panels; Vorab-Release 0.5 | Sonnet | L | M9 |
| M11 | Persistenz, Robustheit, Onboarding | Sonnet | M | M9 |
| M12 | Automatisierung (Hotfolder-Dienst) | Sonnet | M | M6b |
| M13 | Packaging, Doku, Übersetzung; Vorab-Release 0.9 | Sonnet | M | M10–M12 |
| M14 | Härtung, Separationen, Audit | Opus | L | M13 |
| M15 | Release 1.0 | Sonnet | M | M14 |
| 2.x | Freiform-Nesting, JDF-Eingang, REST, Skripting, PDF/VT … | Opus → Sonnet | – | 1.0 |

## 0.7 Verifikation des Gesamtvorhabens
Jeder Meilenstein hat Abnahmekriterien (Kap. 10). Übergreifend gelten:
- **Funktions-Checkliste:** Kap. 02, jede 1.0-Zeile in Engine, UI und CLI nachweisbar.
- **QR-Orakel und Invarianten:** Kap. 09; jede Seite landet richtig.
- **Performance-Budgets:** 9.4.
- **UX-Audit:** gegen 7.1 und 7.11, mit Screenshots.
- **Bitidentische Ausgabe:** GUI- und CLI-Export liefern dieselbe Datei.
- **Kernfluss in der echten App auf drei Betriebssystemen:** PDF ablegen, Vorschlag übernehmen, exportieren, Ergebnis mit `qpdf --check` und QR-Orakel geprüft.
