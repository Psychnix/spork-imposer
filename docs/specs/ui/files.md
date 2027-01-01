# Spec: Dateien, Wiederherstellung, Erst-Start, Hilfe und Datenschutz

> M6b, geschrieben von Opus. Umsetzung in M11 (Sonnet). Grundlage: Plan 3.6, 4.9, 4.10, 7.1 Nr. 8, 7.10; ADR-0012, ADR-0014; Specs `session-rpc.md`, `ui/commands.md`, `ui/shell.md`. Gemeinsame Regeln: `README.md` Abschnitt 3. Anfragen, die der Session in M6b noch fehlen, stehen als Anforderung in Abschnitt 1.3 (A1–A8) und werden in M11 mit Spec-Abschnitt in `session-rpc.md` und Tests ergänzt; L3 und L4 stehen in `commands.md` Abschnitt 14.

## 1. Rahmen
### 1.1 Ordner
Die App bestimmt die Ordner mit der Crate `directories` (Qualifier `org`, Organisation `spork-imposer`, Anwendung `spork-imposer`) und nennt sie der Session beim Start.
| Name | Inhalt | Ort (Beispiel Linux) |
|---|---|---|
| `<config>` | `settings.json`, `keymap.json`, `workspaces/*.json` | `~/.config/spork-imposer/` |
| `<data>` | `library/` (Benutzer-Ebene), `recovery/`, `crash/`, `logs/`, `examples/`, `instance.json` | `~/.local/share/spork-imposer/` |
| `<cache>` | `tiles/` (Kachel-Cache), `analysis/` (Analyse-Cache der Session), `recent/` (Vorschaubilder zuletzt geöffneter Aufträge) | `~/.cache/spork-imposer/` |
- Die Einstellungsseite zeigt die drei Orte mit Größe und „Im Ordner zeigen“ (Abschnitt 10).
- Die App schreibt nur in diese Ordner und in Ziele, die der Benutzer gewählt hat. Auf Dateien des Auftrags greift sie nur über die Session zu (3.6 Sicherheit).

### 1.2 Was diese Spec festlegt
Öffnen, Speichern und Wiederherstellen von Aufträgen; Sperrdateien; Pakete; Verknüpfungen; Erst-Start und Tour; Hilfe; Diagnose und Fehlermeldung; Caches; Sichern der Einstellungen; Bibliotheksordner; Betriebssystem-Integration; Fehleranzeige.

### 1.3 Anforderungen an die Session (M11)
| Nr. | Arbeitsschritt | Eingabe | Erwartetes Ergebnis | Abnahmetest |
|---|---|---|---|---|
| A1 | Wiederherstellungsdatei schreiben | `write_recovery { doc }`; Ordner über `Session::with_recovery_dir(dir)` | `recovery_written { entry }`; schreibt `<entry>.spork` (wie beim Speichern, mit eingebetteten Presets) und `<entry>.json` (Abschnitt 3.4) atomar; ändert Dokument, Revision und Verlauf nicht. Nach erfolgreichem `save`, `save_as` und `close` löscht die Session den Eintrag des Dokuments selbst | Abschnitt 16 Nr. 3 |
| A2 | Wiederherstellbares auflisten und öffnen | `list_recovery`, `open_recovery { entry }`, `discard_recovery { entry }` | `recovery { items }` mit den Metadaten; `open_recovery` öffnet den Inhalt als Dokument mit dem Pfad der ursprünglichen Datei (falls vorhanden), ungespeichert, leerem Verlauf; Sperre wie bei `open` (bei `locked`: Dokument ohne Pfad). `discard_recovery` löscht beide Dateien | Nr. 3, 4 |
| A3 | Einstellungen ergänzen | Felder `autosave_seconds` (Standard 60, 0 = aus, sonst 15–3600), `cache_max_age_days` (30, 0 = ohne Frist), `team_libraries` (Liste `{ path, read_only }`), `reload_changed_sources` (aus), `first_run_done` (aus) | wie die übrigen Felder in `session-rpc.md` Abschnitt 10; `disk_cache_mb = 0` bedeutet „Disk-Cache aus“; beim Start löscht die Session Analysen, die seit `cache_max_age_days` nicht gelesen wurden | Nr. 11, 14 |
| A4 | Bibliothek neu laden | `set_settings` mit geänderten `team_libraries`; `reload_library` | Session lädt die Bibliothek mit den neuen Ordnern, sendet `library_changed`, rechnet offene Dokumente neu (`session-rpc.md` 9); `library_problems { items }` nennt Dateien, die sich nicht laden ließen (Datei, Grund) | Nr. 15 |
| A5 | Assets ein- und ausführen | `import_asset { file, layer }`, `export_asset { reference, file }` | Import prüft die Datei wie beim Laden der Bibliothek und speichert sie in der Ebene (`asset_saved`); Export schreibt das Asset als JSON. Vorlagen (`.spork-template`) eingeschlossen | Nr. 15, 16 |
| A6 | Fehlende Quellen suchen | `find_sources { doc, dir }` | `source_candidates { items: [{ source, path, match }] }` für fehlende und geänderte Quellen; `match` = `same_hash` (gleiche Größe und SHA-256) vor `same_name`; Suche bis Tiefe 3, höchstens 10.000 Dateien, Dateien gleicher Größe werden gehasht | Nr. 7 |
| A7 | Mehrere Quellen neu verknüpfen | Aufgabe `relink_sources { doc, items: [{ source, file }] }` | wie `replace_source` je Eintrag, aber ein Verlaufsschritt „n Quellen neu verknüpft“ (`history-relink-sources`) | Nr. 7 |
| A8 | Gleichnamige Datei im Auftragsordner | `check_sources` | fehlt die Datei relativ und absolut, prüft die Session `<Auftragsordner>/<Dateiname>`; stimmt dort die SHA-256, setzt sie im Schritt „Verknüpfungen geprüft“ zusätzlich `/path_abs` und `/path_rel` und meldet `ok` (Reihenfolge nach 4.10: relativ, absolut, gleicher Name im Auftragsordner, dann Dialog) | Nr. 6 |

## 2. Öffnen, Neu, Zuletzt geöffnet
### 2.1 Öffnen
- `file.open`, `file.open_recent`, Ablegen einer `.spork`- oder `.sporkpack`-Datei auf das Fenster und Übergabe durch das System (Abschnitt 13) laufen gleich:
  1. Ist die Datei schon offen (gleicher kanonischer Pfad in `list_documents`), wechselt die App nur zum Tab.
  2. `open { path, read_only: false, take_over_lock: false }`.
  3. Erfolg: neues Dokument-Tab, Arbeitsbereich-Zustand aus `workspace-state/<job-id>.json` (`session-rpc.md` 7.1), dann `check_sources` (Abschnitt 6), Eintrag in `settings.recent_files` (2.3).
  4. Fehler `locked` → Abschnitt 4. `load-failed` → Fehlerseite im Tab (Abschnitt 14) mit der technischen Meldung (Zeile und Spalte, falls bekannt) und „Erneut versuchen“, „Tab schließen“. `io` → Toast.
- **Migration:** War die Datei in einem älteren Format (`migrated_from`), zeigt eine Hinweisleiste „Datei im Format <n> geöffnet. Beim Speichern wird sie im aktuellen Format geschrieben.“ (`ui-file-migrated`). Das Dokument gilt als ungespeichert.
- **Strukturprüfung:** Meldungen aus `open` erscheinen im Prüfungen-Panel; sie verhindern das Öffnen nicht.

### 2.2 Neu
- `file.new` nach `commands.md` 3. Neue Dokumente heißen nach `ui-untitled` mit laufender Nummer („Unbenannt 2“).
- Ablegen von PDF- oder Bilddateien auf das Fenster: mit aktivem Dokument `add_sources` in dieses (Quellen-Panel, `panels-core.md` 2); ohne Dokument `file.new` und dann `add_sources`, Schnellstart offen (7.8).

### 2.3 Zuletzt geöffnet
- **Liste:** `settings.recent_files`, höchstens 20 kanonische Pfade, neueste zuerst. Die App setzt sie nach jedem erfolgreichen `open`, `save_as` und `open_recovery` mit Pfad (vorne einfügen, Dubletten entfernen, kürzen) und sendet `set_settings`.
- **Anzeige** (Untermenü und Arbeitsbereich Start, `panels-core.md` 12.1): Name, Ordner (gekürzt in der Mitte), Änderungszeit der Datei, Vorschaubild. Fehlt die Datei: ausgegraut mit „nicht gefunden“ und Aktion „Aus der Liste entfernen“.
- **Vorschaubild:**
  - Entsteht in der App nach jedem `document_saved` und beim Schließen eines gespeicherten Dokuments: erster Bogen des ersten Layouts, Vorderseite, mit den Kacheln der niedrigsten Stufe (128 px) im Canvas-Renderer gezeichnet, höchstens 320 × 200 px, PNG.
  - Ort: `<cache>/recent/<blake3(kanonischer Pfad), 16 Hex-Zeichen>.png`. Es liegt im Cache, nicht im Auftrag, damit die Auftragsdatei unverändert bleibt.
  - Fehlt es (neuer Rechner, Cache geleert), steht das Pictogramm des Generators da. „Cache leeren“ löscht die Bilder; die Frist aus `cache_max_age_days` gilt auch für sie.
- „Liste leeren“ am Ende des Untermenüs leert `recent_files` und die Vorschaubilder.

## 3. Speichern, Autosave, Wiederherstellung
### 3.1 Speichern
| Fall | Ablauf |
|---|---|
| `file.save` mit Pfad | `save { doc, force: false }` → Antwort `saved { path, issues }`; `issues` (Presets, die sich nicht einbetten ließen) als Toast mit Link zum Prüfungen-Panel |
| ohne Pfad (`no-path`) | wie `file.save_as` |
| `read-only` | Hinweisleiste „Schreibgeschützt geöffnet“ mit „Speichern unter…“ |
| `changed-on-disk` | Hinweisleiste im Dokument: „Die Datei wurde außerhalb dieses Fensters geändert.“ Aktionen: „Speichern unter…“, „Überschreiben“ (modale Bestätigung, weil fremde Änderungen verloren gehen; danach `save { force: true }`), „Abbrechen“ |
| `file.save_as` | Systemdialog, Vorschlag `<Auftragsname>.spork` im Ordner der bisherigen Datei → `save_as { doc, path }`; `locked` am Ziel → Toast „Die Zieldatei ist bei <user> auf <host> geöffnet.“ |
- Gespeichert wird atomar (temporäre Datei, dann umbenennen; die Session tut das). Der Punkt ● im Dokument-Tab zeigt ungespeicherte Änderungen (`is_dirty`).
- **Schließen mit ungespeicherten Änderungen:** modale Rückfrage nach `commands.md` `file.close` (eine der drei Ausnahmen aus 7.1 Nr. 8). Beim Beenden eine Rückfrage für alle Dokumente mit Liste und Häkchen je Dokument.

### 3.2 Autosave
- Die App sendet `write_recovery { doc }` (A1) für jedes Dokument, wenn alle Bedingungen gelten:
  - `settings.autosave_seconds` > 0 und seit dem letzten Schreiben dieses Dokuments mindestens so viele Sekunden vergangen;
  - das Dokument ist ungespeichert und seine Revision ist eine andere als beim letzten Schreiben;
  - keine Transaktion ist offen (eine Geste wird nicht mitten im Ziehen gesichert; das Schreiben folgt nach `commit_tx` oder `cancel_tx`).
- Autosave schreibt nie in die Auftragsdatei des Benutzers, nur in `<data>/recovery/`.
- Der Takt läuft in der App (Systemzeit ist hier erlaubt, ADR-0016 gilt für Modell und Engine). Ein Fehler beim Schreiben erscheint einmal je Dokument als Toast und wird beim nächsten Takt erneut versucht.

### 3.3 Absturz
- **Panic-Hook** (App-Hauptprogramm, vor dem Fenster gesetzt): schreibt `<data>/crash/crash-<unix-sekunden>-<pid>.txt` mit Programmversion, Commit, Betriebssystem und Version, Name des Threads, Panic-Meldung und Backtrace (`std::backtrace::Backtrace::force_capture`), leert die Log-Puffer und beendet das Programm wie ohne Hook. Die Datei enthält keine Umgebungsvariablen und keine Programmargumente.
- **Laufmarke:** Beim Start schreibt die App `<data>/instance.json` (`pid`, `host`, Startzeit, Version) und löscht sie beim regulären Beenden. Findet sie beim Start eine Marke, deren Prozess auf diesem Rechner nicht mehr läuft, endete der letzte Lauf unerwartet.
- Abstürze von Workern behandelt die Session (`worker-crashed`, `session-rpc.md` 8.3); sie beenden die App nicht.

### 3.4 Wiederherstellung beim Start
- Einträge in `<data>/recovery/`: je Dokument `<entry>.spork` und `<entry>.json` mit `job_id`, `name`, `path` (ursprüngliche Datei oder `null`), `revision`, `written` (Unix-Sekunden), `pid`, `host`, `app_version`. `<entry>` = Job-ID, bei einer zweiten offenen Kopie desselben Auftrags mit `-2`, `-3` … (`session-rpc.md` 10a); ein neuer Eintrag desselben Dokuments ersetzt den alten.
- Beim Start ruft die App `list_recovery` (A2). Einträge eines anderen Rechners oder eines laufenden Prozesses werden nicht angeboten. Einträge älter als 30 Tage löscht die App beim Start ohne Rückfrage.
- **Anzeige (nicht modal):** Karte „Wiederherstellung“ oben im Arbeitsbereich Start, auch wenn Dateien beim Start übergeben wurden.
  - Zweck: nach einem Absturz ungesicherte Änderungen zurückholen.
  - Daten: `list_recovery`; nach unerwartetem Ende zusätzlich der Satz „Spork Imposer wurde unerwartet beendet.“ mit „Diagnosepaket erstellen…“ (Abschnitt 9.1).
  - Aufbau: je Eintrag Name, ursprünglicher Pfad (oder „nie gespeichert“), Zeit des letzten Sicherns, Vergleich „neuer als die gespeicherte Datei“ bzw. „die gespeicherte Datei ist neuer“ (Änderungszeit der Datei gegen `written`).
  - Aktionen: „Wiederherstellen“ (`open_recovery`, Dokument ungespeichert; die ursprüngliche Datei bleibt unberührt, bis der Benutzer speichert), „Verwerfen“ (modale Bestätigung, destruktiv; dann `discard_recovery`), „Alle wiederherstellen“, „Alle verwerfen“.
  - Zustände: keine Einträge → Karte fehlt. Wiederherstellen scheitert (`load-failed`) → Fehlerzeile im Eintrag, „Verwerfen“ bleibt.
  - Tastatur: Karte in der `F6`-Reihenfolge zuerst; Pfeiltasten wechseln Einträge.
  - Barrierefreiheit: Rolle „Region“ mit Namen „Wiederherstellung“, Einträge als Liste.

## 4. Sperrdatei
- Die Session legt beim Öffnen `.<name>.lock` neben die Auftragsdatei (`JobLock`, Inhalt `LockInfo { user, host, pid, since }` und ein Token). Sie entfernt sie beim Schließen, außer jemand hat sie übernommen.
- **Fehler `locked`:** Statt des Dokuments öffnet ein Tab „<Dateiname> – gesperrt“ mit einer Seite (nicht modal):
  - Daten: `RpcError.holder` (kann fehlen, wenn die Sperrdatei unlesbar ist).
  - Aufbau: „Dieser Auftrag ist bei <user> auf <host> seit <Zeit> geöffnet.“; ohne `holder`: „Der Auftrag ist gesperrt; die Sperrdatei ist nicht lesbar.“ Ist `host` dieser Rechner und läuft `pid` nicht mehr: „Die Sperre stammt von einem beendeten Programm auf diesem Rechner.“, dann ist „Sperre übernehmen“ die Hauptschaltfläche.
  - Aktionen:
    - „Schreibgeschützt öffnen“ → `open { path, read_only: true }`; im Dokument die Hinweisleiste „Schreibgeschützt geöffnet – bei <user> auf <host> in Bearbeitung“ mit „Speichern unter…“ (legt eine Kopie mit eigener Sperre an).
    - „Sperre übernehmen“ → modale Bestätigung (destruktiv: „Wenn <user> den Auftrag noch bearbeitet, gehen dessen Änderungen beim nächsten Speichern verloren.“), dann `open { path, take_over_lock: true }`.
    - „Abbrechen“ schließt den Tab.
  - Tastatur: Fokus auf „Schreibgeschützt öffnen“; `Esc` = Abbrechen.
- Ob ein Prozess läuft, prüft die App mit einer Funktion des Systems (`app/src/platform/process.rs`, Windows `OpenProcess`, sonst `kill(pid, 0)`); im Zweifel gilt er als laufend.
- Schreibgeschützte Dokumente: Regeln aus `README.md` 3.2; `file.save` ist aus, `file.save_as` an.

## 5. Paket (`.sporkpack`)
### 5.1 Format (4.10)
ZIP-Datei (ZIP64 ab 4 GiB) mit:
| Eintrag | Inhalt |
|---|---|
| `manifest.json` | `{ "format": "sporkpack", "version": 1, "app": "<version>", "job": "job.spork", "files": [{ "path", "sha256", "size", "role", "ref" }] }`; `role` = `source`, `data`, `mark`, `library`; `ref` = Quellen-ID, `data` oder Pointer der Marke |
| `job.spork` | der Auftrag mit eingebetteten Presets; `path_rel` jeder Quelle, der Datenquelle und jeder Bild- und PDF-Marke zeigt auf die Datei im Paket |
| `sources/` | Quelldateien unter ihrem Dateinamen; gleiche Namen bekommen `-2`, `-3` … vor der Endung |
| `data/` | Datenquelle, falls vorhanden |
| `marks/` | Dateien von Bild- und PDF-Marken (`Image.path`, `PdfMark.source`) |
| `library/` | JSON der benutzten Presets (dieselben wie die eingebetteten), damit der Empfänger sie in seine Bibliothek übernehmen kann |
- Reihenfolge der Einträge: `manifest.json`, `job.spork`, dann alle anderen nach Pfad sortiert. Zeitstempel aller Einträge 1980-01-01 00:00. So ergibt derselbe Stand dieselben Bytes.
- JSON-Dateien komprimiert (Deflate), PDFs und Bilder gespeichert (bereits komprimiert).

### 5.2 Erstellen (`file.pack`, L3)
- Systemdialog „Speichern“ mit Vorschlag `<Auftragsname>.sporkpack` → Aufgabe `pack { doc, file, allow_missing: false }`.
- Gepackt wird der Stand des offenen Dokuments, auch ungespeicherte Änderungen; das Dokument bleibt unverändert.
- Fehlen Dateien, scheitert die Aufgabe mit `source-missing` und der Liste. Das Aufgaben-Center zeigt sie mit „Ohne fehlende Dateien packen“ (startet mit `allow_missing: true`; das Manifest führt sie mit `"missing": true`).
- Fortschritt `task-step-pack` (Bytes); Abbrechen hinterlässt keine Datei (temporäre Datei, dann umbenennen).

### 5.3 Öffnen
- `open { path, unpack_to? }` mit einer `.sporkpack`-Datei. Ziel ohne `unpack_to`: Ordner `<Paketname>` neben dem Paket, existiert er und ist nicht leer: `<Paketname> (2)` usw. Ist der Ort nicht beschreibbar (Fehler `io`), fragt die App mit dem Ordnerdialog und wiederholt mit `unpack_to`.
- Die Session entpackt in `<ziel>.part`, prüft alles und benennt erst dann in `<ziel>` um; dann öffnet sie `job.spork` wie eine normale Datei (mit Sperre). Der Tab zeigt danach den entpackten Auftrag; das Paket bleibt unverändert.
- **Schutz beim Entpacken** (das ganze Paket wird vor dem ersten Schreiben geprüft und mit `pack-invalid` abgelehnt, wenn ein Punkt verletzt ist):
  - Eintragsnamen: UTF-8, relativ, nur `/` als Trenner, keine Komponente `..` oder `.`, kein führender `/`, kein Laufwerksbuchstabe, kein `\`, kein NUL, keine reservierten Windows-Namen (`CON`, `NUL`, `COM1` …), Komponente höchstens 255 Byte.
  - Keine symbolischen Links und keine Geräte (Unix-Modus im Eintrag).
  - Nach dem Zusammensetzen liegt jeder Zielpfad im kanonisierten Zielordner.
  - Nur Einträge, die das Manifest nennt, werden entpackt; andere werden mit Warnung übergangen.
  - Höchstens 100.000 Einträge; gezählt werden die tatsächlich entpackten Bytes; ein Eintrag mit mehr als dem 1.000-fachen seiner komprimierten Größe bricht ab.
  - Jede Datei wird gegen `sha256` und `size` im Manifest geprüft; eine Abweichung bricht ab, `<ziel>.part` wird gelöscht.
- Die Presets aus `library/` übernimmt die App nicht von selbst. Eine Hinweisleiste „Das Paket enthält n Presets“ bietet „In meine Bibliothek übernehmen“ (je Asset `import_asset` in die Benutzer-Ebene, A5; bei gleicher ID: überspringen, ersetzen mit Bestätigung, oder als Kopie mit neuer ID).

## 6. Verknüpfungen
### 6.1 Prüfen
- Die App ruft `check_sources { doc }` beim Öffnen, bei `file.check_links` und wenn ein Fenster den Fokus bekommt (je Dokument höchstens alle 5 s). Eine Dateibeobachtung im Hintergrund gibt es nicht (`session-rpc.md` 3).
- Reihenfolge der Suche: relativ zur Auftragsdatei, absolut, gleicher Dateiname im Auftragsordner (A8), sonst bleibt `missing`.
- Die Status (`ok`, `missing`, `changed`) zeigt das Quellen-Panel (`panels-core.md` 2). Diese Spec legt die Abläufe fest.

### 6.2 Fehlende Quellen
- Hinweisleiste im Dokument: „n Quellen fehlen“ mit „Neu verknüpfen…“ (bei einer Quelle) und „Ordner durchsuchen…“.
- **Neu verknüpfen** (eine Quelle, `file.replace_source` oder Aktion im Quellen-Panel): Systemdialog mit dem bisherigen Dateinamen vorbelegt → `start_task replace_source`. Nach dem Abschluss vergleicht die App mit den alten Werten aus dem Ausschnitt `sources`:
  - Andere Prüfsumme: Warnung „Die Datei unterscheidet sich vom Original.“ mit beiden Seitenzahlen.
  - Andere Seitenzahl: Entscheidungsleiste im Quellen-Panel (nicht modal) „Neue Datei hat <n> statt <m> Seiten“:
    - mehr Seiten: „Seiten anhängen“ → `add_pages` mit den neuen Seiten hinter der letzten Seite dieser Quelle, in deren Teil;
    - weniger Seiten: „Fehlende Seiten zu Leerseiten machen“ (`set_property` Seite `/kind` = `blank`) oder „Fehlende Seiten entfernen“ (`remove_pages`);
    - „So lassen“: die Engine meldet die fehlenden Seiten.
    Jede Wahl ist eine Transaktion `history-source-pages`.
- **Ordner durchsuchen:** Ordnerdialog → `find_sources { doc, dir }` (A6) → Liste der Treffer je Quelle (Treffer mit gleicher Prüfsumme vorausgewählt, gleiche Namen nicht) → „Verknüpfen“ startet `relink_sources` (A7) mit den gewählten. Quellen ohne Treffer bleiben in der Hinweisleiste.

### 6.3 Geänderte Quellen
- Hinweisleiste „Quelle <Name> wurde geändert“ mit „Neu laden“ (`replace_source` mit derselben Datei, dann Seitenvergleich wie 6.2) und „Ignorieren“ (bis zur nächsten Änderung der Datei).
- Mit `settings.reload_changed_sources` startet die App „Neu laden“ selbst und zeigt einen Toast; eine Entscheidung über die Seitenzahl bleibt dem Benutzer.

## 7. Erst-Start und Tour
### 7.1 Erst-Start
- Erscheint, solange `settings.first_run_done` aus ist (A3), als Seite im Hauptfenster anstelle des Arbeitsbereichs Start. Nicht modal: Menü, Befehlspalette und `file.open` bleiben bedienbar; eine übergebene Datei öffnet sich daneben.
- Aufbau (eine Spalte, jede Wahl wirkt sofort über `set_settings`, 7.1 Nr. 14):
  1. Sprache (Deutsch, English; vorbelegt mit der Systemsprache).
  2. Einheiten (mm, cm, in, pt).
  3. Thema (Dunkel, Hell, System, Hoher Kontrast) mit Vorschau.
  4. Tastenkürzel: „Standard“, „Ohne Einzeltasten“, „Datei importieren…“ (`shell.md` 8).
  5. Standard-Presse und Standard-Papier aus `list_assets` (Favoriten zuerst), je mit „Später wählen“.
  6. Update-Prüfung: Kontrollkästchen „Beim Start nach Updates suchen“, **aus** vorbelegt (ADR-0012), mit Satz, welche Adresse gefragt wird und was gesendet wird (nur die Programmversion).
- Aktionen: „Beispielauftrag öffnen“ (7.3), „Tour starten“ (7.2), „Los geht’s“. Jede setzt `first_run_done`.
- Tastatur: Fokus auf Sprache; `Strg+Eingabe` = „Los geht’s“.
- Abnahme: Abschnitt 16 Nr. 9.

### 7.2 Tour
- Fünf Schritte als Hinweisblasen an Bedienelementen, nicht modal; die markierten Elemente bleiben bedienbar:
  1. Arbeitsbereiche-Zeile: „Jede Aufgabe hat ihren Arbeitsbereich.“
  2. Quellen bzw. leerer Canvas: „PDF hier ablegen.“
  3. Inspector mit Herkunftssymbolen: „Hier steht jeder Wert und woher er kommt.“
  4. Prüfungen-Schaltfläche in der Titelleiste: „Prüfmeldungen führen zur Stelle.“
  5. Befehlspalette und „Exportieren“: „Jeder Befehl ist mit `Strg+K` zu finden.“
- Bedienung: „Weiter“, „Zurück“, „Beenden“; `Esc` beendet; die Schritte stehen in einer Live-Region (Bildschirmleser lesen sie vor).
- Ist kein Auftrag offen, öffnet die Tour den Beispielauftrag „Broschüre A5“.
- Später über `help.tour`.

### 7.3 Beispielaufträge
- Liegen mit der Installation in `<resources>/examples/<name>/` (Auftrag und Quell-PDFs aus `cargo xtask gen-fixtures`, keine Fremddateien). Mindestens: Broschüre A5 Rückstich, Visitenkarten, Falzflyer.
- Öffnen kopiert den Ordner nach `<data>/examples/<name>/` (vorhanden: überschreiben nur nach Bestätigung, sonst öffnen) und öffnet die Kopie; das Installationsverzeichnis bleibt unverändert.

## 8. Hilfe
- **Handbuch:** Quellen in `docs/user/<lang>/` (mdBook, Inhalt in M13). Gebaut nach `target/help/<lang>/`, ausgeliefert unter `<resources>/help/<lang>/`. Geöffnet im Browser des Systems als `file://`-Adresse; es gibt keine eingebettete Web-Engine und keinen Netzzugriff (3.6).
- **Hilfe-Anker:** Jedes Panel, jede Inspector-Sektion und jedes Feld hat eine `help_id` (`panel.<name>`, `section.<entity>.<name>`, `field.<entity>.<pointer>`). `app/src/help/anchors.rs` bildet sie auf `<seite>.html#<anker>` ab.
  - `F1` (`help.context`) nimmt die `help_id` des fokussierten Elements, sonst des Panels unter dem Fokus, sonst die Startseite.
  - Fehlt der Anker, gilt die Seite des Panels; fehlt die Seite, die Startseite. Das Handbuch der Sprache aus `settings.language`, ersatzweise Englisch.
  - Das „?“ an Sektionsköpfen ruft dasselbe.
- **M11** baut den Mechanismus mit einer Platzhalterseite je Panel; M13 schreibt die Inhalte. Test `every_help_id_resolves` (ab M13 Pflicht): jede `help_id` führt zu einer vorhandenen Datei und einem vorhandenen Anker.
- Fehlt das Handbuch (Entwicklungsbau): Toast „Handbuch nicht installiert“.

### 8.1 Festlegungen der Umsetzung (M11d)
- **Ressourcenordner `<resources>`:** Die App sucht ihn in dieser Reihenfolge: Umgebungsvariable `SPORK_RESOURCES` (nur für Tests und Entwickler; der Wert wird nicht geloggt), `resources/` neben der ausführbaren Datei, unter macOS `../Resources/` im Bundle, im Entwicklungsbau (`debug_assertions`) der Ordner `resources/` des Repositorys. Fehlt ein Unterordner, gilt der Teil als nicht installiert (Toast `ui-help-missing` bzw. `ui-examples-missing`).
- **Beispielaufträge:** Die Aufträge liegen im Repository unter `resources/examples/<name>/job.spork` mit Quellen als `sources/<datei>.pdf` (relativer Pfad, kein absoluter). Die Quell-PDFs sind nicht eingecheckt: `cargo xtask gen-examples --out <ordner>` schreibt jeden Beispielordner vollständig (Auftrag und PDFs aus demselben Generator wie `gen-fixtures`, bytegleich auf allen Systemen). Das Testpaket ruft `gen-examples` und legt das Ergebnis unter `resources/examples/` ab. Namen: `brochure-a5` (16 Seiten A5 mit 3 mm Anschnitt, Rückstich), `business-cards` (Visitenkarte, Nutzen in Reihe), `folded-flyer` (6 Seiten Wickelfalz). Anzeigenamen kommen aus Fluent (`ui-example-<name>`).
- **Kopieren:** Öffnen kopiert `<resources>/examples/<name>/` nach `<data>/examples/<name>/`. Gibt es den Zielordner schon, fragt die App „Beispiel zurücksetzen?“ mit „Zurücksetzen“ (Ordner ersetzen) und „Vorhandenes öffnen“; Abbrechen tut nichts. Hat der Auftrag der Kopie eine Sperrdatei (anderswo geöffnet), ersetzt „Zurücksetzen“ nichts und zeigt den Toast `ui-examples-open-elsewhere`; „Vorhandenes öffnen“ läuft über die übliche Sperrprüfung.
- **Hilfeseiten:** Bis M13 liegen eingecheckte Platzhalterseiten unter `resources/help/<lang>/` (`de`, `en`): `index.html` und `panel-<name>.html` je Panel aus der Panel-Registry, jede mit dem Panelnamen, dem Satz „Inhalt folgt mit dem Handbuch.“ (`en`: „Content follows with the manual.“) und je Sektion und Feld des Panels, die `anchors.rs` kennt, einem leeren Element mit `id="<anker>"`. `cargo xtask gen-help` schreibt sie aus `app/src/help/anchors.rs`; der Test `help_pages_match_anchors` vergleicht die eingecheckten Seiten mit der Ausgabe. Der Test `every_help_id_resolves` gilt in M11 nur für Panels: jedes Panel führt zu einer vorhandenen Seite.
- **Öffnen im Browser:** über eine Schnittstelle `Opener` (Standard: `open` unter macOS, `xdg-open` unter Linux, `explorer` unter Windows; im Test ein Aufzeichner). Die Adresse ist `file://<pfad>#<anker>` mit prozentkodiertem Pfad.
- **Vorschaubild zuletzt geöffnet:** Die App zeichnet es ohne Fenster aus dem Ausschnitt `sheet` (erster Bogen, Vorderseite) und den Kacheln der niedrigsten Stufe aus dem Kachel-Cache: weißes Papier, Nutzenrahmen, darin die Seitenkacheln; fehlende Kacheln bleiben hellgrau. Kodierung PNG mit der Crate `png`, wenn sie schon im Abhängigkeitsbaum ist, sonst mit `image` ohne Zusatzfunktionen. Schreiben atomar (`.part`, dann Umbenennen).
- **Analyse der Beispielquellen:** Eine frische Kopie wurde auf diesem Rechner nie analysiert. Nach dem Öffnen eines Auftrags unter `<data>/examples/` startet die App deshalb die Aufgabe `analyze_sources` (session-rpc 8); sie ändert den Auftrag nicht. Für andere Aufträge ohne Analyse im Cache gilt das noch nicht.
- **Wickelfalz-Beispiel:** Die Quelle von `folded-flyer` sind zwei Seiten im offenen Format 297 × 210 mm (Vorder- und Rückseite, je drei Seiten des Falzblatts).
- **Offene Kopie:** Ist der Auftrag der Kopie schon geöffnet, zeigt die App seinen Reiter und fragt nicht. Die Tour öffnet eine vorhandene Kopie, ohne zu fragen.
- **Erst-Start:** Die Seite steht im Arbeitsbereich Start des Hauptfensters; ein Lauf mit `--startup-report` zeigt sie nicht. Solange keine Update-Prüfung gebaut ist, nennt der Satz nur, was gesendet wird (die Programmversion); die Adresse folgt mit der Prüfung.
- **F1:** Sprache der Seiten ist die Sprache der Oberfläche (sie folgt `settings.language`, außer `--lang` gibt eine andere vor). Die „?“-Schaltflächen an den Sektionsköpfen des Inspektors fehlen noch.
- **Zuletzt geöffnet:** Ohne Vorschaubild zeigt die Karte ein neutrales Auftragssymbol (der Generator einer geschlossenen Datei ist nicht bekannt). Vorschaubilder verfallen nach `cache_max_age_days` ab dem Schreiben. Hat die Analyse einer Quelle noch nicht stattgefunden, bleiben ihre Seiten hellgrau.

## 9. Diagnose und Fehlermeldung
### 9.1 Diagnosepaket (`help.diagnostics`)
- Zweck: Fehlerberichte mit Logs und Systemangaben, ohne Kundendaten.
- **Inhalt** (ZIP):
  - `system.json`: Programmversion und Commit, Betriebssystem und Version, Architektur, CPU-Kerne, Arbeitsspeicher, Grafikadapter und Backend (aus `wgpu`), Bildschirm-Skalierungen, Sprache der Oberfläche, Versionen der Worker, Ergebnis des Worker-Selbsttests (startet, antwortet).
  - `settings.json` ohne `recent_files`; Pfade der Team-Ordner ersetzt durch `<team 1>`, `<team 2>` ….
  - `logs/`: eigene Logdateien der letzten 7 Tage.
  - `crash/`: Crash-Dateien der letzten 30 Tage.
- **Nie enthalten:** Auftragsdateien, Quelldateien, Datenquellen und Datensätze, Kacheln und Vorschaubilder, Wiederherstellungsdateien, Bibliotheks-Assets, Umgebungsvariablen, Zugangsdaten und Passwörter (auch keine `SecretRef`-Werte), Programmargumente.
- **Schwärzen:** In Logs und Crash-Dateien ersetzt die App Pfade durch `<datei-n>.<endung>` bzw. `<ordner-n>` (gleicher Pfad, gleiche Nummer) und Benutzer- und Rechnernamen durch `<user>` und `<host>`.
- **Prüfseite** im rechten Dock (nicht modal): Liste der Dateien mit Größe und Kontrollkästchen, Textvorschau jeder Datei; erst „Speichern unter…“ (Systemdialog, Vorschlag `spork-diagnose-<datum>.zip`) schreibt das Paket. Es wird nie von selbst versendet.
- **Logs:** Die Log-Schicht (`tracing`) schreibt nie Umgebungsvariablen, Zugangsdaten oder Inhalte von Datensätzen; Pfade dürfen in den lokalen Logs stehen (sie werden im Paket geschwärzt). Rotation: täglich, 7 Dateien.

### 9.2 Fehler melden (`help.report_bug`)
- Seite im rechten Dock: Feld „Was ist passiert?“, vorausgefüllte Angaben (Version, Commit, Betriebssystem, Sprache, Grafik-Backend) zum Ansehen und Ändern, Hinweis „Hängen Sie bei Bedarf ein Diagnosepaket an.“
- „Im Browser öffnen“ öffnet die Issue-Seite des Projekts (Adresse als Konstante beim Bau, `SPORK_ISSUES_URL`) mit Titel und Text als URL-Parameter, höchstens 6.000 Zeichen. Nichts wird ohne diesen Klick gesendet; die App sendet selbst nichts, der Browser öffnet die Seite.
- Vor dem Öffnen prüft die App den Text: keine Pfade (geschwärzt wie 9.1), keine Zeichenfolgen, die wie Schlüssel aussehen (lange Base64- oder Hex-Folgen werden durch `<entfernt>` ersetzt und markiert).

### 9.3 Festlegungen der Umsetzung (M11e2)
- **Ort:** Diagnosepaket und Fehlermeldung baut allein die App (Modul `app/src/diagnostics/`); die Session bekommt keine neuen Anfragen. Das ZIP schreibt die Workspace-Abhängigkeit `zip`.
- **Seiten:** zwei neue Panels im rechten Dock, `diagnostics` („Diagnosepaket“) und `report_bug` („Fehler melden“). `help.diagnostics` und `help.report_bug` öffnen sie. Beide sind nicht modal und lassen sich wie andere Panels schließen.
- **`system.json`:**
  - Version und Commit (`SPORK_COMMIT` beim Bau), Betriebssystem und Version, Architektur, CPU-Kerne (`std::thread::available_parallelism`), Sprache der Oberfläche.
  - Grafikadapter und Backend aus dem `wgpu`-Zustand von eframe, sonst `"unbekannt"`.
  - Skalierung je offenem Fenster (`pixels_per_point`).
  - Render-Worker: gefunden ja/nein, Version und Ergebnis aus dem Start (Startbericht, Phase Render-Worker).
  - Arbeitsspeicher steht nur drin, wenn er ohne neue Abhängigkeit lesbar ist, sonst `null`. Es werden keine Umgebungsvariablen gelesen und keine Programmargumente übernommen.
- **`settings.json`:** die Einstellungen der Session (`get_settings`) ohne `recent_files`. Die Pfade der Team-Ordner werden zu `<team 1>`, `<team 2>` … in ihrer Reihenfolge.
- **Logs und Crash-Dateien:**
  - `<data>/logs/spork-app.*.log`, deren Datum im Namen höchstens 7 Tage zurückliegt;
  - `<data>/crash/crash-*.txt`, deren Zeit im Namen höchstens 30 Tage zurückliegt.
  - Jede Datei wird vor dem Packen geschwärzt.
- **Schwärzen** (`redact.rs`, reine Funktion, auch für 9.2):
  - Die Regel für schlüsselähnliche Folgen (siehe „Fehler melden“) gilt auch für Paketdateien; damit verschwinden auch Prüfsummen und UUIDs. Folgen mit `/` ohne Großbuchstaben zählen je Abschnitt, damit relative Quellpfade in Backtraces lesbar bleiben.
  - Im Zweifel wird mehr entfernt: Ein Pfad mit Leerzeichen wird bis zu dem Teil genommen, der wie sein Rest aussieht.
  - Absolute Pfade werden zu `<datei-n>.<endung>`, ohne Endung zu `<ordner-n>`. Gemeint sind Unix-Pfade ab `/` mit mindestens einem weiteren Segment, Windows-Pfade `X:\…` und `X:/…` sowie UNC-Pfade `\\server\…`. Derselbe Pfad bekommt im ganzen Paket dieselbe Nummer.
  - Der Benutzername und der Rechnername der Session (`Identity`) werden zu `<user>` und `<host>`. Das gilt für ganze Wörter und unabhängig von Groß- und Kleinschreibung, sobald der Name mindestens 2 Zeichen hat.
  - **Grenze:** Geschwärzt wird nur, was hier steht. Ein bloßer Dateiname oder ein relativer Pfad in einer Logzeile (etwa `kunde.pdf` ohne Ordner) bleibt stehen. Deshalb schreiben die Logs nie Inhalte von Datensätzen (9.1), und die Prüfseite zeigt jede Datei vor dem Speichern.
- **Prüfseite:**
  - Je Datei eine Zeile mit Kontrollkästchen (vorgewählt), Name und Größe nach dem Schwärzen; ein Klick zeigt die Textvorschau, höchstens 64 KB, darunter der Hinweis „gekürzt“.
  - `system.json` und `settings.json` lassen sich abwählen, sind aber vorgewählt.
  - „Speichern unter…“ öffnet den Systemdialog mit dem Vorschlag `spork-diagnose-<JJJJ-MM-TT>.zip` (Datum der Uhr der App) und schreibt nur die gewählten Dateien.
  - Danach erscheint ein Toast mit „Im Ordner zeigen“.
  - Das Paket entsteht neu, wenn die Seite geöffnet wird und auf „Aktualisieren“. Was sich nicht lesen lässt, steht mit Grund in der Liste und ist abgewählt.
- **Fehler melden:**
  - Die Adresse kommt aus `option_env!("SPORK_ISSUES_URL")`, sonst aus der Projektadresse `https://github.com/Psychnix/spork-imposer/issues/new`. Die Parameter sind `title` und `body`, prozentkodiert.
  - Der Text wird gekürzt, bis die ganze Adresse höchstens 6.000 Zeichen hat; das Kürzen zeigt die Seite an.
  - Vor dem Öffnen schwärzt die App wie oben. Folgen aus mindestens 32 Zeichen `[A-Za-z0-9+/=_-]` mit Ziffern und Buchstaben sowie Hex-Folgen aus mindestens 32 Zeichen werden zu `<entfernt>`. Die Seite zeigt die Zahl der Ersetzungen und den Text, wie er gesendet wird.
  - „Im Browser öffnen“ ruft den `Opener` der Hilfe (`help::Opener`). Ohne Klick passiert nichts.

## 10. Cache und Datenschutz
- **Was im Cache liegt:** Kacheln (`<cache>/tiles/`, zstd), Analysen (`<cache>/analysis/`, je SHA-256 der Quelle), Vorschaubilder (`<cache>/recent/`). Kacheln und Vorschaubilder zeigen Kundeninhalte, auch variable Daten (3.6 Datenschutz).
- **Einstellungsseite, Abschnitt Speicher:** je Cache Ort, Größe, „Im Ordner zeigen“; `render_cache_mb` (RAM), `disk_cache_mb` (0 = Disk-Cache aus; dann werden vorhandene Disk-Kacheln gelöscht), `cache_max_age_days`; Satz „Der Cache kann Inhalte Ihrer Aufträge enthalten.“
- **Frist:** Beim Start löscht die App im Hintergrund Kachel-Dateien und Vorschaubilder, die seit `cache_max_age_days` nicht benutzt wurden (Zugriffszeit im Index des Caches, nicht im Dateisystem). Die Session löscht Analysen nach derselben Frist (A3).
- **Cache leeren** (`help.clear_cache`, auch auf der Einstellungsseite): keine Rückfrage, weil alles neu entsteht. Die App leert Kachel-Cache (RAM und Platte) und Vorschaubilder, dann `clear_caches { analysis: true }` (L4). Analysen offener Dokumente bleiben im Speicher der Session, damit nichts neu analysiert werden muss. Toast „<n> MB freigegeben“.
- **Wiederherstellungsdateien** enthalten Auftragsdaten; sie liegen in `<data>/recovery/` und werden nach Speichern oder Schließen gelöscht (A1), spätestens nach 30 Tagen.
- Keine Telemetrie, kein Netzzugriff außer der Update-Prüfung (opt-in, `help.check_updates` auf Wunsch) und Zielen, die der Benutzer einrichtet (ADR-0012).

## 11. Einstellungen sichern und wiederherstellen
- **Format `*.spork-settings`** (ZIP, 4.10): `manifest.json` (`{ "format": "spork-settings", "version": 1, "app" }`), `settings.json`, `keymap.json`, `workspaces/*.json`, `library/<art>/<id>.json` (Benutzer-Ebene). Nicht enthalten: `recent_files`, Wiederherstellung, Caches, Logs.
- **Sichern:** Einstellungsseite „Einstellungen sichern…“ → Kontrollkästchen je Teil (Einstellungen, Tastenkürzel, Arbeitsbereiche, Benutzer-Bibliothek) → Systemdialog → Datei. Die Bibliothek liest die App über `export_asset` (A5); `keymap.json` und `workspaces/` liest sie aus `<config>`.
- **Wiederherstellen:** „Einstellungen wiederherstellen…“ → Datei → Prüfung wie bei Paketen (5.3, Schutz beim Entpacken; keine Datei wird vor der Prüfung geschrieben) → Seite mit dem Inhalt und Kontrollkästchen je Teil:
  - Einstellungen: übernimmt alle Felder außer `team_libraries`, `render_cache_mb`, `disk_cache_mb` und den Standard-Assets, die es hier nicht gibt (diese nur mit eigenem Häkchen „Rechnerbezogene Werte übernehmen“) → `set_settings`.
  - Tastenkürzel und Arbeitsbereiche: ersetzen die Dateien in `<config>` (modale Bestätigung, destruktiv), wirksam sofort.
  - Bibliothek: je Asset `import_asset` in die Benutzer-Ebene; gleiche ID: Liste mit „überspringen“ (vorgewählt), „ersetzen“ (Bestätigung), „als Kopie“.
- Eine Datei mit unbekannter höherer `version` wird mit Hinweis abgelehnt; unbekannte Felder in `settings.json` bleiben (`session-rpc.md` 10).

### 11.1 Festlegungen der Umsetzung (M11e2)
- **Ort:** allein die App (Modul `app/src/backup/`). Die Gruppe „Sichern“ der Einstellungsseite bekommt die beiden Abläufe inline; der Text „Noch nicht verfügbar“ entfällt.
- **Sichern:**
  - Vier Kontrollkästchen (Einstellungen, Tastenkürzel, Arbeitsbereiche, Benutzer-Bibliothek), alle vorgewählt, dann „Sichern…“. Der Systemdialog schlägt `spork-<JJJJ-MM-TT>.spork-settings` vor.
  - Die Einstellungen kommen aus `get_settings` ohne `recent_files`.
  - `keymap.json` und `workspaces/*.json` kommen aus `<config>`; fehlen sie, fehlt der Teil im ZIP.
  - Die Bibliothek liest die App per `list_assets` (alle Arten, Ebene `user`) und `export_asset` je Asset in einen temporären Ordner und packt sie als `library/<art>/<id>.json`.
  - `manifest.json` enthält zusätzlich `parts`, die Liste der enthaltenen Teile.
- **Wiederherstellen:**
  - „Wiederherstellen…“ öffnet den Systemdialog. Die App prüft die Datei mit `spork_session::pack::check_archive` (Namen, Größen, Zip-Slip) und liest sie dann im Speicher. Nichts wird geschrieben, bevor der Benutzer bestätigt.
  - Eine `version` größer als 1 oder ein anderes `format` wird mit Toast abgelehnt.
  - Darunter steht inline je enthaltenem Teil ein Kontrollkästchen mit Anzahl (z. B. „Benutzer-Bibliothek, 4 Assets“). Dazu kommt das Häkchen „Rechnerbezogene Werte übernehmen“ (aus). Es betrifft `team_libraries`, `render_cache_mb`, `disk_cache_mb` und die `default_*`-Felder, deren Asset es in der Bibliothek hier nicht gibt.
  - „Übernehmen“ führt die gewählten Teile in der Reihenfolge Einstellungen, Tastenkürzel, Arbeitsbereiche, Bibliothek aus:
    - **Einstellungen:** Die gesicherten Werte werden auf die aktuellen gelegt (ohne die rechnerbezogenen, wenn das Häkchen aus ist; `recent_files` bleibt immer), dann `set_settings`.
    - **Tastenkürzel und Arbeitsbereiche:** erst eine modale Bestätigung („ersetzt … in diesem Konfigurationsordner“). Dann schreibt die App die Dateien in `<config>` und lädt Tastenkürzel und Arbeitsbereiche sofort neu. Bei den Arbeitsbereichen werden eigene Dateien, die die Sicherung nicht hat, entfernt.
    - **Bibliothek:** Die App vergleicht die IDs mit `list_assets` der Ebene `user`. Ohne Konflikt folgt `import_asset { layer: user }`. Bei gleicher Art und ID zeigt die Seite vor dem Import eine Liste mit je „überspringen“ (vorgewählt), „ersetzen“ (`replace: true`, eine gemeinsame Bestätigung für alle Ersetzungen) und „als Kopie“ (`id` = `<id>-kopie`, bei Bedarf `-kopie-2` usw.).
  - Am Ende fasst ein Toast zusammen, was übernommen wurde.
- **Ergänzungen und Lücken aus der Umsetzung:**
  - Ein `default_press`/`default_paper` gilt als vorhanden, wenn das Asset hier in irgendeiner Ebene liegt oder mit dem gewählten Bibliotheksteil kommt.
  - Unbekannte Felder in `settings.json` gehen nicht mit: `get_settings`/`set_settings` transportieren sie nicht (Abweichung von Abschnitt 11).
  - Auftragsvorlagen der Benutzer-Bibliothek sind **nicht** enthalten, weil `list_assets`/`export_asset` sie nicht führen. Das ist offen und braucht eine eigene Ergänzung.

## 12. Bibliotheksverwaltung
- **Ebenen:** eingebaut (nur lesen), Team-Ordner (in der Reihenfolge der Liste, später überdeckt früher), Benutzer (`<data>/library/`). Ein Asset mit derselben ID in einer höheren Ebene verdeckt das tiefere (`list_assets` → `hidden`).
- **Einstellungsseite, Abschnitt Bibliothek:**
  - Daten: `settings.team_libraries`, `list_assets` (Anzahl je Ebene), `library_problems` (A4).
  - Aufbau: Tabelle der Team-Ordner mit Pfad, „nur lesen“, Status (erreichbar mit Anzahl der Assets / nicht erreichbar), Reihenfolge-Griffe; darunter Pfad der Benutzer-Ebene; darunter Ladeprobleme (Datei, Grund, „Im Ordner zeigen“).
  - Aktionen: „Ordner hinzufügen…“ (Ordnerdialog), „Entfernen“ (die Dateien bleiben; keine Rückfrage), „Nach oben/unten“ (Tastatur `Alt+↑/↓`), „nur lesen“ umschalten. Jede Änderung → `set_settings` → die Session lädt neu (A4).
  - Zustände: nicht erreichbarer Ordner (Netzlaufwerk) → Zeile mit ⚠ und Text; Aufträge mit eingebetteten Presets arbeiten weiter (eingebettete Presets gehen vor, `session-rpc.md` 6.3).
- **Neu laden:** Wenn ein Fenster den Fokus bekommt, ruft die App `reload_library` (höchstens alle 30 s), damit Änderungen anderer Team-Mitglieder ankommen.
- **Konflikt beim Speichern:** `save_asset` scheitert mit `changed-on-disk` (jemand hat die Datei geändert): Hinweisleiste im Bibliothek-Panel mit „Neu laden und meine Änderung verwerfen“ (Bestätigung) und „Als Kopie speichern“ (neue ID, Name mit „(Kopie)“). `read-only` in einem Team-Ordner: Aktion „In meine Bibliothek kopieren und dort bearbeiten“.

### 12.1 Festlegungen der Umsetzung (M11e1: Bibliothek und Cache)
- **Bibliotheksordner in der Session (A4):** Die App nennt der Session den Ordner der Benutzer-Ebene (`Session::with_library_dirs(user)`); die Team-Ordner kommen aus `settings.team_libraries`. Ändert `set_settings` die Liste der Team-Ordner (Pfade, Reihenfolge oder „nur lesen“), lädt die Session die Bibliothek neu. `reload_library` lädt ebenfalls neu. `library_changed { kinds, templates: true }` mit allen Arten geht nur, wenn sich der Inhalt geändert hat (Menge aus Ebene, Art, ID und Inhalts-Prüfsumme) oder die Ladeprobleme anders sind; sonst bleibt alles still, damit das Neuladen bei Fokus keine Neuberechnung auslöst.
- **Zustand der Bibliothek:** Anfrage `library_status` (ab M11e) → `library_status { user: { path, assets }, teams: [{ path, read_only, reachable, assets }], problems: [{ layer, file, message }] }`. `reachable` heißt: der Ordner ist da und lesbar. `assets` zählt die geladenen Assets der Ebene, verdeckte eingeschlossen. Das ist die Antwort `library_problems` aus A4.
- **Neu laden bei Fokus:** Bekommt ein Fenster den Fokus, sendet die App `reload_library`, höchstens alle 30 s (Uhr der App).
- **Abschnitt Bibliothek** der Einstellungsseite (Gruppe neu nach „Speicher“): Tabelle der Team-Ordner (Pfad, Schalter „nur lesen“, Status mit Anzahl oder ⚠ „nicht erreichbar“, „Nach oben“, „Nach unten“, „Entfernen“), darunter „Ordner hinzufügen…“ (Ordnerdialog), Pfad der Benutzer-Ebene mit Anzahl, Ladeprobleme mit Datei, Grund und „Im Ordner zeigen“. `Alt+↑`/`Alt+↓` verschieben die Zeile mit dem Fokus. Ein Ordner, der schon in der Liste steht, wird nicht doppelt aufgenommen (Toast). Jede Änderung sendet `set_settings`.
- **Konflikt beim Speichern:** Scheitert `save_asset` mit `changed-on-disk`, zeigt das Bibliothek-Panel die Hinweisleiste nach Abschnitt 12 mit „Neu laden und meine Änderung verwerfen“ (Bestätigung, dann `reload_library`) und „Als Kopie speichern“ (neue ID, Name mit „ (Kopie)“ bzw. „ (copy)“). Bei `read-only` bietet das Panel „In meine Bibliothek kopieren und dort bearbeiten“ (`save_asset` in die Benutzer-Ebene mit derselben ID; sie verdeckt dann das Team-Asset).
- **Cache leeren in der Session (L4):** Anfrage `clear_caches { analysis }` → `caches_cleared { bytes }`. Mit `analysis: true` löscht die Session die Dateien ihres Analyse-Caches auf der Platte und vergisst die Analysen im Speicher, die kein offenes Dokument braucht; `bytes` sind die auf der Platte freigegebenen Bytes. Die Dokumente ändern sich nicht.
- **Abschnitt Speicher:** je Cache (Kacheln, Analysen, Vorschaubilder) eine Zeile mit Ort, Größe und „Im Ordner zeigen“. Die App misst die Größen in einem Hintergrund-Thread, wenn der Abschnitt sichtbar wird und nach dem Leeren. Dazu das Feld `cache_max_age_days` (0 = ohne Frist) und der Satz „Der Cache kann Inhalte Ihrer Aufträge enthalten.“
- **Frist beim Start:** Die App löscht im Hintergrund Kacheln, deren letzte Nutzung im Index des Kachel-Caches länger als `cache_max_age_days` zurückliegt, und alte Vorschaubilder (`recent::prune`). 0 löscht nichts.
- **Disk-Cache aus:** `disk_cache_mb = 0` leert den Kachel-Cache auf der Platte sofort und schreibt keine Kacheln mehr dorthin.
- **`help.clear_cache`:** leert Kachel-Cache (RAM und Platte) und Vorschaubilder, sendet `clear_caches { analysis: true }` und zeigt den Toast „{ $mb } MB freigegeben“ mit der Summe aus gemessenen Kachel- und Vorschaubild-Bytes und `bytes` der Session (eine Nachkommastelle unter 10 MB, sonst ganze Zahl). Keine Rückfrage.
- **Ergänzungen aus der Umsetzung:**
  - `library_status.user` fehlt, wenn die Session keine Bibliotheksordner kennt (kein `with_library_dirs`). `reload_library` antwortet ebenfalls mit `library_status`. `assets` zählt Vorlagen mit.
  - Ein offener Editor vergleicht sein Asset mit dem geladenen Stand. Hat ein anderer es geändert (nach `library_changed`), erscheint dieselbe Konfliktleiste schon vor dem Speichern. Ohne das würde das Speichern nach dem Neuladen bei Fokus die fremde Änderung still überschreiben, weil die Session dann die neue Prüfsumme kennt.
  - „In meine Bibliothek kopieren und dort bearbeiten“ steht zusätzlich bei Team-Assets eines schreibgeschützten Ordners in der Detailansicht, weil dort „Bearbeiten“ gesperrt ist.
  - Die Zeile „Kacheln“ im Abschnitt Speicher zählt auch die Kacheln der Panel-Vorschauen (`<cache>/panels/tiles`); „Im Ordner zeigen“ öffnet `<cache>/tiles`. Ein MB sind 10^6 Bytes.
  - Die Gruppe „Bibliothek“ hat kein „Auf Standard zurücksetzen“.
- **M11e2** bringt Abschnitt 9 (Diagnosepaket, Fehler melden) und Abschnitt 11 (Einstellungen sichern); Festlegungen in 9.3 und 11.1.

## 13. Betriebssystem-Integration
- **Dateizuordnung** (Installer in M13, Verarbeitung in M11): `.spork` → `file.open`; `.sporkpack` → öffnen (5.3); `.spork-template` → Vorlagen-Galerie mit dieser Vorlage und der Frage „In die Bibliothek übernehmen?“ (`import_asset`, A5) vor `new_from_template`; PDF, JPEG, PNG, TIFF (über „Öffnen mit“ oder auf das Programmsymbol gezogen) → neues Dokument, `add_sources`, Schnellstart offen (7.8, 3.6).
- **Übergabe:** Programmargumente (`spork-imposer [Dateien…]`), unter macOS das Ereignis „Dateien öffnen“ des Systems, beides auch während des Starts (Dateien werden nach dem Aufbau des Fensters geöffnet).
- **Einzelinstanz:** je Benutzer läuft eine App.
  - Die erste Instanz öffnet einen lokalen Kanal: Unix-Socket `$XDG_RUNTIME_DIR/spork-imposer.sock` bzw. `<data>/spork-imposer.sock` (Rechte 0600) unter Linux und macOS, Named Pipe `\\.\pipe\spork-imposer-<SID-Hash>` mit Zugriff nur für den Benutzer unter Windows.
  - Eine zweite Instanz sendet `{ "open": [<absolute Pfade>] }` (höchstens 64 KiB), wartet auf `{ "ok": true }` (2 s) und beendet sich. Nimmt niemand die Verbindung an, startet sie selbst und übernimmt den Kanal.
  - Die erste Instanz nimmt nur dieses eine Nachrichtenformat an, prüft, dass jeder Pfad eine vorhandene Datei ist, öffnet sie wie oben und holt ihr Fenster nach vorn. Sie führt nie Befehle aus, die über den Kanal kommen.
  - Der Kanal ist kein Netzwerkzugang und kein Teil der Session-Schnittstelle.

### 13.1 Festlegungen der Umsetzung (M11f1)
- **Ort:** Modul `app/src/instance/` (Nachricht, Kanal je System) und die Übergabe in der Shell. Die Session ist nicht beteiligt.
- **Programmargumente:** Jedes Argument ohne `-` ist eine zu öffnende Datei; relative Pfade werden gegen das Arbeitsverzeichnis absolut gemacht. Der Betrachter von M4 startet nur noch mit `--viewer` oder `--check`.
- **Öffnen:** Argumente und Nachrichten laufen in dieselbe Warteschlange. Die Shell arbeitet sie ab, sobald ihr Fenster steht, und zwar über denselben Weg wie Dateien, die auf das Fenster gezogen werden (je Endung wie in 13). Eine Datei mit anderer Endung ergibt einen Toast „Dateityp wird nicht unterstützt“.
- **Kanal:**
  - Mit `--data-dir` liegt der Unix-Socket immer in diesem Ordner, und der Name der Named Pipe enthält zusätzlich den Hash dieses Ordners. Gehasht wird eine Schreibweise für alle Namen des Ordners: aufgelöst, wo es ihn schon gibt (Verknüpfungen, Kurznamen), ohne Präfix `\\?\`, mit `\` als Trenner, ohne Schlusstrenner und in Kleinbuchstaben. So stören sich Tests und getrennte Profile nicht.
  - Unter Windows bekommt die Pipe eine DACL nur für die SID des Benutzers und `PIPE_REJECT_REMOTE_CLIENTS`. Der `<SID-Hash>` sind die ersten 16 Hex-Zeichen von BLAKE3 über die SID als Text.
  - Ein Socket, an dem niemand mehr lauscht, wird entfernt und neu angelegt. Ob noch jemand lauscht, zeigt die Sperre auf `<socket>.owner`, die die lauschende Instanz hält, solange sie läuft. Ist sie gehalten, antwortet die erste Instanz nur zu langsam: Dann bleibt der Socket stehen und die neue Instanz startet allein.
  - Der Socket entsteht in einem Ordner nur für den Benutzer (0700), bekommt dort die Rechte 0600 und wird erst dann an seinen Platz umbenannt; ein anderer Benutzer kann sich zu keinem Zeitpunkt verbinden. Eine andere Datei an seinem Platz bleibt unangetastet.
- **Nachricht:** genau `{"open":[…]}` als JSON, höchstens mit dem Feld `"workspace"` (M12e4a: Arbeitsbereich, der keinen Auftrag braucht, also `start` oder `automation`; die Option `--workspace` der App setzt es, das Programm im Infobereich nutzt es, Spec `hotfolder.md` 11.2) und sonst ohne weitere Felder, höchstens 64 KiB, ein Lesezugriff höchstens 2 s. Eine leere Liste holt nur das Fenster nach vorn. Jeder Pfad muss absolut sein und auf eine vorhandene reguläre Datei zeigen; sonst wird die ganze Nachricht verworfen, mit `{"ok":false}` beantwortet und ins Log geschrieben, ohne den Inhalt.
- **Zweite Instanz:** Sie startet ohne Fenster und ohne Session, sendet, wartet höchstens 2 s auf `{"ok":true}` und endet mit Code 0. Bei `{"ok":false}` endet sie mit Code 1 und schreibt den Grund auf stderr. Nimmt niemand die Verbindung an, startet sie normal. Ist die Nachricht gesendet, aber binnen 2 s nicht beantwortet, liegt sie bei der ersten Instanz und wird nicht noch einmal gesendet: Die zweite Instanz endet mit Code 0 und einem Hinweis auf stderr.
- **macOS-Ereignis „Dateien öffnen“:** kommt mit dem App-Bundle in M13; bis dahin gelten unter macOS die Programmargumente.
- **Besitzer der Pipe:** Unter Windows prüft der Client vor dem Senden, dass die Pipe einem Prozess desselben Benutzers gehört; sonst sendet er nichts und startet, als hätte niemand geantwortet.
- **Rahmung:** Nachricht und Antwort enden mit einem Zeilenumbruch, weil eine Named Pipe nicht halbseitig geschlossen werden kann; die 64 KiB schließen ihn ein. Eine Liste, die nicht hineinpasst, wird wie jede zu lange Nachricht abgelehnt und nicht aufgeteilt.
- **Gleichzeitiger Start:** Unter Unix hält, wer den Socket ersetzt, solange eine Sperre auf `<socket>.lock`; die Datei bleibt liegen. Unter Windows entscheidet `FILE_FLAG_FIRST_PIPE_INSTANCE`. Wer verliert, übergibt an den anderen.
- **Ohne Kanal:** Lässt sich der Kanal nicht anlegen (z. B. Pfad zu lang für einen Unix-Socket), startet die App allein und schreibt den Grund auf stderr. Ein Messlauf (`--startup-report`) übergibt nichts und lauscht nicht.
- **Warteschlange:** Solange eine Rückfrage oder ein Systemdialog offen ist, warten die Dateien. Jede Befehlszeile und jede Nachricht bleibt ein eigener Stapel, und die Stapel werden nacheinander abgearbeitet. PDFs und Bilder aus einem Stapel ergeben ein neues Dokument; zwei Stapel werden nie zu einem Dokument zusammengelegt.
- **Vorlagendatei:** Die Galerie zeigt nur Vorlagen der Bibliothek, und `new_from_template` nimmt eine Vorlage der Bibliothek. Die Frage hat die Antworten „Übernehmen“ (Benutzerbibliothek; danach ist die Vorlage gewählt) und „Abbrechen“; ohne Übernahme entsteht kein Auftrag. Hat die Bibliothek die Vorlage schon, ist sie gleich gewählt, und die vorhandene bleibt.

## 14. Fehleranzeige
- **Regel:** Jede Meldung an den Benutzer hat einen Fluent-Text (`session-error-<code>` oder `ui-error-<name>`) und aufklappbare Details (Code, technische Meldung auf Englisch, betroffener Pfad) mit „Kopieren“ (3.6).
- **Wo:**
  | Art | Anzeige |
  |---|---|
  | Befehl gescheitert | Toast, 8 s, mit Details; bleibt stehen, solange der Zeiger darauf ist |
  | Dokument lässt sich nicht öffnen | Fehlerseite im Tab (2.1) |
  | Zustand eines Dokuments (schreibgeschützt, Datei außerhalb geändert, Quellen fehlen, Migration) | Hinweisleiste oben im Dokument, schließbar, kommt bei neuem Anlass wieder |
  | Feldeingabe ungültig | unter dem Feld (`panels-core.md` 5.2) |
  | Aufgabe gescheitert | Aufgaben-Center und Toast (`shell.md` 9) |
- **Modal** sind nur die drei Fälle aus 7.1 Nr. 8: Dateidialoge des Systems, destruktive Bestätigungen (mit „Nicht mehr fragen“, außer bei „Sperre übernehmen“ und „Überschreiben“ nach `changed-on-disk`) und ungespeicherte Änderungen. Die destruktiven Bestätigungen dieser Spec: Wiederherstellung verwerfen, Sperre übernehmen, Überschreiben, Beispielauftrag überschreiben, Tastenkürzel und Arbeitsbereiche ersetzen, Bibliotheks-Asset ersetzen, Änderung verwerfen und neu laden.
- „Nicht mehr fragen“ speichert die App in `<config>/confirmations.json` (je Bestätigung ein Schlüssel); die Einstellungsseite hat „Alle Rückfragen wieder anzeigen“.

### 14.1 Umsetzung (M11f2a)
- **Toast mit Details:** Ein Toast kann Details tragen: Code, technische Meldung (Englisch, wie von der Session), Pfad (nur wenn der Aufrufer ihn kennt, etwa beim Öffnen, Speichern oder Exportieren; bei `source-missing` die fehlenden Pfade). Unter dem Text steht „Details“ (`ui-toast-details`); aufgeklappt zeigt er die drei Zeilen (`ui-error-code`, `ui-error-message`, `ui-error-path`) in JetBrains Mono und „Kopieren“ (`ui-toast-copy`), das genau diese Zeilen als Text in die Zwischenablage legt.
- **Lebensdauer:** Ein Fehler-Toast eines gescheiterten Befehls verschwindet nach 8 s. Liegt der Zeiger darauf, hat er den Fokus oder sind die Details aufgeklappt, läuft die Zeit nicht. Info und Erfolg bleiben bei 6 s, Warnungen bleiben bis zum Schließen. Fehler gescheiterter Aufgaben folgen weiter `shell.md` 9.
- **Text:** Fehler der Session zeigen immer `session-error-<code>`; fehlt ein Schlüssel, bleibt die englische Meldung, und ein Test verhindert das für alle Codes aus `session-rpc.md` 12.
- **Rückfragen:** Jede modale Rückfrage hat eine feste Art: Systemdialog, ungespeicherte Änderungen oder destruktive Bestätigung. Eine Liste in der App führt jede Rückfrage mit ihrer Art und ihrem Schlüssel; ein Test vergleicht sie mit dieser Spec.
  - „Nicht mehr fragen“ (`ui-confirm-dont-ask`) steht als Kästchen in jeder destruktiven Bestätigung außer „Sperre übernehmen“, „Überschreiben“ nach `changed-on-disk` und der Frage „Datei außerhalb geändert“ selbst. Ist es gesetzt, merkt sich die App die gewählte Antwort (nicht „Abbrechen“) und wendet sie beim nächsten Anlass ohne Frage an.
  - Schlüssel: `discard-recovery`, `reset-example`, `restore-settings-files`, `restore-replace-assets`, `replace-preset`, `package-preset-taken`, `export-conflict`, `import-template`, `library-delete-asset`, `library-reload-asset`, `split-spreads`.
  - `<config>/confirmations.json`: `{ "version": 1, "answers": { "<schlüssel>": "<antwort>" } }`. Geschrieben über eine Temp-Datei und Umbenennen; unbekannte Schlüssel bleiben erhalten; eine unlesbare Datei gilt als leer und wird ohne Inhalt ins Log geschrieben.
  - Einstellungsseite, Gruppe Allgemein: „Alle Rückfragen wieder anzeigen“ (`ui-settings-confirmations-reset`) leert die Antworten; ohne gespeicherte Antworten ist die Schaltfläche ausgegraut.

## 15. Zweites Fenster und Lineal-Ursprung
- **Zweites Fenster** (`window.new`, Aufbau in `shell.md` 10): M11 ergänzt das Wiederherstellen. Position, Größe, Bildschirm und Inhalt jedes zusätzlichen Fensters stehen im Arbeitsbereich-Zustand; beim Öffnen des Auftrags entstehen sie wieder. Fehlt der Bildschirm, öffnet das Fenster auf dem Hauptbildschirm. Liegt ein Fenster außerhalb aller Bildschirme, wird es hineingeschoben.
- **Lineal-Ursprung** (`settings.ruler_origin`, `view.ruler_origin.*`): Box `sheet` (Papier), `plate` (Platte, aus `ImposedSheet`; ohne Platte gilt das Papier und das Lineal zeigt „Platte nicht gesetzt“) oder `printable` (druckbarer Bereich); Ecke unten links (y nach oben) oder oben links (y nach unten).
  - Eine Umrechnung `app/src/units/origin.rs` gilt für alle angezeigten absoluten Bogenkoordinaten: Lineale, Statusleiste (x/y), Messen und die Positionsfelder im Inspector. Gespeichert wird immer in den Bogenkoordinaten des Modells; Eingaben werden zurückgerechnet.
  - Wechsel wirkt sofort in allen Fenstern (`settings_changed`).

### 15.1 Umsetzung (M11f2b)
- **Gespeichert** wird in `workspace-state/<job-id>.json` je Zusatzfenster unter seinem Schlüssel `window-<n>`, neben dem schon gespeicherten Ansichtszustand: Rechteck außen in logischen Punkten `[x, y, w, h]`, Skalierung beim Speichern (`ppp`), maximiert, Fokusmodus und die Dock-Anordnung des Fensters. Gespeichert wird beim Schließen des Auftrags und beim Beenden, solange das Fenster offen ist; ein vorher geschlossenes Fenster verschwindet aus der Datei.
- **Wiederherstellen:** Beim Öffnen des Auftrags entstehen die Fenster in der Reihenfolge ihrer Nummern. Fehlt die Datei oder ist ein Eintrag unlesbar, entsteht kein Zusatzfenster.
- **Bildschirme:** egui kennt keine Liste der Bildschirme. Unter Windows prüft die App das Rechteck mit `MonitorFromRect`: ohne Bildschirm öffnet das Fenster mittig auf dem Hauptbildschirm, ragt es hinaus, wird es in den Arbeitsbereich des nächsten Bildschirms geschoben und notfalls verkleinert. Unter macOS und X11 rückt das System das Fenster selbst auf einen Bildschirm; unter Wayland setzt die App keine Lage, nur die Größe.
- **Lineal-Ursprung:** Die eine Umrechnung ist `spork_canvas::ruler` (statt `app/src/units/origin.rs`). Sie gilt zusätzlich für das Messen (dy wächst in Richtung der y-Achse des Ursprungs) und für die Positionsfelder im Inspector: Nutzen x/y zeigen die Ecke des Nutzens, die der Ecke des Ursprungs entspricht; Eingaben werden in Bogenkoordinaten zurückgerechnet. Ohne Platte steht in der Ecke der Lineale „Platte nicht gesetzt“ (`ui-ruler-plate-unset`).

## 16. Abnahmetests
Aufnahmen aus `fixtures/mock-session/`; „echt“ = echte Session mit Workern im Testprozess.
1. **Speichern:** `booklet-saddle-16`: Ändern, `Strg+S` → `save { force: false }`; Punkt ● verschwindet nach `document_saved`.
2. **Datei außerhalb geändert (echt):** Datei nach dem Öffnen von außen ändern, speichern → Hinweisleiste; „Überschreiben“ → Bestätigung → `save { force: true }`; Inhalt danach gleich dem offenen Auftrag.
3. **Absturz und Wiederherstellung (echt):** Kindprozess der App öffnet einen Auftrag, ändert ihn, wartet einen Autosave-Takt (Takt im Test 1 s), wird hart beendet. Neuer Start: `instance.json` erkannt, Karte „Wiederherstellung“ mit dem Auftrag; „Wiederherstellen“ ergibt einen Auftrag, der bytegleich zum Stand vor dem Abbruch gespeichert wird; die Originaldatei ist bis zum Speichern unverändert.
4. **Verwerfen:** Wiederherstellungseintrag verwerfen → Bestätigung → beide Dateien gelöscht; nach regulärem Schließen und nach Speichern gibt es keinen Eintrag.
5. **Kein Autosave mitten in der Geste:** offene Transaktion über einen Takt → kein `write_recovery`; nach `commit_tx` genau einer.
6. **Gleichnamige Datei im Auftragsordner (echt):** Quelle verschieben in den Auftragsordner → `check_sources` setzt Pfad und `ok` in einem Verlaufsschritt.
7. **Relink (echt):** drei Szenarien: (a) Datei umbenannt → „Neu verknüpfen“ mit derselben Datei, keine Warnung; (b) Ordner verschoben → „Ordner durchsuchen“ findet alle über die Prüfsumme, ein Verlaufsschritt; (c) neue Version mit weniger Seiten → Entscheidungsleiste, „zu Leerseiten“ ergibt Leerseiten an den fehlenden Stellen, ein Verlaufsschritt.
8. **Sperre (echt):** zweite Session öffnet denselben Auftrag → Seite „gesperrt“ mit Benutzer und Rechner; „Schreibgeschützt öffnen“ → `read_only`, Speichern aus; Sperrdatei mit nicht laufender `pid` dieses Rechners → Hauptschaltfläche „Sperre übernehmen“.
9. **Erst-Start:** leerer Konfigurationsordner → Erst-Start-Seite; Sprache umstellen wirkt sofort; Update-Prüfung ist aus; „Los geht’s“ setzt `first_run_done`, zweiter Start zeigt den Arbeitsbereich Start. Bild-Snapshot DE/EN, Dunkel/Hell.
10. **Tour:** fünf Schritte mit Tastatur durchlaufen, `Esc` beendet; die Live-Region im Bedienhilfen-Baum trägt den Text jedes Schritts.
11. **Paket (echt):** `cards-step-repeat` packen, zweimal → bytegleiche Dateien; entpacken in leeren Ordner und öffnen → gleiche Bögen wie das Original (Ausschnitt `sheet` aller Bögen gleich).
12. **Zip-Slip:** Pakete und Einstellungsdateien mit `../x`, `/abs`, `C:\x`, `a\..\b`, symbolischem Link, Eintrag außerhalb des Manifests, falscher Prüfsumme, Verhältnis über 1.000 → abgelehnt bzw. übergangen; außerhalb des Zielordners entsteht keine Datei, `<ziel>.part` ist entfernt.
13. **Diagnosepaket:** Test setzt eine Umgebungsvariable mit Markierung, öffnet einen Auftrag mit Datenquelle (`vdp-tickets`) und Quelle `kunde-geheim.pdf`, erzeugt das Paket → weder Markierung noch Datensatzwert noch `kunde-geheim` im ZIP; die Prüfseite listet jede Datei.
14. **Cache:** `disk_cache_mb = 0` → keine Dateien unter `<cache>/tiles/`; „Cache leeren“ → Ordner leer, `clear_caches` gesendet, offene Aufträge ohne neue Analyse.
15. **Team-Ordner (echt):** Ordner hinzufügen → `library_changed`, Assets erscheinen; Ordner unerreichbar → Status ⚠, Auftrag mit eingebetteten Presets rechnet gleich; zwei Sessions ändern dasselbe Asset → die zweite bekommt `changed-on-disk` und die beiden Auswege.
16. **Einstellungen sichern:** sichern, frischen Konfigurationsordner wiederherstellen → Einstellungen (ohne `recent_files`), Tastenkürzel, Arbeitsbereiche und Benutzer-Assets gleich; Konflikt bei gleicher ID zeigt die drei Wahlmöglichkeiten.
17. **Einzelinstanz:** zweite Instanz mit einer `.spork`-Datei → erste öffnet sie, zweite endet mit Code 0; Nachricht mit nicht vorhandenem Pfad oder über 64 KiB → verworfen, nichts geöffnet.
18. **Hilfe:** `F1` auf einem Feld öffnet `file://…#<anker>` des Feldes; Feld ohne Anker → Seite des Panels.
19. **Fehleranzeige:** Für jeden Code aus `session-rpc.md` 12 ein Toast mit Text in DE und EN und aufklappbaren Details; Test zählt die modalen Dialoge der App (nur die Fälle aus Abschnitt 14).
