# Spec: Befehlsregistry und Menübefehle

> M6b, geschrieben von Opus. Grundlage: Plan 7.1 Nr. 7 und 12, 7.2, 7.7, `session-rpc.md`. Umsetzung der Registry in M7 (`app/src/commands/`), die Aktionen in dem Meilenstein, dessen Panel sie braucht. Gemeinsame Regeln: `README.md` Abschnitt 3.

## 1. Registry
- Jeder Befehl ist ein Eintrag `CommandSpec { id, title, keywords, shortcut, enabled_if, run }` in `app/src/commands/registry.rs`.
  - `id`: stabil, `<bereich>.<aktion>` in `snake_case`, Untermenüs mit weiterem Punkt (`pages.rotate.cw`). Die ID steht in Keymaps, angehefteten Befehlen und Tests; sie ändert sich nie.
  - `title`: Fluent-Schlüssel `cmd-<id>` mit `-` statt `.` und `_` (`cmd-pages-rotate-cw`). In der Befehlspalette steht davor der Menüname („Seiten: 90° rechts drehen“, Schlüssel `menu-<bereich>`).
  - `keywords`: Fluent-Schlüssel `cmd-<id>-keywords`, durch Leerzeichen getrennte Suchwörter in derselben Sprache; die Palette sucht zusätzlich in den Suchwörtern der anderen Sprache.
  - `shortcut`: Standardbelegung im Preset „Standard“. Das Preset „Ohne Einzeltasten“ ersetzt jede Einzeltaste `x` durch `Alt+x`, Ziffern `1`–`7` durch `Alt+1`–`Alt+7`, `F` durch `Alt+F` (WCAG 2.1.4).
  - `enabled_if`: Bedingung aus Abschnitt 2. Nicht verfügbare Befehle stehen ausgegraut in Menü und Palette, mit dem Grund im Tooltip (`cmd-why-<bedingung>`).
  - `run`: führt den Befehl aus (Abschnitte 3–12). Ein Befehl blockiert nie den UI-Thread; was länger dauert, ist eine Hintergrundaufgabe.
- **Untermenüs mit Liste** (Zuletzt geöffnet, Exportieren mit Profil, Markensatz anwenden, Bogenformat, Arbeitsbereich) sind ein Befehl mit Parameter (`file.open_recent { path }`). Die Palette zeigt jeden Listeneintrag als eigenen Treffer.
- **Parameterschema (4.9):** Befehle mit Werten (Drehen um, Skalieren auf Prozent, Zeile einfügen an) haben ein Parameterschema (`params: &[ParamSpec]`). Die Palette fragt fehlende Werte inline ab; das Verlauf-Panel zeigt sie als „Werte des letzten Schritts“.
- **Aliase:** Ein Eintrag `CommandSpec { id, alias_of: Some(<ziel>), … }` hat eigenen Menüort, Titel und eigenes Kürzel, führt aber die Aktion des Ziels aus und zeigt dessen Haken. Aliase in dieser Spec: `marks.toggle_all` → `view.overlay.marks`, `view.guides.show` → `view.overlay.guides`. Ein Alias zeigt nie auf einen Alias.
- **Ausführen:** Menü, Palette, Kürzel, Kontextmenü und Schaltflächen rufen denselben Eintrag. Ein Kontextmenü zeigt nur Befehle, die für das Objekt unter dem Zeiger verfügbar sind.
- **Fehler:** Scheitert ein Session-Aufruf, zeigt die App einen Toast mit `session-error-<code>` (Details aufklappbar). `stale` bei einem Menübefehl: der Befehl wird mit der neuen Revision nicht wiederholt; Toast „Der Auftrag hat sich geändert. Befehl erneut ausführen.“

## 2. Bedingungen (`enabled_if`)
| Name | wahr, wenn |
|---|---|
| `always` | immer |
| `doc` | ein Dokument ist aktiv |
| `writable` | `doc` und nicht schreibgeschützt geöffnet |
| `saved` | `doc` und das Dokument hat einen Pfad |
| `can_undo` / `can_redo` | Verlauf (Ausschnitt `history`) hat einen Schritt davor / danach, und keine Transaktion ist offen |
| `no_tx` | keine Transaktion offen (Geste, Ziehen im Zahlenfeld) |
| `no_export` | für das Dokument läuft kein Export (`list_tasks`) |
| `sel(<art>)` | Auswahl enthält mindestens ein Objekt der Art `source`, `page`, `product`, `part`, `layout`, `slot`, `mark` |
| `sel1(<art>)` | Auswahl enthält genau ein Objekt und es ist von dieser Art |
| `layout` | ein aktives Layout ist gesetzt (`active_layout`) |
| `gen(<arten>)` | Generator des aktiven Layouts ist eine der Arten `signature`, `step_repeat`, `cut_stack`, `nup`, `gang`, `tiling`, `manual` |
| `grid` | `gen(step_repeat, cut_stack, nup)` |
| `sheet_mode` | Ansichtsmodus Bogen im aktiven Fenster |
| `products(n)` | der Auftrag hat mindestens n Produkte |
| `data` | der Auftrag hat eine Datenquelle (`job.data`) |
| `records` | die Datenquelle ist geöffnet (Ausschnitt `records` verfügbar) |
| `clipboard` | die Zwischenablage enthält Spork-Objekte (Abschnitt 4.1) |
| `service` | der Hotfolder-Dienst ist erreichbar (`../hotfolder.md`) |
| `sep_worker` | der Separations-Worker ist installiert (M14) |
| `no_text_focus` | kein Eingabefeld hat den Tastaturfokus (für Einzeltasten) |
Bedingungen lassen sich mit `und` verknüpfen; die Tabellen schreiben `writable · sel(page)`. Jeder Befehl, der den Auftrag ändert, hat mindestens `writable · no_tx`; das steht in den Tabellen nicht noch einmal.

## 3. Datei (`file.*`)
| ID | Eintrag | Kürzel | Verfügbar | Ausführung |
|---|---|---|---|---|
| `file.new` | Neu | `Strg+N` | `always` | `new { name: <Fluent ui-untitled> }` → neues Dokument-Tab, Arbeitsbereich Ausschießen mit offenem Schnellstart-Panel (`panels-core.md` 11) |
| `file.new_from_template` | Neu aus Vorlage… | `Strg+Shift+N` | `always` | öffnet die Vorlagen-Galerie (Bibliothek, Tab Vorlagen, `panels-core.md` 7.4); dort: Vorlage, Dateien (Systemdialog) und Parameter → `start_task new_from_template { template, params, files }` |
| `file.open` | Öffnen… | `Strg+O` | `always` | Systemdialog (`*.spork`; `*.sporkpack` ab M11, L3) → `open { path, read_only: false, take_over_lock: false }`; Fehler `locked` → Rückfrage nach `files.md` 4 |
| `file.open_recent { path }` | Zuletzt geöffnet ▸ | – | `always` | Liste aus `settings.recent_files` (mit Vorschaubild, `files.md` 2.3), sonst wie `file.open`; fehlt die Datei: Toast und Eintrag „aus Liste entfernen“ |
| `file.close` | Schließen | `Strg+W` | `doc · no_tx` | ungespeichert: modale Rückfrage Speichern / Verwerfen / Abbrechen (7.1 Nr. 8) → `save` bzw. `close { doc, discard }` |
| `file.save` | Speichern | `Strg+S` | `writable · no_tx` | mit Pfad `save { doc, force: false }`; ohne Pfad wie `file.save_as`; `changed-on-disk` → Rückfrage nach `files.md` 3 |
| `file.save_as` | Speichern unter… | `Strg+Shift+S` | `doc · no_tx` | Systemdialog → `save_as { doc, path }` |
| `file.save_as_template` | Als Vorlage speichern… | – | `doc` | Seite „Vorlage speichern“ im rechten Dock (`panels-core.md` 7.5): ID, Name, Ebene, freigegebene Parameter → `save_template` |
| `file.pack` | Paket erstellen (.sporkpack)… | – | `doc` | Systemdialog → Aufgabe `pack` (**Lücke L3**); gepackt wird der aktuelle Stand, auch ungespeichert (`files.md` 5.2) |
| `file.add_sources` | Quellen hinzufügen… | `Strg+I` | `writable` | Systemdialog (PDF, JPEG, PNG, TIFF; Mehrfachauswahl) → `start_task add_sources { doc, files, part, at: None }`; `part` = Teil der ausgewählten Seite, sonst der erste Teil des Auftrags, sonst keiner |
| `file.replace_source` | Quelle ersetzen… | – | `writable · sel1(source)` | Systemdialog → `start_task replace_source { doc, source, file }` |
| `file.check_links` | Verknüpfungen prüfen | – | `doc` | `check_sources { doc }`; Ergebnis im Quellen-Panel, Toast „n Quellen fehlen, m geändert“ |
| `file.export` | Exportieren | `Strg+E` | `doc · no_export` | Ablauf nach `panels-domain.md` 11.4: Prüfung vor dem Export, Ziel, dann `start_task export { doc, profile: job.output.profile, dir }` |
| `file.export_profile { profile }` | Exportieren mit Profil ▸ | – | `doc · no_export` | Liste aus `list_assets { kind: output_profile }` → wie `file.export` mit diesem Profil |
| `file.export_proof.reader` / `.scheme` / `.dummy` | Proof exportieren ▸ Leseexemplar, Ausschießmuster, Falzdummy | – | `doc · no_export` | Systemdialog „Speichern“ (PDF) → `start_task export_proof { doc, proof, file }` |
| `file.export_data.jdf` / `.xjdf` / `.xjdf_zip` / `.ppf` / `.cut_dxf` / `.cut_svg` / `.cut_csv` / `.cut_plan` / `.report` / `.report_html` | Daten exportieren ▸ JDF 1.7, XJDF 2.x, XJDF-Paket, CIP3 PPF, Schnittdaten DXF/SVG/CSV, Schnittplan (PDF), Auftragsbericht (PDF, HTML) | – | `doc · no_export` | Systemdialog „Speichern“ → `start_task export_data { doc, formats: [<format>], dir: <datei> }`; Formate `jdf`, `xjdf` (Version aus `job.exports.jdf.version`), `xjdf_zip`, `ppf`, `cut_dxf`, `cut_svg`, `cut_csv`, `cut_plan`, `report`, `report_html` |
| `file.settings` | Einstellungen | `Strg+,` | `always` | Einstellungsseite (`shell.md` 11); auf macOS im App-Menü |
| `file.quit` | Beenden | `Strg+Q` | `always` | schließt alle Dokumente wie `file.close` (eine Rückfrage für alle ungespeicherten, mit Liste), beendet Worker und App; auf macOS im App-Menü |

## 4. Bearbeiten (`edit.*`)
| ID | Eintrag | Kürzel | Verfügbar | Ausführung |
|---|---|---|---|---|
| `edit.undo` | Rückgängig | `Strg+Z` | `can_undo` | `undo { doc }` |
| `edit.redo` | Wiederherstellen | `Strg+Shift+Z`, `Strg+Y` | `can_redo` | `redo { doc }` |
| `edit.last_step_values` | Werte des letzten Schritts ändern | – | `can_undo` | Verlauf-Panel zeigen, Fokus auf das erste Feld des jüngsten Eintrags (`panels-core.md` 9); Änderungen senden `replace_last` |
| `edit.cut` | Ausschneiden | `Strg+X` | `sel(slot)` mit `gen(manual)` oder `sel(mark)` | wie `edit.copy`, dann wie `edit.delete` in einer Transaktion `history-cut-items` |
| `edit.copy` | Kopieren | `Strg+C` | `sel(slot)` mit `gen(manual)` oder `sel(mark)` | Zwischenablage (4.1); ändert den Auftrag nicht |
| `edit.paste` | Einfügen | `Strg+V` | `clipboard · layout` | 4.2, Verlaufstext `history-paste-items` |
| `edit.duplicate` | Duplizieren | `Strg+D` | wie `edit.copy` | Kopie mit neuen IDs, um +5 mm in x und −5 mm in y versetzt (Bogenkoordinaten), eingefügt hinter dem Original; neue Objekte werden ausgewählt; `history-duplicate-items` |
| `edit.delete` | Löschen | `Entf` | Auswahl nicht leer | 4.3, Verlaufstext `history-delete-items` (ein Objekt: Text des Befehls) |
| `edit.select_all` | Alles auswählen | `Strg+A` | `doc` | `update_view select_all { scope }`; `scope` nach Fokus: Canvas → `slots_of_sheet`, Marken-Liste → `marks_of_layout`, Seiten-Panel → `pages` |
| `edit.select_none` | Auswahl aufheben | `Strg+Shift+A` | `doc` | `update_view select { items: [], mode: replace }` |
| `edit.invert_selection` | Auswahl umkehren | – | `doc` | `update_view invert_selection { scope }` (Fokus wie oben) |
| `edit.select_similar.same_page` / `.same_row` / `.same_column` / `.with_issues` / `.overrides` | Auswählen ▸ gleiche Seite, gleiche Zeile, gleiche Spalte, mit Prüfmeldung, alle Überschreibungen | – | `sel(slot)` (für `with_issues` und `overrides`: `layout`) | `update_view select_similar { to }` |
| `edit.command_palette` | Befehlspalette | `Strg+K` | `always` | `shell.md` 7 |
| `edit.shortcuts` | Tastenkürzel… | – | `always` | Einstellungsseite, Abschnitt Tastenkürzel (`shell.md` 8) |

### 4.1 Zwischenablage
- Inhalt: JSON `{ "spork_clipboard": 1, "layout": <id>, "slots": [SlotDef…], "marks": [MarkInstance…] }` als Text und, wo das System es kann, unter dem Typ `application/x-spork-items+json`. Marken mit `def: Library` bleiben Verweise; `Inline`-Definitionen werden kopiert.
- Kopiert werden ausgewählte Nutzen der freien Montage und ausgewählte Marken. Nutzen anderer Generatoren lassen sich nicht kopieren (sie folgen aus den Parametern).

### 4.2 Einfügen
- **Marken:** in das aktive Layout, je Marke `add_mark { layout, mark }` mit neuer ID, in einer Transaktion. Gleiche Position wie die Quelle; ist es dasselbe Layout, wird `overrides.anchor.offset` um +5 mm / −5 mm versetzt.
- **Nutzen:** nur in ein Layout mit `gen(manual)`: `set_property` auf `/generator/slots` mit der um die neuen Slots (neue IDs) verlängerten Liste. Gleiches Layout: versetzt wie bei Duplizieren.
- Danach ist das Eingefügte ausgewählt (`update_view select … replace`).

### 4.3 Löschen je Art
| Ausgewählt | Befehl |
|---|---|
| Marke | `remove_mark { layout, id }` |
| Nutzen der freien Montage | `set_property` `/generator/slots` ohne die gelöschten Slots |
| Nutzen anderer Generatoren | `set_slot_override` mit `hidden: true` (Nutzen bleibt leer; Hinweis-Toast „Nutzen ausgeblendet“, rückgängig über „Überschreibungen zurücksetzen“) |
| Seite | `remove_pages { ids }` |
| Quelle | `remove_source { id }` (Seiten der Quelle werden Platzhalter; die Engine meldet sie) |
| Layout | `remove_layout { id }` |
| Teil | `remove_part { id }` |
| Produkt | `remove_product { id }` |
| Hilfslinie (Fokus im Canvas) | `set_property` `/guides` ohne die Linie |
Gemischte Auswahl: alle Befehle in einer Transaktion. Gelöscht wird ohne Rückfrage, weil Rückgängig es zurückholt.

## 5. Auftrag (`job.*`)
| ID | Eintrag | Kürzel | Verfügbar | Ausführung |
|---|---|---|---|---|
| `job.info` | Auftragsinfo | – | `doc` | Inspector-Tab Auftrag zeigen und fokussieren |
| `job.add_part.cover` / `.body` / `.insert` / `.jacket` / `.flat` | Teil hinzufügen ▸ Umschlag, Inhalt, Beilage, Schutzumschlag, Planobogen | – | `writable` | `add_part { product, part }`; `product` = Produkt der Auswahl, sonst das einzige; ohne Produkt erst `add_product` (Transaktion `history-add-part`). Vorgaben: `spork_session::defaults::part(kind)` (Abschnitt 14, L6) |
| `job.new_layout.signature` / `.step_repeat` / `.cut_stack` / `.nup` / `.gang` / `.tiling` / `.manual` | Neues Layout ▸ Falzbogen/Signatur, Nutzen/Step & Repeat, Schneiden & Stapeln, N-up fortlaufend, Sammelform, Kacheln/Poster, Freie Montage | – | `writable` | `add_layout { layout: defaults::layout(kind, job, settings) }`, dann `update_view show { layout, sheet: 0, side: front }` |
| `job.suggest` | Layout-Vorschläge… | `Strg+L` | `writable` | Panel Layout-Vorschläge öffnen und `start_task suggest` (`panels-core.md` 10) |
| `job.apply_template` | Vorlage anwenden… | – | `writable` | Vorlagen-Galerie im Modus „Anwenden“; gewählt → `instantiate_template` (**L2**), dann `begin_tx { label: history-apply-template }`, `replace_job`, `commit_tx` |
| `job.duplicate_layout` | Layout duplizieren | – | `layout` | `duplicate_layout { id: active_layout, new_id }`, dann `show` auf das neue Layout |
| `job.delete_layout` | Layout löschen | – | `layout` | `remove_layout { id: active_layout }` |
| `job.distribute_pages` | Seiten auf Layouts verteilen… | – | `doc` | Inspector-Tab Auftrag, Sektion Layouts mit der Zuordnung je Layout (`panels-core.md` 5.4) |
| `job.data.source` | Variable Daten ▸ Datenquelle… | – | `writable` | Systemdialog (CSV, TSV, XLSX) → `set_property` Job `/data`, dann `start_task open_data` |
| `job.data.fields` / `.preview` / `.check` | Variable Daten ▸ Felder, Datensatz-Vorschau, Datensatzprüfung | – | `data` | Panel Variable Daten mit dem Reiter (`panels-domain.md` 3) |
| `job.check` | Prüfen | `Strg+Shift+P` | `doc` | `validate { doc }`, Panel Prüfungen zeigen |
| `job.stats` | Statistik & Kosten | – | `doc` | Panel Statistik & Kosten zeigen |

## 6. Seiten (`pages.*`)
Gilt für die ausgewählten Seiten; bei ausgewählten Nutzen für deren Seiten. Mehrere Seiten: eine Transaktion mit dem Verlaufstext des Befehls.
| ID | Eintrag | Kürzel | Verfügbar | Ausführung |
|---|---|---|---|---|
| `pages.add` | Seiten hinzufügen… | – | `writable` | wie `file.add_sources`, mit `part` und `at` hinter der letzten ausgewählten Seite; `after` = diese Seite (Platz im Pool) |
| `pages.insert_blank` | Leerseite einfügen | `Strg+Shift+B` | `writable` | `add_pages { pages: [Leerseite], part, at }` hinter der letzten ausgewählten Seite, sonst am Ende des aktiven Teils |
| `pages.replace` | Seite ersetzen durch… | – | `sel1(page)` | Seitenwahl (`PageRefField`, Quelle und Seite) → `set_property` Seite `/kind` = `content { source, page_index }`; „Datei hinzufügen…“ in der Seitenwahl startet erst `add_sources` (eigener Verlaufsschritt) |
| `pages.move_to` | Verschieben nach… | – | `sel(page)` | Feld „Zielposition“ (1 bis Anzahl im Bezugsbereich, `panels-core.md` 3.4); ausgeführt wie das Umordnen im Panel Seiten (`panels-core.md` 3.5): Gruppierung „keine“ `move_pages { pages, to }`, „nach Teil“ `set_part_pages`; danach scrollt das Raster zum Ziel und fokussiert die erste verschobene Seite (U4) |
| `pages.duplicate` | Duplizieren | – | `sel(page)` | `add_pages` mit Kopien (neue IDs) direkt hinter den Originalen, im selben Teil; `history-duplicate-pages` |
| `pages.delete` | Löschen | – | `sel(page)` | `remove_pages { ids }` |
| `pages.reverse` | Reihenfolge umkehren | – | `doc` | ausgewählte Seiten (sonst alle des aktiven Teils) in ihrem Teil umkehren: `set_part_pages`; `history-reverse-pages` |
| `pages.assign_part { part }` / `pages.assign_part.new` | Teil zuweisen ▸ vorhandener Teil, neuer Teil aus Auswahl | – | `sel(page)` | aus den bisherigen Teilen entfernen und an den Zielteil anhängen (`set_part_pages` je Teil); neuer Teil: `add_part` mit diesen Seiten; `history-assign-part` |
| `pages.split_spreads` | Doppelseiten teilen… | – | `sel(page)` | Popover mit Vorschau der Hälften → `split_spreads { pages }` |
| `pages.rotate.cw` / `.ccw` / `.r180` / `.auto` | Drehen ▸ 90° rechts, 90° links, 180°, automatisch nach Format | `Strg+R` / `Strg+Shift+R` / – / – | `sel(page)` | `set_property` Seite `/adjust/rotate` (Viertelumdrehung addiert); `auto`: 90° rechts, wenn Seite und Nutzen verschiedene Ausrichtung haben, sonst 0 |
| `pages.scale.none` / `.fit` / `.fill` / `.stretch` / `.percent { percent }` | Skalieren ▸ Originalgröße, Einpassen, Füllen, Strecken, Prozent… | – | `sel(page)` | `set_property` `/adjust/scale` |
| `pages.edit_boxes` | Seitenboxen bearbeiten | – | `sel1(page)` | Inspector-Tab Seite, Sektion Boxen |
| `pages.bleed.mirror` / `.stretch` / `.scale` / `.remove` | Anschnitt erzeugen ▸ Spiegeln, Strecken, Skalieren, entfernen | – | `sel(page)` | `set_property` `/adjust/bleed_source` = `generate { mode }` bzw. `none` |
| `pages.set_as_back` | Als Rückseite aller Nutzen setzen | – | `sel1(page) · gen(step_repeat)` | `set_property` Layout `/generator/back` = `same_page { page }` |
| `pages.reset_adjust` | Seitenanpassungen zurücksetzen | – | `sel(page)` | `set_property` `/adjust` = Standardwerte (`PageAdjust::default()`) |
| `pages.open_source` | Quelldatei in Standard-Anwendung öffnen | – | `sel1(page)` oder `sel1(source)` | Systemaufruf mit dem Pfad der Quelle; keine Session-Änderung |

## 7. Bogen (`sheet.*`)
Wirkt auf das aktive Layout (`active_layout`) und seine Bogeneinstellungen (`/sheet/…`).
| ID | Eintrag | Kürzel | Verfügbar | Ausführung |
|---|---|---|---|---|
| `sheet.press_paper` | Presse & Papier… | – | `layout` | Inspector-Tab Bogen, Sektion Presse & Papier |
| `sheet.format { format }` / `sheet.format.from_layout` | Bogenformat ▸ | – | `layout` | Liste aus `list_assets { kind: sheet_format }` → `set_property` `/sheet/sheet_size` = `fixed { size }`; „aus dem Layout“ → `from_layout` |
| `sheet.orientation` | Hoch/Quer | – | `layout` | `set_property` `/sheet/orientation` umschalten |
| `sheet.work_style.simplex` / `.work_and_back` / `.work_and_turn` / `.work_and_tumble` / `.perfecting` / `.work_and_twist` | Druckart ▸ Einseitig, Schön- und Widerdruck, Umschlagen, Umstülpen, Perfektor, Umschlagen mit Drehen | – | `layout` | `set_property` `/sheet/work_style` |
| `sheet.plate` | Platte (CTP)… | – | `layout` | Inspector-Tab Bogen, Sektion Platte |
| `sheet.slots.insert_row` / `.insert_col` / `.delete_row` / `.delete_col` | Nutzen ▸ Zeile/Spalte einfügen, löschen | – | `grid` | `set_property` `/generator/rows` bzw. `/cols` ± 1 (`Count::Fixed`, mindestens 1); bei `col_widths`/`row_heights` wird die Liste mitgeführt (neue Zeile/Spalte mit dem Wert der ausgewählten), Transaktion `history-grid-size` |
| `sheet.slots.duplicate_right` / `.duplicate_below` | Nutzen ▸ neben/unter duplizieren | – | `gen(manual) · sel(slot)` | Kopien rechts bzw. unter dem Umriss der Auswahl, Abstand = `layout.gutters`; `set_property` `/generator/slots` |
| `sheet.slots.rotate { degrees }` | Nutzen ▸ drehen | – | `sel(slot)` | freie Montage: `rotation` der Slots; sonst `set_slot_override` mit `rotation`; `history-rotate-slots` |
| `sheet.slots.swap` | Nutzen ▸ Seiten tauschen | – | genau zwei `slot` | `swap_slots` (**L1**) |
| `sheet.slots.fit_to_page` | Nutzen ▸ Größe an Seite anpassen | – | `gen(manual) · sel(slot)` | `trim_rect` jedes Slots auf das Endformat seiner Seite (um die Mitte), `set_property` `/generator/slots` |
| `sheet.align.left` / `.center_h` / `.right` / `.top` / `.center_v` / `.bottom` / `.distribute_h` / `.distribute_v` | Ausrichten & Verteilen ▸ links, horizontal mittig, rechts, oben, vertikal mittig, unten, horizontal verteilen, vertikal verteilen | – | `gen(manual)` und mindestens zwei `slot` (verteilen: drei) | Bezug in den Werkzeugoptionen: Auswahl, Bogen oder druckbarer Bereich (`canvas.md` 6.2); `set_property` `/generator/slots`; `history-align-slots` |
| `sheet.fold_scheme` | Falzschema… | – | `gen(signature)` | Arbeitsbereich Falzen, Falzschema-Editor mit dem Schema des Layouts |
| `sheet.signature_plan` | Signaturplan… | – | `gen(signature)` | Arbeitsbereich Falzen, Signaturplan-Tabelle |
| `sheet.creep` | Bundzuwachs… | – | `gen(signature)` | Arbeitsbereich Falzen, Bundzuwachs-Tabelle |
| `sheet.duplex_registration` | Duplex-Passerkorrektur… | – | `layout` | Panel Duplex-Passerkorrektur (`panels-domain.md` 13) |
| `sheet.reset_overrides` | Überschreibungen zurücksetzen | – | `layout` | `clear_slot_overrides { layout, slots }`; `slots` = ausgewählte Nutzen, sonst alle |
| `sheet.next` / `sheet.previous` | Nächster/Vorheriger Bogen | `Bild↓` / `Bild↑` | `layout` | `update_view step_sheet { delta: ±1 }` |
| `sheet.first` / `sheet.last` | Erster/Letzter Bogen | `Pos1` / `Ende` | `layout · no_text_focus` | `update_view first_sheet` / `last_sheet` |
| `sheet.flip` | Vorder/Rück umschalten | `F` | `layout · no_text_focus` | `update_view flip_side` |

## 8. Marken (`marks.*`)
| ID | Eintrag | Kürzel | Verfügbar | Ausführung |
|---|---|---|---|---|
| `marks.apply_set { set }` | Markensatz anwenden ▸ | – | `writable` | Liste aus `list_assets { kind: mark_set }` → `set_property` Job `/mark_sets` (Satz angehängt; schon vorhanden: nichts) |
| `marks.add.<art>` | Marke hinzufügen ▸ (Gruppen nach 7.7) | – | `layout` | `add_mark { layout, mark }` mit neuer ID; Definition nach `panels-domain.md` 2.4 (eingebaute Marke der Bibliothek oder Vorgabe inline); bei `registration` zwei Instanzen in einer Transaktion (`history-add-marks`, `panels-domain.md` 2.4.1); danach Marke ausgewählt, Inspector-Tab Marke. Arten: `crop`, `bleed`, `fold`, `collating`, `registration`, `center`, `side_lay`, `gripper`, `color_bar`, `sheet_info`, `text`, `numbering`, `barcode`, `shape`, `image`, `pdf`, `cutter_registration` |
| `marks.save_set` | Markensatz speichern… | – | `layout` | Seite „Markensatz speichern“ (ID, Name, Ebene; ausgewählte Marken, sonst alle des Layouts) → `save_asset { asset: mark_set, layer }` |
| `marks.toggle_all` | Alle Marken ein/aus | `Strg+Shift+M` | `doc` | Alias von `view.overlay.marks` (Abschnitt 1; Anzeige, kein Verlaufsschritt) |
| `marks.stacking.above` / `.below` | Über/unter dem Seiteninhalt anordnen | – | `sel(mark)` | Bibliotheksmarke: `set_property` Marke `/overrides` (ganzer Patch mit `stacking`); Inline-Marke: `/def/def/stacking` (`panels-domain.md` 2.4.2) |
| `marks.library` | Marken-Bibliothek | – | `always` | Bibliothek zeigen, Tab Marken |

## 9. Ansicht (`view.*`)
Ansichtsbefehle ändern nie den Auftrag. Was nur das Fenster betrifft, hält die App je Fenster (`session-rpc.md` 7.1).
| ID | Eintrag | Kürzel | Verfügbar | Ausführung |
|---|---|---|---|---|
| `view.zoom_in` / `view.zoom_out` | Zoom ▸ Vergrößern, Verkleinern | `Strg+Plus` / `Strg+Minus` | `doc` | Viewport-Stufe ± (Canvas-Kern `Viewport::zoom_step` um die Mitte) |
| `view.zoom_fit` / `view.zoom_100` / `view.zoom_selection` | Zoom ▸ Einpassen, 100 %, Auswahl | `Strg+0` / `Strg+1` / `Strg+2` | `doc` | Canvas-Kern `fit`, `zoom_to(1 px = 1 pt · Bildschirmfaktor)`, `fit` auf den Umriss der Auswahl |
| `view.mode.sheet` / `.overview` / `.reader` / `.scheme` / `.output_preview` / `.separations` / `.3d` | Ansichtsmodus ▸ Bogen, Übersicht, Leseansicht, Ausschießmuster, Ausgabevorschau, Separationen, 3D | `1`–`7` | `doc · no_text_focus` (Separationen: `sep_worker`) | `canvas.md` 2 |
| `view.side.front` / `.back` / `.side_by_side` / `.see_through` | Vorder/Rück ▸ | – | `layout` | Vorder/Rück: `update_view show { …, side }`; nebeneinander und durchscheinend je Fenster (`Arrangement`) |
| `view.overlay.<name>` / `view.overlay_preset.minimal` / `.standard` / `.all` | Anzeigen ▸ | – | `doc` | Einblendungen nach `canvas.md` 4; je Fenster, gespeichert im Arbeitsbereich-Zustand. Namen: `thumbnails`, `folios`, `bleed`, `dimensions`, `cut_lines`, `fold_lines`, `marks`, `printable`, `gripper`, `grain`, `creep`, `head`, `rulers`, `guides`, `grid`, `issues`, `navigator` |
| `view.snap.guides` / `.slots` / `.paper` / `.centres` / `.printable` | Ausrichten an ▸ | – | `doc` | `SnapSettings` des Fensters umschalten |
| `view.guides.show` / `view.guides.lock` / `view.guides.clear` | Hilfslinien ▸ anzeigen, sperren, alle löschen | – | `layout` | anzeigen: Alias von `view.overlay.guides`; sperren: `set_property` `/guides` mit `locked: true` für alle (erneut: alle entsperrt), `history-guide`; alle löschen: `/guides` = `[]` |
| `view.ruler_origin.sheet_bottom_left` / `.sheet_top_left` / `.plate_bottom_left` / `.plate_top_left` / `.printable_bottom_left` / `.printable_top_left` | Lineal-Ursprung ▸ Bogen, Platte, druckbarer Bereich, je unten links oder oben links | – | `always` | `set_settings` mit `ruler_origin` |
| `view.theme.dark` / `.light` / `.system` / `.high_contrast` | Thema ▸ | – | `always` | `set_settings` mit `theme`; sofort wirksam (7.1 Nr. 14) |
| `view.ui_scale { percent }` | UI-Skalierung ▸ 80, 90, 100, 110, 125, 150, 175, 200 % | `Strg+Alt+Plus` / `Strg+Alt+Minus` | `always` | `set_settings` mit `ui_scale` |
| `view.focus_mode` | Fokusmodus | `Umschalt+Leertaste` | `no_text_focus` | Docks aus- und einblenden (`shell.md` 4.4) |
| `view.fullscreen` | Vollbild | `F11` (macOS `Strg+Ctrl+F`) | `always` | Fenster des Systems im Vollbild |

## 10. Fenster (`window.*`)
| ID | Eintrag | Kürzel | Verfügbar | Ausführung |
|---|---|---|---|---|
| `window.workspace { id }` | Arbeitsbereich ▸ Liste | `Strg+Alt+1`–`7` für die Standard-Arbeitsbereiche | `always` | `shell.md` 4 |
| `window.workspace.save_as` / `.reset` / `.manage` | Arbeitsbereich ▸ speichern unter, zurücksetzen, verwalten | – | `always` | `shell.md` 4.3 |
| `window.panel { panel }` | Panels ▸ (alle Panels aus 7.4) | – | `always` | Panel zeigen (ist es offen: Fokus); Haken für offene Panels |
| `window.new` | Neues Fenster | `Strg+Shift+W` | `doc` | zweites Fenster mit Canvas (`shell.md` 10) |
| `window.reset_layout` | Layout zurücksetzen | – | `always` | aktiven Arbeitsbereich auf seinen gespeicherten Stand |

## 11. Automatisierung (`automation.*`)
| ID | Eintrag | Verfügbar | Ausführung |
|---|---|---|---|
| `automation.hotfolders` | Hotfolder verwalten | `always` | Arbeitsbereich Automatisierung (auch ohne Auftrag), Hotfolder-Liste |
| `automation.service_start` / `automation.service_stop` | Dienst starten/stoppen | `always` / `service` | Dienststeuerung des Systems (`../hotfolder.md` 9.3); Stoppen beendet auch die Laufzeit im Programm |
| `automation.run_in_app` | Im Programm ausführen | `always` | Laufzeit im Programm starten, wenn keine Hotfolder laufen (`../hotfolder.md` 9.2) |
| `automation.queue` | Warteschlange & Protokoll | `service` | Arbeitsbereich Automatisierung (auch ohne Auftrag), Warteschlange |
| `automation.copy_cli` | CLI-Befehl für diesen Auftrag kopieren | `saved` | Text `spork impose "<auftrag>" -o "<ordner>"` (Pfade mit Anführungszeichen nach System) in die Zwischenablage; Toast |
| `automation.export_job_schema` | Job-JSON-Schema exportieren | `always` | Systemdialog → schreibt das eingebaute Schema (`spork_model::schema::job()`), dasselbe wie `spork schema job` |
Die Anfragen an den Dienst stehen in `../hotfolder.md`.

## 12. Hilfe (`help.*`)
| ID | Eintrag | Kürzel | Ausführung |
|---|---|---|---|
| `help.context` | Kontexthilfe | `F1` | Handbuchseite zum fokussierten Panel oder Feld (`files.md` 8) |
| `help.manual` | Handbuch | – | Startseite des lokalen Handbuchs |
| `help.shortcuts` | Tastenkürzel-Übersicht | `Strg+/` | Übersicht der aktiven Keymap als Seite im rechten Dock, durchsuchbar |
| `help.tour` | Einführungstour | – | `files.md` 7 |
| `help.examples` | Beispielaufträge | – | Arbeitsbereich Start, Abschnitt Beispielaufträge |
| `help.whats_new` | Was ist neu | – | Release-Notes der installierten Version (lokal) |
| `help.report_bug` | Fehler melden | – | `files.md` 9.2 |
| `help.diagnostics` | Diagnosepaket erstellen | – | `files.md` 9.1 |
| `help.clear_cache` | Cache leeren | – | `files.md` 10 (**L4**) |
| `help.check_updates` | Nach Updates suchen | – | eine Prüfung auf Wunsch, auch wenn `update_check` aus ist (ADR-0012); Ergebnis als Toast |
| `help.licenses` | Lizenzen & Drittsoftware | – | Seite mit Lizenz, Drittsoftware-Hinweisen und Schriftlizenzen |
| `help.about` | Über | – | Version, Commit, Lizenz, Projektseite; auf macOS im App-Menü |
Alle Hilfe-Befehle sind immer verfügbar.

## 13. Befehle ohne Menüeintrag
| ID | Kürzel | Ausführung |
|---|---|---|
| `tool.select` / `.hand` / `.zoom` / `.assign` / `.transform` / `.mark` / `.guide` / `.measure` / `.text` | `V` `H` `Z` `A` `T` `M` `G` `I` `X` (`no_text_focus`) | `update_view tool { tool }`; `Leertaste` gedrückt halten = Hand vorübergehend (Canvas-Kern) |
| `panel.focus_next` / `panel.focus_previous` | `F6` / `Umschalt+F6` | Tastaturfokus zum nächsten Panel (7.9) |
| `doc.next_tab` / `doc.previous_tab` | `Strg+Tab` / `Strg+Umschalt+Tab` | Dokument-Tab wechseln |
| `canvas.guide.lock` / `canvas.guide.delete` | – | Kontextmenü einer Hilfslinie (`canvas.md` 9): diese Linie sperren/entsperren bzw. löschen; `set_property` `/guides`, `history-guide` |
| `canvas.block.align.center` / `.gripper` / `.side_lay` | – | Kontextmenü eines Blocks: `set_property` Layout `/alignment` = `{ kind }`, `history-move-block` |
| `canvas.edit_value` | `Eingabe` auf Steg oder Block | öffnet das Inline-Maß (`canvas.md` 7) |
| `view.units.mm` / `.cm` / `.in` / `.pt` | – | Kontextmenü des Lineals: `set_settings` mit `units` |
Werkzeuge stehen in der Palette unter „Werkzeug: …“.

## 14. Lücken der Session-Schnittstelle
Diese Anfragen fehlen in M6b. Sie kommen im genannten Meilenstein in `spork-session` dazu, mit Spec-Abschnitt in `session-rpc.md`, Verlaufstexten DE/EN und Tests. `spork-session` gehört nicht zu den Crates, deren Semantik Block B nicht ändern darf. Was Engine, Modell, Komposition oder Exporte brauchen, steht nicht hier, sondern als Anforderung in `../engine-backlog.md` (E1–E11).
| Nr. | Anfrage | Wirkung | Meilenstein |
|---|---|---|---|
| L1 | `assign_pages { doc, layout, sheet, pages, targets, if_revision }`, `swap_slots { doc, layout, sheet, a, b, if_revision }` | Seiten zuweisen und tauschen nach `../canvas.md` Abschnitt 9; ein Verlaufsschritt (`history-assign-pages`, `history-swap-slots`) | M8b (erledigt) |
| L2 | `instantiate_template { doc, template, params }` → `job { job }` | wendet eine Vorlage auf Quellen und Seiten des offenen Auftrags an (`spork_library::instantiate` mit den Analysen der Session); ändert nichts, der Client übernimmt mit `replace_job` | M9 |
| L3 | Aufgabe `pack { doc, file, allow_missing }`; `open { …, unpack_to? }` liest `.sporkpack` | Paket mit Auftrag, Quellen, Datenquelle und eingebetteten Presets schreiben bzw. entpacken und öffnen (Zip-Slip-Schutz, `files.md` 5); neue Fehlercodes `pack-invalid`, `source-missing`, Arbeitsschritt `task-step-pack` | M11 |
| L4 | `clear_caches { analysis }` | leert den Analyse-Cache der Session (die App leert ihren Kachel-Cache selbst) | M11 |
| L5 | Anfragen an den Hotfolder-Dienst | `../hotfolder.md` | M12 |
| L6 | Modul `spork_session::defaults` (kein RPC) | reine Funktionen `layout(&LayoutDefaults { kind, id, part, job, press, paper, trim })`, `part(kind, id)`, `mark(kind)` mit den Vorgaben aus `panels-core.md` 5.5 und `panels-domain.md` 2.4; getestet | M9 |
| L7 | Wiederherstellung, Einstellungsfelder, Bibliothek neu laden, Assets importieren/exportieren, Quellen suchen und neu verknüpfen | `files.md` 1.3, Anforderungen A1–A8 | M11 |
| L8 | Ausschnitt `analysis { source }` → `SourceMeta` und `PreflightReport` der Quelle | Seitenrahmen für Kacheln und Hover-Karte, Formate, Farben und Schriften im Quellen-Panel (`canvas.md` 2, 6) | M8b (erledigt) |
| L9 | Aufgabe `preview_sheet { doc, layout, sheet }` → `done { files: [pdf] }`; dazu im CLI-Worker die Auswahl eines Bogens beim Komponieren (`impose --sheet N`) | Ausgabevorschau (`canvas.md` 2); die Semantik der Ausgabe bleibt unverändert | M8b (erledigt) |
| L10 | `locate_pages { doc, pages }` → je Seite die Liste ihrer Stellen `(layout, sheet, side, slot)`, aus `Placement.logical_page` des Engine-Ergebnisses; eine Anfrage für alle sichtbaren Seiten | Doppelklick in der Leseansicht springt zum Nutzen; Hinweis „in Layout X“ im Seiten-Panel | M8b (erledigt) |
L11 (`set_property` auf Job `/data`) und PD1 (`/overrides`) sind in M6b erledigt (`../session-rpc.md` 4.2).
L1, L8, L9 und L10 sind in M8b erledigt: `../session-rpc.md` 4.2a (Zuweisen und Tauschen), 5 (`analysis`), 5.2 (Seiten finden) und 8.2 (`preview_sheet`), `../cli.md` (`impose --sheet N`).

Weitere Session-Lücken der Panels: PC1–PC4 und PC8 in `panels-core.md` 1.3, PD2–PD11 in `panels-domain.md` 1.4 (dort nur die Session-Anteile; Engine-Anteile stehen im Backlog). Sie gelten wie die Tabelle oben: Spec-Abschnitt in `session-rpc.md`, Verlaufstexte DE/EN, Tests.

Neue Verlaufstexte aus dieser Spec: `history-cut-items`, `history-paste-items`, `history-duplicate-items`, `history-delete-items`, `history-duplicate-pages`, `history-reverse-pages`, `history-assign-part`, `history-grid-size`, `history-rotate-slots`, `history-align-slots`, `history-assign-pages`, `history-swap-slots`; aus `files.md`: `history-relink-sources`, `history-source-pages`.

## 15. Abnahmetests
1. `every_menu_entry_is_registered`: Die Menüs aus 7.7 (Datei bis Hilfe) gegen die Registry; jede ID kommt genau einmal vor (ein Alias ist ein eigener Eintrag und zählt nicht als Wiederholung seines Ziels), jeder Eintrag hat Titel und Suchwörter in DE und EN.
2. `every_command_is_in_the_palette`: Die Palette findet jeden Befehl über seinen Titel, in beiden Sprachen.
3. `no_single_keys_preset`: Im Preset „Ohne Einzeltasten“ hat kein Kürzel eine Taste ohne `Strg`, `Alt` oder `Cmd`, außer Funktions-, Pfeil- und Bildtasten.
4. `no_conflicts`: In keinem Preset haben zwei Befehle dasselbe Kürzel im selben Fokusbereich.
5. Je Befehl, der den Auftrag ändert, ein Test mit MockSession, der die gesendeten Anfragen prüft (Befehl, Pointer, Wert, Verlaufstext, `if_revision`).
6. `disabled_with_reason`: Für jede Bedingung aus Abschnitt 2 ein Befehl im ausgegrauten Zustand mit Tooltip-Text.
