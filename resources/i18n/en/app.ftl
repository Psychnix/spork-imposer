# SPDX-License-Identifier: GPL-3.0-or-later
# Spike-through viewer (M4): texts of the app. Ids start with "app-".

app-title = Spork Imposer – spike-through viewer
app-start-failed = The window could not start: { $error }
app-open = Open PDF
app-path-hint = Path of the PDF file or drop a file here
app-template = Template
app-marks = Marks
app-no-source = No PDF open yet. Enter a path or drop a file onto the window.
app-analyzing = Analysing { $name } …
app-imposing = Imposing …
app-source-line = { $name } · Pages: { $pages } · Trim size { $w } × { $h } mm
app-sheets = Sheets
app-sheet-item = Sheet { $n } of { $total }
app-front = Front
app-back = Back
app-fit = Fit
app-stats = Sheets: { $sheets } · Slots: { $placements } · Findings: { $issues }
app-issues = Findings
app-no-issues = No findings.
app-no-sheets = The job gives no sheets.
app-marks-note = Marks are drawn as lines and filled shapes; text, barcodes and form marks are missing in the preview but are in the export.
app-export = Export
app-export-path = Output file
app-exporting = Exporting … { $done } of { $total }
app-exported = Written: { $path }
app-export-failed = Export failed: { $error }
app-failed = Error: { $error }
app-missing-worker = Helper program not found: { $path }. Build with `cargo build --workspace` or pass { $option }.
app-missing-pdfium = PDFium not found (`cargo xtask fetch-pdfium` or pass --pdfium). Without PDFium there are no page images.
app-preview-failed = Page images unavailable: { $error }
app-previews = Page images: { $n } loaded
app-hint-view = Drag to pan, wheel to zoom.

## Templates

app-preset-nup = 2 × 2 sequential
app-preset-saddle = Saddle stitch, quarto sheet
app-preset-perfect = Perfect binding, octavo sheet
app-preset-cutstack = Cut & stack 2 × 2
app-preset-repeat = Step & repeat on SRA3
