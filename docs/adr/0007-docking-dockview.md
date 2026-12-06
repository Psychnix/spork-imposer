# ADR-0007: dockview für Docking-Layout

## Status
Abgelöst durch [ADR-0017](0017-native-rust-oberflaeche.md) am 2026-12-06 (native Rust-Oberfläche ohne Web-Engine).

## Datum
2026-12-05

## Kontext
Die UI braucht Docking, Floating-Panels, Popout-Fenster und Serialisierung des Layouts.

## Entscheidung
**dockview** wird verwendet, und zwar nur die MIT-Pakete (core + react), **nie** `dockview-enterprise`.

## Konsequenzen
- Deckt Docking, Floating, Popout-Fenster und Serialisierung ab.
- Die Beschränkung auf MIT-Pakete wird in der Lizenzprüfung berücksichtigt.

## Alternativen/Fallback
**FlexLayout** (MIT).

## Verweise
- [03-architektur.md](../plan/03-architektur.md)
- [07-ui-ux.md](../plan/07-ui-ux.md)
- [09-qualitaet-ci-release.md](../plan/09-qualitaet-ci-release.md)
