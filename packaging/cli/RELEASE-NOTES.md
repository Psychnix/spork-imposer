<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
**Technical Preview der Kommandozeile.** Zum Ausprobieren durch Tester, nicht für den Produktionseinsatz. Dateiformate und Befehle können sich bis 1.0 noch ändern; die Desktop-App folgt mit späteren Vorabversionen.

## Was drin ist
- Ausschießen aus Auftragsdateien (`*.spork`) oder eingebauten Vorlagen: Rückendraht, Klebebindung mit Lagen, Nutzen (Step & Repeat), Schneiden und Stapeln, Falzflyer, Sammelformen, Kacheln, variable Daten.
- Prüfen von PDFs und Aufträgen mit Meldungen auf Deutsch oder Englisch.
- Layout-Vorschläge für Presse, Bogen und Falzschema.
- Vorschaubilder einzelner Bogen als PNG.
- Exporte: JDF 1.7, XJDF 2.1/2.2 (auch als ZIP-Paket mit den PDFs), CIP3 PPF, Schnittdaten (CSV, DXF, SVG, Schnittplan als PDF), Leseexemplar, Ausschießmuster, Falzdummy, Auftragsbericht (PDF und HTML).
- Reproduzierbare Ausgabe mit `--now` oder `SOURCE_DATE_EPOCH`.

## Installieren
Archiv für das eigene System herunterladen, entpacken und `LIESMICH.txt` lesen. Die Programme sind noch nicht signiert; die Datei beschreibt, wie Windows und macOS sie trotzdem starten. `SHA256SUMS` enthält die Prüfsummen der Archive.

| System | Archiv |
|---|---|
| Windows 10/11, x86-64 | `spork-<version>-windows-x64.zip` |
| macOS 13 oder neuer, Apple Silicon | `spork-<version>-macos-arm64.tar.gz` |
| macOS 13 oder neuer, Intel | `spork-<version>-macos-x64.tar.gz` |
| Linux x86-64, glibc 2.35 oder neuer | `spork-<version>-linux-x64.tar.gz` |

## Rückmeldung
Fehler und Wünsche bitte als Issue melden, mit Befehl, Ausgabe von `spork --version` und wenn möglich den Eingabedateien.
