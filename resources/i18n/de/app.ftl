# SPDX-License-Identifier: GPL-3.0-or-later
# Durchstich-Viewer (M4): Texte der App. Die Ids beginnen mit „app-“.

app-title = Spork Imposer – Durchstich-Viewer
app-start-failed = Die Oberfläche konnte nicht starten: { $error }
app-open = PDF öffnen
app-path-hint = Pfad zur PDF-Datei oder Datei hierher ziehen
app-template = Vorlage
app-marks = Marken
app-no-source = Noch keine PDF-Datei geöffnet. Pfad eingeben oder Datei auf das Fenster ziehen.
app-analyzing = Analysiere { $name } …
app-imposing = Schieße aus …
app-source-line = { $name } · Seiten: { $pages } · Endformat { $w } × { $h } mm
app-sheets = Bögen
app-sheet-item = Bogen { $n } von { $total }
app-front = Vorderseite
app-back = Rückseite
app-fit = Einpassen
app-stats = Bögen: { $sheets } · Nutzen: { $placements } · Meldungen: { $issues }
app-issues = Meldungen
app-no-issues = Keine Meldungen.
app-no-sheets = Der Auftrag ergibt keine Bögen.
app-marks-note = Marken werden als Linien und gefüllte Flächen gezeichnet; Text, Strichcodes und Formmarken fehlen in der Vorschau, stehen aber im Export.
app-export = Exportieren
app-export-path = Ausgabedatei
app-exporting = Exportiere … { $done } von { $total }
app-exported = Geschrieben: { $path }
app-export-failed = Export fehlgeschlagen: { $error }
app-failed = Fehler: { $error }
app-missing-worker = Hilfsprogramm nicht gefunden: { $path }. Mit `cargo build --workspace` bauen oder per { $option } angeben.
app-missing-pdfium = PDFium nicht gefunden (`cargo xtask fetch-pdfium` oder --pdfium angeben). Ohne PDFium gibt es keine Seitenbilder.
app-preview-failed = Seitenbilder nicht verfügbar: { $error }
app-previews = Seitenbilder: { $n } geladen
app-hint-view = Ziehen verschiebt, Mausrad zoomt.

## Vorlagen

app-preset-nup = 2 × 2 fortlaufend
app-preset-saddle = Rückstich, Quartbogen
app-preset-perfect = Klebebindung, Oktavbogen
app-preset-cutstack = Schneiden & Stapeln 2 × 2
app-preset-repeat = Step & Repeat auf SRA3
