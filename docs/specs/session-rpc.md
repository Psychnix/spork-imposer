# Spec: Session-Schnittstelle (Session-RPC)

> M6b, geschrieben von Opus. Grundlage: Plan 3.3, 3.4, 4.9, ADR-0014, ADR-0015, ADR-0016. Die Typen stehen in `crates/spork-session/src/rpc.rs` und den dort genannten Modulen; diese Spec legt ihre Bedeutung fest. Code-Bezeichner sind englisch, die Methoden heißen in JSON wie die Varianten in `snake_case`.

## 1. Grundsätze
1. **Eine Schnittstelle, viele Wege.** Die App ruft die Session im selben Prozess über einen eigenen Thread auf (`SessionHandle`, Abschnitt 11). Der Socket des Dienstes und eine spätere REST-API serialisieren dieselben Typen als JSON. Es gibt keine Methode, die nur ein Weg kennt.
2. **Die Oberfläche wartet nie auf den Kern.** Jede Anfrage bekommt eine Antwort, aber der UI-Thread blockiert nicht darauf. Dauert etwas länger als rund 50 ms (Analyse, Export, Auto-Planung, Datenquelle öffnen), ist es eine Hintergrundaufgabe (Abschnitt 8).
3. **Reihenfolge.** Die Session bearbeitet Anfragen in der Reihenfolge, in der sie ankommen. Die Ereignisse einer Anfrage folgen ihrer Antwort; Ereignisse kommen nie vor der Antwort der Anfrage, die sie ausgelöst hat.
4. **Den Auftrag ändern nur Befehle** (`Command`, 4.9). Alles andere (Ansichtszustand, Einstellungen, Bibliothek) ändert den Auftrag nie und erzeugt keinen Verlaufseintrag.
5. **Determinismus (ADR-0016).** Bei gleichem Auftrag, gleicher Analyse, gleicher Bibliothek und gleichem `RenderContext` liefert die Session dieselben Ausschnitte, Byte für Byte. Zeit und Zufall gibt es nur an zwei Stellen: neue IDs (UUID v7) und der `RenderContext` (Abschnitt 6.3).
6. **Kein Panel greift an der Session vorbei** auf Engine, Dateien oder Worker zu (3.4). Ausnahmen: Dateidialoge des Systems und das Öffnen einer Datei in einer anderen Anwendung.

## 2. Nachrichten
- **`Request`** – Anfrage, Feld `method` mit Parametern in `params`.
- **`Response`** – Antwort, Feld `kind`. Fehler sind `RpcError { code, message, holder? }`; `code` ist stabil und hat den Fluent-Text `session-error-<code>`, `message` ist technisch und englisch.
- **`Event`** – Ereignis für alle Empfänger (alle Fenster, entfernte Clients), Feld `event`.
- Über einen Transport werden Anfragen mit einer Nummer versehen (`RequestId`, vom Client vergeben, nur eindeutig je Verbindung). Die Antwort trägt dieselbe Nummer. Ereignisse tragen keine.

## 3. Dokumente
Unverändert seit M2: `list_documents`, `new`, `open`, `save`, `save_as`, `close`. Neu:
- **`new_from_template { template, params, files }`** – Auftrag aus einer Vorlage der Bibliothek (`template` = Asset-ID). Die Dateien werden zuerst analysiert; deshalb ist das eine Aufgabe (Abschnitt 8, `TaskSpec::NewFromTemplate`). Das Ergebnis ist ein neues Dokument mit leerem Verlauf.
- **`check_sources { doc }`** – prüft für jede Quelle, ob die Datei da ist und ob Größe und Änderungszeit noch stimmen; bei Abweichung zusätzlich die SHA-256. Antwort `sources_checked { revision, sources: [{ id, status, path }] }` mit `status` = `ok` | `missing` | `changed` und `path` = geprüfte Datei (relativ zur Auftragsdatei, falls dort vorhanden, sonst absolut). Geänderte Status werden als `SetProperty` auf `/status` der Quelle gesetzt, alle zusammen in einem Verlaufsschritt „Verknüpfungen geprüft“ (`history-check-sources`); so bleibt der Auftrag die einzige Wahrheit. Ist gerade eine Transaktion offen (Geste), werden die Status nur gemeldet. Die App ruft das beim Öffnen, bei „Verknüpfungen prüfen“ und wenn das Fenster den Fokus bekommt; es gibt keine Dateibeobachtung im Hintergrund.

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

### 4.3 Transaktionen und „Werte des letzten Schritts“
Unverändert seit M2 (4.9): `begin_tx { label?, if_revision? }`, `commit_tx`, `cancel_tx`, `replace_last { commands, if_revision? }`. Während einer offenen Transaktion scheitern `undo`, `redo`, `goto_history`, `save` und `close` mit `tx-open`. Eine Transaktion gehört dem Client, der sie begonnen hat; schließt er die Verbindung, bricht die Session sie ab.

## 5. Ausschnitte
`get_slice { doc, slice }` → `slice { revision, data }`. Ausschnitte aus M2: `job`, `meta`, `sources`, `pages { start, count }`, `products`, `layout { id }`. Neu:
| Ausschnitt | Inhalt |
|---|---|
| `issues` | alle Prüfmeldungen: Strukturprüfung, Engine, Analyse der Quellen; nach Schweregrad (Fehler zuerst), dann Code, dann Ort sortiert; Schweregrade nach den Einstellungen (Abschnitt 10) umgestellt |
| `imposed { layout? }` | Bogenliste: je Bogen `SheetOutline` (Adresse, Druckart, Papier, Platte, eigene Rückseite, Nutzen je Bogen, variabel) plus Teil, Index im Teil, Auflage, Druckbogen mit Zuschuss und Anzahl der Meldungen je Schweregrad; ohne `layout` alle Bögen in Ausgabereihenfolge |
| `sheet { layout, index }` | ein Bogen vollständig (`ImposedSheet`) mit seinen Meldungen |
| `stats` | `JobStats` des ganzen Auftrags |
| `signature_plan` | `SigInfo` in Bindereihenfolge und `SpineInfo` je Produkt |
| `cut_plans` | Schnittpläne aller Formen |
| `gang_plans` | Ergebnisse der Sammelformen |
| `history` | wie `get_history`; als Ausschnitt, damit das Verlauf-Panel denselben Weg nimmt |
| `records { start, count }` | Datensätze der Datenquelle (Feldnamen und Werte als Text), nur wenn sie geöffnet ist (Abschnitt 8) |

### 5.1 Was sich geändert hat
- **`job_changed { doc, job_id, revision, changes }`** nennt in `changes` die betroffenen Teile des Auftrags (`meta`, `sources`, `pages`, `page_order`, `products`, `layouts`, `layout_order`, `settings`). `Changes::affects(&Slice)` sagt, ob ein Ausschnitt neu geholt werden muss. Abonnements führt der Client: Er hält die Liste seiner sichtbaren Ausschnitte und holt nach jedem Ereignis die betroffenen neu. Die Session führt keine Abonnements.
- **`imposed_changed { doc, revision, layouts, sheets }`** folgt, sobald das Ergebnis der Engine für diese Revision fertig ist (Abschnitt 6). `layouts` nennt die Layouts, deren Bögen sich geändert haben können; `sheets` ist die neue Gesamtzahl der Bögen. Ausschnitte `imposed`, `sheet`, `stats`, `signature_plan`, `cut_plans`, `gang_plans` und `issues` holt der Client erst nach diesem Ereignis neu, nicht schon nach `job_changed`.
- Ein Ausschnitt aus einer älteren Revision ist nie falsch, nur alt. Das Panel zeigt ihn weiter, bis der neue da ist; nach 300 ms ohne neuen Stand zeigt es den Hinweis „Vorschau wird aktualisiert“ (U9).

### 5.2 Große Aufträge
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
- `start_task { task: TaskSpec }` → `task_started { task: TaskId }`. Die Aufgabe arbeitet mit dem Stand des Auftrags beim Start (eingefrorener Schnappschuss, 3.3).
- Ereignisse: `task_progress { task, done, total, step }` (`step` = Fluent-ID des Arbeitsschritts), höchstens zehn je Sekunde; `task_finished { task, outcome }` genau einmal.
- `cancel_task { task }` bricht ab. Die Aufgabe beendet ihre Worker; `task_finished` kommt dann mit `cancelled`. Teilweise geschriebene Dateien werden entfernt; bestehende Ziele bleiben unverändert (6.4).
- `list_tasks` → laufende Aufgaben mit Art, Dokument, Fortschritt.
- Schließt ein Dokument, werden seine Aufgaben abgebrochen.
- `outcome`: `done { files, issues, result? }`, `failed { error }`, `cancelled`.

### 8.2 Arten
| `TaskSpec` | Arbeit | Ergebnis beim Abschluss |
|---|---|---|
| `add_sources { doc, files, part?, at? }` | analysiert jede Datei im PDF-Worker und, für die Objektebene, im Render-Worker (`analyze_in_workers`) | ein Verlaufsschritt: `add_source` je Datei und `add_pages` mit allen Seiten (Teil und Position wie angegeben) |
| `replace_source { doc, source, file }` | analysiert die neue Datei | `set_property` auf Pfad, Prüfsumme, Größe, Seitenzahl und Status der Quelle; fehlen Seiten, entstehen Meldungen |
| `new_from_template { template, params, files }` | analysiert die Dateien, wendet die Vorlage an (`spork_library::instantiate`) | neues Dokument |
| `suggest { doc, request }` | Auto-Planung (`spork_engine::suggest`) | `result` = Vorschläge; „Übernehmen“ sendet `apply_suggestion` |
| `export { doc, profile?, sheets?, dir? }` | Komposition im PDF-Worker (`compose_in_worker`, beim Streaming `compose_stream_in_worker`), danach die Datenexporte aus `job.exports` | `files` = geschriebene Dateien |
| `export_data { doc, formats, dir }` | Datenexporte (JDF, XJDF, PPF, CSV, DXF, SVG, Bericht HTML) im Prozess; PDF-Zeichnungen (Schnittplan, Proofs, Bericht PDF) im PDF-Worker | `files` |
| `export_proof { doc, kind, file }` | Leseexemplar (Komposition), Ausschießmuster, Falzdummy (Zeichnung) | `files` |
| `open_data { doc }` | öffnet die Datenquelle des Auftrags (`spork_data`) | Ausschnitt `records` verfügbar; `result` = Feldstatistik (7.4 Variable Daten) |
- Ein Export schreibt alle Dateien aus einem Auftragsstand (U9). Läuft für ein Dokument schon ein Export, scheitert ein zweiter mit `busy`.
- PDF-Zeichnungen schreibt die CLI als PDF-Worker (Anfrage `write_drawing`, ADR-0014: `spork-pdf` bleibt aus der App).

### 8.3 Worker
Die Session hält einen PDF-Worker (`spork __worker pdf`) und bis zu N Render-Worker (3.3) in einem Pool. Stürzt ein Worker ab, startet der Pool ihn neu; die betroffene Aufgabe scheitert mit `worker-crashed` und kann erneut gestartet werden. Pfade zu den Programmen gibt die App beim Start der Session (`Services`, Abschnitt 11).

## 9. Bibliothek
| Anfrage | Antwort |
|---|---|
| `list_assets { kind, query?, layer? }` | `assets { items }`: je Asset Verweis (Art und ID), Ebene (`builtin`, `{"team": n}`, `user`), Name, verdeckt (eine höhere Ebene hat dieselbe ID), beschreibbar; alle Ebenen, sortiert nach Ebene (Benutzer zuerst), dann Name. `query` sucht ohne Groß-/Kleinschreibung in ID und Name |
| `get_asset { reference }` | `asset { asset, layer }` |
| `save_asset { asset, layer }` | `asset_saved { path }`; nur Team und Benutzer sind beschreibbar |
| `delete_asset { reference, layer }` | `asset_saved { path }` (die gelöschte Datei); eingebaute Assets lassen sich nicht löschen (`read-only`), eine auf der Platte geänderte Datei bleibt (`changed-on-disk`); danach gilt wieder das Asset der tieferen Ebene |
| `list_templates` | `templates { items }`: ID, Name, Ebene, Parameter, automatische Planung |
| `save_template { doc, id, name, parameters, layer }` | `asset_saved { path }`; die Vorlage enthält den Auftrag ohne Quellen und Seiten |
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
| `keymap` | `standard`, `no_single_keys` oder Pfad einer Keymap-Datei | `standard` |
| `ruler_origin` | `{ box, corner }` mit `box` = `sheet`, `plate`, `printable` und `corner` = `bottom_left`, `top_left` | `sheet`, `bottom_left` |
| `severity_overrides` | Schweregrad je Meldungscode: `error`, `warning`, `info`, `off` | leer |
| `check_before_export` | vor dem Export prüfen | an |
| `history_memory_mb`, `history_max_steps` | Verlaufsgrenzen (4.9) | 256, keine |
| `render_cache_mb`, `disk_cache_mb` | Kachel-Cache (3.3) | 512, 2048 |
| `update_check` | opt-in Update-Prüfung (ADR-0012) | aus |
| `recent_files` | zuletzt geöffnet, höchstens 20 | leer |
| `pinned_commands` | angeheftete Befehle der Befehlspalette | leer |
| `default_press`, `default_paper` | Vorbelegung aus der Bibliothek | keine |
Unbekannte Felder in `settings.json` bleiben beim Schreiben erhalten (neuere Version auf demselben Rechner). Ein Feld mit ungültigem Wert behält seinen Standard, ohne die anderen zu verwerfen. Geschrieben wird atomar. Ohne Konfigurationsordner (Tests) leben die Einstellungen nur im Speicher.

## 11. Client-Seite
- **`SessionHandle`** startet den Session-Thread. `request(Request) -> RequestId` kehrt sofort zurück; `try_recv() -> Option<Message>` liefert Antworten und Ereignisse in Ankunftsreihenfolge (`Message::Response { id, result }`, `Message::Event`). Ein Wecker (`Fn()`), den die App beim Start übergibt, wird nach jeder Nachricht aufgerufen (egui: `request_repaint`).
- **`Services`**: was die Session von außen braucht – Bibliothek, Programmpfade der Worker, Analyse-Cache-Ordner, Konfigurationsordner, Identität. In Tests ersetzt ein `Analyzer` im Prozess die Worker.
- **`MockSession`** liest eine aufgezeichnete Sitzung (`fixtures/mock-session/<name>.json`: Folge von Anfrage, Antwort, Ereignissen) und beantwortet Anfragen, die in der Aufzeichnung vorkommen, mit der aufgezeichneten Antwort und ihren Ereignissen; andere mit dem Fehler `not-recorded`. Gleichheit von Anfragen: gleiches JSON nach Sortierung der Schlüssel. Kommt dieselbe Anfrage mehrmals vor (zum Beispiel `get_slice meta` vor und nach Rückgängig), gilt der erste Treffer ab der Stelle hinter dem letzten Treffer; gibt es dort keinen, der erste Treffer von vorn. So gibt eine Wiedergabe in aufgezeichneter Reihenfolge genau die Aufzeichnung zurück, und wiederholtes Lesen bekommt trotzdem eine Antwort. Die Komponenten-Galerie und die Panel-Tests laufen damit ohne Engine und ohne Worker.
- **`Recorder`** umhüllt eine echte `Session`: jede Anfrage wird beantwortet, danach wird gerechnet (`settle`), und Anfrage, Antwort und alle Ereignisse bis dahin werden als ein Schritt festgehalten. `SessionHandle` und `MockSession` implementieren beide `SessionClient`, sodass ein Panel nicht weiß, womit es spricht.
- Aufgezeichnet wird mit festen IDs (`SeededIdGen`) und festem `RenderContext`, damit die Aufzeichnungen auf allen Systemen gleich sind.

## 12. Fehlercodes
`no-such-document`, `command-failed`, `tx-open`, `no-tx`, `no-last-step`, `read-only`, `no-path`, `changed-on-disk`, `unsaved`, `load-failed`, `locked`, `io`, neu: `stale` (Revision passt nicht), `busy` (Export läuft schon), `no-such-task`, `no-such-sheet`, `worker-crashed`, `not-recorded` (nur MockSession), `no-such-asset`, `name-taken`. Für jeden Code gibt es `session-error-<code>` in DE und EN.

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
