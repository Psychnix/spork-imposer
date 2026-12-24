# SPDX-License-Identifier: GPL-3.0-or-later
# Panels der Kerngruppe (docs/specs/ui/panels-core.md): Quellen, Seiten, Seitenvorschau.
# Schlüssel: panel-<id>-… (die Titel stehen in ui.ftl).

# --- Quellen (2) ---
panel-sources-summary =
    { $sources ->
        [one] 1 Quelle
       *[other] { $sources } Quellen
    } · { $pages ->
        [one] 1 Seite
       *[other] { $pages } Seiten
    }
panel-sources-summary-missing-one = · { $count } fehlt
panel-sources-summary-missing-other = · { $count } fehlen
panel-sources-summary-changed = · { $count } geändert
panel-sources-empty = Noch keine Quellen. PDF oder Bild hier ablegen oder Quellen hinzufügen.
panel-sources-add = Quellen hinzufügen
panel-sources-check = Verknüpfungen prüfen
panel-sources-col-status = Zustand
panel-sources-col-file = Datei
panel-sources-col-kind = Art
panel-sources-col-pages = Seiten
panel-sources-col-sizes = Formate
panel-sources-col-colours = Farben
panel-sources-col-pdfx = PDF/X
panel-sources-col-fonts = Schriften
panel-sources-col-issues = Meldungen
panel-sources-status-ok = ✓ ok
panel-sources-status-missing = ✗ fehlt
panel-sources-status-changed = ↻ geändert
panel-sources-kind-pdf = PDF
panel-sources-kind-image = Bild { $format }, { $width } × { $height } px, { $dpi } dpi
panel-sources-kind-image-fallback = Bild { $format }, { $width } × { $height } px, { $dpi } dpi (Ersatz)
panel-sources-size-count = { $size } ({ $count })
panel-sources-colour-cmyk = CMYK
panel-sources-colour-rgb = RGB
panel-sources-colour-gray = Grau
panel-sources-colour-lab = Lab
panel-sources-colour-devicen = DeviceN
panel-sources-colour-other = andere
panel-sources-no-analysis = Wird analysiert …
panel-sources-unavailable = –
panel-sources-fonts-unembedded = ⚠ { $count }
panel-sources-fonts-tooltip = Nicht eingebettet: { $names }
panel-sources-fonts-ok = ✓
panel-sources-pdfx-tooltip = Ausgabebedingung: { $condition }
panel-sources-issues-error = ✗ { $count }
panel-sources-issues-warning = ⚠ { $count }
panel-sources-issues-info = • { $count }
panel-sources-issues-none = –
panel-sources-tooltip-path = Pfad: { $path }
panel-sources-tooltip-relative = Relativ: { $path }
panel-sources-tooltip-size = Größe: { $size }
panel-sources-row-name = { $file }, { $state }, { $pages } Seiten, { $issues }
panel-sources-row-issues-none = keine Meldungen
panel-sources-row-issues-some = { $count } Meldungen
panel-sources-details = Erweitert
panel-sources-detail-dpi = Ersatzauflösung
panel-sources-detail-dpi-hint = 300 dpi, wenn leer
panel-sources-detail-layers = Ebenen
panel-sources-detail-repairs = Reparaturen
panel-sources-detail-encryption = Verschlüsselung
panel-sources-encrypted-user = Passwort zum Öffnen
panel-sources-encrypted-owner = Nur Einschränkungen
panel-sources-encrypted-none = Keine
panel-sources-menu-show-pages = Seiten zeigen
panel-sources-menu-relink = Neu verknüpfen …
panel-sources-menu-reload = Neu laden
panel-sources-menu-replace = Ersetzen …
panel-sources-menu-reveal = In Ordner zeigen
panel-sources-menu-open = In Standard-Anwendung öffnen
panel-sources-menu-remove = Entfernen
panel-sources-relink-label = Neue Datei für { $file }
panel-sources-relink-hint = Pfad der Datei
panel-sources-relink-apply = Verknüpfen
panel-sources-relink-cancel = Abbrechen
panel-sources-password-label = Passwort für { $file }
panel-sources-password-remember = Im Schlüsselbund merken
panel-sources-password-apply = Öffnen
panel-sources-analysing = Analyse läuft
panel-sources-cancel = Abbrechen

panel-pages-loading = Seiten werden geladen …
panel-pages-loading-hint = Die Seiten sind noch nicht ganz geladen. Gleich noch einmal versuchen.
panel-pages-locked = Umordnen geht nur ohne Gruppierung oder nach Teil.
panel-pages-grid = Raster
panel-pages-list = Liste
panel-pages-size = Vorschaugröße
panel-pages-group = Gruppierung
panel-pages-group-none = Keine
panel-pages-group-part = Nach Teil
panel-pages-group-source = Nach Quelle
panel-pages-group-format = Nach Format
panel-pages-filter = Filter
panel-pages-filter-all = Alle
panel-pages-filter-unused = Ungenutzt
panel-pages-filter-findings = Mit Prüfmeldung
panel-pages-filter-source = Quelle
panel-pages-filter-format = Format
panel-pages-filter-empty = Keine Seiten für diesen Filter.
panel-pages-filter-reset = Filter zurücksetzen
panel-pages-empty = Noch keine Seiten. PDF hier ablegen oder Seiten hinzufügen.
panel-pages-range = Bereich
panel-pages-range-hint = Bereich, z. B. 1-8, gerade, 1, n
panel-pages-range-count = { $count } Seiten
panel-pages-range-error = Stelle { $from }–{ $to }: { $message }
panel-pages-cancel = Abbrechen
panel-pages-drag = { $count } Seiten
panel-pages-group-title-one = { $name } · { $count } Seite
panel-pages-group-title-other = { $name } · { $count } Seiten
panel-pages-group-no-part = Ohne Teil
panel-pages-group-no-file = Vakat und Platzhalter
panel-pages-group-no-format = Format unbekannt
panel-pages-tile-source = { $file } · S. { $page }
panel-pages-tile-blank = Vakat
panel-pages-tile-placeholder = Platzhalter { $size }
panel-pages-tile-name-loading = Seite { $number } im Auftrag, wird geladen
panel-pages-tile-name-content = Seite { $number } im Auftrag, Quellseite { $page } aus { $file }
panel-pages-tile-name-blank = Seite { $number } im Auftrag, Vakat
panel-pages-tile-name-placeholder = Seite { $number } im Auftrag, Platzhalter
panel-pages-tile-finding-error = , Fehler: { $text }
panel-pages-tile-finding-warning = , Warnung: { $text }
panel-pages-tile-finding-info = , Hinweis: { $text }
panel-pages-badge-blank = Vakat
panel-pages-badge-placeholder = Platzhalter
panel-pages-badge-no-bleed = kein Anschnitt
panel-pages-badge-bleed-generated = Anschnitt erzeugt
panel-pages-badge-rotated = gedreht
panel-pages-badge-mirrored = gespiegelt
panel-pages-badge-scaled = skaliert
panel-pages-badge-spread-half = Doppelseitenhälfte
panel-pages-badge-copies = { $count } Kopien
panel-pages-badge-not-output = nicht ausgeben
panel-pages-badge-unused = ungenutzt
panel-pages-menu-show = Seite zeigen
panel-pages-menu-select = Auswählen
panel-pages-menu-move-to = Verschieben nach …
panel-pages-select-even = Gerade Seiten
panel-pages-select-odd = Ungerade Seiten
panel-pages-select-first-half = Erste Hälfte
panel-pages-select-second-half = Zweite Hälfte
panel-pages-select-ends = Erste und letzte Seite
panel-pages-select-every = Jede … Seite
panel-pages-select-go = Auswählen
panel-pages-move-to = Zielposition
panel-pages-move-to-field = Zielposition (1–{ $count })
panel-pages-move-to-go = Verschieben

# Seitenvorschau (Spec panels-core.md 3.9)
panel-preview-empty = Seite wählen, um sie hier zu sehen.
panel-preview-loading = Die Seite wird geladen …
panel-preview-gone = Die Seite gehört nicht mehr zum Auftrag.
panel-preview-no-image = Seitenbild nicht verfügbar
panel-preview-name = Seite { $number }, { $format }
panel-preview-name-blank = Vakat { $number }
panel-preview-name-placeholder = Platzhalter { $number }, { $format }
panel-preview-name-empty-slot = Leerer Nutzen, { $format }
panel-preview-box-media = MediaBox
panel-preview-box-crop = CropBox
panel-preview-box-bleed = BleedBox
panel-preview-box-trim = TrimBox
panel-preview-box-content = Inhaltsbereich
panel-preview-box-size = { $box }: { $size }
panel-preview-box-not-set = Die Datei legt diese Box nicht fest.
panel-preview-open-inspector = Doppelklick: Seitenrahmen im Inspector

# Bogenleiste (Spec panels-core.md 4)
panel-sheets-filter-all = Alle
panel-sheets-filter-findings = Mit Prüfmeldungen
panel-sheets-group-layout = Nach Layout
panel-sheets-group-part = Nach Teil
panel-sheets-group-none = Ohne Gruppen
panel-sheets-size-small = S
panel-sheets-size-medium = M
panel-sheets-size-large = L
panel-sheets-list = Bögen
panel-sheets-jump = Bogennummer
panel-sheets-of-total = von { $total }
panel-sheets-previous = Vorheriger Bogen
panel-sheets-next = Nächster Bogen
panel-sheets-group-header = { $name } · { $count ->
    [one] ein Bogen
   *[other] { $count } Bögen
}
panel-sheets-group-unnamed = Bögen
panel-sheets-number = Bogen { $number }
panel-sheets-copies = × { $count }
panel-sheets-variable = variabel
panel-sheets-same-form = gleiche Form
panel-sheets-name = Bogen { $number } von { $total }
panel-sheets-name-copies = { $count } Exemplare
panel-sheets-name-errors = { $count ->
    [one] ein Fehler
   *[other] { $count } Fehler
}
panel-sheets-name-warnings = { $count ->
    [one] eine Warnung
   *[other] { $count } Warnungen
}
panel-sheets-name-info = { $count ->
    [one] ein Hinweis
   *[other] { $count } Hinweise
}
panel-sheets-empty = Noch keine Bögen. Layout anlegen oder Layout-Vorschläge holen.
panel-sheets-empty-filter = Keine Bögen mit Prüfmeldungen.
panel-sheets-menu-export = Nur diese Bögen ausgeben
panel-sheets-export-later = Die Ausgabe einer Auswahl von Bögen kommt mit dem Ausgabe-Panel.
panel-sheets-stale = Wird aktualisiert …

# Struktur
panel-structure-loading = Lädt …
panel-structure-empty = Noch keine Teile und Layouts.
panel-structure-list = Struktur des Auftrags
panel-structure-job = Auftrag { $name }
panel-structure-product = Produkt { $name }
panel-structure-part = { $name } · { $pages ->
    [one] 1 Seite
   *[other] { $pages } Seiten
}
panel-structure-shared = Layouts für mehrere Teile
panel-structure-layout = Layout { $name }
panel-structure-sheet = Bogen { $number } · { $style }
panel-structure-style-simplex = Einseitig
panel-structure-style-work-and-back = Schön- und Widerdruck
panel-structure-style-work-and-turn = Umschlagen
panel-structure-style-work-and-tumble = Umstülpen
panel-structure-style-perfecting = Perfektor
panel-structure-style-work-and-twist = Umschlagen mit Drehen
panel-structure-side-front = Vorderseite
panel-structure-side-back = Rückseite
panel-structure-slot = Nutzen { $number } · Seite { $page }
panel-structure-slot-empty = Nutzen { $number } · leer
panel-structure-marks = Marken
panel-structure-mark = { $name } · { $kind }
panel-structure-mark-library = Marke { $number } · aus der Bibliothek
panel-structure-name-place = { $side } von Bogen { $sheet }
panel-structure-name-slot = Nutzen { $number }, Seite { $page }, { $place }
panel-structure-name-slot-empty = Nutzen { $number }, leer, { $place }
panel-structure-name-side = { $side } von Bogen { $sheet }
panel-structure-state-locked = gesperrt
panel-structure-state-hidden = ausgeblendet
panel-structure-hide = Im Canvas ein- oder ausblenden
panel-structure-lock = Im Canvas sperren oder entsperren
panel-structure-menu-select = Auswählen
panel-structure-menu-show = Anzeigen
panel-structure-menu-hide = Ausblenden
panel-structure-menu-show-item = Wieder einblenden
panel-structure-menu-lock = Sperren
panel-structure-menu-unlock = Entsperren
panel-structure-menu-rename = Umbenennen

panel-history-loading = Lädt …
panel-history-list = Verlauf des Auftrags
panel-history-name = Schritt { $number } von { $total }: { $text }
panel-history-state-current = aktuell
panel-history-state-undone = rückgängig gemacht
panel-history-dropped = { $count ->
    [one] 1 älterer Schritt verworfen
   *[other] { $count } ältere Schritte verworfen
}
panel-history-dropped-link = Verlauf begrenzen
panel-history-locked = Solange eine Eingabe läuft, ist der Verlauf gesperrt.
panel-history-values = Werte des letzten Schritts
panel-history-values-stale = Der Verlauf wird neu geladen.
panel-history-field-trim-head = Kopfbeschnitt
panel-history-field-trim-foot = Fußbeschnitt
panel-history-field-trim-face = Seitenbeschnitt
panel-history-field-spine = Bundsteg
panel-history-field-milling = Fräsrand
panel-history-field-lip = Vorfalz
panel-history-field-cut-gutter-h = Schnittsteg waagerecht
panel-history-field-cut-gutter-v = Schnittsteg senkrecht
panel-history-field-gripper = Greiferrand
panel-history-field-name = Name
panel-history-field-job-name = Auftragsname
panel-history-field-scale = Skalierung
panel-history-field-to = Zielposition
panel-history-field-offset-x = Versatz waagerecht
panel-history-field-offset-y = Versatz senkrecht
panel-history-field-rotation = Drehung
panel-history-field-hidden = Ausgeblendet

panel-inspector-loading = Lädt …
panel-inspector-later = Die Felder dieses Kontexts kommen in einem späteren Teil des Inspektors.
panel-inspector-pin = Diesen Tab festhalten
panel-inspector-unpin = Der Auswahl wieder folgen
panel-inspector-objects = ({ $count } Objekte)
panel-inspector-tab-job = Auftrag
panel-inspector-tab-product = Produkt
panel-inspector-tab-part = Teil
panel-inspector-tab-layout = Layout
panel-inspector-tab-sheet = Bogen
panel-inspector-tab-slot = Nutzen
panel-inspector-tab-page = Seite
panel-inspector-tab-mark = Marke
panel-inspector-tab-output = Ausgabe
panel-inspector-none-job = Kein Auftrag
panel-inspector-none-product = Kein Produkt gewählt
panel-inspector-none-part = Kein Teil gewählt
panel-inspector-none-layout = Kein Layout gewählt
panel-inspector-none-sheet = Kein Bogen gewählt
panel-inspector-none-slot = Kein Nutzen gewählt
panel-inspector-none-page = Keine Seite gewählt
panel-inspector-none-mark = Keine Marke gewählt
panel-inspector-none-output = Keine Ausgabe
panel-inspector-crumb-sheet = Bogen { $n }
panel-inspector-crumb-front = Vorderseite
panel-inspector-crumb-back = Rückseite
panel-inspector-crumb-slot = Nutzen { $n }
panel-inspector-crumb-page = Seite { $n }
panel-inspector-section-job-meta = Auftragsdaten
panel-inspector-section-job-parts = Teile
panel-inspector-section-job-layouts = Layouts
panel-inspector-section-job-data = Variable Daten
panel-inspector-section-product-product = Produkt
panel-inspector-section-product-binding = Bindung
panel-inspector-section-part-part = Teil
panel-inspector-section-part-cover = Umschlag
panel-inspector-section-page-source = Inhalt
panel-inspector-section-page-boxes = Boxen
panel-inspector-section-page-position = Lage
panel-inspector-section-page-bleed = Anschnitt
panel-inspector-bleed-mirror = Anschnitt erzeugen (spiegeln)
panel-inspector-section-page-output = Ausgabe
panel-inspector-section-layout-press = Presse
panel-inspector-section-layout-paper = Papier
panel-inspector-section-layout-sheet = Bogen
panel-inspector-section-slot-manual = Freie Montage
panel-inspector-section-slot-override = Manuelle Änderung
panel-inspector-slot-content-title = Inhalt
panel-inspector-slot-position-title = Lage
panel-inspector-slot-content = Seite { $folio } · Quellseite { $page }
panel-inspector-slot-content-blank = Seite { $folio } · Vakat
panel-inspector-slot-empty = Leer
panel-inspector-slot-position = x { $x } · y { $y } · Breite { $w } · Höhe { $h }
panel-inspector-slot-clear-override = Manuelle Änderung entfernen
panel-inspector-slot-page-note = Ausrichtung und Skalierung der Seite gelten überall, wo die Seite steht; sie stehen im Tab Seite.
panel-inspector-slot-open-page = Seite öffnen
panel-inspector-advanced = Erweitert
panel-inspector-findings = Prüfmeldungen
panel-inspector-data-none = Keine Datenquelle
panel-inspector-data-open = Variable Daten öffnen
panel-inspector-part-row = { $name } · { $kind } · { $pages } Seiten
panel-inspector-part-remove = Teil { $name } entfernen
panel-inspector-part-add = Teil hinzufügen
panel-inspector-part-add-pick = Zuerst ein Produkt wählen
panel-inspector-layouts-none = Noch keine Layouts
panel-inspector-layout-row = { $name } · { $kind } · { $parts } Teile · { $sheets } Bögen · { $pages } Seiten
panel-inspector-layout-up = Layout { $name } nach oben
panel-inspector-layout-down = Layout { $name } nach unten
panel-inspector-layout-duplicate = Layout { $name } kopieren
panel-inspector-layout-remove = Layout { $name } entfernen
panel-inspector-layout-add = Neues Layout
panel-inspector-layout-split = Je Format ein Layout
panel-inspector-cover-needs-pages = Der Teil hat noch keine Seiten; zuerst Seiten hinzufügen.

## Schnellstart (docs/specs/ui/panels-core.md 11)

quickstart-drop = PDF hier ablegen oder Datei wählen
quickstart-drop-hint = Die Seiten kommen in einen neuen Auftrag; die nächsten Schritte fragen, was produziert werden soll.
quickstart-new = Neu
quickstart-open = Öffnen…
quickstart-path-hint = Pfad einer PDF oder eines Bilds
quickstart-path-add = Datei hinzufügen
quickstart-loading = Auftrag wird gelesen…
quickstart-read-only = Der Schnellstart braucht einen bearbeitbaren Auftrag.
quickstart-step = { $number } { $name }
quickstart-step-source = Quelle
quickstart-step-product = Produkt
quickstart-step-layout = Layout
quickstart-step-name = Schritt { $number } von 3, { $name }, { $state }
quickstart-step-current = aktuell
quickstart-step-other = nicht aktuell
quickstart-step-reached = erreicht, zum Anzeigen klicken
quickstart-bleed-yes = mit Anschnitt
quickstart-bleed-no = ohne Anschnitt
quickstart-choose = Datei wählen…
quickstart-has-product = Dieser Auftrag hat schon ein Produkt. Weiter im Arbeitsbereich Ausschießen.
quickstart-to-imposition = Zum Ausschießen
quickstart-source-line = { $name } · { $pages } Seiten · { $size } · { $bleed } · { $colours }
quickstart-source-line-loading = { $name } · { $pages } Seiten · wird geprüft…
quickstart-analysing = Dateien werden geprüft…
quickstart-next = Weiter
quickstart-back = Zurück
quickstart-product-title = Was möchtest du produzieren?
quickstart-suggested = Aus Seitenzahl und Format vorgeschlagen
quickstart-card-later = Noch nicht verfügbar
quickstart-card-folded-pages = Ein Falzflyer hat 4, 6 oder 8 Seiten
quickstart-blank-pages = Es werden Vakatseiten ergänzt.
quickstart-product-line = Endformat { $size } · { $pages } Seiten
quickstart-press-line = Presse: { $press } · Papier: { $paper } (aus den Einstellungen)
quickstart-making = Das Produkt wird angelegt…
quickstart-default-layout = Vorgabe-Layout anlegen
quickstart-default-layout-hint = Die Auto-Planung hat für dieses Produkt keinen Vorschlag. Ein Vorgabe-Layout lässt sich danach ändern.
quickstart-layout-made = Das Layout ist angelegt. Im Ausschießen sind die Bögen zu sehen.
quickstart-done = Fertig
quickstart-card-brochure = Broschüre (Rückstich)
quickstart-card-brochure-hint = Gefalzt und geheftet
quickstart-card-book = Buch/Katalog (Klebebindung)
quickstart-card-book-hint = Lagen, geklebter Rücken
quickstart-card-folded = Falzflyer
quickstart-card-folded-hint = 4, 6 oder 8 Seiten
quickstart-card-cards = Visitenkarten, Nutzen
quickstart-card-cards-hint = Viele Stück auf einem Bogen
quickstart-card-labels = Etiketten, Sticker
quickstart-card-labels-hint = Mit Schneidemarken
quickstart-card-tickets = Tickets nummeriert
quickstart-card-tickets-hint = Schneiden und stapeln
quickstart-card-poster = Poster, Kacheln
quickstart-card-poster-hint = Großformat in Kacheln
quickstart-card-calendar = Kalender
quickstart-card-calendar-hint = Kopfbindung
quickstart-card-gang = Sammelform
quickstart-card-gang-hint = Mehrere Aufträge auf einem Bogen
quickstart-card-free = Freie Montage
quickstart-card-free-hint = Seiten von Hand setzen
quickstart-card-template = Vorlage…
quickstart-card-template-hint = Aus der Bibliothek

## Layout-Vorschläge (docs/specs/ui/panels-core.md 10)

panel-suggestions-recompute = Neu berechnen
panel-suggestions-cancel = Abbrechen
panel-suggestions-cancelled = Die Berechnung wurde abgebrochen.
panel-suggestions-failed = Die Berechnung ist fehlgeschlagen.
panel-suggestions-outdated = Überholt – wird neu berechnet
panel-suggestions-apply = Layout übernehmen
panel-suggestions-no-part = Der Auftrag hat noch keinen Teil, der geplant werden kann.

panel-inspector-section-layout-general = Allgemein
panel-inspector-section-layout-signature = Falzbogen
panel-inspector-section-layout-cell = Zelle
panel-inspector-section-layout-grid = Raster
panel-inspector-section-layout-cutstack = Schneiden und Stapeln
panel-inspector-section-layout-nup = N-up
panel-inspector-section-layout-gang = Sammelform
panel-inspector-section-layout-manual = Freie Montage
panel-inspector-section-layout-gutters = Stege
panel-inspector-section-layout-alignment = Blockausrichtung
panel-inspector-section-layout-creep = Bundzuwachs
panel-inspector-section-layout-assignment = Seitenzuordnung
panel-inspector-section-mark-head = Marke
panel-inspector-section-mark-place = Platzierung
panel-inspector-section-mark-content = Inhalt
panel-inspector-section-mark-color = Farbe
panel-inspector-section-mark-visibility = Sichtbarkeit
panel-inspector-section-mark-advanced = Erweitert

## Prüfungen (panels-core.md 8)
panel-issues-loading = Lädt …
panel-issues-empty = Keine Prüfmeldungen.
panel-issues-none-shown = Der Filter blendet alle Meldungen aus.
panel-issues-count-errors = { $count ->
    [one] 1 Fehler
   *[other] { $count } Fehler
}
panel-issues-count-warnings = { $count ->
    [one] 1 Warnung
   *[other] { $count } Warnungen
}
panel-issues-count-infos = { $count ->
    [one] 1 Hinweis
   *[other] { $count } Hinweise
}
panel-issues-hidden = { $count } ausgeblendet
panel-issues-check = Prüfen
panel-issues-check-before-export = Vor dem Export prüfen
panel-issues-search = Suchen (Text, Code)
panel-issues-current-sheet = Nur aktueller Bogen
panel-issues-sources-and-pages = Nur Quellen und Seiten
panel-issues-group = Gruppieren
panel-issues-group-none = Keine Gruppen
panel-issues-group-severity = Nach Schwere
panel-issues-group-code = Nach Code
panel-issues-group-place = Nach Ort
panel-issues-severity-error = Fehler
panel-issues-severity-warning = Warnung
panel-issues-severity-info = Hinweis
panel-issues-severity-off = Aus
panel-issues-severity-default = Standard
panel-issues-severity-of = Schweregrad von { $code }
panel-issues-jump = Zur Stelle
panel-issues-fix = Beheben
panel-issues-gone = Stelle gibt es nicht mehr
panel-issues-path-job = Auftrag
panel-issues-path-source = Quelle { $file }
panel-issues-path-page = Seite { $number } ({ $file } S. { $page })
panel-issues-path-page-blank = Seite { $number } (leer)
panel-issues-path-page-unknown = Seite
panel-issues-path-product = Produkt
panel-issues-path-part = Teil
panel-issues-path-layout = Layout
panel-issues-path-sheet = Bogen { $number }
panel-issues-path-front = Vorderseite
panel-issues-path-back = Rückseite
panel-issues-path-slot = Nutzen { $number }
panel-issues-path-mark = Marke { $name }
panel-issues-path-mark-number = Marke { $number }
panel-issues-path-mark-unknown = Marke
panel-issues-place-job = Auftrag
panel-issues-place-source = Quellen
panel-issues-place-page = Seiten
panel-issues-place-product = Produkte
panel-issues-place-part = Teile
panel-issues-place-layout = Layouts
panel-issues-place-sheet = Bögen
panel-issues-place-slot = Nutzen
panel-issues-place-mark = Marken
panel-issues-place-field = Felder

panel-library-tab-templates = Vorlagen
panel-library-tab-presses = Pressen
panel-library-tab-papers = Papiere
panel-library-tab-sheet-formats = Bogenformate
panel-library-tab-fold-schemes = Falzschemata
panel-library-tab-marks = Marken
panel-library-tab-mark-sets = Markensätze
panel-library-tab-output-profiles = Ausgabeprofile
panel-library-kind-press = Presse
panel-library-kind-paper = Papier
panel-library-kind-sheet-format = Bogenformat
panel-library-kind-fold-scheme = Falzschema
panel-library-kind-mark = Marke
panel-library-kind-mark-set = Markensatz
panel-library-kind-output-profile = Ausgabeprofil
panel-library-layer = Ebene
panel-library-layer-all = Alle Ebenen
panel-library-layer-builtin = Eingebaut
panel-library-layer-team = Team { $n }
panel-library-layer-teams = Team
panel-library-layer-user = Benutzer
panel-library-search = Suchen (ID oder Name)
panel-library-favourites = Favoriten
panel-library-favourite = Favorit
panel-library-favourite-of = Favorit: { $name }
panel-library-hidden = verdeckt
panel-library-hidden-by = Verdeckt vom Eintrag der Ebene { $layer }; seine eigenen Werte sind hier nicht lesbar.
panel-library-import = Importieren …
panel-library-export = Exportieren …
panel-library-apply = Anwenden
panel-library-duplicate = Duplizieren
panel-library-edit = Bearbeiten
panel-library-delete = Löschen
panel-library-cancel = Abbrechen
panel-library-save = Speichern
panel-library-loading = Lädt …
panel-library-empty = Keine Einträge.
panel-library-no-match = Keine Einträge für „{ $query }“.
panel-library-choose = Einen Eintrag wählen.
panel-library-not-here = Hier nicht anwendbar.
panel-library-already = Der Auftrag hat das schon.
panel-library-drag-mark = Eine Marke auf den Bogen ziehen, um sie zu setzen.
panel-library-no-job = Kein Auftrag offen.
panel-library-read-only = Der Auftrag ist schreibgeschützt.
panel-library-copy-name = { $name } (Kopie)
panel-library-saved = { $name } gespeichert.
panel-library-deleted = { $name } gelöscht.
panel-library-deleted-revealed = { $name } gelöscht; jetzt gilt { $other } ({ $layer }).
panel-library-delete-title = { $name } löschen?
panel-library-delete-text = Das lässt sich nicht rückgängig machen.
panel-library-editor-title = { $name } bearbeiten
panel-library-editor-invalid = Die Werte passen nicht: { $reason }
panel-library-not-saved = Nicht gespeichert; die Werte bleiben für einen neuen Versuch.
panel-gallery-mode-new = Neu
panel-gallery-mode-apply = Anwenden
panel-gallery-empty = Die Bibliothek hat keine Vorlagen.
panel-gallery-choose = Eine Vorlage wählen.
panel-gallery-parameters = { $n ->
    [one] 1 Parameter
   *[other] { $n } Parameter
}
panel-gallery-auto-layout = plant automatisch
panel-gallery-files = Dateien
panel-gallery-path-hint = Pfad einer PDF- oder Bilddatei
panel-gallery-add-file = Hinzufügen
panel-gallery-remove-file = { $file } entfernen
panel-gallery-create = Auftrag anlegen
panel-gallery-apply = Auf diesen Auftrag anwenden
panel-gallery-busy = Läuft …
panel-gallery-created = Auftrag angelegt.
panel-gallery-applied = Vorlage angewendet.
panel-save-template-title = Vorlage speichern
panel-save-template-id = ID
panel-save-template-name = Name
panel-save-template-parameters = Parameter
panel-save-template-no-parameters = Keine Felder freigegeben. Im Inspector über das Kontextmenü eines Feldes „Freigeben“ wählen.
panel-save-template-remove = Parameter entfernen
panel-save-template-remove-binding = Bindung { $binding } entfernen
panel-save-template-bad-id = Die ID besteht aus Kleinbuchstaben, Ziffern, Punkt, Binde- und Unterstrich und beginnt mit einem Buchstaben oder einer Ziffer.
panel-save-template-no-name = Die Vorlage braucht einen Namen.
panel-save-template-saved = Vorlage { $name } gespeichert:
template-column-name = Name
template-column-label = Beschriftung
template-column-kind = Art
template-column-default = Vorgabe
template-column-min = Min
template-column-max = Max
template-column-choices = Auswahl
template-column-bindings = Bindungen
template-kind-length = Länge
template-kind-number = Zahl
template-kind-integer = Ganze Zahl
template-kind-text = Text
template-kind-bool = Ja/Nein
template-kind-choice = Auswahl
template-kind-asset = Bibliothekseintrag
template-invalid-length = { $field }: eine Länge wie 3mm angeben.
template-invalid-number = { $field }: eine Zahl angeben.
template-invalid-integer = { $field }: eine ganze Zahl angeben.
template-invalid-below = { $field }: mindestens { $limit }.
template-invalid-above = { $field }: höchstens { $limit }.
template-invalid-choice = { $field }: einen der Einträge wählen.
template-invalid-name = { $field }: Der Name beginnt mit einem Kleinbuchstaben und enthält nur a–z, 0–9 und _.
template-invalid-twice = { $field }: Diesen Namen hat schon ein anderer Parameter.
template-invalid-unbound = { $field }: Der Parameter schreibt in kein Feld.
panel-inspector-share = Freigeben
panel-inspector-share-to = Zu Parameter { $name } hinzufügen
panel-inspector-unshare = Freigabe aufheben
panel-inspector-parameter = Parameter { $name }

# Panel Marken
panel-marks-no-layout = Kein Layout gewählt.
panel-marks-loading = Marken werden geladen …
panel-marks-list = Markenliste
panel-marks-layout = { $name }
panel-marks-add = Hinzufügen
panel-marks-apply-set = Markensatz anwenden
panel-marks-save-set = Als Markensatz speichern…
panel-marks-no-sets = Keine Markensätze in der Bibliothek.
panel-marks-set-applied = Markensatz { $name } angewendet.
panel-marks-empty = Noch keine Marken. Markensatz anwenden oder Marke hinzufügen.
panel-marks-name-mark = { $name }, { $kind }, { $state }
panel-marks-name-findings = Meldungen: { $count }
panel-marks-name-set = Markensatz { $name }, { $count } Marken
panel-marks-name-set-mark = { $name }, { $kind }, aus dem Markensatz
panel-marks-state-on = eingeschaltet
panel-marks-state-off = ausgeschaltet
panel-marks-variable = variabel
panel-marks-missing = Marke { $id } fehlt in der Bibliothek
panel-marks-enabled = { $name } einschalten
panel-marks-group-above = Über dem Inhalt ({ $count })
panel-marks-group-below = Unter dem Inhalt ({ $count })
panel-marks-set = { $name } ({ $count })
panel-marks-set-missing = Markensatz { $id } fehlt in der Bibliothek
panel-marks-read-only = Nur lesbar: Die Marken stammen aus einem Markensatz.
panel-marks-offer = Marke { $name } als { $id } gespeichert. Mit der Bibliothek verknüpfen?
panel-marks-offer-link = Verknüpfen
panel-marks-offer-keep = Eigenständig lassen
panel-marks-form-set = Markensatz speichern
panel-marks-form-mark = Marke in der Bibliothek speichern
panel-marks-form-id = Kennung
panel-marks-form-name = Name
panel-marks-form-not-saved = Nicht gespeichert.
panel-marks-form-bad-id = Die Kennung darf nur Buchstaben, Ziffern, Punkt, Minus und Unterstrich enthalten.
panel-marks-form-no-name = Bitte einen Namen eingeben.
panel-marks-form-loading = Die Bibliothek lädt noch. Bitte gleich noch einmal versuchen.
panel-marks-unpack-with = Löst auch die folgenden Markensätze auf, damit die Ausgabe gleich bleibt: { $sets }

# Variable Daten (docs/specs/ui/panels-domain.md 3)
panel-variable-data-loading = Variable Daten werden geladen …
panel-variable-data-tabs = Reiter der variablen Daten
panel-variable-data-tab-source = Datenquelle
panel-variable-data-tab-fields = Felder
panel-variable-data-tab-records = Datensätze
panel-variable-data-tab-check = Prüfung
panel-variable-data-no-source = Keine Datenquelle.
panel-variable-data-choose-source = Datenquelle wählen…
panel-variable-data-choose-file = Datei wählen…
panel-variable-data-not-opened = Datenquelle nicht geöffnet
panel-variable-data-open = Öffnen
panel-variable-data-reload = Neu einlesen
panel-variable-data-remove = Entfernen
panel-variable-data-error = Fehler: { $text }
panel-variable-data-table-loading = Die Datensätze laden …
panel-variable-data-no-records = Die Datenquelle hat keine Datensätze.
panel-variable-data-no-fields = Die Datenquelle hat keine Felder.
panel-variable-data-section-file = Datei
panel-variable-data-section-format = Format
panel-variable-data-section-selection = Auswahl
panel-variable-data-section-binding = Bindung
panel-variable-data-path-tooltip = Pfad: { $path }
panel-variable-data-status-open =
    geöffnet · { $records ->
        [one] 1 Datensatz
       *[other] { $records } Datensätze
    } · { $fields ->
        [one] 1 Feld
       *[other] { $fields } Felder
    }
panel-variable-data-status-closed = nicht geöffnet
panel-variable-data-status-error = Fehler: { $text }
panel-variable-data-delimiter = Trennzeichen
panel-variable-data-delimiter-auto = automatisch
panel-variable-data-delimiter-comma = Komma
panel-variable-data-delimiter-semicolon = Semikolon
panel-variable-data-delimiter-tab = Tabulator
panel-variable-data-delimiter-pipe = senkrechter Strich
panel-variable-data-encoding = Kodierung
panel-variable-data-encoding-auto = automatisch
panel-variable-data-encoding-utf8 = UTF-8
panel-variable-data-encoding-utf16le = UTF-16 (little endian)
panel-variable-data-encoding-utf16be = UTF-16 (big endian)
panel-variable-data-encoding-windows1252 = Windows-1252
panel-variable-data-encoding-iso8859_15 = ISO 8859-15
panel-variable-data-header = Die erste Zeile nennt die Felder
panel-variable-data-sheet = Tabellenblatt
panel-variable-data-sheet-hint = erstes Blatt
panel-variable-data-first = Erster Datensatz
panel-variable-data-count = Anzahl
panel-variable-data-count-hint = alle
panel-variable-data-no-layouts = Der Auftrag hat noch kein Layout.
panel-variable-data-binding = Variable Daten · { $name }
panel-variable-data-why-generator = Nur bei Schneiden & Stapeln und bei N-up fortlaufend.
panel-variable-data-why-work-style = Nicht bei Umschlagen und Umstülpen: beide Stücke trügen denselben Datensatz.
panel-variable-data-why-hidden = Nicht mit ausgeblendeten Nutzen: ihr Datensatz fiele auf jedem Bogen weg.
panel-variable-data-why-source = Zuerst eine Datenquelle wählen.
panel-variable-data-col-field = Feld
panel-variable-data-col-value = Wert in Datensatz 1
panel-variable-data-col-used = Verwendet in
panel-variable-data-add-mark = Textmarke
panel-variable-data-add-mark-named = Textmarke für { $field } hinzufügen
panel-variable-data-add-mark-tooltip = Fügt eine Textmarke mit diesem Feld in die Mitte jedes Nutzens des Layouts ein.
panel-variable-data-record = Datensatz
panel-variable-data-previous = Vorheriger Datensatz
panel-variable-data-next = Nächster Datensatz
panel-variable-data-of = von { $total }
panel-variable-data-row-name = Datensatz { $n }: { $values }
panel-variable-data-check = Datensätze prüfen
panel-variable-data-check-later = Die Prüfung der Datensätze kommt mit einer späteren Version.

## Falzschema-Editor (panels-domain.md 4)
panel-fold-editor-loading = Auftrag wird geladen …
panel-fold-editor-loading-scheme = Schema wird geladen …
panel-fold-editor-choose = Schema im Katalog wählen
panel-fold-editor-search = Schemata suchen
panel-fold-editor-catalog = Katalog der Falzschemata
panel-fold-editor-filter-any = Alle
panel-fold-editor-filter-pages = Seiten
panel-fold-editor-filter-grid = Raster
panel-fold-editor-filter-layer = Ebene
panel-fold-editor-layer-builtin = Eingebaut
panel-fold-editor-layer-team = Team
panel-fold-editor-layer-user = Benutzer
panel-fold-editor-layer-job = Auftrag
panel-fold-editor-hidden = verdeckt
panel-fold-editor-pages = { $pages } Seiten
panel-fold-editor-apply = Anwenden
panel-fold-editor-new = Neu
panel-fold-editor-new-name = Eigenes Schema
panel-fold-editor-no-target = Kein Ziel: ein gefalztes Produkt oder ein Falzbogen-Layout wählen
panel-fold-editor-no-match = Kein Schema passt
panel-fold-editor-target-missing = Das Schema „{ $id }“ des Ziels fehlt
panel-fold-editor-copy-name = { $name } (Auftrag)
panel-fold-editor-front = Vorderseite
panel-fold-editor-back = Rückseite
panel-fold-editor-show-3d = In 3D zeigen
panel-fold-editor-step-back = Schritt zurück
panel-fold-editor-play = Abspielen
panel-fold-editor-step-forward = Schritt vor
panel-fold-editor-sheet = Planobogen
panel-fold-editor-cell = Seite { $page }, Kopf { $head }, Bund { $spine }
panel-fold-editor-side-top = oben
panel-fold-editor-side-bottom = unten
panel-fold-editor-side-left = links
panel-fold-editor-side-right = rechts
panel-fold-editor-legend-valley = Talfalz
panel-fold-editor-legend-mountain = Bergfalz
panel-fold-editor-legend-spine = Bundkante
panel-fold-editor-legend-head = Kopf
panel-fold-editor-creases = Falzlinien
panel-fold-editor-crease = Falz { $n }, { $axis }, { $direction }
panel-fold-editor-add-title = Falz anlegen
panel-fold-editor-add = Hinzufügen
panel-fold-editor-add-fold = Falz hinzufügen …
panel-fold-editor-cancel = Abbrechen
panel-fold-editor-axis = Achse
panel-fold-editor-direction = Richtung
panel-fold-editor-part = Bewegt
panel-fold-editor-axis-v = senkrecht
panel-fold-editor-axis-h = waagerecht
panel-fold-editor-direction-over = Talfalz
panel-fold-editor-direction-under = Bergfalz
panel-fold-editor-part-first = erster Teil bewegt
panel-fold-editor-part-second = zweiter Teil bewegt
panel-fold-editor-sequence = Falzfolge
panel-fold-editor-fold = Falz { $n }
panel-fold-editor-spine = Rückenfalz
panel-fold-editor-spine-hint = Dieser Falz bildet den Rücken des gefalzten Bogens
panel-fold-editor-up = Nach oben
panel-fold-editor-down = Nach unten
panel-fold-editor-remove = Falz löschen
panel-fold-editor-position = Lage
panel-fold-editor-absolute = als Länge
panel-fold-editor-properties = Eigenschaften
panel-fold-editor-name = Name
panel-fold-editor-field-pages = Seiten
panel-fold-editor-field-cols = Spalten
panel-fold-editor-field-rows = Zeilen
panel-fold-editor-jdf = JDF-Name
panel-fold-editor-panels = Feldbreiten
panel-fold-editor-panels-equal = gleich
panel-fold-editor-panels-shorter = { $by } kürzer
panel-fold-editor-panels-fixed = fest { $width }
panel-fold-editor-also-changes = Ändert auch { $count ->
    [one] ein weiteres Layout
   *[other] { $count } weitere Layouts
}
panel-fold-editor-save-to-library = In Bibliothek speichern …
panel-fold-editor-save-title = In Bibliothek speichern
panel-fold-editor-save-id = ID
panel-fold-editor-save-layer = Ebene
panel-fold-editor-save-bad-id = Die ID darf nur Kleinbuchstaben, Ziffern und . _ - enthalten.
panel-fold-editor-save = Speichern
panel-fold-editor-saved = Falzschema gespeichert
panel-fold-editor-switch-question = Ziel auf das Bibliotheksschema umstellen?
panel-fold-editor-switch = Umstellen
panel-fold-editor-keep = Behalten
fold-error-empty = Das Schema hat keine Zellen.
fold-error-pages = Das Schema nennt { $named } Seiten, seine Zellen ergeben { $pages }.
fold-error-position = Falz { $n } liegt nicht zwischen zwei Zellen.
fold-error-not-one-stack = Nach allen Falzen bleiben { $stacks } Stapel statt einem.
fold-error-spine = Den Rückenfalz { $n } gibt es nicht.

# 3D-Falzvorschau (panels-domain.md 5)
panel-fold-3d-loading = Auftrag wird geladen …
panel-fold-3d-choose = Falzschema wählen
panel-fold-3d-no-pages = Kein Teil mit Seiten.
panel-fold-3d-mode-fold = Falten
panel-fold-3d-mode-reader = Leseexemplar
panel-fold-3d-top = Draufsicht
panel-fold-3d-side = Seitenansicht
panel-fold-3d-reset = Zurücksetzen
panel-fold-3d-play = Abspielen
panel-fold-3d-pause = Pause
panel-fold-3d-step = Schritt
panel-fold-3d-leaf = Umblättern
panel-fold-3d-state-folded = Gefalteter Bogen, { $pages } Seiten
panel-fold-3d-state-pages = Seiten { $first } und { $second }
panel-fold-3d-state-page = Seite { $page }

## Signaturplan (panels-domain.md 6)
panel-signature-plan-loading = Signaturplan wird geladen …
panel-signature-plan-no-signature = Der Signaturplan gehört zu Falzbogen-Layouts.
panel-signature-plan-empty = Noch keine Falzbögen.
panel-signature-plan-plan = Plan
panel-signature-plan-auto = Automatisch
panel-signature-plan-manual = Fest
panel-signature-plan-schemes = Weitere erlaubte Falzschemata
panel-signature-plan-schemes-hint = neben dem Schema des Layouts
panel-signature-plan-small = Kleine Falzbögen
panel-signature-plan-small-auto = Automatisch
panel-signature-plan-small-end = Am Ende
panel-signature-plan-small-middle = In der Mitte
panel-signature-plan-small-start = Am Anfang
panel-signature-plan-advanced = Erweitert
panel-signature-plan-weight-blanks = Gewicht Vakatseiten
panel-signature-plan-weight-forms = Gewicht Druckformen
panel-signature-plan-weight-signatures = Gewicht Falzbögen
panel-signature-plan-weight-small = Gewicht kleine Falzbögen
panel-signature-plan-order = Falzschemata in Reihenfolge (Alt+↑/↓ ordnet, Entf entfernt)
panel-signature-plan-order-entry = { $n }. { $scheme }
panel-signature-plan-blanks = Vakatseiten
panel-signature-plan-blanks-end = Am Ende
panel-signature-plan-blanks-before-last = Vor der letzten Seite
panel-signature-plan-blanks-at = An Positionen
panel-signature-plan-positions = Positionen
panel-signature-plan-positions-error = Seitenzahlen ab 1, getrennt durch Kommas, z. B. „4, 8“.
panel-signature-plan-collect = Sammeln
panel-signature-plan-gathering = Zusammentragen
panel-signature-plan-inserting = Ineinanderstecken
panel-signature-plan-sheets-per-section = Bogen je Lage
panel-signature-plan-automatic = automatisch
panel-signature-plan-col-number = Nr.
panel-signature-plan-col-sheet = Bogen
panel-signature-plan-col-scheme = Falzschema
panel-signature-plan-col-pages = Seiten
panel-signature-plan-col-blanks = Vakat
panel-signature-plan-col-creep = Bundzuwachs außen / innen
panel-signature-plan-sheet = Bogen { $n }
panel-signature-plan-mark-small = klein
panel-signature-plan-mark-blanks = { $count ->
    [one] 1 Vakatseite
   *[other] { $count } Vakatseiten
}
panel-signature-plan-row = { $part }, Falzbogen { $n }: Bogen { $sheet }, { $scheme }, Seiten { $pages }, Vakat { $blanks }, Bundzuwachs außen { $outside } { $unit }, innen { $inside } { $unit }{ $marks }
panel-signature-plan-spine = Rücken
panel-signature-plan-spine-row = { $product }: { $leaves } Blätter, Rückenbreite { $width }, berechnet { $computed }
panel-signature-plan-unknown = unbekannt
panel-signature-plan-spine-inspector = Im Inspector zeigen

## Bundzuwachs (panels-domain.md 7)
panel-creep-loading = Bundzuwachs wird geladen …
panel-creep-method = Methode
panel-creep-method-off = Aus
panel-creep-method-shift = Verschieben
panel-creep-method-scale = Skalieren
panel-creep-zero-leaf = Nullpunkt-Blatt
panel-creep-from-outside = Von außen
panel-creep-from-inside = Von innen
panel-creep-zero-index = Blatt (ab 0)
panel-creep-amount = Betrag
panel-creep-amount-paper = Aus dem Papier
panel-creep-amount-table = Tabelle
panel-creep-factor = Faktor
panel-creep-model = Modell
panel-creep-model-linear = Linear
panel-creep-model-half-pi = Halbes π
panel-creep-leaf-thickness = Blattdicke { $thickness } aus { $paper }
panel-creep-paper = Papier { $paper }
panel-creep-no-paper = Ohne Papierdicke kein Bundzuwachs
panel-creep-to-paper = Papier im Inspector wählen
panel-creep-col-depth = Tiefe
panel-creep-col-amount = Betrag
panel-creep-depth-field = Betrag in Tiefe { $depth }
panel-creep-value-error = Eine Länge, z. B. „0,1 mm“.
panel-creep-range-note = Je Falzbogen das äußerste und das innerste Blatt; die Werte je Blatt kommen mit einer späteren Version.
panel-creep-col-signature = Falzbogen
panel-creep-col-sheet = Bogen
panel-creep-col-outside = Außen
panel-creep-col-inside = Innen
panel-creep-range-row = { $part }, Falzbogen { $n }, Bogen { $sheet }: außen { $outside }, innen { $inside }
panel-creep-calibrate-title = Kalibrieren
panel-creep-measured = Gemessener Versatz des innersten Blatts
panel-creep-calibrate = Faktor berechnen

## Sammelform (panels-domain.md 8)
panel-gang-loading = Die Sammelform wird geladen …
panel-gang-no-gang = Das aktive Layout ist keine Sammelform.
panel-gang-new-layout = Neue Sammelform
panel-gang-empty = Noch keine Positionen. Fügen Sie eine Position für ein Produkt hinzu oder legen Sie ein Produkt an.
panel-gang-col-product = Produkt
panel-gang-col-quantity = Menge
panel-gang-col-rotate = Drehen
panel-gang-col-priority = Priorität
panel-gang-col-produced = Gedruckt
panel-gang-col-overrun = Überdruck
panel-gang-col-state = Zustand
panel-gang-state-done = erfüllt
panel-gang-state-left-out = ausgelassen
panel-gang-size-from-pages = Format aus den Seiten
panel-gang-row = { $product }, { $size }: Menge { $quantity }, gedruckt { $produced }, Überdruck { $overrun }, { $state }
panel-gang-quantity-field = Menge { $product }
panel-gang-rotate-field = Drehen erlaubt { $product }
panel-gang-add-item = Position hinzufügen
panel-gang-add-product = Produkt anlegen
panel-gang-no-free-product = Jedes Produkt hat schon eine Position.
panel-gang-new-name = Name
panel-gang-new-width = Breite
panel-gang-new-height = Höhe
panel-gang-new-quantity = Menge
panel-gang-new-create = Anlegen
panel-gang-new-cancel = Abbrechen
panel-gang-new-error = Bitte Name, Breite, Höhe und eine ganze Menge über 0 angeben (ohne Punkt oder Komma).
panel-gang-strategy = Ziel
panel-gang-strategy-sheets = Wenigste Bogen
panel-gang-strategy-waste = Wenigster Abfall
panel-gang-guillotine = Nur Guillotine-Schnitte
panel-gang-blocks = Blockbelegung
panel-gang-spacing = Abstand
panel-gang-max-forms = Höchstens Formen
panel-gang-unlimited = unbegrenzt
panel-gang-form-cost = Kosten je Form
panel-gang-form-cost-unit = Bogen
panel-gang-result = Ergebnis
panel-gang-form = Form { $n }: Auflage { $copies }, { $run } Druckbogen mit Zuschuss
panel-gang-total = Summe: { $sheets } Druckbogen
panel-gang-lower-bound = Mindestens { $sheets } Bogen mit diesen Belegungen

## Kacheln (panels-domain.md 9)
panel-tiling-loading = Die Kacheln werden geladen …
panel-tiling-no-tiling = Das aktive Layout teilt kein Motiv in Kacheln.
panel-tiling-new-layout = Neues Kachel-Layout
panel-tiling-overlap = Überlappung
panel-tiling-glue = Klebekante
panel-tiling-glue-none = keine
panel-tiling-glue-top = oben
panel-tiling-glue-bottom = unten
panel-tiling-glue-left = links
panel-tiling-glue-right = rechts
panel-tiling-order = Reihenfolge
panel-tiling-order-rows = zeilenweise
panel-tiling-order-cols = spaltenweise
panel-tiling-size = Kachelgröße
panel-tiling-size-equal = gleich groß
panel-tiling-size-smaller-edges = Randkacheln kleiner
panel-tiling-labels = Bezeichnungen drucken
panel-tiling-align-marks = Ausrichtmarken
panel-tiling-overview = Übersicht der Kacheln
panel-tiling-total = { $count ->
    [one] 1 Kachel
   *[other] { $count } Kacheln
}
panel-tiling-interim = Bezeichnung und Größe jeder Kachel folgen; die Übersicht zeigt die Kacheln in der Reihenfolge der Ausgabe.
panel-tiling-tile = Kachel { $n } von { $count }, Klebekante { $glue }

## Schnittplan (panels-domain.md 10)
panel-cut-plan-loading = Der Schnittplan wird geladen …
panel-cut-plan-none = Für diese Form gibt es keinen Schnittplan.
panel-cut-plan-no-form = Keine Form gewählt
panel-cut-plan-form = Form { $n } · Bogen { $sheet }
panel-cut-plan-form-range = Form { $n } · Bogen { $first }–{ $last }
panel-cut-plan-search = Form suchen
panel-cut-plan-picture = { $count ->
    [one] Schnittbild mit 1 Schnitt
   *[other] Schnittbild mit { $count } Schnitten
}, Schnitt { $current } hervorgehoben
panel-cut-plan-col-number = Nr.
panel-cut-plan-col-direction = Richtung
panel-cut-plan-col-measure = Maß ab Sattel
panel-cut-plan-col-turn = Wenden
panel-cut-plan-col-waste = Abfall
panel-cut-plan-vertical = senkrecht
panel-cut-plan-horizontal = waagerecht
panel-cut-plan-turn = Stapel um 90° drehen
panel-cut-plan-waste = Abfall
panel-cut-plan-row = Schnitt { $n }, { $direction }, { $measure } ab Sattel{ $turn }{ $waste }
panel-cut-plan-footer = { $cuts ->
    [one] 1 Schnitt
   *[other] { $cuts } Schnitte
}, { $turns ->
    [one] 1 Wendung
   *[other] { $turns } Wendungen
}
panel-cut-plan-show-in-canvas = Im Canvas zeigen
panel-cut-plan-export-csv = Schnittdaten CSV
panel-cut-plan-export-dxf = Schnittdaten DXF
panel-cut-plan-export-svg = Schnittdaten SVG
panel-cut-plan-export-pdf = Schnittplan-PDF
