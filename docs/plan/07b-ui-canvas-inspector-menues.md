# 07b – UI/UX: Canvas, Inspector, Menüstruktur

> Fortsetzung von [`07-ui-ux.md`](07-ui-ux.md) (dort: Prinzipien, Fenster, Arbeitsbereiche, Panels, Schnellstart, Look & Feel). Modell wie dort.

## 7.5 Canvas
- **Ansichtsmodi:** Bogen (Vorder | Rück | **nebeneinander** | durchscheinend) · Übersicht (alle Bögen im Raster) · Leseansicht (Doppelseiten in Lesereihenfolge) · Ausschießmuster (Drahtgitter, riesige Seitenzahlen; in Vorlagen ohne feste Seitenzahl vom Ende gezählt: „n“, „n−1“ …) · Ausgabevorschau (exakt gerendert) · Separationen · 3D (verlinkt).
- **Vorder- und Rückseite:** In „nebeneinander“ haben beide Seiten denselben Maßstab und eine gekoppelte Navigation; die Lage von Anlage, Greiferrand und Kopf liefert die Engine. Unter einer Mindestbreite stehen beide untereinander (U2).
- **Einblendungen (Overlays; einzeln schaltbar, Preset „Minimal/Standard/Alles“):** Vorschaubilder ↔ Drahtgitter, Seitenzahlen/Folio + Quellseite, Anschnitt, Stege/Maße, Schnittlinien, Falzlinien, Marken, druckbarer Bereich, Greiferrand + Anlage-Pfeil, Laufrichtungs-Pfeil, Bundzuwachs-Pfeile mit Werten, Kopf-Markierung („Kopf“-Dreieck), Lineale, Hilfslinien, Raster, Prüf-Badges.
- **Direkte Manipulation:**
  - Steg ziehen → ändert den passenden Modellwert (z. B. `StripCellParams.cut_gutter_h`), symmetrisch mit `Alt`; Rand/Blockausrichtung ziehen; Zeilen/Spalten-Griffe.
  - Seite aus Seiten-Panel auf Nutzen ziehen = zuweisen (auf Mehrfachauswahl = allen); Nutzen auf Nutzen = Seiten tauschen.
  - Freie Montage: Verschieben/Skalieren/Drehen mit Griffen, `Alt`-Ziehen = duplizieren, Pfeiltasten (`Shift` ×10), Ausrichten/Verteilen in den Werkzeugoptionen, Option „Mitschieben“ (angrenzende Nutzen weichen aus, keine Überlappung).
  - Hilfslinien aus Linealen ziehen; Snapping an Hilfslinien, Nutzen-Trim/-Anschnitt, Bogenkanten, Mitten, druckbaren Bereich; **Ausrichthilfen** mit Abstandsanzeige.
  - Maße (Stege, Ränder, Nutzengröße) erscheinen als Bemaßungen; Doppelklick = Inline-Zahlfeld mit Einheiten-Mathe.
  - Marken im Canvas ziehen (Anker bleibt erhalten, Offset ändert sich), Ankerpunkt sichtbar.
- **Hover-Karte** auf Nutzen: Folio, Quelle (Datei/Seite), Seitenformat, Skalierung, Anschnitt verfügbar/genutzt, Bundzuwachs, Prüfmeldungen.
- **Zoom & Navigation:** Mausrad/Pinch, `Strg+0` einpassen, `Strg+1` 100 %, `Strg+2` Auswahl, mittlere Maustaste/`Leertaste` = Hand, `Bild↑/↓` Bogen wechseln, `Pos1/Ende` erster/letzter Bogen, `F` Vorder/Rück umschalten; Mini-Navigator.
- **Statusleisten-Hinweise** zeigen je Werkzeug/Zustand, was Maustasten und Modifier tun.
- **Lineal-Ursprung** wählbar: Bogen, Platte oder druckbarer Bereich; unten links oder oben links. So stimmen die Koordinaten mit Standbogen, Plattenmaß oder Maschinenanzeige überein.
- **Trackpad:** Zwei-Finger-Verschieben und Pinch-Zoom.
- **Große Aufträge:** Die Übersicht ist virtualisiert (500 Bögen und mehr); Thumbnails laden nach.
- **Overlay-Farben** sind für Farbfehlsichtige unterscheidbar gewählt und einstellbar. Linien unterscheiden sich zusätzlich in der Form: Schnittlinie durchgezogen, Falzlinie gestrichelt, Greiferrand schraffiert. Maßlinien über Seiteninhalten haben einen schwarz-weißen Saum, ihre Beschriftung steht auf einer festen Fläche (U2).
- **Ausgabevorschau** trägt den festen Hinweis „Farbe nicht verbindlich“.

## 7.6 Inspector – Sektionen je Kontext (alle Felder mit Herkunftssymbolen, „Erweitert“ eingeklappt)
- **Auftrag:** Auftragsdaten · Einheiten · Teile (Liste) · Layouts (Liste) · Variable Daten · Notizen.
- **Produkt:** Art (gebunden, plano, gefalzt) · Endformat (fest oder aus den Seiten) · Bindung (Pictogramm-Segmente) mit ihren Werten (Vorfalz, Fräsrand; bei Kopfbindung Umklappen oder Wenden) · Leserichtung · Auflage · Rückenbreite (live). Bei genau einem Produkt zeigt der Tab „Auftrag“ diese Felder mit; einen eigenen Produkt-Tab gibt es erst ab zwei Produkten.
- **Teil:** Name/Art · Papier · Farbigkeit (4/4, 4/0 …) · Seiten · beim Umschlag: Einzelseiten oder Montagefläche, Klappen.
- **Layout:** Generator-Typ (Pictogramme) · Generator-Parameter (dynamisch) · Signaturplan · Sammeln · StripCell (Kopf/Fuß/Front-Beschnitt, Bundsteg, Fräsrand) · Stege · Blockausrichtung · Bundzuwachs (Methode mit Nullpunkt-Blatt, Betrag aus Papierdicke oder Tabelle, Kalibrierhilfe) · Marken (Markensatz + Instanzen) · Überschreibungen (Liste, alle zurücksetzen).
- **Bogen:** Presse · Papier · Bogenformat (fest oder aus dem Layout) · Ausrichtung · Druckart (Pictogramme mit Animation im Tooltip) · Greifer/Anlage · Platte (CTP) · nicht druckbare Ränder · Duplex-Passerkorrektur.
- **Nutzen:** Position/Größe (nur Freie Montage/Überschreibung) · Drehung · Anschnitt je Kante · Inhalt (Seite, Regel) · Ausrichtung der Seite im Nutzen (9-Punkt) · Skalierung · Schnittmarken-Ecken · Überschreibungsstatus.
- **Seite:** Quelle · Boxen (Trim/Bleed editierbar; geänderte Werte tragen `✎`, der Originalwert steht grau unter dem Feld, Klick auf das Symbol setzt zurück) · Drehung · Skalierung · Versatz · Anschnitt-Quelle/-Erzeugung · Spiegeln · Kopien (übersteuert das Belegungsmuster) · „nicht ausgeben“.
- **Marke:** Typ · Anker (9-Punkt + Referenz) · Offset · Wiederholung · Sichtbarkeit/Bedingung (Ausdruck mit Autovervollständigung) · Drehung (Rückseite abweichend) · Versatz je Bogen und Falzbogen (Ausdruck) · Farbe (Registerfarbe/CMYK/Sonderfarbe/Tönung) · Strich/Größe · Text-Template mit Variablen-Autovervollständigung (`{` öffnet Liste) · Ebene · über/unter dem Seiteninhalt · Freistellrand · Überdrucken.
- **Ausgabe:** siehe Ausgabe-Panel (gleiche Komponenten).
- **Feldkomponenten:** `NumberField` (Einheit, Ausdrücke, Wert ändern durch Ziehen am Label, Pfeiltasten mit `Shift`×10/`Alt`×0,1, Reset), `LinkedInsets` (Kettensymbol), `Segmented` mit Pictogrammen, `Anchor9`, `ColorField`, `TemplateField`, `PageRefField`, `PresetHeader` (Preset wählen/speichern/zurücksetzen), Mehrfachauswahl zeigt „gemischt“.
- **Herkunft und Zurücksetzen (U3):** Das Herkunftssymbol steht in jeder Zeile an derselben Stelle; `✎` ist eine Schaltfläche (24 × 24 px, Name „<Feld> auf Automatik zurücksetzen“). Prüfmeldungen zum Feld stehen getrennt davon unter dem Feld. Ein ungültiger Ausdruck lässt die Vorschau beim letzten gültigen Wert, `Esc` verwirft den Entwurf. Bei schmalem Dock steht die Beschriftung über der Eingabe.
- **Kontextmenü jedes Feldes:** **Als Vorlagenparameter freigeben** · Ausdruck bearbeiten · Berechneten Wert wiederherstellen · Hilfe zu diesem Feld (`F1`).

## 7.7 Menüstruktur (vollständig, 1.0)
> Jeder Eintrag = registrierter Befehl (`id`, Fluent-Titel, Suchbegriffe, Tastenkürzel, Verfügbarkeitsbedingung (`enabled_if`, Ausdruck über Auswahl und Ansichtszustand)). macOS: App-Menü „Spork Imposer“ (Über, Einstellungen `⌘,`, Dienste, Ausblenden, Beenden). `Strg` steht auf macOS für `⌘`. Einzeltasten-Kürzel (Werkzeugtasten aus 7.2, `1`–`7`, `F`) gelten nur, wenn kein Eingabefeld den Fokus hat.

**Datei:** Neu `Strg+N` · Neu aus Vorlage… `Strg+Shift+N` · Öffnen… `Strg+O` · Zuletzt geöffnet ▸ · Schließen `Strg+W` · Speichern `Strg+S` · Speichern unter… `Strg+Shift+S` · Als Vorlage speichern… · Paket erstellen (.sporkpack)… · — · Quellen hinzufügen… `Strg+I` · Quelle ersetzen… · Verknüpfungen prüfen · — · Exportieren `Strg+E` · Exportieren mit Profil ▸ · Proof exportieren ▸ (Leseexemplar, Ausschießmuster, Falzdummy) · Daten exportieren ▸ (JDF 1.7, XJDF 2.x, CIP3 PPF, Schnittdaten DXF/SVG/CSV, Auftragsbericht) · — · Einstellungen `Strg+,` (Win/Linux) · Beenden.

**Bearbeiten:** Rückgängig `Strg+Z` · Wiederherstellen `Strg+Shift+Z`/`Strg+Y` · Werte des letzten Schritts ändern (Verlauf-Panel) · — · Ausschneiden/Kopieren/Einfügen/Duplizieren `Strg+D` (Nutzen, Marken) · Löschen `Entf` · — · Alles auswählen `Strg+A` · Auswahl aufheben `Strg+Shift+A` · Auswahl umkehren · Auswählen ▸ (gleiche Seite, gleiche Zeile, gleiche Spalte, mit Prüfmeldung, alle Überschreibungen) · — · Befehlspalette `Strg+K` · Tastenkürzel…

**Auftrag:** Auftragsinfo · Teil hinzufügen ▸ (Umschlag, Inhalt, Beilage, Schutzumschlag, Planobogen) · Neues Layout ▸ (Falzbogen/Signatur, Nutzen/Step & Repeat, Schneiden & Stapeln, N-up fortlaufend, Sammelform, Kacheln/Poster, Freie Montage) · Layout-Vorschläge… `Strg+L` · Vorlage anwenden… · Layout duplizieren · Layout löschen · Seiten auf Layouts verteilen… · Variable Daten ▸ (Datenquelle…, Felder, Datensatz-Vorschau, Datensatzprüfung) · Prüfen `Strg+Shift+P`· Statistik & Kosten.

**Seiten:** Seiten hinzufügen… · Leerseite einfügen `Strg+Shift+B` · Seite ersetzen durch… · Duplizieren · Löschen · — · Reihenfolge umkehren · Teil zuweisen ▸ (vorhandener Teil, neuer Teil aus Auswahl) · Doppelseiten teilen… · — · Drehen ▸ (90° rechts `Strg+R`, 90° links `Strg+Shift+R`, 180°, automatisch nach Format) · Skalieren ▸ (Originalgröße, Einpassen, Füllen, Strecken, Prozent…) · Seitenboxen bearbeiten · Anschnitt erzeugen ▸ (Spiegeln, Strecken, Skalieren, entfernen) · Als Rückseite aller Nutzen setzen · Seitenanpassungen zurücksetzen (alle Werte aus 4.3) · — · Quelldatei in Standard-Anwendung öffnen.

**Bogen:** Presse & Papier… · Bogenformat ▸ · Hoch/Quer · Druckart ▸ (Einseitig, Schön- und Widerdruck, Umschlagen, Umstülpen, Perfektor, Umschlagen mit Drehen) · Platte (CTP)… · Nutzen ▸ (Zeile/Spalte einfügen, löschen; neben/unter duplizieren; drehen; Seiten tauschen; Größe an Seite anpassen) · Ausrichten & Verteilen ▸ · Falzschema… · Signaturplan… · Bundzuwachs… · Duplex-Passerkorrektur… · Überschreibungen zurücksetzen · — · Nächster/Vorheriger Bogen `Bild↓/Bild↑` · Vorder/Rück umschalten `F`.

**Marken:** Markensatz anwenden ▸ · Marke hinzufügen ▸ (Schnitt & Falz: Schnitt, Anschnitt, Falz, Flattermarke · Passer & Kontrolle: Passkreuz, Mitte, Seitenmarke, Greifermarke, Farbkontrollstreifen · Beschriftung & Daten: Bogenbeschriftung, Text, Nummerierung, Barcode/QR · Grafik: Form, Bild, PDF · Schneidesysteme: Passermarken für Schneideplotter und Schneid-/Rillautomaten) · Markensatz speichern… · Alle Marken ein/aus `Strg+Shift+M` · Über/unter dem Seiteninhalt anordnen · Marken-Bibliothek.

**Ansicht:** Zoom ▸ · Ansichtsmodus ▸ (Bogen `1`, Übersicht `2`, Leseansicht `3`, Ausschießmuster `4`, Ausgabevorschau `5`, Separationen `6`, 3D `7`) · Vorder/Rück ▸ · Anzeigen ▸ (alle Overlays aus 7.5, Presets) · Ausrichten an ▸ · Hilfslinien ▸ (anzeigen, sperren, alle löschen) · Lineal-Ursprung ▸ · Thema ▸ (Dunkel, Hell, System, Hoher Kontrast) · UI-Skalierung ▸ · Fokusmodus `Umschalt+Leertaste` · Vollbild `F11`.

**Fenster:** Arbeitsbereich ▸ (Liste, speichern unter, zurücksetzen, verwalten) · Panels ▸ (alle Panels) · Neues Fenster · Layout zurücksetzen.

**Automatisierung:** Hotfolder verwalten · Dienst starten/stoppen · Warteschlange & Protokoll · CLI-Befehl für diesen Auftrag kopieren · Job-JSON-Schema exportieren.

**Hilfe:** Kontexthilfe `F1` · Handbuch · Tastenkürzel-Übersicht `Strg+/` · Einführungstour · Beispielaufträge · Was ist neu · Fehler melden (vorausgefülltes Issue, lokal geprüft) · Diagnosepaket erstellen · Cache leeren · Nach Updates suchen · Lizenzen & Drittsoftware · Über.
