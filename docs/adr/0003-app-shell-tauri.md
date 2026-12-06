# ADR-0003: Tauri v2 + React 19 + TypeScript (strict) + Vite als App-Shell

## Status
Abgelöst durch [ADR-0017](0017-native-rust-oberflaeche.md) am 2026-12-06 (native Rust-Oberfläche ohne Web-Engine).

## Datum
2026-12-05

## Kontext
Die Desktop-App braucht eine Web-UI-Technik mit großem Komponenten-Ökosystem (Docking, zugängliche Bedienelemente, Komponententests), kleine Binaries und eine direkte Anbindung an das Rust-Backend. Die UI soll shell-agnostisch bleiben.

## Entscheidung
Als App-Shell dienen **Tauri v2 + React 19 + TypeScript (strict) + Vite**. Die UI greift über eine Bridge-Abstraktion auf das Backend zu (kein direkter `invoke`-Aufruf in Komponenten).

## Konsequenzen
- Web-UI-Technik mit großem Komponenten-Ökosystem, kleine Binaries, Rust-Backend direkt erreichbar.
- Der UI-Code bleibt shell-agnostisch (`TauriBridge`, `MockBridge`, später ggf. `ElectronBridge`).
- Die Entscheidung wird im Tech-Spike M1 bestätigt oder verworfen.

## Alternativen/Fallback
**Electron** (gleicher UI-Code; der Rust-Kern läuft dann als Sidecar über die Session-RPC aus ADR-0015).

Das Entscheidungstor in M1 hat feste Kriterien (siehe [10-meilensteine.md](../plan/10-meilensteine.md), M1). Electron wird gewählt, wenn auf einem der drei Systeme eines davon durchfällt:
- Canvas mit 64 Nutzen erreicht keine 50 Bilder pro Sekunde.
- Ein zweites Fenster funktioniert nicht.
- Der Prototyp sieht in den drei Webviews sichtbar verschieden aus.

## Verweise
- [03-architektur.md](../plan/03-architektur.md)
- [07-ui-ux.md](../plan/07-ui-ux.md)
