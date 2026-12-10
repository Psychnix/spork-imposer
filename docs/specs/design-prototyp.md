# Spec: Design-Prototyp (M1, Plan 7.12)

> Verfasst von Opus in M1. Umsetzung durch einen Sonnet-Subagenten in egui (ADR-0013). Grundlage: Kap. 07 (7.1–7.3, 7.8, 7.9, 7.12). Der Prototyp ist klickbar, zeigt Beispieldaten und hat keine Engine. Er dient dem Projektinhaber am Abnahmepunkt 1 als Anschauung; sein Feedback fließt in Kap. 07, bevor in M6b die Specs entstehen.

## 1 Rahmen
- **Programm:** Crate `prototype/` (Paket `spork-prototype`, Programm `spork-prototype`). Kein Zugriff auf Engine, Session oder Worker. Alle Daten stehen als Konstanten in `prototype/src/sample.rs`.
- **Sprache:** Deutsch. Alle Texte stehen in einer Datei (später Fluent, ADR-0008).
- **Schrift:** Inter (Oberfläche, tabellarische Ziffern für Zahlen in Feldern, Tabellen und Statusleiste) und JetBrains Mono (Ausdrücke, Dateinamen-Muster). Beide liegen mit Lizenz (OFL-1.1) und Herkunft in `resources/fonts/`.
- **Symbole:** eigene Vektorzeichnungen im Code, 16 px und 20 px, Strichstärke 1,5 px, runde Enden. Kein Icon-Font, keine fremden Symbolsätze. Herkunftssymbole (7.1 Nr. 5) siehe Abschnitt 5.
  - Zeichen aus Inter dürfen als Text stehen: ƒ ↳ ⚠ ✓ ● › ⌘. ◂ und ▸ kommen aus JetBrains Mono (Ersatzschrift).
  - ✎, ⬡ und ⓘ fehlen in beiden Schriften und werden als Vektorsymbol gezeichnet.
- **Bewegung:** Übergänge 120–180 ms; aus, wenn das System reduzierte Bewegung verlangt.
- **Fenster:** Startgröße 1440 × 900, Mindestgröße 1024 × 640. Thema Dunkel ist Standard; Umschalten über Befehlspalette und Menü „Ansicht“.
- **Technik (ADR-0013):** `eframe` mit wgpu, ohne eingebaute Schriften; `egui_dock` für die Docks; Tests mit `egui_kittest`. Grenzen von egui, die der Prototyp hinnimmt:
  - Menüs stehen auf allen Systemen im Fenster; die native Menüleiste auf macOS folgt mit der Shell (M7).
  - Tabellarische Ziffern (OpenType-Feature) lassen sich in egui nicht einschalten; Zahlen stehen in den Standardziffern von Inter.
  - Die Systemeinstellung „Bewegung reduzieren“ wird nicht abgefragt.

## 2 Design-Tokens
Abstände im 4-px-Raster: `space-1` 4 · `space-2` 8 · `space-3` 12 · `space-4` 16 · `space-6` 24 · `space-8` 32. Radien: Felder und Schaltflächen 4, Karten 6, Overlays 8. Schatten nur für Overlays (Palette, Menüs, Hover-Karten).

Typografie (Inter): `text-xs` 11/16 · `text-sm` 12/16 (Feldbeschriftungen, Tabellen) · `text-md` 13/20 (Standard) · `text-lg` 15/22 (Panel-Überschriften) · `text-xl` 18/26 (Schnellstart-Überschriften). Gewichte 400 und 600.

Farben nach der Gestaltungsrichtung „Neutrales Pult“ (`ui-vorschlaege.md`, Stand Abnahmepunkt 1). Der Prototyp zeigt seit M6b diese Werte (Abschnitt 11); die ersten, leicht bläulichen Werte sind ersetzt.

| Token | Dunkel | Hell | Verwendung |
|---|---|---|---|
| `surface-0` | `#171717` | `#eeeeee` | Fensterhintergrund, Leisten, Docks |
| `surface-1` | `#202020` | `#ffffff` | Panels |
| `surface-2` | `#292929` | `#f5f5f5` | Felder, Karten |
| `surface-3` | `#343434` | `#e6e6e6` | Hover, gewählte Zeile |
| `border` | `#4c4c4c` | `#c8c8c8` | Trennlinien (rein dekorativ) |
| `border-strong` | `#858585` | `#727272` | Feldkanten, Umrisse (≥ 3 : 1) |
| `text-primary` | `#ececec` | `#1c1c1c` | Text |
| `text-secondary` | `#b0b0b0` | `#5c5c5c` | Beschriftungen, Hinweise |
| `accent` | Akzentfarbe | Akzentfarbe | Fokusring, Unterstreichung aktiver Tabs, Kontur der Hauptschaltfläche |
| `accent-fill` | Akzentfarbe | Akzentfarbe | Füllung der Hauptschaltfläche |
| `on-accent` | Akzentfarbe | Akzentfarbe | Text auf `accent-fill` |
| `danger` | `#ff7b7b` | `#b42323` | Fehler |
| `warning` | `#f5c04f` | `#8a5a00` | Warnungen |
| `info` | `#6cbcff` | `#14679f` | Hinweise |
| `success` | `#4fd093` | `#157046` | Erfolg, „Quelle ok“ |
| `canvas-bg` | `#3c3c3c` | `#8c8c8c` | Canvas-Hintergrund, farbneutral |
| `paper` | `#ffffff` | `#ffffff` | Bogen |
| `canvas-selection` | `#1f5fd6` | `#1f5fd6` | Auswahl im Canvas, 2 px mit 1 px weißem Außensaum |
| `register` | `#000000` | `#000000` | Marken in Registerfarbe |

Zehn Akzentfarben (Standard: Hellblau im Thema Dunkel, Dunkelblau im Thema Hell). `on-accent` ist `#101010`, bei Dunkelblau `#ffffff`. Kontraste sind das Minimum gegen `surface-0` bis `surface-3`; wo `accent-fill` unter 3 : 1 bleibt, bekommt die Schaltfläche eine 2-px-Kontur in `accent`.

| Akzentfarbe | `accent-fill` | `accent` Dunkel | `accent` Hell | Text auf Füllung |
|---|---|---|---|---|
| Limette (Lime) | `#abe33b` (8,17 / 1,22) | `#abe33b` (8,17) | `#526d00` (4,74) | 12,49 |
| Orange (Orange) | `#ff9b42` (5,94 / 1,68) | `#ff9b42` (5,94) | `#a34a00` (4,76) | 9,08 |
| Hellblau (Light blue) | `#78c7fa` (6,73 / 1,48) | `#78c7fa` (6,73) | `#1479a6` (3,90) | 10,28 |
| Dunkelblau (Dark blue) | `#2449a8` (1,54 / 6,49) | `#839fff` (4,96) | `#2449a8` (6,49) | 8,10 |
| Pink (Pink) | `#f675ba` (4,84 / 2,06) | `#f675ba` (4,84) | `#a52772` (5,37) | 7,40 |
| Ocker (Ochre) | `#d6ac59` (5,87 / 1,70) | `#d6ac59` (5,87) | `#795a1c` (5,11) | 8,97 |
| Türkis (Turquoise) | `#4dd8ce` (7,13 / 1,40) | `#4dd8ce` (7,13) | `#006d68` (4,97) | 10,90 |
| Violett (Violet) | `#ba9af5` (5,35 / 1,86) | `#ba9af5` (5,35) | `#6837a0` (6,37) | 8,18 |
| Smaragdgrün (Emerald) | `#56d590` (6,71 / 1,49) | `#56d590` (6,71) | `#146b42` (5,24) | 10,25 |
| Koralle (Coral) | `#ff8279` (5,17 / 1,93) | `#ff8279` (5,17) | `#ae3b41` (4,81) | 7,90 |

Ausweichpaare für Statusfarben (Regel in `ui-vorschlaege.md` 3.1). Sie ersetzen die Statusfarbe, solange die genannte Akzentfarbe aktiv ist; in Klammern der Kontrast als Minimum gegen `surface-0` bis `surface-3`.

| Akzentfarbe | Statusfarbe | Ausweichpaar | Dunkel | Hell |
|---|---|---|---|---|
| Smaragdgrün | `success` | Gelbgrün | `#b0e04a` (8,07) | `#4d6a00` (4,98) |
| Koralle | `danger` | Himbeerrot | `#ff70a6` (4,81) | `#8f0046` (7,46) |
| Hellblau | `info` | Violett | `#b092f7` (4,92) | `#5b3bb0` (6,24) |
| Ocker | `warning` | Orange | `#ff8c1a` (5,35) | `#a34a00` (4,76) |

Kontraste (berechnet, Minimum gegen `surface-0` bis `surface-3`): `text-primary` 10,5 : 1 (Dunkel) und 13,7 : 1 (Hell), `text-secondary` 5,7 : 1 und 5,4 : 1, `border-strong` 3,4 : 1 und 3,9 : 1, Statusfarben samt Ausweichpaaren mindestens 4,75 : 1. Papier zu Canvas 11,0 : 1 (Dunkel) und 3,4 : 1 (Hell), Auswahlkontur zu Papier 5,7 : 1. `accent` ist nie Textfarbe. Statusfarben nie allein: immer mit Symbol und Text (7.1 Nr. 10).

Fokus: 2 px `accent`, 2 px Abstand, auf jedem bedienbaren Element sichtbar.

## 3 Fensteraufbau (7.2)
Von oben nach unten:
1. **Kopfzeile** (40 px): Menü (Datei, Bearbeiten, Auftrag, Seiten, Bogen, Marken, Ansicht, Fenster, Automatisierung, Hilfe; im Prototyp auf allen Systemen im Fenster). Menüeinträge öffnen echte Menüs mit den Befehlen des Prototyps; der Rest ist ausgegraut.
2. **Tab-Zeile** (36 px): links Dokument-Tabs „Broschüre_A5.spork ●“ (geändert) und „Visitenkarten.spork“ und „+“; Mitte Arbeitsbereiche Start · Seiten · Ausschießen · Marken · Falzen · Ausgabe · Automatisierung; rechts Suchfeld „Suchen oder Befehl …  Strg+K“, Rückgängig/Wiederholen, Prüfungs-Badge „⚠ 2“ (Fehler und Warnungen; der Hinweis zählt nicht mit), Schaltfläche „Exportieren ▸“ (primär).
3. **Werkzeugoptionen** (32 px): Optionen des aktiven Werkzeugs, z. B. bei „Auswählen“: Ausrichten/Verteilen, Einrasten an/aus, Einheit „mm“.
4. **Arbeitsfläche**: Werkzeugleiste links (40 px breit, vertikal: Auswählen V, Hand H, Zoom Z, Seite zuweisen A, Nutzen transformieren T, Marke M, Hilfslinie G, Messen I, Text X; Tooltip mit Name und Taste), dann linkes Dock, Canvas, rechtes Dock, darunter unteres Dock.
5. **Statusleiste** (24 px): „Klicken: auswählen · Umschalt: hinzufügen“ · x/y in mm · Zoom 62 % · Bögen 2 · Nutzung 87 % · ⚠ 2 ⓘ 1 · Quellen ✓ · Hintergrundaufgaben: keine.

Docks: Panels mit Titel-Tab; mehrere Panels einer Gruppe als Tabs; Trenner ziehbar. Was das Toolkit an echtem Docking bietet, wird genutzt (Tabs verschieben, Gruppen teilen); mehr nicht.

## 4 Arbeitsbereiche im Prototyp
Die übrigen Arbeitsbereiche (Marken, Falzen, Automatisierung) zeigen einen leeren Zustand: Symbol, „Im Prototyp nicht enthalten“ und einen Satz, wofür der Bereich gedacht ist (7.3).

### 4.1 Start (mit Schnellstart, 7.8)
Ohne offenen Auftrag (Dokument-Tab „+“ oder Datei › Neu) zeigt Start links „Zuletzt geöffnet“ (3 Karten mit Bogen-Miniatur, Name, Datum), in der Mitte die Fläche „PDF hier ablegen oder Datei wählen“ und darunter den **Schnellstart** als Panel mit drei Schritten (Schrittleiste oben, jederzeit zurück, nichts modal):
1. **Quelle:** Klick auf „Beispiel-PDF verwenden“ füllt „Broschuere_A5_innen.pdf · 32 Seiten · 148 × 210 mm · Anschnitt 3 mm · CMYK + 1 Sonderfarbe“ (Analyse läuft sichtbar 1 s mit Fortschritt).
2. **Produkt:** „Was möchtest du produzieren?“ – Karten mit eigenem Pictogramm und Namen: Broschüre (Rückstich), Buch/Katalog (Klebebindung), Falzflyer, Visitenkarten/Nutzen, Etiketten/Sticker, Tickets nummeriert, Poster/Kacheln, Kalender, Sammelform, Freie Montage, Vorlage …. Vorausgewählt „Broschüre (Rückstich)“ mit Hinweis „aus Seitenzahl und Format vorgeschlagen“. Darunter vorausgefüllt Endformat, Seitenzahl, Bindung; Presse und Papier als Auswahl mit Favoriten oben.
3. **Layout-Vorschläge:** drei Karten (7.4 „Layout-Vorschläge“), je mit Mini-Bogen, Kennzahlen und einem Satz Erklärung, z. B.
   - „2 Bögen zu 16 Seiten, Schön- und Widerdruck (50 × 70)“ – Nutzung 87 % · 4 Formen · Kostenindex 100 · „Passt auf die gewählte Presse; zwei ineinandergesteckte 16-Seiten-Bögen.“
   - „4 Bögen zu 8 Seiten, Umschlagen (50 × 70)“ – Nutzung 87 % · 4 Formen · Kostenindex 108 · „Gleich viele Formen, aber vier Falzbogen statt zwei: mehr Aufwand beim Falzen und Heften.“
   - „1 Bogen zu 16 Seiten und 2 Bögen zu 8 Seiten (50 × 70)“ – Nutzung 87 % · 4 Formen · Kostenindex 104 · „Ein 16-Seiten-Bogen im Schön- und Widerdruck, zwei 8-Seiten-Bögen im Umschlagen: drei Falzbogen.“
   Alle drei erfüllen die harten Regeln (U7); eine Variante, die eine größere Presse bräuchte, erscheint nicht.
   „Übernehmen“ wechselt nach „Ausschießen“ mit dem Auftrag aus Abschnitt 6.

### 4.2 Seiten
Links „Quellen“ (zwei Dateien mit Status ✓, Seitenzahl, Format, Farben), Mitte „Seiten“ als Raster großer Vorschaukarten (Seitenzahl groß, Badges: „Anschnitt fehlt“ bei Seite 17, „gedreht“ bei Seite 32; Vorschaugröße per Regler), rechts Inspector im Kontext „Seite“ und „Prüfungen“ (Quellen-Checks), unten „Seitenvorschau“ der gewählten Seite.

### 4.3 Ausschießen (Hauptbild)
- **Linkes Dock:** Tabs „Seiten“ (kompakt, Liste mit Miniaturen) und „Struktur“ (Baum Auftrag › Teil „Inhalt“ › Layout 1 › Bogen 1 (V/R) › Nutzen 1–8).
- **Canvas:** Kopf „Bogen 1/2 ◂ ▸“ und Umschalter „Vorder | Rück | Beide“; Lineale oben und links in mm; der Bogen (Abschnitt 6) mit acht Nutzen, jede Seite mit großer Seitenzahl, Kopfmarkierung (Dreieck) und Anschnitt-Umriss; Greiferrand als schraffierter Streifen; Schneidmarken und ein Falzmarken-Paar in Registerfarbe; Maßketten für Bundsteg und Kopfsteg mit Stift-Symbol beim Hover (Doppelklick öffnet Inline-Eingabe); Mini-Navigator unten rechts. Klick wählt Nutzen (Auswahl `canvas-selection`), Mausrad zoomt, Leertaste+Ziehen verschiebt. Bei „Beide“ stehen Vorder- und Rückseite nebeneinander.
- **Rechtes Dock:** „Inspector“ (Abschnitt 5) und darunter „Prüfungen“ (drei Einträge, siehe 6), Klick springt zur Stelle.
- **Unteres Dock:** „Bogenleiste“ mit zwei Bögen (Miniatur Vorder/Rück, Nummer, Badge ⚠ bei Bogen 2) und Tab „Aufgaben“ (leer).

### 4.4 Ausgabe
Mitte „Ausgabevorschau“ mit fester Zeile „Geometrie exakt · Farbe näherungsweise“ (7.1 Nr. 17, U9) und dem Status „Vorschau wird aktualisiert“, solange eine Aufgabe läuft. Rechts „Ausgabe“: Profil-Kopfzeile „PDF/X-4“ (⬡ aus Bibliothek), Abschnitte PDF-Optionen, Aufteilung, Dateinamen-Muster `{auftrag}_{bogen:02}_{seite}.pdf` in JetBrains Mono mit Live-Liste „Es werden 4 Dateien geschrieben: Broschuere_A5_01_V.pdf …“, Datenexporte (JDF, Schnittdaten, Bericht als Schalter), Zielordner. Unten Schaltfläche „Exportieren“ (zeigt im Prototyp nur eine Aufgabe mit Fortschritt in „Aufgaben“).

## 5 Inspector (7.1 Nr. 4 und 5)
- Kontext-Tabs: Auftrag · Teil · Layout · Bogen · Nutzen · Seite · Marke · Ausgabe. Aktiv ist der Tab zur Auswahl; die übrigen bleiben erreichbar.
- **Pfadzeile** über den Feldern: „Broschüre A5 › Layout 1 › Bogen 1 › Nutzen 5“; jedes Glied ist klickbar und wechselt den Kontext.
- Felder in Sektionen (aufklappbar, „Erweitert“ eingeklappt). Jedes Feld: Beschriftung links (`text-sm`, `text-secondary`), Eingabe rechts, Herkunftssymbol zwischen beiden:

| Symbol | Bedeutung | Darstellung | Klick |
|---|---|---|---|
| ƒ | berechnet | `text-secondary` | – |
| ✎ | manuell überschrieben | `accent` | setzt auf den berechneten Wert zurück (Undo-Schritt) |
| ⬡ | aus Vorlage/Preset | `info` | zeigt die Quelle (z. B. „Presse: Generische Offset 50 × 70“) |
| ↳ | geerbt | `text-secondary` | zeigt, von wo („vom Auftrag“) |
| ⚠ | erzeugt Prüfmeldung | `warning` | springt zur Meldung |

Tooltip jedes Symbols: Bedeutung und Herkunft in Worten. Zahlenfelder akzeptieren Ausdrücke wie `10mm + 2pt` und zeigen bei Fehlern „⚠ Meldung“ unter dem Feld.

Beispiel Kontext „Bogen“ (Bogen 1):
| Sektion | Feld | Wert | Herkunft |
|---|---|---|---|
| Bogen | Bogenformat | 700 × 500 mm | ⬡ Presse |
| Bogen | Druckart | Schön- und Widerdruck | ƒ |
| Bogen | Greiferrand | 10 mm | ⬡ Presse |
| Anordnung | Ausrichtung | Mitte | ƒ |
| Anordnung | Kopfsteg | 12 mm | ✎ |
| Anordnung | Seitensteg | 6 mm | ƒ |
| Anordnung | Bundsteg | 0 mm | ↳ Bindung Rückstich |
| Anordnung | Anschnitt | 3 mm | ↳ Auftrag |
| Kennzahlen | Nutzung | 87 % | ƒ |
| Erweitert | Bogenrotation | 0° | ƒ |
| Erweitert | Passermarken | Standard | ⬡ Markensatz |

Kontext „Nutzen“ (Bogen 1, Nutzen 1 = oben links): Vorderseite Seite 5, Rückseite Seite 6, Drehung 180° ↳ Layout, Position x/y ƒ, Anschnitt 3 mm ↳. Auf Bogen 2 trägt der Nutzen mit Seite 17 zusätzlich ⚠ „Anschnitt fehlt“.

## 6 Beispielauftrag
- Auftrag „Broschüre A5“, ein Teil „Inhalt“: Quelle `Broschuere_A5_innen.pdf`, 32 Seiten A5 (148 × 210 mm) mit 3 mm Anschnitt; Quelle `Umschlag_A5.pdf`, 4 Seiten (im Prototyp nur gelistet).
- Presse „Generische Offset 50 × 70“, Papier „Bilderdruck gestrichen 135 g/m²“, Bogen 700 × 500 mm, Greiferrand 10 mm.
- Layout 1: 16-Seiten-Bogen, 8 Nutzen je Bogenseite (4 × 2, A5 hoch), obere Reihe um 180° gedreht (Köpfe zur Mitte), Kopfsteg 12 mm, Seitensteg 6 mm zwischen den Seitenpaaren, Bundsteg 0 mm (Rückstich). Zwei ineinandergesteckte Bögen, je Vorder- und Rückseite (Schön- und Widerdruck). Nutzen werden zeilenweise von oben links gezählt (1–4 oben, 5–8 unten).
- Seitenzuordnung (je Reihe von links nach rechts):
  | Bogen | Seite | obere Reihe (gedreht) | untere Reihe |
  |---|---|---|---|
  | 1 (außen) | Vorder | 5 · 28 · 25 · 8 | 4 · 29 · 32 · 1 |
  | 1 (außen) | Rück | 7 · 26 · 27 · 6 | 2 · 31 · 30 · 3 |
  | 2 (innen) | Vorder | 13 · 20 · 17 · 16 | 12 · 21 · 24 · 9 |
  | 2 (innen) | Rück | 15 · 18 · 19 · 14 | 10 · 23 · 22 · 11 |
  Nebeneinander stehende Seiten einer Druckseite ergeben zusammen 33 (Doppelseiten der 32-seitigen Broschüre).
- Prüfungen: ⚠ „Seite 17: Anschnitt fehlt (Quelle ohne BleedBox)“ · ⚠ „Bogen 2: Nutzung unter 90 %“ · ⓘ „Sonderfarbe ‚HKS 43 K‘ wird als Sonderfarbe ausgegeben“.
- Seitenbilder: einfarbige Flächen in gedeckten, gut unterscheidbaren Tönen mit großer Seitenzahl und Kopfmarke; keine fremden Bilder.

## 7 Befehlspalette (7.1 Nr. 7)
`Strg+K` (macOS `⌘K`) öffnet ein Overlay oben in der Fenstermitte, 640 px breit: Suchfeld, Ergebnisliste in Gruppen (Befehle · Einstellungen · Panels · Arbeitsbereiche · Bögen · Zuletzt geöffnet), rechts das Tastenkürzel und eine Schaltfläche zum Anheften (angeheftete Einträge oben). Tastatur: Pfeile, Enter, Esc. Beispiele, die funktionieren: „Bundsteg“ (springt in den Inspector, Kontext Bogen, Feld fokussiert), „Bogen 2“, „Ausgabe“ (Arbeitsbereich), „Thema“, „Prüfungen“ (Panel), „Exportieren“.

## 8 Barrierefreiheit und Tastatur (7.9)
- Jedes Panel hat einen zugänglichen Namen (sein Titel), jedes Feld Namen und Wert; Herkunftssymbole haben Text („berechnet“, „manuell überschrieben“ …).
- `F6` springt zyklisch durch Kopfzeile, Werkzeugleiste, linkes Dock, Canvas, rechtes Dock, unteres Dock, Statusleiste. `Tab` innerhalb eines Bereichs.
- Der Canvas ist über das Panel „Struktur“ vollständig erreichbar; die Auswahl ist synchron.

## 9 Abnahme des Prototyps
- Baut in der CI auf allen drei Systemen und liegt dort als Paket bereit.
- Zeigt Start/Schnellstart, Seiten, Ausschießen und Ausgabe in Dunkel und Hell, die Befehlspalette und den Inspector mit allen fünf Herkunftssymbolen.
- Bild-Snapshots der vier Arbeitsbereiche in beiden Themen (1440 × 900) liegen im Repo und werden in der CI verglichen (Regeln wie im Test-Spike).
- Abfragen über den Bedienhilfen-Baum: Panel-Titel, Feldnamen mit Wert, Herkunftssymbol als Text.
- Keine fremden Bilder, Symbole oder Schriften außer Inter und JetBrains Mono (mit Lizenz und Herkunft).

## 10 Stand der Umsetzung (M1)
Umgesetzt in `prototype/` (Programm `spork-prototype`), mit 32 Tests, darunter acht Bild-Snapshots (vier Arbeitsbereiche, zwei Themen). Abweichungen und Lücken:
- Technisch bedingt (ADR-0013): Menüs im Fenster statt nativ, keine Ziffern gleicher Breite, keine Abfrage „Bewegung reduzieren“.
- Der Fokusrahmen liegt als Overlay über den Bedienelementen; bei Standard-Bedienelementen fehlt der Abstand von 2 px.
- Die Reiter von `egui_dock` haben im Bedienhilfen-Baum keine Rolle „Tab“.
- Die Schaltflächen für Einrasten und Ausrichten haben keine Funktion. Das Lineal folgt dem ersten Bogen.
- Maßketten-Schilder können über den Bogenrand ragen. Bei 1.024 px Fensterbreite kann die Tab-Zeile abgeschnitten werden.

## 11 Stand der Umsetzung (M6b)
Der Prototyp folgt den UI-Spezifikationen aus M6b (`docs/specs/ui/`, `ui-vorschlaege.md`). Er hat 57 Tests: 12 Modultests (darunter CIEDE2000, WCAG-Kontraste und Statusfarben je Akzent), 28 Tests über den Bedienhilfen-Baum, 1 Screenshot-Test und 16 Bild-Snapshots.

### 11.1 Was jeder Arbeitsbereich zeigt
- **Start** (`start`): zuletzt geöffnete Dateien, Ablagefläche, Schnellstart in drei Schritten, rechts Bibliothek (Vorlagen, Marken, Markensätze), Beispielaufträge und Neuigkeiten.
- **Seiten** (`pages`): Quellen, Raster großer Seitenkacheln mit Seitenzahl, Datei, Quellseite und Prüfstatus, Inspector, Prüfungen, Seitenvorschau.
- **Ausschießen** (`impose`): Seitenliste und Struktur, Canvas mit Kopfzeile, Inspector, Prüfungen, Verlauf, Layout-Vorschläge, Bogenleiste und Aufgaben.
- **Marken** (`marks`): Markenliste, Bibliothek, Canvas, Inspector und variable Daten. Die Inhalte sind statisch.
- **Falzen** (`folding`): Falzschema-Katalog, Falzschema-Editor, 3D-Falzvorschau, Signaturplan und Bundzuwachs. Die Inhalte sind statisch.
- **Ausgabe** (`output`): Ausgabevorschau, Ausgabe, senkrechte Bogenleiste, Schnittplan, Statistik und Aufgaben.
- **Automatisierung** (`automation`): Hotfolder, Warteschlange, Protokoll, Regel-Editor und CLI-Befehlsgenerator. Die Inhalte sind statisch.
- Jedes Panel hat im Bedienhilfen-Baum die Kennung `panel-<id>`.

### 11.2 Sichtbare Anforderungen
- **Tokens:** „Neutrales Pult“ mit zehn Akzentfarben und den Ausweichpaaren für Status (U11). Der Test prüft je Akzent und Thema ΔE00 ≥ 10 zu `accent` und `accent-fill`, ΔE00 ≥ 15 zwischen den Statusfarben und 4,5 : 1 gegen `surface-0` bis `surface-3`. Alle Werte der Spezifikation bestehen; es musste keiner geändert werden.
- **U1:** Dokument-Tabs und Arbeitsbereiche sind zwei getrennt benannte Gruppen („Dokumente“, „Arbeitsbereiche“); rechts stehen Suche, Rückgängig, Wiederholen, Prüfungs-Badge und „Exportieren“.
- **U2:** Maßlinien sind schwarz mit weißem Saum, die Beschriftung steht auf fester Fläche `surface-1`.
- **U3:** Herkunftssymbol (24 × 24 px) an fester Stelle; `✎` heißt „<Feld> auf Automatik zurücksetzen“; Feldzustände überschrieben, Entwurf und ungültig; unter 280 px Dockbreite steht die Beschriftung über der Eingabe. Testfeld ist „Vorfalz“.
- **U4:** Seitenkacheln mit Datei, Quellseite und Prüfstatus; „Verschieben nach …“ im Kontextmenü und im Menü Seiten.
- **U5:** Bogenleiste mit „Alle“ und „Mit Prüfmeldungen“, Nummernfeld „Bogen n von N“ und Vor/Zurück; ein Sprung außerhalb des Filters schaltet auf „Alle“.
- **U6:** Prüfungen mit Schweregrad, Text, Objektpfad, „Zur Stelle“ und „Beheben“.
- **U7:** Karten mit Mini-Bogen, Nutzung, Formen, Kostenindex, Grund und „Layout übernehmen“.
- **U8:** Jeder Treffer der Befehlspalette nennt seine Art, Felder zusätzlich den Objektpfad; alle Menübefehle sind auffindbar.
- **U9:** feste Zeile „Geometrie exakt · Farbe näherungsweise“ und Status „Vorschau wird aktualisiert“.
- **U10:** Pictogramme der Druckarten mit derselben asymmetrischen Bogenecke und der Wendeachse.
- Canvas: Bogen-Nummernfeld, vier Seitenansichten, Einblendungen mit Linienformen und Farben aus `canvas.md` 4, Presets Minimal, Standard und Alle (sonst „Eigene“), Mini-Navigator 180 × 120 px, Hover-Karte nach 500 ms.
- Menü: alle Befehle aus `commands.md` 3–12 mit Titeln in Deutsch und Englisch; ausgegraute Einträge nennen den Grund als Kurzhilfe.

### 11.3 Tests
- `tests/snapshot.rs`: je Arbeitsbereich ein Bild in Dunkel und Hell (1440 × 900), dazu `impose-coral-dark` und `impose-emerald-light`.
- `tests/a11y_and_input.rs`: zwei benannte Tab-Gruppen; jede Befehls-ID aus `commands.md` 3–12 kommt genau einmal im Menü vor (Aliasse zählen einzeln); Tab erreicht Dokument-Tab, Arbeitsbereich, Prüfungs-Badge und „Exportieren“ bei 1024 × 640 und 200 %; der Bogenfilter zeigt genau die Bögen mit Meldungen; „Vorfalz“ mit `10mm + 2pt`; Panel-Kennungen; Befehlspalette.

### 11.4 Abweichungen und Lücken
- Die Umschaltung der Sprache gab es im Prototyp nicht. Sie ist neu (Einstellungen). Werte und Prüftexte des Beispielauftrags bleiben auch in Englisch deutsch.
- „Kosten nicht berechenbar“ (U7) ist nicht zu sehen, weil alle drei Beispielvarianten Kosten haben.
- Arbeitsbereiche schalten mit `Strg+Alt+1` bis `7` (`shell.md`). `Strg+1` ist Zoom 100 %.
- Felder zeigen Längen auf 0,1 mm gerundet; der Prototyp speichert nur den gerundeten Wert (die Engine speichert den vollen).
- Nur der Ansichtsmodus „Bogen“ zeichnet etwas Eigenes; die übrigen Modi schalten die Auswahl, zeigen aber dieselbe Bogenansicht. „Durchscheinend“ zeichnet die Rückseite mit 35 % ohne Spiegelung. Die Hover-Karte bleibt mit `Alt` nicht stehen.
- Menüeinträge wirken nur bei Ansichtsmodi, Einblendungen, Presets, Thema, Oberflächengröße, Arbeitsbereichswechsel, Palette und Fokusmodus; die übrigen melden „im Prototyp ohne Funktion“.
- Die Kartengruppe der Vorschläge hat keine eigene Rolle „Auswahlgruppe“; jede Karte ist eine Schaltfläche mit Auswahlzustand. Der Sprung auf 500 Bögen (U5) ist mit zwei Bögen nicht prüfbar.
- Der Beispielauftrag hat nur zwei Bögen. Die Technikgrenze der Reiter von `egui_dock` (keine Rolle „Tab“) besteht fort.
