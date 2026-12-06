# Toolkit-Spike (M1)

Wegwerf-Prototypen für die Wahl des GUI-Toolkits (ADR-0017, Ergebnis in ADR-013). Nach der Entscheidung wandert, was taugt, nach `app/`; der Rest wird gelöscht.

| Verzeichnis | Inhalt |
|---|---|
| `spike-core/` | Was beide Kandidaten teilen: Einheiten-Ausdrücke für das Zahlenfeld, Befehlsliste mit Suche, gemeinsamer Sitzungszustand für mehrere Fenster, Thumbnails über den Render-Worker, Messung von Bildrate und Zeit bis zum ersten Bild. Ohne Toolkit-Abhängigkeit. |
| `toolkit-egui/` | Prototyp mit egui, eframe und `egui_dock`. |
| `toolkit-slint/` | Prototyp mit Slint. |

## Starten
```bash
cargo xtask fetch-pdfium
cargo xtask gen-fixtures --only book-1024
cargo build --release -p spork-render-worker -p toolkit-egui -p toolkit-slint
target/release/spike-egui
target/release/spike-slint
```
Die Programme suchen `spork-render-worker`, PDFium und `book-1024.pdf` zuerst neben sich selbst, im Quellbaum danach unter `target/`, `vendor/pdfium/` und `fixtures/generated/`. Mit `--bench` laufen sie eine feste Pan- und Zoom-Fahrt ab, geben die Messwerte aus und beenden sich.
