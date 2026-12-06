# ADR-0006: MuPDF nur als optionaler separater Worker-Prozess für Separationen

## Status
Akzeptiert

## Datum
2026-12-05

## Kontext
Separationen, Überdrucken-Vorschau, Farbauftrag/TAC und CIP3-Farbzonen-Vorschaubilder sind mit permissiv lizenzierten Bibliotheken nicht mit ausreichendem Tempo machbar. MuPDF ist die einzige OSS-Option dafür, steht aber unter AGPL-3.0.

## Entscheidung
**MuPDF (AGPL-3.0)** wird ausschließlich im optionalen, separaten Worker-Prozess **`spork-sep-worker`** verwendet (Separationen, Überdrucken-Vorschau, Farbauftrag/TAC, CIP3-Farbzonen-Vorschaubilder).

## Konsequenzen
- Der Worker-Crate `spork-sep-worker` steht unter **AGPL-3.0-or-later** mit eigener LICENSE/NOTICE.
- Er läuft als separater Prozess und ist optional.
- Das Hauptprogramm bleibt **GPL-3.0-or-later**.
- Die Prozessgrenze hält das Hauptprogramm lizenzrein; die Komponente ist klar getrennt lizenziert.
- Empfehlung: vor 1.0 eine rechtliche Prüfung durchführen lassen (dies ist keine Rechtsberatung).

## Alternativen/Fallback
Ghostscript `tiffsep` als externes Werkzeug.

## Verweise
- [03-architektur.md](../plan/03-architektur.md)
- [06-pdf-pipeline.md](../plan/06-pdf-pipeline.md)
- [09-qualitaet-ci-release.md](../plan/09-qualitaet-ci-release.md)
