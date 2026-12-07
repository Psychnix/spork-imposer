# ADR-0019: Worker-Protokoll im Crate `spork-ipc`

## Status
Akzeptiert

## Datum
2026-12-06

## Kontext
App und Hotfolder-Dienst lassen fremde PDFs nur in Kindprozessen lesen (ADR-0014): PDFium im Render-Worker, qpdf in der CLI als PDF-Worker (`spork __worker pdf`). Beide Wege brauchen dasselbe Fundament: Nachrichten über stdin/stdout, Versionsprüfung beim Start, Erkennen abgestürzter Worker. Die Struktur in 3.2 sah das Worker-Protokoll nur in `spork-render` vor. Der PDF-Worker hätte es von dort holen müssen, obwohl er mit Rendering nichts zu tun hat.

## Entscheidung
- Neuer Crate **`spork-ipc`** ohne C/C++-Abhängigkeiten. Er enthält das Frame-Format, den Handshake und die Prozessverwaltung auf Elternseite (`Worker`) sowie die Worker-Schleife (`serve`).
- **Frames:** `u32`-Länge (little-endian), dann die Nutzlast in postcard; höchstens 64 MiB je Frame.
- **Handshake:** Das erste Frame des Workers ist ein `Hello` mit Kennung `SPRK`, Protokollname und Version. Passt es nicht, lehnt die Elternseite den Worker ab.
- stdout trägt nur Frames, Diagnose geht nach stderr.
- Die Nachrichten eines Workers liegen beim jeweiligen Protokoll: `spork_ipc::pdf` für den PDF-Worker, die Render-Nachrichten in `spork-render`.

## Konsequenzen
- Gemessen am 2026-12-06 in der Cloud-Umgebung (Linux, Release, Median aus 30 Läufen):
  - Start des PDF-Workers bis zum Hello: 1,7 ms.
  - Bis zur ersten Antwort (Seitenzahl einer kleinen PDF): 1,8 ms.
  - Anfrage an einen laufenden Worker: 0,08 ms.
  Die Startkosten stören nicht; der Fallback aus ADR-0014 (qpdf im Prozess) ist unter Linux nicht nötig. Windows und macOS misst die CI nach.
- Ein abgestürzter Worker zeigt sich als `WorkerExited` mit Exit-Status; ein Fehler in einer Anfrage beendet den Worker nicht.
- Zeit- und Speicherlimits für Worker (Dienst, 3.3) fehlen noch; sie kommen mit M12.

## Nachtrag 2026-12-07: Abbrechen
- Der Worker liest Anfragen in einem eigenen Thread. Schließt die Elternseite seine Standardeingabe (`Worker::cancel`), meldet `Emitter::cancelled` das der laufenden Anfrage. Analyse und Ausgabe hören nach der nächsten Seite auf, antworten mit `Cancelled` und räumen auf; danach endet der Worker.
- Grund: Eine abgebrochene Ausgabe darf keine Dateien hinterlassen (6.4). Ein beendeter Prozess kann seine Zwischendateien nicht mehr löschen.
- PDF-Protokoll Version 3: Anfrage `Compose` (Auftrag als JSON, Passwörter je Quelle), Antworten `Composed`, `FilesExist`, `SourcePasswordRequired` und `Cancelled`. Auf Elternseite führt `spork_session::compose_in_worker` die Ausgabe aus.
- PDF-Protokoll Version 4: Sind alle Dateien neben ihrem Ziel fertig, fragt der Worker mit `ReadyToCommit` (letzter Fortschritt) und wartet. Erst auf `Commit` ersetzt er die Ziele; schließt die Elternseite stattdessen die Standardeingabe, räumt er auf und antwortet `Cancelled`. `Emitter::ask` wartet dazu auf die nächste Anfrage.
- Grund: Fortschrittsrahmen warten nicht auf die Elternseite. Ohne Rückfrage konnte ein Abbruch beim letzten Rahmen zu spät kommen, und vorhandene Ziele waren schon ersetzt.

## Alternativen/Fallback
- Protokoll in `spork-render` (Plan 3.2): verworfen, siehe Kontext.
- JSON statt postcard: lesbarer, aber für Kacheln (rund 1 MB) unnötig groß und langsam.

## Verweise
- [ADR-0014](0014-pdf-parser-nur-in-kindprozessen.md)
- [03-architektur.md](../plan/03-architektur.md) (3.2, 3.3)
