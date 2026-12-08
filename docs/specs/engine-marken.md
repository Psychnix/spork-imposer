# Engine: Markenauflösung

> Verbindliche Festlegungen der Engine (M4) zur Markenauflösung. Ergänzt `docs/plan/05-engine.md` (5.13) und `docs/specs/engine-geometrie.md`. Code: `crates/spork-engine/src/marks/`.

## 1. Herkunft und Reihenfolge
- Je Bogenseite entstehen zuerst die Marken der Markensätze des Auftrags (`job.mark_sets`, Satz für Satz, Marke für Marke), danach die Marken des Layouts (`layout.marks`). Die Ausgabe `Surface.marks` hat diese Reihenfolge. Die Komposition zeichnet zuerst die Marken unter dem Inhalt (`stacking: below`) und danach die darüber, jeweils in dieser Reihenfolge.
- Bibliotheksmarken und Markensätze kommen aus den Bibliotheksdaten der Eingabe (Kopien im Auftrag zuerst). Fehlt eine, meldet die Engine `E_PRESET_MISSING` mit der Id und lässt sie weg.
- Ausgeschaltete Layoutmarken (`enabled: false`) entfallen. `overrides` ist ein JSON-Merge-Patch (RFC 7386) auf die Definition. Ergibt er keine gültige Definition, meldet die Engine `E_INVALID_VALUE` und nimmt die Definition ohne Patch.
- Herkunft: `MarkOrigin::Set { set, index }` oder `MarkOrigin::Instance { layout, id }`. Ausrichtungsmarken und Bezeichnungen der Kacheln kommen danach mit `MarkOrigin::Tiling { layout }` (Spec Geometrie 7i). Meldungen zu einer Layoutmarke tragen den Ort `Mark`, Meldungen zu einer Satzmarke den Ort `Sheet` mit dem Argument `mark` (Id der Definition).

## 2. Anker
Jede Marke zeichnet ihre Geometrie in einem eigenen Koordinatensystem (Markenraum, pt, y nach oben). Die Drehung (`rotation`, auf der Rückseite `rotation_back`, sonst `rotation`) dreht die Geometrie im Uhrzeigersinn um den Ursprung des Markenraums. Danach bringt der Anker sie auf die Bogenseite. Der Versatz `offset` und die Verschiebung `shift` (Abschnitt 5) wirken wie unten je Anker beschrieben.

### 2.1 Flächenanker (`sheet`, `plate`, `printable_area`, `layout_block`)
- Bezugsrechteck: `sheet` = Papier, `plate` = Platte (ohne Platte das Papier), `printable_area` = druckbarer Bereich, `layout_block` = umschließendes Rechteck aller sichtbaren Nutzen dieser Seite (ein frei gedrehter Nutzen mit dem umschließenden Rechteck seines gedrehten Endformats).
- Das umschließende Rechteck der gedrehten Geometrie wird **innen** an den Ankerpunkt gelegt: Ankerpunkt der Marke = Ankerpunkt des Bezugsrechtecks (z. B. `bottom_left`: linke untere Ecke auf linke untere Ecke).
- Der Versatz zeigt **nach innen**: x bei Ankern der linken Spalte nach rechts, der rechten Spalte nach links; y bei Ankern der unteren Zeile nach oben, der oberen Zeile nach unten. In der mittleren Spalte zeigt x nach rechts, in der mittleren Zeile y nach oben. Negative Werte schieben nach außen.
- Jede Bogenseite wird so betrachtet, wie sie dem Betrachter zugewandt ist; „links“ ist auf der Rückseite also die linke Kante der Rückseite.

### 2.2 Nutzen (`slot`)
- Je sichtbarem, belegtem Nutzen eine Marke. Belegt heißt: Der Nutzen zeigt eine Seite oder gehört zu einem Falzbogen (auch Vakatseiten). Leere Nutzen am Ende eines Laufs tragen keine Marken.
- `at: point`: Bezugsrechteck ist das Endformat des Nutzens in **Seitenlage** (Kopf oben). Ausrichtung und Versatz wie bei Flächenankern, danach dreht die Marke mit dem Nutzen (`turn`, dann die freie Drehung um die Mitte des Endformats). Eine Fußzeile am Nutzen steht so immer lesbar zur Seite.
- `at: corner_each`: je Ecke des Endformats eine Marke, in Bogenlage (ohne Drehung mit dem Nutzen). Das Rechteck der Marke liegt diagonal **außen** an der Ecke; der Versatz zeigt nach außen. Reihenfolge der Ecken: links unten, rechts unten, rechts oben, links oben.
  - Bei einem frei gedrehten Nutzen sind es die Ecken des gedrehten Endformats, in derselben Reihenfolge vor der Drehung gezählt. „Außen“ heißt dann: in x und y jeweils von der Mitte des Endformats weg.

### 2.3 Bundrücken (`signature_spine`)
- Je Falzbogen, dessen erste und letzte Seite auf dieser Seite nebeneinander liegen (äußerer Bogen einer Lage), eine Marke. Die Rückenlinie liegt mittig zwischen den Endformaten der ersten und letzten Seite und reicht über deren gemeinsame Länge.
- Markenraum: Ursprung am Kopfende der Rückenlinie, +y zeigt zum Kopf (aus der Linie heraus), +x nach rechts davon. Der Versatz y zählt vom Kopf **zum Fuß**, x nach rechts.

### 2.4 Falz- und Schnittlinien (`fold_line`, `cut_line`)
- Je Ende jeder Falzlinie (`Surface.fold_lines`) bzw. Schnittlinie (`Surface.cut_lines`) eine Marke.
- Markenraum: Ursprung am Linienende, +y zeigt von der Linie weg nach außen, +x nach rechts davon. Der Versatz y zählt nach außen, x nach rechts.

## 3. Wiederholung
| Anker | erlaubte Regel | Wirkung |
|---|---|---|
| Fläche | `per_sheet` | einmal je Bogen: auf der Vorderseite, wenn die Sichtbarkeit sie zulässt, sonst auf der Rückseite |
| Fläche | `per_side` | auf jeder zugelassenen Seite |
| Fläche | `along_edge { edge, spacing }` | wie `per_side`, dazu Kopien im Abstand `spacing` entlang `edge` (waagrecht für `top`/`bottom`, senkrecht für `left`/`right`), vom Ankerpunkt zur anderen Kante hin (mittige Anker: in beide Richtungen), solange die Marke im Bezugsrechteck bleibt |
| `slot` | `per_slot` | je belegtem Nutzen |
| `signature_spine` | `per_signature` | je Rücken |
| `fold_line` | `per_fold_line` | je Linienende |
| `cut_line` | `per_cut_line` | je Linienende |

Andere Kombinationen meldet die Engine mit `E_INVALID_VALUE` (Feld `repeat`) und behandelt sie wie die erlaubte Regel des Ankers (bei Flächenankern `per_side`).

## 4. Sichtbarkeit
- `sides`: Vorder-, Rückseite oder beide. Bei Umschlagen und Umstülpen gibt es nur die Vorderseite (eine Form für beide Seiten).
- `sheets`: alle, nur der erste oder nur der letzte Bogen des Teils (ohne Teil: des Layouts).
- `parts`: nur Bögen dieser Teile; leer heißt alle.
- `condition`: Ausdruck (Variablen aus Abschnitt 6); wahr nach `Value::is_truthy`. Ein Fehler beim Auswerten meldet `E_INVALID_VALUE` und blendet die Marke aus.

## 5. Verschiebung (`shift`)
- `shift.x` und `shift.y` sind Ausdrücke, die eine Länge ergeben, z. B. `3mm * (signature.index - 1)`. Sie werden je Platzierung ausgewertet und zum Versatz addiert, also in dessen Richtung.
- Ergibt ein Ausdruck keine Länge oder schlägt er fehl, meldet die Engine `E_INVALID_VALUE` und verschiebt nicht.

## 6. Variablen
In Bedingungen, Verschiebungen und Text-Templates. `index`-Variablen zählen ab 1.

| Variable | Wert |
|---|---|
| `job.name`, `job.number`, `customer` | Name, Auftragsnummer, Kunde aus `job.meta` |
| `layout.name` | Name des Layouts |
| `part.name` | Teil des Bogens; leer ohne Teil |
| `work_style` | Druckart in Schlangenschreibweise, z. B. `'work_and_turn'` |
| `sheet.index`, `sheet.count` | Bogen im Teil und Bogenzahl des Teils (ohne Teil: im Layout), über Layoutgrenzen hinweg |
| `side` | `'front'` oder `'back'` |
| `surface` | Druckform dieser Seite: `'front'`, `'back'`, oder `'both'`, wenn eine Form beide Seiten druckt (Umschlagen, Umstülpen) |
| `signature.index`, `signature.count` | Falzbogen im Teil (beim Rücken: dieser, sonst der erste auf dem Bogen) und Falzbogenzahl des Teils; 0, wenn keiner |
| `pages.first`, `pages.last` | kleinste und größte Seitenzahl auf dem Bogen (beide Seiten); leer, wenn keine |
| `slot.page`, `slot.label` | Seitenzahl und Bezeichnung (sonst Seitenzahl) des Nutzens; nur bei Nutzen-Ankern |
| `counter` | laufende Nummer des Stücks ab 1 (Abschnitt 7.8); nur bei Nutzen-Ankern |
| `data.<Feld>`, `data["Feld"]`, `record`, `record.count` | Feld und Nummer des Datensatzes des Stücks, Zahl der genutzten Datensätze (Spec VDP 5); nur bei Nutzen-Ankern in VDP-Layouts |
| `file.name` | Dateiname der Quelle des Nutzens; bei anderen Ankern die Dateinamen dieser Seite in Reihenfolge, mit „, “ verbunden |
| `date`, `time` | Zeitpunkt aus dem Render-Kontext (`now` plus Zeitzone): `date` als Datum (Format mit `{date:%d.%m.%Y}`), `time` als `HH:MM` |
| `user` | Benutzer aus dem Render-Kontext |
| `press.name`, `paper.name`, `paper.weight` | Druckmaschine, Papier und Grammatur des Layouts (Papier des Layouts, sonst des Teils); leer bzw. 0, wenn keine |
| `colors` | Farbigkeit des Teils als `4/4`; leer ohne Angabe |
| `tile.label`, `tile.row`, `tile.col`, `tile.index`, `tile.count` | Bezeichnung der Kachel (`B3`), Zeile und Spalte ab 1, Stelle in der Reihenfolge ab 1 und Kachelzahl des Posters (Spec Geometrie 7i); ohne Kachel leer bzw. 0 |

Eine unbekannte Variable ist ein Fehler (`E_INVALID_VALUE`); die Marke entfällt. Texte in der Sprache des Benutzers entstehen im Template, z. B. `{if side == 'front'}Vorderseite{else}Rückseite{end}`.

## 7. Markenarten
Linienstärken ohne eigenes Feld: 0,25 pt. Farbe aus `color`; `per_separation` ist nur bei Farbkontrollstreifen erlaubt (sonst `E_INVALID_VALUE`, Registerfarbe).

1. **Schnittmarken** (`crop`, nur Nutzen-Anker): je Ecke des Endformats zwei Striche auf den Kantenlinien nach außen, von `offset` bis `offset + length` ab der Ecke; der Ankerversatz schiebt nach außen. `at: point` mit einem Eckanker zeichnet nur diese Ecke (Seitenlage), andere Anker sind ungültig. Bei einem frei gedrehten Nutzen entstehen die Striche am ungedrehten Endformat und drehen dann mit dem Nutzen; sie liegen also auf den gedrehten Kantenlinien.
2. **Beschnittmarken** (`bleed`): wie Schnittmarken, an den Ecken des wirksamen Anschnitts (Clip des Nutzens, ohne Seite das Endformat).
3. **Falzmarken** (`fold`, Anker `fold_line` oder `cut_line`): je Linienende ein Strich von 0 bis `length` im Markenraum (2.4), gestrichelt mit `dash` (Strich und Lücke gleich lang).
4. **Unterdrückung** (Schnitt-, Beschnitt- und Falzmarken): Von jedem Strich entfällt, was in oder auf dem Rand des Inhalts eines anderen belegten Nutzens liegt (Clip, ohne Seite das Endformat; bei einem frei gedrehten Nutzen das umschließende Rechteck des gedrehten Inhalts). Ein Reststück kürzer als `length / 2` entfällt ganz. Gleiche und überlappende Striche auf einer Linie werden zusammengefasst. Alle Striche einer Marke und Seite bilden **eine** platzierte Marke.
5. **Flattermarken** (`collating`, Anker `signature_spine`): gefülltes Rechteck `w` quer zum Rücken und `h` entlang, mittig auf der Rückenlinie, Oberkante `p` unter dem Kopf mit `p = ((signature.index − 1) · step) mod (L − h)` (L = Rückenlänge; bei `L ≤ h` ist `p = 0`). Ein Text (`text`) steht in Inter, Größe 0,8·`w`, entlang des Rückens zum Fuß lesend, 1 mm unter dem Rechteck.
6. **Passkreuze** (`registration`), Mitte im Ursprung, Kantenlänge `size`: `cross_circle` Kreuz über `size` und Kreis mit Durchmesser 0,6·`size`; `cross` nur das Kreuz; `circle` Kreise mit 0,6 und 0,3·`size`; `star` 36 Sektoren im Kreis mit Durchmesser `size`, jeder zweite gefüllt.
7. **Mittenmarke** (`center_mark`): Strich der Länge `size`, 0,5 pt, quer zur Kante des Ankers: bei `left` und `right` waagrecht, bei allen anderen Ankern senkrecht. **Seitenmarke** (`side_lay`): gefülltes Rechteck `size` senkrecht zur seitlichen Kante des Ankers (rechte Spalte rechts, sonst links) und `size / 5` entlang. **Greifermarke** (`gripper`): gefülltes Dreieck, Basis `size` entlang der Kante (obere Zeile oben, sonst unten), Höhe `size / 2`, Spitze zur Kante.
8. **Nummerierung** (`numbering`): Text `prefix` + Nummer + `suffix`, Nummer = `start + step · (counter − 1)`, mit `digits` Stellen mit Nullen aufgefüllt (Minuszeichen davor). Hinter `end` (in Zählrichtung) entfällt die Marke. `counter` zählt die belegten Nutzen eines Layouts in Bogen- und Nutzenreihenfolge der Vorderseite; Schneiden & Stapeln zählt in Stapelreihenfolge (Position im Lauf), fortlaufendes N-up in seiner Nutzenreihenfolge (Position in der Folge); ein Rückseitennutzen trägt die Nummer des Nutzens, dessen Rückseite er ist. Trägt ein Nutzen mehrere Stücke (`items_per_slot`), zählt `counter` je Stück; die Markeninstanz wählt ihr Stück mit `piece` (Spec VDP 4).
9. **Text** (`text`): Template auswerten, Zeilen an Zeilenumbrüchen. Zeilenabstand 1,2·Größe. Ohne Rahmen ist das Rechteck so breit wie die längste Zeile und reicht von der Unterlänge der letzten bis zur Oberlänge der ersten Zeile. Mit Rahmen (`frame`) ist es der Rahmen; der Text beginnt oben, `wrap` bricht an Leerzeichen um (ein zu langes Wort steht allein), `fit: shrink` verkleinert in Schritten von 5 % (höchstens bis 1 pt), bis Breite und Höhe passen. `align` richtet jede Zeile im Rechteck aus.
10. **Formen** (`shape`): `line` von (0, 0) nach `to`; `rect` und `ellipse` im Rechteck (0, 0)–`size`; `strip` über die volle Länge der Kante `edge` des Bezugsrechtecks (nur Flächen- und Nutzenanker), `thickness` nach innen, Versatz nach innen. Kontur mit `stroke`, Füllung mit `fill`; ohne beides entfällt die Marke.
11. **Barcodes** (`barcode`): `data` ist ein Template wie bei Text (Abschnitt 6). Die Engine kodiert mit libzint; `other` nennt die libzint-Nummer. Lassen sich die Daten nicht kodieren (leer, unzulässige Zeichen, zu lang), meldet sie `E_INVALID_VALUE` (Feld `data`, mit dem Grund von libzint), und die Marke entfällt.
    - Markenrechteck (0, 0)–`size`; an allen vier Seiten liegt die Ruhezone `quiet_zone`, innen bleibt die Codefläche. Ist sie leer (Ruhezone ≥ halbe Breite oder Höhe), meldet die Engine `E_INVALID_VALUE` (Feld `quiet_zone`).
    - Lineare Codes (Code 128, EAN-13, EAN-8, UPC-A, Code 39, ITF-14) füllen die Codefläche: Die Modulbreite ist Flächenbreite ÷ Symbolbreite, die Balken sind so hoch wie die Fläche.
    - Alle anderen (QR, Data Matrix, Aztec, PDF417, `other`) werden gleichmäßig skaliert, bis sie in die Codefläche passen, und stehen darin mittig.
    - Die Module sind gefüllte Rechtecke, Punkte und Sechsecke in der Farbe der Marke. Klarschrift gibt es in diesem Schritt nicht.
12. **Farbkontrollstreifen** (`color_bar`): eine Reihe von Feldern der Größe `patch_size`, von links nach rechts ohne Abstand; das Markenrechteck umfasst alle Felder.
    - Farben bei `list`: die angegebenen in ihrer Reihenfolge (`per_separation` darin ist `E_INVALID_VALUE`, Feld `patches`). Bei `from_analysis`: Cyan, Magenta, Gelb, Schwarz, danach die Sonderfarben der Seiten auf dieser Bogenseite (Seitenanalyse), nach Namen sortiert. Die CMYK-Alternative einer Sonderfarbe kommt aus der Analyse ihrer Quelle (Vollton der Tint-Transformation in CMYK); ohne sie 0/0/0/100 %.
    - Je Farbe ein Vollton-Feld, danach je Stufe aus `tint_steps` (Prozent, in ihrer Reihenfolge) ein Feld mit diesem Tonwert.
    - Mit `gray_balance` folgen nach den Feldern von Schwarz Graubalance-Felder aus Cyan, Magenta und Gelb: je Stufe t eines mit C = t, M = Y = 0,8 · t (Verhältnis 50/40/40), ohne Stufen eines mit 50/40/40 %.
    - Jedes Feld wird eine eigene platzierte Marke in seiner Farbe (Prozessfarbe als CMYK, Sonderfarbe als Separation); `color` der Marke gilt nicht. Prüfungen (Abschnitt 8) gelten für den ganzen Streifen.
13. **Bild- und PDF-Marken** (`image`, `pdf_mark`): Die Datei steht als Form auf dem Bogen, in natürlicher Größe und unverändert. Markenrechteck ist die CropBox der Seite (`pdf_mark`: Seite `page`, ab 1; `image`: das Bild als einseitiges PDF eingepackt, Auflösung aus der Datei, sonst 300 dpi), so wie ein Betrachter die Seite zeigt: mit ihrer Drehung (`/Rotate`) und ihrer Einheit (`/UserUnit`). Eine Seite mit 90° Drehung steht also hochkant, wenn ihre MediaBox quer ist.
    - Die Seitenrahmen kennt die Engine aus der Analyse der Datei, die der Aufrufer mitgibt (`Input.mark_files`, Schlüssel ist der Pfad wie in der Marke). Fehlt sie, meldet die Engine `E_SOURCE_MISSING` (Argument `path`); fehlt die Seite, `E_PAGE_INDEX_OUT_OF_RANGE`. Die Marke entfällt in beiden Fällen.
    - `back: mirrored` spiegelt die Marke auf der Rückseite waagrecht in ihrem Rechteck. Bei Umschlagen und Umstülpen gibt es keine Rückseite (4), die Marke bleibt ungespiegelt.
    - `color` gilt nicht.
14. **Passermarken für Schneidesysteme** (`cutter_registration`): `profile` nennt einen Markensatz der Bibliothek. Die Engine setzt dessen Marken an die Stelle der Passermarke, jede mit eigenem Anker, eigener Wiederholung, Geometrie und Farbe.
    - Sichtbarkeit (Abschnitt 4) und Verschiebung (Abschnitt 5) der Passermarke gelten zusätzlich: Eine Profilmarke erscheint nur, wo beide sichtbar sind, und ihre Verschiebung ist die Summe beider. Anker, Wiederholung, Drehung und Farbe der Passermarke wirken nicht.
    - Die platzierten Marken tragen die Herkunft der Passermarke (Abschnitt 1).
    - Fehlt der Markensatz, meldet die Engine `E_PRESET_MISSING` (Argument `id`). Enthält er selbst eine Passermarke für Schneidesysteme, meldet sie `E_INVALID_VALUE` (Feld `profile`) und lässt diese weg; die übrigen Marken bleiben.
    - Mitgelieferte Profile (Startwerte, vor Version 1.0 an den Herstellerunterlagen zu prüfen; Farbe 100 % Schwarz, Abstände außerhalb des Layoutblocks gemessen):

      | Profil | ID | Marken | Lage |
      |---|---|---|---|
      | generisch | `markset.cutter.generic` | 4 gefüllte Kreise, Ø 5 mm | an den Ecken des Layoutblocks, 5 mm Abstand |
      | Duplo | `markset.cutter.duplo` | 1 gefüllter Balken 10 × 1 mm | Bogen rechts unten (Einzugskante unten), 5 mm von Einzugs- und rechter Kante |
      | Kongsberg | `markset.cutter.kongsberg` | 4 gefüllte Kreise, Ø 6 mm | Ecken des Layoutblocks, 5 mm Abstand |
      | Mimaki | `markset.cutter.mimaki` | 4 Winkel aus je zwei Balken 10 × 1 mm | Außenecke 5 mm diagonal vor jeder Ecke des Layoutblocks, Schenkel zum Block hin |
      | Summa OPOS | `markset.cutter.summa-opos` | 4 gefüllte Quadrate 5 × 5 mm | Ecken des Layoutblocks, 5 mm Abstand |
      | Zünd | `markset.cutter.zuend` | 4 gefüllte Kreise, Ø 5 mm | Ecken des Layoutblocks, 5 mm Abstand |

      Die Schnittkontur und den Auftrags-Barcode einer Schneidemaschine erzeugen die Profile nicht; ein Barcode ist eine eigene Marke (7.11).

## 8. Prüfungen
- **Druckbarer Bereich:** Liegt eine Marke nicht ganz im druckbaren Bereich, wird sie dort gekappt und `W_MARK_CLIPPED` gemeldet: Striche (Schnitt, Beschnitt, Falz) schneidet die Engine selbst ab, andere Marken erhalten `PlacedMark.clip` = druckbarer Bereich. Liegt sie ganz außerhalb, entfällt sie (ebenfalls `W_MARK_CLIPPED`).
- **Kollision:** Überlappt das Rechteck einer Marke (mit halber Linienstärke) den Inhalt eines Nutzens (frei gedreht: das umschließende Rechteck des gedrehten Inhalts) mit positiver Fläche, meldet die Engine `W_MARK_OVERLAPS_CONTENT`. Ausgenommen sind die unterdrückten Striche (7.4) und bei Nutzen-Ankern der Inhalt des eigenen Nutzens (eine Nummer auf dem Ticket ist gewollt).
- Jede Meldung einmal je Marke und Bogenseite.

## 9. Textvermessung
- Die Engine vermisst Text über die Schnittstelle `spork_engine::TextMeasure` (Breite, Ober- und Unterlänge einer Zeile in Schrift und Größe). Die Eingabe der Engine bringt sie mit; CLI, Dienst und App setzen dieselbe Schriftverwaltung ein wie die Komposition, damit Ausrichtung und Umbruch zur Ausgabe passen.
- `MarkGeom::Text` enthält fertig gesetzte Zeilen (`TextRun.origin` = Grundlinienanfang im Textraum) und die wirksame Schriftgröße; Renderer setzen nur noch.
