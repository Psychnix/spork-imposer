# Spec: Kern-Panels, Schnellstart und Arbeitsbereiche

> M6b, geschrieben von Opus. Umsetzung in M9 (Sonnet). Grundlage: Plan 7.1, 7.3, 7.4, 7.6, 7.8; `../ui-vorschlaege.md` U3–U8; `../design-prototyp.md` 4–6; `../session-rpc.md`; `../canvas.md` (Kern); [`canvas.md`](canvas.md) (App); [`commands.md`](commands.md); [`shell.md`](shell.md). Gemeinsame Regeln (Daten, Zustände, Änderungen, Texte, Tests): [`README.md`](README.md) 3. Jedes Panel folgt README 2: Zweck, Daten, Aufbau, Aktionen, Zustände, Tastatur, Barrierefreiheit, Abnahmetests. Aktionen, die nur ein Panel kennt, heißen `panel.<id>.<aktion>` und nennen ihren Session-Aufruf.

## 1. Rahmen
### 1.1 Panels dieser Spec
IDs nach `shell.md` 3.2; Fluent-Schlüssel `panel-<id>-…` (README 3.4), Felder des Inspectors `field-<entity>-<pointer>`.
| Panel | ID | Abschnitt |
|---|---|---|
| Quellen | `sources` | 2 |
| Seiten, Seitenvorschau | `pages`, `page_preview` | 3 |
| Bogenleiste | `sheet_strip` | 4 |
| Inspector | `inspector` | 5 |
| Struktur | `structure` | 6 |
| Bibliothek | `library` | 7 |
| Prüfungen | `issues` | 8 |
| Verlauf | `history` | 9 |
| Layout-Vorschläge | `suggestions` | 10 |
| Schnellstart | `quickstart` | 11 |
| Zuletzt geöffnet, Ablagefläche, Beispielaufträge, Neuigkeiten | `recent`, `drop_area`, `examples`, `news` | 12.1 |

### 1.2 Begriffe und Schreibweisen
- **Seite im Auftrag:** Position einer logischen Seite in ihrem Teil (`part.pages`, ab 1). Eine Seite ohne Teil zeigt ihre Poolposition in Klammern („(37)“).
- **Quellseite:** Datei und Seite (`PageKind::Content { source, page_index }`, angezeigt ab 1).
- **Eigenschaftspfad:** `EntityPath` + JSON-Pointer für `set_property`. Pointer folgen den serde-Namen des Modells: Felder `snake_case`; Enums mit Daten als Objekt mit `kind`; Längen als Text mit Einheit (`"3mm"`); `Count` als `"auto"` oder Zahl; `Quadrant` in Grad (0, 90, 180, 270).
- **Zulässige Pointer** (`crates/spork-session/src/command.rs`): `job` nur unter `/meta`, `/output`, `/exports`, `/mark_sets`, `/data`, `/overrides` (`../session-rpc.md` 4.2); `product` nicht unter `/parts`; sonst jeder Pointer außer `/id`.
- **Bogen n** = `SheetSummary.position + 1`; **Nutzen k** = `SlotKey.index + 1`.

### 1.3 Lücken
Fehlt eine Anfrage, zeigt das Panel die Stelle ausgegraut mit Tooltip `ui-not-available` (wie `panels-domain.md` 1.4); Umwege gibt es nur, wo diese Spec sie nennt.
| Nr. | Anfrage / Änderung | Gebraucht in | betrifft |
|---|---|---|---|
| L1 | `assign_pages` (`commands.md` 14) | Seiten auf Nutzen ziehen (3.5) | Session, M8 |
| L2 | `instantiate_template` | Vorlage anwenden (7.4) | Session, M9 |
| L6 | `spork_session::defaults` | Vorgaben 5.5 | Session, M9 |
| L7 | `files.md` A5 (`import_asset`, `export_asset`), A6/A7 (Quellen suchen, neu verknüpfen) | 2.4, 7.6 | Session, M11 |
| L8 | Ausschnitt `analysis { source }` | 2, 3, 5.3, 11 | Session, M8 |
| L10 | `locate_pages { doc, pages }` | Badge „in Layout X“, Sprung zur Seite (3, 8.4) | Session, M8 |
| PC1 | Anfrage `split_layout_by_size { doc, layout, if_revision? }` (`session-rpc.md` 4.2a) über `spork_engine::sizes::split_by_size`: ersetzt das Layout durch je eines je Endformat (Regel `page_size`, Toleranz 0,5 mm wie in der Engine), Verlaufstext `history-split-by-size`; eine Anfrage statt eines Befehls, weil die Gruppen die Analysen der Quellen brauchen | Beheben `I_MIXED_PAGE_SIZES` (8.5), 5.4 | Session, M9 |
| PC2 | Einstellungsfeld `favorite_assets: Vec<AssetRef>` | Favoriten (7) | Session, M9 |
| PC3 | Passwort einer geschützten Quelle: `add_sources { passwords?, remember? }` und `replace_source { password?, remember? }` (`session-rpc.md` 8.2); die Session merkt es als `SecretRef::Session` oder auf Wunsch (`remember: keyring`) im Schlüsselbund (`SecretRef::Keyring`), den die App als `SecretStore` liefert, nie im Auftrag, Log oder Diagnosepaket; Exporte geben es der CLI über die Standardeingabe | `E_SOURCE_ENCRYPTED`, `password-required` (2.4) | Session, M9 |
| PC4 | `HitOptions.locked: BTreeSet<ItemId>` im Treffertest | Sperre (6.4) | `spork-canvas`, M9 |
| PC8 | `preview_suggestion { doc, suggestion }` → `sheet { ImposedSheet }`: wendet den Vorschlag auf eine Kopie des Auftrags an (`spork_engine::suggest::apply`), schießt nur das neue Layout aus und gibt seinen ersten Bogen; der Auftrag bleibt unverändert | Mini-Bogen der Karten (10.3) | Session, M9 |
| PC5–PC7 | Engine- und Modellangaben | 5.2, 5.4, 7 | Abschnitt 14, `../engine-backlog.md` E9–E11 |

## 2. Quellen
### 2.1 Zweck
Quelldateien des Auftrags mit Zustand und Eigenschaften; Hinzufügen, Ersetzen, Neu verknüpfen, Entfernen.

### 2.2 Daten
`sources` (neu nach `job_changed` mit `sources`); je Quelle L8 `analysis { source }`; `issues` (nach `imposed_changed`) mit Ort `source`; Auswahl (`SelectionItem::Source`); laufende Aufgaben (`list_tasks`, `task_progress`).

### 2.3 Aufbau
Tabelle in Auftragsreihenfolge, Spaltenbreiten im Arbeitsbereich gespeichert.
| Spalte | Inhalt | Daten |
|---|---|---|
| Zustand | `✓ ok`, `✗ fehlt`, `↻ geändert` (Symbol und Text, `panel-sources-status-<status>`) | `status` |
| Datei | Name; Tooltip: `path_abs`, `path_rel`, Größe | `SourceDoc` |
| Art | PDF; Bild mit Format, Pixeln, dpi (`fallback_dpi`, wenn die Datei keine nennt) | `kind`, L8 `meta.image` |
| Seiten | Zahl | `page_count` |
| Formate | Endformate gruppiert („A5 (32)“, „148 × 210 mm (2)“); Name eines Bogenformats der Bibliothek nur bei exakter Gleichheit | L8 `meta.pages[].boxes` |
| Farben | Farbfamilien und Sonderfarben mit Namen | L8 `report.pages[].colors`, `meta.spot_colors` |
| PDF/X | Version oder „–“; Tooltip Ausgabebedingung | L8 `report.pdfx_version`, `output_intents` |
| Schriften | Zahl nicht eingebetteter Schriften mit `⚠`, Tooltip Namen | L8 `report.fonts` |
| Meldungen | höchste Schwere mit Zahl | `issues` |
Summenzeile: „3 Quellen · 68 Seiten · 1 fehlt“. **Details** (aufklappbar, „Erweitert“): Ersatzauflösung `source /fallback_dpi` (Integer dpi, leer = 300), Ebenen, Reparaturen, Verschlüsselung (nur Anzeige). Oben im Panel stehen die Hinweis- und Entscheidungsleisten aus `files.md` 6.2 und 6.3.

### 2.4 Aktionen
| Aktion | Auslöser | Ausführung |
|---|---|---|
| Hinzufügen | „+“, Dateien auf das Panel ziehen | `file.add_sources` (Ziehen ohne Dialog) |
| Ersetzen | Kontextmenü | `file.replace_source` |
| Neu verknüpfen | Kontextmenü, Doppelklick auf `✗` | `files.md` 6.2 (eine Quelle) |
| Ordner durchsuchen | Kopfzeile, wenn Quellen fehlen | `files.md` 6.2 (L7, A6/A7) |
| Neu laden | Zeile mit `↻` | `files.md` 6.3 |
| Passwort eingeben | Zeile nach `password-required` oder mit `E_SOURCE_ENCRYPTED` | Inline-Feld (maskiert) und Schalter „im Schlüsselbund merken“ → `replace_source` mit Passwort (PC3) |
| In Ordner zeigen, In Standard-Anwendung öffnen | Kontextmenü | Systemaufruf mit `path_abs` (README 3.1) |
| Entfernen | `Entf`, Kontextmenü | `edit.delete` |
| Verknüpfungen prüfen | ↻ in der Kopfzeile | `file.check_links` |
| Auswählen | Klick, `Strg`/`Umschalt`+Klick | `update_view select { items, mode }` |
| Seiten zeigen | `Enter`, Doppelklick auf `✓` | Seiten-Panel mit Filter Quelle (3.3) |

### 2.5 Zustände
Leer: „Noch keine Quellen. PDF oder Bild hier ablegen oder Quellen hinzufügen.“ mit `file.add_sources`. Analyse läuft: Zeile je Datei mit Fortschritt und „Abbrechen“ (`cancel_task`). Ohne L8: Formate, Farben, PDF/X, Schriften ausgegraut. Übrige: README 3.2.

### 2.6 Tastatur
Pfeile, `Enter` Seiten zeigen, `Entf` Entfernen, `Strg+I` Hinzufügen, Kontextmenütaste.

### 2.7 Barrierefreiheit
Rolle Tabelle; Zeilenname „<Datei>, <Zustand>, <n> Seiten, <Meldungen>“.

### 2.8 Abnahmetests
1. `booklet-saddle-16`: Quellen mit `✓`, Seitenzahlen wie in der Aufnahme.
2. `issues`: die fehlende Quelle zeigt `✗ fehlt`; Doppelklick öffnet den Dateidialog, die Auswahl sendet `start_task replace_source` mit derselben `source`.
3. `empty`: Ablegen zweier Dateien sendet `start_task add_sources { files: [beide] }`.
4. `read-only`: Hinzufügen, Ersetzen, Entfernen gesperrt; „In Ordner zeigen“ verfügbar.
5. Bedienhilfen-Baum: Zeilenname nach 2.7.

## 3. Seiten
### 3.1 Zweck
Seitenpool und Teile mit großen Vorschaubildern; Auswählen über Bereichsausdrücke, Umordnen, Einfügen, Zuweisen (U4).

### 3.2 Daten
- `pages { start, count }` für den sichtbaren Bereich plus eine Bildschirmseite Vorlauf (höchstens 1.000 je Anfrage); `total` gibt die Länge. Neu nach `job_changed` mit `pages` oder `page_order`.
- `products` (Teile, Seitenlisten), `sources` (Dateinamen), L8 (Endformat, BleedBox).
- `issues` mit Ort `page` oder `field` auf einer Seite.
- L10 `locate_pages` für alle sichtbaren Seiten in einer Anfrage, je Revision im `SliceStore` gemerkt (Badge „in Layout X“). Filter „ungenutzt“ = Seiten mit `I_PAGE_UNUSED`.
- Vorschaubilder über den Kachel-Dienst (`canvas.md` 3), Stufe nach Kachelgröße.

### 3.3 Aufbau
- **Kopfzeile:** Raster/Liste; Vorschaugröße (64–320 px); Gruppierung (keine · nach Teil · nach Quelle · nach Format); Filter (alle · ungenutzt · mit Prüfmeldung · Quelle ▸ · Format ▸); Bereichsfeld (3.4); `pages.insert_blank`; `pages.add`.
- **Gruppierung** Standard „nach Teil“, wenn es Teile gibt, sonst „keine“. „Nach Teil“: Abschnitt je Teil „<Teil> · <n> Seiten“ in `part.pages`-Reihenfolge, am Ende „Ohne Teil“; „keine“: Poolreihenfolge.
- **Kachel:** Bild mit den Anpassungen der Seite (Drehung, Spiegeln) und Endformat-Umriss; groß die Seite im Auftrag; darunter „<Datei> · S. <q>“ bzw. „Vakat“ oder „Platzhalter <b × h>“; Prüfstatus (höchste Schwere mit Zahl oder `✓`); Badges mit Symbol und Kurztext: gedreht, skaliert, Anschnitt erzeugt, kein Anschnitt (keine BleedBox bei `from_bleed_box`), Vakat, Platzhalter, Doppelseitenhälfte, Kopien, nicht ausgeben, ungenutzt, „in <Layout>“.
- **Liste:** Miniatur 48 px, Seite im Auftrag, Datei, Quellseite, Endformat, Badges, Prüfstatus. Spaltensortierung ändert nur die Anzeige.
- Nur sichtbare Kacheln werden gebaut; bis zum Bild graue Fläche mit Seitenzahl.

### 3.4 Bereichsausdrücke
Das Bereichsfeld nutzt `spork_expr::PageRange` (dieselbe Grammatik wie `AssignRule::PageRange`):
```
liste   = eintrag { ("," | ";") eintrag }
eintrag = "gerade" | "even" | "ungerade" | "odd" | spanne
spanne  = grenze [ "-" grenze ] [ ":" k ]
grenze  = zahl | "n" | "(" ausdruck ")" | grenze ("+" | "*" | "/") grenze
```
- `n` = Seitenzahl des Bezugsbereichs; `/` rundet ab; Subtraktion nur in Klammern (`(n-1)-n`); `:k` nimmt jede k-te Seite ab dem Spannenanfang; rückwärts (`8-1`) erlaubt; Ergebnis in Ausdrucksreihenfolge.
- **Bezugsbereich:** bei „nach Teil“ der Teil mit dem Fokus (sonst der erste), Nummern = Seiten im Auftrag; sonst der Pool.
- `Enter` → `update_view select { items, mode: replace }`, `Umschalt+Enter` → `add`. Fehler mit Position (`ExprError`) unter dem Feld, Auswahl bleibt. Trefferzahl live im Feld.
- Kontextmenü „Auswählen ▸“: gerade (`gerade`), ungerade (`ungerade`), erste Hälfte (`1-n/2`), zweite Hälfte (`n/2+1-n`), erste und letzte (`1, n`), jede k-te … (`1-n:k`, k inline).

### 3.5 Aktionen
| Aktion | Auslöser | Ausführung |
|---|---|---|
| Auswählen | Klick; `Strg` umschalten; `Umschalt` Spanne; Gummiband | `update_view select { items, mode }` |
| Umordnen | Auswahl zwischen Kacheln ziehen | „keine“: `move_pages { pages, to }`, `to` = Poolposition vor der Zielkachel ohne die gezogenen Seiten. „Nach Teil“, gleicher Teil: `set_part_pages`. Anderer Teil: Transaktion `history-move-pages` mit `set_part_pages` für beide Teile. Andere Gruppierungen: gesperrt, Hinweis in der Statusleiste |
| Verschieben nach … (`pages.move_to`, `commands.md` 6) | Kontextmenü, Menü Seiten; kein eigenes Kürzel, `Strg+Umschalt+M` gehört zu `marks.toggle_all` | Inline „Zielposition“ (1 bis Anzahl im Bezugsbereich), dann wie Umordnen; Raster scrollt zum Ziel und fokussiert die erste verschobene Seite (U4) |
| Auf Nutzen ziehen | in den Canvas ziehen | `../canvas.md` 9 → L1 |
| Kontextmenü Seiten | Kontextmenü | Befehle `pages.*` (`commands.md` 6) |
| Seite zeigen | Doppelklick | L10: erster Treffer → `update_view show { layout, sheet, side }` und `select [slot]`; ohne Treffer Inspector-Tab Seite |
| Dateien ablegen | Dateien auf das Panel | `start_task add_sources { files, part, at }` mit Teil und Position der Ablagestelle |

### 3.6 Zustände
Leer: „Noch keine Seiten. PDF hier ablegen oder Seiten hinzufügen.“ (`pages.add`). Filter ohne Treffer: „Keine Seiten für diesen Filter.“ mit „Filter zurücksetzen“. Neue Seiten während der Analyse: Fortschrittsbalken statt Bild. Schreibgeschützt: Ziehen und Ändern gesperrt, Auswahl bleibt.

### 3.7 Tastatur
Pfeile bewegen den Fokus, `Umschalt`+Pfeile erweitern, `Leertaste` schaltet um, `Strg+A` (`edit.select_all`, `scope: pages`), `Entf` (`pages.delete`), `Alt+↑/↓` verschiebt die Auswahl um eine Position, `Strg+F` Bereichsfeld.

### 3.8 Barrierefreiheit
Rolle Raster; Kachelname „Seite 17 im Auftrag, Quellseite 12 aus Inhalt.pdf, Warnung: Anschnitt fehlt“ mit den Badges. Umordnen ohne Ziehen: „Verschieben nach …“, `Alt+↑/↓`.

### 3.9 Seitenvorschau (`page_preview`)
- **Zweck/Daten:** erste ausgewählte Seite (oder Seite des ersten ausgewählten Nutzens) groß; L8 der Quellseite, `pages`; Bild über den Kachel-Dienst.
- **Aufbau:** Einpassen-Zoom; Umrisse MediaBox, CropBox, BleedBox, TrimBox (schaltbar, Farben `canvas.md` 4.4), Inhaltsbereich (`objects.content`) gestrichelt; Fußzeile mit Maßen in `settings.units`.
- **Aktionen:** Doppelklick → Inspector-Tab Seite, Sektion Boxen. **Zustände:** keine Auswahl: „Seite wählen, um sie hier zu sehen.“; Vakat/Platzhalter: Rechteck mit Maß. **Barrierefreiheit:** Bild mit Name „Seite <p>, <Endformat>“, Maße als Text.

### 3.10 Abnahmetests
1. `booklet-saddle-16`: Kachel 1 zeigt „1“, Datei · S. 1 und `✓`; Abschnitt des Teils mit 16 Seiten.
2. Bereichsausdrücke bei 16 Seiten: `1-8, 13` → 9 Seiten; `gerade` → 8; `1-n/2` → 1–8; `1, n` → 1 und 16; `1-n:4` → 1, 5, 9, 13; `(n-1)-n` → 15, 16; `1-` → Fehler mit Position, Auswahl unverändert. Die `select`-Anfrage nennt die IDs in Ausdrucksreihenfolge.
3. U4 mit `large-500-sheets` (2.000 Seiten): Seite 17 „Verschieben nach“ 5 → genau eine Änderung (`move_pages` bzw. `set_part_pages`); Raster scrollt zu 5 und fokussiert; Rückgängig sendet `undo`.
4. Gruppierung „keine“: Seiten 3 und 4 vor Seite 1 ziehen → `move_pages { to: 0 }`; hinter Seite 8 → `to: 6`.
5. `spreads-split`: Badge „Doppelseitenhälfte“ an den geteilten Seiten.
6. `large-500-sheets`: Scrollen zu Seite 1.001 fordert `pages { start: 1000, … }` an, nie mehr als 1.000 Einträge je Anfrage.
7. Bedienhilfen-Baum: Kachelname nach 3.8.

## 4. Bogenleiste (`sheet_strip`)
### 4.1 Zweck
Alle Bögen mit Miniatur von Vorder- und Rückseite, Nummer und Prüfstatus; Klick springt im Canvas (U5).

### 4.2 Daten
`imposed { layout: None }` → `SheetSummary` (`id`, `position`, `part`, `copies`, `run_length`, `work_style`, `back`, `variable`, `issues` = Zahl je Schwere), neu nach `imposed_changed`; `sheet { layout, index }` nur für sichtbare Miniaturen (die App hält die letzten 200); Namen aus `products` und `layout`; Ansichtszustand `active_layout`, `active_sheet`, `active_side`.

### 4.3 Aufbau
- **Kopfzeile:** „Alle“ / „Mit Prüfmeldungen“ (Segmented); „Bogen [n] von N“ mit ◂ ▸; Gruppierung (nach Layout · nach Teil · keine); Größe S/M/L (64/96/128 px).
- **Gruppenkopf:** „<Layout> · <Teil> · <k> Bögen“, einklappbar.
- **Miniatur:** Vorderseite links, Rückseite rechts; ohne eigene Rückseite nur vorne, bei Umschlagen/Umstülpen Rückseite mit „gleiche Form“; darunter „Bogen <n>“ und „× <copies>“ bei Auflage ≠ 1; oben rechts Symbol der höchsten Schwere mit Gesamtzahl; Badge „variabel“.
- Aktiver Bogen mit Rahmen in `accent`, aktive Seite unterstrichen. Die Nummer ist immer die echte Position, auch gefiltert.

### 4.4 Aktionen
| Aktion | Auslöser | Ausführung |
|---|---|---|
| Bogen zeigen | Klick, `Enter` | `update_view show { layout, sheet, side }`; `side` = angeklickte Hälfte, sonst die aktuelle |
| Mehrfachauswahl | `Strg`/`Umschalt`+Klick | app-lokale Bogenauswahl |
| Nur diese Bögen ausgeben (`panel.sheet_strip.export_selected`) | Kontextmenü | Panel Ausgabe mit dieser Bogenauswahl (`panels-domain.md` 11) |
| Springen | Sprungfeld | `show` auf Bogen n; außerhalb des Filters schaltet die Leiste sichtbar auf „Alle“ und fokussiert ihn |
| Vor/Zurück | ◂ ▸, `Bild↑/↓` | gefiltert der vorige/nächste gefilterte Bogen, sonst `sheet.previous`/`sheet.next` |
| Erster/Letzter | `Pos1`/`Ende` | gefiltert die Grenzen der Liste, sonst `sheet.first`/`sheet.last` |

### 4.5 Zustände
Leer: „Noch keine Bögen. Layout anlegen oder Layout-Vorschläge holen.“ mit `job.suggest`. Filter leer: „Keine Bögen mit Prüfmeldungen.“ Veraltet: alte Miniaturen, Hinweis nach 300 ms (U9).

### 4.6 Tastatur
Pfeile (je nach Ausrichtung des Docks), `Enter`, `Bild↑/↓`, `Pos1`/`Ende`, `Strg+G` Sprungfeld.

### 4.7 Barrierefreiheit
Rolle Liste; Name „Bogen 217 von 500, eine Warnung“ (Pluralformen über Fluent); aktiver Bogen als ausgewählt markiert.

### 4.8 Abnahmetests
1. U5 mit `large-500-sheets` (ergänzt, 13.2): Filter zeigt genau die Bögen 3, 217, 497 in dieser Reihenfolge mit echter Nummer; Sprung auf 350 schaltet auf „Alle“ und fokussiert ihn; `Pos1`/`Ende` an den Grenzen der gefilterten Liste; Name „Bogen 217 von 500, eine Warnung“.
2. Die Zahlen gleichen dem Panel Prüfungen (dieselbe Aufnahme).
3. `booklet-saddle-16`: Klick auf die Rückseite von Bogen 2 sendet `show { sheet: 1, side: back }`.
4. Bei 500 Bögen wird `sheet` nur für sichtbare Miniaturen angefordert.

## 5. Inspector
### 5.1 Kontext-Tabs und Pfadzeile
| Tab | Objekt |
|---|---|
| Auftrag | der Auftrag |
| Produkt | Produkt der Auswahl, sonst Produkt des Teils des aktiven Bogens; nur ab zwei Produkten (sonst stehen seine Felder im Tab Auftrag) |
| Teil | ausgewählter Teil, sonst Teil der ausgewählten Seite, sonst `SheetSummary.part` des aktiven Bogens |
| Layout | `active_layout` |
| Bogen | aktiver Bogen (`active_layout`, `active_sheet`) |
| Nutzen | ausgewählte Nutzen |
| Seite | ausgewählte Seiten, sonst die Seiten der ausgewählten Nutzen (`Placement.logical_page`) |
| Marke | ausgewählte Marken; Felder `panels-domain.md` 2.5 |
| Ausgabe | Ausgabe des Auftrags; Felder `panels-domain.md` 11 |
- Ein Tab ohne Objekt ist ausgegraut („Kein <Objekt> gewählt“). Bei neuer Auswahl wechselt der Tab auf das spezifischste Objekt (Marke > Nutzen > Seite > Teil > Produkt > Layout); leere Auswahl lässt ihn stehen; die Stecknadel (`panel.inspector.pin`) hält ihn fest.
- **Pfadzeile:** `<Auftrag> › <Produkt> › <Teil> › <Layout> › Bogen <n> › <Vorder-/Rückseite> › Nutzen <k> › Seite <p>`, bis zum Objekt des Tabs, Produkt nur ab zwei Produkten; jedes Glied wechselt auf seinen Tab; Mehrfachauswahl endet mit „(<m> Objekte)“.
- **Sektionen** nach 5.3, aufklappbar; „Erweitert“ eingeklappt; Zustand je Tab im Arbeitsbereich gespeichert. Oben im Tab der Block „Prüfmeldungen“ (5.2.5).
- **Feldzeile:** `shell.md` 12.2 (Beschriftung, Herkunftssymbol in fester Spalte, Eingabe, Einheit, Meldungen darunter).
- **Schreiben:** ein Objekt → `dispatch set_property` (Verlaufstext `history-set-property`, von der Session); mehrere Objekte → Transaktion mit `history-set-property` und je Objekt ein `set_property`. Ungültige Entwürfe werden nicht gesendet; `command-failed` steht unter dem Feld. „Gemischt“ nach `shell.md` 12.2.
- **Kontextmenü jedes Feldes:** Als Vorlagenparameter freigeben (7.5) · Ausdruck bearbeiten · Auf Automatik zurücksetzen (wie `✎`) · Hilfe zu diesem Feld (`help.context`, Anker `field-<entity>-<pointer>`).

### 5.2 Herkunftssymbole und Zurücksetzen (U3)
Die Herkunft ergibt sich aus Auftrag (`job`, `products`, `pages`, `layout`), Engine (`imposed`, `sheet`, `signature_plan`), Analyse (L8) und Bibliothek (`get_asset`). Die erste zutreffende Regel gilt; ohne Treffer bleibt die Spalte leer.

#### 5.2.1 `✎` manuell überschrieben
| Fall | Erkennen | Klick auf `✎` setzt |
|---|---|---|
| `rows`, `cols`, `sheets_per_section` | Zahl statt `"auto"` | `"auto"` |
| Rückenbreite | `/spine/kind` = `fixed` | `{"kind":"auto","allowance":"0mm"}` |
| Endformat | `/finished_size/kind` = `fixed` | `{"kind":"from_pages"}` |
| Bogenformat | `fixed`, Größe gleicht keinem Bogenformat der Bibliothek (beide Lagen) | `{"kind":"from_layout","margins":<0 an allen Kanten>}` |
| `/sheet/gripper`, `/sheet/plate` | ≠ Wert der Presse | Wert der Presse |
| `/sheet/grain` | ≠ Laufrichtung des Papiers | Wert des Papiers |
| `/sheet/non_printable`, `/sheet/back_registration` | ≠ `null` | `null` |
| `/generator/cell/milling` bei `perfect_bound`, `/generator/cell/lip` bei `saddle_stitch` | ≠ 0 | `"0mm"` |
| Seitenanpassung (`/adjust/…`: `rotate`, `scale`, `offset`, `anchor`, `trim_source`, `bleed_source`, `copies`, `mirror`, `skip_output`) | ≠ `PageAdjust::default()` je Feld | Standardwert des Feldes |
| Nutzen mit Eintrag in `layout.overrides` | Eintrag vorhanden | `clear_slot_override { layout, slot }` |
| Marke mit Schlüssel in `overrides` | `panels-domain.md` 2.5 | Schlüssel entfernen |
`✎` ist eine Schaltfläche (24 × 24 px) mit dem Namen „<Feld> auf Automatik zurücksetzen“ (`panel-inspector-reset`); der Tooltip nennt den Zielwert. Danach zeigt das Feld den wirksamen Wert mit `ƒ`, `⬡` oder `↳`.

#### 5.2.2 `ƒ` berechnet
Das Modell hält die automatische Form; der Wert kommt aus der Engine oder der Analyse. Eine Eingabe setzt die feste Form (danach `✎`).
| Feld | Wert | Quelle |
|---|---|---|
| Rückenbreite `auto` | berechnete Breite | `signature_plan.spines[].computed` |
| Bogenformat `from_layout` | Papierformat des aktiven Bogens | `SheetSummary.paper_rect` |
| Endformat `from_pages` | Endformat der Seiten des Produkts, so wie die Engine es nimmt: die Größe, die die meisten Seiten des Hauptteils teilen, bei Gleichstand die der ersten (Leerseiten, Umschläge und Schutzumschläge zählen nicht) | L8 |
| Signaturplan `auto` | genutzte Schemata („2 × fold.cross-16, 1 × fold.cross-8“) | `signature_plan.signatures[].fold_scheme` |
| `"auto"`-Zahlen, Drehung `auto_best` | gewählte Zahl bzw. Drehung | PC5; bis dahin „automatisch“ |
| Nutzen: Lage, Drehung, Kopf, Bund, Bundzuwachs, erzeugter Anschnitt | aus der Platzierung (schreibgeschützt außer Freie Montage) | `sheet` → `Placement` |
| Kennzahlen des Bogens | Werte (schreibgeschützt) | `SheetSummary` |

#### 5.2.3 `⬡` aus Preset
- Der Wert gleicht dem eines Assets, auf das der Auftrag verweist: Greiferrand und Platte der Presse (`/sheet/press`), `non_printable`/`back_registration` = `null` (von der Presse), Laufrichtung des Papiers (`/sheet/paper`), Bogenformat `fixed` gleich einem Bogenformat der Bibliothek (erstes nach Ebene und Name), Falzschema, Markensätze, Werte des Ausgabeprofils.
- Tooltip „Aus <Art>: <Name>“; weicht die eingebettete Kopie (`job.overrides`) von der Bibliothek ab, zusätzlich „eingebettete Kopie“ (siehe `I_PRESET_CHANGED`). Klick öffnet das Asset in der Bibliothek.
- **`PresetHeader`** (`shell.md` 12.2) tragen die Sektionen Bogen › Presse (Felder Greiferrand, Platte, Druckbarer Bereich, Duplex-Passerkorrektur), Bogen › Papier (Laufrichtung) und Bogen › Bogen (Bogenformat). „(geändert)“, wenn ein Feld der Sektion `✎` trägt. „Auf Preset zurücksetzen“ = Transaktion `history-apply-asset` mit allen Rücksetzungen der Sektion; „Als Preset speichern …“ = Kopie des Assets mit den Werten der Sektion (`save_asset`, Ebene Benutzer, ID nach 7.6); „Preset aktualisieren“ = `save_asset` des Assets (nur beschreibbare Ebene).
- Herkunft „aus Vorlage“ lässt sich nicht bestimmen: Der Auftrag hält nicht fest, welche Werte eine Vorlage gesetzt hat (PC6).

#### 5.2.4 `↳` geerbt
| Feld | geerbt von | Tooltip |
|---|---|---|
| Layout › Teile leer | alle Teile | „Alle Teile (vom Auftrag)“ |
| Teil › Papier `null` | `/sheet/paper` des ersten Layouts, das diesen Teil enthält (ohne Teile: alle Teile) und ein Papier setzt, wie die Engine es für die Rückenbreite wählt | „Vom Layout <Name>“ |
| Layout › Fräsrand = 0 (`perfect_bound`), Vorfalz = 0 (`saddle_stitch`) | `/binding/milling` bzw. `/binding/lip` des Produkts | „Von der Bindung“ |
| Nutzen › Anschnitt, Schnittmarken-Ecken, Drehung ohne Überschreibung | Layout | „Vom Layout“ |
| Nutzen › Ausrichtung, Skalierung der Seite | logische Seite | „Von Seite <p>“ |
Klick auf `↳` wechselt auf den Tab des Ursprungs und fokussiert das Feld.

#### 5.2.5 Prüfmeldungen am Feld
- Eine Meldung gehört zu einem Feld, wenn (a) ihr Ort `field { path }` ist mit gleichem `target` und gleichem `pointer`, oder (b) ihr Ort das Objekt des Feldes ist und ihr Argument `field` dem letzten Glied des Pointers gleicht (`work_style` → `/sheet/work_style`).
- Ist `path.pointer` Präfix mehrerer Felder, steht sie unter dem Sektionskopf; alle übrigen Meldungen des Objekts stehen im Block „Prüfmeldungen“ oben im Tab.
- Darstellung: Symbol und Text (`issue-<code>`) unter dem Feld, getrennt vom Herkunftssymbol; Klick führt zum Eintrag im Panel Prüfungen.

### 5.3 Felder je Kontext
**Komponenten:** `Length` (`NumberField` mit Einheit), `Number`, `Integer` (`NumberField` ohne Einheit), `Insets` (`LinkedInsets`), `Size` (Breite × Höhe mit Tauschen), `Point` (x, y), `Segmented`, `Anchor9`, `PageRef` (`PageRefField`) nach `shell.md` 12.2; einfache Komponenten: `Text`, `TextArea`, `Select`, `Switch`, `Date` (`JJJJ-MM-TT`), `Tags`, `List`, `Asset` (Auswahl aus `list_assets`, Favoriten oben), `Range` (Bereichsausdruck 3.4). „(E)“ = Sektion „Erweitert“. Ein `Segmented` oder `Select`, das die Variante wechselt, sendet das ganze Objekt mit den genannten Vorgaben; „leer = `null`“ heißt, ein leeres Feld sendet `null`.

#### 5.3.1 Auftrag (`job`)
| Feld | Pointer | Komponente | Hinweis |
|---|---|---|---|
| **Auftragsdaten** | | | |
| Name, Kunde, Auftragsnummer | `/meta/name`, `/meta/customer`, `/meta/order_number` | Text | |
| Liefertermin | `/meta/due_date` | Date, leer = `null` | |
| Schlagwörter | `/meta/tags` | Tags | |
| Notizen | `/meta/notes` | TextArea | |
| **Produkt** (genau eines) | Felder 5.3.2 | | |
| **Teile** | Liste: Name, Art, Seitenzahl | List | Klick wählt; „+“ = `job.add_part.*`; Entfernen = `edit.delete` |
| **Layouts** | 5.4 | | |
| **Variable Daten** | `/data` | Zusammenfassung (Datei, Felder, Datensätze) | „Öffnen“ zeigt das Panel Variable Daten; Ändern über `set_property` `/data` (`panels-domain.md` 3) |
Die Maßeinheit ist eine Einstellung (`settings.units`, `shell.md` 11), kein Feld des Auftrags.

#### 5.3.2 Produkt (`product { id }`)
| Feld | Pointer | Komponente | Hinweis |
|---|---|---|---|
| **Produkt** | | | |
| Name | `/name` | Text | |
| Art | `/kind` | Segmented: gebunden, plano, gefalzt | `{"kind":"bound"}`, `{"kind":"flat"}`, `{"kind":"folded","fold":"fold.zigzag-6"}` |
| Falzschema | `/kind/fold` | Asset (Falzschemata) | nur gefalzt |
| Endformat | `/finished_size` | Segmented (aus den Seiten, fest) + Size | fest: wirksamer Wert |
| Auflage | `/quantity` | Integer, leer = `null` | |
| **Bindung** (nur gebunden) | | | |
| Bindung | `/binding` | Segmented mit Pictogrammen | `none`; `saddle_stitch` `lip "0mm"`; `perfect_bound` `milling "3mm"`; `section_sewn`; `spiral`, `wire_o` `hole_margin "8mm"`; `lay_flat`; `head_bind` `back "rotated180"` |
| Vorfalz | `/binding/lip` | Length | Rückstich |
| Fräsrand | `/binding/milling` | Length | Klebebindung |
| Lochrand | `/binding/hole_margin` | Length | Spirale, Wire-O; Kopfbindung leer = `null` |
| Rückseite (Kopfbindung) | `/binding/back` | Segmented: umklappen `rotated180`, wenden `reversed` | Tooltip mit Animation |
| Leserichtung | `/reading_direction` | Segmented `ltr`, `rtl` | |
| Rückenbreite | `/spine` | Segmented (automatisch, fest) | `{"kind":"auto","allowance":"0mm"}`; fest `{"kind":"fixed","width":<wirksamer Wert>}`; aktualisiert sich mit `imposed_changed` |
| Zugabe (E) | `/spine/allowance` | Length | automatisch |
| Breite | `/spine/width` | Length | fest |

#### 5.3.3 Teil (`part { id }`)
| Feld | Pointer | Komponente | Hinweis |
|---|---|---|---|
| Name | `/name` | Text | |
| Art | `/kind` | Select: Umschlag, Inhalt, Beilage, Schutzumschlag, Planobogen, eigene | `cover`, `body`, `insert`, `jacket`, `flat`, `custom` |
| Papier | `/paper` | Asset (Papiere), leer = `null` | `↳` |
| Farbigkeit | `/colors` | Select 4/4, 4/0, 1/1, 1/0, 5/5, eigene (Integer `front`, `back`), unbekannt = `null` | |
| Seiten | `/pages` | Range über dem Pool + „32 Seiten: 1–32“ | sendet `set_part_pages { part, pages }` |
| **Umschlag** (`cover`, `jacket`) | | | erste Eingabe ohne `/cover`: `{"source":{"kind":"single_pages"}}` |
| Quelle | `/cover/source` | Segmented: Einzelseiten, Montagefläche | `{"kind":"single_pages"}`; `{"kind":"spread","outside":<erste Seite des Teils>}` |
| Außen, Innen | `/cover/source/outside`, `/cover/source/inside` | PageRef (innen leer = `null`) | Montagefläche |
| Klappen | `/cover/flaps` (`/front`, `/back`) | Switch + zwei Length | an: je `"80mm"`; aus: `null` |

#### 5.3.4 Layout (`layout { id }`)
| Feld | Pointer | Komponente | Hinweis |
|---|---|---|---|
| **Allgemein** | | | |
| Name | `/name` | Text | |
| Teile | `/parts` | Mehrfachauswahl, leer = alle | `↳` |
| Generator | `/generator` | Segmented mit Pictogrammen | ganzes Objekt aus `defaults::layout` (5.5.2) |
| **Seitenzuordnung** | `/assignment/rules` | 5.4 | |
| **Falzbogen** (`signature`) | | | |
| Falzschema | `/generator/scheme` | Asset (Falzschemata) | `⬡` |
| Nutzen je Bogen | `/generator/n_up` | Integer `cols` × `rows` | |
| Blockinhalt | `/generator/block_content` | Segmented `successive`, `repeat`, `come_and_go` | |
| Sammeln | `/generator/collect` | Segmented `gathering`, `inserting` | |
| Bogen je Lage | `/generator/sheets_per_section` | Count | |
| Signaturplan | `/generator/signature_plan` | Segmented (automatisch, von Hand) | `{"kind":"auto"}`; `{"kind":"manual","schemes":[<scheme>]}` |
| Schemata | `/generator/signature_plan/schemes` | Liste von Assets | automatisch: erlaubte (leer = alle); von Hand: Folge der Lagen |
| Kleine Lage (E) | `/generator/signature_plan/small` | Segmented `auto`, `end`, `middle`, `start` | automatisch |
| Gewichte (E) | `/generator/signature_plan/weights/blanks`, `/forms`, `/signatures`, `/small` | Integer | automatisch |
| Vakatseiten | `/generator/blanks` | Segmented + Liste | `{"kind":"end"}`, `{"kind":"before_last"}`, `{"kind":"at","positions":[]}` |
| **Zelle** (`signature`) | | | |
| Kopf-, Fuß-, Frontbeschnitt | `/generator/cell/trim_head`, `/trim_foot`, `/trim_face` | Length | |
| Bundsteg | `/generator/cell/spine` | Length | |
| Fräsrand, Vorfalz | `/generator/cell/milling`, `/lip` | Length | `↳`/`✎` |
| Vorfalz an (E) | `/generator/cell/lip_side` | Segmented `front`, `back` | |
| Schnittsteg Reihen / Spalten | `/generator/cell/cut_gutter_h`, `/cut_gutter_v` | Length | |
| Stellung | `/generator/cell/orientation_policy` | Segmented: Kopf an Kopf `head_to_head`, Kopf an Fuß `head_to_foot`, automatisch `auto` | |
| Anschnitt | `/generator/cell/bleed/source` | Segmented + Insets | `{"kind":"from_page"}`; `{"kind":"fixed","insets":<3mm>}` |
| Anschnitt höchstens (E) | `/generator/cell/bleed/max` | Insets, leer = `null` | |
| **Raster** (`step_repeat`) | | | |
| Zeilen, Spalten | `/generator/rows`, `/cols` | Count | `ƒ`/`✎` |
| Nutzengröße | `/generator/slot_size` | Size | |
| Drehung | `/generator/rotation` | Segmented (fest, beste, je Reihe) + Segmented 0/90/180/270 | `{"kind":"fixed","rotation":0}`, `{"kind":"auto_best"}`, `{"kind":"per_row","rotations":[0 je Zeile]}` |
| Abstand | `/generator/spacing` | Segmented (Stege, Schrittweite) | `{"kind":"gutters","h":"0mm","v":"0mm"}`; `{"kind":"pitch","x":<Breite>,"y":<Höhe>,"origin":{"x":"0mm","y":"0mm"}}` |
| Stege, Schrittweite, Ursprung | `/generator/spacing/h`, `/v`, `/x`, `/y`, `/origin` | Length, Point | |
| Zeilenhöhen, Spaltenbreiten (E) | `/generator/row_heights`, `/col_widths` | Liste von Length, leer = `null` | |
| Belegung vorne | `/generator/front` | Select | `same_page`, `per_row`, `per_col`, `{"kind":"sequence","copies_per_page":1}`, `{"kind":"matrix","cells":<aktuelle Belegung>}` |
| Belegung hinten | `/generator/back` | Select | `duplex_pairs`, `{"kind":"same_page","page":<erste Seite>}`, `none`, Matrix |
| Letzter Bogen | `/generator/fill_last_sheet` | Segmented `blank`, `cycle` | |
| **Schneiden & Stapeln** (`cut_stack`) | | | |
| Zeilen, Spalten | `/generator/rows`, `/cols` | Integer ≥ 1 | |
| Nutzengröße | `/generator/slot_size` | Size | |
| Stapelfolge | `/generator/stack_order` | Segmented `row_major`, `col_major`, `snake` | |
| Stapelhöhe höchstens | `/generator/max_stack` | Integer, leer = `null` | |
| Leere Nutzen | `/generator/blank_slots` | Segmented `at_end`, `spread` | |
| Beidseitig, Exemplare | `/generator/duplex`, `/copies` | Switch, Integer ≥ 1 | |
| Stücke je Nutzen, Bahnen, Bahnen entlang (E) | `/generator/items_per_slot`, `/sequential_lanes`, `/lane_axis` | Integer, Integer, Segmented `rows`, `cols` | |
| **N-up** (`n_up_sequential`) | | | |
| Zeilen, Spalten, Nutzengröße | `/generator/rows`, `/cols`, `/slot_size` | Integer ≥ 1, Size | |
| Reihenfolge | `/generator/order` | Segmented | `{"kind":"z_row"}`, `{"kind":"n_col"}`, `{"kind":"custom","order":[0,1,…]}` |
| Kopien je Seite, Letzter Bogen | `/generator/copies_per_page`, `/fill_last_sheet` | Integer, Segmented | |
| Duplex | `/generator/duplex_mode` | Segmented `off`, `duplex_pairs` | |
| **Sammelform** (`gang`) | | | Posten und Mengen: `panels-domain.md` 8 |
| Ziel, Nur Guillotine, Blöcke, Abstand | `/generator/strategy`, `/guillotine_only`, `/blocks`, `/spacing` | Segmented `min_sheets`/`min_waste`, Switch, Switch, Length | |
| Formen höchstens, Kosten je Form (E) | `/generator/max_forms`, `/form_cost` | Integer (leer = `null`), Number | |
| **Kacheln** (`tiling`) | `/generator/…` | `panels-domain.md` 9 | |
| **Freie Montage** (`manual`) | `/generator/slots` | Anzahl; Bearbeiten im Tab Nutzen | |
| **Stege** (alle Generatoren außer `step_repeat`, `manual`) | `/gutters/between_columns`, `/gutters/between_rows` | Length | |
| **Blockausrichtung** | `/alignment` | Segmented `center`, `gripper`, `side_lay`, Versatz + Point | Versatz: `{"kind":"offset","offset":{"x":"0mm","y":"0mm"}}` |
| **Bundzuwachs** (`signature`) | | | |
| Methode | `/creep/method` | Segmented (aus, verschieben, skalieren) | `{"kind":"off"}`, `{"kind":"shift","zero_leaf":{"from":"outside","index":0}}`, `{"kind":"scale"}` |
| Nullpunkt-Blatt (E) | `/creep/method/zero_leaf/from`, `/index` | Segmented, Integer | |
| Betrag | `/creep/amount` | Segmented (aus Papierdicke, Tabelle) | `{"kind":"from_paper","factor":1.0,"model":"linear"}`; Tabelle: `panels-domain.md` 7 |
| Faktor, Modell (E) | `/creep/amount/factor`, `/model` | Number, Segmented `linear`, `half_pi` | |
| **Marken** | | | |
| Markensätze | `job /mark_sets` | Liste von Assets, umordbar | gilt für alle Layouts; „+“ = `marks.apply_set` |
| Marken des Layouts | `/marks` | Liste (Name, Art, an/aus) | `panels-domain.md` 2 |
| **Überschreibungen** | `/overrides` | Liste: Seite, Nutzen, Versatz, Drehung, ausgeblendet | `✎` je Eintrag; „Alle zurücksetzen“ = `sheet.reset_overrides` |
| **Hilfslinien** (E) | `/guides` | Liste: Richtung, Lage, gesperrt | |
| **Variable Daten** (E) | `/variable_data` | Switch | nur mit Datenquelle |

#### 5.3.5 Bogen (`layout { id }`, Gruppe `/sheet`)
Die Bogeneinstellungen gelten für alle Bögen des Layouts; der Tab sagt es: „Gilt für alle 12 Bögen von <Layout>“.
| Feld | Pointer | Komponente | Hinweis |
|---|---|---|---|
| **Presse** (`PresetHeader`) | `/sheet/press` | Asset (Pressen), leer = `null` | Auswahl = Transaktion `history-apply-asset`: `press`, `gripper`, `plate` der Presse |
| Greiferrand | `/sheet/gripper` | Length | `⬡`/`✎` |
| Platte (E) | `/sheet/plate` (`/size`, `/sheet_offset`) | Switch + Size + Length | an: Werte der Presse, sonst Bogengröße und `0mm` |
| Druckbarer Bereich (E) | `/sheet/non_printable` | Insets, leer = von der Presse | `⬡`/`✎` |
| Duplex-Passerkorrektur (E) | `/sheet/back_registration/dx`, `/dy`, `/rotation`, `/scale_x`, `/scale_y`, `/shear` | Length, Length, Number … | leer = von der Presse; erste Eingabe setzt `DuplexOffset::default()` mit diesem Wert; Assistent `sheet.duplex_registration` |
| **Papier** (`PresetHeader`) | `/sheet/paper` | Asset (Papiere) | Auswahl übernimmt `grain` |
| Laufrichtung | `/sheet/grain` | Segmented `long`, `short` | `⬡`/`✎` |
| **Bogen** (`PresetHeader`) | `/sheet/sheet_size` | Segmented (fest, aus dem Layout) + Asset (Bogenformate) + Size | fest `{"kind":"fixed","size":…}`; `{"kind":"from_layout","margins":…}` |
| Ränder um den Block | `/sheet/sheet_size/margins` | Insets | aus dem Layout |
| Ausrichtung | `/sheet/orientation` | Segmented `portrait`, `landscape` | |
| Druckart | `/sheet/work_style` | Segmented mit Pictogrammen, Animation im Tooltip | |
| Anlage | `/sheet/side_lay` | Segmented `left`, `right` | |
| **Dieser Bogen** (`ƒ`) | – | Text | Bogen, Teil, Index im Teil, `copies`, `run_length`, `yield_per_sheet`, `paper_rect`, eigene Rückseite, variabel |

#### 5.3.6 Nutzen (`Slot { layout, sheet, slot }`)
Daten: `sheet { layout, index: sheet }` → `Placement` mit diesem `slot`.
| Feld | Ziel und Pointer | Komponente | Hinweis |
|---|---|---|---|
| **Inhalt** (`ƒ`) | – | Text | Seite im Auftrag, Folio, Datei und Seite; Klick → Tab Seite |
| **Lage** (`ƒ`) | – | Text in Lineal-Koordinaten (`settings.ruler_origin`) | `trim_rect`, Drehung aus `ctm`, `head`, `spine`, `creep_shift`, `generated_bleed` |
| **Freie Montage** (`manual`) | `layout /generator/slots/<i>` | | `<i>` = Index in `slots`; jede Änderung schreibt den ganzen Slot (wie `../canvas.md` 8) |
| Position, Größe | `…/trim_rect` (`x0`, `y0`, `x1`, `y1`) | vier Length, angezeigt als x, y, Breite, Höhe | Breite, Höhe ≥ 1 pt |
| Drehung | `…/rotation` | Number (Grad, frei) | |
| Anschnitt | `…/bleed` | wie Zelle | |
| Inhalt | `…/content` | Segmented + PageRef/Integer | `{"kind":"empty"}`, `{"kind":"page","page":…}`, `{"kind":"assigned","index":0}` |
| Schnittmarken-Ecken | `…/crop_marks` (`top_left`, `top_right`, `bottom_left`, `bottom_right`) | vier Switch | |
| Beschriftung (E) | `…/label` | Text, leer = `null` | |
| **Überschreibung** (andere Generatoren) | `set_slot_override { layout, value: { slot, offset, rotation, hidden } }` | Point; Segmented 0/90/180/270 oder frei, leer = vom Layout; Switch | `✎`; Hinweis „Gilt für Nutzen <k> auf allen Bögen von <Layout>“ (der Schlüssel hat keinen Bogen) |
| **Seite im Nutzen** | `page { id } /adjust/anchor`, `/adjust/scale` | Anchor9, wie 5.3.7 | Hinweis „Gilt für Seite <p> überall“ |

#### 5.3.7 Seite (`page { id }`)
| Feld | Pointer | Komponente | Hinweis |
|---|---|---|---|
| **Quelle** | | | |
| Inhalt | `/kind` | Segmented (Quellseite, Vakat, Platzhalter) + PageRef bzw. Size | `{"kind":"content","source":…,"page_index":0}`, `{"kind":"blank"}`, `{"kind":"placeholder","size":<Endformat>}` |
| Beschriftung (E) | `/label` | Text, leer = `null` | |
| **Boxen** | | | |
| Endformat aus | `/adjust/trim_source` | Select TrimBox, CropBox, MediaBox, ArtBox, eigene | `{"kind":"trim"}` …; eigene `{"kind":"custom","rect":<TrimBox aus L8>}` |
| Eigenes Endformat | `/adjust/trim_source/rect` | vier Length | Originalwert aus L8 grau darunter |
| **Lage** | | | |
| Drehung | `/adjust/rotate` | Segmented 0/90/180/270 | |
| Skalierung | `/adjust/scale` | Select (Originalgröße, Einpassen, Füllen, Strecken, Prozent) + zwei Number mit Kette | `none`, `fit`, `fill`, `stretch`, `{"kind":"percent","x":100.0,"y":100.0}` |
| Versatz | `/adjust/offset` | Point | |
| Ausrichtung im Nutzen | `/adjust/anchor` | Anchor9 | |
| **Anschnitt** | `/adjust/bleed_source` | Segmented (aus BleedBox, erzeugen, keiner) + Segmented `mirror`/`stretch`/`scale` + Length | `{"kind":"from_bleed_box"}`; `{"kind":"generate","mode":"mirror","width":"3mm"}`; `{"kind":"none"}` |
| **Ausgabe** | | | |
| Nicht ausgeben | `/adjust/skip_output` | Switch | |
| Kopien, Spiegeln (E) | `/adjust/copies`, `/adjust/mirror` | Integer (leer = `null`), Switch | |
| Doppelseitenhälfte (E) | `/adjust/spread_half` | Text (`ƒ`) | gesetzt von `pages.split_spreads` |

### 5.4 Sektion Layouts im Tab Auftrag
- **Liste** in Auftragsreihenfolge: Pictogramm des Generators, Name, Teile, Bögen (aus `imposed`), Seiten (PC5). Ziehen → `move_layout { id, to }`; Klick → `update_view show { layout, sheet: 0, side: front }`.
- **Seitenzuordnung** je Layout (aufklappbar; `layout { id } /assignment/rules`, jede Änderung schreibt die ganze Liste). Die Engine verteilt so (`spork_engine::resolve`):
  1. Kandidaten: Seiten der Teile des Layouts in Teilreihenfolge (keine Teile: alle), ohne Seiten, die frühere Layouts genommen haben.
  2. Die erste Regel `page_range` legt die Folge fest (darf umordnen und wiederholen); weitere `page_range` filtern nur. Positionen zählen in der Kandidatenliste ab 1.
  3. `page_size { size, tolerance }` behält Seiten mit diesem Endformat (je Kante ± Toleranz).
  4. `sheet_count { first_n_sheets }` begrenzt auf die ersten n Bögen, der Rest geht an das nächste Layout; bei mehreren gilt die kleinste Zahl.
- **Regelzeile:** Select (Seitenbereich, Endformat, Bogenzahl) mit `{"kind":"page_range","range":"1-16"}` (Range mit Trefferzahl), `{"kind":"page_size","size":…,"tolerance":"1mm"}` (Size + Length; „von ausgewählter Seite“ füllt das Endformat aus L8), `{"kind":"sheet_count","first_n_sheets":1}`; „+ Regel“, Entfernen.
- Bei `I_MIXED_PAGE_SIZES` des Layouts: Aktion „Je Format ein Layout“ (PC1).
- `job.distribute_pages` öffnet diese Sektion mit allen Layouts aufgeklappt.

### 5.5 Vorgaben für neue Layouts und Teile (L6)
Reine Funktionen in `spork_session::defaults`, ohne Zufall und Systemzeit:
`layout(&LayoutDefaults { kind, id, part: Option<PartId>, job: &Job, press: Option<&Press>, paper: Option<&Paper>, trim: Option<Size<Length>>, base_name: &str }) -> Layout`, `part(kind, id, name) -> ProductPart` und `product(part_kind, id, job) -> Product`. Die App holt Presse und Papier aus `settings.default_press`/`default_paper` mit `get_asset`, `trim` ist das Endformat der ersten Seite des Teils (L8), IDs erzeugt sie nach README 3.3. Die Funktionen kennen keine Sprache: die App übersetzt `LayoutKind::name_key()` bzw. `part_name_key(kind)` und reicht den Text als `base_name` und `name` herein (ein Verlaufseintrag trägt ebenso nur den Schlüssel). `LayoutKind` ist `signature`, `step_repeat`, `cut_stack`, `n_up_sequential`, `gang`, `tiling`, `manual`; die Fluent-Schlüssel schreiben die Arten mit Bindestrich (`ui-layout-name-step-repeat`).

#### 5.5.1 Alle Layouts
| Feld | Vorgabe |
|---|---|
| `name` | `ui-layout-name-<kind>` + „ <k>“, k = Zahl der Layouts dieser Art + 1 |
| `parts` | `[part]`, sonst `[]` |
| `sheet.press`, `sheet.paper` | IDs der Assets, sonst `null` |
| `sheet.sheet_size` | mit Presse `fixed { press.max_sheet }`; ohne Presse `manual`: `fixed { 320mm × 450mm }`, sonst `from_layout { margins: 0 }` |
| `sheet.orientation`, `side_lay` | `portrait`, `left` |
| `sheet.work_style` | `signature`, `step_repeat`: `work_and_back` (mit `press.perfector`: `perfecting`); sonst `simplex` |
| `sheet.plate`, `gripper` | aus der Presse, sonst `null`, `0mm` |
| `sheet.grain` | aus dem Papier, sonst `long` |
| `sheet.non_printable`, `back_registration` | `null` |
| `assignment.rules`, `marks`, `overrides`, `guides` | leer |
| `gutters` | `0mm`, `0mm` |
| `creep` | `off`, Betrag `from_paper { factor: 1.0, model: linear }` |
| `alignment`, `variable_data` | `center`, `false` |
**Nutzengröße:** Endformat des Produkts (wenn `fixed`), sonst `trim`, sonst 85 × 55 mm. **Feste Rasterzahl:** mit fester Bogengröße je Achse `max(1, floor((Bogen − 10mm) / (Nutzen + 6mm)))`, sonst 2 × 2.

#### 5.5.2 Je Generator
| Art | `generator` |
|---|---|
| `signature` | `scheme`: Seiten des Teils ≥ 16 → `fold.cross-16`, ≥ 8 → `fold.cross-8`, sonst `fold.single-4`; `n_up` 1 × 1; `block_content` `successive`; `collect` `inserting` bei `saddle_stitch`, sonst `gathering`; `sheets_per_section` `auto`; `signature_plan` `auto`; `blanks` `end`; `cell`: Längen `0mm`, `lip_side` `front`, `bleed` fest 3 mm, `orientation_policy` `auto` |
| `step_repeat` | `rows`, `cols` `auto`; `slot_size` Nutzengröße; `rotation` `auto_best`; `spacing` Stege 6 mm; `front` `same_page`; `back` `duplex_pairs`; `fill_last_sheet` `blank` |
| `cut_stack` | Rasterzahl; Nutzengröße; `row_major`; `max_stack` `null`; `at_end`; `duplex` `false`; `copies` 1; `items_per_slot` 1; `sequential_lanes` 0; `lane_axis` `rows` |
| `n_up_sequential` (Befehl `job.new_layout.nup`) | Rasterzahl; Nutzengröße; `z_row`; `copies_per_page` 1; `fill_last_sheet` `blank`; `duplex_mode` `off` |
| `gang` | `items` leer (Posten im Sammelform-Editor); `min_sheets`; `guillotine_only` `true`; `blocks` `true`; `spacing` `0mm`; `max_forms` `null`; `form_cost` 0 |
| `tiling` | `overlap` 10 mm; `glue_edge` `null`; `tile_order` `rows`; `tile_size` `equal`; `labels`, `align_marks` `true` |
| `manual` | `slots` leer |

#### 5.5.3 Teile und Produkt
| `kind` | Name (Fluent `ui-part-name-<kind>`) | `cover` |
|---|---|---|
| `cover` | Umschlag | `{ source: single_pages }` |
| `body` | Inhalt | – |
| `insert` | Beilage | – |
| `jacket` | Schutzumschlag | `{ source: single_pages, flaps: { front: 80mm, back: 80mm } }` |
| `flat` | Planobogen | – |
| `custom` | Teil | – |
`pages` leer (`pages.assign_part.new`: die Auswahl), `paper`, `colors` `null`. Ohne Produkt (`job.add_part.*`): neues Produkt mit dem Auftragsnamen, Art `flat` für `flat`, sonst `bound` mit `saddle_stitch { lip: 0mm }`.

## 6. Struktur
### 6.1 Zweck
Baum des Auftrags; barrierefreie Alternative zum Canvas, Auswahl synchron mit Canvas und Inspector.

### 6.2 Daten
`products`, `layouts` (die Layouts des Auftrags, auch die ohne Bogen), `layout { id }` je Layout, `imposed`, `sheet { layout, index }` nur für aufgeklappte Bogenseiten; Auswahl und aktiver Bogen; Sichtbarkeit und Sperre aus dem App-Zustand (6.4).

### 6.3 Aufbau
```
Auftrag <Name>
├─ Produkt <Name>                  (nur ab zwei Produkten)
│  └─ Teil <Name> · <n> Seiten
│     └─ Layout <Name>             (Layouts, deren parts genau diesen Teil nennen)
│        ├─ Bogen <n> · <Druckart>
│        │  ├─ Vorderseite
│        │  │  └─ Nutzen <k> · Seite <p>
│        │  └─ Rückseite           (nur mit eigener Rückseite)
│        └─ Marken
│           └─ <Name> · <Art>
└─ Layouts für mehrere Teile        (leere oder mehrere parts)
```
Bögen und Nutzen laden beim Aufklappen. Rechts je Knoten: Auge, Schloss, Meldungssymbol mit Zahl.

### 6.4 Sichtbarkeit und Sperre
- **App-lokal** je Dokument in `workspace-state/<job-id>.json`, nicht im Auftrag, ohne Verlauf: Mengen `hidden`, `locked` von Layout, Bogenseite, Nutzen, Marke.
- **Ausgeblendet:** Nutzen und Marken zeichnet der Canvas zu 15 % Deckkraft, Bogenseiten nicht; Engine und Ausgabe unberührt.
- **Gesperrt:** im Canvas nicht treffbar und nicht ziehbar (PC4); Auswahl über Struktur und Tastatur bleibt.
- „Marke ausgeben“ ist `mark /enabled` im Auftrag und gehört in die Marken-Liste (`panels-domain.md` 2), nicht hierher.

### 6.5 Aktionen
| Aktion | Ausführung |
|---|---|
| Knoten wählen | Produkt, Teil, Layout, Nutzen, Marke: `update_view select`; Bogen, Bogenseite: `update_view show` |
| Auswahl im Canvas ändert sich | Baum klappt bis zum Knoten auf und scrollt (ohne Fokuswechsel) |
| Auge, Schloss | app-lokal (6.4) |
| Umbenennen (`F2`) | Produkt, Teil, Layout: `set_property /name`; Marke: `panels-domain.md` 2.5 |
| Kontextmenü | verfügbare Befehle aus `commands.md` |

### 6.6 Zustände, Tastatur, Barrierefreiheit
Leer: „Noch keine Teile und Layouts.“ Tastatur: Baum-Navigation, Buchstabe springt, `Enter` wählt, `Leertaste` schaltet um, `Strg+H` Auge, `Strg+L` Schloss, `F2`. Rolle Baum; Name „Nutzen 5, Seite 17, Vorderseite von Bogen 3, gesperrt, eine Warnung“.

### 6.7 Abnahmetests
1. `book-perfect-cover`: Teile Umschlag und Inhalt je mit Layout, ohne Produktebene.
2. `gang-mixed`: Produktebene sichtbar; das Sammelform-Layout steht unter „Layouts für mehrere Teile“.
3. Knoten Nutzen sendet `update_view select { items: [slot], mode: replace }`; `view_changed` aus dem Canvas klappt bis zum Nutzen auf.
4. `spork-canvas`: ein gesperrter Nutzen liefert beim Treffertest den darunterliegenden Treffer.
5. Bedienung vollständig ohne Maus.

## 7. Bibliothek
### 7.1 Zweck
Alle Assets an einer Stelle: suchen, ansehen, anwenden, duplizieren, bearbeiten, löschen, importieren, exportieren.

### 7.2 Daten
`list_assets { kind, query, layer }` je Tab, `list_templates`, `get_asset` für Vorschau und Editor; neu nach `library_changed`. Favoriten PC2; Schlagwörter PC7.

### 7.3 Aufbau
- **Tabs:** Vorlagen · Pressen · Papiere · Bogenformate · Falzschemata · Marken · Markensätze · Ausgabeprofile.
- **Kopfzeile:** Suche (ID und Name), Ebene (alle, eingebaut, Team, Benutzer), Favoriten, Raster/Liste, „Importieren…“.
- **Eintrag:** Vorschau, Name, Ebene als Badge, „verdeckt“, wenn eine höhere Ebene dieselbe ID hat (`hidden`), Stern. Sortierung: Favoriten, dann Reihenfolge von `list_assets`.
- **Vorschau** zeichnet die App aus den Daten: Presse – Rechteck `max_sheet` mit Greiferrand und Art; Papier – Gewicht, Laufrichtungspfeil, gestrichen/ungestrichen; Bogenformat – maßstäbliches Rechteck; Falzschema – Planobogen mit Falzlinien und Seitenfolge; Marke – Pictogramm der Art; Markensatz – Pictogramme; Ausgabeprofil – Norm und Aufteilung; Vorlage – `preview_png`, sonst Pictogramm.
- **Detailbereich** rechts (unter 400 px Dockbreite darunter): Werte lesbar, Schaltflächen nach 7.4–7.6.

### 7.4 Anwenden und Vorlagen-Galerie
**Anwenden** (Schaltfläche, Doppelklick, Ziehen auf Canvas oder Feld) ist eine Transaktion `history-apply-asset { name }`:
| Art | Wirkung (aktives Layout bzw. ausgewähltes Objekt) |
|---|---|
| Presse | `/sheet/press`, `/sheet/gripper`, `/sheet/plate` |
| Papier | `/sheet/paper`, `/sheet/grain`; ausgewählter Teil: `part /paper` |
| Bogenformat | `/sheet/sheet_size` = `fixed { size }` |
| Falzschema | `signature`: `/generator/scheme`; gefalztes Produkt gewählt: `product /kind/fold` |
| Marke | `marks.add.<art>` mit dieser Definition |
| Markensatz | `marks.apply_set` |
| Ausgabeprofil | `panels-domain.md` 11 |
Ein unpassendes Ziel zeigt „Hier nicht anwendbar“ und sendet nichts.

**Vorlagen-Galerie** (Tab Vorlagen; auch Start, `file.new_from_template`, `job.apply_template`):
- Karten aus `list_templates`: Vorschau, Name, Ebene, Zahl der Parameter, Badge „plant automatisch“ bei `auto_layout`.
- **Parameterformular** der gewählten Karte: je `TemplateParameter` ein Feld nach `kind` (`length` → Length, `number` → Number, `integer` → Integer, `text` → Text, `bool` → Switch, `choice` → Select aus `choices`, `asset` → Asset), Beschriftung `label`, vorbelegt mit `default`, begrenzt durch `min`/`max`.
- **Modus „Neu“:** Dateiliste (Ablegen oder Dialog); „Auftrag anlegen“ → `start_task new_from_template { template, params, files }` (`params`: Name → Wert). Mit `document_opened` öffnet die App das Dokument im Arbeitsbereich `impose`. `template-failed` steht am Formular. Eine PDF auf eine Karte ziehen startet „Neu“ mit dieser Datei.
- **Modus „Anwenden“:** ohne Dateien; „Auf diesen Auftrag anwenden“ → `instantiate_template` (L2) → `begin_tx { label: history-apply-template }`, `replace_job`, `commit_tx`.

### 7.5 Vorlage speichern und Vorlagenparameter
- **Freigeben** (Kontextmenü eines Inspector-Feldes): legt im App-Zustand des Dokuments (`workspace-state`) einen Parameter an: `name` = letztes Glied des Pointers (bei Gleichheit mit Zahl), `label` = Beschriftung, `kind` aus der Komponente (Length → `length`, Number → `number`, Integer → `integer`, Text → `text`, Switch → `bool`, Segmented/Select → `choice` mit den Varianten, Asset → `asset`), `default` = aktueller Wert, `bindings` = `[Eigenschaftspfad]`. Gibt es Parameter derselben Art, bietet das Menü „Zu Parameter <name> hinzufügen“. Freigegebene Felder tragen ein Parameter-Badge.
- **Vorlage speichern** (`file.save_as_template`, rechtes Dock): ID (`^[a-z0-9][a-z0-9._-]{0,127}$`, vorbelegt `template.<Auftragsname als Slug>`), Name, Ebene, Parametertabelle (Name, Beschriftung, Art, Vorgabe, Min, Max, Auswahl, Bindungen; bearbeitbar). „Speichern“ → `save_template { doc, id, name, parameters, layer }`; `name-taken`, `read-only` am Formular; Erfolg: Toast mit Pfad.

### 7.6 Duplizieren, Bearbeiten, Löschen, Import/Export
| Aktion | Wann | Ausführung |
|---|---|---|
| Duplizieren zum Bearbeiten (`panel.library.duplicate`) | immer; für eingebaute Assets der einzige Weg | Kopie mit ID `<id>-kopie` (dann `-kopie-2` …, frei laut `list_assets`), Name „<Name> (Kopie)“ → `save_asset { layer: user }`; danach Editor |
| Bearbeiten (`panel.library.edit`) | beschreibbare Ebene | Editor im rechten Dock mit den Feldern des Typs; „Speichern“ → `save_asset`; Konflikte nach `files.md` 12 |
| Löschen (`panel.library.delete`) | beschreibbare Ebene | **modale** Bestätigung (nicht rückgängig zu machen; der einzige modale Fall der Bibliothek) → `delete_asset { reference, layer }`; Toast nennt das nun wirksame Asset tieferer Ebene |
| Favorit | immer | Stern (PC2) |
| Exportieren …, Importieren … (`panel.library.export`, `.import`) | immer | Systemdialog → `export_asset` bzw. `import_asset { layer: user }` (L7, `files.md` A5) |

### 7.7 Zustände, Tastatur, Barrierefreiheit
Suche ohne Treffer: „Keine Einträge für ‚<Suche>‘.“ Tastatur: `Strg+F`, Pfeile, `Enter` Anwenden, `F2` Bearbeiten, `Strg+D` Duplizieren, `Entf` Löschen. Rollen Registerkarten und Liste; Name „<Name>, <Art>, <Ebene>, Favorit, verdeckt“.

### 7.8 Abnahmetests (Aufnahme `library`)
1. Einträge je Tab in der Reihenfolge von `list_assets`; „verdeckt“ an einem eingebauten Asset mit Benutzerkopie.
2. Duplizieren eines eingebauten Papiers sendet `save_asset` mit ID `<id>-kopie`, Ebene `user`.
3. Löschen zeigt genau einen modalen Dialog; erst die Bestätigung sendet `delete_asset`.
4. Anwenden einer Presse sendet eine Transaktion mit `/sheet/press`, `/sheet/gripper`, `/sheet/plate`.
5. Galerie „Neu“: Formular aus `list_templates`; „Auftrag anlegen“ sendet `start_task new_from_template` mit den Formularwerten.
6. Freigeben am Feld Bundsteg und Speichern sendet `save_template` mit Parameter `spine`, Art `length`, Bindung `layout { id } /generator/cell/spine`.

## 8. Prüfungen
### 8.1 Zweck
Alle Prüfmeldungen mit Ort, Sprung zur Stelle und Korrektur im Dock (U6).

### 8.2 Daten
`issues` (neu nach `imposed_changed`; die Session sortiert und wendet `severity_overrides` an); Namen aus `products`, `layout`, `imposed`, `sources`, `pages`; Einstellungen `severity_overrides`, `check_before_export`.

### 8.3 Aufbau
- **Kopfzeile:** „3 Fehler · 2 Warnungen · 1 Hinweis“; Filter Schwere; Suche (Text, Code); Gruppierung (keine, Schwere, Code, Ort); „Nur aktueller Bogen“; Schalter „Vor dem Export prüfen“ (`set_settings check_before_export`); „Prüfen“ (`job.check`).
- **Eintrag:** Symbol und Schwere, Text `issue-<code>` mit `args`, Code klein, Objektpfad (8.4), „Zur Stelle“ und – wenn vorhanden – „Beheben“. Virtualisiert.

### 8.4 Objektpfad und „Zur Stelle“
Vor dem Sprung wird das Ziel gegen den aktuellen Auftrag aufgelöst; fehlt es, zeigt der Eintrag „Stelle gibt es nicht mehr“ und das Panel holt `issues` neu. Reihenfolge: Arbeitsbereich (nur wenn das Ziel-Panel fehlt: `impose`, für Quellen und Seiten `pages`) → Dock → Scrollposition → Fokus.
| Ort | Objektpfad | Sprung |
|---|---|---|
| `job` | „Auftrag“ | Inspector Auftrag |
| `source { id }` | „Quelle <Datei>“ | Quellen, Zeile gewählt |
| `page { id }` | „Seite <p> (<Datei> S. <q>)“ | L10: steht die Seite auf einem Bogen, wie `slot` beim ersten Treffer, zusätzlich Inspector Seite; sonst Seiten-Panel mit gewählter Kachel |
| `product`, `part` | „<Produkt>“, „<Produkt> › <Teil>“ | Inspector Produkt bzw. Teil |
| `layout { id }` | „<Layout>“ | `show { layout, sheet: 0, side: front }`, Inspector Layout |
| `sheet { layout, index }` | „<Layout> › Bogen <n>“ | `show { layout, sheet: index, side: front }`, Bogenleiste scrollt |
| `slot { layout, sheet, slot }` | „<Layout> › Bogen <n> › <Seite> › Nutzen <k>“ | `show { layout, sheet, side: slot.side }`, `select { [slot], replace }`; Canvas zoomt, wenn der Nutzen nicht ganz sichtbar ist; Inspector Nutzen |
| `mark { layout, id }` | „<Layout> › Marke <Name>“ | `show` Bogen 0, `select [mark]`, Inspector Marke |
| `field { path }` | Pfad des Objekts › Feldbeschriftung | Inspector-Tab des Objekts, Sektion auf, Feld fokussiert (wie Feldtreffer der Befehlspalette, `shell.md` 7) |

### 8.5 Beheben
Öffnet die Korrektur im Dock, nie modal. Eine Korrektur ist ein Verlaufsschritt und löst eine neue Rechnung aus.
| Code | Beheben |
|---|---|
| `E_SOURCE_MISSING` | Neu verknüpfen (`files.md` 6.2) |
| `E_SOURCE_ENCRYPTED` | Quellen, Passwort-Feld der Zeile (PC3) |
| `E_PAGE_INDEX_OUT_OF_RANGE` | Seiten, Seite gewählt, `pages.replace` |
| `E_SHEET_TOO_SMALL`, `E_SLOT_OUTSIDE_SHEET` | Inspector Bogen, Feld Bogenformat fokussiert; daneben `job.suggest` |
| `W_SLOT_OUTSIDE_PRINTABLE` | Inspector Layout, Blockausrichtung |
| `E_SLOT_OVERLAP` | `manual`: Inspector Nutzen, Lage; sonst Layout, Raster |
| `W_BLEED_MISSING` | Inspector Seite, Anschnitt, Schaltfläche „Anschnitt erzeugen (spiegeln)“ = `pages.bleed.mirror` |
| `W_BLEED_CLIPPED_BY_NEIGHBOR` | Inspector Layout, Stege bzw. Raster (Steg fokussiert) |
| `W_PAGE_SIZE_MISMATCH`, `W_SCALED` | Inspector Seite, Skalierung |
| `W_GRAIN_DIRECTION` | Inspector Bogen, Laufrichtung; daneben `sheet.orientation` |
| `W_MARK_OVERLAPS_CONTENT`, `W_MARK_CLIPPED` | Inspector Marke, Lage |
| `W_NOT_GUILLOTINE_CUTTABLE` | Schnittplan (`panels-domain.md` 10) |
| `W_SPINE_WIDTH_CHANGED`, `W_SPINE_WIDTH_MISMATCH` | Inspector Produkt, Rückenbreite |
| `W_GANG_ITEM_LEFT_OUT` | Sammelform-Editor mit dem Posten |
| `W_EXPORT_INCOMPLETE`, `W_PDFX_NOT_LABELED`, `W_MIXED_OUTPUT_INTENTS`, `W_TRANSPARENCY_FOR_PDFX1A` | Ausgabe, PDF-Optionen |
| `W_PRESET_NOT_EMBEDDED` | `file.save` (bettet die Presets ein) |
| `E_PRESET_MISSING` | Bibliothek, Tab der Art, Suche = ID |
| `W_PAGE_IN_SEVERAL_PARTS` | Inspector Teil, Seiten |
| `I_PAGE_UNUSED` | Seiten, Filter „ungenutzt“, Kontextmenü „Teil zuweisen“ |
| `I_SPREADS_DETECTED` | Seiten mit den Doppelseiten gewählt, `pages.split_spreads` |
| `I_MIXED_PAGE_SIZES` | Tab Auftrag › Layouts, „Je Format ein Layout“ (PC1) |
| `E_INVALID_VALUE`, `E_INVALID_EXPRESSION` | wie „Zur Stelle“ |
Ohne „Beheben“: Inhalte der Quelle (`W_LOW_RES_IMAGE`, `W_RGB_CONTENT`, `W_FONT_NOT_EMBEDDED`, `W_FONT_SUBSTITUTED`, `W_GLYPH_MISSING`, `W_SPOT_NAME_CONFLICT` – Quellen werden nie verändert; der Eintrag bietet `pages.open_source`), übrige `I_…`, `E_SCHEMA_VERSION`, `E_DUPLICATE_ID`, `E_UNKNOWN_REFERENCE`.

### 8.6 Schweregrad je Code
Kontextmenü: „Schweregrad von <Code>“ ▸ Fehler · Warnung · Hinweis · Aus · Standard → `set_settings` mit geänderten `severity_overrides` (Standard entfernt den Eintrag), danach `issues` neu. „Aus“ blendet aus; die Zusammenfassung nennt „<k> ausgeblendet“ mit Link zur Einstellungsseite.

### 8.7 Zustände, Tastatur, Barrierefreiheit
Leer: `✓` „Keine Prüfmeldungen.“ Veraltet: alte Liste bleibt. Tastatur: Pfeile, `Enter` Zur Stelle, `Strg+Enter` Beheben, `Strg+F`. Rolle Liste; Name „Warnung: Anschnitt fehlt, Bogen 3, Rückseite, Nutzen 2“. Nach `job.check` und jeder Rechnung sagt eine Live-Region einmal die Zusammenfassung an.

### 8.8 Abnahmetests
1. `issues`: „Zur Stelle“ bei `E_SOURCE_MISSING` wählt die Quelle; bei `W_BLEED_MISSING` (Ort `page`) sendet das Panel `locate_pages` und zeigt die Seite.
2. U6 mit `issues` (ergänzt, 13.2): Warnung auf der Rückseite von Bogen 3 → `show { sheet: 2, side: back }`, `select [slot]`, Inspector Nutzen, Fokus auf dem Nutzen.
3. „Beheben“ bei `W_BLEED_MISSING` öffnet Seite › Anschnitt; die Schaltfläche sendet `set_property /adjust/bleed_source` = `generate`; Rückgängig sendet `undo`.
4. Objektpfade für jede Art von `IssueLoc` nach 8.4.
5. „Aus“ für `I_BLANKS_ADDED` sendet `set_settings` mit `severity_overrides: { "I_BLANKS_ADDED": "off" }`.
6. Ein Ziel, das es nicht mehr gibt, zeigt „Stelle gibt es nicht mehr“ und sendet kein `show`.
7. Genau eine Ansage der Live-Region je `imposed_changed`.

## 9. Verlauf
### 9.1 Zweck
Undo-Historie mit Klartext und Sprung; Werte des letzten Schritts ändern.

### 9.2 Daten
`history` (`items` älteste zuerst, `cursor`, `dropped`), neu nach jedem `job_changed`; app-lokal der zuletzt ausgeführte Registry-Befehl mit Parametern und der Revision danach.

### 9.3 Aufbau
Erster Eintrag „Geöffnet“ (Position 0), dann je Schritt Text (`Label` über Fluent) und Symbol der Befehlsart; Eintrag an `cursor` hervorgehoben, spätere blass. `dropped` > 0: „<n> ältere Schritte verworfen“ mit Link zur Einstellung. Unter dem jüngsten Eintrag, wenn er angewandt ist: „Werte des letzten Schritts“ (9.4).

### 9.4 Werte des letzten Schritts
1. **Registry-Befehl mit Parametern:** Passt der gemerkte Befehl zum jüngsten Schritt (gleiche Revision, gleicher Text), zeigt der Bereich seine Parameter (`commands.md` 1) als Felder; eine Änderung berechnet die Befehle neu und sendet `replace_last { commands, if_revision }`.
2. **Sonst je Befehl des Schritts:**
| Befehl | Feld |
|---|---|
| `set_property` mit Pointer aus 5.3 | dasselbe Feld wie im Inspector |
| `set_property` ohne Feld (z. B. `/generator/slots`, `/guides`) | nur Anzeige |
| `move_pages` | Zielposition `to` |
| `set_slot_override` | Versatz, Drehung, ausgeblendet |
| übrige | nur Anzeige |
Die Änderung sendet `replace_last` mit allen Befehlen des Schritts, nur dieser Wert geändert. Gesten erscheinen als ihre `set_property` und haben damit Felder.
3. `stale`, `no-last-step`: Bereich lädt neu, Hinweis `ui-stale-input`. Während einer Transaktion gesperrt.

### 9.5 Aktionen, Zustände, Tastatur, Barrierefreiheit
Klick auf Eintrag i → `goto_history { position: i }` („Geöffnet“: 0); während einer Transaktion gesperrt. `edit.last_step_values` fokussiert das erste Feld aus 9.4. Leer: nur „Geöffnet“. Pfeile, `Enter` springt. Rolle Liste; Name „Schritt 5 von 9: Steg geändert, aktuell“.

### 9.6 Abnahmetests
1. `booklet-saddle-16`: Texte aus `session.ftl`; Klick auf Eintrag 2 sendet `goto_history { position: 2 }`.
2. Letzter Schritt „Steg geändert“ (`/generator/cell/spine`): Feld Bundsteg im Bereich; eine Eingabe sendet `replace_last` mit genau diesem Wert.
3. Nach `pages.scale.percent` mit 80: Parameterfeld Prozent; 90 sendet `replace_last` mit `percent { x: 90, y: 90 }` für dieselben Seiten.
4. `step-overrides`: Schritt `set_slot_override` zeigt Versatz und Drehung.

## 10. Layout-Vorschläge
### 10.1 Zweck
Auto-Planung als Entscheidungshilfe: bis zu drei gültige Varianten mit Kennzahlen und Grund (U7).

### 10.2 Daten
`start_task suggest { doc, request }` → `task_finished` mit `Suggestions` (`status`, `list`, `basis`, `candidates`, `valid`); `list_assets` für Pressen, Papiere, Bogenformate, Falzschemata; `products`.

### 10.3 Aufbau
- **Eingaben** (Kopf, ausklappbar; `SuggestRequest`):
| Feld | Feld im Request | Vorgabe |
|---|---|---|
| Teil | `part` | Teil der Auswahl, sonst erster |
| Pressen | `presses` | `default_press`, sonst leer (alle) |
| Papier | `paper` | Papier des Teils, sonst `default_paper` |
| Bogenformate, Druckarten | `sheets`, `work_styles` | leer (alle) |
| Falzschemata (E) | `folds` | leer |
| Gegen die Laufrichtung (E) | `against_grain` | aus |
| Falzmaschine (E) | `folder { max_sheet, max_folds }` | `null` |
| Gewichte (E) | `costs.weights.paper`, `plates`, `forms`, `impressions`, `folds`, `cuts` | je 1 (0–5, Schritt 0,5) |
| Preise (E) | `costs.paper_per_m2`, `per_folded_sheet`, `per_cut`, `sheets_per_lift` | leer, leer, leer, 500 |
`top` = 3; `layout` = neue ID je Anfrage.
- **Status:** `suggest-status-<status>` mit `valid`, `candidates`; `suggest-basis-<basis>`.
- **Karten** (Auswahlgruppe, Reihenfolge von `list`): Mini-Bogen (PC8; bis dahin Rechteck in Bogenproportion mit Raster, wenn fest); Titel „<Seiten oder Nutzen je Bogen>, <Druckart>, <Bogenformat>“; Kennzahlen in fester Reihenfolge **Nutzung** (`figures.utilization`, %), **Formen** (`figures.forms`), **Kostenindex** (`index`; bei `basis = points` darunter „Kosten nicht berechenbar“); Grund `suggest-reason-<kind>` mit `value`, `other`; aufklappbar weitere Kennzahlen (Bögen, Fläche, Platten mit „geschätzt“, Drucke, Falzbogen, Schnitte, Vakatseiten) und Kosten bei `basis = money`.
- **Überholt:** Ändern sich Teil, Seiten, Produkt, Quellen (`job_changed`) oder Eingaben (500 ms Verzögerung), werden die Karten blass („Überholt – wird neu berechnet“); das Panel bricht eine laufende Aufgabe ab (`cancel_task`) und startet neu; eine gewählte Karte wird sichtbar ersetzt.

### 10.4 Aktionen
| Aktion | Ausführung |
|---|---|
| Berechnen | beim Öffnen über `job.suggest`, nach Änderungen, Schaltfläche „Neu berechnen“ |
| Karte wählen | größere Vorschau im Panel; keine Änderung |
| Layout übernehmen | `dispatch apply_suggestion { suggestion }` (`history-apply-suggestion`), dann `show { layout: suggestion.layout.id, sheet: 0, side: front }` |
| Abbrechen | `cancel_task` |

### 10.5 Zustände, Tastatur, Barrierefreiheit
Rechnet: Gerüst aus drei Karten, Fortschritt `task-step-suggest`, „Abbrechen“. `unsupported`, `none_valid`, `unknown_part`: Statustext statt Karten; bei `none_valid` Hinweis, welche Eingaben man lockern kann. Pfeile wechseln, `Enter` übernimmt. Rolle Radiogruppe; Name „Variante 1: 16 Seiten, Schön- und Widerdruck, 64 × 90; Nutzung 87 Prozent, 4 Formen, Kostenindex 100; Einzige gültige Variante“.

### 10.6 Abnahmetests (Aufnahme `suggestions`)
1. Drei Karten in der Reihenfolge der Aufnahme, Kennzahlen Nutzung, Formen, Kostenindex.
2. `basis = points`: „Kosten nicht berechenbar“.
3. „Layout übernehmen“ sendet `apply_suggestion` mit der gewählten Variante, dann `show`.
4. Ändern der Presse bricht die laufende Aufgabe ab, startet eine neue und markiert die alte Auswahl als überholt.
5. Mit nur zwei Varianten in `list` (eigener Testfall der MockSession-Antwort) zeigt das Panel zwei Karten.

## 11. Schnellstart
### 11.1 Zweck
Vom PDF zum Layout in drei Schritten, als Panel, nie modal (7.8); jeder bestätigte Schritt ist ein Verlaufsschritt.

### 11.2 Daten
Aufgaben `add_sources`, `suggest`; `sources`, `pages`, `products`; L8 der neuen Quellen; Pressen, Papiere, Vorlagen; `default_press`, `default_paper`.

### 11.3 Ablauf
Schrittleiste „1 Quelle · 2 Produkt · 3 Layout“; erreichte Schritte sind anklickbar. Zurück zeigt einen Schritt wieder; eine erneute Bestätigung ersetzt seine Wirkung mit `replace_last`, solange er der jüngste Verlaufsschritt ist, sonst ist sie ein neuer Schritt.
1. **Quelle:** Ablagefläche „PDF hier ablegen oder Datei wählen“; ohne Dokument zuerst `file.new`. Dateien → `start_task add_sources { files }` (`history-add-sources`). Danach je Datei: Seiten, Endformate, Anschnitt ja/nein, Farben (L8). „Weiter“.
2. **Produkt:** „Was möchtest du produzieren?“ – Karten (11.4), eine vorausgewählt nach 11.5 mit „aus Seitenzahl und Format vorgeschlagen“. Darunter Endformat (erste Seite), Seitenzahl, Bindung (aus der Karte), Presse und Papier (aus den Einstellungen). „Weiter“ = Transaktion `history-quickstart`: `add_product` (Name = Auftragsname, sonst erster Dateiname ohne Endung; Art und Bindung nach Karte; `finished_size` fest), `add_part` (Art nach Karte, alle Seiten der neuen Quellen in Poolreihenfolge), `set_property job /mark_sets`, bei Karten ohne Vorschläge `add_layout` mit `defaults::layout` (und `add_mark` nach 11.4).
3. **Layout:** Karten mit Vorschlägen betten das Panel Layout-Vorschläge ein (10, `part` = neuer Teil, Presse und Papier aus Schritt 2); „Übernehmen“ = `apply_suggestion` und Wechsel nach `impose`. Sonst steht das angelegte Layout als einzige Karte da; „Fertig“ wechselt nach `impose`.

### 11.4 Produktkarten
| Karte | Produkt | Teil | Schritt 3 |
|---|---|---|---|
| Broschüre (Rückstich) | `bound`, `saddle_stitch { lip: 0mm }` | `body` | Vorschläge |
| Buch/Katalog (Klebebindung) | `bound`, `perfect_bound { milling: 3mm }` | `body` | Vorschläge |
| Falzflyer | `folded`: 4 Seiten `fold.single-4`, 6 `fold.zigzag-6`, 8 `fold.gate-8`, sonst Auswahl | `flat` | Vorschläge |
| Visitenkarten/Nutzen | `flat` | `flat` | Vorschläge |
| Etiketten/Sticker | `flat` | `flat` | Vorschläge; Markensatz `markset.cutter.generic` |
| Tickets nummeriert | `flat` | `flat` | `cut_stack` und `marks.add.numbering` |
| Poster/Kacheln | `flat` | `flat` | `tiling` |
| Kalender | `bound`, `head_bind { back: rotated180, hole_margin: 10mm }` | `body` | `n_up_sequential` mit `duplex_mode: duplex_pairs` |
| Sammelform | `flat` | `flat` | `gang`; öffnet den Sammelform-Editor |
| Freie Montage | `flat` | `flat` | `manual` |
| Vorlage … | – | – | Vorlagen-Galerie, Modus „Anwenden“ (7.4) statt 2 und 3 |
**Markensatz** (außer Etiketten): Presse `offset` → `markset.offset`, `digital` → `markset.digital`, sonst `markset.standard`. Liefert die Auto-Planung `unsupported`, legt Schritt 3 das Vorgabe-Layout an (`signature` für gebundene, `step_repeat` für flache und gefalzte Produkte).

### 11.5 Vorgeschlagene Karte
n = Seitenzahl aller neuen Quellen, (b, h) = Endformat der ersten Seite (L8):
1. n ≤ 2 und max(b, h) ≤ 100 mm → Visitenkarten/Nutzen
2. n ≤ 2 und min(b, h) ≥ 420 mm → Poster/Kacheln
3. n ≤ 2 → Visitenkarten/Nutzen
4. n ≤ 64 und n durch 4 teilbar → Broschüre
5. n > 64 → Buch/Katalog
6. sonst → Broschüre mit Hinweis „Es werden Vakatseiten ergänzt.“

### 11.6 Zustände, Tastatur, Barrierefreiheit
Analyse läuft: Fortschritt je Datei, „Abbrechen“. Schreibgeschützt: „Schnellstart braucht einen bearbeitbaren Auftrag.“ `Strg+Enter` Weiter/Übernehmen, `Alt+←` Zurück, Pfeile in den Karten. Schrittleiste als Liste („Schritt 2 von 3, aktuell“), Karten als Radiogruppe.

### 11.7 Abnahmetests
1. `empty`: Ablegen einer Datei sendet `start_task add_sources`; mit einer 16-seitigen A5-Analyse (MockSession-Antwort) ist „Broschüre“ vorausgewählt; „Weiter“ sendet genau eine Transaktion `history-quickstart` mit `add_product`, `add_part` (16 Seiten), `set_property /mark_sets`.
2. `suggestions`: Schritt 3 zeigt die Karten; „Übernehmen“ sendet `apply_suggestion`.
3. Karte „Freie Montage“: die Transaktion enthält `add_layout` mit `generator.kind = manual`.
4. Je Regel aus 11.5 ein Test.
5. Kein modaler Dialog im Ablauf (keine Rolle Dialog im Bedienhilfen-Baum).

## 12. Arbeitsbereiche
Startgrößen bei 1440 × 900 px; Docks verstellbar, Größen je Arbeitsbereich gespeichert (`shell.md` 4). „Tabs“ = Panels in einer Gruppe, der erste aktiv.

### 12.1 Start (`start`)
| Zone | Inhalt |
|---|---|
| links, 300 px | `recent` (`files.md` 2.3: Karten mit Vorschaubild, Name, Datum) |
| Mitte | `drop_area`: Ablagefläche „PDF hier ablegen oder Datei wählen“ mit „Neu“ (`file.new`) und „Öffnen…“ (`file.open`); eine abgelegte PDF startet `quickstart` in derselben Zone (11), eine `.spork`-Datei öffnet sie |
| rechts, 360 px | Tabs `library` (nur Tab Vorlagen, 7.4) · `examples` (`files.md` 7.3) · `news` (Release-Notes dieser Version aus den Ressourcen, ohne Netz) |
Ohne Dokument ist `start` der einzige wählbare Arbeitsbereich; die übrigen zeigen „Kein Auftrag geöffnet“.

### 12.2 Seiten (`pages`)
| Zone | Inhalt |
|---|---|
| links, 300 px | `sources` |
| Mitte | `pages`, Raster, 160 px |
| rechts, 340 px | `inspector` oben 60 %; `issues` unten 40 %, Filter Ort Quellen und Seiten |
| unten, 220 px | `page_preview` |

### 12.3 Ausschießen (`impose`)
| Zone | Inhalt |
|---|---|
| links, 280 px | Tabs `pages` (Liste, 48 px) · `structure` |
| Mitte | `canvas` |
| rechts, 340 px | `inspector` oben 60 %; darunter Tabs `issues` · `history` · `suggestions` |
| unten, 170 px | Tabs `sheet_strip` · `tasks` |
Der Bogen bleibt in jeder Standardgröße ganz sichtbar (7.1 Nr. 1); unter 1280 px Fensterbreite startet das linke Dock eingeklappt.

## 13. Abnahme M9
### 13.1 Prüfungen
1. Alle Abnahmetests dieses Dokuments grün; Bild-Snapshots je Panel (Dunkel, Hell) und je Arbeitsbereich (DE, EN) nach README 3.6.
2. `inspector_fields_match_spec`: die Tabellen aus 5.3 als Testdaten; je Feld eine `set_property`-Anfrage an eine echte Session (Golden-Job mit passendem Generator) ohne `command-failed`.
3. Herkunft: je Regel aus 5.2.1–5.2.4 ein Fall mit Symbol und Tooltip. U3 mit `booklet-saddle-16`: Feld Vorfalz `10mm + 2pt`, `Enter` → `✎` und gerundeter Wert; `✎` sendet `"0mm"` und zeigt `↳` mit dem Wert der Bindung; Rückgängig stellt `✎` wieder her; ungültiger Ausdruck bleibt Entwurf, `Esc` verwirft; Bildschirmleser „Vorfalz, 10,7 mm, manuell überschrieben“.
4. **Ende-zu-Ende in der echten App** (echte Session und Worker, 16-seitige A5-PDF mit 3 mm Anschnitt aus `cargo xtask gen-fixtures`): PDF auf `drop_area` ablegen → Schnellstart schlägt Broschüre vor → Weiter → Vorschläge erscheinen → erste übernehmen → `impose` zeigt den Bogen → `file.export` in einen temporären Ordner → die PDF existiert und ist bytegleich mit `spork impose` auf den gespeicherten Auftrag (gleiches `SOURCE_DATE_EPOCH`).
5. U4–U7 mit den Tests 3.10 Nr. 3, 4.8 Nr. 1, 8.8 Nr. 2, 10.6.

### 13.2 Ergänzungen der Aufnahmen (M9)
- `large-500-sheets`: Meldungen genau auf den Bögen 3, 217 (eine Warnung) und 497 (für 4.8 Nr. 1); kommt mit M9c.
- `issues`: eine Warnung mit Ort `slot` auf der Rückseite von Bogen 3 (für 8.8 Nr. 2; kommt mit M9c) und `locate_pages` für eine Seite mit `W_BLEED_MISSING` (erledigt in M9a).
- `booklet-saddle-16`: `set_property /generator/cell/lip` für Test 13.1 Nr. 3 (erledigt in M9a).

## 14. Anforderungen an Engine und Modell
Diese Punkte baut Block B nicht selbst; sie stehen als Anforderungen (Arbeitsschritt, Eingabe, erwartetes Ergebnis, Abnahmetest) in `docs/specs/engine-backlog.md` unter E9–E11. Der Vorschaubogen eines Vorschlags (PC8) braucht keine Engine-Änderung und steht deshalb in 1.3.
| Nr. | Anforderung | gebraucht in |
|---|---|---|
| PC5 (E9) | Wirksame Werte je Layout: `ImposedLayoutInfo { layout, rows, cols, sheets_per_section, rotations, pages }` im `ImposePlan` und Ausschnitt `layout_info { id }` | `ƒ` für `"auto"` und `auto_best` (5.2.2), Seitenzahl je Layout (5.4) |
| PC6 (E10) | Herkunft aus Vorlage: `JobMeta.template: Option<TemplateOrigin { id, bindings }>`, gesetzt von `new_from_template` und `instantiate_template` | `⬡` „Aus Vorlage“ (5.2.3) |
| PC7 (E11) | Schlagwörter `tags: Vec<String>` in jedem Asset (Schema mit Migration), Filter `tag` in `list_assets` | Bibliothek (7) |
