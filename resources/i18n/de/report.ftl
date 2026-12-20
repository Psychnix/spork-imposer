# SPDX-License-Identifier: GPL-3.0-or-later
# Auftragsbericht, Ausschießmuster und Falzdummy (Spec exporte 7 und 8). Präfixe report-, proof-.

## Ausschießmuster und Falzdummy

proof-header = { $job } · { $layout } · Bogen { $sheet } · { $side }
proof-scale = Maßstab { $scale }
proof-side-front = Vorderseite
proof-side-back = Rückseite
proof-scheme-title = Ausschießmuster { $job }
proof-dummy-title = Falzdummy { $job }

## Registration test sheet

registration-title-front = Passer-Testbogen · Vorderseite
registration-title-back = Passer-Testbogen · Rückseite

## Auftragsbericht: Seitenfuß und Titel

report-title = Auftragsbericht
report-page-of = Seite { $page } von { $pages }
report-created = Erstellt { $time }
report-producer = Erzeugt mit { $producer }

## Abschnitte

report-section-job = Auftrag
report-section-parts = Teile
report-section-layouts = Pressen und Papier
report-section-sheets = Bogenliste
report-section-signatures = Signaturplan
report-section-cuts = Schnittplan
report-section-issues = Meldungen
report-section-stats = Statistik
report-section-costs = Kosten
report-section-sources = Quellen

## Auftragsdaten

report-job-name = Name
report-job-number = Auftragsnummer
report-job-customer = Kunde
report-job-notes = Notizen
report-job-due = Liefertermin

## Tabellenköpfe

report-col-product = Produkt
report-col-part = Teil
report-col-pages = Seiten
report-col-layout = Layout
report-col-press = Presse
report-col-paper = Papier
report-col-size = Format
report-col-weight = Gewicht
report-col-thickness = Dicke
report-col-sheet = Bogen
report-col-work-style = Druckart
report-col-copies = Exemplare
report-col-run-length = Auflage
report-col-yield = Nutzen
report-col-sides = Seiten
report-col-signature = Signatur
report-col-fold-scheme = Falzschema
report-col-blanks = Leerseiten
report-col-cuts = Schnitte
report-col-turns = Wendungen
report-col-severity = Art
report-col-code = Code
report-col-message = Meldung
report-col-location = Ort
report-col-file = Datei
report-col-sha256 = SHA-256
report-col-sheets = Bogen
report-col-amount = Betrag

## Statistik und Kosten

report-stat-sheets = Verschiedene Bogen
report-stat-plates = Platten oder Formen
report-stat-sides = Druckseiten
report-stat-utilization = Papiernutzung
report-stat-waste = Verschnitt
report-stat-cuts = Schnitte
report-stat-blank-pages = Leerseiten
report-stat-signatures = Signaturen
report-cost-total = Summe

## Leere Abschnitte und Einheiten

report-none = –
report-no-issues = Keine Meldungen.
report-no-cuts = Kein Schnittplan.
report-no-signatures = Keine Signaturen.
report-no-sheets = Keine Bogen.
report-size-mm = { $w } × { $h } mm
report-weight-gsm = { $value } g/m²
report-thickness-um = { $value } µm

## Seiten und Bogenseiten

report-side-front = Vorderseite
report-side-back = Rückseite

## Schwere von Meldungen

report-severity-info = Hinweis
report-severity-warning = Warnung
report-severity-error = Fehler

## Druckarten

report-work-style-simplex = Einseitig
report-work-style-work-and-back = Schön- und Widerdruck
report-work-style-work-and-turn = Umschlagen
report-work-style-work-and-tumble = Umstülpen
report-work-style-perfecting = Schön- und Widerdruck in einem Durchgang
report-work-style-work-and-twist = Drehen in der Ebene

## Orte von Meldungen

report-loc-job = Auftrag
report-loc-layout = Layout { $name }
report-loc-sheet = Bogen { $sheet }
report-loc-slot = Bogen { $sheet }, Nutzen { $slot }
report-loc-page = Seite { $page }
report-loc-source = Quelle { $name }
report-loc-product = Produkt { $name }
report-loc-part = Teil { $name }
report-loc-mark = Marke in { $layout }
report-loc-field = Feld { $path }
