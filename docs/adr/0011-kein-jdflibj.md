# ADR-0011: Kein JDFLibJ, eigener (X)JDF-Serializer

## Status
Akzeptiert

## Datum
2026-12-05

## Kontext
Die CIP4-Lizenz von JDFLibJ enthält eine Mitgliedschaftsklausel und ist vermutlich GPL-inkompatibel. JDF/XJDF-Ausgabe ist Teil des Produktumfangs.

## Entscheidung
**JDFLibJ wird nicht verwendet.** Stattdessen entsteht ein eigener (X)JDF-Serializer aus den XSDs.

## Konsequenzen
- Lizenzhygiene.
- XML-Ausgabe erfolgt nur über Writer mit Escaping.

## Alternativen/Fallback
Kein Fallback vorgesehen ("–" im Plan).

## Verweise
- [03-architektur.md](../plan/03-architektur.md)
- [09-qualitaet-ci-release.md](../plan/09-qualitaet-ci-release.md)
