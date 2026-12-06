# ADR-0012: Keine Telemetrie

## Status
Akzeptiert

## Datum
2026-12-05

## Kontext
Druckereien verarbeiten Kundendaten; Vertrauen und Datenschutz sind zentral.

## Entscheidung
**Keine Telemetrie.** Keine unaufgeforderten Netzwerkzugriffe. Erlaubt sind nur der Update-Check (opt-in) und Ziele, die Benutzer oder Admin selbst einrichten, zum Beispiel Webhooks im Hotfolder.

## Konsequenzen
- Vertrauen und Datenschutz.
- Updates über einen eigenen Update-Check mit signierten Manifesten, opt-in.
- Das Diagnosepaket enthält Logs und Systeminfo, aber keine Kundendateien, und wird vom Benutzer geprüft.

## Alternativen/Fallback
Kein Fallback vorgesehen ("–" im Plan).

## Verweise
- [03-architektur.md](../plan/03-architektur.md)
