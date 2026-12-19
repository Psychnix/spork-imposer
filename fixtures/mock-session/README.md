# Aufnahmen für Panel-Tests (MockSession)

Jede Datei `<name>.json` ist eine aufgezeichnete Sitzung (`spork_session::Recording`): eine Folge von Anfrage, Antwort und Ereignissen, die eine echte `Session` zu einem Referenzauftrag geliefert hat. Die Panel-Tests der Oberfläche (`docs/specs/ui/README.md` 3.6) laufen mit `MockSession` gegen diese Dateien, ohne Engine und ohne Worker. Eine Aufnahme gehört zu einem Referenzauftrag; jede Panel-Spec nennt die Aufnahmen ihrer Tests. Das Format und die Regeln der Wiedergabe stehen in `docs/specs/session-rpc.md` Abschnitt 11.

## Neu erzeugen

```
SPORK_SNAPSHOTS=update cargo nextest run -p spork-session --test mock_recordings
```

Der Test `crates/spork-session/tests/mock_recordings.rs` baut die Aufträge, öffnet sie aus einer Datei, sendet die Anfragen durch einen `Recorder` und vergleicht das Ergebnis mit der Datei. Ohne die Variable scheitert der Test, wenn eine Aufnahme abweicht; fehlt sie, wird sie geschrieben und gewarnt (mit `SPORK_SNAPSHOTS=require` scheitert der Test stattdessen). Danach spielt der Test die Datei durch `MockSession` in der aufgezeichneten Reihenfolge ab und prüft jede Antwort und jedes Ereignis. Nach einer Änderung an Engine oder Session die Dateien neu erzeugen, den Diff prüfen und mit der Änderung einchecken.

## Regeln der Aufnahmen

- **Feste Eingaben:** `SeededIdGen` für neue IDs, fester `RenderContext` (Zeit, Benutzer, Rechner), feste Kennungen der Testaufträge. Keine Zeitstempel, keine Zufallswerte; `task_progress` wird nicht aufgezeichnet (`Recorder`). Die Aufnahmen sind auf allen Systemen gleich.
- **Aufträge werden aus einer Datei geöffnet** (Verlauf leer, Revision 0, wie im Programm). Das Öffnen selbst steht nicht in der Aufnahme, nur `empty` zeichnet `new` auf.
- **Pfade:** Aufnahmen enthalten keine Pfade dieses Rechners. Die Ordner der Testläufe (temporäre Ordner, der Ordner `fixtures/`) werden vor dem Vergleich durch `/fixtures` ersetzt, zum Beispiel `/fixtures/mock-session/data/tickets.csv` und `/fixtures/papers/paper.coated-135.json`. Ausgaben der Export-Aufnahme laufen über feste, erfundene Pfade (`/export/…`); eine Attrappe der Worker schreibt nichts.
- **Presets:** Die Aufträge nutzen eingebaute Bibliothekseinträge (Papiere, Pressen, Falzschema `fold.roll-6`, Markensätze). Nur Falzschemas für Signaturen und ein Testpapier sind im Auftrag eingebettet.
- **Größe:** jede Datei unter 1 MB. `large-500-sheets` enthält die Bogenliste (500 Bögen), je 60 Seiten und drei Bögen, nicht den ganzen Auftrag.
- **Basisablauf:** Jede Aufnahme beginnt mit `get_view`, `get_slice` für `meta`, `job`, `sources`, `pages {0, 1000}`, `products`, `layouts`, `issues`, `imposed`, `sheet` (erstes Layout, Bogen 0), `stats`, `signature_plan`, `cut_plans`, `gang_plans`, `history` und `get_settings`. Abweichungen stehen in der Tabelle.
- **Datenquelle:** `data/tickets.csv` (20 erfundene Datensätze, Trennzeichen `;`) gehört zu `vdp-tickets`; sie ist eigenes Material ohne Fremdquelle.

## Aufnahmen

| Name | Referenzauftrag | Anfragen (kurz) |
|---|---|---|
| `empty` | Neuer Auftrag „Unbenannt“ ohne Quellen, Seiten und Layouts | `new`, Basisablauf ohne `sheet` (kein Layout), `list_documents`, `list_assets` je Art, `list_templates` |
| `booklet-saddle-16` | A5-Broschüre, Rückstichheftung, 16 Seiten, Schön- und Widerdruck, Markensatz Standard | `set_property /meta/name`; `update_view` select (Nutzen), show, flip_side, step_sheet; Geste `begin_tx` (`history-drag-gutter`, `if_revision`) mit zwei `dispatch` von `/generator/cell/spine` und `commit_tx`; `undo`, `redo`, `history`; `replace_last`; `dispatch` mit veralteter `if_revision` (Fehler `stale`); `set_property /generator/cell/lip` |
| `book-perfect-cover` | Klebebindung, 128 Seiten in 16er-Signaturen, Umschlag aus vier Einzelseiten, Rückenbreite aus dem Papier | `set_property` Auflage (`/quantity`) und Papier des Inhalts (`/paper`); `signature_plan` erneut |
| `cards-step-repeat` | Visitenkarten 85 × 55 im Step-and-Repeat auf SRA3, je eine Seite für Vorder- und Rückseite | `set_property /generator/rows` und `/generator/cols`; `update_view` select, `select_similar same_row`, `same_column` |
| `step-overrides` | Step-and-Repeat 2 × 2 mit verschobenem, gedrehtem und ausgeblendetem Nutzen | `select_similar overrides`; `clear_slot_overrides` für einen Nutzen, dann für alle |
| `nup-2x2-duplex` | Fortlaufendes 2 × 2 Nutzen, 24 Seiten A5, Schön- und Widerdruck, drei Bögen | `set_property /sheet/work_style` auf Umschlagen; `update_view last_sheet` |
| `cut-stack-cards` | Cut-and-Stack, 100 Karten auf 4 × 3 Nutzen | `set_property /generator/max_stack`; `imposed` erneut |
| `gang-mixed` | Sammelform mit drei Produkten in Blöcken, Schön- und Widerdruck | `set_property /generator/items/0/quantity`; `gang_plans` erneut |
| `tiling-poster` | A1-Plakat in Kacheln auf A3, Klebekante rechts | `set_property /generator/overlap` |
| `manual-free` | Freie Montage mit drei Nutzen (einer gedreht) und zwei Hilfslinien | `set_property` Nutzen verschieben (`/generator/slots/1/trim_rect`), Hilfslinie anfügen (`/guides`), sperren (`/guides/2/locked`) |
| `folded-flyer-6` | Gefalzter Flyer, Wickelfalz mit sechs Seiten, eingebautes Falzschema | `get_asset` des Falzschemas `fold.roll-6`; `list_assets fold_scheme` |
| `sig-creep` | Signatur mit 32 Seiten, Schachtelung durch Verschieben ausgeglichen | `set_property /creep/method` auf Skalieren |
| `sig-auto-plan` | Automatische Signaturplanung, 52 Seiten mit Blindseiten | `signature_plan`; `set_property /generator/blanks` (vor die letzte Seite); `signature_plan` erneut |
| `marks-custom` | 2 × 2 Nutzen mit Markensatz Offset und eigenen Marken (Text, Passkreuz) | `add_mark` (Strichcode); `set_property` auf `/overrides` einer Marke (Ankerversatz); `remove_mark`; `update_view` select (Marke) |
| `vdp-tickets` | Nummerierte Eintrittskarten im Cut-and-Stack, Datenquelle mit 20 Datensätzen | `start_task open_data`; `records {0, 20}`; `imposed`; `issues` (die Meldung zur Datenquelle verschwindet) |
| `spreads-split` | Vier Seiten, zwei davon Doppelseiten | `split_spreads` für zwei Seiten; `pages` erneut |
| `issues` | Fehlende Quelle, RGB-Bild ohne Auflösung, niedrige effektive Auflösung, fehlender Beschnitt; dazu ein Buch mit 40 Seiten in Signaturen zu 16, 16 und 8 Seiten, dessen dritter Bogen eine eigene Form hat: ein Nutzen der Rückseite liegt im Greiferrand (`W_SLOT_OUTSIDE_PRINTABLE` auf der Rückseite von Bogen 3, wie die Engine Formmeldungen ortet auch von Bogen 1) | `validate`; `issues`; `check_sources` (setzt den Status der Quellen als Verlaufsschritt); `sheet` Buch, Bogen 3; `locate_pages` für eine Seite mit Beschnittwarnung |
| `large-500-sheets` | 2.000 Seiten, 2 × 2 einseitig, 500 Bögen; ein Markensatz mit einer Marke, die nur auf den Bögen 3, 217 und 497 gilt und außerhalb des druckbaren Bereichs liegt (je Bogen eine Warnung `W_MARK_CLIPPED` mit Ort `sheet`) | Basisablauf mit 60 Seiten und ohne `job`; `pages` ab 1000 und ab 1940; `sheet` 250 und 499 |
| `duplex-registration` | Digitaler Duplexauftrag, Step-and-Repeat 3 × 3, Rückseite mit Passerkorrektur | `set_property /sheet/back_registration` |
| `read-only` | Die Broschüre schreibgeschützt geöffnet | `list_documents` (`read_only`); `dispatch`, `undo` und `save` scheitern mit `read-only` |
| `export` | Die Broschüre, Worker durch Attrappe ersetzt | `start_task export`, `export_data` (JDF), `export_proof` (Leseprobe), je mit `task_finished`; `list_tasks` |
| `suggestions` | Flyer ohne Layout (Auflage 2.000, 4/4, Bilderdruck 135 g/m² aus der Bibliothek) | `start_task suggest` (Teil, neues Layout); `dispatch apply_suggestion` mit dem ersten Vorschlag; `imposed` |
| `library` | Vierfach-Auftrag, Benutzerordner der Bibliothek im temporären Ordner | `list_assets` mit `query`; `get_asset`; `save_asset` (Benutzerebene); `list_assets`; `delete_asset` (eingebaut: `read-only`, Benutzer: gelöscht); `get_asset` unbekannt (`no-such-asset`); `save_template`; `list_templates` |
| `template-booklet-16` | Vorlage der A5-Broschüre: 16 Platzhalterseiten, keine Quellen, Rückstichheftung | Basisablauf (für das Ausschießmuster mit „n“, `canvas.md` 2) |

## Grenzen der Aufnahmen

- **`list_tasks`:** Der `Recorder` führt gestartete Aufgaben zu Ende, bevor er die nächste Anfrage sendet. Die Liste ist deshalb in `export` leer; laufende Aufgaben gibt es nur mit einem echten `SessionHandle`.
- **`empty`:** Ohne Layout gibt es keinen „ersten Bogen“, `sheet` entfällt.
