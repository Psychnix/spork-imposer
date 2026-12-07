# Toolkit-Spike (M1)

Wegwerf-Prototypen für die Wahl des GUI-Toolkits (ADR-0017). Gewählt ist egui (ADR-0013); der Slint-Kandidat ist entfernt und steht in der Git-Historie. In M7 wandert, was taugt, nach `app/`; der Rest wird gelöscht.

| Verzeichnis | Inhalt |
|---|---|
| `spike-core/` | Was beide Kandidaten geteilt haben: Einheiten-Ausdrücke für das Zahlenfeld, Befehlsliste mit Suche, gemeinsamer Sitzungszustand für mehrere Fenster, Thumbnails über den Render-Worker, Messung von Bildrate und Zeit bis zum ersten Bild. Ohne Toolkit-Abhängigkeit. |
| `toolkit-egui/` | Prototyp mit egui, eframe und `egui_dock`. |

## Starten
```bash
cargo xtask fetch-pdfium
cargo xtask gen-fixtures --only book-1024
cargo build --release -p spork-render-worker -p toolkit-egui
target/release/spike-egui
```
Das Programm sucht `spork-render-worker`, PDFium und `book-1024.pdf` zuerst neben sich selbst, im Quellbaum danach unter `target/`, `vendor/pdfium/` und `fixtures/generated/`. Mit `--bench` fährt es eine feste Pan- und Zoom-Strecke ab, gibt die Messwerte aus und beendet sich. Konnte es die Vorschaubilder nicht laden oder begann die Messung vor dem letzten Bild, endet es mit Exit-Code 1, damit die CI scheitert.
