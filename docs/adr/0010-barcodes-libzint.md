# ADR-0010: libzint für Barcodes

## Status
Akzeptiert

## Datum
2026-12-05

## Kontext
Marken und variable Daten brauchen Barcodes in vielen Symbologien (lineare, gestapelte, 2D- und Postcodes), statisch und aus Datenfeldern. Die Ausgabe muss vektoriell sein.

## Entscheidung
**libzint** (BSD-3, C, vendored) erzeugt Barcodes mit Vektor-Ausgabe.

## Konsequenzen
- Der Umfang aus Kap. 02 (Bereich F: lineare, gestapelte, 2D- und Postcodes) steht ohne eigene Encoder zur Verfügung.
- Der Fallback ist nur zulässig, wenn er diesen Umfang erfüllt; sonst wird die Katalogzeile per ADR neu terminiert.
- Vektorausgabe wird zu PDF-Pfaden.
- libzint wird vendored und statisch eingebunden, gebaut ohne CMake mit der `cc`-Crate (ADR-0018).

## Alternativen/Fallback
`rxing` / `qrcodegen`.

## Verweise
- [03-architektur.md](../plan/03-architektur.md)
- [06-pdf-pipeline.md](../plan/06-pdf-pipeline.md)
- [ADR-0018](0018-native-abhaengigkeiten-ohne-cmake.md)
