# Spec: Hotfolder (`spork-automation`, `spork-hotfolderd`)

> M6b, geschrieben von Opus. Umsetzung in M12 (Sonnet). Grundlage: Plan 8.1–8.3, 3.3, 3.6, ADR-0012, ADR-0014, ADR-0016; Specs `cli.md`, `session-rpc.md`, `ui/README.md`, `ui/commands.md` Abschnitt 11. Funktionen J04–J06, J09, J10 aus dem Katalog.

## 1. Grundsätze
1. **Der Dienst liest keine PDF.** Jeder Auftrag läuft als eigener Kindprozess `spork impose` (ADR-0014). Der Dienst sieht nur Dateinamen, Größen, Zeiten, Prüfsummen und die JSON-Ausgabe der CLI.
2. **Eine Umsetzung der Ausgabe.** Was der Hotfolder schreibt, schreibt die CLI; GUI-Export, CLI und Hotfolder liefern bei gleichen Eingaben dieselben Bytes (8.2).
3. **Nichts geht doppelt, nichts geht verloren.** Jeder Eingang durchläuft ein Journal (Abschnitt 5). Nach Absturz oder Neustart läuft ein unterbrochener Auftrag erneut und erzeugt dieselben Bytes; ein fertiger läuft nie ein zweites Mal.
4. **Nur konfigurierte Ziele.** Netzwerkzugriffe (Webhook) und Programmaufrufe gibt es nur, wenn der Administrator sie in der Konfiguration einträgt (ADR-0012). Sidecar-Dateien und Dateinamen können keine Aktionen auslösen.
5. **Ein Besitzer je Konfiguration.** Genau ein Prozess verarbeitet eine Konfiguration (Abschnitt 9.1). Läuft der Dienst, zeigt die App nur an und steuert ihn.
6. **Keine Geheimnisse in Dateien und Protokollen.** Passwörter und Tokens stehen nie in Journal, Protokoll, Diagnosepaket oder Fehlermeldung; Datensatz-Inhalte variabler Daten auch nicht.

## 2. Bausteine
| Baustein | Inhalt |
|---|---|
| `crates/spork-automation` (Bibliothek) | Konfiguration und Prüfung, Beobachtung (Ereignisse und Polling), Stabilität, Sidecar, Dateinamen-Variablen, Warteschlange, Journal, Ausführung der CLI, Nachaktionen, Aufbewahrung, IPC-Typen, IPC-Server und IPC-Client (`AutomationClient`, Modul `ipc`). Ohne Toolkit, ohne PDF-Code. |
| `crates/spork-hotfolderd` (Programm und Bibliothek) | `spork-hotfolderd run [--config <datei>] [--service] [--address <adresse>] [--library-dir <ordner> …] [--no-user-library]` (Vordergrund, für Dienstverwaltungen; `--service` nimmt die Orte und die Adresse des Dienstes, sonst die des Benutzers, 3.1 und 9.2), `service install|uninstall|start|stop` (Windows; unter Linux und macOS Exit 2 mit Hinweis auf Unit und plist, 9.2), `tray` (Statusanzeige im Infobereich, Abschnitt 11.2), `status [--address <adresse>] [--json]` (Kurzstatus auf stdout; ohne `--address` erst die Adresse des Dienstes, dann die des Benutzers). Die Bibliothek setzt den Betrieb zusammen (Prüfung gegen die Vorlagen der Bibliothek, Dienstprotokoll, IPC-Server, Ende mit Strg+C oder SIGTERM); `spork hotfolder run` nutzt sie ebenso. Exit-Codes wie die CLI: 0 sauber beendet, 1 Konfiguration mit Fehlern, 2 falsche Argumente, 3 IO (Adresse belegt, `E_HF_OWNED`, Dienst nicht erreichbar oder andere Protokollversion bei `status`). |
| `spork hotfolder run [<hotfolders.toml>] [--address <adresse>]` (CLI) | dieselbe Laufzeit im Vordergrund, mit IPC-Server an der Adresse des Benutzers; `--library-dir` und `--no-user-library` der CLI gelten auch für die Aufträge. Ende mit `Strg+C` (laufende Aufträge werden abgebrochen und beim nächsten Start wiederholt). |
| App | Arbeitsbereich Automatisierung (Abschnitt 12). Ohne laufenden Dienst kann die App die Laufzeit im eigenen Prozess starten („Im Programm ausführen“, Abschnitt 9.2). |
Neue Abhängigkeiten (Lizenzen nach `deny.toml` prüfen): `notify` (Dateisystem-Ereignisse), `toml`, `regex`, `globset`, `windows-service` (nur Windows), `tray-icon` und `muda` (nur `tray`), `ctrlc` (Strg+C, SIGTERM, Konsolen-Ereignisse unter Windows) und `tracing-subscriber` (Dienstprotokoll). Unix-Sockets kommen aus der Standardbibliothek, die Named Pipe aus `windows-sys` (ADR-0030).

## 3. Konfiguration `hotfolders.toml`
### 3.1 Ort
| Betrieb | Windows | macOS | Linux |
|---|---|---|---|
| Dienst | `%ProgramData%\Spork Imposer\hotfolders.toml` | `/Library/Application Support/Spork Imposer/hotfolders.toml` | `/etc/spork-imposer/hotfolders.toml` |
| Benutzer (App, `spork hotfolder run` ohne Pfad) | `%APPDATA%\spork-imposer\hotfolders.toml` | `~/Library/Application Support/spork-imposer/hotfolders.toml` | `$XDG_CONFIG_HOME/spork-imposer/hotfolders.toml` (sonst `~/.config/…`) |
Der Statusordner (`state_dir`) liegt entsprechend unter `%ProgramData%\Spork Imposer\state`, `/Library/Application Support/Spork Imposer/state`, `/var/lib/spork-imposer` bzw. unter `<Datenordner des Benutzers>/spork-imposer/state` (`%APPDATA%`, `~/Library/Application Support`, `$XDG_DATA_HOME` bzw. `~/.local/share`). Ohne `state_dir` gilt dieser Ordner; die Konfiguration des Benutzers liegt entsprechend unter `<Konfigurationsordner>/spork-imposer/hotfolders.toml` (`$XDG_CONFIG_HOME` bzw. `~/.config` unter Linux).

### 3.2 Aufbau
```toml
schema_version = 1

[service]
state_dir = "…"            # Journal, Protokolle, Sperre; Standard siehe 3.1
max_parallel = 2           # Aufträge gleichzeitig über alle Hotfolder; Standard min(Kerne/2, 4), mindestens 1
poll_seconds = 5           # Polling-Intervall, auch als Rückfall bei Ereignissen
retention_days = 30        # Aufbewahrung von done/, error/, Protokollen und Journal (Abschnitt 8)
language = "de"            # Sprache der Protokolle und der CLI (--lang)
cli = ""                   # Pfad zu `spork`; leer = neben dem Dienstprogramm
library_dirs = []          # Team-Ordner der Bibliothek (--library-dir); Benutzerordner des Dienstkontos gilt immer
password_file = ""         # optional: Passwörter verschlüsselter PDFs (Format wie `--password-file`)

[[hotfolder]]
name = "broschueren"       # eindeutig, [a-z0-9_-]{1,40}; erscheint in Journal und Oberfläche
enabled = true
input_dir = "\\\\server\\druck\\ein\\broschueren"
template = "template.booklet-saddle"   # Asset-ID oder Pfad zu *.spork-template
params = { sheet = "SRA3", bleed = "3mm" }
profile = ""               # optional: Ausgabeprofil (Asset-ID)
output_dir = "…"
output_pattern = "{name}_{param.qty}x.pdf"   # optional, Abschnitt 6.3
done = { dir = "…" }       # oder: done = "delete"
error_dir = "…"
mode = "per_file"          # oder: mode = { batch = { quiet_seconds = 30, group = "(?P<group>.+)_(cover|inhalt)\\.pdf" } }
stability = { interval_seconds = 2, checks = 3, max_wait_minutes = 60 }
filter = { glob = ["*.pdf", "*.PDF"], regex = "" }
filename_vars = "(?P<qty>\\d+)x_(?P<product>\\w+)_.*\\.pdf"
sidecar = true
data = { pattern = "{name}.csv" }      # optional, variable Daten (Abschnitt 4.5)
concurrency = 1            # Aufträge dieses Hotfolders gleichzeitig
timeout_minutes = 10       # je Auftrag
memory_mb = 4096           # je Auftrag
max_file_mb = 2048         # größte Eingangsdatei
polling_only = false       # true für Netzlaufwerke ohne verlässliche Ereignisse
post_actions = [ { copy = { to = "…" } } ]
on_error = [ { webhook = { url = "https://mis.example/hook", header = "Authorization", header_env = "SPORK_HOOK_TOKEN" } } ]
```
Die Rust-Typen stehen in `spork_automation::config` (`Config`, `ServiceConfig`, `HotfolderConfig`, `Mode`, `Done`, `Action`); `spork schema hotfolders` gibt ihr JSON-Schema aus (`schema/hotfolders.schema.json`, erzeugt mit `cargo xtask gen-schema`). Unbekannte Schlüssel sind ein Fehler. Längenwerte in `params` als Text mit Einheit (`"3mm"`).

### 3.3 Prüfung
`spork_automation::config::validate(&Config, &Environment) -> Vec<Finding>` liefert Befunde mit Code, Schweregrad, Hotfolder und Feld. Fehler verhindern das Laden; Warnungen nicht.
| Code | Schwere | Bedingung |
|---|---|---|
| `E_HF_CONFIG_SYNTAX` | Fehler | TOML nicht lesbar, unbekannter Schlüssel, falscher Typ |
| `E_HF_DUPLICATE_NAME` | Fehler | zwei Hotfolder mit demselben Namen |
| `E_HF_DIR_MISSING` | Fehler | `input_dir`, `output_dir`, `error_dir` oder `done.dir` fehlt oder ist kein Ordner |
| `E_HF_DIR_OVERLAP` | Fehler | ein Ausgabe-, Erledigt- oder Fehlerordner liegt in einem Eingangsordner (auch eines anderen Hotfolders, außer als Ziel einer Verkettung), oder zwei Hotfolder teilen einen Eingangsordner |
| `E_HF_TEMPLATE` | Fehler | Vorlage nicht in der Bibliothek, Parameter unbekannt oder Wert ungültig (`spork template show` als Prüfung) |
| `E_HF_REGEX` | Fehler | `filter.regex`, `filename_vars` oder `group` nicht übersetzbar; Gruppe in `filename_vars` ist kein Parameter der Vorlage; `group` ohne Gruppe `group` |
| `E_HF_CYCLE` | Fehler | Verkettung bildet einen Kreis (Abschnitt 7.2) |
| `E_HF_ACTION` | Fehler | Nachaktion unvollständig: `run` ohne absoluten Programmpfad, `webhook` mit anderem Schema als `https` oder `http` |
| `E_HF_MAPPED_DRIVE` | Fehler im Dienst unter Windows, sonst Warnung | Pfad beginnt mit einem Laufwerksbuchstaben, der ein Netzlaufwerk ist; Windows-Dienste sehen zugeordnete Laufwerke nicht, verlangt sind UNC-Pfade |
| `W_HF_HTTP` | Warnung | Webhook mit `http` an einen anderen Rechner als `localhost` |
| `W_HF_NETWORK_EVENTS` | Warnung | `input_dir` liegt auf einem Netzlaufwerk und `polling_only` ist aus |
| `W_HF_NO_ERROR_ACTION` | Warnung | kein `on_error` und `error_dir` liegt im selben Ordner wie `input_dir` |
Texte in `resources/i18n/<lang>/hotfolder.ftl` (`hotfolder-finding-<code>`).

## 4. Eingänge
### 4.1 Erkennen
- Je Hotfolder beobachtet die Laufzeit `input_dir` **ohne Unterordner** mit `notify`. Zusätzlich läuft immer Polling im Abstand `poll_seconds` (Rückfall, auch bei `notify`-Fehlern); mit `polling_only` nur Polling.
- Kandidat ist eine Datei, die direkt in `input_dir` liegt, eine reguläre Datei ist (kein Symlink, unter Windows kein Reparse-Punkt; geprüft mit `symlink_metadata`), deren kanonischer Pfad in `input_dir` liegt und auf `filter.glob` passt (und auf `filter.regex`, wenn gesetzt).
- Nie Kandidat: Namen mit führendem `.` oder `~$`, Endungen `.part`, `.tmp`, `.crdownload`, `.download`, `.partial`, `.!ut`, Sidecar-Dateien (`*.spork.json`), Datenquellen, die `data.pattern` einem Kandidaten zuordnet.
- Ein Kandidat über `max_file_mb` geht sofort in den Fehlerpfad (`E_HF_TOO_LARGE`).

### 4.2 Stabilität
Ein Kandidat ist **stabil**, wenn Größe und Änderungszeit über `checks` aufeinanderfolgende Prüfungen im Abstand `interval_seconds` gleich bleiben und die Datei sich zum Lesen öffnen lässt; unter Windows zusätzlich ohne Freigabe für andere Schreiber (`share_mode` nur Lesen), was ein noch schreibendes Programm ausschließt. Unter macOS und Linux gibt es dieses Merkmal nicht; dort gilt nur Größe und Zeit. Gehört eine Sidecar-Datei oder Datenquelle dazu, muss auch sie stabil sein. Wird ein Kandidat nicht innerhalb `max_wait_minutes` stabil: Fehlerpfad `E_HF_UNSTABLE`. Verschwindet er vorher: vergessen, kein Journaleintrag.

### 4.3 Modus
- **`per_file`:** jeder stabile Kandidat wird ein Auftrag.
- **`batch`:** stabile Kandidaten werden gesammelt. Ohne `group` bilden alle Kandidaten eine Dateigruppe; mit `group` bilden Kandidaten mit gleichem Wert der Gruppe `group` eine Dateigruppe. Eine Dateigruppe wird ein Auftrag, sobald `quiet_seconds` lang kein neuer Kandidat für sie stabil geworden ist. Die Eingaben gehen in Namensreihenfolge (Unicode-Codepunkte, ohne Groß-/Kleinschreibung) an die CLI; die Vorlage verteilt sie mit `input_mapping` auf die Teile (cli.md Abschnitt 5).

### 4.4 Parameter
Vorrang (8.1, cli.md 5): Sidecar > Dateinamen-Variablen > `params` des Hotfolders > Standard der Vorlage. (`--set` von der Kommandozeile gibt es im Hotfolder nicht.)
- **Dateinamen-Variablen:** `filename_vars` wird auf den Dateinamen ohne Ordner angewendet (bei Dateigruppen auf den ersten Namen). Jede benannte Gruppe mit Treffer setzt den gleichnamigen Parameter als Text; die CLI prüft Art und Grenzen. Kein Treffer: keine Werte, kein Fehler.
- **Sidecar** `<name>.spork.json` neben der Eingabe (bei Dateigruppen: neben einer beliebigen; zwei verschiedene Sidecars in einer Dateigruppe: `E_HF_SIDECAR_CONFLICT`). Höchstens 64 KB. Schema `spork schema sidecar` (`schema/sidecar.schema.json`):
  | Feld | Bedeutung |
  |---|---|
  | `schema_version` | 1 |
  | `template` | andere Vorlage (Asset-ID der Bibliothek; Pfade sind nicht erlaubt) |
  | `params` | Parameterwerte (Name → Wert) |
  | `profile` | Ausgabeprofil (Asset-ID) |
  | `pages` | Seitenauswahl als Bereichsausdruck je Eingabedatei: `{ "<dateiname>": "1-8, 13" }` |
  | `output_subdir` | Unterordner unter `output_dir`, ein oder mehrere Namen ohne `..`, ohne Laufwerk und ohne führenden Trenner |
  Unbekannte Felder, Pfade außerhalb, `..` oder absolute Angaben: `E_HF_SIDECAR_INVALID`. Nachaktionen, Programme, Ziele außerhalb `output_dir` und Passwörter kann eine Sidecar-Datei nicht setzen.
- **Seitenauswahl** (`pages`): wird als `--set` auf die Seiten der Vorlage gegeben; nur wenn die CLI das kann (Abschnitt 13, Lücke H2).

### 4.5 Variable Daten
`data.pattern` nennt die Datenquelle zu einem Eingang, mit den Variablen aus 6.3 (`{name}`). Sie liegt im `input_dir`, wird mit dem Eingang stabil, mit `--data` übergeben und mit dem Eingang nach `done`/`error` verschoben. Fehlt sie, wartet der Eingang bis `max_wait_minutes`, dann `E_HF_DATA_MISSING`. Ein Auftrag erhält genau eine Datenquelle: Nennen die Eingänge eines Stapels verschiedene, endet er mit `E_HF_DATA_CONFLICT` (Gruppen nach Datenquelle bildet `group`). Datensatz-Inhalte erscheinen nie in Journal oder Protokoll (nur Anzahl der Datensätze aus der JSON-Ausgabe).

## 5. Zustandsautomat und Journal
### 5.1 Zustände eines Auftrags
```
            stabil                 Platz frei                 Exit 0 + Ergebnis verschoben
 erkannt ───────────► wartend ───────────────► läuft ─────────────────────────────► fertig
   │                     │                     │  │
   │ instabil/zu groß    │ abgebrochen         │  └─ Exit ≠ 0, Zeit/Speicher ─► Fehler
   └────────────────► Fehler ◄─────────────────┘        (nach Wiederholungen, 5.4)
```
- **erkannt** – Kandidat gefunden (noch nicht im Journal; nur im Speicher).
- **wartend** – stabil, Journaleintrag geschrieben, in der Warteschlange.
- **läuft** – Kindprozess gestartet; Eintrag mit Versuch-Nummer.
- **fertig** – Ausgaben liegen in `output_dir`, Eingänge in `done` (oder gelöscht), Nachaktionen ausgeführt.
- **Fehler** – Eingänge in `error_dir`, Fehlerprotokoll geschrieben, `on_error` ausgeführt.
Zusätzlich je Eintrag `aktion_fehlgeschlagen: true`, wenn eine Nachaktion scheiterte (der Auftrag bleibt fertig, Abschnitt 7.3).

### 5.2 Journal
- Datei `<state_dir>/journal/<hotfolder>.jsonl`, eine JSON-Zeile je Zustandswechsel, nur angehängt, nach jeder Zeile `fsync`.
- Felder: `seq` (fortlaufend je Datei), `at` (UTC, ISO 8601, Sekunden), `job` (UUID v7, beim Übergang nach wartend vergeben), `state`, `attempt`, `inputs` (je Datei Name relativ zu `input_dir`, Größe, Änderungszeit, SHA-256), `now` (Zeitpunkt „stabil“, wird als `--now` an jede Ausführung gegeben), `params` (aufgelöste Werte; Parameter der Art `Text` mit mehr als 200 Zeichen gekürzt, ihre Namen in `params_cut`; eine nach einem Neustart fortgesetzte `run`-Aktion, die einen gekürzten Parameter übergibt, scheitert, statt mit dem gekürzten Wert zu laufen), `template`, `outputs` (Pfade relativ zu `output_dir`), `exit_code`, `error` (Code und Fluent-Argumente), `issues` (Anzahl je Schweregrad), `duration_ms`, `actions` (Ergebnisse der Nach- bzw. Fehleraktionen, 7.3), `actions_planned` (Zahl der Aktionen beim Übergang nach fertig bzw. Fehler) und `action_files` (Dateien, auf die die nächste Aktion wirkt, nach einem `move` am neuen Ort) und `action_base` (nach einem `move` dessen Zielordner, zu dem die Unterordner von `action_files` gerechnet werden) und `action_names` (die Namen von `action_files` relativ zum Herkunftsordner, nach einem `move`, auch einem, das mittendrin scheiterte) und `actions_wait` (die Fehleraktionen warten, bis die Eingänge im Fehlerordner sind). Jedes Aktionsergebnis ist eine weitere Zeile mit demselben Zustand.
- Die Laufzeit liest beim Start alle Journale und baut daraus je Auftrag den letzten Zustand. Defekte letzte Zeile (Absturz beim Schreiben): verworfen.
- Komprimieren: beim Start und alle 24 h wird jede Datei ohne Einträge älter als `retention_days` neu geschrieben (temporäre Datei, dann umbenennen); Einträge laufender und wartender Aufträge bleiben immer, ebenso fertiger oder fehlgeschlagener Aufträge mit Aktionen ohne Ergebnis oder mit `actions_wait`, damit ein Neustart sie noch ausführt.

### 5.3 Ausführung eines Auftrags
1. **Bereitstellen:** Ordner `<output_dir>/.spork-staging/<job>/` anlegen (derselbe Datenträger wie das Ziel, damit Umbenennen atomar ist) mit dem Unterordner `out/` für die Dateien der CLI; die Dateien der Laufzeit (`result.json`, `commit.json`, `stopped`) liegen daneben, so dass eine Ausgabe gleichen Namens sie nicht ersetzt.
2. **Aufruf:** `spork impose --template <T> <eingaben…> -o <staging>/out --json --now <now> --lang <language> [--profile P] [--data D] --source-dir <done.dir oder input_dir> [--library-dir …] [--password-file …] [--set <param>=<wert> …] [--set /output/file_name=<muster als JSON-Text>]`; ein `--set`, das mit `/` beginnt, wirkt als JSON-Zeiger auf den instanziierten Auftrag (`cli.md` 5). Arbeitsordner = `<staging>/out`. `--source-dir` lässt Auftragstickets die Quellen dort nennen, wo sie nach dem Lauf liegen (absolut); bei `done = "delete"` ist das ihr Ort im `input_dir`, und die Verweise zeigen danach ins Leere. Ist der Name in `done.dir` belegt, wird der Eingang nummeriert, und das Ticket nennt den Namen ohne Nummer. Umgebung: nur `PATH`, `SYSTEMROOT`/`TEMP`/`TMP` (Windows), `HOME`, `TMPDIR`, `LANG` und die Variable, unter der die CLI den Benutzerordner der Bibliothek findet (`APPDATA` unter Windows, `XDG_DATA_HOME` unter Linux; unter macOS reicht `HOME`), damit der Benutzerordner des Dienstkontos gilt; keine weiteren Variablen des Dienstes.
3. **Grenzen:** Zeitlimit `timeout_minutes`, Speicherlimit `memory_mb` (Windows: Job-Objekt mit `JOB_OBJECT_LIMIT_PROCESS_MEMORY`; Linux: `setrlimit(RLIMIT_AS)`; macOS: Wächter, der alle 500 ms den Speicher des Kindes liest und es beim Überschreiten beendet). Überschritten: Prozess beenden, `E_HF_TIMEOUT` bzw. `E_HF_MEMORY`.
4. **Ergebnis:** stdout ist genau ein JSON-Objekt (cli.md 4); es wird als `result.json` in `staging` gelegt.
5. **Übernehmen** bei Exit 0: jede Datei aus `result.json.files` aus `<staging>/out` nach `output_dir` (bzw. `output_subdir`) umbenennen. Existiert das Ziel: eine einzelne Datei wird nummeriert (`name-2.pdf`); der Dienst kennt `on_conflict` des Auftrags nicht, und `ask` gilt im Hotfolder ohnehin als `number`. Hat das Ergebnis mehrere Dateien (etwa PDF und JDF, die einander nennen), werden sie nie einzeln umbenannt: Ist einer ihrer Namen belegt, kommt das ganze Ergebnis mit unveränderten Namen in den Unterordner `<Auftrags-ID>/` (ganze ID, weil ihre ersten Zeichen nur eine Zeit sind; ist auch dort ein Name belegt, `<Auftrags-ID>-2/` usw.). Führt `output_subdir` über einen vorhandenen Link oder eine Verbindung aus `output_dir` hinaus, endet der Auftrag vor dem Lauf mit `E_HF_SIDECAR_INVALID`. Dann Journal `fertig` mit `outputs`, dann Eingänge nach `done.dir` verschieben (bzw. löschen), Sidecar und Datenquelle mit. Erst danach Nachaktionen. `staging` löschen.
6. **Fehlerpfad** bei Exit ≠ 0 ohne weitere Versuche: Eingänge (mit Sidecar und Datenquelle) nach `error_dir`, daneben `<name>.error.txt` (Fehlerprotokoll, Abschnitt 10.2) und `<name>.error.json` (JSON der CLI, falls vorhanden), Journal `Fehler`, dann `on_error`. `staging` löschen.

### 5.4 Wiederholen
| Ursache | Vorgehen |
|---|---|
| Exit 1 (Prüffehler) | kein neuer Versuch: `E_HF_CHECK` mit den Fehlern der CLI |
| Exit 2 (Eingabe) | kein neuer Versuch: `E_HF_INPUT` (verschlüsselt ohne Passwort: `E_HF_ENCRYPTED`) |
| Exit 3 (IO) | bis zu drei Versuche, 30 s und 120 s Abstand; danach `E_HF_IO` |
| Exit 4, Absturz, Zeit, Speicher | ein weiterer Versuch; danach `E_HF_INTERNAL`, `E_HF_TIMEOUT` bzw. `E_HF_MEMORY` |
| Eingang verschwunden oder geändert (SHA-256 anders als im Journal) | `E_HF_INPUT_CHANGED`, kein neuer Versuch; eine Datei, die am selben Pfad ersetzt wurde, bleibt mit Sidecar und Datenquelle im `input_dir` und wird ein neuer Auftrag (das gilt für jeden Fehlschlag: verschoben wird nur, was noch die SHA-256 des Auftrags hat) |
| Datenquelle seit dem Erstellen oder Freigeben des Auftrags geändert (SHA-256 anders) | kein Versuch: der Auftrag wartet, bis die Datenquelle wieder stabil ist, und startet dann mit ihrem neuen Inhalt; die Zahl der Versuche bleibt |
Jeder Versuch ist eine neue Journalzeile `läuft` mit `attempt + 1`. Vor einem neuen Versuch steht eine Zeile `wartend` mit der Nummer des gescheiterten Versuchs, damit ein Wiederanlauf ihn nicht als unterbrochen zählt. Scheitert nur das Übernehmen der Ausgaben (5.3.5), wird es allein wiederholt (wie Exit 3), ohne die CLI erneut aufzurufen.

### 5.5 Wiederanlauf
Beim Start, je Auftrag nach seinem letzten Journalzustand:
| Zustand | Vorgehen |
|---|---|
| wartend | wieder in die Warteschlange, alte Reihenfolge, sobald Sidecar und Datenquelle wieder stabil sind (sie können sich geändert haben, während der Dienst stand); dasselbe gilt für „läuft, sonst“ |
| läuft, `staging/result.json` mit Exit 0 vorhanden | ab Schritt 5.3.5 fortsetzen (Ausgaben übernehmen), in den Unterordner, für den der Versuch lief (`staging/subdir`, beim Bereitstellen geschrieben), auch wenn Sidecar oder Datenquelle inzwischen fehlen |
| läuft, sonst | `staging` leeren, neuer Versuch. Weil `--now` aus dem Journal kommt, entstehen dieselben Bytes. Ein Beenden des Dienstes ist kein Fehlversuch (die Laufzeit hinterlässt `staging/stopped`); bleibt ein Auftrag ohne diese Marke dreimal hintereinander in „läuft“ stehen, endet er mit `E_HF_INTERNAL` |
| fertig, Eingang liegt noch im `input_dir` (gleiche SHA-256 und Änderungszeit; nur der jüngste Auftrag je Name zählt) | nur noch verschieben bzw. löschen |
| fertig, Eingang neu (andere SHA-256) | neuer Auftrag |
| Fehler, Eingang liegt noch im `input_dir` (gleiche Prüfung wie bei „fertig“) | nur noch in den `error_dir` verschieben, kein neuer Lauf; die Fehlerdateien werden nicht neu geschrieben. Ein abgewiesener Eingang ohne Prüfsumme (zu groß) gilt als derselbe, wenn Größe und Änderungszeit stimmen |
| fertig oder Fehler, Eingang schon verschoben, Sidecar oder Datenquelle noch im `input_dir` | Sidecar und Datenquelle nachziehen (in `done.dir` bzw. `error_dir`, oder löschen), wenn sie nicht jünger als der Auftrag sind (Änderungszeit nicht nach `now` des Journals) und kein anderer Auftrag oder Kandidat sie braucht; ein jüngeres Sidecar gehört zu einer Datei, die noch kommt |
| Fehler, sonst | nichts |
| fertig oder Fehler mit `actions_planned`, unabhängig vom Eingang | die Aktionen mit einer Stelle unter `actions_planned` ohne Ergebnis im Journal in der aktuellen Konfiguration ausführen, auf `action_files`; gescheiterte laufen nicht von selbst erneut (7.3). Einträge ohne `actions_planned` (vor M12c geschrieben) führen keine Aktionen aus |
Laufende Aufträge beim Beenden des Dienstes werden abgebrochen (Kindprozess beendet) und sind beim nächsten Start „läuft“ – also neu versucht. Eine laufende Aktion wird beim Beenden ebenfalls abgebrochen (ein `run`-Programm beendet, die Pausen eines Webhooks verkürzt) und bekommt kein Ergebnis; sie läuft beim nächsten Start.

## 6. Warteschlange und Ausgabe
### 6.1 Reihenfolge
Je Hotfolder FIFO nach dem Zeitpunkt „stabil“. Über die Hotfolder reihum: Ist ein Platz frei (`max_parallel`), bekommt ihn der nächste Hotfolder in Namensreihenfolge, der weniger als `concurrency` Aufträge laufen hat und einen wartenden Auftrag hat.

### 6.2 Vorlagen mit automatischer Planung (J09)
Hat die Vorlage `auto_layout: true`, ruft die CLI nach dem Instanziieren je Teil, dessen Layout aus der Vorlage stammt, die Auto-Planung auf (`spork_engine::suggest`) und übernimmt den ersten Vorschlag (`suggest::apply`). Anfrage: `part` = der Teil, `layout` = ID seines Layouts (Basis-Layout, 5.14; Marken und Ausgabe bleiben), `presses` = Presse des Basis-Layouts oder leer, `sheets` leer, `folds` = Schema des Basis-Layouts, wenn es eine Signatur ist, sonst leer, `work_styles` = Druckart des Basis-Layouts, `paper` = Papier des Teils, `top` = 1, sonst Standardwerte. Gibt es keinen gültigen Vorschlag: Exit 1 mit dem Text `cli-auto-layout-none` (Lücke H1, umgesetzt in `spork-cli`, Engine unverändert).

### 6.3 Dateinamen
- `output_pattern` setzt `/output/file_name` des Auftrags, nachdem die Hotfolder-Variablen ersetzt sind; die Variablen des Auftrags (cli.md 6, z. B. `{sheet.index}`) bleiben für die CLI stehen.
- Hotfolder-Variablen: `{name}` (Name der ersten Eingabe ohne Endung), `{ext}`, `{hotfolder}`, `{job}` (ersten 8 Zeichen der Auftrags-ID), `{date}` (`now` als `JJJJ-MM-TT`), `{time}` (`HHMMSS`), `{param.<name>}`, `{group}` (Dateigruppe). Unbekannte Variable: Prüfbefund `E_HF_PATTERN` bei der Konfigurationsprüfung.
- Zeichen, die ein System in Dateinamen verbietet, werden durch `_` ersetzt; Länge höchstens 200 Zeichen je Name.

## 7. Nachaktionen und Verkettung
### 7.1 Aktionen
| Aktion | Felder | Wirkung |
|---|---|---|
| `copy` | `to`, `subdir?` | Ausgaben in den Ordner kopieren (temporärer Name, dann umbenennen) |
| `move` | `to` | Ausgaben verschieben |
| `run` | `program` (absolut), `args` (Liste, mit Variablen aus 6.3 und `{output}`, `{outputs_dir}`), `timeout_seconds` (Standard 60) | Programm ohne Shell starten, je Auftrag einmal (bei `{output}` in `args`: je Ausgabedatei); Umgebung wie 5.3; stdout/stderr gekürzt auf 4 KB ins Protokoll; Exit ≠ 0 = gescheitert |
| `webhook` | `url`, `header?`, `header_env?`, `timeout_seconds` (Standard 10) | `POST` mit JSON `{ hotfolder, job, state, inputs: [Namen], outputs: [relative Pfade], issues: {error, warning, info}, error? }`; Kopfzeile `header` mit dem Wert der Umgebungsvariable `header_env` des Dienstes (nie in Konfiguration, Journal oder Protokoll); drei Versuche mit 5 s und 30 s Abstand; Status ≥ 300 = gescheitert |
| `chain` | `hotfolder` | Ausgaben in den `input_dir` des genannten Hotfolders legen: erst unter `.spork-<Auftrags-ID>.part`, dann umbenennen (so sieht die Stabilitätserkennung nur fertige Dateien) |
`on_error` kennt dieselben Aktionen; `copy`/`move`/`chain` wirken dort auf die Eingänge im `error_dir`.
- Die Aktionen eines Auftrags laufen nacheinander in einem eigenen Faden, ohne die Warteschlange aufzuhalten. Ein gescheiterter Schritt hält die folgenden nicht auf.
- `copy` und `move` behalten Unterordner der Ausgaben (`output_subdir`) bei, auch über ein vorangehendes `move` hinweg; ein belegter Name bekommt eine Nummer (`name-2.pdf`). `chain` legt nur den Dateinamen in den Eingangsordner. Die Wahl des freien Namens und das Umbenennen geschehen für alle Aufträge nacheinander, auch gegenüber dem Übernehmen von Ausgaben (dort die Wahl des Ordners für das ganze Ergebnis und alle seine Dateien in einem Schritt) und dem Schreiben von Fehlerdateien; der temporäre Name ist `.spork-<Auftrags-ID>.part`: zwei Aufträge, die denselben Namen in einen Ordner kopieren, überschreiben einander nicht, und ein langer gültiger Ausgabename sprengt nicht die Längengrenze des Dateisystems.
- Fehleraktionen wirken auf die Eingänge im Fehlerordner. Gelingt das Verschieben dorthin nicht, warten sie (`actions_wait`), bis ein späterer Versuch die Eingänge hinbringt, auch über einen Neustart hinweg, und laufen dann auf den neuen Pfaden. Eingänge, die schon ein früherer Versuch hinbrachte, zählen mit; ihre Pfade stehen sofort in `action_files`.
- Kann die Journalzeile eines Aktionsergebnisses nicht geschrieben werden, versucht die Laufzeit es bei jedem Takt erneut, auch nach dem Ende der Aktionen und beim Stopp.
- Ein Stopp während der Pause eines `webhook` beendet die Versuche; die Aktion bleibt ohne Ergebnis und läuft beim nächsten Start (5.5).
- `webhook`: Weiterleitungen werden nicht verfolgt (Status 3xx = gescheitert), damit die Kopfzeile keinen anderen Rechner erreicht. Ein Proxy des Dienstkontos (`HTTPS_PROXY`, `HTTP_PROXY`, `NO_PROXY`) gilt. Fehlt `header_env` in der Umgebung oder ist sie leer, scheitert die Aktion ohne Anfrage. Das Zeitlimit gilt je Versuch (ADR-0029).

### 7.2 Verkettung
Ein Kreis ist ein Pfad Hotfolder → `chain` → … zurück zum ersten (auch über `copy`/`move` in einen Eingangsordner). Die Prüfung sucht ihn als Graph über alle `post_actions` und `on_error`; er ist ein Fehler `E_HF_CYCLE` mit der Kette im Text.

### 7.3 Scheitern
Scheitert eine Nachaktion, bleibt der Auftrag fertig; das Journal vermerkt `actions: [{ index, ok, message }]`, `last_error` des Hotfolders nennt sie, das Auftragsprotokoll bekommt eine Zeile, die Liste zeigt ⚠ und „Nachaktion gescheitert“. „Nachaktionen wiederholen“ (Abschnitt 12.4) führt nur die gescheiterten erneut aus.

## 8. Aufbewahrung
Alle 24 h und beim Start löscht die Laufzeit in `done.dir`, `error_dir` und `<state_dir>/logs/` Dateien, deren Änderungszeit älter als `retention_days` ist, und komprimiert das Journal (5.2). Nur Dateien, die der Hotfolder selbst dort abgelegt hat (Name eines Eingangs im Journal, auch nummeriert `name-2.pdf`, sein Sidecar und seine Fehlerdateien), werden gelöscht; fremde Dateien bleiben. Die Namen werden vor dem Komprimieren gelesen. Bleibt eine Datei eines Auftrags liegen, den das Komprimieren entfernen würde (eine abgelaufene, etwa unter Windows gesperrt, oder eine jüngere, weil ein Eingang erst später verschoben wurde), wird sein Journal in diesem Lauf nicht komprimiert, damit die Datei beim nächsten Lauf noch als seine gilt. Dateien, auf die noch ausstehende Aktionen wirken (`action_files`, bei Fehleraktionen auch die Eingänge im Fehlerordner), bleiben, bis die Aktionen gelaufen sind, auch die eines anderen Hotfolders, der denselben Ordner nutzt. Datenquellen stehen nicht im Journal und bleiben. Beim Verschieben nach `done.dir` bzw. `error_dir` setzt die Laufzeit die Änderungszeit auf jetzt, damit die Frist ab dem Verschieben zählt. In `logs/<hotfolder>` werden alte Protokolle gelöscht und leer gewordene Tagesordner entfernt. `retention_days = 0` schaltet das Löschen ab.

## 9. Betrieb
### 9.1 Ein Besitzer
Die Laufzeit hält `<state_dir>/owner.lock` mit `File::try_lock` (exklusiv) für ihre ganze Laufzeit und schreibt hinein: Programm, PID, Rechner, Startzeit (keine Umgebungsdaten). Ist die Sperre vergeben, startet sie nicht (`E_HF_OWNED`, mit dem Inhalt der Datei). Weil eine Sperre unter Windows auch das Lesen der Datei verhindert, steht derselbe Inhalt zusätzlich in `<state_dir>/owner.json`; die App liest diese Datei, um den Besitzer zu zeigen.

### 9.2 Betriebsarten
| Art | Start | IPC-Adresse |
|---|---|---|
| Windows-Dienst | `spork-hotfolderd service install` (vom Installer, als Administrator): Dienstname `SporkImposerHotfolder`, Starttyp automatisch (verzögert), Konto `LocalService` mit eigener Dienst-SID (`NT SERVICE\SporkImposerHotfolder`, Typ uneingeschränkt), Neustart nach 60 s bei bis zu drei Fehlschlägen am Tag (auch bei Ende mit Fehlercode), legt die Gruppe „Spork Imposer Operators“ an und gibt `%ProgramData%\Spork Imposer` eine geschützte DACL (System und Administratoren voll, Dienst-SID Ändern, Bediener Lesen). Ein anderes Konto (für Freigaben im Netz nötig) setzt der Administrator in der Dienstverwaltung; die Ordnerrechte hängen an der Dienst-SID und bleiben gültig. Der Dienststeuerungs-Manager startet `spork-hotfolderd service host` (verborgen); Stopp und Herunterfahren beenden die Laufzeit wie SIGTERM. `service uninstall` stoppt und entfernt den Dienst, Gruppe und Datenordner bleiben | Named Pipe `\\.\pipe\spork-imposer-hotfolder` |
| systemd | `packaging/linux/spork-hotfolderd.service` (System, Benutzer und Gruppe `spork-imposer` aus `spork-imposer.sysusers`, `RuntimeDirectory`/`StateDirectory`/`ConfigurationDirectory` = `spork-imposer`, Socket-Ordner `0770`, `ProtectSystem=strict`, Schreibrechte für `/etc/spork-imposer` und per Drop-in für die Ordner der Hotfolder, `KillMode=mixed`) und `spork-hotfolderd.user.service` (Benutzerdienst) | Unix-Socket `/run/spork-imposer/hotfolder.sock` bzw. `$XDG_RUNTIME_DIR/spork-imposer/hotfolder.sock` |
| launchd | `packaging/macos/spork-imposer.hotfolderd.plist` (LaunchAgent, Label `spork-imposer.hotfolderd`, Neustart nach Ende mit Fehler); ein LaunchDaemon mit `run --service` läuft als root, weil `/var/run` bei jedem Start leer ist | Unix-Socket `/var/run/spork-imposer/hotfolder.sock` bzw. `$TMPDIR/spork-imposer/hotfolder.sock` |
| Vordergrund | `spork hotfolder run` oder `spork-hotfolderd run` | Benutzerdienst-Adresse |
| In der App | Arbeitsbereich Automatisierung › „Im Programm ausführen“ (nur wenn kein Dienst läuft und die Sperre frei ist); endet mit der App | keine (die App spricht direkt mit der Laufzeit über dieselbe Schnittstelle `AutomationClient`) |
Zugriff auf Socket und Pipe: nur das Dienstkonto und die Gruppe `spork-imposer` (Unix: Modus `0660`, Gruppe; Windows: DACL für Dienstkonto, Administratoren und die lokale Gruppe „Spork Imposer Operators“). Die Installationsdoku `docs/user/hotfolder-service.md` nennt die Schritte je System. Die Units, die plist und `spork-imposer.sysusers` prüft der Test `crates/spork-hotfolderd/tests/packaging.rs` gegen die Orte und Adressen des Programms; den Windows-Dienst installiert, startet, fragt, stoppt und entfernt `tests/windows_service.rs` auf dem Windows-Runner der CI (`SPORK_WINDOWS_SERVICE_TEST=1`).

### 9.3 Steuerung aus der App
- **Dienst starten/stoppen** (`automation.service_start`/`_stop`): Windows über den Dienststeuerungs-Manager (`spork-hotfolderd service start|stop` neben der App, gestartet mit `Start-Process -Verb RunAs`, also mit Rückfrage des Systems nach Administratorrechten); Linux `systemctl --user start|stop spork-hotfolderd` für den Benutzerdienst, beim Systemdienst ein Hinweis mit dem Befehl zum Kopieren (`sudo systemctl start|stop spork-hotfolderd`); macOS `launchctl bootstrap gui/<uid> <plist>` (Fehler „schon geladen“ zählt nicht) und `launchctl kickstart gui/<uid>/spork-imposer.hotfolderd` bzw. `launchctl bootout gui/<uid>/spork-imposer.hotfolderd` für den LaunchAgent, beim LaunchDaemon Hinweis. Ob ein Dienst installiert ist, sieht die App an `sc.exe query SporkImposerHotfolder`, an den Unit-Dateien in den Suchpfaden von systemd und an den plist-Dateien. Ohne installierten Dienst: Angebot „Im Programm ausführen“; läuft ein Dienst in einem Terminal (`spork hotfolder run`), sagt die App, dass er dort mit Strg+C endet. Ob die Verbindung zum Benutzerdienst gehört, sieht die App daran, dass die Unit bzw. der LaunchAgent gerade läuft (`systemctl --user is-active`, `launchctl print` mit `state = running`); sonst gilt sie als Terminal. Laufen die Hotfolder im Programm, beendet „Dienst stoppen“ diese Laufzeit. Ergebnisse und Fehler stehen als Toast da.
- **Im Programm ausführen** (`automation.run_in_app`): nur ohne Verbindung; die Laufzeit nimmt die Konfiguration des Benutzers (fehlt sie, legt die App eine leere mit `schema_version` an), `spork` neben der App und die Bibliothek des Benutzers. Ist der Zustandsordner belegt (`E_HF_OWNED`), meldet ein Toast den Grund.
- Die App sieht beim Start einmal still nach einem Dienst (erst die Adresse des Dienstes, dann die des Benutzers). Antwortet einer oder ist der Arbeitsbereich Automatisierung (bzw. eines seiner Panels) offen, verbindet sie sich und versucht es alle 10 s erneut, solange keine Verbindung besteht; der Status steht dann in der Statusleiste („Hotfolder ●“, 11.1). Eine Verbindung endet, wenn ihre Benachrichtigungen enden (Dienst gestoppt, Verbindung abgebrochen); ein Toast meldet das, außer nach „Dienst stoppen“.

## 10. IPC und Protokolle
### 10.1 IPC
- JSON-RPC 2.0, eine Nachricht je Zeile (UTF-8, `\n`), höchstens 1 MB je Nachricht an den Dienst; Antworten und Benachrichtigungen bis 16 MB (eine größere Antwort wird zum Fehler `io`). Versionsprüfung mit `hello { client_version, protocol: 1 }` → `{ server_version, protocol, owner }`; andere Protokollversion: Verbindung wird beendet, die App zeigt „Dienst hat eine andere Version“.
- **Verbindung:** Die erste Nachricht ist `hello`; auf jede andere antwortet der Dienst mit `invalid-params` und schließt die Verbindung. Nennt `hello` ein anderes Protokoll, antwortet er mit seinem und schließt. Aufrufe einer Verbindung laufen nacheinander. Nach `subscribe` (Antwort `{}`) trägt die Verbindung nur noch Benachrichtigungen, der Dienst liest dort nichts mehr; Aufrufe gehen über eine weitere Verbindung. Eine Zeile über 1 MB oder eine, die kein JSON ist, beantwortet er mit `-32700` und schließt. JSON-RPC-Codes: `-32700` Zeile nicht lesbar, `-32600` keine gültige Anfrage, `-32601` unbekannte Methode, `-32602` falsche Parameter (`data.code` = `invalid-params`), `-32000` alle Fehler der Methoden (mit `data.code`, bei `invalid-config` auch `data.findings`). Benachrichtigungen sind JSON-RPC-Notifications ohne `id`.
- **Adressen:** wie 9.2. Für den Benutzer unter Windows `\\.\pipe\spork-imposer-hotfolder-<Benutzername>`; unter Linux ohne `XDG_RUNTIME_DIR` `<Datenordner>/spork-imposer/run/hotfolder.sock`; unter macOS ohne `TMPDIR` ebenso. `--address` setzt eine andere (Tests, mehrere Konfigurationen eines Benutzers). Antwortet an der Adresse schon ein Dienst, startet der zweite nicht (`E_HF_IO`, „Adresse belegt“); eine verwaiste Socket-Datei wird ersetzt, eine andere Datei an ihrer Stelle nicht.
- **Zugriffsschutz:** Unix: Der Ordner des Sockets gehört dem Prozess und bekommt `0700` (Benutzer) bzw. `0770` (Dienst), der Socket `0600` bzw. `0660`. Die Gruppe ist die des Dienstprozesses (`Group=spork-imposer` in der Unit, M12d3). Einen Ordner, den der Dienst selbst anlegt, setzt er auf diese Rechte; einen vorhandenen Ordner ändert er nie, er nimmt ihn nur, wenn er dem eigenen Konto gehört und niemandem mehr erlaubt (sonst startet er nicht, etwa bei `/tmp` oder einer Freigabe). Die Adresse wird belegt, bevor die Laufzeit startet: Ein zweiter Dienst an derselben Adresse berührt weder Status noch Eingänge. Windows: DACL `D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;OW)` (System, Administratoren, Besitzer), die erste Instanz exklusiv (`FILE_FLAG_FIRST_PIPE_INSTANCE`, gegen eine fremde Pipe gleichen Namens), entfernte Clients abgelehnt (`PIPE_REJECT_REMOTE_CLIENTS`). Für den Dienst (`--service`) kommt `(A;;0x12008b;;;<SID>)` der Gruppe „Spork Imposer Operators“ dazu, wenn die Gruppe besteht: Lesen und `FILE_WRITE_DATA`, aber nicht `FILE_CREATE_PIPE_INSTANCE` (Teil von generischem Schreiben), damit Bediener keine eigene Instanz unter dem Namen des Dienstes anlegen. Clients öffnen die Pipe mit denselben Rechten.
- **Ende:** Strg+C, SIGTERM oder das Konsolen-Ereignis unter Windows schließen den IPC-Server, beenden die Laufzeit (laufende Versuche werden beim nächsten Start wiederholt, 5.5), löschen die Socket-Datei und enden mit Code 0. Offene Verbindungen enden mit dem Prozess; Aufrufe danach bekommen `unavailable`.
- Methoden:
| Methode | Antwort | Zweck |
|---|---|---|
| `status` | `{ owner, config_path, config_hash, state_dir, hotfolders: [{ name, enabled, state, waiting, running, done_24h, errors_24h, last_error? }] }` | Übersicht; `config_path` und `state_dir` absolut, wie der Dienst sie aufgelöst hat; `state` = `watching`, `paused`, `polling`, `error` (Ordner nicht erreichbar); ein abgeschalteter Hotfolder (`enabled = false`) steht als `paused` |
| `list_jobs { hotfolder?, states?, since?, before_seq?, limit }` | `{ jobs: [Eintrag mit `hotfolder`], more }` | Warteschlange und Protokoll: je Auftrag seine letzte Journalzeile, neueste zuerst (nach `at`, dann `seq`), `limit` Standard 100, höchstens 500; `before_seq` zählt je Hotfolder und braucht `hotfolder` |
| `get_job { hotfolder, job }` | Eintrag mit allen Journalzeilen und dem Protokolltext | Details |
| `pause { hotfolder }` / `resume { hotfolder }` | `{}` | Beobachten anhalten (laufende Aufträge laufen zu Ende) |
| `cancel { hotfolder, job }` | `{}` | wartend: aus der Warteschlange in den Fehlerpfad (`E_HF_CANCELLED`); läuft: Kindprozess beenden, dann ebenso |
| `retry { hotfolder, job }` | `{ job: <neu> }` | Eingänge eines fehlgeschlagenen Auftrags mit Sidecar und Datenquelle aus `error_dir` zurück in den `input_dir`, unter ihren ursprünglichen Namen. Wo jede Datei im `error_dir` liegt (ein dort belegter Name bekommt eine Nummer), hält die Fehlerzeile im Journal fest (`error_files`); ein Eingang muss noch den Inhalt haben, den der Auftrag gelesen hat, und sein Name darf im `input_dir` nicht belegt sein; sie durchlaufen die Stabilitätsprüfung, und der Auftrag, den sie bilden, bekommt die genannte Kennung und im Journal `retry_of` = alter Auftrag. Nicht erlaubt, solange Fehleraktionen laufen oder warten oder ein Eingang nicht mehr im `error_dir` liegt. Zurückgelegte Eingänge bündeln nur untereinander. Bildet ein Auftrag nicht genau die angekündigten Eingänge (der Modus wurde inzwischen geändert), bekommt er eine eigene Kennung mit `retry_of`. Verschwindet ein zurückgelegter Eingang vor der Stabilität oder wird er durch eine andere Datei ersetzt (anderer Inhalt, bei nie gelesenen Eingängen andere Größe), gilt die Datei gleichen Namens als neue Lieferung ohne `retry_of`. Vor dem Verschieben schreibt `retry` eine Zeile des alten Auftrags mit `retried` = neue Kennung ins Journal: Ein Neustart, bevor der neue Auftrag entsteht, lässt die zurückgelegten Eingänge im `input_dir` und vergibt die angekündigte Kennung weiter. Ein unterbrochenes Zurücklegen holt nach dem Neustart die übrigen Dateien nach; scheitert das, gehen die Eingänge als Ganzes ins `error_dir` zurück. Scheitert eine Verschiebung schon beim `retry`, werden die bisherigen zurückgenommen |
| `retry_actions { hotfolder, job }` | `{}` | gescheiterte Nach- bzw. Fehleraktionen erneut, in ihrer Reihenfolge, auf den Dateien dort, wo sie nach der letzten Aktion liegen |
| `get_config` | `{ toml, hash, base_dir? }` | Konfiguration lesen; `base_dir` ist der Arbeitsordner des Dienstes, gegen den er relative Ordnerpfade auflöst |
| `validate_config { toml }` | `{ findings }` | Prüfung nach 3.3, ohne zu speichern |
| `save_config { toml, base_hash }` | `{ hash, findings }` | atomar schreiben und neu laden, wenn keine Fehler (sonst `invalid-config` mit den Befunden, die Datei bleibt); anderer `base_hash` als die Datei: Fehler `conflict`. Neu laden beendet die Laufzeit und startet sie mit der neuen Konfiguration; laufende Versuche werden danach wiederholt (5.5). Startet die neue nicht, läuft die alte weiter (`io`) |
| `test_file { hotfolder, path }` | `{ candidate, reasons, params, template, sidecar?, outputs? }` | „Diese Datei würde verarbeitet als …“: Filter, Stabilität (eine Prüfung), Parameter mit Herkunft (`sidecar`, `file_name`, `hotfolder`), geplante Ausgabedateien relativ zum `output_dir` mit `output_pattern` und dem `output_subdir` des Sidecars, wie ein Auftrag sie bildet (über `spork impose --dry-run`, Lücke H2; scheitert der Probelauf, `output_error` mit seinem Bericht). `reasons`: `not-direct-child`, `not-regular-file`, `not-unicode`, `outside-input`, `hidden`, `temporary`, `sidecar`, `no-glob-match`, `no-regex-match`, `data-source` (Datenquelle eines anderen Eingangs, die Suche lässt sie aus), `too-large`, `locked`, `sidecar-invalid` |
| `subscribe` | Benachrichtigungen `job_changed { hotfolder, entry }`, `status_changed { status }` | Live-Anzeige |
- Fehler: JSON-RPC-Fehler mit `data.code` aus `conflict`, `invalid-config`, `no-such-hotfolder`, `no-such-job`, `not-allowed` (Zustand passt nicht, auch für einen abgeschalteten Hotfolder), `io`, `invalid-params`, `unavailable` (Laufzeit läuft nicht). Texte `hotfolder-error-<code>`.
- Im Prozess beantwortet `spork_automation::control::Service` dieselben Methoden über die Schnittstelle `AutomationClient` (App „Im Programm ausführen“); der Dienst trägt sie über IPC.

### 10.2 Protokolle
- Je Auftrag eine Textdatei `<state_dir>/logs/<hotfolder>/<JJJJ-MM-TT>/<job>.log` in `language`: Eingänge (Namen, Größen), Vorlage, Parameter mit Herkunft (Sidecar, Dateiname, Hotfolder, Vorlage), Aufruf der CLI ohne Passwortdatei-Inhalt, Meldungen der CLI (Code, Text, Ort), Ausgaben, Nachaktionen, Dauer. Das Fehlerprotokoll `<name>.error.txt` im `error_dir` ist eine Kopie davon (ohne die Zeilen der Aktionen, die erst danach laufen). Der Tag ist der Tag, an dem der Auftrag stabil wurde (UTC). Bei variablen Daten fehlen Meldungstexte und Werte.
- Dienstprotokoll über `tracing` (rotierend, `<state_dir>/logs/service.log`, 10 × 10 MB; im Vordergrund zusätzlich auf stderr): Start (Version, Konfiguration, Adresse), Ende, Verbindungen (ohne Inhalte), Zustände der Aufträge (Hotfolder, Kennung, Zustand, Fehlercode), Warnungen der Laufzeit. Ohne Parameterwerte und Dateiinhalte.
- Verboten in allen Protokollen: Umgebungsvariablen, Passwörter, Webhook-Kopfwerte, Inhalte von Datensätzen.

## 11. Statusanzeige
### 11.1 In der App
Statusleiste: „Hotfolder ●“ mit Zustand (verbunden und alle beobachtet / angehalten / Fehler / nicht verbunden) als Symbol und Text; Klick öffnet den Arbeitsbereich Automatisierung, auch ohne Auftrag. „Fehler“, sobald ein Eingangsordner nicht lesbar ist, vor „angehalten“, sobald ein aktiver Hotfolder angehalten ist (deaktivierte zählen nicht); nur Polling zählt als beobachtet. Das Feld fehlt, bis ein Dienst geantwortet hat oder der Arbeitsbereich geöffnet wurde.

### 11.2 Im Infobereich (`spork-hotfolderd tray`)
Eigenes kleines Programm im Benutzerkonto ohne GPU (`tray-icon`, `muda`), Autostart auf Wunsch (Einstellung im Arbeitsbereich Automatisierung; Windows-Registrierung `Run`, macOS LaunchAgent, Linux XDG-Autostart). Symbol mit vier Zuständen (bereit, arbeitet, Fehler seit dem letzten Öffnen, nicht verbunden), Tooltip mit Text. Menü: Status je Hotfolder (wartend/läuft/Fehler), „Spork Imposer öffnen“ (Arbeitsbereich Automatisierung), „Alle anhalten“/„Alle fortsetzen“, „Protokollordner öffnen“, „Beenden“ (beendet nur die Anzeige). Benachrichtigung des Systems bei einem neuen Fehler (abschaltbar).
- **Umsetzung (M12e4a):** Unter Windows und macOS läuft das Symbol in der Ereignisschleife von `winit`, unter Linux als StatusNotifierItem über D-Bus (`tray-icon` mit `ksni`, ohne GTK); ohne Sitzungsbus endet `tray` mit einer Meldung. Ein eigener Thread fragt alle 2 s `status` ab (zuerst den Systemdienst, dann den Dienst des Benutzers, oder `--address`) und führt `pause`/`resume` für das Menü aus. Zustände: „nicht verbunden“ ohne Antwort; „Fehler“, wenn ein aktiver Eingangsordner nicht lesbar ist oder seit dem letzten Öffnen ein Auftrag fehlschlug; „arbeitet“, wenn Aufträge warten oder laufen; sonst „bereit“. Ein neuer Fehler ist ein Anstieg von `errors_24h` eines Hotfolders gegenüber der vorigen Abfrage; die erste Abfrage nach dem Verbinden setzt nur die Zählung. Als geöffnet gilt ein Klick auf das Symbol oder die Wahl einer Menüzeile. Die erste Menüzeile nennt den Zustand, danach folgt je Hotfolder eine Zeile (z. B. „flyer: 1 läuft, 2 wartend, 1 Fehler in 24 h“). „Alle anhalten“ hält jeden aktiven Hotfolder an, der nicht angehalten ist; sobald alle aktiven angehalten sind, heißt die Zeile „Alle fortsetzen“. „Protokollordner öffnen“ öffnet `logs` im Zustandsordner der Konfiguration des antwortenden Dienstes. „Spork Imposer öffnen“ startet `spork-app --workspace automation` neben dem Programm; läuft die App schon, nimmt sie den Wunsch über die Nachricht der zweiten Instanz an (`files.md` 13.1, Feld `workspace`, nur Arbeitsbereiche ohne Auftrag). Benachrichtigungen schaltet `notifications = false` in `tray.toml` im Konfigurationsordner des Benutzers ab. Sprache: Locale-Variablen, sonst die Sprache des Benutzers unter Windows und macOS, sonst Englisch. Symbole: im Code gezeichnet (Kreis in der Zustandsfarbe mit Punkt, zwei Balken, Ausrufezeichen; „nicht verbunden“ als grauer Ring).
- **Umsetzung (M12e4b):** Das Panel Hotfolder zeigt unten den Abschnitt „Infobereich“ mit zwei Einstellungen, auch ohne verbundenen Dienst. „Beim Anmelden im Infobereich anzeigen“ schreibt oder entfernt den Autostart-Eintrag des Benutzers; er startet `spork-tray` neben der App, ein zweites Programm des Dienst-Crates, das unter Windows ohne Konsolenfenster läuft (`spork-hotfolderd tray` öffnet dort eines) und sonst dasselbe tut. Einträge: Windows der Wert „Spork Imposer“ unter `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run` (Programm in Anführungszeichen); macOS `~/Library/LaunchAgents/spork-imposer.tray.plist` (`RunAtLoad`); Linux `$XDG_CONFIG_HOME/autostart/spork-imposer-tray.desktop` (sonst `~/.config`). Der Haken zeigt, ob der Eintrag da ist. Fehlt `spork-tray` neben der App, wird kein Eintrag geschrieben und das Panel sagt es. „Bei neuem Fehler benachrichtigen“ schreibt `notifications` in `tray.toml`; andere Schlüssel bleiben. Ein Fehler beim Schreiben steht unter den Einstellungen, der Haken bleibt wie er war. Unter macOS zeigt das Symbol kein Dock-Symbol (Aktivierungsrichtlinie „Accessory“).

## 12. Arbeitsbereich Automatisierung (App)
Panels nach `ui/README.md` Abschnitt 2, mit den `PanelId`s aus `ui/shell.md` 3.2: `hotfolders` (12.1), `rule_editor` (12.2), `queue` (12.3), `log` (12.4), `cli_generator` (12.5); Arbeitsbereich-ID `automation`. Daten nur über `AutomationClient` (IPC oder Laufzeit im Programm). Standard-Anordnung: links Hotfolder-Liste, Mitte Warteschlange/Protokoll als Reiter, rechts Regel-Editor, unten CLI-Befehlsgenerator (eingeklappt).

### 12.1 Hotfolder-Liste
- **Daten:** `status`, Benachrichtigungen aus `subscribe`.
- **Aufbau:** je Hotfolder Zeile mit Zustandssymbol und Text, Name, Eingangsordner (gekürzt, ganzer Pfad im Tooltip), wartend/läuft, Fehler in 24 h. Kopfzeile: Dienstzustand und Besitzer (aus `owner.lock`), Schaltflächen Dienst starten/stoppen bzw. „Im Programm ausführen“.
- **Aktionen:** neu (`panel.hotfolders.new`: neuer Eintrag im Editor mit Vorgaben), duplizieren, löschen (aus der Konfiguration, mit Bestätigung – nicht umkehrbar über Rückgängig), anhalten/fortsetzen (`pause`/`resume`), Eingangsordner öffnen.
- **Zustände:** nicht verbunden („Kein Hotfolder-Dienst verbunden“ + Aktionen Start / Im Programm ausführen); leer („Noch keine Hotfolder“ + „Hotfolder anlegen“); Konfiguration fehlerhaft (Befunde oben, Liste schreibgeschützt).

### 12.2 Regel-Editor
- **Aufbau:** Formular über alle Felder eines `[[hotfolder]]` aus 3.2 in Gruppen: Allgemein (Name, aktiv), Eingang (Ordner, Filter, Modus, Stabilität, nur Polling, Größe), Vorlage (Vorlage aus `list_templates` der Session, Parameter als Felder nach `ParamKind`, Ausgabeprofil), Dateinamen (Dateinamen-Variablen mit Live-Test an einem Beispielnamen, Sidecar an/aus), Ausgabe (Ordner, Muster mit Vorschau, Erledigt/Löschen, Fehlerordner), Variable Daten, Grenzen (gleichzeitig, Zeit, Speicher), Nachaktionen und Fehleraktionen (Liste, je Art eigenes Formular). Die `[service]`-Werte stehen auf einer eigenen Seite „Dienst“. Umsetzung in zwei Teilen (`10-meilensteine.md`): M12e3a Gruppen bis Grenzen, Prüfung, Testlauf, Speichern; M12e3b Formulare für Nachaktionen, Fehleraktionen und Variable Daten sowie die Seite „Dienst“.
- **Aktionen und Dienst (M12e3b):** Jede Aktion ist ein nummerierter „Schritt“ mit Art (Auswahl), eigenen Feldern, ↑/↓, Entfernen und ihren Befunden; „Schritt hinzufügen“ bietet die Arten an. Ein Wechsel zwischen Kopieren und Verschieben behält den Zielordner. Die Seite „Dienst“ ist ein Eintrag der Hotfolder-Auswahl im Kopf des Editors; ihre Werte gehören zum selben Entwurf, werden mit ihm geprüft und gespeichert. `[service]` wird wie die Hotfolder geschrieben: unverändert bleibt es Zeichen für Zeichen, ein geänderter Schlüssel behält Platz und Kommentar, ein neuer Schlüssel wird nur geschrieben, wenn er vom Standard abweicht, eine neue Tabelle steht vor den Hotfoldern.
- **Schreiben:** Nur geänderte `[[hotfolder]]`-Tabellen werden neu geschrieben (feste Schlüsselfolge, Kommentar über der Tabelle bleibt); unveränderte Hotfolder, Kommentare und `[service]` bleiben Zeichen für Zeichen erhalten.
- **Prüfung live:** jede Änderung → `validate_config` mit dem ganzen Entwurf (entprellt 300 ms); Befunde am Feld (⚠ mit Text unter dem Feld) und in einer Liste oben.
- **Testlauf:** Feld „Datei testen“ (Systemdialog oder Ablegen) → `test_file`; Ergebnis als Satz „Diese Datei würde verarbeitet als …“ mit Vorlage, Parametern und ihrer Herkunft, geplanten Ausgabedateien, oder dem Grund, warum nicht (Filter, Größe, Sidecar ungültig).
- **Speichern:** `save_config` mit `base_hash`; `conflict` → Hinweis „Die Konfiguration wurde inzwischen geändert“ mit „Neu laden“ (Entwurf geht verloren) oder „Entwurf behalten“. Die Konfiguration hat keinen Verlauf im Auftragssinn; „Verwerfen“ lädt den gespeicherten Stand.
- **Beenden mit Entwurf:** Hat der Entwurf ungespeicherte Änderungen oder wird er gerade gespeichert, fragt das Beenden (Menü und Schließknopf des Fensters, auch ohne offenen Auftrag) vor den Aufträgen: „Die Regeln der Hotfolder haben Änderungen, die nicht gespeichert sind.“ mit „Abbrechen“ (Fokus, das Programm bleibt) und „Verwerfen und beenden“. Gespeichert wird im Regel-Editor, weil zum Speichern die Prüfung des Dienstes gehört. Abnahmetest: Feld ändern, `file.quit` → Frage; „Abbrechen“ → Programm bleibt, Entwurf unverändert; erneut `file.quit`, „Verwerfen und beenden“ → Programm endet.

### 12.3 Warteschlange
- **Daten:** `list_jobs { states: [wartend, läuft] }`, Benachrichtigungen.
- **Aufbau:** Tabelle Hotfolder, Eingänge, Zustand (Symbol + Text), Versuch, seit, Fortschritt (unbestimmt). **Aktionen:** abbrechen (`cancel`).

### 12.4 Protokoll
- **Daten:** `list_jobs` mit Filtern (Hotfolder, Zustand, Zeitraum, Text in Dateinamen), seitenweise (500).
- **Aufbau:** Tabelle Zeit, Hotfolder, Eingänge, Zustand, Dauer, Meldungen (Anzahl je Schweregrad), Ausgaben; Auswahl zeigt rechts Details aus `get_job` (Journalzeilen, Protokolltext, Ausgaben mit „Im Ordner zeigen“). **Aktionen:** erneut versuchen (`retry`, nur Fehler), Nachaktionen wiederholen (`retry_actions`), Protokoll öffnen, Eingangs-/Fehlerordner öffnen.
- **Statistik** (Reiter): je Hotfolder fertig/Fehler in 24 h, 7 und 30 Tagen, mittlere Dauer, häufigste Fehlercodes – berechnet in der App aus `list_jobs`.

### 12.5 CLI-Befehlsgenerator
Vorlage und Parameter wählen (wie 12.2), Eingabedateien und Ausgabeordner als Platzhalter oder echte Pfade → fertiger Aufruf `spork impose --template … --set …` zum Kopieren; Schalter für `--json`, `--now`, `--profile`. Derselbe Text wie `automation.copy_cli` für einen offenen Auftrag (dort mit dem Auftrag statt der Vorlage). Leere Felder ergeben Platzhalter in spitzen Klammern (`"<Vorlage>"`, `"<Eingabe.pdf>"`, `"<Ausgabeordner>"`), in Anführungszeichen, damit die Shell sie nicht als Umleitung liest; Pfade werden für das System gequotet. Eingaben kommen aus dem Systemdialog, durch Ablegen auf das Panel oder als Zeilen; „Kopieren“ legt den Aufruf in die Zwischenablage. Der Zustand des Formulars lebt in der Sitzung des Programms und wird nicht gespeichert.
- **Umsetzung (M12e5):** `automation.copy_cli` gibt den Aufruf, mit dem der Export der App schreibt (Plan 8.2): `spork impose "<auftrag>" -o "<ordner>"`, dazu `--lang de|en`, wenn in den Einstellungen eine Sprache gewählt ist, und `--user`/`--host` mit dem Benutzer- und Rechnernamen, die die App in die Marken schreibt (leer: weggelassen). Die Zeit setzt der Export über `SOURCE_DATE_EPOCH`; mit derselben Zeit, auf denselben Pfaden (Engine-Backlog E19), schreibt der kopierte Aufruf dieselben Bytes. Den Nachweis führt `crates/spork-cli/tests/gui_cli.rs`: Export über die Sitzung der App gegen den kopierten Aufruf.

### 12.6 Tastatur und Barrierefreiheit
Tabellen mit Pfeiltasten, `Enter` = Details, `Entf` in der Warteschlange = abbrechen (mit Bestätigung), `F5` = neu laden. Zustände immer Symbol + Text; Tabellen mit Spaltenköpfen im Bedienhilfen-Baum.

## 13. Lücken und Anforderungen an andere Bausteine
| Nr. | Anforderung | Arbeitsschritt / Eingabe / erwartetes Ergebnis | Abnahmetest |
|---|---|---|---|
| H1 | Automatische Planung in `spork impose --template` | Vorlage mit `auto_layout: true` und Eingabe-PDF → CLI plant nach 6.2 und schreibt die PDF des ersten Vorschlags; ohne gültigen Vorschlag Exit 1 mit `cli-auto-layout-none` | CLI-Golden mit `template.flat-nup` (auf `auto_layout` gesetzt, `gap=12mm`) und `business-card.pdf`: gleiche Ausgabe wie Auto-Planung + Übernehmen; mit dem Standardabstand 6 mm verwirft die Auto-Planung beide Kandidaten (abgeschnittene Schneidmarken), das ist der Test ohne Vorschlag |
| H2 | `spork impose --dry-run` und Seitenauswahl | `--dry-run --json`: alles bis zur Ausgabeplanung, keine Dateien, `files` = geplante Namen; `--pages <datei>=<bereich>` wählt Seiten je Eingabe | CLI-Golden: Namen aus `--dry-run` gleich den Namen des echten Laufs; Bereich `1-4` ergibt vier Seiten |
| H3 | `spork schema hotfolders|sidecar` | gibt die Schemas aus 3.2 und 4.4 aus; `cargo xtask gen-schema` schreibt sie nach `schema/` | `gen-schema --check` |
| H4 | Zielumgebung (offener Punkt Nr. 10) | Vom Projektinhaber am 2026-12-28 bestätigt: Windows mit SMB-Freigaben als Dienst (Schwerpunkt), Linux mit SMB/NFS-Mounts als systemd-Dienst, macOS als LaunchAgent | Installationsdoku je System |
H1 und H2 ändern nur `spork-cli`; Engine und Modell bleiben unverändert.

## 14. Abnahmetests (M12)
Integrationstests in `crates/spork-cli/tests/hotfolder.rs` (dort steht das gebaute Programm als `CARGO_BIN_EXE_spork` bereit) mit echten Ordnern im Temp-Verzeichnis und der gebauten CLI (Fixtures aus `cargo xtask gen-fixtures`); Zeitabstände in Tests verkürzt (`interval_seconds = 0.1`).
1. **Stabilität:** Datei wird in zehn Stücken über 2 s geschrieben → genau ein Auftrag, erst nach dem letzten Stück; Datei mit `.part`, dann umbenannt → ein Auftrag.
2. **Einzeln:** `a5-bleed3.pdf` mit `template.booklet-saddle` → PDF in `output_dir`, Eingang in `done`, Journal erkannt→wartend→läuft→fertig, Protokoll vorhanden.
3. **Gleichwertigkeit:** Ausgabe des Hotfolders bytegleich mit `spork impose` gleicher Eingabe, gleicher Vorlage und gleichem `--now`. Bis Engine-Backlog E19 erledigt ist, auf denselben Pfaden (die Kennungen der PDF hängen noch von den Pfaden ab).
4. **Dateigruppe:** `x_cover.pdf` und `x_inhalt.pdf` mit `group` → ein Auftrag mit beiden Teilen; `y_cover.pdf` allein wartet bis `quiet_seconds`.
5. **Parameter-Vorrang:** gleicher Parameter in Hotfolder, Dateiname und Sidecar → Wert der Sidecar; ohne Sidecar der aus dem Dateinamen.
6. **Fehlerpfad:** verschlüsselte PDF ohne Passwort → `error_dir` mit `.error.txt`, Journal `Fehler` mit `E_HF_ENCRYPTED`, `on_error`-Aktion `copy` ausgeführt.
7. **Wiederanlauf:** Dienst während „läuft“ beenden (Kindprozess beenden) → nach Neustart ein weiterer Versuch, gleiche Bytes; Dienst nach Journal `fertig`, aber vor dem Verschieben beenden → nach Neustart kein neuer Lauf, Eingang verschoben.
8. **Nie doppelt:** 20 Eingänge, Dienst fünfmal zufällig (fester Seed) beendet und neu gestartet → jede Ausgabe genau einmal, keine Reste in `.spork-staging`.
9. **Verkettung:** Hotfolder A legt per `chain` in B → B verarbeitet erst die fertige Datei; Kreis A→B→A → `E_HF_CYCLE`.
10. **Parallelität:** `max_parallel = 2`, drei Hotfolder mit je drei Eingängen → nie mehr als zwei Kindprozesse, Reihenfolge reihum.
11. **Sicherheit:** Symlink im Eingangsordner auf eine Datei außerhalb → nicht verarbeitet; Sidecar mit `output_subdir = "../x"` → `E_HF_SIDECAR_INVALID`; Sidecar mit unbekanntem Feld `post_actions` → `E_HF_SIDECAR_INVALID`; Datei über `max_file_mb` → `E_HF_TOO_LARGE`.
12. **Grenzen:** Zeitlimit 1 s mit einer langsamen Eingabe (`book-1024.pdf` auf 16er-Bögen) → `E_HF_TIMEOUT` nach einem weiteren Versuch.
13. **Polling:** `polling_only = true` → Eingang wird innerhalb `poll_seconds` + Stabilität erkannt; Ereignisquelle im Test abgeschaltet → Polling findet ihn trotzdem.
14. **Aufbewahrung:** Dateien in `done` mit Zeit vor 31 Tagen (gesetzt) → gelöscht; fremde Datei bleibt; Journal ohne alte Einträge.
15. **Ein Besitzer:** zweite Laufzeit mit derselben Konfiguration → startet nicht, `E_HF_OWNED`.
16. **IPC:** jede Methode aus 10.1 über Unix-Socket bzw. Named Pipe; `save_config` mit altem Hash → `conflict`; fremder Benutzer (nur Linux-CI, zweites Konto) → Verbindung abgelehnt.
17. **Durchsatz:** 16-seitige A5-Broschüre von „stabil“ bis „fertig“ unter 5 s; 100 wartende Aufträge: Speicher des Dienstes nach dem Durchlauf höchstens 10 % über dem Wert nach dem ersten Auftrag (9.1 Dauerlauf). Test `measure_hotfolder_throughput` im Messschritt der CI auf allen Systemen, im Debug-Build (strenger als Release); den Speicher misst er nur unter Linux.
18. **Geheimnisse:** Webhook mit `header_env` an einen Test-Server auf `localhost` → Kopfzeile kommt an; Journal, Protokolle und Fehlerdateien enthalten den Wert nicht (Suche im ganzen `state_dir`).
19. **App:** Arbeitsbereich Automatisierung gegen eine Laufzeit im Test (`AutomationClient` im Prozess): Liste, Editor mit Live-Prüfung, Testlauf, Warteschlange, Protokoll mit Filter, erneut versuchen; Bild-Snapshots Dunkel/Hell.
- **Umsetzung (M12e5):** Test 19 steht in zwei Teilen. `app/src/shell/chrome/automation_live_tests.rs` startet die Laufzeit im Prozess (`start_in_process`, wie „Im Programm ausführen“) mit echten Ordnern und der gebauten CLI und bedient die Shell: Liste, Anhalten, Regel-Editor mit Befund `E_HF_DIR_MISSING` beim Tippen, Testlauf einer Datei im Eingangsordner, Fortsetzen, ein guter und ein kaputter Eingang, leere Warteschlange, Filter „Fehler“, „Erneut versuchen“ mit neuem Versuch. `app/tests/automation_snapshots.rs` zeichnet den Arbeitsbereich mit einem festen Dienst im Speicher (zwei Hotfolder, leere Warteschlange, ein fertiger und ein fehlgeschlagener Auftrag im Protokoll) dunkel und hell auf Deutsch und Englisch; die Zeiten des Protokolls sind in UTC gezeichnet, in einer anderen Zeitzone wird der Vergleich übersprungen.
