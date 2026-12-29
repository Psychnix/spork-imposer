# Spec: Shell der App

> M6b, geschrieben von Opus. Umsetzung in M7 (Sonnet). Grundlage: Plan 7.1–7.3, 7.7, 7.9, 3.3–3.6, 4.9, 4.10; ADR-0013, ADR-0015; Specs `README.md` (gemeinsame Regeln), `commands.md` (Befehle), `../session-rpc.md`, `../design-prototyp.md` (Tokens), `../ui-vorschlaege.md` (U1, U8, U11). Gemeinsame Regeln für Daten, Zustände, Texte, Barrierefreiheit und Tests: `README.md` Abschnitt 3.

## 1. Rahmen
- **Inhalt:** Fenster und Titelleiste, Menüs, Dokument- und Arbeitsbereichs-Tabs, Docks, Arbeitsbereiche, Werkzeugleiste und Werkzeugoptionen (Behälter), Statusleiste, Befehlspalette, Tastenkürzel, Aufgaben-Center, Toasts, zweites Fenster, Einstellungsseite, Designsystem mit Feldkomponenten, Anbindung an die Session.
- **Nicht hier:** Canvas (`canvas.md`, M8), die einzelnen Panels (`panels-core.md`, `panels-domain.md`), Dateien und Erst-Start (`files.md`), Automatisierung (`../hotfolder.md`).
- **Ordner** (3.5):
  - `app/src/main.rs`, `app/src/app.rs` – Start, Hauptschleife.
  - `app/src/session/` – `client.rs` (Wrapper um `SessionClient`), `store.rs` (`SliceStore`, Abschnitt 13), `tasks.rs` (`TaskStore`).
  - `app/src/commands/` – `registry.rs`, `menu.rs` (Menübaum), `keymap.rs`, `palette.rs`.
  - `app/src/workspaces/` – `model.rs`, `defaults.rs` (Standard-Arbeitsbereiche), `dock.rs` (Anbindung `egui_dock`).
  - `app/src/shell/` – `titlebar.rs`, `tabs.rs`, `toolbar.rs`, `tool_options.rs`, `statusbar.rs`, `toasts.rs`, `settings_page.rs`, `windows.rs`.
  - `app/src/panels/<id>/` – je Panel; `app/src/panels/tasks/` gehört zu M7 (Abschnitt 9).
  - `app/src/design/` – Tokens, Themes, Grundbausteine (Schaltfläche, Liste, Tabelle, Badge, Toast).
  - `app/src/inspector/fields/` – Feldkomponenten (Abschnitt 12.2).
  - `app/gallery/` – Komponenten-Galerie, eigenes Programm `spork-gallery` (Abschnitt 12.3).
- **Übergang:** `app/` enthält heute den Durchstich-Viewer aus M4. M7 ersetzt ihn durch die App; was der Viewer kann (PDF öffnen, Vorlage wählen, Bögen ansehen, exportieren), kann die App spätestens mit M9. Die Spike-Crates `spikes/toolkit-egui` und `spikes/spike-core` waren Vorlagen (Kamera, Zahlenfeld, Einheiten, Palette) und sind mit M7f entfernt (ADR-0013).
- **Start (M7-Aufgabe, ADR-0013):**
  1. Prozessstart, Einstellungen lesen (`Settings` über die Session, Abschnitt 13).
  2. Render-Worker starten, **bevor** das Fenster aufgebaut wird; der Kachel-Dienst wartet nicht auf das Fenster.
  3. Fenster und Grafik (unter Windows wgpu fest auf DirectX 12), Schriften (Inter, Inter SemiBold, JetBrains Mono, eingebettet).
  4. Erstes Bild, dann zuletzt offene Dokumente bzw. Arbeitsbereich Start.
  - Jede Phase wird gemessen (`tracing`-Spans). Mit `spork-app --startup-report <datei>` schreibt die App die Phasen als JSON (`{ "phases": [{ "name", "ms", "end_ms" }] }`; `ms` ist die Dauer, `end_ms` das Ende seit Prozessstart, bei einer gescheiterten Phase kommt `error` hinzu) und beendet sich nach dem ersten Bild; die Zielwerte unten sind Werte von `end_ms`. Die Phasen heißen `settings`, `render-worker`, `window`, `fonts`, `first-frame` (und mit dem Kachel-Dienst `first-thumbnail`). Die Shell ist seit M7d der Standardstart von `spork-app` (den Viewer starten `--viewer`, `--check` und eine PDF-Datei als Argument); `--config-dir <ordner>` ersetzt den Konfigurationsordner, `--lang de|en` die Sprache. Ziele: Fenster sichtbar ≤ 300 ms, Render-Worker bereit ≤ 300 ms, erstes Vorschaubild ≤ 300 ms nach Start (Referenzrechner aus ADR-0013).

## 2. Fenster und Titelleiste
### 2.1 Aufbau (von oben nach unten)
| Zeile | Höhe | Inhalt |
|---|---|---|
| Titelleiste mit Menü | 40 px | Win/Linux: App-Symbol, Menüzeile (Datei … Hilfe), Ziehfläche, Fensterknöpfe. macOS: entfällt (native Menüleiste, Abschnitt 2.3); die Ampel sitzt links in der Dokumentzeile |
| Dokumentzeile | 36 px | Dokument-Tabs, rechts die Auftragsaktionen (2.4) |
| Arbeitsbereichszeile | 32 px | Arbeitsbereichs-Tabs (2.5) |
| Werkzeugoptionen | 32 px | Optionen des aktiven Werkzeugs (Abschnitt 5) |
| Arbeitsfläche | Rest | Werkzeugleiste (40 px breit), Docks und Hauptfläche (Abschnitt 3) |
| Statusleiste | 24 px | Abschnitt 6 |
- Startgröße 1440 × 900, Mindestgröße 1024 × 640. Lage, Größe und Maximiert-Zustand des Hauptfensters stehen in `<config>/window-state.json` und werden beim nächsten Start wiederhergestellt, wenn der Bildschirm noch da ist; sonst mittig auf dem Hauptbildschirm.
- Fenstertitel (für System und Bildschirmleser): „<Dokumentname> – Spork Imposer“, ohne Dokument „Spork Imposer“.

### 2.2 Eigene Titelleiste (Windows, Linux)
- Das Fenster hat keine Systemdekoration (`ViewportBuilder::with_decorations(false)`). Ziehen in freien Bereichen der Titelleiste verschiebt (`ViewportCommand::StartDrag`), Doppelklick maximiert bzw. stellt wieder her. Ränder 6 px zum Ändern der Größe (`ViewportCommand::BeginResize`).
- Fensterknöpfe rechts: Minimieren, Maximieren/Wiederherstellen, Schließen, je 46 × 40 px; Schließen ruft `file.quit` für dieses Fenster (Hauptfenster) bzw. schließt ein Zusatzfenster. Namen im Bedienhilfen-Baum: `ui-window-minimize`, `ui-window-maximize`, `ui-window-restore`, `ui-window-close`.
- `Alt` allein oder `F10` setzt den Fokus auf den ersten Menütitel; Pfeiltasten wandern, `Enter`/`↓` öffnet, `Esc` schließt und gibt den Fokus zurück. `Alt+<Buchstabe>` öffnet das Menü mit diesem unterstrichenen Buchstaben (Fluent-Titel tragen die Zugriffstaste als `&`).

### 2.3 Menüs
- **Ein Menübaum für alle Systeme:** `commands/menu.rs` beschreibt die Menüs aus 7.7 als statischen Baum `MENU: &[MenuNode]` mit `Entry(command_id)`, `Submenu(title_key, &[MenuNode])`, `List(command_id)` (dynamische Liste, z. B. `file.open_recent`) und `Separator`. Reihenfolge und Einträge genau wie `commands.md` Abschnitte 3–12.
- **Win/Linux:** egui-Menüzeile in der Titelleiste, gebaut aus dem Baum. Neben jedem Eintrag das Kürzel der aktiven Keymap, ausgegraut nach `enabled_if` mit Grund im Tooltip.
- **macOS:** native Menüleiste über `muda`, gebaut aus demselben Baum. Davor das App-Menü „Spork Imposer“: Über (`help.about`), Einstellungen … `⌘,` (`file.settings`), Dienste (System), Spork Imposer ausblenden `⌘H`, Andere ausblenden `⌥⌘H`, Alle einblenden, Beenden `⌘Q` (`file.quit`). Diese drei Befehle stehen auf macOS nicht noch einmal in Datei bzw. Hilfe. Verfügbarkeit und Häkchen werden aktualisiert, wenn sich Dokument, Auswahl, Ansichtszustand, Verlauf oder Aufgaben ändern (nicht in jedem Bild). Umsetzung (M7f): `commands/menu_model.rs` baut aus dem Baum Daten (Texte, Kürzel, Verfügbarkeit, Häkchen, Listen), die die egui-Menüzeile und `shell/native_menu/mac.rs` zeichnen; die Shell reicht die Daten nach jedem Bild weiter, die native Leiste wird nur bei einer Änderung neu gebaut. Nur das App-Menü trägt Tastenkürzel (`⌘,`, `⌘Q`, aus der aktiven Keymap); alle anderen Tasten laufen über die Keymap der Shell mit ihren Regeln für Textfelder. Die Titelleiste des Systems bleibt, die Ampel wandert nicht in die Dokumentzeile (STATUS, „Later“).
- Häkchen-Einträge (Ansichtsmodus, Druckart, Thema, Einblendungen, Panels) zeigen den aktuellen Zustand; Radio-Gruppen haben genau ein Häkchen.

### 2.4 Dokumentzeile (U1)
- **Tabs:** je offenes Dokument ein Tab mit Name (Dateiname ohne Endung, sonst „Unbenannt“, `ui-untitled`), Punkt ● bei ungespeicherten Änderungen, Schloss-Symbol bei schreibgeschützt, Schließen ×. Mittlere Maustaste schließt (`file.close`). Ziehen ordnet um. Klick wechselt das aktive Dokument; jedes Dokument merkt sich seinen Arbeitsbereich (Abschnitt 4.2).
- **Datenquelle:** `list_documents` (`DocumentInfo`: Name, Pfad, `dirty`, `read_only`), neu geholt nach `document_opened`, `document_saved`, `document_closed` und `job_changed` (höchstens einmal je Bild).
- **„+“** ruft `file.new`. Passen die Tabs nicht, stehen die übrigen unter „Mehr ▾“ (`ui-more`) als Liste; das aktive Dokument bleibt immer sichtbar.
- **Auftragsaktionen rechts:**
  1. Suchfeld „Suchen oder Befehl …“ mit Kürzelanzeige: Klick oder Tippen öffnet die Befehlspalette mit dem Text (Abschnitt 7).
  2. Rückgängig, Wiederherstellen (`edit.undo`, `edit.redo`), Tooltip mit Verlaufstext des Schritts.
  3. Prüf-Badge „⚠ 2“: Zahl der Fehler und Warnungen aus `issues` (Symbol des schwersten Schweregrads); Klick zeigt das Panel Prüfungen (`window.panel { panel: issues }`). Ohne Meldungen: „✓“ mit Text „Keine Prüfmeldungen“ im Tooltip.
  4. „Exportieren ▸“ als Hauptschaltfläche: Hauptteil `file.export`, Pfeil öffnet ein Menü mit `file.export_profile`, `file.export_proof.*`, `file.export_data.*`. Während eines Exports zeigt die Schaltfläche Fortschritt und „Abbrechen“ (`cancel_task`).
- Alle Auftragsaktionen gelten für das aktive Dokument. Ohne Dokument sind 2–4 ausgegraut.

### 2.5 Arbeitsbereichszeile
- Tabs der Arbeitsbereiche in der Reihenfolge der Verwaltung (Abschnitt 4.3), aktiver mit 2-px-Unterstreichung in `accent`. Überzählige unter „Mehr ▾“. Rechts das Menü „Arbeitsbereich ▾“ mit `window.workspace.save_as`, `.reset`, `.manage`.
- `Strg+Alt+1`–`7` wählen die Standard-Arbeitsbereiche (`window.workspace`).
- Ohne Dokument sind nur Start und Automatisierung wählbar (die Hotfolder brauchen keinen Auftrag); die anderen Tabs sind ausgegraut mit Tooltip „Kein Auftrag geöffnet“.
- Dokumentzeile und Arbeitsbereichszeile sind zwei getrennt benannte Tab-Gruppen (`ui-documents`, `ui-workspaces`); ein ungespeichertes Dokument meldet „ungespeichert“ im Namen.

## 3. Docks und Panels
### 3.1 Zonen
- `egui_dock` mit einem Teilungsbaum je Arbeitsbereich. Standardzonen: links, rechts, unten und die **Hauptfläche** in der Mitte. Die Hauptfläche trägt das Hauptpanel des Arbeitsbereichs (Canvas, Ausgabevorschau, Seiten groß …) und lässt sich nicht schließen; ihre Mindestbreite ist 320 px.
- Jede Gruppe zeigt ihre Panels als Tabs; Trennbalken ändern die Größe. Mindestbreite eines Docks 200 px, Mindesthöhe des unteren Docks 120 px.

### 3.2 Panel-Registry
- Jedes Panel hat eine stabile ID (`PanelId`, in JSON als `snake_case`), Titel `panel-<id>-title`, Symbol, Handbuch-Anker für `F1` und eine Mindestgröße. Je Fenster gibt es jedes Panel höchstens einmal.
- IDs (verbindlich für alle Panel-Specs und gespeicherten Arbeitsbereiche):

| Bereich | IDs |
|---|---|
| Kern (`panels-core.md`) | `sources`, `pages`, `page_preview`, `sheet_strip`, `inspector`, `structure`, `library`, `issues`, `history`, `suggestions`, `quickstart`, `recent`, `drop_area`, `examples`, `news` |
| Canvas (`canvas.md`) | `canvas` |
| Fach (`panels-domain.md`) | `marks`, `variable_data`, `fold_editor`, `fold_3d`, `signature_plan`, `creep`, `gang`, `tiling`, `cut_plan`, `output`, `output_preview`, `stats`, `registration`, `separations` |
| Shell | `tasks`, `settings`, `shortcuts`, `diagnostics`, `report_bug` |
| Automatisierung (`../hotfolder.md`) | `hotfolders`, `rule_editor`, `queue`, `log`, `cli_generator` |

### 3.3 Bedienung
- **„+“ je Gruppe** (am Ende der Tab-Leiste): Liste der Panels, die in diesem Fenster nicht offen sind; Wahl fügt das Panel als Tab in diese Gruppe ein.
- **Kontextmenü eines Tabs:** Schließen · Schweben lassen · In eigenem Fenster öffnen · Verschieben nach ▸ (Linkes Dock, Rechtes Dock, Unteres Dock, anderes Fenster) · Hilfe zu diesem Panel (`F1`). „Verschieben nach“ ist der Weg ohne Ziehen (WCAG 2.5.7).
- **Ziehen** eines Tabs in eine Zone, an den Rand einer Gruppe (teilen) oder in eine Tab-Leiste; Vorschau der Zielfläche in `accent` mit 20 % Deckkraft.
- **Schweben:** Tab aus dem Dock ziehen oder „Schweben lassen“: schwebendes Fenster innerhalb des Hauptfensters (`egui_dock`), mit Titelzeile; Doppelklick auf den Titel dockt an die letzte Stelle zurück.
- **Popout:** „In eigenem Fenster öffnen“ öffnet das Panel in einem nativen Fenster (eframe-Viewport, Abschnitt 10). Schließen dieses Fensters dockt das Panel an seine letzte Stelle zurück. Eigenbau (ADR-0013).
- **Trennbalken:** fokussierbar (Rolle Trennbalken, Name „Trennbalken zwischen <Panel A> und <Panel B>“, Wert Anteil in %). Pfeiltasten verschieben um 8 px, mit `Umschalt` um 40 px, `Pos1`/`Ende` auf Minimum/Maximum. Eigenbau (ADR-0013).
- Die Schaltflächen von `egui_dock` bekommen Fluent-Texte (`ui-dock-close-tab` …).
- **Regeln (7.3):** Jede Anordnung bleibt, bis der Benutzer sie ändert. Panel öffnen, schließen, verschieben, Sektion einklappen erzeugen keinen Verlaufseintrag und ändern den Auftrag nie.

## 4. Arbeitsbereiche
### 4.1 Datenformat und Speicherort
- Jeder Arbeitsbereich ist eine Datei `<config>/workspaces/<id>.json`:
```json
{
  "spork_workspace": 1,
  "id": "impose",
  "name": null,
  "builtin": true,
  "main": "canvas",
  "dock": { "…": "serialisierter DockState<PanelId> von egui_dock" },
  "default_dock": { "…": "Stand für „Zurücksetzen“" },
  "windows": [ { "panels": ["inspector"], "rect": [1500, 80, 420, 900] } ],
  "tool_options": true
}
```
  - `name`: Text bei eigenen Arbeitsbereichen; bei eingebauten `null` (Titel aus Fluent `workspace-<id>`).
  - `windows`: Popouts und Zusatzfenster mit Lage in physischen Pixeln; beim Öffnen wiederhergestellt, wenn der Bildschirm da ist, sonst mittig über dem Hauptfenster.
  - Unbekannte `PanelId`s beim Laden werden entfernt (Toast „Panel ‹x› ist unbekannt und wurde entfernt“); eine nicht lesbare Datei wird ignoriert und durch den Standard ersetzt (Toast), nie überschrieben, bevor der Benutzer etwas ändert.
- **Eingebaute Arbeitsbereiche** sind in `workspaces/defaults.rs` einkompiliert. Eine Datei mit ihrer ID ist eine Änderung des Benutzers; ohne Datei gilt der eingebaute Stand.
- **Automatisch speichern:** Jede Änderung der Anordnung wird 1 s nach der letzten Änderung in `dock` geschrieben (atomar über temporäre Datei).
- **Je Dokument** (4.9): `<data>/workspace-state/<job-id>.json` hält den aktiven Arbeitsbereich des Dokuments, die Fensterzustände des Canvas (`canvas.md`) und aufgeklappte Inspector-Sektionen. Beim Wechsel des Dokument-Tabs wechselt der Arbeitsbereich mit.
- Reihenfolge und ausgeblendete Arbeitsbereiche stehen in `<config>/workspaces/order.json` (`{ "order": [ids], "hidden": [ids] }`).

### 4.2 Standard-Arbeitsbereiche
| ID | Titel | Kürzel | Inhalt |
|---|---|---|---|
| `start` | Start | `Strg+Alt+1` | `panels-core.md` 12.1 |
| `pages` | Seiten | `Strg+Alt+2` | `panels-core.md` 12.2 |
| `impose` | Ausschießen | `Strg+Alt+3` | `panels-core.md` 12.3 |
| `marks` | Marken | `Strg+Alt+4` | `panels-domain.md` 15.1 |
| `folding` | Falzen | `Strg+Alt+5` | `panels-domain.md` 15.2 |
| `output` | Ausgabe | `Strg+Alt+6` | `panels-domain.md` 15.3 |
| `automation` | Automatisierung | `Strg+Alt+7` | `../hotfolder.md` |
Ein neues Dokument öffnet in `impose`, ein geöffnetes im zuletzt für diesen Auftrag genutzten Arbeitsbereich, sonst `impose`.

### 4.3 Speichern unter, Zurücksetzen, Verwalten
- **Speichern unter** (`window.workspace.save_as`): Popover an der Arbeitsbereichszeile mit Namensfeld (Vorschlag „<Name> 2“), `Enter` speichert. Neuer Arbeitsbereich mit neuer ID (`user-<uuid v7>`), `dock` und `default_dock` = aktuelle Anordnung; er wird aktiv.
- **Zurücksetzen** (`window.workspace.reset`, `window.reset_layout`): `dock` = `default_dock`; bei eingebauten wird die Datei gelöscht. Popouts des Arbeitsbereichs schließen.
- **Verwalten** (`window.workspace.manage`): Abschnitt „Arbeitsbereiche“ der Einstellungsseite (Abschnitt 11): Liste mit Umbenennen, Duplizieren, Löschen (nur eigene; Rückfrage nicht nötig, „Rückgängig“ im Toast für 10 s), Ausblenden (eingebaute), Reihenfolge (Ziehen und Schaltflächen ↑ ↓), Exportieren (Systemdialog, Datei wie 4.1), Importieren (Systemdialog; Prüfung wie beim Laden; gleiche ID: neue ID, Name mit Zusatz „(importiert)“).

### 4.4 Fokusmodus
- `view.focus_mode` (`Umschalt+Leertaste`) blendet im aktiven Fenster linkes, rechtes und unteres Dock, schwebende Panels und die Werkzeugoptionen aus; Titel-, Dokument-, Arbeitsbereichszeile, Werkzeugleiste und Statusleiste bleiben. Erneut drücken stellt alles wieder her. Popout-Fenster bleiben. Der Zustand wird nicht gespeichert.
- Die Statusleiste zeigt „Fokusmodus – Umschalt+Leertaste beendet“ (`ui-focus-mode-hint`), solange er an ist.

## 5. Werkzeugleiste und Werkzeugoptionen
- **Werkzeugleiste:** links, 40 px breit, Schaltflächen 32 × 32 px mit 20-px-Symbol, Reihenfolge Auswählen `V`, Hand `H`, Zoom `Z`, Seite zuweisen `A`, Nutzen transformieren `T`, Marke `M`, Hilfslinie `G`, Messen `I`, Text `X` (`tool.*`). Tooltip „<Name> (<Taste>)“. Das aktive Werkzeug kommt aus `ViewState.tool` (für alle Fenster gleich) und ist mit `surface-3` und Kante in `accent` markiert; Bildschirmleser: Rolle Umschalter mit Zustand.
- Verfügbarkeit: Auswählen, Hand, Zoom, Messen bei `doc`; Seite zuweisen, Marke, Hilfslinie, Text bei `layout`; Nutzen transformieren bei `gen(manual)`. Nicht verfügbare Werkzeuge ausgegraut mit Grund; ist das aktive Werkzeug nicht mehr verfügbar, schaltet die App auf Auswählen (`update_view tool`).
- **Werkzeugoptionen:** Behälter in der Zeile unter den Tabs. Jedes Werkzeug liefert seinen Inhalt über `trait ToolOptions { fn ui(&mut self, ui, ctx) }`; was es zeigt, steht in `canvas.md` Abschnitt 6. Die Zeile ist leer (nicht ausgeblendet), wenn kein Dokument offen ist. Einrast-Schalter (`view.snap.*`) und die Einheit stehen rechts bei allen Werkzeugen, die verschieben.
- `F6` erreicht die Werkzeugleiste als eigenen Bereich; Pfeiltasten wandern zwischen den Werkzeugen, `Enter`/`Leertaste` wählt.

## 6. Statusleiste
Von links nach rechts; jedes Feld mit Symbol und Text, zugänglichem Namen und Tooltip; klickbare Felder sind Schaltflächen.
| Feld | Inhalt | Quelle | Klick |
|---|---|---|---|
| Hinweis | Was Maustasten und Modifier gerade tun | Canvas: `Gesture::hover` bzw. Hinweis der laufenden Geste (`Hint`, Fluent `canvas-hint-*` aus `canvas.ftl`); Panels können über `StatusHint::set(key)` einen eigenen Hinweis setzen, solange sie den Zeiger haben | – |
| x/y | Zeigerposition im Lineal-Ursprung (`settings.ruler_origin`) in `settings.units` | Canvas | – |
| Zoom | „62 %“ | Viewport des Fensters | Menü Zoom (`view.zoom_*`) |
| Bögen | „Bögen 12“ | `imposed` (Gesamtzahl aus `imposed_changed.sheets`) | Panel Bogenleiste |
| Formen | „Formen 6“ | `stats` | Panel Statistik & Kosten |
| Nutzung | „Nutzung 87 %“ | `stats` | Panel Statistik & Kosten |
| Prüfmeldungen | „⚠ 2 ⓘ 1“ (Fehler mit eigenem Symbol) | `issues` | Panel Prüfungen |
| Quellen | „Quellen ✓“, „✗ 1 fehlt“, „↻ 2 geändert“ | `sources` (Status) | Panel Quellen |
| Hotfolder | „Hotfolder ●“ mit Zustand | Dienststatus (`../hotfolder.md`); ausgeblendet, wenn kein Hotfolder eingerichtet ist | Arbeitsbereich Automatisierung |
| Hintergrundaufgaben | „Keine Aufgaben“ bzw. „Export 45 %“, bei mehreren „3 Aufgaben“ | `TaskStore` (Abschnitt 9) | Panel Aufgaben |
- Ohne Dokument zeigt die Leiste nur Hinweis, Hotfolder und Hintergrundaufgaben.
- Felder der Engine (Bögen, Formen, Nutzung, Prüfmeldungen) zeigen den letzten Stand weiter, bis `imposed_changed` den neuen bringt (README 3.2, „veraltet“).
- Bei schmalem Fenster fallen von rechts nach links zuerst die Beschriftungen weg (nur Symbol und Zahl), dann Formen, Nutzung, x/y.

## 7. Befehlspalette
### 7.1 Öffnen und Aufbau
- `edit.command_palette` (`Strg+K`), Klick ins Suchfeld der Dokumentzeile oder Tippen dort. Overlay oben in der Fenstermitte, 640 px breit (bei schmalem Fenster Fensterbreite − 48 px), Suchfeld und Ergebnisliste mit höchstens 12 sichtbaren Zeilen (virtualisiert), Schatten nach Token.
- Jede Zeile (U8): Art als Symbol und Text (`ui-palette-kind-<art>`), Titel, Pfad (grau), Kürzel, bei Befehlen die Schaltfläche Anheften (Nadel, gefüllt wenn angeheftet). Nicht verfügbare Befehle grau mit Grund.

### 7.2 Arten von Treffern
| Art | Quelle | Pfad | Enter |
|---|---|---|---|
| Befehl | Registry inkl. Listeneinträge (`commands.md` 1) | Menüname | Befehl ausführen (Parameter: 7.4) |
| Feld | Feldindex: je Feld-Spec des Inspectors (`panels-core.md` 5) und je vorhandenem Objekt ein Treffer, z. B. jedes Layout liefert seine Felder | Objektpfad „Layout 2 › Anordnung“ | Objekt wählen (`update_view select`), Inspector-Tab und Sektion öffnen, Feld fokussieren (gleicher Sprung wie U6) |
| Einstellung | Felder der Einstellungsseite (Abschnitt 11) | „Einstellungen › Darstellung“ | Einstellungsseite an diesem Feld |
| Panel | Panel-Registry | – | `window.panel { panel }` |
| Arbeitsbereich | Arbeitsbereiche (4.2, eigene) | – | `window.workspace { name }` |
| Preset | `list_assets` aller Arten (zwischengespeichert, neu nach `library_changed`) | Art und Ebene „Papier · Benutzer“ | Bibliothek an diesem Asset |
| Bogen | `imposed` des aktiven Dokuments; Suchtext „Bogen 12“ oder „12“ | „Layout 1 › Bogen 12“ | `update_view show { layout, sheet, side: front }` |
| Datei | `settings.recent_files` | Pfad | `file.open_recent { path }` |
- Gleichnamige Felder mehrerer Objekte sind getrennte Treffer mit eigenem Pfad.

### 7.3 Suche und Reihenfolge
- Vergleich ohne Groß-/Kleinschreibung und ohne Diakritika (Unicode-Zerlegung, Zeichen ohne Akzent). Jedes Suchwort muss am Wortanfang in Titel, Pfad oder Suchwörtern vorkommen; Suchwörter der anderen Sprache zählen mit.
- Rang: (1) Titel beginnt mit der Eingabe, (2) jedes Wort trifft einen Wortanfang im Titel, (3) Treffer in Pfad, (4) Treffer nur in Suchwörtern. Bei gleichem Rang: angeheftet vor nicht angeheftet, dann Art in der Reihenfolge Befehl, Feld, Panel, Arbeitsbereich, Bogen, Preset, Einstellung, Datei, dann zuletzt benutzt (Liste dieser Sitzung), dann Titel alphabetisch. Die Reihenfolge ist bei gleichen Eingaben gleich.
- Leere Eingabe: angeheftete Befehle, dann die zuletzt benutzten fünf Befehle dieser Sitzung.

### 7.4 Anheften und Parameter
- Anheften speichert die Befehls-ID in `settings.pinned_commands` (`set_settings`); Listeneinträge mit Parameter als `<id>?<json>` (z. B. `file.export_profile?{"profile":"output.pdfx4"}`). Angeheftete stehen oben.
- Hat ein Befehl ein Parameterschema mit offenen Werten, wechselt die Palette in den Parametermodus: Titel des Befehls, darunter die Felder (Zahl mit Einheit, Auswahl, Text) als Feldkomponenten (Abschnitt 12.2); `Enter` führt aus, `Esc` geht zur Trefferliste zurück.

### 7.5 Tastatur und Bedienhilfen
- `↑`/`↓` wählen, `Enter` führt aus, `Strg+Enter` heftet an bzw. ab, `Esc` schließt und gibt den Fokus an den Ausgangspunkt zurück (U8).
- Rolle Kombinationsfeld mit Liste; der Bildschirmleser liest je Treffer „<Art>, <Titel>, <Pfad>, <Kürzel>“, z. B. „Feld, Bundsteg, Layout 2“.

## 8. Tastenkürzel und Keymaps
### 8.1 Presets und Schreibweise
- Presets „Standard“ und „Ohne Einzeltasten“ nach `commands.md` 1; `settings.keymap` = `standard` | `no_single_keys` | `{ "file": "<pfad>" }`.
- Schreibweise in Dateien: `Mod` ist `Strg` unter Windows/Linux und `⌘` unter macOS; weitere Modifier `Shift`, `Alt`, `Ctrl` (nur macOS: Control). Beispiel `Mod+Shift+K`, `F6`, `PageDown`. Angezeigt wird nach System und Sprache: „Strg+Umschalt+K“ (de, Win/Linux), „Ctrl+Shift+K“ (en), „⇧⌘K“ (macOS).

### 8.2 Eigene Belegung
- Datei `<config>/keymap.json`:
```json
{ "spork_keymap": 1, "base": "standard", "bindings": { "file.export": ["Mod+E"], "view.focus_mode": [] } }
```
  `bindings` überschreibt die Belegung des Basis-Presets je Befehl; `[]` heißt ohne Kürzel. Sobald der Benutzer eine Belegung ändert, schreibt die App diese Datei und setzt `settings.keymap` auf `{ "file": "keymap.json" }` (relativ zum Konfigurationsordner).
- Vom System belegte Kürzel lassen sich nicht vergeben: macOS `⌘Q`, `⌘H`, `⌥⌘H`, `⌘M`, `⌘Tab`; Windows `Alt+F4`, `Alt+Tab`, `Win+…`; Linux `Alt+Tab`.

### 8.3 Auflösung
- Reihenfolge: (1) ein fokussiertes Eingabefeld nimmt Text- und Bearbeitungstasten (`Strg+Z` im Feld ist Rückgängig im Feld), (2) Kürzel des fokussierten Panels (in seiner Spec), (3) Canvas-Kürzel, wenn der Canvas den Fokus hat, (4) globale Befehle der Registry. Einzeltasten nur bei `no_text_focus`.
- Ein Kürzel löst höchstens einen Befehl aus. Ist der Befehl nicht verfügbar, passiert nichts außer dem Grund in der Statusleiste für 3 s.

### 8.4 Abschnitt „Tastenkürzel“ der Einstellungsseite
- Preset-Auswahl, Suchfeld, Tabelle aller Befehle (Menü, Titel, Kürzel). Klick in die Kürzelzelle startet die Aufnahme „Tastenkombination drücken …“: die nächste Kombination wird übernommen, `Esc` bricht ab, `Rücktaste` entfernt die Belegung.
- **Konflikt:** Ist die Kombination im selben Fokusbereich belegt, zeigt die Zeile inline „Bereits belegt mit ‹Befehl›“ und die Schaltflächen „Ersetzen“ und „Abbrechen“ (nicht modal).
- „Zurücksetzen“ je Befehl und „Alle zurücksetzen“ (auf das Basis-Preset).
- **Exportieren:** Systemdialog, Datei im Format von 8.2. **Importieren:** Systemdialog; unbekannte Befehls-IDs bleiben erhalten, aber markiert „unbekannt“; ungültige Schreibweisen werden übersprungen und in einer Liste genannt; Konflikte werden wie oben gezeigt.
- `help.shortcuts` zeigt die aktive Belegung als durchsuchbare Seite (Panel `shortcuts`), gruppiert nach Menü.

## 9. Aufgaben-Center und Toasts
### 9.1 Panel Aufgaben (`tasks`)
- **Zweck:** Hintergrundaufgaben aller Dokumente mit Fortschritt, Abbrechen und Ergebnis.
- **Daten:** `list_tasks` beim Start und nach `document_opened`; danach nur Ereignisse: Antwort `task_started`, `task_progress`, `task_finished`. Der `TaskStore` hält je Aufgabe Art, Dokument, Fortschritt, Schritt und Ergebnis. Erledigte bleiben bis zum Programmende sichtbar, höchstens 50 (die ältesten fallen weg).
- **Aufbau:** je Aufgabe eine Zeile: Symbol und Titel der Art (`task-kind-<art>`: Analyse, Quelle ersetzen, Neu aus Vorlage, Vorschläge, Export, Datenexport, Proof, Datenquelle öffnen), Dokumentname, Schritt (`task-step-*`), Fortschrittsbalken (bestimmt bei `total > 0`, sonst unbestimmt) mit Prozent, Schaltfläche Abbrechen. Laufende oben, dann Erledigte, neueste zuerst.
- **Ergebnis:** `done`: „Fertig“ mit Symbol ✓; bei Dateien „n Dateien“ mit „Öffnen“ und „In Ordner zeigen“ je Datei (aufklappbar); bei Meldungen „⚠ n“ als Link zum Panel Prüfungen. `failed`: Fehlertext (`session-error-<code>`), Details aufklappbar, „Erneut versuchen“ startet dieselbe `TaskSpec`. `cancelled`: „Abgebrochen“.
- **Aktionen:** `cancel_task { task }`, Erneut versuchen (`start_task`), „Erledigte entfernen“ (nur Anzeige).
- **Zustände:** leer „Keine Hintergrundaufgaben“; Dokument geschlossen: seine laufenden Aufgaben erscheinen als „Abgebrochen“ (`task_finished`).
- **Tastatur:** Liste mit Pfeiltasten, `Entf` bricht die gewählte laufende Aufgabe ab.
- **Bedienhilfen:** Fortschritt als Wert des Balkens („Export, 45 Prozent“); Start, Ende und Fehler einer Aufgabe meldet eine Live-Region je einmal (U9).

### 9.2 Toasts
- Unten rechts über der Statusleiste, höchstens drei übereinander, neueste unten. Jeder Toast: Symbol, Text, optional eine Aktionsschaltfläche („Ordner öffnen“, „Rückgängig“, „Details“), Schließen ×.
- Dauer: Information und Erfolg 6 s (Pause, solange der Zeiger darüber ist oder er den Fokus hat); Fehler gescheiterter Befehle 8 s mit derselben Pause, auch solange ihre Details aufgeklappt sind (`files.md` 14.1); Warnungen und Fehler gescheiterter Aufgaben bleiben, bis sie geschlossen werden.
- Quellen: gescheiterte Session-Aufrufe (`commands.md` 1), Ende von Exporten („12 Dateien geschrieben“ mit „Ordner öffnen“), Hinweise der Panels.
- Toasts nehmen nie den Fokus. Sie sind über `F6` als letzter Bereich erreichbar. Live-Region: höflich, Fehler bestimmt.

## 10. Zweites Fenster
- `window.new` öffnet ein natives Fenster über `show_viewport_deferred` (ADR-0013) für das aktive Dokument; sein Titel „<Dokumentname> (2) – Spork Imposer“. Standardinhalt: nur der Canvas als Hauptpanel; Panels kommen per „Verschieben nach ▸ Fenster 2“ oder Ziehen dazu.
- **Gemeinsam (Session):** Auftrag, Auswahl, aktiver Bogen und Seite, Werkzeug (`ViewState`), Einstellungen. Eine Auswahl im einen Fenster erscheint im nächsten Bild im anderen.
- **Je Fenster (App):** Viewport, Ansichtsmodus, Vorder/Rück/nebeneinander/durchscheinend, Einblendungen, Fang-Einstellungen, Fokusmodus, Dock-Anordnung.
- Zusatzfenster haben unter Windows/Linux eine eigene Titelleiste ohne Menüzeile; Kürzel und Palette wirken dort genauso. Unter macOS gilt die globale Menüleiste für das Fenster mit dem Fokus.
- Schließt das Dokument, schließen seine Zusatzfenster. Lage und Inhalt der Zusatzfenster stehen im Arbeitsbereich (`windows`, 4.1).
- Der Wecker der Session (Abschnitt 13) fordert ein neues Bild für jedes offene Fenster an (`request_repaint_of` je Viewport).

## 11. Einstellungsseite
- **Aufbau:** `file.settings` öffnet die Einstellungsseite als Panel `settings` in der Hauptfläche, als zusätzlicher Tab neben dem Hauptpanel; nicht modal. Links die Gruppen, rechts die Felder, oben ein Suchfeld, das Felder aller Gruppen filtert (Treffer mit Gruppenname). Je Gruppe „Auf Standard zurücksetzen“.
- **Wirkung:** Jede Änderung sendet sofort `set_settings` mit allen Einstellungen (aktueller Stand plus Änderung); es gibt keine Schaltfläche Speichern. `settings_changed` wendet sie in allen Fenstern an: Sprache (Fluent-Bündel), Thema, Akzentfarbe, Dichte, Skalierung und Einheiten wirken im nächsten Bild, bei offenem Auftrag, ohne Auswahl oder Verlauf zu ändern (7.1 Nr. 14). Ungültige Eingaben werden nicht gesendet (Meldung unter dem Feld).
- **Gruppen und Felder** (`Settings`, `../session-rpc.md` 10):

| Gruppe | Feld | Komponente | Hinweis |
|---|---|---|---|
| Allgemein | `language` | Auswahl: Systemsprache, Deutsch, English | – |
| | `units` | Segmented mm, cm, in, pt | – |
| | `check_before_export` | Schalter | – |
| | `default_press`, `default_paper` | Asset-Auswahl (`list_assets` Presse bzw. Papier) mit „keine“ | – |
| | `recent_files` | Liste mit „Liste leeren“ | – |
| Darstellung | `theme` | Segmented Dunkel, Hell, System, Hoher Kontrast | System folgt dem Thema des Systems live |
| | `accent` | Farbliste je Thema nach `ui-vorschlaege.md` 3 (Name, Häkchen, Hinweis auf Ausweichfarbe) | U11 |
| | `density` | Segmented Kompakt, Standard | – |
| | `ui_scale` | Auswahl 80, 90, 100, 110, 125, 150, 175, 200 % | auch `view.ui_scale` |
| | `ruler_origin` | Bezug (Bogen, Platte, druckbarer Bereich) und Ecke (unten links, oben links) | auch `view.ruler_origin.*` |
| Tastenkürzel | `keymap` | Abschnitt 8.4 | – |
| Prüfungen | `severity_overrides` | Tabelle aller Meldungscodes (Code, Text aus `issues.ftl`, Standard-Schweregrad, eigener Schweregrad Fehler/Warnung/Hinweis/aus); Suche | – |
| Verlauf und Speicher | `history_memory_mb`, `history_max_steps` | Zahlenfelder (leer = unbegrenzt) | – |
| | `render_cache_mb`, `disk_cache_mb` | Zahlenfelder (`disk_cache_mb` = 0: Disk-Cache aus) | „Cache leeren“ (`help.clear_cache`) |
| Arbeitsbereiche | – | Abschnitt 4.3 | – |
| Updates | `update_check` | Schalter, aus als Standard; darunter, welche Adresse geprüft wird und dass sonst keine Netzwerkzugriffe stattfinden | ADR-0012 |
| Sichern | – | „Einstellungen sichern …“, „Wiederherstellen …“ | `files.md` (`.spork-settings`) |
- Unbekannte Felder in `settings.json` zeigt die Seite nicht; sie bleiben erhalten (Session).

## 12. Designsystem und Feldkomponenten
### 12.1 Tokens und Themes
- **Tokens** in `app/src/design/tokens.rs`, Werte aus `../design-prototyp.md` Abschnitt 2 (einzige Quelle; die Spec kopiert sie nicht). Farben über benannte Tokens, nie als Literal in Panels.
- **Themes:** Dunkel (Standard), Hell, System (folgt dem Systemthema, das eframe meldet, auch beim Wechsel zur Laufzeit), Hoher Kontrast. Hoher Kontrast: Flächen schwarz in vier Stufen, Text weiß, `border-strong` weiß, Fokusring 3 px; Statusfarben und Akzent so gewählt, dass Text mindestens 7 : 1 und Kanten mindestens 4,5 : 1 erreichen. Die Werte legt M7 fest und belegt sie mit dem Kontrasttest (Abschnitt 14 Nr. 10).
- **Akzentfarbe** je Thema (`settings.accent.dark`, `.light`), Regeln und Ausweichpaare nach `../ui-vorschlaege.md` 3 und 3.1 (U11). `accent` ist nie Textfarbe und färbt nie Canvas, Bogen oder Status.
- **Dichte:** Standard 28 px Zeilenhöhe, Kompakt 24 px; Innenabstände `space-2` bzw. `space-1`. Zielgröße bleibt mindestens 24 × 24 px.
- **Skalierung:** `ui_scale` × Systemfaktor über den Zoomfaktor von egui; Bilder und Symbole werden für den wirksamen Faktor gerastert (`resvg`), Kacheln nach Gerätepixeln.
- **Schriften:** Inter (Oberfläche), Inter SemiBold als eigene Familie (ADR-0013), JetBrains Mono für Ausdrücke, Vorlagen und Dateinamen-Muster.
- **Symbole:** Lucide (ISC) und eigene Fachpictogramme mit markierter Bogenecke (U10) als SVG unter `resources/icons/`, mit Herkunft und Lizenz in den Drittsoftware-Hinweisen.
- **Zustandszeichen:** `✎`, `⬡` und `ⓘ` fehlen in Inter und JetBrains Mono. Die App zeichnet sie als Vektorsymbole in Textgröße (Strichstärke wie die Lucide-Symbole); `ƒ`, `↳`, `⚠`, `✓` und `●` kommen aus Inter. Der zugängliche Name nennt den Zustand in Worten, nie das Zeichen.
- **Bewegung:** 120–180 ms für Ausklappen und Hover. egui fragt „Bewegung reduzieren“ nicht ab (ADR-0013); bis das geht, gibt es keine Bewegung über 180 ms und keine dauernde Animation außer unbestimmten Fortschrittsbalken.

### 12.2 Feldkomponenten (7.6)
Ordner `app/src/inspector/fields/`. Die einfachen Komponenten (`Text`, `TextArea`, `Select`, `Switch`, `Date`, `Tags`, `List`, `Asset`, `Range`) und welche Komponente jedes Feld nutzt, stehen in der Legende zu `panels-core.md` 5.3. Gemeinsam für alle:
- **Zeile:** Beschriftung, Herkunftssymbol in fester Spalte (24 × 24 px; Bedeutung und Zurücksetzen: `panels-core.md` 5.2), Eingabe, Einheit; Meldungen der Prüfung unter dem Feld. Ist das Dock schmaler als 280 px, steht die Beschriftung über der Eingabe.
- **Bindung:** `FieldBinding { entity: EntityPath, pointer, revision }`. Bestätigen (`Enter`, `Tab`, Fokusverlust) sendet `dispatch set_property { path, value }` mit `if_revision` (README 3.3). Ein ungültiger Entwurf bleibt stehen, die Vorschau behält den letzten gültigen Wert, `Esc` verwirft den Entwurf (U3).
- **Gemischt:** Bei Mehrfachauswahl mit verschiedenen Werten zeigt das Feld „gemischt“ (`ui-mixed`, kursiv, `text-secondary`), Bildschirmleser-Wert „gemischt“. Eine Eingabe setzt den Wert für alle Objekte in einer Transaktion.
- **Schreibgeschützt:** lesbar, fokussierbar, nicht editierbar.

| Komponente | Darstellung | Eingabe | Sendet |
|---|---|---|---|
| `NumberField` | Zahl mit Einheit, rechtsbündig, tabellarische Ziffern sobald möglich | Zahl mit `,` oder `.` als Dezimaltrenner, keine Tausendertrennzeichen; Einheiten `mm`, `cm`, `in`, `"`, `pt`, `%`; **Einheiten-Mathe** mit `+ − * / ×` und Klammern (`210mm/2 - 3`; Zahl ohne Einheit = Feldeinheit), übernommen aus dem Spike (`app/src/inspector/units.rs`). Bei Feldern vom Typ Ausdruck beginnt eine Eingabe mit `=` einen Ausdruck (`spork-expr`, Anzeige in JetBrains Mono mit Kennung ƒx). **Ziehen am Label:** 1 Schritt je 4 px, `Umschalt` ×10, `Alt` ×0,1, als Transaktion (README 3.3). **Pfeiltasten:** ±1 Schritt (Schritt nach Einheit: 0,1 mm, 0,01 cm, 0,01 in, 1 pt), `Umschalt` ×10, `Alt` ×0,1 | `Length` (in der Einheit der Eingabe gespeichert) bzw. Zahl; aufeinanderfolgende Pfeil-Schritte im selben Feld ohne Fokuswechsel ersetzen den letzten Verlaufsschritt (`replace_last`) |
| `LinkedInsets` | vier `NumberField`s (Beschriftung nach Kontext, z. B. Kopf, Fuß, Front, Bund) mit Kettensymbol | Kette an: eine Eingabe setzt alle vier; Kette aus: einzeln. Die Kette ist Ansichtszustand (`workspace-state`), anfangs an, wenn alle vier gleich sind | ein `set_property` auf das ganze `Insets` |
| `Segmented` | Optionen mit Pictogramm (16/20 px, U10) und Text; bei Platzmangel nur Pictogramm mit Tooltip | Klick, Pfeiltasten | Wert der Option |
| `Anchor9` | 3 × 3 Punkte, gewählter gefüllt; optional daneben Bezug (Bogen, Platte, druckbarer Bereich, Nutzenblock) | Klick, Pfeiltasten, `Leertaste` | `Anchor9` (und Bezug) |
| `ColorField` | Art (Registerfarbe, CMYK, Sonderfarbe, je Auszug, Weiß – `MarkColor`) und Werte: CMYK als vier Prozentfelder, Sonderfarbe mit Namensliste aus der Analyse der Quellen und Tönung; Farbfeld als Näherung | wie Teilkomponenten | `MarkColor` |
| `TemplateField` | Text in JetBrains Mono, Variablen `{name}` hervorgehoben, darunter Vorschau mit Beispielwert | `{` öffnet die Liste der Variablen des Feldes (Quelle in der Feld-Spec), Pfeile und `Enter` fügen ein; unbekannte Variable unterstrichen mit Meldung | `Template` |
| `PageRefField` | Quelle (Auswahl) und Seitennummer mit Miniatur (Kachel-Dienst) bzw. Seite des Auftrags mit Nummer und Name | Auswahl, Zahl, Ziehen einer Seite aus dem Panel Seiten auf das Feld | `PageId` bzw. `PageKind::Content { source, page_index }` nach Feld-Spec |
| `PresetHeader` | Kopf einer Sektion mit Preset: „⬡ <Name>“, mit „(geändert)“, wenn Werte der Sektion vom Preset abweichen | Auswahl aus `list_assets`; Schaltflächen „Als Preset speichern …“ (`save_asset`, Ebene Benutzer), „Auf Preset zurücksetzen“, „Preset aktualisieren“ (nur beschreibbare Ebene) | je Sektion in `panels-core.md` / `panels-domain.md` |
| `ExpressionField` | Ausdruck (`spork-expr`) in JetBrains Mono, Fehler des Parsers unter dem Feld | Autovervollständigung der Variablen | `Expression` |

### 12.3 Komponenten-Galerie
- Programm `spork-gallery` (`app/gallery/`) zeigt jede Komponente aus `design/` und `inspector/fields/` in allen Zuständen: normal, Hover, Fokus, ausgegraut, Fehler, gemischt, schreibgeschützt, mit jedem Herkunftssymbol; dazu Themes, Akzentfarben, Dichte und Skalierung 80/100/200 % als Umschalter.
- Die Galerie läuft mit `MockSession` (Aufnahme `empty` und `booklet-saddle-16`), ohne Engine und Worker.
- Jede Komponente hat in der Galerie einen Bild-Snapshot je Thema (Dunkel, Hell, Hoher Kontrast).

## 13. Session-Anbindung
- **Aufbau beim Start:** `Session::new(library, identity)` mit `with_workers(ProcessWorkers { … })` (Programme neben der App), `with_analysis_cache(AnalysisCache::with_dir(<cache>/analysis))`, `with_config_dir(<config>)`, dann `SessionHandle::spawn(session, waker)`. Der Wecker hält eine Liste der offenen Viewports und ruft für jeden `request_repaint_of`.
- **Je Bild:** alle Nachrichten mit `try_recv` holen (nie blockierend warten):
  - `Response { id, … }` → Rückruf aus `PendingMap<RequestId, Callback>`;
  - `job_changed` → `SliceStore` markiert betroffene Ausschnitte als veraltet (`Changes::affects`), Dokumentliste neu;
  - `imposed_changed` → Ausschnitte der Engine veraltet;
  - `view_changed` → Ansichtszustand des Dokuments;
  - `document_opened` / `_saved` / `_closed` → Tabs;
  - `library_changed` → Asset-Zwischenspeicher der Palette und Panels;
  - `settings_changed` → Design, Sprache, Keymap;
  - Aufgaben-Ereignisse → `TaskStore`.
- **`SliceStore`** (README 3.1): je Dokument `Slice → { revision, data, state: Loading | Fresh | Stale | Error }`. Panels rufen in jedem Bild `want(slice)`; der Store fragt fehlende oder veraltete Ausschnitte genau einmal an. Antworten mit kleinerer Revision als der höchsten gesehenen werden verworfen. Ein Ausschnitt, den 10 s lang kein Panel wollte, wird entfernt.
- **Fehler:** `RpcError` → Toast mit `session-error-<code>`; `stale` nach README 3.3.
- **Tests:** Alle Panels sprechen über `SessionClient`; Tests und Galerie setzen `MockSession` ein (`../session-rpc.md` 11).

## 14. Abnahmetests
Aufnahmen aus `fixtures/mock-session/`: `empty`, `booklet-saddle-16`, `issues`, `read-only`, `export`.
1. **Visuelle Baselines (M7-Abnahme):** Shell mit jedem Standard-Arbeitsbereich, ohne Dokument und mit `booklet-saddle-16`, in Dunkel und Hell, Deutsch und Englisch, 1440 × 900 bei 100 %; zusätzlich Ausschießen bei 1024 × 640 und 200 %.
2. **Menüs (M7-Abnahme):** `every_menu_entry_is_registered` und `every_command_is_in_the_palette` (`commands.md` 15). Der macOS-Menübaum aus `muda` enthält dieselben IDs in derselben Reihenfolge wie der egui-Menübaum (Vergleich der Bäume, auf allen Systemen ausführbar).
3. **Tastaturbedienung (M7-Abnahme):** Ohne Maus: Menü über `Alt`/`F10`, `F6`-Zyklus Titelleiste → Dokumentzeile → Arbeitsbereichszeile → Werkzeugoptionen → Werkzeugleiste → linkes Dock → Hauptfläche → rechtes Dock → unteres Dock → Statusleiste → Toasts; jedes Panel per `window.panel` erreichbar; Trennbalken per Pfeiltaste; keine Fokusfalle; Fokus immer sichtbar.
4. **U1:** Bei 1024 × 640 und 200 % sind aktives Dokument, Arbeitsbereich, Prüf-Badge und Exportieren erreichbar; überzählige Tabs unter „Mehr“; ungespeichertes Dokument wird im Namen gemeldet.
5. **Arbeitsbereiche:** Panel verschieben, App neu starten (gleicher Stand); Zurücksetzen; Speichern unter; Export und Import ergeben dieselbe Anordnung; unbekannte Panel-ID wird entfernt; Panel öffnen/schließen erzeugt keinen Verlaufseintrag (gesendete Anfragen enthalten kein `dispatch`).
6. **Fokusmodus:** blendet Docks aus und wieder ein; Anordnung danach gleich.
7. **Befehlspalette (U8):** Auftrag mit zwei Layouts, Suche „Bundsteg“ ergibt zwei Feld-Treffer mit Pfad; Wahl von Layout 2 sendet `update_view select` für Layout 2 und fokussiert das Feld; `Esc` gibt den Fokus zurück; angeheftete Befehle oben (`set_settings` mit `pinned_commands`); Parametermodus bei `pages.scale.percent`; „12“ findet Bogen 12; Reihenfolge bei gleicher Eingabe stabil.
8. **Keymaps:** Belegung ändern schreibt `keymap.json` und `settings.keymap`; Konflikt wird inline gemeldet; Export und Import in eine frische Konfiguration ergeben dieselbe Belegung; System-Kürzel nicht belegbar; `no_single_keys` nach `commands.md` 15.
9. **Live umschalten (7.11 Nr. 14):** Sprache, Thema, Skalierung und Einheiten mit offenem Auftrag wechseln; Auswahl und Verlauf danach unverändert; keine Anfrage außer `set_settings`.
10. **Farben (U11):** automatischer Test über alle Akzentfarben und Themen (ΔE00 und Kontraste nach `ui-vorschlaege.md` U11); Hoher Kontrast: Text ≥ 7 : 1, Kanten ≥ 4,5 : 1; Snapshots Koralle (Dunkel) und Smaragdgrün (Hell).
11. **Aufgaben (`export`):** Fortschritt, Ende mit Dateiliste und „In Ordner zeigen“, Abbrechen sendet `cancel_task`, Fehler mit „Erneut versuchen“ startet dieselbe `TaskSpec`; Live-Region meldet Beginn, Ende und Fehler je einmal.
12. **Toasts:** Fehler gescheiterter Aufgaben und Warnungen bleiben bis zum Schließen, Fehler gescheiterter Befehle verschwinden nach 8 s (`files.md` 14.1), andere nach 6 s; Toasts nehmen keinen Fokus.
13. **Zweites Fenster (7.11 Nr. 15):** mit echter Session: Auswahl im ersten Fenster erscheint im zweiten; Zoom bleibt je Fenster verschieden; Schließen des Dokuments schließt das zweite Fenster.
14. **Revisionen:** Eine verspätete Antwort mit kleinerer Revision ändert die Anzeige nicht.
15. **Schreibgeschützt (`read-only`):** Schloss im Tab, Felder nicht editierbar, Befehle mit `writable` ausgegraut mit Grund.
16. **Bedienhilfen:** Trennbalken mit Namen und Wert, Fensterknöpfe mit Namen, Statusleistenfelder mit Namen, Werkzeugleiste als Umschalter mit Zustand.
17. **Startzeit (M7-Aufgabe):** `--startup-report` liefert alle Phasen; die CI speichert die Werte je System. Ziele aus Abschnitt 1 auf dem Referenzrechner; das Scheitern bei Regression folgt mit den gespeicherten Vergleichswerten (STATUS, offener Punkt Performance-Budgets).
