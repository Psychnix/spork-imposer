# Spec: Canvas-Kern (`spork-canvas`)

Stand M6b. Grundlage: Plan 7.5 (Canvas), 3.5 (Oberflächen-Architektur), Spec `session-rpc` 4 und 7. Der Kern rechnet Geometrie, Treffer, Fangen und Gesten. Zeichnen, Kacheln, Overlays und Eingabegeräte gehören der App (M8). Der Kern hängt von keinem Toolkit ab und ist ohne Fenster getestet.

## 1. Grundsätze
1. **Reine Funktionen und Zustandsautomaten.** Der Kern liest `ImposedSheet`, `Layout`, Einstellungen und Ansichtszustand. Er liefert Werte und **Wirkungen** (`Effect`). Die App führt sie aus: Anfragen an die Session senden, den Viewport setzen, Hinweise zeigen.
2. **Die Session bleibt die einzige Wahrheit.** Der Kern ändert den Auftrag nie selbst. Gesten senden Befehle in einer Transaktion (Abschnitt 8). Die Vorschau während einer Geste zeigt das Ergebnis der Session nach jedem `dispatch`.
3. **Absolute Werte.** Jede Geste rechnet ihre Befehle aus dem Zustand **bei Gestenbeginn** und der Gesamtverschiebung, nicht schrittweise. Doppelte oder verlorene Mausereignisse ändern das Ergebnis nicht.
4. **Deterministisch.** Keine Systemzeit, kein Zufall, geordnete Sammlungen (wie ADR-0016). Gleiche Eingaben ergeben gleiche Wirkungen.

## 2. Koordinatenräume
- **Bogenkoordinaten:** Punkte (pt), Ursprung links unten auf dem Papier, y nach oben, wie in `ImposedJob`. Die Rückseite liegt so vor, wie die Engine sie liefert: von hinten gesehen, im selben Papierrechteck.
- **Weltkoordinaten:** pt, y nach oben. Die angezeigten Bogenseiten liegen nebeneinander; jede hat eine Verschiebung `offset` (Bogen- → Weltkoordinaten: `p + offset`). In „durchscheinend“ kommt die Rückseite über `WorkStyle::back_transform` dazu (Abschnitt 4).
- **Bildschirmkoordinaten:** logische Pixel des Toolkits, Ursprung oben links in der Canvas-Fläche, y nach unten.
- **`Viewport { zoom, pan, size }`:** `zoom` = Bildschirmpixel je pt, `pan` = Bildschirmposition des Weltursprungs, `size` = Größe der Canvas-Fläche. `to_screen(p) = (pan.x + p.x·zoom, pan.y − p.y·zoom)`, `to_world` ist die Umkehrung.

## 3. Zoom und Navigation
- **100 %** zeigt den Bogen in natürlicher Größe bei 96 logischen Pixeln je Zoll: `zoom = 96/72`. Der Wert `logical_dpi` (Standard 96) ist ein Parameter, damit die App ihn bei bekannter Bildschirmauflösung anpassen kann.
- **Grenzen:** 2 % bis 6400 % (bezogen auf 100 %). Jede Zoomänderung wird darauf begrenzt.
- **Stufen** (`Strg++`/`Strg+−`, Zoom-Werkzeug): 2, 3, 5, 8, 12,5, 16,67, 25, 33,33, 50, 66,67, 100, 150, 200, 300, 400, 600, 800, 1200, 1600, 2400, 3200, 4800, 6400 %. Hinein geht zur ersten Stufe über dem aktuellen Wert (mehr als 0,1 % darüber), hinaus zur ersten darunter.
- **Zoom um einen Punkt:** Der Weltpunkt unter dem Bildschirmpunkt bleibt dort (Mausrad, Pinch, Zoom-Werkzeug).
- **Mausrad** (Rasten): Faktor `1,2^Rasten`, Mittelpunkt ist der Mauszeiger. **Pinch:** der Faktor der Geste. **Pixel-Bildlauf** (Trackpad mit zwei Fingern) verschiebt; `Strg` + Pixel-Bildlauf zoomt mit Faktor `2^(−dy/200)`.
- **Einpassen** (`Strg+0`): das Weltrechteck der angezeigten Seiten mit 24 px Rand. **Auswahl** (`Strg+2`): Hüllrechteck der ausgewählten Nutzen (Endformat) mit 48 px Rand. **100 %** (`Strg+1`): Mitte der Canvas-Fläche bleibt fest.
- **Verschieben:** um Bildschirmpixel. Danach bleiben mindestens 64 px des Weltrechtecks der angezeigten Seiten sichtbar (`clamp_pan`).

## 4. Anordnung der Bogenseiten (Ansichtsmodus Bogen)
- **`SideMode`:** Vorderseite | Rückseite | nebeneinander | durchscheinend. Ohne Rückseite (`back == None`) zeigen „Rückseite“ und „nebeneinander“ nur die Vorderseite, „durchscheinend“ zeigt die Vorderseite.
- **Nebeneinander:** beide Seiten im selben Maßstab, Abstand 5 % der Papierbreite (nebeneinander) bzw. der Papierhöhe (untereinander), mindestens 36 pt. Die Rückseite steht rechts neben der Vorderseite oder darunter. Gewählt wird die Anordnung mit dem größeren Zoom beim Einpassen in die Canvas-Fläche; bei Gleichstand nebeneinander. So stehen beide untereinander, sobald die Fläche schmal wird (Plan 7.5).
- **Durchscheinend:** die Vorderseite mit der Rückseite darunter, über `WorkStyle::back_transform(paper)` auf die Vorderseite gelegt (die Abbildung ist ihre eigene Umkehrung). Die App zeichnet die Rückseite blass. Treffer und Gesten gelten nur der Vorderseite.
- **`Arrangement::panels`** enthält je angezeigter Seite `Panel { side, transform, faded }`; `transform` bildet die Bogenkoordinaten der Seite in Weltkoordinaten ab, `faded` markiert die durchscheinende Rückseite. `panel_at(weltpunkt)` sagt, welche nicht blasse Seite unter einem Punkt liegt.
- **Übersicht:** Bögen in einem Raster gleicher Zellen (größtes Papier aller Bögen plus 10 % Abstand). Spaltenzahl `max(1, ⌊Breite / Zellbreite·zoom⌋)`. `Overview::visible(viewport)` liefert nur die Indizes, deren Zelle die Fläche berührt. Das trägt 500 Bögen und mehr (Plan 7.5, Virtualisierung).

## 5. Lineale und Messen
- **Ursprung** aus der Einstellung `ruler_origin { box, corner }` (Spec `session-rpc` 10): Rechteck Papier, Platte (ohne Platte das Papier) oder druckbarer Bereich der angezeigten Seite; Ecke unten links oder oben links.
- **Linealkoordinate:** `u = x − x₀`; `v = y − y₀` (unten links) oder `v = y₁ − y` (oben links). Die Statusleiste zeigt die Mausposition so, in der Einheit der Einstellung `units`.
- **Teilung:** Der Hauptschritt ist der kleinste Wert `{1, 2, 5}·10ᵏ` der Einheit (Zoll: auch ½, ¼, ⅛, ¹⁄₁₆), dessen Abstand auf dem Bildschirm mindestens 50 px beträgt. Er wird beschriftet. Dazwischen liegen Teilstriche, wenn sie mindestens 5 px auseinander liegen: bei `1·10ᵏ` 10, 5 oder 2 Teile (die meisten, die passen), bei `2·10ᵏ` 2, bei `5·10ᵏ` 5, bei Zollbrüchen 2; sonst keine.
- **Messen** (`I`): Strecke zwischen zwei Punkten mit Fangen (Abschnitt 7): `dx`, `dy`, Länge und Winkel (gegen den Uhrzeigersinn ab +x) in der Einheit der Einstellung. Keine Wirkung auf die Session.

## 6. Szene und Treffertest
### 6.1 Szene
`Scene::build(sheet, side, guides)` baut für eine Bogenseite die Elemente in Zeichenreihenfolge, alle in Bogenkoordinaten. Treffbare Elemente haben eine `ItemId`:

| Element | `ItemId` | Form |
|---|---|---|
| Papier | `Sheet` | Rechteck |
| Platte, druckbarer Bereich | – | Rechteck (nur gezeichnet) |
| Block (Rahmen der Form) | `Block` | Rechteck `form_rect` |
| Nutzen | `Slot(SlotKey)` | Endformat (`trim_rect`, bei freier Drehung dessen Hülle), Anschnitt (Hülle von `clip`), Kopf (`head`), Bund (`spine`) |
| Griff eines ausgewählten Nutzens der freien Montage | `Handle(SlotKey, Griff)` | vier Ecken, vier Kantenmitten, Drehgriff 20 px über der Oberkante |
| Schnitt-, Falzlinie | – | Strecke (nur gezeichnet) |
| Marke | `Mark(i)` (Index in `surface.marks`) | Hülle (`PlacedMark.bounds`, sonst aus der Geometrie geschätzt); bei Pfadmarken aus mehreren Teilpfaden die Hüllen der Teilpfade (`MarkView.parts`) |
| Steg | `Gutter(i)` (Index in `scene.gutters`) | Rechteck zwischen zwei Nutzenreihen (6.3) |
| Hilfslinie | `Guide(i)` (Index in `layout.guides`) | Gerade über das Papier |

Beschriftungen (`labels`) sind nicht treffbar.

### 6.2 Treffertest
`hit(scene, punkt, toleranz)` liefert das oberste Element nach Rang, bei gleichem Rang das zuletzt gezeichnete:
1. Griffe der Auswahl (freie Montage; Quadrat von 6 px plus Toleranz),
2. Marken (Hülle plus Toleranz; eine Marke aus mehreren getrennten Teilen, etwa alle Schnittmarken eines Blocks, trifft nur an ihren Teilen: `MarkView.parts` hält die Hülle je Teilpfad, sonst gilt die Hülle),
3. Hilfslinien (Abstand ≤ Toleranz, gesperrte nie),
4. Stege (Fläche, bei schmalen Stegen auf `2 × Toleranz` verbreitert),
5. Blockrahmen (Abstand zur Kante ≤ Toleranz, nur wenn der Block verschoben werden kann),
6. Nutzen (Endformat; außerhalb des Endformats auch der Anschnitt),
7. Papier.

Die Toleranz ist in Bildschirmpixeln angegeben (Standard 4 px) und wird mit `1/zoom` in pt umgerechnet. Das Aufziehen eines Rechtecks wählt alle Nutzen, deren Endformat das Rechteck berührt.

### 6.3 Stege
Ein Steg ist der Zwischenraum zwischen den Endformaten benachbarter Nutzen derselben Seite. Nutzen mit freier Drehung (`ctm` nicht achsparallel) und überschriebene Nutzen (`is_override`) zählen nicht.
- **Senkrechte Stege** (trennen Spalten): Für jeden Nutzen a und den nächsten Nutzen b rechts davon, dessen y-Bereich sich mit dem von a überschneidet, entsteht das Stück `[a.x1, b.x0] × (y-Überschneidung)`. Stücke mit gleichen Kanten (±0,01 pt) werden über y zu einem Steg vereinigt, wenn zwischen ihnen kein Nutzen liegt; ein kreuzender Steg trennt also nicht. Waagerechte Stege entsprechen dem mit vertauschten Achsen.
- Jeder Steg kennt seine Nutzen links (unten) und rechts (oben) und die **Rolle** ihrer Kanten zum Steg: aus `spine` (Bund), `head` (Kopf, gegenüber Fuß) und sonst Vorderschnitt; ohne `spine` keine Rolle.
- **Ziel eines Stegs** (`GutterTarget`): je gegriffener Hälfte und für `Alt` eine Liste von Feldern (Pfad im Layout, Faktor, Startwert). Δ ist die Bewegung quer zum Steg, positiv, wenn der Zeiger die gegriffene Kante von der Stegmitte wegzieht (der Steg wird breiter). Ziehen setzt `Wert = Start + Faktor·Δ`, nie unter 0, gerundet wie in 7 und in der Anzeigeeinheit geschrieben:

| Generator | Steg | Pfad | Faktor |
|---|---|---|---|
| Signatur, Falzlinie im Steg, Rollen Bund | beide | `/generator/cell/spine` | 1 |
| Signatur, Falzlinie im Steg, Rollen Kopf/Fuß/Vorderschnitt (beide gleich) | beide | `/generator/cell/trim_head`, `trim_foot`, `trim_face` | ½ |
| Signatur, Falzlinie im Steg, verschiedene Rollen | gegriffene Hälfte | Feld der Rolle dieser Seite | 1 (Bund 2) |
| dasselbe mit `Alt` | beide | beide Felder | je ½ (Bund 1) |
| Signatur, keine Falzlinie im Steg | senkrecht / waagerecht | `/generator/cell/cut_gutter_v` / `cut_gutter_h` | 1 |
| Nutzen im Raster, `spacing: gutters` | senkrecht / waagerecht | `/generator/spacing/h` / `/generator/spacing/v` | 1 |
| Nutzen im Raster, `spacing: pitch` | senkrecht / waagerecht | `/generator/spacing/x` / `/generator/spacing/y` | 1 |
| n-fach fortlaufend, Schneiden und Stapeln | senkrecht / waagerecht | `/gutters/between_columns` / `/gutters/between_rows` | 1 |

- **Prüfung:** Ein Steg ist nur ziehbar, wenn seine Breite der Vorhersage aus den Parametern entspricht (±0,01 pt). Vorhersagen: Bund `spine + 2·Fräsrand`, Kopf `2·trim_head` usw. (Fräsrand und Vorfalz wie in der Engine aus Zelle oder Bindung; der Vorfalz zählt zum Vorderschnitt dazu), Schnittsteg `Rand a + cut_gutter + Rand b`, Raster `h`/`v` bzw. `x − Nutzenbreite`, n-fach `between_columns`/`between_rows`. Weicht die Breite ab (Umschlag mit berechneter Rückenbreite, Zeilenhöhen, Ausrichtung am Rand), zeigt der Canvas den Steg als Maß, ziehbar ist er nicht.
- Gesammelte Formen, Kacheln und freie Montage haben keine ziehbaren Stege.

## 7. Fangen (Snapping)
- **Ziele** (einzeln schaltbar, Menü Ansicht › Ausrichten an; die App speichert die Schalter mit ihrem Fensterzustand, `SnapSettings`): Hilfslinien; Endformat- und Anschnittkanten der anderen Nutzen; Papierkanten; Mitten (Papier und Nutzen); druckbarer Bereich. Nutzen, die gerade bewegt werden, und die bewegte Hilfslinie sind keine Ziele.
- **Bewegte Merkmale:** linke Kante, Mitte und rechte Kante (x), untere Kante, Mitte und obere Kante (y) des bewegten Rechtecks; bei einem Punkt (Hilfslinie, Messen, Marke) der Punkt.
- **Regel:** x und y fangen unabhängig. Je Achse gewinnt das Paar mit dem kleinsten Abstand, wenn er höchstens die Fangtoleranz beträgt (Standard 6 px, in pt umgerechnet). Bei Gleichstand gilt die Reihenfolge der Ziele oben, dann das kleinere Merkmal (links vor Mitte vor rechts).
- **Hinweise:** Je gefangener Achse eine Linie über die beteiligten Rechtecke. Dazu die Abstände des bewegten Rechtecks zum nächsten Nachbarn auf jeder Seite, wenn sich die Rechtecke auf der anderen Achse überschneiden (Ausrichthilfen mit Abstandsanzeige).
- **Ohne Fangen:** `Strg` (macOS `⌘`) während der Geste. Ungefangene Werte werden auf einen glatten Schritt gerundet: der größte Wert `{1, 2, 5}·10ᵏ` der Anzeigeeinheit, der höchstens einem Bildschirmpixel entspricht. Gefangene Werte bleiben exakt.

## 8. Gesten und Transaktionen
### 8.1 Ablauf
1. **Drücken:** Der Kern macht den Treffertest und merkt sich Ziel, Startpunkt und Startwerte. Noch keine Anfrage.
2. **Ziehschwelle:** Erst wenn sich der Zeiger mehr als 4 px bewegt hat, beginnt die Geste: `begin_tx { label, if_revision }` mit der Revision, aus der die Szene stammt. Ein Klick ohne Ziehen öffnet nie eine Transaktion.
3. **Ziehen:** höchstens eine `dispatch`-Anfrage je Bild der App (der Kern bündelt bis `flush()`). Jede Geste ändert genau einen Befehl: Er trägt die absoluten Werte für die aktuelle Gesamtverschiebung, bei mehreren Feldern das gemeinsame Elternobjekt (z. B. `/overrides` als ganze Liste, `/generator/cell` als Ganzes). Ändert sich nichts gegenüber dem letzten gesendeten Stand, entfällt die Anfrage.
4. **Loslassen:** `commit_tx`. Ohne Netto-Änderung bleibt der Verlauf unverändert (Session 4.3).
5. **Abbrechen:** `Esc`, Fokusverlust, Werkzeugwechsel oder ein neuer Druck: `cancel_tx`, wenn eine Transaktion offen ist. Scheitert `begin_tx` (`stale`, `tx-open`), meldet die App das mit `Gesture::refused`; die Geste endet ohne Wirkung und ohne `cancel_tx`, die Statusleiste zeigt `stale` bzw. `failed`.
6. Scheitert ein `dispatch` (ungültiger Wert), meldet die App das ebenso; der letzte gültige Stand bleibt, die Geste läuft weiter, die Statusleiste zeigt `failed`.
7. **Eingaben des Kerns** (`Context`): Dokument und Revision der Szenen, aktives Layout mit Bindung seines Produkts, Bogenindex, Szenen und Anordnung der angezeigten Seiten, Viewport, Auswahl, Werkzeug, Anzeigeeinheit, Fangschalter und die wirksamen Anker der Marken des Layouts (Definition mit den Überschreibungen, `effective_anchor`).

Der Kern führt die Geste als Zustandsautomat `Gesture` mit `press`, `press_ruler`, `drag`, `flush`, `release`, `cancel`, `key`, `refused` und `drop_pages` und liefert je Schritt die Wirkungen: `Effect::Request(Request)`, `Effect::Viewport(Viewport)`, `Effect::Preview(Preview)` (Gummiband, Ausrichthilfen, Hilfslinie, Maße, Zoomrechteck), `Effect::Hint(Hint)`, `Effect::Assign`, `Effect::Swap`. `Gesture::hover` liefert den Hinweis für den Zeiger ohne gedrückte Taste.

### 8.2 Gesten
| Geste | Werkzeug, Ziel | Wirkung |
|---|---|---|
| Klick | Auswählen; Nutzen oder Marke | `update_view select` mit `replace`; `Umschalt` = `add`; `Strg` = `toggle`. Ein nicht ausgewähltes Ziel wird schon beim Drücken ausgewählt; ein Klick auf einen ausgewählten Nutzen macht ihn zum einzigen (mit `Strg`: nimmt ihn heraus). Klick ins Leere ohne Modifier: leere Auswahl. |
| Aufziehen | Auswählen; Papier oder leerer Raum | Gummiband als Vorschau; beim Loslassen `select` mit den berührten Nutzen (Modifier wie beim Klick). |
| Nutzen ziehen | Auswählen oder Transformieren; Nutzen | Ist der Nutzen nicht ausgewählt, wird er zuerst allein ausgewählt (mit Modifier wie beim Klick). Alle ausgewählten Nutzen der Seite bewegen sich, gefangen wird das Hüllrechteck. Generiert: `set_property` `/overrides` (ganze Liste) mit `offset = Start + Δ` je Nutzen (Drehung und `hidden` bleiben). Freie Montage (nur Vorderseite): `set_property` `/generator/slots` mit verschobenem `trim_rect`. Label `history-move-slots`. |
| Griff ziehen | Auswählen oder Transformieren; Griff eines ausgewählten Nutzens der freien Montage | `set_property` `/generator/slots/<i>` (ganzer Slot). Ecke oder Kante: `trim_rect` neu (gegenüberliegende Seite fest, `Umschalt` an Ecken = Seitenverhältnis halten, mindestens 1 pt); nur bei ungedrehten Nutzen, gedrehte haben nur den Drehgriff. Drehgriff: `rotation` frei um die Mitte, mit `Umschalt` in 15°-Schritten. Label `history-transform-slot`. |
| Steg ziehen | Auswählen; Steg mit Ziel | `set_property` auf das Ziel (6.3), nie unter 0; zwei Felder der Zelle als `/generator/cell`. `Alt`: bei verschiedenen Rollen beide Seiten je zur Hälfte, sonst nur die gegriffene Seite. Ein Steg ohne Ziel zeigt `gutter-fixed`. Label `history-drag-gutter`. |
| Block ziehen | Auswählen; Blockrahmen der Vorderseite | `set_property` `/alignment` = `{ kind: offset, offset }` mit `offset = form_rect.Ursprung − druckbarer Bereich.Ursprung + Δ`. Bei Umschlagen nur senkrecht, bei Umstülpen nur waagerecht (die Engine zentriert die andere Achse). Nur mit fester Bogengröße und bei Signaturen, Nutzen im Raster, n-fach fortlaufend, Schneiden und Stapeln. Label `history-move-block`. |
| Marke ziehen | Auswählen; Marke mit Flächenanker | Anker bleibt, `offset` ändert sich nach innen gerichtet (Spec Marken 2.1): x-Anteil mit Vorzeichen −1 in der rechten Spalte des Ankers, y-Anteil −1 in der oberen Zeile. Befehl `set_property` auf die Marke, `/overrides` = bisherige Überschreibungen mit neuem `anchor`. Andere Anker (Nutzen, Rücken, Linien) ändert der Inspector; die Statusleiste sagt das. Label `history-move-mark`. |
| Hilfslinie anlegen | Lineal oben (waagerecht) oder links (senkrecht), `press_ruler` | Ziehen ins Bild: `set_property` `/guides` des aktiven Layouts (ganze Liste) mit der neuen Linie; solange der Zeiger außerhalb der Fläche ist, ohne sie. Fängt an den Zielen aus 7. Label `history-guide`. |
| Hilfslinie ziehen | Hilfslinie (nicht gesperrt) | `/guides` mit neuer Position; Loslassen über einem Lineal oder außerhalb der Fläche löscht sie. Label `history-guide`. |
| Seiten ablegen | Ziehen aus dem Seiten-Panel auf einen Nutzen, `drop_pages` | `Effect::Assign { layout, sheet, pages, targets }`; ist der Zielnutzen ausgewählt, gilt die ganze Auswahl in Auswahlreihenfolge als Ziel. Bei gesammelten Formen und Kacheln `assign-impossible`. Umsetzung in Befehle: Abschnitt 9. |
| Nutzen auf Nutzen | Zuweisen; Nutzen | `Effect::Swap { layout, sheet, a, b }` (Abschnitt 9). |
| Verschieben | Hand, `Leertaste` halten, mittlere Maustaste | Viewport. |
| Zoom | Zoom-Werkzeug | Klick: nächste Stufe hinein am Punkt; `Alt`+Klick: hinaus; Aufziehen: Rechteck mit 24 px Rand einpassen. |
| Messen | Messen | Vorschau mit Maßen (5); Start- und Endpunkt fangen. Die Vorschau bleibt bis zur nächsten Geste. |
| Pfeiltasten | Auswahl von Nutzen der angezeigten Seite | ein `dispatch` mit `if_revision` wie „Nutzen ziehen“ um 1 Schritt: 0,1 mm (mm, cm), 0,01 in, 1 pt; `Umschalt` ×10. Jeder Tastendruck ist ein Verlaufsschritt. |

Ergänzungen in M8 (Plan 7.5: `Alt`-Ziehen dupliziert, Mitschieben, Raster-Griffe, Inline-Maße) stehen in `ui/canvas.md` 5.3: neue Felder `Context.new_slot_ids` und `Context.push_neighbours`, neue Methode `GutterTarget::commands_for_width`.

### 8.3 Statusleisten-Hinweise
Der Kern liefert je Zustand einen Hinweis-Schlüssel (Fluent `canvas-hint-*`, App-Texte): `select` (Klick wählt, Ziehen bewegt, Umschalt fügt hinzu), `slot` (Ziehen verschiebt, Strg ohne Fangen), `gutter` (Ziehen ändert den Steg, Alt beidseitig), `gutter-fixed` (Steg folgt aus anderen Werten), `block`, `mark`, `mark-inspector`, `guide`, `ruler`, `pan`, `zoom`, `measure`, `assign`, `assign-impossible`, `stale` (Auftrag hat sich geändert, Geste abgebrochen), `failed` (letzter Wert ungültig). Die Texte stehen in `resources/i18n/<lang>/canvas.ftl`.

## 9. Zuweisen und Tauschen (Umsetzung in M8)
Der Kern erkennt Ziel und Quelle. Die Session setzt `Assign` und `Swap` in Befehle um (neue Anfragen `assign_pages` und `swap_slots` in M8, ein Verlaufsschritt je Aktion):
- **Signaturen, n-fach fortlaufend, Schneiden und Stapeln, Raster mit `sequence`:** Die Seite eines Nutzens folgt aus der Reihenfolge der Seiten des Teils. **Tauschen** vertauscht die beiden Seiten in `part.pages`. **Zuweisen** einer Seite des Teils: tauschen mit der Seite im Zielnutzen. Zuweisen einer Seite, die nicht im Teil ist: vor der Seite des Zielnutzens einfügen (`set_part_pages`).
- **Raster mit `matrix`:** Zelle der Matrix setzen bzw. zwei Zellen tauschen. Raster mit `same_page`, `per_row`, `per_col`: zuerst in eine Matrix umwandeln, die dasselbe zeigt, dann wie bei `matrix`.
- **Freie Montage:** `content` des Slots auf `page` setzen bzw. die `content` zweier Slots tauschen.
- **Gesammelte Formen, Kacheln:** nicht möglich; die Statusleiste sagt das.
- Mehrere Seiten auf eine Auswahl: die Seiten der Reihe nach auf die ausgewählten Nutzen in Auswahlreihenfolge; überzählige Seiten bleiben unberücksichtigt.

## 10. Was die Engine liefert
Für den Canvas trägt das Ergebnis der Engine (M6b ergänzt):
- `Placement.head` (Kopfkante, `R0` = oben) und `Placement.spine` (Bundkante bei Signaturen): für Stegrollen, Kopf-Markierung und Hover-Karte.
- `ImposedSheet.form_rect`: der Block mit seinen Zellrändern, bei Umschlagen und Umstülpen beide Hälften: für „Block ziehen“.
- `PlacedMark.bounds`: die Hülle der Marke, wie die Engine sie gesetzt hat; für den Treffertest und die Auswahlmarkierung. Eine Marke aus mehreren getrennten Teilen (alle Schnittmarken eines Blocks sind eine Marke) hat eine Hülle, die den ganzen Block deckt; der Treffertest nimmt deshalb die Teilpfade (`Scene::build` zerlegt den Pfad).
- `Layout.guides` (`orientation`, `position` ab der linken bzw. unteren Papierkante, `locked`). Hilfslinien gelten für Vorder- und Rückseite, ändern den Fingerabdruck des Layouts nicht (`layout_key`) und die Engine rechnet sie nicht.

## 11. Abnahmetests (`crates/spork-canvas/tests`: `geometry.rs` 1–3, `scene.rs` 4–6, `gesture.rs` 7–8)
1. **Viewport:** `to_world(to_screen(p)) = p`; Zoom um einen Punkt hält ihn fest; Einpassen zeigt das Rechteck mit Rand mittig; Grenzen und Stufen; `clamp_pan`.
2. **Anordnung:** nebeneinander auf breiter, untereinander auf schmaler Fläche; durchscheinend bildet eine Ecke der Rückseite auf die richtige Ecke der Vorderseite ab (Umschlagen, Umstülpen).
3. **Lineale:** Ursprung je Kasten und Ecke; Teilung in mm und Zoll bei mehreren Zoomstufen (Abstand ≥ 50 px, kleinster solcher Schritt).
4. **Treffer:** Rangfolge Marke vor Hilfslinie vor Steg vor Nutzen vor Papier; Toleranz in Pixeln bei 25 % und 400 %; Anschnitt trifft den Nutzen; gesperrte Hilfslinie trifft nicht; eine Marke aus getrennten Teilen trifft nur an den Teilen, nicht in der leeren Mitte ihrer Hülle.
5. **Stege:** 2×2-Raster ergibt einen senkrechten und einen waagerechten Steg mit Ziel `spacing.h/v`; zwei 16-seitige Signaturen übereinander: Bund, Kopf, Vorderschnitt und Schnittsteg mit richtigem Pfad und Faktor; verschiedene Rollen ändern die gegriffene Seite oder mit `Alt` beide; Steg mit abweichender Breite und freie Montage sind nicht ziehbar.
6. **Fangen:** x und y getrennt; Gleichstand nach Rangfolge; Toleranz in Pixeln; `Strg` schaltet ab; Rundung ungefangener Werte; Abstände zu Nachbarn.
7. **Gesten:** Klick öffnet keine Transaktion; Ziehen sendet `begin_tx` mit Revision, `dispatch` mit absoluten Werten, `commit_tx`; `Esc` sendet `cancel_tx`; abgelehntes `begin_tx` beendet die Geste; Gesamtergebnis unabhängig von der Zahl der Zwischenschritte; Steg nie negativ; Marke nach innen, andere Anker nur im Inspector; Hilfslinie anlegen, verschieben, löschen; Gummiband mit Modifier; Pfeiltasten; Hand und Zoom ändern nur den Viewport; Tauschen; Griffe; jeder Hinweis hat einen Text in beiden Sprachen.
8. **Mit der Session:** Eine Geste gegen eine echte `Session` (Raster 2×2) ergibt genau einen Verlaufsschritt; nach `undo` ist der Auftrag bytegleich zum Anfang. Eine Geste aus einer veralteten Szene ändert nichts.
