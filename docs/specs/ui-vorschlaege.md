# UI-Anforderungen aus den Gestaltungsvorschlägen (Abnahmepunkt 1)

> Verfasst von Opus am 2026-12-07. Grundlage sind Gestaltungsvorschläge mit Mockup, die der Projektinhaber am Abnahmepunkt 1 eingereicht hat. Sie sind hier geprüft und als Anforderungen formuliert. Eingearbeitet in Kap. 07 (7.1, 7.2, 7.4, 7.8, 7.9) und 07b (7.5, 7.6); die Werte der Design-Tokens stehen in `design-prototyp.md` Abschnitt 2. Die Shell-Specs in M6b bauen darauf auf; der Prototyp wird dann angepasst (7.12).

## 1 Entscheidungen
- **Gestaltungsrichtung „Neutrales Pult“** in Dunkel und Hell (Wahl des Projektinhabers). Alle Bedienflächen sind unbunt und liegen in der Helligkeit dicht beieinander. Halt geben Feldkanten, die Unterstreichung des aktiven Tabs und die gefüllte Hauptschaltfläche. Der Bogen bleibt der einzige helle, große Gegenstand im Fenster.
- **Akzentfarbe getrennt vom Thema:** unter „Darstellung“ stehen „Thema“ und „Akzentfarbe“ als zwei Einstellungen. Jedes Thema merkt sich seine Akzentfarbe. Beides wirkt sofort bei offenem Auftrag (7.1 Nr. 14).
- **Acht Akzentfarben:** Limette, Orange, Hellblau, Dunkelblau, Pink, Ocker (vom Projektinhaber gewünscht) sowie Türkis und Violett. Standard: Hellblau im Thema Dunkel, Dunkelblau im Thema Hell (vorläufig, Projektinhaber kann ändern).
- Verworfen: die zweite Richtung „Klare Konturen“ (härtere Flächenstufen, violetter Fokus) und die Akzentfarben Smaragdgrün und Koralle (siehe 2).

## 2 Prüfergebnis
- **Kontraste nachgerechnet** (WCAG-Formel): Die angegebenen Werte für Flächen, Feldkanten, Akzentfarben, Papier zu Canvas (11,03 : 1 dunkel, 3,36 : 1 hell) und Auswahlkontur zu Papier (5,73 : 1) stimmen.
- **Smaragdgrün und Koralle verworfen:** Smaragdgrün ist von `success` kaum zu unterscheiden (Farbabstand ΔE 4–5), Koralle im Thema Dunkel von `danger` (ΔE 5). Eine Hauptschaltfläche oder ein Fokusring in diesen Farben läse sich wie ein Status. Hellblau (ΔE 10–11 zu `info`) und Ocker (ΔE 14–17 zu `warning`) bleiben, weil der Projektinhaber sie gewünscht hat und Status nie allein über Farbe läuft (7.1 Nr. 10); dazu gelten die Regeln in 3.
- **`success` im Thema Hell** erreicht auf `surface-3` nur 4,46 : 1. Neu `#157046` (mindestens 4,89 : 1).
- **Text und Linien unbunt:** `text-primary`, `text-secondary` und `border` waren leicht bläulich. Sie werden durch Grau gleicher Helligkeit ersetzt; die Kontraste bleiben gleich.
- **Akzent nie als Textfarbe:** Hellblau erreicht im Thema Hell als Kontur nur 3,90 : 1. Das reicht für Fokusring und Unterstreichung (3 : 1), nicht für Text (4,5 : 1).
- **Begriffe nach Glossar (12.3):** „Formen“ statt „Druckformen“, „Quellseite“ statt „PDF-Seite“ (Quellen können auch Rasterbilder sein). Neu im Glossar: Einblendung, Kostenindex, Akzentfarbe, Quellseite.
- **Anzeigegenauigkeit offen:** Wie viele Nachkommastellen ein Feld je Einheit zeigt, legt die Inspector-Spec in M6b fest. Die Engine rechnet immer mit dem vollen Wert.
- Keine der Vorschläge verletzt die Designprinzipien (7.1) oder die technischen Grenzen von egui (ADR-0013).

## 3 Regeln für Farben
- `accent` zeichnet Fokusring, Unterstreichung aktiver Tabs und die Kontur der Hauptschaltfläche. `accent-fill` füllt Hauptschaltflächen. `on-accent` ist der Text darauf.
- Erreicht `accent-fill` zur umgebenden Fläche weniger als 3 : 1, bekommt die Schaltfläche eine 2-px-Kontur in `accent`.
- Die Akzentfarbe wirkt nur auf Bedienelemente. Canvas, Bogen, Auswahlkontur am Bogen (`canvas-selection`) und Statusfarben bleiben fest.
- Fehler an einem Feld zeigen Symbol, Text unter dem Feld und eine Feldkante in `danger`. Der Fokusring sitzt mit 2 px Abstand außen. So bleiben Fokus und Fehler auch bei ähnlicher Akzentfarbe unterscheidbar.
- Die Farbwahl ist eine Liste mit sichtbarem Farbnamen und Häkchen an der gewählten Farbe; Pfeiltasten bewegen den Fokus, Enter übernimmt. Der Bildschirmleser nennt Farbname und Auswahlzustand. Gespeichert wird sie als Ansichtseinstellung, nicht im Auftrag.

## 4 Anforderungen
Jede Anforderung nennt Arbeitsschritt, Eingabe, erwartetes Ergebnis und Abnahmetest. Für alle gilt: per Tastatur bedienbar, Bedienelemente mit zugänglichem Namen, Zielgröße mindestens 24 × 24 px auch bei 80 % UI-Skalierung, Abnahme auf Deutsch und Englisch, bei 200 % und mit dem Keymap-Preset „Ohne Einzeltasten“.

### U1 Dokumente und Arbeitsbereiche in getrennten Zeilen (7.2) · mittel
Unter dem Menü stehen zwei Zeilen. Oben stehen die Dokument-Tabs und rechts die Auftragsaktionen: Suche, Rückgängig/Wiederholen, Prüf-Badge und Exportieren. Darunter folgen die Arbeitsbereiche als eigene Tab-Zeile mit 32 px Höhe; der aktive Tab hat eine 2-px-Unterstreichung in `accent`. Das kostet 32 px Höhe; unter macOS entfällt dafür die Menüzeile im Fenster.
- **Arbeitsschritt:** zwischen zwei Aufträgen wechseln und exportieren.
- **Eingabe:** Dokument-Tab wählen, dann den Arbeitsbereich wechseln.
- **Ergebnis:** Aktiver Auftrag und aktiver Arbeitsbereich sind getrennt markiert; „Exportieren“ gilt für den aktiven Auftrag.
- **Abnahmetest:** Bei 1024 × 640 und 200 % sind aktiver Auftrag, Arbeitsbereich, Prüf-Badge und Exportieren per Tastatur und Maus erreichbar; überzählige Tabs stehen unter „Mehr“ (More). Dokumente und Arbeitsbereiche sind zwei getrennt benannte Tab-Gruppen; ein Dokument mit ungespeicherten Änderungen meldet das dem Bildschirmleser.

### U2 Vorder- und Rückseite im selben Maßstab (7.5) · groß
In der Ansicht „Beide“ haben Vorder- und Rückseite denselben Maßstab und eine gekoppelte Navigation; die Lage jeder Seite (Anlage, Greiferrand, Kopf) liefert die Engine. Die Einblendungen unterscheiden sich nicht nur über Farbe: Schnittlinie durchgezogen, Falzlinie gestrichelt, Greiferrand schraffiert. Maßlinien über Seiteninhalten haben einen schwarz-weißen Saum, ihre Beschriftung steht auf einer festen Fläche. Unter einer Mindestbreite stehen beide Seiten untereinander.
- **Arbeitsschritt:** Bogen wenden und einen Steg prüfen.
- **Eingabe:** „Beide“ wählen, Druckart ändern, Steg ziehen oder im Zahlenfeld ändern.
- **Ergebnis:** Beide Seiten zeigen die gültige Anlage, denselben Maßstab und die aktuelle Geometrie. Ein beendeter Zug ist ein Undo-Schritt; `Esc` bricht den laufenden Zug ab.
- **Abnahmetest:** Ein asymmetrischer Referenzbogen in Schön- und Widerdruck, Umschlagen und Umstülpen zeigt auf beiden Seiten die richtige Anlage. Die Geometrie ändert sich in unter 50 ms nach der Eingabe (7.1 Nr. 9). Jeder Nutzen ist über das Struktur-Panel erreichbar; sein Name nennt Bogen, Bogenseite und Seite im Auftrag.

### U3 Herkunft und Zurücksetzen im Inspector (7.6) · mittel
Das Herkunftssymbol steht in jeder Zeile an derselben Stelle zwischen Beschriftung und Eingabe. `✎` ist eine Schaltfläche (24 × 24 px) mit dem Namen „<Feld> auf Automatik zurücksetzen“. Eine Prüfmeldung zum Feld steht mit Symbol und Text unter dem Feld, getrennt vom Herkunftssymbol. Feldzustände: lesbar, bearbeitbar, Entwurf, ungültig, überschrieben. Bei schmalem Dock steht die Beschriftung über der Eingabe.
- **Arbeitsschritt:** einen Steg überschreiben und zur Automatik zurückkehren.
- **Eingabe:** im Feld „Kopfsteg“ `10mm + 2pt` eingeben, Enter, danach `✎` auslösen.
- **Ergebnis:** Das Feld zeigt den gerundeten Wert und `✎`; die Engine speichert den vollen Wert. Zurücksetzen entfernt die Überschreibung und zeigt den wirksamen Wert mit seiner Herkunft (ƒ, ⬡ oder ↳).
- **Abnahmetest:** Rückgängig stellt die Überschreibung wieder her. Ein ungültiger Ausdruck zeigt den Fehler am Feld, die Vorschau behält den letzten gültigen Wert, `Esc` verwirft den Entwurf. Der Bildschirmleser liest „Kopfsteg, 12 mm, manuell überschrieben“.

### U4 Seite im Auftrag und Quellseite unterscheiden (7.4 Seiten) · mittel
Jede Kachel im Panel „Seiten“ zeigt groß die Seite im Auftrag, darunter Datei, Quellseite und Prüfstatus. Neuer Befehl „Verschieben nach …“ (Move to …) mit Zielposition, auch im Menü „Seiten“.
- **Arbeitsschritt:** Seitenfolge vor dem Ausschießen korrigieren.
- **Eingabe:** Seite 17 im Auftrag wählen, „Verschieben nach …“, Zielposition 5.
- **Ergebnis:** Dieselbe Quellseite steht an Position 5; Quellbezug, Prüfmeldungen und Fokus folgen ihr. Ein Undo-Schritt.
- **Abnahmetest:** Mit zwei Quellen und zusammen 1.000 Seiten verschieben; das Raster scrollt zum Ziel und fokussiert es; Rückgängig stellt die alte Folge her. Der Bildschirmleser nennt Seite im Auftrag, Quellseite, Datei und Prüfstatus.

### U5 Bogenleiste mit Filter und Sprung (7.4 Bogenleiste) · mittel
Die Bogenleiste hat die Schalter „Alle“ und „Mit Prüfmeldungen“ (With check messages) sowie das Feld „Bogen [n] von N“ mit Vor/Zurück. Miniaturen zeigen Vorder- und Rückseite in fester Reihenfolge und ein Symbol mit der Zahl der Meldungen.
- **Arbeitsschritt:** die Bögen mit Meldungen einer großen Sammelform abarbeiten.
- **Eingabe:** Filter einschalten, mit Pfeiltasten oder dem Nummernfeld wechseln.
- **Ergebnis:** Die Leiste zeigt nur betroffene Bögen mit ihrer echten Nummer. Ein Sprung auf einen Bogen außerhalb des Filters schaltet sichtbar auf „Alle“ und fokussiert das Ziel.
- **Abnahmetest:** 500 Bögen mit Meldungen auf 3, 217 und 497: Gefiltert stehen genau diese drei in dieser Reihenfolge; Bogen 350 lässt sich direkt anspringen. `Pos1`/`Ende` springen an die Grenzen der Liste. Der Name einer Miniatur lautet z. B. „Bogen 217 von 500, eine Warnung“. Die Zahl stammt aus denselben Prüfdaten wie das Panel „Prüfungen“.

### U6 Prüfmeldung führt zur Stelle und zur Korrektur (7.4 Prüfungen) · mittel
Jeder Eintrag im Panel „Prüfungen“ zeigt Schweregrad, Text und Objektpfad (z. B. „Bogen 3 › Rückseite › Nutzen 2“) und zwei Aktionen: „Zur Stelle“ (Go to location) und „Beheben“ (Fix). Der Sprung geht in der Reihenfolge Arbeitsbereich → Dock → Scrollposition → Fokus. „Beheben“ öffnet die passende Korrektur im Dock, nie einen modalen Dialog.
- **Arbeitsschritt:** fehlenden Anschnitt finden und korrigieren.
- **Eingabe:** Warnung wählen, „Zur Stelle“, dann „Beheben“.
- **Ergebnis:** Der Canvas zeigt Bogenseite und Nutzen, der Inspector den zuständigen Kontext, das Dock eine zulässige Korrektur oder den nächsten Schritt.
- **Abnahmetest:** Für eine Warnung auf der Rückseite von Bogen 3 landen Canvas und Fokus am richtigen Nutzen. Eine Korrektur löst eine neue Prüfung aus; Rückgängig stellt Zustand und Meldung wieder her. Das Ziel wird vor dem Sprung gegen den aktuellen Auftragsstand aufgelöst. Nach einer Prüfung meldet der Bildschirmleser einmal das Ergebnis, nicht jede Einzelmeldung.

### U7 Layout-Vorschläge als Entscheidungshilfe (7.4, 7.8) · mittel
Jede Karte zeigt einen Mini-Bogen, dieselben drei Kennzahlen in derselben Reihenfolge (Nutzung, Formen, Kostenindex) und einen Satz mit dem Grund für die Variante. Kostenindex 100 ist die günstigste der angezeigten Varianten. Angezeigt werden höchstens drei Varianten, die die harten Regeln erfüllen (5.14). Anwählen zeigt eine Vorschau; „Layout übernehmen“ (Apply layout) ist ein Undo-Schritt.
- **Arbeitsschritt:** aus einer neuen Quelle ein Layout wählen.
- **Eingabe:** Produkt, Presse und Papier wählen, eine Karte fokussieren, „Layout übernehmen“.
- **Ergebnis:** Die Layoutwahl steht im Auftrag; die Karten bilden eine Auswahlgruppe, deren Namen Layout, Kennzahlen und Grund enthalten.
- **Abnahmetest:** Ein Auftrag mit nur zwei gültigen Varianten zeigt zwei Karten. Ohne Kostengrundlage steht „Kosten nicht berechenbar“ (Cost unavailable). Ändert sich die Grundlage (Presse, Papier), werden die Karten neu berechnet und eine überholte Auswahl sichtbar ersetzt.

### U8 Befehlspalette unterscheidet Befehle und Ziele (7.1 Nr. 7) · mittel
Jeder Treffer zeigt seine Art (Befehl, Feld, Bogen, Panel, Arbeitsbereich, Datei) und bei Feldern den Objektpfad. Gleichnamige Felder mehrerer Layouts erscheinen als getrennte Treffer. Angeheftete Befehle und belegte Kürzel stehen im Treffer. Treffer zu Feldern nutzen denselben Sprung wie U6.
- **Arbeitsschritt:** vom Canvas direkt zu einem Feld springen.
- **Eingabe:** `Strg/⌘+K`, „Bundsteg“, Treffer „Layout 2 › Anordnung“, Enter.
- **Ergebnis:** Der Inspector zeigt Layout 2, klappt „Anordnung“ auf und fokussiert „Bundsteg“.
- **Abnahmetest:** Bei zwei gleichnamigen Feldern trifft die Wahl genau Layout 2. `Esc` vor der Auswahl gibt den Fokus an den Ausgangspunkt zurück. Der Bildschirmleser liest „Feld, Bundsteg, Layout 2“.

### U9 Ausgabe zeigt, welcher Auftragsstand ausgegeben wird (7.4 Ausgabe) · groß
Die Ausgabevorschau hat die feste Zeile „Geometrie exakt · Farbe näherungsweise“ (7.1 Nr. 17) und einen Status „Vorschau wird aktualisiert“ (Updating preview), solange Hintergrundarbeit nachzieht. Ein Export schreibt alle gewählten Dateien (Druck-PDF, Schnittdaten, Auftragsdaten) aus einem einzigen Auftragsstand, samt den für diesen Stand geltenden Prüfungen (Job-Snapshot, 3.3). Gerenderte Vorschaubilder und Prüfergebnisse tragen den Auftragsstand, aus dem sie stammen; verspätete Ergebnisse eines älteren Stands werden verworfen.
- **Arbeitsschritt:** zusammengehörige Dateien ausgeben.
- **Eingabe:** Ausgabeprofil wählen, eine Marke verschieben, mehrere Datenarten exportieren.
- **Ergebnis:** Die Geometrie folgt sofort; alle Dateien enthalten die neue Position.
- **Abnahmetest:** Bei künstlich verzögerter Aktualisierung enthalten PDF und Schnittdaten dieselbe neue Position. Eine blockierende Meldung nennt die betroffene Datenart und führt zur Stelle. Der Bildschirmleser meldet Beginn, Ende und Fehler je einmal.

### U10 Fachpictogramme mit sichtbarem Bezugspunkt (7.9) · mittel
Alle Fachpictogramme haben dieselbe asymmetrisch markierte Bogenecke als Bezugspunkt. Druckarten zeigen zusätzlich die Wendeachse, Falzschemata die nummerierte Falzfolge, Bindungen die Bindekante. Pictogramm, Kurzhilfe (bei Fokus oder Zeiger, `Esc` schließt) und Canvas leiten sich aus denselben Daten ab.
- **Arbeitsschritt:** Druckart für einen zweiseitigen Auftrag wählen.
- **Eingabe:** Option fokussieren, Kurzhilfe ansehen, Auswahl bestätigen.
- **Ergebnis:** Kurzhilfe und Canvas zeigen dieselbe Lage von Anlage und Wendeachse.
- **Abnahmetest:** In Graustufen sind Umschlagen, Umstülpen und Schön- und Widerdruck an Text, Eckmarke und Achse unterscheidbar, auch bei 16 px. Die Nummernfolge eines Falzschema-Pictogramms stimmt mit der Falzvorschau überein.

## 5 Reihenfolge
1. **U6** Prüfmeldung → Stelle → Korrektur: verkürzt den Weg vom Fehler zur richtigen Eingabe; die stabilen Objektpfade tragen danach auch U5 und U8.
2. **U3** Herkunft und Zurücksetzen: schützt vor plausiblen, aber überholten Werten nach einem Wechsel von Presse, Vorlage oder Bindung.
3. **U2** Vorder- und Rückseite: Hier prüft der Bediener, was gedruckt und weiterverarbeitet wird; der asymmetrische Referenzbogen dient zugleich als Testfall für die 50-ms-Vorschau.
