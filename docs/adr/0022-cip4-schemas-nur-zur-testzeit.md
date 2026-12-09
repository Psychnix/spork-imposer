# ADR-0022: CIP4-Schemas nur zur Testzeit holen

## Status
Akzeptiert.

## Datum
2026-12-09

## Kontext
Plan 8.4 sieht Tests gegen die offiziellen CIP4-XSDs vor, abgelegt in `fixtures/schemas/`, nachdem ihre Lizenz geprüft ist. Die Prüfung (M6a) ergab: JDF- und XJDF-Schema (github.com/cip4/JDF-Schema, github.com/cip4/XJDF-Schema) stehen unter der CIP4 Software License. Deren Abschnitt 4 verlangt eine CIP4-Mitgliedschaft von jedem, der die Dateien in einem verkauften oder kommerziell mitgelieferten Produkt weitergibt. Das ist eine zusätzliche Einschränkung und damit nicht GPL-kompatibel (wie bei JDFLibJ, ADR-0011). Die Nutzung selbst erlaubt die Lizenz.

## Entscheidung
- Die Schemas kommen weder ins Repo noch in Pakete. `cargo xtask fetch-schemas` lädt sie an festen Commits (`release/JDF_1.7`, `release/JDF_2.1`, `release/JDF_2.2`), prüft jede Datei gegen ihre SHA-256 und legt sie in `vendor/cip4-schemas/` ab (von git ignoriert). Netzwerkzugriff gibt es nur, wenn Entwickler oder CI den Befehl aufrufen.
- Geprüft wird mit `xmllint` (libxml2) als externem Werkzeug. libxml2 lehnt in zwei Mustern von `JDFTypes.xsd` das Escape `\~` ab; die lokale Kopie schreibt `~` ohne Escape, die Bedeutung bleibt gleich.
- Die Tests überspringen die XSD-Prüfung ohne Schemas oder `xmllint`, außer `SPORK_REQUIRE_XSD` ist gesetzt. Die CI setzt es unter Linux.
- Der eigene Serializer entsteht aus Spezifikation und Schemas (ADR-0011); er übernimmt keinen Code von CIP4.

## Konsequenzen
- Die Lizenzlage des Hauptprogramms bleibt sauber.
- Ein CI-Lauf braucht Zugriff auf `raw.githubusercontent.com`. Ändert CIP4 die Dateien an den festen Commits nicht, bleibt die Prüfung reproduzierbar; ein Prüfsummenfehler bricht ab.
- Windows-Entwickler ohne `xmllint` sehen die XSD-Tests übersprungen.

## Alternativen/Fallback
- Schemas einchecken: verworfen (Lizenz).
- Validator als Rust-Abhängigkeit (`libxml`-Bindings): mehr Bauaufwand für ein reines Testwerkzeug.
- CheckJDF (Java, CIP4-Lizenz) als optionales Werkzeug im Nightly bleibt möglich (8.4).

## Verweise
- [08-automation-schnittstellen.md](../plan/08-automation-schnittstellen.md) (8.4)
- [ADR-0011](0011-kein-jdflibj.md)
- [Spec Exporte](../specs/exporte.md) (Abschnitt 10)
