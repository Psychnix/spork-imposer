# ADR-0004: qpdf als PDF-Kompositions-Engine

## Status
Akzeptiert (Entscheidungstor M1, 2026-12-06). Der Fallback lopdf wird nicht gebraucht.

## Datum
2026-12-05

## Kontext
Für die Imposition muss PDF strukturtreu umgeschrieben werden: Seiten als Form-XObjects, Fremdobjekte kopieren, defekte PDFs reparieren, große Dateien verarbeiten.

## Entscheidung
**qpdf (Apache-2.0, C++)** ist die PDF-Kompositions-Engine, angebunden über eine eigene schmale C++-Shim-Schicht (`cxx`).

## Konsequenzen
- Goldstandard für strukturtreues Umschreiben: Form-XObjects via `getFormXObjectForPage`, `copyForeignObject`, Reparatur defekter PDFs, >2 GB, Annotation-Flattening.
- qpdf wird vendored und statisch eingebunden, gebaut ohne CMake mit der `cc`-Crate (ADR-0018).
- Nachgemessen am 2026-12-05 (qpdf 12.4): `getFormXObjectForPage` setzt `/BBox` auf die TrimBox. Der Shim muss sie auf die MediaBox setzen, sonst fehlt der Anschnitt.
- Die fertige Rust-Crate `qpdf` bindet nur die C-Schnittstelle und kennt diese Funktion nicht. Der eigene Shim ist nötig; ihr `vendored`-Build dient als Vorlage.
- qpdf wird nur von der CLI gelinkt, nie von App oder Dienst (ADR-0014).
- Die Entscheidung wird im Tech-Spike M1 bestätigt oder verworfen.

## Ergebnis Tech-Spike M1 (2026-12-06)
- `spork-qpdf` (qpdf 12.4.2, eigener `cxx`-Shim) baut auf Linux, Windows (MSVC) und macOS (Apple Clang) ohne CMake (ADR-0018).
- Spike: zwei A5-Seiten mit 3 mm Anschnitt als Form-XObjects auf einem A3-Bogen. Der Shim setzt `/BBox` auf die MediaBox; in der Cloud-Umgebung ist `qpdf --check` sauber und der Anschnitt im PDFium-Render sichtbar.
- Die Spike-PDFs der drei Systeme sind Byte für Byte gleich (CI-Job „Same bytes on all systems“, ADR-0016).

## Alternativen/Fallback
**lopdf** (MIT) mit eigener Page→XObject-Konvertierung.

## Verweise
- [03-architektur.md](../plan/03-architektur.md)
- [06-pdf-pipeline.md](../plan/06-pdf-pipeline.md)
- [ADR-0018](0018-native-abhaengigkeiten-ohne-cmake.md)
