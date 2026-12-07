# ADR-0020: Textformung mit `harfrust` statt `rustybuzz`

## Status
Akzeptiert

## Datum
2026-12-07

## Kontext
Plan 6.4 Punkt 5 sieht für den Text der Marken `rustybuzz` (Textformung) sowie `skrifa` und `subsetter` (Schriftdaten, Teilmengen) vor. Am 2026-12-07 hat RustSec `rustybuzz` als nicht mehr gepflegt gemeldet (RUSTSEC-2026-0206); `cargo deny` lehnt die Crate deshalb ab. Als Ersatz nennt die Meldung `harfrust`, eine Rust-Portierung von HarfBuzz aus dem HarfBuzz-Projekt (MIT). `harfrust` liest Schriften mit `read-fonts`, derselben Grundlage wie `skrifa`. egui (ADR-0013) nutzt `harfrust` und `skrifa` bereits.

## Entscheidung
- Textformung mit `harfrust`, in der Version, die auch egui nutzt.
- Schriftdaten (Einbettungsrecht `fsType`, Einheiten je Geviert, Ober- und Unterlänge, Versalhöhe, Rahmen, Kursivwinkel, Glyphenbreiten, PostScript-Name, Zeichentabelle) mit `skrifa`, wie im Plan.
- Teilmengen mit `subsetter`. Eingebettet wird als Type0 mit `CIDFontType2` (TrueType-Umrisse) oder `CIDFontType0` mit dem bloßen CFF (nach dem Teilen CID-keyed), jeweils mit `ToUnicode`.
- Installierte Schriften findet `fontdb`; die Schreibrichtung bestimmt `unicode-bidi`.

## Konsequenzen
- Keine eigene Schriftbibliothek neben der von egui; ein Parser (`read-fonts`) für Formung, Metriken und Oberfläche.
- Variable Schriften (CFF2) und reine Bitmap-Schriften betten wir nicht ein; sie fallen in der Ersatzschrift-Kette weg. CFF-Schriften, die keine Teilmenge erlauben, ebenso, weil sie nur mit OpenType-Hülle einzubetten wären und PDF/X-1a die nicht zulässt.
- `harfrust` steht vor 1.0; ein Versionssprung kann Anpassungen brauchen. Die Tests zu Kerning, Ligaturen, arabischer Verbindung und Rechts-nach-links fangen Abweichungen ab.

## Alternativen/Fallback
- `rustybuzz` behalten und die Meldung in `deny.toml` ausnehmen: verworfen, ohne Pflege keine Fehlerbehebungen.
- HarfBuzz in C++ einbinden: zusätzlicher nativer Build (ADR-0018) ohne Gewinn.

## Verweise
- [06-pdf-pipeline.md](../plan/06-pdf-pipeline.md) (6.4 Punkt 5)
- [ADR-0013](0013-gui-toolkit-egui.md)
- RUSTSEC-2026-0206
