# ADR-0005: PDFium in Render-Worker-Prozessen

## Status
Vorläufig – Bestätigung oder Fallback im Tech-Spike M1 (Entscheidungstor)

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

## Alternativen/Fallback
`hayro` (Rust) beobachten.

## Verweise
- [03-architektur.md](../plan/03-architektur.md)
- [06-pdf-pipeline.md](../plan/06-pdf-pipeline.md)
