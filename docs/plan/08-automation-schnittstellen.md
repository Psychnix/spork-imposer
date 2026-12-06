# 08 – Automation & Schnittstellen

> Modell: Spezifikation & Standards-Mapping **Opus** (M6a Exporte und CLI, M6b Hotfolder-Spec), CLI-Boilerplate & Hotfolder-Dienst/UI **Sonnet** (Subagent in M6a, M12).

## 8.1 Job-JSON als API
- `job.schema.json` (generiert) ist der offizielle Vertrag. MIS/Web-to-Print erzeugen Job-JSON oder **Template + Parameter** und rufen CLI/Hotfolder auf.
- Teilspezifikation erlaubt: fehlende Felder werden aus Template/Defaults ergänzt; `spork validate` meldet Abweichungen maschinenlesbar.
- **Vorrang der Werte:** CLI `--set` > Sidecar-Datei > Dateinamen-Variablen > Default der Vorlage > Programm-Default.

## 8.2 CLI `spork`
```
spork impose <job.spork | --template T> [inputs.pdf…] [-o OUT] [--set key=value …] [--profile P] [--json]
spork info <file.pdf…> [--json]                    # Analyse: Seiten, Boxen, Farben, Schriften, PDF/X
spork suggest <inputs.pdf> --product booklet --finished A5 [--press P] [--json]   # Layout-Vorschläge
spork render <job|pdf> --sheet 3 --side front --dpi 150 -o out.png   # Vorschau/Testbilder
spork export-data <job> --jdf|--xjdf|--cip3|--cut-dxf|--report -o …
spork validate <job.spork|template> [--json]
spork template list|show|apply …   spork library list|import|export …
spork schema [job|template|hotfolders|sidecar]      # JSON-Schema ausgeben
spork hotfolder run <hotfolders.toml>               # Vordergrund-Modus (Dienst: spork-hotfolderd)
```
- `--set` adressiert Template-Parameter (`--set sheet=SRA3 --set bleed=3mm --set marks=standard`).
- Exit-Codes: 0 ok · 1 Prüffehler (Errors) · 2 Eingabefehler · 3 IO · 4 intern; `--fail-on warning` optional.
- `--json` = maschinenlesbare Ausgabe (Ergebnisdateien, Issues, Stats).
- **GUI und CLI gleichwertig:** „CLI-Befehl für diesen Auftrag kopieren“ erzeugt den exakten Aufruf; ein Test stellt sicher, dass GUI-Export und CLI-Export bitidentisch sind (reproduzierbarer Modus).
- **Reproduzierbar:** `--now <ISO-Zeit>` bzw. `SOURCE_DATE_EPOCH` und deterministische IDs sorgen dafür, dass gleiche Eingaben dieselben Bytes ergeben (PDF, JDF, Bericht).
- **Worker-Modus:** `spork __worker analyze|compose|report` (versteckt) ist die Schnittstelle, über die App und Dienst alle PDF-Arbeit ausführen (ADR-014). Dass GUI und CLI dasselbe Ergebnis liefern, folgt damit aus der Bauweise.

## 8.3 Hotfolder (`spork-automation`, `spork-hotfolderd`)
- **Konfiguration** `hotfolders.toml`: je Hotfolder `{ name, input_dir, template, params, output_dir, output_pattern, done_dir | delete, error_dir, mode: per_file | batch{quiet_seconds}, stability{interval, checks}, filter{glob, regex}, filename_vars{regex mit benannten Gruppen → Parameter}, sidecar: true, data_source_rule (VDP), post_actions[], on_error[], concurrency, enabled }`.
- **Erkennung:** Dateisystem-Ereignisse plus **Polling als Rückfall**. Netzlaufwerke (SMB, NFS) melden Ereignisse unzuverlässig; das Intervall ist einstellbar.
- **Stabilitätserkennung:** Größe + mtime unverändert über n Intervalle, Datei exklusiv öffnbar; temporäre Upload-Endungen ignorieren.
- **Sidecar-Datei:** `<name>.spork.json` neben der PDF überschreibt Parameter/Vorlage/Seitenauswahl/Ausgabeziel; das JSON-Schema liegt in `schema/`.
- **Dateinamen-Variablen:** z. B. `(?P<qty>\d+)x_(?P<product>\w+)_.*\.pdf` → Parameter; so steuern Dateinamen aus Webshop oder MIS Menge und Produkt.
- **Eingangszuordnung:** Die Vorlage bestimmt, welche Dateien und Seiten in welchen Teil gehen (4.7). Im Batch-Modus ergeben zum Beispiel `*_cover.pdf` und `*_inhalt.pdf` zusammen einen Auftrag.
- **Vorlage mit automatischer Planung (`auto_layout`):** Statt eines festen Schemas wählt die Auto-Planung (5.14) je Eingang Bogen und Schema innerhalb der Grenzen der Vorlage.
- **Ablauf:** erkannt → Warteschlange → Job aus Template → Prüfen → Export (temp + atomar umbenennen) → Protokoll (JSON + Text) → Quelle nach `done/` oder löschen → Post-Aktionen (Datei kopieren/verschieben, Programm mit Argumenten ausführen, Webhook-POST – alles nur an vom Admin konfigurierte Ziele; ADR-012 verbietet unaufgeforderte Verbindungen, nicht konfigurierte) → Fehlerpfad nach `error/` + Fehlerprotokoll + on_error-Aktionen.
- **Verkettung:** Eine Post-Aktion legt das Ergebnis in den Eingangsordner eines anderen Hotfolders, für mehrstufige Abläufe wie Seiten vorbereiten → ausschießen → ablegen; Zyklus-Erkennung in der Konfig-Validierung.
- **Isolation:** Jeder Auftrag läuft als eigener Kindprozess mit Zeit- und Speicherlimit. Der Dienst selbst liest keine PDF.
- **Journal und Wiederanlauf:** Jeder Auftrag durchläuft `erkannt → läuft → fertig | Fehler` in einem Journal. Nach Absturz oder Neustart werden laufende Aufträge sauber neu gestartet und fertige nie doppelt verarbeitet.
- **Ein Besitzer:** Je Konfiguration verarbeitet genau ein Prozess (Lock). Läuft der Dienst, zeigt die App nur an und steuert ihn.
- **Verschlüsselte PDFs:** ohne hinterlegten Passwort-Verweis → Fehlerpfad mit klarer Meldung.
- **Sicherheit:** Pfade kanonisieren, keine Symlink-Ausbrüche aus Eingangsordnern, Post-Aktionen nie aus Sidecar-Dateien (nur aus der vom Admin gepflegten Konfiguration), Größenlimits, Zeitlimits je Job.
- **Aufbewahrung und Datenschutz:** `done/`, `error/`, Protokolle und Cache haben Aufbewahrungsfristen (Standard 30 Tage, einstellbar). Protokolle enthalten nie Datensatz-Inhalte aus variablen Daten.
- **Durchsatz-Ziel:** 16-seitige A5-Broschüre von „Datei stabil“ bis „PDF fertig“ in unter 5 s; 100 wartende Aufträge ohne Speicheranstieg (Dauerlauf-Test 9.1).
- **Betrieb:** im GUI-Prozess (solange App offen) **oder** als Dienst: Windows-Dienst (`windows-service`-Crate), systemd-Unit, launchd-Plist; die Statusanzeige im Infobereich (`tray-icon`) zeigt den Dienstzustand und die Auftragszustände aus dem Journal (erkannt, läuft, Fehler). GUI verbindet sich mit dem Dienst über lokale JSON-RPC-IPC (Named Pipe/Unix-Socket, nur lokaler Benutzer). Windows-Dienste sehen keine zugeordneten Laufwerksbuchstaben; die Validierung verlangt dort UNC-Pfade.
- **UI (Arbeitsbereich Automatisierung):** Hotfolder-Liste mit Statusanzeige (Symbol und Klartext), Editor mit Validierung & Testlauf („Diese Datei würde verarbeitet als …“), Warteschlange, Protokoll mit Filter, Statistik.

## 8.4 JDF / XJDF (`spork-exports`)
- **JDF 1.7 Ausgabe:** `Layout` (Signature → Sheet → Surface → `ContentObject` mit CTM/ClipBox/TrimBox, `MarkObject`), `RunList` (Ausgabe-PDF + Seitenzuordnung), `BinderySignature` (Fold-Katalog-ID, `SignatureCell`), `StrippingParams` (StripCellParams 1:1 aus unserem Modell), `CuttingParams` (CutBlocks), `FoldingParams`, `Media` (Papier), `Device` (Presse) – als Combined-Process-Node „Imposition“.
- **XJDF 2.1/2.2 Ausgabe:** vereinheitlichtes `Layout` + `BinderySignature`, `CuttingParams`, `FoldingParams`, `Media`; als ZIP-Paket (XJDF + PDF) wo gefordert.
- **Validierung:** Tests gegen offizielle CIP4-XSDs (in `fixtures/schemas/`, Lizenz der XSDs prüfen und dokumentieren), optional CheckJDF/Bambi als externes Testwerkzeug im Nightly.
- **2.x:** JDF/XJDF-**Eingang** (Produktabsicht aus MIS → Job), JMF-Statusmeldungen.

## 8.5 CIP3 PPF
- PPF 3.0: Bogen/Seite, Register-Marken-Positionen, **CutData** (Schnittblöcke), **FoldProcedures**, Transferkurven-Platzhalter; **Farbzonen-Vorschaubilder** (`CIP3PreviewImage`, je Separation) nur mit optionalem MuPDF-Worker (M14), sonst ohne (dokumentiert).

## 8.6 Schnittdaten
- **Guillotine:** Schnittplan-PDF, CSV (Schnitt-Nr., Maß, Wenden), JDF CutBlocks, CIP3 CutData.
- **Schneideplotter/Schneidetische:** PDF mit Schnittkontur als Sonderfarbe (`CutContour`/`Thru-cut`, konfigurierbar) auf eigener Ebene, DXF (R12 ASCII), SVG.
- **Passermarken für Schneideplotter und Schneid-/Rillautomaten:** Profile (Duplo, Kongsberg, Mimaki, Summa OPOS, Zünd, generisch) als Marken-Presets der Bibliothek (`CutterRegistration`, 4.6).

## 8.7 Auftragsbericht (Laufzettel)
PDF/HTML: Jobdaten, Teile, Pressen/Papier, Bogenliste mit Mini-Vorschau Vorder/Rück, Ausschießmuster, Signaturplan, Schnittplan, Prüfmeldungen, Statistik/Kosten, Quellen mit Hashes. PDF headless über **Typst als Bibliothek** (Apache-2.0) mit anpassbaren `.typ`-Vorlagen in der Bibliothek; HTML-Variante über `minijinja` (Apache-2.0). Fallback, falls Typst zu schwer: Bericht mit eigenem Content-Builder (einfaches Tabellenlayout).

## 8.8 Später (2.x, bewusst nicht 1.0)
Lokale REST-API (OpenAPI) im Dienst · Skripting (Rhai, MIT/Apache) für Regeln/Generatoren · WASM-Plugins für Marken-/Generator-Typen · Workflow-Anbindung (Konnektor über Hotfolder, CLI und JSON-Schnittstelle) · PDF/VT-Ausgabe · JDF-Eingang/JMF · Import von Ausschießvorlagen aus JDF/XJDF-Layouts (`StrippingParams`, `BinderySignature`) und weiteren offen spezifizierten Formaten (je Format Lizenzlage klären).
