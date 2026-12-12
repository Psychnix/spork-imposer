# Spec: Canvas der App

> M6b, geschrieben von Opus. Umsetzung in M8 (Sonnet). Grundlage: Plan 7.5, 7.2, 3.3, 3.5; Spec `../canvas.md` (Canvas-Kern, fertig), `../session-rpc.md`, `commands.md`, `README.md` (gemeinsame Regeln). Was der Kern festlegt (Koordinaten, Zoomstufen, Anordnung, Lineale, Treffertest, Stege, Fangen, Gesten, Hinweise), steht hier nicht noch einmal; die Abschnitte verweisen darauf als „Kern n“.

## 1. Rahmen
- **Ordner:** `app/src/canvas/` (Zeichnen, Werkzeuge, Einblendungen, Eingabe), `app/src/render/` (Kachel-Dienst, Abschnitt 3). Der Kern `spork-canvas` bleibt ohne Toolkit; was M8 dort ergänzt (Abschnitt 5.3), bekommt Tests in `crates/spork-canvas/tests`.
- **Arbeitsteilung:**

| Kern liefert | App tut |
|---|---|
| `Viewport`, `Arrangement`, `Overview`, `Ruler`, `ticks`, `measure` (Kern 2–5) | Eingabegeräte in Kern-Aufrufe übersetzen, Lineale und Maße zeichnen |
| `Scene::build` je Bogenseite, `hit`, `touched_slots` (Kern 6) | Szene, Seitenbilder und Einblendungen zeichnen; Szenen nur neu bauen, wenn sich Bogen, Layout oder Seite ändern |
| `Gesture` mit `Effect` (Kern 8) | Wirkungen ausführen (unten), `Context` füllen |
| `Hint` (Kern 8.3) | Text aus `canvas.ftl` in der Statusleiste (`shell.md` 6) |
| `SnapSettings`, `snap_rect`, `gaps` (Kern 7) | Schalter im Menü und in den Werkzeugoptionen, gespeichert je Fenster |

- **Wirkungen ausführen** (in der Reihenfolge, in der der Kern sie liefert, im selben Bild):
  - `Effect::Request(r)` → an die Session (`SessionClient::request`). Antwortet die Session mit einem Fehler auf `begin_tx`, ruft die App `Gesture::refused(ctx, &request, &error)` und führt dessen Wirkungen aus; bei `dispatch` ebenso. Was eine Geste nach einem `begin_tx` verlangt (`dispatch`, `commit_tx`, `cancel_tx`), geht erst hinaus, wenn die Session das `begin_tx` angenommen hat (die App hält es bis dahin zurück, in der Reihenfolge); wird es abgelehnt, verwirft sie es, damit eine veraltete Geste den Auftrag nicht außerhalb einer Transaktion ändert. Verliert das Fenster den Fokus, während eine Geste läuft (`Event::WindowFocused(false)`; ein Loslassen außerhalb des Fensters erreicht die Fläche nicht), bricht die App sie ab wie mit Esc (`Gesture::cancel`, also `cancel_tx` bei offener Transaktion); danach bewegt der Zeiger ohne gehaltene Taste nichts.
  - `Effect::Viewport(v)` → Viewport des Fensters ersetzen, neu zeichnen.
  - `Effect::Preview(p)` → als flüchtige Ebene über der Szene zeichnen; `Preview::Clear` löscht sie. Vorschauen ändern nie den Auftrag.
  - `Effect::Hint(h)` → Statusleiste.
  - `Effect::Assign` / `Effect::Swap` → Abschnitt 11.
- **`Context` füllen:** `doc`, `revision` = Revision des angezeigten `sheet`-Ausschnitts; `layout` aus dem Ausschnitt `layout { id }`; `binding` aus dem Produkt des ersten Teils des Layouts (Ausschnitt `products`); `scenes` und `arrangement` des Fensters; `selection`, `tool` aus dem Ansichtszustand (Werkzeug `hand`, solange `Leertaste` gedrückt ist); `units` aus `settings.units`; `snap` aus dem Fenster; `mark_anchors` aus den Markeninstanzen des Layouts mit `effective_anchor`. Zeigen Szene und Layout verschiedene Revisionen, wartet die App mit dem Drücken nicht, nimmt aber für `revision` die kleinere; so endet eine Geste auf veraltetem Stand mit `stale` statt mit falschen Werten. „Revision“ heißt hier die neueste, bei der der Ausschnitt bekanntermaßen noch stimmt (`Entry::valid_at`): die der Antwort, danach jede, deren `job_changed` den Ausschnitt nicht nennt (`Changes::affects`); beim Ergebnis der Engine (`sheet`) erst, wenn `imposed_changed` das Layout nicht nennt, denn die Engine kann hinter dem Auftrag zurückliegen. Eine Änderung an anderer Stelle (Titel, Seitenreihenfolge, andere Layouts) hält die Revision der Gesten also nicht zurück; die Szenen werden dafür nicht neu gebaut (sie hängen an der Revision der Daten).
- **Kopfzeile des Canvas** (über der Fläche, 32 px): Bogen-Navigation „Bogen 3/12 ◂ ▸“ mit Eingabefeld für die Nummer (U5), Umschalter Vorder | Rück | nebeneinander | durchscheinend (`view.side.*`), Ansichtsmodus (Auswahlliste, `view.mode.*`), Zoom in Prozent (Eingabefeld und Liste der Stufen, Kern 3), Einblendungs-Preset. Die Kopfzeile zeigt den Teil und das Layout des Bogens („Inhalt · Layout 1“).

## 2. Ansichtsmodi
Ansichtsmodus und Seitenmodus gehören dem Fenster (Abschnitt 12). Tasten `1`–`7` nur ohne Textfokus (`commands.md` 9).

| Modus (ID, Taste) | Zeigt | Daten | Bearbeiten |
|---|---|---|---|
| Bogen (`view.mode.sheet`, `1`) | aktiver Bogen; Seitenmodus Vorder, Rück, nebeneinander, durchscheinend (Kern 4) | `sheet { layout, index }`, `layout { id }`, `sources`, Analysen (`analysis`, Lücke L8), Einstellungen | alle Gesten (Kern 8.2) |
| Übersicht (`view.mode.overview`, `2`) | alle Bögen in Ausgabereihenfolge als Raster (Kern 4 „Übersicht“) | `imposed` (alle Layouts), je sichtbarer Zelle `sheet` | nur Navigation; Klick = `update_view show { layout, sheet, side: front }`, Doppelklick zusätzlich Modus Bogen |
| Leseansicht (`view.mode.reader`, `3`) | je Produkt die Seiten in Lesereihenfolge als Doppelseiten (Seite 1 allein rechts, dann 2–3 …; Leserichtung rechts nach links gespiegelt) | `products`, `pages`, Analysen (L8) | Klick wählt die Seite (`select page`); Doppelklick springt zum Bogen der Seite (`locate_pages`, Lücke L10) |
| Ausschießmuster (`view.mode.scheme`, `4`) | aktiver Bogen als Drahtgitter mit Seitenzahlen in 40 % der Nutzenhöhe, Kopf-Dreieck, Falz- und Schnittlinien; keine Seitenbilder | wie Bogen, ohne Kacheln | wie Bogen |
| Ausgabevorschau (`view.mode.output_preview`, `5`) | der Bogen, wie die Ausgabe-PDF ihn zeigt, gerendert | Aufgabe `preview_sheet` (Lücke L9), Kacheln der Vorschau-PDF | nur Navigation und Messen |
| Separationen (`view.mode.separations`, `6`) | Platzhalter bis M14: Fläche mit „Separationen brauchen den optionalen Separations-Worker“ (`canvas-separations-unavailable`) | – | – |
| 3D (`view.mode.3d`, `7`) | wechselt nicht den Canvas, sondern zeigt das Panel 3D-Falzvorschau mit dem Falzschema des aktiven Layouts (`panels-domain.md` 5) | – | – |

- **Ausschießmuster ohne feste Seitenzahl:** Besteht der aktive Teil nur aus Platzhalterseiten (`PageKind::Placeholder`, etwa eine Vorlage ohne Dateien), zeigt jeder Nutzen mit Folio f von N Seiten in der ersten Hälfte (f ≤ ⌈N/2⌉) „f“, in der zweiten „n“, „n−1“ … (`n−(N−f)`). Sonst steht die Folio-Nummer.
- **Ausgabevorschau:** Die App startet `preview_sheet` beim Wechsel in den Modus, nach jedem `imposed_changed`, das das Layout des Bogens nennt, und nach jedem `job_changed` mit `settings` (Ausgabe, Markensätze, Datenquelle, Exporte, Voreinstellungen: Ausrichtung, Wendung und Papier der Ausgabe ändern die Seiten der Datei, ohne dass ein Layout sich ändert; höchstens eine Aufgabe je Fenster, eine laufende wird abgebrochen; zeigt das Fenster ein anderes Dokument, solange die Aufgabe eines Dokuments läuft, nimmt die Shell ihr Ergebnis trotzdem Bild für Bild auf, startet aber nichts, damit die Aufgabenliste nicht vor dem Ergebnis geleert werden kann). Bis das Ergebnis da ist, bleibt das alte Bild mit „Vorschau wird aktualisiert“ (`ui-refreshing`, U9). Fester Hinweis oben links auf der Fläche: „Geometrie exakt · Farbe näherungsweise“ (`canvas-preview-accuracy`, 7.1 Nr. 17, U9), nicht abschaltbar. Die Seiten liegen, wie die Datei sie hat (Ausrichtung und Wendung der Rückseite nach den Ausgabeeinstellungen), nicht in Bogenkoordinaten; die Seitenform meldet der Render-Worker für die Seite, die auf der Fläche steht (steht nur die Rückseite da, die der Rückseite), den Maßstab die Aufgabe im `result` (`media`: das Papier, bei Ausgabe auf der Platte die Platte, `../session-rpc.md` 8.2): die längste Kante der Seite ist die längste Kante dieses Formats, damit 100 % und Zeigerkoordinaten stimmen; bis die Form bekannt ist, gilt das Format selbst, fehlt die Angabe, das Papierformat. Lineale, Mini-Navigator und Einblendungen gibt es dort nicht; die Statusleiste zeigt die Zeigerposition auf der Seite von der linken unteren Ecke. Die Vorschau-PDF liegt im Ordner `spork-preview-*` der Session und wird beim Beenden der Session gelöscht (`../session-rpc.md` 8.2); die Kacheln liegen im Plattencache. Schlägt die Aufgabe fehl (etwa bei variablen Daten), meldet es die Aufgabenliste; das alte Bild bleibt, ohne eines steht „Vorschau nicht verfügbar“ (`canvas-preview-failed`).
- **Leseansicht:** Jeder Teil eines Produkts hat eine Überschrift und eine eigene Folge von Doppelseiten (Seite 1 allein rechts, bei gerader Seitenzahl die letzte allein links); alle Seiten haben den Platz der größten bekannten Seite; eine Seite anderer Form liegt mit ihrem Seitenverhältnis in der Mitte ihres Platzes und wird nicht auf ihn gestreckt. Die beiden Hälften einer geteilten Doppelseite (`pages.split_spreads`, `adjust.spread_half`) zeigen je ihre Hälfte desselben Seitenbilds, an der Mitte der Endformat-Box geschnitten, und haben die Größe dieser Hälfte. Von jeder Seite fordert die Ansicht bei den Kacheln nur den Teil an, der auf der Fläche liegt (wie der Bogen), nicht das ganze Bild. Ändert sich die Größe der größten bekannten Seite (die Analyse einer Quelle kommt an oder fällt aus dem Speicher, `SliceStore::evict`), bleibt die Mitte der Fläche auf derselben Stelle derselben Doppelseite: die Liste ist die alte, gestreckt, und die Ansicht verschiebt sich um den Unterschied. Eine einmal bekannte Seitengröße merkt sich die Ansicht, damit der Platz einer Seite nicht mit der Analyse wechselt. Was eine Seite ist (Inhalt, Platzhalter, leer), steht im Seitenpool: Leseansicht und Ausschießmuster lesen ihn in Stücken zu 1000 Seiten (`pages { start, count }`), das erste nennt die Gesamtzahl `total`, die übrigen werden danach angefordert. Ausschnitte `analysis` holt die Ansicht nur für die Quellen der Seiten auf dem Bildschirm.
- **Separationen:** Die Taste `6` bleibt gesperrt (Grund `cmd-why-sep-worker`), solange es keinen Worker gibt; ein Fenster in diesem Modus zeigt den Platzhalter.
- **Übersicht:** Zellen zeigen die Vorderseite mit Seitenbildern der Stufe 128 (Abschnitt 3), Bogennummer, Teil und Prüf-Badges (Anzahl je Schweregrad aus `SheetSummary.issues`); die Zelle des aktiven Bogens hat den Rahmen `canvas-selection`. Ist eine Zelle breiter als die Fläche (stark vergrößert, eine Spalte), lässt sich das Raster seitwärts bis zu den Rändern der Zelle verschieben; sonst bleibt es links am Rand. Ausschnitte `sheet` werden nur für sichtbare Zellen angefordert (`Overview::visible`), höchstens 16 gleichzeitig.
- Zeigt ein Fenster eine Rückseite, die es nicht gibt (`back == None`), gilt Kern 4.

## 3. Kachel-Dienst
### 3.1 Aufgabe und Grenzen
- `app/src/render/` liefert Seitenbilder als GPU-Texturen. Er spricht direkt mit den Render-Workern (Plan 3.3 „Kachel-Weg“, Ausnahme in `session-rpc.md` 1 Nr. 6); Pixel gehen nie durch die Session. Quellpfade, Prüfsummen und Seitenrahmen kommen aus den Ausschnitten `sources` und `analysis` (L8).
- **Pool:** N = min(Kerne − 1, 4), mindestens 1 Prozess `spork-render-worker` (Pfade wie `app/src/workers.rs`, `Paths::discover`). Jeder Worker hält höchstens 16 offene Dokumente (LRU, `Close` für das älteste). Ein Dokument ist in jedem Worker geöffnet, der eine Seite daraus rendert.
- **Bildquellen** (`SourceKind::Image`) dekodiert die App selbst mit reinen Rust-Decodern (`png`, `tiff`, `zune-jpeg`; erlaubt nach 3.3) in einem Hintergrund-Thread; Stufen wie unten durch Verkleinern.
- **Marken als Bild oder PDF** (`MarkGeom::Form`): PDF über den Pool, Bilder wie Bildquellen. Schlüssel ist die SHA-256 der Datei, die der Dienst selbst berechnet (lesen und hashen ist kein Parsen).

### 3.2 Stufen
- Stufen 0–2 sind ganze Seitenbilder mit der längsten Kante 128, 512 und 2048 px (`Request::Thumbnail` des bestehenden Protokolls).
- Ab Stufe 3 wird die Seite in Kacheln von 512 × 512 px zerlegt; Stufe k hat die längste Kante 2048 · 2^(k−2) px. Dafür bekommt das Render-Protokoll (`crates/spork-render/src/protocol.rs`) in M8 die Anfrage `Tile { doc, page, edge, col, row }`: rendert aus dem Seitenbild mit der längsten Kante `edge` die Kachel `(col, row)` (Ursprung oben links, Randkacheln kleiner). Protokollversion +1 (jetzt 3); Tests im Render-Worker gegen `Thumbnail` (gleiche Pixel bis auf 1 Stufe je Kanal). Die Antwort `Response::Tile { image, full_width, full_height }` nennt die Größe des ganzen Seitenbilds, damit der Dienst das Kachelraster nicht selbst aus den Seitenmaßen ableiten muss; `page_image_size` und `tile_grid` in `spork-render` rechnen für beide Seiten gleich (längste Kante genau `edge`, jede Seite auf ganze Pixel gerundet). Die größte Kante ist `MAX_TILE_EDGE` = 32 768 (Stufe 6). Der Worker rendert nur die Kachel: PDFium zeichnet die Seite in voller Größe in eine Bitmap der Kachelgröße, verschoben um den Ursprung der Kachel.
- **Wahl der Stufe** je Nutzen: benötigte Kante = längste Kante des Seitenbilds auf dem Bildschirm in physischen Pixeln (Zoom · Skalierung der Seite aus `ctm` · Bildschirmfaktor). Gewählt wird die kleinste Stufe, deren Kante ≥ der benötigten ist. Bis sie da ist, zeigt der Nutzen die beste vorhandene kleinere Stufe (vergrößert), sonst den Platzhalter (3.5).
- **Platzierung:** wie im Durchstich-Viewer (`app/src/sheet_view.rs`, `PageImage::of(boxes)`): Das Bild zeigt die CropBox der Seite, wie sie erscheint (`/Rotate`, `/UserUnit`); `to_raw` führt in den Benutzerraum der Seite, dann `Placement.ctm` auf den Bogen; geschnitten an `Placement.clip`. Erzeugter Anschnitt (`generated_bleed`) wird in der Vorschau gespiegelt bzw. gestreckt gezeichnet wie in der Ausgabe (Rahmen `BleedFrame`); exakt ist nur die Ausgabevorschau.

### 3.3 Cache
- **Schlüssel:** (SHA-256 der Datei, Seitenindex, Stufe, Kachel `(col, row)` oder ganz, Protokollversion). Weitere Optionen gibt es in 1.0 nicht; Anmerkungen rendert der Worker nur mit Druck-Flag.
- **RAM:** LRU über die Bytes der GPU-Texturen, Grenze `settings.render_cache_mb` (Standard 512). Texturen sichtbarer Nutzen werden nie verdrängt.
- **Platte:** zstd-komprimiertes RGBA unter `<cache>/tiles/<sha256[0..2]>/<sha256>/<seite>-<stufe>-<col>-<row>.zst`, Grenze `settings.disk_cache_mb` (Standard 2048, `0` = aus). Verdrängt wird nach letzter Benutzung (Index-Datei `tiles/index.json`, geschrieben beim Beenden und alle 60 s); Einträge älter als 30 Tage löscht der Dienst beim Start (3.6 Datenschutz). „Cache leeren“ löscht RAM und Platte (`files.md` 10). Eine geänderte Grenze erreicht auch Dienste, die schon laufen (im nächsten Frame): RAM über der neuen Grenze fällt dann, sichtbare Texturen bleiben; die Platte wird sofort gekürzt, `0` leert und schaltet sie ab, und beim Wiedereinschalten wird der Ordner neu gelesen.
- Eine geänderte Quelle (`check_sources` meldet `changed`, neue SHA-256) ergibt neue Schlüssel; die alten altern aus.

### 3.4 Reihenfolge und Abbruch
- Eine Warteschlange je Fenster, neu sortiert in jedem Bild: (1) fehlende Stufe 0 sichtbarer Nutzen (nicht, solange die benötigten Bilder die sichtbare Fläche schon decken: die Stufe 0 ist dann nur Ersatz, und der RAM-Cache darf sie verdrängen, ohne dass sie in jedem Bild neu angefordert wird), (2) benötigte Stufe sichtbarer Nutzen, nach Abstand zur Mitte der Fläche, (3) Stufe 0 des nächsten und vorigen Bogens, (4) Stufe 1 der Seiten im Seiten-Panel (`panels-core.md` 3). (3) und (4) werden nur angefordert, soweit sie in den RAM-Platz passen, den die gezeichneten Bilder übrig lassen; sonst würden sie nach dem Hochladen verdrängt und im nächsten Bild neu angefordert.
- Anfragen, die beim Neusortieren nicht mehr gebraucht werden, verlassen die Warteschlange, bevor sie an einen Worker gehen. Eine laufende Anfrage wird zu Ende gerendert und landet im Cache.
- Höchstens eine Anfrage je Worker gleichzeitig; die Antwort wird auf einem Hintergrund-Thread in eine Textur-Vorlage gewandelt, hochgeladen wird im UI-Thread (höchstens 8 MB je Bild, Rest im nächsten Bild).

### 3.5 Fehler und Platzhalter
- **Platzhalter** (Füllung `paper`, dünner Rahmen, Folio groß in `text-secondary`): solange kein Bild da ist, bei Leerseiten (`PageKind::Blank`) ohne Folio, bei `Placeholder` mit dem Text „Platzhalter“ (`canvas-placeholder`).
- **Quelle fehlt** (`status: missing`): Schraffur in `danger` mit Text „Quelle fehlt“ (`canvas-source-missing`) und Symbol; geändert (`changed`): Bild der alten Prüfsumme, falls im Cache, mit Badge ↻.
- **Absturz eines Workers:** Der Dienst startet ihn neu und stellt die Anfrage einmal erneut. Scheitert sie wieder, zeigt der Nutzen „Seite X konnte nicht gerendert werden“ (`canvas-render-failed`, Argumente Datei und Seite) und ein Toast erscheint einmal je Seite und Sitzung. Die Seite wird bis zum nächsten `check_sources` nicht mehr angefordert.
- **PDFium fehlt** oder der Worker startet nicht: alle Nutzen zeigen Platzhalter; die Statusleiste zeigt dauerhaft „Seitenbilder nicht verfügbar“ (`canvas-render-unavailable`) mit Link zur Hilfe. Alles andere funktioniert.
- **Passwortgeschützte Quellen:** Das Passwort kommt über `SourceDoc.password` (Schlüsselbund); fehlt es, Platzhalter mit Schloss-Symbol und Aktion „Passwort eingeben…“ (`files.md`).

## 4. Einblendungen
### 4.1 Liste
Jede Einblendung ist ein Befehl `view.overlay.<name>` (Menü Ansicht › Anzeigen, `commands.md` 9), je Fenster geschaltet. `marks.toggle_all` und `view.guides.show` sind dieselben Schalter wie `view.overlay.marks` und `view.overlay.guides`.

| `<name>` | Inhalt | Quelle | Form (Token) |
|---|---|---|---|
| `thumbnails` | Seitenbilder; aus = Drahtgitter (Endformat-Rahmen, Folio groß); nur solange sie an sind, werden Kacheln beim Dienst angefragt (aus: ein leerer Frame an einen bestehenden Dienst, damit er Unfertiges verwirft, und kein neuer Dienst) | Kacheln | – |
| `folios` | Folio und Quellseite („12 · Broschüre.pdf S. 14“) unten im Endformat; `Surface.labels` | `Placement.folio`, `source`, `labels` | Text auf fester Fläche `surface-1` |
| `bleed` | Umriss des Anschnitts | `Placement.clip` | gepunktet 1 px, `canvas-overlay-bleed` |
| `dimensions` | Maße der Stege, Ränder und der Größe ausgewählter Nutzen (Abschnitt 7) | Szene (`gutters`), `form_rect`, `paper_rect` | Maßlinie 1 px mit Pfeilen, Saum weiß/schwarz (U2), Beschriftung auf `surface-1` |
| `cut_lines` | Schnittlinien | `Surface.cut_lines` | durchgezogen 1 px, `canvas-overlay-cut` |
| `fold_lines` | Falzlinien mit Nummer der Falzfolge (`order`) und Richtung (Berg/Tal als Symbol) | `Surface.fold_lines` | gestrichelt 6/4 px, `canvas-overlay-fold` |
| `marks` | Marken als Vektoren und Textmarken | `Surface.marks` | Farbe der Marke (Registerfarbe = `register`; ein Volltonfeld in seinem Tonwert, also die Ersatzfarbe mit jedem Kanal auf den Tonwert gestreckt, wie die Ausgabe die Separation schreibt, damit die Stufen 25, 50 und 75 % eines Farbstreifens unterscheidbar bleiben), Weiß als Papierfarbe (es löscht, was darunter liegt, wie in der Ausgabe; auf einer blassen Seite ohne eigenes Papier nicht gezeichnet); vor der Marke wird die Fläche der Marke um ihren `knockout` auf Papierweiß gesetzt; abgeschnitten am `clip` der Marke (die Ausgabe schneidet dort ab); Striche mit dem Strichmuster der Marke (`dash` in Punkt, auf dem Schirm mit dem Zoom skaliert und je Teilpfad neu begonnen; ein Muster ungerader Länge läuft zweimal, das zweite Mal mit vertauschtem Strich und Lücke; kein Muster, ein ungültiges oder eines unter 1 px Periode ist eine durchgezogene Linie); Barcodes durch ihre `ctm`; Füllungen mit der Nicht-Null-Regel über alle Konturen des Pfads (eine gegenläufige Kontur im Innern ist ein Loch, wie bei den Ringen eines MaxiCode; sich kreuzende Konturen nur näherungsweise); Barcodes mit ihrem Text darunter; Textzeilen auf ihrer Grundlinie in Größe und Richtung der `ctm` in Inter (JetBrains Mono für diese Schrift), erst ab 4 px Schriftgröße |
| `printable` | druckbarer Bereich und Platte | `printable_rect`, `plate_rect` | Strichpunkt 8/3/2/3 px, `canvas-overlay-printable`; Platte gestrichelt `text-secondary` |
| `gripper` | Greiferrand als schraffierter Streifen, Anlage-Pfeil | Greiferrand aus `layout.sheet.gripper`, sonst Presse (`get_asset`); Lage nach Engine (unten, bei Umstülpen auch oben); Anlage aus `Surface.side_lay` (Engine-Backlog, bis dahin `layout.sheet.side_lay` nur auf der Vorderseite) | Schraffur 45°, 30 % Deckung, `canvas-overlay-gripper`; Pfeil gefüllt |
| `grain` | Laufrichtungs-Pfeil in der Bogenmitte | `layout.sheet.grain` und Papierformat | Pfeil 24 px, `text-secondary` |
| `creep` | Bundzuwachs-Pfeile mit Wert | `Placement.creep_shift` (≠ 0) | Pfeil in Schubrichtung, Wert in der Anzeigeeinheit, `canvas-overlay-creep` |
| `head` | Kopf-Dreieck am Kopf jedes Nutzens | `Placement.head` | 8 px, gefüllt `register` mit weißem Saum |
| `rulers` | Lineale oben und links (Kern 5) | – | `surface-2`, Text `text-secondary` |
| `guides` | Hilfslinien; gesperrte gestrichelt | `layout.guides` | 1 px, `canvas-overlay-guide` |
| `grid` | Raster im Hauptschritt des Lineals über dem Papier | Kern 5 `major_step` | 1 px, 15 % Deckung, `text-secondary` |
| `issues` | Prüf-Badges an Nutzen und Bogen | Meldungen des `sheet`-Ausschnitts mit Ort Nutzen bzw. Bogen | Symbol + Anzahl nach Schweregrad (Status-Token) |
| `navigator` | Mini-Navigator (Abschnitt 10.1) | Anordnung | – |

### 4.2 Presets
| Preset | Einblendungen |
|---|---|
| Minimal (`view.overlay_preset.minimal`) | `thumbnails`, `marks`, `guides`, `rulers` |
| Standard (`.standard`, Vorgabe) | Minimal + `folios`, `bleed`, `cut_lines`, `fold_lines`, `printable`, `gripper`, `head`, `issues`, `dimensions`, `navigator` |
| Alles (`.all`) | alle aus 4.1 |
Weicht der Zustand von allen Presets ab, zeigt die Kopfzeile „Eigene“.

### 4.3 Zeichenreihenfolge
Je Bogenseite von unten nach oben: Papier (`paper`), Raster, Marken unter dem Inhalt (`above_content == false`), Seitenbilder bzw. Drahtgitter, Anschnitt, Marken über dem Inhalt, druckbarer Bereich und Platte, Greiferrand, Schnitt- und Falzlinien, Kopf, Bundzuwachs, Folios, Prüf-Badges, Hilfslinien, Auswahl (2 px `canvas-selection` mit 1 px weißem Außensaum) und Griffe, Maße, Vorschau des Kerns (Gummiband, Ausrichthilfen, Messen, Zoomrechteck). Lineale und Navigator liegen über der Fläche. Die blasse Rückseite in „durchscheinend“ (Kern 4) wird mit 35 % Deckung über der Vorderseite gezeichnet, ohne Papier, Folios, Badges, Maße und Griffe: Seitenbilder haben weißen Grund und würden sie von unten verdecken, ein Papier darüber die Vorderseite verschleiern.

### 4.4 Farben
- Tokens `canvas-overlay-bleed` `#cc79a7`, `canvas-overlay-cut` `#0072b2`, `canvas-overlay-fold` `#d55e00`, `canvas-overlay-printable` `#009e73`, `canvas-overlay-gripper` `#e69f00`, `canvas-overlay-guide` `#56b4e9`, `canvas-overlay-creep` `#cc79a7` (in allen Themen gleich; sie liegen auf Papier). Die Werte sind für Rot-Grün- und Blau-Gelb-Schwäche unterscheidbar; dazu unterscheiden sich die Linien in der Form (Tabelle 4.1, 7.5).
- Der Benutzer kann jede Farbe in Einstellungen › Canvas ändern (`shell.md` 11); gespeichert im neuen Feld `Settings.canvas_colors` (Name → `#rrggbb`, fehlende = Vorgabe).
- Linien über Seitenbildern haben einen 1 px weißen Saum, Maßlinien schwarz-weiß (U2). Linienbreiten in Bildschirmpixeln, unabhängig vom Zoom.

## 5. Werkzeuge
### 5.1 Übersicht
Werkzeuge stehen in der Werkzeugleiste (`shell.md` 5) und sind Befehle `tool.*` (`commands.md` 13); gesetzt über `update_view tool`.

| Werkzeug | Zeiger | Verhalten | Werkzeugoptionen (6) |
|---|---|---|---|
| Auswählen `V` | Pfeil; über Steg/Griff Doppelpfeil, über Hilfslinie Teilerpfeil, über Marke Kreuz | alle Gesten aus Kern 8.2 außer Zuweisen; zusätzlich 5.3 | 6.1 |
| Hand `H` / `Leertaste` | offene, beim Ziehen geschlossene Hand | Kern 8.2 „Verschieben“ | – |
| Zoom `Z` | Lupe mit +, mit `Alt` − | Kern 8.2 „Zoom“ | 6.3 |
| Seite zuweisen `A` | Pfeil mit Seitensymbol | Ablegen und Tauschen (Abschnitt 11, Kern 9) | 6.4 |
| Nutzen transformieren `T` | wie Auswählen | wie Auswählen; Griffe auch, wenn der Nutzen nicht der einzige ausgewählte ist | 6.1 |
| Marke `M` | Fadenkreuz mit Marke | Klick auf eine Bogenseite legt eine Marke an (5.2) | 6.5 |
| Hilfslinie `G` | Fadenkreuz | Ziehen auf der Fläche legt eine Hilfslinie an (5.2) | 6.6 |
| Messen `I` | Fadenkreuz | Kern 5 „Messen“ | 6.7 |
| Text `X` | Textcursor | Klick legt eine Textmarke an (5.2) | 6.8 |
Werkzeugwechsel während einer Geste bricht sie ab (Kern 8.1 Nr. 5); ebenso ein Wechsel des Ansichtsmodus und ein Wechsel des angezeigten Layouts oder Bogens (etwa `Bild ↓` bei gehaltener Taste; die Geste hält, was sie dem ersten entnommen hat, und würde es ins zweite schreiben; die App sendet `cancel_tx`, wenn die Geste eine Transaktion offen hält, auch wenn der andere Bogen noch nicht geladen ist). Ein Drücken zählt nur dort, wo die Fläche den Zeiger hat: liegt ein Fenster oder die Liste eines Auswahlfelds darüber, gehört es nicht dem Bogen (das Loslassen einer laufenden Geste gilt überall, doch nur das der ersten Taste beendet sie; das der mittleren, mit der die Ansicht verschoben wird, lässt sie laufen). Marken und Hilfslinien, die die Ansicht nicht zeichnet (Einblendung ausgeschaltet), nehmen weder Drücken noch Überfahren an; der Nutzen darunter bleibt erreichbar. Meldet der Zeiger mehrere Bewegungen in einem Bild, wirken sie nacheinander, jede auf die Ansicht, die die vorige hinterlassen hat (das Verschieben mit der Hand geht um alle Schritte, nicht nur um den letzten). Was eine Geste zurückhält, bis die Sitzung ihr `begin_tx` beantwortet hat (Befehl und Abschluss eines Klicks, das `cancel_tx` einer abgebrochenen Geste), geht auch dann hinaus, wenn die Ansicht das Blatt in der Zwischenzeit verlassen hat; die Transaktion bleibt nicht bis zur Rückkehr offen. Nicht verfügbare Werkzeuge (Transformieren ohne freie Montage, Zuweisen bei Sammelform und Kacheln) bleiben wählbar; die Statusleiste nennt den Grund beim Überfahren.

### 5.2 Anlegen mit Marke, Text und Hilfslinie
- **Marke und Text:** Ein Klick ohne Ziehen auf eine nicht blasse Bogenseite sendet `add_mark { layout, mark }` mit neuer ID (Verlaufstext `history-add-mark`). Definition: Markenart aus den Werkzeugoptionen, Vorgaben nach `panels-domain.md` 2.4; Text-Werkzeug: Art `text` mit dem Text aus den Werkzeugoptionen. Anker: Referenz aus den Werkzeugoptionen (Bogen, Platte, druckbarer Bereich, Block); der Ankerpunkt ist der des Neuntels des Referenzrechtecks, in dem der Klick liegt; `offset` ist der Abstand vom Ankerpunkt zum Klickpunkt, nach innen gerichtet (Kern 8.2 „Marke ziehen“, `inward`), gefangen nach Kern 7. Der Anker steht in `overrides.anchor`. Danach ist die Marke ausgewählt; das Text-Werkzeug fokussiert im Inspector das Feld Text-Template.
- **Hilfslinie:** Ziehen auf der Fläche mit dem Werkzeug Hilfslinie ruft `press_ruler` mit senkrechter Linie, mit `Umschalt` waagerecht (Werkzeugoptionen können die Vorgabe umdrehen), dann den Kern wie beim Ziehen aus dem Lineal. Ohne Ziehen: Linie am Klickpunkt. Der Weg ohne Ziehen ist das Positionsfeld in 6.6.

### 5.3 Erweiterungen des Kerns in M8
Diese Gesten fehlen im Kern und kommen in M8 in `spork-canvas` dazu, mit Tests nach Kern 11 Nr. 7:
1. **Duplizieren durch Ziehen:** freie Montage, `Alt` beim Beginn des Ziehens eines Nutzens: die ausgewählten Nutzen bleiben, verschoben werden Kopien mit IDs aus `Context.new_slot_ids` (die App gibt so viele UUID v7 mit, wie Nutzen ausgewählt sind; der Kern erzeugt keine IDs). Befehl `set_property` `/generator/slots` mit Originalen und Kopien, Verlaufstext `history-duplicate-items`; danach sind die Kopien ausgewählt. Eine Kopie übernimmt den Nutzen, wie der Bogen ihn zeigt: Verschiebung und ersetzte Drehung eines `SlotOverride` werden in die Definition der Kopie eingerechnet, das Original behält seinen Override.
2. **Mitschieben** (`Context.push_neighbours`, Schalter in 6.1): beim Verschieben von Nutzen der freien Montage werden nicht bewegte Nutzen, deren Endformat plus `layout.gutters` das bewegte überlappen würde, entlang der Hauptachse der Gesamtverschiebung so weit mitgeschoben, dass keine Überlappung bleibt; Ketten werden fortgesetzt. Alles in demselben Befehl. Schieben über die Papierkante hinaus ist erlaubt; die Engine meldet es. Auch beim Duplizieren (Nr. 1) schieben die Kopien so mit, was ihnen im Weg steht; die Originale, von denen sie stammen, bleiben liegen und werden nicht geschoben.
3. **Raster-Griffe:** bei `grid` (Raster, n-fach, Schneiden und Stapeln) an der rechten und oberen Kante des Blockrahmens je ein Griff. Ziehen nach außen um eine Nutzenbreite plus Steg fügt eine Spalte (Zeile) hinzu, nach innen entfernt es eine, mindestens 1; `set_property` `/generator/cols` bzw. `/generator/rows` mit `Count::Fixed`, Verlaufstext `history-grid-size`; die Vorschau zeigt die neue Zahl am Griff. Bei Umschlagen und Umstülpen zählen Teilung, Größe und automatische Zahl nur die Arbeitshälfte; die gewendete Hälfte gehört nicht zu den Spalten (Zeilen) des Generators.
4. **Inline-Maße:** Abschnitt 7 nutzt `GutterTarget::commands` mit `alt = true` und ohne Rundung; dafür bekommt der Kern `GutterTarget::commands_for_width(width)` (absolute Breite statt Δ), getestet für alle Zeilen der Tabelle in Kern 6.3.

## 6. Werkzeugoptionen
Die Leiste unter der Kopfzeile des Fensters (`shell.md` 5) zeigt die Optionen des aktiven Werkzeugs. Werte gehören dem Fenster (Abschnitt 12), außer wo eine Einstellung genannt ist.
### 6.1 Auswählen und Transformieren
- **Fangen:** fünf Schalter Hilfslinien, Nutzen, Papier, Mitten, druckbarer Bereich (`SnapSettings`, dieselben Befehle wie `view.snap.*`); Feld Toleranz in px (2–20, Vorgabe 6).
- **Ausrichten & Verteilen** (nur freie Montage, ab zwei bzw. drei ausgewählten Nutzen): acht Schaltflächen `sheet.align.*` (`commands.md` 7) und die Auswahl **Bezug**: Auswahl (Hüllrechteck der ausgewählten Endformate), Bogen (Papier), druckbarer Bereich. Ausrichten verschiebt jeden Nutzen so, dass seine Kante bzw. Mitte auf der des Bezugs liegt; Verteilen setzt gleiche Abstände zwischen den Endformaten, die äußeren bleiben (Bezug Auswahl) bzw. liegen an den Kanten des Bezugs.
- **Mitschieben** (Schalter, nur freie Montage, Vorgabe aus).
- **Auswahl** (nur Anzeige): „3 Nutzen ausgewählt“; bei einem Nutzen der freien Montage die Felder x, y, Breite, Höhe, Drehung als `NumberField` (dieselben Pfade wie im Inspector, `panels-core.md` 5).

### 6.2 Hand
Keine Optionen; Hinweis „Leertaste gedrückt halten wechselt vorübergehend zur Hand“.

### 6.3 Zoom
Zoomstufe (Liste der Stufen, Kern 3), Schaltflächen Einpassen, 100 %, Auswahl (`view.zoom_*`).

### 6.4 Seite zuweisen
Hinweis „Seiten aus dem Seiten-Panel auf Nutzen ziehen; Nutzen auf Nutzen tauscht.“ Bei Sammelform und Kacheln stattdessen der Text von `assign-impossible`.

### 6.5 Marke
Markenart (Liste mit den Arten aus `commands.md` 8, `marks.add.*`, Vorgabe die zuletzt benutzte, sonst `registration`), Anker-Referenz (Bogen, Platte, druckbarer Bereich, Block; Vorgabe Bogen). Die Liste führt nur Arten, die an einem Rechteck des Bogens hängen können (`Art::on_a_box`): Schnitt-, Anschnitt-, Falz- und Sammelmarken hängen an den Ecken eines Nutzens, an einer Falzlinie oder am Rücken einer Signatur, die Nummerierung zählt je Nutzen; die Engine meldet sie an einem Rechteck als ungültig (`E_INVALID_VALUE`), ein Klick auf den Bogen kann ihnen ihren Anker nicht geben. Sie kommen aus dem Marken-Panel (`marks.add.*`) mit dem Anker ihrer Definition.

### 6.6 Hilfslinie
Eine Hilfslinie gehört zur Seite unter dem Zeiger (bei „nebeneinander“ die angeklickte Vorder- oder Rückseite), vom Lineal aus zur nächsten Seite; ihre Position ist die im Koordinatensystem dieser Seite, und ihre Vorschau beim Ziehen (`Preview::Guide { side, .. }`) liegt auf der Seite, auf der die Geste begann. Ausrichtung (senkrecht | waagerecht), Feld Position (Linealkoordinate, Kern 5) mit Schaltfläche „Hinzufügen“ (sendet `/guides` mit der neuen Linie; Weg ohne Ziehen), Schaltflächen „Alle sperren“ (`view.guides.lock`) und „Alle löschen“ (`view.guides.clear`).

### 6.7 Messen
Einheit (mm, cm, in, pt; Vorgabe `settings.units`, je Fenster), Anzeige dx, dy, Länge, Winkel der letzten Messung mit Schaltfläche „Kopieren“ (Text in der Einheit, Dezimaltrenner der Sprache). Die Messung trägt die Einheit mit, in der sie gezogen wurde (`Measure::unit`); ändert sich die Einheit des Werkzeugs oder der Einstellungen danach, zeigt und kopiert die App dieselbe Strecke umgerechnet (25,4 mm sind 1 in), in der Zeile der Werkzeugoptionen ebenso wie im Chip auf dem Bogen.

### 6.8 Text
Feld Text (Vorgabe `{job.name}`, Ausdruckssyntax der Markentexte mit Autovervollständigung nach `{`), Schriftgröße in pt (Vorgabe 8), Anker-Referenz wie 6.5.

## 7. Maße und Inline-Bearbeitung
- **Was bemaßt wird** (Einblendung `dimensions`): jeder Steg der angezeigten Seite (Breite, mittig im Steg; schmale Stege mit Beschriftung daneben), die vier Ränder zwischen Blockrahmen und Papier (wenn `form_rect` da ist) und bei ausgewählten Nutzen Breite × Höhe des Endformats. Beschriftung in der Anzeigeeinheit (README 3.4), höchstens eine Beschriftung je 40 px; überlappende werden ausgeblendet, die des Hover-Elements bleibt, und ebenso die, deren Feld ein Befehl öffnen will („Wert bearbeiten“ im Kontextmenü): sie wird auch gesetzt, wenn sie sonst ausgeblendet würde.
- **Bearbeitbar** ist ein Maß, wenn es einen Befehl dafür gibt; beim Überfahren erscheint ein Stift-Symbol, der Zeiger wird zur Hand mit Stift. Doppelklick (oder `Enter` auf einem fokussierten Maß) öffnet an der Stelle ein `NumberField` (`shell.md` 12) mit dem aktuellen Wert und Einheiten-Mathe („3mm+2“, „0.25in“). `Enter` sendet einen `dispatch` mit `if_revision`, `Esc` verwirft, Fokusverlust bestätigt.

| Maß | Befehl | nicht bearbeitbar, wenn |
|---|---|---|
| Steg | wie „Steg ziehen“ (Kern 6.3) mit der eingegebenen Breite, bei verschiedenen Rollen beidseitig (5.3 Nr. 4); Verlaufstext `history-drag-gutter` | Steg ohne Ziel (`gutter-fixed`) |
| Rand links/rechts/unten/oben | `/alignment` = `offset`; links: `offset.x = paper.x0 + m − printable.x0`, rechts: `offset.x = paper.x1 − m − Blockbreite − printable.x0`, unten/oben entsprechend in y; die andere Achse bleibt aus dem aktuellen `form_rect`; `history-move-block` | Block nicht verschiebbar (Kern 8.2 „Block ziehen“) |
| Nutzengröße | freie Montage: `trim_rect` mit fester linker unterer Ecke, `/generator/slots/<i>`, `history-transform-slot`; Raster, n-fach, Schneiden und Stapeln: `/generator/slot_size/w` bzw. `/h` (eine Spaltenbreite oder Zeilenhöhe, die das Raster selbst festlegt, ersetzt das Feld: was sie bestimmt, ist nicht editierbar; ein Override, der den Nutzen anders dreht als der Generator, zeigt die andere Achse seiner Zelle und liest daher die andere Liste, und wo die Drehung des Generators nicht für alle Nutzen gleich ist, bleibt bei Listen und Override kein Feld); setzt der Override eines Nutzens eine Vierteldrehung, ersetzt sie die Drehung des Generators und die gezeigte Breite ist das andere Feld (bei der freien Montage die andere Seite des Rechtecks); die Rückseite und die gedrehte Hälfte einer Sammelform (Umschlagen, Umstülpen) nehmen die Form des Nutzens, den sie wiederholen, nach dessen Override, es sei denn, ein eigener Override ersetzt sie | Signatur (Größe aus dem Endformat), Sammelform, Kacheln, gedrehte Nutzen der freien Montage, Nutzen mit einem Override um einen freien Winkel (die Fläche zeigt das Hüllrechteck, kein Feld hält es) |
- Ein ungültiger Wert (negativ, Ausdruck nicht lesbar, und einer, den die Bemaßung nicht haben kann, wie die Größe 0 eines Nutzens) bleibt als Entwurf mit rotem Rahmen und Text unter dem Feld; gesendet wird nichts. Das Feld lebt, solange seine Bemaßung auf demselben Stand der Daten steht: Wird das Layout oder der Bogen neu gelesen (anderes Fenster, Rückgängig), schließt es, statt den Entwurf gegen Werte zu senden, die er nicht kannte (die Revision einer Anfrage rückt bei Änderungen an anderer Stelle weiter und taugt dafür nicht).

## 8. Hover-Karte
- Erscheint nach 500 ms Ruhe über einem Nutzen (Werkzeug Auswählen, Transformieren, Zuweisen), verschwindet beim Bewegen über 4 px, bei Tastendruck und beim Drücken. Lage rechts unter dem Zeiger, innerhalb der Fläche. Mit `Alt` gedrückt bleibt sie stehen (Text auswählbar).
- **Inhalt** (Zeilen, fehlende Werte entfallen):
  1. Folio und Nutzen: „Seite 12 · Nutzen 5 · Vorderseite“ (`Placement.folio`, `slot`).
  2. Quelle: Dateiname und Quellseite (`SourcePage`, Ausschnitt `sources`); Status ✓/✗/↻.
  3. Seitenformat: TrimBox der Quellseite B × H (Analyse, L8) und, falls anders, Endformat im Nutzen (`trim_rect`).
  4. Skalierung: Faktor aus `ctm` (Länge des ersten Spaltenvektors geteilt durch `/UserUnit`) in Prozent, mit Modus aus `adjust.scale`.
  5. Drehung: `Placement.head` als Gradzahl.
  6. Anschnitt: verfügbar je Kante (BleedBox − TrimBox, Analyse), genutzt je Kante (`clip` − `trim_rect`), „erzeugt (Spiegeln)“ bei `generated_bleed`.
  7. Bundzuwachs: `creep_shift` in der Anzeigeeinheit.
  8. Überschrieben: „Position von Hand“ bei `is_override`.
  9. Prüfmeldungen des Nutzens (Symbol + Text, höchstens drei, dann „und n weitere“).
- Auf Marken eine kurze Karte: Name und Art der Marke, Anker, „aus Markensatz X“ bei `MarkOrigin::Set`.
- Was nicht gezeichnet wird, trägt keine Karte: eine ausgeblendete Marke oder Hilfslinie bestimmt nicht, worüber der Zeiger ruht, sondern lässt den Nutzen darunter zu; ebenso beim Ablegen von Seiten und beim Tauschen von Nutzen.

## 9. Kontextmenüs
Rechtsklick (macOS auch `Ctrl`+Klick, Tastatur `Umschalt+F10` / Menütaste auf dem fokussierten Element) macht erst den Treffertest; ist das Ziel nicht ausgewählt, wird es allein ausgewählt. Das Menü zeigt nur verfügbare Befehle. Während einer Geste (ein gedrückter Zug, ein begonnener Klick) öffnet die Sekundärtaste kein Menü: das Menü würde das Loslassen nehmen, das die Geste beendet.

| Treffer (`ItemId`) | Einträge (Befehle) |
|---|---|
| `Slot`, `Handle` | Seiten ▸ (`pages.rotate.*`, `pages.scale.*`, `pages.bleed.*`, `pages.replace`, `pages.reset_adjust`, `pages.open_source`) · Nutzen ▸ (`sheet.slots.rotate`, `sheet.slots.swap`, `sheet.slots.fit_to_page`, `sheet.slots.duplicate_right`, `sheet.slots.duplicate_below`) · Ausrichten & Verteilen ▸ (`sheet.align.*`) · `sheet.reset_overrides` (nur bei `is_override`) · Auswählen ▸ (`edit.select_similar.*`) · `edit.cut`, `edit.copy`, `edit.duplicate`, `edit.delete` · „Eigenschaften“ (`window.panel { inspector }`) |
| `Mark` | `edit.cut`, `edit.copy`, `edit.duplicate`, `edit.delete` · `marks.stacking.above` / `.below` · `marks.save_set` · „Eigenschaften“ |
| `Guide` | `canvas.guide.lock` (diese Linie sperren/entsperren) · `canvas.guide.delete` · `view.guides.lock` · `view.guides.clear` |
| `Gutter` | `canvas.edit_value` (Inline-Maß öffnen, Abschnitt 7) · „Stege im Inspector“ (Inspector-Tab Layout, Sektion Stege) |
| `Block` | `canvas.block.align.center` / `.gripper` / `.side_lay` (`set_property` `/alignment` = `{ kind }`, `history-move-block`) · `canvas.edit_value` · „Blockausrichtung im Inspector“ |
| `Sheet` (Papier, leerer Raum) | `edit.paste` · `edit.select_all` · Druckart ▸ (`sheet.work_style.*`) · Bogenformat ▸ (`sheet.format`) · `sheet.orientation` · Hilfslinien ▸ (`view.guides.*`) · Ausrichten an ▸ (`view.snap.*`) · Zoom ▸ (`view.zoom_*`) |
| Lineal | Lineal-Ursprung ▸ (`view.ruler_origin.*`) · Einheit ▸ (`view.units.mm` / `.cm` / `.in` / `.pt`, `set_settings` mit `units`) |
Umsetzung (M8g-3): Die Einträge sind die Befehle der Registry mit Titel, Taste und Verfügbarkeit der Menüleiste. Befehle, deren Bedingungen nicht gelten, fehlen; Befehle, die es gibt und die noch nicht laufen, stehen ausgegraut mit dem Grund „noch nicht verfügbar“ im Menü, damit es von Anfang an seine Form hat. Die Befehle von „Seiten“ (`pages.*`) beurteilt das Menü eines Nutzens nach den Seiten in den gewählten Nutzen. Befehle, die den Treffer brauchen (`canvas.guide.*`, `canvas.edit_value`), tragen ihn als Argument. Eine gesperrte Linie trifft das Menü (zum Entsperren), ziehen lässt sie sich nicht; löschen lässt sie sich erst entsperrt. Das Menü öffnet sich mit der zweiten Maustaste; `Umschalt+F10` und die Menütaste folgen mit M8h. Ein Wechsel von Bogen, Layout oder Revision schließt das Menü.

Neue Befehle dieser Spec (ohne Menüeintrag, `commands.md` 13): `canvas.guide.lock`, `canvas.guide.delete` (beide `set_property` `/guides`, `history-guide`), `canvas.block.align.*`, `canvas.edit_value`, `view.units.*`.

## 10. Navigation
### 10.1 Mini-Navigator
Unten rechts auf der Fläche, 180 × 120 px, halbtransparent `surface-1`: die angezeigten Bogenseiten als Umrisse (Papier, Nutzen als Flächen ohne Bilder) und der sichtbare Ausschnitt als Rechteck in `accent`. Klick zentriert dort, Ziehen des Rechtecks verschiebt (`Viewport::pan_by`), Mausrad über dem Navigator zoomt um die Mitte der Fläche. Er blendet sich aus, wenn der ganze Inhalt sichtbar ist, und mit der Einblendung `navigator`.
### 10.2 Zoom und Trackpad
Mausrad, Pinch, Zwei-Finger-Verschieben, `Strg`+Pixel-Bildlauf wie Kern 3; `Strg+0/1/2`, `Strg+Plus/Minus` über `view.zoom_*`. Nach dem Wechsel des Bogens behält das Fenster Zoom und Lage relativ zur Papiermitte; ist das Papier größer oder kleiner, wird eingepasst. Zoom-Änderungen werden über 120 ms überblendet (aus bei reduzierter Bewegung).
### 10.3 Lineale
Oben und links, 20 px, Ursprung und Ecke aus `settings.ruler_origin` (Kern 5), Einheit aus `settings.units`. Die Mausposition erscheint als Markierung im Lineal und als x/y in der Statusleiste. In „nebeneinander“ gilt das Lineal der Seite unter dem Zeiger, sonst der aktiven Seite. Ziehen aus dem Lineal legt Hilfslinien an (Kern 8.2); Doppelklick auf das Lineal öffnet Lineal-Ursprung ▸.
### 10.4 Bogenwechsel
`sheet.next`/`previous`/`first`/`last`, Bogen-Navigation in der Kopfzeile und Bogenleiste (`panels-core.md` 4) gehen über `update_view`. Die Antwort `view_changed` setzt den Bogen in allen Fenstern; jedes holt dann `sheet` neu (Abschnitt 12).

## 11. Seiten ablegen, tauschen, Dateien und Assets ablegen
- **Seiten aus dem Seiten-Panel:** Ziehen trägt die Nutzlast `DragPayload::Pages(Vec<PageId>)` (Seiten in Auswahlreihenfolge; ist die gezogene Seite nicht ausgewählt, nur sie). Über dem Canvas markiert die App das Ziel: den Nutzen unter dem Zeiger oder, wenn er ausgewählt ist, alle ausgewählten mit Nummern der Reihenfolge; dazu der Hinweis aus `Gesture::hover` mit Werkzeug `assign`. Loslassen: `Gesture::drop_pages` → `Effect::Assign` → `assign_pages { doc, layout, sheet, pages, targets, if_revision }` (Lücke L1). Bei `assign-impossible`: Zeiger „nicht erlaubt“, kein Ziel, nach dem Loslassen keine Anfrage, Statusleiste zeigt den Hinweis 3 s.
- **Tauschen:** Werkzeug Zuweisen, Nutzen auf Nutzen: `Effect::Swap` → `swap_slots { doc, layout, sheet, a, b, if_revision }` (L1). Ohne Ziehen: `sheet.slots.swap` mit zwei ausgewählten Nutzen.
- **Ein Verlaufsschritt** je Ablegen bzw. Tauschen (`history-assign-pages`, `history-swap-slots`); Fehler `stale` → Toast nach `commands.md` 1.
- **Dateien aus dem System** (PDF, JPEG, PNG, TIFF) auf den Canvas: `start_task add_sources { doc, files, part, at: None }` mit dem ersten Teil des aktiven Layouts. `.spork`/`.sporkpack`: `file.open`.
- **Assets aus der Bibliothek** (`DragPayload::Asset(AssetRef)`): Markensatz → `marks.apply_set`; Markendefinition → wie das Marken-Werkzeug am Ablegepunkt (5.2) mit `def: Library`; Bogenformat → `sheet.format`; Presse/Papier → `set_property` `/sheet/press` bzw. `/sheet/paper` des aktiven Layouts; Ausgabeprofil → `set_property` Job `/output/profile`; Vorlage → `job.apply_template` mit dieser Vorlage. Andere Arten: Zeiger „nicht erlaubt“.

Umsetzung (M8g-4): Der Canvas liest, was ein Panel trägt (`DragPayload` im Zug-und-Ablege-Zustand des Toolkits), und die Dateiereignisse des Fensters; er zeichnet das Ziel und den Zeiger und fragt beim Loslassen. Seiten laufen über `Gesture::drop_pages`, eine Markendefinition über `place::click_mark` wie das Marken-Werkzeug, Dateien und die übrigen Assets gehen an die Shell (`add_sources` mit dem ersten Teil des gezeigten Layouts, denn ohne Teil kämen die Seiten nur in den Pool des Auftrags und kein Layout setzte sie; `set_property`; der Markensatz hängt an die Liste, die gelesen wurde, und nennt deren Revision, damit eine Änderung dazwischen als `stale` abgewiesen wird; Markensatz und Bogenformat holen vorher den Auftrag bzw. das Asset). Die Befehle `marks.apply_set` und `sheet.format` laufen noch nicht; das Ablegen setzt dieselben Werte mit eigenen Anfragen (`/mark_sets`, `/sheet/sheet_size` als feste Größe). Eine Vorlage lässt sich nicht ziehen, weil es für sie keine `AssetKind` gibt; `job.apply_template` bleibt beim Dialog. `.spork` und `.sporkpack` lösen `file.open` aus, das noch nicht läuft und es in einer Meldung sagt. Eine Falzart auf dem Bogen bedeutet nichts: Zeiger „nicht erlaubt“. Das Seiten-Panel, das die Nutzlast setzt, kommt mit M9; bis dahin setzen sie die Tests. Bei einem schreibgeschützten Auftrag sendet das Ablegen nichts (mit M8h). `sheet.slots.swap` läuft im Canvas auf den zwei gewählten Nutzen.

## 12. Mehrere Fenster und Ansichtszustand
| Zustand | Ort | gilt für |
|---|---|---|
| Auswahl, aktives Layout, aktiver Bogen, aktive Seite (Vorder/Rück), Werkzeug | Session (`ViewState`) | alle Fenster |
| Ansichtsmodus, Seitenmodus (nebeneinander, durchscheinend), Zoom und Lage, Einblendungen, Fang-Schalter und Toleranz, Bezug für Ausrichten, Mitschieben, Mess-Einheit, Optionen der Werkzeuge Marke, Text, Hilfslinie | App, je Fenster | ein Fenster |
| Hover, laufende Geste, Vorschau des Kerns, Hover-Karte | App, flüchtig | ein Fenster |
- In Vorder/Rück folgt das Fenster `active_side`. In nebeneinander und durchscheinend zeigt es beide; ein Klick auf eine Seite setzt `active_side` (`update_view show`), weil Pfeiltasten und Einfügen auf ihr arbeiten.
- Eine Geste gehört dem Fenster, in dem sie begann; die Transaktion gehört der App (Session 4.3). Andere Fenster zeigen das Ergebnis über `imposed_changed`. Schließt ein Fenster, solange seine Geste eine Transaktion offen hält, bricht die App sie ab (`cancel_tx`); wartet die Geste noch auf die Antwort auf `begin_tx`, geht der Abbruch hinaus, sobald sie da ist. Wird das Dokument geschlossen, ist die Transaktion mit ihm verschwunden. Dasselbe gilt, wenn das Hauptfenster zu einem anderen Dokument wechselt: es zeichnet nur dessen Fläche, also endet die Geste des verlassenen Dokuments mit dem Wechsel, und was sie noch zurückhielt, geht hinaus. Ebenso, wenn ein Fenster seine Fläche gar nicht mehr zeichnet (ein Arbeitsbereich ohne Canvas-Bereich wie „Seiten“, ein anderer Reiter eines herausgelösten Fensters, ein geschlossener Bereich): das nächste Bild des Fensters beendet die Geste der nicht gezeichneten Fläche. Ein herausgelöstes Fenster eines Arbeitsbereichs, der nicht mehr gezeigt wird, läuft gar kein Bild mehr: die Fensterplanung der App beendet dessen Geste, und die Fläche bleibt bei ihrem Arbeitsbereich. Die Befehle auf allen Hilfslinien des Layouts (`view.guides.lock`, `view.guides.clear`) betreffen das Layout, nicht den Bogen: sie gehen in jedem Ansichtsmodus hinaus, auch im Schema, in der Übersicht, in der Leseansicht, in der Ausgabevorschau und bei den Farbauszügen, und warten nicht auf die Rückkehr zum Bogen. Eine Hilfslinie mit Position aus dem Feld des Werkzeugs braucht das Lineal des Bogens: in einem anderen Modus entfällt die Anforderung, sie wird bei der Rückkehr nicht nachgeholt.
- **Speichern:** je Auftrag in `workspace-state/<job-id>.json` (`session-rpc.md` 7.1): je Fenster die Werte der zweiten Zeile, der Zoom in Prozent und die Mitte der Fläche in Bogenkoordinaten des aktiven Bogens. Geschrieben beim Schließen des Dokuments und beim Beenden, gelesen beim Öffnen; fehlt die Datei oder ist sie ungültig, gelten die Vorgaben (Modus Bogen, nebeneinander, Preset Standard, eingepasst). Die Datei enthält keine Inhalte des Auftrags außer IDs.

## 13. Leistung
- **Budgets** (Plan 9.4, 7.1 Nr. 9): Pan/Zoom 60 fps (≤ 16 ms je Bild) mit 64 Nutzen und Marken; Eingabe bis sichtbares Ergebnis < 50 ms (von `dispatch` bis zum Bild mit der neuen Revision); erstes Seitenbild < 300 ms nach dem Öffnen.
- **Neu zeichnen nur bei Änderung:** Die App fordert ein neues Bild nur bei Eingabe, Session-Nachricht, eingetroffener Kachel oder laufender Überblendung an (`request_repaint` über den Wecker, `session-rpc.md` 11). Ohne Ereignis kein Bild.
- **Zwischenspeicher je Bogenseite:** Geometrie der Szene, Marken-Pfade (zu Linien aufgelöst) und Beschriftungen werden einmal je (Revision des Ausschnitts, Einblendungen, Zoomstufe auf Faktor 2 gerundet) in Weltkoordinaten aufgebaut; je Bild wird nur transformiert.
- **Ausschnitte:** höchstens eine `get_slice sheet`-Anfrage je angezeigter Seite unterwegs; kommt währenddessen ein neues `imposed_changed` für das Layout, wird nach der Antwort sofort neu angefordert. Während einer Geste sendet der Kern höchstens einen `dispatch` je Bild (Kern 8.1 Nr. 3); die App ruft `flush` einmal je Bild.
- **Vorladen:** 200 ms nach der letzten Eingabe holt die App `sheet` für den nächsten und vorigen Bogen und deren Stufe 0.
- **Messung:** ein Benchmark `app/benches/canvas.rs` (oder ein Messprogramm wie `measure.rs` des M1-Spikes, in der Git-Historie bis `bd8d0fe`) mit einem erzeugten Bogen: 64 Nutzen im Raster 8 × 8, 200 Marken, alle Einblendungen, Seitenbilder der Stufe 1 als einfarbige Texturen; Pan über 2 s und Zoom von 25 % auf 400 %. Gemessen werden Bildzeit (Median und 95. Perzentil) und die Zeit von `dispatch` bis Bild mit einer `MockSession`-Antwort. Die CI prüft die Budgets wie in 9.4.

## 14. Barrierefreiheit
- **Bedienhilfen-Baum (AccessKit):** Die Fläche ist eine Gruppe mit dem Namen „Bogen 3 von 12, Vorderseite, Inhalt · Layout 1“. Darunter je angezeigter Seite eine Gruppe, darin je Nutzen ein Knoten (Rolle `ListItem`, auswählbar, Zustand ausgewählt) mit dem Namen „Nutzen 5, Seite 12, Broschüre.pdf Seite 14, Bogen 3 Vorderseite“ (U2) und den Prüfmeldungen als Beschreibung; danach je Marke ein Knoten „Marke: Schnittmarken“. Hilfslinien und Stege haben Knoten nur, wenn sie fokussiert sind.
- **Tastatur:** `Tab`/`Umschalt+Tab` gehen durch die Nutzen der aktiven Seite in Index-Reihenfolge, danach durch die Marken; `Leertaste` wählt (mit `Umschalt` hinzufügen, mit `Strg` umschalten), Pfeiltasten verschieben die Auswahl (Kern 8.2), `Enter` auf einem Maß öffnet die Inline-Bearbeitung, `Umschalt+F10` das Kontextmenü, `F6` verlässt den Canvas (`shell.md`). Der Fokus ist als 2 px Rahmen in `accent` mit Abstand sichtbar.
- **Alternative ohne Canvas:** Das Struktur-Panel (`panels-core.md` 6) erreicht jeden Nutzen und jede Marke; die Auswahl ist synchron. Jede Geste hat einen Weg ohne Ziehen: Inspector-Felder, Werkzeugoptionen (6.1, 6.6), Inline-Maße, Menübefehle.
- Bewegung: Überblendungen aus, wenn das System reduzierte Bewegung verlangt.

## 15. Abnahmetests
Interaktionstests über `egui_kittest` mit `MockSession` (Aufnahmen in `fixtures/mock-session/`); Bild-Snapshots nach README 3.6. Jeder Test prüft die gesendeten Anfragen.
1. **Modi:** je Ansichtsmodus ein Snapshot mit `booklet-saddle-16` (Bogen in allen vier Seitenmodi, Übersicht, Leseansicht, Ausschießmuster); Ausgabevorschau mit festem Vorschaubild und sichtbarem Hinweis „Geometrie exakt · Farbe näherungsweise“; Separationen zeigt den Platzhalter; Taste `7` öffnet das Panel 3D. Tasten `1`–`7` wirken nicht, wenn ein Eingabefeld den Fokus hat.
2. **Übersicht:** `large-500-sheets` – nur sichtbare Zellen fordern `sheet` an (höchstens 16 gleichzeitig); Bildlauf bis zum Ende ohne Bild über 16 ms im Benchmark; Klick sendet `show`.
3. **Ausschießmuster:** Platzhalterseiten einer Vorlage zeigen „n“, „n−1“ in der zweiten Hälfte.
4. **Kacheln:** Stufenwahl bei 25 %, 100 %, 400 % (Stufe 1, 2, ≥ 3); Platzhalter vor dem ersten Bild; Worker-Absturz (Test-Worker, der bei einer Seite abbricht) → Neustart, zweiter Fehler → Text „konnte nicht gerendert werden“ und ein Toast; ohne PDFium Hinweis in der Statusleiste; Cache-Schlüssel ändert sich mit der SHA-256; Disk-Cache mit Grenze 1 MB verdrängt die ältesten Einträge.
5. **Einblendungen:** je Preset ein Snapshot (`booklet-saddle-16`, `sig-creep` für Bundzuwachs, `marks-custom` für Marken unter/über dem Inhalt); Schnitt durchgezogen, Falz gestrichelt, Greiferrand schraffiert auch im Graustufen-Snapshot unterscheidbar.
6. **Jede Geste ein Verlaufsschritt:** je Geste aus Kern 8.2 und 5.3 eine Folge Drücken–Ziehen (mehrere Bilder)–Loslassen gegen `MockSession` (`cards-step-repeat`, `step-overrides`, `sig-creep`, `manual-free`, `marks-custom`): genau ein `begin_tx` mit Revision, `dispatch` mit absoluten Werten, ein `commit_tx`; `Esc` sendet `cancel_tx`. Zusätzlich gegen eine echte Session: nach `undo` ist der Auftrag bytegleich.
7. **Veraltete Szene:** `begin_tx` mit `stale` beendet die Geste ohne `cancel_tx`, Statusleiste zeigt `stale`.
8. **Marke und Text:** Klick mit dem Werkzeug Marke im rechten oberen Neuntel sendet `add_mark` mit Anker oben rechts und nach innen gerichtetem Versatz; Text-Werkzeug fokussiert danach das Feld Text-Template.
9. **Hilfslinien:** Anlegen aus dem Lineal, mit dem Werkzeug und über das Positionsfeld; Löschen über das Kontextmenü; gesperrte Linie ist nicht ziehbar.
10. **Inline-Maße:** Doppelklick auf einen Steg in `cards-step-repeat` und Eingabe „4mm+1“ sendet `/generator/spacing/h` = 5 mm; Steg mit `gutter-fixed` zeigt keinen Stift; Rand bei nicht verschiebbarem Block nicht bearbeitbar; `Esc` sendet nichts.
11. **Zuweisen und Tauschen:** Seiten aus dem Seiten-Panel auf einen ausgewählten Nutzen in `nup-2x2-duplex` senden `assign_pages` mit allen ausgewählten Zielen in Auswahlreihenfolge; Ablegen auf `gang-mixed` und `tiling-poster` sendet nichts und zeigt `assign-impossible`; Nutzen auf Nutzen sendet `swap_slots`.
12. **Ablegen aus der Bibliothek:** Markensatz sendet `set_property` `/mark_sets`; Bogenformat sendet `/sheet/sheet_size` (`library`).
13. **Hover-Karte:** in `spreads-split` und `issues` alle Zeilen 1–9 vorhanden, wo Daten da sind; erscheint nach 500 ms, nicht während einer Geste.
14. **Kontextmenüs:** je `ItemId` die Liste aus Abschnitt 9; nicht verfügbare Befehle fehlen; Rechtsklick auf einen nicht ausgewählten Nutzen wählt ihn allein aus.
15. **Mehrere Fenster:** zwei Fenster, Auswahl im einen erscheint im anderen; Zoom, Modus und Einblendungen bleiben je Fenster verschieden; `workspace-state` übersteht Schließen und Öffnen.
16. **Schreibgeschützt:** `read-only` – Gesten, Inline-Maße und Ablegen senden nichts; Hinweis in der Statusleiste.
17. **Barrierefreiheit:** Baum mit Namen nach Abschnitt 14 für `nup-2x2-duplex`; Auswählen und Verschieben eines Nutzens nur mit der Tastatur ergibt dieselben Anfragen wie mit der Maus.
18. **Leistung:** Benchmark aus Abschnitt 13 innerhalb der Budgets auf den CI-Runnern; Eingabe-bis-Bild < 50 ms.
