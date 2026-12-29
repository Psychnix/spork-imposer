# Spec: Kommandozeile `spork` (M6a)

> Umsetzungs-Spec für Katalog J01, J02 und Plan 8.1–8.2. Geschrieben von Opus. Die Befehle folgen 8.2; dieses Dokument legt Bedeutung, Ausgaben und Fehlerfälle fest.

## 1 Grundsätze
- Die CLI ist bei direktem Aufruf selbst die Isolationsgrenze (ADR-0014): Analyse und Komposition laufen im Prozess (`spork_pdf`), das Rendern im Render-Worker (`spork-render-worker` neben `spork`, PDFium neben dem Worker).
- **Ausgabe:** Menschenlesbar auf stdout, Diagnose auf stderr. Mit `--json` steht auf stdout genau ein JSON-Objekt (Abschnitt 4), sonst nichts.
- **Sprache:** `--lang de|en`; ohne Angabe aus `LC_ALL`/`LC_MESSAGES`/`LANG` (nur die Sprache, kein Wert landet in Dateien), sonst Deutsch.
- **Bibliothek:** eingebaut, dazu Team- und Benutzerordner wie in der App; `--library-dir <dir>` (mehrfach) fügt Team-Ordner hinzu, `--no-user-library` schaltet den Benutzerordner ab (für reproduzierbare Läufe).
- **Reproduzierbar (I04):** `--now <ISO 8601>` oder `SOURCE_DATE_EPOCH` (Sekunden) setzen `RenderContext.now`; `--now` hat Vorrang. Sonst die Systemzeit (nur hier, nie in Engine oder Modell). `user` und `host` im `RenderContext` kommen nur aus `--user`/`--host`, sonst bleiben sie leer. Neue IDs aus Vorlagen erzeugt `SeededIdGen` (Vorlagen-ID + SHA-256 der Eingaben).

## 2 Exit-Codes
| Code | Bedeutung | Beispiele |
|---|---|---|
| 0 | ok | auch mit Warnungen, außer `--fail-on warning` |
| 1 | Prüffehler | eine Meldung mit Schwere `error` (Engine, Analyse, Validierung); mit `--fail-on warning` auch Warnungen |
| 2 | Eingabefehler | falsche Argumente, Datei fehlt oder ist kein Auftrag, neuere Dateiversion, unbekannte Vorlage oder Parameter, Wert nicht lesbar, verschlüsselte Quelle ohne Passwort (`E_SOURCE_ENCRYPTED`), Befehl noch nicht verfügbar |
| 3 | IO | Ausgabe nicht schreibbar, Ziel existiert bei `--on-conflict fail`, Platte voll |
| 4 | intern | Absturz eines Workers, unerwarteter Fehler; die Meldung nennt „interner Fehler“ und den Befehl |

Bei mehreren Ursachen gilt die höchste Nummer unter 4 vor 4 nur, wenn kein interner Fehler auftrat.

## 3 Befehle
### `spork impose <job.spork | --template T> [inputs…] [-o OUT] [--set k=v …] [--profile P] [--data FILE] [--sheet N] [--pages <datei>=<bereich> …] [--source-dir DIR] [--dry-run] [--json]`
1. Auftrag laden (`load_job`, Migration) **oder** Vorlage `T` (ID oder Pfad zu `*.spork-template`) instanziieren (Abschnitt 5).
2. Eingaben: Mit Auftrag ersetzen die Positionsargumente die Quellen der Reihe nach (Anzahl muss passen, sonst Code 2); ohne sie gelten die Pfade im Auftrag (relativ zur Auftragsdatei). Mit Vorlage verteilt deren `input_mapping` die Eingaben auf die Teile.
3. Jede Quelle analysieren (`analyze_with`), `SourceDoc` aktualisieren (SHA-256, Seitenzahl). Verschlüsselt ohne Passwort → `E_SOURCE_ENCRYPTED`, Code 2. Passwörter nur über `--password-file <datei>` (Zeilen `<dateiname><TAB><passwort>`, der Dateiname oder der volle Pfad der Quelle), nie als Argument; `--password-file -` liest die Zeilen von der Standardeingabe, so gibt die Session Passwörter weiter, ohne eine Datei zu schreiben (ein Passwort kann dann keinen Zeilenumbruch enthalten).
4. VDP: `--data` ersetzt `job.data`; sonst wird `job.data` geöffnet, wenn gesetzt (`spork_data::DataSet`).
5. `--profile P` setzt das Ausgabeprofil (Asset-ID) vor `--set`. Danach `--set` auf den Auftrag (Abschnitt 5).
6. Planen (`spork_engine::plan`), Meldungen sammeln. Bei Fehlern keine Ausgabe, Code 1.
7. Ausgabe planen (`plan_output`), Dateinamen aus `OutputSettings.file_name` rendern (Abschnitt 6), komponieren (`compose` bzw. `compose_stream` bei VDP). `-o` ist eine Datei, wenn genau eine Datei entsteht, sonst ein Ordner. Ohne `-o` neben den Auftrag bzw. die erste Eingabe. `--on-conflict overwrite|number|fail` ersetzt für diesen Lauf `job.output.on_conflict` (`fail` entspricht `ask`: ein Lauf ohne Oberfläche kann nicht fragen und endet mit Code 3); die Session setzt es für `export { on_conflict }`. Die Dateinamen kommen aus `spork_session::file_names`, derselben Funktion wie der Ausschnitt `output_files` der Session, damit sich die Dateiliste der Oberfläche nicht von der Ausgabe unterscheidet.
8. Exporte aus `job.exports` (JDF, CIP3, Schnittdaten, Bericht) mitschreiben, wenn dort eingeschaltet, in den Ordner der PDFs. Die Namen kommen aus den Dateinamen-Vorlagen der Einstellungen (Abschnitt 6) mit dem Schlüssel der ersten PDF. CIP3 und SVG schreiben je Bogen bzw. Bogenseite eine Datei; sie nehmen den Namen ohne Endung als Stamm (`<stamm>-L1-S1.ppf`, `<stamm>-L1-S1-front.svg`). Ein Bericht mit der Endung `.html` oder `.htm` wird HTML, sonst PDF. Schnittdaten `pdf_layer` sind keine Datei: Die Komposition zeichnet die Schnittlinien auf eine eigene Ebene der PDF.
9. `--sheet N` (1-basiert, Nummer des Bogens im Auftrag: die Layouts nacheinander, unabhängig von `sheet_order`, das nur die Reihenfolge in den Dateien ändert) schreibt nur den Bogen `N` als eine eigene PDF (Vorderseite, dann Rückseite, auch wenn der Auftrag die Ausgabe nach Seiten teilt oder die Rückseiten zuerst ordnet) und lässt die Auftragsexporte weg; die Seiten des Bogens (Drehung, Passer) sind dieselben wie bei der vollen Ausgabe. Mit variablen Daten ist der Schalter nicht erlaubt, und ein Bogen jenseits der Anzahl ist ein Eingabefehler (Code 2). Die Sitzung nutzt ihn für die Bogenvorschau (`preview_sheet`, Session-RPC 8.2).

**`--pages <datei>=<bereich>`** (wiederholbar, nur mit `--template`) wählt die Seiten einer Eingabedatei mit einem Bereichsausdruck (`1-8, 13`, wie im Modell) in der geschriebenen Reihenfolge, bevor `input_mapping` sie auf die Teile verteilt. Die Datei heißt wie übergeben oder mit ihrem Dateinamen. Unbekannte Datei, doppelte Angabe, falscher oder leerer Bereich → Code 2.

**`--source-dir DIR`** nennt den Ordner, in dem die Eingabedateien nach dem Lauf liegen, für einen Dienst, der sie danach verschiebt (Hotfolder: `done.dir`, oder `input_dir` bei `done = "delete"`). Exportierte Auftragstickets (JDF, XJDF) nennen dann jede Quelle mit ihrem Dateinamen in `DIR` als absoluten Pfad und ohne relativen Pfad, weil das Ticket mit den Ausgaben ebenfalls verschoben wird.

**`--dry-run`** führt die Schritte bis zur Ausgabeplanung aus (Prüfung, Dateinamen einschließlich der Exporte aus `job.exports` und der Regel für vorhandene Dateien), schreibt keine Datei, legt keinen Ordner an und komponiert nicht. Die JSON-Antwort hat die Form des echten Laufs, `files` ohne `sha256` (Exporte ohne `pages`); ohne `--json` stehen die Pfade zeilenweise auf stdout. Meldungen, die erst beim Komponieren entstehen (PDF/X, einzelne Bögen bei variablen Daten), fehlen.

**Vorlagen mit `auto_layout: true`** plant `impose` nach Spec Hotfolder 6.2.

### `spork info <file.pdf…> [--json]`
Analyse je Datei: Seitenzahl, PDF-Version, Boxen je Seite (bei gleichen Boxen zusammengefasst), Farbräume und Sonderfarben, Schriften (eingebettet/Teilmenge), PDF/X-Version und OutputIntent, Verschlüsselung, Reparaturen, dazu die Meldungen aus `SourceAnalysis::issues`. Code 1 bei Fehler-Meldungen.

### `spork suggest <inputs.pdf…> --product booklet|flat|folded|cover --finished <Format> [--binding saddle|perfect|…] [--press P …] [--sheet S …] [--top N] [--json]`
Baut einen Auftrag mit einem Produkt und einem Teil aus den Eingaben, `finished` als Format-Name (`A5`, `SRA3`, aus `spork_geom::formats`) oder Maß (`148x210mm`), ohne Angabe aus der ersten Seite. Ruft `suggest` über die Bibliothek; `--press`/`--sheet` grenzen ein. Ausgabe: Rang, Presse, Bogen, Schema, Druckart, Bogenzahl, Kostenindex, Begründung. `--apply <rang> -o job.spork` speichert den Auftrag mit übernommenem Vorschlag.

### `spork render <job|pdf> [--sheet N] [--side front|back] [--page N] --dpi D -o out.png`
Auftrag: ausschießen, den Bogen `N` (ab 1, über alle Layouts in Ausgabereihenfolge) in eine temporäre PDF komponieren, Seite rendern. PDF: Seite `--page` (ab 1) rendern. Pixel = Punkte × dpi ÷ 72, höchstens 8192 je Kante (sonst Code 2 mit Hinweis auf kleinere dpi). PNG über die `png`-Crate, ohne Zeitstempel-Chunks.

### `spork export-data <job> --jdf|--xjdf|--xjdf-zip|--cip3|--cut-csv|--cut-dxf|--cut-svg|--cut-plan|--report|--report-html|--proof-reader|--proof-scheme|--proof-dummy|--registration-test --layout ID … -o OUT`
Ausschießen wie `impose`, dann die gewählten Exporte nach Spec Exporte. Mehrere Schalter erlaubt. `-o` ist eine Datei, wenn genau eine Datei entsteht und `-o` kein Ordner ist, sonst ein Ordner; ohne `-o` gilt der Ordner wie bei `impose`. Fehlende Ordner werden angelegt. `--jdf-version 1.7|2.1|2.2` für `--xjdf` und `--xjdf-zip` (Standard 2.2), `--printer A4|A3|Letter` für den Falzdummy. Ohne Schalter Code 2.

- **PDFs:** Nur `--xjdf-zip` braucht die ausgeschossenen PDFs. Mit weiteren Exporten werden sie in den Ausgabeordner geschrieben und gemeldet; mit `--xjdf-zip` allein entstehen sie in einem temporären Ordner und liegen nur im Paket. Das Leseexemplar (`--proof-reader`) wird direkt aus den Quellen komponiert.
- **Dateinamen** (Stamm = Name der Auftragsdatei ohne Endung): `<stamm>.jdf` (`--jdf`), `<stamm>.xjdf` (`--xjdf`, bei 1.7 `.jdf`), `<stamm>.zip` (`--xjdf-zip`, darin `<stamm>.xjdf` und die PDFs), `<stamm>-L<n>-S<n>.ppf` je Bogen (`--cip3`), `<stamm>.csv`, `<stamm>.dxf` (Bogenseiten nebeneinander), `<stamm>-L<n>-S<n>-front|back.svg`, `<stamm>-cutplan.pdf`, `<stamm>-report.pdf`, `<stamm>-report.html`, `<stamm>-reader.pdf`, `<stamm>-scheme.pdf`, `<stamm>-dummy.pdf`. Vorhandene Dateien behandelt `job.output.on_conflict` wie bei den PDFs.
- **Passer-Testbogen** (`--registration-test --layout <UUID>`, ab M10a, `engine-passer` 4 und 6): schreibt den Testbogen des Layouts als eine PDF mit zwei Seiten (Vorderseite, Rückseite). Die Presse kommt aus den eingebetteten Presets des Auftrags (`layout.sheet.press`), das Format ist das Papier des ersten Bogens des Layouts, Ausgabelage, Drehung der Rückseite und Medium folgen `job.output`, und die Rückseite trägt die für das Layout wirksame Korrektur, damit die Ablesungen das Ergebnis dieser Korrektur messen. Die Titel stehen in der Sprache des Aufrufs (`registration-title-front` und `-back`). Der Schalter steht allein: mit einem anderen Export, ohne `--layout` oder `--layout` ohne den Schalter gilt Code 2, ebenso für ein Layout ohne Presse (`no-press`), ohne Bogen (`no-sheet`) oder mit zu kleinem bedruckbarem Bereich (`test-sheet-too-small`, unter 80 mm). Die Datei ist `-o` oder `<stamm>-registration.pdf` neben dem Auftrag; Vorhandenes behandelt `job.output.on_conflict`. Die JSON-Antwort nennt die Datei (`kind` `pdf`, `pages` 2).
- **Verweise:** JDF, XJDF und Bericht nennen PDFs und Quellen relativ zur Exportdatei (`..` je Ebene nach oben), wenn beide einen gemeinsamen Ordner unterhalb der Wurzel haben, sonst als `file://`-URL. Im Paket stehen die PDFs mit bloßem Namen und die Quellen als `file://`-URL.

### `spork validate <job.spork|template> [--json] [--fail-on warning]`
Laden mit Migration (Code 2 bei Lesefehlern), `validate`, Bibliotheksprüfungen der Presets, und wenn alle Quellen vorhanden sind, die Meldungen der Planung (ohne Ausgabe). Liste der Meldungen mit Ort.

### `spork template list|show <T>|apply <T> [inputs…] -o job.spork [--set …]`
`list`: ID, Name, Ebene, Parameter. `show`: Parameter mit Art, Standard, Grenzen, Auswahl, gebundene Felder, Eingangszuordnung. `apply`: instanziieren und als Auftrag speichern (wie Schritt 1–5 von `impose`, ohne Analyse, wenn keine Eingaben).

### `spork library list [--kind K]|import <file…> [--layer user|team:<dir>]|export <id…> -o DIR`
`import` liest Assets und Vorlagen (`load_asset`/`load_template`), prüft sie und speichert sie in die Ebene; eine vorhandene ID wird nur mit `--replace` ersetzt. `export` schreibt kanonische Dateien (`to_file_string`).

### `spork schema [job|template|asset|session|hotfolders|sidecar]`
Gibt das JSON-Schema aus (dieselbe Funktion wie `cargo xtask gen-schema`, dafür nach `spork-model::schema` verschoben). `session` gibt das Schema der Sitzungsnachrichten aus (`Request`, `Message`, `Recording`; `schema/session.schema.json`). `hotfolders` und `sidecar` kommen mit M12 (Code 2 mit Hinweis).

### `spork hotfolder run [<hotfolders.toml>] [--address <adresse>]`
Führt die Hotfolder der Konfiguration im Vordergrund aus, mit IPC-Server an der Adresse des Benutzers (Spec `hotfolder` 9.2, 10.1), bis Strg+C oder SIGTERM. `--library-dir` und `--no-user-library` gelten auch für die Aufträge. Exit-Codes: 0 sauber beendet, 1 Konfiguration mit Fehlern (die Befunde auf stderr bzw. in `--json`), 3 Adresse belegt oder Konfiguration schon in Betrieb (`E_HF_OWNED`).

## 4 JSON-Ausgabe
```json
{ "command": "impose", "ok": true, "exit_code": 0,
  "files": [{ "path": "out/job.pdf", "kind": "pdf", "pages": 8, "sha256": "…" }],
  "issues": [{ "severity": "warning", "code": "W_BLEED_MISSING", "message": "…", "location": { … }, "args": { … } }],
  "stats": { … JobStats … } }
```
Befehlsspezifische Felder kommen dazu (`info`: `sources`, `suggest`: `suggestions`, `template list`: `templates`). Keine Zeitangaben außer bei `--now`. Pfade wie übergeben bzw. relativ zum Arbeitsordner.

## 5 Vorlagen und Parameter
- **Instanziieren:** `spork_library::instantiate(template, values, inputs, ids) -> Result<Job, TemplateError>`: Auftrag der Vorlage kopieren, IDs mit `SeededIdGen` neu vergeben, Parameter setzen (Vorrang: `--set` > Sidecar > Dateinamen-Variablen > Standard), Eingaben nach `input_mapping` auf Teile verteilen (Dateimuster, Seitenbereich, Seitenformat; ohne Regel in den ersten Teil).
- **Parameter setzen:** Jeder Parameter schreibt seinen Wert in alle `bindings` (JSON-Pointer am Ziel, wie `Command::SetProperty`). Werte nach `ParamKind`: `Length` über `Length::parse` (`3mm`, `0.125in`, `9pt`), `Number`/`Integer` mit `min`/`max`, `Bool` (`true/false/ja/nein/1/0`), `Choice` aus `choices`, `Asset` als ID, die in der Bibliothek existiert, `Text` frei. Fehler → `TemplateError` mit Parametername, Code 2.
- **`--set` ohne Vorlage:** `--set <json-pointer>=<json-wert>` am Auftrag (z. B. `/output/split="per_sheet"`); ein Pfad, der nicht existiert, ist Code 2. Mit `--template` wirkt ein `--set`, dessen Name mit `/` beginnt, ebenso als JSON-Zeiger auf den instanziierten Auftrag (z. B. `/output/file_name="{job.name}.pdf"`); alle anderen sind Parameter der Vorlage.
- **Eingebaute Vorlagen** (`resources/library/templates/`): `template.booklet-saddle` (Rückstich, Parameter `finished`, `sheet`, `bleed`, `marks`), `template.book-perfect` (Klebebindung), `template.flat-nup` (Step & Repeat), `template.cut-stack` (Schneiden & Stapeln), `template.flyer-folded` (Falzflyer). Jede mit Golden-Test über `spork impose --template`.

## 6 Dateinamen
`spork_engine::output::file_name(template: &Template, key: &FileKey, job: &Job, context: &RenderContext) -> String` rendert `OutputSettings.file_name` mit den Variablen aus 4.x (`job.name`, `job.number`, `part.name`, `sheet.index`, `side`, `layout`, `date`, `counter` = `FileKey.index + 1`, `content` = `all`/`background`/`variable`). Verbotene Zeichen (`/\:*?"<>|`, Steuerzeichen) werden `_`; doppelte Namen bekommen `-2`, `-3` … Konflikt mit vorhandenen Dateien nach `on_conflict` (`overwrite`, `number`, `fail` → Code 3; „fragen“ gibt es nur in der App).

## 7 Tests
- **CLI-Golden** (`crates/spork-cli/tests/cli_golden.rs`): je Befehl mindestens ein Aufruf über das gebaute Programm mit festem `--now`, `--no-user-library`, `--lang de`; verglichen werden Exit-Code, stdout (`--json`) und SHA-256 der Ausgabedateien mit `tests/golden/cli/` (`SPORK_SNAPSHOTS` wie üblich). Fälle: impose (Auftrag, Vorlage mit `--set`, VDP, Exporte aus `job.exports`), info, suggest, render (nur mit PDFium), export-data (alle Formate, XJDF-Paket mit `-o` als Datei, ohne Schalter mit Code 2), validate (ok, Warnung mit `--fail-on`, Fehler), template list/show/apply, library list/import/export, schema, und je Exit-Code 1–3 ein Fehlerfall.
- **Bitgleich:** derselbe Auftrag über `impose` und über den PDF-Worker (`compose_in_worker`) gibt dieselbe Datei (8.2).
