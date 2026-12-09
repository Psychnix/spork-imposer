# STATUS

> Höchstens rund 3.000 Token. Älteres wandert nach `docs/status-archive/`. Nach jedem erledigten Aufgabenpunkt aktualisieren.

## Aktuell
- **Meilenstein:** M6a Exporte & CLI (Block A, **Opus**), begonnen 2026-12-09. Danach Vorab-Release 0.1 (nur CLI) für Tester.
- **Gerade:** M6a ist bereit zur Abnahme. CI ist auf allen Systemen grün, und der Ablauf „Preview release“ baut und prüft die vier Pakete. Es fehlt nur die Vorabversion 0.1 auf GitHub: Sie entsteht mit dem Tag `v0.1.0`, den nur der Projektinhaber freigibt.
- **Blockiert:** nichts.
- **M6a bisher:**
  - 2026-12-09 – Begonnen. M5-Einzelheiten stehen in `docs/status-archive/2026-12-m5.md`.
  - 2026-12-09 – **CIP4-Quellen:** JDF-/XJDF-Schemas und die JDF-Spezifikation liegen öffentlich auf GitHub (`cip4/JDF-Schema`, `cip4/XJDF-Schema`, `cip4/JDF-Specification`). Die Schemas stehen unter der CIP4-Lizenz mit Mitgliedschaftsklausel; sie kommen nicht ins Repo, `cargo xtask fetch-schemas` holt sie an festen Commits mit Prüfsumme (ADR-0022). `xmllint` validiert damit offizielle Beispiele.
  - 2026-12-09 – **Falzkatalog (M4, 5.3 Punkt 6):** 90 Schemata (F2-1 bis F64-2) aus den Paginierungszeichnungen der Spezifikation als `fixtures/folds/jdf-catalog.json` mit Konsistenztest. Er liegt unter `fixtures/` statt `resources/library/folds/`, weil die Bibliothek dort jede JSON-Datei als Asset lädt.
  - 2026-12-09 – **Gerüst:** `spork-exports` mit gemeinsamen Eingabetypen, Zahlformat, Teilbereichsnamen, Meldung `W_EXPORT_INCOMPLETE` (DE/EN); Zeichnungsbeschreibung `spork_model::drawing`; Schema-Ausgabe nach `spork_model::schema` verschoben (für `spork schema`); fünf Referenzaufträge für die Exporttests; Golden-Dateien der Exporte behalten ihre Bytes in Git (`.gitattributes`).
  - 2026-12-09 – **Vorab-Release 0.1:** Ablauf `.github/workflows/preview.yml` (Archive für Windows, macOS arm64/x64 und Linux mit Render-Worker und PDFium, Drittsoftware-Hinweise über `cargo-about`, Startprüfung des Pakets, Vorabversion auf GitHub bei Tag `v0.*`), Packskript und Hinweise für Tester in `packaging/cli/`.
  - 2026-12-09 – **Specs:** Exporte (JDF 1.7 als Prozessgruppe mit Stripping/Imposition, Cutting, Folding; XJDF 2.1/2.2 mit ZIP-Paket; CIP3 PPF; CSV, DXF, SVG; Schnittplan-PDF; Proofs; Bericht) und CLI (Befehle, Exit-Codes, JSON-Ausgabe, Vorlagen-Parameter, Dateinamen). Bericht ohne Typst, PDF über eine eigene Zeichnungsbeschreibung, HTML über `minijinja` (ADR-0023). Glossar ergänzt.
  - 2026-12-09 – **JDF 1.7 und XJDF 2.1/2.2:** Export mit eigener XML- und ZIP-Schreibroutine (ZIP ohne Kompression). Alle fünf Referenzaufträge validieren in allen drei Formaten gegen die CIP4-Schemas (`xmllint`, Test `xsd` mit Gegenprobe). CI holt die Schemas zur Testzeit und verlangt die Prüfung unter Linux (`SPORK_REQUIRE_XSD`). Was das Schema anders verlangt als die Spec, steht in `docs/specs/exporte.md` Abschnitt 3 und 4.
  - 2026-12-09 – **Proofs und Auftragsbericht:** Leseexemplar als Bogen für die Komposition, Ausschießmuster und Falzdummy als Zeichnung (Rückseite für beidseitigen Druck über die lange Kante deckungsgleich, getestet), Auftragsbericht aus einem Modell als Zeichnung und als HTML (`minijinja`, Escaping immer an, keine externen Ressourcen). Texte DE/EN.
  - 2026-12-09 – **Schnittdaten, PPF, Zeichnungen als PDF:** CSV für die Schneidemaschine, DXF R12 (je Bogen oder nebeneinander), SVG je Bogenseite, Schnittplan als Zeichnung, CIP3 PPF 3.0 je Bogen ohne Vorschaubilder. `spork_pdf::drawing::write` schreibt jede Zeichnung als PDF 1.7 mit eingebetteten Teilmengen der mitgelieferten Schriften, ohne Systemschriften, gleiche Bytes auf allen Systemen. PPF setzt Attribute mit `def` und schreibt die Falze als eine Falzfolge wie das `Fold`-Element von JDF (Spec Abschnitt 5).
  - 2026-12-09 – **Faltsimulation = Falzkatalog (9.2 #4):** Test `fold_catalog`: Für alle 87 unterstützten Katalogeinträge findet eine Suche über Falzfolgen eine, deren Simulation die Paginierung genau ergibt (0,1 s). Die Seitenzahlen legen Blatt und Seite jedes Felds im gefalzten Paket fest; das schneidet die Suche nach jedem Bruch ab. Katalog-IDs der eingebauten Schemata nur bei Lage wie in der Katalogzeichnung: `fold.single-4` = F4-2, `fold.zigzag-6` = F6-2 (Spec Exporte Abschnitt 3).
  - 2026-12-09 – **CLI-Befehle:** `impose`, `info`, `suggest`, `render`, `export-data`, `validate`, `template`, `library`, `schema` mit Exit-Codes 0–3 und `--json`; Exporte aus `job.exports` bei `impose`, alle Formate bei `export-data`, Verweise relativ zur Exportdatei. 30 CLI-Golden-Tests, `impose` bytegleich mit dem PDF-Worker.
  - 2026-12-09 – **Paket 0.1:** Version 0.1.0. Der Ablauf „Preview release“ läuft auch in PRs, die das Paket oder den Ablauf ändern (ohne Veröffentlichung). Seine Paketprüfung legt mit dem gepackten Programm einen Auftrag an und schreibt alle Exporte. Drittsoftware-Hinweise als eine vollständige Seite je Programm (`DRITTSOFTWARE.html`, `DRITTSOFTWARE-render-worker.html`). `LIESMICH.txt` mit Auftrags-, Export- und Proof-Befehlen.
  - 2026-12-09 – **Lockfile:** `serde` 1.0.229 wurde zurückgezogen, `cargo deny` schlug an. Jetzt 1.0.230.
  - 2026-12-09 – **PPF am Wortlaut von CIP3 PPF 3.0 geprüft** (Spezifikation und Nachtrag aus dem CIP4-Wiki, Netzfreigabe durch den Projektinhaber; die Texte kommen nicht ins Repo). Korrigiert: Achsen der Falzschritte vertauscht (`/Front` = senkrechte Falzlinie, `/Left` = waagerechte), Schritte als `Weg /Front|/Left /Up|/Down Fold`, Falzfolgen als benannte Wörterbücher, auf die jeder Block mit `CIP3BlockFoldingProcedure` verweist, Schnittdaten und Falzfolgen in der Vorderseite statt direkt im Bogen, dritte Kopfzeile, Pflichtangabe `CIP3AdmSeparationNames` (CMYK und die Sonderfarben der platzierten Seiten), Erstellungszeit im PDF-Datumsformat, `CIP3BlockElementType /CutElement`, Papierdicke mit Einheit `mm`, Nicht-ASCII-Text als UTF-16, kein `CIP3AdmMake` (bezeichnet das Belichtungsgerät). Neues Testorakel faltet Punkte nach Modell und nach PPF-Schritten und vergleicht die Pakete, abgeglichen mit der Faltsimulation der Engine (Spec Exporte Abschnitt 5).

## Erledigt
Einzelheiten zu M0 und M1: `docs/status-archive/2026-12-m0-m1.md`, zu M2: `docs/status-archive/2026-12-m2.md`, zu M3: `docs/status-archive/2026-12-m3.md`, zu M4: `docs/status-archive/2026-12-m4.md`, zu M5: `docs/status-archive/2026-12-m5.md`.
- 2026-12-05 – **M0:** Anforderungen und Masterplan, Aufteilung in `docs/plan/`, ADR 0001–0012; Review 1 (Fable) mit ADR 0014–0016, Kapitel 07b und Abschnitt 10.7.
- 2026-12-06 – **Oberfläche nativ in Rust** (ADR-0017). Unterstützte Systeme: Windows 10 22H2 und 11, macOS ab 13 (ADR-0005), Linux mit glibc ab 2.35, X11 oder Wayland.
- 2026-12-07 – **M1 abgeschlossen (Abnahmepunkt 1):** Native Abhängigkeiten ohne CMake (ADR-0018), PDF- und Render-Worker als Kindprozesse (ADR-0014, ADR-0019), CI auf drei Systemen, Toolkit egui mit DirectX 12 unter Windows (ADR-0013), Design-Prototyp mit den Vorschlägen U1–U11 (`docs/specs/ui-vorschlaege.md`). PR #1 gemergt.
- 2026-12-07 – **M2 abgeschlossen:** Geometrie, Ausdrücke, Datenmodell mit Schema und Migration, Bibliothek mit eingebauten Daten v1, Fluent-Texte DE/EN, Session mit Undo, Transaktionen und Sperrdatei. PR #2 nach 13 Review-Korrekturen gemergt.
- 2026-12-07 – **M3 abgeschlossen:** Quellanalyse, Bild-Eingang, Komposition mit Marken und Schriften, Ausgabe im PDF-Worker mit Rückfrage vor dem Ersetzen, PDF/X-Prüfung, QR-Orakel, Struktur- und Render-Vergleich. PR #3 nach mehreren Review-Runden gemergt.
- 2026-12-07 – **CachyOS in der CI** (Wunsch des Projektinhabers): Testjob `Test (cachyos)` im Container `cachyos/cachyos-v3`, seine Spike-PDFs gehen in den Byte-Vergleich ein (1.5, 9.5). Erster Lauf grün: GCC 16.2.1, 101 Tests, Spike-PDFs bytegleich mit den drei anderen Systemen. Ubuntu bleibt Referenz und Bausystem.
- 2026-12-08 – **M4 abgeschlossen** bis auf den JDF-Falzkatalog (in M6a nachgeholt, siehe oben): Pipeline, Seitengeometrie, Faltsimulation, Signaturen, Druckarten, Step & Repeat, Schneiden & Stapeln, N-up und Kopfbindung, Bundzuwachs, Anschnitt, Marken, Meldungen, Statistik, Falzprodukte, Doppelseiten, Determinismus; Abnahme mit Invarianten, 55 Golden-Jobs, QR-Orakel und Benchmarks; Durchstich-Viewer. PR #4 nach vielen Review-Runden gemergt.
- 2026-12-09 – **M5 abgeschlossen (Abnahmepunkt 2):** Signaturplan „Auto“ mit Vakat-Strategien, Umschlag mit Rückenbreite, gemischte Endformate, Guillotine-Schnittplan, Sammelformen mit Auflagen-LP und Blockbelegung, Kacheln, Auto-Planung mit Kostenmodell, Duplex-Passerkorrektur mit Testbogen, variable Daten mit Streaming und getrennter Ausgabe. Abnahme: Ganging mit 30 Einträgen 51 ms, VDP 100.000 Datensätze mit 676 Byte je Datensatz, Schnittpläne aller Golden-Layouts geprüft. Zwei Befunde des Projektinhabers (Blockbelegung, Schnittmarken in der variablen Datei) umgesetzt. PR #5 gemergt.

## Abweichungen vom Plan
- Fable war nicht eingeplant. Das Review lief auf ausdrücklichen Wunsch des Projektinhabers; die Modellregel in 10.5 ist entsprechend ergänzt.
- Oberfläche nativ in Rust statt Tauri + React (Entscheidung des Projektinhabers, ADR-0017), Toolkit egui (ADR-0013); M1 wuchs dadurch von L auf XL.
- Native Abhängigkeiten (qpdf, zlib, libjpeg, libzint) werden mit der `cc`-Crate statt über CMake gebaut; libjpeg (IJG) ersetzt libjpeg-turbo (ADR-0018).
- `SECURITY.md` aus M13 (Kap. 11) vorgezogen, weil das Repo schon öffentlich ist.
- Linux-AppImage des Testpakets aus `release.yml` (M13) vorgezogen: Jeder CI-Lauf baut es im Job „spike“ (Wunsch des Projektinhabers, damit Linux-Tester schneller testen; 9.5). Dafür gibt es den neuen Ordner `packaging/linux/`, den 3.2 noch nicht vorsieht.
- macOS ab 13 statt ab 11 (1.5), weil die vorgebauten PDFium-Binaries macOS 13 verlangen (ADR-0005, Entscheidung des Projektinhabers).
- Textformung mit `harfrust` statt `rustybuzz`, weil `rustybuzz` nicht mehr gepflegt wird (RUSTSEC-2026-0206; 6.4 Punkt 5, ADR-0020).
- Neues Crate `spork-data` (CSV, TSV, XLSX mit `csv`, `encoding_rs`, `calamine`), das 3.2 nicht vorsieht. Für große VDP-Aufträge schreibt `spork-pdf` die Seiten selbst auf einen qpdf-Sockel statt alles in qpdf aufzubauen, weil qpdf je Seite rund 2,2 KB behält (ADR-0021).
- CIP4-Schemas nicht in `fixtures/schemas/` (8.4), sondern zur Testzeit geholt, weil ihre Lizenz eine Mitgliedschaft verlangt (ADR-0022).
- Auftragsbericht ohne Typst (8.7): PDF über eigene Zeichnungsbeschreibung, anpassbar ist die HTML-Vorlage (ADR-0023).
- Vorab-Release 0.1 über einen eigenen Ablauf `preview.yml` mit Archiven statt Installern; `release.yml` mit Installern und Signierung bleibt bei M13 (9.5, 9.7). Neuer Ordner `packaging/cli/`.
- Falzkatalog unter `fixtures/folds/` statt `resources/library/folds/` (M4-Aufgabe in 10-meilensteine): er ist ein Testorakel und kein Bibliotheks-Asset.
- Toolkit-Spike in `spikes/` (je Kandidat ein Crate plus gemeinsamer Kern) statt je einer Crate `spork-app` pro Kandidat: So bleibt `app/` frei für die gewählte App, und beide Kandidaten nutzen dieselbe Logik und Messung.

## Offene Punkte
- PPF-Falzfolgen in drei Fällen ungenau oder fehlend (Spec Exporte Abschnitt 5, „Offen“): ungleiche Feldbreiten (bis 2 mm daneben), derselbe Falzbogen mehrfach auf dem Druckbogen (ein Block um alle Kopien, Kopf-an-Kopf-Kopien ohne Drehung) und Falzprodukte aus Montageseiten (keine Falzfolge). Dafür braucht der Export je Kopie Rahmen, Drehung und die tatsächlichen Falzlagen aus der Engine – mit M6b oder auf Wunsch.
- Katalog-IDs für Kreuzfalz 16/32, Altarfalz 8, Wickelfalz 6/8 und Zickzackfalz 8: Sie passen nur gedreht oder gewendet zur Katalogzeichnung. Der JDF-Export müsste diese Lage in `Orientation` einrechnen (Spec Exporte Abschnitt 3) – mit M6b oder auf Wunsch.

Später:
- Meldungstext `E_INVALID_VALUE`: Er nennt nur `{ $value }`. Meldungen mit Feld und Grund (Marken, Profile, Signaturen, VDP-Bindung) zeigen deshalb eine Lücke. Texte je Feld und Grund (DE/EN) – mit der Meldungsliste der Oberfläche (M7).
- VDP mit Objektströmen oder Linearisierung: Der qpdf-Nachlauf hält die ganze Datei (rund 15 KB je Datensatz). Die Speicherzusage gilt deshalb nur ohne diese Optionen (ADR-0021). Abhilfe wäre ein eigener Schreiber für Objektströme – mit dem Dienst (M12).
- Datenquelle öffnen (`spork_data::DataSet` an `Input.records`) in App und Dienst – mit deren Befehlen (M7 ff.). Die CLI tut es seit M6a.
- Maße und Lage der mitgelieferten Schneidesystem-Profile (`resources/library/marks/markset.cutter.*.json`, Spec Marken 7.14) an den Herstellerunterlagen prüfen. Heute sind es Startwerte aus öffentlichen Angaben – vor Version 1.0.
- Namen eingebauter Presets übersetzbar machen (heute Deutsch) – spätestens M13.
- `E_SOURCE_ENCRYPTED` meldet bisher nur die CLI (seit M6a). Hotfolder und App setzen die Meldung mit ihren Befehlen (8.x, M7 ff.).
- Bildschirmleser, Tastatur, Tote Tasten und IME auf echten Rechnern mit `spike-egui` und dem Design-Prototyp (Prüfliste Schritte 9–18) – vor der Shell-Spec in M6b.
- Performance-Budgets (9.4): Die CI prüft heute die Budgets selbst. Das Scheitern bei mehr als 20 % Regression braucht gespeicherte Vergleichswerte je Runner-Typ – mit den App-Budgets (Kaltstart, Bildrate) in M7/M8.
- Nr. 8: „GPL-3.0 oder später“ bestätigen (vor dem ersten öffentlichen Release).
- Nr. 9: echte, anonymisierte Testaufträge für Abnahmepunkt 2 (vor M5).
- Nr. 10: Zielumgebung für Hotfolder (vor M12).
- Apple-Developer-Account, SignPath-Antrag (vor M13); Beta-Tester (vor M15); Pictogramm-Lizenz (M13); juristische Kurzprüfung des AGPL-Workers (vor M15).

Die vollständige Liste steht in `docs/plan/12-risiken-glossar.md` Abschnitt 12.2.
