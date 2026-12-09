# Architecture Decision Records (ADR)

In diesem Verzeichnis werden Architekturentscheidungen des Projekts festgehalten: je Entscheidung eine kurze Datei mit Kontext, Entscheidung, Konsequenzen und Fallback. Die Entscheidungen stammen aus den ADR-Kandidaten in [`../plan/03-architektur.md`](../plan/03-architektur.md) (Abschnitt 3.1). Neue ADRs werden mit der [Vorlage](0000-vorlage.md) angelegt und fortlaufend nummeriert.

## Status-Werte

- **Akzeptiert**: Entscheidung gilt.
- **Vorläufig – Bestätigung oder Fallback im Tech-Spike M1 (Entscheidungstor)**: Entscheidung gilt bis zum Tech-Spike M1; dort wird sie bestätigt oder durch den dokumentierten Fallback ersetzt.
- **Abgelöst**: Entscheidung gilt nicht mehr; die ablösende ADR nennt Grund und Nachfolger.

## Übersicht

| Nr. | Titel | Status |
|---|---|---|
| 0001 | [Lizenz GPL-3.0-or-later für alles Eigene](0001-lizenz-gpl-3.md) | Akzeptiert |
| 0002 | [Rust-Kern](0002-rust-kern.md) | Akzeptiert |
| 0003 | [Tauri v2 + React 19 + TypeScript (strict) + Vite als App-Shell](0003-app-shell-tauri.md) | Abgelöst durch 0017 |
| 0004 | [qpdf als PDF-Kompositions-Engine](0004-pdf-komposition-qpdf.md) | Akzeptiert |
| 0005 | [PDFium in Render-Worker-Prozessen](0005-rendering-pdfium-worker.md) | Akzeptiert |
| 0006 | [MuPDF nur als optionaler separater Worker-Prozess für Separationen](0006-separationen-mupdf-worker.md) | Akzeptiert |
| 0007 | [dockview für Docking-Layout](0007-docking-dockview.md) | Abgelöst durch 0017 |
| 0008 | [Fluent für Internationalisierung](0008-i18n-fluent.md) | Akzeptiert |
| 0009 | [Canvas2D und native Kacheln für die Bogenansicht](0009-canvas2d-native-kacheln.md) | Abgelöst durch 0017 |
| 0010 | [libzint für Barcodes](0010-barcodes-libzint.md) | Akzeptiert |
| 0011 | [Kein JDFLibJ, eigener (X)JDF-Serializer](0011-kein-jdflibj.md) | Akzeptiert |
| 0012 | [Keine Telemetrie](0012-keine-telemetrie.md) | Akzeptiert |
| 0013 | [GUI-Toolkit egui mit egui_dock](0013-gui-toolkit-egui.md) | Akzeptiert |
| 0014 | [Kein C/C++-PDF-Parser im Hauptprozess](0014-pdf-parser-nur-in-kindprozessen.md) | Akzeptiert |
| 0015 | [Session-RPC ohne festen Transport](0015-session-rpc-transportunabhaengig.md) | Akzeptiert |
| 0016 | [Regeln für bitidentische Ergebnisse](0016-determinismus-regeln.md) | Akzeptiert |
| 0017 | [Native Rust-Oberfläche ohne Web-Engine](0017-native-rust-oberflaeche.md) | Akzeptiert |
| 0018 | [Native Abhängigkeiten ohne CMake bauen](0018-native-abhaengigkeiten-ohne-cmake.md) | Akzeptiert |
| 0019 | [Worker-Protokoll im Crate `spork-ipc`](0019-worker-protokoll-spork-ipc.md) | Akzeptiert |
| 0020 | [Textformung mit `harfrust` statt `rustybuzz`](0020-textformung-harfrust.md) | Akzeptiert |
| 0021 | [Streaming-Ausgabe mit eigenem Seitenschreiber, Datenquellen in `spork-data`](0021-streaming-ausgabe-und-datenquellen.md) | Akzeptiert |
| 0022 | [CIP4-Schemas nur zur Testzeit holen](0022-cip4-schemas-nur-zur-testzeit.md) | Akzeptiert |
| 0023 | [Auftragsbericht ohne Typst](0023-auftragsbericht-ohne-typst.md) | Akzeptiert |
| 0024 | [Session-Client im Crate `spork-session`](0024-session-client-im-session-crate.md) | Akzeptiert |
