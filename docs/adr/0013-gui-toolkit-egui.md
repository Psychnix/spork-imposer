# ADR-0013: GUI-Toolkit egui mit egui_dock

## Status
Vorläufig. Bestätigung am Abnahmepunkt 1 mit den Werten echter Rechner (`spikes/PRUEFLISTE.md`).

## Datum
2026-12-06

## Kontext
ADR-0017 legt eine native Rust-Oberfläche fest und lässt das Toolkit offen. Kandidaten sind egui und Slint. Im Toolkit-Spike (M1) wurde in beiden derselbe Mini-Prototyp gebaut, auf einem gemeinsamen, toolkitfreien Kern (`spikes/spike-core`: Einheiten-Ausdrücke, Befehle, gemeinsame Session, Messung, Vorschaubilder über den Render-Worker):
- drei Panels „Seiten“, „Bogen“, „Inspector“;
- ein Bogen mit 64 Vorschaubildern aus `book-1024.pdf` als GPU-Texturen, mit Pan und Zoom;
- das Feld „Bundsteg“ mit Einheiten-Ausdruck und Fehlermeldung;
- eine Befehlspalette (`Strg+K`);
- ein zweites natives Fenster, dessen Zustand mit dem ersten gespiegelt wird;
- Thema hell/dunkel und UI-Skalierung 100–200 %.

Beide Prototypen nutzen die mitgelieferten Schriften Inter und JetBrains Mono (`resources/fonts/`), damit Darstellung und Bild-Snapshots auf allen Systemen gleich sind.

Die Spike-Programme `spike-egui` (`spikes/toolkit-egui`) und `spike-slint` (`spikes/toolkit-slint`) messen sich selbst (`--bench`) und zeigen die Werte im Inspector. Die CI baut sie je System als Paket (Job `spike`).

### Messwerte Linux
Gemessen in der Cloud-Umgebung unter Xvfb mit 1920 × 1080 und Mesa llvmpipe, also ohne Grafikkarte. Release-Build, 5 s Pan/Zoom-Fahrt. Läufe, während parallel gebaut wurde, sind nicht aufgenommen.

| Wert | egui 0.38 (wgpu, Vulkan/lavapipe) | Slint 1.19 (femtovg, OpenGL ES 3.2/llvmpipe) |
|---|---|---|
| Bilder pro Sekunde | 38,0–38,8 | 39,4–44,2 |
| Bildzeit Median / 95 % | 25–26 ms / 29–30 ms | 22–25 ms / 27–31 ms |
| Erstes Vorschaubild ab Programmstart | 205–300 ms | 163–239 ms |
| Skalierung 2,0 beim Start | 32,9 fps | 17,2 fps |

- „Erstes Vorschaubild“ ist der Zeitpunkt des ersten Bildes, das ein Vorschaubild zeigt. Bei egui ist es um höchstens ein Bild zu spät gestempelt. In beiden Programmen sind alle 64 Vorschaubilder schon geladen, bevor das erste Bild erscheint; die Zeit bestimmt der Fensteraufbau.
- Ohne Grafikkarte erreicht keiner der Kandidaten 50 fps. Die Werte gelten nur als Untergrenze. Entscheidend sind die Werte echter Rechner.

### Messwerte CI-Rechner
Gemessen im Job `spike` mit den Release-Paketen, 5 s Pan/Zoom-Fahrt, zweiter Lauf (2026-12-06, `c0e2e46`). Die Rechner sind virtuelle Maschinen: Linux und Windows ohne Grafikkarte, macOS mit paravirtueller GPU. Jedes Programm läuft dort zum ersten Mal. Zuerst läuft egui, danach Slint.

| CI-Rechner | Toolkit und Grafik | Erstes Bild | Worker bereit | Erstes Vorschaubild | fps |
|---|---|---|---|---|---|
| Linux | egui, Vulkan über lavapipe (CPU) | 442 ms | 249 ms | 500 ms | 42,0 |
| Linux | Slint, OpenGL ES über llvmpipe (CPU) | 513 ms | 27 ms | 585 ms | 59,9 |
| Windows | egui, DirectX 12 über WARP (CPU) | 595 ms | 589 ms | 789 ms | 21,8 |
| Windows | Slint | **startet nicht**: „The FemtoVG renderer requires an OpenGL 2.0 driver“ | | | |
| macOS Apple Silicon | egui, Metal | 2.265 ms | 2.098 ms | 3.580 ms | 58,4 |
| macOS Apple Silicon | Slint, OpenGL über Apples Software-Renderer | 2.746 ms | 891 ms | 4.794 ms | 10,7 |
| macOS Intel | egui, Metal | 5.295 ms | 6.873 ms | 7.325 ms | 56,2 |
| macOS Intel | Slint, OpenGL über Apples Software-Renderer | 5.889 ms | 753 ms | 10.612 ms | 1,1 |

- **Grafik:** Auf macOS erreicht egui über Metal 56–58 fps. Slint bekommt in der virtuellen Maschine kein OpenGL der GPU und fällt auf Software zurück. Unter Windows ohne Grafikkarte startet egui über WARP, Slint gar nicht. Das ist das Risiko aus der Tabelle unten (Grafik); es trifft virtuelle Maschinen und Fernzugriff ohne OpenGL-Treiber. Die Bildrate von egui über WARP schwankt stark (erster Lauf 2,3 fps, zweiter 21,8 fps).
- **Startzeit:** Unter macOS kostet der erste Start jeder neuen, unsignierten Binärdatei Sekunden. Das zeigt „Worker bereit“: Der Render-Worker braucht im zuerst gestarteten egui-Programm 2,1 s (Apple Silicon) bzw. 6,9 s (Intel), im danach gestarteten Slint-Programm nur 0,9 s bzw. 0,75 s. Das Fenster selbst steht unter macOS erst nach 2,3–5,9 s, bei beiden Toolkits. Unter Linux und Windows steht das erste Bild nach 0,4–0,6 s.
- Im Testjob, in dem dieselben Binärdateien schon gelaufen sind, ist der Render-Worker unter macOS nach 22 ms bereit (ADR-0005). Die langen Zeiten oben sind also Erststart-Kosten des Systems, kein Toolkit-Effekt. Signierte und notarisierte Pakete (M13) und echte Rechner zeigen die eigentlichen Werte.
- egui startet den Render-Worker im Spike erst nach dem Fensteraufbau, Slint davor. Die App startet den Worker vor dem Fenster, damit beide parallel laufen.

### Entscheidungstor (M1), Stand Linux und CI
| Kriterium | egui | Slint |
|---|---|---|
| 1. ≥ 50 fps auf allen Systemen | macOS-CI 56–58 fps erfüllt; Linux ohne GPU 38–42 fps, Windows-CI nur CPU-Emulation; offen für echte Rechner | macOS-CI 1–11 fps (Software-OpenGL); Linux ohne GPU 42–60 fps; Windows-CI startet nicht |
| 2. Erstes Vorschaubild ≤ 300 ms | Cloud-Umgebung erfüllt (205–300 ms); CI-Rechner 0,5–0,8 s (Linux, Windows) und 3,6–7,3 s (macOS, Erststart); offen für echte Rechner | Cloud-Umgebung erfüllt (163–239 ms); CI-Rechner 0,6 s (Linux) und 4,8–10,6 s (macOS) |
| 3. Zweites natives Fenster mit gespiegeltem Zustand | Linux (X11) erfüllt | Linux (X11) erfüllt |
| 4. qpdf ohne CMake, CI < 15 min | toolkitunabhängig; erfüllt auf allen drei Systemen, CI mit Cache 7 min 43 s (ADR-0018) | wie egui |
| 5. Bildschirmleser und Tastatur | Bedienhilfen-Baum geprüft: Panel-Titel, Feldname, Wert und Fehler vorhanden. Lücke: Trennbalken von `egui_dock` ohne Namen und ohne Tastaturbedienung | Bedienhilfen-Baum geprüft: Panel-Titel, Feldname, Wert und Fehler vorhanden. Lücke: Listeneinträge außerhalb des sichtbaren Bereichs fehlen im Baum |

Echte Bildschirmleser, Tastaturreihenfolge, Tote Tasten und IME ließen sich hier nicht prüfen (kein AT-SPI-Bus, keine Tastatursimulation). Diese Punkte prüfen Projektinhaber und Mac-Tester mit der Prüfliste.

### Unterschiede jenseits der Tor-Kriterien
| Thema | egui | Slint |
|---|---|---|
| Docking (7.3) | `egui_dock`: Reiter, Teilen, verschiebbare Trennbalken, schwebende Panels im Hauptfenster. Bis 7.3 fehlen Speichern des Layouts, Herauslösen in ein natives Fenster, Tastatur und Namen der Trennbalken; geschätzt 1–2 Wochen | Nicht vorhanden. Reiter, Ziehen und Ablegen, Teilungsbaum, schwebende Fenster und Speichern selbst bauen; geschätzt 4–6 Wochen |
| UI-Skalierung zur Laufzeit | wirkt sofort in beiden Fenstern | Darstellung skaliert, die Fenstergröße nicht; Inhalt wird abgeschnitten, eigene Logik nötig |
| Lizenz | MIT/Apache-2.0 (egui, eframe, egui_dock, egui_kittest) | GPL-3.0-only (oder kommerziell); die ausgelieferte App stünde faktisch unter GPL-3.0-only, die Option „or later“ (ADR-0001, offener Punkt 8) entfiele |
| Grafik | wgpu: Vulkan oder OpenGL (Linux), DirectX 12 (Windows), Metal (macOS) | femtovg: nur OpenGL; auf macOS veraltet, unter Windows auf einen OpenGL-Treiber angewiesen (Risiko bei virtuellen Maschinen und Fernzugriff). Ausweichen auf Skia brächte einen großen C++-Bau |
| Mehrere Fenster | ein wgpu-Gerät, Texturen werden geteilt | je Fenster ein GL-Kontext mit eigener Texturablage |
| Testschnittstelle | `egui_kittest`: öffentliche API, Abfragen über AccessKit-Rolle und -Name, Tastatur- und Bedienhilfen-Aktionen, Bild-Snapshot über wgpu (braucht einen Adapter; in der CI lavapipe) | `i-slint-backend-testing`: interne, versionsgenau gepinnte Crate; Bild-Snapshot über den Software-Renderer ohne GPU |
| Laufzeitabhängigkeiten Linux | nur libc, libm, libgcc_s; X11, Wayland, xkbcommon, Vulkan und GL werden zur Laufzeit geladen | zusätzlich fontconfig und FreeType (Bau braucht `libfontconfig1-dev`) |
| Programmgröße (Release, mit Inter) | 25,2 MB | 25,2 MB |

## Entscheidung
Die Desktop-App wird **vorläufig mit egui** gebaut:
- `eframe` mit dem Renderer **wgpu**, ohne die eingebauten Schriften. Inter und JetBrains Mono werden fest eingebunden.
- **`egui_dock`** für das Docking. Die Lücken bis 7.3 bauen wir selbst oder tragen sie in das Projekt zurück: Layout speichern, Panel in ein natives Fenster herauslösen, Trennbalken per Tastatur und mit Namen.
- **Mehrere Fenster** über eframe-Viewports (`show_viewport_deferred`) im selben Prozess. Alle Fenster teilen ein wgpu-Gerät und lesen dieselbe Session (ADR-0015).
- **Oberflächentests** über `egui_kittest` (Abfragen über den Bedienhilfen-Baum, Bild-Snapshots; 9.1).

Begründung: Bei den Tor-Kriterien liegen beide Kandidaten unter Linux gleichauf. Auf den CI-Rechnern für Windows und macOS liegt egui vorn: Slint startet unter Windows ohne OpenGL-Treiber nicht und fällt unter macOS auf Software zurück. Die übrigen offenen Punkte hängen an echten Rechnern. Bei den nachrangigen Kriterien liegt egui ebenfalls vorn:
- beim Aufwand fürs Docking;
- bei der Laufzeit-Skalierung;
- bei der Lizenz;
- beim Grafikunterbau auf Windows und macOS.

Der Design-Prototyp (7.12) entsteht deshalb in egui.

**Unterstützte Linux-Systeme (vorläufig, Eintrag in 1.5):**
- x86-64 mit glibc ab 2.35, z. B. Ubuntu 22.04, Debian 12, Fedora 36 oder neuer. Gebaut wird auf Ubuntu 24.04; neuere glibc-Symbole sind nur schwach gebunden und hindern den Start nicht.
- X11 oder Wayland, dazu libxkbcommon (unter X11 auch libxkbcommon-x11). Auf Desktop-Systemen ist sie vorhanden; fehlt sie, bricht der Start unter X11 ab.
- Vulkan oder OpenGL 3.3 bzw. OpenGL ES 3.0, z. B. über Mesa.

Die CI prüft die glibc-Untergrenze bei jedem Lauf (Job `spike`, „Minimum system versions“).

## Konsequenzen
- Barrierefreiheit (R24): AccessKit liefert Rollen, Namen und Werte. Eigene Zeichenflächen wie die Bogenansicht brauchen eigene Knoten, wie im Spike. Die Trennbalken von `egui_dock` sind ein bekannter Mangel und kommen in die Spec der Shell (M6b).
- egui zeichnet die Oberfläche in jedem Bild neu (Immediate Mode). Lange Listen, etwa 1.000 Seiten, müssen virtualisiert werden (nur sichtbare Zeilen erzeugen).
- egui kennt keine Schriftschnitte innerhalb einer Familie. Halbfett ist eine eigene Familie (Inter SemiBold).
- Die Schaltflächen von `egui_dock` haben englische Namen („Close tab“); sie werden über dessen Übersetzungen auf Fluent umgestellt.
- Bild-Snapshots brauchen einen wgpu-Adapter. Die CI installiert unter Linux Mesa lavapipe; unter Windows und macOS warnt eine Abweichung vorerst nur. Im Lauf `c0e2e46` stimmten alle Snapshots (beide Spikes und der Design-Prototyp) auf allen drei Systemen mit den Linux-Vorlagen überein; die mitgelieferten Schriften machen das möglich. Ab M7 werden Abweichungen deshalb auf allen Systemen zum Fehler.
- `spikes/toolkit-slint` bleibt bis zur Bestätigung im Repo und wird danach entfernt. Im Slint-Spike liest ein kleines `unsafe`-Modul die Kennung des OpenGL-Treibers; es entfällt mit dem Spike.

## Alternativen/Fallback
- **Slint:** wird gewählt, wenn egui auf echten Rechnern an Kriterium 1, 3 oder 5 scheitert und Slint dort besteht. Dann gilt: Lizenz der ausgelieferten App GPL-3.0-only (Entscheidung des Projektinhabers), Docking selbst bauen, Renderer-Frage (OpenGL, Skia oder Software) neu bewerten.
- Scheitern beide, entscheidet der Projektinhaber am Abnahmepunkt 1 über Abstriche (ADR-0017). Eine Web-Engine bleibt ausgeschlossen.

## Verweise
- [ADR-0017](0017-native-rust-oberflaeche.md), [ADR-0015](0015-session-rpc-transportunabhaengig.md), [ADR-0001](0001-lizenz-gpl-3.md)
- [01-anforderungen.md](../plan/01-anforderungen.md) (1.5)
- [07-ui-ux.md](../plan/07-ui-ux.md) (7.3, 7.9, 7.12)
- [09-qualitaet-ci-release.md](../plan/09-qualitaet-ci-release.md) (9.1)
- [10-meilensteine.md](../plan/10-meilensteine.md) (M1, Entscheidungstor)
- [12-risiken-glossar.md](../plan/12-risiken-glossar.md) (R24)
- `spikes/README.md`, `spikes/PRUEFLISTE.md`
