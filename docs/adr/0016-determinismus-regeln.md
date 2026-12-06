# ADR-0016: Regeln für bitidentische Ergebnisse

## Status
Akzeptiert

## Datum
2026-12-05

## Kontext
Der Plan verspricht, dass gleiche Eingaben dieselbe Ausgabe ergeben: für Golden-Tests, für reproduzierbare Hotfolder-Läufe und für den Vergleich von GUI- und CLI-Export. Zufalls-IDs, Zeitstempel, ungeordnete Maps und plattformabhängige Trigonometrie hätten das unterlaufen.

## Entscheidung
Im Modell und in der Engine gelten feste Regeln: Maps nur geordnet (`BTreeMap`, `IndexMap`); Quadrant-Rotationen und Spiegelungen als exakte Matrizen, freie Winkel über `libm`; Rundung erst beim Schreiben auf 4 Nachkommastellen; parallele Schritte liefern in fester Reihenfolge; IDs kommen aus einem `IdGen` (interaktiv UUID v7, headless deterministisch); die Zeit kommt als Parameter (`--now`, `SOURCE_DATE_EPOCH`).

## Konsequenzen
- Golden-Hashes sind auf Windows, macOS (ARM) und Linux gleich; die CI vergleicht sie.
- Hotfolder-Ausgaben sind reproduzierbar, auch JDF mit IDs.
- Neue Abhängigkeiten in der Engine müssen diese Regeln einhalten.

## Alternativen/Fallback
–

## Verweise
- [04-domaenenmodell.md](../plan/04-domaenenmodell.md) (4.1)
- [05-engine.md](../plan/05-engine.md) (5.23)
- [09-qualitaet-ci-release.md](../plan/09-qualitaet-ci-release.md) (9.2)
