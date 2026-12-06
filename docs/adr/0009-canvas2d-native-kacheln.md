# ADR-0009: Canvas2D und native Kacheln für die Bogenansicht

## Status
Abgelöst durch [ADR-0017](0017-native-rust-oberflaeche.md) am 2026-12-06 (native Rust-Oberfläche ohne Web-Engine).

## Datum
2026-12-05

## Kontext
Die Bogenansicht muss schnell sein, WebGL ist in WebKitGTK laut Tauri-Dokumentation problematisch.

## Entscheidung
Die Bogenansicht nutzt **Canvas2D** (kein WebGL). Kacheln und Thumbnails werden **nativ** von PDFium gerendert und per Custom-Protocol (`spork://`) als Rohdaten geliefert.

## Konsequenzen
- Umgeht WebKitGTK-WebGL-Probleme.
- Bleibt schnell, da nur Bitmaps und Vektor-Overlays komponiert werden.
- Die Entscheidung wird im Tech-Spike M1 bestätigt oder verworfen.

## Alternativen/Fallback
OffscreenCanvas im Worker.

## Verweise
- [03-architektur.md](../plan/03-architektur.md)
- [07-ui-ux.md](../plan/07-ui-ux.md)
