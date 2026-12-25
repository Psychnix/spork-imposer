# Spec: Session-Schnittstelle (Session-RPC)

> M6b, geschrieben von Opus. Grundlage: Plan 3.3, 3.4, 4.9, ADR-0014, ADR-0015, ADR-0016. Die Typen stehen in `crates/spork-session/src/rpc.rs` und den dort genannten Modulen; diese Spec legt ihre Bedeutung fest. Code-Bezeichner sind englisch, die Methoden heißen in JSON wie die Varianten in `snake_case`.

## 1. Grundsätze
1. **Eine Schnittstelle, viele Wege.** Die App ruft die Session im selben Prozess über einen eigenen Thread auf (`SessionHandle`, Abschnitt 11). Der Socket des Dienstes und eine spätere REST-API serialisieren dieselben Typen als JSON. Es gibt keine Methode, die nur ein Weg kennt.
2. **Die Oberfläche wartet nie auf den Kern.** Jede Anfrage bekommt eine Antwort, aber der UI-Thread blockiert nicht darauf. Dauert etwas länger als rund 50 ms (Analyse, Export, Auto-Planung, Datenquelle öffnen), ist es eine Hintergrundaufgabe (Abschnitt 8).
3. **Reihenfolge.** Die Session bearbeitet Anfragen in der Reihenfolge, in der sie ankommen. Die Ereignisse einer Anfrage folgen ihrer Antwort; Ereignisse kommen nie vor der Antwort der Anfrage, die sie ausgelöst hat.
4. **Den Auftrag ändern nur Befehle** (`Command`, 4.9). Alles andere (Ansichtszustand, Einstellungen, Bibliothek) ändert den Auftrag nie und erzeugt keinen Verlaufseintrag.
5. **Determinismus (ADR-0016).** Bei gleichem Auftrag, gleicher Analyse, gleicher Bibliothek und gleichem `RenderContext` liefert die Session dieselben Ausschnitte, Byte für Byte. Zeit und Zufall gibt es nur an zwei Stellen: neue IDs (UUID v7) und der `RenderContext` (Abschnitt 6.3).
6. **Kein Panel greift an der Session vorbei** auf Engine, Dateien oder Worker zu (3.4). Ausnahmen: Dateidialoge des Systems, das Öffnen einer Datei in einer anderen Anwendung und der Kachel-Dienst der App, der Seitenbilder direkt bei den Render-Workern anfordert (Plan 3.3 „Kachel-Weg“, `ui/canvas.md` Abschnitt 3); Pixel gehen nie durch die Session.

## 2. Nachrichten
- **`Request`** – Anfrage, Feld `method` mit Parametern in `params`.
- **`Response`** – Antwort, Feld `kind`. Fehler sind `RpcError { code, message, holder? }`; `code` ist stabil und hat den Fluent-Text `session-error-<code>`, `message` ist technisch und englisch.
- **`Event`** – Ereignis für alle Empfänger (alle Fenster, entfernte Clients), Feld `event`.
- Über einen Transport werden Anfragen mit einer Nummer versehen (`RequestId`, vom Client vergeben, nur eindeutig je Verbindung). Die Antwort trägt dieselbe Nummer. Ereignisse tragen keine.
- Das JSON-Schema aller Nachrichten liegt in `schema/session.schema.json` (`spork schema session`, erzeugt mit `cargo xtask gen-schema`).

## 3. Dokumente
Unverändert seit M2: `list_documents`, `new`, `open`, `save`, `save_as`, `close`. Neu:
- **Schreibgeschützt** (`open { read_only: true }`): Das Dokument nimmt keine Änderung an. `dispatch`, `begin_tx`, `replace_last`, `undo`, `redo`, `goto_history`, `save` und die Aufgaben `add_sources`, `replace_source` und `relink_sources` scheitern mit `read-only`; Ausschnitte, Ansichtszustand, Prüfungen und Exporte gehen. `save_as` schreibt eine Kopie mit eigener Sperrdatei; danach ist das Dokument beschreibbar.
- **`new_from_template { template, params, files }`** – Auftrag aus einer Vorlage der Bibliothek (`template` = Asset-ID). Die Dateien werden zuerst analysiert; deshalb ist das eine Aufgabe (Abschnitt 8, `TaskSpec::NewFromTemplate`). Das Ergebnis ist ein neues Dokument mit leerem Verlauf.
- **`check_sources { doc }`** – prüft für jede Quelle, ob die Datei da ist und ob Größe und Änderungszeit noch stimmen; bei Abweichung zusätzlich die SHA-256. Antwort `sources_checked { revision, sources: [{ id, status, path }] }` mit `status` = `ok` | `missing` | `changed` und `path` = geprüfte Datei (relativ zur Auftragsdatei, falls dort vorhanden, sonst absolut). Geänderte Status werden als `SetProperty` auf `/status` der Quelle gesetzt, alle zusammen in einem Verlaufsschritt „Verknüpfungen geprüft“ (`history-check-sources`); so bleibt der Auftrag die einzige Wahrheit. Ist gerade eine Transaktion offen (Geste) oder ist das Dokument schreibgeschützt, werden die Status nur gemeldet. Die App ruft das beim Öffnen, bei „Verknüpfungen prüfen“ und wenn das Fenster den Fokus bekommt; es gibt keine Dateibeobachtung im Hintergrund.
  - **Ab M11b:** Jeder Eintrag nennt zusätzlich `size` und `modified` (Millisekunden) der geprüften Datei, falls vorhanden; die App merkt sich damit „Ignorieren“ bis zur nächsten Änderung. Fehlen relativer und absoluter Pfad, wird `<Auftragsordner>/<Dateiname>` geprüft (A8): Stimmt die SHA-256, setzt derselbe Verlaufsschritt `/path_abs`, `/path_rel` und `/status`, gemeldet wird `ok`. In einem schreibgeschützten Dokument und während einer offenen Transaktion entfällt diese Suche; die Quelle bleibt `missing`, weil Export und Vorschau nur die gespeicherten Pfade lesen. Eine gleichnamige Datei mit anderem Inhalt bleibt unbeachtet.
- **`find_sources { doc, dir }`** (ab M11b, A6) – sucht für jede fehlende oder geänderte Quelle in `dir` nach Kandidaten; Antwort `source_candidates { items: [{ source, path, match }] }`. `match` = `same_hash` (gleiche Größe und SHA-256) vor `same_name` (gleicher Dateiname). Tiefe höchstens 3 (Dateien in `dir` sind Ebene 1), höchstens 10 000 Dateien, gelesen wird nur bei gleicher Größe; Verknüpfungen auf Ordner werden nicht verfolgt; die Reihenfolge ist fest (sortierte Pfade). Ändert nichts.

## 4. Befehle, Transaktionen, Revisionen
### 4.1 Revision
- Jedes Dokument hat eine **Revision** (`u64`, beginnt beim Öffnen mit 0). Jede Änderung des Auftrags erhöht sie um 1, auch innerhalb einer Transaktion, auch Undo, Redo, Sprung im Verlauf und Abbrechen einer Transaktion. Speichern ändert sie nur, wenn das Einbetten der Presets den Auftrag ändert.
- Ansichtszustand, Einstellungen und Bibliothek haben keine Revision.
- **Antworten mit Daten tragen die Revision**, zu der die Daten gehören (`slice`, `issues`, `done`). Der Client verwirft eine Antwort, deren Revision kleiner ist als die höchste, die er für dieses Dokument schon gesehen hat (Race-Schutz beim Ziehen).
- **Bedingte Befehle:** `dispatch`, `replace_last` und `begin_tx` nehmen optional `if_revision`. Stimmt sie nicht mit der aktuellen Revision überein, scheitert die Anfrage mit `stale` und nichts ändert sich. Der Inspector setzt `if_revision` auf die Revision, aus der er das Feld angezeigt hat; so überschreibt eine Eingabe nie eine Änderung, die der Bediener noch nicht gesehen hat. Gesten im Canvas setzen es beim `begin_tx`, danach nicht mehr.

### 4.2 Befehle
Die Befehle aus M2 bleiben (`set_property`, `add_source`, `remove_source`, `add_pages`, `remove_pages`, `split_spreads`, `set_part_pages`, `add_product`, `remove_product`, `add_part`, `remove_part`, `add_layout`, `remove_layout`, `move_layout`, `add_mark`, `remove_mark`, `set_slot_override`, `clear_slot_override`, `replace_job`). Neu für die Oberfläche:
| Befehl | Wirkung | Verlaufstext |
|---|---|---|
| `move_pages { pages, to }` | verschiebt Seiten im Seitenpool an die Position `to` (vor die Seite, die dort steht, gezählt ohne die verschobenen); die Reihenfolge der verschobenen bleibt; Teile bleiben unberührt | `history-move-pages` |
| `duplicate_layout { id, new_id, at? }` | kopiert ein Layout mit neuer ID hinter das Original (oder an `at`); seine Marken bekommen neue IDs, abgeleitet aus `new_id` und der alten Marken-ID (UUID v8 aus BLAKE3), also auf jedem System gleich | `history-duplicate-layout` |
| `clear_slot_overrides { layout, slots? }` | entfernt alle Überschreibungen eines Layouts oder die der genannten Nutzen | `history-clear-overrides` |
| `apply_suggestion { suggestion }` | übernimmt einen Vorschlag der Auto-Planung (`spork_engine::suggest::apply`) | `history-apply-suggestion` |
`replace_job` dient „Vorlage anwenden“: Der Client sendet `begin_tx` mit dem Verlaufstext `history-apply-template`, dann `replace_job`, dann `commit_tx`.

**`set_property` auf dem Auftrag** erreicht `meta`, `output`, `exports`, `mark_sets`, `data` und `overrides`; andere Felder des Auftrags ändern die übrigen Befehle (`command-failed` mit `CommandError::NotAProperty`).
- `/data` mit einer `DataSource` setzt die Datenquelle, `null` entfernt sie; `/data/...` ändert einzelne Felder. Die Datensätze liest danach erst `open_data` (Abschnitt 8).
- `/overrides/<art>/<id>` mit dem Asset ohne Art-Hülle (z. B. einem `Paper`, so wie es in `job.overrides` steht) legt eine Kopie eines Presets im Auftrag an oder ersetzt sie; `null` entfernt sie (`NotFound`, wenn es sie nicht gibt). Arten: `presses`, `papers`, `sheet_formats`, `fold_schemes`, `mark_defs`, `mark_sets`, `output_profiles`. Eine Kopie steht immer unter ihrer eigenen ID; ein Wert mit anderer `id`, eine Änderung von `/overrides/<art>/<id>/id` oder eine unbekannte Art scheitern mit `InvalidValue`. Eine Kopie verdeckt das Preset der Bibliothek mit derselben ID (Plan 4.7).

### 4.2a Zuweisen und Tauschen
Zwei Anfragen setzen die Gesten `Assign` und `Swap` des Canvas (`../canvas.md` 9) um. Beide lesen den Bogen aus dem Ergebnis der Engine (`Placement.logical_page`), planen daraus Befehle und wenden sie in einer Transaktion an: **ein Verlaufsschritt**, auch wenn mehrere Befehle nötig sind (die Revision wächst dabei je Befehl, wie in jeder Transaktion). Antwort `done { revision }`; ändert sich nichts (derselbe Nutzen, gleiche Seiten), bleibt die Revision und es entsteht kein Schritt. Beide nehmen `if_revision` (`stale`).
- **`assign_pages { doc, layout, sheet, pages, targets, if_revision? }`** (`history-assign-pages`, Argument `count`): die Seiten der Reihe nach auf die Ziele der Reihe nach; überzählige Seiten und Ziele ohne Seite bleiben unberücksichtigt.
- **`swap_slots { doc, layout, sheet, a, b, if_revision? }`** (`history-swap-slots`): vertauscht, was zwei Nutzen zeigen.
- **`preview_suggestion { doc, suggestion }`** (ab M9, `panels-core.md` 1.3 PC8) → `sheet { sheet }`: wendet den Vorschlag mit `spork_engine::suggest::apply` auf eine Kopie des Auftrags an, schießt nur dessen neues Layout aus und gibt dessen ersten Bogen zurück (Mini-Bogen der Karte, `panels-core.md` 10.3). Das Dokument, seine Revision und sein Verlauf bleiben unverändert; liefert das Layout keinen Bogen, scheitert die Anfrage mit `no-such-sheet`.
- **`split_layout_by_size { doc, layout, if_revision? }`** (`history-split-by-size`, `panels-core.md` 1.3 PC1): ersetzt das Layout durch je eines je Endformat der Seiten, die es nimmt. Die Engine (`spork_engine::sizes::split_by_size`) gruppiert die Seiten nach Endformat und liefert die Layouts; das erste behält ID und Platz, die weiteren stehen direkt dahinter, jedes mit einer Regel `page_size` (Toleranz 0,5 mm, `SIZE_TOLERANCE` der Engine). Ein Verlaufsschritt (`remove_layout` und `add_layout` je Layout). Fehler `nothing-to-split`, wenn die Seiten nur ein Format haben oder das Layout keine nimmt; ein unbekanntes Layout scheitert wie jeder Befehl mit `command-failed`.

| Layout | Tauschen | Zuweisen |
|---|---|---|
| Signaturen, n-fach fortlaufend, Schneiden und Stapeln, Raster mit `sequence` | die beiden Seiten tauschen in `part.pages` (`set_part_pages` je betroffenem Teil des Layouts) | eine Seite aus dem Teil tauscht mit der Seite des Ziels; eine Seite, die nicht im Teil ist, wird an der Stelle des Ziels eingefügt (mehrere Seiten eines Ablegens von vorn nach hinten, jede auf der Stelle ihres Ziels; die Seiten dahinter rücken nach) |
| Raster mit `matrix`, `same_page`, `per_row`, `per_col` | die beiden Zellen der Matrix tauschen; die anderen Muster werden vorher in die Matrix umgewandelt, die dasselbe zeigt (`/generator/front`) | die Zelle des Ziels bekommt den Eintrag der Zelle, die die Seite auf diesem Bogen zeigt; die Matrix gilt für jeden Bogen. Eine Seite, die der Bogen nicht zeigt, geht nicht |
| Freie Montage | `content` der beiden Nutzen tauschen | `content` des Ziels wird `page` |
| Sammelformen, Kacheln, variable Daten | – | – |

Es scheitert mit **`assign-impossible`** (Fluent `session-error-assign-impossible`; die technische Meldung nennt den Grund), wenn das Layout es nicht zulässt (Sammelform, Kacheln, variable Daten; Matrix-Layouts mit zyklisch gefülltem letztem Bogen, weil eine Matrix die Wiederholung nicht ausdrücken kann; ein Ablegen, das die letzte Zelle des größten Matrixeintrags überschreibt, weil dieser Eintrag festlegt, wie viele Seiten ein Bogen nimmt; Matrix-Layouts mit automatischer Zeilen- oder Spaltenzahl, solange ein Nutzen der Vorderseite verschoben, gedreht oder ausgeblendet ist, Zeilen unterschiedlicher Länge und gewendete Formen (Umschlagen, Umstülpen), weil dann nur feste Zahlen das Raster nennen; Layouts, deren Seiten eine Seitenbereichs- oder Größenregel bestimmt, und Sequenzen mit festem Rückseitenblatt, weil die Reihenfolge der Seiten im Teil dort nicht sagt, was auf dem Bogen steht; Folgen, in denen Seiten unterschiedlich oft wiederholt werden, weil ein Platz dann keine Stelle der Reihenfolge mehr ist; ein Ablegen, das zwei Seiten auf einen Platz oder eine Seite auf zwei Plätze legt; jede Aktion, nach der der Bogen die Seiten nicht dort zeigt, wo sie abgelegt wurden: die Session setzt den Bogen aus dem geänderten Auftrag neu und prüft jeden Platz, denn Schneiden und Stapeln nimmt die Stapelhöhe aus der Seitenzahl und Signaturen aus ihrem Plan, eine neue Seite kann dort auf einem anderen Bogen landen), der Bogen den Nutzen nicht hat, der Nutzen keine Seite zeigt (Vakat, leer) oder bei Matrix-Layouts und freier Montage die Rückseite gemeint ist; mit `no-such-sheet`, wenn der Bogen fehlt. Die Statusleiste zeigt dann `canvas-hint-assign-impossible`. Nichts ändert sich.

### 4.3 Transaktionen und „Werte des letzten Schritts“
Seit M2 (4.9): `begin_tx { label?, if_revision? }`, `commit_tx`, `cancel_tx`, `replace_last { commands, label?, if_revision? }` (`label` seit M9g2: der Name des Schritts im Verlauf, ohne ihn der Name des letzten Befehls; so behält ein ersetzter Schritt einer Transaktion ihren Namen). Während einer offenen Transaktion scheitern `undo`, `redo`, `goto_history`, `save` und `close` mit `tx-open`. Eine Transaktion gehört dem Client, der sie begonnen hat; schließt er die Verbindung, bricht die Session sie ab.

### 4.2b Passerkorrektur berechnen
**`calibrate_registration { doc, layout, readings }`** (ab M10a, `ui/panels-domain.md` PD7) → `registration { offset, residual }`. `readings` ist eine Liste von `{ point, x?, y? }` mit `point` = `a`, `b`, `c`, `d`, `e` (A oben links, B oben rechts, C unten rechts, D unten links, E Mitte) und `x`, `y` als Längen, rechts und oben positiv; ein fehlender Wert gilt als nicht abgelesen. Die Antwort ist die neue Korrektur der Rückseite (`DuplexOffset`, ersetzt die beim Drucken des Testbogens wirksame) und die Restabweichung `residual` in Millimetern (`spork_engine::registration::calibrate`). Die Session baut dazu denselben Testbogen wie die Aufgabe `export_registration_test` (Abschnitt 8.2; gemeinsame Funktion `spork_session::registration_sheet`): Presse aus den eingebetteten Presets des Layouts, Format aus dem Papier des ersten Bogens, Ausgabeeinstellungen des Auftrags und die wirksame Korrektur des Layouts auf der Rückseite. Die Anfrage ändert nichts; „übernehmen“ ist ein `set_property` auf `/sheet/back_registration` des Layouts (`history-apply-registration`).

Fehler: `no-such-document`, `no-press` (das Layout hat keine Presse oder der Auftrag keinen Schnappschuss von ihr), `no-sheet` (das Layout hat keinen Bogen), `test-sheet-too-small` (bedruckbarer Bereich unter 80 mm), `too-few-readings` (je Achse mindestens drei Ablesungen an Punkten, die nicht auf einer Linie liegen; A, E, C und B, E, D liegen auf einer Linie), `degenerate` (die Korrektur würde die Rückseite zusammenfallen lassen oder spiegeln).

## 5. Ausschnitte
`get_slice { doc, slice }` → `slice { revision, data }`. Ausschnitte aus M2: `job`, `meta`, `sources`, `pages { start, count }`, `products`, `layout { id }`. Neu:
| Ausschnitt | Inhalt |
|---|---|
| `layouts` | die IDs aller Layouts des Auftrags in Reihenfolge des Auftrags (`layouts { layouts }`), auch die eines Layouts, aus dem die Engine keinen Bogen gemacht hat (zum Beispiel weil das Papier zu klein ist); ein Ausschnitt des Auftrags, kein Ausschnitt der Engine: er wird nach `job_changed` mit `layouts` oder `layout_order` neu geholt. Für das Struktur-Panel, das jedes Layout zeigt, auch eines ohne Bogen |
| `issues` | alle Prüfmeldungen: Strukturprüfung, Engine, Analyse der Quellen; nach Schweregrad (Fehler zuerst), dann Code, dann Ort sortiert; Schweregrade nach den Einstellungen (Abschnitt 10) umgestellt |
| `imposed { layout? }` | Bogenliste: je Bogen `SheetOutline` (Adresse, Druckart, Papier, Platte, eigene Rückseite, Nutzen je Bogen, variabel) plus Teil, Index im Teil, Auflage, Druckbogen mit Zuschuss und Anzahl der Meldungen je Schweregrad; ohne `layout` alle Bögen in Ausgabereihenfolge |
| `sheet { layout, index }` | ein Bogen vollständig (`ImposedSheet`) mit seinen Meldungen |
| `stats` | `JobStats` des ganzen Auftrags |
| `signature_plan` | `SigInfo` in Bindereihenfolge und `SpineInfo` je Produkt |
| `cut_plans` | Schnittpläne aller Formen |
| `gang_plans` | Ergebnisse der Sammelformen |
| `history` | wie `get_history`; als Ausschnitt, damit das Verlauf-Panel denselben Weg nimmt |
| `records { start, count }` | Datensätze der Datenquelle (Feldnamen und Werte als Text), nur wenn sie geöffnet ist (Abschnitt 8) |
| `output_files { dir? }` (ab M10a, PD3) | `output_files { files }`: die Ausgabedateien, die `spork impose` für den Auftrag schreiben würde, in Ausgabereihenfolge, je `{ name, content, layout?, sheets, pages, exists, first_sheet?, first_side? }`. `name` kommt aus `spork_engine::output::plan_output` und der Dateinamen-Vorlage (`file_name`), wiederholte Namen sind nummeriert (`-2`, `-3`): dieselben Funktionen wie in der CLI (`spork_session::plan_files`, `file_names`), die Namen können nicht abweichen. `content` ist `all`, `background` oder `variable` (getrennte variable Daten), `layout` das gemeinsame Layout aller Bögen der Datei, `sheets` die Zahl der Bögen, von denen die Datei Seiten hat, `pages` die Seiten der Datei, `first_sheet` und `first_side` Bogen und Seite der ersten Seite (für die Vorschau einer Datei, ab M10g). `exists` ist nur mit `dir` gesetzt: `true`, wenn `dir/<name>` schon liegt, sonst immer `false`. Datum und Uhrzeit in Namen nimmt die Session aus dem Kontext des Dokuments (beim Öffnen gesetzt), nicht aus der Uhr des Exports. Der Ausschnitt hängt vom ganzen Auftrag ab (Ausgabe, Layouts, Seiten) und wird nach jedem `job_changed` neu geholt (`Changes::affects`); ändert sich nur die Bibliothek, kommt `imposed_changed` |
| `analysis { source }` | `analysis { source, meta, report }`: `SourceMeta` (Seiten mit Boxen, Sonderfarben, Bildangaben) und `PreflightReport` (Schriften, Farben, Ebenen, Verschlüsselung) der Quelle, aus dem Analyse-Cache der Session unter der SHA-256 der Datei. Für Seitenrahmen der Kacheln, die Hover-Karte und das Quellen-Panel. Kennt der Auftrag die Quelle nicht, scheitert die Anfrage mit `command-failed`, wurde die Datei noch nicht analysiert, mit `no-analysis`. Der Ausschnitt gehört zum Auftrag, nicht zum Ergebnis der Engine: er wird nach `job_changed` mit `sources` neu geholt |

### 5.1 Was sich geändert hat
- **`job_changed { doc, job_id, revision, changes }`** nennt in `changes` die betroffenen Teile des Auftrags (`meta`, `sources`, `pages`, `page_order`, `products`, `layouts`, `layout_order`, `settings`). `Changes::affects(&Slice)` sagt, ob ein Ausschnitt neu geholt werden muss: `job` bei jeder Änderung, `meta`, `sources` (auch `analysis`), `products` nach ihrem Feld, `pages` bei geänderten Seiten oder Reihenfolge, `layout { id }` wenn `layouts` die ID nennt, `layouts` wenn `layouts` oder `layout_order` etwas nennt, `records` bei `settings` (dazu gehört die Datenquelle), `history` immer; Ausschnitte der Engine nie, sie folgen `imposed_changed`. Abonnements führt der Client: Er hält die Liste seiner sichtbaren Ausschnitte und holt nach jedem Ereignis die betroffenen neu. Die Session führt keine Abonnements.
- **`imposed_changed { doc, revision, layouts, sheets }`** folgt, sobald das Ergebnis der Engine für diese Revision fertig ist (Abschnitt 6). `layouts` nennt die Layouts, deren Bögen sich geändert haben können; `sheets` ist die neue Gesamtzahl der Bögen. Ausschnitte `imposed`, `sheet`, `stats`, `signature_plan`, `cut_plans`, `gang_plans` und `issues` holt der Client erst nach diesem Ereignis neu, nicht schon nach `job_changed`.
- Ein Ausschnitt aus einer älteren Revision ist nie falsch, nur alt. Das Panel zeigt ihn weiter, bis der neue da ist; nach 300 ms ohne neuen Stand zeigt es den Hinweis „Vorschau wird aktualisiert“ (U9).

### 5.2 Seiten finden
`locate_pages { doc, pages }` → `page_locations { revision, pages }` fragt für alle sichtbaren Seiten auf einmal, wo sie stehen: je Seite in der gefragten Reihenfolge `{ page, places }` mit `places` = Liste von `{ layout, sheet, slot }` (`sheet` ist der Index im Layout, `slot` der `SlotKey` mit der Seite des Bogens), in Ausgabereihenfolge, Vorderseite vor Rückseite. Die Orte stammen aus `Placement.logical_page` des Ergebnisses der Engine; Seiten, die kein Layout setzt, haben eine leere Liste. Die Session legt die Tabelle beim ersten Aufruf je Revision an (jeder Bogen wird einmal gesetzt, wie bei `issues`) und beantwortet weitere Anfragen derselben Revision daraus. Doppelklick in der Leseansicht springt damit zum ersten Nutzen, das Seiten-Panel zeigt „in Layout X“.

### 5.3 Große Aufträge
`pages` und `records` liefern höchstens 1.000 Einträge je Anfrage, `imposed` höchstens 5.000 Bögen; mehr verlangt mehrere Anfragen (`start`, `count`). Der Client fordert nur Sichtbares an (virtualisierte Listen).

## 6. Ergebnis der Engine
### 6.1 Wann gerechnet wird
- Nach einer Änderung rechnet die Session den Auftrag **nicht sofort**. Sie merkt sich, dass er veraltet ist, und rechnet, wenn keine Anfrage mehr wartet (`Session::settle`, vom Session-Thread aufgerufen). So kostet eine Geste mit 60 Änderungen je Sekunde nur so viele Rechnungen, wie die Engine schafft.
- Fragt ein Client einen Ausschnitt aus Abschnitt 6 an, rechnet die Session vorher, wenn nötig. Die Antwort trägt immer die aktuelle Revision.
- Gerechnet wird der ganze Auftrag (`spork_engine::plan`); Bögen entstehen erst auf Anfrage (`ImposePlan::sheet`). Die Session hält das Ergebnis der letzten Revision und die zuletzt angefragten 64 Bögen.

### 6.2 Welche Layouts sich geändert haben
Je Layout bildet die Session einen Fingerabdruck aus dem Cache-Schlüssel des Layouts (`layout_key`: Layout, Auftragsdaten, Markensätze, Teile mit Seiten und Quellen, Presets), den Rückenbreiten aller Produkte, der Datenquelle und der Analyse der Quellen. `imposed_changed.layouts` nennt die Layouts, deren Fingerabdruck sich geändert hat. Ein Layout fehlt dort nur, wenn seine Bögen sicher gleich sind.

### 6.3 Eingaben der Engine
- **Analyse:** aus dem Analyse-Cache der Session (Schlüssel SHA-256). Quellen ohne Analyse plant die Engine wie fehlende Dateien; das ergibt Meldungen, kein Fehler.
- **Presets:** Der Auftrag wird für die Rechnung mit den Presets der Bibliothek ergänzt (`embed_snapshots` auf eine Kopie); eingebettete Presets des Auftrags gehen vor.
- **`RenderContext`** (Zeit, Benutzer, Rechner, Zeitzone für Markentexte): einmal beim Öffnen des Dokuments festgelegt und bei jedem Export neu. Die Vorschau zeigt also die Zeit des Öffnens; so ändert sich das Ergebnis nicht mit der Uhr. Der Export setzt die Zeit des Exports.
- **Textbreiten:** dieselbe Messung wie die CLI (`MonoMeasure` bis zur Messung mit den mitgelieferten Schriften).
- **Datensätze:** aus der geöffneten Datenquelle, sonst keine.

## 7. Ansichtszustand
### 7.1 Inhalt
`ViewState` je Dokument, für alle Fenster gleich, nicht im Auftrag, kein Verlauf:
| Feld | Bedeutung |
|---|---|
| `selection` | ausgewählte Objekte in Auswahlreihenfolge (`SelectionItem`: Quelle, Seite, Produkt, Teil, Layout, Nutzen auf einem Bogen, Marke) |
| `active_layout`, `active_sheet`, `active_side` | angezeigter Bogen |
| `tool` | aktives Werkzeug (`select`, `hand`, `zoom`, `assign`, `transform`, `mark`, `guide`, `measure`, `text`; Werkzeugleiste 7.2) |
Was je Fenster verschieden sein darf, liegt in der App, nicht in der Session: Zoom und Ausschnitt, Ansichtsmodus (Bogen, Übersicht, Leseansicht …), Vorder/Rück/nebeneinander, Einblendungen, Hover, Panel-Anordnung. Die App speichert es je Auftrag unter `workspace-state/<job-id>.json` (4.9).

### 7.2 Änderungen
- **`update_view { doc, change }`** mit genau einer Änderung:
  - `select { items, mode }` mit `mode` = `replace` | `add` | `remove` | `toggle`;
  - `select_all { scope }` mit `scope` = `slots_of_sheet` | `marks_of_layout` | `pages` (Strg+A je nach Fokus);
  - `invert_selection { scope }`;
  - `select_similar { to }` mit `to` = `same_page` | `same_row` | `same_column` | `with_issues` | `overrides` (Bearbeiten › Auswählen ▸, Abschnitt 7.3);
  - `show { layout, sheet, side }`, `step_sheet { delta }` (Bild↑/↓), `first_sheet`, `last_sheet`, `flip_side` (F);
  - `tool { tool }`.
- `set_view { doc, view }` ersetzt alles; nur zum Wiederherstellen gedacht.
- Jede Änderung, die den Zustand ändert, sendet `view_changed { doc, view }`. Eine, die nichts ändert, sendet nichts.
- **Bereinigen:** Nach jeder Änderung des Auftrags entfernt die Session Ausgewähltes, das nicht mehr existiert; zeigt der aktive Bogen auf ein gelöschtes Layout, springt er auf das erste Layout, Bogen 0, Vorderseite; ist `active_sheet` zu groß, wird er der letzte Bogen. Ändert das den Zustand, folgt `view_changed` nach `imposed_changed`.

### 7.3 Ähnliches auswählen
Grundlage ist der aktive Bogen und die Auswahl darin.
- `same_page`: alle Nutzen des aktiven Layouts (alle Bögen), die dieselbe logische Seite zeigen wie ein ausgewählter.
- `same_row` / `same_column`: Nutzen derselben Bogenseite, deren Mitte auf derselben Höhe bzw. derselben x-Position liegt wie die eines ausgewählten (Toleranz 0,5 pt, nach Drehung des Nutzens).
- `with_issues`: alle Nutzen des aktiven Bogens mit einer Meldung, deren Ort sie nennt.
- `overrides`: alle Nutzen des aktiven Layouts mit einer Überschreibung.
Die Reihenfolge der neuen Auswahl: Bogen, Seite, Nutzen-Index aufsteigend.

## 8. Hintergrundaufgaben
### 8.1 Ablauf
- `start_task { task: TaskSpec }` → `task_started { task: TaskId }`. Die Aufgabe arbeitet auf einem eigenen Thread mit dem Stand beim Start (eingefrorene Kopie, 3.3). Was sie liest, wird beim Start kopiert; ihr Ergebnis übernimmt der Session-Thread.
- Ereignisse: `task_progress { task, done, total, step }` (`step` = Fluent-ID des Arbeitsschritts: `task-step-analyze`, `task-step-suggest`, `task-step-export`, `task-step-read-data`; `total` = 0 heißt unbestimmt), höchstens zehn je Sekunde und immer der letzte Schritt; `task_finished { task, outcome }` genau einmal.
- `cancel_task { task }` → `task_cancelled { task }`, und sofort `task_finished` mit `cancelled`. Die Aufgabe hört an der nächsten Gelegenheit auf; ein später eintreffendes Ergebnis verwirft die Session. Ein abgebrochener Export beendet das Programm, das schreibt; jede Ausgabedatei entsteht über eine temporäre Datei, bestehende Ziele bleiben unverändert (6.4). Unbekannte Aufgabe: `no-such-task`.
- `list_tasks` → `tasks { items }` mit Aufgabe, Art, Dokument, Fortschritt und Schritt.
- Schließt ein Dokument, werden seine Aufgaben abgebrochen (`task_finished` mit `cancelled`).
- `outcome`: `done { files, issues, result? }`, `failed { error }`, `cancelled`. Eine fehlgeschlagene Aufgabe ändert nichts am Auftrag.
- Ohne Worker (Abschnitt 11) scheitern Aufgaben, die Dateien lesen oder schreiben, beim Start mit `no-workers`.

### 8.2 Arten
| `TaskSpec` | Arbeit | Ergebnis beim Abschluss |
|---|---|---|
| `add_sources { doc, files, part?, at?, after?, passwords?, remember? }` | analysiert jede Datei im PDF-Worker und, falls vorhanden, im Render-Worker (`analyze_in_workers`) | ein Verlaufsschritt „n Quellen hinzugefügt“ (`history-add-sources`): `add_source` je Datei und `add_pages` mit allen Seiten (Teil und Position wie angegeben); mit `after` (Seite des Pools) stehen die neuen Seiten im Pool direkt dahinter (`move_pages` im selben Schritt), ohne sie oder wenn es die Seite nicht mehr gibt am Ende; `result` = `{ sources, pages }` |
| `replace_source { doc, source, file, password?, remember? }` | analysiert die neue Datei | ein Verlaufsschritt „Quelle ersetzt“: `set_property` auf Art, Pfad, Prüfsumme, Größe, Änderungszeit, Seitenzahl und Status; die ID bleibt. Fehlen Seiten, meldet die Engine sie; `result` = `{ source, pages, sha256, previous: { pages, sha256 } }` (`sha256` und `previous` ab M11b) |
| `relink_sources { doc, items: [{ source, file }] }` (ab M11b, A7) | wie `replace_source` je Eintrag, mit den gehaltenen Passwörtern; leere oder doppelte Quellen scheitern | **ein** Verlaufsschritt „n Quellen neu verknüpft“ (`history-relink-sources`); `result` = `{ sources: [ wie bei `replace_source` ] }` |
| `new_from_template { template, params, files }` | analysiert die Dateien, wendet die Vorlage an (`spork_library::instantiate`, IDs aus `SeededIdGen` mit Vorlagen-ID und Prüfsummen) | neues Dokument mit leerem Verlauf, Ereignis `document_opened`; `result` = `{ doc }`; unbekannte Vorlage beim Start: `no-such-asset`, unpassende Werte: `template-failed` |
| `suggest { doc, request }` | Auto-Planung (`spork_engine::suggest`) mit den Analysen beim Start; zur Wahl stehen alle Pressen, Papiere, Bogenformate und Falzschemata der Bibliothek, im Auftrag eingebettete gehen vor (wie `spork suggest`) | `result` = `Suggestions`; der Auftrag bleibt unverändert, „Übernehmen“ sendet `apply_suggestion` |
| `export { doc, profile?, dir?, on_conflict? }` | `spork impose` als Kindprozess; `on_conflict` (`overwrite`, `number`, `ask`; ab M10a, PD10) gilt für diesen Lauf statt `job.output.on_conflict` und geht als `--on-conflict overwrite|number|fail` an die CLI (`ask` wird `fail`, weil der Lauf nicht fragen kann) | `files`, `issues`; ohne `dir` neben der Auftragsdatei, ein ungespeicherter Auftrag braucht `dir` (`no-path`) |
| `export_data { doc, formats, dir }` | `spork export-data` mit den Schaltern der Formate (`jdf`, `xjdf`, `xjdf_zip`, `ppf` = Schalter `--cip3`, `cut_csv`, `cut_dxf`, `cut_svg`, `cut_plan`, `report`, `report_html`); bei einem Format ist `dir` die Datei | `files` |
| `export_proof { doc, proof, file }` | `spork export-data --proof-reader|--proof-scheme|--proof-dummy` | `files` |
| `export_registration_test { doc, layout, file }` (ab M10a, PD6) | `spork export-data --registration-test --layout <id> -o <file>`: der Passer-Testbogen des Layouts als PDF mit zwei Seiten (`engine-passer` 4). Die Session prüft beim Start dieselben Bedingungen wie die CLI und scheitert mit `no-press`, `no-sheet` oder `test-sheet-too-small`. Zählt als Export (`busy`) | `files` = die Datei |
| `preview_sheet { doc, layout, sheet }` | `spork impose --sheet N` als Kindprozess für genau einen Bogen (`N` ist die Nummer des Bogens im Auftrag, 1-basiert, die Layouts nacheinander und unabhängig von der Reihenfolge der Bögen in den Dateien; die Session ordnet `(layout, sheet)` zu); schreibt nur die PDF, keine Auftragsexporte; Aufträge mit variablen Daten bleiben ausgenommen (die CLI meldet Code 2) | `files` = die eine PDF in einem Ordner der Session (`spork-preview-*`), je Vorschau ein eigener Unterordner; Seite 1 ist die Vorderseite, Seite 2 die Rückseite, wie immer die Ausgabe des Auftrags geteilt und geordnet ist; `result` = `{ "media": { "w", "h" } }`: die Größe der Seiten der Datei in pt vor der Wendung einer Seite (das Papier des Bogens, bei `output.media = plate` und vorhandener Platte die Platte), damit die Anzeige den Maßstab der Datei kennt; die Ordner entfernt die Session beim Beenden. Ein fehlender Bogen scheitert beim Start mit `no-such-sheet`. Keine Verlaufsänderung, kein Export (`busy` gilt nicht) |
| `open_data { doc }` | öffnet die Datenquelle des Auftrags (`spork_data::DataSet`); ohne Datenquelle beim Start `no-data` | Ausschnitt `records` verfügbar, die Engine rechnet mit den Datensätzen neu; `result` = `{ fields, records }` |
- **Passwörter geschützter Quellen (PC3, ab M9):** `passwords` (Datei wie in `files` → Passwort) bei `add_sources` und `password` bei `replace_source` geben das Passwort einer verschlüsselten Datei mit. Es steht nie im Auftrag, in Ereignissen, im Verlauf, in Protokollen, in Aufnahmen (`Recorder` und `MockSession` ersetzen es mit `Request::without_secrets` durch `***`) oder im Diagnosepaket; der Typ `Secret` zeigt sich in `Debug` als `Secret(***)`. `remember` sagt, wo die Session es hält: `session` (Standard; der Auftrag nennt `SecretRef::Session`, die Session hält es bis zum Schließen des Dokuments) oder `keyring` (Schlüsselbund des Systems; der Auftrag nennt `SecretRef::Keyring { service: "spork-imposer", account: "source:<sha256>" }`, das Konto folgt also dem Inhalt der Datei). Den Schlüsselbund gibt die App mit `Session::with_secret_store(SecretStore)`; ohne ihn scheitert der Start mit `no-secret-store`, lehnt er den Eintrag ab, scheitert die Aufgabe mit `secret-store` und ändert nichts. Ein Passwort, das die Datei nicht braucht (`encryption.user_password` fehlt), wird verworfen. Die Session hält ein Passwort je Dokument, Quelle und Prüfsumme der Datei, die es öffnet: Rückgängig und Wiederholen von „Quelle ersetzen“ finden so das Passwort der jeweiligen Datei wieder. Ohne neues Passwort nimmt `replace_source` das für die Quelle gehaltene und hält es auch für die Ersatzdatei; eine Ersatzdatei ohne Passwortschutz löscht den Verweis. Exporte geben die gehaltenen Passwörter der Kommandozeile über die Standardeingabe (`--password-file -`), nie als Datei oder Argument; ein Passwort mit Zeilenumbruch lässt das Zeilenformat nicht zu (`task-failed`, der Text nennt das Passwort nicht). Die Vorschaukacheln der App öffnen die Quelle noch ohne Passwort (Abschnitt „Später“ in STATUS).
- Ein Export schreibt alle Dateien aus einem Auftragsstand (U9). Läuft für ein Dokument schon ein Export (`export`, `export_data`, `export_proof`, `export_registration_test`), scheitert ein zweiter mit `busy`.
- Für Exporte schreibt die Session den eingefrorenen Auftrag mit eingebetteten Presets, aufgelösten Quell- und Datenpfaden und, falls angegeben, den Einstellungen des Ausgabeprofils in einen temporären Ordner und ruft die CLI mit `--json --no-user-library`, `SOURCE_DATE_EPOCH` aus dem `RenderContext` des Exports, `--user`/`--host` und `--lang` aus den Einstellungen auf. So gibt es genau eine Umsetzung der Ausgabe, und `spork-pdf` bleibt aus der App (ADR-0014).

### 8.3 Worker
Die Session bekommt ihre Worker als `Workers` (Abschnitt 11): `analyze(file, password?, fallback_dpi, progress)` und `export(job, export, cancel)` (`ExportJob.passwords` nennt die gehaltenen Passwörter je Quelle). `ProcessWorkers { cli, render?, pdfium? }` startet je Aufgabe einen PDF-Worker (`spork __worker pdf`) und, falls angegeben, einen Render-Worker beziehungsweise die CLI. Stürzt ein Prozess ab oder antwortet er nicht im Protokoll, scheitert die Aufgabe mit `worker-crashed` und kann erneut gestartet werden. Ein Pool, der Worker zwischen Aufgaben weiterverwendet, ist eine spätere Optimierung hinter derselben Schnittstelle.

## 9. Bibliothek
| Anfrage | Antwort |
|---|---|
| `list_assets { kind, query?, layer? }` | `assets { items }`: je Asset Verweis (Art und ID), Ebene (`builtin`, `{"team": n}`, `user`), Name, verdeckt (eine höhere Ebene hat dieselbe ID), beschreibbar; alle Ebenen, sortiert nach Ebene (Benutzer zuerst), dann Name. `query` sucht ohne Groß-/Kleinschreibung in ID und Name |
| `get_asset { reference }` | `asset { asset, layer }` |
| `save_asset { asset, layer }` | `asset_saved { path }`; nur Team und Benutzer sind beschreibbar |
| `delete_asset { reference, layer }` | `asset_saved { path }` (die gelöschte Datei); eingebaute Assets lassen sich nicht löschen (`read-only`), eine auf der Platte geänderte Datei bleibt (`changed-on-disk`); danach gilt wieder das Asset der tieferen Ebene |
| `list_templates` | `templates { items }`: ID, Name, Ebene, Parameter, automatische Planung |
| `save_template { doc, id, name, parameters, layer }` | `asset_saved { path }`; die Vorlage enthält den Auftrag ohne Quellen und Seiten |
| `instantiate_template { doc, template, params? }` (ab M9, L2) | `job { job }`: der Auftrag, den die Vorlage aus den Quellen und Seiten des offenen Dokuments macht (`spork_library::instantiate` mit den Analysen der Session, IDs deterministisch aus Vorlage und Quellen). Ändert das Dokument nicht; die ID ist die des Dokuments, damit der Client mit `begin_tx { label: history-apply-template }`, `replace_job`, `commit_tx` übernehmen kann. Name, Kunde, Auftragsnummer, Notizen, Termin und Tags bleiben die des offenen Auftrags, außer ein Parameter der Vorlage ist an das Feld gebunden (`/meta/<feld>` des Auftrags): dann gilt sein Wert, auch wenn er dem Wert der Vorlage selbst gleicht. Die Quellen (mit ID, Passwortverweis und Ersatzauflösung) und die Seiten des Auftrags bleiben, wie sie sind: gelöschte Seiten bleiben gelöscht, Anpassungen, Beschriftungen, Leerseiten und Hälften bleiben; die Eingaberegeln der Vorlage entscheiden nur, in welchen Teil eine Seite kommt (Leerseiten folgen der Seite davor). Seitenbereiche der Regeln zählen die Seiten der Dateien in Dateireihenfolge, wie bei neuen Dateien. Fehler `no-such-asset`, `template-failed` (unbekannter Parameter, Wert passt nicht), `no-analysis` (eine Quelle ist nicht analysiert) |
Fehler: `no-such-asset` (unbekannter Verweis), `read-only`, `changed-on-disk`, `name-taken` (unter dem Dateinamen liegt ein anderer Eintrag), `io`.
`library_changed { kinds, templates }` geht an alle, wenn sich die Bibliothek ändert. Danach rechnet die Session alle offenen Dokumente neu; `imposed_changed` nennt nur Layouts, deren Ergebnis sich geändert hat (ein Preset mit eigener Kopie im Auftrag ändert nichts).

## 10. Einstellungen
`get_settings` → `settings { settings }`; `set_settings { settings }` ersetzt alle, sendet `settings_changed { settings }`. Die Session liest und schreibt `settings.json` im Konfigurationsordner, den die App beim Start nennt. `Settings`:
| Feld | Bedeutung | Standard |
|---|---|---|
| `language` | `de` oder `en` | Systemsprache, sonst `en` |
| `theme` | `dark`, `light`, `system`, `high_contrast` | `dark` |
| `accent` | Akzentfarbe je Thema, `{ dark, light }`, je eine der zehn Farben `lime`, `orange`, `light_blue`, `dark_blue`, `pink`, `ochre`, `turquoise`, `violet`, `emerald`, `coral` (7.9, `design-prototyp.md`) | `light_blue` / `dark_blue` |
| `density` | `compact`, `standard` | `standard` |
| `ui_scale` | 0,8 bis 2,0; Werte außerhalb werden begrenzt | 1,0 |
| `units` | `mm`, `cm`, `in`, `pt` | `mm` |
| `keymap` | `standard`, `no_single_keys` oder `{ "file": "<pfad>" }` (Keymap-Datei, relativ zum Konfigurationsordner) | `standard` |
| `ruler_origin` | `{ area, corner }` mit `area` = `sheet`, `plate`, `printable` und `corner` = `bottom_left`, `top_left` | `sheet`, `bottom_left` |
| `severity_overrides` | Schweregrad je Meldungscode: `error`, `warning`, `info`, `off` | leer |
| `check_before_export` | vor dem Export prüfen | an |
| `history_memory_mb`, `history_max_steps` | Verlaufsgrenzen (4.9) | 256, keine |
| `render_cache_mb`, `disk_cache_mb` | Kachel-Cache (3.3) | 512, 2048 |
| `update_check` | opt-in Update-Prüfung (ADR-0012) | aus |
| `recent_files` | zuletzt geöffnet, höchstens 20 | leer |
| `pinned_commands` | angeheftete Befehle der Befehlspalette | leer |
| `default_press`, `default_paper` | Vorbelegung aus der Bibliothek | keine |
| `open_after_export` (ab M10a, PD11) | Programmpfad der Anwendung, mit der die Oberfläche nach einem Export die Dateien öffnet; leer, nur Leerzeichen oder fehlend heißt aus (wird beim Schreiben als „fehlt“ gespeichert). Die Session hält nur den Wert, die Oberfläche startet das Programm | aus |
| `favorite_assets` (ab M9) | Favoriten der Bibliothek als `[{ kind, id }]`, in der Reihenfolge des Markierens; die Bibliothek (`panels-core.md` 11) zeigt sie als eigene Gruppe | leer |
| `canvas_colors` (ab M8) | Farben der Canvas-Einblendungen, Name → `#rrggbb` (`ui/canvas.md` 4); fehlende Namen haben die Vorgabe | leer |
| `autosave_seconds` (ab M11a, `ui/files.md` A3) | Takt der Wiederherstellungsdateien in Sekunden; 0 = aus, sonst 15 bis 3600 (Werte dazwischen werden begrenzt) | 60 |
| `cache_max_age_days` (ab M11a) | Frist der Caches in Tagen; 0 = ohne Frist. Beim Start löscht die Session Analysen im Analyse-Cache, die seit so vielen Tagen nicht gelesen wurden | 30 |
| `team_libraries` (ab M11a, gelesen ab M11e) | Team-Ordner der Bibliothek als `[{ path, read_only }]`, in der Reihenfolge der Ebenen | leer |
| `reload_changed_sources` (ab M11a, benutzt ab M11b) | geänderte Quellen ohne Rückfrage neu laden | aus |
| `first_run_done` (ab M11a, benutzt ab M11d) | Erst-Start abgeschlossen | aus |
Unbekannte Felder in `settings.json` bleiben beim Schreiben erhalten (neuere Version auf demselben Rechner). Ein Feld mit ungültigem Wert behält seinen Standard, ohne die anderen zu verwerfen. Geschrieben wird atomar. Ohne Konfigurationsordner (Tests) leben die Einstellungen nur im Speicher.

## 10a. Wiederherstellung (ab M11a, `ui/files.md` A1, A2, 3.2–3.4)
- **Ordner:** `Session::with_recovery_dir(dir)`. Ohne Ordner antworten die Anfragen dieses Abschnitts mit `io` („kein Wiederherstellungsordner“).
- `write_recovery { doc, now }` → `recovery_written { entry }`. `entry` ist der Eintrag des Dokuments: der, den es schon geschrieben hat oder aus dem es geöffnet wurde, sonst die Job-ID; benutzt ein anderes offenes Dokument diesen Namen (zwei offene Kopien desselben Auftrags) oder liegen dort noch Dateien eines früheren Laufs, die Job-ID mit `-2`, `-3` …. Die Session schreibt `<dir>/<entry>.spork` (derselbe Inhalt wie beim Speichern, mit eingebetteten Presets; Pfade der Quellen relativ zur ursprünglichen Auftragsdatei, ohne Datei absolut) und `<dir>/<entry>.json` mit `{ job_id, name, path, revision, written, pid, host, app_version, disk_hash }` (`path` = ursprüngliche Datei oder `null`; `written` = `now` in Unix-Sekunden, von der App mitgegeben, damit Tests feste Werte haben; `pid` der Prozess der Session, `host` aus `Identity`). Beide atomar (temporäre Datei, dann umbenennen), erst `.spork`, dann `.json`. Dokument, Revision, `is_dirty` und Verlauf bleiben unverändert. Ein neuer Eintrag desselben Dokuments ersetzt den alten.
- Nach erfolgreichem `save`, `save_as` und `close` löscht die Session den Eintrag, den dieses Dokument geschrieben hat oder aus dem es geöffnet wurde; ein Dokument, das dieselbe Datei nur normal geöffnet hat, lässt einen fremden Eintrag liegen. Kehrt ein Dokument durch Rückgängig zum gespeicherten Stand zurück, löscht die Session seinen Eintrag ebenso.
- `list_recovery` → `recovery { items: [{ entry, job_id, name, path, revision, written, pid, host, app_version }] }`, nach `written` absteigend. Einträge, deren `.json` fehlt oder nicht lesbar ist, fehlen in der Liste; ein `.spork` ohne `.json` wird übergangen.
- `open_recovery { entry }` → wie `open` (`document_opened`), aber: Inhalt aus `<entry>.spork`; `path` des Dokuments ist der ursprüngliche Pfad aus dem Eintrag, falls vorhanden, sonst keiner; Dokument ungespeichert (`is_dirty`), Verlauf leer; Sperre wie bei `open`, mit einer Ausnahme: eine Sperre, die der Schreiber des Eintrags hinterlassen hat (gleiche `pid` und gleicher Rechner wie im Eintrag, nicht dieser Prozess), übernimmt die Session ohne Rückfrage, denn nach einem Absturz gehört sie niemandem mehr. Ist die Datei von jemand anderem gesperrt (`locked`), öffnet die Session das Dokument ohne Pfad und meldet das im Ergebnis (`lock_holder`; Benutzer und Rechner leer, wenn die Sperrdatei unlesbar ist). Das wiederhergestellte Dokument vergleicht beim Speichern die Datei mit dem Stand, den es beim Schreiben des Eintrags kannte (`disk_hash` im Eintrag, BLAKE3 hex); hat jemand die Datei seither geändert, antwortet `save` mit `changed-on-disk`. Nach dem Öffnen trägt die Session ihren Prozess und Rechner als `pid` und `host` in den Eintrag ein; eine später gestartete zweite Instanz bietet ihn deshalb nicht noch einmal an. Der Eintrag bleibt liegen, bis das Dokument gespeichert oder geschlossen wird oder `discard_recovery` kommt. Unlesbarer Inhalt → `load-failed`.
- `discard_recovery { entry }` → `recovery_discarded { entry }`; löscht beide Dateien, ein fehlender Eintrag ist kein Fehler.
- Die App entscheidet, welche Einträge sie anbietet (anderer Rechner, laufender Prozess, älter als 30 Tage; `ui/files.md` 3.4); die Session filtert nicht.

## 11. Client-Seite
- **`SessionHandle`** startet den Session-Thread. `request(Request) -> RequestId` kehrt sofort zurück; `try_recv() -> Option<Message>` liefert Antworten und Ereignisse in Ankunftsreihenfolge (`Message::Response { id, result }`, `Message::Event`). Ein Wecker (`Fn()`), den die App beim Start übergibt, wird nach jeder Nachricht aufgerufen (egui: `request_repaint`).
- **Aufbau der Session:** `Session::new(library, identity)` und dann `with_workers(Arc<dyn Workers>)` (Programmpfade als `ProcessWorkers`), `with_analysis_cache(AnalysisCache::with_dir(...))`, `with_config_dir(dir)` (Einstellungen) und `with_context(...)` (Zeitquelle). In Tests ersetzt eine eigene `Workers`-Umsetzung im Prozess die Worker.
- **Aufgaben im Session-Thread:** `SessionHandle` setzt einen Wecker, über den eine Aufgabe den Session-Thread weckt; der ruft dann `poll_tasks` und `settle` und sendet die Ereignisse, ohne dass eine Anfrage kommen muss. Ohne Thread (Tests, Werkzeuge) wartet `wait_for_tasks(timeout)`.
- **`MockSession`** liest eine aufgezeichnete Sitzung (`fixtures/mock-session/<name>.json`: Folge von Anfrage, Antwort, Ereignissen) und beantwortet Anfragen, die in der Aufzeichnung vorkommen, mit der aufgezeichneten Antwort und ihren Ereignissen; andere mit dem Fehler `not-recorded`. Gleichheit von Anfragen: gleiches JSON nach Sortierung der Schlüssel. Kommt dieselbe Anfrage mehrmals vor (zum Beispiel `get_slice meta` vor und nach Rückgängig), gilt der erste Treffer ab der Stelle hinter dem letzten Treffer; gibt es dort keinen, der erste Treffer von vorn. So gibt eine Wiedergabe in aufgezeichneter Reihenfolge genau die Aufzeichnung zurück, und wiederholtes Lesen bekommt trotzdem eine Antwort. Die Komponenten-Galerie und die Panel-Tests laufen damit ohne Engine und ohne Worker.
- **`Recorder`** umhüllt eine echte `Session`: jede Anfrage wird beantwortet, gestartete Aufgaben laufen zu Ende, danach wird gerechnet (`settle`), und Anfrage, Antwort und alle Ereignisse bis dahin werden als ein Schritt festgehalten. `task_progress` wird nicht aufgezeichnet, weil es vom Zeitablauf abhängt. `SessionHandle` und `MockSession` implementieren beide `SessionClient`, sodass ein Panel nicht weiß, womit es spricht.
- Aufgezeichnet wird mit festen IDs (`SeededIdGen`) und festem `RenderContext`, damit die Aufzeichnungen auf allen Systemen gleich sind.

## 12. Fehlercodes
`no-such-document`, `command-failed`, `tx-open`, `no-tx`, `no-last-step`, `read-only`, `no-path`, `changed-on-disk`, `unsaved`, `load-failed`, `locked`, `io`, neu: `stale` (Revision passt nicht), `busy` (Export läuft schon), `no-such-task`, `no-such-sheet`, `no-analysis`, `assign-impossible`, `worker-crashed`, `not-recorded` (nur MockSession), `no-such-asset`, `name-taken`, `no-workers`, `no-data`, `template-failed`, `task-failed`, `password-required`, `nothing-to-split`, `no-secret-store`, `secret-store`; neu mit M10a (Passerkorrektur): `no-press`, `no-sheet`, `test-sheet-too-small`, `too-few-readings`, `degenerate`. Für jeden Code gibt es `session-error-<code>` in DE und EN.

## 13. Abnahmetests
1. **Revision:** Folge aus Befehlen, Transaktion, Undo, Redo, Sprung, Abbruch; nach jedem Schritt ist die Revision um genau 1 gewachsen, wenn sich der Auftrag geändert hat, sonst gleich.
2. **Bedingte Befehle:** `dispatch` mit veralteter `if_revision` scheitert mit `stale`, der Auftrag ist bytegleich.
3. **Ereignisreihenfolge:** Über `SessionHandle` kommen für einen `dispatch` erst die Antwort, dann `job_changed`, dann `imposed_changed`, dann (falls nötig) `view_changed`.
4. **Bündeln:** 100 `dispatch` hintereinander in die Warteschlange ergeben höchstens zwei Engine-Läufe.
5. **Geänderte Layouts:** Ändern eines Layouts von zwei meldet nur dieses; Ändern der Seitenzahl des Inhalts eines Buchs meldet Inhalt und Umschlag (Rückenbreite).
6. **Ausschnitte:** `sheet` gleicht `ImposePlan::sheet` und `ImposedJob` der CLI für alle Golden-Jobs; `imposed` nennt dieselben Bögen in derselben Reihenfolge.
7. **Ansicht:** jede `ViewChange` an einem Beispielauftrag; Bereinigung nach Löschen eines Layouts und nach Verkleinern eines Layouts.
8. **Aufgaben:** Analyse zweier Dateien ergibt einen Verlaufsschritt; Abbrechen eines Exports lässt keine Dateien zurück; zwei Exporte desselben Dokuments: der zweite scheitert mit `busy`.
9. **JSON:** jede `Request`-, `Response`- und `Event`-Variante übersteht den Weg über JSON unverändert; das JSON-Schema (`spork schema session`) beschreibt sie.
10. **MockSession:** Wiedergabe einer Aufzeichnung ergibt dieselben Antworten und Ereignisse wie die echte Session.
