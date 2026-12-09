# Fixtures

Dieses Verzeichnis enthält Testdaten für Spork Imposer. Die PDF-Fixtures werden **nicht eingecheckt**, sondern von `cargo xtask gen-fixtures` erzeugt (Ausgabe standardmäßig in `fixtures/generated/`, per `.gitignore` ausgeschlossen).

## Aufruf

```
cargo xtask gen-fixtures [--out <Verzeichnis>] [--only <Name>]
```

Der Generator schreibt je Fixture eine PDF-Datei plus `manifest.json`, prüft jede Datei anschließend mit qpdf (`check_file`) und bricht bei Beanstandungen ab. Die Ausgabe ist deterministisch (keine Datumswerte, feste Dokument-ID aus dem Fixture-Namen, Zahlen mit höchstens vier Nachkommastellen): gleiche Bytes bei jedem Lauf und auf jedem Betriebssystem.

## Fixtures

`a4-plain`, `a5-bleed3`, `a6-bleed3-cropbox`, `a7-bleed2`, `a3-bleed5`, `us-letter-bleed`, `business-card`, `rotate-0-90-180-270`, `userunit-2`, `mixed-formats` und `book-1024` (1024 Seiten für Leistungstests). Formate, Anschnitte und Seitenzahlen stehen in `xtask/src/gen_fixtures.rs`; `manifest.json` listet je Seite MediaBox, CropBox, BleedBox, TrimBox, `/Rotate`, `/UserUnit`, die QR-Nutzlast (`qr`) die Lage des QR-Codes samt Ruhezone (`qr_rect`, unrotierter Seitenraum in PDF-Einheiten; Zeile 0 des Codes liegt oben) und seine Kantenlänge in Modulen ohne Ruhezone (`qr_modules`).

## Seiteninhalt

Jede Seite hat einen eigenen Inhaltsstrom:

1. Mit Anschnitt: BleedBox magenta (`0 1 0 0 k`) gefüllt, TrimBox weiß darüber. Der Magenta-Rahmen muss nach dem Ausschießen sichtbar bleiben. Ohne Anschnitt: 0,5 pt schwarze Linie um die TrimBox (bzw. MediaBox).
2. Große Seitenzahl (Helvetica-Bold, nicht eingebettet, 35 % der Höhe des Endformats, höchstens 90 % seiner Breite), zentriert. Sie bleibt im Endformat: An den Kanten liegt innen weißes Papier, außen der Anschnitt.
3. Kopfpfeil: schwarzes Dreieck nach oben, 12 × 10 mm, Spitze 6 mm unter der Oberkante des Endformats, horizontal zentriert.
4. QR-Code (Fehlerkorrektur M, Ruhezone 4 Module, 22 mm breit bzw. höchstens 40 % der kleineren Seite des Endformats), 5 mm von der linken unteren Ecke des Endformats.
5. Beschriftung (Helvetica, 6 pt) rechts neben dem QR-Code: `<Name> - p <n>/<Anzahl> - <Format>`.

Alle Inhalte liegen im unrotierten Seitenkoordinatensystem. Bei `userunit-2` sind Boxen und Inhalte halbiert, sodass die physische Größe A5 bleibt.

## QR-Nutzlast

```
SPORK1;doc=<Fixture-Name>;p=<Seite, ab 1>;n=<Seitenzahl>
```

Beispiel: `SPORK1;doc=a7-bleed2;p=3;n=4`.

## Herkunft

Alle PDF-Fixtures sind synthetisch und vom Generator selbst erzeugt. Es wird kein Fremdmaterial (Schriften, Bilder, Beispieldateien) verwendet. Einzige Ausnahme ist die Falzschema-Tabelle (siehe unten).

## Falzschema-Katalog (`folds/jdf-catalog.json`)

Orakel für die Falzsimulation (Plan 5.3 Punkt 6): Seitenzahlen und Kopfrichtungen der Schemata F2-1 bis F64-2 aus den Paginierungszeichnungen im Anhang „Pagination Catalog“ der CIP4 JDF Specification (github.com/cip4/JDF-Specification, Commit `721b157a`, `FrameMaker/Graphics/common/appendix/Pagination_F*.ai`). Übernommen sind nur die Zahlen und die Ausrichtung der Seitenzahlen je Zelle (Tatsachen), keine Zeichnungen, Texte oder Code. Die Tabelle wird nur von Tests gelesen und nicht ins Programm eingebettet; sie liegt bewusst nicht unter `resources/library`, weil die eingebaute Bibliothek dort jede JSON-Datei als Vorlage lädt. Die Konsistenzprüfung steht in `crates/spork-library/tests/jdf_catalog.rs`. Das Quell-Repository enthält keine Lizenzdatei.
