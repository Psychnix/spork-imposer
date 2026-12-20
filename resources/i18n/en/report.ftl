# SPDX-License-Identifier: GPL-3.0-or-later
# Job report, imposition scheme and folding dummy (spec exporte 7 and 8). Prefixes report-, proof-.

## Imposition scheme and folding dummy

proof-header = { $job } · { $layout } · Sheet { $sheet } · { $side }
proof-scale = Scale { $scale }
proof-side-front = Front
proof-side-back = Back
proof-scheme-title = Imposition scheme { $job }
proof-dummy-title = Folding dummy { $job }

## Registration test sheet

registration-title-front = Registration test sheet · Front
registration-title-back = Registration test sheet · Back

## Job report: footer and title

report-title = Job report
report-page-of = Page { $page } of { $pages }
report-created = Created { $time }
report-producer = Made with { $producer }

## Sections

report-section-job = Job
report-section-parts = Parts
report-section-layouts = Presses and paper
report-section-sheets = Sheet list
report-section-signatures = Signature plan
report-section-cuts = Cut plan
report-section-issues = Findings
report-section-stats = Statistics
report-section-costs = Costs
report-section-sources = Sources

## Job data

report-job-name = Name
report-job-number = Order number
report-job-customer = Customer
report-job-notes = Notes
report-job-due = Due date

## Table headings

report-col-product = Product
report-col-part = Part
report-col-pages = Pages
report-col-layout = Layout
report-col-press = Press
report-col-paper = Paper
report-col-size = Size
report-col-weight = Weight
report-col-thickness = Thickness
report-col-sheet = Sheet
report-col-work-style = Work style
report-col-copies = Copies
report-col-run-length = Run length
report-col-yield = Yield
report-col-sides = Sides
report-col-signature = Signature
report-col-fold-scheme = Fold scheme
report-col-blanks = Blanks
report-col-cuts = Cuts
report-col-turns = Turns
report-col-severity = Kind
report-col-code = Code
report-col-message = Message
report-col-location = Location
report-col-file = File
report-col-sha256 = SHA-256
report-col-sheets = Sheets
report-col-amount = Amount

## Statistics and costs

report-stat-sheets = Different sheets
report-stat-plates = Plates or forms
report-stat-sides = Printed sides
report-stat-utilization = Paper utilization
report-stat-waste = Waste
report-stat-cuts = Cuts
report-stat-blank-pages = Blank pages
report-stat-signatures = Signatures
report-cost-total = Total

## Empty sections and units

report-none = –
report-no-issues = No findings.
report-no-cuts = No cut plan.
report-no-signatures = No signatures.
report-no-sheets = No sheets.
report-size-mm = { $w } × { $h } mm
report-weight-gsm = { $value } g/m²
report-thickness-um = { $value } µm

## Sides of a sheet

report-side-front = Front
report-side-back = Back

## Severity of findings

report-severity-info = Info
report-severity-warning = Warning
report-severity-error = Error

## Work styles

report-work-style-simplex = Simplex
report-work-style-work-and-back = Work and back
report-work-style-work-and-turn = Work and turn
report-work-style-work-and-tumble = Work and tumble
report-work-style-perfecting = Perfecting
report-work-style-work-and-twist = Work and twist

## Locations of findings

report-loc-job = Job
report-loc-layout = Layout { $name }
report-loc-sheet = Sheet { $sheet }
report-loc-slot = Sheet { $sheet }, slot { $slot }
report-loc-page = Page { $page }
report-loc-source = Source { $name }
report-loc-product = Product { $name }
report-loc-part = Part { $name }
report-loc-mark = Mark in { $layout }
report-loc-field = Field { $path }
