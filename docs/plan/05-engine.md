# 05 – Imposition-Engine (`spork-engine`)

> Modell: **Opus** (M3, M4, M5). Jeder Algorithmus hier bekommt Property-Tests (Invarianten) + Golden-Snapshots (Kap. 09).

## 5.1 Pipeline
```
Job + SourceMeta + Library + RenderContext
 → validate()                      // Schema- & Domänenregeln → Issues (Errors brechen nicht ab, wo möglich)
 → resolve_pages()                 // LogicalPages → effektive Seitengeometrie (Boxen, Rotate, UserUnit, PageAdjust)
 → for each Layout (parallel, gecacht per Hash):
      plan_sheets()                // Signaturplan / Bogenanzahl / Stapel
      generate_slots()             // Generator → Slot-Vorlagen je Bogenseite
      apply_overrides()            // Überschreibungen des Benutzers (4.4)
      assign_content()             // logische Seite → (Bogen, Seite, Slot)
      compute_placements()         // CTM, Clip, Creep, Bleed-Generierung
      resolve_marks()              // MarkDefs → MarkGeom (inkl. Variablen, Kollisionen)
      cut_and_fold_lines()         // Schnitt- & Falzlinien (für Marken, JDF, CIP3, Schnittplan)
 → apply_duplex_registration()     // Duplex-Passerkorrektur (Versatz/Drehung/Maßstab/Scherung je Bogenseite)
 → stats() + checks()              // JobStats, Issues
 → ImposedJob
```
Performance-Ziel: 1.024 Seiten / 64 Bögen komplett < 50 ms; einzelnes Layout nach Parameteränderung < 10 ms.
Die Pipeline ist zweistufig: `plan()` liefert Bogenstruktur und Statistik, `sheet(i)` die Platzierungen und Marken eines Bogens bei Bedarf (siehe 4.8). So bleiben auch Aufträge mit 100.000 Datensätzen im Speicher klein.

## 5.2 Seitengeometrie & Platzierungsmathematik
1. **Effektive Seite:** `PageBoxes::effective()` (Rotate + UserUnit angewandt). Referenz für Platzierung ist die **TrimBox** (Fallback-Kette, Issue `I_TRIMBOX_FALLBACK`).
2. **Verfügbarer Anschnitt je Kante** = `BleedBox − TrimBox` (geclippt auf MediaBox). **Gewünschter Anschnitt** kommt aus Slot/StripCell (`BleedSpec`: BleedBox der Seite oder fester Wert je Kante, optional mit Obergrenze). **Wirksamer Anschnitt** = min(verfügbar, gewünscht, Obergrenze); ein negativer Wert beschneidet innerhalb des Endformats (z. B. weiße Randlinien gelieferter Seiten). Ist verfügbar < gewünscht → `W_BLEED_MISSING` (+ Angebot Bleed-Generierung 5.12).
3. **Slot-Abbildung:** `CTM = T(slot.origin) · R(slot.rotation) · A(anchor, scale_mode, offset) · S(scale) · T(−trim.origin) · PageRotate · UserUnit`. Unit-Test: Trim-Ecken der Quelle landen exakt auf Slot-Ecken (±1e-6 pt).
4. **Clip-Pfad** = Slot-Trim erweitert um den wirksamen Anschnitt je Kante. **Nachbarregel:** Ist der Steg zum Nachbarn < Summe beider Anschnitte, wird an der **Stegmitte** gekappt (kein Überdrucken des Nachbarn); bei Steg 0 (Kopf-an-Kopf ohne Kopfsteg) ist der Anschnitt dort 0 → Issue `W_BLEED_CLIPPED_BY_NEIGHBOR` nur, wenn die Quelle dort Inhalt im Anschnitt hätte (Info-Level).
5. **Skalierung:** `None | Fit | Fill | Stretch | Percent` → `W_SCALED` mit Faktor. Fehlt einer Seite Anschnitt, ergänzt ihn die Anschnitt-Erzeugung (5.12), im Modus *Skalieren* durch minimales Vergrößern; der Faktor erscheint in derselben Meldung.
6. **Gemischte Seitenformate:** Slot-Größe pro Layout fest; abweichende Seiten → Anker + Skalierregel; Issue `W_PAGE_SIZE_MISMATCH` mit Differenz. Seiten mit abweichendem Format kann die Seitenverteilung (5.16) automatisch auf eigene Layouts legen.

## 5.3 Falzsimulation (Signaturen)
**Ziel:** Für jedes Falzschema aus Falzfolge → für jede Zelle der Planobogen-Vorder-/Rückseite: Seitennummer (Folio) + Kopfrichtung (0°/180°, bei Kreuzbruch-Varianten auch 90°/270°).
1. Bogen = Raster aus Zellen (Spaltenbreiten/Zeilenhöhen aus Paneelregeln, z. B. Wickelfalz: inneres Paneel −2 mm).
2. Jede Zelle trägt eine affine Transformation (inkl. Spiegelung) + Schichtindex. Ein **Falz** (Achse, Position, Richtung, welche Hälfte bewegt wird) spiegelt die bewegten Zellen an der Falzlinie, kehrt ihre Schichtreihenfolge um und legt sie auf den Stapel.
3. Nach allen Falzen: Stapel von Lagen. Der Bund ist die vom Schema bestimmte Falzkante (`spine_fold_index`, Standard: letzter Falz). Kopf/Fuß/Vorderkante werden beschnitten → jede Lage = 1 Blatt.
4. Blatt *i* (von oben) → Seiten `2i+1` (oben liegende Fläche, recto) und `2i+2` (verso). Bei `reading_direction = Rtl` gespiegelt; bei Kopfbindung (`Binding::HeadBind`) Bund oben.
5. Kopfrichtung je Zelle = Rotationsanteil der inversen akkumulierten Transformation relativ zur Leserichtung.
6. **Testorakel:** Daten-Katalog der CIP4-/JDF-Falzschemata (F2-1 … F64-2, Pagination Catalog) als JSON im Repo; Property-Test: Simulation reproduziert jede Katalogbelegung. Zusätzlich Invarianten: jede Seite 1..P genau einmal; Recto/Verso einer Zelle sind aufeinanderfolgend; Seiten im Bund-Paar ergeben bei Rückstichheftung die Summe P+1.
7. **Falzbogen ≠ Druckbogen:** Mehrere Falzbögen pro Druckbogen (`n_up`), z. B. 2×F8 im Umschlagen = 16 Seiten auf einer Form. Anordnung der Blöcke auf dem Bogen über `StripCellParams` (Kopfsteg, Bundsteg/Fräsrand, Vorfalz, Frontbeschnitt; Ausrichtung der Blöcke Kopf an Kopf, Kopf an Fuß oder automatisch über `orientation_policy`). `block_content` legt fest, was die Blöcke tragen: **weitere Falzbögen** (mehr Seiten je Form), **denselben Falzbogen noch einmal** (Doppelnutzen: doppelte Ergiebigkeit, danach Trennschnitt) oder **Kommen und Gehen** (zwei Exemplare Kopf an Fuß, 1.x).

## 5.4 Signaturplan, Sammeln, Mehrteiler
- **Signaturplan „Auto“:** Gegeben N Seiten, Teile, erlaubte Schemata (aus Presse/Falzmaschine), Ziel-Gewichte → Kombination wählen, die minimiert: (Vakatseiten, Anzahl Formen/Platten, Anzahl Falzbögen, kleine Falzbögen ≠ am Ende). Beispiel 52 S.: `3×F16 + 1×F4` vs. `F32 + F16 + F4`. Exakte Suche (kleiner Suchraum, DP über Seitenzahlen). Positionierung kleiner Bögen: Ende | Mitte (Rückstich) | Anfang – konfigurierbar.
- **Vakatseiten:** Auffüllen am Ende | vor letzter Seite (U4 bleibt U4) | an definierten Positionen; Issue `I_BLANKS_ADDED(n)`.
- **Sammeln:** *Zusammentragen* (Klebebindung/Fadenheftung): Falzbogen k = Seiten `[k·P, (k+1)·P)`. *Ineinanderstecken* (Rückstich): Falzbogen k (von außen) = erste Hälfte vorn ab `k·P/2`, zweite Hälfte von hinten. Mischformen (mehrere ineinandergesteckte Lagen, die zusammengetragen werden) über `collect`-Baum.
- **Lagen (`sheets_per_section`):** Eine Lage besteht aus n Druckbogen, die gesammelt und als Stapel gefalzt werden (Digitaldruck, Fadenheftung, Handbuchbinderei). Grenzfälle: n = 1 bei Klebebindung, n = alle Bogen bei Rückstichheftung. Die Falzsimulation rechnet mit n Papierlagen je Falzschritt; der Bundzuwachs beginnt mit jeder Lage neu.
- **Mehrteiler:** Umschlag (4 Seiten U1–U4, eigenes Papier, Rückenbreite = Blattzahl × Papierdicke + Zugabe, optional Klappen) + Inhalt; je Teil eigenes Layout. Rückenbreite wird live aus Papierdaten berechnet und in Umschlag-Layout + Marken (Rillmarken) übernommen. Der Umschlag kommt als vier Einzelseiten **oder als Montagefläche** (eine Seite mit U4 + Rücken + U1, optional eine zweite für die Innenseiten, optional mit Klappen). Weicht die gelieferte Rückenbreite von der berechneten ab → `W_SPINE_WIDTH_MISMATCH` mit Differenz und dem Angebot, den Rücken mittig auszugleichen.

## 5.5 Druckarten / Rückseitenberechnung
| WorkStyle | Rückseite | Formen |
|---|---|---|
| Simplex | keine | 1 |
| WorkAndBack | eigene Form; Slots gespiegelt um vertikale Bogenmitte | 2 |
| WorkAndTurn | gleiche Form; Bogen um vertikale Achse gewendet; Greifer bleibt, Seitenmarke wechselt | 1 |
| WorkAndTumble | gleiche Form; Bogen um horizontale Achse gestülpt; Greifer wechselt → Inhalt 180° | 1 |
| Perfecting | eigene Form; die Maschine wendet um die horizontale Achse (Geometrie wie Umstülpen), der Greifer der Rückseite liegt an der Gegenkante | 2 |
| WorkAndTwist | Bogen 180° gedreht, gleiche Seite (Sonderfall) | 1 |
- Rückseiten-Slots werden **immer** durch die Wende-Transformation aus der Vorderseite berechnet → Passer Vorder/Rück garantiert (Property-Test: für jeden Nutzen deckt sich Rückseiten-Trim nach Rückwendung mit Vorderseiten-Trim).
- **Kopfbindung** (`HeadBind`): beim Umklappen Rückseite zusätzlich 180°, beim Wenden ohne Zusatzdrehung (5.8).
- **Plattenbezug (CTP):** Bogen auf Platte positioniert mit Plattenbezug (Greiferkante), Ausgabe wahlweise Bogen- oder Plattenformat (MediaBox = Platte, TrimBox = Bogen).
- **Ergiebigkeit:** Umschlagen, Umstülpen und Doppelnutzen liefern mehrere Exemplare je Bogen. `run_length = ceil(Auflage / Ergiebigkeit) + Zuschuss`; der Zuschuss (fix + Prozent) kommt aus Presse und Weiterverarbeitung (4.7).
- **Duplex im Digitaldruck:** Die Wendeart der Presse (lange oder kurze Kante) bestimmt die Standard-Drehung der Rückseite in der Ausgabe. Sie ist je Presse hinterlegt (4.7) und im Ausgabeprofil übersteuerbar.

## 5.6 Step & Repeat (Nutzen)
- **Auto-Fit:** max. Zeilen×Spalten im druckbaren Bereich (Bogen − Greifer − nicht druckbare Ränder − Markenraum), getrennte Stege H/V, Anschnitt je Nutzen; Varianten: alle 0°, alle 90°, **gemischt (Dutch Cut: Block hochkant + Restblock quer)**, **zeilenweise Rotation**. Ergebnisliste nach Nutzenzahl, dann Schnittanzahl.
- **Auto-Bogengröße** (`sheet_size: FromLayout{margins}`): Nutzenblock plus Ränder ergeben das Bogenformat, z. B. im Großformat von der Rolle.
- **Muster Vorderseite:** gleiche Seite | pro Zeile/Spalte | Sequenz (1, 2, 3 … über die Slots; mit k Kopien je Seite 1, 1, 2, 2 …; `PageAdjust.copies` übersteuert k für einzelne Seiten) | Matrix.
- **Muster Rückseite:** Duplex-Paare (Seite 2n+1 vorn → 2n+2 hinten, passergenau gespiegelt) | gleiche Rückseite für alle Nutzen (frei wählbare Quellseite, z. B. Visitenkarten mehrerer Personen mit derselben Rückseite) | keine | eigene Matrix.
- **Letzter Bogen (`fill_last_sheet`):** Restplätze bleiben leer oder werden zyklisch ab der ersten Seite weiterbelegt (Nutzenware ohne Leerstellen).
- **Ausrichtung des Blocks:** zentriert | an Greifer | an Anlage | Offset; Stege „auto verteilen“ oder fix; Ausrichtung je Achse getrennt. Zeilenhöhen und Spaltenbreiten lassen sich einzeln setzen (`row_heights`, `col_widths`), sonst gilt `slot_size`.
- **Raster per Schrittweite:** Statt Stegen lassen sich Rand und Schrittweite (Pitch) angeben, so wie sie in Datenblättern von Etikettenbögen stehen. Die Bibliothek bringt gängige Etikettenraster mit.

## 5.7 Schneiden & Stapeln
- N Items, k Slots/Bogen, S = ceil(N/k) Bögen; Slot j auf Bogen s ⇒ Item `j·S + s` (Reihenfolge: zeilen-/spaltenweise oder Schlange; bei Schlange wechselt die Belegungsrichtung je Reihe). Nach Schnitt und Aufeinanderlegen der Stapel in Slot-Reihenfolge ⇒ fortlaufend.
- **Stapelhöhe begrenzen** (`max_stack`): Bogen je Stapel nach der Einlegehöhe des Planschneiders (z. B. 500 Bogen); längere Läufe ergeben mehrere Blöcke.
- **Mehrere Einzelstücke je Nutzen** (`items_per_slot`, z. B. drei Gutscheine auf einer gelieferten Seite; Nummer und Datensatz zählen je Stück).
- Duplex (Paare), Kopien je Item, Leerplätze am Schluss oder gleichmäßig verteilt (`blank_slots`).
- Kombinierbar mit **Nummerierung** (Counter-Marke folgt Item-Index) und **VDP** (Datensatz folgt Item-Index).
- **Reihenmodus (`sequential_lanes`, `lane_axis`):** für Schneid- und Rillautomaten, die Bogen für Bogen abarbeiten. n Nutzenreihen (waagerecht oder senkrecht) werden innerhalb des Bogens fortlaufend belegt und über die Bögen gestapelt.

## 5.8 N-up fortlaufend; Kopfbindung
- Fortlaufende Seiten auf Raster (Z-/N-Reihenfolge oder frei definierbar), Wiederholung wie in 5.6 (Kopien je Seite, letzter Bogen leer oder zyklisch aufgefüllt); Duplex: Rückseite passergenau.
- Kopfbindung (`Binding::HeadBind`) für Kalender und Blöcke, zwei Arten der Rückseite:
  - **Umklappen** (`Rotated180`): Die Rückseite von Blatt i trägt die nächste Seite, 180° gedreht (z. B. Wandkalender mit Bild über dem Kalendarium).
  - **Wenden** (`Reversed`): Die Rückseite von Blatt i trägt Seite N+1−i, ohne Zusatzdrehung (Kopf an derselben Kante wie die Vorderseite). Man blättert durch und dreht den Block am Ende um (z. B. Tischaufsteller).
  - Dazu Deckblatt- und Rückpappen-Logik und der Lochungsrand (Wire-O, `hole_margin`) als Steg.

## 5.9 Sammelform / Ganging (Rechteck-Nesting)
- **Items:** `{ Seite(n), Trim, Bleed, Menge, Rotation erlaubt, Laufrichtungs-Bindung, Priorität/Termin, gleiche Papiersorte }`.
- **Phase 1 – Mustergenerierung:** MaxRects-BSSF/BAF + Skyline + Guillotine-Split (wenn `guillotine_only`), mehrere Heuristik-Seeds, Sortierungen (Fläche, längste Kante), Rotationen; Ergebnis = Kandidatenmuster (welche Items wie oft auf einem Bogen).
- **Phase 2 – Auflagenplanung:** Ganzzahliges Problem „Muster × Druckauflage deckt Mengen mit min. Bögen + Überproduktionsstrafe + Rüstkosten je Muster“ → LP-Relaxation (eigener kleiner Simplex oder `good_lp` mit `minilp`, MIT/Apache) + Rundung + lokale Suche. Begrenzung: max. Musteranzahl (Formen).
- **Ausgabe:** mehrere Layouts mit Auflage je Layout, Überproduktion je Item, Nutzung %.
- **Manuelle Korrektur:** Freie Montage mit Snapping/Ausrichten/Verteilen; Engine prüft Überlappung (`E_SLOT_OVERLAP`) und Guillotine-Schneidbarkeit (`W_NOT_GUILLOTINE_CUTTABLE`).
- **Später (2.x):** Freiform-Nesting (Stanzkonturen, No-Fit-Polygone), Rollen-/Bahnplanung.

## 5.10 Kacheln (Poster)
- Große Seite → Kacheln passend in druckbaren Bereich; Überlappung, Klebekante (welche Seite), Ausrichtungsmarken auf Überlappung, Beschriftung (A1, A2 …, Zeile/Spalte), Reihenfolge; gleiche Kachelgröße vs. Randkacheln kleiner. Placement = Seite mit Clip auf Kachelbereich.

## 5.11 Bundzuwachs / Verdrängung (Creep)
- **Methode:** Verschieben | Skalieren | Aus. *Verschieben:* Der Inhalt jedes Blatts rückt um die Differenz seines Bundzuwachses zu dem des Nullpunkt-Blatts Richtung Bund; das Nullpunkt-Blatt (`zero_leaf`, von außen oder vom Ende gezählt, Standard: äußerstes Blatt) bleibt stehen, ein mittleres Blatt halbiert den größten Versatz. *Skalieren:* Der Inhalt jedes Blatts wird in der Breite um seinen Bundzuwachs verkleinert.
- **Betrag:** `creep(leaf) = Lagen außerhalb dieses Blatts am Bundfalz × Papierdicke × Faktor` (Faktor Standard 1.0; optional π/2-Modell); bei Rückstich über alle ineinandergesteckten Bögen, bei Klebebindung innerhalb jedes Falzbogens. Eine Tabelle je Blatt ersetzt die Formel.
- **Kalibrierhilfe:** Aus dem gemessenen Versatz des innersten Blatts (Blindmuster) löst die Engine die Formel nach dem Faktor auf.
- **Blattzählung:** je Teil über Layoutgrenzen hinweg (5.16), innerhalb der Sammeleinheit aus 5.4 (Rückstich: alle ineinandergesteckten Bögen; Lage bzw. Falzbogen bei Klebebindung).
- Visualisierung: Pfeile + Werte im Canvas, Tabelle im Inspector.

## 5.12 Anschnitt: Clipping & Erzeugung
- **Clipping** siehe 5.2.4.
- **Anschnitt erzeugen** (für Seiten ohne oder mit zu knappem Anschnitt; `BleedChoice::Generate{mode, width}`): *Spiegeln* – dieselbe Seite wird zusätzlich 8× (4 Kanten, 4 Ecken) gespiegelt platziert und auf den Anschnittstreifen geclippt (vektorerhaltend, keine Rasterung); *Strecken* – Randstreifen (z. B. 1 mm) wird auf Anschnittbreite skaliert; *Skalieren* – Seite minimal vergrößern, bis ihr vorhandener Anschnitt (ohne BleedBox: ihr Endformat) den gewünschten Anschnitt des Slots deckt. Pro Seite/Quelle/Layout wählbar, Vorschau sofort.
- Issue, wenn erzeugt: `I_BLEED_GENERATED(mode)`; Bericht listet Seiten.

## 5.13 Markenauflösung
- MarkDef × RepeatRule (pro Bogen | pro Seite | pro Nutzen | pro Falzbogen | pro Schnitt-/Falzlinie | entlang einer Kante im Abstand x) × Visibility (Bedingung als Ausdruck; Vorgaben für häufige Fälle: Vorder-/Rückseite/beide, erster/letzter Bogen, Teil) → MarkGeom.
- **Regelbasierte Marken:** Bedingungen als einfache Ausdrücke `visibility: "work_style == 'WorkAndTurn' && sheet.index == 1"`; eigener Mini-Ausdrucks-Evaluator (gleicher Parser wie Einheiten-Mathe, erweitert um Vergleiche/Logik). So passt ein Markensatz zu jeder Druckart und Bogenzahl.
- **Jede Marke:** Drehung (`rotation`, auf der Rückseite abweichend `rotation_back`); Versatz (`shift`) als Ausdruck über `sheet.index` und `signature.index`, z. B. `3mm * signature.index` (die Marke wandert je Falzbogen und zeigt die Reihenfolge am Stapel); unter oder über dem Seiteninhalt (`stacking`, 6.4); optional Freistellrand (`knockout`). Die Indizes zählen je Teil über alle seine Bögen und über Layoutgrenzen hinweg (5.16).
- **Schnitt & Falz:** **Schnittmarken** pro Nutzen-Ecke, Länge/Abstand/Strichstärke, nur im Steg/Außenbereich (keine Marke über Nachbar-Inhalt), innere Marken unterdrücken bei Steg < Schwelle; **Falzmarken** aus `fold_lines`; **Flattermarken** am Bundrücken je Falzbogen treppenförmig (Position = Start + Index × Stufe).
- **Passer & Kontrolle:** **Passkreuze** mittig an Bogenkanten (Form aus der Bibliothek, u. a. Kreuz, Kreis, Stern), **Seitenmarke/Greifermarke**, **Farbkontrollstreifen** dynamisch aus den in den Quellen benutzten Prozess- und Sonderfarben (aus PDF-Analyse), mit Tonwertstufen und optional Graubalken (Grauflächen aus C, M und Y neben Schwarz), oder externe PDF-Kontrollstreifen.
- **Beschriftung & Daten:** **Bogenbeschriftung** und Textmarken (Text-Template; optional Rahmen mit Umbruch und automatischem Verkleinern; Ausrichtung; Sonderzeichen und Symbole über Unicode und Symbolschriften), **Nummerierung** (5.17), **Barcodes und 2D-Codes** (libzint, als Vektorpfade).
- **Grafik:** **Formen** (`Shape`: Linie, Rechteck, Ellipse mit Kontur und Füllung; zusammengesetzte Formen wie das Kreuz sowie Streifen über die volle Bogenbreite oder -höhe als Formvorlagen in der Bibliothek), **Bild- und PDF-Marken** (Seite der Datei wählbar, auf der Rückseite gleich oder gespiegelt).
- **Schneidesysteme:** **Passermarken für Schneideplotter und Schneid-/Rillautomaten** (`CutterRegistration`; Profile: Duplo, Kongsberg, Mimaki, Summa OPOS, Zünd, generisch).
- **Kollisionsprüfung:** Marke überlappt Nutzen-Inhalt → `W_MARK_OVERLAPS_CONTENT`; Marke außerhalb des druckbaren Bereichs → wird dort gekappt und als `W_MARK_CLIPPED` gemeldet.
- Registerfarbe = `Separation /All` (Alternate DeviceCMYK 1 1 1 1). Marken optional auf eigener Ebene (OCG „Spork – Marken“), damit sie im RIP oder PDF-Betrachter ausblendbar sind.

## 5.14 Auto-Planung / Layout-Vorschläge
- **Eingabe:** Produktabsicht (Endformat, Seitenzahl, Bindung, Auflage, Farbigkeit) + verfügbare Pressen/Papiere/Falzschemata (Bibliothek, filterbar).
- **Suche:** Pressen × Bogenformate × Ausrichtungen × (Signaturpläne | Nutzenraster) × Druckarten. Harte Regeln: passt in druckbaren Bereich inkl. Marken, Laufrichtung (Bücher: parallel zum Bund – als Regel, im Einzelfall überschreibbar), Falzmaschinen-Fähigkeit.
- **Kostenmodell** (konfigurierbar, alle Gewichte im UI): Druckauflage (mit Ergiebigkeit und Zuschuss) × Papierpreis, Platten × Plattenpreis, Rüstkosten je Form, Kosten je Druck (Klickpreis im Digitaldruck), Falzbögen und Falzschritte, Schnitte. Ohne Preise → normalisierte Punkte.
- **Plattenzahl** = Summe der Farbauszüge je Form. Ohne Separations-Worker ist sie eine Schätzung aus den benutzten Farbräumen (CMYK = 4, plus Sonderfarben); mit Worker ist sie exakt. Die Anzeige kennzeichnet, welcher Fall vorliegt.
- **Ausgabe:** Top-N Vorschläge mit Mini-Vorschau, Kennzahlen (Bögen, Formen, Nutzung %, Schnitte), „Warum?“-Erklärung. Übernahme = Layout erzeugen (undo-bar).

## 5.15 Duplex-Passerkorrektur (Digitaldruck)
- Je Presse und Bogenseite eine affine Korrektur (Versatz x/y, Drehung, Maßstab x/y, Scherung), im Bogen-Setup übersteuerbar (`back_registration`); angewandt als letzte Bogen-Transformation nur in der Ausgabe (nicht in Geometrie/JDF). Der Passerfehler zwischen Vorder- und Rückseite ist im Duplex-Digitaldruck je Presse und Papier wiederholbar und lässt sich deshalb vorab ausgleichen.
- **Kalibrierung:** Die Engine erzeugt einen Passer-Testbogen im Bogenformat der Presse; der Bediener druckt ihn duplex und trägt die abgelesenen Abstände der Messlinien ein; die Engine berechnet daraus die Korrekturwerte.

## 5.16 Seitenverteilung auf Layouts
- Ein Job kann beliebig viele Layouts haben. **Zuordnungsregeln** (deklarativ in `Assignment`): nach Seitenbereich, nach Seitenformat (gemischte Formate automatisch trennen), nach Bogenzahl. **Teilung nach Bogenzahl:** Ein Layout nimmt eine feste Zahl Bogen auf, das nächste den Rest, jedes mit eigenem Bogen-Setup und eigenem Generator – z. B. drei 16-Seiter und der Rest als 4-Seiter, oder die Restbogen auf einer anderen Presse, einem anderen Papier oder im Digitaldruck.

## 5.17 Variable Daten (VDP) & Nummerierung
- Datenquelle CSV/TSV (Trennzeichen, Kodierung, Kopfzeile, Vorschau), optional XLSX (`calamine`, MIT). Felder in Text-/Barcode-Marken via `{data.Feldname}` mit Formatierung und Teilstrings; Datensatz-Index folgt Slot-Reihenfolge (mit Schneiden & Stapeln vereinbar).
- **Bedingungen in Templates** (`{if …}`), z. B. ein Adressblock, dessen Zeilen bei leerem Feld ausgelassen werden.
- **Nummerierung:** Startwert, Schrittweite (negativ = absteigend), Endwert oder Anzahl, feste Stellenzahl, Präfix und Suffix; der Zähler folgt wie der Datensatz der Slot- bzw. Item-Reihenfolge (5.7).
- **Datensatzprüfung:** Feldstatistik je Feld (minimale und maximale Länge, leere und ungültige Werte, u. a. nicht kodierbare Barcode-Inhalte); jeder Befund nennt seinen Datensatz.
- Ausgabe-Optionen: alles in einer PDF | **getrennte Ausgabe von Hintergrund und variablen Daten** (zwei PDFs, für Eindruck auf Vordrucke oder den Hintergrund-Cache der Druckmaschine) | Splitting nach n Datensätzen. Streaming-Ausgabe für 100k+ Datensätze. PDF/VT in 2.x.

## 5.18 Prüfungen (Issues) – Katalog (Auszug, vollständige Liste als Enum im Code)
`E_SHEET_TOO_SMALL, E_SLOT_OUTSIDE_SHEET, E_SLOT_OVERLAP, E_SOURCE_MISSING, E_SOURCE_ENCRYPTED, E_PAGE_INDEX_OUT_OF_RANGE, W_SLOT_OUTSIDE_PRINTABLE, W_BLEED_MISSING, W_BLEED_CLIPPED_BY_NEIGHBOR, W_PAGE_SIZE_MISMATCH, W_SCALED, W_GRAIN_DIRECTION, W_MARK_OVERLAPS_CONTENT, W_MARK_CLIPPED, W_NOT_GUILLOTINE_CUTTABLE, W_SPINE_WIDTH_CHANGED, W_SPINE_WIDTH_MISMATCH, W_PDFX_NOT_LABELED, W_MIXED_OUTPUT_INTENTS, W_LOW_RES_IMAGE, W_RGB_CONTENT, W_FONT_NOT_EMBEDDED, W_SPOT_NAME_CONFLICT, W_TRANSPARENCY_FOR_PDFX1A, I_BLANKS_ADDED, I_TRIMBOX_FALLBACK, I_BLEED_GENERATED, I_CREEP_APPLIED, I_SPREADS_DETECTED`.
- Jede Meldung: Schweregrad (Standard je Code, in den Einstellungen überschreibbar), i18n-Text, Ort (Bogen/Seite/Slot/Marke) → Klick springt im Canvas dorthin, „Beheben“-Aktion wo möglich (z. B. „Anschnitt erzeugen“, „Bogen drehen“).

## 5.19 Statistik
Bögen, Formen/Platten, Druckseiten, Nutzung %, Abfallfläche, Anzahl Schnitte (Guillotine-Plan), Vakatseiten, Falzbögen, Rückenbreite, geschätzte Kosten (wenn Preise gepflegt).

## 5.20 Schnittplan (Guillotine)
- Aus Schnittlinien + Nutzen: Schnittfolge berechnen (Rekursive Guillotine-Zerlegung; erst Randschnitte, dann Streifen, dann Nutzen; Wendungen minimieren). Ausgabe: Schnittplan-PDF (nummerierte Schnitte, Maße ab Sattel), CSV, JDF `CuttingParams/CutBlock`, CIP3 `CutData`.

## 5.21 Falzprodukte ohne Bindung (Flyer)
- Produktart `Folded` (Wickel-, Zickzack-, Altar-, Kreuzfalz). Die Paneelbreiten kommen aus dem Falzschema; eingeschlagene Paneele sind kürzer (Standard −2 mm, einstellbar).
- **Zwei Eingangsarten:**
  - *Montageseiten:* Jede Seite zeigt die ganze Außen- bzw. Innenseite. Das Layout ist ein normales Nutzenraster. Die Engine setzt Falz- und Rillmarken an die Paneelgrenzen jedes Nutzens und prüft die gelieferte Breite gegen die Summe der Paneele.
  - *Einzelpaneele:* Die Falzsimulation ordnet die Paneele zum offenen Flyer (Steg 0, Anschnitt nur außen). Der offene Flyer wird als Block wiederholt (`block_content: Repeat`).
- 3D-Vorschau und Falzdummy funktionieren für beide Arten.

## 5.22 Seitenvorbereitung (nicht destruktiv)
- **Doppelseiten teilen:** Als Leseansicht gelieferte PDFs (zwei Seiten nebeneinander) werden erkannt, wenn die Seitenbreite etwa dem doppelten Endformat entspricht (`I_SPREADS_DETECTED`). Der Befehl zerlegt sie in Einzelseiten: dieselbe Quellseite, zwei logische Seiten mit eigener Trim-Box für die linke und rechte Hälfte, Anschnitt am Bund 0. Erste und letzte Seite sind wahlweise einzeln oder doppelt.
- Automatische Drehung, Auffüllen mit Leerseiten und Reihenfolge arbeiten genauso nur auf den logischen Seiten. Die Quelldatei wird nie umgeschrieben.

## 5.23 Determinismus in der Geometrie
- Quadrant-Rotationen und Spiegelungen sind exakte Matrizen; freie Winkel rechnen mit `libm`.
- Koordinaten werden erst beim Schreiben gerundet (PDF und JDF: 4 Nachkommastellen in pt).
- Die Golden-Hashes müssen auf Windows, macOS (ARM) und Linux gleich sein; die CI vergleicht sie (9.2 Nr. 7).
