# Spec: Exporte (M6a)

> Umsetzungs-Spec für Katalog I08, I09, I11, I12, I13 und Plan 8.4–8.7. Geschrieben von Opus. Begriffe nach Glossar (12.3).

## 1 Aufteilung
| Teil | Ort | Liest fremde PDFs? |
|---|---|---|
| JDF 1.7, XJDF 2.1/2.2 (+ ZIP-Paket), CIP3 PPF 3.0, Schnittdaten CSV/DXF/SVG, HTML-Bericht | `spork-exports` (reines Rust, kein qpdf, kein PDFium) | nein |
| Zeichnungen für Schnittplan-PDF, Ausschießmuster, Falzdummy, PDF-Bericht | `spork-exports` baut ein `spork_model::drawing::Drawing` | nein |
| `Drawing` → PDF-Bytes | `spork_pdf::drawing::write` (Schriften aus `spork-pdf`) | nein, läuft aber in CLI oder Worker (ADR-0014: alle PDF-Erzeugung dort) |
| Leseexemplar | `spork-exports::proof::reader_sheets` baut Bogen; die Komposition läuft wie die normale Ausgabe | ja, über die Komposition |

App und Dienst dürfen `spork-exports` linken. `spork-exports` hängt nur von `spork-model`, `spork-geom`, `spork-expr`, `spork-i18n` (Texte im Bericht) und kleinen reinen Crates ab (`crc32fast` für ZIP, `minijinja` für HTML).

## 2 Gemeinsame Regeln
- **Eingabe:** `ExportInput { job: &Job, imposed: &ImposedJob, library: &LibrarySnapshots, context: &RenderContext, producer: &str, outputs: &[OutputRef] }`. `OutputRef { url: String, sides: Vec<(SheetKey, Side)> }` beschreibt eine erzeugte PDF: Seite *i* der Datei trägt `sides[i]`. `url` steht so in der Datei, wie der Aufrufer sie vorgibt (CLI: relativ zur Exportdatei, sonst `file://`-URL).
- **Determinismus (ADR-0016):** Gleiche Eingabe gibt gleiche Bytes. Zeit nur aus `context.now` (ISO 8601 mit Versatz aus `utc_offset_minutes`). Reihenfolge: Layouts in Auftragsreihenfolge, Bogen nach `SheetKey`, Platzierungen und Schnitte in Modellreihenfolge. IDs sind Zähler in Dokumentreihenfolge (`r0001`, …). Keine `HashMap`.
- **Zahlen:** Punkte (1/72 in), Ursprung unten links, wie im Modell. Höchstens drei Nachkommastellen, Nullen am Ende weg, `-0` als `0`. DXF und CSV in Millimetern (siehe dort).
- **Namen der Teilbereiche:** `SignatureName` = `L` + Nummer des Layouts im Auftrag (ab 1), `SheetName` = `S` + `SheetKey.index + 1`, `Side` = `Front`/`Back`. `DescriptiveName` trägt die Namen aus dem Modell.
- **Text:** UTF-8 ohne BOM, Zeilenende LF (CSV: CRLF nach RFC 4180). XML mit Deklaration, zwei Leerzeichen Einzug, Attribute in fester Reihenfolge.
- **Fehler:** Exporte scheitern nicht an fehlenden Angaben. Fehlt etwas (z. B. kein Papier), entfällt das Element. Ergebnis ist `Vec<u8>` plus `Vec<Issue>` (neuer Code `W_EXPORT_INCOMPLETE` mit Argumenten `format` und `what`; Texte DE/EN).

## 3 JDF 1.7
Wurzel `JDF` mit `Type="ProcessGroup"`, `Version="1.7"`, `MaxVersion="1.7"`, `JobID` = Auftragsnummer oder -ID, `JobPartID="P0"`, `Status="Waiting"`, `ID`, `DescriptiveName` = Auftragsname. `AuditPool/Created` mit `AgentName="Spork Imposer"`, `AgentVersion`, `TimeStamp`. Alle Ressourcen liegen im `ResourcePool` der Wurzel; die Kindknoten verlinken sie.

**Kindknoten**
1. `Type="Combined" Types="Stripping Imposition"` – immer. Links: `StrippingParams` (Input, `CombinedProcessIndex="0"`, nur bei Signatur-Layouts), `Layout` (Input, Index 1), `RunList` Document (Input, `ProcessUsage="Document"`, Index 1), `RunList` Surface (Output, Index 1, nur mit `outputs`).
2. `Type="Cutting"` – wenn ein Bogen Nutzen hat. Links: `CuttingParams` (Input), `Component` Bogen (Input), `Component` Block (Output).
3. `Type="Folding"` – wenn ein Layout ein Falzschema hat. Links: `FoldingParams` (Input), `Component` (Input und Output).

**Ressourcen**
| Ressource | Teilung | Inhalt aus dem Modell |
|---|---|---|
| `RunList` Document | `Run` je Quelle | `NPage` = Seitenzahl, `LayoutElement/FileSpec/@URL` = Pfad der Quelle (relativ, wenn bekannt). Seiten der Quellen zählen fortlaufend; `ContentObject/@Ord` zählt in dieser Folge ab 0. |
| `RunList` Surface | `SignatureName SheetName Side` | je Bogenseite `Pages` = Seitenindex in ihrer Datei, `LayoutElement/FileSpec/@URL` = `OutputRef.url`. |
| `Layout` | `SignatureName SheetName Side` | Bogen-Ebene: `SurfaceContentsBox` = Papier; `MediaRef` auf das Papier des Layouts. Seiten-Ebene: je Platzierung mit Quelle ein `ContentObject`: `Ord`, `CTM` = `Placement.ctm` (bildet das Seiten-Koordinatensystem der Quelle auf den Bogen ab), `TrimCTM` = Abbildung der unteren linken Ecke des Endformats auf den Bogen, `TrimSize` = Endformat, `ClipBox` = umschließendes Rechteck von `Placement.clip`. Leere Nutzen entfallen. Je Bogenseite mit Schnittmarken ein `MarkObject` (`CTM` Einheitsmatrix, `ClipBox` = Papier) mit `CutMark` je Ecke der Endformate (`MarkType` `LowerLeftCutMark` …, `Position`), doppelte Ecken nur einmal. |
| `StrippingParams` | `SignatureName SheetName` | nur Signatur-Layouts: `WorkStyle` aus der Druckart (`WorkAndBack`, `WorkAndTurn`, `WorkAndTumble`, `Perfecting`, `Simplex`), `BinderySignature` (`NumberUp` = Falzblock-Raster, `FoldCatalog` = `jdf_name` des Falzschemas, falls gesetzt), `StripCellParams` (`TrimHead`, `TrimFoot`, `TrimFace`, `Spine`, `MillingDepth`, `TrimSize`, Anschnitt), je Falzblock eine `Position` (`RelativeBox` auf dem Bogen, `Orientation`). |
| `CuttingParams` | `SignatureName SheetName` | je Stück des Schnittplans ein `CutBlock`: `BlockName` (`B` + Nummer), `BlockSize`, `BlockTrf` (Lage und Drehung des Stücks auf dem Bogen), `BlockType="CutBlock"`. Je Schnitt des Plans ein `Cut` (`StartPosition`, `WorkingPath`) in Planreihenfolge. |
| `FoldingParams` | `SignatureName` | `FoldCatalog` falls bekannt, sonst nur `DescriptiveName` = Name des Falzschemas. |
| `Media` | je Layout | `Dimension` = Papier, `MediaType="Paper"`, `Weight` (g/m²), `Thickness` (µm), `GrainDirection` (`LongEdge`/`ShortEdge` aus `Grain`), `DescriptiveName`. |
| `Device` | je Presse | `DeviceID` = Asset-ID, `DescriptiveName`, `Manufacturer`. Verlinkt aus Knoten 1 nur zur Information. |
| `Component` | – | `ComponentType="Sheet"` (Eingang Schneiden und Falzen), `"Block"` (Ausgang Schneiden), `"FinalProduct"` (Ausgang Falzen). |

**Katalog-ID:** Das Falzschema trägt sie im vorhandenen optionalen Feld `jdf_name` (z. B. `"F16-7"`). Ein eingebautes Schema erhält eine ID nur, wenn seine Simulation die Paginierung des Katalogeintrags (`fixtures/folds/jdf-catalog.json`) so ergibt, wie der Katalog den Bogen zeichnet. `Orientation` der `Position` bezieht sich auf diese Zeichnung; ein gedreht oder gewendet passendes Schema würde mit unserer Lage falsch paginiert. Der Test `fold_catalog` prüft das: Jeder Katalogeintrag ist durch eine Falzfolge der Simulation erreichbar, und jedes eingebaute Schema trägt genau dann eine ID, wenn es eindeutig passt.

Ergebnis: `fold.single-4` = F4-2 und `fold.zigzag-6` = F6-2. Kreuzfalz 16 (F16-6) und 32 (F32-5), Altarfalz 8 (F8-4), Wickelfalz 8 (F8-6) und 6 (F6-5) sowie Zickzackfalz 8 (F8-3) passen nur gedreht oder gewendet; sie bleiben ohne ID, bis der Export diese Lage in `Orientation` einrechnet. Der Kreuzfalz 8 (Köpfe zueinander) entspricht keinem Katalogeintrag.

Was das Schema vorschreibt (Pflichtattribute, Reihenfolge der Kindelemente), gilt vor dieser Tabelle. Weicht die Umsetzung deshalb ab, steht das hier nachgetragen.

**Nachgetragen (Schema JDF 1.7):**
- `GrainDirection` ist `XDirection`/`YDirection`, berechnet aus Lage des Bogens und `Grain`. `LongEdge`/`ShortEdge` gelten nur bis JDF 1.4.
- `WorkStyle` entfällt bei `WorkAndTwist`, weil das Schema den Wert nicht kennt. Das ist keine Lücke im Sinne von `W_EXPORT_INCOMPLETE`.
- `Layout` trägt das Pflichtattribut `Class`. `ContentObject` und `MarkObject` stehen direkt in den Teilungsblättern, `MediaRef` und `SurfaceContentsBox` auf der Ebene `SheetName`.
- `FoldingParams` ist nach `SignatureName SheetName` geteilt, weil das Falzschema je Bogen wechseln kann (Signaturplan mit F16, F8, F4 in einem Layout). `DescriptiveName` = Name des Falzschemas steht immer, `FoldCatalog` zusätzlich, falls bekannt.
- `BinderySignature` hat `BinderySignatureType="Fold"`, `Position` hat `BlockName`. `Spine` und `MillingDepth` stehen immer, auch mit 0.
- Knoten 1 verlinkt die `Device`-Ressourcen.
- `Position/@Orientation` kommt aus der CTM (`Rotate0` … `Rotate270`) und entfällt bei gespiegelten Platzierungen. `RelativeBox` hat sechs Nachkommastellen, weil drei auf einem großen Bogen mehrere Punkte ausmachen.
- Als Schnittbogen zählt ein Bogen, den ein Schnittplan nennt. Falzblöcke kommen aus dem Signaturplan, sonst die verschiedenen Endformate der Vorderseite.
- Anschnitt je Kante (`BleedFace` …) wird nicht geschrieben, weil sich `BleedSpec` den Kanten nicht eindeutig zuordnen lässt.

## 4 XJDF 2.1 und 2.2
Wurzel `XJDF` (Namensraum `http://www.CIP4.org/JDFSchema_2_0`), `JobID`, `JobPartID`, `Types` = `Imposition` plus `Cutting`/`Folding` wie bei JDF, `Version` = `2.1` oder `2.2` (`JdfVersion`). `AuditPool/AuditCreated/Header` mit `AgentName`, `AgentVersion`, `Time`. Dieselben Daten wie in Abschnitt 3 als `ResourceSet` mit `Resource`/`Part`: `RunList` (Document, Surface), `Layout` (je Bogenseite ein `Resource` mit `Part SignatureName SheetName Side`), `Media`, `BinderySignature` (eigene Ressource, von `StrippingParams` über `BinderySignatureID` referenziert), `StrippingParams`, `CuttingParams`, `FoldingParams`. Keine Prozessknoten.

**Nachgetragen (Schema XJDF 2.1 und 2.2, beide gleich für alles Geschriebene):**
- Es gibt kein `StrippingParams` und kein `SignatureName`. Die Layout-Nummer `L1` … steht als Teilungsschlüssel `BinderySignatureID` in jedem `Part`. `BinderySignature` ist nach `BinderySignatureID` und `SheetName` geteilt, die Zelldaten stehen in `BinderySignature/SignatureCell` (`TrimHead`, `TrimFoot`, `TrimFace`, `TrimSize`). `Spine` und `MillingDepth` haben keinen Platz und entfallen. Falzblöcke sind `Position`-Elemente im `Layout` je Bogenseite.
- `ContentObject` und `MarkObject` sind leere Kinder von `PlacedObject`; `Ord`, `CTM`, `TrimCTM`, `TrimSize` und `ClipBox` sind Attribute von `PlacedObject`.
- `CuttingParams` darf nur `Cut` oder nur `CutBlock` enthalten. Es gibt deshalb zwei `ResourceSet` `CuttingParams` mit `DescriptiveName` `Cuts` und `Blocks`. `CutBlock` trägt `Box="x0 y0 x1 y1"` statt `BlockSize`, `BlockTrf` und `BlockType`.
- `Header/@DeviceID` ist Pflicht: der Agent-Name als NMTOKEN (`Spork_Imposer`). `JobID` ist ein NMTOKEN, unzulässige Zeichen werden `_` (im JDF bleibt sie unverändert).
- `RunList/@Pages` ist ein `IntegerRange` mit zwei Zahlen (`"i i"`).
- Ein `jdf_name`, der nicht `F<n>-(<n>|X)` entspricht, entfällt und wird als Lücke `fold_catalog` gemeldet.
- Keine `Component`-Ressourcen (keine Prozessknoten). `Media` und `Device` sind eigene `ResourceSet`.

**ZIP-Paket:** Das XJDF liegt als einzige Datei auf oberster Ebene, die PDFs daneben mit relativen URLs. Einträge ohne Kompression (Methode 0), Zeitstempel aus `context.now`, Reihenfolge XJDF zuerst, dann die PDFs in `outputs`-Reihenfolge. Eigene, kleine ZIP-Schreibroutine mit `crc32fast`.

## 5 CIP3 PPF 3.0
Eine Datei je Druckbogen, Name `<Muster>-<SignatureName>-<SheetName>.ppf`. Aufbau nach CIP3 PPF 3.0 (geprüft am Wortlaut der Spezifikation und ihres Nachtrags vom November 2000):

```
%!PS-Adobe-3.0
%%CIP3-File Version 3.0
%<Bytes E2 E3 CF D3>
CIP3BeginSheet
  Verwaltungsangaben
  CIP3BeginFront
    CIP3BeginCutData  … je Block CIP3BeginCutBlock … CIP3EndCutBlock  CIP3EndCutData
    CIP3BeginFoldProcedures  /Name << … >> def …  CIP3EndFoldProcedures
  CIP3EndFront
  CIP3BeginBack CIP3EndBack        (nur Schön- und Widerdruck)
CIP3EndSheet
%%CIP3EndOfFile
```

Vorschaubilder für die Farbzonen folgen erst mit M14.

**Festgelegt bei der Umsetzung:**
- **Kopf:** Die dritte Zeile aus `%` und vier Bytes über 127 ist in PPF 3.0 freigestellt; sie steht immer da, damit Übertragungsprogramme die Datei als Binärdatei behandeln. Alles danach ist ASCII.
- **Struktur:** Ein Bogen enthält nur Vorder- und Rückseite; Schnittdaten und Falzfolgen stehen in der Vorderseite (Regeln `Sheet ::= Surface?, Surface?` und `Surface ::= …, CutData?, FoldProcedures?, …`). Attribute werden mit dem PostScript-Operator `def` gesetzt, `/CIP3AdmJobName (Name) def`, jeder Schlüssel höchstens einmal je Abschnitt und vor dem ersten Unterabschnitt. Schlüsselwörter ohne Wert (`CIP3BeginSheet` …) stehen allein auf ihrer Zeile.
- **Zeichenketten:** in PostScript-Klammern mit Escapes für `(`, `)` und `\`, Steuerzeichen und Bytes über 126 als Oktal. Ein Text mit Zeichen außerhalb von ASCII wird als UTF-16 (High-Byte zuerst) nach der Bytefolgemarke `\376\377` geschrieben, die Unicode-Form von PPF; reiner ASCII-Text bleibt einbytig.
- **Verwaltungsangaben** im Bogen: `CIP3AdmJobName`; `CIP3AdmJobCode` = Auftragsnummer und `CIP3AdmCustomer` = Kunde, beide nur wenn gesetzt; `CIP3AdmSoftware` = Name und Version des Programms; `CIP3AdmCreationTime` im Datumsformat von PDF mit `D:`, z. B. `(D:20261209143000+01'00')`; `CIP3AdmSheetName` = `L<n>-S<m>`; `CIP3AdmPSExtent` und `CIP3AdmPaperExtent` = `[Breite Höhe]` des Papiers in Punkten; `CIP3AdmPaperTrf` bildet die Bogenkoordinaten auf das Papier ab (`[1 0 0 1 −x0 −y0]`); `CIP3AdmPaperThickness` mit Einheit `mm` (Zahlen ohne Einheit sind in PPF Punkte); `CIP3AdmPaperGrammage` in g/m²; `CIP3AdmPrintVolume` = Auflage mit Zuschuss. `CIP3AdmMake` und `CIP3AdmModel` bezeichnen das Belichtungsgerät und bleiben leer.
- **Separationen:** `CIP3AdmSeparationNames` ist Pflicht: `(Cyan) (Magenta) (Yellow) (Black)` in den von PPF vorgeschriebenen Namen, danach die Sonderfarben der auf beiden Bogenseiten platzierten Quellseiten (aus der Analyse), nach Namen sortiert. `All` und `None` sind keine Druckfarben und fehlen; ein `/` im Namen wird `-`, weil PPF ihn dort nicht erlaubt.
- **Schnittblöcke:** je Signatur ein Block (`Sig<n>`), sonst je verschiedenem Endformat (`Piece<n>`). `CIP3BlockTrf` verschiebt nur, gedrehte Nutzen tragen das umschließende Rechteck. `CIP3BlockElementType /CutElement`, `CIP3BlockType /CutBlock`; ein Block mit Falzschema verweist mit `CIP3BlockFoldingProcedure /<Name>` auf seine Falzfolge.
- **Falzfolgen:** je Falzschema und Blockgröße ein Wörterbuch `/<Name> << /CIP3FoldDescription (Name des Schemas) /CIP3FoldSheetIn [Breite Höhe] /CIP3FoldProc [ … ] >> def`. Der Name ist die ID des Schemas als PostScript-Name (Buchstaben, Ziffern, `.`, `-`, `_`; andere Zeichen werden `_`), weitere Blockgrößen desselben Schemas erhalten `-2`, `-3` …. Jeder Falz ist ein Schritt `Weg /Front|/Left /Up|/Down Fold`. Im Koordinatensystem der Falzfolge ist die Vorderkante (`/Front`) die linke Kante des Blocks und die linke Kante (`/Left`) seine untere. `/Front` falzt also an einer senkrechten Linie, `Weg` Punkte rechts der linken Paketkante, `/Left` an einer waagerechten, `Weg` Punkte über der unteren. Es bewegt sich der Teil zwischen dieser Kante und der Falzlinie, mit `/Up` über den Rest (zum Betrachter der Vorderseite, Talfalz), mit `/Down` darunter (Bergfalz). Nach jedem Schritt rückt der Ursprung in die linke untere Ecke des Pakets.
- **Umrechnung aus dem Modell:** PPF bewegt immer den linken oder unteren Teil; bewegt das Modell den anderen, ist das Paket von PPF das des Modells über die Falzlinie gewendet. Spätere Falze werden dann entlang dieser Achse gespiegelt (`Weg = Ausdehnung − Lage`), und solange genau eine Achse gespiegelt ist, sieht PPF die andere Seite, Tal und Berg tauschen. Das Falzschema eines Blocks kommt aus seiner Signatur, sonst aus dem Signatur-Generator des Layouts.
- **Prüfung:** Ein unabhängiges Orakel faltet Punkte des flachen Blocks einmal nach dem Modell und einmal nach den geschriebenen Schritten. Beide Pakete müssen dasselbe Papier sein, bis auf Wenden oder Drehen des ganzen Pakets: für alle mitgelieferten Schemata und für alle Folgen aus drei Falzen über beide Achsen, beide Teile, beide Richtungen sowie Bruchteile und feste Lagen. Für die mitgelieferten Schemata stimmt das Orakel in Blattfolge und Seitenlage mit der Falzsimulation der Engine überein.
- **Offen:** (1) Bei ungleichen Feldbreiten (Wickel- und Fensterfalz) rastet die Engine jeden Falz auf eine Feldgrenze ein. PPF schreibt den Bruchteil der Blockbreite und liegt dort bis zur Verkürzung des Innenfelds (2 mm) daneben. (2) Steht derselbe Falzbogen mehrfach auf dem Druckbogen, wird sein Block das umschließende Rechteck aller Kopien. Kopien, die Kopf an Kopf um 180° gedreht stehen, bräuchten eine drehende `CIP3BlockTrf`. (3) Falzprodukte aus Montageseiten erhalten Falzlinien, aber noch keine Falzfolge. Für alle drei braucht der Export je Kopie Rahmen und Drehung sowie die tatsächlichen Falzlagen aus der Engine.

## 6 Schnittdaten
- **CSV (Guillotine):** eine Zeile je Schnitt: `sheet;cut;measure_mm;turn;waste` mit Kopfzeile, je Schnittplan ein Block; `sheet` = Namen aller Bogen des Plans mit Leerzeichen getrennt (`L1-S1 L1-S2`), weil alle Bogen einer Form gleich geschnitten werden, Maß in mm mit zwei Nachkommastellen, `turn` = `0`/`1` (vor diesem Schnitt gewendet), `waste` = `0`/`1`. Trenner `;`, Dezimalpunkt `.`, CRLF.
- **DXF R12 ASCII:** je Bogen eine Datei oder alle Bogen nebeneinander mit 20 mm Abstand (Einstellung im Aufruf). Ebenen `CUT` (Schnittlinien und Nutzen-Umrisse als `LINE`/`LWPOLYLINE`-freie `POLYLINE`), `FOLD` (Falzlinien), `SHEET` (Papierumriss). Einheit mm (`$INSUNITS 4`), Ursprung unten links. Nur Sektionen `HEADER`, `TABLES` (LAYER), `ENTITIES`, `EOF`.
- **SVG:** je Bogenseite eine Datei, `viewBox` in Punkten, y nach unten gespiegelt über eine Gruppe mit `transform`. Gruppen `id="sheet"`, `id="cut"` (Linien rot), `id="fold"` (gestrichelt grün), `id="pieces"` (Endformate). Keine Schriften.
- **Schnittplan-PDF:** je Schnittplan eine Seite: Bogenumriss, nummerierte Schnitte mit Maß, gewendete Schnitte markiert, Abfall schraffiert, Tabelle der Schnitte darunter. Als `Drawing`.
- **Festgelegt bei der Umsetzung:** Schnittplan-PDF auf A4 quer, gezeichnet vom ersten Bogen des Plans; Abfall als hellgraue Fläche mit weißen Nutzen darüber (eine Schraffur bräuchte Beschneidungspfade, die `Drawing` nicht hat), gewendete Schnitte mit gelber Marke, die Tabelle steht in bis zu drei Spalten darunter und verkleinert bei langen Plänen den Bogen statt eine Seite anzuhängen. Ohne Schnittplan hat die Zeichnung keine Seite; der Aufrufer prüft das vor dem Schreiben. DXF enthält neben `LAYER` eine `LTYPE`-Tabelle mit `CONTINUOUS`. Text in Zeichnungen nur mit den mitgelieferten Schriften Inter und Inter SemiBold, als Teilmenge eingebettet mit `ToUnicode`; Systemschriften werden nie gesucht, damit die Bytes auf allen Systemen gleich sind.
- **CutContour:** Die Schnittkontur als Sonderfarbe auf eigener Ebene gibt es schon in der Komposition (`ComposeRequest.cut_layer`, M3). Der Name der Sonderfarbe kommt aus der Ausgabe-Einstellung.

## 7 Proofs (I08)
- **Leseexemplar:** Die Endseiten in Lesereihenfolge als Doppelseiten (erste Seite allein rechts, bei Rechts-nach-links gespiegelt), beschnitten auf das Endformat, ohne Marken. `reader_sheets(job, imposed) -> Vec<ImposedSheet>` baut je Doppelseite einen Bogen mit zwei Platzierungen (CTM und Clip wie in der Ausgabe, nur verschoben); die Komposition läuft unverändert.
- **Ausschießmuster:** je Bogenseite eine Seite im Format des Papiers, verkleinert auf A4 quer, wenn größer: Papier, Endformate mit Seitenzahl in Leserichtung (Kopf zeigt wie die Seite), Schnitt- und Falzlinien, Kopfzeile mit Auftrag, Layout, Bogen, Seite. Als `Drawing`.
- **Falzdummy:** wie das Ausschießmuster, aber Vorder- und Rückseite so auf zwei aufeinanderfolgende Seiten im Druckerformat (Standard A4, wählbar), dass beim beidseitigen Druck über die lange Kante Vorder- und Rückseite deckungsgleich liegen. Falzlinien gestrichelt mit Nummer der Falzfolge. Maßstab im Kopf.

**Festgelegt bei der Umsetzung:**
- Leseexemplar: Die Seiten aller Teile eines Produkts bilden eine Lesefolge in Teilereihenfolge. Flache Produkte und Produkte mit einer Seite (auch Nutzen und Kacheln) geben eine Seite je Bogen. Eine Seite, die mehrere Platzierungen in Teilen zeigen (Kacheln), bekommt die Vereinigung der Endformate, also das ganze Plakat. Die Bogen haben die Layout-ID aus Nullen, `index` = Nummer der Doppelseite, Schöndruck. Frei gedrehte Nutzen werden noch nicht zurückgedreht (offen).
- Ausschießmuster: Seite = Papier plus 20 pt Rand, sonst genau A4 quer mit verkleinertem, mittigem Papier. Maßstab im Kopf jeder Seite (`Maßstab 1:2,6`). Nur Seitenzahlen, keine Falznummern.
- Falzdummy: 28 pt Rand rundum, ein Maßstab je Bogen, nie vergrößert, um 90° gedreht, wenn das größer gibt. Rückseite = Punkt der Vorderseite dahinter (wie die Engine spiegelt: über x bei Umschlagen und Schön- und Widerdruck, über y bei Umstülpen und Perfektor), dann wie die Vorderseite, dann über die lange Kante der Druckerseite. Bogen ohne eigene Rückseite (Umschlagen, Umstülpen) bekommen nur die Vorderseite.

## 8 Auftragsbericht (I09, ADR-0023)
Inhalt: Auftragsdaten, Teile, Pressen und Papier, Bogenliste mit Schemazeichnung jeder Seite (wie Ausschießmuster, klein), Signaturplan, Schnittplan, Meldungen (Texte über `spork-i18n`, Sprache wählbar), Statistik und Kosten, Quellen mit SHA-256. PDF als `Drawing` mit fester Gestaltung; HTML über eine `minijinja`-Vorlage aus der Bibliothek (`resources/library/reports/report.html.j2`), die Teams ersetzen können. Beide aus demselben Berichtsmodell `ReportData` (serialisierbar). Die Vorlage sieht die Felder von `ReportData`, dazu feste Texte in `labels` (Nachrichten-ID ohne `report-`, `-` als `_`) und den Filter `money` (zwei Nachkommastellen). Automatisches Escaping ist für jede Vorlage an, unbekannte Variablen sind Fehler; nur die eingebettete SVG wird roh eingefügt. Die mitgelieferte Vorlage lädt nichts nach (kein Skript, kein Link, keine externe Ressource).

## 9 `Drawing`
`spork_model::drawing`: `Drawing { title, pages: Vec<DrawPage> }`, `DrawPage { size, items: Vec<DrawItem> }`, `DrawItem::{Path { path, stroke: Option<Pen>, fill: Option<Color> }, Text { text, at, size, angle, anchor, bold, color }, Group { transform, items }}` mit `path` als `imposed::Path` des Modells, `Pen { color, width, dash }`, `Color::{Gray, Rgb, Cmyk}`, `TextAnchor::{Start, Middle, End}`. Schrift: die mitgelieferte Sans-Schrift aus `spork-pdf`. `spork_pdf::drawing::write(&Drawing, &RenderContext, &Path)` schreibt die Datei über den eigenen PDF-Schreiber (ohne qpdf-Basis) deterministisch (Datum aus `context.now`, Dokument-ID aus dem Inhalt).

## 10 Tests und Abnahme
- **XSD:** `cargo xtask fetch-schemas` holt die CIP4-Schemas (ADR-0022). Die Tests von `spork-exports` exportieren mindestens fünf Golden-Aufträge (Rückstich, Klebebindung mit Lagen, N-up mit Schnittplan, Sammelform, Kacheln) als JDF 1.7, XJDF 2.1 und XJDF 2.2 und prüfen jede Datei mit `xmllint --noout --schema`. Ohne Schemas oder `xmllint` werden sie übersprungen, außer `SPORK_REQUIRE_XSD` ist gesetzt (CI unter Linux).
- **Golden:** Jede Textausgabe (JDF, XJDF, PPF, CSV, DXF, SVG, HTML) eines Referenzauftrags liegt in `crates/spork-exports/tests/golden/`, gesteuert über `SPORK_SNAPSHOTS` wie die Engine-Goldens.
- **Gegenproben:** Ein unabhängiger Leser parst CSV und DXF zurück und vergleicht Maße mit dem Schnittplan; `CutBlock`-Größen und -Lagen decken jedes Endformat genau einmal ab; die `Ord`-Werte zeigen auf die richtige Quellseite.
- **Determinismus:** zweimal exportieren gibt dieselben Bytes.
