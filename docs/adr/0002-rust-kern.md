# ADR-0002: Rust-Kern

## Status
Akzeptiert

## Datum
2026-12-05

## Kontext
Engine, PDF-Verarbeitung, Session, CLI und Hotfolder-Dienst sollen von GUI, CLI und Dienst gemeinsam genutzt werden.

## Entscheidung
Der Kern (Engine, PDF, Session, CLI, Hotfolder) wird in **Rust** implementiert.

## Konsequenzen
- Ein Kern für GUI, CLI und Dienst.
- Vorteile laut Plan: Performance, Sicherheit, gute FFI.
- Native Bibliotheken (z. B. qpdf, libzint) werden über FFI-Schichten eingebunden.

## Alternativen/Fallback
Kein Fallback vorgesehen ("–" im Plan).

## Verweise
- [03-architektur.md](../plan/03-architektur.md)
