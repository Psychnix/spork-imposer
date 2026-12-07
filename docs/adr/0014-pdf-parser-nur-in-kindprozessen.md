# ADR-0014: Kein C/C++-PDF-Parser im Hauptprozess

## Status
Akzeptiert (Entscheidungstor M1, 2026-12-06).

## Datum
2026-12-05

## Kontext
Kunden-PDFs sind nicht vertrauenswürdig und oft beschädigt. Im ersten Plan lief qpdf im Hauptprozess der App und des Hotfolder-Dienstes. Ein Absturz oder Hänger des Parsers hätte beide mitgerissen.

## Entscheidung
qpdf, PDFium und MuPDF lesen fremde Dateien nur in Kindprozessen. Alle qpdf-Arbeit (Analyse, Komposition, Bericht) führt die CLI im versteckten Worker-Modus `spork __worker` aus. Die CLI selbst ist die Isolationsgrenze, wenn sie direkt aufgerufen wird.

## Konsequenzen
- Ein kaputter Auftrag beendet nur seinen Kindprozess; der Dienst setzt Zeit- und Speicherlimits.
- GUI-Export und CLI-Export sind derselbe Code; sie können nicht auseinanderlaufen.
- Die Crates der App und des Dienstes dürfen `spork-qpdf` auch indirekt nicht linken; die CI prüft das.
- Reine Rust-Decoder und libzint (verarbeitet nur eigene Daten) bleiben im Hauptprozess erlaubt.
- Eine Sandbox der Worker auf Betriebssystemebene ist ein Thema für 1.x.

## Ergebnis Tech-Spike M1 (2026-12-06)
- Die CLI arbeitet als PDF-Worker (`spork __worker pdf`, Protokoll `spork-ipc`, ADR-0019). Gemessen in der CI, je 30 Läufe (Median):

  | | Linux | Windows | macOS |
  |---|---|---|---|
  | Start bis Hello | 1,4 ms | 5,9 ms | 9,1 ms |
  | Start bis erste Antwort | 2,0 ms | 6,9 ms | 9,6 ms |
  | Anfrage im laufenden Worker | 0,55 ms | 0,69 ms | 0,30 ms |

- Die Startkosten liegen auf allen Systemen unter 10 ms und stören weder Vorschau noch Export. Der Fallback (qpdf im Prozess) wird nicht gebraucht.
- `cargo xtask check-deps` prüft in jedem CI-Lauf, dass App und Dienst weder qpdf noch PDFium noch MuPDF linken.

## Alternativen/Fallback
In-Prozess-Aufruf von qpdf, falls die Startkosten des Kindprozesses im Spike stören.

## Verweise
- [03-architektur.md](../plan/03-architektur.md) (3.3)
- [06-pdf-pipeline.md](../plan/06-pdf-pipeline.md) (6.5)
- [13-review-protokoll.md](../plan/13-review-protokoll.md) (C1)
