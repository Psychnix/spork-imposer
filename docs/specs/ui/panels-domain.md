# Spec: Fach-Panels und Arbeitsbereiche Marken, Falzen, Ausgabe (M10)

> M6b, geschrieben von Opus; Block B setzt danach um. Grundlagen: Plan 7.3, 7.4, 7.6, 02 (Funktions-Checkliste); Specs `../engine-marken.md`, `../vdp.md`, `../engine-geometrie.md` 7c, `../engine-planung.md`, `../engine-passer.md`, `../exporte.md`, `../cli.md`, `../session-rpc.md`. Gemeinsame Regeln: `README.md`. Befehle: `commands.md`. Feldkomponenten: `shell.md` 12. Eigenschaftspfade, Herkunftssymbole: `panels-core.md` 1.2 und 5.2.

## 1. Rahmen
### 1.1 Panels
| `PanelId` | Titel | Abschnitt |
|---|---|---|
| `marks` | Marken | 2 |
| `variable_data` | Variable Daten | 3 |
| `fold_editor` | Falzschema-Editor | 4 |
| `fold_3d` | 3D-Falzvorschau | 5 |
| `signature_plan` | Signaturplan | 6 |
| `creep` | Bundzuwachs | 7 |
| `gang` | Sammelform | 8 |
| `tiling` | Kacheln | 9 |
| `cut_plan` | Schnittplan | 10 |
| `output`, `output_preview` | Ausgabe, Ausgabevorschau | 11 |
| `stats` | Statistik & Kosten | 12 |
| `registration` | Duplex-Passerkorrektur | 13 |
| `separations` | Separationen | 14 |
- **Code:** `app/src/panels/<panel_id>/`.
- **Texte:**
  - `panels.ftl` als `panel-<id>-…` (`panel-variable_data-title`);
  - Felder in `inspector.ftl` als `field-<entity>-<pointer>` (`field-mark-anchor-offset-x`, `field-job-output-file_name`);
  - Befehle als `cmd-…`.
- **Panel-eigene Aktionen** heißen `panel.<id>.<aktion>`. Sie stehen in der Befehlsregistry mit `palette: true` und in keinem Menü. So finden Befehlspalette und Tests sie.

### 1.2 Schreibweise
- **Pfade:** Eigenschaftspfade nach `panels-core.md` 1.2. „Layout `/x`“ meint `EntityPath::Layout { id: active_layout }`, „Marke `/x`“ meint `EntityPath::Mark { layout, id }`.
- **Werte:**
  - Aufzählungswerte in der JSON-Schreibweise des Schemas (`pdf_x4`, `work_and_turn`).
  - Längen als Text mit Einheit (`"3mm"`).
- **Zustände** nach README 3.2. Ein Panel nennt nur Abweichungen und eigene Zustände.
- **Snapshots** nach README 3.6. Sie stehen gesammelt in 16.2.

### 1.3 Verlaufstexte
- Grundregel (README 3.3): Eine Aktion mit einem Befehl sendet nur `dispatch` und bekommt den Text des Befehls.
- **Ausnahme:** Schreibt eine Aktion ein Objekt oder eine Liste mit einem `set_property`, wäre der Standardtext unlesbar („overrides auf {…} gesetzt“). Sie sendet dann `begin_tx` mit dem hier genannten Text, den Befehl und `commit_tx`; ziehende Eingaben nutzen dieselbe Transaktion.
- Neue Texte (`session.ftl` DE/EN, `LABEL_KEYS`): `history-edit-mark { name }`, `history-reorder-marks`, `history-add-marks { count }`, `history-detach-mark { name }`, `history-link-mark { name }`, `history-unpack-mark-set { name }`, `history-remove-mark-set { name }`, `history-edit-fold-scheme { name }`, `history-edit-signature-plan`, `history-edit-creep`, `history-edit-gang-items`, `history-add-gang-product { name }`, `history-apply-output-profile { name }`, `history-apply-registration`.

### 1.4 Lücken
Diese Anfragen gehören zu `commands.md` 14 und tragen die Nummern `PD…`. PD1 und `/data` als `set_property`-Ziel sind schon in M6b erledigt (`../session-rpc.md` 4.2); die übrigen fehlen noch.
- **Session-Anteile** baut Block B mit Tests.
- **Engine- und Modellanteile** (Spalte „Engine“) entstehen nicht in Block B. Sie stehen in `../engine-backlog.md` und werden vor dem Panel umgesetzt: von Opus oder als Opus-Eskalation (10.5).
- **Solange ein Punkt fehlt:** Die Stelle zeigt „–“ oder ist ausgegraut, mit Tooltip `ui-not-available` (wie `panels-core.md` 1.3). Es gibt keinen Ersatzweg.

| Nr. | Anfrage oder Änderung | Zweck | Engine |
|---|---|---|---|
| PD1 (erledigt in M6b) | `set_property` Job `/overrides/<art>/<id>`, Wert = Asset ohne Art-Hülle (z. B. ein `FoldScheme`) oder `null`. Arten: `presses`, `papers`, `sheet_formats`, `fold_schemes`, `mark_defs`, `mark_sets`, `output_profiles` | Kopie eines Presets im Auftrag bearbeiten (4.4) | – |
| PD2 | `fold_simulation { scheme, spine }` → `{ layout: FoldLayout, steps: [FoldStep] }`; bei Fehler `fold-invalid` mit `FoldError` | Planobogen, Animation, 3D (4, 5) | Zwischenstände je Falzschritt (5.2) |
| PD3 (erledigt in M10a) | Ausschnitt `output_files { dir? }` → `[{ name, content, layout?, sheets, pages, exists }]` aus `output::plan_output` und `output::file_name`; `exists` nur mit `dir` | Dateiliste (11.3) | – |
| PD4 | Aufgabe `check_records { doc }`. Ergebnis je Feld: kürzeste und längste Länge, leere und ungültige Werte. Je variabler Barcode-Marke: die Datensätze mit nicht kodierbarem Inhalt | Datensatzprüfung G07 (3.4) | Vorlagen je Datensatz auswerten |
| PD5 | `locate_record { doc, layout, record }` → `{ sheet, side, slot, piece }` oder `none` | Datensatz-Navigator (3.4) | Datensatz → Nutzen |
| PD6 (erledigt in M10a) | Aufgabe `export_registration_test { doc, layout, file }`; CLI `spork export-data <job> --registration-test --layout <id> -o <datei>` | Passer-Testbogen (13) | – (`registration::test_sheet` vorhanden) |
| PD7 (erledigt in M10a) | `calibrate_registration { doc, layout, readings }` → `{ offset, residual }`; Fehler `too-few-readings`, `degenerate` | Korrektur berechnen (13) | – (`registration::calibrate` vorhanden) |
| PD8 | Ausschnitt `costs` → je Layout `SuggestFigures` und Kosten nach dem Kostenmodell, mit Kostengrundlage | Kosten (12) | Kennzahlen eines vorhandenen Layouts |
| PD9 | `creep_details { doc, layout }` → je Sammeleinheit Tiefen, Blattdicke, Betrag je Tiefe, Verschiebung je Blatt. `creep_calibrate { doc, layout, measured }` → `{ factor }` | Bundzuwachs (7) | Tiefen ausgeben (`creep::calibrate` vorhanden) |
| PD10 (erledigt in M10a) | `export` bekommt `on_conflict?`; gilt für diesen Lauf statt `job.output.on_conflict` | Rückfrage „fragen“ (11.4) | – |
| PD11 (erledigt in M10a) | Einstellung `open_after_export` (Programmpfad oder leer) | „Nach Export öffnen mit“ (11.3) | – |
| PD12 | `ExportSettings` um CIP3 PPF, Schnittdaten CSV, Schnittplan-PDF und XJDF-Paket erweitern; `spork impose` schreibt sie mit | alle Dateien aus einem Auftragsstand (U9) | Modell, CLI |
| PD13 | Ausgabelage mit freiem Winkel (I06) | Ausgabelage (11.3) | Modell, Komposition |
| PD14 | Zeile, Spalte, Bezeichnung und Größe jeder Kachel im Ausschnitt (`SheetSummary` oder `sheet`); heute nur intern in der Engine (Backlog E18) | Übersicht der Kacheln mit „A1“ und Größe (9.3) | Engine, Session |

## 2. Marken-Liste und Marken-Editor
### 2.1 Zweck
Die Marken des aktiven Layouts und die Markensätze des Auftrags zeigen, ordnen, ein- und ausschalten und im Inspector (Kontext Marke) bearbeiten.

### 2.2 Daten
- **Ausschnitte:** `layout { id: active_layout }` (Instanzen in Reihenfolge; neu nach `job_changed`), `job` (`mark_sets`, `overrides.mark_defs`), `sheet { layout, index }` des aktiven Bogens (`PlacedMark` mit `origin`, `bounds`, `variable`) und `issues` (Ort `Mark { layout, id }`); die beiden letzten neu nach `imposed_changed`.
- **Assets:** `get_asset` je referenzierter Marke und je Markensatz; Cache je Asset-ID, geleert nach `library_changed`.
- **Wirksame Definition:** Bibliotheksmarke = Kopie im Auftrag (`job.overrides.mark_defs`), sonst Asset, darauf `overrides` als JSON-Merge-Patch (RFC 7386); Inline-Marke = `def.def`. Die App rechnet mit `spork_canvas::gesture::effective_def` (neu, neben `effective_anchor`, gleicher Merge wie die Engine).

### 2.3 Aufbau
#### 2.3.1 Liste
1. **Kopfzeile:** Layoutname; „Marke hinzufügen ▾“ (`marks.add.<art>`, Gruppen nach 7.7), „Markensatz anwenden ▾“ (`marks.apply_set`), „Markensatz speichern…“ (`marks.save_set`).
2. **Markensätze** (nur wenn `job.mark_sets` nicht leer): je Satz eine aufklappbare Zeile (`⬡`, Name, Zahl der Marken); die Kinder sind die Marken des Satzes, nur lesbar, gültig für alle Layouts.
3. **Über dem Seiteninhalt** und 4. **Unter dem Seiteninhalt:** die Instanzen aus `layout.marks` mit wirksamem `stacking` = `above` bzw. `below`, in Listenreihenfolge. Gezeichnet wird nach `../engine-marken.md` 1: Gruppe „unter“, Inhalt, Gruppe „über“; in jeder Gruppe zuerst die Satzmarken.
5. **Zeile:** Kontrollkästchen „eingeschaltet“, Symbol der Art (16 px), wirksamer Name, Herkunft (`⬡` Bibliothek, nichts bei Inline), `✎` bei nicht leerem `overrides`, `⚠ n`, Kennzeichen „variabel“, wenn eine Platzierung des Bogens `variable` ist.
- **Auswahl:** dieselbe wie in Canvas und Inspector (`update_view select { items: [Mark], mode }`); `Strg` schaltet um, `Umschalt` wählt einen Bereich.

#### 2.3.2 Inspector, Kontext Marke
- Die Sektionen stehen von oben nach unten; „Erweitert“ ist eingeklappt.
- Pfade ohne den Zusatz „Instanz“ gelten relativ zur wirksamen Definition. Geschrieben wird nach 2.4.2.
- Unter jedem Feld stehen die Meldungen dazu. Zuordnung nach `panels-core.md` 5.2.

| Sektion | Feld | Pfad | Komponente |
|---|---|---|---|
| Kopf | Name | `name` | Textfeld |
| | Art | `kind.kind` | nur Anzeige |
| | eingeschaltet | Instanz `/enabled` | Schalter |
| | Herkunft | Instanz `/def` | „⬡ <Asset-ID>“ oder „inline“ |
| Lage | Bezug | `anchor.kind`: `sheet`, `plate`, `printable_area`, `layout_block`, `slot`, `signature_spine`, `fold_line`, `cut_line` | Auswahl |
| | Ankerpunkt | `anchor.anchor` (Flächen); `anchor.at` (Nutzen: `point` mit Ankerpunkt oder `corner_each`) | `Anchor9`; bei Nutzen zusätzlich „jede Ecke“ |
| | Versatz x, y | `anchor.offset.x`, `.y` | `NumberField` |
| | Wiederholung | `repeat` (`along_edge` mit `edge`, `spacing`) | Auswahl der erlaubten Regeln |
| | Drehung | `rotation` | `Segmented` 0/90/180/270 und „frei“ mit Gradfeld |
| | Rückseite abweichend | `rotation_back` | Schalter und Drehung |
| Inhalt | je Art (2.3.3) | `kind.*` | |
| Farbe | Farbe | `color` | `ColorField`; „je Auszug“ nur beim Farbkontrollstreifen |
| | Überdrucken | `overprint` | Schalter |
| Sichtbarkeit | Seiten | `visibility.sides` | `Segmented` |
| | Bögen | `visibility.sheets` | `Segmented`: alle, erster, letzter |
| | Teile | `visibility.parts` | Mehrfachauswahl; leer = alle |
| | Bedingung | `visibility.condition` | `ExpressionField` (2.3.4) |
| Erweitert | Verschiebung x, y | `shift.x`, `shift.y` | `ExpressionField`, Ergebnis Länge |
| | Ebene | `layer` | Textfeld; leer = Ebene aus `output.marks_layer` |
| | Lage zum Inhalt | `stacking` | `Segmented` über/unter |
| | Freistellrand | `knockout` | `NumberField`; leer = keiner |
| | Stück | Instanz `/piece` | ganze Zahl ≥ 1 |

- **Versatz:** Hilfetext mit der Richtung nach `../engine-marken.md` 2 (Flächen nach innen, Ecken je Nutzen nach außen, Rücken zum Fuß bzw. nach rechts, Linien von der Linie weg).
- **Wiederholung:** nur die Regeln nach `../engine-marken.md` 3; ein neuer Bezug setzt die erste erlaubte.
- **Verschiebung:** Platzhalter `3mm * (signature.index - 1)`. **Stück:** nur bei VDP-Layouts oder mehreren Stücken je Nutzen (`../vdp.md` 4).

#### 2.3.3 Felder je Art (`kind.*`)
| Art | Felder |
|---|---|
| `crop`, `bleed` | `length`, `offset`, `width` |
| `fold` | `length`, `width`, `dash` (leer = durchgezogen) |
| `collating` | `w`, `h`, `step`, `text` (Vorlage, optional) |
| `registration` | `style` (`cross_circle`, `cross`, `circle`, `star`, als Pictogramme), `size` |
| `center_mark`, `side_lay`, `gripper` | `size` |
| `color_bar` | `patches` (`from_analysis` oder Farbliste), `patch_size`, `tint_steps` (Eingabe „25; 50; 75“), `gray_balance` |
| `text` | `template`, `font`, `size`, `align`, `frame` (optional), `wrap`, `fit` (`none`, `shrink`) |
| `numbering` | `start`, `end` (optional), `step` (negativ = absteigend), `digits` (0 = nach Bedarf), `prefix`, `suffix`, `font`, `size`; Vorschau der ersten drei Nummern |
| `barcode` | `symbology` (Liste; `other` mit Zint-Nummer), `data` (Vorlage), `size`, `quiet_zone` |
| `shape` | `geom` (`line` mit Endpunkt, `rect` oder `ellipse` mit Größe, `strip` mit Kante und Dicke), `stroke` (leer = ohne Kontur), `fill` |
| `image` | `path` (Datei wählen, Anzeige relativ zur Auftragsdatei), `back` (`same`, `mirrored`) |
| `pdf_mark` | `source`, `page` (ab 1), `back` |
| `cutter_registration` | `profile`: Auswahl aus den Markensätzen `markset.cutter.*`, mit Anzeigename |

**Schriftwahl** (`font`):
- Die Liste zeigt erst die mitgelieferten Schriften, dann die Systemschriften.
- Fehlt eine Schrift, nennt ein Hinweis die Ersatzschrift.

#### 2.3.4 Vorlagen- und Ausdrucksfelder
- `template`, `data`, `text` sind `TemplateField`; `condition`, `shift` sind `ExpressionField` (`shell.md` 12). `{` bzw. der Anfang eines Namens öffnet die Liste; jeder Eintrag hat eine Beschreibung (`expr-var-<name>`).
- **Inhalt der Liste:** alle Variablen nach `../engine-marken.md` 6 (Auftrag, Bogen, Nutzen, Daten, Kacheln, Allgemein), dabei `data.<Feld>` je Feld der geöffneten Datenquelle; die Funktionen und Schlüsselwörter von `spork-expr` (`abs` … `str`, `and`, `or`, `not`, in Vorlagen `{if …}{else}{end}` und Formate wie `{date:%d.%m.%Y}`).
- `slot.*`, `counter`, `data.*`, `record*` gelten nur bei Nutzen-Ankern; sonst ausgegraut mit Grund im Tooltip.
- **Prüfung** beim Tippen mit dem Parser von `spork-expr` (reine Rust-Crate). Ungültig: rote Kante, Fehlertext unter dem Feld, nichts wird gesendet, die Vorschau bleibt beim letzten gültigen Wert; `Esc` verwirft (7.6, U3).
- **Vorschau** unter `text`-, `barcode`-, `numbering`-Feldern: der Inhalt des ersten Vorkommens auf dem aktiven Bogen aus der Sheet-Antwort; die App wertet nicht selbst aus.

### 2.4 Aktionen und Vorgaben je Markenart
#### 2.4.1 Vorgaben je Markenart (`marks.add.<art>`)
Neue Instanz: neue ID (UUID v7), `enabled: true`, `overrides: {}`, `piece: 1`. Arten mit eingebauter Marke verweisen darauf (`def: { kind: library, id }`), die übrigen bekommen eine Inline-Definition. `image` und `pdf` öffnen zuerst den Systemdialog; bei Abbruch entsteht nichts.

| Art | Definition |
|---|---|
| `crop` | `mark.crop` |
| `bleed` | `mark.bleed` |
| `fold` | `mark.fold` |
| `collating` | `mark.collating` |
| `registration` | zwei Instanzen, `mark.registration-left` und `mark.registration-right`, in einer Transaktion (`history-add-marks`) |
| `center` | `mark.center` |
| `side_lay` | `mark.side-lay` |
| `gripper` | `mark.gripper` |
| `color_bar` | `mark.color-bar` |
| `sheet_info` | `mark.info-text` |
| übrige | inline, siehe unten |

**Inline-Vorgaben.** Gemeinsam: `id` = `inline.<art>`, `name` = Fluent `mark-kind-<art>`, `visibility` beide Seiten, alle Bögen, alle Teile, ohne Bedingung; `rotation` 0, `overprint` false, `stacking` above, `repeat` per_side (bei Nutzen-Anker per_slot). Je Art:

```
text       kind {kind:text, template:"{job.name}", font:"Inter", size:"8pt", align:left, wrap:false, fit:none}
           anchor printable_area top_left, offset 5mm/5mm; color registration
numbering  kind {kind:numbering, start:1, step:1, digits:4, prefix:"", suffix:"", font:"Inter", size:"10pt"}
           anchor slot point top_right, offset 3mm/3mm; repeat per_slot; color process k=1
barcode    kind {kind:barcode, symbology:qr, data:"{job.number}", size:15mm×15mm, quiet_zone:"1mm"}
           anchor printable_area bottom_right, offset 5mm/5mm; color process k=1
shape      kind {kind:shape, geom:{kind:rect, size:10mm×10mm}, stroke:"0.25pt", fill:false}
           anchor printable_area center, offset 0/0; color registration
image      kind {kind:image, path:<Datei>, back:same}
           anchor printable_area top_right, offset 5mm/5mm; color registration
pdf        kind {kind:pdf_mark, source:<Datei>, page:1, back:same}; anchor wie image
cutter_registration
           kind {kind:cutter_registration, profile:"markset.cutter.generic"}
           anchor sheet center, offset 0/0; color registration
```
Umsetzung als `spork_session::defaults::mark(kind)` (`commands.md` L6); die JSON-Form folgt `schema/job.schema.json`. Test `defaults_mark_valid`: jede Vorgabe besteht die Schemaprüfung und ergibt mit `booklet-saddle-16` eine Marke ohne Fehler-Meldung.

#### 2.4.2 Änderungen schreiben
- **Bibliotheksmarke:** Ein Feld sendet `set_property` Marke `/overrides` mit dem ganzen neuen Patch (alter Patch, darin der geänderte Pfad), Verlaufstext `history-edit-mark`. Wechselt ein getaggtes Objekt die Variante (Bezug, Farbart, Geometrie, Wiederholung), schreibt der Patch das ganze Objekt und setzt Schlüssel der alten Variante, die die neue nicht hat, auf `null`. Listen (`tint_steps`, `parts`, Farbliste) werden ganz ersetzt.
- **Zurücksetzen (`✎`,** 24 × 24 px, Name „Auf Bibliothek zurücksetzen“): Schlüssel und leer gewordene Elternobjekte aus dem Patch entfernen, dann `set_property` `/overrides`.
- **Inline-Marke:** `set_property` Marke `/def/def/<pointer>`, `history-edit-mark`; kein `✎`.
- **Lage zum Inhalt** (`marks.stacking.above` / `.below`): Bibliotheksmarke über `/overrides`, Inline-Marke über `/def/def/stacking`.
- **Ziehen im Canvas:** Canvas-Kern (`history-move-mark`, `../canvas.md` 8).

#### 2.4.3 Weitere Aktionen
| Aktion | Auslöser | Aufruf | Verlaufstext |
|---|---|---|---|
| ein/aus | Kontrollkästchen, `Leertaste` | `set_property` Marke `/enabled` | Standard |
| `panel.marks.move_up` / `.move_down` | `Alt+↑/↓`, Ziehen in der Gruppe | `set_property` Layout `/marks` mit der umgestellten Liste derselben Instanzen | `history-reorder-marks` |
| in die andere Gruppe ziehen | Ziehen | eine Transaktion: Lage zum Inhalt (2.4.2), dann `/marks` | `history-reorder-marks` |
| `edit.duplicate`, `edit.delete` | Kontextmenü, `Strg+D`, `Entf` | `commands.md` 4 | dort |
| `panel.marks.detach` („Von Bibliothek lösen“) | Kontextmenü, Inspector-Kopf | `/def` = `{ kind: inline, def: <wirksame Definition> }`, dann `/overrides` = `{}` | `history-detach-mark` |
| `panel.marks.save_to_library` | Kontextmenü | Seite im rechten Dock: ID (Vorschlag `user.mark.<name>`), Name, Ebene → `save_asset { asset: mark_def, layer }`. Danach Toast „Marke auf die Bibliotheksmarke umstellen?“; „Umstellen“ setzt `/def` = `{ kind: library, id }` und `/overrides` = `{}` | `history-link-mark` |
| `panel.marks.show_in_canvas` | Doppelklick | `update_view show` auf den aktiven Bogen, wenn er die Marke trägt, sonst auf den ersten Bogen des Layouts, der sie platziert (Marken mit Bogenfilter oder Teilen); Viewport auf `PlacedMark.bounds`, auch aus Übersicht und Leser (Wechsel in die Bogenansicht) | – |
| `panel.marks.remove_set` | Kontextmenü am Satz | `set_property` Job `/mark_sets` ohne den Satz | `history-remove-mark-set` |
| `panel.marks.unpack_set` („In Layouts übernehmen“) | Kontextmenü am Satz | je Layout `add_mark` je Marke des Satzes (Bibliotheksverweis, neue ID, Reihenfolge des Satzes, vor den eigenen Marken); dann `/mark_sets` ohne den Satz. Die Ausgabe bleibt gleich: Die Engine zeichnet die Marken der Sätze in der Reihenfolge des Auftrags und alle vor den Marken eines Layouts; deshalb werden die im Auftrag folgenden Sätze in derselben Transaktion mit aufgelöst (ihre Marken folgen in Auftragsreihenfolge), und der Eintrag nennt sie vorher im Tooltip | `history-unpack-mark-set` |
| `marks.save_set` | Kopfzeile | nach `commands.md` 8. Bibliotheksmarken mit Patch werden als Inline-Definition mit Patch gespeichert, damit der Satz dasselbe zeichnet | – |

### 2.5 Zustände
- **Kein aktives Layout:** „Kein Layout gewählt“. **Leer:** „Noch keine Marken. Markensatz anwenden oder Marke hinzufügen.“ mit beiden Schaltflächen.
- **Referenzierte Marke fehlt** (`E_PRESET_MISSING`): Zeile mit `⚠` und „Marke <id> fehlt in der Bibliothek“; der Inspector zeigt nur die Instanzfelder und „Marke entfernen“.
- **Schreibgeschützt:** kein Ziehen, Kontrollkästchen gesperrt.

### 2.6 Tastatur
| Taste | Wirkung |
|---|---|
| `↑` / `↓` | Auswahl |
| `Leertaste` | ein/aus |
| `Alt+↑/↓` | ordnen |
| `→` / `←` | Satz auf- und zuklappen |
| `Eingabe` | Fokus in den Inspector |
| `Strg+D` | duplizieren |
| `Entf` | löschen |

Fokusreihenfolge: Kopfzeile, Liste, Inspector.

### 2.7 Barrierefreiheit
- Die Liste hat die Rolle Baum; die Sätze sowie „über“ und „unter“ sind Gruppen.
- Zeilenname: „<Name>, <Art>, eingeschaltet|ausgeschaltet, <n> Meldungen[, variabel]“.
- Ordnen geht auch ohne Ziehen: `Alt+↑/↓` und das Kontextmenü.

### 2.8 Abnahmetests
1. `marks_list_groups` (`marks-custom`): Sätze oben, darunter „über“ und „unter“ in Layoutreihenfolge; `⬡` und `✎` stimmen.
2. `toggle_enabled` (`marks-custom`): `Leertaste` sendet `set_property` Marke `/enabled` = false mit `if_revision`.
3. `reorder_marks` (`marks-custom`): `Alt+↓` sendet eine Transaktion `history-reorder-marks` mit `/marks`, zwei Instanzen vertauscht.
4. `override_patch` (Bibliotheksmarke): Versatz x = 7 mm sendet `/overrides` = `{"anchor":{"offset":{"x":"7mm"}}}`; `✎` danach `/overrides` = `{}`.
5. `variant_switch_nulls_old_keys`: Bezug `printable_area` → `slot` sendet einen Patch mit `anchor.kind` = `slot`, `anchor.at` und `anchor.anchor` = `null`.
6. `inline_edit`: neue Vorlage an einer Inline-Textmarke sendet `/def/def/kind/template`.
7. `add_each_kind` (`booklet-saddle-16`): jeder Eintrag aus 2.4.1 sendet `add_mark` mit der Vorgabe; `registration` zwei Instanzen in einer Transaktion; `image` nach abgebrochenem Dialog nichts.
8. `template_autocomplete` (`vdp-tickets`): `{` bietet `data.<Feld>` der Datenquelle an; bei Flächenanker sind `slot.*` ausgegraut.
9. `invalid_expression_keeps_preview`: ungültige Bedingung sendet nichts; `Esc` stellt den alten Text her.
10. `stacking_inline`: `marks.stacking.below` an einer Inline-Marke sendet `/def/def/stacking`.
11. `unpack_set` (`booklet-saddle-16`): eine Transaktion; Bogen 1 hat danach dieselben `PlacedMark` (Vergleich zweier Sheet-Antworten der Aufnahme).
12. `missing_mark` (`issues`): Zeile mit `⚠` und Text; Inspector nur mit Instanzfeldern.

## 3. Variable Daten
### 3.1 Zweck
Datenquelle verknüpfen und einstellen, Felder und Datensätze ansehen, Datensätze im Canvas aufsuchen und prüfen (G01–G03, G05–G07).

### 3.2 Daten
- `job` (`data`, Layouts mit `variable_data`; neu nach `job_changed`); Ausschnitt `records { start, count }` nur bei geöffneter Datenquelle, sichtbarer Bereich plus eine Seite, höchstens 1.000 je Anfrage (README 3.1), neu nach `task_finished` von `open_data`.
- Ergebnis von `open_data` (`fields`, `records`); Aufgabenliste (`open_data`, `check_records` laufend); `issues` (`E_SOURCE_MISSING` an VDP-Layouts, Meldungen mit Feld `data`).

### 3.3 Aufbau
Vier Reiter; `job.data.source` öffnet Datenquelle, `.fields` Felder, `.preview` Datensätze, `.check` Prüfung.
1. **Datenquelle**
   - **Datei:** Pfad (relativ zur Auftragsdatei), Status mit Symbol und Text („geöffnet · N Datensätze · F Felder“, „nicht geöffnet“, „Fehler: <Text>“), Schaltflächen „Datei wählen…“, „Neu einlesen“, „Entfernen“.
   - **Format** (Job `/data/format`): `delimited` mit Trennzeichen (`auto`, `comma`, `semicolon`, `tab`, `pipe`), Kodierung (`auto`, `utf8`, `utf16le`, `utf16be`, `windows1252`, `iso8859_15`) und Kopfzeile; `spreadsheet` mit Tabellenblatt (leer = erstes) und Kopfzeile. Beim Wählen folgt die Art aus der Endung (`.xlsx` → `spreadsheet`, sonst `delimited` mit `auto`).
   - **Auswahl:** erster Datensatz `/data/first` (≥ 1), Anzahl `/data/count` (leer = alle).
   - **Bindung:** je Layout ein Schalter „Variable Daten“ (Layout `/variable_data`); wählbar nur bei Schneiden & Stapeln und N-up fortlaufend, nicht bei Umschlagen und Umstülpen (`../vdp.md` 3), sonst ausgegraut mit Grund.
2. **Felder:** Feldname, Wert in Datensatz 1, „verwendet in“ (Marken, deren Vorlage, Bedingung oder Verschiebung `data.<Feld>` oder `data["<Feld>"]` enthält; gesucht in den wirksamen Definitionen).
3. **Datensätze:** virtualisierte Tabelle (Spalte `record`, dann je Feld); darüber der **Datensatz-Navigator** „Datensatz [n] von N“ mit `◂ ▸`.
4. **Prüfung (G07):** „Datensätze prüfen“; je Feld kürzeste und längste Länge, leere und ungültige Werte; je variabler Barcode-Marke die Zahl nicht kodierbarer Inhalte. Jede Zahl öffnet die Liste der betroffenen Datensätze.

### 3.4 Aktionen
| Aktion | Aufruf | Verlaufstext |
|---|---|---|
| `job.data.source` | nach `commands.md` 5: `set_property` Job `/data`; ist die Änderung bestätigt, startet `open_data` | Standard |
| Format oder Auswahl ändern | `set_property` Job `/data/...`, danach `open_data` | Standard |
| `panel.variable_data.reload` | `start_task open_data { doc }` | – |
| `panel.variable_data.remove` | `set_property` Job `/data` = `null` | Standard |
| Bindung | `set_property` Layout `/variable_data` | Standard |
| `panel.variable_data.insert_field` | fügt `{data.<Feld>}` in das zuletzt fokussierte `TemplateField` ein; bei Leerzeichen im Namen `{data["<Feld>"]}` | wie das Feld |
| `panel.variable_data.add_text_mark` | `add_mark`: Inline-Text mit `{data.<Feld>}`, Bezug Nutzen Mitte, `per_slot` | `history-add-mark` |
| `panel.variable_data.goto_record` | aus Navigator, Tabellenzeile oder Prüfliste. Ablauf: `locate_record` (PD5), dann `update_view show` auf den Bogen und `update_view select` auf den Nutzen. Ohne PD5 nur die Tabellenzeile | – |
| `job.data.check` | `start_task check_records { doc }` (PD4) | – |

Jeder VDP-Bogen ist einmalig. Darum zeigen die Marken auf dem angesprungenen Bogen die Werte dieses Datensatzes.

### 3.5 Zustände
- **Keine Datenquelle:** „Keine Datenquelle. Datenquelle wählen…“ in allen Reitern. **Nicht geöffnet:** Reiter 2–4 „Datenquelle nicht geöffnet“ mit „Öffnen“.
- **`open_data` läuft:** Fortschritt (`task-step-read-data`), Tabelle „lädt“. **Fehler** (`no-data`, `task-failed`, Datei fehlt): Text und „Datei wählen…“.

### 3.6 Tastatur
`Strg+Tab` / `Strg+Shift+Tab` Reiter; Pfeiltasten, `Bild↑/↓` Tabelle; `Eingabe` Datensatz zeigen; `Alt+←/→` Navigator.

### 3.7 Barrierefreiheit
Reiter als Tab-Gruppe; Tabellen mit Zeilen- und Spaltenköpfen; Navigator als Zahlenfeld „Datensatz“; nach einem Sprung meldet eine höfliche Live-Region „Datensatz n, Bogen s“.

### 3.8 Abnahmetests
1. `data_empty_state` (`empty`): leerer Zustand mit `job.data.source`.
2. `data_source_fields` (`vdp-tickets`): Format, Auswahl, Bindung zeigen die Werte; ein neues Trennzeichen sendet `set_property` Job `/data/format/delimiter`, danach `start_task open_data`.
3. `records_virtualized` (`vdp-tickets`): Scrollen fordert `records` nur um den sichtbaren Bereich an, höchstens 1.000 je Anfrage.
4. `binding_disabled_for_signature` (`booklet-saddle-16`): Die Bindung ist ausgegraut, mit Grund.
5. `field_usage` (`vdp-tickets`): „verwendet in“ nennt die Marke, die das Feld nutzt.
6. `navigator_jumps` (mit PD5): n = 7 sendet `locate_record`, danach `update_view show` und `select` aus der Antwort.
7. `check_records_table` (mit PD4): Die Werte gleichen dem Ergebnis. Ein Klick auf „leere Werte“ listet die betroffenen Datensätze.

## 4. Falzschema-Editor
### 4.1 Zweck
Falzschemata suchen, anwenden und im 2D-Planobogen prüfen; eigene Schemata anlegen oder ändern (C05, C06, C12).

### 4.2 Daten
- Katalog: `list_assets { kind: fold_scheme }` aus allen Ebenen mit „verdeckt“ (neu nach `library_changed`); angezeigtes Schema: `get_asset` und `fold_simulation` (PD2, neu bei jedem Schemawechsel); `job`: `overrides.fold_schemes`, gefalzte Produkte, Falzbogen-Layouts (neu nach `job_changed`).
- **Ziel** des Editors: ein ausgewähltes gefalztes Produkt (Produkt `/kind/fold`), sonst das aktive Falzbogen-Layout (Layout `/generator/scheme`). Ohne Ziel ist der Editor nur Katalog; „Anwenden“ ist ausgegraut.

### 4.3 Aufbau
Drei Spalten.
1. **Katalog** (links): Suche über Name, ID, JDF-Name; Filter Seiten, Raster (Spalten × Zeilen), Ebene (eingebaut, Team, Benutzer, Auftrag). Zeile: Pictogramm der Falzfolge (U10), Name, JDF-Name, Seiten, Raster, Ebene; das Schema des Ziels ist markiert.
2. **Planobogen** (Mitte, 2D aus `FoldLayout`): je Zelle Seitenzahl (`folio`) groß, Kopfdreieck nach `head`, Bundkante nach `spine` als dicke Linie; Vorder-/Rückseite über `Segmented`; Falzlinien aus `creases` mit Nummer des Falzschritts, Talfalz (`over`) gestrichelt, Bergfalz (`under`) strichpunktiert, mit Legende; Feldbreiten nach `panels`. Schrittsteuerung „Schritt zurück“, „Abspielen“, „Schritt vor“: der aktuelle Falz ist hervorgehoben, bewegte Zellen (`FoldStep.moving`) sind getönt.
3. **Falzfolge und Eigenschaften** (rechts): je Schritt `folds[i]` Nr., Achse `v`/`h` („senkrecht“/„waagerecht“), Lage `fraction` (0–1) oder `absolute` (Länge), Richtung `over`/`under`, bewegter Teil `first`/`second`, Rückenfalz (Optionsfeld `spine_fold_index`). Eigenschaften: Name, `pages`, `grid.cols`, `grid.rows`, Feldbreiten `panels` (`equal`, `shorter { by }`, `fixed { width }`), JDF-Name. Ein `FoldError` steht als `fold-error-<code>` über dem Planobogen; dieser zeigt dann grau den letzten gültigen Stand.

### 4.4 Aktionen
**Grundsatz:** Ein Schema der Bibliothek wird nie still geändert. Die erste Änderung legt eine Kopie im Auftrag an (PD1).

| Aktion | Aufruf | Verlaufstext |
|---|---|---|
| `panel.fold_editor.apply` (Doppelklick, „Anwenden“) | `set_property` auf das Ziel mit der Schema-ID | Standard |
| erste Änderung an einem Schema der Bibliothek | eine Transaktion aus zwei Befehlen: zuerst `set_property` Job `/overrides/fold_schemes/<neu>` = geändertes Schema, dann `set_property` auf das Ziel = `<neu>`. `<neu>` ist `job.<alte-id>`, bei Kollision mit `-2`, `-3` … Der Name lautet „<Name> (Auftrag)“ (`panel-fold_editor-copy-name`) | `history-edit-fold-scheme` |
| jede weitere Änderung an einer Auftragskopie | `set_property` Job `/overrides/fold_schemes/<id>` mit dem ganzen Schema | `history-edit-fold-scheme` |
| Falz im Bild anlegen | Klick auf eine Linie zwischen Zellen öffnet ein Popover: Achse und Bruchteil aus der Lage, dazu Richtung und bewegter Teil. „Hinzufügen“ hängt den Schritt an | `history-edit-fold-scheme` |
| Falz löschen oder ordnen | Liste, `Entf`, `Alt+↑/↓` | `history-edit-fold-scheme` |
| `panel.fold_editor.new` | Einbruch als Auftragskopie `job.fold.custom`: `grid` 2 × 1, ein Falz `v` bei 0,5, `over`, `second`, `pages` 4, `spine_fold_index` 0. Bei vorhandenem Ziel wird es zugewiesen | `history-edit-fold-scheme` |
| `panel.fold_editor.save_to_library` | Eingabe von ID (Vorschlag `user.` plus ID ohne `job.`), Name und Ebene → `save_asset { asset: fold_scheme, layer }`. Danach Toast „Ziel auf das Bibliotheksschema umstellen?“; „Umstellen“ setzt das Ziel und `/overrides/fold_schemes/<id>` = `null` | `history-edit-fold-scheme` |
| `panel.fold_editor.show_3d` | Panel `fold_3d` mit diesem Schema zeigen | – |

- Nutzen weitere Layouts oder Produkte dieselbe Auftragskopie, steht über der Falzfolge „Ändert auch n weitere Layouts“.

### 4.5 Zustände
- **Suche ohne Treffer:** „Kein Schema passt“.
- **Schema des Ziels fehlt** (`E_PRESET_MISSING`): `⚠` am Ziel.
- **Simulationsfehler:** wie 4.3 Nr. 3.
- **Ohne PD2:** Der Planobogen zeigt „–“ mit `ui-not-available`.
- **Schreibgeschützt:** nur Katalog und Ansicht.

### 4.6 Tastatur
| Taste | Wirkung |
|---|---|
| `Strg+F` | Suche |
| `↑` / `↓`, `Eingabe` | Katalog, anwenden |
| `←` / `→` | Schritt |
| `Leertaste` | abspielen |
| `Alt+↑/↓` | Falzfolge ordnen |

### 4.7 Barrierefreiheit
- Der Planobogen ist eine Tabelle (Zeilen × Spalten). Zellname: „Seite 5, Kopf oben, Bund links“.
- Die Falzlinien sind eine Liste: „Falz 1, senkrecht, Talfalz“.
- Bei „Bewegung reduzieren“ springt die Animation ohne Übergang.

### 4.8 Abnahmetests
1. `catalog_filter` (`library`): Der Filter „16 Seiten“ zeigt nur Schemata mit `pages` = 16.
2. `apply_scheme` (`booklet-saddle-16`): „Anwenden“ sendet `set_property` Layout `/generator/scheme`.
3. `first_edit_copies`: Eine neue Richtung für Falz 1 sendet eine Transaktion mit `/overrides/fold_schemes/job.<id>` und `/generator/scheme`.
4. `second_edit_in_place`: Die zweite Änderung sendet nur `/overrides/fold_schemes/<id>`.
5. `plano_matches_simulation` (mit PD2): Seitenzahlen und Kopfdreiecke gleichen `FoldLayout.front` von `fold.cross-16`.
6. `folded_product_target` (`folded-flyer-6`): Ist das Produkt ausgewählt, ist Produkt `/kind/fold` das Ziel.
7. `fold_error_shown` (mit PD2): Ein Falz außerhalb des Bogens zeigt den Fehlertext und den grauen letzten Stand.

## 5. 3D-Falzvorschau
### 5.1 Zweck
Einen Falzbogen dreidimensional falten und das fertige Produkt durchblättern, um Seitenfolge und Lage zu prüfen (H06).

### 5.2 Daten
- `fold_simulation` (PD2) des Schemas im Falzschema-Editor, sonst des aktiven Layouts; `signature_plan` für das Leseexemplar; Seitenbilder vom Kachel-Dienst (`canvas.md` 3, Stufe 512 px); Blattdicke aus dem Papier, sonst optisch 0,3 mm.
- **Engine-Anteil von PD2:** je Falzschritt ein `FoldStep` mit Falzlinie im Paket vor dem Schritt, bewegten Zellen, Richtung und je Zelle nach dem Schritt Lage in der Ebene (2D-Transformation), oben liegender Seite und Lagennummer. Nach dem letzten Schritt gleicht die Lagennummer `FoldCell.leaf`.

### 5.3 Aufbau
- **Renderer** auf der CPU in egui-Meshes projiziert (`app/src/panels/fold_3d/render.rs`, ADR-0028; geplant war `wgpu` über den Paint-Callback): je Zelle ein Viereck mit Vorder- und Rückseite und Gelenk an der Falzlinie, Richtungslicht, keine Schatten, Reihenfolge von hinten nach vorn. Die Geometrie rechnet das GPU-freie Modul `fold_3d/geometry.rs`.
- **Kamera:** Ziehen dreht (Orbit), Mausrad zoomt, Doppelklick setzt zurück; Schaltflächen Draufsicht, Seitenansicht, Zurücksetzen.
- **Modus „Falten“:** Schieberegler stufenlos von 0 bis zur Zahl der Schritte, Abspielen/Pause, Geschwindigkeit 0,5×/1×/2×. Zwischen Schritt k und k+1 drehen die bewegten Zellen um die Falzlinie von 0° auf 180° (Richtung nach `over`/`under`); Lagen liegen um die Blattdicke versetzt, nichts durchdringt sich.
- **Modus „Leseexemplar“:** das fertige Produkt aus den Falzbögen des Teils in Bindereihenfolge; Umblättern per Schieberegler, Pfeiltasten oder Klick auf eine Seitenecke; Anzeige „Seiten 4 und 5“.
- Ohne Seitenbilder große Seitenzahlen auf Weiß. Ziel 60 fps bei 32 Seiten auf Mittelklasse-Hardware (Plan 9.4); unter 30 fps Seitenzahlen statt Bilder.

### 5.4 Aktionen
- Nur Ansicht: Modus, Schritt, Kamera. Der Auftrag ändert sich nicht.
- Der Zustand liegt im Arbeitsbereich-Zustand des Dokuments.
- `view.mode.3d` zeigt dieses Panel (`canvas.md` 2).

### 5.5 Zustände
- **Kein Schema:** „Falzschema wählen“ mit `sheet.fold_scheme`.
- **Simulationsfehler:** Text wie 4.3.
- **Ohne PD2:** „–“ mit `ui-not-available`.
- **GPU ohne Unterstützung:** entfällt, der Renderer braucht keine eigene GPU-Pipeline (ADR-0028).

### 5.6 Tastatur
| Taste | Wirkung |
|---|---|
| `←` / `→` | Schritt bzw. Seite |
| `Leertaste` | abspielen |
| `Pos1` / `Ende` | Anfang, Ende |
| `+` / `-` | Zoom |
| `R` | Kamera zurücksetzen (ohne Textfokus) |

### 5.7 Barrierefreiheit
- Die Fläche hat die Rolle Bild. Ihr Name ist der aktuelle Zustand, etwa „Schritt 2 von 4: waagerechter Talfalz, oberer Teil nach vorn“ oder „Seiten 4 und 5“, als höfliche Live-Region.
- Bei „Bewegung reduzieren“ springen die Schritte.

### 5.8 Abnahmetests
1. `fold_math_final_state` (Einheitstest von `geometry.rs`):
   - Prüfung für jedes eingebaute Schema nach dem letzten Schritt.
   - Die Zellen liegen in der Reihenfolge `FoldCell.leaf`.
   - Kopf und Bund liegen wie in `FoldLayout`.
2. `no_interpenetration`: Für t von 0 bis zum Ende in Schritten von 0,05 liegen je zwei Zellen im selben Raum mindestens eine halbe Blattdicke auseinander.
3. `reader_order` (`booklet-saddle-16`): Das Leseexemplar zeigt die Seiten 1 bis 16 in Lesereihenfolge.
4. `reduced_motion`: Mit der Einstellung springt `→` ohne Zwischenbilder.

## 6. Signaturplan-Tabelle
### 6.1 Zweck
Die Falzbögen eines Teils in Bindereihenfolge zeigen und Plan, Vakatseiten und Lagen einstellen (C03, C07, C10).

### 6.2 Daten
- `signature_plan`: `SigInfo` in Bindereihenfolge, `SpineInfo` je Produkt.
- `layout { id: active_layout }`: das Falzbogen-Layout.
- `list_assets { kind: fold_scheme }`: Namen der Schemata.
- `issues`: Meldungen zu Signaturplan und Rückenbreite.
- **Neu holen:**
  - `signature_plan` und `issues` nach `imposed_changed`;
  - `layout` nach `job_changed`.

### 6.3 Aufbau
1. **Einstellungen** (Layout `/generator/…`):
   - **Plan** (`signature_plan`): `Segmented` „Automatisch“ oder „Fest“.
     - **Automatisch:**
       - weitere erlaubte Schemata `schemes` (Mehrfachauswahl; Hinweis „neben dem Schema des Layouts“);
       - Lage kleiner Falzbögen `small` (`auto`, `end`, `middle`, `start`);
       - unter „Erweitert“ die Gewichte `weights.blanks`, `.forms`, `.signatures`, `.small`.
     - **Fest:** geordnete Liste `schemes`.
   - **Vakatseiten** (`blanks`):
     - `end`;
     - `before_last`;
     - `at` mit Positionsliste (Eingabe „4, 8“).
   - **Sammeln** (`collect`): `gathering` (Zusammentragen) oder `inserting` (Ineinanderstecken).
   - **Bogen je Lage** (`sheets_per_section`): „automatisch“ oder Zahl.
2. **Tabelle** je Teil, eine Zeile je Falzbogen:

   | Spalte | Inhalt |
   |---|---|
   | Nr. | `index + 1` |
   | Bogen | „Bogen n“ aus `sheet`, als Link |
   | Falzschema | Name |
   | Seiten | erste bis letzte Seitenzahl aus `pages` |
   | Vakat | Zahl der `None` in `pages` |
   | Bundzuwachs | `creep_range`, außen und innen |

   Ein Kennzeichen (Symbol und Text) markiert kleine Falzbögen und solche mit Vakatseiten.
3. **Rücken** je Produkt:
   - Werte: Blätter (`leaves`), Rückenbreite (`width`) und berechneter Wert (`computed`).
   - Bei einer Meldung zur Abweichung: `⚠` und ein Link in den Inspector (Kontext Produkt).

### 6.4 Aktionen
| Aktion | Aufruf | Verlaufstext |
|---|---|---|
| auf „Fest“ umschalten | `set_property` `/generator/signature_plan` = `{ kind: manual, schemes: [<Schemata in Tabellenreihenfolge>] }`; das Ergebnis bleibt gleich | `history-edit-signature-plan` |
| auf „Automatisch“ umschalten | `{ kind: auto, schemes: [], small: auto, weights: <Standard> }` | `history-edit-signature-plan` |
| Felder des Plans, Vakatseiten | `set_property` auf das ganze Objekt | `history-edit-signature-plan` |
| Sammeln, Bogen je Lage | `set_property` auf das Feld | Standard |
| Bogen-Link | `update_view show { layout, sheet }` | – |
| Meldung | „Zur Stelle“ (`panels-core.md` 8.4) | – |

Eine ungültige Positionsliste sendet nichts und zeigt den Fehler am Feld.

### 6.5 Zustände
- **Kein Falzbogen-Layout:** „Der Signaturplan gehört zu Falzbogen-Layouts.“
- **Planung ohne Ergebnis:** Die Meldung der Engine steht über der Tabelle, mit „Zur Stelle“.

### 6.6 Tastatur
- Die Tabelle wird mit den Pfeiltasten bedient; `Eingabe` zeigt den Bogen.
- In der festen Liste:
  - `Alt+↑/↓` ordnet;
  - `Entf` entfernt.

### 6.7 Barrierefreiheit
Kennzeichen stehen als Text im Zellnamen („klein“, „2 Vakatseiten“). Sie hängen nie nur an der Farbe.

### 6.8 Abnahmetests
1. `sigplan_rows` (`sig-auto-plan`): Die Zeilen gleichen `SigInfo` in Reihenfolge; die Vakatzahl je Zeile stimmt.
2. `switch_to_manual` (`sig-auto-plan`): Die Transaktion enthält die Schemata der Tabelle in Reihenfolge.
3. `blanks_at`:
   - Die Eingabe „4, 8“ sendet `{ kind: at, positions: [4, 8] }`.
   - Die Eingabe „4, x“ sendet nichts.
4. `spine_row` (`book-perfect-cover`): Rückenbreite und berechneter Wert erscheinen in der eingestellten Einheit.

## 7. Bundzuwachs-Tabelle
### 7.1 Zweck
Den Ausgleich des Bundzuwachses einstellen, die Werte je Blatt ansehen und den Faktor aus einer Messung kalibrieren (C08, C09).

### 7.2 Daten
- `layout { id: active_layout }`: `creep` und Papier.
- `signature_plan`: `creep_range`.
- `creep_details` (PD9), neu geholt nach `imposed_changed`.

### 7.3 Aufbau
1. **Methode** (Layout `/creep/method`):
   - `off`;
   - `shift` mit Nullpunkt-Blatt: `zero_leaf.from` (`outside`, `inside`) und `zero_leaf.index` (ab 0, Standard äußerstes Blatt);
   - `scale`.
2. **Betrag** (Layout `/creep/amount`):
   - `from_paper` mit `factor` (Standard 1) und `model` (`linear`, `half_pi`);
   - oder `table` mit `per_leaf`: je Tiefe von außen ein Wert; tiefere Blätter nehmen den letzten.
3. **Tabelle** je Sammeleinheit (PD9):
   - **Spalten:** Tiefe, Blatt (Seitenzahlen), Betrag, Verschiebung. Verschiebung = Betrag − Betrag am Nullpunkt.
   - **Kopfzeile bei `from_paper`:** „Blattdicke 0,10 mm aus <Papier>“.
   - **Ohne PD9:** je Falzbogen nur außen und innen aus `creep_range`.
4. **Kalibrierhilfe** (nur bei `from_paper`):
   - Feld „gemessener Versatz des innersten Blatts“ (Länge);
   - „Faktor berechnen“, danach der Vorschlag „Faktor 1,18 übernehmen“.

### 7.4 Aktionen
| Aktion | Aufruf | Verlaufstext |
|---|---|---|
| Methode, Nullpunkt | `set_property` `/creep/method` (ganzes Objekt) | `history-edit-creep` |
| Art des Betrags | `set_property` `/creep/amount` | `history-edit-creep` |
| Faktor, Modell | `set_property` `/creep/amount/factor` bzw. `/model` | Standard |
| Tabellenwert (`table`) | `set_property` `/creep/amount/per_leaf` mit der ganzen Liste | `history-edit-creep` |
| `panel.creep.calibrate` | `creep_calibrate { doc, layout, measured }` (PD9) | – |
| Vorschlag übernehmen | `set_property` `/creep/amount/factor` | Standard |

### 7.5 Zustände
- **Kein Falzbogen-Layout:** wie 6.5.
- **`from_paper` ohne Papierdicke:** „Ohne Papierdicke kein Bundzuwachs“, mit Link in den Inspector (Kontext Bogen, Sektion Presse & Papier).

### 7.6 Tastatur
- In der Tabelle bearbeitet `Eingabe` die Zelle.
- `Tab` springt zur nächsten Tiefe.

### 7.7 Barrierefreiheit
- Die Tabelle hat Spaltenköpfe.
- Der Vorschlag der Kalibrierhilfe ist eine höfliche Live-Region.

### 7.8 Abnahmetests
1. `creep_method_shift` (`sig-creep`): „von innen, 0“ sendet `{ kind: shift, zero_leaf: { from: inside, index: 0 } }` in einer Transaktion `history-edit-creep`.
2. `table_edit` (`sig-creep`): Ein neuer Wert in Tiefe 3 sendet die ganze Liste `per_leaf`.
3. `calibrate` (mit PD9):
   - 0,8 mm gemessen sendet eine Anfrage mit `measured` = `"0.8mm"`.
   - „Übernehmen“ sendet `/creep/amount/factor`.
4. `range_fallback` (ohne PD9): Außen und innen gleichen `creep_range`.

## 8. Sammelform
### 8.1 Zweck
Produkte mit Mengen auf gemeinsame Formen verteilen und das Ergebnis prüfen (C22, C23, C23a, D09).

### 8.2 Daten
- `job`: Produkte mit Endformat und Auflage.
- `layout { id: active_layout }` mit `generator.kind` = `gang`.
- `gang_plans`: `GangPlan` des Layouts.
- `imposed { layout }`: Formen mit Auflage und Druckbogen mit Zuschuss.
- `issues`.

### 8.3 Aufbau
1. **Positionen** (Layout `/generator/items`), eine Tabellenzeile je Position:
   - Produkt (Name, Endformat);
   - Menge `quantity`;
   - Drehen erlaubt `allow_rotation`;
   - Priorität `priority`;
   - gedruckt (`GangOutcome.produced`);
   - Überdruck (`produced − quantity`, auch in Prozent);
   - Zustand als Symbol und Text: „erfüllt“ oder „ausgelassen“ (`produced` = 0).
   - Die Spaltenköpfe sortieren nur die Anzeige.
2. **Einstellungen** (Layout `/generator/…`):
   - Strategie `strategy` (`min_sheets`, `min_waste`);
   - nur Guillotine `guillotine_only`;
   - Blockbelegung `blocks`;
   - Abstand `spacing`;
   - höchstens Formen `max_forms` (leer = unbegrenzt);
   - Kosten je Form `form_cost`.
3. **Ergebnis:**
   - je Form: Auflage und Druckbogen mit Zuschuss (aus `imposed`);
   - Summe der Druckbogen;
   - untere Schranke `lp_sheets`: „mindestens n Bogen mit diesen Mustern“.

### 8.4 Aktionen
| Aktion | Aufruf | Verlaufstext |
|---|---|---|
| Zelle ändern, Position entfernen | `set_property` `/generator/items` mit der ganzen Liste | `history-edit-gang-items` |
| `panel.gang.add_item` | ein Produkt ohne Position wählen → neue Position. Neue ID; Menge = Auflage des Produkts, sonst 1.000; Drehen erlaubt; Priorität 0 | `history-edit-gang-items` |
| `panel.gang.add_product` | Popover mit Name, Breite, Höhe, Menge. Dann eine Transaktion: `add_product` (Endformat fest), `add_part` (Planobogen), `set_property` `/generator/items` | `history-add-gang-product` |
| Einstellungen | `set_property` auf das Feld | Standard |
| Form zeigen | Klick im Ergebnis → `update_view show` | – |

### 8.5 Zustände
- **Layout ist keine Sammelform:** Hinweis mit `job.new_layout.gang`.
- **Keine Positionen:** „Positionen hinzufügen“ mit beiden Aktionen.
- **Kein gültiger Plan:** Text der Meldung mit „Zur Stelle“.

### 8.6 Tastatur
- In der Tabelle: `Eingabe` bearbeitet, `Entf` entfernt.
- `Strg+N` startet `panel.gang.add_item`, wenn das Panel den Fokus hat.

### 8.7 Barrierefreiheit
Der Zustand steht als Text im Zellnamen; „ausgelassen“ zeigt sich nicht nur durch Farbe.

### 8.8 Abnahmetests
1. `gang_rows` (`gang-mixed`): Die Ergebnisspalten gleichen `GangPlan.items`. Ausgelassene Positionen zeigen Symbol und Text.
2. `edit_quantity` (`gang-mixed`): Eine neue Menge sendet `/generator/items` mit genau dieser Änderung und mit `if_revision`.
3. `add_product_tx`: „Produkt anlegen“ sendet eine Transaktion mit `add_product`, `add_part` und `set_property`.
4. `run_lengths` (`gang-mixed`): Die Druckbogen mit Zuschuss je Form gleichen `imposed`.

## 9. Kacheln
### 9.1 Zweck
Poster in Kacheln mit Überlappung und Klebekante teilen (C20).

### 9.2 Daten
- `layout { id: active_layout }` mit `generator.kind` = `tiling`.
- `imposed { layout }`: Bögen = Kacheln.
- `issues`.

### 9.3 Aufbau
- **Felder** (Layout `/generator/…`):
  - Überlappung `overlap`;
  - Klebekante `glue_edge`: keine, `top`, `bottom`, `left` oder `right`, mit Pictogramm;
  - Reihenfolge `tile_order`: `rows` (zeilenweise) oder `cols` (spaltenweise);
  - Kachelgröße `tile_size`: `equal` (gleich groß) oder `smaller_edges` (Randkacheln kleiner);
  - Bezeichnungen `labels`;
  - Ausrichtmarken `align_marks`.
- **Übersicht:** Raster der Kacheln mit Bezeichnung (A1 …) und Größe, dazu die Gesamtzahl.
  - Bis PD14 zeigt die Übersicht die Kacheln in Ausgabereihenfolge mit Nummer („Kachel 3 von 12“) und einen Hinweis; Bezeichnung und Größe fehlen.

### 9.4 Aktionen
- Jedes Feld sendet `set_property` auf seinen Pfad (Standardtext).
- Ein Klick auf eine Kachel zeigt ihren Bogen.

### 9.5 Zustände
Kein Kachel-Layout: Hinweis mit `job.new_layout.tiling`.

### 9.6 Tastatur
In der Übersicht wählen die Pfeiltasten eine Kachel; `Eingabe` zeigt sie.

### 9.7 Barrierefreiheit
Die Übersicht ist ein Raster. Zellname: „Kachel B2, 600 × 450 mm, Klebekante rechts“.

### 9.8 Abnahmetests
1. `tiling_fields` (`tiling-poster`):
   - Die Felder zeigen die Werte.
   - „rechts“ sendet `/generator/glue_edge` = `right`.
2. `tile_overview` (`tiling-poster`): Die Zahl der Kacheln gleicht der Zahl der Bögen in `imposed`.

## 10. Schnittplan
### 10.1 Zweck
Die Schnittfolge je Form für den Planschneider zeigen und exportieren (H10, I13).

### 10.2 Daten
- `cut_plans`: je Form `CutPlan` mit Bögen, Schnitten und Wendungen.
- `imposed`: Formen und aktiver Bogen.
- Einstellung `units`.

### 10.3 Aufbau
1. **Formauswahl** oben, z. B. „Form 2 · Bogen 3–5“.
   - Sie folgt dem aktiven Bogen.
   - Bei großen Aufträgen ist sie ein Suchfeld mit virtualisierter Liste.
2. **Schnittbild:**
   - Bogenformat der Form mit den Schnittlinien aus `line`, nummeriert nach `number`.
   - Die Zeile unter dem Fokus hebt ihre Linie hervor.
   - Gewendete Schnitte tragen ein Drehsymbol.
3. **Tabelle:**

   | Spalte | Inhalt |
   |---|---|
   | Nr. | `number` |
   | Richtung | „senkrecht“ oder „waagerecht“ aus `line` |
   | Maß ab Sattel | `measure` in der eingestellten Einheit, eine Nachkommastelle mehr als nach README 3.4 |
   | Wenden | `turned`: Symbol und „Stapel um 90° drehen“ |
   | Abfall | `waste` |

   In der Fußzeile: Zahl der Schnitte und der Wendungen (`turns`).
4. **Export:**
   - `file.export_data.cut_csv`, `.cut_dxf` und `.cut_svg`;
   - das Schnittplan-PDF (siehe Hinweis in 11.3 Nr. 4).

### 10.4 Aktionen
| Aktion | Aufruf |
|---|---|
| Form wählen | `update_view show` auf den ersten Bogen der Form |
| Klick auf eine Linie | wählt die Zeile |
| `panel.cut_plan.show_in_canvas` | `update_view show`, dazu `view.overlay.cut_lines` an |
| Export | Befehle aus `commands.md` 3 |

### 10.5 Zustände
Gibt es keine Schnitte (Form ohne Guillotine-Plan), steht dort: „Für diese Form gibt es keinen Schnittplan.“

### 10.6 Tastatur
- `↑` / `↓` bewegen in der Tabelle.
- `Bild↑` / `Bild↓` wechseln die Form, wenn das Panel den Fokus hat.

### 10.7 Barrierefreiheit
- Das Schnittbild hat die Rolle Bild und als Namen die Zahl der Schnitte.
- Alle Angaben stehen auch in der Tabelle.

### 10.8 Abnahmetests
1. `cutplan_rows` (`cards-step-repeat`):
   - Die Zeilen gleichen `cuts` der Form des aktiven Bogens.
   - Die Maße stehen in mm mit zwei Nachkommastellen.
2. `row_highlights_line` (`cards-step-repeat`): Hat Zeile 3 den Fokus, ist Linie 3 hervorgehoben.
3. `follows_active_sheet` (`gang-mixed`): `sheet.next` wechselt die Form, wenn der nächste Bogen zu einer anderen gehört.
4. `large_job` (`large-500-sheets`):
   - Die Formauswahl ist virtualisiert.
   - Die erste Anzeige fordert kein `sheet` an.
5. `cut_stack_turns` (`cut-stack-cards`): Gewendete Schnitte zeigen Symbol und Text.

## 11. Ausgabe
### 11.1 Zweck
Das Panel deckt die Ausgabe ab (I01–I06, I09, I11, I13, G06, H07, U9):
- Ausgabeprofil wählen;
- Ausgabe-Einstellungen und Datenexporte festlegen;
- die Dateiliste vorab sehen;
- die Ausgabe gerendert prüfen;
- exportieren.

### 11.2 Daten
- **Auftrag:** `job` mit `output` und `exports`.
- **Profile:** `list_assets { kind: output_profile }` und `get_asset` des gewählten Profils.
- **Dateiliste:** `output_files { dir }` (PD3). Neu geholt nach `imposed_changed` und nach jeder Änderung an `/output`.
- **Prüfung:** `issues`.
- **Laufender Export:** die Aufgabenliste.
- **Einstellungen:** `check_before_export` und `open_after_export` (PD11).
- **Zielordner:** App-Zustand je Auftrag (`workspace-state`). Standard ist der Ordner der Auftragsdatei.

### 11.3 Aufbau
#### Panel `output`
Fünf Sektionen; jede hat einen `F1`-Anker `output-<sektion>`.

**1. Ausgabeprofil** (`PresetHeader`, `shell.md` 12)
- Auswahl aus den Profilen.
- „(geändert)“, wenn `/output` (ohne `profile`) oder `/exports` vom Profil abweicht.
- Schaltflächen „Als Preset speichern…“, „Auf Preset zurücksetzen“, „Preset aktualisieren“.

**2. PDF** (Job `/output/…`)
| Feld | Pointer | Komponente |
|---|---|---|
| Standard | `standard` (`pdf_x4`, `pdf_x1a`, `pdf17`) | `Segmented` |
| Ausgabebedingung | `output_intent` | Textfeld mit Vorschlägen; nur bei PDF/X |
| Marken auf eigener Ebene | `marks_layer` | Schalter |
| Ausgabelage | `orientation` (`as_sheet`, `portrait`, `landscape`) | `Segmented`; freier Winkel mit PD13 |
| Drehung der Rückseite | `back_rotation` (`null`, `r0`, `r180`) | Auswahl; `null` = „aus der Presse (<abgeleiteter Wert>)“ |
| Medienformat | `media` (`paper`, `plate`) | `Segmented`; `plate` nur mit Platte |
| TrimBox | `trim_box` (`sheet`, `block`, `custom { rect }`) | Auswahl; `custom` mit vier Längen |
| BleedBox schreiben | `bleed_box` | Schalter |
| Erweitert: an CropBox beschneiden | `clip_to_crop_box` | Schalter |
| Erweitert: Anmerkungen einzeichnen | `flatten_annotations` | Schalter |
| Erweitert: Objektströme | `object_streams` | Schalter; bei `pdf_x1a` aus und gesperrt |
| Erweitert: linearisieren | `linearize` | Schalter |
| Erweitert: Seitenbeschriftungen | `page_labels` | Schalter |

**3. Dateien** (Job `/output/…`)
| Feld | Pointer | Komponente |
|---|---|---|
| Dateinamen-Muster | `file_name` | `TemplateField` |
| Aufteilung | `split` (`single`, `per_layout`, `per_sheet`, `per_side`, `sheets { count }`, `fronts_and_backs`, `records { count }`) | Auswahl mit Zahlfeld; `records` nur mit VDP-Layout |
| Bogenfolge | `sheet_order` (`ascending`, `descending`, `backs_first`) | `Segmented` |
| Vorhandene Dateien | `on_conflict` (`overwrite`, `number`, `ask`) | Auswahl |
| Hintergrund und variable Daten getrennt | `separate_variable_data` | Schalter; nur mit VDP-Layout |
| Feste Marken in der variablen Datei | `variable_marks` (`none`, `crop`, `all`) | `Segmented`; nur bei getrennter Ausgabe |
| Zielordner | App-Zustand | Pfadfeld und „Wählen…“ |
| Nach Export öffnen mit | Einstellung `open_after_export` (PD11) | „keine“ oder Anwendung (Systemdialog) |

**Variablen des Musters** (`../cli.md` 6):
- `job.name`, `job.number`, `customer`, `part.name`;
- `layout`, `layout.name`, `sheet.index`, `side`;
- `date`, `time`, `user`, `counter`, `content`.

**Dateiliste** unter den Feldern (PD3):
- Kopfsatz: „Es werden 12 Dateien geschrieben:“.
- Je Datei:
  - Name, Seitenzahl, Bogenzahl;
  - bei getrennter Ausgabe der Inhalt („Hintergrund“, „variable Daten“);
  - „⚠ vorhanden“, wenn die Datei schon im Zielordner liegt.
- Die Liste ist virtualisiert.
- Ein Klick zeigt den ersten Bogen der Datei in `output_preview`.
- Ohne PD3 zeigt die Liste „–“ mit `ui-not-available`.

**4. Datenexporte** (Job `/exports/…`; je Art ein Schalter, aus = `null`)
| Art | Pointer | Felder |
|---|---|---|
| JDF/XJDF | `jdf` | `version` (`jdf17`, `xjdf21`, `xjdf22`), `file_name` |
| Schnittdaten | `cut_data` | `format` (`pdf_layer` = Ebene in der Ausgabe-PDF, `dxf`, `svg`), `file_name` (nicht bei `pdf_layer`) |
| Auftragsbericht | `report` | `file_name`; Endung `.html` ergibt HTML, sonst PDF |

Ein Hinweis verweist auf weitere Exporte:
- CIP3 PPF, Schnittdaten CSV, Schnittplan-PDF und XJDF-Paket: über „Datei › Daten exportieren“.
- Proofs: über „Datei › Proof exportieren“.
- Mit PD12 kommen diese Formate in diese Sektion.

**5. Exportieren**
- Hauptschaltfläche `file.export` mit dem Profilnamen, daneben `file.export_profile ▾`.
- Darunter die **Exportzeile**: Stand des letzten Exports und Fortschritt (11.4).

#### Panel `output_preview`
- **Darstellung:** eine Canvas-Ansicht mit festem Modus Ausgabevorschau (`canvas.md` 2):
  - Bilder aus `preview_sheet` (`commands.md` L9);
  - fester Hinweis aus `canvas.md` 2.
- **Werkzeuge:** nur Hand, Zoom und Messen.
- **Bogenwechsel:** wie im Canvas.
- **Kopfzeile:** Dateiauswahl aus der Dateiliste; sie zeigt den ersten Bogen der Datei.
- **Aktualisierung:** Nach einer Änderung steht bis zum neuen Bild „Vorschau wird aktualisiert“ (U9).
- **Rolle:** das Hauptpanel des Arbeitsbereichs Ausgabe.

### 11.4 Aktionen und Exportablauf
**Aktionen**
| Aktion | Aufruf | Verlaufstext |
|---|---|---|
| `panel.output.apply_profile` (Profil wählen, „Auf Preset zurücksetzen“) | Transaktion: `set_property` Job `/output` = `profile.output` mit `profile` = ID, dann `/exports` = `profile.exports` | `history-apply-output-profile` |
| `panel.output.save_profile` („Als Preset speichern…“) | ID, Name, Ebene → `save_asset { asset: output_profile }` aus `/output` und `/exports`; danach `set_property` `/output/profile` = neue ID | Standard |
| `panel.output.update_profile` („Preset aktualisieren“) | `save_asset` mit derselben ID in ihrer Ebene; nur Benutzer- und Team-Ebene | – |
| Feld ändern | `set_property` Job `/output/<feld>` bzw. `/exports/<art>` | Standard |
| `panel.output.choose_dir` | Ordnerdialog, schreibt `workspace-state` | – |
| `panel.output.reveal` | „In Ordner zeigen“ | – |

**Exportablauf** (`file.export`, `Strg+E`)
1. **Verfügbar** nur mit `no_export`. Während ein Export läuft, zeigt die Schaltfläche Fortschritt und wird zu „Abbrechen“ (`cancel_task`).
2. **Prüfen:** Die App nimmt die Meldungen der aktuellen Revision, aus `issues` oder über `validate`.
   - **Fehler:** `spork impose` schreibt bei Fehlern nichts (`../cli.md`, impose Nr. 6).
     - Darum gibt es kein „Trotzdem“, auch wenn `check_before_export` aus ist.
     - Ein nicht-modales Popover an der Schaltfläche zeigt die Zahl, die ersten fünf Meldungen mit „Zur Stelle“ und „Alle Prüfungen zeigen“.
   - **Nur Warnungen** und `check_before_export` an: Popover mit der Liste und drei Schaltflächen:
     - „Trotzdem exportieren“;
     - „Abbrechen“;
     - „Nicht mehr vor dem Export prüfen“ (setzt die Einstellung aus).
3. **Ziel:**
   - der Zielordner, sonst der Ordner der Auftragsdatei;
   - ein ungespeicherter Auftrag ohne Zielordner öffnet den Ordnerdialog; ein Abbruch exportiert nicht.
4. **Vorhandene Dateien:**
   - Bedingung: `on_conflict` ist `ask`, und eine Datei hat `exists` (PD3).
   - Dann eine modale Rückfrage (7.1 Nr. 8) mit der Liste und „Überschreiben“, „Nummerieren“, „Abbrechen“.
   - Ohne PD3 oder PD10 verhält sich `ask` wie `number`.
5. **Start:** `start_task export { doc, dir, on_conflict? }` ohne `profile`: Ein angegebenes Profil ersetzte die Ausgabe- und Exporteinstellungen des Auftrags durch die des Profils (`../session-rpc.md`, `start_task`); exportiert werden die Einstellungen des Auftrags samt Änderungen. `dir` ist immer gesetzt (Nr. 3), damit `output_files` `exists` prüft. Bei `ask` sendet die App `on_conflict` nach der Rückfrage, ohne vorhandene Datei `number`.
   - **Exportrevision** = die höchste Revision, die die App vor `task_started` gesehen hat. Die Aufgabe arbeitet auf dem Stand beim Start (`../session-rpc.md`, `start_task`).
   - Die Exportzeile zeigt „Export aus Revision 42 läuft …“.
6. **Fortschritt:** `task_progress` (`task-step-export`) erscheint in der Exportzeile und im Aufgaben-Center (`shell.md` 9).
7. **Ende** (`task_finished`):
   - **`done { files, issues }`:**
     - Toast „12 Dateien geschrieben“ mit „In Ordner zeigen“ und „Öffnen“.
     - Exportzeile „Letzter Export: Revision 42, 14:05, 12 Dateien“; ist die Revision inzwischen höher, folgt „· Auftrag seither geändert“.
     - Mit `open_after_export` öffnet die erste PDF in dieser Anwendung.
   - **`failed { error }`:** Toast mit `session-error-<code>`; Exportzeile „Export fehlgeschlagen“ mit „Details“.
   - **`cancelled`:** Toast „Export abgebrochen“.
8. **Bildschirmleser:** Beginn, Ende und Fehler werden je genau einmal angesagt (U9).
- Während eines Exports bleiben die Felder bedienbar. Die Exportzeile sagt dann „Änderungen gelten für den nächsten Export“.

### 11.5 Zustände
- **Kein Profil:** Die Kopfzeile zeigt „Kein Profil“.
- **Profil fehlt** (`E_PRESET_MISSING`): `⚠` am Profil.
- **Dateiliste veraltet:** „Vorschau wird aktualisiert“.
- **Kein Layout:** Die Dateiliste ist leer. `file.export` ist ausgegraut, mit Grund.
- **Schreibgeschützt:** Felder gesperrt, Export erlaubt.

### 11.6 Tastatur
- `Strg+E` exportiert aus jedem Fokus.
- Fokusreihenfolge: Profil, PDF, Dateien, Datenexporte, Exportieren.
- In `output_preview` gelten die Navigationskürzel des Canvas.

### 11.7 Barrierefreiheit
- Die Sektionen haben Überschriften.
- Die Exportzeile ist eine höfliche Live-Region.
- Die Dateiliste ist eine Liste. Eintrag: „<Datei>, n Seiten[, vorhanden]“.

### 11.8 Abnahmetests
1. `apply_profile` (`export`): Die Profilwahl sendet eine Transaktion `history-apply-output-profile` mit `/output` und `/exports`. Danach steht kein „(geändert)“.
2. `changed_marker` (`export`): Nach einer Änderung an `/output/standard` steht „(geändert)“.
3. `every_output_field` (`export`):
   - Jedes Feld von `OutputSettings` und `ExportSettings` hat ein Bedienelement.
   - Das Bedienelement setzt den Pointer des Feldes.
   - Die Felder liest der Test aus dem Schema (7.11 Nr. 7).
4. `export_blocked_by_errors` (`issues`): Das Popover hat kein „Trotzdem“. Es wird kein `start_task` gesendet.
5. `export_with_warnings`: „Trotzdem exportieren“ sendet `start_task export`.
6. `export_flow` (`export`):
   - Start, Fortschritt und Ende laufen durch.
   - Die Exportzeile nennt die Revision der Aufnahme.
   - Der Toast nennt die Dateizahl.
   - Die Live-Region meldet genau zweimal.
7. `cancel_export` (`export`): „Abbrechen“ sendet `cancel_task`; danach erscheint der Toast „Export abgebrochen“.
8. `vdp_options_visibility`: Getrennte Ausgabe und `records` sind bei `vdp-tickets` sichtbar und bei `booklet-saddle-16` ausgeblendet.
9. `read_only_export` (`read-only`): Die Felder sind gesperrt; `file.export` ist verfügbar.
10. `file_list` (mit PD3, `export`): Die Liste zeigt Namen und `exists` aus der Antwort.
11. Ende-zu-Ende mit echter Session und Workern: Der Export von `booklet-saddle-16` schreibt genau die Dateien der Dateiliste.

## 12. Statistik & Kosten
### 12.1 Zweck
Kennzahlen, Auflagen und Kosten des Auftrags zeigen und mit Alternativen vergleichen (D09, C25).

### 12.2 Daten
- **Ausschnitte:**
  - `stats` (`JobStats`);
  - `imposed`: Auflage und Druckbogen mit Zuschuss;
  - `costs` (PD8).
- **Ergebnis** einer `suggest`-Aufgabe.
- **Neu holen** nach `imposed_changed`.

### 12.3 Aufbau
1. **Kennzahlen** (`JobStats`):
   - Bögen `sheets`, Platten `plates`, bedruckte Seiten `sides`;
   - Bogenausnutzung `utilization` in Prozent, eine Nachkommastelle;
   - Abfallfläche `waste_area` in m²;
   - Schnitte `cuts`, Vakatseiten `blank_pages`, Falzbögen `signatures`.
2. **Auflage** je Layout: Bögen, Auflage je Bogen, Druckbogen mit Zuschuss, Summe.
3. **Kosten** (PD8):
   - je Layout und gesamt;
   - Bestandteile Papier, Platten, Einrichten, Drucke, Falzen, Schneiden, je mit Menge, Preis und Betrag.
   - Bei Kostengrundlage `points` nur Punkte und der Satz „Preise in Presse und Papier pflegen, um Kosten zu sehen“ (U7).
4. **Vergleich:**
   - die drei besten Vorschläge mit Kostenindex, Bögen, Formen, Ausnutzung und Begründung;
   - Link „Im Panel Layout-Vorschläge öffnen“ (`panels-core.md` 10).

### 12.4 Aktionen
- `panel.stats.compare`: `start_task suggest` für den Teil des aktiven Layouts, mit dem aktuellen Layout als Basis.
- `panel.stats.copy`: kopiert die Kennzahlen als Tabelle (Tabulator getrennt) in die Zwischenablage.
- Keine der beiden Aktionen ändert den Auftrag.

### 12.5 Zustände
- **Ohne PD8:** Die Kosten zeigen „–“ mit `ui-not-available`.
- **Vergleich läuft:** Fortschritt und „Abbrechen“.

### 12.6 Tastatur
`Strg+C` kopiert, wenn das Panel den Fokus hat.

### 12.7 Barrierefreiheit
- Kennzahlen sind Paare aus Name und Wert.
- Zahlen werden nach Sprache gelesen (7.1 Nr. 16).

### 12.8 Abnahmetests
1. `stats_figures` (`booklet-saddle-16`): Die Werte gleichen `JobStats`. Die Ausnutzung erscheint mit einer Nachkommastelle nach Sprache, in der Aufnahme DE „35,5 %“ und EN „35.5%“ (eine Ausnutzung von 0,873 als DE „87,3 %“ und EN „87.3%“).
2. `run_lengths` (`nup-2x2-duplex`): Die Druckbogen mit Zuschuss gleichen `imposed`.
3. `compare_starts_suggest` (`suggestions`):
   - `start_task suggest` enthält den Teil des aktiven Layouts.
   - Das Ergebnis erscheint als drei Zeilen.
4. `costs_points` (mit PD8): Bei `points` steht der Satz aus 12.3.

## 13. Duplex-Passerkorrektur (Kalibrier-Assistent)
### 13.1 Zweck
Den wiederholbaren Passerfehler einer Duplex-Presse mit dem Passer-Testbogen messen und als Korrektur speichern (D10).

### 13.2 Daten
- **Layout** (`layout { id: active_layout }`): `sheet.press`, `sheet.sheet_size`, `sheet.work_style`, `sheet.back_registration`.
- **Presse** (`get_asset`): `back_registration`, `duplex_turn`, `kind`.
- **Ergebnisse** von PD6 und PD7.

### 13.3 Aufbau
Vier Schritte untereinander, nicht modal.
1. **Wirksame Korrektur:**
   - Quelle nach `../engine-passer.md` 3: „Bogen-Setup“, „Presse“ oder „keine“.
   - Werte `dx`, `dy`, `rotation`, `scale_x`, `scale_y`, `shear`, nur lesbar.
   - Unter „Erweitert“ direkt bearbeitbar: Layout `/sheet/back_registration`, sechs `NumberField`s und „Entfernen“ (`null`).
2. **Testbogen:**
   - Presse und Bogenformat des Layouts.
   - Schaltfläche „Testbogen exportieren…“.
   - Anleitung in drei Sätzen: duplex drucken, gegen das Licht halten, an A–E ablesen (Glossar „Messpunkt“).
3. **Ablesungen:**
   - Tabelle mit den Zeilen A–E: A oben links, B oben rechts, C unten rechts, D unten links, E Mitte.
   - Daneben ein Schema des Bogens mit den Punkten.
   - Je Punkt ein `NumberField` für X und eines für Y, in mm.
   - Vorzeichen der Skala: rechts und oben positiv (`../engine-passer.md` 5).
   - Leer bedeutet: nicht abgelesen.
4. **Ergebnis:**
   - die neue Korrektur und die Restabweichung `residual`;
   - ab 0,25 mm die Warnung „Wahrscheinlich ist eine Ablesung vertauscht oder falsch.“ (Symbol und Text).

Die Ablesungen leben nur im Panel, nicht im Auftrag. Sie bleiben bis zum Schließen des Dokuments erhalten.

### 13.4 Aktionen
| Aktion | Aufruf | Verlaufstext |
|---|---|---|
| `panel.registration.export_test` | Systemdialog (PDF) → `start_task export_registration_test { doc, layout, file }` (PD6). Das Panel merkt sich die wirksame Korrektur zu diesem Zeitpunkt | – |
| `panel.registration.calibrate` („Berechnen“) | `calibrate_registration { doc, layout, readings }` (PD7); leere Felder als `null`, Werte als Längen | – |
| `panel.registration.apply_layout` („Für dieses Layout übernehmen“) | `set_property` Layout `/sheet/back_registration` | `history-apply-registration` |
| `panel.registration.save_press` („In der Presse speichern“) | Ablauf in drei Schritten: `get_asset` der Presse, `back_registration` ersetzen, `save_asset` in die Benutzerebene. Eine eingebaute Presse wird dort mit gleicher ID verdeckt (Hinweis „Benutzerkopie der Presse“). Die Bibliothek hat keinen Verlauf; ein Toast mit „Rückgängig“ speichert die vorige Fassung zurück | – |
| Direkteingabe | `set_property` Layout `/sheet/back_registration/<wert>` | Standard |

**Bedingungen für „Berechnen“**
- Je Achse braucht es mindestens drei Ablesungen an Punkten, die nicht auf einer Linie liegen.
- A, E, C liegen auf einer Linie, ebenso B, E, D.
- Fehlt das, ist „Berechnen“ ausgegraut, mit Grund im Tooltip.

**Warnung bei geänderter Korrektur**
- Fall: Die wirksame Korrektur hat sich seit dem Export des Testbogens geändert.
- Anzeige: „Der Testbogen wurde mit einer anderen Korrektur gedruckt. Bitte neu drucken.“
- Grund: Die Berechnung geht von der wirksamen Korrektur aus (`../engine-passer.md` 6).

### 13.5 Zustände
- **Layout ohne Presse:** nur Schritt 1 und die Direkteingabe.
- **Druckart ohne eigene Rückseitenform** (einseitig, Umschlagen, Umstülpen): „Die Korrektur wirkt nur auf Bogen mit eigener Rückseite.“
- **Testbogen zu klein** (`TooSmall`): Fehlertext der Aufgabe.
- **`too-few-readings`, `degenerate`:** „Die Ablesungen ergeben keine gültige Korrektur.“
- **Ohne PD6/PD7:** Die Schritte 2–4 zeigen „–“ mit `ui-not-available`.

### 13.6 Tastatur
- `Tab` geht zeilenweise durch die Ablesungen: A-X, A-Y, B-X …
- `Strg+Eingabe` berechnet.

### 13.7 Barrierefreiheit
- Feldnamen wie „Messpunkt A, X in Millimetern“.
- Das Ergebnis ist eine höfliche Live-Region.
- Die Warnung hat die Rolle Hinweis.

### 13.8 Abnahmetests
1. `effective_source` (`duplex-registration`): Quelle „Bogen-Setup“, die Werte gleichen `back_registration` des Layouts.
2. `readings_need_three_points` (`duplex-registration`): Mit A, E, C ist „Berechnen“ ausgegraut, mit Grund.
3. `calibrate_request` (mit PD7): Die Ablesungen gehen als Längen hinaus, leere Felder als `null`.
4. `apply_to_layout`: sendet eine Transaktion `history-apply-registration` mit den sechs Werten.
5. `residual_warning` (mit PD7): Eine Restabweichung von 0,3 mm zeigt die Warnung mit Symbol und Text.
6. `simplex_hint` (`cards-step-repeat`): Bei einseitigem Druck steht der Hinweis aus 13.5.

## 14. Separationen (Platzhalter bis M14)
- **Registrierung:** `view.mode.separations` und das Panel `separations` sind registriert.
- **Ohne `sep_worker`:** beide ausgegraut mit Tooltip `cmd-why-sep_worker`. Das Panel zeigt einen Satz und einen Link zur Hilfe über die Installation des optionalen Workers.
- **Inhalt ab M14:** Auszüge ein/aus, Farbauftrag unter dem Zeiger, TAC-Grenze, Heatmap (7.4). Opus spezifiziert das in M14 zusammen mit `spork-sep-worker` (AGPL, eigener Prozess).
- **Abnahmetest:** `separations_disabled_without_worker` (`empty`).

## 15. Arbeitsbereiche
Format und Regeln: `shell.md` 4. Anteile bei 1440 × 900 px; Hauptfläche nach `shell.md` 3.1.

### 15.1 Marken (`marks`)
- Hauptfläche: `canvas` im Modus Bogen, Einblendung `marks` an.
- Links (22 %): `marks`.
- Rechts (24 %): `inspector` (Kontext Marke), dazu als Reiter `library` (Marken).
- Unten (eingeklappt): `sheet_strip`, dazu als Reiter `variable_data`.

### 15.2 Falzen (`folding`)
- Hauptfläche: `fold_editor`.
- Rechts (30 %): `fold_3d`.
- Unten (38 %): Reiter `signature_plan` und `creep`.
- Kein Canvas: `panel.fold_editor.apply` wirkt auf das Ziel. Den Bogen zeigt der Arbeitsbereich Ausschießen.

### 15.3 Ausgabe (`output`)
- Hauptfläche: `output_preview`.
- Rechts (30 %): `output`.
- Unten (28 %): Reiter `cut_plan`, `stats` und `tasks`. `separations` nur mit `sep_worker`.
- Links (16 %): `sheet_strip` senkrecht, damit sich die Ausgabe Bogen für Bogen prüfen lässt.

### 15.4 Abnahmetests
1. `workspace_defaults`:
   - Alle drei Arbeitsbereiche laden aus `workspaces/defaults.rs`.
   - Jede `PanelId` kommt höchstens einmal vor.
   - Die Hauptfläche ist mindestens 320 px breit.
2. Snapshots (16.2) mit `booklet-saddle-16`: Bogen und Planobogen sind vollständig sichtbar (7.11 Nr. 1).

## 16. Abnahmetests (M10)
### 16.1 Funktions-Checkliste
- **Anspruch:** Jede Funktion mit Release 1.0 aus Kapitel 02 ist in der Oberfläche erreichbar. Funktionen mit 1.x und 2.x fehlen hier.
- **Test `feature_reachability`:** prüft je Zeile mit MockSession und Bedienhilfen-Baum:
  - Der genannte Befehl ist registriert.
  - Das genannte Panel enthält das genannte Feld.
- **„automatisch“** heißt: Die Funktion braucht kein Bedienelement; die Abnahme prüft das Ergebnis.

| ID | erreichbar über |
|---|---|
| A01 | `file.add_sources`; Passwortabfrage im Quellen-Panel (`panels-core.md` 2) |
| A02 | `file.add_sources` (Filter JPEG, PNG, TIFF) |
| A05 | Ablegen auf Quellen, Seiten, Canvas; `pages.add` (`panels-core.md` 2, 3; `canvas.md` 11) |
| A06 | `file.check_links`, `file.replace_source` |
| A07 | Hinweis bei geänderter Quelle (`files.md`) |
| A08 | Quellen-Panel, Details (`panels-core.md` 2) |
| A09 | `file.pack` |
| B01 | `pages.assign_part`, Seiten-Panel nach Teilen |
| B02 | Bereichsausdruck im Seiten-Panel (`panels-core.md` 3) |
| B03 | `pages.insert_blank`, `pages.duplicate`, `pages.delete`, `pages.reverse`, Ziehen im Seiten-Panel |
| B04 | Inspector Seite (nicht ausgeben), Kennzeichen im Seiten-Panel |
| B05 | `pages.rotate.auto` |
| B06 | `pages.split_spreads`, `view.mode.reader` |
| B08 | `job.distribute_pages` |
| B09 | Inspector Seite (`panels-core.md` 5.3.7) |
| B10 | `pages.edit_boxes` |
| B11 | `pages.bleed.mirror`, `.stretch`, `.scale` |
| C01, C02 | `job.new_layout.signature`, Inspector Produkt und Layout |
| C03 | Inspector Layout; 6.3 (Bogen je Lage) |
| C05, C06 | `sheet.fold_scheme`; 4; 5 |
| C07 | `sheet.signature_plan`; 6 |
| C08, C09 | `sheet.creep`; 7 |
| C10 | `job.add_part.cover`, Inspector Produkt; 6.3 (Rücken) |
| C12 | Inspector Produkt (gefalzt); 4 |
| C13 | Inspector Produkt (Bindung am Kopf) |
| C14–C17 | `job.new_layout.step_repeat`, Inspector Layout |
| C18 | `job.new_layout.nup` |
| C19 | `job.new_layout.cut_stack`, Inspector Layout |
| C20 | `job.new_layout.tiling`; 9 |
| C21 | `job.new_layout.manual`, Canvas, `sheet.align.<art>` |
| C22 | Struktur-Panel; 8.4 (`panel.gang.add_product`) |
| C23, C23a | `job.new_layout.gang`; 8 |
| C24 | `job.distribute_pages` |
| C25 | `job.suggest`; 12.4 |
| C26 | Canvas, Inspector Nutzen, `sheet.reset_overrides` |
| D01, D02, D04 | Bibliothek (`panels-core.md` 7), `sheet.press_paper`, `sheet.format`, `sheet.orientation` |
| D03 | Inspector Bogen (Laufrichtung), Prüfungen |
| D05 | `sheet.format.from_layout` |
| D06 | `sheet.work_style.<art>` |
| D07 | Bibliothek, Presse (`duplex_turn`) |
| D08 | `sheet.plate`; 11.3 (Medienformat) |
| D09 | 12; 8.3; Inspector Produkt (Auflage) |
| D10 | `sheet.duplex_registration`; 13 |
| E01, E02 | Inspector Layout, Stege ziehen im Canvas |
| E03 | Inspector Layout und Nutzen; 11.3 (BleedBox) |
| E04 | automatisch; sichtbar über `view.overlay.bleed` |
| F01–F06, F11, F12, F15–F18 | `marks.add.<art>`; 2.3.2, 2.3.3 |
| F07 | 2.3.2 (Farbe, Überdrucken, Freistellrand) |
| F08 | `marks.add.cutter_registration`; 2.3.3 |
| F13 | 2.3.3 (Schriftwahl) |
| F19 | `marks.apply_set`, `marks.save_set`, `marks.library`; 2.4.3 |
| F20, F21 | 2.3.2 (Bedingung, Verschiebung) |
| F22 | Prüfungen-Panel (`panels-core.md` 8) |
| F23 | 2.3.2 (Ebene); 11.3 (`marks_layer`) |
| G01, G02 | `job.data.source`; 3 |
| G03 | 2.3.4; 3.4 (`panel.variable_data.insert_field`) |
| G05 | automatisch (Export eines VDP-Auftrags) |
| G06 | 11.3 (getrennte Ausgabe) |
| G07 | `job.data.check`; 3.3 Nr. 4 |
| H01, H02, H03 | `job.check`, Prüfungen-Panel, Einstellungen (Schweregrad) |
| H04, H05, H09 | `view.side.side_by_side`, `view.mode.reader`, `view.overlay.dimensions` |
| H06 | `view.mode.3d`; 5 |
| H07 | `view.mode.output_preview`; 11.3 (`output_preview`) |
| H08 | 14 (M14) |
| H10 | 10 |
| I01 | `file.export`; 11 |
| I02 | 11.3 (Standard, Ausgabebedingung) |
| I03 | 11.3 Nr. 1, Bibliothek |
| I04, I07 | automatisch |
| I05 | 11.3 (Aufteilung, Bogenfolge) |
| I06 | 11.3 (Ausgabelage, Drehung der Rückseite); freier Winkel mit PD13 |
| I08 | `file.export_proof.reader`, `.scheme`, `.dummy` |
| I09 | `file.export_data.report`; 11.3 Nr. 4 |
| I11 | `file.export_data.jdf`, `.xjdf`; 11.3 Nr. 4 |
| I12 | `file.export_data.ppf` |
| I13 | `file.export_data.cut_dxf`, `.cut_svg`, `.cut_csv`; 10; 11.3 Nr. 4 |
| J01, J02 | `automation.copy_cli`, `automation.export_job_schema` |
| J03 | `file.save_as_template` |
| J04–J10 | `automation.hotfolders` (`../hotfolder.md`) |
| J11 | `files.md` |
| K01–K17 | `shell.md`, `canvas.md`, `files.md`; K03 mit M13 |

### 16.2 Visuelle Tests
**Bedingungen:** Bild-Snapshots nach README 3.6 mit MockSession.

**Panels**
| Snapshot | Aufnahme |
|---|---|
| `marks_list` | `marks-custom` |
| `inspector_mark_text` | `marks-custom` |
| `inspector_mark_barcode` | `vdp-tickets` |
| `variable_data_records` | `vdp-tickets` |
| `variable_data_check` | `vdp-tickets`, mit PD4 |
| `fold_editor_cross16` | `booklet-saddle-16`; Planobogen mit PD2, davor „–“ |
| `fold_3d_half` | `booklet-saddle-16`, Schieberegler bei 1,5; CPU-Renderer (ADR-0028) mit der Toleranz der egui-Snapshots |
| `signature_plan` | `sig-auto-plan` |
| `creep` | `sig-creep` |
| `gang` | `gang-mixed` |
| `tiling` | `tiling-poster` |
| `cut_plan` | `cards-step-repeat` |
| `output` | `export` |
| `output_export_popover` | `issues` |
| `output_preview` | `export`, festes Vorschaubild |
| `stats` | `booklet-saddle-16` |
| `registration` | `duplex-registration` |
| `separations_placeholder` | `empty` |

**Weitere Snapshots**
- **Arbeitsbereiche:** `workspace_marks`, `workspace_folding`, `workspace_output` mit `booklet-saddle-16`, zusätzlich in Englisch.
- **Skalierung:** je Panel ein Snapshot bei 200 % UI-Skalierung, ohne abgeschnittenen Text (7.11 Nr. 18).
- **Hoher Kontrast:** `marks_list` und `output`. Statussymbole bleiben mit ihrem Text unterscheidbar.

### 16.3 Querschnittstests
1. `panel_ids_registered`: Jede `PanelId` aus 1.1 steht in der Registry. Titel und `F1`-Anker gibt es in DE und EN.
2. `panel_actions_in_palette`: Die Palette findet jede Aktion `panel.<id>.<aktion>` dieser Spec, in beiden Sprachen.
3. `labels_exist`: Jeder Verlaufstext aus 1.3 steht in `LABEL_KEYS` und in `session.ftl` (DE und EN).
4. `no_direct_reads`:
   - Kein Panel dieser Spec liest Dateien selbst (README 3.1).
   - Ausnahmen sind Systemdialoge und „In Ordner zeigen“.
   - Ein Test sucht in `app/src/panels/` nach `std::fs`.
