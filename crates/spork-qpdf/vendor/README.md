# Fremdquellen von spork-qpdf

Diese Quellen werden ohne CMake mit der `cc`-Crate gebaut (ADR-0018, `../build.rs`). Sie stammen unverändert aus den Release-Archiven der Projekte; übernommen ist nur, was der Bau braucht. Die Config-Header, die sonst CMake oder `configure` erzeugen, liegen von Hand gepflegt in `../config/`.

| Verzeichnis | Projekt | Version | Quelle | SHA-256 des Archivs | Lizenz |
|---|---|---|---|---|---|
| `qpdf/` | qpdf | 12.4.2 | https://github.com/qpdf/qpdf/releases/download/v12.4.2/qpdf-12.4.2.tar.gz | `8a58af5b6141319287c1883bec8bd1bd545b7567b7fc5e6ce5d25a1c85f36397` | Apache-2.0 (`qpdf/LICENSE.txt`, `qpdf/NOTICE.md`) |
| `zlib/` | zlib | 1.3.2 | https://github.com/madler/zlib/releases/download/v1.3.2/zlib-1.3.2.tar.gz | `bb329a0a2cd0274d05519d61c667c062e06990d72e125ee2dfa8de64f0119d16` | Zlib (`zlib/LICENSE`) |
| `libjpeg/` | IJG libjpeg | 9f | https://www.ijg.org/files/jpegsrc.v9f.tar.gz | `04705c110cb2469caa79fb71fba3d7bf834914706e9641a4589485c1f832565b` | IJG (Abschnitt „LEGAL ISSUES“ in `libjpeg/README`) |

- Die Prüfsumme von qpdf stimmt mit der signierten Liste `qpdf-12.4.2.sha256` des Releases überein.
- Die IJG-Lizenz verlangt in der Dokumentation den Satz „This software is based in part on the work of the Independent JPEG Group.“ Er gehört in die Drittsoftware-Hinweise (M13).
- `qpdf/libqpdf/CMakeLists.txt` wird nur gelesen: `build.rs` entnimmt ihm die Liste der Quelldateien. CMake selbst läuft nie.
- Alle zlib-Symbole bekommen beim Bau das Präfix `z_` (`Z_PREFIX`), damit eine zweite zlib im selben Programm nicht kollidiert.

## Aktualisieren
1. Neue Archive herunterladen, Prüfsummen mit den veröffentlichten Werten vergleichen.
2. Versionen und Prüfsummen in `import.sh` eintragen und das Skript mit den drei Archiven aufrufen.
3. `../config/qpdf/qpdf-config.h` gegen `qpdf/libqpdf/qpdf/qpdf-config.h.in` abgleichen, `../config/jconfig.h` gegen die Vorlage von libjpeg.
4. Bauen und testen auf allen drei Systemen (CI), dann diese Tabelle anpassen.
