# ADR-0008: Fluent für Internationalisierung

## Status
Akzeptiert

## Datum
2026-12-05

## Kontext
UI, CLI und Engine-Meldungen sollen dieselbe Übersetzungsquelle nutzen. Zu 1.0 werden Deutsch und Englisch ausgeliefert.

## Entscheidung
**Fluent** (Project Fluent, Apache-2.0) für i18n in Rust (`fluent-rs`) **und** TypeScript (`@fluent/react`), mit gemeinsamen `.ftl`-Dateien.

## Konsequenzen
- Eine Übersetzungsquelle für UI, CLI und Engine-Meldungen.
- Weblate-Support.
- Jede Benutzer-Fehlermeldung erhält einen Fluent-Schlüssel.

## Alternativen/Fallback
`i18next`.

## Verweise
- [03-architektur.md](../plan/03-architektur.md)
- [07-ui-ux.md](../plan/07-ui-ux.md)
