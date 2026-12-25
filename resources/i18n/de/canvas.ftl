# SPDX-License-Identifier: GPL-3.0-or-later
# Hinweise der Statusleiste zum Canvas (Spec canvas 8.3). Die Ids beginnen mit „canvas-hint-“.

canvas-hint-select = Klicken wählt aus, Ziehen bewegt, Umschalt fügt hinzu, Strg schaltet um
canvas-hint-slot = Ziehen verschiebt den Nutzen, Strg ohne Ausrichten, Pfeiltasten in kleinen Schritten
canvas-hint-gutter = Ziehen ändert den Steg, Alt verteilt auf beide Seiten
canvas-hint-gutter-fixed = Dieser Steg ergibt sich aus anderen Werten; ändern im Inspector
canvas-hint-block = Ziehen verschiebt den Block auf dem Bogen
canvas-hint-mark = Ziehen verschiebt die Marke, der Anker bleibt
canvas-hint-mark-inspector = Diese Marke hängt an Nutzen, Rücken oder Linien; verschieben im Inspector
canvas-hint-guide = Ziehen verschiebt die Hilfslinie, auf ein Lineal ziehen löscht sie
canvas-hint-ruler = Ins Bild ziehen legt eine Hilfslinie an
canvas-hint-pan = Ziehen verschiebt die Ansicht
canvas-hint-zoom = Klicken vergrößert, Alt+Klicken verkleinert, Aufziehen passt ein
canvas-hint-measure = Ziehen misst Abstand und Winkel
canvas-hint-assign = Nutzen auf Nutzen ziehen tauscht die Seiten
canvas-hint-assign-impossible = In diesem Layout lassen sich Seiten nicht zuweisen
canvas-hint-read-only = Der Auftrag ist schreibgeschützt – es wird nichts geändert
canvas-hint-grid = Griff ziehen fügt Spalten oder Zeilen hinzu oder entfernt sie
canvas-hint-stale = Der Auftrag hat sich geändert; die Geste wurde abgebrochen
canvas-hint-failed = Der letzte Wert ist ungültig und wurde nicht übernommen
canvas-hint-place-mark = Klick setzt eine Marke an den Zeiger, verankert im angeklickten Neuntel
canvas-hint-place-text = Klick setzt einen Text an den Zeiger, verankert im angeklickten Neuntel
canvas-hint-place-guide = Aus dem Bogen ziehen legt eine Hilfslinie an, Umschalt dreht die Richtung; ein Klick setzt eine an den Zeiger

# Platzhalter und Fehler des Kachel-Dienstes (Spec canvas 3.5).
canvas-placeholder = Platzhalter
canvas-source-missing = Quelle fehlt
canvas-render-failed = Seite { $page } von { $file } konnte nicht gerendert werden
canvas-render-unavailable = Seitenbilder nicht verfügbar

# Folio und Quellseite am Fuß eines Nutzens (Spec canvas 4.1).
canvas-folio-source = { $folio } · { $file } S. { $page }

# Betriebsarten der Fläche und leerer Zustand (Spec canvas 2).
canvas-no-sheet = Kein Bogen zu zeigen
canvas-mode-sheet = Bogen
canvas-mode-overview = Übersicht
canvas-mode-reader = Leseprobe
canvas-mode-scheme = Schema
canvas-mode-output-preview = Ausgabevorschau
canvas-mode-separations = Separationen
canvas-overview-cell = { $number } · { $part }
canvas-no-pages = Keine Seiten zu zeigen
canvas-render-failed-short = Seite nicht darstellbar

# Kopfzeile des Canvas (Spec Canvas 1).
canvas-header-sheet = Bogen
canvas-header-sheet-previous = Vorheriger Bogen
canvas-header-sheet-next = Nächster Bogen
canvas-header-sheet-number = Bogennummer; Eingabe zeigt den Bogen
canvas-header-total = / { $total }
canvas-header-sides = Seiten
canvas-side-front = Vorder
canvas-side-back = Rück
canvas-side-side-by-side = Nebeneinander
canvas-side-see-through = Durchscheinend
canvas-header-mode = Ansichtsmodus
canvas-header-zoom = Zoom in Prozent; Eingabe wendet ihn an
canvas-header-zoom-list = Zoomstufen
canvas-zoom-fit = Einpassen
canvas-zoom-selection = Auswahl einpassen
canvas-header-preset = Einblendungen
canvas-preset-minimal = Minimal
canvas-preset-standard = Standard
canvas-preset-all = Alle
canvas-preset-custom = Eigene
canvas-header-part = { $part } · { $layout }
canvas-preview-accuracy = Geometrie exakt · Farbe näherungsweise
canvas-preview-failed = Vorschau nicht verfügbar
canvas-separations-unavailable = Separationen brauchen den optionalen Separations-Worker

# Werkzeugoptionen (Spec canvas 6).
canvas-options-hand = Leertaste gedrückt halten wechselt vorübergehend zur Hand
canvas-options-assign = Seiten aus dem Seiten-Panel auf Nutzen ziehen; Nutzen auf Nutzen tauscht
canvas-snap-guides = Hilfslinien
canvas-snap-slots = Nutzen
canvas-snap-paper = Papier
canvas-snap-centres = Mitten
canvas-snap-printable = Druckbarer Bereich
canvas-snap-tolerance = Toleranz (px)
canvas-push-neighbours = Mitschieben
canvas-selection-count = Ausgewählte Nutzen: { $count }
canvas-zoom-actual = 100 %
canvas-reference = Anker an
canvas-reference-sheet = Bogen
canvas-reference-plate = Platte
canvas-reference-printable = Druckbarer Bereich
canvas-reference-block = Block
canvas-mark-kind = Markenart
canvas-text = Text
canvas-text-size = Größe (pt)
canvas-guide-direction = Richtung
canvas-guide-vertical = Senkrecht
canvas-guide-horizontal = Waagerecht
canvas-guide-position = Position ({ $unit })
canvas-guide-add = Hinzufügen
canvas-guide-invalid = Keine Länge
canvas-guide-lock = Alle sperren
canvas-guide-clear = Alle löschen
canvas-measure-unit = Einheit
canvas-measure-reading = dx { $dx } · dy { $dy } · Länge { $length } · Winkel { $angle }° ({ $unit })
canvas-measure-copy = Kopieren
canvas-measure-none = Auf dem Bogen ziehen, um zu messen

# Die Markenarten des Werkzeugs Marke (Spec panels-domain 2.4.1).
mark-kind-crop = Schnittmarken
mark-kind-bleed = Anschnittmarken
mark-kind-fold = Falzmarken
mark-kind-collating = Flattermarken
mark-kind-registration = Passkreuze
mark-kind-center = Mittenmarken
mark-kind-side_lay = Seitenmarken
mark-kind-gripper = Greifermarken
mark-kind-color_bar = Farbkontrollstreifen
mark-kind-sheet_info = Bogenbeschriftung
mark-kind-text = Text
mark-kind-numbering = Nummerierung
mark-kind-barcode = Barcode / QR-Code
mark-kind-shape = Form

# Dimensions over the sheet (spec canvas 7): what the field of a typed dimension is about.
canvas-dimension-gutter = Steg
canvas-dimension-margin-left = Rand links
canvas-dimension-margin-right = Rand rechts
canvas-dimension-margin-bottom = Rand unten
canvas-dimension-margin-top = Rand oben
canvas-dimension-width = Breite des Nutzens
canvas-dimension-height = Höhe des Nutzens

# Die Marken, die das Werkzeug Marke nicht anbietet, aber die Karte nennt (Spec canvas 8).
mark-kind-image = Bild
mark-kind-pdf = PDF-Marke
mark-kind-cutter_registration = Passermarken für Schneidesysteme

# Hover-Karte über einem Nutzen oder einer Marke (Spec canvas 8).
canvas-card-side-front = Vorderseite
canvas-card-side-back = Rückseite
canvas-card-slot = Seite { $folio } · Nutzen { $slot } · { $side }
canvas-card-slot-blank = Nutzen { $slot } · { $side }
canvas-card-source = { $file } · Seite { $page }
canvas-card-source-unknown = Datei unbekannt
canvas-card-format = Endformat der Quelle: { $page }
canvas-card-format-slot = Endformat der Quelle: { $page } · im Nutzen: { $slot }
canvas-card-scale = Maßstab { $percent } %
canvas-card-rotation = Drehung { $degrees }°
canvas-card-bleed = Anschnitt: vorhanden { $available } · genutzt { $used }
canvas-card-bleed-used = Anschnitt: genutzt { $used }
canvas-card-bleed-generated = Anschnitt erzeugt ({ $mode }): { $used }
canvas-card-bleed-mirror = Spiegelung
canvas-card-bleed-stretch = Dehnung
canvas-card-bleed-scale = Vergrößerung
canvas-card-edges = links { $left } · rechts { $right } · unten { $bottom } · oben { $top } { $unit }
canvas-card-creep = Bundzuwachs: { $shift }
canvas-card-override = Position von Hand
canvas-card-more = … und { $count } weitere
canvas-card-mark = { $name } · { $kind }
canvas-card-mark-plain = Marke
canvas-card-mark-library = Marke aus der Bibliothek
canvas-card-mark-tiling = Ausrichtungsmarke des Plakats
canvas-card-mark-test = Marke des Passertests
canvas-card-mark-set = Aus einem Markensatz
canvas-card-anchor = Verankert: { $anchor }
canvas-card-anchor-sheet = Bogen
canvas-card-anchor-plate = Platte
canvas-card-anchor-printable = Druckbereich
canvas-card-anchor-block = Nutzenblock
canvas-card-anchor-slot = Nutzen
canvas-card-anchor-spine = Bund der Signatur
canvas-card-anchor-fold = Falz
canvas-card-anchor-cut = Schnittlinie

# Kontextmenüs (`ui/canvas` 9)
canvas-menu-label = Kontextmenü
canvas-menu-properties = Eigenschaften
canvas-menu-guide-lock = Diese Linie sperren
canvas-menu-guide-unlock = Diese Linie entsperren
canvas-menu-guide-delete = Diese Linie löschen
canvas-menu-edit-value = Maß eingeben …
canvas-menu-gutters-inspector = Stege im Inspector
canvas-menu-block-inspector = Blockausrichtung im Inspector
canvas-menu-units = Einheit

# Ablegen auf dem Bogen (`ui/canvas` 11)
canvas-drop-files = Dateien ablegen, um sie dem Auftrag hinzuzufügen

# Zugriffsbaum und Tastatur der Fläche (`ui/canvas` 14)
canvas-access-surface = Bogen { $sheet } von { $total }, { $side }, { $caption }
canvas-access-surface-unplaced = { $side }, { $caption }
canvas-access-slot = Nutzen { $slot }
canvas-access-page = Seite { $folio }
canvas-access-blank = leer
canvas-access-source = { $file } Seite { $page }
canvas-access-sheet = Bogen { $sheet } { $side }
canvas-access-mark = Marke: { $name }
canvas-access-dimensions = Maße
canvas-access-dimension = { $name }: { $value }

canvas-align-to = Bezug
canvas-align-selection = Auswahl
canvas-align-sheet = Bogen
canvas-align-printable = druckbarer Bereich
canvas-align-few = Ausgerichtet werden die entsperrten Nutzen der Vorderseite; dafür müssen mindestens { $count } ausgewählt sein.
