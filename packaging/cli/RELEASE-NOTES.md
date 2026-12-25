<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
**0.5 Alpha: Desktop-App und Kommandozeile.** Zum Ausprobieren durch Tester, nicht für den Produktionseinsatz. Alle Funktionen, die für 1.0 vorgesehen sind, sind in der App erreichbar, bis auf die unten genannten Lücken; es gibt raue Kanten. Dateiformate, Befehle und Oberfläche können sich bis 1.0 noch ändern.

## Was drin ist
- Die Desktop-App `spork-app`: Quellen und Seiten, Bogenansicht, Schnellstart und Layout-Vorschläge, Bibliothek und Vorlagen, Marken, variable Daten, Falzschemata mit 3D-Vorschau, Bogenplan und Bundzuwachs, Sammelformen, Kacheln, Schnittplan, Statistik, Passerkorrektur und Ausgabe.
- Die Kommandozeile `spork`: Ausschießen aus Auftragsdateien (`*.spork`) oder eingebauten Vorlagen: Rückendraht, Klebebindung mit Lagen, Nutzen (Step & Repeat), Schneiden und Stapeln, Falzflyer, Sammelformen, Kacheln, variable Daten.
- Prüfen von PDFs und Aufträgen mit Meldungen auf Deutsch oder Englisch.
- Layout-Vorschläge für Presse, Bogen und Falzschema.
- Vorschaubilder einzelner Bogen als PNG.
- Exporte: JDF 1.7, XJDF 2.1/2.2 (auch als ZIP-Paket mit den PDFs), CIP3 PPF, Schnittdaten (CSV, DXF, SVG, Schnittplan als PDF), Leseexemplar, Ausschießmuster, Falzdummy, Auftragsbericht (PDF und HTML).
- Reproduzierbare Ausgabe mit `--now` oder `SOURCE_DATE_EPOCH`.

## Bekannte Lücken
- Paket erstellen (`.sporkpack`), automatisches Speichern und Wiederherstellen kommen in einer späteren Version.
- Ein Datenfeld per Befehl in eine Marke einfügen geht noch nicht.
- Teile ohne fertige Berechnung sind ausgegraut („Nicht verfügbar in dieser Version.“), zeigen einen Strich oder fehlen: Falzschritte einzeln, Datensatzprüfung, Sprung vom Datensatz zum Nutzen, Kosten eines eigenen Layouts, Bundzuwachs je Tiefe, alle Exportarten in einem Lauf, freier Drehwinkel, Kachelbezeichnungen.
- Hotfolder und der Hintergrunddienst dazu kommen in einer späteren Version.
- Separationen kommen in einer späteren Version.
- Das Aussehen der Oberfläche ist noch nicht endgültig; bei 200 % wird in einigen Panels Text abgeschnitten.

## Installieren
Archiv für das eigene System herunterladen, entpacken und `LIESMICH.txt` lesen. Die Programme sind noch nicht signiert; die Datei beschreibt, wie Windows und macOS sie trotzdem starten und wie die App (`spork-app`) gestartet wird. `SHA256SUMS` enthält die Prüfsummen der Archive.

| System | Archiv |
|---|---|
| Windows 10/11, x86-64 | `spork-<version>-windows-x64.zip` |
| macOS 13 oder neuer, Apple Silicon | `spork-<version>-macos-arm64.tar.gz` |
| macOS 13 oder neuer, Intel | `spork-<version>-macos-x64.tar.gz` |
| Linux x86-64, glibc 2.35 oder neuer | `spork-<version>-linux-x64.tar.gz` |

## Rückmeldung
Fehler und Wünsche bitte als Issue melden, mit Ausgabe von `spork --version`, dem Befehl oder den Schritten in der App und wenn möglich den Eingabedateien.
