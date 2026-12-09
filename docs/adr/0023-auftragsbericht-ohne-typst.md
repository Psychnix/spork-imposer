# ADR-0023: Auftragsbericht ohne Typst

## Status
Akzeptiert.

## Datum
2026-12-09

## Kontext
Plan 8.7 sieht für den PDF-Bericht Typst als Bibliothek mit anpassbaren `.typ`-Vorlagen vor und nennt als Ausweg einen Bericht mit eigenem Content-Builder, falls Typst zu schwer ist. Typst bringt als Bibliothek weit über hundert zusätzliche Crates, eigene Schriftverwaltung und eine längere Bauzeit für alle drei Systeme mit. Der Bericht braucht aber nur Tabellen, Überschriften und Schemazeichnungen der Bogen; Schriften und ein deterministischer PDF-Schreiber sind schon da (`spork-pdf`, harfrust, OFL-Schriften).

## Entscheidung
- Der PDF-Bericht entsteht aus einer eigenen Zeichnungsbeschreibung (`spork_model::drawing::Drawing`) mit fester Gestaltung. Dieselbe Beschreibung dient Schnittplan-PDF, Ausschießmuster und Falzdummy.
- Anpassen lässt sich der Bericht über die HTML-Variante: eine `minijinja`-Vorlage (Apache-2.0) in der Bibliothek (`resources/library/reports/`), die Team- und Benutzerordner überschreiben können.
- Beide Varianten lesen dasselbe Berichtsmodell; was im PDF steht, steht auch im HTML.

## Konsequenzen
- Keine Typst-Abhängigkeit; Bauzeit und Paketgröße bleiben klein, die Ausgabe ist bytegleich auf allen Systemen.
- Eigene `.typ`-Vorlagen für das PDF gibt es nicht. Wer das PDF anders gestalten will, druckt die eigene HTML-Vorlage.

## Alternativen/Fallback
- Typst als Bibliothek: verworfen (Größe, Bauzeit, eigene Schriftverwaltung). Wird ein frei gestaltbares PDF gewünscht, kann ein späterer Meilenstein Typst als optionalen Kindprozess anbinden.

## Verweise
- [08-automation-schnittstellen.md](../plan/08-automation-schnittstellen.md) (8.7)
- [Spec Exporte](../specs/exporte.md) (Abschnitte 8 und 9)
