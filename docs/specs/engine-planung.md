# Engine: Auto-Planung und Kostenmodell

> Verbindliche Festlegungen der Engine (M5) zu Layout-Vorschlägen und Kosten. Ergänzt `docs/plan/05-engine.md` (5.14, 5.19). Code: `crates/spork-engine/src/suggest.rs`, Modell `crates/spork-model/src/suggest.rs`.

Die Engine schlägt für einen Teil eines Produkts Layouts vor. Sie erzeugt Kandidaten, plant jeden mit der normalen Pipeline, verwirft die, die harte Regeln verletzen, bewertet den Rest mit dem Kostenmodell und gibt die besten zurück. Die Übernahme ersetzt die Layouts des Teils (Plan 5.14, Katalog C25 und D09, UI U7).

## 1. Anfrage (`SuggestRequest`)
- `part`: Der Teil, für den Layouts vorgeschlagen werden. Das Produkt ist sein Besitzer.
- `layout`: Id des vorgeschlagenen Layouts. Die Engine erzeugt keine Ids (ADR-0016).
- `presses`, `sheets`, `folds`: erlaubte Pressen, Bogenformate und Falzschemata der Bibliothek. Leer heißt: alle der Bibliothek. Unbekannte Ids fallen weg.
- `work_styles`: erlaubte Druckarten; leer heißt: alle, die zum Teil passen (3).
- `paper`: Papier, wenn der Teil keines nennt.
- `against_grain`: Falzbogen gegen die Laufrichtung erlauben (Ausnahme im Einzelfall, 4).
- `folder`: Grenzen der Falzmaschine: größter Bogen und höchste Zahl der Falze.
- `costs`: Kostenmodell (6).
- `top`: Zahl der Vorschläge, Standard 3.

**Basis-Layout:** das erste Layout des Auftrags, das den Teil nennt oder keinen Teil nennt (ein Layout ohne Teile nimmt alle Teile). Aus ihm übernimmt jeder Kandidat Namen, Marken, Stege, Bundzuwachs, Blockausrichtung und Anlage. Platte, Greiferrand, nicht druckbare Ränder und Passerkorrektur gehören zur Presse: Ein Kandidat übernimmt sie nur, wenn das Basis-Layout keine Presse nennt oder dieselbe wie er. Die Laufrichtung kommt vom Papier, ohne Papier aus dem Basis-Layout, sonst gilt Schmalbahn. Ist das Basis-Layout ein Signatur-Layout, übernimmt der Kandidat dazu Zellparameter, Vakat-Strategie, Sammeln, Lagen sowie Lage und Gewichte kleinerer Falzbogen aus dem Signaturplan. Ist es ein Nutzen-Layout, übernimmt er Abstände, die Muster vorn und hinten und das Auffüllen des letzten Bogens. Ohne Basis-Layout gelten die Standardwerte; der Vorschlag heißt wie der Teil, und Nutzen bekommen als Abstand den doppelten größten Anschnitt der Seiten des Teils. Überschreibungen einzelner Nutzen und Zuordnungsregeln übernimmt kein Kandidat: Der Vorschlag nimmt alle Seiten des Teils.

**Vorlagen mit `auto_layout`:** `SuggestRequest::within(layout)` grenzt die Anfrage auf Presse, Papier und Druckart des Vorlagen-Layouts ein. Die Auto-Planung wählt dann nur Bogen und Schema (Kap. 08, „innerhalb der Grenzen der Vorlage“).

## 2. Absicht
- Endformat und Seitenzahl kommen aus den Seiten des Teils, Bindung und Auflage aus dem Produkt. Ohne Auflage gilt 1.
- Farbigkeit: Nennt der Teil sie (`colors`), gilt sie als angegeben. Sonst schätzt die Engine sie: 4 (CMYK) plus die Zahl der verschiedenen Sonderfarben auf den Seiten des Teils, auf beiden Seiten gleich, bei einseitigen Teilen hinten 0. Exakt wird die Plattenzahl erst mit dem Separations-Worker (M14). Das Ergebnis nennt, ob die Platten angegeben oder geschätzt sind.
- **Familie** des Teils:
  - **Falzbogen:** Inhalt, Beilage oder eigener Teil eines gebundenen Produkts mit Rückendrahtheftung, Klebebindung, Fadenheftung oder Lay-flat-Bindung, außerdem ein Umschlag aus Einzelseiten (U1–U4).
  - **Nutzen:** flache und gefalzte Produkte, Teile der Art „flach“, ein Umschlag als Montagefläche und ein Schutzumschlag.
  - Sonst (Spirale, Wire-O, Kopfbindung, ungebunden) gibt es keine Vorschläge; das Ergebnis meldet `unsupported`.
  - Ebenso keine Vorschläge bekommt ein Teil, den ein Layout mit variablen Daten ausschießt (ein Layout, das ihn nennt oder keinen Teil nennt): Die Übernahme ersetzte dieses Layout und löste die Bindung an die Datensätze (Spec VDP 3).
- **Zweiseitig** ist ein Teil der Familie Falzbogen immer, einer der Familie Nutzen, wenn er mehr als eine Seite hat und hinten druckt (Farbigkeit hinten nicht 0).

## 3. Suchraum
Pressen × Bogen × Ausrichtungen × Generatoren × Druckarten, in dieser Reihenfolge und jeweils nach Id sortiert.
- **Papier:** das des Teils, sonst das der Anfrage, sonst keines (ohne Preis, Laufrichtung wie in 1).
- **Bogen:** Hat das Papier ein Bogenformat, nur dieses. Sonst die erlaubten Bogenformate, die die Presse fasst: kurze Seite zwischen den kurzen Seiten von kleinstem und größtem Bogen der Presse, lange Seite ebenso.
- **Ausrichtungen:** hoch und quer; bei quadratischem Bogen nur hoch.
- **Generatoren:**
  - Falzbogen: Je erlaubtem Schema ein Hauptschema. Infrage kommen Schemata, deren Seitenzahl durch 4 teilbar ist, die nur in der Mitte falzen und höchstens so viele Falze haben, wie die Falzmaschine kann; für einen Umschlag nur 4-seitige. Der Signaturplan ist „Auto“ mit den erlaubten Schemata, die weniger Seiten haben. Falzbogen je Bogen: 1 × 1, 2 × 1, 1 × 2 und 2 × 2, je nachfolgend. Sammeln: Ineinanderstecken bei Rückendrahtheftung, sonst Zusammentragen.
  - Nutzen: Step & Repeat, Nutzengröße = größtes Endformat der Seiten des Teils, Zeilen und Spalten automatisch, Drehung „beste“, vorn dieselbe Seite, hinten die Folgeseite (einseitig: nichts).
- **Druckarten:** Zweiseitig: Schön- und Widerdruck, Umschlagen, Umstülpen, Perfektor nur auf Pressen mit Perfektor. Einseitig: Schöndruck allein. Die Anfrage kann das weiter eingrenzen.

## 4. Harte Regeln
Ein Kandidat fällt weg, wenn
1. die Planung eine Meldung der Stufe Fehler liefert (z. B. `E_SHEET_TOO_SMALL`, `E_INVALID_VALUE`),
2. ein Nutzen außerhalb des druckbaren Bereichs liegt (`W_SLOT_OUTSIDE_PRINTABLE`) oder eine Marke abgeschnitten wird (`W_MARK_CLIPPED`, „passt in den druckbaren Bereich inklusive Marken“),
3. ein Falzbogen gegen die Laufrichtung läuft (`W_GRAIN_DIRECTION`), außer die Anfrage erlaubt es,
4. ein Falzbogen größer ist als der größte Bogen der Falzmaschine (der ganze Falzbogen mit den Stegen seiner Zellen, jeder Bogen einer Lage für sich, kurze und lange Seite verglichen) oder ein gefalztes Produkt mehr Falze braucht, als sie kann, oder offen größer ist als ihr größter Bogen,
5. die Planung keinen Bogen ergibt,
6. ein Falzbogen-Kandidat sein Hauptschema nicht verwendet, etwa weil es nicht auf den Bogen passt und der Signaturplan nur kleinere Schemata nimmt (Spec Geometrie 7b): Er wiederholt den Kandidaten, dessen Hauptschema sein größtes verwendetes ist.

Regeln 1, 3, 4, 5 und 6 prüft die Engine an jedem Kandidaten, Regel 2 für Marken erst beim Auswählen (7), weil Marken je Bogen aufgelöst werden. Regel 4 für gefalzte Produkte prüft sie vor der Suche: Dann gibt es keine Kandidaten. Meldungen der Stufe Fehler, die schon der Auftrag ohne Layouts liefert, zählen nicht gegen einen Kandidaten. Die Engine plant jeden Kandidaten allein, ohne die übrigen Layouts des Auftrags, aber mit den Rücken des ganzen Auftrags: Ein Umschlag behält die Rückenbreite, die Papier und Vakatseiten der Inhaltslayouts ergeben (Spec Geometrie 7g).

## 5. Kennzahlen (`SuggestFigures`)
Je Bogen des Plans gelten Exemplare (`copies`) und Druckauflage (`run_length`, mit Zuschuss) wie in Spec Geometrie 9.
- `sheets`: verschiedene Bogen; `paper`: Druckbogen = Summe der Druckauflagen; `paper_area`: Papierfläche in m² = Summe der Druckauflagen × Bogenfläche.
- `forms`: Druckformen, je Bogen zwei bei Schön- und Widerdruck und Perfektor, sonst eine (Glossar „Form“).
- `plates`: Platten, nur auf Offsetpressen. Je Bogen bei eigener Rückseitenform Farben vorn + hinten, beim Umschlagen und Umstülpen die größere der beiden, sonst vorn. `plates_estimated` sagt, ob die Farbigkeit geschätzt ist.
- `impressions`: Drucke = Druckauflage × bedruckte Seiten (eine im Schöndruck allein, sonst zwei), je Bogen summiert. Im Digitaldruck sind das die Klicks.
- `folded_sheets`: Falzbogen-Exemplare = Exemplare × Falzbogen auf dem Bogen (jeder Bogen einer Lage zählt einzeln; beim Umschlagen und Umstülpen mal 2); bei gefalzten Produkten Exemplare × Nutzen je Bogen. `fold_steps`: jedes davon mal die Falze seines Schemas.
- `cuts`: Schnitte des Schnittplans je Form × Stapel, Stapel = ⌈Druckauflage ÷ Bogen je Stapel⌉ (Standard 500).
- `utilization`, `blank_pages`, `signatures` aus der Statistik.

## 6. Kostenmodell (`CostModel`)
Bestandteile mit Menge und Preis:

| Bestandteil | Menge | Preis |
|---|---|---|
| Papier | `paper_area` | Anfrage `paper_per_m2` |
| Papier ohne Preis je m² | `paper` | Papier `price_per_1000` ÷ 1000 |
| Platten | `plates` | Presse `per_plate` |
| Einrichten | `forms` | Presse `setup_per_form` |
| Drucke | `impressions` | Presse `per_impression` |
| Falzen | `folded_sheets` | Anfrage `per_folded_sheet` |
| Schneiden | `cuts` | Anfrage `per_cut` |

- Jeder Bestandteil hat ein Gewicht (Standard 1, 0 schaltet ihn ab).
- **Papier:** Ein Preis je 1000 Bogen gilt für das Bogenformat des Papiers. Über verschiedene Bogenformate vergleicht nur der Preis je m² der Anfrage richtig.
- **Falzen** kostet je Falzbogen-Exemplar: Ein Durchgang durch die Falzmaschine kostet ungefähr gleich viel, ob er einen oder drei Falze bringt. Nach Falzschritten wären ein 8-Seiter und zwei 4-Seiter gleich teuer.
- **Kostengrundlage:** Geld, wenn das Papier einen Preis hat (`paper_per_m2` der Anfrage oder `price_per_1000` des Papiers jedes Kandidaten) und jede Presse unter den Kandidaten Kosten trägt (mindestens ein Wert über 0). Dann sind die Kosten Σ Gewicht × Menge × Preis; Falzen und Schneiden zählen nur mit Preis. Sonst **Punkte**: Σ Gewicht × (Menge + 1) ÷ (beste Menge + 1) über Papierfläche, Platten, Formen, Drucke, Falzbogen und Schnitte; beste Menge ist die kleinste unter den Kandidaten, die die Planung bestehen. Das „+ 1“ hält Bestandteile mit Menge 0 (Platten im Digitaldruck) rechenbar.
- `cost` nennt die Kosten nur bei Geld; bei Punkten ist es leer („Kosten nicht berechenbar“, U7).
- **Kostenindex:** 100 × Wert ÷ Wert des besten Vorschlags, gerundet.

## 7. Auswahl
- Kandidaten, die die Planung bestehen, sortiert nach Wert, dann weniger Druckbogen, weniger Formen, dann Reihenfolge des Suchraums.
- **Vielfalt:** Je Presse, Bogenformat, Hauptschema (Nutzen: keines) und Druckart nur der beste; Ausrichtung und Falzbogen je Bogen ergeben keinen eigenen Vorschlag.
- In dieser Reihenfolge baut die Engine die Bogen jedes Kandidaten und prüft Regel 2 an den Marken, bis `top` Vorschläge feststehen.

## 8. Begründung („Warum?“)
Je Vorschlag die Kennzahl, in der er die anderen angezeigten am deutlichsten schlägt: relativer Vorsprung vor dem besten Wert der anderen, geprüft in der Reihenfolge Druckbogen, Formen, Platten, Bogenausnutzung, Vakatseiten, Falzbogen, Schnitte; bei gleichem Vorsprung gilt die frühere. Die Begründung nennt die Kennzahl, den eigenen und den besten anderen Wert.
- Ist der Vorschlag der einzige: „einzige gültige Variante“.
- Schlägt der erste Vorschlag die anderen in keiner Kennzahl: „bester Gesamtwert“.
- Schlägt ein späterer die anderen in keiner Kennzahl, nennt die Begründung, worin er sich vom ersten unterscheidet: andere Presse, sonst anderes Bogenformat, sonst anderes Falzschema, sonst andere Druckart. Angezeigte Vorschläge unterscheiden sich immer in einem davon (7).

Texte DE/EN in `spork-i18n` (`suggest.ftl`, `I18n::suggest_reason`): Mengen als ganze Zahlen, die Bogenausnutzung in Prozent mit einer Nachkommastelle.

## 9. Ergebnis und Übernahme
- `Suggestions`: Vorschläge, Kostengrundlage, Zahl der Kandidaten und der gültigen, Zustand (`ok`, `unknown_part`, `unsupported`, `none_valid`; Text mit `I18n::suggest_status`).
- Ein Vorschlag (`Suggestion`) trägt das fertige Layout (Presse, Papier, festes Bogenformat mit Ausrichtung, Druckart, Generator), das Bogenformat der Bibliothek, Kennzahlen, Kosten, Wert, Kostenindex und Begründung.
- **Übernahme** (`suggest::apply`): Der Teil verschwindet aus allen Layouts, die ihn nennen; Layouts, denen danach kein Teil bleibt, fallen weg. Ein Layout ohne Teile nimmt alle Teile: Es bleibt unverändert hinter dem Vorschlag und nimmt die Seiten der übrigen Teile, weil jede Seite in das erste Layout kommt, das sie nimmt. Deckt der Vorschlag alle Teile des Auftrags ab, fällt es weg. Das Layout des Vorschlags steht an der Stelle des ersten betroffenen Layouts, sonst am Ende. Rückgängig macht das die Session als einen Schritt.
- **Budget:** Vorschläge für einen Teil von 64 Seiten über die eingebaute Bibliothek in unter 1 s (optimierter Build, Messung wie Plan 9.4, `measure_suggest_64_pages`). Gemessen 2026-12-08: 0,61 s für 6144 Kandidaten mit Standardmarken.

## 10. Eingebaute Falzschemata für Falzbogen
Die Bibliothek bringt neben dem Kreuzfalz 8-seitig Falzbogen mit 4 (ein Falz), 16 (drei Kreuzfalze) und 32 Seiten (vier Kreuzfalze) mit, damit die Auto-Planung gebundene Produkte ohne eigene Schemata planen kann. Der letzte Falz bildet den Rücken.
