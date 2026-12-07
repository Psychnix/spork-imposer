# 07 – UI/UX-Konzept

> Modell: Konzept **Opus** (dieses Kapitel + Prototyp in M1, Spezifikationen in M6b), Umsetzung **Sonnet** (M7–M11), UX-Audit **Opus** (M14).
> Leitbild: *„Der Bogen im Mittelpunkt, jede Funktion einen Griff entfernt.“* – voller Funktionsumfang (Kap. 02), aufgabenorientiert, nicht-modal, direkt manipulierbar, durchsuchbar.

## 7.1 Designprinzipien (verbindlich, jede UI-PR wird daran gemessen)
1. **Arbeitsbereiche je Aufgabe.** Aufgabenbezogene, gekachelte Layouts als Tabs. Panels liegen gekachelt neben dem Canvas, der Bogen bleibt als Arbeitsgegenstand frei sichtbar; Floating/Popout auf Benutzerwunsch.
2. **Schrittweise erschlossen.** Einfachheit entsteht durch Arbeitsbereiche, eingeklappte „Erweitert“-Sektionen und gute Defaults; so arbeiten Einsteiger und erfahrene Bediener in derselben Oberfläche.
3. **Ansicht und Auftrag sind getrennt.** Panels, Arbeitsbereiche und Sektionen sind Ansichten auf die Session (4.9); den Auftrag ändern nur Befehle mit Undo-Schritt.
4. **Ein Inspector, ein Kontext.** Der Inspector zeigt die Felder des gewählten Objekts. Die Kontext-Tabs folgen der Modellhierarchie aus 4.3/4.4 (Auftrag · Produkt · Teil · Layout · Bogen · Nutzen · Seite, dazu Marke und Ausgabe). Eine **Pfadzeile** nennt das Objekt („Layout 1 › Bogen 3 › Nutzen 5“). Jedes Feld ist an genau eine Modelleigenschaft gebunden (`SetProperty`, 4.9); der Bediener sieht vor jeder Eingabe, welches Objekt er ändert.
5. **Herkunftssymbole.** Jedes Feld zeigt, woher sein Wert kommt: `ƒ` berechnet · `✎` manuell überschrieben (Klick = zurück zum berechneten Wert) · `⬡` aus Vorlage/Preset · `↳` geerbt (Auftrag → Layout → Nutzen) · `⚠` erzeugt eine Prüfmeldung. Vor dem Export ist so erkennbar, welche Werte von Hand gesetzt sind.
6. **Direkte Manipulation zuerst.** Stege, Ränder, Blockausrichtung, Nutzen, Hilfslinien, Marken werden im Canvas gezogen (Abstände beurteilt man am Bogen); Maße im Canvas sind per Doppelklick inline editierbar (Stift-Symbol beim Hover = auffindbar). Zahlenfelder bleiben als präzise Alternative.
7. **Alles ist auffindbar.** Jede Aktion ist ein registrierter Befehl und steht in Menü **und** Befehlspalette (`Strg/⌘+K`); Kontextmenü, Doppelklick und Tastenkürzel sind zusätzliche Wege. Die Befehlspalette findet auch **Einstellungen** („Bundsteg“ → springt ins Feld und fokussiert es), Panels, Arbeitsbereiche, Presets, Bögen („Bogen 12“), zuletzt geöffnete Dateien. Jeder Treffer zeigt seine Art und bei Feldern den Objektpfad; gleichnamige Felder mehrerer Layouts erscheinen getrennt (U8, `docs/specs/ui-vorschlaege.md`).
8. **Nicht-modal.** Modal sind nur: Betriebssystem-Dateidialoge, destruktive Bestätigungen („nicht mehr fragen“-Option), ungespeicherte Änderungen. Einstellungen, Export-Optionen, Preflight liegen als Panels/Popover/Seiten im Hauptfenster; ihre Wirkung bleibt am Bogen sichtbar.
9. **Sofortige Vorschau.** Jede Änderung wird live im Canvas sichtbar (< 50 ms). Vorder- und Rückseite gleichzeitig sichtbar; Stand und Wendeart lassen sich nur im Vergleich beider Seiten beurteilen. Exakte Ausgabevorschau auf Knopfdruck.
10. **Status mit Symbol und Text (WCAG 1.4.1).** Immer Icon + Text + Tooltip, jeder Zustand bleibt in Graustufen und bei Farbfehlsichtigkeit lesbar; Prüfmeldungen verlinken auf die Stelle und bieten „Beheben“.
11. **Eine Bibliothek für alle Assets.** Vorlagen, Markensätze, Marken, Pressen, Papiere, Formate, Falzschemata und Ausgabeprofile liegen in der **Bibliothek** (4.7), mit echten Vorschaubildern, Suche, Tags, Favoriten; alles editierbar (eingebaute Assets „duplizieren zum Bearbeiten“).
12. **Tastatur-effizient & anpassbar.** Frei belegbare Tastenkürzel; Keymap-Presets „Standard“ und „Ohne Einzeltasten“ (alle Kürzel mit `Strg`/`Alt`, WCAG 2.1.4); Keymaps als Datei export- und importierbar (gemeinsame Belegung im Team). Jede Ergebniszeile der Befehlspalette hat eine Schaltfläche zum Anheften; angeheftete Befehle stehen oben in der Liste. Die Werte des letzten Schritts lassen sich im Verlauf-Panel ändern (4.9).
13. **Erklärung am Ort der Arbeit.** Tooltips mit Mini-Illustration (z. B. animiertes Umschlagen vs. Umstülpen), `F1` = Kontexthilfe zur Doku-Stelle, Einführungstour, Beispielaufträge; Gelegenheitsnutzer kommen so ohne Handbuch zum ersten Export.
14. **Live umschaltbar.** Sprache, Thema, UI-Skalierung und Einheiten wechseln ohne Neustart bei offenem Auftrag.
15. **Mehrere Fenster, ein Zustand.** Auswahl und aktiver Bogen leben in der Session (4.9). Jedes Fenster, auch auf dem zweiten Monitor, zeigt denselben Stand.
16. **Sprach- und regionsgerecht.** Dezimalkomma, Datumsformate und Papiernamen folgen der Sprache. Das Layout ist richtungsneutral aufgebaut (Rechts-nach-links-Sprachen später möglich).
17. **Ehrliche Vorschau.** Die Vorschau zeigt Geometrie exakt, Farbe nur näherungsweise (6.3). Das steht sichtbar an der Ausgabevorschau.

## 7.2 Fensteranatomie
```
┌──────────────────────────────────────────────────────────────────────────────────────────┐
│ [≡ Menü] Datei Bearbeiten Auftrag Seiten Bogen Marken Ansicht Fenster Automatisierung Hilfe│  ← Titelleiste (Win/Linux: eigene; macOS: native Menüleiste + Ampel)
│ [Broschüre_A5.spork ●] [Visitenkarten.spork] [+]              [⌕ Suchen oder Befehl …  ⌘K] [↶][↷] [⚠ 3] [Exportieren ▸] │  ← Dokument-Tabs und Auftragsaktionen
│ Start · Seiten · Ausschießen · Marken · Falzen · Ausgabe · Automatisierung                                                │  ← Arbeitsbereiche, eigene Zeile (U1)
├──────────────────────────────────────────────────────────────────────────────────────────┤
│ Werkzeugoptionen: Einstellungen des aktiven Werkzeugs (z. B. Ausrichten/Verteilen, Snap-Optionen, Mess-Einheit) │
├──┬──────────────────┬──────────────────────────────────────────────┬────────────────────┤
│W │ Linkes Dock       │ Canvas                                        │ Rechtes Dock        │
│e │ (Seiten, Quellen, │  [Bogen 3/12 ◂ ▸] [Vorder | Rück | Beide]     │ Inspector (Kontext- │
│r │  Bibliothek,      │  Lineale, Hilfslinien, Bogen(e), Overlays,    │ Tabs + Pfadzeile)   │
│k │  Struktur)        │  Maße, Bundzuwachs-Pfeile, große Seitenzahlen │ Prüfungen, Verlauf  │
│z.│                   │  Mini-Navigator unten rechts                  │                     │
├──┴──────────────────┴──────────────────────────────────────────────┴────────────────────┤
│ Unteres Dock: Bogenleiste (alle Bögen mit Thumbnails + Problem-Badges) · Aufgaben        │
├──────────────────────────────────────────────────────────────────────────────────────────┤
│ Statusleiste: Maus/Tasten-Hinweise des Kontexts · x/y · Zoom % · Bögen 12 · Formen 6 · Nutzung 87 % · ⚠2 ⓘ1 · Quellen ✓ · Hotfolder ● · Hintergrundaufgaben │
└──────────────────────────────────────────────────────────────────────────────────────────┘
```
- **Werkzeugleiste (links, vertikal, schmal):** Auswählen `V` · Hand `H` (temporär `Leertaste`) · Zoom `Z` · Seite zuweisen `A` · Nutzen transformieren `T` (Freie Montage) · Marke einfügen `M` · Hilfslinie `G` · Messen `I` · Text `X`. Die Einstellungen des aktiven Werkzeugs stehen in den Werkzeugoptionen.
- **Dokument-Tabs:** mehrere Aufträge gleichzeitig, je eigener Verlauf und eigener Arbeitsbereich-Zustand. Dokumente mit den Auftragsaktionen und die Arbeitsbereiche stehen in zwei Zeilen (32 px für die Arbeitsbereiche), damit aktiver Auftrag und aktiver Arbeitsbereich getrennt erkennbar sind; überzählige Tabs stehen unter „Mehr“ (U1).

## 7.3 Arbeitsbereiche (Workspaces)
| Arbeitsbereich | Zweck | Standard-Panels |
|---|---|---|
| **Start** | Einstieg ohne offene Datei | Zuletzt geöffnet (mit Vorschau), Vorlagen-Galerie, „PDF hier ablegen“, Beispielaufträge, Neuigkeiten (lokal, aus Release-Notes) |
| **Seiten** | Quellen & Seitenfolge vorbereiten | Quellen, Seiten (groß), Inspector (Seite), Prüfungen (Quellen-Checks), Seitenvorschau |
| **Ausschießen** | Hauptarbeit: Layout, Bogen, Nutzen | Seiten (kompakt) / Struktur, Canvas, Inspector, Prüfungen, Bogenleiste, Layout-Vorschläge (eingeklappt) |
| **Marken** | Marken (auch Text, Barcode, Bild, Formen) | Marken-Liste (Stapelreihenfolge, gegliedert in „über dem Seiteninhalt“ und „unter dem Seiteninhalt“), Bibliothek (Marken/Markensätze), Canvas, Inspector (Marke), Variable Daten |
| **Falzen** | Falzschemata, Signaturplan, Bindung | Falzschema-Katalog, Falzfolgen-Editor (2D), 3D-Falzvorschau, Signaturplan-Tabelle, Bundzuwachs-Tabelle |
| **Ausgabe** | Prüfen & Exportieren | Ausgabevorschau (exakt gerendert), Ausgabeprofil, Datenexporte (JDF/XJDF/CIP3/Schnittdaten/Bericht), Separationen (optional), Schnittplan, Statistik & Kosten |
| **Automatisierung** | Hotfolder & Stapelverarbeitung | Hotfolder-Liste, Regel-Editor, Warteschlange, Protokoll, CLI-Befehlsgenerator |
- Arbeitsbereiche sind serialisierte Dock-Layouts + Metadaten; Benutzer kann duplizieren, anpassen, umbenennen, exportieren/importieren, auf Standard zurücksetzen. Neue Panels per „+“ in jeder Panel-Gruppe. Jedes Panel lässt sich in jede Panel-Gruppe andocken, schwebend lösen oder als Popout öffnen; für alle Panels gelten dieselben Dock-Regeln, und die Anordnung bleibt, bis der Benutzer sie ändert.
- **Fokusmodus** (`Umschalt+Leertaste`): blendet alle Docks aus und ein.
- **Zweites Fenster:** Der Canvas und jedes Panel lassen sich in ein eigenes Fenster lösen (zweiter Monitor). Es sind native Fenster des Toolkits, die denselben Session-Zustand zeigen (3.3); der Toolkit-Spike in M1 prüft das (ADR-013).

## 7.4 Panel-Katalog
| Panel | Inhalt & Interaktionen |
|---|---|
| **Quellen** | Dateien mit Status (✓ ok / ✗ fehlt / ↻ geändert), Seitenzahl, Formate, Farbräume/Sonderfarben, PDF/X, Schriften-Warnungen; Aktionen: hinzufügen, ersetzen, neu verknüpfen, in Ordner zeigen, entfernen. |
| **Seiten** | Virtualisiertes Raster mit stufenloser Vorschaugröße oder Liste (gruppierbar nach Teil, Quelle oder Format); jede Kachel zeigt groß die Seite im Auftrag, darunter Datei, Quellseite und Prüfstatus (U4); Badges: gedreht, skaliert, Anschnitt erzeugt, Vakat, ungenutzt, in Layout X, Prüfmeldung; Filter (ungenutzt, problematisch, nach Format); Seitenauswahl per Bereichsausdruck (`1-8, 13`, `gerade`, `ungerade`, `1-n/2`, `1, n`, jede k-te), häufige Auswahlen als Schnellwahl im Kontextmenü; Drag-Reorder und „Verschieben nach …“ mit Zielposition (U4); Drag auf Canvas-Nutzen = zuweisen; Leerseite einfügen; Teile als Abschnitte. |
| **Bogenleiste** | Alle Bögen (gruppiert nach Layout/Teil) mit Mini-Vorschau Vorder/Rück, Problem-Badges, Bogen-Nr.; Klick = Canvas springt; Mehrfachauswahl für Batch-Aktionen (z. B. Ausgabe nur dieser Bögen); Filter „Mit Prüfmeldungen“ und Sprungfeld „Bogen [n] von N“ (U5). |
| **Inspector** | Siehe 7.6. |
| **Struktur** | Baum Auftrag › Produkte › Teile › Layouts › Bögen › Seiten (V/R) › Nutzen › Marken (die Produkt-Ebene erscheint nur bei mehreren Produkten); Auswahl synchron mit Canvas; Sichtbarkeit/Sperren pro Element; barrierefreie Alternative zum Canvas. |
| **Bibliothek** | Tabs je Asset-Typ, Suche, Tags, Favoriten, Bereich (Eingebaut/Team/Benutzer), Vorschaubilder; Drag Asset → Canvas/Auftrag wendet an; PDF auf Vorlage ziehen = Auftrag aus Vorlage; Import/Export (JSON). |
| **Prüfungen** | Liste nach Schweregrad/Code/Ort, Filter, Schweregrad je Code umstellbar, „vor Export prüfen“-Option. Jeder Eintrag zeigt Objektpfad und die Aktionen „Zur Stelle“ und „Beheben“; „Beheben“ öffnet die Korrektur im Dock, nie modal (U6). |
| **Verlauf** | Undo-Historie mit Klartext-Labels, Klick = Sprung (linear, 4.9); der jüngste Eintrag zeigt die Werte des letzten Schritts als Felder; eine Änderung ersetzt diesen Schritt. |
| **Layout-Vorschläge** | Ergebnis der Auto-Planung (5.14): Karten mit Mini-Vorschau, den Kennzahlen Nutzung, Formen und Kostenindex in fester Reihenfolge und einem Satz zum Grund (U7); Filter (Presse, Papier, Druckart); Kostengewichte; „Übernehmen“. |
| **Falzschema-Editor** | Katalog (JDF-F-Codes, Suche nach Seitenzahl/Falzart), 2D-Planobogen mit Seitenzahlen & Kopfmarkierung, Falzfolgen-Liste (Achse, Position, Richtung) mit Schritt-Animation, 3D-Vorschau. Falzschritte lassen sich auch im 2D-Planobogen anlegen: Falzlinie wählen, Richtung setzen; der Schritt erscheint in der Falzfolge und ist ein Undo-Schritt. |
| **3D-Falzvorschau** | Eigener 3D-Renderer (`wgpu`): Bogen falten (Schieberegler/Animation), fertiges Produkt durchblättern (Leseexemplar 3D), Prüfung der Seitenfolge visuell. |
| **Ausgabe** | Ausgabeprofil (Preset-Kopfzeile), PDF-Optionen, Aufteilung, Reihenfolge, Ausgabelage, Duplex-Passerkorrektur, Dateinamen-Muster mit Live-Vorschau der Dateiliste („Es werden 12 Dateien geschrieben: …“), Datenexporte, Ziel-Ordner, „Nach Export öffnen mit …“. Ein Export schreibt alle gewählten Dateien aus einem Auftragsstand; „Vorschau wird aktualisiert“ zeigt nachziehende Hintergrundarbeit (U9). |
| **Variable Daten** | Datenquelle, Feldtabelle, Datensatz-Navigator mit Live-Vorschau im Canvas, Datensatzprüfung als Feldstatistik (je Feld minimale und maximale Länge, leere und ungültige Werte; Klick springt zum Datensatz). |
| **Separationen** (optional) | Farbauszüge ein/aus, Farbauftrag unter Cursor, TAC-Grenze + Heatmap. |
| **Schnittplan** | Nummerierte Schnittfolge im Canvas-Overlay + Tabelle (Maß ab Sattel, Wenden), Export. |
| **Statistik & Kosten** | Kennzahlen (5.19), Kostenaufschlüsselung, Vergleich mit Alternativen. |
| **Aufgaben** | Hintergrundaufgaben (Export, Rendering, Analyse, Hotfolder) mit Fortschritt, Abbrechen, Ergebnis-Links. |
| **Hotfolder** | Siehe Kap. 08. |

> Die Abschnitte 7.5 (Canvas), 7.6 (Inspector) und 7.7 (Menüstruktur) stehen in [`07b-ui-canvas-inspector-menues.md`](07b-ui-canvas-inspector-menues.md).

## 7.8 Schnellstart (Wizard als Panel, nie modal)
1. PDF(s) ablegen/öffnen → Analyse (Seitenzahl, Formate, Boxen, Farben) im Hintergrund.
2. „Was möchtest du produzieren?“ – Karten mit Pictogrammen: Broschüre (Rückstich) · Buch/Katalog (Klebebindung) · Falzflyer · Visitenkarten/Nutzen · Etiketten/Sticker · Tickets nummeriert · Poster/Kacheln · Kalender · Sammelform · Freie Montage · Vorlage….
3. Vorausgefüllt: Endformat (TrimBox), Seitenzahl, Bindung → Presse/Papier wählen (Favoriten oben) → **Layout-Vorschläge** (höchstens drei gültige Varianten, Kostenindex 100 = günstigste, U7) → Übernehmen → Arbeitsbereich „Ausschießen“, alles editierbar, Wizard-Schritt ist ein Undo-Schritt.

## 7.9 Look & Feel
- **Gestaltungsrichtung „Neutrales Pult“:** unbunte Bedienflächen in dicht beieinanderliegenden Helligkeiten; Halt geben Feldkanten, die Unterstreichung des aktiven Tabs und die gefüllte Hauptschaltfläche. Werte der Tokens: `docs/specs/design-prototyp.md` Abschnitt 2; Regeln für Farben: `docs/specs/ui-vorschlaege.md` Abschnitt 3.
- **Design-Tokens:** Farben (semantisch: `surface-0..3`, `text-primary/secondary`, `accent`, `danger/warning/info/success`), Abstände (4-px-Raster), Radien, Schatten, Typografie (Inter OFL, tabellarische Ziffern; JetBrains Mono OFL für Variablen/Ausdrücke), Motion 120–180 ms (respektiert `prefers-reduced-motion`).
- **Themes:** Dunkel (Standard), Hell, System, Hoher Kontrast. **Akzentfarbe** getrennt vom Thema wählbar (zehn Farben, je Thema gemerkt); sie färbt nur Bedienelemente, nie Canvas, Bogen oder Status, und ist nie Textfarbe; ähnelt sie einer Statusfarbe, weicht diese auf ein festes Ausweichpaar aus, solange die Akzentfarbe aktiv ist (`docs/specs/ui-vorschlaege.md` 3.1, U11); Canvas-Hintergrund neutralgrau (farbneutrale Beurteilung), Papier weiß, Marken in Registerfarbe dunkel.
- **Dichte:** Kompakt / Standard; UI-Skalierung 80–200 %; HiDPI-scharfe Thumbnails (devicePixelRatio).
- **Pictogramm-Set:** eigene SVGs für Druckarten, Bindungen, Falzarten, Generatoren, Marken (im Repo, GPL), konsistent 16/20/24 px. Alle Fachpictogramme tragen dieselbe asymmetrisch markierte Bogenecke als Bezugspunkt; Druckarten zeigen die Wendeachse, Falzschemata die nummerierte Folge, Bindungen die Bindekante (U10).
- **Barrierefreiheit:** WCAG 2.2 AA-Kontraste, vollständige Tastaturbedienung (`F6` zyklisch durch Panels), sichtbarer Fokus, der beim Scrollen nicht verdeckt wird, Zielgröße mindestens 24 × 24 px auch bei 80 %, zu jedem Ziehen ein Weg ohne Ziehen (Zahlenfeld, Menü), Bedienhilfen über AccessKit (Screenreader auf allen drei Systemen), Struktur-Panel als Canvas-Alternative.

## 7.10 Erst-Start & Hilfe
- Erst-Start-Seite: Sprache, Einheiten, Thema, Keymap wählen oder importieren, Standard-Presse/-Papier aus Bibliothek wählen, Beispielauftrag öffnen.
- Optionale Tour (5 Schritte, überspringbar, später unter Hilfe).
- Leere Zustände erklären, was zu tun ist („PDF hier ablegen“).
- `F1`/„?“ an Sektionen → Handbuchseite (lokal mitgeliefert, offline).

## 7.11 Checkliste für das UX-Audit (M14)
Jeder Punkt wird im Audit an der laufenden App geprüft und mit Screenshots belegt. Einzelne Fachfunktionen nimmt die Funktions-Checkliste (Kap. 02) ab.
| # | Prüfpunkt | Prüfmethode | Bezug |
|---|---|---|---|
| 1 | Arbeitsbereiche | Jeden Standard-Arbeitsbereich öffnen und festhalten: Panels gekachelt, Bogen vollständig sichtbar; Floating und Popout erst nach Benutzeraktion; jedes Panel in jede Dock-Zone ziehen, schweben lassen und zurückdocken | 7.1 Nr. 1, 7.3 |
| 2 | Schrittweise erschlossen | Einen Beispielauftrag nur mit Standardwerten und den sichtbaren Sektionen bis zum Export führen; danach Stichproben aus Kap. 02 in den „Erweitert“-Sektionen aufsuchen | 7.1 Nr. 2 |
| 3 | Ansicht und Auftrag | Panel-Layout vor und nach Undo, Tab-Wechsel und Datei-Öffnen vergleichen (identisch); jeder Eintrag im Verlauf-Panel geht auf einen Befehl zurück; Panel schließen, Sektion einklappen, Arbeitsbereich wechseln: kein neuer Eintrag im Verlauf-Panel | 7.1 Nr. 3, 4.9 |
| 4 | Inspector-Kontext | Je Kontext-Tab ein Objekt wählen: Pfadzeile nennt es, Feldänderungen erscheinen als `SetProperty` auf genau diesem Pfad | 7.1 Nr. 4, 7.6 |
| 5 | Herkunftssymbole | Je Symbol einen Fall herstellen (berechnet, überschrieben, aus Preset, geerbt, mit Prüfmeldung); Symbol und Tooltip prüfen, Klick auf `✎` stellt den berechneten Wert her | 7.1 Nr. 5 |
| 6 | Direkte Manipulation | Stege, Ränder, Blockausrichtung, Nutzen, Hilfslinien und Marken im Canvas ziehen und mit den Zahlenfeldern abgleichen; Inline-Maß per Doppelklick mit Einheiten-Mathe eingeben | 7.1 Nr. 6, 7.5 |
| 7 | Auffindbarkeit | Befehlsregistry gegen Menü und Befehlspalette abgleichen (jeder Befehl in beiden); Stichprobe von Einstellungsnamen in der Befehlspalette suchen; das Ausgabe-Panel deckt alle Felder von `OutputSettings` (6.4) ab | 7.1 Nr. 7, 7.7 |
| 8 | Nicht-modal | Alle Dialoge der App erfassen und je einer der drei Ausnahmen aus 7.1 Nr. 8 zuordnen | 7.1 Nr. 8 |
| 9 | Sofortige Vorschau | Zeit von der Eingabe bis zur Canvas-Aktualisierung messen (< 50 ms); Ansicht „nebeneinander“ für jede Druckart | 7.1 Nr. 9, 7.5 |
| 10 | Status | Screenshots in Graustufen und mit simulierter Farbfehlsichtigkeit: alle Zustände unterscheidbar; jede Prüfmeldung springt zur Stelle | 7.1 Nr. 10 |
| 11 | Bibliothek | Je Asset-Typ ein eingebautes Asset duplizieren, bearbeiten, exportieren und importieren; eine Vorlage aus der Bibliothek in App, CLI und Hotfolder anwenden | 7.1 Nr. 11, 4.7, Kap. 08 |
| 12 | Tastatur | Kürzel umbelegen, Keymap exportieren und in einer frischen Installation importieren; Preset „Ohne Einzeltasten“ gegen WCAG 2.1.4; einen Befehl in der Befehlspalette anheften | 7.1 Nr. 12 |
| 13 | Erklären | Beispielauftrag über den Schnellstart bis zum Export führen, nur mit Tooltips, Tour und leeren Zuständen; `F1` an Stichproben-Sektionen öffnet die passende Handbuchseite | 7.1 Nr. 13, 7.8, 7.10 |
| 14 | Live umschaltbar | Sprache, Thema, UI-Skalierung und Einheiten bei offenem Auftrag wechseln; Auswahl und Verlauf sind danach unverändert | 7.1 Nr. 14 |
| 15 | Mehrere Fenster | Zweites Fenster öffnen, im ersten auswählen und bearbeiten; beide zeigen Auswahl und aktiven Bogen gleich | 7.1 Nr. 15, 3.3 |
| 16 | Sprache und Region | Felder und Exporte auf Deutsch und Englisch: Dezimaltrenner, Datumsformat, Papiernamen; Layout auf Richtungsneutralität prüfen | 7.1 Nr. 16 |
| 17 | Ehrliche Vorschau | Hinweis „Farbe nicht verbindlich“ an der Ausgabevorschau; Geometrie der Vorschau gegen das exportierte PDF vergleichen | 7.1 Nr. 17, 6.3 |
| 18 | Erscheinungsbild | Typografie nach 7.9, Text bei 200 % ohne Verlust (WCAG 1.4.4); alle Themes und UI-Skalierung 80–200 % auf Windows, macOS und Linux | 7.9 |
| 19 | Barrierefreiheit | WCAG 2.2 AA: Kontraste messen, vollständige Tastaturbedienung mit `F6`, sichtbarer Fokus, Struktur-Panel als Canvas-Alternative mit Screenreader | 7.9 |

## 7.12 Design-Prototyp vor der Umsetzung
Das Konzept oben ist bisher nur Text. Bevor Sonnet sieben Meilensteine Oberfläche baut, muss der Projektinhaber es gesehen haben.
- **In M1** entsteht ein klickbarer Prototyp im gewählten Toolkit (ADR-013), mit Beispieldaten und ohne Engine. Die CI baut ihn für alle drei Systeme; der Projektinhaber startet ihn auf seinen Rechnern. Er zeigt:
  - die Arbeitsbereiche Ausschießen, Seiten und Ausgabe in Dunkel und Hell,
  - die Befehlspalette,
  - den Inspector mit Herkunftssymbolen,
  - den Schnellstart mit Layout-Vorschlägen.
- Das Feedback fließt in dieses Kapitel, bevor in M6b die Specs entstehen. Am Abnahmepunkt 1 hat der Projektinhaber Gestaltungsvorschläge eingereicht; sie sind geprüft, als Anforderungen U1–U11 in `docs/specs/ui-vorschlaege.md` formuliert und hier sowie in 07b eingearbeitet.
- **In M6b** wird der Prototyp auf den Stand der Specs gebracht. Er ist dann die visuelle Referenz für Sonnet und Grundlage der visuellen Tests.
