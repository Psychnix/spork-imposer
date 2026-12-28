# SPDX-License-Identifier: GPL-3.0-or-later
# Einträge im Verlauf (Label.key) und Fehler der Session (session-error-<code>).

## Verlauf

history-open = Geöffnet
history-set-property = { $field } auf { $value } gesetzt
history-add-source = Quelle { $name } hinzugefügt
history-remove-source = Quelle entfernt
history-add-pages =
    { $count ->
        [one] 1 Seite hinzugefügt
       *[other] { $count } Seiten hinzugefügt
    }
history-remove-pages =
    { $count ->
        [one] 1 Seite entfernt
       *[other] { $count } Seiten entfernt
    }
history-split-spreads =
    { $count ->
        [one] 1 Doppelseite geteilt
       *[other] { $count } Doppelseiten geteilt
    }
history-set-part-pages = Seitenfolge geändert
history-add-product = Produkt { $name } hinzugefügt
history-remove-product = Produkt entfernt
history-add-part = Produktteil { $name } hinzugefügt
history-remove-part = Produktteil entfernt
history-add-layout = Layout { $name } hinzugefügt
history-remove-layout = Layout entfernt
history-move-layout = Layout verschoben
history-add-mark = Marke hinzugefügt
history-remove-mark = Marke entfernt
history-set-slot-override = Nutzen von Hand geändert
history-clear-slot-override = Handänderung am Nutzen aufgehoben
history-replace-job = Auftrag ersetzt
history-move-pages =
    { $count ->
        [one] 1 Seite verschoben
       *[other] { $count } Seiten verschoben
    }
history-duplicate-layout = Layout dupliziert
history-clear-overrides = Handänderungen aufgehoben
history-apply-suggestion = Vorschlag übernommen
history-quickstart = Schnellstart: { $name }
history-apply-template = Vorlage angewendet
history-apply-asset = { $name } angewendet
history-add-sources =
    { $count ->
        [one] 1 Quelle hinzugefügt
       *[other] { $count } Quellen hinzugefügt
    }
history-replace-source = Quelle ersetzt
history-check-sources = Verknüpfungen geprüft
history-relink-sources =
    { $count ->
        [one] 1 Quelle neu verknüpft
       *[other] { $count } Quellen neu verknüpft
    }
history-source-pages = Seiten an die neue Quelle angepasst

## Gesten auf dem Canvas (Spec canvas 8.2)

history-move-slots = Nutzen verschoben
history-align-slots = Nutzen ausgerichtet
history-transform-slot = Nutzen verändert
history-drag-gutter = Steg geändert
history-move-block = Block verschoben
history-move-mark = Marke verschoben
history-guide = Hilfslinien geändert
history-duplicate-items = Nutzen dupliziert
history-grid-size = Raster geändert
history-assign-pages =
    { $count ->
        [one] 1 Seite zugewiesen
       *[other] { $count } Seiten zugewiesen
    }
history-swap-slots = Nutzen getauscht
history-split-by-size = Layout je Format aufgeteilt

## Panels Marken, Falzen, Ausgabe (M10)

history-edit-mark = Marke { $name } geändert
history-reorder-marks = Marken umsortiert
history-add-marks =
    { $count ->
        [one] 1 Marke hinzugefügt
       *[other] { $count } Marken hinzugefügt
    }
history-detach-mark = Marke { $name } vom Satz gelöst
history-link-mark = Marke { $name } mit dem Satz verknüpft
history-unpack-mark-set = Markensatz { $name } aufgelöst
history-remove-mark-set = Markensatz { $name } entfernt
history-edit-fold-scheme = Falzschema { $name } geändert
history-edit-signature-plan = Signaturplan geändert
history-edit-creep = Bundzuwachs geändert
history-edit-gang-items = Sammelform-Einträge geändert
history-add-gang-product = Sammelform-Produkt { $name } hinzugefügt
history-apply-output-profile = Ausgabeprofil { $name } angewendet
history-apply-registration = Passerkorrektur übernommen

## Fehler

session-error-no-such-document = Das Dokument ist nicht geöffnet.
session-error-command-failed = Die Änderung ist nicht möglich.
session-error-tx-open = Eine Bearbeitung läuft noch.
session-error-no-tx = Es läuft keine Bearbeitung.
session-error-no-last-step = Es gibt keinen letzten Schritt, der sich ändern ließe.
session-error-read-only = Der Auftrag ist schreibgeschützt geöffnet.
session-error-no-path = Der Auftrag wurde noch nicht gespeichert.
session-error-changed-on-disk = Die Datei wurde von einem anderen Programm geändert.
session-error-unsaved = Der Auftrag hat ungespeicherte Änderungen.
session-error-load-failed = Die Datei kann nicht geladen werden.
session-error-pack-invalid = Das Paket ist beschädigt oder nicht zulässig.
session-error-source-missing = Für das Paket fehlen Dateien.
session-error-locked = Der Auftrag ist an anderer Stelle geöffnet.
session-error-io = Die Datei kann nicht gelesen oder geschrieben werden.
session-error-stale = Der Auftrag wurde inzwischen geändert. Bitte die Eingabe am neuen Stand wiederholen.
session-error-no-such-sheet = Diesen Bogen gibt es nicht mehr.
session-error-no-analysis = Die Quelle wurde noch nicht analysiert.
session-error-assign-impossible = Hier lassen sich Seiten nicht zuweisen oder tauschen.
session-error-nothing-to-split = Die Seiten dieses Layouts haben nur ein Format.
session-error-no-secret-store = Es gibt keinen Schlüsselbund für Passwörter.
session-error-secret-store = Der Schlüsselbund hat das Passwort abgelehnt.
session-error-busy = Für diesen Auftrag läuft schon ein Export.
session-error-no-such-task = Diese Aufgabe läuft nicht mehr.
session-error-worker-crashed = Ein Hilfsprozess ist abgestürzt. Bitte erneut versuchen.
session-error-not-recorded = Diese Anfrage ist in der Aufzeichnung nicht enthalten.
session-error-no-such-asset = Die Bibliothek enthält diesen Eintrag nicht.
session-error-name-taken = Unter diesem Dateinamen liegt schon ein anderer Eintrag der Bibliothek.
session-error-no-workers = Die Hilfsprozesse für PDF-Dateien sind nicht verfügbar.
session-error-no-data = Der Auftrag hat keine geöffnete Datenquelle.
session-error-template-failed = Die Vorlage lässt sich mit diesen Werten nicht anwenden.
session-error-task-failed = Die Aufgabe ist fehlgeschlagen.
session-error-password-required = Die Datei ist mit einem Kennwort geschützt.
session-error-no-press = Das Layout hat keine Presse.
session-error-no-sheet = Das Layout hat keinen Bogen.
session-error-test-sheet-too-small = Der Bogen ist zu klein für den Passer-Testbogen.
session-error-too-few-readings = Die Ablesungen ergeben keine gültige Korrektur.
session-error-degenerate = Die Ablesungen ergeben keine gültige Korrektur.
task-step-analyze = Dateien prüfen
task-step-suggest = Vorschläge berechnen
task-step-export = Dateien schreiben
task-step-read-data = Daten lesen
task-step-pack = Paket schreiben
history-duplicate-pages = Seiten dupliziert
history-reverse-pages = Seitenreihenfolge umgekehrt
history-assign-part = Seiten einem Teil zugewiesen

## Kommandozeile (spork)

cli-auto-layout-none = Für den Teil „{ $part }“ findet die automatische Planung keinen gültigen Vorschlag.
cli-pages-needs-template = --pages gibt es nur zusammen mit --template.
cli-pages-form = --pages { $value }: erwartet wird <Datei>=<Seitenbereich>.
cli-pages-unknown-file = --pages: „{ $file }“ ist keine der Eingabedateien.
cli-pages-range = --pages { $value }: { $error }
cli-pages-twice = --pages nennt „{ $file }“ mehr als einmal.
cli-pages-empty = --pages { $value }: der Bereich wählt keine Seite von „{ $file }“.
