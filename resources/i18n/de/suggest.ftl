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
