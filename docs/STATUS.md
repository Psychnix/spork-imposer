# STATUS

> Höchstens rund 3.000 Token. Älteres wandert nach `docs/status-archive/`. Nach jedem erledigten Aufgabenpunkt aktualisieren.

## Aktuell
- **Meilenstein:** M3 PDF-Ebene (Block A, **Opus**), begonnen 2026-12-07.
- **Gerade:** M3 ist umgesetzt und abgenommen (siehe unten); PR #3 wartet auf Review und Merge. M4 beginnt danach in einem eigenen PR. Nach M3 gibt es keinen Haltepunkt (10.7).
- **Abnahme M3 (2026-12-07):** QR-Orakel grün für 2-up, 4-up und 8-up mit allen Drehungen und den Fixtures mit `/Rotate` und `/UserUnit`; PDF/X-4-Strukturprüfungen grün; Export von `book-1024` (64 Bögen 16-up, 128 Ausgabeseiten) im Release-Build in 0,19 s mit 27 MiB Spitzenspeicher (Budget 60 s und 1,5 GB; Linux, Cloud-Umgebung). Der Fall mit 2-GB-Quellen kommt mit dem Nightly-Lauf (9.3).
- **M3 bisher:**
  - 2026-12-07 – **Quellanalyse (6.2):** qpdf-Scanner im Shim (Seitenrahmen, Farbräume, Sonderfarben, Schriften, Transparenz, Überdrucken, Anmerkungen, Ebenen, Ausgabebedingung, PDF/X-Kennung; gezählt wird, was die Inhaltsströme benutzen) plus Objektebene im Render-Worker (Inhaltsbereich, Bilder mit effektiver Auflösung). Ergebnis `SourceAnalysis` mit Quell-Prüfungen, Cache je SHA-256 in `spork-session`, Worker-Protokoll v2 mit Fortschritt und Passwort-Antwort. 1.024 Seiten in 0,2 s.
  - 2026-12-07 – **Bild-Eingang (6.1):** `spork_pdf::image::wrap_image` macht aus JPEG, PNG und TIFF eine Hüll-PDF in physischer Größe (Auflösung aus JFIF, EXIF, pHYs oder TIFF-Tags, sonst die einstellbare Ersatzauflösung, Vorgabe 300 dpi). JPEG bleibt Byte für Byte erhalten, Pixel und Farben werden nicht umgerechnet, ICC-Profile und Alpha (als Soft-Mask) werden übernommen.
    - Die Analyse erkennt Bilder am Dateianfang und prüft die Hüll-PDF wie jede PDF; Hash und Größe sind die der Bilddatei. Die Objektebene (ganze Seite, ein Bild mit seiner Auflösung) kommt ohne Render-Worker. `SourceMeta::image` hält Format, Pixel, Auflösung, Farbmodell, Alpha und ICC.
    - Neuer Hinweis `I_IMAGE_DPI_ASSUMED`, wenn das Bild keine Auflösung nennt. Ein gecachtes Ergebnis passt dann nur zur selben Ersatzauflösung (`fits_fallback_dpi`).
    - Die Ersatzauflösung steht je Quelle im Auftrag (`SourceDoc::fallback_dpi`), damit die Ausgabe nicht von späteren Einstellungen abhängt.
  - 2026-12-07 – **Komposition (6.4):** `spork_pdf::compose` schreibt die Ausgabedateien aus einem `ComposeRequest` (`spork-model`), den der Aufrufer mit Dateinamen, Seitenbeschriftungen und Pressendaten füllt.
    - Je Quellseite und Datei ein Form-XObject (`/BBox` = MediaBox oder CropBox), platziert mit Clip-Pfad und CTM. Erzeugter Anschnitt: Spiegeln und Strecken (äußerer Millimeter) als zusätzliche Platzierungen auf den acht Streifen; „Skalieren“ steckt schon in der CTM der Engine.
    - Boxen: MediaBox Papier oder Platte, TrimBox Bogen, Nutzenblock oder eigenes Rechteck, BleedBox aus den Clip-Pfaden; `UserUnit` ab 14.400 pt. Ausgabelage per Inhaltsmatrix, Duplex-Passerkorrektur zuletzt und nur auf den Inhalt.
    - PDF/X-Kennung nur, wenn alle platzierten Seiten passen (`pdfx_findings`, je Grund ein `W_PDFX_NOT_LABELED`); Ausgabebedingung aus dem ICC-Profil des Benutzers oder der ersten PDF/X-Ausgabebedingung der Quellen, abweichende Quellen ergeben `W_MIXED_OUTPUT_INTENTS`. Eine Ausgabebedingung für PDF/A macht keine PDF/X-Datei; reines PDF übernimmt sie, wenn keine für PDF/X da ist. Quell-Ebenen werden zusammengeführt, gleiche Namen nummeriert, Sichtbarkeit bleibt.
    - Info und XMP (Titel, Producer, Datum aus dem Render-Kontext, IDs aus dem Hash des Auftrags), Seitenbeschriftungen, Objekt-Streams und Linearisierung wählbar. Gleicher Auftrag, gleiche Bytes.
    - Alle Dateien eines Auftrags entstehen erst neben dem Ziel und ersetzen es zusammen; scheitert ein Schritt, kommen die alten Dateien zurück. Abbruch und Fehler hinterlassen nichts. Konflikte: überschreiben, nummerieren (`name-2.pdf`) oder fragen; zwei Schreibweisen derselben Datei gelten als eine. Quellen, Dateien von Bild- und PDF-Marken und das ICC-Profil der Ausgabebedingung werden nie überschrieben.
    - Ausgabeplaner `spork_engine::output`: Bogenfolge, Aufteilung (eine Datei, je Layout, je Bogen, je Seite, je n Bögen, Vorder- und Rückseiten getrennt), Ausgabelage, Drehung der Rückseite aus der Wendeart der Presse.
    - Neue Ausgabeoptionen im Modell. Sie werden nur geschrieben, wenn sie vom Standard abweichen; so bleiben die v1-Dateien kanonisch und brauchen keine neue Version.
    - Render-Tests mit PDFium: Anschnittrahmen sichtbar, Spiegel- und Streck-Anschnitt füllen die Streifen.
    - Offen: Falzlinien in der Ausgabe, „je Falzbogen absteigend“ (braucht Falzbögen, M4), Ausgabelage mit freiem Winkel, getrennte variable Daten (5.17, M5).
  - 2026-12-07 – **Marken (6.4 Punkte 5 und 6):** `spork_pdf::marks` zeichnet die Marken der Bogenseite unter und über die Seiten: Pfade (Kontur, Füllung, Strichelung), Text, Barcodes als Module, Bild- und PDF-Marken als Form-XObject. Farben: Registerfarbe als `Separation /All`, Sonderfarben mit CMYK-Alternative, Prozessfarben, Tönung, Weiß. Überdrucken je Marke per ExtGState, Freistellrand als weiße Fläche ohne Überdrucken.
    - Text (`spork_pdf::fonts`): Schreibrichtung nach dem Unicode-Bidi-Algorithmus, Textformung mit `harfrust`, Schriftdaten mit `skrifa`, Ersatzschriften Inter, Noto Sans Arabic und Noto Sans Hebrew (OFL, neu in `resources/fonts`), danach installierte Schriften (`fontdb`). Schriften mit Einbettungsverbot fallen weg, ebenso System-Schriften, die nur Platzhalter zeichnen. Zeichen aus den Unicode-Bereichen für private Nutzung kommen nur aus der gewählten Schrift. Einbettung als Teilmenge (`subsetter`), Type0 mit `ToUnicode`; Text bleibt durchsuchbar.
    - Ebenen: „Spork – Marken“ mit Unterebenen je Markenebene (`marks_layer`); Schnittlinien auf Wunsch (`ComposeRequest::cut_layer`) auf „Spork – Schnitt“ als ISO-19593-1-Schritt „Cutting“ in der Sonderfarbe `CutContour`.
    - Neue Meldungen `W_FONT_SUBSTITUTED` und `W_GLYPH_MISSING`. Marken mit einer Ausgabebedingung, die nicht CMYK ist, verhindern die PDF/X-Kennung; PDF/X-1a verlangt eine Ausgabebedingung in CMYK oder Grau. Ebenen von PDF-Marken werden wie Quell-Ebenen übernommen, Sichtbarkeit bleibt. Erzeugte Ebenen heben die Ausgabe auf mindestens PDF 1.5. Bild- und PDF-Marken gehen in die PDF/X-Prüfung ein (Befund an der Marke). Unter PDF/X-1a gibt es keine Ebenen: Marken sind dort normaler Inhalt, Schnittlinien und Quellen mit Ebenen verhindern die Kennung.
    - Tests: Struktur (Teilmengen, Farben, Ebenen, gleiche Bytes) und Render mit PDFium (Registerfarbe, Freistellrand, Text).
  - 2026-12-07 – **Ausgabe im PDF-Worker:** Protokoll v3 mit `Compose`; `spork_session::compose_in_worker` liefert Fortschritt, „Dateien vorhanden“, Passwortbedarf je Quelle und Abbruch. Abbrechen schließt die Standardeingabe des Workers; er hört nach der nächsten Seite auf und hinterlässt keine Datei (Nachtrag zu ADR-0019). Seit Protokoll v4 fragt der Worker vor dem Ersetzen der Ziele mit dem letzten Fortschritt nach und wartet auf die Antwort; auch ein Abbruch in diesem Moment lässt vorhandene Ziele unverändert. Die PDF/X-Voraussetzungen prüft `spork_model::compose::pdfx_findings` ohne Worker.
    - Test „Quelle ersetzbar bei offenem Auftrag“: Nach Analyse und Ausgabe hält der PDF-Worker keine Datei; der Render-Worker hält Dokumente offen, lässt sie aber ersetzen und löschen. Läuft in der CI auf allen Systemen, entscheidend unter Windows.
  - 2026-12-07 – **Test-Infrastruktur (9.1):**
    - QR-Orakel (`crates/spork-render-worker/tests/qr_oracle.rs`): Die Ausgabe wird mit PDFium gerendert, rxing liest den QR-Code jedes Nutzens an der erwarteten Stelle. Geprüft werden Seite, Drehung (Suchmuster an den drei erwarteten Ecken), Spiegelung und der sichtbare Anschnitt (1 mm außen Anschnittrahmen, 1 mm innen weiß). Grün für 2-up mit Rückseite, 4-up in allen vier Drehungen, 8-up Kopf an Kopf mit CropBox, 8-up aus zwei Quellen auf zwei Bögen sowie die Fixtures mit `/Rotate` und `/UserUnit`. Eine Gegenprobe zeigt, dass das Orakel falsche Seiten, Drehungen und Lagen meldet.
    - Die Bögen baut der Test so, wie es die Engine in M4 tun wird (Endformat in den Nutzen, gedreht, Clip auf den Anschnitt). Das Manifest der Fixtures nennt dafür Lage und Modulzahl des QR-Codes.
    - Struktur-Prüfungen über das Objektgeflecht aus qpdfs JSON (`Analyzer::structure_json`): Jede Ausgabe besteht `qpdf --check`, hat eine Dokument-ID und verschachtelte Rahmen. PDF/X-4-Ausgaben haben außerdem Kennung in Info und XMP, `/Trapped`, genau eine Ausgabebedingung `GTS_PDFX` mit eingebettetem Profil, eingebettete Schriften, höchstens PDF 1.6 und kein JavaScript.
    - Die CI erzeugt die Fixtures vor den Tests; fehlen sie dort, schlägt das Orakel fehl (`SPORK_REQUIRE_FIXTURES`).
    - Render-Vergleich (`tests/diff`): gerenderte Seiten gegen Referenzbilder in `crates/spork-render-worker/tests/snapshots/`, mittleres SSIM über 8×8-Blöcke mindestens 0,98 und höchstens 0,2 % stark abweichende Pixel. Gleiche Regel wie bei den Oberflächen-Snapshots (`SPORK_SNAPSHOTS`: Linux streng, sonst Warnung; `update` schreibt neu). Selbsttest: Rauschen an Kanten besteht, ein verschobenes oder umgefärbtes Objekt nicht.
    - Messung `measure_export_book_1024` (spork-cli, ignoriert) läuft über den PDF-Worker wie in der App und meldet Zeit und Spitzenspeicher des Workers; der Messschritt der CI zeigt sie in der Zusammenfassung.

## Erledigt
Einzelheiten zu M0 und M1: `docs/status-archive/2026-12-m0-m1.md`, zu M2: `docs/status-archive/2026-12-m2.md`.
- 2026-12-05 – **M0:** Anforderungen und Masterplan, Aufteilung in `docs/plan/`, ADR 0001–0012; Review 1 (Fable) mit ADR 0014–0016, Kapitel 07b und Abschnitt 10.7.
- 2026-12-06 – **Oberfläche nativ in Rust** (ADR-0017). Unterstützte Systeme: Windows 10 22H2 und 11, macOS ab 13 (ADR-0005), Linux mit glibc ab 2.35, X11 oder Wayland.
- 2026-12-07 – **M1 abgeschlossen (Abnahmepunkt 1):**
  - qpdf, zlib, libjpeg und libzint bauen ohne CMake auf allen drei Systemen (ADR-0018); die Spike-PDF mit Anschnitt und QR ist überall bytegleich.
  - PDF- und Render-Worker laufen als Kindprozesse (ADR-0014, ADR-0019); PDFium chromium/8179; Fixtures mit 1.024 Seiten; CI auf drei Systemen, mit Cache unter 8 min.
  - Toolkit egui (ADR-0013); das erste Vorschaubild in unter 300 ms ist Aufgabe für M7.
  - DirectX 12 gegen Vulkan gemessen (Projektinhaber, Windows 10, GTX 1060): bei warmem Start gleich schnell, erstes Vorschaubild nach 417–422 ms. Unter Windows wird DirectX 12 fest eingestellt (robuster, wie in der CI). Engpässe für M7: Fensteraufbau rund 400 ms, Render-Worker rund 350 ms (ADR-0013).
  - Design-Prototyp gebaut; die Gestaltungsvorschläge des Projektinhabers gelten als Rückmeldung und stehen als U1–U11 in `docs/specs/ui-vorschlaege.md` (Neutrales Pult, zehn Akzentfarben, Ausweichpaare für Statusfarben). Standard-Akzentfarbe Hellblau (Dunkel) und Dunkelblau (Hell) bestätigt.
  - PR #1 gemergt; Ruleset für `main` aktiv.
- 2026-12-07 – **M2 abgeschlossen:** Geometrie, Ausdrücke, Datenmodell mit Schema und Migration, Bibliothek mit eingebauten Daten v1, Fluent-Texte DE/EN, Session mit Undo, Transaktionen und Sperrdatei. PR #2 nach 13 Review-Korrekturen gemergt.
- 2026-12-07 – **CachyOS in der CI** (Wunsch des Projektinhabers): Testjob `Test (cachyos)` im Container `cachyos/cachyos-v3`, seine Spike-PDFs gehen in den Byte-Vergleich ein (1.5, 9.5). Erster Lauf grün: GCC 16.2.1, 101 Tests, Spike-PDFs bytegleich mit den drei anderen Systemen. Ubuntu bleibt Referenz und Bausystem.

## Abweichungen vom Plan
- Fable war nicht eingeplant. Das Review lief auf ausdrücklichen Wunsch des Projektinhabers; die Modellregel in 10.5 ist entsprechend ergänzt.
- Oberfläche nativ in Rust statt Tauri + React (Entscheidung des Projektinhabers, ADR-0017), Toolkit egui (ADR-0013); M1 wuchs dadurch von L auf XL.
- Native Abhängigkeiten (qpdf, zlib, libjpeg, libzint) werden mit der `cc`-Crate statt über CMake gebaut; libjpeg (IJG) ersetzt libjpeg-turbo (ADR-0018).
- `SECURITY.md` aus M13 (Kap. 11) vorgezogen, weil das Repo schon öffentlich ist.
- Linux-AppImage des Testpakets aus `release.yml` (M13) vorgezogen: Jeder CI-Lauf baut es im Job „spike“ (Wunsch des Projektinhabers, damit Linux-Tester schneller testen; 9.5). Dafür gibt es den neuen Ordner `packaging/linux/`, den 3.2 noch nicht vorsieht.
- macOS ab 13 statt ab 11 (1.5), weil die vorgebauten PDFium-Binaries macOS 13 verlangen (ADR-0005, Entscheidung des Projektinhabers).
- Textformung mit `harfrust` statt `rustybuzz`, weil `rustybuzz` nicht mehr gepflegt wird (RUSTSEC-2026-0206; 6.4 Punkt 5, ADR-0020).
- Toolkit-Spike in `spikes/` (je Kandidat ein Crate plus gemeinsamer Kern) statt je einer Crate `spork-app` pro Kandidat: So bleibt `app/` frei für die gewählte App, und beide Kandidaten nutzen dieselbe Logik und Messung.

## Offene Punkte

Später:
- Bedeutung von Ankern, Versätzen und Beschnittmarken festlegen (Engine, M4) und danach die Position der eingebauten Marken prüfen; Variablen der Infozeile gegen den Render-Kontext prüfen.
- Namen eingebauter Presets übersetzbar machen (heute Deutsch) – spätestens M13.
- Bildschirmleser, Tastatur, Tote Tasten und IME auf echten Rechnern mit `spike-egui` und dem Design-Prototyp (Prüfliste Schritte 9–18) – vor der Shell-Spec in M6b.
- Nr. 8: „GPL-3.0 oder später“ bestätigen (vor dem ersten öffentlichen Release).
- Nr. 9: echte, anonymisierte Testaufträge für Abnahmepunkt 2 (vor M5).
- Nr. 10: Zielumgebung für Hotfolder (vor M12).
- Apple-Developer-Account, SignPath-Antrag (vor M13); Beta-Tester (vor M15); Pictogramm-Lizenz (M13); juristische Kurzprüfung des AGPL-Workers (vor M15).

Die vollständige Liste steht in `docs/plan/12-risiken-glossar.md` Abschnitt 12.2.
