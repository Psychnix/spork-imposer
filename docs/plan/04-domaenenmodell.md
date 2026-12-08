# 04 – Domänenmodell & Dateiformate

> Modell: **Opus** entwirft und implementiert (M2). Alles hier ist die gemeinsame Sprache von Engine, UI, CLI, Hotfolder und JDF-Export. Änderungen an diesem Kapitel nur per ADR (Architecture Decision Record).

## 4.1 Grundprinzipien
1. **Eine Wahrheit:** Der `Job` (gespeichert) ist Eingabe, der `ImposedJob` (berechnet, nie gespeichert) ist Ausgabe der Engine. Vorschau, PDF-Writer, JDF-/CIP3-/Schnittdaten-Writer und Statistik lesen **ausschließlich** den `ImposedJob` → WYSIWYG ist strukturell garantiert.
2. **Deterministisch & rein:** `impose(job, sources_meta, libraries) -> ImposedJob` ist eine reine Funktion. Gleiche Eingabe ⇒ bitidentische Ausgabe (wichtig für Golden-Tests und Hotfolder-Reproduzierbarkeit). Keine Zeitstempel/Zufall in der Engine; Datum etc. kommt als Parameter (`RenderContext { now, user, host }`). Regeln dafür (ADR-016): Maps nur als `BTreeMap`/`IndexMap`; Quadrant-Rotationen exakt ohne Trigonometrie, freie Winkel über die `libm`-Crate (auf allen Plattformen gleich); parallele Schritte liefern in fester Reihenfolge; IDs kommen aus einem `IdGen` (interaktiv UUID v7, headless deterministisch aus Vorlagen-ID + Eingabe-Hash + Zähler); `now` kommt in CLI und Hotfolder aus `--now` bzw. `SOURCE_DATE_EPOCH`.
3. **Koordinaten:** intern PDF-Konvention: Einheit **pt (1/72 in)** als `f64`, Ursprung **unten links**, y nach oben. UI rechnet nur in der View-Schicht in y-nach-unten um. Vergleiche mit `EPS = 1e-6 pt`.
4. **Längen im Modell** werden als `Length` gespeichert: serialisiert als String mit Einheit (`"3mm"`, `"0.125in"`, `"9pt"`, `"1.5cm"`), damit die Benutzereingabe exakt erhalten bleibt (kein `209.99999 mm`). Intern beim Laden einmalig in pt (`f64`) gewandelt. Anzeige-Einheit ist Benutzereinstellung, nicht Teil der Geometrie. Die Eingabe akzeptiert je nach Sprache Dezimalkomma oder -punkt (`3,5 mm`); gespeichert wird immer mit Punkt.
5. **IDs:** UUID v7 (zeitlich sortierbar) für jede Entität; Referenzen nur über IDs. IDs sind stabil über Undo/Redo, Speichern, JDF-Export.
6. **Versionierung:** `schema_version: u32` im Root. Migrationskette `vN → vN+1` als reine Funktionen auf `serde_json::Value` (Tests pro Migration mit Fixture). Neuere Dateien als die App → klare Fehlermeldung, kein Halb-Laden.
7. **JSON Schema** wird via `schemars` generiert, im Repo versioniert (`schema/job.schema.json`) und ist die offizielle Integrationsschnittstelle für MIS/Web-to-Print (CLI + Hotfolder akzeptieren Job-JSON).

## 4.2 Einheiten & Geometrie (`spork-geom`)
- `Length(f64 /*pt*/)` + Parser/Formatter für `mm, cm, in, pt, px@dpi`, Einheiten-Mathe in Eingabefeldern (`210mm + 2*3mm`, `1/2in`, `=A4.w/2`) über einen kleinen Ausdrucks-Parser (eigener Pratt-Parser, keine Abhängigkeit).
- `Point, Size, Rect (x0,y0,x1,y1, normalisiert), Insets {left,right,top,bottom}`, `Transform` (affin, `[a b c d e f]` wie PDF), `Rotation` (Quadrant 0/90/180/270 + optional frei für Kacheln/Nesting), `Anchor9` (TL,T,TR,L,C,R,BL,B,BR), `Side` (Front/Back), `Edge` (Head/Foot/Spine/Face bzw. Top/Bottom/Left/Right).
- `PageBoxes { media, crop?, bleed?, trim?, art?, rotate: 0|90|180|270, user_unit: f64 }` + `effective()` → normalisierte Boxen nach Rotate/UserUnit, Fallback-Kette Trim→Crop→Media, Bleed→Crop→Media, alle auf Media geclippt (PDF-Spezifikation 14.11.2).
- Standardformate-Katalog (DIN A/B/C/RA/SRA, US Letter/Legal/Tabloid, ANSI, JIS B, Visitenkarten EU/US, gängige Bogenformate 50×70, 52×74, 63×88, 70×100, 72×102, 64×90, 32×45 (SRA3), 33×48,3 (13×19 in), 33×48,8 …) als Daten, nicht als Code.

## 4.3 Entitäten (gespeichert im Job)
```rust
struct Job {
  schema_version: u32, id: Id, meta: JobMeta,              // Name, Kunde, Auftragsnr., Notizen, Termine, Tags
  sources: Vec<SourceDoc>,                                // Quelldokumente
  pages: Vec<LogicalPage>,                                // Seiten-Pool; die Reihenfolge lebt in den Teilen (ID-Listen)
  products: Vec<Product>,                                 // 1..n Produkte (Sammelform: viele); die UI blendet die Ebene bei genau einem aus
  layouts: Vec<Layout>,                                   // Ausschießschemata (je Teil 1..n; Sammelform: Teile mehrerer Produkte)
  mark_sets: Vec<MarkSetRef>,                             // Referenz auf Bibliothek ODER eingebettete Kopie
  output: OutputSettings, exports: ExportSettings,        // PDF, JDF/XJDF, CIP3, Schnittdaten, Berichte
  overrides: LibrarySnapshots,                            // eingebettete Kopien benutzter Presets (Reproduzierbarkeit!)
}
struct SourceDoc { id, path_abs, path_rel /*zur Jobdatei*/, sha256, size, mtime, page_count,
                   password: Option<SecretRef>, color_info_cache_key, status /*ok|missing|changed*/ }
struct LogicalPage { id, kind: Content{source, page_index} | Blank | Placeholder{size},
                     label: Option<String> /*z. B. "U1"*/, adjust: PageAdjust }
struct PageAdjust { rotate: Quadrant, scale: ScaleMode /*None|Fit|Fill|Stretch|Percent(x,y)*/,
                    offset: (Length, Length), anchor: Anchor9, trim_source: BoxChoice /*Trim|Crop|Media|Art|Custom(Rect)*/,
                    bleed_source: BleedChoice /*FromBleedBox|Generate{mode: Mirror|Stretch|Scale|None, width}|None*/,
                    copies: Option<u32> /*Kopien dieser Seite im Belegungsmuster; übersteuert copies_per_page (StepRepeat, NUpSequential)*/,
                    mirror: bool, skip_output: bool,
                    spread_half: Option<Left|Right> /*Hälfte einer Doppelseite in Leseansicht, ohne Anschnitt am Bund (5.22)*/ }
struct Product { id, name, kind: Bound | Flat | Folded{fold: FoldSchemeRef} /*Flyer*/,
                 finished_size: SizeSpec /*Fixed(Size) | FromPages (aus der TrimBox der Seiten)*/,
                 binding: Binding, reading_direction: Ltr|Rtl, quantity: Option<u64> /*Auflage*/,
                 spine: SpineWidth /*Auto: Blattzahl × Papierdicke + Zugabe | Fixed*/, parts: Vec<ProductPart> }
struct ProductPart { id, name, kind: Cover|Body|Insert|Jacket|Flat|Custom,
                     pages: Vec<PageId> /*geordnet; stabil bei Einfügen, Löschen und Undo*/, paper: PaperRef,
                     colors: Option<ColorIntent> /*z. B. 4/4, 4/0, 4/1 – für Platten und Kosten*/, cover: Option<CoverSpec> }
struct CoverSpec { source: SinglePages /*U1–U4*/ | Spread{outside: PageId, inside: Option<PageId>} /*Montagefläche U4 + Rücken + U1*/,
                   flaps: Option<(Length, Length)> /*Klappen*/ }
enum Binding { None /*Planobogen*/, SaddleStitch{lip: Length}, PerfectBound{milling: Length}, SectionSewn,
               Spiral|WireO{hole_margin}, LayFlat,
               HeadBind{back: Rotated180|Reversed, hole_margin: Option<Length> /*Lochungsrand, z. B. Wire-O*/}
               /*Kopfbindung (Kalender, Blöcke), legt den Bund oben fest. Umklappen (Rotated180): Rückseite von Blatt i =
                 nächste Seite, 180° gedreht. Wenden (Reversed): Rückseite = Seite N+1−i, ohne Zusatzdrehung (Kopf an
                 derselben Kante wie die Vorderseite)*/ }
```

## 4.4 Layout (Ausschießschema) – das Herzstück
Ein `Layout` beschreibt, wie Seiten eines oder mehrerer Teile auf Bögen kommen. Es besteht aus **Bogen-Setup** + **Generator** + **Inhaltszuordnung** + **Marken**.
```rust
struct Layout { id, name, parts: Vec<PartId>, sheet: SheetSetup, generator: Generator,
                assignment: Assignment, marks: Vec<MarkInstance>, gutters: GutterSet, creep: CreepSettings,
                alignment: BlockAlignment /*Block im druckbaren Bereich: zentriert|an Greifer|an Anlage|Offset*/,
                overrides: Vec<SlotOverride> /*manuelle Abweichungen einzelner Nutzen, bleiben beim Neuberechnen erhalten*/ }
struct Assignment { rules: Vec<AssignRule> }   // Seitenverteilung auf Layouts (5.16); das Bogen-Setup kommt aus Layout.sheet,
                                                // der Generator aus Layout.generator
enum AssignRule { PageRange(Expr) /*Bereichsausdruck, 4.7*/, PageSize{size, tolerance},
                  SheetCount{first_n_sheets: u32} /*Teilung nach Bogenzahl: die ersten n Bogen; der Rest geht an das nächste Layout*/ }
struct SheetSetup { press: PressRef, paper: PaperRef, orientation: Portrait|Landscape,
                    sheet_size: Fixed(Size) | FromLayout{margins: Insets} /*FromLayout: Nutzenblock + Ränder*/,
                    work_style: WorkStyle, plate: Option<PlateSetup>, grain: Long|Short, gripper: Length,
                    side_lay: Left|Right, non_printable: Insets /*aus Presse, überschreibbar*/,
                    back_registration: Option<DuplexOffset> /*Duplex-Passerkorrektur; Standard aus der Presse*/ }
enum WorkStyle { Simplex, WorkAndBack /*Schön+Widerdruck*/, WorkAndTurn /*Umschlagen*/,
                 WorkAndTumble /*Umstülpen*/, Perfecting /*Schön-Wider in einem Durchgang*/, WorkAndTwist }
enum Generator {
  Signature { scheme: FoldSchemeRef, n_up: (u32,u32) /*Falzbögen pro Bogen*/,
              block_content: Successive /*weitere Falzbögen*/ | Repeat /*Doppelnutzen*/ | ComeAndGo /*1.x*/,
              collect: Gathering|Inserting,
              sheets_per_section: Count /*Bogen je Lage, gesammelt und als Stapel gefalzt; All = eine einzige Lage*/,
              signature_plan: SignaturePlan /*Auto|Manual(Vec<scheme>)*/, cell: StripCellParams },
  StepRepeat { rows: Count /*Auto|N*/, cols: Count, slot_size: Size, rotation: Quadrant|AutoBest|PerRow,
               spacing: Gutters | Pitch{x, y, origin} /*Rand + Schrittweite, Etikettenbogen*/,
               row_heights: Option<Vec<Length>>, col_widths: Option<Vec<Length>> /*Maß je Zeile/Spalte, sonst slot_size*/,
               front: Pattern /*SamePage|PerRow|PerCol|Sequence{copies_per_page}|Matrix*/,
               back: BackPattern /*DuplexPairs|SamePage(PageRef)|None|Matrix*/,
               fill_last_sheet: Blank|Cycle /*Restplätze des letzten Bogens leer lassen oder zyklisch weiterbelegen (Nutzenware ohne Leerstellen)*/ },
  CutStack { rows, cols, slot_size,
             stack_order: RowMajor|ColMajor|Snake /*Snake: Belegungsrichtung wechselt von Reihe zu Reihe*/,
             max_stack: Option<u32> /*Bogen je Stapel, nach der Einlegehöhe des Planschneiders*/,
             blank_slots: AtEnd|Spread /*Leerplätze am Schluss oder gleichmäßig verteilt*/,
             duplex: bool, copies: u32 /*je Item*/,
             items_per_slot: u32 /*Einzelstücke je Nutzen; Nummer und Datensatz zählen je Stück*/,
             sequential_lanes: u32, lane_axis: Rows|Cols /*Reihenmodus: n Nutzenreihen je Bogen fortlaufend, über die Bögen gestapelt*/ },
  NUpSequential { rows, cols, slot_size, order: ZRow|NCol|Custom(Vec<u32>), copies_per_page: u32,
                  fill_last_sheet: Blank|Cycle, duplex_mode /*Kopien und letzter Bogen: Semantik von StepRepeat*/ },
  Gang { items: Vec<GangItem>, strategy: GangStrategy, guillotine_only: bool },   // Sammelform / Nesting
  Tiling { overlap: Length, glue_edge: Option<Edge>, tile_order, labels: bool },  // Poster/Kacheln
  Manual { slots: Vec<SlotDef> },                                                  // Freie Montage
}
struct StripCellParams { // Semantik 1:1 aus JDF StrippingParams/StripCellParams (direkter Export)
  trim_head, trim_foot, trim_face: Length, spine: Length /*Bundsteg*/, milling: Length /*Fräsrand*/,
  lip: Length /*Vorfalz*/, lip_side: Front|Back, bleed: BleedSpec, cut_gutter_h, cut_gutter_v: Length,
  orientation_policy: HeadToHead|HeadToFoot|Auto }
struct BleedSpec { source: FromPage /*BleedBox der Seite*/ | Fixed(Insets) /*je Kante*/,
                   max: Option<Insets> /*Obergrenze, z. B. bei übergroßer BleedBox der Quelle*/ }
                   // Negative Werte liegen innerhalb des Endformats und schneiden weiße Randlinien gelieferter Seiten weg.
                   // Wirksamer Anschnitt = min(verfügbar, gewünscht, max) (5.2)
struct CreepSettings { method: Shift{zero_leaf: LeafIndex /*Blatt ohne Versatz, von außen oder vom Ende gezählt; Standard: äußerstes*/} | Scale | Off,
                       amount: FromPaper{factor: f64 /*Standard 1.0*/, model: Linear|HalfPi} | Table(Vec<Length>) /*je Blatt*/ }
                       // Blattzählung je Teil über Layoutgrenzen hinweg, innerhalb der Sammeleinheit (5.4, 5.11); die
                       // Kalibrierhilfe berechnet factor aus dem gemessenen Versatz des innersten Blatts
struct SlotDef { id, trim_rect: Rect, rotation: Rotation, bleed: BleedSpec, content: SlotContent,
                 crop_marks: CornerSet, label: Option<String> }
```
**Wichtig:** Generatoren erzeugen *Slot-Vorlagen*; `SlotOverride`s (vom Benutzer per Drag verschobene/gedrehte Nutzen) werden **nach** dem Generator angewandt und bleiben bei jeder Parameteränderung und Neuberechnung erhalten. Überschreibungen sind im UI sichtbar markiert und einzeln zurücksetzbar.

## 4.5 Falzschemata (`FoldScheme`)
- Datenstruktur: `{ id: "F16-7", name, pages, grid: (cols, rows), folds: Vec<Fold{ axis: V|H, at: Fraction|Absolute, direction: Over|Under, which: First|Second }>, panels: Vec<PanelWidthRule>, spine_fold_index, jdf_name }`.
- Seitenposition/-orientierung wird **nicht hartkodiert**, sondern per **Falzsimulation** berechnet (5.3) und gegen den JDF-Katalog (F2-1 … F64-x) als Testorakel geprüft.
- Benutzerdefinierte Schemata (Wickelfalz, Leporello, Altarfalz, Mischfalz) per Falzfolgen-Editor; Speicherung in Bibliothek.

## 4.6 Marken
```rust
struct MarkInstance { id, def: MarkDefRef /*Bibliothek|inline*/, enabled: bool, overrides: serde_json::Map }
struct MarkDef { id, name, kind: MarkKind, anchor: MarkAnchor, repeat: RepeatRule, visibility: Visibility,
                 rotation: Rotation, rotation_back: Option<Rotation> /*abweichende Drehung auf der Rückseite*/,
                 shift: Option<MarkShift> /*Versatz {x, y} als Ausdruck über sheet.index und signature.index*/,
                 stacking: BelowContent|AboveContent, color: MarkColor, layer: Option<String> /*OCG-Name*/,
                 knockout: Option<Length> /*Freistellrand*/,
                 overprint: bool /*Überdrucken per ExtGState (6.4)*/ }
enum MarkKind {
  // Schnitt & Falz
  Crop{length, offset, width}, Bleed{..}, Fold{dash, length}, Collating{w,h,step,text},
  // Passer & Kontrolle
  Registration{style: MarkDefRef /*Form aus der Bibliothek*/, size}, CenterMark, SideLay, Gripper,
  ColorBar{patches: PatchSource /*Prozess+Sonderfarben aus Analyse|Liste*/, patch_size, tint_steps,
           gray_balance: bool /*Graubalken: Grauflächen aus C, M und Y neben Schwarz-Tonwerten*/},
  // Beschriftung & Daten
  Text{template: String, font, size, align, box: Option<Size>, wrap: bool, fit: None|Shrink}
       /*Sonderzeichen und Symbole über Unicode und Symbolschriften (Ersatzschrift-Kette 6.4)*/,
  Numbering{start, end: Option<i64>, step /*negativ = absteigend*/, digits, prefix, suffix},
  Barcode{symbology: Symbology /*lineare, gestapelte, 2D- und Postcodes, z. B. Code128, EAN13, DataMatrix, QR*/,
          data: String /*Template*/, size, quiet_zone},
  // Grafik
  Shape{geom: Line|Rect|Ellipse, stroke, fill} /*Rect auch mit Länge relativ zur Bogenkante (Streifen)*/,
  Image{path, back: Same|Mirrored}, PdfMark{source, page, back: Same|Mirrored},
  // Schneidesysteme
  CutterRegistration{profile: ProfileRef /*Bibliothek: Duplo, Kongsberg, Mimaki, Summa OPOS, Zünd, generisch*/, ..} }
enum MarkAnchor { Sheet(Anchor9, offset), Plate(..), PrintableArea(..), LayoutBlock(..), Slot(Anchor9|CornerEach, offset),
                  SignatureSpine(..), FoldLine(..), CutLine(..) }
enum MarkColor { Registration /*Separation /All*/, Process{c,m,y,k}, Spot{name, alt_cmyk}, PerSeparation /*Farbbalken*/, White }
```
**Variablen in Text/Barcode-Templates:** `{job.name} {job.number} {customer} {part.name} {sheet.index} {sheet.count} {side} {surface} {signature.index} {signature.count} {pages.first} {pages.last} {slot.page} {slot.label} {date:%Y-%m-%d} {time} {user} {press.name} {paper.name} {paper.weight} {colors} {file.name} {counter}` – Auflösung in der Engine mit `RenderContext`. `{sheet.index}` und `{signature.index}` zählen je Teil fortlaufend über alle Bögen des Teils.
**`RepeatRule`:** einmal je Bogen · je Bogenseite · je Nutzen · je Falzbogen · je Schnitt- oder Falzlinie · entlang einer Kante im Abstand x (Ösenmarken im Großformat, 1.x).

## 4.7 Bibliothek (Presets) – separat vom Job
| Typ | Inhalt | Speicherort |
|---|---|---|
| Press | Name, Hersteller, Typ (Offset/Digital/Großformat), min/max Bogen, Plattenformat, Greiferrand, Plattenbezug, Nicht-druckbare Ränder, Perfektor ja/nein, Farbwerke, Farbzonen (Anzahl, Breite), Duplex-Passerkorrektur, Duplex-Wendeart (lange/kurze Kante), Kosten (Rüsten je Form, je Platte, je Druck/Klick), Zuschuss (fix + Prozent) | `library/presses/*.json` |
| Paper | Name, Format, Laufrichtung, g/m², Dicke µm oder Volumen (für Creep/Rücken), Art (gestrichen/ungestrichen), Preis/1000 Bogen (optional) | `library/papers/*.json` |
| SheetSize | Benannte Bogenformate | `library/sheets/*.json` |
| FoldScheme | s. 4.5 | `library/folds/*.json` |
| MarkDef/MarkSet | Marken & Markensätze, Formvorlagen (u. a. Kreuz, Kreis, Stern, Streifen über die volle Bogenbreite oder -höhe), Passermarken-Profile der Schneidesysteme | `library/marks/*.json` |
| Template | Job ohne Quellen + **Parameter** (`{name, label, type, default, min, max, choices, bindings}`) + **Eingangszuordnung** + Schalter `auto_layout` | `library/templates/*.spork-template` |
| OutputProfile | PDF/JDF/Schnittdaten-Einstellungen | `library/output/*.json` |
- Drei Ebenen: **Eingebaut** (read-only, mit App ausgeliefert) → **Team** (zusätzliche Ordner, z. B. Netzlaufwerk, optional read-only) → **Benutzer**. Gleiche ID überschreibt in dieser Reihenfolge; „Duplizieren zum Bearbeiten“.
- Ein Job bettet beim Speichern **Snapshots** der benutzten Presets ein (`overrides`), damit er auf anderen Rechnern identisch rechnet. Beim Öffnen: „Preset X hat sich in der Bibliothek geändert – übernehmen?“
- **Vorlagen-Parameter:** Jedes Inspector-Feld lässt sich über sein Kontextmenü „Als Vorlagenparameter freigeben“. Ein Parameter ist an ein oder mehrere Felder gebunden (`bindings`); beim Anwenden werden die Werte dorthin geschrieben. Vorrang der Werte: CLI `--set` > Sidecar-Datei > Dateinamen-Variablen > Default der Vorlage.
- **Eingangszuordnung (`InputMapping`):** Regeln, die beim Anwenden (Schnellstart, CLI, Hotfolder) Dateien und Seiten auf Teile verteilen:
  - nach Datei-Muster (`*_cover.pdf` → Umschlag),
  - nach Seitenbereich (`1-2, (n-1)-n` → Umschlag, Rest → Inhalt),
  - nach Seitenformat.
  Seitenbereiche folgen der Syntax des Bereichsausdrucks (Kap. 02 Bereich B; `AssignRule::PageRange`, 4.4): `n` = letzte Seite, Rechenausdrücke mit Minus in Klammern, Bereiche mit `-`, Listen mit `,`, dazu `gerade`/`ungerade` und jede k-te Seite. Ohne Regel geht alles in den ersten Teil. Layouts speichern Regeln (Generator und Zuordnung), keine Seitennummern; die Engine berechnet die Belegung für jede Seitenzahl neu (5.1). Mit `auto_layout` wählt die Auto-Planung (5.14) Bogen und Schema selbst, innerhalb der Grenzen der Vorlage.
- **Team-Ordner:** eine Datei je Asset, atomar geschrieben. Hat sich die Datei seit dem Laden geändert, wird nicht überschrieben, sondern „als Kopie speichern“ angeboten. Jedes Asset trägt `schema_version`; die IDs eingebauter Assets bleiben über Versionen stabil.

## 4.8 Berechnetes Ergebnis (`ImposedJob`, nie gespeichert)
```rust
struct ImposedJob { sheets: Vec<ImposedSheet>, issues: Vec<Issue>, stats: JobStats, signature_plan: Vec<SigInfo> }
struct ImposedSheet { id, layout, part, index_in_part, copies: u64, work_style, paper_rect, plate_rect?,
                      printable_rect, front: Surface, back: Option<Surface> /*None bei Umschlagen: gleiche Form*/ }
struct Surface { placements: Vec<Placement>, marks: Vec<MarkGeom>, cut_lines: Vec<Line>, fold_lines: Vec<FoldLine>,
                 labels: Vec<Label> /*Seitenzahlen für Ausschießmuster*/ }
struct Placement { slot_id, logical_page: Option<PageId>, source: Option<(SourceId,u32)>, folio: Option<u32>,
                   trim_rect: Rect /*auf Bogen*/, clip: Path /*Trim+Bleed, ggf. an Stegmitte gekappt*/,
                   ctm: Transform /*Quellseiten-Raum → Bogen*/, generated_bleed: Option<BleedGen>,
                   creep_shift: (f64,f64), is_override: bool }
enum MarkGeom { Path{d, stroke, fill, color}, Text{runs, font, size, color, ctm}, Barcode{modules → Path}, Form{source, ctm, clip} }
struct Issue { severity: Error|Warning|Info, code: &'static str /*z. B. "W_BLEED_MISSING"*/, args, location: IssueLoc }
struct JobStats { sheets, plates, sides, utilization: f64, waste_area, cuts: u32, blank_pages, signatures }
```
**Bei Bedarf berechnet:** Die Engine liefert zuerst einen `ImposePlan` (Bogenzahl, Struktur, Statistik) und rechnet einzelne Bögen erst auf Anfrage (`plan.sheet(i)`). Normale Aufträge werden vollständig berechnet und gecacht. Bei variablen Daten mit 100.000 und mehr Datensätzen wird gestreamt: Vorschau und Export halten nie alle Bögen im Speicher. Jeder `ImposedSheet` trägt zusätzlich `yield_per_sheet` (Ergiebigkeit) und `run_length` (Druckauflage inklusive Zuschuss).

## 4.9 Session, Befehle, Undo/Redo (`spork-session`)
- **Snapshot-Undo:** `Job` ist klein (KB–MB) → jede Aktion erzeugt einen neuen Job-Snapshot (`Arc<Job>`, strukturelles Teilen über `Arc` in Vec-Elementen). Undo = Snapshot zurück. Einfach, robust, kein inverses Befehlsdenken.
- **Befehle** (`enum Command`) + generisches `SetProperty { target: EntityPath, path: JsonPointer, value }` für Inspector-Edits (verhindert Befehlsexplosion; Validierung gegen Domänenregeln).
- **Transaktionen:** `begin_tx(label)` / `commit_tx` / `cancel_tx` für Ziehen im Canvas und an Zahlfeldern → genau ein Undo-Schritt pro Geste; Live-Vorschau während der Geste ohne Verlaufseintrag.
- **Verlauf-Panel:** Liste mit Labels („Bundsteg auf 6 mm“), Klick = zu diesem Stand springen. Der Verlauf ist linear: Wer nach einem Rücksprung weiterarbeitet, verwirft die späteren Schritte (kein Undo-Baum in 1.0).
- **Inkrementelle Neuberechnung:** Engine-Cache je Layout, Key = blake3 über (Layout, betroffene Seiten-Metadaten, Presets). Nur geänderte Layouts werden neu gerechnet.
- **Multi-Dokument:** Session hält mehrere offene Jobs (Tabs), je eigener Verlauf.
- **Ansichtszustand:** Auswahl, aktiver Bogen und aktives Werkzeug liegen als nicht undo-barer `ViewState` in der Session, nicht im Job und nicht im einzelnen Fenster. So bleiben mehrere Fenster, Struktur-Panel und Canvas synchron. Viewport und Panel-Zustände je Auftrag liegen im App-Datenordner (`workspace-state/<job-id>.json`), nicht in der `.spork`.
- **Werte des letzten Schritts:** Befehle tragen ein Parameterschema (dasselbe wie in Job-JSON und CLI). Der jüngste Eintrag im Verlauf-Panel zeigt diese Werte als Felder. Eine Änderung ersetzt den Schritt durch denselben Befehl mit den neuen Werten; das Ganze bleibt ein Undo-Schritt.
- **Speichergrenze:** Der Verlauf ist nach Speicher begrenzt (Standard 256 MB je Auftrag); eine Höchstzahl an Schritten ist einstellbar. Listen sind persistente Vektoren (`imbl`), damit auch 5.000-Seiten-Aufträge billig bleiben.
- **Sperre:** Lock-Datei neben der `.spork`. Ein zweites Öffnen bietet „schreibgeschützt“ oder „Kopie“ an; eine von außen geänderte Jobdatei wird erkannt.
- **Geheimnisse:** PDF-Passwörter stehen nie in der `.spork`. Interaktiv liegen sie im Schlüsselbund des Betriebssystems (`keyring`) oder gelten nur für die Sitzung; im Hotfolder steht nur der Name einer Umgebungsvariablen.

## 4.10 Dateiformate
| Datei | Format | Zweck |
|---|---|---|
| `*.spork` | UTF-8 JSON, stabile Schlüsselreihenfolge, 2-Space-Einrückung | Jobdatei (diff-/git-freundlich) |
| `*.sporkpack` | ZIP: `job.spork` + `sources/` + `library/` + `manifest.json` (Hashes) | Paket zur Übergabe/Archivierung (Auftrag, Quellen und Presets in einer Datei) |
| `*.spork-template` | JSON (Teil-Job + Parameter + Vorschaubild PNG base64) | Vorlage |
| `hotfolders.toml` | TOML | Hotfolder-Konfiguration |
| `settings.json` | JSON | Benutzereinstellungen |
| `keymap.json` | JSON | Tastenbelegung |
| `workspaces/*.json` | JSON (Dock-Layout + Metadaten) | Arbeitsbereiche |
| `*.spork-settings` | ZIP: `settings.json` + `keymap.json` + `workspaces/` + Benutzer-Bibliothek | Einstellungen sichern und wiederherstellen, auch auf einem anderen Rechner |
- **Relink:** Fehlende Quelle → Suche relativ, dann absolut, dann gleicher Dateiname im Jobordner, dann Dialog „Neu verknüpfen“ (Hash-Abweichung → Warnung + Seitenzahl-Vergleich).
- **Quellen ersetzen** (neue Kundenversion): Der Ersetzen-Befehl erhält Layouts und Seitenzuordnung; Seitenanzahl-Differenz → Dialog mit Optionen (anhängen/abschneiden/Vakat).
- **Dateiüberwachung:** Geänderte Quell-PDF auf Platte → Banner „Quelle wurde geändert – neu laden?“ (optional automatisch).
