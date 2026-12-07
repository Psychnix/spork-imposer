# ADR-0018: Native Abhängigkeiten ohne CMake bauen

## Status
Akzeptiert (Entscheidungstor M1, Kriterium 4, 2026-12-06).

## Datum
2026-12-06

## Kontext
Der Plan sah vor, qpdf, zlib, libjpeg-turbo und libzint als Quellen mitzuliefern und über die `cmake`-Crate statisch zu bauen (3.6). Das hätte CMake auf allen Entwicklungsrechnern, in der Cloud-Umgebung und auf allen CI-Runnern vorausgesetzt. Dazu kommen CMake-eigene Eigenheiten je System (Generatoren, MSVC-Laufzeit, Deployment-Target unter macOS).

Die Crate `qpdf-sys` (MIT/Apache-2.0) zeigt einen anderen Weg: Ihr `vendored`-Build legt die Quellen von qpdf, zlib und IJG libjpeg in die Crate, pflegt die Config-Header von Hand und baut alles mit der `cc`-Crate.

Probebau am 2026-12-06 in der Cloud-Umgebung (Linux x86-64, 4 Kerne): `qpdf-sys` 0.3.8 mit qpdf 12.4.2, zlib 1.3.1.1 und IJG libjpeg 9f baut ohne CMake in 53 s (Release). Ein Testprogramm schreibt damit ein gültiges PDF.

## Entscheidung
- Die Quellen von **qpdf**, **zlib**, **libjpeg (IJG)** und **libzint** liegen im Repo, je mit Version, Herkunft, Prüfsumme und Lizenz in einer Liste neben den Quellen.
- Gebaut wird mit der **`cc`-Crate**; der C++-Shim von `spork-qpdf` mit **`cxx-build`** (ADR-0004). Es gibt keinen Aufruf von CMake, Autotools oder `bindgen`.
- Die Config-Header (`qpdf-config.h`, `jconfig.h`) pflegen wir selbst, je Ziel wo nötig.
- **libjpeg (IJG)** ersetzt libjpeg-turbo: qpdf braucht JPEG nur zum De- und Neukodieren von DCT-Streams, und Spork kodiert keine Bilddaten neu. libjpeg-turbo wäre ohne SIMD ebenfalls mit `cc` baubar, bräuchte aber mehr selbst gepflegte Header, ohne dass sein Tempo hier etwas bringt.
- `qpdf-sys` selbst wird nicht eingebunden: Sie bindet nur die C-Schnittstelle (ADR-0004), zieht `bindgen` als Build-Abhängigkeit nach und gibt ihre Include-Pfade nicht an andere Crates weiter. Ihre Dateilisten und Compiler-Flags dienen als Vorlage, mit Herkunftsangabe (3.7).

## Konsequenzen
- Entwicklungsumgebung und CI brauchen nur einen C/C++-Compiler (GCC/Clang bzw. MSVC). CMake fällt aus den Voraussetzungen.
- Ein Update von qpdf heißt: Quellen tauschen, Dateiliste und Config-Header gegen den CMake-Stand von qpdf abgleichen. Das wird in der Liste neben den Quellen beschrieben.
- Offen für M1: Config-Header für Windows (MSVC, `/std:c++20 /EHsc`) und macOS (Deployment-Target 11.0, inzwischen 13.0) in der CI bestätigen; Dateien über 2 GB (Unix über 64-Bit-`long`, MSVC über `_fseeki64`, MinGW wird nicht unterstützt); zlib nur einmal im Binary; libzint ohne PNG-Ausgabe mit `cc`.
- Die IJG-Lizenz (freizügig, GPL-kompatibel, verlangt eine Nennung in der Dokumentation) kommt auf die Erlaubnisliste in `deny.toml` und in die Drittsoftware-Hinweise (9.5, Kap. 11).

## Ergebnis Tech-Spike M1 (2026-12-06)
- qpdf, zlib, IJG libjpeg und libzint bauen mit `cc` bzw. `cxx-build` auf Linux (GCC), Windows (MSVC) und macOS (Apple Clang, Deployment-Target 11.0, seit Abnahmepunkt 1 13.0 nach ADR-0005); die Tests laufen auf allen drei Systemen grün. Die selbst gepflegten Config-Header reichen dafür.
- zlib steckt genau einmal in der CLI, mit dem Präfix `z_` (`Z_PREFIX`), und kann so nicht mit einer anderen zlib kollidieren. libzint baut ohne PNG-Ausgabe.
- CI-Dauer des ganzen Laufs: mit Cache 7 min 43 s (Windows-Testjob 6 min 56 s), unter 15 Minuten. Ohne Cache braucht der Windows-Testjob 34 min, davon 12 min Clippy und 16 min Build des ganzen Workspace; dafür steht dessen Zeitlimit auf 60 Minuten.
- Noch nicht geprüft: Dateien über 2 GB. Das kommt mit den großen Fixtures in M3 (PDF-Ebene).

## Alternativen/Fallback
- **CMake über die `cmake`-Crate** (bisheriger Plan), falls ein Baustein mit `cc` nicht sauber baut. CMake ist dann nur für diesen Baustein nötig.
- Scheitert der qpdf-Build ganz, gilt der Fallback aus ADR-0004 (lopdf).

## Verweise
- [ADR-0004](0004-pdf-komposition-qpdf.md), [ADR-0010](0010-barcodes-libzint.md)
- [03-architektur.md](../plan/03-architektur.md) (3.1, 3.2, 3.6)
- [09-qualitaet-ci-release.md](../plan/09-qualitaet-ci-release.md) (9.5)
- [10-meilensteine.md](../plan/10-meilensteine.md) (M1)
- [12-risiken-glossar.md](../plan/12-risiken-glossar.md) (R1)
