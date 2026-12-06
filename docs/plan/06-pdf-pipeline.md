# 06 – PDF-Pipeline (Import, Analyse, Rendering, Komposition, Ausgabe)

> Modell: **Opus** (M3; Separationen in M14). Grundregel: **niemals rastern, niemals Farben konvertieren, niemals Quellinhalte verändern** – Quellseiten werden als Form-XObjects unverändert platziert.

## 6.1 Eingabeformate
| Format | 1.0 | Umsetzung |
|---|---|---|
| PDF 1.0–2.0 (auch beschädigt, Reparatur via qpdf) | ✓ | qpdf öffnen; Passwort-Dialog für verschlüsselte Dateien (Benutzer-PW); Owner-PW-only-Dateien öffnen mit Hinweis |
| Rasterbilder JPEG, PNG, TIFF (inkl. CMYK und 16 bit) | ✓ | Eigene Einbettung als Image-XObject in eine generierte 1-Seiten-PDF (Größe aus DPI-Metadaten, Fallback 300 dpi, einstellbar); JPEG roh (DCTDecode), TIFF/PNG über `image`/`tiff`-Crates, CMYK-JPEG mit Adobe-Inversion korrekt |
| Weitere Rasterformate (u. a. GIF, BMP, WebP, TGA, PSD, PCX, PICT) | 1.x | GIF, BMP, WebP und TGA über die `image`-Crate, PSD, PCX und PICT über Zusatz-Decoder; für Altdaten aus Archiven und Kundenbeständen, niedrige Priorität |
| PostScript/EPS | 2.x | optional via externem Ghostscript (Konvertierung zu PDF) |
- **Drag & Drop** von Dateien/Ordnern; mehrere Dateien gleichzeitig; Reihenfolge natürlich sortiert. **Import-Ziel:** an den aktiven Teil anhängen | vor der ausgewählten Seite einfügen | als neuen Teil anlegen | vorhandene Seiten ersetzen.

## 6.2 Analyse (`spork-pdf::analyze`, Ergebnis gecacht pro Datei-Hash)
- **Struktur (qpdf):** Seitenzahl, Boxen inkl. geerbter Attribute, Rotate, UserUnit, PDF-Version, Verschlüsselung, OutputIntents (+ ICC-Beschreibung), PDF/X-Kennung (`GTS_PDFXVersion`), OCGs, Annotationen (Typen, Druck-Flag), Transparenzgruppen der Seiten (`/Group`), benutzte Farbräume je Seite (Device*, ICCBased, Separation-Namen, DeviceN-Farbmittel inkl. Alternate-Raum), Schriften (Name, Typ, eingebettet, Subset), Überdrucken-Nutzung (`OP/op/OPM` in ExtGState).
- **Objektebene (PDFium-Worker):** Bild-Objekte mit effektiver Auflösung (ppi) über Seitenobjekt-API, Inhaltsbereich (Bounding-Box aller Objekte) → „Inhalt reicht in Anschnitt?“, leere Seiten erkennen (Vakat-Erkennung).
- **Ergebnis:** `SourceMeta` (für Engine), `PreflightReport` (für Issues-Panel), Sonderfarbliste (für Farbkontrollstreifen + Bogenbeschriftung `{colors}`).
- **Abgrenzung:** Kein Voll-Preflight. Die Prüfungen sind auf Ausschießen bezogen + Basis-Checks (Auflösung, RGB, Schriften, Transparenz bei X-1a, Sonderfarb-Namenskonflikte). Erweiterbar über Regelprofile (2.x).
- **1.x – Sonderfarben-Alias:** Gleich gemeinte Farben mit verschiedenen Namen (`PANTONE 185 C` und `Pantone 185C`) beim Kopieren zusammenführen oder umbenennen. Geändert werden nur die Farbraum-Objekte, nie der Seiteninhalt.

## 6.3 Rendering (`spork-render`)
- **PDFium-Worker** rendern: Thumbnails (LOD), Kacheln, Ausgabevorschau (gerenderte Bogen aus In-Memory-Komposition), Analyse-Hilfen (Randpixel für Anschnitt-Check).
- **Renderoptionen:** Annotationen aus, Druckmodus, optional Überdrucken simulieren (nur MuPDF-Worker), Hintergrund weiß, Glättung an.
- **Separationen (M14, optional):** MuPDF-Worker liefert je Farbauszug Graustufen-Kacheln + Farbauftrag am Cursor + TAC-Heatmap + CIP3-Vorschaubilder (50.8 dpi je Separation).
- **Farbe in der Vorschau – nicht farbverbindlich:** PDFium rechnet DeviceCMYK mit einer festen Näherung nach RGB, ohne ICC-Profil und ohne Output-Intent (am Quelltext nachgeprüft). Überdrucken simuliert es nach allem, was wir fanden, nicht. Überdruckende Objekte und Sonderfarben können deshalb anders aussehen als im Druck. Die Ausgabevorschau trägt dazu einen festen Hinweis. Der optionale Separations-Worker (M14) liefert eine farbgemanagte Ansicht mit Überdrucken-Simulation. Marken-Farben im Canvas sind feste RGB-Näherungen.
- **Dateien nie sperren:** Worker öffnen Quelldateien nur für die Dauer einer Operation oder mit Freigabe zum Überschreiben und Löschen (Windows: `FILE_SHARE_DELETE`). Ein Kunde kann eine PDF ersetzen, während der Auftrag offen ist. Ein Test auf Windows ist Pflicht.
- **Grenzen:** Zeit- und Speicherlimit je Kachel. Wird es überschritten, erscheint ein Platzhalter mit Meldung statt eines Hängers.

## 6.4 Komposition (`spork-pdf::compose`, auf `spork-qpdf`)
**Pro Ausgabedatei:**
1. Neues QPDF-Dokument, PDF-Version = max(Quellen, Zielprofil). Ausgabe-Typ je Profil: PDF 1.6/1.7 (Standard), PDF/X-4 (Standard für Druck), PDF/X-1a (nur wenn Quellen ohne Transparenz/ICC-RGB – sonst Fehler mit Erklärung), PDF/X-6 (2.x). **PDF/X-Kennung nur bei erfüllten Voraussetzungen:** Wir konvertieren nichts. Die Kennung setzt voraus, dass alle Quellen passen: Schriften eingebettet, keine Verschlüsselung, ein gemeinsamer Output-Intent, passende Farbräume, für X-1a keine Transparenz. Sonst entsteht eine normale PDF mit der Meldung `W_PDFX_NOT_LABELED` und der Liste der Gründe. Einen freien PDF/X-Validator gibt es nicht; unsere Strukturprüfung ersetzt keinen vollständigen PDF/X-Preflight (Release-Checkliste 9.7).
2. **Quellseite → Form-XObject** (einmal je Quellseite & Ausgabedatei, dann beliebig oft platziert): `copyForeignObject` + `getFormXObjectForPage(handle_transformations = false)`.
   - **Achtung, nachgemessen am 2026-12-05 mit qpdf 12.4:** qpdf setzt `/BBox` auf die **TrimBox**. Der Anschnitt wäre damit abgeschnitten. Der Shim überschreibt `/BBox` deshalb immer mit der MediaBox (oder der CropBox, wenn „auf CropBox beschneiden“ gewählt ist). Das eigentliche Beschneiden macht der Clip-Pfad der Platzierung.
   - `/Matrix` bleibt neutral; Rotate und UserUnit gehen in unsere CTM. qpdfs eigene Matrix rechnet relativ zur TrimBox und passt nicht zu unserem Modell.
   - Pflichttest: Fixture mit farbigem Anschnittrahmen; der Rahmen muss in der Ausgabe sichtbar sein.
   - Die fertige Rust-Crate `qpdf` kennt diese Funktion nicht (sie bindet nur die C-Schnittstelle). Der eigene C++-Shim aus ADR-004 ist also nötig; ihr `vendored`-Build dient als Vorlage für unseren.
   - `/Group` (Transparenzgruppe) der Seite wird übernommen. Druckbare Annotationen werden vorher geflattet (Option), sonst verworfen: Annotationen sind Bildschirm-Kommentare, kein Druckinhalt.
3. **Platzierung:** Content-Stream je Bogenseite: `q <Clip-Pfad> W n <CTM> cm /Fx Do Q` je `Placement` in Z-Reihenfolge (Marken unter dem Seiteninhalt, `stacking: BelowContent`, davor; alle übrigen danach).
4. **Anschnitt-Erzeugung (Spiegeln):** zusätzliche Platzierungen derselben Form mit Spiegel-CTM, geclippt auf Kanten-/Eckstreifen.
5. **Marken:** eigener Content-Stream-Builder → Vektorpfade (Strecken, Polygone, Kreise und Bézier-Kurven als Grundlage aller Markenformen; Barcode-Module von libzint), Text (Shaping mit `rustybuzz` für Kerning, Ligaturen und Rechts-nach-links; Schriften aus den mitgelieferten OFL-Schriften oder Systemschriften über `fontdb`; Ersatzschrift-Kette mit Noto für fehlende Zeichen; Einbettungsrechte `fsType` geprüft; Subset via `skrifa` + `subsetter`, Type0/CIDFontType2 + `ToUnicode`), PDF-Marken (als Form-XObject), Farben: `Separation /All` (Registerfarbe), `DeviceCMYK`, `Separation /<Name>` mit Alternate CMYK, Tönungen; Überdrucken per ExtGState (Option je Marke); Freistellrand als Aussparung in Papierweiß (alle Auszüge).
6. **Ebenen:** Marken optional in OCG „Spork – Marken“ (und Unterebenen je Markentyp); Schnittkonturen in OCG „Spork – Schnitt“ / ISO-19593-1-Verarbeitungsschritte (Cutting, Creasing, Perforating) als Option.
7. **Quell-OCGs:** werden in `/OCProperties` des Ziels gemergt (Namenskonflikte umbenennen); ausgeblendete Ebenen bleiben ausgeblendet.
8. **OutputIntent:** aus Ausgabeprofil (ICC-Datei des Benutzers) oder aus erster Quelle; abweichende Quell-Intents → `W_MIXED_OUTPUT_INTENTS`.
9. **Boxen der Ausgabeseite:** MediaBox = Bogen oder Platte; TrimBox = Bogen | Nutzenblock (Außenkanten aller Nutzen; für Schneidsysteme und Digitaldruck-Workflows, die den Beschnitt aus der TrimBox lesen) | benutzerdefiniert; BleedBox = TrimBox + Anschnitt (Option). PDF/X: TrimBox Pflicht, Verschachtelung geprüft. Bögen mit mehr als 14.400 pt (200 in, 5,08 m; größte PDF-Seite ohne `UserUnit`) Kantenlänge bekommen `UserUnit` (Großformat).
10. **Metadaten:** Info + XMP (Titel = Jobname, Producer = „Spork Imposer x.y“, GTS_PDFX*), optional Seitenbeschriftungen („Bogen 1 Vorderseite“).
11. **Schreiben:** QPDFWriter mit Objekt-Streams (Option), Komprimierung neuer Streams (Flate), Quell-Streams **roh** übernommen (keine Rekompression), optional linearisiert; deterministische IDs (Option „reproduzierbare Ausgabe“ für Tests/Hotfolder). Zahlen werden mit 4 Nachkommastellen geschrieben (Determinismus, Dateigröße).

**Ausgabevarianten (OutputSettings):**
- Aufteilung: eine Datei | pro Bogen | pro Bogenseite | pro Layout/Teil | pro n Bögen | Vorder-/Rückseiten getrennt.
- Dateinamen-Muster mit Variablen (`{job.name}-{part}-{side}-{sheet:03}.pdf`), Konfliktstrategie: überschreiben | nummerieren | fragen.
- Bogenfolge: aufsteigend | absteigend | je Falzbogen absteigend | Rückseiten zuerst.
- Ausgabelage je Bogenseite: wie Bogen | Hochformat | Querformat | freier Winkel; Drehung der Rückseite aus der Duplex-Wendeart der Presse (5.5), im Ausgabeprofil übersteuerbar (0° oder 180°).
- Duplex-Passerkorrektur (5.15) als letzte Transformation je Ausgabeseite; Werte aus der Presse, im Bogen-Setup übersteuerbar (`back_registration`).
- Getrennte Ausgabe von Hintergrund und variablen Daten (5.17).
- Proofs: **Leseexemplar** (Seiten in Lesereihenfolge als Doppelseiten), **Ausschießmuster** (Drahtgitter mit großen Seitenzahlen, Bogen-/Seitenbeschriftung), **Blindmuster/Falzdummy** (zum Ausdrucken, Falten und Prüfen), **Auftragsbericht** (Kap. 08).

## 6.5 Performance & Speicher
- Quell-Streams werden von qpdf erst beim Schreiben gelesen (kein Volllesen in RAM); Ziel: 1.024-Seiten-Buch (64 Bögen à 16 Seiten), 2 GB Quellen → Export < 60 s, RAM < 1,5 GB.
- Mehrere Ausgabedateien parallel (rayon) mit begrenzter Parallelität.
- Abbrechen jederzeit; temporäre Datei + atomares Umbenennen (Hotfolder sehen nie halbe Dateien).
- **Prozessgrenze (ADR-014):** qpdf läuft nie im Hauptprozess der App oder des Dienstes. Analyse und Komposition führt die CLI als Kindprozess aus (`spork __worker …`: JSON hinein, Fortschritts-Frames heraus). Stürzt der Parser an einer kaputten Kunden-PDF ab oder hängt er, endet nur dieser Auftrag. Nebeneffekt: GUI-Export und CLI-Export sind derselbe Code und damit von selbst identisch.

## 6.6 Verifikation der Ausgabe (Details Kap. 09)
`qpdf --check` auf jede Testausgabe, Struktur-Assertions (Boxen, OCGs, OutputIntent, Schriften eingebettet), Render-Vergleich gegen Baselines, **QR-Code-Fixtures** (jede Testseite trägt QR mit Dokument/Seite/Orientierung → nach dem Ausschießen gerendert und dekodiert → prüft automatisch: richtige Seite, richtige Stelle, richtige Drehung).
