# ADR-0001: Lizenz GPL-3.0-or-later für alles Eigene

## Status
Akzeptiert

## Datum
2026-12-05

## Kontext
Das Projekt braucht eine Lizenz für den gesamten selbst geschriebenen Code. Die Entscheidung wurde vom Benutzer getroffen (siehe Plan 0.2). Abhängigkeiten stehen unter Apache-, MIT-, BSD-, MPL- oder LGPL-Lizenzen.

## Entscheidung
Alles Eigene steht unter **GPL-3.0-or-later**.

## Konsequenzen
- Forks bleiben offen.
- Kompatibilität mit Apache/MIT/BSD/MPL/LGPL-Bibliotheken ist gegeben.
- Der MuPDF-Separations-Worker (AGPL) wird als getrennter Prozess geführt, siehe ADR-0006.
- Die Lizenzprüfung von Abhängigkeiten folgt der Lizenzpolitik in Kapitel 09.

## Alternativen/Fallback
Kein Fallback vorgesehen ("–" im Plan).

## Verweise
- [03-architektur.md](../plan/03-architektur.md)
- [09-qualitaet-ci-release.md](../plan/09-qualitaet-ci-release.md)
