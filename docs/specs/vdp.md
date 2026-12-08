# Spec: Variable Daten (VDP) und Streaming-Ausgabe (5.17)

Stand: M5. Gilt für `spork-data`, die Felder in `spork-model`, die Bindung in `spork-engine`, `spork_engine::output`, die Komposition in `spork-pdf` und das Worker-Protokoll. Entscheidung zum Schreibweg: ADR-0021. Begriffe: Glossar (`docs/plan/12-risiken-glossar.md` 12.3) „Variable Daten“, „Datenquelle“, „Datensatz“, „Datenfeld“, „Stück“, „Hintergrund“.

## 1. Anforderungen
1. **Datenquelle lesen.** Der Bediener verknüpft eine CSV-, TSV- oder XLSX-Datei mit dem Auftrag. Ergebnis: die Feldnamen und die Datensätze in der Reihenfolge der Datei. Abnahme: Dieselbe Tabelle als CSV in UTF-8 mit und ohne BOM, in UTF-16 und Windows-1252, mit Komma, Semikolon oder Tab getrennt, und als XLSX ergibt dieselben Felder und Datensätze.
2. **Ein Stück je Datensatz.** Der Bediener schaltet für ein Layout mit Schneiden & Stapeln oder fortlaufendem N-up „Variable Daten“ ein. Ergebnis: Das Layout trägt so viele Stücke, wie Datensätze genutzt werden; Stück n trägt Datensatz n. Abnahme: 10 Datensätze auf 2 × 2 Nutzen in Stapelreihenfolge; jeder Nutzen zeigt den nachgerechneten Datensatz.
3. **Felder in Marken.** `{data.Name}` in Text- und Barcode-Marken setzt das Feld des Datensatzes ein, mit Formatierung, Bedingungen und Teilstrings der Vorlagen (Spec Marken 6). Abnahme: Ein Adressblock lässt eine leere Zeile aus; ein QR-Code mit einem Feld wird vom QR-Orakel gelesen.
4. **Mehrere Stücke je Nutzen.** Bei Schneiden & Stapeln mit `items_per_slot` = m zählen Nummer und Datensatz je Stück. Abnahme: m = 3, Nummern und Datensätze je Stück nachgerechnet.
5. **Getrennte Ausgabe.** Mit `separate_variable_data` entstehen aus jeder Ausgabedatei zwei: der Hintergrund und die variablen Daten. Abnahme: Bei einem VDP-Layout hat der Hintergrund eine Seite je Bogenseite des ersten Bogens und nur so viele mehr, wie sich der Hintergrund ändert. Die variablen Daten haben eine Seite je Bogenseite, nur mit variablen Marken. Beide übereinander gerendert gleichen der gemeinsamen Ausgabe.
6. **Aufteilen nach Datensätzen.** Abnahme: 1.000 Datensätze, 4 Nutzen, Aufteilung nach 250 Datensätzen gibt vier Dateien mit je 63 Bogen, die letzte mit 61.
7. **Streaming.** Abnahme: 100.000 Datensätze, ein Nutzen je Bogen, Vorder- und Rückseite, werden in eine Datei ausgegeben. Der größte Speicherbedarf des Prozesses (Planung und Komposition zusammen) liegt höchstens 1 KB je Datensatz über dem bei 10.000 Datensätzen.

## 2. Datenquelle (`Job.data`, Crate `spork-data`)
- Modell `DataSource`: Pfade wie bei Quellen (`path_abs`, `path_rel`), Format, Auswahl (`first`, `count`).
- Format `delimited`: Trennzeichen (`auto`, `comma`, `semicolon`, `tab`, `pipe`), Kodierung (`auto`, `utf8`, `utf16le`, `utf16be`, `windows1252`, `iso8859_15`), Kopfzeile (`header`, Standard ja).
  - `auto` beim Trennzeichen: Gezählt wird in der ersten Zeile außerhalb von Anführungszeichen. Es gewinnt das häufigste aus Tab, Semikolon, Komma, senkrechtem Strich, bei Gleichstand in dieser Reihenfolge. Kommt keines vor, hat jede Zeile ein Feld.
  - `auto` bei der Kodierung: Ein BOM (UTF-8, UTF-16 LE oder BE) entscheidet; ungültige Bytes nach einem UTF-8-BOM werden zu U+FFFD. Ohne BOM gilt UTF-8, wenn die Datei gültiges UTF-8 ist, sonst Windows-1252. UTF-16 ohne BOM braucht die feste Kodierung. Bei fester Kodierung UTF-8 sind ungültige Bytes ein Fehler; ein BOM der festen Kodierung wird übersprungen.
  - Ein Feld in `"` darf Trennzeichen, Zeilenumbrüche und verdoppelte `""` enthalten. Zeilenenden CRLF oder LF.
- Format `spreadsheet` (XLSX): Tabellenblatt nach Name, ohne Namen das erste; Kopfzeile wie oben.
  - Zellen werden zu Text: Ganzzahlen ohne Nachkommastellen, andere Zahlen in der kürzesten Darstellung mit Punkt, Wahrheitswerte `TRUE`/`FALSE`, Datum als `JJJJ-MM-TT` (mit Uhrzeit `JJJJ-MM-TTThh:mm:ss`, eine Uhrzeit allein `hh:mm:ss`, eine Dauer `h:mm:ss`), Fehler leer. Eine Formel gibt ihren zuletzt gespeicherten Wert.
- Zeilen und Spalten, für beide Formate gleich: Eine Zeile, deren Felder alle leer sind, zählt nicht. Die Felder reichen von der ersten bis zur letzten Spalte, die in irgendeiner Zeile (Kopfzeile eingeschlossen) einen Wert hat; Spalten davor entfallen, fehlende Felder sind leer. So ergibt eine Tabelle als Text und als XLSX dieselben Felder.
- Feldnamen: Mit Kopfzeile ist die erste Zeile die Feldnamen, ohne Leerraum am Rand. Einen leeren oder schon vergebenen Namen ersetzt der Spaltenbuchstabe (A, B, …, Z, AA, …). Ohne Kopfzeile heißen die Felder A, B, C, ….
- Zugriff: Beim Öffnen liest `spork-data` die Datei einmal und merkt sich die Lage jedes Datensatzes (8 Byte je Datensatz). Danach liest es jeden Datensatz einzeln. UTF-16 und XLSX schreibt es dazu einmal in eine temporäre UTF-8-Datei um, die mit der Datenquelle verschwindet. Bei XLSX liegt die Tabelle der gemeinsamen Zeichenketten der Datei im Speicher. `preview(n)` gibt die ersten n Datensätze.
- Auswahl: Genutzt werden die Datensätze `first` bis `first + count − 1` (ab 1; `first` Standard 1, `count` Standard alle), soweit vorhanden. N ist ihre Zahl.
- Fehler (Datei fehlt oder ist unlesbar, Tabellenblatt fehlt, ungültiges UTF-8 bei fester Kodierung) gibt `spork-data` als `DataError` zurück. Der Aufrufer plant dann ohne Datensätze; die Engine meldet `E_SOURCE_MISSING` (Argument `path`) an jedem VDP-Layout.

## 3. Bindung (`Layout.variable_data`)
- Erlaubt bei Schneiden & Stapeln und fortlaufendem N-up mit genau einer Einheit: eine Seite, bei Duplex ein Seitenpaar. Sonst meldet die Engine `E_INVALID_VALUE` (Feld `variable_data`, Grund `generator` oder `units` mit der Zahl `n`), das Layout bleibt leer und seine Seiten frei. Ebenso ohne Datenquelle im Auftrag (Feld `data`). Ohne zugewiesene Seite bleibt das Layout ohne Meldung leer.
- Stückzahl ist N. Schneiden & Stapeln: `copies` = ⌈N ÷ m⌉ (m = `items_per_slot`, mindestens 1). N-up: `copies_per_page` = N, m = 1. Die eingetragenen Werte gelten dann nicht. Mit N = 0 bleibt das Layout leer.
- Jeder Bogen eines VDP-Layouts ist einmalig: Auflage 1 ohne Zuschuss (`copies` = `run_length` = 1). Die Ergiebigkeit ist die Zahl der Stücke mit Datensatz auf dem Bogen. Bei N-up zählt die Laufposition in der Nutzenreihenfolge des Layouts (Spec Marken 7.8), so folgen die Datensätze dieser Reihenfolge; `fill_last_sheet` gilt weiter, aufgefüllte Nutzen sind Stücke ohne Datensatz.

## 4. Stücke und Zähler
- Ein Nutzen an Laufposition p (Zähler − 1, Spec Marken 7.8) trägt m Stücke. Stück j (1 … m) hat den Stückzähler p · m + j. Ohne `items_per_slot` ist m = 1; dann ist der Stückzähler der Zähler.
- Eine Markeninstanz gehört zu Stück `piece` (Standard 1, höchstens m; größere Werte gelten als m). Die Nummerierung und die Variable `counter` nutzen ihren Stückzähler. Das gilt auch ohne variable Daten.
- Stück mit Stückzähler c trägt den Datensatz `first − 1 + c` (in der Zählung der Datei), wenn c ≤ N.

## 5. Variablen
- `data.<Feld>` oder `data["Feld mit Leerzeichen"]`: der Text des Felds. `record`: Nummer des Datensatzes in der Datei (ab 1, ohne Kopfzeile und leere Zeilen). `record.count`: N. Es gibt sie nur bei Nutzen-Ankern in VDP-Layouts; anderswo sind sie unbekannt wie jede fremde Variable.
- Ein Stück ohne Datensatz (am Ende, wenn m die Zahl N nicht teilt) bekommt keine Marke, deren Vorlage, Bedingung oder Verschiebung `data` oder `record` nutzt, ohne Meldung. Lässt sich ein Datensatz beim Rechnen des Bogens nicht lesen, meldet die Engine `E_SOURCE_MISSING` (Argumente `path`, `reason`) und behandelt das Stück wie eines ohne Datensatz.
- Feldprüfung beim Planen: Nennt eine Vorlage, Bedingung oder Verschiebung ein Feld, das die Datenquelle nicht hat, meldet die Engine `E_INVALID_VALUE` (Feld `data`, Argument `name`, bei Marken aus Markensätzen dazu `mark`) einmal je Marke und Layout. Die Marke entfällt auf allen Bogen des Layouts.
- Lassen sich Barcode-Daten eines Stücks nicht kodieren, gilt Spec Marken 7.11 je Stück (die Feldstatistik folgt mit G07).

## 6. Variable Marken
Variabel ist eine Marke, die von Stück zu Stück anders sein kann: die Nummerierung und jede Marke, deren Vorlage, Bedingung oder Verschiebung `data`, `record` oder `counter` nutzt. Die Engine kennzeichnet sie (`PlacedMark.variable`), auch außerhalb von VDP-Layouts.

## 7. Ausgabe
- **Aufteilen nach Datensätzen** (`SplitMode::Records { count }`): Je VDP-Layout beginnt nach je ⌈count ÷ Stücke je Bogen⌉ Bogen eine neue Datei. Stücke je Bogen zählt der erste Bogen des Layouts (seine Ausbeute, mindestens 1), `count` 0 gilt als 1. Die Dateien folgen den Bogennummern im Layout, auch bei absteigender Bogenfolge. Jedes andere Layout bildet eine eigene Datei. Bei Schneiden & Stapeln enthält eine Datei einen geschlossenen Datensatzbereich, wenn `count` ein Vielfaches der Blockgröße ist (k × `max_stack` × m, Spec Geometrie 7a).
- **Getrennte Ausgabe** (`separate_variable_data`): Aus jeder geplanten Datei werden zwei mit eigenem Schlüssel (`FileKey.content`: `background`, `variable`; sonst `all`).
  - Der Hintergrund enthält Platzierungen, nicht variable Marken und Schnittlinien. Eine Seite, die der vorigen Seite derselben Hintergrund-Datei gleicht (gleiche Boxen, gleicher Inhalt), entfällt dort. Die Planung führt alle Seiten auf (`ComposeFile.content`), die Komposition lässt die gleichen weg.
  - Die beiden Dateien folgen unmittelbar aufeinander, der Hintergrund zuerst; `FileKey.index` zählt beide.
  - Die variablen Daten enthalten je Bogenseite eine Seite mit den variablen Marken, mit denselben Boxen, derselben Drehung und derselben Passerkorrektur.
- Die Bogenfolge und die übrigen Aufteilungen gelten unverändert. `output::plan_output` plant aus den Umrissen der Bogen (`SheetOutline`: Papier, Platte, Arbeitsweise, Rückseite, Ausbeute, variable Daten), ohne die Bogen zu rechnen. `ImposePlan::outlines()` gibt sie aus dem Plan, `output::outlines` aus fertigen Bogen; beide sind gleich.

## 8. Streaming
- **Engine:** `Input.records` gibt die Datensätze (`Arc<dyn Records>`). `plan()` liest nur ihre Zahl; `ImposePlan::sheet(i)` liest die Datensätze seiner Stücke. `ImposePlan::outlines()` gibt die Umrisse aller Bogen. `ImposePlan::stream_header(bogen, media)` gibt für eine Auswahl von Bogen (die einer Ausgabedatei) und die gewählten Ausgabemedien den Kopf (`StreamHeader`): genau die platzierten Quellseiten, ob Schnittlinien vorkommen und die längste Medienkante; dazu die Markendateien (Bild oder PDF, Seiten, erste Marke) und ob Marken vorkommen können, aus den Marken der Layouts dieser Bogen, ohne ihre Bedingungen auszuwerten.
- **Engine:** `Input.records` nimmt jede Umsetzung von `spork_model::data::Records`; `spork_data::DataSet` ist eine. `ImposePlan::set_headers(anfrage)` gibt jeder Datei einer Anfrage den Kopf aus den Bogen ihrer Seiten und dem Ausgabemedium ihrer Einstellungen.
- **Protokoll** (PDF-Worker, Version 5): `PdfRequest::ComposeStream` schickt die Anfrage ohne Bogen, mit einem Kopf je Datei (`ComposeFile.header`). Der Worker fragt jeden Bogen mit `PdfResponse::NeedSheet { index }` an, der Aufrufer antwortet mit `PdfRequest::Sheet { json }`. Der Worker fragt in der Reihenfolge der Seiten. Er behält nur den zuletzt erhaltenen Bogen; braucht er einen Bogen später noch einmal (getrennte Dateien, Vorder- und Rückseiten getrennt), fragt er erneut.
  - Hat der Aufrufer den Bogen nicht (`json` leer), endet die Ausgabe mit `Failed` ohne Datei; der Worker läuft weiter. Schließt der Aufrufer stdin, gilt das wie bei der Ausgabe am Stück als Abbruch.
  - `spork_session::compose_stream_in_worker` führt das Gespräch: Es schickt die Anfrage ohne ihre Bogen, ohne sie zu kopieren, und holt jeden angefragten Bogen beim Aufrufer (in App und Dienst `ImposePlan::sheet`). Fehlt einer, gibt es `OutputError::MissingSheet` zurück.
- **Komposition:** Je Datei ein Sockel mit qpdf aus ihrem Kopf, dann Seite für Seite der eigene Schreiber (ADR-0021). Inhalte liegen nie für mehr als einen Bogen im Speicher. Je Seite bleiben die Lagen ihrer Objekte und ihr Eintrag in der Seitenliste.
  - `spork_pdf::compose::compose_stream` nimmt die Bogen einzeln und verlangt die Köpfe. `compose` nimmt die Bogen aus der Anfrage; fehlende Köpfe rechnet es aus den Bogen (`file_headers`, dann genau statt „können vorkommen“).
  - Mit denselben Köpfen ergeben beide Wege dieselben Bytes. Die Dokument-IDs hängen deshalb nicht an Bogen und Köpfen, sondern an der übrigen Anfrage.
  - Die Datei der variablen Daten importiert keine Quellseiten und zeichnet keine Schnittlinien, auch wenn ihr Kopf sie nennt.
- **Was mit den Bogen wächst:** im Plan der Bogenplan, in der Anfrage die Seitenliste (als JSON rund 45 Byte je Seite), im Worker Objektlagen und Seitenbaum. Das ist die Verwaltung, die Anforderung 7 mit 1 KB je Datensatz begrenzt. Die Anfrage geht in einem Rahmen zum Worker; dessen Grenze von 64 MB erlaubt rund 1,4 Millionen Seiten je gestreamter Ausgabe.
- Objektströme und Linearisierung schreibt ein qpdf-Nachlauf; dafür gilt die Zusage nicht.

## 9. Tests
- `spork-data`: Kodierungen und Trennzeichen aus Anforderung 1, Felder in Anführungszeichen mit Zeilenumbruch, Kopfzeile mit leeren und doppelten Namen, ohne Kopfzeile, Auswahl, XLSX mit Zahlen, Datum, Wahrheitswert und Formel, Fehler.
- Engine: Bindung bei Schneiden & Stapeln und N-up, nicht erlaubte Generatoren, fehlende Datenquelle, Stücke je Nutzen mit Nummer und Datensatz, Stück ohne Datensatz, unbekanntes Feld (eine Meldung), Kennzeichnung variabler Marken, Golden-Job.
- Ausgabe: Aufteilen nach Datensätzen; getrennte Ausgabe mit verkürztem Hintergrund und Render-Vergleich; QR-Orakel auf einem Feld. Umrisse und Kopf stimmen bei jedem Engine-Testjob mit den fertigen Bogen überein.
- Streaming: dieselbe Anfrage gestreamt und am Stück ergibt dieselben Bytes, mit und ohne Objektströme, in `spork-pdf` und über den Worker; ein Bogen, der zweimal gebraucht wird, wird zweimal angefragt; ohne Köpfe, mit fehlendem Bogen oder nach Abbruch schreibt der Streaming-Weg nichts. Ende zu Ende: eine CSV-Datei, geplant von der Engine, gestreamt über den Worker, bytegleich mit der Ausgabe am Stück. 100.000 Datensätze mit der Speichergrenze aus Anforderung 7 (`nightly_vdp_streaming_memory` in `spork-cli`, Linux, im Nightly-Lauf; Planung im Testprozess und Komposition im Worker zählen zusammen).
