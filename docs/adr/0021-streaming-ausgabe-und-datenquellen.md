# ADR-0021: Streaming-Ausgabe mit eigenem Seitenschreiber, Datenquellen in `spork-data`

## Status
Akzeptiert

## Datum
2026-12-08

## Kontext
M5 verlangt variable Daten mit 100.000 Datensätzen bei konstantem Speicher (5.17, Abnahme M5). Bisher gilt Plan 6.4 Punkt 11: qpdf baut die ganze Ausgabedatei im Speicher und schreibt sie am Ende mit `QPDFWriter`. Eine Messung mit dem Shim (2026-12-08) ergab rund 2,2 KB je Seite, selbst wenn die Seite nur einen winzigen Inhalt hat und Ressourcen und Boxen teilt. Bei 100.000 Datensätzen mit Vorder- und Rückseite wären das über 400 MB, und der Speicher wächst mit jeder Seite. Außerdem geht die ganze Anfrage samt aller Bogen als eine Nachricht an den Worker; Nachrichten sind auf 64 MiB begrenzt (ADR-0019).

Für die Datenquellen (CSV, TSV, XLSX) sieht die Crate-Liste in Plan 3.2 keinen Ort vor. `spork-engine` bleibt ohne Dateizugriff (ADR-0016), `spork-model` ebenso.

## Entscheidung
- **Sockel und Seiten getrennt.** Je Ausgabedatei baut qpdf nur noch den Sockel: die Seitenformen der Quellen und Markendateien, die Ausgabebedingung und die Ebenen der Quellen. qpdf schreibt ihn in eine temporäre Datei, ohne Objektströme und mit klassischer Querverweistabelle. Die Quellströme bleiben dabei roh wie bisher. Danach übernimmt ein eigener Seitenschreiber in `spork-pdf` den Rumpf des Sockels unverändert. Er schreibt Seite für Seite Inhalt und Seitenobjekt dazu, am Ende Schriften, Ebenen, Seitenbeschriftungen, Metadaten, Seitenbaum, Katalog, Querverweistabelle und Trailer. Im Speicher bleibt je geschriebenem Objekt nur seine Lage in der Datei.
- Objektströme und Linearisierung erledigt auf Wunsch ein qpdf-Nachlauf über die fertige Datei. Mit diesen Optionen wächst der Speicher wieder mit den Seiten; die Streaming-Zusage gilt ohne sie.
- Das gilt für jede Ausgabe, nicht nur für variable Daten: Es gibt einen Schreibweg.
- **Bogen auf Anfrage.** Für große Ausgaben schickt der Aufrufer zuerst nur den Kopf der Anfrage: Dateien, Seitenliste und die Angaben, die PDF/X-Prüfung und Sockel brauchen. Danach fragt der Worker die Bogen einzeln an (`NeedSheet`/`Sheet`). Der Aufrufer rechnet jeden Bogen erst auf Anfrage (`ImposePlan::sheet`).
- **Datenquellen in einem neuen Crate `spork-data`**: CSV und TSV mit `csv` und `encoding_rs`, XLSX mit `calamine`, alle MIT oder Apache-2.0. Das Crate liest jeden Datensatz einzeln über eine Liste seiner Lagen in der Datei. Die Engine sieht die Datensätze nur über eine Schnittstelle (`Records`).

## Konsequenzen
- Der Speicher wächst nur noch um Verwaltungsdaten von wenigen Byte je Seite oder Bogen: Objektlagen, Seitenliste, Bogenplan. Inhalte liegen nie für mehr als einen Bogen im Speicher.
- Ausgaben ändern sich byteweise (Objektnummern, Reihenfolge); die Prüfungen auf Struktur, PDF/X, Bild und QR-Codes bleiben gleich.
- Der Seitenschreiber erzeugt PDF-Syntax selbst. Er schreibt nur Objekte, die wir selbst bauen. Fremde Objekte kommen weiterhin nur über qpdf in die Datei.
- `spork-data` liest Fremddateien im Hauptprozess. CSV und XLSX sind keine PDFs; ADR-0014 bleibt unberührt. Die Parser sind reines Rust.
- Neues Crate neben der Liste in Plan 3.2; STATUS führt es unter „Abweichungen“.

## Alternativen/Fallback
- qpdf mit `StreamDataProvider` für die Inhalte: Die Inhalte lägen nicht mehr im Speicher, die Seitenobjekte in qpdf aber weiter, rund 2 KB je Seite. Verworfen.
- In Stücken schreiben und die Teildateien zusammenfügen: Das Zusammenfügen braucht wieder alle Seiten in einem Dokument oder einen eigenen Parser, und die Seitenformen stünden in jedem Stück erneut. Verworfen.
- Nur die Datei der variablen Daten selbst schreiben: zwei Schreibwege und keine Zusage für die gemeinsame Ausgabe. Verworfen.

## Verweise
- [05-engine.md](../plan/05-engine.md) (5.17)
- [06-pdf-pipeline.md](../plan/06-pdf-pipeline.md) (6.4 Punkt 11, 6.5)
- [04-domaenenmodell.md](../plan/04-domaenenmodell.md) (4.8)
- [ADR-0014](0014-pdf-parser-nur-in-kindprozessen.md), [ADR-0016](0016-determinismus-regeln.md), [ADR-0019](0019-worker-protokoll-spork-ipc.md)
- Spec [`docs/specs/vdp.md`](../specs/vdp.md)
