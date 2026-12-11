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
canvas-hint-grid = Griff ziehen fügt Spalten oder Zeilen hinzu oder entfernt sie
canvas-hint-stale = Der Auftrag hat sich geändert; die Geste wurde abgebrochen
canvas-hint-failed = Der letzte Wert ist ungültig und wurde nicht übernommen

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
