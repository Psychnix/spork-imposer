# Engine: Bogengeometrie und Belegung

> Verbindliche Festlegungen der Engine (M4) zu Koordinaten, Druckarten, Blockausrichtung und Belegung. Ergänzt `docs/plan/05-engine.md` (5.1–5.8). Code: `crates/spork-engine/src/{pipeline,form,resolve}.rs` und `src/generator/`.

## 1. Koordinaten
- Alle Längen in Punkt (pt). Ursprung ist die linke untere Papierecke, y zeigt nach oben (wie in PDF).
- Jede Bogenseite wird so beschrieben, wie sie dem Betrachter zugewandt ist. Die Greiferkante liegt auf jeder Seite unten. Die Anlage liegt links oder rechts (`side_lay`).
- Kopfrichtung eines Nutzens (`turn`): `R0` heißt Kopf oben, `R90` Kopf rechts, im Uhrzeigersinn weiter.
- Nutzen eines Rasters werden zeilenweise von oben links nummeriert (`SlotKey.index`).

## 2. Bogen, druckbarer Bereich, Platte
- **Bogenformat:** fest (`Fixed`; `orientation` dreht es bei Bedarf hoch oder quer) oder aus dem Layout (`FromLayout`: Form plus Ränder).
- **Druckbarer Bereich:** Papier ohne die nicht druckbaren Ränder (Layout, sonst Presse). Der Greiferrand gilt an der unteren Kante, beim Umstülpen auch an der oberen. Der Greiferrand kommt aus dem Layout; steht dort 0, gilt der Wert der Presse.
- **Platte:** waagerecht mittig zum Bogen. Die Vorderkante der Platte liegt um den Plattenbezug unter der Greiferkante.

## 3. Blockausrichtung
- Der Generator legt einen Nutzenblock an. Die Engine setzt ihn in den druckbaren Bereich: zentriert, an den Greifer (unten, waagerecht mittig), an die Anlage (links oder rechts, senkrecht mittig) oder mit Versatz ab der linken unteren Ecke des druckbaren Bereichs.
- Passt der Block aufs Papier, aber nicht in den druckbaren Bereich, bleibt er auf dem Papier; die betroffenen Nutzen melden `W_SLOT_OUTSIDE_PRINTABLE`. Passt er nicht aufs Papier: `E_SHEET_TOO_SMALL` am Layout und `E_SLOT_OUTSIDE_SHEET` je Nutzen.
- Frei gesetzte Nutzen (`Manual`) und Raster per Schrittweite auf festem Bogen stehen absolut auf dem Papier und werden nicht ausgerichtet. Frei gesetzte Nutzen tragen die Seitennummer (Folio) ihrer Seite wie alle anderen.

## 4. Druckarten und Rückseite
- Die Rückseite wird immer aus der Vorderseite berechnet (5.5): Ein Nutzen und sein Rückseiten-Nutzen decken sich nach dem Wenden.
  - Schön- und Widerdruck: Rückseite um die senkrechte Achse gewendet (x → Breite − x).
  - Perfektor: Rückseite um die waagerechte Achse gewendet (y → Höhe − y).
- Umschlagen und Umstülpen drucken beide Seiten mit einer Form:
  - Der Generator beschreibt die **Schöndruckhälfte**.
  - Die Engine setzt die **Widerdruckhälfte** gespiegelt daneben, beim Umschlagen rechts, beim Umstülpen oben. Der Abstand der Hälften ist der Steg des Generators.
  - Die ganze Form steht symmetrisch zur Wendeachse: beim Umschlagen waagerecht mittig auf dem Papier, beim Umstülpen senkrecht mittig. Die Ausrichtung gilt nur für die andere Achse. Bei Bogenformat aus dem Layout nehmen beide Ränder quer zur Wendeachse den größeren der beiden Werte, und das Papier fasst beide Hälften, auch bei frei gesetzten Nutzen (manuelles Layout).
  - Die Ergiebigkeit verdoppelt sich.
- Wenden in der Ebene (`WorkAndTwist`) wird vorerst wie Schöndruck allein behandelt.
- Liefert der Generator Rückseiteninhalt (Duplex-Paare, Signaturen) und hat die Druckart keine Rückseite (Schöndruck allein, Wenden in der Ebene), meldet die Engine `E_INVALID_VALUE` (Feld `work_style`); das Layout bleibt leer, seine Seiten bleiben frei.
- **Kopf der Rückseite:** Die Rückseite eines Blatts trägt ihren Kopf an derselben Blattkante wie die Vorderseite. Von hinten gesehen (über die senkrechte Achse gewendet) heißt das: gespiegelte Kopfrichtung (`R90` ↔ `R270`). Beim Umklappen der Kopfbindung kommt 180° dazu; beim Wenden der Kopfbindung nicht (5.8).
- **Überschreibungen** (`SlotOverride`) gelten für die genannte Seite. Eine Überschreibung der Vorderseite nimmt den Rückseiten-Nutzen mit, damit beide passen. Eine Überschreibung der Rückseite wirkt danach nur dort.
- **Freie Drehung:** Ein frei gedrehter Nutzen steht mit dem Winkel um die Mitte seines Endformats gedreht, auch eine Kachel und ein leerer Nutzen: Inhalt, Beschnittpfad und Endformat drehen zusammen, bei einer Kachel auch ihre Ausrichtungsmarken und ihre Bezeichnung. Sein Rückseiten-Nutzen bekommt den gespiegelten Winkel, beim Wenden über die waagerechte Achse (Perfektor, Umstülpen) 180° mehr; der Winkel trägt dort die ganze Drehung, Seite, Marken und Folio drehen gleich. Ob er auf dem Papier und im druckbaren Bereich liegt, prüft die Engine am umschließenden Rechteck des gedrehten Endformats, die Überlappung mit anderen Nutzen (`E_SLOT_OVERLAP`) am gedrehten Endformat selbst.

## 5. Stege
- N-up fortlaufend und Schneiden & Stapeln: `Layout.gutters` (zwischen Spalten, zwischen Zeilen).
- Step & Repeat: eigener Abstand (`Spacing::Gutters{h, v}`: h zwischen Spalten, v zwischen Zeilen) oder Schrittweite.
- Signaturen: `StripCellParams` (folgt mit dem Signatur-Generator).

## 6. Step & Repeat
- **Auto-Fit:** so viele Zeilen und Spalten wie in den druckbaren Bereich passen (beim Umschlagen und Umstülpen in die halbe Fläche abzüglich Steg), mindestens eine: Ein zu großer Nutzen wird trotzdem gesetzt und als `E_SHEET_TOO_SMALL` gemeldet. Bei Bogenformat aus dem Layout ist „Auto“ = 1.
- **Beste Drehung (`AutoBest`):** Kandidaten sind alle Nutzen ohne Drehung, alle um 90° gedreht und, wenn Zeilen und Spalten auf „Auto“ stehen, jede gemischte Drehung (Block in einer Drehung, Rest rechts oder oben mit 90° gedrehten Nutzen). Gewählt wird der Kandidat, der passt und die meisten Nutzen hat; bei Gleichstand der mit den wenigsten Schnittpositionen, dann der erste.
- **Drehung je Zeile:** Zeile r hat Drehung `rotations[r mod n]`. Jede Zeile füllt ihre Breite für sich.
- **Zeilenhöhen und Spaltenbreiten** setzen das Endformat der Nutzen dieser Zeile oder Spalte; fehlende Einträge nehmen `slot_size`. Auto-Fit zählt mit diesen Maßen. Gemischte Drehungen gibt es dann nicht.
- **Schrittweite:** `origin` misst von der linken oberen Papierecke nach rechts und unten bis zur linken oberen Ecke des ersten Nutzens. Die Schrittweite setzt die Lage der Nutzen, Zeilenhöhen und Spaltenbreiten ihr Endformat; Auto zählt bis zur ersten Zeile oder Spalte, die nicht mehr passt. Beim Umschlagen zählt Auto nur in der linken Papierhälfte, beim Umstülpen nur in der oberen; die gewendete Hälfte liegt gegenüber.
- **Belegung Vorderseite:**
  - gleiche Seite: Bogen k zeigt Seite k in allen Nutzen.
  - je Zeile oder Spalte: jede Zeile oder Spalte die nächste Seite.
  - Sequenz: jede Seite `copies_per_page`-mal (oder `PageAdjust.copies`), Nutzen in Reihenfolge.
  - Matrix: Einträge sind 1-basiert in der Seitengruppe des Bogens; die Gruppe ist so groß wie der größte Eintrag, Bogen k nimmt die k-te Gruppe.
- **Belegung Rückseite:**
  - Duplex-Paare: Die Vorderseite belegt die ungeraden Seiten, hinter jedem Nutzen steht die folgende Seite.
  - gleiche Rückseite: die gewählte Seite hinter jedem belegten Nutzen; sie selbst erscheint nicht auf der Vorderseite.
  - Matrix: Ein Eintrag steht hinter dem Nutzen derselben Zeile und Spalte der Vorderseite. Mit einer Matrix auf beiden Seiten zählen beide in derselben Seitengruppe; sie ist so groß wie der größte Eintrag beider Matrizen.
- **Letzter Bogen:** Restplätze leer oder zyklisch ab der ersten Seite weiterbelegt (Sequenz, Zeile, Spalte).

## 7. N-up fortlaufend und Kopfbindung
- Seiten laufen in Z-Reihenfolge (zeilenweise), N-Reihenfolge (spaltenweise) oder frei angegebener Nutzenfolge durch die Nutzen, über die Bogen hinweg.
- Duplex-Paare: Vorderseite Seite 2n+1, dahinter 2n+2.
- Kopfbindung, Umklappen: wie Duplex-Paare, Rückseite um 180° gedreht.
- Kopfbindung, Wenden: Blatt i trägt vorn Seite i und hinten Seite N+1−i (bei ungerader Seitenzahl bleibt die letzte Rückseite leer).

## 7a. Schneiden & Stapeln
- Stapelreihenfolge: zeilenweise, spaltenweise (jeweils ab oben links) oder Schlange (jede zweite Zeile von rechts).
- Ein Item ist eine Seite, bei Duplex ein Seitenpaar (vorn 2n+1, dahinter 2n+2). Jedes Item steht `copies`-mal hintereinander.
- k Stapel, S = ⌈Items ÷ k⌉ Bogen. Leerplätze am Ende: Stapel j nimmt die Items j·S bis j·S + S − 1, die letzten Stapel bleiben kürzer. Gleichmäßig verteilt: Jeder Stapel ist voll oder um eins kürzer, die kürzeren stehen am Ende.
- Stapelhöhe (`max_stack`): Je Block höchstens so viele Bogen; die Items werden in Blöcke zu k × `max_stack` geteilt, jeder Block wird für sich geschnitten und gestapelt.
- Reihenmodus (`sequential_lanes` = n): Die Zeilen (oder Spalten, `lane_axis`) bilden n gleich große Bahnen. Innerhalb einer Bahn laufen die Items fortlaufend (Zeilen von links, Spalten von oben), die Bahnen werden wie Stapel über die Bogen gestapelt. Teilt n die Zahl der Zeilen nicht, gilt jede Zeile als Bahn (`E_INVALID_VALUE`).
- `items_per_slot` = m: Jeder Nutzen trägt m Stücke; Nummerierung, `counter` und Datensätze zählen je Stück (Spec VDP 4).

## 7b. Signaturen (5.3 Nr. 7, 5.4)
- Das Falzschema kommt aus den Bibliotheks-Snapshots des Auftrags. Fehlt es, meldet die Engine `E_PRESET_MISSING`; das Layout bleibt leer, seine Seiten bleiben frei. Lässt sich das Schema nicht falzen, meldet sie `E_INVALID_VALUE` mit dem Grund.
- Endformat der Seiten: das feste Endformat des Produkts, sonst das häufigste Endformat der Seiten des Layouts.
- Signaturplan: Bei „Manuell“ kommen zuerst die genannten Schemata in ihrer Reihenfolge, danach das Schema des Layouts, bis alle Seiten Platz haben.
- **Vakatseiten (`blanks`):** Was der Plan an Seiten mehr fasst, als das Layout hat, füllen Leerseiten (`I_BLANKS_ADDED` mit ihrer Zahl). Sie stehen in Leserichtung
  - bei „Ende“ hinter der letzten Seite,
  - bei „vor der letzten Seite“ zwischen vorletzter und letzter Seite; die letzte Seite bleibt die letzte (U4 bleibt U4) und steht beim Ineinanderstecken im äußeren Falzbogen,
  - bei „an Positionen“ auf den genannten Seitenzahlen des Teils (ab 1, aufsteigend, doppelte und solche hinter dem Ende fallen weg). Gibt es weniger Leerseiten als Positionen, gelten die ersten; übrige Leerseiten stehen am Ende.
- **Signaturplan „Auto“ (C07):** Die Engine wählt, wie oft sie jedes erlaubte Schema nimmt. Erlaubt sind das Schema des Layouts und die Schemata in `schemes` (etwa was die Falzmaschine kann), soweit ihr Block auf den Bogen passt; das gilt auch für das Schema des Layouts. Passt nur keines, bleibt es beim Schema des Layouts, und die Engine meldet den zu großen Block wie sonst. Passt der Bogen erst aus dem Layout, passt jeder Block. Fehlt ein Schema der Liste oder lässt es sich nicht falzen, meldet die Engine das wie oben und plant ohne es. Ohne weitere Schemata wiederholt „Auto“ das Schema des Layouts.
  - Eine Lage eines Schemas fasst dessen Seitenzahl mal Bogen je Lage. Kosten eines Plans mit den Gewichten aus `weights` (ganze Zahlen, Vorgabe in Klammern): Leerseiten (4) + Formen (2) + Lagen (1) + kleine Lagen (1). Klein ist eine Lage, die weniger Seiten fasst als die größte Lage des Plans.
  - Formen eines Schemas: Druckbogen mal Formen je Druckbogen. Druckbogen sind bei weiteren Falzbogen je Bogen ⌈Lagen × Bogen je Lage ÷ Positionen⌉, bei Doppelnutzen Lagen × Bogen je Lage. Eine Form je Druckbogen beim Schöndruck, Umschlagen, Umstülpen und Drehen; zwei beim Schön- und Widerdruck und im Perfektor.
  - Die Suche ist exakt: Für jede mögliche größte Lage läuft eine dynamische Programmierung über die Seitenzahl. Gewinnt kein Plan eindeutig, gilt der mit weniger Leerseiten, dann der mit weniger Lagen, dann der zuerst gefundene (größere Schemata zuerst, in Listenfolge).
  - Beispiel: 52 Seiten, Schön- und Widerdruck, erlaubt F16, F8 und F4. 3 × F16 + F4 kostet 0 + 2 · 8 + 4 + 1 = 21 und schlägt 4 × F16 (4 · 12 + 2 · 8 + 4 = 68) und 3 × F16 + F8 (4 · 4 + 2 · 8 + 4 + 1 = 37). Passt F32 auf den Bogen, gewinnt F32 + F16 + F4 mit 2 · 6 + 3 + 2 = 17.
  - Reihenfolge (`small`): Große Lagen stehen in Listenfolge, kleine nach Größe. Beim Zusammentragen stehen sie bei „Ende“ hinter den großen (die kleinste zuletzt), bei „Anfang“ davor (die kleinste zuerst), bei „Mitte“ an der freien Trennstelle der großen, die der Mitte am nächsten liegt (bei Gleichstand die frühere). Frei sind beide Enden, jeder Wechsel des Schemas und jede Stelle, an der die Lagen des Laufs davor ganze Druckbogen füllen (Lagen seit Laufbeginn × Bogen je Lage ein Vielfaches der Positionen; bei Doppelnutzen jede Stelle). Beim Ineinanderstecken ist „Mitte“ innen (die kleinste innen), „Anfang“ und „Ende“ sind außen (die kleinste außen). „Auto“ ist beim Zusammentragen „Ende“, beim Ineinanderstecken „Mitte“.
  - So schließt keine kleine Lage einen halb vollen Druckbogen der großen, obwohl jeder Wechsel des Schemas den Druckbogen schließt: Die gezählten Formen sind die gedruckten. Beispiel: 36 Seiten, zwei Lagen je Bogen, Schön- und Widerdruck, nur Formen gewichtet: 2 × F16 + F4 hat wie 3 × F16 vier Formen, die F4 steht bei „Mitte“ vor den beiden F16 (dazwischen gäbe es sechs Formen).
- Lage (`sheets_per_section` = n, Auto = 1): n Bogen liegen aufeinander, Bogen 1 oben mit der Vorderseite nach oben, und werden zusammen gefalzt. Seiten und Blätter zählen durch die ganze Lage. Bei einem einzigen Bruch ergibt das ineinandergesteckte Bogen, Bogen 1 außen.
- Sammeln: Beim Zusammentragen nimmt jede Lage die nächsten Seiten. Beim Ineinanderstecken nimmt Lage k (von außen gezählt) mit ihrer vorderen Hälfte die nächsten Seiten von vorn und mit ihrer hinteren Hälfte die nächsten Seiten von hinten.
- Zellen: Breite und Höhe einer Zelle sind das Endformat, bei um 90° gedrehten Seiten vertauscht. Jede Zellkante ist Kopf, Fuß, Bund oder Vorderkante der Seite darin. Ränder (`StripCellParams`):
  - Kopf: `trim_head`.
  - Fuß: `trim_foot`.
  - Vorderkante: `trim_face`, auf der Hälfte `lip_side` zuzüglich Vorfalz `lip`. Vorn ist die Hälfte des Falzbogens, in der Seite 1 liegt.
  - Bund: `spine` ÷ 2 zuzüglich Fräsrand `milling`.

  Regeln für Paneelbreiten (Wickelfalz, 5.21) setzen die Breite ihrer Spalte und damit das Endformat der Seiten darin.

  Vorfalz und Fräsrand kommen aus der Bindung des Produkts, wenn das Layout 0 angibt. Jede Spalte und jede Zeile nimmt an jeder Kante den größten Rand ihrer Zellen. Bei Kopfbindung liegt der Bund am Kopf.
- Falzlinien: Ein Falz knickt das Papier an den Zellkanten, die er zusammenbringt. Stücke derselben Linie mit derselben Richtung werden verbunden. Die Richtung gilt von der Vorderseite gesehen: „Über“ ist ein Talfalz, „Unter“ ein Bergfalz. Liegt der Teil beim Falzen gewendet, kehrt sich die Richtung um; eine Linie kann daher aus Stücken beider Richtungen bestehen.
- Mehrere Falzbogen je Druckbogen (`n_up`): Die Positionen laufen zeilenweise ab oben links. Zwischen den Zeilen liegt der Schnittsteg `cut_gutter_h`, zwischen den Spalten `cut_gutter_v`. Bei „Kopf an Kopf“ steht entlang der Kopfrichtung von Seite 1 jeder zweite Falzbogen um 180° gedreht, so dass sich die Köpfe treffen. „Kopf an Fuß“ und „Auto“ lassen alle Falzbogen gleich stehen. Beim Umschlagen und Umstülpen liegen Schöndruck- und Widerdruckhälfte einen Schnittsteg auseinander.
- Inhalt der Positionen:
  - Weitere Falzbogen: Die Falzbogen eines Schemas laufen der Reihe nach über die Positionen. Auf dem letzten Druckbogen eines Schemas bleiben Positionen leer.
  - Doppelnutzen: Jede Position trägt denselben Falzbogen; die Ergiebigkeit ist die Zahl der Positionen.
  - „Kommen und Gehen“ folgt in 1.x (C04). Bis dahin meldet die Engine `E_INVALID_VALUE`, und die Falzbogen laufen der Reihe nach.
- Rückseite: Die Liste der Rückseite nennt zu jedem Slot der Vorderseite die Seite dahinter.
- Laufrichtung: Läuft der Bundfalz quer zur Laufrichtung des Papiers, meldet die Engine `W_GRAIN_DIRECTION` je Layout. Lange Laufrichtung (`grain` = lang) heißt parallel zur langen Bogenkante. Ohne festes Bogenformat zählt die Größe des Blocks.
- Signaturliste: Jede Lage gibt einen Eintrag mit Schema, erstem Druckbogen und ihren Seiten in Leserichtung; Leerseiten bleiben leer. Die Nummer zählt im Teil über Layoutgrenzen weiter.

## 7c. Bundzuwachs (5.11)
- Tiefe eines Blatts: die Zahl der Blattpaare, die es am Bund umschließen. Ein Blattpaar sind zwei am Bund verbundene Blätter: Zellen, die sich auf dem Bogen an ihren Bundkanten berühren. Ein Blatt ohne Partner bildet ein Paar für sich.
- Beim Ineinanderstecken zählen alle Paare der äußeren Lagen mit, auch die früherer Layouts desselben Teils, soweit deren Bogen gedruckt werden (Bogenbegrenzung der Zuordnung). Schneidet die Begrenzung eine Lage aus mehreren Bogen, zählen nur die Paare ihrer gedruckten Bogen. Beim Zusammentragen zählt jede Lage für sich.
- Betrag aus dem Papier: Tiefe × Blattdicke × Faktor, im Modell „π/2“ zusätzlich × π/2. Die Blattdicke kommt aus dem Papier des Bogens, sonst aus dem Papier des Teils (Dicke in µm oder Grammatur × Volumen). Ohne Papier gibt es keinen Bundzuwachs. Eine Tabelle nennt den Betrag je Tiefe von außen; tiefer liegende Blätter nehmen den letzten Wert.
- Verschieben: Der Inhalt eines Blatts rückt um Betrag(Tiefe) − Betrag(Nullpunkt) zum Bund. Der Nullpunkt (`zero_leaf`) ist die Tiefe `index` von außen oder, von innen gezählt, die innerste Tiefe der Sammeleinheit − `index`. Negative Werte schieben vom Bund weg.
- Skalieren: Der Inhalt wird quer zum Bund um Betrag(Tiefe) schmaler; die Bundkante bleibt stehen.
- Endformat und Clip bleiben am Nutzen, nur der Inhalt bewegt sich. `creep_shift` nennt die Verschiebung. `I_CREEP_APPLIED` erscheint einmal je Layout mit dem größten Betrag in pt.
- Signaturliste: `creep_range` nennt den Ausgleich von Seite 1 (äußerstes Blatt) und der mittleren Seite (innerstes Blatt) der Lage.
- Kalibrierhilfe: `spork_engine::creep::calibrate` löst die Formel nach dem Faktor auf: gemessener Versatz des innersten Blatts ÷ (Tiefe × Blattdicke, im Modell „π/2“ × π/2).

## 7d. Anschnitt erzeugen (5.12)
- Ziel je Kante: die Breite `width` der Seitenanpassung, bei festem Anschnitt des Slots dessen Werte; die Obergrenze des Slots kappt beides.
- Reicht der Anschnitt der Seite an jeder Kante, bleibt er. Fehlt an einer Kante etwas, erhält die ganze Seite den Zielanschnitt, auch an Kanten mit eigenem Anschnitt; so entsteht keine Naht zwischen echtem und erzeugtem Anschnitt.
- Spiegeln und Strecken: Die Komposition zeichnet die Streifen und Ecken um das Endformat (6.4). Der Clip ist Endformat + Ziel, die Nachbarregel gilt wie für echten Anschnitt. Bei einem frei gedrehten Nutzen liegen die Streifen an den gedrehten Kanten des Endformats: `BleedGen.frame` trägt das Endformat vor der Drehung und die Drehung selbst, denn `trim_rect` ist dann das umschließende Rechteck.
- Skalieren: Die Seite wird um die Mitte ihres Endformats so wenig wie möglich vergrößert, bis ihr Anschnittrahmen (ohne BleedBox ihr Endformat) den Nutzen samt Zielanschnitt deckt. Das meldet kein `W_SCALED`.
- Jede erzeugte Seite meldet `I_BLEED_GENERATED` mit der Methode; `W_BLEED_MISSING` entfällt für sie.

## 7e. Doppelseiten teilen (5.22)
- **Erkennen:** Je Teil ist das Endformat die feste Größe des Produkts, sonst die schmalste Seite des Teils. Gefalzte Produkte zählen nicht mit: Ihre Montageseiten sind absichtlich breit (7f). Eine Seite einer Quelle, die höchstens 1 mm vom doppelten Endformat abweicht (doppelte Breite, gleiche Höhe, in ihrer eigenen Ausrichtung), ist eine Doppelseite in Leseansicht. Je Teil und Quelle meldet die Engine `I_SPREADS_DETECTED` mit der Zahl solcher Seiten (`count`) und der ersten davon (`first`, ab 1 in der Quelle). Ohne Einzelseiten und ohne feste Größe ist nichts zu erkennen.
- **Hälften:** `PageAdjust.spread_half` (`left` oder `right`) macht aus einer logischen Seite die Hälfte ihrer Quellseite. Das Endformat ist die linke bzw. rechte Hälfte des gewählten Rahmens (geteilt in der Mitte, nach `/Rotate` und vor Drehung und Spiegelung der Seitenanpassung). Der Anschnitt endet an der Teilung: Am Bund hat jede Hälfte keinen Anschnitt, an den anderen Kanten den ihrer Quellseite.
- **Befehl** `SplitSpreads` (Session): Jede genannte Seite weicht zwei Seiten derselben Quellseite mit `spread_half` links und rechts, mit den mitgegebenen Ids. Sie stehen an ihrer Stelle im Seitenpool und in jedem Teil, in Teilen von Produkten mit Leserichtung rechts nach links die rechte Hälfte zuerst. Abgelehnt werden Leer- und Platzhalterseiten, Seiten, die schon Hälfte sind, und Seiten, die ein Umschlag (Montagefläche) oder ein Nutzen direkt zeigt.
- Erste und letzte Seite: Ob sie einzeln oder doppelt sind, entscheidet der Aufrufer, indem er sie nennt oder weglässt. Die Quelldatei bleibt unverändert.

## 7f. Gefalzte Produkte ohne Bindung (5.21)
- Ein gefalztes Produkt (`ProductKind::Folded`) nennt sein Falzschema. Das Endformat des Produkts ist das **geschlossene** Format. Die Paneele des offenen Bogens kommen aus dem Schema: Spalten so breit wie das Endformat, Regeln für Paneelbreiten setzen einzelne Spalten (eingeschlagene Paneele kürzer); Zeilen so hoch wie das Endformat.
- **Einzelpaneele:** Ein Signatur-Layout setzt jede Seite in ihr Paneel (7b), mit Steg 0 zwischen den Paneelen; „Doppelnutzen“ (`block_content: repeat`) wiederholt den offenen Bogen. Die Falze eines gefalzten Produkts bleiben geschlossen: Seiten, die an einem Falz aneinanderstoßen, haben dort keinen Anschnitt, und `W_BLEED_CLIPPED_BY_NEIGHBOR` entfällt dafür (an jeder Kante, auf der eine Falzlinie liegt). Zwischen den Nutzen gilt die Nachbarregel wie sonst.
- **Montageseiten:** In jedem anderen Layout zeigt eine Seite des Produkts den ganzen offenen Bogen, ungerade Seiten des Teils die Außenseite (Vorderseite des offenen Bogens), gerade die Innenseite.
  - Jeder Nutzen mit einer Montageseite bekommt die Falzlinien seiner Paneele, im Seitenrahmen von der linken unteren Ecke des Endformats aus, mit dem Nutzen gedreht. Auf der Innenseite liegen sie gespiegelt (x → offene Breite − x) mit umgekehrter Richtung. Falzmarken (`fold_line`) stehen so an jeder Paneelgrenze.
  - Mit festem Endformat prüft die Engine jede Montageseite des Layouts gegen die Paneele nebeneinander: Weicht sie in Breite oder Höhe um mehr als 0,1 mm ab, meldet sie `W_PAGE_SIZE_MISMATCH` (`dw`, `dh` in pt).
  - Ohne festes Endformat folgt das geschlossene Format aus dem häufigsten Format der Seiten des Teils: Die Spalten gleicher Breite (auch die kürzeren) teilen sich die offene Breite abzüglich fester Spalten und zuzüglich der Verkürzungen; die Höhe ist die offene Höhe ÷ Zeilen.
  - Fehlt das Schema, meldet die Engine `E_PRESET_MISSING`, lässt es sich nicht falzen, `E_INVALID_VALUE` (Feld `fold`), je Teil einmal beim ersten Layout. Die Seiten stehen dann ohne Falzlinien.
- **Mitgelieferte Schemata** (Paneel 0 links auf der Außenseite; Verkürzung je eingeschlagenem Paneel):

  | Schema | ID | Paneele | Falze |
  |---|---|---|---|
  | Wickelfalz 6-seitig | `fold.roll-6` | 3, Paneel 0 −2 mm | beide nach hinten, von links eingerollt |
  | Wickelfalz 8-seitig | `fold.roll-8` | 4, Paneel 0 −4 mm, Paneel 1 −2 mm | alle nach hinten, von links eingerollt |
  | Zickzackfalz 6-seitig | `fold.zigzag-6` | 3 gleich breit | abwechselnd hinten, vorn |
  | Zickzackfalz 8-seitig | `fold.zigzag-8` | 4 gleich breit | abwechselnd hinten, vorn, hinten |
  | Altarfalz 8-seitig | `fold.gate-8` | 4, Paneele 0 und 3 −2 mm | Außenpaneele nach hinten zur Mitte, dann in der Mitte |
  | Kreuzfalz 8-seitig | `fold.cross-8` | 2 × 2 gleich groß | zuerst waagerecht, dann senkrecht |

## 7g. Mehrteiler: Umschlag und Rückenbreite (5.4, C10)
- **Rückenbreite:** Nur gebundene Produkte mit Rücken haben eine: Klebebindung, Fadenheftung und flach öffnende Bindung. Der Inhalt sind alle Teile außer Umschlag und Schutzumschlag.
  - Blattzahl eines Inhaltsteils: ⌈Seiten ÷ 2⌉. Seiten sind die Seiten seiner Falzbogen, also mit den Leerseiten, die der Signaturplan ergänzt, und dazu die Seiten des Teils, die auf keinem Falzbogen stehen (etwa auf einem N-up-Layout); ohne Falzbogen die Seiten des Teils.
  - Blattdicke aus dem Papier des Teils, sonst aus dem Bogenpapier des ersten Layouts mit Papier, das den Teil nennt oder keinen Teil nennt (ein Layout ohne Teile nimmt alle) (`thickness`, bei Volumen Grammatur × Volumen).
  - Berechnet = Σ Blattzahl × Blattdicke über die Inhaltsteile. Fehlt einem Inhaltsteil mit Seiten die Dicke, ist sie unbekannt.
  - „Auto“: Rückenbreite = berechnet + Zugabe. „Fest“: Rückenbreite = feste Breite. Weicht die berechnete dann um mehr als 0,5 mm ab, meldet die Engine `W_SPINE_WIDTH_CHANGED` am Produkt mit `fixed`, `computed` und `diff` (computed − fixed) in mm mit zwei Nachkommastellen: Seitenzahl oder Papier haben sich seit dem Festlegen geändert.
  - Ausgabe: `ImposedJob.spines` je Produkt mit Rücken: Blattzahl, Rückenbreite und berechnete Breite in pt (unbekannt fehlen sie).
  - Ablauf: Die Engine plant mit der Rückenbreite aus den Seiten der Teile. Ändern ergänzte Leerseiten die Breite und hat ein solches Produkt einen Umschlag, plant sie ein zweites Mal mit der endgültigen Breite. Der Inhalt hängt nicht vom Umschlag ab, also genügen zwei Durchläufe.
- **Umschlag aus vier Einzelseiten** (Teil der Art Umschlag ohne Montagefläche, Seiten U1–U4 in Leserichtung): Ein Signatur-Layout setzt ihn, etwa mit einem Schema F4 (außen U4 | U1, innen U2 | U3). Hat das Produkt eine Rückenbreite, liegt an jeder Bundkante statt Bundsteg und Fräsrand die halbe Rückenbreite; jeder Falz des Schemas wird zu zwei Rilllinien an den Kanten des Rückens, mit Richtung und Reihenfolge des Falzes. Sonst gilt 7b. Klappen gibt es nur bei der Montagefläche.
- **Umschlag als Montagefläche** (`CoverSource::Spread`): Die Seite `outside` zeigt von links U4, Rücken, U1 (bei Leserichtung rechts nach links U1, Rücken, U4), mit Klappen außen daneben: die hintere an U4, die vordere an U1. Die Seite `inside` ist die Rückseite davon, gespiegelt wie in 7f.
  - Paneele: Breite und Höhe des Endformats des Produkts (fest, sonst das häufigste Endformat der Inhaltsseiten), der Rücken in Rückenbreite, die Klappen in ihrer Breite.
  - In jedem Layout außer Signaturen bekommt ein Nutzen mit einer dieser Seiten die Rilllinien an den Paneelgrenzen, im Seitenrahmen wie in 7f: auf der Außenseite Bergfalz (`Unter`), Reihenfolge 1 am Rücken, 2 an den Klappen; auf der Innenseite gespiegelt als Talfalz (`Über`). Falzmarken (`fold_line`) stehen so an den Rillungen.
  - Prüfung je Seite: Weicht die Höhe um mehr als 0,1 mm vom Endformat ab, meldet die Engine `W_PAGE_SIZE_MISMATCH` (`dw`, `dh` in pt gegen die Paneele). Weicht die Breite um mehr als 0,5 mm ab, meldet sie `W_SPINE_WIDTH_MISMATCH` mit `expected` (Rückenbreite), `actual` (Breite der Seite − 2 × Endformatbreite − Klappen) und `diff` (actual − expected), in mm mit zwei Nachkommastellen.
  - Ausgleich: Die Seite steht wie jede Seite nach ihrer Ausrichtung im Nutzen, vorgegeben mittig. Ist der Nutzen so breit wie die Paneele, verteilt sich die Differenz gleichmäßig auf beide Seiten des Rückens („Rücken mittig ausgleichen“). Die Oberfläche bietet das an, indem sie die Nutzenbreite auf die Paneele setzt.
  - Ohne Rückenbreite gibt es weder Rilllinien noch Prüfung.

## 7h. Sammelform (5.9)
Eine Sammelform setzt mehrere Produkte auf einen Bogen. Die Engine sucht Belegungen und verteilt die Mengen so auf sie, dass möglichst wenig gedruckt wird. Jede Belegung wird eine eigene Form mit eigener Auflage.

- **Einträge** (`GangItem`): je Eintrag ein Produkt mit Menge, Priorität und der Angabe, ob er gedreht werden darf.
  - Seiten: die Seiten des Produkts unter den Seiten des Layouts, in Teil- und Seitenfolge. Die erste steht auf der Vorderseite, die zweite dahinter, wenn die Druckart eine Rückseite druckt.
  - Format: das Endformat der ersten Seite in eigener Ausrichtung; hat sie keins, das feste Endformat des Produkts.
  - Platzbedarf: Endformat plus der größte verfügbare Anschnitt der Seiten des Eintrags, ringsum gleich; dazu `spacing` zum Nachbarn. Darf der Eintrag gedreht werden (`allow_rotation`), liegt er auch um 90° gedreht. Liegt die Laufrichtung fest, setzt man `allow_rotation` aus.
  - Ausgelassen wird ein Eintrag mit `W_GANG_ITEM_LEFT_OUT` am Layout (`product` = Name des Produkts, `cause`): `pages` ohne Seiten oder mit mehr als zwei, `size` passt in keiner Lage auf den Bogen, `duplicate` das Produkt steht schon in einem früheren Eintrag, `forms` kein Platz mehr unter der Formgrenze. Einträge mit Menge 0 bleiben still weg; die Prüfung des Auftrags meldet sie.
- **Bogen:** Die Sammelform braucht einen festen Bogen. Ohne festes Format meldet sie `E_INVALID_VALUE` (`field` = `sheet.size`) und setzt nichts. Fläche ist der druckbare Bereich, beim Umschlagen und Umstülpen eine Hälfte; die Hälften trennt `spacing`. Der Block ist das Rechteck um die belegten Flächen und wird wie jeder Block ausgerichtet (3).
- **Belegungen (Phase 1):** Eine Belegung sagt, welche Einträge wie oft auf einem Bogen stehen, und wo.
  - Packer (ohne Blockbelegung): MaxRects mit kürzester Restkante (BSSF) und mit kleinster Restfläche (BAF), Skyline (tiefste Oberkante, dann links) und Guillotine (kleinste Restfläche, der Rest wird in zwei möglichst gleich große Teile geteilt). Jedes Teil setzt der Packer an die untere linke Ecke seines Platzes. Bei Gleichstand gewinnt die tiefere, dann die linkere Lage, dann die ungedrehte.
  - Reihenfolgen: Fläche absteigend, dann längste Kante absteigend; Gleichstand nach Priorität absteigend, dann nach der Folge der Einträge. Statt Zufall gibt es diese festen Kombinationen aus vier Packern und zwei Reihenfolgen.
  - Wunschmengen: Für eine Zielauflage R will die Belegung von jedem Eintrag ⌈Menge ÷ R⌉ Stück. Zielauflagen sind ⌈Menge ÷ k⌉ für jeden Eintrag und k = 1 … 4, sortiert und ohne Doppelte, höchstens 48 gleichmäßig aus der Liste. Dazu kommt je Eintrag eine Belegung nur aus ihm.
  - Füllen: erst die Wunschmengen in der Reihenfolge, je Eintrag bis zum ersten Teil, das nicht mehr passt. Dann füllt die Engine auf: Sie nimmt den Eintrag der Belegung mit dem größten Wert Menge ÷ (Anzahl + 1), der noch passt, bis keiner mehr passt.
  - Mit `guillotine_only` zählt eine Belegung nur, wenn der Schnittplan (9a) sie zerlegen kann. Der Guillotine-Packer erfüllt das immer.
  - **Blockbelegung** (`blocks`, Standard an; Befund des Projektinhabers an Abnahmepunkt 2):
    - Anforderung: Der Bediener plant eine Sammelform, die sich am Planschneider einfach trennen lässt, auch wenn sie dafür mehr Bogen braucht. Eingabe: Einträge, Bogen, Abstand, Formgrenze. Ergebnis: Jede Form zerfällt in drei Schnittgängen. Durchgehende Schnitte teilen den Bogen in Streifen, Schnitte quer dazu jeden Streifen in Reihen, Schnitte quer zu den Reihen jede Reihe in Nutzen. Eine Reihe trägt nur ein Produkt in einer Lage; die Reihen eines Produkts liegen in ihrem Streifen als Block mit denselben Spalten übereinander. Abnahme: Ein Prüfer ohne Engine-Code zerlegt jede Form von vier gemischten Aufträgen so, darunter die Sammelform des Beispielsatzes; alle Mengen sind gedeckt. Ohne Blockbelegung findet er dort Formen, die das nicht erfüllen.
    - Blockpacker: Er füllt den Bogen mit Streifen voller Höhe nebeneinander; ein zweiter Lauf legt sie quer. Jeder Streifen ist so breit wie sein erster Block. Ein Block ist ein Raster aus Spalten × Reihen eines Eintrags in einer Lage.
    - Wunschmengen: Je Eintrag in der Reihenfolge setzt er Blöcke, bis die Wunschmenge steht oder keiner mehr passt. Ein Block kommt ans Ende eines Streifens (so viele Spalten, wie die Streifenbreite fasst) oder in einen neuen Streifen voller Höhe. Er hat so wenige Reihen und Spalten, wie die fehlenden Stück brauchen, höchstens so viele, wie passen. Es gewinnt der Block mit den meisten fehlenden Stück, dann einer in einem bestehenden Streifen, dann der mit mehr Stück, dann der erste.
    - Auffüllen: Der Eintrag mit dem größten Wert Menge ÷ (Anzahl + 1) bekommt eine Reihe mehr: unter seinem Block, wenn der einen Streifen abschließt und Platz ist; sonst eine neue Reihe in einem Streifen, die mit den meisten Stück; sonst einen neuen Streifen aus einer Spalte voller Höhe. Passt nichts, scheidet er aus.
    - Lagen: Je Streifenrichtung gibt es drei Läufe, ohne Vorzug, mit aufrechten Blöcken zuerst und mit gedrehten zuerst. Der Vorzug geht allen anderen Regeln vor. So findet die Engine auch ein aufrechtes Raster mit einer gedrehten Spalte daneben.
    - Blockbelegungen sind immer guillotinefähig, `guillotine_only` wirkt dann nicht. Phase 2 bleibt gleich.
  - Belegungen mit denselben Anzahlen zählen einmal; es bleibt die zuerst gefundene.
- **Auflagen (Phase 2):**
  - Beim Umschlagen und Umstülpen druckt jeder Bogen die Belegung zweimal. Geplant wird deshalb mit ⌈Menge ÷ 2⌉ je Eintrag; auch `lp_sheets` zählt so.
  - LP-Relaxierung: Minimiere Σ c·x über die Belegungen unter Σ Anzahl × x ≥ Menge je Eintrag, x ≥ 0. c = 1 bei `min_sheets`. Bei `min_waste` ist c = 1 + Nutzung der Belegung; Überproduktion kostet dann mit ihrer Fläche. Bei gleichen Kosten gewinnen Belegungen mit mehr verschiedenen Einträgen: c sinkt um 10⁻⁷ je Eintrag (relativ). Gelöst wird mit dem Simplex-Verfahren in zwei Phasen nach Blands Regel.
  - Ganzzahlig, auf zwei Wegen; der günstigere gilt, bei Gleichstand der erste:
    1. Jede Auflage wird aufgerundet.
    2. Jede Auflage wird abgerundet. Dann gibt die Engine Bogen für Bogen die Belegung dazu, die am meisten fehlende Stück je Kosten deckt; eine neue Form kostet dabei ihre Formkosten mit. Bei Gleichstand gewinnt eine Form des Plans, dann die erste Belegung. Beim ersten Plan steht dafür auch eine neue Belegung bereit, deren Wunschmengen die fehlenden Stück sind (von allen Packern und Reihenfolgen die, die am meisten davon deckt).
    - Danach senkt die Engine jede Form der Reihe nach um je einen Bogen, solange alle Mengen gedeckt bleiben.
  - Kosten eines Plans = Σ c·x + `form_cost` × Formen.
  - Verbessern: Die Engine probiert, eine Form wegzulassen, und zwei im Auflagenrang benachbarte Formen zu einer Belegung aus beiden zusammenzufassen. Für die neue Belegung sucht sie die kleinste Zielauflage, bei der alle Einträge beider Formen ihre Wunschmenge bekommen. Nach jedem Versuch rechnet sie das LP auf den verbliebenen Formen neu, rundet und senkt. Sie übernimmt den günstigsten Versuch, wenn die Kosten nicht steigen, und wiederholt das, bis keiner mehr hilft.
  - Formgrenze `max_forms`: Solange mehr Formen da sind, übernimmt die Engine den günstigsten Versuch, auch wenn er mehr kostet. Geht keiner, lässt sie den Eintrag mit der niedrigsten Priorität aus (bei Gleichstand den letzten, `cause` = `forms`) und plant ohne ihn neu.
- **Ausgabe:**
  - Je Form ein Bogen, Formen nach Auflage absteigend. `copies` ist die Auflage der Form, `run_length` addiert den Zuschuss der Presse (9). Ergiebigkeit ist die Zahl der sichtbaren Nutzen mit Seite, beim Umschlagen und Umstülpen mal 2.
  - `ImposedJob.gang_plans` je Sammelform-Layout: die Einträge mit Menge und Produziertem (Überproduktion = Produziertes − Menge) und `lp_sheets`, die aufgerundeten Bogen der LP-Relaxierung mit c = 1. Kein Plan aus den gefundenen Belegungen braucht weniger Bogen. Produziert zählt die Pipeline aus den Bogen: sichtbare Nutzen mit der ersten Seite des Eintrags auf der Schöndruckhälfte × Auflage, beim Umschlagen und Umstülpen mal 2. Ausgeblendete Nutzen (Überschreibung `hidden`) nehmen ihre Stücke von jedem Bogen ihrer Form. Danach erhöht die Pipeline die Auflagen, bis jeder Eintrag seine Menge wieder erreicht. Sie geht die zu kurzen Einträge der Reihe nach durch; jeweils druckt die Form mit den meisten Stücken des Eintrags je Bogen die fehlenden Bogen nach, bei Gleichstand die erste. Ist jedes Stück eines Eintrags ausgeblendet, meldet sie `W_GANG_ITEM_LEFT_OUT` mit Ursache `hidden`.

## 7i. Kacheln (5.10)
Kacheln teilen eine große Seite (Poster) auf mehrere Bogen. Jede Seite des Layouts ist ein Poster; jede Kachel wird ein eigener Bogen.

- **Eingang** (`Generator::Tiling`):
  - Poster: das Endformat der Seite, mit `scale` als Prozentwert der Seitenanpassung vergrößert (andere Skalierungen gelten nicht, weil es keinen Nutzen gibt, an den sie sich anpassen). Leere und fehlende Seiten ergeben keine Kacheln.
  - `overlap` ≥ 0: Breite des Streifens, den benachbarte Kacheln über ihre Zellgrenze hinaus zeigen.
  - `glue_edge`: Kante jeder Kachel, die den Klebestreifen trägt. Entlang ihrer Achse zeigt nur diese Innenkante die Überlappung; die Gegenkante endet an der Zellgrenze und wird dort beschnitten. Entlang der anderen Achse und ohne `glue_edge` zeigen beide Innenkanten die Überlappung.
  - `tile_size`: `equal` (Standard) macht alle Zellen einer Achse gleich groß. `smaller_edges` füllt die Zellen von links bzw. oben voll; die letzte Spalte bzw. Zeile nimmt den Rest.
  - `tile_order`: `rows` zählt Zeile für Zeile von oben links, `cols` Spalte für Spalte.
  - `labels`: Bezeichnung je Kachel; `align_marks` (Standard an): Ausrichtungsmarken auf der Überlappung.
- **Fläche:** der druckbare Bereich, beim Umschlagen und Umstülpen eine Hälfte. Ohne festen Bogen meldet das Layout `E_INVALID_VALUE` (`field` = `sheet.size`). Mit `labels` bleibt unten ein Streifen von 5 mm für die Bezeichnung frei.
- **Zellen und Kacheln:** Spalten und Zeilen teilen das Poster unabhängig voneinander in Zellen, x von links, y von oben.
  - Endformat einer Kachel ist ihre Zelle plus die Überlappung an den Innenkanten, die nach der Klebekanten-Regel einen Streifen zeigen; dort wird sie geschnitten.
  - Anschnitt: an Posterkanten der verfügbare Anschnitt der Seite auf dieser Kante, an inneren Schnittkanten der größte verfügbare Anschnitt der Seite (der Inhalt läuft dort weiter).
  - Eine Kachel passt, wenn ihr Endformat mit Anschnitt in die Fläche passt.
  - `equal`: die kleinste Zahl n, bei der jede Kachel mit der Zellbreite L ÷ n passt.
  - `smaller_edges`: Von vorn bekommt jede Zelle die größte Breite, mit der ihre Kachel passt. Passt der Rest als letzte Kachel (mit der Posterkante), endet die Reihe.
  - Bleibt einer Kachel kein Platz für eine Zelle (oder wären es mehr als 1.000 je Achse), meldet das Layout `E_SHEET_TOO_SMALL` und setzt dieses Poster nicht.
  - Lage: Die Engine rechnet das Raster aufrecht und um 90° gedreht (Kopf rechts) und nimmt das mit weniger Kacheln, bei Gleichstand aufrecht.
- **Bezeichnung:** Zeile als Buchstabe (A … Z, dann AA, AB …), Spalte als Zahl ab 1: `A1` oben links, `A2` rechts daneben, `B1` darunter.
- **Ausgabe:** je Kachel ein Bogen mit einem Nutzen, Endformat und Clip wie oben. Die Seite steht unskaliert (bis auf `scale`), so dass ihr Ausschnitt auf dem Endformat liegt. Der Block umfasst Kachel, Anschnitt und den Streifen für die Bezeichnung und wird wie jeder Block ausgerichtet (3). Ergiebigkeit 1; die Auflage ist die Menge des Produkts.
- **Marken** (Herkunft `MarkOrigin::Tiling`, nach den Marken der Markensätze und des Layouts, über dem Inhalt):
  - Ausrichtungsmarken: an jeder Innenkante mit Überlappungsstreifen drei Striche quer zur Zellgrenze bei 1/6, 1/2 und 5/6 ihrer Länge. Jeder beginnt an der Zellgrenze und reicht min(Überlappung, 5 mm) in den Streifen; Strichstärke 0,25 pt, Passerfarbe. Nach dem Zusammensetzen liegen sie unter der Nachbarkachel oder sind abgeschnitten.
  - Bezeichnung: Inter 8 pt, Passerfarbe, links bündig mit dem Anschnitt der Kachel, die Grundlinie 3,5 mm unter seiner Unterkante. Text: Bezeichnung, bei mehreren Postern mit der Seitenzahl davor (`2 · B3`).
  - Variablen für Markentexte und Bedingungen: `tile.label`, `tile.row`, `tile.col`, `tile.index`, `tile.count` (ab 1; ohne Kachel leer bzw. 0).

## 8. Zuordnung der Seiten (5.16)
- Ein Layout sieht die Seiten seiner Teile in Teilreihenfolge, ohne genannte Teile alle Teile des Auftrags.
- Bereichsregel: Positionen beziehen sich auf diese Seitenliste, bei mehreren Regeln jede auf dieselbe ungefilterte Liste. Die erste Bereichsregel bestimmt die Reihenfolge, alle weiteren Regeln filtern nur. Formatregel: Endformat innerhalb der Toleranz, ohne Drehung; Leerseiten passen immer.
- Ein Layout nimmt die Seiten, die es setzt; spätere Layouts sehen nur den Rest. Mit Bogenzahlregel zählen nur seine ersten n Bogen.
- Der Bogenzähler im Teil (`index_in_part`) läuft über Layoutgrenzen weiter.
- **Gemischte Endformate (Katalog B08):** `sizes::size_groups` ordnet die Seiten, die ein Layout nach Teilen und Regeln nimmt, nach Endformat in eigener Ausrichtung. Zwei Endformate sind gleich, wenn Breite und Höhe je höchstens 0,5 mm abweichen; die Gruppe trägt das Format ihrer ersten Seite. Leerseiten zählen nicht mit. Die größte Gruppe steht vorn, bei Gleichstand die zuerst gefundene. Was frühere Layouts nehmen, bleibt hier unberücksichtigt, damit die Gruppen für das Layout selbst gelten.
- Ein Layout mit gleichen Nutzen (N-up, Step & Repeat, Schneiden & Stapeln, Signatur) ohne Formatregel, dessen Seiten mehr als ein Endformat haben, meldet `I_MIXED_PAGE_SIZES` mit der Zahl der Formate (`count`) und den Formaten in mm (`sizes`, „B × H“, durch Komma getrennt, in Gruppenfolge).
- `sizes::split_by_size` macht daraus ein Layout je Endformat. Das erste behält die Id und nimmt die größte Gruppe; jede weitere Gruppe bekommt eine Kopie mit neuer Id aus dem `IdGen` und dem Format im Namen („Name (148 × 210 mm)“). Jedes Layout erhält eine Formatregel für sein Format mit 0,5 mm Toleranz; eine vorhandene Formatregel wird ersetzt. Bei N-up, Step & Repeat und Schneiden & Stapeln wird die Nutzengröße das Endformat; Signaturen behalten ihr Schema. Feste Zeilenhöhen und Spaltenbreiten eines Step-&-Repeat-Layouts gelten für seine alte Nutzengröße: Ein Layout, dessen Endformat davon abweicht, verliert sie und rechnet mit der neuen Nutzengröße. Der Aufrufer setzt die Kopien direkt hinter das Layout, damit sie dieselben Seiten sehen, und wendet das Ergebnis als einen Schritt an (`ReplaceJob`). Mit nur einem Endformat gibt es nichts zu teilen.

## 9. Auflage und Statistik
- `copies` = ⌈Auflage ÷ Ergiebigkeit⌉ (ohne Auflage: 1); bei der Sammelform die Auflage der Form (7h). Auflage ist die größte Auflage der Produkte mit Seiten auf dem Bogen, auf einem Bogen ohne Seiten die des Layout-Produkts; `run_length` = `copies` + Zuschuss der Presse (fix + Prozent, aufgerundet).
- Ergiebigkeit eines Bogens: wie oft die seltenste Seite auf dem Bogen steht, Vorder- und Rückseite zusammen gezählt, beim Umschlagen und Umstülpen mal 2. Eine Seite, die nur auf der Rückseite steht, zählt also mit. Ausgeblendete Nutzen zählen nicht; steht eine Seite nur auf ausgeblendeten Nutzen, gilt 1. Mehr als die Ergiebigkeit des Generators ergibt sich nie.
- Nutzung = Fläche der belegten Endformate ÷ Papierfläche über alle Bogen; Abfall = Rest. Belegt ist ein sichtbarer Nutzen, der eine Seite zeigt oder zu einem Falzbogen gehört (auch Vakatseiten).
- Schnitte = Schnitte des Schnittplans (9a) je Bogen. Lässt sich eine Form nicht mit der Planschneidemaschine zerlegen, zählen für ihre Bogen die verschiedenen Schnittpositionen der Nutzen; frei gedrehte zählen dann nicht mit, wie bei den Schnittlinien des Bogens.
- Formen/Platten: je Bogen eine Form, mit eigener Rückseite zwei. Sind Farben des Teils bekannt, zählen Platten je Farbe.

## 9a. Schnittplan (5.20)
- Je Form ein Plan für die Planschneidemaschine (Guillotine): Jeder Schnitt geht gerade ganz durch den Stapel, der gerade in der Maschine liegt. Bogen derselben Form teilen ihren Plan (`ImposedJob.cut_plans`, mit den Bogen, die ihn nutzen).
- Stücke: die sichtbaren Nutzen der Vorderseite (beim Umschlagen und Umstülpen beide Hälften). Ein frei gedrehter Nutzen ist das Rechteck um seinen gedrehten Endformatrahmen: Die Maschine schneidet dieses Rechteck heraus, den Rest schneidet man von Hand. Bei Signaturen sind die Stücke die Falzbogen: je Position die Fläche eines Falzbogens mit seinen Rändern; die Seiten trennt erst der Beschnitt nach dem Binden.
- Zerlegung, rekursiv:
  1. **Randschnitte:** zuerst die Ränder des Bogens bis an das Rechteck um alle Stücke, in einer Richtung, dann in der anderen.
  2. **Streifen:** Der Stapel zerfällt in der aktuellen Richtung an jeder Lücke, die kein Stück kreuzt, in Gruppen. Zwischen zwei Gruppen liegt ein Schnitt, mit Steg zwei (der Steg ist Abfall). Lässt sich in der aktuellen Richtung nichts trennen, wird gewendet.
  3. **Nutzen:** Jede Gruppe wird gewendet und in der anderen Richtung genauso zerlegt, erst an ihren Rändern, dann an ihren Lücken, bis jedes Stück allein ist.
  - Lässt sich eine Gruppe mit mehreren Stücken in keiner Richtung trennen, meldet die Engine `W_NOT_GUILLOTINE_CUTTABLE` am Layout; die Form hat dann keinen Plan.
- Reihenfolge: In einer Richtung laufen die Schnitte von der niedrigen Seite (links, unten) zur hohen; die hohe Seite liegt am Sattel. **Maß ab Sattel** = hohe Kante des Stapels − Schnittposition; es nimmt in einer Folge ab. Was vor dem Messer liegt, ist die nächste Gruppe oder Abfall; nur der Randschnitt an der hohen Seite lässt den Abfall am Sattel. Die Gruppen kommen danach der Reihe nach von unten bzw. links.
- **Wendungen:** Ein Schnitt ist gewendet, wenn seine Richtung von der des vorigen Schnitts abweicht. Die Engine rechnet den Plan mit senkrechten und mit waagerechten Randschnitten zuerst und nimmt den mit weniger Wendungen, dann weniger Schnitten, bei Gleichstand senkrecht zuerst.
- Jeder Schnitt trägt Nummer (ab 1), Linie auf dem Bogen über den ganzen Stapel, Maß ab Sattel, ob davor gewendet wird und ob er Abfall abtrennt (Rand oder Steg).
- Toleranz: Kanten, die höchstens 0,001 pt auseinanderliegen, gelten als gleich; Nutzen, die aneinanderstoßen, trennt ein Schnitt.

## 10. Meldungen
- Anschnitt, der an einem Nachbarn gekappt wird, meldet `W_BLEED_CLIPPED_BY_NEIGHBOR` einmal je Layout. An der Bundkante einer Signaturseite ist das so gewollt und wird nicht gemeldet, bei gefalzten Produkten an jedem Falz (7f).
- Größenabweichungen stehen in pt mit zwei Nachkommastellen; was auf null rundet, steht als `0.00`.
- `I_MIXED_PAGE_SIZES` erscheint je Layout einmal (8).
- Seitenbezogene Meldungen (`W_SCALED`, `W_PAGE_SIZE_MISMATCH`, `W_BLEED_MISSING`, `I_TRIMBOX_FALLBACK`) erscheinen je Seite einmal, auch wenn sie mehrfach steht.
- Nicht aus der Engine: Die Prüfcodes zu Quellen (`W_PDFX_NOT_LABELED`, `W_MIXED_OUTPUT_INTENTS`, `W_LOW_RES_IMAGE`, `W_RGB_CONTENT`, `W_FONT_NOT_EMBEDDED`, `W_SPOT_NAME_CONFLICT`, `W_TRANSPARENCY_FOR_PDFX1A` und die `I_SOURCE_*`) kommen aus der Analyse (M3), `E_SOURCE_ENCRYPTED` vom Aufrufer der Analyse, wenn sie eine Quelle ohne passendes Passwort nicht öffnen kann (Fehler `Password`); die Engine sieht nur analysierte Quellen. `W_NOT_GUILLOTINE_CUTTABLE` steht in 9a, `W_SPINE_WIDTH_CHANGED` und `W_SPINE_WIDTH_MISMATCH` stehen in 7g.
