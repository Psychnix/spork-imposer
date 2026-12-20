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
