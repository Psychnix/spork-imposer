# Architecture Decision Records (ADR)

This directory records the architecture decisions of the project: one short file per decision with context, decision, consequences and fallback. The first decisions come from the ADR candidates in [`../plan/03-architektur.md`](../plan/03-architektur.md) (section 3.1). New ADRs are written in English ([ADR-0025](0025-documentation-in-english.md)), start from the [template](0000-vorlage.md) and are numbered consecutively. ADRs 0001–0024 are still in German and are translated step by step.

## Status values

- **Accepted**: the decision applies.
- **Provisional – confirmation or fallback in the M1 tech spike (decision gate)**: the decision applies until the M1 tech spike, where it is confirmed or replaced by the documented fallback.
- **Superseded**: the decision no longer applies; the superseding ADR gives the reason and the successor.

## Overview

| No. | Title | Status |
|---|---|---|
| 0001 | [GPL-3.0-or-later for all own code](0001-lizenz-gpl-3.md) | Accepted |
| 0002 | [Rust core](0002-rust-kern.md) | Accepted |
| 0003 | [Tauri v2 + React 19 + TypeScript (strict) + Vite as app shell](0003-app-shell-tauri.md) | Superseded by 0017 |
| 0004 | [qpdf as PDF composition engine](0004-pdf-komposition-qpdf.md) | Accepted |
| 0005 | [PDFium in render worker processes](0005-rendering-pdfium-worker.md) | Accepted |
| 0006 | [MuPDF only as an optional separate worker process for separations](0006-separationen-mupdf-worker.md) | Accepted |
| 0007 | [dockview for the docking layout](0007-docking-dockview.md) | Superseded by 0017 |
| 0008 | [Fluent for internationalisation](0008-i18n-fluent.md) | Accepted |
| 0009 | [Canvas2D and native tiles for the sheet view](0009-canvas2d-native-kacheln.md) | Superseded by 0017 |
| 0010 | [libzint for barcodes](0010-barcodes-libzint.md) | Accepted |
| 0011 | [No JDFLibJ, own (X)JDF serializer](0011-kein-jdflibj.md) | Accepted |
| 0012 | [No telemetry](0012-keine-telemetrie.md) | Accepted |
| 0013 | [GUI toolkit egui with egui_dock](0013-gui-toolkit-egui.md) | Accepted |
| 0014 | [No C/C++ PDF parser in the main process](0014-pdf-parser-nur-in-kindprozessen.md) | Accepted |
| 0015 | [Session RPC without a fixed transport](0015-session-rpc-transportunabhaengig.md) | Accepted |
| 0016 | [Rules for bit-identical results](0016-determinismus-regeln.md) | Accepted |
| 0017 | [Native Rust user interface without a web engine](0017-native-rust-oberflaeche.md) | Accepted |
| 0018 | [Build native dependencies without CMake](0018-native-abhaengigkeiten-ohne-cmake.md) | Accepted |
| 0019 | [Worker protocol in the crate `spork-ipc`](0019-worker-protokoll-spork-ipc.md) | Accepted |
| 0020 | [Text shaping with `harfrust` instead of `rustybuzz`](0020-textformung-harfrust.md) | Accepted |
| 0021 | [Streaming output with an own page writer, data sources in `spork-data`](0021-streaming-ausgabe-und-datenquellen.md) | Accepted |
| 0022 | [Fetch the CIP4 schemas only at test time](0022-cip4-schemas-nur-zur-testzeit.md) | Accepted |
| 0023 | [Job report without Typst](0023-auftragsbericht-ohne-typst.md) | Accepted |
| 0024 | [Session client in the crate `spork-session`](0024-session-client-im-session-crate.md) | Accepted |
| 0025 | [Documentation in English, user interface in German and English](0025-documentation-in-english.md) | Accepted |
| 0026 | [CI scope per event](0026-ci-scope-per-event.md) | Accepted |
| 0027 | [System file dialogs with `rfd`](0027-system-file-dialogs-with-rfd.md) | Accepted |
| 0028 | [3D fold preview projected on the CPU into egui meshes](0028-fold-preview-on-the-cpu.md) | Accepted |
| 0029 | [Webhooks of the hotfolder with `ureq` and `rustls` on `ring`](0029-webhooks-with-ureq-and-rustls.md) | Accepted |
| 0030 | [IPC of the hotfolder service with std sockets and Win32 pipes, `ctrlc` and `tracing-subscriber`](0030-hotfolder-ipc-and-service-process.md) | Accepted |
