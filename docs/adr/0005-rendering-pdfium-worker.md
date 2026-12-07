# ADR-0005: PDFium in Render-Worker-Prozessen

## Status
Akzeptiert (Entscheidungstor M1, 2026-12-06). macOS-Untergrenze 13 am Abnahmepunkt 1 vom Projektinhaber entschieden (2026-12-06).

## Datum
2026-12-05

## Kontext
Die Vorschau benötigt schnelles, robustes Rendering und Objekt-Analyse mit permissiver Lizenz. PDFium ist nicht thread-sicher.

## Entscheidung
**PDFium** (BSD/Apache) wird über `pdfium-render` (MIT/Apache) für Rendering und Objekt-Analyse genutzt, und zwar in **Render-Worker-Prozessen** (`spork-render-worker`).

## Konsequenzen
- Schnell, robust, permissiv lizenziert.
- Worker-Prozesse lösen Thread-Unsicherheit, bieten Absturzisolation und Parallelität.
- Bei Absturz eines Workers: Neustart, Kachel neu anfordern, Issue "Seite X konnte nicht gerendert werden".
- PDFium wird als vorgebautes Binary mitgeliefert.
- Die Entscheidung wird im Tech-Spike M1 bestätigt oder verworfen.

## Ergebnis Tech-Spike M1 (2026-12-06)
- **Umsetzung:** `spork-render-worker` lädt PDFium zur Laufzeit über `pdfium-render` 0.9.7 (Features `pdfium_8179` und `thread_safe`, ohne `image`). Die Bibliothek kommt aus `--pdfium <pfad>` oder liegt neben dem Programm. Das Protokoll `render v1` (öffnen, Thumbnail, schließen) liegt in `spork-render` auf den Frames von `spork-ipc` (ADR-0019). Bilder gehen als RGBA-Bytes über die Pipe. Kann PDFium nicht geladen werden, antwortet der Worker trotzdem und nennt den Grund.
- **Binaries:** vorgebaute PDFium-Binaries, Release `chromium/8179`, je Plattform mit SHA-256 in `spork_render::pdfium` festgehalten. `cargo xtask fetch-pdfium` lädt, prüft und entpackt sie nach `vendor/pdfium/` (nicht im Git). Die Archive enthalten die Lizenztexte von PDFium und den mitgebauten Bibliotheken (u. a. FreeType, ICU, libjpeg-turbo, Little CMS, OpenJPEG, zlib, HarfBuzz, Abseil). Sie gehören in die Drittsoftware-Hinweise (M13).
- **Messung Linux** (Cloud-Umgebung; Worker als Debug-Build, PDFium als Release): Worker bereit nach 2,3–2,8 ms, Dokument mit 1.024 Seiten offen nach 3 ms, erstes Thumbnail (256 px) nach 7–8 ms, alle 1.024 Thumbnails in 0,53–0,70 s (0,5–0,7 ms je Seite, 183 MiB über die Pipe). Release-Build des Workers: gleich schnell. Die Fixture-Seiten sind einfach (Vektoren, Text, QR); Seiten mit vielen Bildern brauchen länger. Die CI misst auf allen drei Systemen und schreibt die Werte in die Zusammenfassung des Laufs.
- **Linux:** `libpdfium.so` braucht glibc 2.16 oder neuer; das schränkt uns nicht ein.
- **macOS-Untergrenze:** Die macOS-Binaries von `chromium/8179` verlangen macOS 13 (Mach-O `minos 13.0`, arm64 und x86-64). Geprüft an arm64: bis `chromium/7350` macOS 11, `7543` bis `7881` macOS 12, ab `8125` macOS 13. Das widerspricht „macOS 11 und neuer“ (1.5). Optionen:
  1. Untergrenze für macOS auf 13 anheben. Kein Mehraufwand; Macs ab etwa 2017.
  2. PDFium selbst bauen, mit Deployment-Target 11.0 (GN und Ninja in der CI, lange Bauzeit, eigener Pflegeaufwand bei jedem Update).
  3. Für macOS eine alte Version (`chromium/7350`) pinnen. Dann fehlen dort spätere Sicherheitskorrekturen, und die Vorschau kann je System verschieden aussehen.
  **Entschieden (Projektinhaber, Abnahmepunkt 1, 2026-12-06): Option 1, macOS 13 und neuer.** Build und CI setzen das Deployment-Target 13.0; 1.5 und 0.2 sind angepasst. Brauchen später Kunden macOS 11 oder 12, ist Option 2 der Weg.
- **Messung CI** (Testjob, Worker als Debug-Build, PDFium als Release, 256 px, `book-1024.pdf`):

  | | Linux | Windows | macOS (Apple Silicon) |
  |---|---|---|---|
  | Worker bereit | 1,6 ms | 13 ms | 22 ms |
  | Dokument offen | 2,2 ms | 14 ms | 24 ms |
  | Erstes Thumbnail | 104 ms | 76 ms | 169 ms |
  | Alle 1.024 Thumbnails | 0,77 s | 0,68 s | 0,50 s |

  PDFium läuft damit auf allen drei Systemen schnell genug für die Vorschau. Beim allerersten Start eines frisch geladenen, unsignierten Programms kommen unter macOS einige Sekunden hinzu (ADR-0013); das betrifft Signatur und Auslieferung (M13), nicht PDFium.

## Alternativen/Fallback
`hayro` (Rust) beobachten.

## Verweise
- [03-architektur.md](../plan/03-architektur.md)
- [06-pdf-pipeline.md](../plan/06-pdf-pipeline.md)
