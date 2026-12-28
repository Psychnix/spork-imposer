# Engine-Backlog

> Angelegt in M6b von Opus. Hier stehen Anforderungen an `spork-engine`, `spork-pdf`, `spork-model` und `spork-exports`, die Block B (M7–M13, Sonnet) braucht, aber nicht selbst umsetzen darf (CLAUDE.md, Plan 10 Block B). Abgearbeitet wird der Backlog in M14 (Opus) oder früher über eine Opus-Eskalation, wenn ein Eintrag die Arbeit blockiert.

## Regeln
- Jeder Eintrag ist eine Anforderung: Arbeitsschritt, Eingabe, erwartetes Ergebnis, Abnahmetest. Dazu der Meilenstein, der den Eintrag braucht, und die Übergangslösung bis dahin.
- Sonnet trägt neue Einträge mit der nächsten freien Nummer ein und ändert bestehende nicht. Opus setzt den Status und verweist auf den Commit.
- Reine DTO-Ergänzungen mit Tests (neue Felder in Ausschnitten oder Einstellungen, ohne neue Berechnung) brauchen keinen Eintrag.
- Status: `offen`, `in Arbeit`, `erledigt (<commit>)`, `abgelehnt (<Grund>)`.

## Einträge

### E1 – Anlage- und Greiferkante je Bogenseite
- **Status:** offen
- **Braucht:** M8 (Canvas, Einblendung `gripper`, `ui/canvas.md` 4).
- **Arbeitsschritt:** Der Benutzer blendet im Bogenmodus den Greiferrand ein und schaltet zwischen Vorder- und Rückseite um.
- **Eingabe:** Ein Layout mit `sheet.side_lay` und `sheet.gripper` und jeder Druckart aus `WorkStyle`.
- **Erwartetes Ergebnis:** Jede `Surface` des `ImposedSheet` nennt die Kante des Greiferrands und die Seite der Anlage, wie sie auf dieser Bogenseite im Bogenkoordinatensystem liegen (neue Felder, z. B. `gripper_edge` und `side_lay_edge` vom Typ `spork_geom::Edge`). Die Werte folgen aus `sheet.side_lay` und der Druckart (`WorkStyle::back_transform`): wird der Bogen über die senkrechte Achse gewendet, wechselt die Anlage die Seite; über die waagerechte Achse (Umstülpen, Schön- und Widerdruckmaschine) wechselt die Greiferkante. Das Canvas zeichnet beides nur aus diesen Feldern; die App rechnet keine Druckart nach.
- **Abnahmetest:** Je Druckart ein Engine-Test mit linker und rechter Anlage, der beide Kanten für Vorder- und Rückseite prüft; dazu ein Golden-Test, dessen JSON die neuen Felder enthält. Die Schema-Datei (`cargo xtask gen-schema`) ist aktualisiert.
- **Übergang bis dahin:** Das Canvas zeigt die Anlage nur auf der Vorderseite aus `layout.sheet.side_lay` und den Greiferrand unten.

### E2 – Falzschritte einzeln simulieren (`panels-domain.md` PD2)
- **Status:** offen
- **Braucht:** M10 (Falzschema-Editor, 3D-Falzvorschau, `panels-domain.md` 4 und 5).
- **Arbeitsschritt:** Der Benutzer sieht im Falzschema-Editor den Planobogen und spielt die Falzfolge Schritt für Schritt ab.
- **Eingabe:** ein `FoldScheme` und die Lage des Rückens.
- **Erwartetes Ergebnis:** `Vec<FoldStep>` mit je Schritt der Falzlinie im Paket vor dem Schritt, den bewegten Zellen und der Richtung (Tal oder Berg); je Zelle nach dem Schritt ihre 2D-Lage, die oben liegende Seite und die Lagennummer. Ungültige Schemata geben denselben `FoldError` wie `simulate`.
- **Abnahmetest:** Für jedes eingebaute Schema stimmt nach dem letzten Schritt die Lagennummer jeder Zelle mit `FoldCell.leaf` überein, Kopf und Bund mit `simulate`; bei `fold.cross-16` bewegt Schritt 1 genau die Hälfte der Zellen.
- **Übergang bis dahin:** Der Editor zeigt nur den Endzustand aus `simulate`; die Animation ist ausgegraut (`ui-not-available`).

### E3 – Datensätze vorab prüfen (PD4)
- **Status:** offen
- **Braucht:** M10 (Variable Daten, Datensatzprüfung, `panels-domain.md` 3.4).
- **Arbeitsschritt:** Der Benutzer prüft vor dem Export, ob alle Datensätze in Felder und Barcodes passen.
- **Eingabe:** ein Auftrag mit geöffneter Datenquelle und variablen Marken.
- **Erwartetes Ergebnis:** je Feld die kürzeste und längste Länge sowie die Zahl leerer und ungültiger Werte; je variabler Barcode-Marke die Nummern der Datensätze, deren Inhalt die Symbologie nicht kodieren kann. Die Vorlagen werden dafür je Datensatz so ausgewertet wie bei der Komposition.
- **Abnahmetest:** `fixtures/mock-session/data/tickets.csv` mit einer EAN-13-Marke und einem zusätzlichen Datensatz aus Buchstaben: genau dieser Datensatz wird gelistet; die Zahl leerer Werte stimmt.
- **Übergang bis dahin:** Die Prüfung ist ausgegraut; Fehler zeigt erst der Export.

### E4 – Datensatz zum Nutzen finden (PD5)
- **Status:** offen
- **Braucht:** M10 (Datensatz-Navigator, `panels-domain.md` 3.4).
- **Arbeitsschritt:** Der Benutzer wählt einen Datensatz und springt zu dem Nutzen, auf dem er gedruckt wird.
- **Eingabe:** Layout mit variablen Daten, Datensatznummer.
- **Erwartetes Ergebnis:** `{ sheet, side, slot, piece }` oder `none`; `first` und `count` der Datenbindung werden beachtet.
- **Abnahmetest:** In `vdp-tickets` liegt Datensatz 7 an der von Hand gerechneten Stelle; eine Nummer größer als `count` ergibt `none`.
- **Übergang bis dahin:** Der Navigator zeigt den Datensatz, springt aber nicht.

### E5 – Kennzahlen eines vorhandenen Layouts (PD8)
- **Status:** offen
- **Braucht:** M10 (Statistik und Kosten, `panels-domain.md` 12).
- **Arbeitsschritt:** Der Benutzer vergleicht die Kosten des eigenen Layouts mit den Vorschlägen der Auto-Planung.
- **Eingabe:** Auftrag, Layout, Kostenmodell.
- **Erwartetes Ergebnis:** `SuggestFigures` und die Kostenaufschlüsselung, berechnet wie bei `suggest()` für denselben Kandidaten, mit Kostengrundlage.
- **Abnahmetest:** Für `booklet-saddle-16` gleichen die Werte denen des passenden `suggest`-Kandidaten.
- **Übergang bis dahin:** Das Panel zeigt die Statistik ohne Kosten.

### E6 – Bundzuwachs je Tiefe ausgeben (PD9)
- **Status:** offen
- **Braucht:** M10 (Bundzuwachs-Tabelle, `panels-domain.md` 7).
- **Arbeitsschritt:** Der Benutzer sieht je Sammeleinheit, um wie viel jedes Blatt verschoben wird.
- **Eingabe:** ein Layout mit Falzbogen und Bundzuwachs.
- **Erwartetes Ergebnis:** je Sammeleinheit Tiefe, Blatt, Blattdicke, Betrag je Tiefe und Verschiebung je Blatt.
- **Abnahmetest:** In `sig-creep` gleichen die Beträge `creep::amount`; die Verschiebung am Nullpunkt-Blatt ist 0.
- **Übergang bis dahin:** Die Tabelle zeigt nur die Einstellungen des Layouts.

### E7 – Alle Dateiarten aus einem Auftragsstand (PD12)
- **Status:** offen
- **Braucht:** M10 (Ausgabe, U9, `panels-domain.md` 11).
- **Arbeitsschritt:** Der Benutzer exportiert Druck-PDF, Schnittdaten und Auftragsdaten in einem Lauf.
- **Eingabe:** ein Auftrag, dessen `ExportSettings` CIP3 PPF, Schnittdaten CSV, Schnittplan-PDF und XJDF-Paket einschalten.
- **Erwartetes Ergebnis:** `ExportSettings` hat Felder für diese Arten (Schema mit Migration); `spork impose` schreibt sie aus demselben Auftragsstand wie das Druck-PDF.
- **Abnahmetest:** Golden-Test: die Dateien gleichen denen von `spork export-data` für denselben Auftrag.
- **Übergang bis dahin:** Diese Arten gibt es nur über „Daten exportieren“.

### E8 – Ausgabelage mit freiem Winkel (PD13)
- **Status:** offen
- **Braucht:** M10 (Ausgabe, `panels-domain.md` 11.3).
- **Arbeitsschritt:** Der Benutzer dreht die Ausgabeseite um einen beliebigen Winkel.
- **Eingabe:** `orientation` mit einer Gradzahl.
- **Erwartetes Ergebnis:** Die Ausgabeseite ist um den Winkel gedreht; ihre Boxen umschließen den gedrehten Bogen.
- **Abnahmetest:** ein 30°-Fall mit dem QR-Orakel.
- **Übergang bis dahin:** Das Feld bietet nur 0°, 90°, 180° und 270°.

### E9 – Wirksame Werte je Layout (`panels-core.md` PC5)
- **Status:** offen
- **Braucht:** M9 (Inspector `ƒ`, Layout-Liste, `panels-core.md` 5.2.2 und 5.4).
- **Arbeitsschritt:** Der Benutzer sieht im Inspector neben einem Feld mit `"auto"` (Zeilen, Spalten, Bögen je Sammeleinheit) oder der Drehung `auto_best` den Wert, den die Engine gewählt hat, und in der Layout-Liste die Seitenzahl jedes Layouts.
- **Eingabe:** Ein Auftrag mit je einem Layout jeder Generatorart, deren Zahlen auf `"auto"` und deren Drehung auf `auto_best` stehen.
- **Erwartetes Ergebnis:** `ImposedJob.layouts: Vec<ImposedLayoutInfo>` in Layout-Reihenfolge mit `layout`, `rows`, `cols`, `sheets_per_section`, `rotations` (je Nutzenzeile oder Nutzen, wie der Generator sie wählt) und `pages` (Zahl der logischen Seiten, die das Layout platziert). Felder, die eine Generatorart nicht kennt, sind `None`. Die Session gibt den Eintrag als Ausschnitt `layout_info { id }` weiter; das ist eine DTO-Ergänzung in Block B.
- **Abnahmetest:** Je Generatorart ein Engine-Test: Trägt man die gemeldeten Werte fest ins Layout ein, entstehen dieselben Bögen mit denselben Platzierungen. Dazu ein Golden-Test mit den neuen Feldern; das Schema ist neu erzeugt.
- **Übergang bis dahin:** Das Feld zeigt „automatisch“ mit `ƒ`, die Layout-Liste „–“ bei den Seiten.

### E10 – Herkunft aus Vorlage (`panels-core.md` PC6)
- **Status:** offen
- **Braucht:** M9 (Inspector `⬡`, `panels-core.md` 5.2.3; Vorlage anwenden, L2).
- **Arbeitsschritt:** Der Benutzer sieht im Inspector, welche Werte aus der Vorlage stammen, mit der der Auftrag angelegt wurde, und kann ein geändertes Feld auf den Wert der Vorlage zurücksetzen.
- **Eingabe:** Ein Auftrag aus `new_from_template` oder `instantiate_template` mit Parametern; danach einzelne geänderte Felder.
- **Erwartetes Ergebnis:** `JobMeta.template: Option<TemplateOrigin { id, bindings }>`, gesetzt von `spork_library::instantiate` (`bindings` = die Parameterwerte, mit denen die Vorlage ausgewertet wurde). Neues Feld mit Standard `None`; Dateien ohne das Feld laden unverändert, das Schema ist neu erzeugt. Die Session wertet die Vorlage mit denselben `bindings` erneut aus (L2) und vergleicht Feld für Feld; gleiche Werte tragen `⬡`.
- **Abnahmetest:** `instantiate` mit Parametern setzt `template` mit genau diesen Werten; Speichern und Laden erhalten es; eine erneute Auswertung mit `bindings` ergibt denselben Auftrag (ohne neue IDs, `SeededIdGen`).
- **Übergang bis dahin:** Kein Feld trägt „aus Vorlage“; der Inspector zeigt nur `ƒ`, `⬡` aus Preset und `↳`.

### E11 – Schlagwörter in Assets (`panels-core.md` PC7)
- **Status:** offen
- **Braucht:** M9 (Bibliothek, `panels-core.md` 7).
- **Arbeitsschritt:** Der Benutzer vergibt einem Asset Schlagwörter und filtert die Bibliothek danach.
- **Eingabe:** Ein Asset jeder Art mit den Schlagwörtern „Hausformat“ und „Kunde A“.
- **Erwartetes Ergebnis:** Jedes Asset hat `tags: Vec<String>` (Standard leer, beim Speichern sortiert und ohne Doppelte). Asset-Dateien ohne das Feld laden unverändert; das Schema ist neu erzeugt. Die Bibliotheksdaten v1 bleiben gültig. Der Filter `tag` in `list_assets` ist danach Session-Arbeit in Block B.
- **Abnahmetest:** Speichern und Laden je Asset-Art erhalten die Schlagwörter in fester Reihenfolge; eine alte Asset-Datei ohne `tags` lädt mit leerer Liste; `cargo xtask gen-schema --check` ist grün.
- **Übergang bis dahin:** Die Bibliothek filtert nur über den Suchtext (Name und ID).

### E12 – Ebenen des erzeugten Anschnitts aus der Engine
- **Status:** offen
- **Braucht:** M8 (Canvas, `ui/canvas.md` 3.5); spätestens bei der nächsten Änderung der Anschnitt-Regeln in `spork-pdf`.
- **Arbeitsschritt:** Der Benutzer sieht im Bogenmodus die Seite mit ihrem erzeugten Anschnitt (Spiegeln, Strecken), so wie die Ausgabe sie zeichnet.
- **Eingabe:** Eine Platzierung mit `generated_bleed` in den Modi Spiegeln und Strecken, auch mit `frame` bei freiem Winkel.
- **Erwartetes Ergebnis:** `BleedGen` nennt die Ebenen, aus denen die Ausgabe die Seite zeichnet: je Ebene das Rechteck im Rahmen und die Abbildung der Quellseite auf den Bogen (neues Feld mit Standard leer, z. B. `layers: Vec<BleedLayer { area: Rect, map: Transform }>`). `spork-pdf` (`draw_placement`) und das Canvas lesen dieselben Werte; eine Stelle kennt `STRETCH_STRIP` und die Spiegelung.
- **Abnahmetest:** Je Modus und mit `frame` ein Engine-Test, dessen Ebenen genau die Streifen und Abbildungen ergeben, die `draw_placement` bisher selbst bildet; ein Golden-Test mit den neuen Feldern; `cargo xtask gen-schema --check` ist grün.
- **Übergang bis dahin:** Das Canvas bildet die Ebenen in `app/src/canvas/bleed.rs` nach den Regeln von `draw_placement` nach; die Tests dort prüfen, was die Abbildungen bedeuten (Spiegelung an der Kante, Strecken des äußeren Millimeters, Lage im Rahmen).

### E13 – Meldungen mit Ort auf der Rückseite jedes Bogens (`panels-core.md` 13.2)
- **Status:** offen
- **Braucht:** M9f (Prüfungen, Aufnahme `issues`, `panels-core.md` 8 und 13.2); die Bogenleiste (M9c) zeigt die Meldung dann ohne Änderung.
- **Arbeitsschritt:** Der Benutzer sieht in der Bogenleiste und im Panel Prüfungen eine Warnung auf der Rückseite von Bogen 3 und springt dorthin.
- **Eingabe:** Ein Auftrag mit mehreren Bögen, dessen Seite in einem Nutzen auf der Rückseite eines späteren Bogens eine Meldung auslöst (zum Beispiel ein Seitenformat, das nicht in den Nutzen passt).
- **Erwartetes Ergebnis:** `Finding.location` nennt für Meldungen, die an einer Platzierung hängen, den Bogen und die Seite (`sheet`, `side`, `slot`), auf der die Platzierung liegt, nicht nur den ersten Bogen eines Formenblocks.
- **Abnahmetest:** Ein Engine-Test mit einem Auftrag über mindestens vier Bögen, dessen Meldung auf der Rückseite von Bogen 3 liegt: `location` nennt Bogen 3, Rückseite und den Nutzen; ein Golden-Test mit den Feldern; das Schema ist neu erzeugt.
- **Übergang bis dahin:** Die Engine ortet Meldungen einer Form am ersten Bogen der Form. Die Aufnahme `issues` (seit M9f1) hat deshalb ein Buch mit Signaturen zu 16, 16 und 8 Seiten, dessen dritter Bogen eine eigene Form beginnt; ein Nutzen der Rückseite liegt im Greiferrand. So steht die Warnung auf der Rückseite von Bogen 3 (und auf Bogen 1). Die Bogenleiste zeigt Meldungen auf den Bögen, die der Ausschnitt `issues` ortet (`large-500-sheets`: Bögen 3, 217 und 497).

### E14 – Geschlossenes Format eines Falzprodukts aus der Engine (`panels-core.md` 5.3.2)
- **Status:** offen
- **Braucht:** M9d (Inspector, Endformat „Fest“ eines Falzprodukts); spätestens bei der nächsten Änderung von `closed_size` in `spork-engine`.
- **Arbeitsschritt:** Der Benutzer schaltet das Endformat eines Falzprodukts, dessen Seiten der offene Bogen sind, von „Aus den Seiten“ auf „Fest“ und behält die Größe, die der Auftrag vorher hatte.
- **Eingabe:** Ein Falzprodukt mit dem Schema „Wickelfalz“ (drei Felder, das innere kürzer) und einer Seite in der Größe des offenen Bogens.
- **Erwartetes Ergebnis:** Die Engine stellt die Regel, nach der sie das geschlossene Format aus der Größe der offenen Seite bildet (`closed_size`, `crates/spork-engine/src/folded.rs`), als öffentliche Funktion bereit; App und Engine rufen dieselbe Funktion auf.
- **Abnahmetest:** Ein Engine-Test mit gleichen, mit festen und mit kürzeren Feldern prüft die Breite eines Feldes und die Höhe einer Reihe; der Test der App `the_fixed_size_of_a_folded_product_is_the_closed_size` bleibt grün, ohne dass die App die Regel selbst enthält.
- **Übergang bis dahin:** Die App bildet die Regel in `app/src/panels/inspector/finished.rs` nach (`closed_size`); die Tests dort prüfen gleiche Felder, feste und kürzere Felder.

### E15 – Vorschläge für Falzprodukte aus Einzelpaneelen (`panels-core.md` 11.4)
- **Status:** offen
- **Braucht:** M9 (Schnellstart, Karte „Falzflyer“); spätestens bei der nächsten Änderung von `suggest.rs` für Falzprodukte.
- **Arbeitsschritt:** Der Benutzer legt eine PDF mit 4, 6 oder 8 Einzelseiten ab, wählt „Falzflyer“ und bekommt im dritten Schritt Vorschläge für den Bogen.
- **Eingabe:** Ein Falzprodukt mit dem Schema des Produkts und Einzelpaneelen als Seiten (Teil der Art `Flat`).
- **Erwartetes Ergebnis:** Die Planung schlägt für ein Falzprodukt, dessen Seiten Einzelpaneele sind, Signatur-Layouts mit dem Falzschema des Produkts und `block_content: repeat` vor (nicht nur Nutzenraster aus Montageseiten); Kosten und Kennzahlen kommen wie bei den anderen Vorschlägen aus der Planung.
- **Abnahmetest:** Ein Engine-Test mit sechs Einzelpaneelen im Schema `fold.zigzag-6`: Jeder Vorschlag ist ein Signatur-Layout mit diesem Schema und `Repeat`, setzt alle sechs Seiten und meldet keine Seitengrößen-Warnung; ein Test mit zwei Montageseiten behält die Nutzenraster.
- **Übergang bis dahin:** Der Schnellstart legt für die Karte „Falzflyer“ im dritten Schritt selbst ein Signatur-Layout an (`defaults::layout` nimmt bei einem Falzprodukt dessen Falzschema und wiederholt den offenen Flyer); es gibt keine Vorschläge für diese Karte.

### E16 – Kreuzfalz mit frei wählbarer Seitenzahl (Wunsch des Projektinhabers, 2026-12-21)
- **Status:** offen
- **Braucht:** M10e (Falzbogenplan) oder ein eigener Engine-Teil danach; die Bibliothek hat heute nur `fold.cross-8`, `fold.cross-16` und `fold.cross-32` (`resources/library/folds/`).
- **Arbeitsschritt:** Der Benutzer wählt im Inspector unter Layout › Falzbogen den Kreuzfalz und gibt die Seitenzahl ein (8, 16, 32, 64, 128 …).
- **Eingabe:** Seitenzahl, Bogenformat, Endformat mit Anschnitt und Stegen.
- **Erwartetes Ergebnis:** Die Engine bildet das Schema (Raster und Falzfolge) aus der Seitenzahl und prüft, ob es auf den Bogen passt. Passt es nicht, gibt es eine Meldung; sonst wird ausgeschossen.
- **Abnahmetest:** Ein Kreuzfalz mit 64 Seiten auf einem Bogen, der je Seite 4 × 8 Seiten fasst, ergibt 32 Seiten je Bogenseite in der richtigen Reihenfolge (QR-Orakel); ein zu kleiner Bogen ergibt eine Meldung.
- **Übergang bis dahin:** Die drei Kreuzfalz-Schemata der Bibliothek; größere Bögen lassen sich nur mit eigenen Falzschemata oder mehreren Falzbögen füllen.

### E17 – Obergrenze für die Stellen einer Nummerierung
- **Status:** offen
- **Braucht:** eine Grenze für `digits` in `spork-model` (Schema) und der Engine (`engine-marken.md` 7.8); Block B ändert dort nichts.
- **Arbeitsschritt:** Der Benutzer gibt im Inspector unter Marke › Inhalt „Stellen" einer Nummerierung ein.
- **Eingabe:** eine große Zahl, z. B. 1 000 000 000.
- **Erwartetes Ergebnis:** Schema und Engine weisen Werte über einer festen Grenze (Vorschlag: 32) mit einer Meldung ab, statt die Nummer auf diese Breite aufzufüllen.
- **Abnahmetest:** Ein Auftrag mit `digits: 1000000000` wird beim Laden gemeldet; das Ausschießen bleibt schnell und erzeugt keine Marke dieser Breite.
- **Übergang bis dahin:** Die Vorschau im Inspector füllt höchstens auf 32 Stellen auf (M10b2); die Engine füllt weiterhin auf die eingegebene Breite auf.

### E18 – Bezeichnung und Größe jeder Kachel im Ausschnitt (PD14, `panels-domain.md` 9.3)
- **Status:** offen
- **Braucht:** die Kachel-Angaben (Zeile, Spalte, Größe), die `crates/spork-engine/src/generator/tile.rs` heute nur crate-intern führt, als Feld an `SheetSummary` oder im `sheet`-Ausschnitt; Block B ändert dort nichts.
- **Arbeitsschritt:** Der Benutzer öffnet im Arbeitsbereich Ausgabe das Panel Kacheln für ein Poster-Layout.
- **Eingabe:** ein Kachel-Layout (z. B. `tiling-poster`) mit Überlappung, Klebekante und Reihenfolge.
- **Erwartetes Ergebnis:** Die Übersicht zeigt jede Kachel an ihrer Stelle im Raster mit Bezeichnung (Zeile als Buchstabe, Spalte als Zahl: „B2“) und Größe einschließlich Überlappung; der Zellname lautet „Kachel B2, 600 × 450 mm, Klebekante rechts“.
- **Abnahmetest:** Für `tiling-poster` gleichen Bezeichnung und Größe jeder Zelle den Werten der Engine; Randkacheln mit `smaller_edges` sind kleiner; die Zahl der Zellen gleicht der Zahl der Bögen.
- **Übergang bis dahin:** Die Übersicht (M10f) nummeriert die Kacheln in Ausgabereihenfolge und zeigt einen Hinweis.

### E19 – Gleiche Bytes unabhängig von Ablageorten (Plan 8.2, `hotfolder.md` 1.2 und Test 3)
- **Status:** offen
- **Braucht:** Die Kennungen der PDF (`/ID`, `xmpMM:DocumentID`, `xmpMM:InstanceID`) leitet `spork-pdf` (`compose.rs`, `seed`) heute aus der ganzen Anfrage ab, einschließlich der Pfade von Quellen und Ausgabedateien. Gleiche Eingaben an anderen Orten ergeben daher andere Bytes. Block B ändert dort nichts.
- **Arbeitsschritt:** Derselbe Auftrag wird über den Hotfolder, über `spork impose` und über den Export der App ausgegeben.
- **Eingabe:** dieselbe Eingabe-PDF (gleiche SHA-256), dieselbe Vorlage mit denselben Parametern, dasselbe `--now`; Quellen und Ziele liegen in verschiedenen Ordnern.
- **Erwartetes Ergebnis:** Alle drei Wege schreiben bytegleiche Dateien. Die Kennungen hängen vom Inhalt der Quellen (SHA-256) und vom Dateinamen der Ausgabe ab, nicht von Ordnern.
- **Abnahmetest:** `hotfolder.md` 14 Test 3 mit Eingabe und Ausgabe des CLI-Laufs in anderen Ordnern als denen des Hotfolders; dazu ein CLI-Golden mit zwei Ausgabeordnern.
- **Übergang bis dahin:** Gleiche Bytes gelten bei gleichen Pfaden: ein Wiederanlauf schreibt bytegleich (gleicher Auftrag, gleicher Staging-Ordner). Test 3 vergleicht mit einem CLI-Lauf auf denselben Pfaden.
