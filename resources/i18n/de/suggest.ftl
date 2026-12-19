# SPDX-License-Identifier: GPL-3.0-or-later
# Layout-Vorschläge der Auto-Planung (Spec engine-planung 8 und 9): Begründung
# (suggest-reason-<art>), Zustand (suggest-status-<zustand>), Kostengrundlage.
# $value ist der Wert des Vorschlags, $other der beste Wert der anderen angezeigten.

## Begründung

suggest-reason-only = Einzige gültige Variante
suggest-reason-paper = Weniger Druckbogen: { $value } statt { $other }
suggest-reason-forms = Weniger Formen: { $value } statt { $other }
suggest-reason-plates = Weniger Platten: { $value } statt { $other }
suggest-reason-utilization = Bessere Bogenausnutzung: { $value } % statt { $other } %
suggest-reason-blanks = Weniger Vakatseiten: { $value } statt { $other }
suggest-reason-folds = Weniger Falzbogen: { $value } statt { $other }
suggest-reason-cuts = Weniger Schnitte: { $value } statt { $other }
suggest-reason-overall = Bester Gesamtwert über alle Kostenbestandteile
suggest-reason-other-press = Alternative auf einer anderen Presse
suggest-reason-other-sheet = Alternative auf einem anderen Bogenformat
suggest-reason-other-scheme = Alternative mit einem anderen Falzschema
suggest-reason-other-work-style = Alternative mit einer anderen Druckart

## Zustand

suggest-status-ok = Gültige Kandidaten: { $valid } von { $candidates }
suggest-status-unknown-part = Den Produktteil gibt es nicht.
suggest-status-unsupported = Für diesen Teil macht die Auto-Planung keine Vorschläge: Er wird weder in Falzbogen noch in Nutzen geplant (z. B. Spiral- oder Wire-O-Bindung).
suggest-status-none-valid = Kein Kandidat hält die harten Regeln ein ({ $candidates } geprüft).

## Kostengrundlage

suggest-basis-money = Kosten
suggest-basis-points = Punkte (Kosten nicht berechenbar)

## Karten des Panels Layout-Vorschläge

suggestion-none-valid-hint = Presse, Papier oder Druckart lockern, damit es Kandidaten gibt.
suggestion-card-name = Variante { $number }: { $title }; Nutzung { $utilization } Prozent, { $forms } Formen, Kostenindex { $index }; { $reason }
suggestion-figure-utilization = Nutzung
suggestion-figure-forms = Formen
suggestion-figure-index = Kostenindex
suggestion-figure-sheets = Bögen
suggestion-figure-paper = Druckbögen
suggestion-figure-area = Fläche
suggestion-figure-plates = Platten
suggestion-figure-impressions = Drucke
suggestion-figure-folded = Falzbögen
suggestion-figure-cuts = Schnitte
suggestion-figure-blanks = Vakatseiten
suggestion-figure-cost = Kosten
suggestion-plates-estimated = { $count } (geschätzt)
suggestion-cost-unknown = Kosten nicht berechenbar
suggestion-style-simplex = Einseitig
suggestion-style-work-and-back = Schön- und Widerdruck
suggestion-style-work-and-turn = Umschlagen
suggestion-style-work-and-tumble = Umstülpen
suggestion-style-perfecting = Perfektor
suggestion-style-work-and-twist = In der Ebene drehen

## Titel der Karten und Eingaben (panels-core.md 10.3)

suggestion-title-pages = { $count } Seiten
suggestion-title-ups = { $count } Nutzen
suggestion-inputs = Eingaben
suggestion-inputs-expert = Für Fachleute
suggestion-input-part = Teil
suggestion-input-presses = Pressen
suggestion-input-paper = Papier
suggestion-input-paper-hint = Gilt, wenn der Teil kein Papier nennt.
suggestion-input-no-paper = Kein Papier
suggestion-input-sheets = Bogenformate
suggestion-input-work-styles = Druckarten
suggestion-input-folds = Falzschemata
suggestion-input-all = alle
suggestion-input-any = Alle zulassen
suggestion-input-against-grain = Gegen die Laufrichtung zulassen
suggestion-input-folder = Falzmaschine begrenzt
suggestion-folder-width = Größter Bogen, Breite
suggestion-folder-height = Größter Bogen, Höhe
suggestion-folder-folds = Höchstens Brüche
suggestion-input-weights = Gewichte
suggestion-weight-paper = Papier
suggestion-weight-plates = Platten
suggestion-weight-forms = Formen
suggestion-weight-impressions = Drucke
suggestion-weight-folds = Falzen
suggestion-weight-cuts = Schneiden
suggestion-input-prices = Preise
suggestion-price-paper-m2 = Papier je m²
suggestion-price-folded = Je Falzbogen
suggestion-price-cut = Je Schnitt
suggestion-price-lift = Bogen je Schneidlage
