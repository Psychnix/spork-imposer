# Fremdquellen von spork-barcode

Diese Quellen werden ohne CMake mit der `cc`-Crate gebaut (ADR-0018, ADR-0010, `../build.rs`). Sie stammen unverändert aus dem Release-Archiv des Projekts; übernommen ist nur, was der Bau braucht (`import.sh`). Es gibt keine Config-Header von Hand: `zint/backend/zintconfig.h` liegt im Archiv der Version 2.16.0 fertig vor (feste Versionsnummer, kein CMake-Template mehr).

| Verzeichnis | Projekt | Version | Quelle | SHA-256 des Archivs | Lizenz |
|---|---|---|---|---|---|
| `zint/` | libzint (Zint Barcode Generator, nur `backend/`) | 2.16.0 | https://sourceforge.net/projects/zint/files/zint/2.16.0/zint-2.16.0-src.tar.gz | `37e767afada2403bb9ae49b93a19eb0a9e944a0c278d9f23522746b3d08a3c4b` | BSD-3-Clause (`zint/LICENSE`, `zint/README`) |

- Die MD5-Summe des Archivs (`b7b48b11bfaa1a5eaad63837c6cbbce2`) stimmt mit dem Wert überein, den SourceForge für die Datei veröffentlicht.
- Die BSD-Lizenz verlangt den Copyright-Hinweis, die Bedingungen und den Haftungsausschluss auch in der Dokumentation von Binärverteilungen. Der Text von `zint/LICENSE` und der Kopf von `zint/backend/zint.h` gehören in die Drittsoftware-Hinweise (M13).
- Gebaut wird mit `ZINT_NO_PNG`; es gibt keinen Zugriff auf libpng oder andere Bibliotheken.

## Bewusst weggelassen

| Datei oder Verzeichnis | Grund |
|---|---|
| `backend/png.c`, `gif.c`, `bmp.c`, `pcx.c`, `tif.c`, `raster.c` (mit `bmp.h`, `pcx.h`, `tif.h`, `tif_lzw.h`) | Rasterbilder brauchen wir nicht. Spork übernimmt nur die Vektorelemente (Rechtecke, Kreise, Sechsecke) aus dem Speicherpuffer und zeichnet sie selbst als PDF-Pfade. Damit entfällt auch libpng. |
| `backend/raster_font.h`, `backend/fonts/` | Eingebettetes Schriftmaterial Dritter. Wir liefern keine Schriften mit, die Klartextzeile (Human Readable Text) bleibt aus. |
| `backend/svg.c`, `ps.c`, `emf.c`, `emf.h` | Dateiausgabe nicht nötig. |
| `backend/dllversion.c`, `libzint.rc`, `Makefile.mingw`, `CMakeLists.txt` | Windows-DLL-Bau und Build-Dateien. `build.rs` führt die Quellenliste von Hand (sortiert) und folgt `zint_*_SRCS` aus `backend/CMakeLists.txt` der Version 2.16.0 ohne `zint_OUTPUT_SRCS` außer `output.c` und `vector.c`. |
| `backend/tests/`, `backend/tools/` | Tests und Werkzeuge des Projekts. |
| alles außerhalb von `backend/` außer `LICENSE` und `README` | Frontends, Qt- und Tcl-Anbindungen, Dokumentation, Pakete. |

## Ersatzdatei für die Ausgabemodule

`../csrc/no_file_output.c` (eigener Code, GPL-3.0-or-later) liefert die Symbole, die `library.c` und `vector.c` aus den weggelassenen Modulen erwarten: `zint_plot_raster`, `zint_ps_plot`, `zint_svg_plot`, `zint_emf_plot`. Jede Ersatzfunktion trägt einen Fehlertext in `symbol->errtxt` ein und gibt `ZINT_ERROR_INVALID_OPTION` zurück. Die Prototypen entsprechen den Quellen. Die Dateien unter `zint/` bleiben byte-genau unverändert.

`../csrc/shim.c` ist die schmale C-Schnittstelle zu Rust (Kodieren, Vektorelemente auslesen); Rust spiegelt `struct zint_symbol` nicht.

## Vektormaßstab

Zints Vektorausgabe rechnet alle Längen mit dem doppelten Symbolmaßstab (`vector_scale` in `backend/vector.c`): Bei Maßstab 1 ist ein Modul 2 Einheiten breit. `src/lib.rs` teilt durch 2, damit 1,0 genau ein Modul (eine X-Dimension) ist.

## Aktualisieren
1. Neues Archiv herunterladen, Prüfsumme mit dem veröffentlichten Wert vergleichen.
2. Version und Prüfsumme in `import.sh` eintragen und das Skript mit dem Archiv aufrufen.
3. Quellenliste in `../build.rs` gegen `backend/CMakeLists.txt` abgleichen (neue Kodierer, geänderte Ausgabemodule). Linkt der Bau nicht, fehlende Ersatzsymbole in `../csrc/no_file_output.c` ergänzen.
4. Bauen und testen auf allen drei Systemen (CI), danach diese Tabelle anpassen.
