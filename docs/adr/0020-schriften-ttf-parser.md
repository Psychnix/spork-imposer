# ADR-0020: Schriften mit `ttf-parser` statt `skrifa` lesen

## Status
Akzeptiert

## Datum
2026-12-07

## Kontext
Plan 6.4 Punkt 5 sieht für den Text der Marken `skrifa` (Schriftdaten lesen) und `subsetter` (Teilmengen) vor. Für die Textformung brauchen wir `rustybuzz`. Es liest Schriften mit `ttf-parser` und gibt diese Crate weiter. Für die Einbettung genügen wenige Angaben: Einbettungsrecht (`fsType`), Einheiten je Geviert, Ober- und Unterlänge, Versalhöhe, Rahmen, Kursivwinkel, Glyphenbreiten und der PostScript-Name. Das kann `ttf-parser` auch.

## Entscheidung
- Schriftdaten lesen wir mit dem `ttf-parser`, den `rustybuzz` mitbringt. `skrifa` kommt nicht in den Abhängigkeitsbaum.
- Teilmengen erzeugt weiter `subsetter`. Eingebettet wird als Type0 mit `CIDFontType2` (TrueType-Umrisse) oder `CIDFontType0` mit dem bloßen CFF (CID-keyed nach dem Teilen), jeweils mit `ToUnicode`.
- Installierte Schriften findet `fontdb`; Schreibrichtung bestimmt `unicode-bidi`.

## Konsequenzen
- Ein Parser weniger, eine Lizenzprüfung weniger, kleinere CLI.
- Variable Schriften (CFF2) und reine Bitmap-Schriften betten wir nicht ein; sie fallen in der Ersatzschrift-Kette weg. CFF-Schriften, die keine Teilmenge erlauben, ebenso, weil sie nur mit OpenType-Hülle einzubetten wären und PDF/X-1a die nicht zulässt.
- Brauchen wir später Funktionen, die nur `skrifa` hat (z. B. Umrisse variabler Schriften), prüfen wir den Wechsel neu.

## Alternativen/Fallback
- `skrifa` neben `ttf-parser`: zwei Parser für dieselben Dateien, ohne Gewinn für M3.
- `skrifa` statt `rustybuzz`-Formung (über `harfrust`): größerer Umbau ohne Bedarf.

## Verweise
- [06-pdf-pipeline.md](../plan/06-pdf-pipeline.md) (6.4 Punkt 5)
