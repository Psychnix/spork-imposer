# Spork Imposer

**Freies Ausschießprogramm für die Druckvorstufe – Desktop-App, Kommandozeile und Hotfolder-Dienst für Windows, macOS und Linux.**

> Status: **in Planung.** Es gibt noch keinen lauffähigen Code. Der vollständige Projektplan liegt in [`docs/plan/`](docs/plan/00-index.md).

Spork Imposer deckt das Ausschießen vom schnellen Nutzenbogen im Digitaldruck bis zur gefalzten Offset-Form ab. Dazu gehören:
- Broschüren und Bücher mit Falzbögen und Bundzuwachs, Falzflyer, Nutzen, Etiketten, Sammelformen, Schneiden & Stapeln, Poster und Kalender;
- Auto-Planung mit Kostenvergleich und 3D-Falzvorschau;
- Marken, Nummerierung, Barcodes und variable Daten;
- Anbindung an Druck und Weiterverarbeitung über JDF/XJDF, CIP3 und Schnittdaten.

Die Oberfläche setzt auf aufgabenorientierte Arbeitsbereiche, frei andockbare Panels, eine Befehlspalette und direkte Manipulation; sie ist durchgehend nicht-modal. Das ganze Programm ist in Rust geschrieben, auch die Oberfläche: nativ und ohne eingebettete Web-Engine.

## English
**Spork Imposer** is a free and open-source prepress imposition application. It comes as a desktop app, a CLI and a hotfolder service for Windows, macOS and Linux, written entirely in Rust with a native user interface. The project is in the planning stage; see [`docs/plan/`](docs/plan/00-index.md) (German).

## Lizenz / License
GPL-3.0-or-later – siehe [LICENSE](LICENSE). Eine optionale Separations-Komponente wird als getrennter Prozess unter AGPL-3.0-or-later ausgeliefert, siehe [ADR-0006](docs/adr/).
