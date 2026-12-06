# ADR-0008: Fluent für Internationalisierung

## Status
Akzeptiert

## Datum
2026-12-05

## Kontext
UI, CLI und Engine-Meldungen sollen dieselbe Übersetzungsquelle nutzen. Zu 1.0 werden Deutsch und Englisch ausgeliefert.

## Entscheidung
**Fluent** (Project Fluent, Apache-2.0) für i18n über `fluent-rs`, mit gemeinsamen `.ftl`-Dateien für App, CLI und Dienst. Eine TypeScript-Seite gibt es seit ADR-0017 nicht mehr.

## Konsequenzen
- Eine Übersetzungsquelle für UI, CLI und Engine-Meldungen.
- Weblate-Support.
- Jede Benutzer-Fehlermeldung erhält einen Fluent-Schlüssel.

## Alternativen/Fallback
–

## Verweise
- [03-architektur.md](../plan/03-architektur.md)
- [07-ui-ux.md](../plan/07-ui-ux.md)
